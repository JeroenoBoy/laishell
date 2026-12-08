//! Idle detection with the Wayland `ext-idle-notify-v1` protocol.
//!
//! Runs on its own thread with its own Wayland connection, so GTK's event queue is untouched.
//! The UI thread sends the wanted timeouts; the thread reports when each one is reached and
//! when the user becomes active again.

use std::os::fd::AsRawFd;
use std::sync::mpsc;
use std::time::Duration;
use wayland_client::globals::{registry_queue_init, GlobalListContents};
use wayland_client::protocol::{wl_registry, wl_seat};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols::ext::idle_notify::v1::client::{
    ext_idle_notification_v1::{self, ExtIdleNotificationV1},
    ext_idle_notifier_v1::ExtIdleNotifierV1,
};

/// What a timeout is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IdleStage {
    Lock,
    ScreenOff,
    Suspend,
}

#[derive(Debug, Clone, Copy)]
pub enum IdleEvent {
    Idle(IdleStage),
    Resumed(IdleStage),
}

/// Timeouts to watch. Stages that are missing are not watched.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct IdleTimeouts {
    pub stages: Vec<(IdleStage, u32)>,
    /// Honour idle inhibitors (a playing video, a presentation…).
    pub respect_inhibitors: bool,
}

/// Handle to the idle thread.
pub struct IdleWatcher {
    tx: mpsc::Sender<IdleTimeouts>,
}

impl IdleWatcher {
    /// Replaces the watched timeouts.
    pub fn set(&self, timeouts: IdleTimeouts) {
        let _ = self.tx.send(timeouts);
    }
}

/// Starts the idle thread. Returns `None` when the compositor lacks `ext-idle-notify-v1`.
pub fn spawn(events: async_channel::Sender<IdleEvent>) -> Option<IdleWatcher> {
    let (tx, rx) = mpsc::channel::<IdleTimeouts>();
    let (ready_tx, ready_rx) = mpsc::channel::<bool>();
    std::thread::Builder::new()
        .name("laishell-idle".to_string())
        .spawn(move || {
            if let Err(err) = run(rx, events, &ready_tx) {
                eprintln!("laishell: idle watcher stopped: {err}");
                let _ = ready_tx.send(false);
            }
        })
        .ok()?;
    match ready_rx.recv_timeout(Duration::from_secs(5)) {
        Ok(true) => Some(IdleWatcher { tx }),
        _ => None,
    }
}

struct State {
    events: async_channel::Sender<IdleEvent>,
}

fn run(
    rx: mpsc::Receiver<IdleTimeouts>,
    events: async_channel::Sender<IdleEvent>,
    ready: &mpsc::Sender<bool>,
) -> Result<(), String> {
    let conn = Connection::connect_to_env().map_err(|e| format!("wayland connect: {e}"))?;
    let (globals, mut queue) =
        registry_queue_init::<State>(&conn).map_err(|e| format!("wayland registry: {e}"))?;
    let qh = queue.handle();
    let notifier: ExtIdleNotifierV1 = globals
        .bind(&qh, 1..=2, ())
        .map_err(|_| "compositor has no ext-idle-notify-v1".to_string())?;
    let seat: wl_seat::WlSeat = globals
        .bind(&qh, 1..=1, ())
        .map_err(|_| "no wl_seat".to_string())?;
    let _ = ready.send(true);

    let mut state = State { events };
    let mut active: Vec<ExtIdleNotificationV1> = Vec::new();
    let mut current: Option<IdleTimeouts> = None;

    loop {
        // Apply the newest settings, if any arrived.
        let mut latest = None;
        loop {
            match rx.try_recv() {
                Ok(t) => latest = Some(t),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => return Ok(()),
            }
        }
        if let Some(timeouts) = latest {
            if current.as_ref() != Some(&timeouts) {
                for n in active.drain(..) {
                    n.destroy();
                }
                for &(stage, secs) in &timeouts.stages {
                    if secs == 0 {
                        continue;
                    }
                    let ms = secs.saturating_mul(1000);
                    let n = if !timeouts.respect_inhibitors && notifier.version() >= 2 {
                        notifier.get_input_idle_notification(ms, &seat, &qh, stage)
                    } else {
                        notifier.get_idle_notification(ms, &seat, &qh, stage)
                    };
                    active.push(n);
                }
                current = Some(timeouts);
            }
        }

        queue
            .dispatch_pending(&mut state)
            .map_err(|e| format!("wayland dispatch: {e}"))?;
        queue.flush().map_err(|e| format!("wayland flush: {e}"))?;

        if let Some(guard) = queue.prepare_read() {
            if wait_readable(guard.connection_fd().as_raw_fd(), 250) {
                guard.read().map_err(|e| format!("wayland read: {e}"))?;
            }
        }
    }
}

#[repr(C)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}

extern "C" {
    fn poll(fds: *mut PollFd, nfds: u64, timeout: i32) -> i32;
}

fn wait_readable(fd: i32, timeout_ms: i32) -> bool {
    const POLLIN: i16 = 0x1;
    let mut pfd = PollFd {
        fd,
        events: POLLIN,
        revents: 0,
    };
    unsafe { poll(&mut pfd, 1, timeout_ms) > 0 && pfd.revents & POLLIN != 0 }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for State {
    fn event(
        _: &mut Self,
        _: &wl_seat::WlSeat,
        _: wl_seat::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ExtIdleNotifierV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &ExtIdleNotifierV1,
        _: <ExtIdleNotifierV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ExtIdleNotificationV1, IdleStage> for State {
    fn event(
        state: &mut Self,
        _: &ExtIdleNotificationV1,
        event: ext_idle_notification_v1::Event,
        stage: &IdleStage,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let ev = match event {
            ext_idle_notification_v1::Event::Idled => IdleEvent::Idle(*stage),
            ext_idle_notification_v1::Event::Resumed => IdleEvent::Resumed(*stage),
            _ => return,
        };
        let _ = state.events.send_blocking(ev);
    }
}
