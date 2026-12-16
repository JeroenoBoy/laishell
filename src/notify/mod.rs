//! Built-in notification daemon: implements `org.freedesktop.Notifications` on the session bus
//! with gio and shows pop-ups in a layer-shell window in a corner of the focused monitor.
//!
//! - Pop-ups stack newest-first (at most `notifications.max_popups`), expire after the app's
//!   timeout or `notifications.timeout_ms` (hovering pauses that), and close with the `×`.
//!   Clicking runs the app's default action; action buttons run theirs.
//! - Everything also lands in the history read by the notification center (`i`) and the bar
//!   widget (see [`crate::system::notifications`]); transient notifications don't stay.
//! - Do not disturb hides every pop-up except critical ones.
//!
//! If another daemon (swaync, mako, dunst) owns the name, laishell leaves it alone unless
//! `notifications.replace` is set.

use crate::config::{NotificationPosition, NotificationsConfig};
use crate::system::notifications::{self as store, Image, Notification, Request, Urgency};
use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

const PATH: &str = "/org/freedesktop/Notifications";
const IFACE: &str = "org.freedesktop.Notifications";
const NAME: &str = "org.freedesktop.Notifications";

const INTROSPECTION: &str = r#"
<node>
  <interface name="org.freedesktop.Notifications">
    <method name="GetCapabilities">
      <arg type="as" name="capabilities" direction="out"/>
    </method>
    <method name="Notify">
      <arg type="s" name="app_name" direction="in"/>
      <arg type="u" name="replaces_id" direction="in"/>
      <arg type="s" name="app_icon" direction="in"/>
      <arg type="s" name="summary" direction="in"/>
      <arg type="s" name="body" direction="in"/>
      <arg type="as" name="actions" direction="in"/>
      <arg type="a{sv}" name="hints" direction="in"/>
      <arg type="i" name="expire_timeout" direction="in"/>
      <arg type="u" name="id" direction="out"/>
    </method>
    <method name="CloseNotification">
      <arg type="u" name="id" direction="in"/>
    </method>
    <method name="GetServerInformation">
      <arg type="s" name="name" direction="out"/>
      <arg type="s" name="vendor" direction="out"/>
      <arg type="s" name="version" direction="out"/>
      <arg type="s" name="spec_version" direction="out"/>
    </method>
    <signal name="NotificationClosed">
      <arg type="u" name="id"/>
      <arg type="u" name="reason"/>
    </signal>
    <signal name="ActionInvoked">
      <arg type="u" name="id"/>
      <arg type="s" name="action_key"/>
    </signal>
  </interface>
</node>
"#;

/// Why a notification closed (`NotificationClosed` reason).
#[derive(Clone, Copy)]
enum Reason {
    Expired = 1,
    Dismissed = 2,
    Closed = 3,
}

struct Popup {
    card: gtk4::Widget,
    /// Bumped to cancel a running expiry timer.
    timer_gen: Rc<Cell<u64>>,
    hovered: Rc<Cell<bool>>,
    /// When the pop-up should go (ms), `None` = stays until dismissed.
    timeout: Option<u32>,
}

struct Inner {
    config: RefCell<NotificationsConfig>,
    connection: RefCell<Option<gio::DBusConnection>>,
    window: RefCell<Option<gtk4::Window>>,
    stack: RefCell<Option<gtk4::Box>>,
    popups: RefCell<HashMap<u32, Popup>>,
    /// Ids in display order (newest first).
    order: RefCell<Vec<u32>>,
}

/// The notification daemon. Cheap to clone.
#[derive(Clone)]
pub struct NotificationDaemon {
    inner: Rc<Inner>,
}

