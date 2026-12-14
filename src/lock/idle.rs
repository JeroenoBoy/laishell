//! Auto lock / screen off / suspend after inactivity, lock before sleep, and
//! `loginctl lock-session` support. Replaces hypridle.

use super::LockScreen;
use crate::config::{Config, IdleConfig, RuntimeState};
use crate::system::hyprland;
use crate::system::idle::{self, IdleEvent, IdleStage, IdleTimeouts, IdleWatcher};
use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

const LOGIN1: &str = "org.freedesktop.login1";
const LOGIN1_PATH: &str = "/org/freedesktop/login1";
const LOGIN1_MANAGER: &str = "org.freedesktop.login1.Manager";

struct Inner {
    lock: LockScreen,
    config: RefCell<Config>,
    settings: RefCell<IdleConfig>,
    watcher: Option<IdleWatcher>,
    last_timeouts: RefCell<Option<IdleTimeouts>>,
    system_bus: RefCell<Option<gio::DBusConnection>>,
    /// logind "delay" sleep inhibitor: held while awake so we can lock before sleeping.
    sleep_inhibitor: RefCell<Option<gio::UnixFDList>>,
    /// logind "block" lid switch inhibitor: held while "keep running with the lid closed" is on.
    lid_inhibitor: RefCell<Option<gio::UnixFDList>>,
    screen_off: std::cell::Cell<bool>,
    /// The shell overlay is open: nothing may lock, blank or suspend.
    overlay_open: std::cell::Cell<bool>,
    /// logind "block" idle inhibitor: held while the shell overlay is open.
    overlay_inhibitor: RefCell<Option<gio::UnixFDList>>,
    /// logind signal subscriptions (dropping one unsubscribes).
    subscriptions: RefCell<Vec<gio::SignalSubscription>>,
}

/// Cheap to clone.
#[derive(Clone)]
pub struct IdleController {
    inner: Rc<Inner>,
}

impl IdleController {
    pub fn start(lock: LockScreen, config: &Config) -> Self {
        let (tx, rx) = async_channel::unbounded::<IdleEvent>();
        let watcher = if config.idle.enabled {
            let w = idle::spawn(tx);
            if w.is_none() {
                eprintln!("laishell: idle watching unavailable (no ext-idle-notify-v1)");
            }
            w
        } else {
            None
        };

        let state = RuntimeState::load();
        let ctl = Self {
            inner: Rc::new(Inner {
                lock,
                settings: RefCell::new(config.effective_idle(&state)),
                config: RefCell::new(config.clone()),
                watcher,
                last_timeouts: RefCell::new(None),
                system_bus: RefCell::new(None),
                sleep_inhibitor: RefCell::new(None),
                lid_inhibitor: RefCell::new(None),
                screen_off: std::cell::Cell::new(false),
                overlay_open: std::cell::Cell::new(false),
                overlay_inhibitor: RefCell::new(None),
                subscriptions: RefCell::new(Vec::new()),
            }),
        };
        ctl.push_timeouts();

        // When the session locks, never let a stale or programmatic overlay_open keep idle paused.
        {
            let weak = Rc::downgrade(&ctl.inner);
            ctl.inner.lock.connect_started(move || {
                if let Some(inner) = weak.upgrade() {
                    let ctl = IdleController { inner };
                    ctl.push_timeouts();
                    ctl.sync_overlay_inhibitor();
                }
            });
        }

        // If the session unlocks without keyboard/mouse input (e.g. fingerprint) while the
        // screen is off, make sure the displays wake back up; also re-sync overlay inhibition.
        {
            let weak = Rc::downgrade(&ctl.inner);
            ctl.inner.lock.connect_finished(move || {
                if let Some(inner) = weak.upgrade() {
                    let ctl = IdleController { inner };
                    if ctl.inner.screen_off.get() {
                        ctl.wake_screen();
                    }
                    ctl.push_timeouts();
                    ctl.sync_overlay_inhibitor();
                }
            });
        }

        {
            let ctl = ctl.clone();
            glib::MainContext::default().spawn_local(async move {
                while let Ok(ev) = rx.recv().await {
                    ctl.on_idle_event(ev);
                }
            });
        }
        {
            let ctl = ctl.clone();
            glib::MainContext::default().spawn_local(async move {
                if let Err(err) = ctl.connect_logind().await {
                    eprintln!("laishell: logind integration unavailable: {err}");
                }
            });
        }
        ctl
    }

