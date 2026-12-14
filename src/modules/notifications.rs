//! `i` — Notification center (`:notify clear`, `:dnd`): every notification since laishell
//! started, newest first and grouped by app. `Enter` opens one (full text and its actions),
//! `Space` runs what clicking it would do, `d` dismisses; the header card toggles do not
//! disturb and clears everything. Opening the center marks everything as read.

use crate::modules::nix::text_rows;
use crate::modules::{
    BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome,
};
use crate::system::notifications::{self as store, Notification, Urgency};
use crate::ui::components::{
    back_item, bit, chip_item, format_facts, format_keys, hero_item, panel_item,
};
use std::sync::Mutex;

const ICON_BELL: &str = "󰂚";
const ICON_QUIET: &str = "󰂛";
const ICON_CLEAR: &str = "󰎟";

pub struct NotificationsModule {
    /// The notification being shown (`None` = the list).
    open: Mutex<Option<u32>>,
}

impl Default for NotificationsModule {
    fn default() -> Self {
        Self::new()
    }
}

fn urgency_label(urgency: Urgency) -> &'static str {
    match urgency {
        Urgency::Low => "Low",
        Urgency::Normal => "Normal",
        Urgency::Critical => "Critical",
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
        .with_icon(ICON_BELL)
        .with_icon_name(n.icon_name())
        .with_section(n.app_label())
        .with_search(format!("{} {} {body}", n.app_name, n.summary))
        .with_meta("id", n.id.to_string())
        .with_meta(
            "keys",
            format_keys(&[("↵", "open"), ("Space", "click"), ("d", "dismiss")]),
        );
    if n.urgency == Urgency::Critical {
        item = item
            .with_badge("Critical", BadgeStyle::Danger)
            .with_meta("tone", "danger");
    } else if !n.read {
        item = item
            .with_badge("New", BadgeStyle::Accent)
            .with_meta("tone", "accent");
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
        let history = store::history();
        if history.is_empty() {
            return Vec::new();
        }

        // Grouped by app, apps ordered by their newest notification.
        let mut apps: Vec<String> = Vec::new();
        for n in &history {
            let a = n.app_label();
            if !apps.contains(&a) {
                apps.push(a);
            }
        }
        let mut items = Vec::with_capacity(history.len());
        for app in apps {
            items.extend(history.iter().filter(|n| n.app_label() == app).map(row));
        }
        items
    }

    /// Framed hero card (history, apps, do not disturb, popups) plus the two quick actions of
    /// the center, or the matching empty / daemon-conflict panel when there is nothing to show.
    fn header(&self) -> Vec<ModuleItem> {
        if let Some(id) = self.opened() {
            let mut header = vec![back_item("Notifications")];
            if let Some(n) = store::get(id) {
                let actions = n.actions.len().to_string();
                let when = n.time.format("%a %d %b · %H:%M").to_string();
                header.push(
                    hero_item("__hero", n.summary.clone(), ago(&n), ICON_BELL)
                        .with_meta("eyebrow", n.app_label())
                        .with_meta("on", bit(n.urgency != Urgency::Critical))
                        .with_meta(
                            "facts",
                            format_facts(&[
                                ("App", n.app_name.as_str()),
                                ("When", when.as_str()),
                                ("Urgency", urgency_label(n.urgency)),
                                ("Actions", &actions),
                            ]),
                        )
                        .with_badge(
                            urgency_label(n.urgency),
                            if n.urgency == Urgency::Critical {
                                BadgeStyle::Danger
                            } else {
                                BadgeStyle::Normal
                            },
                        ),
                );
            }
            return header;
        }

        let history = store::history();
        let dnd = store::dnd();
        let serving = store::serving();
        let mut apps: Vec<String> = Vec::new();
        for n in &history {
            let a = n.app_label();
            if !apps.contains(&a) {
                apps.push(a);
            }
        }
        let count = history.len().to_string();
        let app_count = apps.len().to_string();
        let last = history
            .first()
            .map(|n| format!("{} · {}", n.app_label(), ago(n)))
            .unwrap_or_else(|| "—".to_string());
        let (eyebrow, badge, style) = if !serving {
            (
                "Notification center · not serving",
                "Inactive",
                BadgeStyle::Warning,
            )
        } else if history.is_empty() {
            ("Notification center · quiet", "Empty", BadgeStyle::Normal)
        } else if dnd {
            (
                "Notification center · do not disturb",
                "DND",
                BadgeStyle::Accent,
            )
        } else {
            ("Notification center · live", "Live", BadgeStyle::Active)
        };
        let hero = hero_item(
            "__hero",
            if dnd {
                "Do not disturb"
            } else {
                "Notifications"
            },
            if history.is_empty() {
                "New notifications show up here automatically".to_string()
            } else {
                format!("Newest first · last from {last}")
            },
            if dnd { ICON_QUIET } else { ICON_BELL },
        )
        .with_meta("eyebrow", eyebrow)
        .with_meta("on", bit(dnd || !history.is_empty()))
        .with_meta("tone", if serving { "accent" } else { "warning" })
        .with_meta(
            "facts",
            format_facts(&[
                ("History", &count),
                ("Apps", &app_count),
                ("DND", if dnd { "on" } else { "off" }),
                ("Popups", if dnd { "critical only" } else { "all" }),
            ]),
        )
        .with_badge(badge, style);

        let mut header = vec![
            hero,
            chip_item(
                "__chip:n",
                'n',
                "Do not disturb",
                if dnd { "On" } else { "Off" },
                if dnd { ICON_QUIET } else { ICON_BELL },
                dnd,
            ),
        ];
        if !history.is_empty() {
            header.push(chip_item(
                "__chip:c",
                'c',
                "Clear all",
                format!(
                    "{count} notification{}",
                    if history.len() == 1 { "" } else { "s" }
                ),
                ICON_CLEAR,
                false,
            ));
        }
        if !serving {
            header.push(panel_item(
                "__panel:daemon",
                "Another notification daemon is running",
                "Stop swaync / mako / dunst, or set notifications.replace: true",
                "󰀦",
            ));
        } else if history.is_empty() {
            header.push(
                panel_item(
                    "__panel:empty",
                    "No notifications",
                    "New ones show up here automatically",
                    "󰂜",
                )
                .with_meta("keys", format_keys(&[("n", "do not disturb")])),
            );
        }
        header
    }

    /// Single-key quick actions from the header chips (`header_items` with a `key` meta).
    fn trigger_shortcut(&self, key: char, _ctx: &mut ModuleContext<'_>) -> ModuleOutcome {
        match key {
            'n' => Self::toggle_dnd(None),
            'c' => {
                let n = store::history().len();
                store::dismiss_all();
                ModuleOutcome::Refresh(Some(format!("Cleared {n} notification(s)")))
            }
            _ => ModuleOutcome::Stay(None),
        }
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
            .with_icon(ICON_BELL)
            .with_icon_name(n.icon_name())
            .with_section(sec.as_str())
            .with_meta("copy", n.summary.clone())
            .with_meta("keys", format_keys(&[("↵", "copy")]))];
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
                    .with_meta("action", key.clone())
                    .with_meta("keys", format_keys(&[("↵", "run")])),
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
                .with_meta("copy", text)
                .with_meta("keys", format_keys(&[("↵", "copy")])),
        );
        items.push(
            ModuleItem::new("dismiss", "Dismiss")
                .with_icon("󰅖")
                .with_section("Actions")
                .with_meta("keys", format_keys(&[("↵", "dismiss"), ("d", "dismiss")])),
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
                ("d", "dismiss"),
                ("n", "do not disturb"),
                ("c", "clear all"),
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

    fn header_items(&self) -> Vec<ModuleItem> {
        self.header()
    }

    fn activate(
        &self,
        item: Option<&ModuleItem>,
        action: ItemAction,
        ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        if action == ItemAction::Refresh {
            return ModuleOutcome::Refresh(None);
        }
        let Some(item) = item else {
            return ModuleOutcome::Stay(None);
        };
        if let Some(key) = item
            .id
            .strip_prefix("__chip:")
            .and_then(|k| k.chars().next())
        {
            return self.trigger_shortcut(key, ctx);
        }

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::components::item_role;

    /// Keys the overlay never hands to a module (movement, modes, counts).
    const RESERVED: &str = "jklhgGmq/:- 0123456789";

    #[test]
    fn chips_use_free_keys_and_the_do_not_disturb_chip_toggles() {
        let module = NotificationsModule::new();
        let cfg = crate::config::Config::default();
        let mut state = crate::config::RuntimeState::default();
        let mut ctx = ModuleContext {
            config: &cfg,
            state: &mut state,
        };
        let header = module.header();
        assert_eq!(item_role(&header[0]), "hero");
        let chips: Vec<ModuleItem> = header
            .into_iter()
            .filter(|i| item_role(i) == "chip")
            .collect();
        assert!(!chips.is_empty());
        for chip in &chips {
            let key = chip.meta["key"].chars().next().unwrap();
            assert!(
                !RESERVED.contains(key),
                "chip key `{key}` shadows navigation"
            );
        }

        // `d` stays the row action (dismiss), so do not disturb lives on its own key.
        assert!(chips.iter().all(|c| c.meta["key"] != "d"));
        let dnd = chips.iter().find(|c| c.id == "__chip:n").unwrap();
        let was_on = store::dnd();
        assert!(matches!(
            module.activate(Some(dnd), ItemAction::Select, &mut ctx),
            ModuleOutcome::Refresh(_)
        ));
        assert_eq!(store::dnd(), !was_on);
        store::set_dnd_flag(was_on);
    }

    #[test]
    fn the_detail_page_keeps_a_back_pill() {
        let module = NotificationsModule::new();
        module.set_open(Some(u32::MAX));
        let header = module.header();
        assert_eq!(item_role(&header[0]), "back");
        assert_eq!(header[0].title, "Notifications");
        assert!(header.iter().all(|i| item_role(i) != "chip"));
    }
}
