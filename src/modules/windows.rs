use crate::modules::{
    BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome, ModuleViewMode,
};
use crate::system::apps::discover_apps;
use crate::system::hyprland::{active_workspace_id, focus_window, list_clients, HyprClient};
use std::collections::HashMap;
use std::sync::Mutex;

/// Window finder: fuzzy-search every open Hyprland window and jump to it (`:fw <query>`).
/// Windows are grouped per workspace (in workspace order, scratchpads last); the window you
/// came from is selected when the finder opens, so `Enter` still switches back Alt-Tab style.
#[derive(Default)]
pub struct WindowsModule {
    /// Address of the previously focused window, picked as the starting selection.
    previous: Mutex<Option<String>>,
}

impl CommandModule for WindowsModule {
    fn id(&self) -> &str {
        "windows"
    }

    fn name(&self) -> &str {
        "Window Finder"
    }

    fn description(&self) -> &str {
        "Fuzzy-find open windows and jump to them (:fw <query>)"
    }

    fn icon(&self) -> &str {
        "󱂬"
    }

    fn key(&self) -> char {
        'g'
    }

    fn aliases(&self) -> Vec<&str> {
        vec!["fw", "window", "win", "clients"]
    }

    fn view_mode(&self) -> ModuleViewMode {
        ModuleViewMode::List
    }

    fn hints(&self) -> Vec<(&'static str, &'static str)> {
        vec![
            ("j/k", "move"),
            ("/", "search"),
            ("Enter", "go to window"),
            ("Esc", "back"),
        ]
    }

    fn initial_selection(&self) -> Option<String> {
        self.previous.lock().ok().and_then(|p| p.clone())
    }

    fn items(&self, _ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        let mut clients = list_clients();
        if let Ok(mut prev) = self.previous.lock() {
            *prev = previous_window(&clients);
        }
        if clients.is_empty() {
            return vec![ModuleItem::new("__none", "No open windows")
                .with_subtitle("Nothing to switch to (or Hyprland is not running)")
                .with_icon("󱂬")];
        }

        group_by_workspace(&mut clients);
        let current_ws = active_workspace_id();
        let apps = AppLookup::new();
        clients
            .iter()
            .map(|c| {
                let count = clients
                    .iter()
                    .filter(|o| o.workspace.id == c.workspace.id)
                    .count();
                window_item(c, &apps).with_section(workspace_section(c, count, current_ws))
            })
            .collect()
    }

    fn activate(
        &self,
        item: Option<&ModuleItem>,
        action: ItemAction,
        _ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        match action {
            ItemAction::Refresh => ModuleOutcome::Refresh(None),
            ItemAction::Select => {
                let Some(address) = item.and_then(|i| i.meta.get("address")) else {
                    return ModuleOutcome::Stay(None);
                };
                match focus_window(address) {
                    Ok(()) => ModuleOutcome::Close(None),
                    Err(e) => ModuleOutcome::Error(format!("Could not focus window: {e}")),
                }
            }
            _ => ModuleOutcome::Stay(None),
        }
    }
}

fn window_item(c: &HyprClient, apps: &AppLookup) -> ModuleItem {
    let class = if c.class.is_empty() {
        &c.initial_class
    } else {
        &c.class
    };
    let app = apps.find(class);
    let app_name = app
        .map(|a| a.name.clone())
        .unwrap_or_else(|| prettify_class(class));
    let title = if c.title.trim().is_empty() {
        app_name.clone()
    } else {
        c.title.clone()
    };

    let mut details = vec![app_name.clone()];
    if c.fullscreen > 0 {
        details.push("fullscreen".to_string());
    } else if c.floating {
        details.push("floating".to_string());
    }
    if c.xwayland {
        details.push("XWayland".to_string());
    }

    let mut item = ModuleItem::new(c.address.clone(), title.clone())
        .with_subtitle(details.join(" · "))
        .with_icon("󰖯")
        .with_icon_name(app.and_then(|a| a.icon.clone()))
        .with_search(format!(
            "{title} {app_name} {class} {} workspace {}",
            c.initial_class, c.workspace.name
        ))
        .with_meta("address", c.address.clone());
    if c.focus_history_id == 0 {
        item = item.with_badge("Current", BadgeStyle::Normal);
    }
    item
}

/// The window focused before the current one (the Alt-Tab target), else the first window.
fn previous_window(clients: &[HyprClient]) -> Option<String> {
    clients
        .iter()
        .filter(|c| c.focus_history_id >= 1)
        .min_by_key(|c| c.focus_history_id)
        .or_else(|| clients.first())
        .map(|c| c.address.clone())
}

/// Sorts windows by workspace (regular workspaces by number, scratchpads last), keeping the
/// most recently used window first within each workspace.
fn group_by_workspace(clients: &mut [HyprClient]) {
    clients.sort_by_key(|c| {
        let special = c.workspace.id < 0 || c.workspace.name.starts_with("special:");
        let recency = if c.focus_history_id < 0 {
            i32::MAX
        } else {
            c.focus_history_id
        };
        (
            special,
            c.workspace.id.abs(),
            c.workspace.name.clone(),
            recency,
        )
    });
}