    /// Re-reads config + overlay settings (after `reload` or a change in the overlay).
    pub fn reload(&self, config: &Config) {
        let state = RuntimeState::load();
        *self.inner.config.borrow_mut() = config.clone();
        *self.inner.settings.borrow_mut() = config.effective_idle(&state);
        self.push_timeouts();
        self.sync_sleep_inhibitor();
        self.sync_lid_inhibitor();
        self.sync_overlay_inhibitor();
    }

    /// While the shell overlay is open nothing may lock, blank the screens or suspend.
    pub fn set_overlay_open(&self, open: bool) {
        if self.inner.overlay_open.replace(open) == open {
            return;
        }
        self.push_timeouts();
        self.sync_overlay_inhibitor();
    }

    /// True only when the overlay is open AND the session is not locked.
    fn overlay_blocks_idle(&self) -> bool {
        self.inner.overlay_open.get() && !self.inner.lock.is_locked()
    }

    fn push_timeouts(&self) {
        let Some(watcher) = &self.inner.watcher else {
            return;
        };
        let next = {
            let s = self.inner.settings.borrow();
            compute_timeouts(
                &s,
                self.inner.overlay_open.get(),
                self.inner.lock.is_locked(),
            )
        };
        let had_prev = {
            let mut prev = self.inner.last_timeouts.borrow_mut();
            if prev.as_ref() == Some(&next) {
                return;
            }
            prev.replace(next.clone()).is_some()
        };
        // Replacing the ext-idle-notify-v1 notifications resets their idled state, so a
        // previously idled ScreenOff notification will never emit Resumed. Wake the screen
        // so it cannot be left stranded off.
        if had_prev && self.inner.screen_off.get() {
            self.wake_screen();
        }
        watcher.set(next);
    }

    fn lock_now(&self) {
        let config = self.inner.config.borrow().clone();
        self.inner.lock.lock(&config);
    }

    fn wake_screen(&self) {
        match hyprland::set_dpms("on", None) {
            Ok(()) => self.inner.screen_off.set(false),
            Err(e) => eprintln!("laishell: screen on failed: {e}"),
        }
    }

    fn on_idle_event(&self, ev: IdleEvent) {
        // An idle notification can already be in flight when the overlay opens.
        if self.overlay_blocks_idle() && matches!(ev, IdleEvent::Idle(_)) {
            return;
        }
        match ev {
            IdleEvent::Idle(IdleStage::Lock) => self.lock_now(),
            IdleEvent::Idle(IdleStage::ScreenOff) => match hyprland::set_dpms("off", None) {
                Ok(()) => self.inner.screen_off.set(true),
                Err(e) => eprintln!("laishell: screen off failed: {e}"),
            },
            IdleEvent::Resumed(IdleStage::ScreenOff) => {
                // `ext-idle-notify-v1` only emits `resumed` after `idled`, and DPMS `on` is
                // idempotent — always wake rather than gating on a local flag that may have
                // been cleared on resume from sleep.
                self.wake_screen();
            }
            IdleEvent::Idle(IdleStage::Suspend) => {
                let cmd = self.inner.config.borrow().power.suspend_cmd.clone();
                let _ = crate::system::spawn_shell_detached(&cmd);
            }
            IdleEvent::Resumed(_) => {
                if self.inner.screen_off.get() {
                    self.wake_screen();
                }
            }
        }
    }

