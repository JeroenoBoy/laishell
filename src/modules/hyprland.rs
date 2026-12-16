//! `h` — Hyprland: switch between Hyprland config profiles on the fly (`Enter`), edit (`l`) or
//! delete (`d`) them, create one (`n`), reload Hyprland (`r`), and choose whether Hyprland's
//! borders, group bars and shadows follow the laishell theme.
//!
//! A profile is a file in `~/.config/hypr/profiles/` loaded on top of the main config; see
//! [`crate::system::hyprconf`] for how switching works.

use crate::modules::{
    BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome,
};
use crate::system::docker::{open_in_terminal, shell_quote};
use crate::system::hyprconf::{self, Format, Paths, Profile};
use crate::system::spawn_detached;
use crate::ui::components::{chip_item, format_facts, format_keys, hero_item, switch_item};
use std::sync::Mutex;

const ICON_HYPR: &str = "\u{f359}"; // nf-linux-hyprland
const ICON_PROFILE: &str = "󰒓";
const ICON_DEFAULT: &str = "󰋜";
const ICON_NEW: &str = "󰐕";
const ICON_RELOAD: &str = "󰑓";
const ICON_FOLDER: &str = "󰉋";
const ICON_THEME: &str = "󰏘";
const ICON_SETUP: &str = "󰌹";

const SECTION_SETUP: &str = "Setup";
const SECTION_PROFILES: &str = "Profiles";
const SECTION_THEME: &str = "Theme";

const PROFILE_PREFIX: &str = "profile:";

pub struct HyprlandModule {
    header: Mutex<Vec<ModuleItem>>,
}

impl HyprlandModule {
    pub fn new(config: &crate::config::Config) -> Self {
        hyprconf::remember_paths(hyprconf::paths(&config.hyprland));
        Self {
            header: Mutex::new(Vec::new()),
        }
    }
}

/// Everything one page is built from, read once per `items()`.
struct Snapshot {
    paths: Paths,
    profiles: Vec<Profile>,
    active: Option<String>,
    included: bool,
    sync: bool,
    theme_name: String,
}

impl Snapshot {
    fn read(ctx: &ModuleContext<'_>) -> Self {
        let paths = hyprconf::paths(&ctx.config.hyprland);
        hyprconf::remember_paths(paths.clone());
        let profiles = hyprconf::list_profiles(&paths.profiles_dir, paths.format);
        // A profile whose file is gone is not active any more.
        let active = hyprconf::active_profile(&paths)
            .filter(|a| profiles.iter().any(|p| p.name.eq_ignore_ascii_case(a)));
        Self {
            included: hyprconf::is_included(&paths),
            sync: hyprconf::sync_enabled(ctx.config, ctx.state),
            theme_name: ctx
                .state
                .active_theme
                .clone()
                .unwrap_or_else(|| ctx.config.theme.clone()),
            paths,
            profiles,
            active,
        }
    }

