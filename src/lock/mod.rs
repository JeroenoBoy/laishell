//! Built-in lockscreen (`laishell lock`).
//!
//! Uses the Wayland `ext-session-lock-v1` protocol (via `gtk4-session-lock`), so the compositor
//! keeps the session locked even if laishell crashes. The password is checked with PAM on a
//! worker thread; a fingerprint (through fprintd) unlocks on its own as well. Layout follows
//! hyprlock: a blurred background, any number of labels, each with its own font, and a
//! password field drawn as dots inside a gradient ring, all placed by anchor + pixel offset
//! from `lock:` in config.yaml.

pub mod fprint;
pub mod idle;

use crate::config::{
    cache_dir, expand_tilde, Config, LockAlign, LockBackground, LockConfig, LockLabel, RuntimeState,
};
use crate::system::{hyprland, pam, wallpaper};
use crate::theme::{self, NamedTheme};
use fprint::{Fingerprint, FpEvent};
use gtk4::prelude::*;
use gtk4::{gdk, glib, graphene, gsk, pango};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use gtk4_session_lock::Instance as SessionLock;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Widgets of one password field (one per monitor that shows it).
struct InputWidgets {
    entry: glib::WeakRef<gtk4::PasswordEntry>,
    ring: glib::WeakRef<gtk4::Box>,
    dots: glib::WeakRef<gtk4::DrawingArea>,
    placeholder: glib::WeakRef<gtk4::Label>,
    status: glib::WeakRef<gtk4::Label>,
}

/// One active lock: shared by every monitor's lock window.
struct Session {
    config: Config,
    theme: NamedTheme,
    user: String,
    locked_at: Instant,
    /// Per-connector background image (screenshot or wallpaper).
    backgrounds: HashMap<String, PathBuf>,
    /// Connector that gets the password field, if that monitor exists.
    primary: Option<String>,
    inputs: Vec<InputWidgets>,
    checking: bool,
    failed: bool,
    attempts: u32,
    /// Set when PAM itself can't run (missing service, broken stack): another password won't
    /// help, so this is shown instead of "wrong password".
    pam_error: Option<String>,
    /// Fingerprint feedback under the field, and when it was set.
    fp_message: Option<(String, &'static str, Instant)>,
    fp_ready: bool,
    fingerprint: Option<Fingerprint>,
    screenshots: Vec<PathBuf>,
    /// Preview windows (`laishell lock --preview`): nothing is actually locked.
    preview: Option<Vec<gtk4::Window>>,
}

struct Inner {
    lock: SessionLock,
    session: RefCell<Option<Session>>,
    /// Bumped on every lock so stale PAM / fprintd replies are ignored.
    generation: Cell<u64>,
    /// Per-lock CSS for settings the overlay can change (dim).
    css: gtk4::CssProvider,
    started: RefCell<Vec<Rc<dyn Fn()>>>,
    finished: RefCell<Vec<Rc<dyn Fn()>>>,
}

/// Owns the session lock. Cheap to clone.
#[derive(Clone)]
pub struct LockScreen {
    inner: Rc<Inner>,
}

impl Default for LockScreen {
    fn default() -> Self {
        Self::new()
    }
}

impl LockScreen {
    /// Must be called after GTK is initialised (inside `activate`).
    pub fn new() -> Self {
        let inner = Rc::new(Inner {
            lock: SessionLock::new(),
            session: RefCell::new(None),
            generation: Cell::new(0),
            css: gtk4::CssProvider::new(),
            started: RefCell::new(Vec::new()),
            finished: RefCell::new(Vec::new()),
        });

        {
            let weak = Rc::downgrade(&inner);
            inner.lock.connect_monitor(move |lock, monitor| {
                if let Some(inner) = weak.upgrade() {
                    let screen = LockScreen { inner };
                    if let Some(window) = screen.build_window(monitor) {
                        lock.assign_window_to_monitor(&window, monitor);
                    }
                }
            });
        }
        {
            let weak = Rc::downgrade(&inner);
            inner.lock.connect_unlocked(move |_| {
                if let Some(inner) = weak.upgrade() {
                    LockScreen { inner }.end_session();
                }
            });
        }
        {
            let weak = Rc::downgrade(&inner);
            inner.lock.connect_failed(move |_| {
                eprintln!("laishell: could not lock the session (is another locker running?)");
                if let Some(inner) = weak.upgrade() {
                    LockScreen { inner }.end_session();
                }
            });
        }

        Self { inner }
    }

    pub fn is_locked(&self) -> bool {
        self.inner.session.borrow().is_some()
    }

    /// Calls `f` whenever a real session lock starts (after `ext-session-lock-v1` takes hold).
    pub fn connect_started<F: Fn() + 'static>(&self, f: F) {
        self.inner.started.borrow_mut().push(Rc::new(f));
    }