    async fn connect_logind(&self) -> Result<(), String> {
        let bus = gio::bus_get_future(gio::BusType::System)
            .await
            .map_err(|e| e.to_string())?;

        // Lock before sleep.
        {
            let weak = Rc::downgrade(&self.inner);
            let sub = bus.subscribe_to_signal(
                Some(LOGIN1),
                Some(LOGIN1_MANAGER),
                Some("PrepareForSleep"),
                Some(LOGIN1_PATH),
                None,
                gio::DBusSignalFlags::NONE,
                move |signal| {
                    let params = signal.parameters;
                    let Some(inner) = weak.upgrade() else {
                        return;
                    };
                    let ctl = IdleController { inner };
                    let going_down = params.get::<(bool,)>().is_some_and(|t| t.0);
                    if going_down {
                        if ctl.inner.settings.borrow().lock_before_sleep {
                            ctl.lock_now();
                        }
                        // Give the lock surfaces a moment to draw, then let sleep continue.
                        let c = ctl.clone();
                        glib::timeout_add_local_once(
                            std::time::Duration::from_millis(500),
                            move || {
                                c.inner.sleep_inhibitor.borrow_mut().take();
                            },
                        );
                    } else {
                        // Hyprland keeps DPMS off across suspend if ScreenOff fired before
                        // sleep; explicitly turn displays back on when waking up.
                        ctl.wake_screen();
                        ctl.sync_sleep_inhibitor();
                    }
                },
            );
            self.inner.subscriptions.borrow_mut().push(sub);
        }

        // `loginctl lock-session` (also what hypridle-style setups and some apps use).
        if let Some(session_path) = session_path(&bus).await {
            let weak = Rc::downgrade(&self.inner);
            let sub2 = bus.subscribe_to_signal(
                Some(LOGIN1),
                Some("org.freedesktop.login1.Session"),
                Some("Lock"),
                Some(&session_path),
                None,
                gio::DBusSignalFlags::NONE,
                move |_| {
                    if let Some(inner) = weak.upgrade() {
                        IdleController { inner }.lock_now();
                    }
                },
            );
            self.inner.subscriptions.borrow_mut().push(sub2);
        }

        *self.inner.system_bus.borrow_mut() = Some(bus);
        self.sync_overlay_inhibitor();
        self.sync_sleep_inhibitor();
        self.sync_lid_inhibitor();
        Ok(())
    }

    /// Holds a sleep delay inhibitor only while "lock before sleep" is on.
    fn sync_sleep_inhibitor(&self) {
        let want = self.inner.settings.borrow().lock_before_sleep;
        if !want {
            self.inner.sleep_inhibitor.borrow_mut().take();
            return;
        }
        if self.inner.sleep_inhibitor.borrow().is_some() {
            return;
        }
        let Some(bus) = self.inner.system_bus.borrow().clone() else {
            return;
        };
        let weak = Rc::downgrade(&self.inner);
        glib::MainContext::default().spawn_local(async move {
            let fds = inhibit(&bus, "sleep", "Lock the screen before sleeping", "delay").await;
            if let (Some(inner), Some(fds)) = (weak.upgrade(), fds) {
                if inner.settings.borrow().lock_before_sleep {
                    inner.sleep_inhibitor.borrow_mut().get_or_insert(fds);
                }
            }
        });
    }

    /// Holds a lid switch block inhibitor only while "keep running with the lid closed" is on,
    /// so closing the lid doesn't suspend. Releasing it hands the lid back to logind.
    fn sync_lid_inhibitor(&self) {
        let want = self.inner.settings.borrow().ignore_lid;
        if !want {
            self.inner.lid_inhibitor.borrow_mut().take();
            return;
        }
        if self.inner.lid_inhibitor.borrow().is_some() {
            return;
        }
        let Some(bus) = self.inner.system_bus.borrow().clone() else {
            return;
        };
        let weak = Rc::downgrade(&self.inner);
        glib::MainContext::default().spawn_local(async move {
            let fds = inhibit(
                &bus,
                "handle-lid-switch",
                "Keep running with the lid closed",
                "block",
            )
            .await;
            // The setting may have been turned off while logind answered.
            if let (Some(inner), Some(fds)) = (weak.upgrade(), fds) {
                if inner.settings.borrow().ignore_lid {
                    inner.lid_inhibitor.borrow_mut().get_or_insert(fds);
                }
            }
        });
    }

    /// Holds an idle block inhibitor while the shell overlay is open (and the session is unlocked),
    /// so logind's own idle action (and anything else watching inhibitors) stays out of the way.
    fn sync_overlay_inhibitor(&self) {
        if !self.overlay_blocks_idle() {
            self.inner.overlay_inhibitor.borrow_mut().take();
            return;
        }
        if self.inner.overlay_inhibitor.borrow().is_some() {
            return;
        }
        let Some(bus) = self.inner.system_bus.borrow().clone() else {
            return;
        };
        let weak = Rc::downgrade(&self.inner);
        glib::MainContext::default().spawn_local(async move {
            let fds = inhibit(&bus, "idle", "LaiShell overlay is open", "block").await;
            // The overlay may have closed or the session may have locked while logind answered.
            if let (Some(inner), Some(fds)) = (weak.upgrade(), fds) {
                if inner.overlay_open.get() && !inner.lock.is_locked() {
                    inner.overlay_inhibitor.borrow_mut().get_or_insert(fds);
                }
            }
        });
    }
}