    fn main_file(&self) -> String {
        self.paths
            .main
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
}

fn build_items(s: &Snapshot) -> Vec<ModuleItem> {
    let mut items = Vec::new();

    if !s.included {
        let line = hyprconf::include_line(&s.paths);
        items.push(
            ModuleItem::new("include", "Add the include line")
                .with_subtitle(format!(
                    "Put this at the end of {} so profiles and theme colours survive a reload",
                    s.main_file()
                ))
                .with_icon(ICON_SETUP)
                .with_section(SECTION_SETUP)
                .with_badge("Setup", BadgeStyle::Warning)
                .with_search("include setup line source")
                .with_meta("include", line)
                .with_meta("keys", format_keys(&[("↵", "copy line")])),
        );
    }

    let default_active = s.active.is_none();
    let mut default = ModuleItem::new(PROFILE_PREFIX, "Default")
        .with_subtitle(format!("Only {}", s.main_file()))
        .with_icon(ICON_DEFAULT)
        .with_section(SECTION_PROFILES)
        .with_search("default base main none")
        .with_meta(
            "keys",
            format_keys(if default_active {
                &[]
            } else {
                &[("↵", "switch")]
            }),
        );
    if default_active {
        default = default.with_badge("Active", BadgeStyle::Active);
    }
    items.push(default);

    for p in &s.profiles {
        let active = s
            .active
            .as_deref()
            .is_some_and(|a| a.eq_ignore_ascii_case(&p.name));
        let subtitle = if p.description.is_empty() {
            hyprconf::home_relative(&p.path)
        } else {
            p.description.clone()
        };
        let keys: &[(&str, &str)] = if active {
            &[("↵", "reapply"), ("l", "edit"), ("d", "delete")]
        } else {
            &[("↵", "switch"), ("l", "edit"), ("d", "delete")]
        };
        let mut item = ModuleItem::new(format!("{PROFILE_PREFIX}{}", p.name), p.name.clone())
            .with_subtitle(subtitle)
            .with_icon(ICON_PROFILE)
            .with_section(SECTION_PROFILES)
            .with_search(format!("{} {}", p.name, p.description))
            .with_meta("path", p.path.display().to_string())
            .with_meta("keys", format_keys(keys));
        if active {
            item = item.with_badge("Active", BadgeStyle::Active);
        }
        items.push(item);
    }

    if s.profiles.is_empty() {
        items.push(
            ModuleItem::new("new", "Create a profile")
                .with_subtitle(format!(
                    "Each profile is a .{} file in {}",
                    s.paths.format.extension(),
                    hyprconf::home_relative(&s.paths.profiles_dir)
                ))
                .with_icon(ICON_NEW)
                .with_section(SECTION_PROFILES)
                .with_meta("keys", format_keys(&[("↵", "create")])),
        );
    }

    items.push(switch_item(
        "sync",
        "Match the shell theme",
        format!(
            "Borders, group bars and shadows use the {} colours",
            s.theme_name
        ),
        ICON_THEME,
        s.sync,
        SECTION_THEME,
    ));

    items
}

fn build_header(s: &Snapshot) -> Vec<ModuleItem> {
    let profile = s.active.clone().unwrap_or_else(|| "Default".to_string());
    let description = s
        .active
        .as_deref()
        .and_then(|a| s.profiles.iter().find(|p| p.name.eq_ignore_ascii_case(a)))
        .map(|p| p.description.clone())
        .filter(|d| !d.is_empty());
    let subtitle = if !s.included {
        "Profiles last until Hyprland reloads · add the include line below".to_string()
    } else {
        description.unwrap_or_else(|| match s.active {
            Some(_) => "Loaded on top of your main config".to_string(),
            None => "Only your main config is loaded".to_string(),
        })
    };
    let theme = if s.sync {
        s.theme_name.clone()
    } else {
        "Off".to_string()
    };
    let format = match s.paths.format {
        Format::Lua => "Lua",
        Format::Conf => "hyprlang",
    };
    let include = if s.included { "Found" } else { "Missing" };

    let mut hero = hero_item("__hero", profile, subtitle, ICON_HYPR)
        .with_meta("eyebrow", "Hyprland · Profile")
        .with_meta(
            "facts",
            format_facts(&[
                ("Config", &s.main_file()),
                ("Format", format),
                ("Theme", &theme),
                ("Include", include),
            ]),
        );
    if s.included {
        hero = hero.with_meta("on", "1");
    } else {
        hero = hero
            .with_meta("tone", "warning")
            .with_badge("Setup", BadgeStyle::Warning);
    }

    vec![
        hero,
        chip_item(
            "__new",
            'n',
            "New",
            "Create a profile and open it",
            ICON_NEW,
            false,
        ),
        chip_item(
            "__reload",
            'r',
            "Reload",
            "Reload Hyprland's config",
            ICON_RELOAD,
            false,
        ),
        chip_item(
            "__folder",
            'o',
            "Folder",
            "Open the profiles folder",
            ICON_FOLDER,
            false,
        ),
    ]
}

fn edit(ctx: &ModuleContext<'_>, path: &str) -> ModuleOutcome {
    let cmd = format!("${{EDITOR:-nvim}} {}", shell_quote(path));
    let title = std::path::Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    match open_in_terminal(&ctx.config.terminal, &title, &cmd) {
        Ok(()) => ModuleOutcome::Close(None),
        Err(e) => ModuleOutcome::Error(e),
    }
}

fn switch(ctx: &ModuleContext<'_>, name: Option<&str>) -> ModuleOutcome {
    match hyprconf::switch_profile(ctx.config, ctx.state, name) {
        Ok(msg) => ModuleOutcome::Refresh(Some(msg)),
        Err(e) => ModuleOutcome::Error(e),
    }
}

impl CommandModule for HyprlandModule {
    fn id(&self) -> &str {
        "hyprland"
    }

    fn name(&self) -> &str {
        "Hyprland"
    }

