//! Fingerprint unlock through fprintd's D-Bus API, running next to the password field so
//! either one unlocks on its own (the way hyprlock does it).

use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

const FPRINT: &str = "net.reactivated.Fprint";
const MANAGER_PATH: &str = "/net/reactivated/Fprint/Manager";
const MANAGER: &str = "net.reactivated.Fprint.Manager";
const DEVICE: &str = "net.reactivated.Fprint.Device";

#[derive(Debug, Clone, PartialEq)]
pub enum FpEvent {
    /// The reader is waiting for a finger.
    Ready,
    /// A finger matched: unlock.
    Matched,
    /// A finger was read but didn't match.
    NoMatch,
    /// The scan didn't work (too short, off-centre…); the message says what to do.
    Retry(String),
    /// The reader went away or failed; fingerprint unlock is off for this lock.
    Unavailable(String),
}

struct Inner {
    bus: gio::DBusConnection,
    device: String,
    user: String,
    on_event: Box<dyn Fn(FpEvent)>,
    stopped: Cell<bool>,
    verifying: Cell<bool>,
    subscriptions: RefCell<Vec<gio::SignalSubscription>>,
}

/// An active fingerprint verification. Stops (and releases the reader) on [`Fingerprint::stop`].
#[derive(Clone)]
pub struct Fingerprint {
    inner: Rc<Inner>,
}

impl Fingerprint {
    /// Claims the default reader for `user` and starts waiting for a finger. Fails quietly
    /// (returns `Err`) when there is no reader or no enrolled finger.
    pub async fn start(user: &str, on_event: impl Fn(FpEvent) + 'static) -> Result<Self, String> {
        let bus = gio::bus_get_future(gio::BusType::System)
            .await
            .map_err(|e| e.to_string())?;
        let reply = call(&bus, MANAGER_PATH, MANAGER, "GetDefaultDevice", None).await?;
        let device = reply
            .child_value(0)
            .str()
            .map(str::to_string)
            .ok_or("fprintd returned no device")?;

        let fingers = call(
            &bus,
            &device,
            DEVICE,
            "ListEnrolledFingers",
            Some((user,).to_variant()),
        )
        .await?;
        if fingers.child_value(0).n_children() == 0 {
            return Err("no enrolled fingerprints".into());
        }

        let fp = Self {
            inner: Rc::new(Inner {
                bus: bus.clone(),
                device: device.clone(),
                user: user.to_string(),
                on_event: Box::new(on_event),
                stopped: Cell::new(false),
                verifying: Cell::new(false),
                subscriptions: RefCell::new(Vec::new()),
            }),
        };

        {
            let weak = Rc::downgrade(&fp.inner);
            let sub = bus.subscribe_to_signal(
                Some(FPRINT),
                Some(DEVICE),
                Some("VerifyStatus"),
                Some(&device),
                None,
                gio::DBusSignalFlags::NONE,
                move |signal| {
                    let Some(inner) = weak.upgrade() else { return };
                    let Some((result, done)) = signal.parameters.get::<(String, bool)>() else {
                        return;
                    };
                    Fingerprint { inner }.on_status(&result, done);
                },
            );
            fp.inner.subscriptions.borrow_mut().push(sub);
        }
        {
            // After resume the reader is often reset; start over.
            let weak = Rc::downgrade(&fp.inner);
            let sub = bus.subscribe_to_signal(
                Some("org.freedesktop.login1"),
                Some("org.freedesktop.login1.Manager"),
                Some("PrepareForSleep"),
                Some("/org/freedesktop/login1"),
                None,
                gio::DBusSignalFlags::NONE,
                move |signal| {
                    let going_down = signal.parameters.get::<(bool,)>().is_some_and(|t| t.0);
                    if going_down {
                        return;
                    }
                    if let Some(inner) = weak.upgrade() {
                        Fingerprint { inner }.restart(Duration::from_millis(1500));
                    }
                },
            );
            fp.inner.subscriptions.borrow_mut().push(sub);
        }

        call(&bus, &device, DEVICE, "Claim", Some((user,).to_variant())).await?;
        if let Err(e) = fp.verify_start().await {
            let _ = call(&bus, &device, DEVICE, "Release", None).await;
            return Err(e);
        }
        Ok(fp)
    }