    /// Calls `f` whenever a lock (or preview) ends: unlocked, or locking failed.
    pub fn connect_finished<F: Fn() + 'static>(&self, f: F) {
        self.inner.finished.borrow_mut().push(Rc::new(f));
    }

    /// Locks every monitor. Does nothing if already locked.
    pub fn lock(&self, config: &Config) {
        if self.is_locked() || self.inner.lock.is_locked() {
            return;
        }
        if !gtk4_session_lock::is_supported() {
            eprintln!("laishell: the compositor does not support ext-session-lock-v1");
            return;
        }
        self.begin_session(config, None);
        if !self.inner.lock.lock() {
            self.end_session();
            return;
        }
        let callbacks = self.inner.started.borrow().clone();
        for cb in callbacks {
            cb();
        }
        self.start_fingerprint();
    }

    /// Shows the lockscreen without locking (layer-shell windows), on `monitor` or on every
    /// monitor. Esc on an empty field, the password or a fingerprint closes it.
    pub fn preview(&self, config: &Config, monitor: Option<&str>) {
        if self.is_locked() {
            return;
        }
        let Some(display) = gdk::Display::default() else {
            return;
        };
        let monitors: Vec<gdk::Monitor> = {
            let list = display.monitors();
            (0..list.n_items())
                .filter_map(|i| list.item(i).and_downcast::<gdk::Monitor>())
                .filter(|m| monitor.is_none_or(|want| m.connector().is_some_and(|c| c == want)))
                .collect()
        };
        if monitors.is_empty() {
            eprintln!("laishell: no such monitor for the preview");
            return;
        }
        self.begin_session(config, Some(Vec::new()));
        // With a single preview monitor, that one gets the password field.
        if let (Some(s), [only]) = (
            self.inner.session.borrow_mut().as_mut(),
            monitors.as_slice(),
        ) {
            s.primary = only.connector().map(|c| c.to_string());
        }

        let mut windows = Vec::new();
        for monitor in &monitors {
            let Some(window) = self.build_window(monitor) else {
                continue;
            };
            let connector = monitor
                .connector()
                .map(|c| c.to_string())
                .unwrap_or_default();
            let has_input = self
                .inner
                .session
                .borrow()
                .as_ref()
                .is_some_and(|s| s.primary.as_deref().is_none_or(|p| p == connector));
            window.init_layer_shell();
            window.set_namespace(Some("laishell-lock-preview"));
            window.set_layer(Layer::Overlay);
            window.set_monitor(Some(monitor));
            for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
                window.set_anchor(edge, true);
            }
            window.set_exclusive_zone(-1);
            window.set_keyboard_mode(if has_input && windows.is_empty() {
                KeyboardMode::Exclusive
            } else {
                KeyboardMode::None
            });
            window.present();
            windows.push(window);
        }
        if let Some(s) = self.inner.session.borrow_mut().as_mut() {
            s.preview = Some(windows);
        }
        self.start_fingerprint();
    }

    fn begin_session(&self, config: &Config, preview: Option<Vec<gtk4::Window>>) {
        let state = RuntimeState::load();
        let theme_name = state.active_theme.as_deref().unwrap_or(&config.theme);
        let theme = theme::resolve_theme(config, theme_name);
        // Settings changed in the overlay (`l`) win over config.yaml.
        let mut config = config.clone();
        config.lock = config.effective_lock(&state);
        let config = &config;
        self.inner
            .css
            .load_from_string(&theme::lock_override_css(&config.lock, &theme));
        if let Some(display) = gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &display,
                &self.inner.css,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
            );
        }

        let connectors = monitor_connectors();
        let (backgrounds, screenshots) = collect_backgrounds(config, &state, &connectors);
        let primary = Some(config.lock.primary_monitor.trim())
            .filter(|p| !p.is_empty() && connectors.iter().any(|c| c == p))
            .map(str::to_string);

        self.inner.generation.set(self.inner.generation.get() + 1);
        // Spot a PAM service that can't work before anything is typed, so a good password is
        // never reported as wrong.
        let pam_error = pam::service_problem(&config.lock.pam_service);
        if let Some(problem) = &pam_error {
            eprintln!("laishell: password unlock unavailable: {problem}");
        }
        *self.inner.session.borrow_mut() = Some(Session {
            config: config.clone(),
            theme,
            user: pam::current_user(),
            locked_at: Instant::now(),
            backgrounds,
            primary,
            inputs: Vec::new(),
            checking: false,
            failed: false,
            attempts: 0,
            pam_error,
            fp_message: None,
            fp_ready: false,
            fingerprint: None,
            screenshots,
            preview,
        });
    }

    fn start_fingerprint(&self) {
        let user = {
            let guard = self.inner.session.borrow();
            let Some(s) = guard.as_ref() else { return };
            if !s.config.lock.fingerprint.enabled {
                return;
            }
            s.user.clone()
        };
        let generation = self.inner.generation.get();
        let screen = self.clone();
        glib::MainContext::default().spawn_local(async move {
            let weak = Rc::downgrade(&screen.inner);
            let started = Fingerprint::start(&user, move |ev| {
                if let Some(inner) = weak.upgrade() {
                    let screen = LockScreen { inner };
                    if screen.inner.generation.get() == generation {
                        screen.on_fingerprint(ev);
                    }
                }
            })
            .await;
            match started {
                Ok(fp) => {
                    let mut guard = screen.inner.session.borrow_mut();
                    match guard.as_mut() {
                        Some(s) if screen.inner.generation.get() == generation => {
                            s.fingerprint = Some(fp)
                        }
                        // Unlocked while fprintd was starting up.
                        _ => fp.stop(),
                    }
                }
                Err(e) => eprintln!("laishell: fingerprint unlock unavailable: {e}"),
            }
        });
    }

    fn on_fingerprint(&self, ev: FpEvent) {
        let message = {
            let mut guard = self.inner.session.borrow_mut();
            let Some(s) = guard.as_mut() else { return };
            let fail_text = s.config.lock.fingerprint.fail_text.clone();
            match ev {
                FpEvent::Matched => None,
                FpEvent::Ready => {
                    s.fp_ready = true;
                    Some(None)
                }
                FpEvent::NoMatch => Some(Some((fail_text, "lock-status-fail"))),
                FpEvent::Retry(text) => Some(Some((text, "lock-status-warn"))),
                FpEvent::Unavailable(e) => {
                    eprintln!("laishell: fingerprint: {e}");
                    s.fp_ready = false;
                    Some(None)
                }
            }
        };
        let Some(message) = message else {
            // A finger matched.
            self.unlock();
            return;
        };
        if let Some((text, class)) = message {
            let now = Instant::now();
            if let Some(s) = self.inner.session.borrow_mut().as_mut() {
                s.fp_message = Some((text, class, now));
            }
            let weak = Rc::downgrade(&self.inner);
            glib::timeout_add_local_once(Duration::from_millis(2500), move || {
                let Some(inner) = weak.upgrade() else { return };
                let screen = LockScreen { inner };
                let expired = match screen.inner.session.borrow_mut().as_mut() {
                    Some(s) if s.fp_message.as_ref().is_some_and(|m| m.2 == now) => {
                        s.fp_message = None;
                        true
                    }
                    _ => false,
                };
                if expired {
                    screen.refresh_status();
                }
            });
        }
        self.refresh_status();
    }

    fn end_session(&self) {
        let Some(session) = self.inner.session.borrow_mut().take() else {
            return;
        };
        if let Some(fp) = &session.fingerprint {
            fp.stop();
        }
        for shot in &session.screenshots {
            let _ = std::fs::remove_file(shot);
        }
        for window in session.preview.iter().flatten() {
            window.close();
        }
        let callbacks: Vec<_> = self.inner.finished.borrow().clone();
        for f in callbacks {
            f();
        }
    }

    fn unlock(&self) {
        let preview = self
            .inner
            .session
            .borrow()
            .as_ref()
            .is_some_and(|s| s.preview.is_some());
        if preview {
            self.end_session();
        } else {
            self.inner.lock.unlock();
        }
    }

    fn build_window(&self, monitor: &gdk::Monitor) -> Option<gtk4::Window> {
        let session_ref = self.inner.session.borrow();
        let session = session_ref.as_ref()?;
        let cfg = &session.config.lock;
        let connector = monitor
            .connector()
            .map(|c| c.to_string())
            .unwrap_or_default();
        let has_input = session.primary.as_deref().is_none_or(|p| p == connector);

        let window = gtk4::Window::new();
        window.set_decorated(false);
        window.add_css_class("lock-window");

        let root = gtk4::Overlay::new();
        root.add_css_class("lock-root");
        if cfg.fade_in_ms > 0 && crate::system::power::animations_enabled() {
            root.add_css_class("lock-fade-in");
        }

        // Background: image (blurred once into a texture when the window is realized) or the
        // plain theme colour.
        let bg_box = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        bg_box.add_css_class("lock-bg-color");
        bg_box.set_hexpand(true);
        bg_box.set_vexpand(true);
        if let Some(path) = session.backgrounds.get(&connector) {
            match gdk::Texture::from_filename(path) {
                Ok(texture) => {
                    let picture = gtk4::Picture::new();
                    picture.set_content_fit(gtk4::ContentFit::Cover);
                    picture.set_can_shrink(true);
                    picture.set_hexpand(true);
                    picture.set_vexpand(true);
                    bg_box.append(&picture);

                    let lock_cfg = cfg.clone();
                    let logical_width = monitor.geometry().width();
                    let pic = picture.clone();
                    window.connect_realize(move |window| {
                        let processed = window
                            .renderer()
                            .and_then(|r| {
                                process_background(&r, &texture, logical_width, &lock_cfg)
                            })
                            .unwrap_or_else(|| texture.clone());
                        pic.set_paintable(Some(&processed));
                    });
                }
                Err(e) => eprintln!("laishell: lock background {}: {e}", path.display()),
            }
        }
        root.set_child(Some(&bg_box));

        let dim = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        dim.add_css_class("lock-dim");
        dim.set_can_target(false);
        root.add_overlay(&dim);

        let placements: Rc<RefCell<Vec<(gtk4::Widget, Placement)>>> =
            Rc::new(RefCell::new(Vec::new()));

        for label_cfg in &cfg.labels {
            if label_cfg.primary_only && !has_input {
                continue;
            }
            let label = build_label(label_cfg, session);
            root.add_overlay(&label);
            placements.borrow_mut().push((
                label.upcast(),
                Placement {
                    halign: label_cfg.halign,
                    valign: label_cfg.valign,
                    x: label_cfg.x,
                    y: label_cfg.y,
                },
            ));
        }

        let mut input = None;
        if has_input {
            let (input_box, widgets) = self.build_input(session);
            root.add_overlay(&input_box);
            placements.borrow_mut().push((
                input_box.upcast(),
                Placement {
                    halign: cfg.input.halign,
                    valign: cfg.input.valign,
                    x: cfg.input.x,
                    y: cfg.input.y,
                },
            ));
            input = Some(widgets);
        }

        {
            let placements = Rc::clone(&placements);
            root.connect_get_child_position(move |overlay, child| {
                let list = placements.borrow();
                let (_, place) = list.iter().find(|(w, _)| w == child)?;
                Some(place.rect(overlay, child))
            });
        }

        // Grace period: any key or click unlocks right after locking.
        if cfg.grace > 0 {
            let grace = u64::from(cfg.grace);
            let locked_at = session.locked_at;
            let keys = gtk4::EventControllerKey::new();
            keys.set_propagation_phase(gtk4::PropagationPhase::Capture);
            let screen = self.clone();
            keys.connect_key_pressed(move |_, _, _, _| {
                if locked_at.elapsed().as_secs() < grace {
                    screen.unlock();
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
            window.add_controller(keys);

            let click = gtk4::GestureClick::new();
            let screen = self.clone();
            click.connect_pressed(move |_, _, _, _| {
                if locked_at.elapsed().as_secs() < grace {
                    screen.unlock();
                }
            });
            window.add_controller(click);
        }

        window.set_child(Some(&root));
        drop(session_ref);

        if let Some(widgets) = input {
            let entry = widgets.entry.upgrade();
            if let Some(session) = self.inner.session.borrow_mut().as_mut() {
                session.inputs.push(widgets);
            }
            if let Some(e) = entry {
                window.connect_map(move |_| {
                    e.grab_focus();
                });
            }
            self.refresh_status();
        }

        Some(window)
    }

    /// The password field: a gradient ring around a filled pill showing one dot per typed
    /// character (the text itself is never drawn), the placeholder, and a status line below.
    fn build_input(&self, session: &Session) -> (gtk4::Box, InputWidgets) {
        let cfg = &session.config.lock.input;
        let theme = &session.theme;

        let input_box = gtk4::Box::new(gtk4::Orientation::Vertical, 6);
        input_box.add_css_class("lock-input-box");
        // Same height above as the status line below, so the ring sits exactly at `y`.
        let spacer = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        spacer.set_size_request(-1, 20);
        input_box.append(&spacer);

        let ring = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        ring.add_css_class("lock-input-ring");
        ring.set_halign(gtk4::Align::Center);
        ring.set_size_request(cfg.width.max(40), cfg.height.max(20));

        let field = gtk4::Overlay::new();
        field.add_css_class("lock-input-field");
        field.set_hexpand(true);
        field.set_vexpand(true);
        field.set_overflow(gtk4::Overflow::Hidden);

        let entry = gtk4::PasswordEntry::new();
        entry.add_css_class("lock-input-entry");
        entry.set_show_peek_icon(false);
        entry.set_hexpand(true);
        entry.set_vexpand(true);
        field.set_child(Some(&entry));

        let dots = gtk4::DrawingArea::new();
        dots.set_can_target(false);
        {
            let weak_entry = entry.downgrade();
            let color = parse_rgba(&resolve_color(&cfg.font_color, theme));
            let (size, spacing) = (cfg.dots_size.clamp(0.05, 1.0), cfg.dots_spacing.max(0.0));
            dots.set_draw_func(move |_, cr, w, h| {
                let Some(entry) = weak_entry.upgrade() else {
                    return;
                };
                let count = entry.text().chars().count();
                if count == 0 {
                    return;
                }
                let (w, h) = (f64::from(w), f64::from(h));
                let d = (h * size).max(2.0);
                let gap = d * spacing;
                let room = (w - h * 0.6).max(d);
                let fit = ((room + gap) / (d + gap)).floor().max(1.0) as usize;
                let n = count.min(fit);
                let total = n as f64 * d + (n.saturating_sub(1)) as f64 * gap;
                let mut x = (w - total) / 2.0 + d / 2.0;
                cr.set_source_rgba(
                    f64::from(color.red()),
                    f64::from(color.green()),
                    f64::from(color.blue()),
                    f64::from(color.alpha()),
                );
                for _ in 0..n {
                    cr.arc(x, h / 2.0, d / 2.0, 0.0, std::f64::consts::TAU);
                    let _ = cr.fill();
                    x += d + gap;
                }
            });
        }
        field.add_overlay(&dots);

        let placeholder = gtk4::Label::new(None);
        placeholder.add_css_class("lock-placeholder");
        placeholder.set_can_target(false);
        placeholder.set_ellipsize(pango::EllipsizeMode::End);
        placeholder.set_halign(gtk4::Align::Center);
        placeholder.set_valign(gtk4::Align::Center);
        placeholder.set_margin_start(12);
        placeholder.set_margin_end(12);
        field.add_overlay(&placeholder);

        ring.append(&field);
        input_box.append(&ring);

        let status = gtk4::Label::new(None);
        status.add_css_class("lock-status");
        status.set_halign(gtk4::Align::Center);
        status.set_size_request(-1, 20);
        // Long messages (e.g. "No PAM service: laishell") must not widen the field.
        status.set_ellipsize(pango::EllipsizeMode::End);
        status.set_max_width_chars(34);
        input_box.append(&status);

        {
            let screen = self.clone();
            entry.connect_activate(move |entry| screen.submit(entry));
        }
        {
            // Esc clears the field (and closes a preview when it is already empty).
            let keys = gtk4::EventControllerKey::new();
            keys.set_propagation_phase(gtk4::PropagationPhase::Capture);
            let e = entry.clone();
            let screen = self.clone();
            keys.connect_key_pressed(move |_, key, _, _| {
                if key != gdk::Key::Escape {
                    return glib::Propagation::Proceed;
                }
                let preview = screen
                    .inner
                    .session
                    .borrow()
                    .as_ref()
                    .is_some_and(|s| s.preview.is_some());
                if e.text().is_empty() && preview {
                    screen.unlock();
                } else {
                    e.set_text("");
                }
                glib::Propagation::Stop
            });
            entry.add_controller(keys);
        }
        {
            let screen = self.clone();
            let d = dots.downgrade();
            entry.connect_changed(move |_| {
                if let Some(d) = d.upgrade() {
                    d.queue_draw();
                }
                if let Some(s) = screen.inner.session.borrow_mut().as_mut() {
                    s.failed = false;
                }
                // Placeholder visibility and ring colour follow the text.
                screen.refresh_status();
            });
        }
        if cfg.show_caps_lock {
            if let Some(keyboard) = gdk::Display::default()
                .and_then(|d| d.default_seat())
                .and_then(|s| s.keyboard())
            {
                let weak = Rc::downgrade(&self.inner);
                let status_weak = status.downgrade();
                keyboard.connect_caps_lock_state_notify(move |_| {
                    if status_weak.upgrade().is_none() {
                        return;
                    }
                    if let Some(inner) = weak.upgrade() {
                        LockScreen { inner }.refresh_status();
                    }
                });
            }
        }

        let widgets = InputWidgets {
            entry: entry.downgrade(),
            ring: ring.downgrade(),
            dots: dots.downgrade(),
            placeholder: placeholder.downgrade(),
            status: status.downgrade(),
        };
        (input_box, widgets)
    }

    fn submit(&self, entry: &gtk4::PasswordEntry) {
        let password = entry.text().to_string();
        let (service, user) = {
            let mut guard = self.inner.session.borrow_mut();
            let Some(session) = guard.as_mut() else {
                return;
            };
            if session.checking || password.is_empty() {
                return;
            }
            session.checking = true;
            (
                session.config.lock.pam_service.clone(),
                session.user.clone(),
            )
        };
        self.refresh_status();

        let generation = self.inner.generation.get();
        let (tx, rx) = async_channel::bounded::<Result<(), pam::PamError>>(1);
        std::thread::spawn(move || {
            let _ = tx.send_blocking(pam::authenticate(&service, &user, &password));
        });

        let screen = self.clone();
        glib::MainContext::default().spawn_local(async move {
            let Ok(result) = rx.recv().await else {
                return;
            };
            if screen.inner.generation.get() != generation {
                return;
            }
            match result {
                Ok(()) => screen.unlock(),
                Err(pam::PamError::Setup(problem)) => {
                    // Not a wrong password: PAM can't run at all. Say so and keep the field usable
                    // (the fingerprint, or a fixed pam_service, still unlocks).
                    eprintln!("laishell: password unlock unavailable: {problem}");
                    let mut guard = screen.inner.session.borrow_mut();
                    let Some(session) = guard.as_mut() else {
                        return;
                    };
                    session.checking = false;
                    session.failed = false;
                    session.pam_error = Some(problem);
                    drop(guard);
                    screen.refresh_status();
                }
                Err(pam::PamError::Rejected(err)) => {
                    eprintln!("laishell: unlock failed: {err}");
                    let rings = {
                        let mut guard = screen.inner.session.borrow_mut();
                        let Some(session) = guard.as_mut() else {
                            return;
                        };
                        session.checking = false;
                        session.attempts += 1;
                        session
                            .inputs
                            .iter()
                            .filter_map(|i| Some((i.entry.upgrade()?, i.ring.upgrade()?)))
                            .collect::<Vec<_>>()
                    };
                    for (entry, ring) in &rings {
                        entry.set_text("");
                        ring.add_css_class("lock-input-shake");
                        let r = ring.downgrade();
                        glib::timeout_add_local_once(Duration::from_millis(450), move || {
                            if let Some(r) = r.upgrade() {
                                r.remove_css_class("lock-input-shake");
                            }
                        });
                    }
                    // Clearing the fields fires `changed`, so mark the failure afterwards.
                    if let Some(s) = screen.inner.session.borrow_mut().as_mut() {
                        s.failed = true;
                    }
                    screen.refresh_status();
                }
            }
        });
    }

    /// Updates every password field: ring colour (checking / failed / caps lock), the
    /// placeholder (or the failure text), and the line under the field.
    fn refresh_status(&self) {
        let guard = self.inner.session.borrow();
        let Some(session) = guard.as_ref() else {
            return;
        };
        let input_cfg = &session.config.lock.input;
        let caps = input_cfg.show_caps_lock
            && gdk::Display::default()
                .and_then(|d| d.default_seat())
                .and_then(|s| s.keyboard())
                .is_some_and(|k| k.is_caps_locked());

        let ring_state = if session.checking {
            "lock-ring-check"
        } else if session.failed {
            "lock-ring-fail"
        } else if caps {
            "lock-ring-caps"
        } else {
            ""
        };

        let (placeholder, placeholder_fail) = if session.failed {
            let text = if session.attempts > 1 {
                format!("{} ({})", input_cfg.fail_text, session.attempts)
            } else {
                input_cfg.fail_text.clone()
            };
            (text, true)
        } else {
            (input_cfg.placeholder.clone(), false)
        };

        let (status, status_class) = if let Some(problem) = &session.pam_error {
            (problem.clone(), "lock-status-warn")
        } else if caps {
            ("Caps Lock is on".to_string(), "lock-status-warn")
        } else if let Some((text, class, _)) = &session.fp_message {
            (text.clone(), *class)
        } else if session.fp_ready && !session.config.lock.fingerprint.ready_text.is_empty() {
            (
                session.config.lock.fingerprint.ready_text.clone(),
                "lock-status-info",
            )
        } else {
            (String::new(), "lock-status-info")
        };

        for input in &session.inputs {
            if let Some(ring) = input.ring.upgrade() {
                for c in ["lock-ring-check", "lock-ring-fail", "lock-ring-caps"] {
                    if c != ring_state {
                        ring.remove_css_class(c);
                    }
                }
                if !ring_state.is_empty() {
                    ring.add_css_class(ring_state);
                }
            }
            let empty = input.entry.upgrade().is_none_or(|e| e.text().is_empty());
            if let Some(label) = input.placeholder.upgrade() {
                set_markup_or_text(&label, &placeholder);
                label.set_visible(empty);
                if placeholder_fail {
                    label.add_css_class("lock-placeholder-fail");
                } else {
                    label.remove_css_class("lock-placeholder-fail");
                }
            }
            if let Some(dots) = input.dots.upgrade() {
                dots.queue_draw();
            }
            if let Some(label) = input.status.upgrade() {
                label.set_text(&status);
                for c in ["lock-status-info", "lock-status-fail", "lock-status-warn"] {
                    label.remove_css_class(c);
                }
                label.add_css_class(status_class);
            }
        }
    }
}

/// Blurs and colour-grades the background once, on the GPU, into a new texture. The image is
/// drawn slightly larger than the screen so the blur doesn't darken the edges.
fn process_background(
    renderer: &gsk::Renderer,
    texture: &gdk::Texture,
    logical_width: i32,
    cfg: &LockConfig,
) -> Option<gdk::Texture> {
    let neutral = (cfg.brightness - 1.0).abs() < 1e-3
        && (cfg.contrast - 1.0).abs() < 1e-3
        && (cfg.vibrancy - 1.0).abs() < 1e-3;
    if cfg.blur == 0 && neutral {
        return None;
    }
    let (tw, th) = (texture.width() as f32, texture.height() as f32);
    // Blurred output loses nothing at half resolution, and is four times cheaper.
    let scale = if cfg.blur >= 4 { 0.5 } else { 1.0 };
    let (w, h) = ((tw * scale).round(), (th * scale).round());
    let px_per_logical = tw / logical_width.max(1) as f32;
    // Same meaning as CSS `blur(Npx)`: N is the standard deviation in logical pixels.
    let radius = 2.0 * cfg.blur.min(100) as f32 * px_per_logical * scale;
    let pad = radius * 1.5;

    let bounds = graphene::Rect::new(0.0, 0.0, w, h);
    let snapshot = gtk4::Snapshot::new();
    snapshot.push_clip(&bounds);
    if !neutral {
        let (matrix, offset) = color_grade(cfg.brightness, cfg.contrast, cfg.vibrancy);
        snapshot.push_color_matrix(&matrix, &offset);
    }
    if radius > 0.0 {
        snapshot.push_blur(f64::from(radius));
    }
    snapshot.append_texture(
        texture,
        &graphene::Rect::new(-pad, -pad, w + 2.0 * pad, h + 2.0 * pad),
    );
    if radius > 0.0 {
        snapshot.pop();
    }
    if !neutral {
        snapshot.pop();
    }
    snapshot.pop();
    let node = snapshot.to_node()?;
    Some(renderer.render_texture(&node, Some(&bounds)))
}

/// Colour matrix for saturation `s`, then contrast `c`, then brightness `b` (rows are input
/// channels, as GTK's own CSS filters lay them out).
fn color_grade(b: f64, c: f64, s: f64) -> (graphene::Matrix, graphene::Vec4) {
    let (b, c, s) = (b.max(0.0) as f32, c.max(0.0) as f32, s.max(0.0) as f32);
    let k = b * c;
    let (lr, lg, lb) = (0.213_f32, 0.715_f32, 0.072_f32);
    let m = [
        (lr + (1.0 - lr) * s) * k,
        (lr - lr * s) * k,
        (lr - lr * s) * k,
        0.0,
        (lg - lg * s) * k,
        (lg + (1.0 - lg) * s) * k,
        (lg - lg * s) * k,
        0.0,
        (lb - lb * s) * k,
        (lb - lb * s) * k,
        (lb + (1.0 - lb) * s) * k,
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
    ];
    let o = b * 0.5 * (1.0 - c);
    (
        graphene::Matrix::from_float(m),
        graphene::Vec4::new(o, o, o, 0.0),
    )
}

fn parse_rgba(color: &str) -> gdk::RGBA {
    gdk::RGBA::parse(color).unwrap_or(gdk::RGBA::WHITE)
}

fn set_markup_or_text(label: &gtk4::Label, text: &str) {
    if pango::parse_markup(text, '\0').is_ok() {
        label.set_markup(text);
    } else {
        label.set_text(text);
    }
}

/// Anchor + offset of one overlay child, in hyprlock's coordinates (positive `y` is up).
#[derive(Clone, Copy)]
struct Placement {
    halign: LockAlign,
    valign: LockAlign,
    x: i32,
    y: i32,
}

impl Placement {
    fn rect(&self, overlay: &gtk4::Overlay, child: &gtk4::Widget) -> gdk::Rectangle {
        let (w, h) = (overlay.width(), overlay.height());
        let (_, natural) = child.preferred_size();
        let cw = natural.width().min(w.max(1));
        let ch = natural.height().min(h.max(1));
        let x = match self.halign {
            LockAlign::Start => self.x,
            LockAlign::Center => (w - cw) / 2 + self.x,
            LockAlign::End => w - cw + self.x,
        };
        let y = match self.valign {
            LockAlign::Start => -self.y,
            LockAlign::Center => (h - ch) / 2 - self.y,
            LockAlign::End => h - ch - self.y,
        };
        gdk::Rectangle::new(x, y, cw, ch)
    }
}

fn build_label(cfg: &LockLabel, session: &Session) -> gtk4::Label {
    let label = gtk4::Label::new(None);
    label.add_css_class("lock-label");
    label.set_justify(gtk4::Justification::Center);

    let family = if cfg.font_family.trim().is_empty() {
        session.config.font_family.as_str()
    } else {
        cfg.font_family.trim()
    };

    let render = {
        let text = cfg.text.clone();
        let color = resolve_color(&cfg.color, &session.theme);
        let theme = session.theme.clone();
        let user = session.user.clone();
        let time_format = session.config.lock.time_format.clone();
        let date_format = session.config.lock.date_format.clone();
        let family = family.to_string();
        let size = cfg.font_size;
        let word_spacing = cfg.word_spacing;
        move |label: &gtk4::Label| {
            let body = expand_text(&text, &theme, &user, &time_format, &date_format);
            let markup = format!("<span foreground=\"{color}\">{body}</span>");
            // Parse here rather than with `set_markup`, because the word gaps are added as
            // attributes over the parsed text (the spaces of the markup itself don't count).
            let (attrs, plain) = match pango::parse_markup(&markup, '\0') {
                Ok((attrs, plain, _)) => (attrs, plain.to_string()),
                // Invalid markup in the config: show it as plain text rather than nothing.
                Err(_) => (pango::AttrList::new(), body.clone()),
            };
            insert_font(&attrs, &family, size);
            if word_spacing > 0.0 {
                let gap = f64::from(size.max(1)) * word_spacing * f64::from(pango::SCALE);
                for (start, end) in word_gaps(&plain) {
                    let mut shape = pango::AttrShape::new(
                        &pango::Rectangle::new(0, 0, 0, 0),
                        &pango::Rectangle::new(0, 0, gap.round() as i32, 0),
                    );
                    shape.set_start_index(start as u32);
                    shape.set_end_index(end as u32);
                    attrs.insert(shape);
                }
            }
            label.set_text(&plain);
            label.set_attributes(Some(&attrs));
        }
    };
    render(&label);

    if cfg.update > 0 {
        let weak = label.downgrade();
        glib::timeout_add_seconds_local(cfg.update, move || match weak.upgrade() {
            Some(label) => {
                render(&label);
                glib::ControlFlow::Continue
            }
            None => glib::ControlFlow::Break,
        });
    }
    label
}

/// Byte ranges of the word gaps in `text`, so each one can be drawn narrower than the font's
/// own space (a monospaced space is a full cell, which makes display text read as two blocks).
fn word_gaps(text: &str) -> Vec<(usize, usize)> {
    text.match_indices(' ').map(|(i, _)| (i, i + 1)).collect()
}

/// Sets `family` (which may carry weight / style words) at `size` pixels on `attrs`.
fn insert_font(attrs: &pango::AttrList, family: &str, size: u32) {
    let mut desc = pango::FontDescription::from_string(family);
    desc.set_absolute_size(f64::from(size.max(1)) * f64::from(pango::SCALE));
    attrs.insert(pango::AttrFontDesc::new(&desc));
}

/// Fills `{user}`, `{time}`, `{date}` and theme colour placeholders.
fn expand_text(
    text: &str,
    theme: &NamedTheme,
    user: &str,
    time_format: &str,
    date_format: &str,
) -> String {
    let now = chrono::Local::now();
    let p = &theme.palette;
    text.replace("{user}", &glib::markup_escape_text(user))
        .replace("{time}", &now.format(time_format).to_string())
        .replace("{date}", &now.format(date_format).to_string())
        .replace("{fg_muted}", &p.fg_muted)
        .replace("{fg}", &p.fg)
        .replace("{accent2}", &p.accent2)
        .replace("{accent}", &p.accent)
        .replace("{success}", &p.success)
        .replace("{warning}", &p.warning)
        .replace("{danger}", &p.danger)
}

/// Theme colour name (`fg`, `accent`, …) → hex; anything else is used as given.
pub fn resolve_color(name: &str, theme: &NamedTheme) -> String {
    let p = &theme.palette;
    match name.trim() {
        "" | "fg" => p.fg.clone(),
        "fg_muted" => p.fg_muted.clone(),
        "bg" => p.bg.clone(),
        "bg_alt" => p.bg_alt.clone(),
        "surface" => p.surface.clone(),
        "border" => p.border.clone(),
        "accent" => p.accent.clone(),
        "accent2" => p.accent2.clone(),
        "success" => p.success.clone(),
        "warning" => p.warning.clone(),
        "danger" => p.danger.clone(),
        other => other.to_string(),
    }
}

fn monitor_connectors() -> Vec<String> {
    let Some(display) = gdk::Display::default() else {
        return Vec::new();
    };
    let monitors = display.monitors();
    (0..monitors.n_items())
        .filter_map(|i| monitors.item(i).and_downcast::<gdk::Monitor>())
        .filter_map(|m| m.connector().map(|c| c.to_string()))
        .collect()
}

/// Picks the background image for each monitor. Returns `(per-connector image, files to delete
/// on unlock)`.
fn collect_backgrounds(
    config: &Config,
    state: &RuntimeState,
    connectors: &[String],
) -> (HashMap<String, PathBuf>, Vec<PathBuf>) {
    let mut images = HashMap::new();
    let mut temp = Vec::new();
    let mut mode = config.lock.background;

    if mode == LockBackground::Screenshot {
        // `grim` blocks waiting for a compositor frame, which never arrives on a DPMS-off or
        // disabled output (e.g. locking before sleep after the screen already turned off).
        // Skip powered-off outputs and cap wait time so locking can never wedge the daemon.
        let powered_off: HashSet<String> = hyprland::list_monitors()
            .into_iter()
            .filter(|m| !m.dpms_status || m.disabled)
            .map(|m| m.name)
            .collect();
        let dir = cache_dir();
        let _ = std::fs::create_dir_all(&dir);
        let mut children: Vec<_> = connectors
            .iter()
            .filter(|c| !powered_off.contains(c.as_str()))
            .filter_map(|c| {
                let path = dir.join(format!("lock-{c}.png"));
                Command::new("grim")
                    .args(["-o", c, "-l", "0"])
                    .arg(&path)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .ok()
                    .map(|child| (c.clone(), path, child))
            })
            .collect();
        wait_for_screenshots(
            &mut children,
            Instant::now() + Duration::from_millis(1500),
            &mut images,
            &mut temp,
        );
        if images.len() < connectors.len() {
            mode = LockBackground::Wallpaper;
        }
    }

    let single = match mode {
        LockBackground::Wallpaper => state.active_wallpaper.as_ref().and_then(|id| {
            wallpaper::discover_wallpapers(&config.wallpaper)
                .into_iter()
                .find(|w| &w.id == id)
                .and_then(|w| w.static_path)
        }),
        LockBackground::Image => {
            Some(expand_tilde(config.lock.background_image.trim())).filter(|p| p.is_file())
        }
        _ => None,
    };
    if let Some(path) = single {
        for c in connectors {
            images.entry(c.clone()).or_insert_with(|| path.clone());
        }
    }

    (images, temp)
}

fn wait_for_screenshots(
    children: &mut [(String, PathBuf, std::process::Child)],
    deadline: Instant,
    images: &mut HashMap<String, PathBuf>,
    temp: &mut Vec<PathBuf>,
) {
    let mut done = vec![false; children.len()];
    let mut remaining = children.len();
    while remaining > 0 {
        for (i, (connector, path, child)) in children.iter_mut().enumerate() {
            if done[i] {
                continue;
            }
            match child.try_wait() {
                Ok(Some(status)) => {
                    done[i] = true;
                    remaining -= 1;
                    if status.success() && path.exists() {
                        images.insert(connector.clone(), path.clone());
                    }
                    temp.push(path.clone());
                }
                Ok(None) => {}
                Err(_) => {
                    done[i] = true;
                    remaining -= 1;
                    temp.push(path.clone());
                }
            }
        }
        if remaining == 0 || Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    for (i, (connector, path, child)) in children.iter_mut().enumerate() {
        if !done[i] {
            eprintln!("laishell: screenshot timed out on {connector}; falling back to wallpaper");
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(path);
        }
    }
}

/// `laishell lock` without a running daemon: lock (or preview), wait until it ends, exit.
pub fn run_standalone(config: Config, preview: Option<Option<String>>) -> Result<(), String> {
    let app = gtk4::Application::builder()
        .application_id("dev.laios.laishell.lock")
        .flags(gtk4::gio::ApplicationFlags::NON_UNIQUE)
        .build();

    app.connect_activate(move |app| {
        let state = RuntimeState::load();
        let theme_name = state.active_theme.as_deref().unwrap_or(&config.theme);
        let resolved = theme::resolve_theme(&config, theme_name);
        let css = gtk4::CssProvider::new();
        css.load_from_string(&theme::generate_css(&config, &resolved));
        if let Some(display) = gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &display,
                &css,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }

        let hold = Rc::new(RefCell::new(Some(app.hold())));
        let screen = LockScreen::new();
        {
            let hold = Rc::clone(&hold);
            screen.connect_finished(move || {
                hold.borrow_mut().take();
            });
        }
        match &preview {
            Some(monitor) => screen.preview(&config, monitor.as_deref()),
            None => screen.lock(&config),
        }
        if !screen.is_locked() {
            hold.borrow_mut().take();
        }
        // Keep the lock alive for the app's lifetime.
        std::mem::forget(screen);
    });

    let empty_args: Vec<String> = Vec::new();
    app.run_with_args(&empty_args);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_placeholders_and_escapes_user() {
        let theme = theme::resolve_theme(&Config::default(), "laios");
        let out = expand_text(
            "Hi, <span foreground=\"{accent}\">{user}</span>",
            &theme,
            "a<b",
            "%H",
            "%d",
        );
        assert_eq!(
            out,
            format!(
                "Hi, <span foreground=\"{}\">a&lt;b</span>",
                theme.palette.accent
            )
        );
    }

    #[test]
    fn resolves_palette_names_and_passes_hex_through() {
        let theme = theme::resolve_theme(&Config::default(), "laios");
        assert_eq!(resolve_color("accent", &theme), theme.palette.accent);
        assert_eq!(resolve_color("#123456", &theme), "#123456");
    }

    #[test]
    fn finds_every_word_gap() {
        assert_eq!(word_gaps("Fuck off!"), vec![(4, 5)]);
        assert_eq!(word_gaps("a b c"), vec![(1, 2), (3, 4)]);
        assert_eq!(word_gaps("{time}"), Vec::new());
        assert_eq!(word_gaps(""), Vec::new());
    }

    #[test]
    fn word_gaps_point_at_utf8_bytes() {
        // Pango attributes count bytes, so a multi-byte word must not shift the range.
        let text = "héllo wörld";
        let (start, end) = word_gaps(text)[0];
        assert_eq!(&text[start..end], " ");
    }

    #[test]
    fn screenshot_wait_kills_hung_process_at_deadline() {
        let dir = std::env::temp_dir();
        let ok_path = dir.join(format!("laishell-test-ok-{}.png", std::process::id()));
        let hang_path = dir.join(format!("laishell-test-hang-{}.png", std::process::id()));
        std::fs::write(&ok_path, b"ok").unwrap();

        let fast = Command::new("true").spawn().unwrap();
        let hung = Command::new("sleep").arg("10").spawn().unwrap();
        let mut children = vec![
            ("eDP-1".to_string(), ok_path.clone(), fast),
            ("DP-1".to_string(), hang_path.clone(), hung),
        ];

        let mut images = HashMap::new();
        let mut temp = Vec::new();
        let start = Instant::now();
        wait_for_screenshots(
            &mut children,
            start + Duration::from_millis(120),
            &mut images,
            &mut temp,
        );

        assert!(start.elapsed() < Duration::from_secs(2));
        assert_eq!(images.get("eDP-1"), Some(&ok_path));
        assert!(!images.contains_key("DP-1"));
        assert!(temp.contains(&ok_path));
        let _ = std::fs::remove_file(&ok_path);
        let _ = std::fs::remove_file(&hang_path);
    }
}