impl NotificationDaemon {
    /// Claims the notification service (unless disabled). Losing the name is logged, not fatal.
    pub fn start(config: &NotificationsConfig) -> Option<Self> {
        if !config.enabled {
            return None;
        }
        store::set_dnd_flag(config.do_not_disturb);
        let daemon = Self {
            inner: Rc::new(Inner {
                config: RefCell::new(config.clone()),
                connection: RefCell::new(None),
                window: RefCell::new(None),
                stack: RefCell::new(None),
                popups: RefCell::new(HashMap::new()),
                order: RefCell::new(Vec::new()),
            }),
        };

        let (tx, rx) = async_channel::unbounded::<Request>();
        store::set_request_channel(tx);
        {
            let d = daemon.clone();
            glib::MainContext::default().spawn_local(async move {
                while let Ok(req) = rx.recv().await {
                    d.handle_request(req);
                }
            });
        }

        let mut flags = gio::BusNameOwnerFlags::ALLOW_REPLACEMENT;
        if config.replace {
            flags |= gio::BusNameOwnerFlags::REPLACE;
        }
        let weak = Rc::downgrade(&daemon.inner);
        let weak_acq = weak.clone();
        let weak_lost = weak.clone();
        let id = gio::bus_own_name(
            gio::BusType::Session,
            NAME,
            flags,
            move |conn, _| {
                if let Some(inner) = weak.upgrade() {
                    NotificationDaemon { inner }.export(&conn);
                }
            },
            move |conn, _| {
                if let Some(inner) = weak_acq.upgrade() {
                    *inner.connection.borrow_mut() = Some(conn);
                    store::set_serving(true);
                }
            },
            move |_, _| {
                store::set_serving(false);
                if let Some(inner) = weak_lost.upgrade() {
                    inner.connection.borrow_mut().take();
                }
                eprintln!(
                    "laishell: another notification daemon owns {NAME}; set \
                     notifications.replace: true to take over (or stop it)"
                );
            },
        );
        // The name is kept for as long as laishell runs (dropping the id doesn't release it).
        let _ = id;
        Some(daemon)
    }

    pub fn update_config(&self, config: &NotificationsConfig) {
        let reposition = self.inner.config.borrow().position != config.position
            || self.inner.config.borrow().margin != config.margin;
        *self.inner.config.borrow_mut() = config.clone();
        if reposition {
            if let Some(w) = self.inner.window.borrow_mut().take() {
                w.close();
            }
            self.inner.stack.borrow_mut().take();
            let ids: Vec<u32> = self.inner.order.borrow().clone();
            self.inner.popups.borrow_mut().clear();
            self.inner.order.borrow_mut().clear();
            for id in ids.into_iter().rev() {
                if let Some(n) = store::get(id) {
                    self.show_popup(&n, None);
                }
            }
        }
    }

    fn export(&self, conn: &gio::DBusConnection) {
        let node = match gio::DBusNodeInfo::for_xml(INTROSPECTION) {
            Ok(n) => n,
            Err(e) => {
                eprintln!("laishell: notification interface: {e}");
                return;
            }
        };
        let Some(iface) = node.lookup_interface(IFACE) else {
            return;
        };
        let weak = Rc::downgrade(&self.inner);
        let res = conn
            .register_object(PATH, &iface)
            .method_call(move |_, _, _, _, method, params, invocation| {
                let Some(inner) = weak.upgrade() else {
                    invocation.return_dbus_error("org.freedesktop.DBus.Error.Failed", "gone");
                    return;
                };
                let d = NotificationDaemon { inner };
                match method {
                    "GetCapabilities" => {
                        let caps = vec![
                            "body",
                            "body-markup",
                            "actions",
                            "icon-static",
                            "persistence",
                        ];
                        invocation.return_value(Some(&(caps,).to_variant()));
                    }
                    "GetServerInformation" => invocation.return_value(Some(
                        &("laishell", "laios", env!("CARGO_PKG_VERSION"), "1.2").to_variant(),
                    )),
                    "Notify" => match d.notify(&params) {
                        Some(id) => invocation.return_value(Some(&(id,).to_variant())),
                        None => invocation.return_dbus_error(
                            "org.freedesktop.DBus.Error.InvalidArgs",
                            "malformed Notify call",
                        ),
                    },
                    "CloseNotification" => {
                        let id = params.get::<(u32,)>().map(|t| t.0).unwrap_or(0);
                        if store::remove(id) | d.close_popup(id) {
                            d.emit_closed(id, Reason::Closed);
                        }
                        invocation.return_value(None);
                    }
                    other => invocation
                        .return_dbus_error("org.freedesktop.DBus.Error.UnknownMethod", other),
                }
            })
            .build();
        if let Err(e) = res {
            eprintln!("laishell: could not export the notification service: {e}");
        }
    }