    fn description(&self) -> &str {
        "Switch Hyprland config profiles and theme colours"
    }

    fn icon(&self) -> &str {
        ICON_HYPR
    }

    fn key(&self) -> char {
        'h'
    }

    fn aliases(&self) -> Vec<&str> {
        vec!["hypr", "profile", "profiles"]
    }

    fn hints(&self) -> Vec<(&'static str, &'static str)> {
        vec![
            ("j/k", "move"),
            ("Enter", "switch"),
            ("l", "edit"),
            ("d", "delete"),
            ("Esc", "back"),
        ]
    }

    fn header_items(&self) -> Vec<ModuleItem> {
        self.header.lock().map(|h| h.clone()).unwrap_or_default()
    }

    fn items(&self, ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        let snapshot = Snapshot::read(ctx);
        if let Ok(mut h) = self.header.lock() {
            *h = build_header(&snapshot);
        }
        build_items(&snapshot)
    }

    fn busy_message(&self, item: Option<&ModuleItem>, action: ItemAction) -> Option<String> {
        let item = item?;
        match action {
            ItemAction::Select if item.id.starts_with(PROFILE_PREFIX) => {
                Some(format!("Switching to {}…", item.title))
            }
            ItemAction::Select if item.id == "__reload" => Some("Reloading Hyprland…".into()),
            _ => None,
        }
    }

    fn activate(
        &self,
        item: Option<&ModuleItem>,
        action: ItemAction,
        ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        let Some(item) = item else {
            return ModuleOutcome::Stay(None);
        };
        let profile = item
            .id
            .strip_prefix(PROFILE_PREFIX)
            .map(|n| (!n.is_empty()).then_some(n));

        match (action, item.id.as_str()) {
            (ItemAction::Select, "__new" | "new") => ModuleOutcome::Prompt {
                prompt: "New profile name".into(),
                secret: false,
                context_id: "new".into(),
            },
            (ItemAction::Select, "__reload") => match hyprconf::reload() {
                Ok(()) => ModuleOutcome::Refresh(Some("Hyprland reloaded".into())),
                Err(e) => ModuleOutcome::Error(e),
            },
            (ItemAction::Select, "__folder") => {
                let dir = hyprconf::paths(&ctx.config.hyprland).profiles_dir;
                if let Err(e) = std::fs::create_dir_all(&dir) {
                    return ModuleOutcome::Error(e.to_string());
                }
                match spawn_detached("xdg-open", [dir.as_os_str()]) {
                    Ok(()) => ModuleOutcome::Close(None),
                    Err(e) => ModuleOutcome::Error(e),
                }
            }
            (ItemAction::Select | ItemAction::Copy, "include") => ModuleOutcome::CopyToClipboard {
                text: item.meta.get("include").cloned().unwrap_or_default(),
                message: "Include line copied".into(),
            },
            (ItemAction::Select | ItemAction::Toggle, "sync") => {
                let on = !hyprconf::sync_enabled(ctx.config, ctx.state);
                ctx.state.hypr_sync_theme = Some(on);
                if let Err(e) = ctx.state.save() {
                    return ModuleOutcome::Error(e);
                }
                match hyprconf::resync(ctx.config, ctx.state) {
                    Ok(()) if on => {
                        ModuleOutcome::Refresh(Some("Hyprland follows the theme".into()))
                    }
                    Ok(()) => ModuleOutcome::Refresh(Some("Hyprland keeps its own colours".into())),
                    Err(e) => ModuleOutcome::Error(e),
                }
            }
            (ItemAction::Refresh, _) => ModuleOutcome::Refresh(None),
            _ => match (action, profile) {
                (ItemAction::Select, Some(name)) => switch(ctx, name),
                (ItemAction::Increment, Some(Some(_))) => match item.meta.get("path") {
                    Some(path) => edit(ctx, path),
                    None => ModuleOutcome::Stay(None),
                },
                (ItemAction::Delete, Some(Some(name))) => {
                    if ctx.config.vim.confirm_destructive {
                        ModuleOutcome::Confirm {
                            prompt: format!("Delete the {name} profile?"),
                            action_id: format!("delete:{name}"),
                        }
                    } else {
                        self.confirm(&format!("delete:{name}"), ctx)
                    }
                }
                _ => ModuleOutcome::Stay(None),
            },
        }
    }

