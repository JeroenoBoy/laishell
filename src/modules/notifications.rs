//! `i` — Notification center (`:notify clear`, `:dnd`): every notification since laishell
//! started, newest first and grouped by app. `Enter` opens one (full text and its actions),
//! `Space` runs what clicking it would do, `d` dismisses; the top rows toggle do not disturb
//! and clear everything. Opening the center marks everything as read.

use crate::modules::nix::text_rows;
use crate::modules::{
    BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome,
};
use crate::system::notifications::{self as store, Notification, Urgency};
use std::sync::Mutex;

pub struct NotificationsModule {
    /// The notification being shown (`None` = the list).
    open: Mutex<Option<u32>>,
}

impl Default for NotificationsModule {
    fn default() -> Self {
        Self::new()
    }
}

fn ago(n: &Notification) -> String {
    let secs = (chrono::Local::now() - n.time).num_seconds().max(0);
    match secs {
        s if s < 60 => "just now".to_string(),
        s if s < 3600 => format!("{}m ago", s / 60),
        s if s < 86_400 => format!("{}h ago", s / 3600),
        _ => n.time.format("%a %H:%M").to_string(),
    }
}

fn row(n: &Notification) -> ModuleItem {
    let body = n.body_plain();
    let sub = if body.is_empty() {
        ago(n)
    } else {
        format!("{} · {body}", ago(n))
    };
    let mut item = ModuleItem::new(format!("n:{}", n.id), n.summary.clone())
        .with_subtitle(sub)
        .with_icon("󰂚")
        .with_icon_name(n.icon_name())
        .with_section(n.app_label())
        .with_search(format!("{} {} {body}", n.app_name, n.summary))
        .with_meta("id", n.id.to_string());
    if n.urgency == Urgency::Critical {
        item = item.with_badge("Critical", BadgeStyle::Danger);
    } else if !n.read {
        item = item.with_badge("New", BadgeStyle::Accent);
    }
    item
}

impl NotificationsModule {
    pub fn new() -> Self {
        Self {
            open: Mutex::new(None),
        }
    }

    fn opened(&self) -> Option<u32> {
        self.open.lock().ok().and_then(|o| *o)
    }

    fn set_open(&self, id: Option<u32>) {
        if let Ok(mut o) = self.open.lock() {
            *o = id;
        }
    }

    fn list_items(&self) -> Vec<ModuleItem> {
        let dnd = store::dnd();
        let history = store::history();
        let mut items = vec![ModuleItem::new("dnd", "Do not disturb")
            .with_subtitle("Only critical notifications pop up; the rest wait here")
            .with_icon(if dnd { "󰂛" } else { "󰂚" })
            .with_badge(
                if dnd { "On" } else { "Off" },
                if dnd {
                    BadgeStyle::Active
                } else {
                    BadgeStyle::Normal
                },
            )
            .with_section("Notifications")];
        if !store::serving() {
            items.push(
                ModuleItem::new("not-serving", "Another notification daemon is running")
                    .with_subtitle("Stop swaync / mako / dunst, or set notifications.replace: true")
                    .with_icon("󰀦")
                    .with_badge("Inactive", BadgeStyle::Warning)
                    .with_section("Notifications"),
            );
        }
        if history.is_empty() {
            items.push(
                ModuleItem::new("empty", "No notifications")
                    .with_subtitle("New ones show up here")
                    .with_icon("󰂜")
                    .with_section("Notifications"),
            );
            return items;
        }
        items.push(
            ModuleItem::new("clear", "Clear all")
                .with_subtitle(format!(
                    "Dismiss all {} notification{}",
                    history.len(),
                    if history.len() == 1 { "" } else { "s" }
                ))
                .with_icon("󰎟")
                .with_section("Notifications"),
        );

        // Grouped by app, apps ordered by their newest notification.
        let mut apps: Vec<String> = Vec::new();
        for n in &history {
            let a = n.app_label();
            if !apps.contains(&a) {
                apps.push(a);
            }
        }
        for app in apps {
            items.extend(history.iter().filter(|n| n.app_label() == app).map(row));
        }
        items
    }

    fn detail_items(&self, id: u32) -> Vec<ModuleItem> {
        let Some(n) = store::get(id) else {
            return vec![ModuleItem::new("gone", "This notification was dismissed")
                .with_subtitle("Esc goes back")
                .with_icon("󰅚")];
        };
        let sec = n.app_label();
        let mut items = vec![ModuleItem::new("summary", n.summary.clone())
            .with_subtitle(format!(
                "{} · {} · Enter copies",
                n.time.format("%a %d %b %H:%M"),
                ago(&n)
            ))
            .with_icon("󰂚")
            .with_icon_name(n.icon_name())
            .with_section(sec.as_str())
            .with_meta("copy", n.summary.clone())];
        let body = store::plain_text(&n.body);
        if !body.trim().is_empty() {
            items.extend(text_rows("body", body.trim(), "󰦨", &sec, 90));
        }
        for (key, label) in &n.actions {
            let title = if key == "default" && label.trim().is_empty() {
                "Open".to_string()
            } else {
                label.clone()
            };
            items.push(
                ModuleItem::new(format!("action:{key}"), title)
                    .with_subtitle(if key == "default" {
                        "What clicking the notification does"
                    } else {
                        "Action from the app"
                    })
                    .with_icon("󰐊")
                    .with_section("Actions")
                    .with_meta("action", key.clone()),
            );
        }
        let text = if body.trim().is_empty() {
            n.summary.clone()
        } else {
            format!("{}\n{}", n.summary, body.trim())
        };
        items.push(
            ModuleItem::new("copy", "Copy text")
                .with_icon("󰆏")
                .with_section("Actions")
                .with_meta("copy", text),
        );
        items.push(
            ModuleItem::new("dismiss", "Dismiss")
                .with_icon("󰅖")
                .with_section("Actions"),
        );
        items
    }