    fn notify(&self, params: &glib::Variant) -> Option<u32> {
        type Args = (
            String,
            u32,
            String,
            String,
            String,
            Vec<String>,
            HashMap<String, glib::Variant>,
            i32,
        );
        let (app_name, replaces, app_icon, summary, body, actions, hints, expire) =
            params.get::<Args>()?;
        let urgency = hints
            .get("urgency")
            .and_then(|v| v.get::<u8>())
            .map(Urgency::from_byte)
            .unwrap_or(Urgency::Normal);
        let bool_hint = |k: &str| hints.get(k).and_then(|v| v.get::<bool>()).unwrap_or(false);
        let image = ["image-data", "image_data", "icon_data"]
            .iter()
            .find_map(|k| hints.get(*k).and_then(pixels))
            .or_else(|| {
                ["image-path", "image_path"]
                    .iter()
                    .find_map(|k| hints.get(*k).and_then(|v| v.get::<String>()))
                    .filter(|s| !s.is_empty())
                    .map(Image::Path)
            });
        let actions: Vec<(String, String)> = actions
            .chunks(2)
            .filter_map(|c| match c {
                [k, l] => Some((k.clone(), l.clone())),
                _ => None,
            })
            .collect();
        let n = Notification {
            id: 0,
            app_name,
            app_icon,
            desktop_entry: hints.get("desktop-entry").and_then(|v| v.get::<String>()),
            summary,
            body,
            actions,
            urgency,
            image,
            transient: bool_hint("transient"),
            resident: bool_hint("resident"),
            time: chrono::Local::now(),
            read: false,
        };
        let limit = self.inner.config.borrow().history;
        let id = store::insert(n, replaces, limit);
        if let Some(n) = store::get(id) {
            let allowed = !store::dnd() || n.urgency == Urgency::Critical;
            if allowed {
                self.show_popup(&n, Some(expire));
            } else if n.transient {
                store::remove(id);
            }
        }
        Some(id)
    }

    fn handle_request(&self, req: Request) {
        match req {
            Request::Dismiss(id) => {
                self.close_popup(id);
                self.emit_closed(id, Reason::Dismissed);
            }
            Request::DismissAll(ids) => {
                for id in ids {
                    self.close_popup(id);
                    self.emit_closed(id, Reason::Dismissed);
                }
            }
            Request::Invoke { id, action } => self.invoke(id, &action),
            Request::DndChanged => {
                if store::dnd() {
                    let ids: Vec<u32> = self.inner.order.borrow().clone();
                    for id in ids {
                        let keep = store::get(id).is_some_and(|n| n.urgency == Urgency::Critical);
                        if !keep {
                            self.expire(id);
                        }
                    }
                }
            }
        }
    }

    fn invoke(&self, id: u32, action: &str) {
        let resident = store::get(id).is_some_and(|n| n.resident);
        if let Some(conn) = self.inner.connection.borrow().as_ref() {
            let _ = conn.emit_signal(
                None,
                PATH,
                IFACE,
                "ActionInvoked",
                Some(&(id, action).to_variant()),
            );
        }
        if !resident {
            store::remove(id);
            self.close_popup(id);
            self.emit_closed(id, Reason::Dismissed);
        }
    }

    fn emit_closed(&self, id: u32, reason: Reason) {
        if let Some(conn) = self.inner.connection.borrow().as_ref() {
            let _ = conn.emit_signal(
                None,
                PATH,
                IFACE,
                "NotificationClosed",
                Some(&(id, reason as u32).to_variant()),
            );
        }
    }

    /// The pop-up's time ran out: it goes, the notification stays in history (unless transient).
    fn expire(&self, id: u32) {
        if self.close_popup(id) && store::get(id).is_some_and(|n| n.transient) {
            store::remove(id);
            self.emit_closed(id, Reason::Expired);
        }
    }

    /// Removes a pop-up; `true` if one was showing.
    fn close_popup(&self, id: u32) -> bool {
        let Some(popup) = self.inner.popups.borrow_mut().remove(&id) else {
            return false;
        };
        popup.timer_gen.set(popup.timer_gen.get() + 1);
        if let Some(stack) = self.inner.stack.borrow().as_ref() {
            stack.remove(&popup.card);
        }
        self.inner.order.borrow_mut().retain(|x| *x != id);
        if self.inner.order.borrow().is_empty() {
            if let Some(w) = self.inner.window.borrow().as_ref() {
                w.set_visible(false);
            }
        }
        true
    }