    /// Stops verifying and releases the reader. Safe to call more than once.
    pub fn stop(&self) {
        if self.inner.stopped.replace(true) {
            return;
        }
        self.inner.subscriptions.borrow_mut().clear();
        let inner = Rc::clone(&self.inner);
        glib::MainContext::default().spawn_local(async move {
            if inner.verifying.replace(false) {
                let _ = call(&inner.bus, &inner.device, DEVICE, "VerifyStop", None).await;
            }
            let _ = call(&inner.bus, &inner.device, DEVICE, "Release", None).await;
        });
    }

    async fn verify_start(&self) -> Result<(), String> {
        call(
            &self.inner.bus,
            &self.inner.device,
            DEVICE,
            "VerifyStart",
            Some(("any",).to_variant()),
        )
        .await?;
        self.inner.verifying.set(true);
        self.emit(FpEvent::Ready);
        Ok(())
    }

    fn emit(&self, ev: FpEvent) {
        if !self.inner.stopped.get() {
            (self.inner.on_event)(ev);
        }
    }

    fn on_status(&self, result: &str, done: bool) {
        if self.inner.stopped.get() {
            return;
        }
        match result {
            "verify-match" => {
                self.inner.verifying.set(false);
                self.emit(FpEvent::Matched);
                return;
            }
            "verify-no-match" => self.emit(FpEvent::NoMatch),
            "verify-retry-scan" => self.emit(FpEvent::Retry("Try again".into())),
            "verify-swipe-too-short" => self.emit(FpEvent::Retry("Swipe was too short".into())),
            "verify-finger-not-centered" => {
                self.emit(FpEvent::Retry("Centre your finger on the reader".into()))
            }
            "verify-remove-and-retry" => {
                self.emit(FpEvent::Retry("Lift your finger and try again".into()))
            }
            "verify-disconnected" => {
                self.inner.verifying.set(false);
                self.emit(FpEvent::Unavailable(
                    "Fingerprint reader disconnected".into(),
                ));
                self.stop();
                return;
            }
            _ => {
                // verify-unknown-error and anything new: try once more after a pause.
                if done {
                    self.restart(Duration::from_secs(2));
                }
                return;
            }
        }
        if done {
            // The scan is over (match or not); listen for the next finger.
            self.restart(Duration::from_millis(400));
        }
    }

    /// `VerifyStop` + `VerifyStart` after `delay`; re-claims the reader if that fails.
    fn restart(&self, delay: Duration) {
        let fp = self.clone();
        glib::MainContext::default().spawn_local(async move {
            glib::timeout_future(delay).await;
            if fp.inner.stopped.get() {
                return;
            }
            let inner = &fp.inner;
            if inner.verifying.replace(false) {
                let _ = call(&inner.bus, &inner.device, DEVICE, "VerifyStop", None).await;
            }
            if fp.verify_start().await.is_ok() {
                return;
            }
            // The reader may have been reset (e.g. after resume): claim it again.
            let _ = call(&inner.bus, &inner.device, DEVICE, "Release", None).await;
            let claimed = call(
                &inner.bus,
                &inner.device,
                DEVICE,
                "Claim",
                Some((inner.user.as_str(),).to_variant()),
            )
            .await;
            if let Err(e) = claimed {
                fp.emit(FpEvent::Unavailable(e));
                return;
            }
            if let Err(e) = fp.verify_start().await {
                fp.emit(FpEvent::Unavailable(e));
            }
        });
    }
}

async fn call(
    bus: &gio::DBusConnection,
    path: &str,
    iface: &str,
    method: &str,
    args: Option<glib::Variant>,
) -> Result<glib::Variant, String> {
    bus.call_future(
        Some(FPRINT),
        path,
        iface,
        method,
        args.as_ref(),
        None,
        gio::DBusCallFlags::NONE,
        10_000,
    )
    .await
    .map_err(|e| format!("fprintd {method}: {e}"))
}