/// Timeouts to watch for. "Keep awake" and an open shell overlay (while unlocked) pause every stage.
fn compute_timeouts(settings: &IdleConfig, overlay_open: bool, locked: bool) -> IdleTimeouts {
    let mut stages = Vec::new();
    let paused_by_overlay = overlay_open && !locked;
    if !settings.keep_awake && !paused_by_overlay {
        if settings.auto_lock {
            stages.push((IdleStage::Lock, settings.lock_after));
        }
        stages.push((IdleStage::ScreenOff, settings.screen_off_after));
        stages.push((IdleStage::Suspend, settings.suspend_after));
    }
    IdleTimeouts {
        stages,
        respect_inhibitors: settings.respect_inhibitors,
    }
}

/// Takes a logind inhibitor lock; it lasts until the returned fd list is dropped.
async fn inhibit(
    bus: &gio::DBusConnection,
    what: &str,
    why: &str,
    mode: &str,
) -> Option<gio::UnixFDList> {
    let reply = bus
        .call_with_unix_fd_list_future(
            Some(LOGIN1),
            LOGIN1_PATH,
            LOGIN1_MANAGER,
            "Inhibit",
            Some(&(what, "laishell", why, mode).to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            -1,
            None::<&gio::UnixFDList>,
        )
        .await;
    match reply {
        Ok((_, fds)) => fds,
        Err(e) => {
            eprintln!("laishell: {what} inhibitor: {e}");
            None
        }
    }
}

/// logind object path of this user's graphical session.
async fn session_path(bus: &gio::DBusConnection) -> Option<String> {
    if let Some(id) = std::env::var("XDG_SESSION_ID")
        .ok()
        .filter(|s| !s.is_empty())
    {
        let reply = bus
            .call_future(
                Some(LOGIN1),
                LOGIN1_PATH,
                LOGIN1_MANAGER,
                "GetSession",
                Some(&(id,).to_variant()),
                None,
                gio::DBusCallFlags::NONE,
                2000,
            )
            .await
            .ok()?;
        return reply.child_value(0).str().map(str::to_string);
    }
    let reply = bus
        .call_future(
            Some(LOGIN1),
            "/org/freedesktop/login1/user/self",
            "org.freedesktop.DBus.Properties",
            "Get",
            Some(&("org.freedesktop.login1.User", "Display").to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            2000,
        )
        .await
        .ok()?;
    // Reply: (v) holding (so): session id + object path.
    let display = reply.child_value(0).as_variant()?;
    let path = display.child_value(1);
    path.str().map(str::to_string).filter(|p| p != "/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watches_every_stage_normally() {
        let settings = IdleConfig::default();
        let timeouts = compute_timeouts(&settings, false, false);
        assert_eq!(
            timeouts.stages,
            vec![
                (IdleStage::Lock, settings.lock_after),
                (IdleStage::ScreenOff, settings.screen_off_after),
                (IdleStage::Suspend, settings.suspend_after),
            ]
        );
        assert!(timeouts.respect_inhibitors);
    }

    #[test]
    fn keep_awake_watches_no_stage() {
        let settings = IdleConfig {
            keep_awake: true,
            ..IdleConfig::default()
        };
        let timeouts = compute_timeouts(&settings, false, false);
        assert!(timeouts.stages.is_empty());
        assert!(timeouts.respect_inhibitors);
    }

    #[test]
    fn open_overlay_watches_no_stage() {
        let settings = IdleConfig::default();
        let timeouts = compute_timeouts(&settings, true, false);
        assert!(timeouts.stages.is_empty());
        assert_eq!(timeouts.respect_inhibitors, settings.respect_inhibitors);
    }

    #[test]
    fn locked_session_does_not_pause_idle_even_if_overlay_open() {
        let settings = IdleConfig::default();
        let timeouts = compute_timeouts(&settings, true, true);
        assert_eq!(
            timeouts.stages,
            vec![
                (IdleStage::Lock, settings.lock_after),
                (IdleStage::ScreenOff, settings.screen_off_after),
                (IdleStage::Suspend, settings.suspend_after),
            ]
        );
    }

    #[test]
    fn auto_lock_off_drops_the_lock_stage_only() {
        let settings = IdleConfig {
            auto_lock: false,
            ..IdleConfig::default()
        };
        let timeouts = compute_timeouts(&settings, false, false);
        assert_eq!(
            timeouts.stages,
            vec![
                (IdleStage::ScreenOff, settings.screen_off_after),
                (IdleStage::Suspend, settings.suspend_after),
            ]
        );
    }
}