    fn ensure_window(&self) -> (gtk4::Window, gtk4::Box) {
        if let (Some(w), Some(s)) = (
            self.inner.window.borrow().clone(),
            self.inner.stack.borrow().clone(),
        ) {
            return (w, s);
        }
        let cfg = self.inner.config.borrow().clone();
        let window = gtk4::Window::new();
        window.set_decorated(false);
        window.add_css_class("notif-window");
        window.init_layer_shell();
        window.set_namespace(Some("laishell-notifications"));
        window.set_layer(Layer::Overlay);
        window.set_keyboard_mode(KeyboardMode::None);
        use NotificationPosition as P;
        let (top, bottom, left, right) = match cfg.position {
            P::TopRight => (true, false, false, true),
            P::TopLeft => (true, false, true, false),
            P::TopCenter => (true, false, false, false),
            P::BottomRight => (false, true, false, true),
            P::BottomLeft => (false, true, true, false),
            P::BottomCenter => (false, true, false, false),
        };
        for (edge, on) in [
            (Edge::Top, top),
            (Edge::Bottom, bottom),
            (Edge::Left, left),
            (Edge::Right, right),
        ] {
            window.set_anchor(edge, on);
            window.set_margin(edge, cfg.margin);
        }
        let stack = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
        stack.add_css_class("notif-stack");
        stack.set_size_request(cfg.width.max(200), -1);
        window.set_child(Some(&stack));
        *self.inner.window.borrow_mut() = Some(window.clone());
        *self.inner.stack.borrow_mut() = Some(stack.clone());
        (window, stack)
    }

    /// Shows (or updates) the pop-up of `n`. `expire` is the app's timeout (`None` = keep the
    /// current one when re-showing).
    fn show_popup(&self, n: &Notification, expire: Option<i32>) {
        let cfg = self.inner.config.borrow().clone();
        let (window, stack) = self.ensure_window();
        let bottom = matches!(
            cfg.position,
            NotificationPosition::BottomLeft
                | NotificationPosition::BottomRight
                | NotificationPosition::BottomCenter
        );

        let timeout = match (expire, n.urgency) {
            (_, Urgency::Critical) => Some(cfg.critical_timeout_ms).filter(|t| *t > 0),
            (Some(0), _) => None,
            (Some(t), _) if t > 0 => Some(t as u32),
            _ => Some(cfg.timeout_ms.max(1000)),
        };

        let card = self.build_card(n, &cfg);
        let replaced = self.inner.popups.borrow_mut().remove(&n.id);
        if let Some(old) = &replaced {
            old.timer_gen.set(old.timer_gen.get() + 1);
            // Same place in the stack.
            stack.insert_child_after(&card, Some(&old.card));
            stack.remove(&old.card);
        } else {
            if bottom {
                stack.append(&card);
            } else {
                stack.prepend(&card);
            }
            self.inner.order.borrow_mut().insert(0, n.id);
        }

        let popup = Popup {
            card: card.clone().upcast(),
            timer_gen: Rc::new(Cell::new(0)),
            hovered: Rc::new(Cell::new(false)),
            timeout,
        };
        self.watch_hover(n.id, &card, &popup);
        self.arm_timer(n.id, &popup);
        self.inner.popups.borrow_mut().insert(n.id, popup);

        // Too many: the oldest pop-ups go (they stay in the notification center).
        let max = cfg.max_popups.max(1);
        let extra: Vec<u32> = self
            .inner
            .order
            .borrow()
            .iter()
            .skip(max)
            .copied()
            .collect();
        for id in extra {
            self.expire(id);
        }

        window.set_visible(true);
        window.present();
    }

    fn arm_timer(&self, id: u32, popup: &Popup) {
        let Some(ms) = popup.timeout else {
            return;
        };
        let gen = popup.timer_gen.get() + 1;
        popup.timer_gen.set(gen);
        let timer_gen = Rc::clone(&popup.timer_gen);
        let hovered = Rc::clone(&popup.hovered);
        let weak = Rc::downgrade(&self.inner);
        glib::timeout_add_local_once(Duration::from_millis(u64::from(ms)), move || {
            if timer_gen.get() != gen || hovered.get() {
                return;
            }
            if let Some(inner) = weak.upgrade() {
                NotificationDaemon { inner }.expire(id);
            }
        });
    }