    fn toggle_dnd(on: Option<bool>) -> ModuleOutcome {
        let on = on.unwrap_or(!store::dnd());
        store::set_dnd(on);
        ModuleOutcome::Refresh(Some(
            if on {
                "Do not disturb on"
            } else {
                "Do not disturb off"
            }
            .to_string(),
        ))
    }
}

impl CommandModule for NotificationsModule {
    fn id(&self) -> &str {
        "notifications"
    }

    fn name(&self) -> &str {
        "Notifications"
    }

    fn description(&self) -> &str {
        "Notification center & do not disturb (:dnd, :notify clear)"
    }

    fn icon(&self) -> &str {
        "󰂚"
    }

    fn key(&self) -> char {
        'i'
    }

    fn aliases(&self) -> Vec<&str> {
        vec!["notify", "notif", "inbox", "dnd", "nc"]
    }

    fn max_content_width(&self) -> Option<i32> {
        Some(820)
    }

    fn on_open(&self) {
        self.set_open(None);
        store::mark_all_read();
    }

    fn go_back(&self) -> bool {
        let was = self.opened().is_some();
        self.set_open(None);
        was
    }

    fn breadcrumb_suffix(&self) -> Option<String> {
        let id = self.opened()?;
        Some(
            store::get(id)
                .map(|n| n.app_label())
                .unwrap_or_else(|| "Notification".to_string()),
        )
    }

    fn live_generation(&self) -> Option<u64> {
        Some(store::generation())
    }

    fn hints(&self) -> Vec<(&'static str, &'static str)> {
        if self.opened().is_some() {
            vec![("Enter", "run / copy"), ("d", "dismiss"), ("Esc", "back")]
        } else {
            vec![
                ("Enter", "open"),
                ("Space", "click"),
                ("d", "dismiss"),
                ("/", "filter"),
                ("Esc", "back"),
            ]
        }
    }

    fn items(&self, _ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        // Arriving while the center is open counts as read.
        store::mark_all_read();
        match self.opened() {
            Some(id) => self.detail_items(id),
            None => self.list_items(),
        }
    }

    fn activate(
        &self,
        item: Option<&ModuleItem>,
        action: ItemAction,
        _ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        if action == ItemAction::Refresh {
            return ModuleOutcome::Refresh(None);
        }
        let Some(item) = item else {
            return ModuleOutcome::Stay(None);
        };

        if let Some(id) = self.opened() {
            return match (action, item.id.as_str()) {
                (ItemAction::Delete, _) | (ItemAction::Select, "dismiss") => {
                    store::dismiss(id);
                    self.set_open(None);
                    ModuleOutcome::Refresh(Some("Dismissed".to_string()))
                }
                (ItemAction::Select, _) => {
                    if let Some(key) = item.meta.get("action") {
                        store::invoke(id, key);
                        return ModuleOutcome::Close(None);
                    }
                    match item.meta.get("copy") {
                        Some(text) => ModuleOutcome::CopyToClipboard {
                            text: text.clone(),
                            message: "Copied".to_string(),
                        },
                        None => ModuleOutcome::Stay(None),
                    }
                }
                _ => ModuleOutcome::Stay(None),
            };
        }

        let id: Option<u32> = item.meta.get("id").and_then(|i| i.parse().ok());
        match (action, item.id.as_str(), id) {
            (ItemAction::Select | ItemAction::Toggle, "dnd", _) => Self::toggle_dnd(None),
            (ItemAction::Select, "clear", _) | (ItemAction::Delete, "clear", _) => {
                store::dismiss_all();
                ModuleOutcome::Refresh(Some("Cleared".to_string()))
            }
            (ItemAction::Select, _, Some(id)) => {
                self.set_open(Some(id));
                ModuleOutcome::Refresh(None)
            }
            (ItemAction::Toggle, _, Some(id)) => {
                let has_default = store::get(id).is_some_and(|n| n.has_default_action());
                if has_default {
                    store::invoke(id, "default");
                    ModuleOutcome::Close(None)
                } else {
                    self.set_open(Some(id));
                    ModuleOutcome::Refresh(Some("Nothing to click; opened it".to_string()))
                }
            }
            (ItemAction::Delete, _, Some(id)) => {
                store::dismiss(id);
                ModuleOutcome::Refresh(Some("Dismissed".to_string()))
            }
            _ => ModuleOutcome::Stay(None),
        }
    }

    /// `:dnd`, `:dnd on|off`, `:notify clear`, `:notify dnd`.
    fn run_command(&self, args: &str, _ctx: &mut ModuleContext<'_>) -> ModuleOutcome {
        let mut parts = args.split_whitespace();
        match (parts.next(), parts.next()) {
            (Some("dnd"), arg) => Self::toggle_dnd(match arg {
                Some("on" | "1" | "true" | "yes") => Some(true),
                Some("off" | "0" | "false" | "no") => Some(false),
                _ => None,
            }),
            (Some("clear" | "dismiss"), _) => {
                store::dismiss_all();
                ModuleOutcome::Refresh(Some("Notifications cleared".to_string()))
            }
            _ => ModuleOutcome::Error("Use :dnd [on|off] or :notify clear".to_string()),
        }
    }
}