/// Heading for a workspace group: `Workspace 2 · 3 windows · current`.
fn workspace_section(c: &HyprClient, count: usize, current_ws: i32) -> String {
    let mut label = workspace_label(c);
    label.push_str(&format!(
        " · {count} window{}",
        if count == 1 { "" } else { "s" }
    ));
    if c.workspace.id == current_ws {
        label.push_str(" · current");
    }
    label
}

fn workspace_label(c: &HyprClient) -> String {
    let name = &c.workspace.name;
    if let Some(special) = name.strip_prefix("special:") {
        format!("Scratchpad {special}")
    } else if name.is_empty() {
        format!("Workspace {}", c.workspace.id)
    } else {
        format!("Workspace {name}")
    }
}

/// `org.gnome.Nautilus` → `Nautilus`, `jetbrains-idea` → `Jetbrains-idea`.
fn prettify_class(class: &str) -> String {
    let base = class.rsplit('.').next().unwrap_or(class);
    let mut chars = base.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => "Window".to_string(),
    }
}

pub(crate) struct AppInfo {
    pub name: String,
    pub icon: Option<String>,
}

/// Maps a window class to its `.desktop` entry (by `StartupWMClass`, file id, reverse-DNS tail,
/// name or icon).
pub(crate) struct AppLookup {
    by_key: HashMap<String, usize>,
    apps: Vec<AppInfo>,
}

impl AppLookup {
    pub fn new() -> Self {
        let mut by_key = HashMap::new();
        let mut apps = Vec::new();
        let discovered = discover_apps(&HashMap::new());
        // `StartupWMClass` is the authoritative match, so it claims its class before any guess.
        for (idx, app) in discovered.iter().enumerate() {
            if let Some(wm) = &app.wm_class {
                by_key.entry(wm.to_lowercase()).or_insert(idx);
            }
        }
        for app in discovered {
            let idx = apps.len();
            let mut keys = vec![app.id.to_lowercase(), app.name.to_lowercase()];
            if let Some(tail) = app.id.rsplit('.').next() {
                keys.push(tail.to_lowercase());
            }
            if let Some(icon) = &app.icon {
                if !icon.starts_with('/') {
                    keys.push(icon.to_lowercase());
                }
            }
            for key in keys {
                by_key.entry(key).or_insert(idx);
            }
            apps.push(AppInfo {
                name: app.name,
                icon: app.icon,
            });
        }
        Self { by_key, apps }
    }

    /// Like [`find`](Self::find), then a prefix match for names that are cut short or carry a
    /// suffix (`idea` → `idea-ultimate`, `jetbrains-idea`), for process names.
    pub fn find_loose(&self, name: &str) -> Option<&AppInfo> {
        if let Some(app) = self.find(name) {
            return Some(app);
        }
        let lower = name.to_lowercase();
        if lower.chars().count() < 4 {
            return None;
        }
        self.by_key
            .iter()
            .filter(|(k, _)| {
                k.starts_with(&lower)
                    || k.ends_with(&format!("-{lower}"))
                    || (k.len() >= 4 && lower.starts_with(k.as_str()))
            })
            .min_by_key(|(k, _)| (k.len(), (*k).clone()))
            .map(|(_, i)| &self.apps[*i])
    }

    pub fn find(&self, class: &str) -> Option<&AppInfo> {
        let lower = class.to_lowercase();
        let tail = lower.rsplit('.').next().unwrap_or(&lower);
        [lower.as_str(), tail]
            .iter()
            .find_map(|k| self.by_key.get(*k))
            .map(|&i| &self.apps[i])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prettify_class_uses_reverse_dns_tail() {
        assert_eq!(prettify_class("org.gnome.Nautilus"), "Nautilus");
        assert_eq!(prettify_class("kitty"), "Kitty");
        assert_eq!(prettify_class(""), "Window");
    }

    fn client(addr: &str, ws: i32, name: &str, history: i32) -> HyprClient {
        serde_json::from_value(serde_json::json!({
            "address": addr,
            "workspace": { "id": ws, "name": name },
            "focusHistoryID": history,
        }))
        .unwrap()
    }

    #[test]
    fn groups_windows_per_workspace_with_scratchpads_last() {
        let mut list = vec![
            client("a", 3, "3", 0),
            client("b", -98, "special:magic", 2),
            client("c", 1, "1", 3),
            client("d", 3, "3", 1),
            client("e", 1, "1", -1),
        ];
        assert_eq!(previous_window(&list).as_deref(), Some("d"));
        group_by_workspace(&mut list);
        let order: Vec<&str> = list.iter().map(|c| c.address.as_str()).collect();
        assert_eq!(order, vec!["c", "e", "a", "d", "b"]);
        assert_eq!(
            workspace_section(&list[2], 2, 3),
            "Workspace 3 · 2 windows · current"
        );
        assert_eq!(
            workspace_section(&list[4], 1, 3),
            "Scratchpad magic · 1 window"
        );
    }
}
