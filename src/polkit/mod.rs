//! Built-in polkit authentication agent: the password pop-up shown when an app asks for
//! elevated rights (`pkexec`, `systemctl restart …`, mounting disks, …).
//!
//! laishell registers itself with polkitd on the system bus and implements the
//! `org.freedesktop.PolicyKit1.AuthenticationAgent` interface with gio. The password exchange
//! itself goes through `libpolkit-agent-1` (`PolkitAgentSession`), which talks to polkit's
//! privileged helper (setuid binary or, on polkit ≥ 126, the socket-activated service).

use crate::config::PolkitConfig;
use gtk4::gdk;
use gtk4::gio;
use gtk4::glib::{self, translate::from_glib_full};
use gtk4::prelude::*;
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::ffi::{c_char, c_int, CStr, CString};
use std::rc::Rc;

const AGENT_PATH: &str = "/dev/laios/laishell/PolkitAgent";
const AGENT_IFACE: &str = "org.freedesktop.PolicyKit1.AuthenticationAgent";
const ERR_CANCELLED: &str = "org.freedesktop.PolicyKit1.Error.Cancelled";

const INTROSPECTION: &str = r#"
<node>
  <interface name="org.freedesktop.PolicyKit1.AuthenticationAgent">
    <method name="BeginAuthentication">
      <arg type="s" name="action_id" direction="in"/>
      <arg type="s" name="message" direction="in"/>
      <arg type="s" name="icon_name" direction="in"/>
      <arg type="a{ss}" name="details" direction="in"/>
      <arg type="s" name="cookie" direction="in"/>
      <arg type="a(sa{sv})" name="identities" direction="in"/>
    </method>
    <method name="CancelAuthentication">
      <arg type="s" name="cookie" direction="in"/>
    </method>
  </interface>
</node>
"#;

mod ffi {
    use gtk4::glib::gobject_ffi::GObject;
    use std::ffi::{c_char, c_int};

    #[link(name = "polkit-gobject-1")]
    extern "C" {
        pub fn polkit_unix_user_new(uid: c_int) -> *mut GObject;
    }

    #[link(name = "polkit-agent-1")]
    extern "C" {
        pub fn polkit_agent_session_new(
            identity: *mut GObject,
            cookie: *const c_char,
        ) -> *mut GObject;
        pub fn polkit_agent_session_initiate(session: *mut GObject);
        pub fn polkit_agent_session_response(session: *mut GObject, response: *const c_char);
        pub fn polkit_agent_session_cancel(session: *mut GObject);
    }

    #[repr(C)]
    pub struct Group {
        pub gr_name: *const c_char,
        pub gr_passwd: *const c_char,
        pub gr_gid: u32,
        pub gr_mem: *const *const c_char,
    }

    pub use crate::system::pam::{getpwnam, getpwuid};

    extern "C" {
        pub fn getgrgid(gid: u32) -> *const Group;
    }
}

/// A user polkit accepts as the authenticating identity.
#[derive(Clone, Debug)]
struct Identity {
    uid: u32,
    name: String,
    /// Full name from GECOS, if any.
    display: String,
}

impl Identity {
    fn from_uid(uid: u32) -> Option<Self> {
        let pw = unsafe { ffi::getpwuid(uid) };
        if pw.is_null() {
            return None;
        }
        let (name, gecos) = unsafe {
            (
                cstr((*pw).pw_name),
                cstr((*pw).pw_gecos)
                    .split(',')
                    .next()
                    .unwrap_or("")
                    .to_string(),
            )
        };
        Some(Self {
            uid,
            display: if gecos.trim().is_empty() {
                name.clone()
            } else {
                gecos
            },
            name,
        })
    }

    fn label(&self) -> String {
        if self.display == self.name {
            self.name.clone()
        } else {
            format!("{} ({})", self.display, self.name)
        }
    }
}

fn cstr(p: *const c_char) -> String {
    if p.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
    }
}

/// Members of a group, as uids.
fn group_members(gid: u32) -> Vec<u32> {
    let mut out = Vec::new();
    unsafe {
        let gr = ffi::getgrgid(gid);
        if gr.is_null() || (*gr).gr_mem.is_null() {
            return out;
        }
        let mut names = Vec::new();
        let mut i = 0;
        loop {
            let m = *(*gr).gr_mem.add(i);
            if m.is_null() {
                break;
            }
            names.push(CStr::from_ptr(m).to_owned());
            i += 1;
        }
        for name in names {
            let pw = ffi::getpwnam(name.as_ptr());
            if !pw.is_null() {
                out.push((*pw).pw_uid);
            }
        }
    }
    out
}

