use crate::modules::{
    BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome, ModuleViewMode,
};
use crate::system::apps::discover_apps;
use crate::system::hyprland::{
    active_workspace_id, focus_window, list_clients, list_workspaces, move_workspace_to_monitor,
    workspace_monitors, HyprClient,
};
use crate::ui::components::{bit, chip_item, format_facts, format_keys, hero_item, panel_item};
use std::collections::HashMap;
use std::sync::Mutex;

const ICON_WINDOW: &str = "󱂬";

/// Window finder: fuzzy-search every open Hyprland window and jump to it (`:fw <query>`).
/// Windows are grouped per workspace (in workspace order, scratchpads last); the window you
/// came from is selected when the finder opens, so `Enter` still switches back Alt-Tab style.
/// `h`/`l` on a window move its whole workspace to the previous/next monitor (`:movews`).
#[derive(Default)]
pub struct WindowsModule {
    /// Address of the previously focused window, picked as the starting selection.
    previous: Mutex<Option<String>>,
    /// Framed header (hero card + refresh chip) built by the last `items()` call.
    header: Mutex<Vec<ModuleItem>>,
}

impl WindowsModule {
    /// Single-key quick actions from the header chips (`header_items` with a `key` meta).
    fn trigger_shortcut(&self, key: char, _ctx: &mut ModuleContext<'_>) -> ModuleOutcome {
        match key {
            'r' => ModuleOutcome::Refresh(None),
            _ => ModuleOutcome::Stay(None),
        }
    }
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
        'w'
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
            ("h/l", "move workspace"),
            ("r", "refresh"),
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
        let current_ws = active_workspace_id();
        *self.header.lock().unwrap_or_else(|e| e.into_inner()) =
            window_header(&clients, current_ws);
        if clients.is_empty() {
            return Vec::new();
        }

        group_by_workspace(&mut clients);
        let apps = AppLookup::new();
        // Which monitor each workspace is on; only worth showing with more than one.
        let multi_monitor = workspace_monitors().len() > 1;
        let ws_monitor: HashMap<i32, String> = if multi_monitor {
            list_workspaces()
                .into_iter()
                .map(|w| (w.id, w.monitor))
                .collect()
        } else {
            HashMap::new()
        };
        clients
            .iter()
            .map(|c| {
                let count = clients
                    .iter()
                    .filter(|o| o.workspace.id == c.workspace.id)
                    .count();
                let monitor = ws_monitor.get(&c.workspace.id).map(String::as_str);
                window_item(c, &apps, multi_monitor)
                    .with_section(workspace_section(c, count, current_ws, monitor))
            })
            .collect()
    }

    fn header_items(&self) -> Vec<ModuleItem> {
        self.header
            .lock()
            .map(|h| h.clone())
            .unwrap_or_else(|e| e.into_inner().clone())
    }

    fn activate(
        &self,
        item: Option<&ModuleItem>,
        action: ItemAction,
        ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        if let Some(key) = item
            .and_then(|i| i.id.strip_prefix("__chip:"))
            .and_then(|k| k.chars().next())
        {
            return self.trigger_shortcut(key, ctx);
        }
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
            ItemAction::Increment | ItemAction::Decrement => {
                let Some(item) = item else {
                    return ModuleOutcome::Stay(None);
                };
                let Some(ws) = item.meta.get("workspace") else {
                    return ModuleOutcome::Error(
                        "Scratchpads follow the focused monitor and can't be moved".into(),
                    );
                };
                let forward = action == ItemAction::Increment;
                move_workspace(ws, MoveTarget::Step { forward })
            }
            _ => ModuleOutcome::Stay(None),
        }
    }

    /// `:movews <monitor|next|prev> [workspace]` (arrives as `move …`): moves a workspace, the
    /// focused one by default, to another monitor.
    fn run_command(&self, args: &str, _ctx: &mut ModuleContext<'_>) -> ModuleOutcome {
        let mut words = args.split_whitespace();
        if words.next() != Some("move") {
            return ModuleOutcome::Error(format!("Unknown command: {args}"));
        }
        let Some(target) = words.next() else {
            return ModuleOutcome::Error("Usage: :movews <monitor|next|prev> [workspace]".into());
        };
        let ws = words
            .next()
            .map(str::to_string)
            .unwrap_or_else(|| active_workspace_id().to_string());
        let target = match target.to_lowercase().as_str() {
            "next" | "right" => MoveTarget::Step { forward: true },
            "prev" | "previous" | "left" => MoveTarget::Step { forward: false },
            _ => MoveTarget::Monitor(target.to_string()),
        };
        // A command is a one-shot action (often from a hotkey): close the overlay once it's
        // done, but keep it open on errors so the message can be read.
        match move_workspace(&ws, target) {
            ModuleOutcome::Refresh(msg) | ModuleOutcome::Stay(msg) => ModuleOutcome::Close(msg),
            other => other,
        }
    }
}