    /// Hovering keeps a pop-up; leaving restarts its timer.
    fn watch_hover(&self, id: u32, card: &gtk4::Box, popup: &Popup) {
        let motion = gtk4::EventControllerMotion::new();
        let hovered = Rc::clone(&popup.hovered);
        motion.connect_enter(move |_, _, _| hovered.set(true));
        let hovered = Rc::clone(&popup.hovered);
        let weak = Rc::downgrade(&self.inner);
        motion.connect_leave(move |_| {
            hovered.set(false);
            if let Some(inner) = weak.upgrade() {
                let d = NotificationDaemon { inner };
                let popups = d.inner.popups.borrow();
                if let Some(p) = popups.get(&id) {
                    d.arm_timer(id, p);
                }
            }
        });
        card.add_controller(motion);
    }

    fn build_card(&self, n: &Notification, cfg: &NotificationsConfig) -> gtk4::Box {
        let card = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        card.add_css_class("notif-card");
        if n.urgency == Urgency::Critical {
            card.add_css_class("notif-critical");
        }
        card.set_size_request(cfg.width.max(200), -1);

        // Header zone: app chip, app name, time, close.
        let header = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        header.add_css_class("notif-header");
        let chip = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
        chip.add_css_class("notif-app-chip");
        chip.set_halign(gtk4::Align::Center);
        chip.set_valign(gtk4::Align::Center);
        let app_icon = icon_widget(n.icon_name().as_deref(), &n.app_icon, 16);
        app_icon.add_css_class("notif-app-icon");
        // The chip is wider than the icon (min-width); centre the icon in it
        // instead of letting the box pack it at the start.
        app_icon.set_hexpand(true);
        app_icon.set_vexpand(true);
        app_icon.set_halign(gtk4::Align::Center);
        app_icon.set_valign(gtk4::Align::Center);
        chip.append(&app_icon);
        header.append(&chip);
        let app = gtk4::Label::new(Some(&n.app_label()));
        app.add_css_class("notif-app");
        app.set_xalign(0.0);
        app.set_hexpand(true);
        app.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        // Labels report their full text as natural width; cap it so long text ellipsizes
        // or wraps inside the fixed card width instead of stretching the pop-up.
        app.set_max_width_chars(1);
        header.append(&app);
        let time = gtk4::Label::new(Some(&n.time.format("%H:%M").to_string()));
        time.add_css_class("notif-time");
        header.append(&time);
        let close = gtk4::Button::with_label("󰅖");
        close.add_css_class("notif-close");
        close.set_tooltip_text(Some("Dismiss"));
        {
            let id = n.id;
            close.connect_clicked(move |_| store::dismiss(id));
        }
        header.append(&close);
        card.append(&header);

        // Body zone: image + text, then the action row.
        let body_wrap = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
        body_wrap.add_css_class("notif-body-wrap");
        let content = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
        if cfg.show_images {
            if let Some(img) = image_widget(n.image.as_ref()) {
                img.add_css_class("notif-image");
                img.set_valign(gtk4::Align::Start);
                content.append(&img);
            }
        }
        let text = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
        text.set_hexpand(true);
        let summary = gtk4::Label::new(Some(&n.summary));
        summary.add_css_class("notif-summary");
        summary.set_xalign(0.0);
        summary.set_wrap(true);
        summary.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
        summary.set_lines(2);
        summary.set_max_width_chars(1);
        summary.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        text.append(&summary);
        if !n.body.trim().is_empty() {
            let body = gtk4::Label::new(None);
            let markup = store::pango_markup(&n.body);
            if gtk4::pango::parse_markup(&markup, '\0').is_ok() {
                body.set_markup(&markup);
            } else {
                body.set_text(&store::plain_text(&n.body));
            }
            body.add_css_class("notif-body");
            body.set_xalign(0.0);
            body.set_wrap(true);
            body.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
            body.set_lines(4);
            body.set_max_width_chars(1);
            body.set_ellipsize(gtk4::pango::EllipsizeMode::End);
            text.append(&body);
        }
        content.append(&text);
        body_wrap.append(&content);

        let buttons: Vec<(String, String)> = n.buttons().cloned().collect();
        if !buttons.is_empty() {
            let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
            row.add_css_class("notif-actions");
            row.set_homogeneous(true);
            for (key, label) in buttons.into_iter().take(4) {
                let b = gtk4::Button::with_label(&label);
                b.add_css_class("notif-action");
                b.set_tooltip_text(Some(&label));
                if let Some(l) = b.child().and_downcast::<gtk4::Label>() {
                    l.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                    l.set_max_width_chars(1);
                }
                let id = n.id;
                b.connect_clicked(move |_| store::invoke(id, &key));
                row.append(&b);
            }
            body_wrap.append(&row);
        }
        card.append(&body_wrap);

        // Clicking the card runs the default action, or just dismisses it.
        let click = gtk4::GestureClick::new();
        {
            let id = n.id;
            let has_default = n.has_default_action();
            // Buttons claim their own clicks, so this only fires on the card itself.
            click.connect_released(move |_, _, _, _| {
                if has_default {
                    store::invoke(id, "default");
                } else {
                    store::dismiss(id);
                }
            });
        }
        card.add_controller(click);
        card
    }
}