/// Turns polkit's identity list (users and groups) into a list of users, current user first.
fn resolve_identities(raw: &[(String, HashMap<String, glib::Variant>)]) -> Vec<Identity> {
    let mut uids: Vec<u32> = Vec::new();
    for (kind, details) in raw {
        match kind.as_str() {
            "unix-user" => {
                if let Some(uid) = details.get("uid").and_then(|v| v.get::<u32>()) {
                    uids.push(uid);
                }
            }
            "unix-group" => {
                if let Some(gid) = details.get("gid").and_then(|v| v.get::<u32>()) {
                    uids.extend(group_members(gid));
                }
            }
            _ => {}
        }
    }
    let me = crate::system::pam::current_uid();
    let mut seen = std::collections::HashSet::new();
    uids.retain(|u| seen.insert(*u));
    uids.sort_by_key(|u| (*u != me, *u == 0, *u));
    uids.into_iter().filter_map(Identity::from_uid).collect()
}

struct Request {
    cookie: String,
    action_id: String,
    message: String,
    icon_name: String,
    details: Vec<(String, String)>,
    identities: Vec<Identity>,
    invocation: Option<gio::DBusMethodInvocation>,
}

/// Widgets of the open pop-up.
struct Dialog {
    window: gtk4::Window,
    prompt: gtk4::Label,
    entry: gtk4::PasswordEntry,
    status: gtk4::Label,
    auth_button: gtk4::Button,
    identity_picker: Option<gtk4::DropDown>,
}

struct Inner {
    config: RefCell<PolkitConfig>,
    active: RefCell<Option<Request>>,
    queue: RefCell<VecDeque<Request>>,
    dialog: RefCell<Option<Dialog>>,
    /// The running `PolkitAgentSession`.
    session: RefCell<Option<glib::Object>>,
    /// Bumped for every new session so signals from old ones are ignored.
    generation: Cell<u64>,
    /// Set while a password has been sent and the result is pending.
    checking: Cell<bool>,
    /// Keeps the D-Bus connection (and the exported object) alive.
    connection: RefCell<Option<gio::DBusConnection>>,
}

/// The polkit agent. Cheap to clone.
#[derive(Clone)]
pub struct PolkitAgent {
    inner: Rc<Inner>,
}

impl PolkitAgent {
    /// Registers with polkitd in the background. Failure (e.g. another agent is already
    /// registered for this session) is logged, not fatal.
    pub fn start(config: &PolkitConfig) -> Option<Self> {
        if !config.enabled {
            return None;
        }
        let agent = Self {
            inner: Rc::new(Inner {
                config: RefCell::new(config.clone()),
                active: RefCell::new(None),
                queue: RefCell::new(VecDeque::new()),
                dialog: RefCell::new(None),
                session: RefCell::new(None),
                generation: Cell::new(0),
                checking: Cell::new(false),
                connection: RefCell::new(None),
            }),
        };
        let a = agent.clone();
        glib::MainContext::default().spawn_local(async move {
            if let Err(err) = a.register().await {
                eprintln!("laishell: polkit agent not started: {err}");
            }
        });
        Some(agent)
    }

    pub fn update_config(&self, config: &PolkitConfig) {
        *self.inner.config.borrow_mut() = config.clone();
    }