/// Where `:movews` and `h`/`l` send a workspace.
enum MoveTarget {
    /// The monitor right of (`forward`) or left of the workspace's own, wrapping around.
    Step { forward: bool },
    /// A monitor by connector name (case-insensitive).
    Monitor(String),
}

/// Moves workspace `ws` (id or name) to `target` and reports where it went.
fn move_workspace(ws: &str, target: MoveTarget) -> ModuleOutcome {
    let monitors = workspace_monitors();
    if monitors.len() < 2 {
        return ModuleOutcome::Error("Only one monitor: nowhere to move the workspace".into());
    }
    let current = list_workspaces()
        .into_iter()
        .find(|w| w.id.to_string() == ws || w.name == ws)
        .map(|w| w.monitor);
    let dest = match target {
        MoveTarget::Step { forward } => neighbour_monitor(&monitors, current.as_deref(), forward),
        MoveTarget::Monitor(name) => monitors
            .iter()
            .find(|m| m.eq_ignore_ascii_case(&name))
            .cloned(),
    };
    let Some(dest) = dest else {
        return ModuleOutcome::Error(format!("No such monitor (have {})", monitors.join(", ")));
    };
    if current.as_deref() == Some(dest.as_str()) {
        return ModuleOutcome::Stay(Some(format!("Workspace {ws} is already on {dest}")));
    }
    match move_workspace_to_monitor(ws, &dest) {
        Ok(()) => ModuleOutcome::Refresh(Some(format!("Moved workspace {ws} to {dest}"))),
        Err(e) => ModuleOutcome::Error(format!("Could not move workspace {ws}: {e}")),
    }
}

/// The monitor after (or before) `current` in left-to-right order, wrapping around. A workspace
/// on an unknown monitor goes to the first (or last) one.
fn neighbour_monitor(monitors: &[String], current: Option<&str>, forward: bool) -> Option<String> {
    if monitors.is_empty() {
        return None;
    }
    let n = monitors.len();
    let idx = match current.and_then(|c| monitors.iter().position(|m| m == c)) {
        Some(i) if forward => (i + 1) % n,
        Some(i) => (i + n - 1) % n,
        None if forward => 0,
        None => n - 1,
    };
    Some(monitors[idx].clone())
}

fn is_scratchpad(c: &HyprClient) -> bool {
    c.workspace.id < 0 || c.workspace.name.starts_with("special:")
}

fn window_item(c: &HyprClient, apps: &AppLookup, multi_monitor: bool) -> ModuleItem {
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
    let keys: &[(&str, &str)] = if is_scratchpad(c) {
        &[("↵", "go to window")]
    } else {
        item = item.with_meta("workspace", c.workspace.id.to_string());
        if multi_monitor {
            &[("↵", "go to window"), ("h/l", "move workspace")]
        } else {
            &[("↵", "go to window")]
        }
    };
    item = item.with_meta("keys", format_keys(keys));
    if c.focus_history_id == 0 {
        item = item.with_badge("Current", BadgeStyle::Normal);
    }
    item
}

/// Framed hero card (window / workspace counts, the focused window, scratchpads) plus the
/// refresh chip for the window finder.
fn window_header(clients: &[HyprClient], current_ws: i32) -> Vec<ModuleItem> {
    let mut workspaces: Vec<i32> = Vec::new();
    let mut scratchpads = 0usize;
    for c in clients {
        if is_scratchpad(c) {
            scratchpads += 1;
        } else if !workspaces.contains(&c.workspace.id) {
            workspaces.push(c.workspace.id);
        }
    }
    let count = clients.len().to_string();
    let ws_count = workspaces.len().to_string();
    let active = clients
        .iter()
        .find(|c| c.focus_history_id == 0)
        .map(|c| {
            if c.title.trim().is_empty() {
                prettify_class(&c.class)
            } else {
                c.title.clone()
            }
        })
        .unwrap_or_else(|| format!("Workspace {current_ws}"));
    let scratch = if scratchpads > 0 {
        scratchpads.to_string()
    } else {
        "none".to_string()
    };

    let (title, subtitle, badge, style) = if clients.is_empty() {
        (
            "No open windows".to_string(),
            "Nothing to switch to — is Hyprland running?".to_string(),
            "Empty".to_string(),
            BadgeStyle::Normal,
        )
    } else {
        (
            format!(
                "{} open window{}",
                clients.len(),
                if clients.len() == 1 { "" } else { "s" }
            ),
            format!(
                "Across {} workspace{} · Enter jumps to a window",
                workspaces.len(),
                if workspaces.len() == 1 { "" } else { "s" }
            ),
            format!("Workspace {current_ws}"),
            BadgeStyle::Accent,
        )
    };

    let mut header = vec![
        hero_item("__hero", title, subtitle, ICON_WINDOW)
            .with_meta("eyebrow", "Window finder · live")
            .with_meta("on", bit(!clients.is_empty()))
            .with_meta(
                "facts",
                format_facts(&[
                    ("Windows", &count),
                    ("Workspaces", &ws_count),
                    ("Active", &truncate(&active, 26)),
                    ("Scratchpad", &scratch),
                ]),
            )
            .with_badge(badge, style),
        chip_item(
            "__chip:r",
            'r',
            "Refresh",
            "Re-read open windows",
            "󰑓",
            false,
        ),
    ];
    if clients.is_empty() {
        header.push(
            panel_item(
                "__panel:empty",
                "Nothing to switch to",
                "Open a window, or start Hyprland and reopen this finder",
                ICON_WINDOW,
            )
            .with_meta("keys", format_keys(&[("r", "refresh")])),
        );
    }
    header
}

