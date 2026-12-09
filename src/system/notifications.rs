//! Notification history shared by the notification daemon (`crate::notify`), the notification
//! center module (`i`) and the bar widget. Plain data behind a mutex, so it can be read from
//! anywhere; things that need the D-Bus connection or the pop-ups (dismissing, running an
//! action) are sent to the daemon through [`request`].

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, OnceLock};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Urgency {
    Low,
    Normal,
    Critical,
}

impl Urgency {
    pub fn from_byte(b: u8) -> Self {
        match b {
            0 => Urgency::Low,
            2 => Urgency::Critical,
            _ => Urgency::Normal,
        }
    }
}

/// An app-supplied picture (album art, an avatar…).
#[derive(Debug, Clone, PartialEq)]
pub enum Image {
    /// A file path or icon name.
    Path(String),
    /// Raw pixels from the `image-data` hint.
    Pixels {
        width: i32,
        height: i32,
        stride: i32,
        alpha: bool,
        data: Arc<Vec<u8>>,
    },
}

#[derive(Debug, Clone)]
pub struct Notification {
    pub id: u32,
    pub app_name: String,
    /// Icon name or path the app sent (may be empty).
    pub app_icon: String,
    /// `desktop-entry` hint: the app's `.desktop` id, also an icon name for most apps.
    pub desktop_entry: Option<String>,
    pub summary: String,
    /// Body with the little markup notifications may use (`<b>`, `<i>`, `<a>`…).
    pub body: String,
    /// `(key, label)` pairs; the `default` key is what clicking the notification does.
    pub actions: Vec<(String, String)>,
    pub urgency: Urgency,
    pub image: Option<Image>,
    /// Gone once its pop-up closes (not kept in history).
    pub transient: bool,
    /// Stays after an action is invoked.
    pub resident: bool,
    pub time: chrono::DateTime<chrono::Local>,
    pub read: bool,
}

impl Notification {
    pub fn has_default_action(&self) -> bool {
        self.actions.iter().any(|(k, _)| k == "default")
    }

    /// Actions with a button (everything but `default`).
    pub fn buttons(&self) -> impl Iterator<Item = &(String, String)> {
        self.actions.iter().filter(|(k, _)| k != "default")
    }

    /// The best icon name to show for the app.
    pub fn icon_name(&self) -> Option<String> {
        let icon = self.app_icon.trim();
        if !icon.is_empty() && !icon.starts_with('/') && !icon.starts_with("file://") {
            return Some(icon.to_string());
        }
        self.desktop_entry.clone().filter(|d| !d.is_empty())
    }

    /// Body as plain text (tags removed, entities decoded), on one line.
    pub fn body_plain(&self) -> String {
        plain_text(&self.body)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }

    pub fn app_label(&self) -> String {
        if self.app_name.trim().is_empty() {
            "Notification".to_string()
        } else {
            self.app_name.clone()
        }
    }
}

#[derive(Default)]
struct Store {
    list: VecDeque<Notification>,
    next_id: u32,
    dnd: bool,
    generation: u64,
    /// Whether laishell owns the notification service.
    serving: bool,
}

static STORE: Mutex<Option<Store>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Store) -> R) -> R {
    let mut guard = STORE.lock().unwrap_or_else(|e| e.into_inner());
    let store = guard.get_or_insert_with(|| Store {
        next_id: 1,
        ..Store::default()
    });
    f(store)
}

/// Adds or (when `replaces` names a known one) replaces a notification; returns its id.
pub fn insert(mut n: Notification, replaces: u32, limit: usize) -> u32 {
    with(|s| {
        s.generation += 1;
        if replaces != 0 {
            if let Some(slot) = s.list.iter_mut().find(|x| x.id == replaces) {
                n.id = replaces;
                *slot = n;
                return replaces;
            }
        }
        let id = s.next_id.max(1);
        s.next_id = id.wrapping_add(1).max(1);
        n.id = id;
        s.list.push_front(n);
        while s.list.len() > limit.max(1) {
            s.list.pop_back();
        }
        id
    })
}

pub fn get(id: u32) -> Option<Notification> {
    with(|s| s.list.iter().find(|n| n.id == id).cloned())
}

/// Removes a notification from history; `true` if it was there.
pub fn remove(id: u32) -> bool {
    with(|s| {
        let before = s.list.len();
        s.list.retain(|n| n.id != id);
        let removed = s.list.len() != before;
        if removed {
            s.generation += 1;
        }
        removed
    })
}

/// Removes everything; returns the ids that were there.
pub fn take_all() -> Vec<u32> {
    with(|s| {
        s.generation += 1;
        s.list.drain(..).map(|n| n.id).collect()
    })
}

/// Newest first.
pub fn history() -> Vec<Notification> {
    with(|s| s.list.iter().cloned().collect())
}

pub fn unread() -> usize {
    with(|s| s.list.iter().filter(|n| !n.read).count())
}

pub fn mark_all_read() {
    with(|s| {
        if s.list.iter().any(|n| !n.read) {
            s.list.iter_mut().for_each(|n| n.read = true);
            s.generation += 1;
        }
    });
}

