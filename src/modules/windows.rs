use crate::config::Config;
use crate::modules::{
    BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome, ModuleViewMode,
};
use crate::system::apps::discover_apps;
use crate::system::hyprland::{focus_window, list_clients, HyprClient};
use std::collections::HashMap;

/// Window finder: fuzzy-search every open Hyprland window and jump to it (`:fw <query>`).
pub struct WindowsModule;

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

    fn auto_filter(&self, _config: &Config) -> bool {
        true
    }

    fn hints(&self) -> Vec<(&'static str, &'static str)> {
        vec![
            ("type", "search"),
            ("↑↓", "move"),
            ("Enter", "go to window"),
            ("Esc", "back"),
        ]
    }

    fn items(&self, _ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        let mut clients = list_clients();
        if clients.is_empty() {
            return vec![ModuleItem::new("__none", "No open windows")
                .with_subtitle("Nothing to switch to (or Hyprland is not running)")
                .with_icon("󱂬")];
        }

        // Alt-Tab order: the window you came from is first, the one already focused goes last.
        if clients.first().is_some_and(|c| c.focus_history_id == 0) {
            clients.rotate_left(1);
        }

        let apps = AppLookup::new();
        clients.iter().map(|c| window_item(c, &apps)).collect()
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

    let mut details = vec![app_name.clone(), workspace_label(c)];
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

struct AppInfo {
    name: String,
    icon: Option<String>,
}

/// Maps a window class to its `.desktop` entry (by `StartupWMClass`, file id, reverse-DNS tail,
/// name or icon).
struct AppLookup {
    by_key: HashMap<String, usize>,
    apps: Vec<AppInfo>,
}

impl AppLookup {
    fn new() -> Self {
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

    fn find(&self, class: &str) -> Option<&AppInfo> {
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
}