    fn confirm(&self, action_id: &str, ctx: &mut ModuleContext<'_>) -> ModuleOutcome {
        let Some(name) = action_id.strip_prefix("delete:") else {
            return ModuleOutcome::Stay(None);
        };
        match hyprconf::delete_profile(ctx.config, ctx.state, name) {
            Ok(msg) => ModuleOutcome::Refresh(Some(msg)),
            Err(e) => ModuleOutcome::Error(e),
        }
    }

    fn submit_prompt(
        &self,
        context_id: &str,
        input: &str,
        ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        if context_id != "new" {
            return ModuleOutcome::Stay(None);
        }
        let paths = hyprconf::paths(&ctx.config.hyprland);
        match hyprconf::create_profile(&paths, input.trim()) {
            Ok(path) => edit(ctx, &path.display().to_string()),
            Err(e) => ModuleOutcome::Error(e),
        }
    }

    /// `:hyprland <profile>`, `:hyprland default`, `:hyprland reload`.
    fn run_command(&self, args: &str, ctx: &mut ModuleContext<'_>) -> ModuleOutcome {
        match args.trim() {
            "" => ModuleOutcome::Refresh(None),
            "reload" => match hyprconf::reload() {
                Ok(()) => ModuleOutcome::Refresh(Some("Hyprland reloaded".into())),
                Err(e) => ModuleOutcome::Error(e),
            },
            "default" | "none" | "base" => switch(ctx, None),
            name => switch(ctx, Some(name)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn snapshot(included: bool, active: Option<&str>) -> Snapshot {
        let dir = PathBuf::from("/h/.config/hypr");
        Snapshot {
            paths: Paths {
                format: Format::Lua,
                main: dir.join("hyprland.lua"),
                generated: dir.join("laishell.lua"),
                profiles_dir: dir.join("profiles"),
            },
            profiles: vec![
                Profile {
                    name: "gaming".into(),
                    path: dir.join("profiles/gaming.lua"),
                    description: "No gaps, no blur".into(),
                },
                Profile {
                    name: "work".into(),
                    path: dir.join("profiles/work.lua"),
                    description: String::new(),
                },
            ],
            active: active.map(str::to_string),
            included,
            sync: true,
            theme_name: "nord".into(),
        }
    }

    #[test]
    fn rows_list_default_profiles_and_the_theme_switch() {
        let items = build_items(&snapshot(true, Some("gaming")));
        let ids: Vec<&str> = items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["profile:", "profile:gaming", "profile:work", "sync"]);
        assert_eq!(items[1].badge.as_deref(), Some("Active"));
        assert!(items[0].badge.is_none());
        assert_eq!(items[1].subtitle, "No gaps, no blur");
        assert_eq!(items[3].meta.get("on").map(String::as_str), Some("1"));
    }

    #[test]
    fn missing_include_adds_a_setup_row_and_warns() {
        let s = snapshot(false, None);
        let items = build_items(&s);
        assert_eq!(items[0].id, "include");
        assert!(items[0].meta["include"].contains("laishell.lua"));
        assert_eq!(items[1].badge.as_deref(), Some("Active"));

        let header = build_header(&s);
        assert_eq!(
            header[0].meta.get("tone").map(String::as_str),
            Some("warning")
        );
        assert_eq!(header[0].title, "Default");
    }

    #[test]
    fn chips_use_free_keys() {
        const RESERVED: &str = "jklhgGmzq/:- 0123456789";
        for chip in build_header(&snapshot(true, None))
            .iter()
            .filter(|i| i.meta.get("role").map(String::as_str) == Some("chip"))
        {
            let key = chip.meta["key"].chars().next().unwrap();
            assert!(!RESERVED.contains(key), "chip {} uses {key}", chip.id);
        }
    }

    #[test]
    fn delete_asks_first() {
        let cfg = crate::config::Config::default();
        let mut state = crate::config::RuntimeState::default();
        let mut ctx = ModuleContext {
            config: &cfg,
            state: &mut state,
        };
        let module = HyprlandModule {
            header: Mutex::new(Vec::new()),
        };
        let item = ModuleItem::new("profile:gaming", "gaming");
        assert!(matches!(
            module.activate(Some(&item), ItemAction::Delete, &mut ctx),
            ModuleOutcome::Confirm { .. }
        ));
        let default = ModuleItem::new("profile:", "Default");
        assert!(matches!(
            module.activate(Some(&default), ItemAction::Delete, &mut ctx),
            ModuleOutcome::Stay(None)
        ));
    }
}