/// Changes whenever anything above changes (for live redraws).
pub fn generation() -> u64 {
    with(|s| s.generation)
}

pub fn dnd() -> bool {
    with(|s| s.dnd)
}

pub fn set_dnd_flag(on: bool) {
    with(|s| {
        if s.dnd != on {
            s.dnd = on;
            s.generation += 1;
        }
    });
}

pub fn serving() -> bool {
    with(|s| s.serving)
}

pub fn set_serving(on: bool) {
    with(|s| {
        s.serving = on;
        s.generation += 1;
    });
}

/// What the notification center asks of the daemon.
#[derive(Debug, Clone)]
pub enum Request {
    /// Dismissed by the user: close its pop-up, tell the app.
    Dismiss(u32),
    /// Every notification was cleared.
    DismissAll(Vec<u32>),
    /// Run an action (`default` = what clicking it does).
    Invoke { id: u32, action: String },
    /// Do-not-disturb changed: hide the pop-ups that are no longer allowed.
    DndChanged,
}

static REQUESTS: OnceLock<async_channel::Sender<Request>> = OnceLock::new();

/// Called once by the daemon.
pub fn set_request_channel(tx: async_channel::Sender<Request>) {
    let _ = REQUESTS.set(tx);
}

fn request(r: Request) {
    if let Some(tx) = REQUESTS.get() {
        let _ = tx.try_send(r);
    }
}

/// Removes a notification and closes its pop-up.
pub fn dismiss(id: u32) {
    if remove(id) {
        request(Request::Dismiss(id));
    }
}

pub fn dismiss_all() {
    let ids = take_all();
    if !ids.is_empty() {
        request(Request::DismissAll(ids));
    }
}

/// Runs an action of a notification (the daemon removes it unless it is resident).
pub fn invoke(id: u32, action: &str) {
    request(Request::Invoke {
        id,
        action: action.to_string(),
    });
}

pub fn set_dnd(on: bool) {
    set_dnd_flag(on);
    request(Request::DndChanged);
}

/// Strips tags and decodes the common entities.
pub fn plain_text(markup: &str) -> String {
    let mut out = String::with_capacity(markup.len());
    let mut in_tag = false;
    for c in markup.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

/// Notification body markup → Pango markup: `<b>`, `<i>`, `<u>` are kept, links keep their
/// text, everything else is dropped; stray `&` and `<` are escaped.
pub fn pango_markup(body: &str) -> String {
    const KEEP: [&str; 6] = ["b", "/b", "i", "/i", "u", "/u"];
    let mut out = String::with_capacity(body.len() + 16);
    let mut rest = body;
    while let Some(pos) = rest.find(['<', '&']) {
        out.push_str(&rest[..pos]);
        rest = &rest[pos..];
        if rest.starts_with('&') {
            let entity_end = rest[1..].find(';').filter(|e| *e <= 8).map(|e| e + 2);
            match entity_end {
                Some(end)
                    if rest[1..end - 1]
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '#') =>
                {
                    out.push_str(&rest[..end]);
                    rest = &rest[end..];
                }
                _ => {
                    out.push_str("&amp;");
                    rest = &rest[1..];
                }
            }
            continue;
        }
        match rest.find('>') {
            Some(end) => {
                let tag = rest[1..end].trim().to_lowercase();
                let name = tag.split_whitespace().next().unwrap_or("");
                if KEEP.contains(&name) {
                    out.push('<');
                    out.push_str(name);
                    out.push('>');
                }
                rest = &rest[end + 1..];
            }
            None => {
                out.push_str("&lt;");
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(summary: &str) -> Notification {
        Notification {
            id: 0,
            app_name: "app".into(),
            app_icon: String::new(),
            desktop_entry: None,
            summary: summary.into(),
            body: String::new(),
            actions: Vec::new(),
            urgency: Urgency::Normal,
            image: None,
            transient: false,
            resident: false,
            time: chrono::Local::now(),
            read: false,
        }
    }

    #[test]
    fn insert_replace_limit_and_dismiss() {
        let a = insert(n("a"), 0, 3);
        let b = insert(n("b"), 0, 3);
        assert_ne!(a, b);
        assert_eq!(insert(n("b2"), b, 3), b);
        assert_eq!(get(b).unwrap().summary, "b2");
        let c = insert(n("c"), 0, 3);
        let d = insert(n("d"), 0, 3);
        // Only three are kept: the oldest (a) went.
        assert!(get(a).is_none());
        assert_eq!(history().first().map(|x| x.id), Some(d));
        assert!(unread() >= 3);
        mark_all_read();
        assert_eq!(unread(), 0);
        assert!(remove(c));
        assert!(!remove(c));
        assert!(!take_all().is_empty());
        assert!(history().is_empty());
    }

    #[test]
    fn markup_is_made_safe_for_pango() {
        assert_eq!(
            pango_markup("<b>Hi</b> & <a href=\"x\">link</a> <img src=\"y\"/> a<b"),
            "<b>Hi</b> &amp; link  a&lt;b"
        );
        assert_eq!(pango_markup("Tom &amp; Jerry"), "Tom &amp; Jerry");
        assert_eq!(plain_text("<i>x</i> &amp; y"), "x & y");
    }
}