/// `text` cut to `max` characters, with an ellipsis when it did not fit.
fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max.saturating_sub(1)).collect();
    format!("{cut}…")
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
        let special = is_scratchpad(c);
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

/// Heading for a workspace group: `Workspace 2 · 3 windows · DP-1 · current` (the monitor only
/// when there is more than one).
fn workspace_section(
    c: &HyprClient,
    count: usize,
    current_ws: i32,
    monitor: Option<&str>,
) -> String {
    let mut label = workspace_label(c);
    label.push_str(&format!(
        " · {count} window{}",
        if count == 1 { "" } else { "s" }
    ));
    if let Some(m) = monitor.filter(|m| !m.is_empty()) {
        label.push_str(&format!(" · {m}"));
    }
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
            workspace_section(&list[2], 2, 3, None),
            "Workspace 3 · 2 windows · current"
        );
        assert_eq!(
            workspace_section(&list[2], 2, 3, Some("DP-2")),
            "Workspace 3 · 2 windows · DP-2 · current"
        );
        assert_eq!(
            workspace_section(&list[4], 1, 3, None),
            "Scratchpad magic · 1 window"
        );
    }

    #[test]
    fn neighbour_monitor_wraps_both_ways() {
        let mons: Vec<String> = ["eDP-1", "DP-1", "DP-2"].map(String::from).to_vec();
        assert_eq!(
            neighbour_monitor(&mons, Some("eDP-1"), true).as_deref(),
            Some("DP-1")
        );
        assert_eq!(
            neighbour_monitor(&mons, Some("DP-2"), true).as_deref(),
            Some("eDP-1")
        );
        assert_eq!(
            neighbour_monitor(&mons, Some("eDP-1"), false).as_deref(),
            Some("DP-2")
        );
        assert_eq!(
            neighbour_monitor(&mons, None, false).as_deref(),
            Some("DP-2")
        );
        assert_eq!(neighbour_monitor(&[], Some("DP-1"), true), None);
    }

    #[test]
    fn only_regular_workspaces_are_movable() {
        let apps = AppLookup {
            by_key: HashMap::new(),
            apps: Vec::new(),
        };
        let normal = window_item(&client("a", 3, "3", 0), &apps, true);
        assert_eq!(normal.meta.get("workspace").map(String::as_str), Some("3"));
        assert!(normal.meta["keys"].contains("move workspace"));
        let scratch = window_item(&client("b", -98, "special:magic", 1), &apps, true);
        assert!(!scratch.meta.contains_key("workspace"));
        assert!(!scratch.meta["keys"].contains("move workspace"));
    }

    fn role(item: &ModuleItem) -> Option<&str> {
        item.meta.get("role").map(String::as_str)
    }

    #[test]
    fn header_summarises_windows_and_workspaces() {
        let empty = window_header(&[], 2);
        assert_eq!(role(&empty[0]), Some("hero"));
        assert_eq!(empty[0].title, "No open windows");
        assert!(empty.iter().any(|i| role(i) == Some("panel")));
        assert!(empty.iter().any(|i| i.meta.contains_key("key")));

        let clients = vec![client("a", 3, "3", 0), client("b", -98, "special:magic", 2)];
        let header = window_header(&clients, 3);
        assert_eq!(role(&header[0]), Some("hero"));
        assert_eq!(header[0].title, "2 open windows");
        let facts = header[0].meta.get("facts").cloned().unwrap_or_default();
        assert!(facts.contains("Windows\t2"), "{facts}");
        assert!(facts.contains("Workspaces\t1"), "{facts}");
        assert!(facts.contains("Scratchpad\t1"), "{facts}");
        assert!(header
            .iter()
            .any(|i| i.meta.get("key").map(String::as_str) == Some("r")));
        assert!(!header.iter().any(|i| role(i) == Some("panel")));
    }
}
