//! Built-in lockscreen (`laishell lock`).
//!
//! Uses the Wayland `ext-session-lock-v1` protocol (via `gtk4-session-lock`), so the compositor
//! keeps the session locked even if laishell crashes. The password is checked with PAM on a
//! worker thread. Layout follows hyprlock: a background, any number of labels, each with its own
//! font, and a password field, all placed by anchor + pixel offset from `lock:` in config.yaml.

pub mod idle;

use crate::config::{
    cache_dir, expand_tilde, Config, LockAlign, LockBackground, LockLabel, RuntimeState,
};
use crate::system::{pam, wallpaper};
use crate::theme::{self, NamedTheme};
use gtk4::prelude::*;
use gtk4::{gdk, glib, pango};
use gtk4_session_lock::Instance as SessionLock;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::time::Instant;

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
    entries: Vec<glib::WeakRef<gtk4::PasswordEntry>>,
    statuses: Vec<glib::WeakRef<gtk4::Label>>,
    checking: bool,
    failed: bool,
    screenshots: Vec<PathBuf>,
}

struct Inner {
    lock: SessionLock,
    session: RefCell<Option<Session>>,
    /// Bumped on every lock so stale PAM replies are ignored.
    generation: Cell<u64>,
    /// Per-lock CSS for settings the overlay can change (blur, dim).
    css: gtk4::CssProvider,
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

    /// Calls `f` once the session has been unlocked (or locking failed).
    pub fn connect_finished<F: Fn() + 'static>(&self, f: F) {
        let f = Rc::new(f);
        let f2 = Rc::clone(&f);
        self.inner.lock.connect_unlocked(move |_| f());
        self.inner.lock.connect_failed(move |_| f2());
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
        *self.inner.session.borrow_mut() = Some(Session {
            config: config.clone(),
            theme,
            user: pam::current_user(),
            locked_at: Instant::now(),
            backgrounds,
            primary,
            entries: Vec::new(),
            statuses: Vec::new(),
            checking: false,
            failed: false,
            screenshots,
        });