/// The `image-data` hint: `(iiibiiay)` width, height, rowstride, alpha, bits, channels, data.
fn pixels(v: &glib::Variant) -> Option<Image> {
    let (width, height, stride, alpha, bits, channels, data) =
        v.get::<(i32, i32, i32, bool, i32, i32, Vec<u8>)>()?;
    let expected_channels = if alpha { 4 } else { 3 };
    if bits != 8 || channels != expected_channels || width <= 0 || height <= 0 {
        return None;
    }
    if data.len() < (stride as usize) * (height as usize - 1) + (width * channels) as usize {
        return None;
    }
    Some(Image::Pixels {
        width,
        height,
        stride,
        alpha,
        data: Arc::new(data),
    })
}

fn image_widget(image: Option<&Image>) -> Option<gtk4::Image> {
    let size = 48;
    match image? {
        Image::Pixels {
            width,
            height,
            stride,
            alpha,
            data,
        } => {
            let format = if *alpha {
                gtk4::gdk::MemoryFormat::R8g8b8a8
            } else {
                gtk4::gdk::MemoryFormat::R8g8b8
            };
            let bytes = glib::Bytes::from(&data[..]);
            let tex =
                gtk4::gdk::MemoryTexture::new(*width, *height, format, &bytes, *stride as usize);
            let img = gtk4::Image::from_paintable(Some(&tex));
            img.set_pixel_size(size);
            Some(img)
        }
        Image::Path(p) => {
            let path = p.trim_start_matches("file://");
            // Missing files and icons the theme lacks are skipped, not drawn as a broken image.
            let img = if path.starts_with('/') {
                if !std::path::Path::new(path).is_file() {
                    return None;
                }
                gtk4::Image::from_file(path)
            } else {
                let theme =
                    gtk4::gdk::Display::default().map(|d| gtk4::IconTheme::for_display(&d))?;
                if !theme.has_icon(path) {
                    return None;
                }
                gtk4::Image::from_icon_name(path)
            };
            img.set_pixel_size(size);
            Some(img)
        }
    }
}

/// The app's icon: a theme icon name, a file, or a bell glyph.
fn icon_widget(name: Option<&str>, raw: &str, size: i32) -> gtk4::Widget {
    let path = raw.trim().trim_start_matches("file://");
    if path.starts_with('/') && std::path::Path::new(path).exists() {
        let img = gtk4::Image::from_file(path);
        img.set_pixel_size(size);
        return img.upcast();
    }
    if let Some(name) = name {
        let theme = gtk4::gdk::Display::default().map(|d| gtk4::IconTheme::for_display(&d));
        if theme.is_some_and(|t| t.has_icon(name)) {
            let img = gtk4::Image::from_icon_name(name);
            img.set_pixel_size(size);
            return img.upcast();
        }
    }
    let l = gtk4::Label::new(Some("󰂚"));
    l.add_css_class("notif-glyph");
    l.upcast()
}