    async fn register(&self) -> Result<(), String> {
        let conn = gio::bus_get_future(gio::BusType::System)
            .await
            .map_err(|e| format!("system bus: {e}"))?;

        let node = gio::DBusNodeInfo::for_xml(INTROSPECTION).map_err(|e| e.to_string())?;
        let iface = node
            .lookup_interface(AGENT_IFACE)
            .ok_or("missing interface info")?;

        let weak = Rc::downgrade(&self.inner);
        conn.register_object(AGENT_PATH, &iface)
            .method_call(move |_, _, _, _, method, params, invocation| {
                let Some(inner) = weak.upgrade() else {
                    invocation.return_dbus_error(ERR_CANCELLED, "agent gone");
                    return;
                };
                let agent = PolkitAgent { inner };
                match method {
                    "BeginAuthentication" => agent.begin(params, invocation),
                    "CancelAuthentication" => {
                        let cookie = params.get::<(String,)>().map(|t| t.0).unwrap_or_default();
                        agent.cancel_cookie(&cookie);
                        invocation.return_value(None);
                    }
                    other => invocation
                        .return_dbus_error("org.freedesktop.DBus.Error.UnknownMethod", other),
                }
            })
            .build()
            .map_err(|e| format!("export agent object: {e}"))?;

        let subject = session_subject(&conn).await;
        let locale = std::env::var("LC_ALL")
            .or_else(|_| std::env::var("LC_MESSAGES"))
            .or_else(|_| std::env::var("LANG"))
            .unwrap_or_else(|_| "en_US.UTF-8".to_string());

        conn.call_future(
            Some("org.freedesktop.PolicyKit1"),
            "/org/freedesktop/PolicyKit1/Authority",
            "org.freedesktop.PolicyKit1.Authority",
            "RegisterAuthenticationAgent",
            Some(&(subject, locale, AGENT_PATH).to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            -1,
        )
        .await
        .map_err(|e| format!("register with polkitd: {e}"))?;

        *self.inner.connection.borrow_mut() = Some(conn);
        Ok(())
    }

    fn begin(&self, params: glib::Variant, invocation: gio::DBusMethodInvocation) {
        type Args = (
            String,
            String,
            String,
            HashMap<String, String>,
            String,
            Vec<(String, HashMap<String, glib::Variant>)>,
        );
        let Some((action_id, message, icon_name, details, cookie, identities)) =
            params.get::<Args>()
        else {
            invocation.return_dbus_error(ERR_CANCELLED, "malformed BeginAuthentication call");
            return;
        };
        let identities = resolve_identities(&identities);
        if identities.is_empty() {
            invocation.return_dbus_error(ERR_CANCELLED, "no user can authenticate this action");
            return;
        }
        let mut details: Vec<(String, String)> = details.into_iter().collect();
        details.sort();

        self.inner.queue.borrow_mut().push_back(Request {
            cookie,
            action_id,
            message,
            icon_name,
            details,
            identities,
            invocation: Some(invocation),
        });
        if self.inner.active.borrow().is_none() {
            self.show_next();
        }
    }

    fn show_next(&self) {
        let Some(request) = self.inner.queue.borrow_mut().pop_front() else {
            return;
        };
        let dialog = self.build_dialog(&request);
        dialog.window.present();
        *self.inner.dialog.borrow_mut() = Some(dialog);
        let identity = request.identities[0].clone();
        let cookie = request.cookie.clone();
        *self.inner.active.borrow_mut() = Some(request);
        self.start_session(&identity, &cookie);
    }

    /// Starts (or restarts, after a wrong password or identity change) a polkit session.
    fn start_session(&self, identity: &Identity, cookie: &str) {
        self.drop_session();
        let generation = self.inner.generation.get() + 1;
        self.inner.generation.set(generation);
        self.inner.checking.set(false);

        let Ok(cookie) = CString::new(cookie) else {
            return;
        };
        let session: glib::Object = unsafe {
            let ident: glib::Object =
                from_glib_full(ffi::polkit_unix_user_new(identity.uid as c_int));
            from_glib_full(ffi::polkit_agent_session_new(
                ident.as_ptr() as *mut _,
                cookie.as_ptr(),
            ))
        };

        let weak = Rc::downgrade(&self.inner);
        let current = move || {
            weak.upgrade()
                .filter(|inner| inner.generation.get() == generation)
                .map(|inner| PolkitAgent { inner })
        };

        {
            let current = current.clone();
            session.connect_local("request", false, move |args| {
                let prompt = args
                    .get(1)
                    .and_then(|v| v.get::<String>().ok())
                    .unwrap_or_default();
                let echo = args
                    .get(2)
                    .and_then(|v| v.get::<bool>().ok())
                    .unwrap_or(false);
                if let Some(agent) = current() {
                    agent.on_request(&prompt, echo);
                }
                None
            });
        }
        for (signal, is_error) in [("show-error", true), ("show-info", false)] {
            let current = current.clone();
            session.connect_local(signal, false, move |args| {
                let text = args
                    .get(1)
                    .and_then(|v| v.get::<String>().ok())
                    .unwrap_or_default();
                if let Some(agent) = current() {
                    agent.set_status(
                        &text,
                        if is_error {
                            "polkit-status-fail"
                        } else {
                            "polkit-status-info"
                        },
                    );
                }
                None
            });
        }
        {
            let current = current.clone();
            session.connect_local("completed", false, move |args| {
                let gained = args
                    .get(1)
                    .and_then(|v| v.get::<bool>().ok())
                    .unwrap_or(false);
                if let Some(agent) = current() {
                    // Defer: the session must not be dropped inside its own signal.
                    glib::idle_add_local_once(move || agent.on_completed(gained));
                }
                None
            });
        }

        unsafe { ffi::polkit_agent_session_initiate(session.as_ptr() as *mut _) };
        *self.inner.session.borrow_mut() = Some(session);
    }

    fn drop_session(&self) {
        // Invalidate signal handlers first, then cancel.
        self.inner.generation.set(self.inner.generation.get() + 1);
        if let Some(session) = self.inner.session.borrow_mut().take() {
            unsafe { ffi::polkit_agent_session_cancel(session.as_ptr() as *mut _) };
        }
    }

    fn on_request(&self, prompt: &str, echo: bool) {
        let dialog = self.inner.dialog.borrow();
        let Some(d) = dialog.as_ref() else {
            return;
        };
        let prompt = prompt.trim().trim_end_matches(':').trim();
        d.prompt.set_text(if prompt.is_empty() {
            "Password"
        } else {
            prompt
        });
        // There is no echo toggle on PasswordEntry; visible prompts (rare) still mask.
        let _ = echo;
        d.entry.set_sensitive(true);
        d.auth_button.set_sensitive(true);
        d.entry.grab_focus();
    }

    fn on_completed(&self, gained: bool) {
        self.inner.session.borrow_mut().take();
        if gained {
            self.finish(None);
            return;
        }
        // Wrong password: say so and try again with the same identity.
        let (identity, cookie) = {
            let active = self.inner.active.borrow();
            let Some(req) = active.as_ref() else {
                return;
            };
            (self.selected_identity(req), req.cookie.clone())
        };
        self.set_status("Authentication failed, try again", "polkit-status-fail");
        if let Some(d) = self.inner.dialog.borrow().as_ref() {
            d.entry.set_text("");
            d.window.add_css_class("polkit-fail");
            let w = d.window.downgrade();
            glib::timeout_add_local_once(std::time::Duration::from_millis(450), move || {
                if let Some(w) = w.upgrade() {
                    w.remove_css_class("polkit-fail");
                }
            });
        }
        self.start_session(&identity, &cookie);
    }

    fn selected_identity(&self, req: &Request) -> Identity {
        let idx = self
            .inner
            .dialog
            .borrow()
            .as_ref()
            .and_then(|d| d.identity_picker.as_ref().map(|p| p.selected() as usize))
            .unwrap_or(0);
        req.identities
            .get(idx)
            .unwrap_or(&req.identities[0])
            .clone()
    }

    fn submit(&self) {
        if self.inner.checking.get() {
            return;
        }
        let (text, session) = {
            let dialog = self.inner.dialog.borrow();
            let Some(d) = dialog.as_ref() else {
                return;
            };
            let Some(session) = self.inner.session.borrow().clone() else {
                return;
            };
            (d.entry.text().to_string(), session)
        };
        let Ok(response) = CString::new(text) else {
            return;
        };
        self.inner.checking.set(true);
        self.set_status("Checking…", "polkit-status-info");
        if let Some(d) = self.inner.dialog.borrow().as_ref() {
            d.entry.set_sensitive(false);
            d.auth_button.set_sensitive(false);
        }
        unsafe {
            ffi::polkit_agent_session_response(session.as_ptr() as *mut _, response.as_ptr())
        };
        let mut bytes = response.into_bytes_with_nul();
        bytes.fill(0);
    }

    /// User pressed Cancel / Esc.
    fn cancel_by_user(&self) {
        self.drop_session();
        self.finish(Some("Authentication dialog was dismissed by the user"));
    }

    /// polkitd withdrew a request (the asking process gave up or timed out).
    fn cancel_cookie(&self, cookie: &str) {
        let is_active = self
            .inner
            .active
            .borrow()
            .as_ref()
            .is_some_and(|r| r.cookie == cookie);
        if is_active {
            self.drop_session();
            self.finish(Some("Authentication was cancelled"));
            return;
        }
        let mut queue = self.inner.queue.borrow_mut();
        if let Some(pos) = queue.iter().position(|r| r.cookie == cookie) {
            if let Some(mut req) = queue.remove(pos) {
                if let Some(inv) = req.invocation.take() {
                    inv.return_dbus_error(ERR_CANCELLED, "Authentication was cancelled");
                }
            }
        }
    }

    /// Answers the active request (`None` = success), closes the pop-up, shows the next one.
    fn finish(&self, error: Option<&str>) {
        if let Some(mut req) = self.inner.active.borrow_mut().take() {
            if let Some(inv) = req.invocation.take() {
                match error {
                    None => inv.return_value(None),
                    Some(msg) => inv.return_dbus_error(ERR_CANCELLED, msg),
                }
            }
        }
        if let Some(d) = self.inner.dialog.borrow_mut().take() {
            d.window.close();
        }
        self.inner.checking.set(false);
        let agent = self.clone();
        glib::idle_add_local_once(move || {
            if agent.inner.active.borrow().is_none() {
                agent.show_next();
            }
        });
    }

    fn set_status(&self, text: &str, class: &str) {
        if let Some(d) = self.inner.dialog.borrow().as_ref() {
            d.status.set_text(text.trim());
            d.status.set_visible(!text.trim().is_empty());
            for c in ["polkit-status-info", "polkit-status-fail"] {
                d.status.remove_css_class(c);
            }
            d.status.add_css_class(class);
        }
    }

    fn build_dialog(&self, req: &Request) -> Dialog {
        let show_details = self.inner.config.borrow().show_details;

        let window = gtk4::Window::new();
        window.set_decorated(false);
        window.add_css_class("polkit-window");
        window.init_layer_shell();
        window.set_namespace(Some("laishell-polkit"));
        window.set_layer(Layer::Overlay);
        window.set_keyboard_mode(KeyboardMode::Exclusive);
        window.set_exclusive_zone(-1);
        for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
            window.set_anchor(edge, true);
        }

        let backdrop = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        backdrop.add_css_class("polkit-backdrop");
        backdrop.set_hexpand(true);
        backdrop.set_vexpand(true);

        let card = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
        card.add_css_class("polkit-card");
        card.set_halign(gtk4::Align::Center);
        card.set_valign(gtk4::Align::Center);
        card.set_vexpand(true);
        card.set_size_request(420, -1);

        let header = gtk4::Box::new(gtk4::Orientation::Horizontal, 14);
        header.add_css_class("polkit-header");
        let icon = gtk4::Label::new(Some("󰌾"));
        icon.add_css_class("polkit-icon");
        icon.set_size_request(44, 44);
        icon.set_halign(gtk4::Align::Center);
        icon.set_valign(gtk4::Align::Center);
        header.append(&icon);

        let titles = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
        titles.set_hexpand(true);
        titles.set_valign(gtk4::Align::Center);
        let title = gtk4::Label::new(Some("Authentication required"));
        title.add_css_class("polkit-title");
        title.set_xalign(0.0);
        titles.append(&title);
        let message = gtk4::Label::new(Some(&req.message));
        message.add_css_class("polkit-message");
        message.set_xalign(0.0);
        message.set_wrap(true);
        message.set_max_width_chars(48);
        titles.append(&message);
        header.append(&titles);
        card.append(&header);

        if show_details {
            let mut rows = vec![("Action".to_string(), req.action_id.clone())];
            for key in ["program", "command_line", "polkit.caller-pid"] {
                if let Some((_, v)) = req.details.iter().find(|(k, _)| k == key) {
                    rows.push((key.to_string(), v.clone()));
                }
            }
            let _ = &req.icon_name;
            let details = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
            details.add_css_class("polkit-details");
            for (key, value) in rows {
                let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
                row.add_css_class("polkit-detail-row");
                let k = gtk4::Label::new(Some(&key));
                k.add_css_class("polkit-detail-key");
                k.set_xalign(0.0);
                k.set_yalign(0.0);
                k.set_width_chars(10);
                row.append(&k);
                let v = gtk4::Label::new(Some(&value));
                v.add_css_class("polkit-detail-value");
                v.set_xalign(0.0);
                v.set_hexpand(true);
                v.set_wrap(true);
                v.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
                v.set_max_width_chars(40);
                v.set_selectable(false);
                row.append(&v);
                details.append(&row);
            }
            card.append(&details);
        }

        let identity_picker = if req.identities.len() > 1 {
            let names: Vec<String> = req.identities.iter().map(Identity::label).collect();
            let refs: Vec<&str> = names.iter().map(String::as_str).collect();
            let picker = gtk4::DropDown::from_strings(&refs);
            picker.add_css_class("polkit-identity");
            let agent = self.clone();
            picker.connect_selected_notify(move |p| {
                let next = {
                    let active = agent.inner.active.borrow();
                    active.as_ref().and_then(|r| {
                        r.identities
                            .get(p.selected() as usize)
                            .map(|i| (i.clone(), r.cookie.clone()))
                    })
                };
                if let Some((identity, cookie)) = next {
                    agent.set_status("", "polkit-status-info");
                    agent.start_session(&identity, &cookie);
                }
            });
            card.append(&picker);
            Some(picker)
        } else {
            let who = gtk4::Label::new(Some(&format!(
                "Authenticate as {}",
                req.identities[0].label()
            )));
            who.add_css_class("polkit-who");
            who.set_xalign(0.0);
            card.append(&who);
            None
        };

        let prompt = gtk4::Label::new(Some("Password"));
        prompt.add_css_class("polkit-prompt");
        prompt.set_xalign(0.0);
        card.append(&prompt);

        let entry = gtk4::PasswordEntry::new();
        entry.add_css_class("polkit-entry");
        entry.set_show_peek_icon(true);
        entry.set_sensitive(false);
        card.append(&entry);

        let status = gtk4::Label::new(None);
        status.add_css_class("polkit-status");
        status.set_xalign(0.0);
        status.set_wrap(true);
        status.set_visible(false);
        card.append(&status);

        let buttons = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        buttons.add_css_class("polkit-footer");
        buttons.set_halign(gtk4::Align::End);
        let cancel = gtk4::Button::new();
        cancel.add_css_class("polkit-btn");
        cancel.set_child(Some(&key_label_box("Esc", "Cancel", false)));
        let auth_button = gtk4::Button::new();
        auth_button.set_child(Some(&key_label_box("↵", "Authenticate", true)));
        auth_button.add_css_class("polkit-btn");
        auth_button.add_css_class("polkit-btn-primary");
        auth_button.set_sensitive(false);
        buttons.append(&cancel);
        buttons.append(&auth_button);
        card.append(&buttons);

        backdrop.append(&card);
        window.set_child(Some(&backdrop));

        {
            let agent = self.clone();
            entry.connect_activate(move |_| agent.submit());
        }
        {
            let agent = self.clone();
            auth_button.connect_clicked(move |_| agent.submit());
        }
        {
            let agent = self.clone();
            cancel.connect_clicked(move |_| agent.cancel_by_user());
        }
        {
            let keys = gtk4::EventControllerKey::new();
            keys.set_propagation_phase(gtk4::PropagationPhase::Capture);
            let agent = self.clone();
            keys.connect_key_pressed(move |_, key, _, _| {
                if key == gdk::Key::Escape {
                    agent.cancel_by_user();
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
            window.add_controller(keys);
        }

        Dialog {
            window,
            prompt,
            entry,
            status,
            auth_button,
            identity_picker,
        }
    }
}

/// A button body: a keycap (`.ui-key`) followed by the label.
fn key_label_box(key: &str, label: &str, primary: bool) -> gtk4::Box {
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    row.set_halign(gtk4::Align::Center);
    let cap = gtk4::Label::new(Some(key));
    cap.add_css_class("ui-key");
    if primary {
        cap.add_css_class("ui-key-primary");
    }
    row.append(&cap);
    row.append(&gtk4::Label::new(Some(label)));
    row
}

/// The polkit subject for this graphical session: `XDG_SESSION_ID`, else logind's display
/// session for this user (laishell usually runs as a systemd user service, outside any
/// session scope), else this process.
async fn session_subject(conn: &gio::DBusConnection) -> (String, HashMap<String, glib::Variant>) {
    let mut session_id = std::env::var("XDG_SESSION_ID")
        .ok()
        .filter(|s| !s.is_empty());
    if session_id.is_none() {
        let reply = conn
            .call_future(
                Some("org.freedesktop.login1"),
                "/org/freedesktop/login1/user/self",
                "org.freedesktop.DBus.Properties",
                "Get",
                Some(&("org.freedesktop.login1.User", "Display").to_variant()),
                None,
                gio::DBusCallFlags::NONE,
                2000,
            )
            .await;
        session_id = reply
            .ok()
            .and_then(|v| v.child_value(0).as_variant())
            .and_then(|v| v.child_value(0).get::<String>())
            .filter(|s| !s.is_empty());
    }

    let mut details = HashMap::new();
    match session_id {
        Some(id) => {
            details.insert("session-id".to_string(), id.to_variant());
            ("unix-session".to_string(), details)
        }
        None => {
            details.insert("pid".to_string(), std::process::id().to_variant());
            details.insert("start-time".to_string(), 0u64.to_variant());
            ("unix-process".to_string(), details)
        }
    }
}