        if !self.inner.lock.lock() {
            self.end_session();
        }
    }

    fn end_session(&self) {
        if let Some(session) = self.inner.session.borrow_mut().take() {
            for shot in session.screenshots {
                let _ = std::fs::remove_file(shot);
            }
        }
    }

    fn unlock(&self) {
        self.inner.lock.unlock();
    }

    fn build_window(&self, monitor: &gdk::Monitor) -> Option<gtk4::Window> {
        let session_ref = self.inner.session.borrow();
        let session = session_ref.as_ref()?;
        let cfg = &session.config.lock;
        let connector = monitor.connector().map(|c| c.to_string()).unwrap_or_default();
        let has_input = session.primary.as_deref().is_none_or(|p| p == connector);

        let window = gtk4::Window::new();
        window.set_decorated(false);
        window.add_css_class("lock-window");

        let root = gtk4::Overlay::new();
        root.add_css_class("lock-root");
        if cfg.fade_in_ms > 0 {
            root.add_css_class("lock-fade-in");
        }

        // Background: image (optionally blurred) or plain theme colour.
        let bg_box = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        bg_box.add_css_class("lock-bg-color");
        bg_box.set_hexpand(true);
        bg_box.set_vexpand(true);
        if let Some(path) = session.backgrounds.get(&connector) {
            let picture = gtk4::Picture::for_filename(path);
            picture.set_content_fit(gtk4::ContentFit::Cover);
            picture.set_can_shrink(true);
            picture.set_hexpand(true);
            picture.set_vexpand(true);
            picture.add_css_class("lock-bg-image");
            bg_box.append(&picture);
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

        let mut entry_widget = None;
        let mut status_widget = None;
        if has_input {
            let (input_box, entry, status) = self.build_input(session);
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
            entry_widget = Some(entry);
            status_widget = Some(status);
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
            let grace = cfg.grace as u64;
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

        if let (Some(entry), Some(status)) = (entry_widget, status_widget) {
            if let Some(session) = self.inner.session.borrow_mut().as_mut() {
                session.entries.push(entry.downgrade());
                session.statuses.push(status.downgrade());
            }
            let e = entry.clone();
            window.connect_map(move |_| {
                e.grab_focus();
            });
            self.refresh_status();
        }

        Some(window)
    }

    fn build_input(
        &self,
        session: &Session,
    ) -> (gtk4::Box, gtk4::PasswordEntry, gtk4::Label) {
        let cfg = &session.config.lock.input;
        let input_box = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
        input_box.add_css_class("lock-input-box");

        let entry = gtk4::PasswordEntry::new();
        entry.add_css_class("lock-input");
        entry.set_show_peek_icon(false);
        entry.set_property("placeholder-text", &cfg.placeholder);
        entry.set_alignment(0.5);
        entry.set_size_request(cfg.width.max(40), cfg.height.max(20));
        entry.set_halign(gtk4::Align::Center);
        input_box.append(&entry);

        let status = gtk4::Label::new(None);
        status.add_css_class("lock-status");
        status.set_halign(gtk4::Align::Center);
        input_box.append(&status);

        {
            let screen = self.clone();
            entry.connect_activate(move |entry| screen.submit(entry));
        }
        {
            // Esc clears the field.
            let keys = gtk4::EventControllerKey::new();
            let e = entry.clone();
            keys.connect_key_pressed(move |_, key, _, _| {
                if key == gdk::Key::Escape {
                    e.set_text("");
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
            entry.add_controller(keys);
        }
        {
            let screen = self.clone();
            entry.connect_changed(move |_| {
                let mut changed = false;
                if let Some(s) = screen.inner.session.borrow_mut().as_mut() {
                    changed = s.failed;
                    s.failed = false;
                }
                if changed {
                    screen.refresh_status();
                }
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

        (input_box, entry, status)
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
        let (tx, rx) = async_channel::bounded::<Result<(), String>>(1);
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
                Err(err) => {
                    eprintln!("laishell: unlock failed: {err}");
                    let entries = {
                        let mut guard = screen.inner.session.borrow_mut();
                        let Some(session) = guard.as_mut() else {
                            return;
                        };
                        session.checking = false;
                        session.entries.clone()
                    };
                    for entry in entries.iter().filter_map(|e| e.upgrade()) {
                        entry.set_text("");
                        entry.add_css_class("lock-input-fail");
                        let e = entry.downgrade();
                        glib::timeout_add_local_once(std::time::Duration::from_millis(450), move || {
                            if let Some(e) = e.upgrade() {
                                e.remove_css_class("lock-input-fail");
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

    /// Updates the line under every password field: checking / wrong password / caps lock.
    fn refresh_status(&self) {
        let guard = self.inner.session.borrow();
        let Some(session) = guard.as_ref() else {
            return;
        };
        let caps = session.config.lock.input.show_caps_lock
            && gdk::Display::default()
                .and_then(|d| d.default_seat())
                .and_then(|s| s.keyboard())
                .is_some_and(|k| k.is_caps_locked());

        let (text, class) = if session.checking {
            ("Checking…".to_string(), "lock-status-info")
        } else if session.failed {
            (session.config.lock.input.fail_text.clone(), "lock-status-fail")
        } else if caps {
            ("Caps Lock is on".to_string(), "lock-status-warn")
        } else {
            (String::new(), "lock-status-info")
        };

        for status in session.statuses.iter().filter_map(|s| s.upgrade()) {
            status.set_text(&text);
            status.set_visible(!text.is_empty());
            for c in ["lock-status-info", "lock-status-fail", "lock-status-warn"] {
                status.remove_css_class(c);
            }
            status.add_css_class(class);
        }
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
    label.set_attributes(Some(&font_attrs(family, cfg.font_size)));

    let render = {
        let text = cfg.text.clone();
        let color = resolve_color(&cfg.color, &session.theme);
        let theme = session.theme.clone();
        let user = session.user.clone();
        let time_format = session.config.lock.time_format.clone();
        let date_format = session.config.lock.date_format.clone();
        move |label: &gtk4::Label| {
            let body = expand_text(&text, &theme, &user, &time_format, &date_format);
            let markup = format!("<span foreground=\"{color}\">{body}</span>");
            if pango::parse_markup(&markup, '\0').is_ok() {
                label.set_markup(&markup);
            } else {
                // Invalid markup in the config: show it as plain text rather than nothing.
                label.set_text(&body);
            }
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

/// Pango attributes for `family` (which may carry weight / style words) at `size` pixels.
pub fn font_attrs(family: &str, size: u32) -> pango::AttrList {
    let mut desc = pango::FontDescription::from_string(family);
    desc.set_absolute_size(f64::from(size.max(1)) * f64::from(pango::SCALE));
    let attrs = pango::AttrList::new();
    attrs.insert(pango::AttrFontDesc::new(&desc));
    attrs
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
        let dir = cache_dir();
        let _ = std::fs::create_dir_all(&dir);
        let children: Vec<_> = connectors
            .iter()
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
        for (connector, path, mut child) in children {
            if child.wait().is_ok_and(|s| s.success()) && path.exists() {
                images.insert(connector, path.clone());
            }
            temp.push(path);
        }
        if images.is_empty() {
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
        LockBackground::Image => Some(expand_tilde(config.lock.background_image.trim()))
            .filter(|p| p.is_file()),
        _ => None,
    };
    if let Some(path) = single {
        for c in connectors {
            images.insert(c.clone(), path.clone());
        }
    }

    (images, temp)
}

/// `laishell lock` without a running daemon: lock, wait for unlock, exit.
pub fn run_standalone(config: Config) -> Result<(), String> {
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
        screen.lock(&config);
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
}
