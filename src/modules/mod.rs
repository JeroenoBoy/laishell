pub mod apps;
pub mod audio;
pub mod bluetooth;
pub mod clock;
pub mod custom;
pub mod display;
pub mod docker;
pub mod emoji;
pub mod emoji_data;
pub mod files;
pub mod github;
pub mod hyprland;
pub mod lock;
pub mod monitor;
pub mod nix;
pub mod notifications;
pub mod power;
pub mod processes;
pub mod screenshot;
pub mod settings;
pub mod theme;
pub mod wallpaper;
pub mod wifi;
pub mod windows;

use crate::config::{Config, KeybindsConfig, RuntimeState, ShortcutConfig};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadgeStyle {
    Normal,
    Active,
    Accent,
    Warning,
    Danger,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModuleViewMode {
    List,
    IconGrid,
    /// Dense grid of large glyphs without per-item titles (emoji board).
    CompactGrid,
    ThumbnailGrid,
}

impl ModuleViewMode {
    pub fn is_grid(self) -> bool {
        matches!(
            self,
            Self::IconGrid | Self::CompactGrid | Self::ThumbnailGrid
        )
    }
}

#[derive(Debug, Clone)]
pub struct ModuleItem {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    /// Nerd Font glyph OR icon name (if `icon_name` is set, GTK icon theme is preferred).
    pub icon: String,
    pub icon_name: Option<String>,
    pub badge: Option<String>,
    pub badge_style: BadgeStyle,
    /// Optional 0.0..=1.0 progress bar (volume, brightness, signal, scale).
    pub progress: Option<f64>,
    /// Optional image file path for thumbnail cards (wallpapers).
    pub preview_image: Option<PathBuf>,
    /// Extra text indexed by the Vim `/` fuzzy filter.
    pub search_text: String,
    /// Arbitrary key-value payload passed back to `activate()`.
    pub meta: HashMap<String, String>,
    /// Optional small chart drawn under the subtitle in list views (system monitor).
    pub graph: Option<Graph>,
}

/// A chart on a list row: values over time, or one bar per value.
#[derive(Debug, Clone, PartialEq)]
pub struct Graph {
    /// The first series is filled; the others are drawn as lines on top.
    pub series: Vec<Vec<f64>>,
    /// Top of the scale; `None` = the largest value shown.
    pub max: Option<f64>,
    /// Points across the full width (history length), so a young history grows from the right.
    pub capacity: usize,
    /// One bar per value (per-core load) instead of an area over time.
    pub bars: bool,
}

impl Graph {
    /// An area chart of `values` over time on a fixed `0..=max` scale (`None` = auto).
    pub fn history(
        values: impl IntoIterator<Item = f64>,
        max: Option<f64>,
        capacity: usize,
    ) -> Self {
        Self {
            series: vec![values.into_iter().collect()],
            max,
            capacity,
            bars: false,
        }
    }

    /// Adds a series drawn as a line (e.g. upload next to download).
    pub fn with_line(mut self, values: impl IntoIterator<Item = f64>) -> Self {
        self.series.push(values.into_iter().collect());
        self
    }

    /// One bar per value.
    pub fn bars(values: impl IntoIterator<Item = f64>, max: Option<f64>) -> Self {
        let series: Vec<f64> = values.into_iter().collect();
        Self {
            capacity: series.len(),
            series: vec![series],
            max,
            bars: true,
        }
    }

    /// The scale's top: `max`, or the largest value (at least a tiny bit above 0).
    pub fn top(&self) -> f64 {
        self.max.unwrap_or_else(|| {
            self.series
                .iter()
                .flatten()
                .copied()
                .fold(0.0_f64, f64::max)
                .max(1e-9)
        })
    }
}

impl ModuleItem {
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        let title_str = title.into();
        let id_str = id.into();
        Self {
            search_text: title_str.clone(),
            id: id_str,
            title: title_str,
            subtitle: String::new(),
            icon: String::new(),
            icon_name: None,
            badge: None,
            badge_style: BadgeStyle::Normal,
            progress: None,
            preview_image: None,
            meta: HashMap::new(),
            graph: None,
        }
    }

    pub fn with_subtitle(mut self, s: impl Into<String>) -> Self {
        self.subtitle = s.into();
        self
    }

    pub fn with_icon(mut self, icon: impl Into<String>) -> Self {
        self.icon = icon.into();
        self
    }

    pub fn with_icon_name(mut self, name: Option<String>) -> Self {
        self.icon_name = name;
        self
    }

    pub fn with_badge(mut self, text: impl Into<String>, style: BadgeStyle) -> Self {
        self.badge = Some(text.into());
        self.badge_style = style;
        self
    }

    pub fn with_progress(mut self, p: f64) -> Self {
        self.progress = Some(p.clamp(0.0, 1.0));
        self
    }

    pub fn with_preview(mut self, path: Option<PathBuf>) -> Self {
        self.preview_image = path;
        self
    }

    pub fn with_search(mut self, text: impl Into<String>) -> Self {
        self.search_text = text.into();
        self
    }

    /// Groups the item under a heading. List and compact-grid views draw a heading
    /// whenever consecutive items change section (headings are hidden while filtering).
    pub fn with_section(self, name: impl Into<String>) -> Self {
        self.with_meta("section", name)
    }

    pub fn with_graph(mut self, graph: Graph) -> Self {
        self.graph = Some(graph);
        self
    }

    pub fn with_meta(mut self, key: impl Into<String>, val: impl Into<String>) -> Self {
        self.meta.insert(key.into(), val.into());
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemAction {
    /// `Enter`
    Select,
    /// `Space` / `t`
    Toggle,
    /// `l` / `Right`
    Increment,
    /// `h` / `Left`
    Decrement,
    /// `d`
    Delete,
    /// `r`
    Refresh,
    /// `K`: move the item one place up (reorderable lists).
    MoveUp,
    /// `J`: move the item one place down.
    MoveDown,
    /// `y` (`Ctrl-y` while searching in modules that opt in): copy what the item stands for.
    Copy,
    /// `s` (`Ctrl-s` while searching): open the item in a shell (Nix search: `nix-shell -p`).
    Shell,
}

#[derive(Debug, Clone)]
pub enum ModuleOutcome {
    Close(Option<String>),
    Refresh(Option<String>),
    Stay(Option<String>),
    Error(String),
    CopyToClipboard {
        text: String,
        message: String,
    },
    Prompt {
        prompt: String,
        secret: bool,
        context_id: String,
    },
    /// Like `Prompt` (never secret), with the input pre-filled for editing a current value.
    EditText {
        prompt: String,
        context_id: String,
        initial: String,
    },
    Confirm {
        prompt: String,
        action_id: String,
    },
    /// Copy to clipboard, then dismiss the overlay.
    CopyAndClose {
        text: String,
        message: String,
    },
    ApplyTheme(String),
    ReloadConfig,
    /// Lock / idle settings were saved to the state file: apply them, refresh, show the message.
    LockSettingsChanged(Option<String>),
    /// `o` settings were saved: rebuild the bars, refit the overlay, re-apply power settings.
    SettingsChanged(Option<String>),
    /// Active system power profile changed: update bar, live wallpaper, and shell power policy.
    PowerProfileChanged(Option<String>),
    /// Briefly flash an identifying badge (number + connector) on every connected monitor.
    IdentifyDisplays,
    /// Close the overlay and take a screenshot (open the picker, or capture every screen).
    Screenshot(crate::system::screenshot::ShotRequest),
}

pub struct ModuleContext<'a> {
    pub config: &'a Config,
    pub state: &'a mut RuntimeState,
}

/// Extensible trait for all Vim command-mode modules (both built-in and user-defined).
///
/// Implement this trait and register it with [`ModuleRegistry::register`] to add a first-class
/// Rust module, or define a declarative module in `config.yaml` under `custom_modules`.
pub trait CommandModule: Send + Sync {
    fn id(&self) -> &str;
    fn name(&self) -> &str;
    fn description(&self) -> &str;
    fn icon(&self) -> &str;
    fn key(&self) -> char;
    fn aliases(&self) -> Vec<&str> {
        Vec::new()
    }
    fn view_mode(&self) -> ModuleViewMode {
        ModuleViewMode::List
    }
    /// A list-view module that draws its items as rows of tiles: each item's `cols` meta says
    /// how many share a row in its `section`. `j/k` then move by row and `h/l` by item (as in
    /// grid views), so `h/l` no longer reach `Increment` / `Decrement`.
    fn shelf_navigation(&self) -> bool {
        false
    }
    /// Overrides the column count of a grid view (e.g. a wallpaper grid with fewer, larger cards).
    fn grid_columns(&self) -> Option<usize> {
        None
    }
    fn auto_filter(&self, _config: &Config) -> bool {
        false
    }
    /// Optional cap on how many filtered results are kept (for very large item sources).
    fn max_results(&self) -> Option<usize> {
        None
    }
    /// Optional cap applied only while searching (e.g. a broad emoji query matching thousands).
    fn max_search_results(&self) -> Option<usize> {
        None
    }
    /// Large item sources can return a prebuilt, shared list instead of building one per open.
    /// When this returns `Some`, [`items`](Self::items) is not called.
    fn shared_items(&self, _ctx: &ModuleContext<'_>) -> Option<Arc<Vec<ModuleItem>>> {
        None
    }
    /// A module that is an action rather than a page (Screenshot): opening it, by any route,
    /// runs this outcome instead of showing its items.
    fn launch(&self) -> Option<ModuleOutcome> {
        None
    }
    /// Called when the module is freshly opened (resets any nested subview state).
    fn on_open(&self) {}
    /// Called right after [`on_open`](Self::on_open) with the name the module was opened by
    /// (its id or one of its aliases), so an alias can land on a sub-page.
    fn opened_as(&self, _name: &str) {}
    /// Name of the category tab selected when the module opens (matched against item `tab` meta).
    fn initial_tab(&self) -> Option<String> {
        None
    }
    /// Id of the item selected when the module opens (asked after [`items`](Self::items));
    /// `None` = the first item.
    fn initial_selection(&self) -> Option<String> {
        None
    }
    /// Steps back one nested subview if active. Returns `true` if handled internally.
    fn go_back(&self) -> bool {
        false
    }
    /// Optional breadcrumb suffix for nested subviews (e.g. `"eDP-1 › Resolution"`).
    fn breadcrumb_suffix(&self) -> Option<String> {
        None
    }
    fn hints(&self) -> Vec<(&'static str, &'static str)> {
        vec![
            ("j/k", "move"),
            ("/", "filter"),
            ("Enter", "select"),
            ("r", "refresh"),
            ("Esc", "back"),
        ]
    }
    fn items(&self, ctx: &ModuleContext<'_>) -> Vec<ModuleItem>;

    /// Items drawn above the list by modules with their own layout (a status card, action
    /// buttons). They are not part of `j/k` navigation; one with a single-character `key` meta
    /// is a shortcut: pressing that key in Normal mode activates it (as `Select`).
    /// Asked right after every [`items`](Self::items) call.
    fn header_items(&self) -> Vec<ModuleItem> {
        Vec::new()
    }
    fn activate(
        &self,
        item: Option<&ModuleItem>,
        action: ItemAction,
        ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome;

    /// For actions that block for a while (connecting to a network…): a short message shown in
    /// the statusline *before* the action runs, so the overlay doesn't look frozen.
    fn busy_message(&self, _item: Option<&ModuleItem>, _action: ItemAction) -> Option<String> {
        None
    }

    /// Like [`busy_message`](Self::busy_message), for submitting a prompt (e.g. a Wi-Fi password).
    fn busy_prompt_message(&self, _context_id: &str) -> Option<String> {
        None
    }

    fn submit_prompt(
        &self,
        _context_id: &str,
        _input: &str,
        _ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        ModuleOutcome::Stay(None)
    }

    fn confirm(&self, _action_id: &str, _ctx: &mut ModuleContext<'_>) -> ModuleOutcome {
        ModuleOutcome::Stay(None)
    }

    /// Runs an Ex command addressed to this module (e.g. `:docker stop web` → `"docker stop web"`).
    /// The overlay opens the module first, so outcomes like `Confirm` work as usual.
    fn run_command(&self, args: &str, _ctx: &mut ModuleContext<'_>) -> ModuleOutcome {
        ModuleOutcome::Error(format!("Unknown command: {args}"))
    }

    /// Modules with live content (background jobs, followed logs) return a counter that changes
    /// whenever their items should be reloaded. The overlay polls it while the module is shown.
    fn live_generation(&self) -> Option<u64> {
        None
    }

    /// A message from finished background work, shown in the statusline (`true` = error).
    fn take_notice(&self) -> Option<(String, bool)> {
        None
    }

    /// When `true`, live reloads keep the selection on the last item if it was there (`tail -f`),
    /// and entering a nested view starts at the end.
    fn follows_tail(&self) -> bool {
        false
    }

    /// Called when a live module stops being shown (overlay closed or another module opened),
    /// so it can stop background work such as a followed log.
    fn on_hidden(&self) {}
}

/// A module as listed on the Keybinds settings page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleInfo {
    pub id: String,
    pub name: String,
    pub icon: String,
    /// The key the module ships with.
    pub default_key: char,
}

static CATALOG: Mutex<Vec<ModuleInfo>> = Mutex::new(Vec::new());

/// Every registered module (built-in and custom), in leader-menu order.
pub fn module_catalog() -> Vec<ModuleInfo> {
    CATALOG.lock().map(|c| c.clone()).unwrap_or_default()
}

/// Leader-menu sections and the modules in each, in order. Modules not listed (custom ones)
/// go under "More".
pub const LEADER_GROUPS: &[(&str, &[&str])] = &[
    (
        "Find & launch",
        &["apps", "windows", "files", "emoji", "screenshot"],
    ),
    (
        "Connections & devices",
        &["wifi", "bluetooth", "audio", "display"],
    ),
    (
        "System",
        &["monitor", "processes", "notifications", "clock"],
    ),
    ("Development", &["github", "containers", "nix"]),
    ("Look", &["wallpaper", "theme", "hyprland"]),
    ("Session", &["settings", "power"]),
];

pub struct ModuleRegistry {
    modules: Vec<Box<dyn CommandModule>>,
    /// Leader keys replacing a module's own (`None` = the module has no key).
    key_overrides: HashMap<String, Option<char>>,
    /// Leader-menu shortcuts that run a `:` command.
    shortcuts: Vec<ShortcutConfig>,
}

impl ModuleRegistry {
    pub fn empty() -> Self {
        Self {
            modules: Vec::new(),
            key_overrides: HashMap::new(),
            shortcuts: Vec::new(),
        }
    }

    /// Creates the default registry containing all built-in modules plus any custom modules from `config.yaml`.
    pub fn from_config(config: &Config) -> Self {
        let mut reg = Self::empty();
        // Registered in leader-menu order (see LEADER_GROUPS).
        reg.register(Box::new(apps::AppsModule));
        reg.register(Box::new(windows::WindowsModule::default()));
        reg.register(Box::new(files::FilesModule::new(config)));
        reg.register(Box::new(emoji::EmojiModule));
        reg.register(Box::new(screenshot::ScreenshotModule));
        reg.register(Box::new(wifi::WifiModule::default()));
        reg.register(Box::new(bluetooth::BluetoothModule::default()));
        reg.register(Box::new(audio::AudioModule::new()));
        reg.register(Box::new(display::DisplayModule::new()));
        reg.register(Box::new(monitor::MonitorModule::new()));
        reg.register(Box::new(processes::ProcessesModule::new()));
        reg.register(Box::new(notifications::NotificationsModule::new()));
        reg.register(Box::new(clock::ClockModule));
        reg.register(Box::new(github::GithubModule::new()));
        reg.register(Box::new(docker::DockerModule::new()));
        reg.register(Box::new(nix::NixModule::new()));
        reg.register(Box::new(wallpaper::WallpaperModule::new()));
        reg.register(Box::new(theme::ThemeModule));
        reg.register(Box::new(hyprland::HyprlandModule::new(config)));
        reg.register(Box::new(settings::SettingsModule::new()));
        reg.register(Box::new(power::PowerModule::new()));

        for custom_cfg in &config.custom_modules {
            reg.register(Box::new(custom::CustomCommandModule::new(
                custom_cfg.clone(),
            )));
        }

        reg
    }

    /// Registers a custom [`CommandModule`] (replacing any existing module with the same ID).
    pub fn register(&mut self, module: Box<dyn CommandModule>) {
        if let Some(pos) = self.modules.iter().position(|m| m.id() == module.id()) {
            self.modules[pos] = module;
        } else {
            self.modules.push(module);
        }
        self.publish_catalog();
    }

    fn publish_catalog(&self) {
        let list = self
            .modules
            .iter()
            .map(|m| ModuleInfo {
                id: m.id().to_string(),
                name: m.name().to_string(),
                icon: m.icon().to_string(),
                default_key: m.key(),
            })
            .collect();
        if let Ok(mut c) = CATALOG.lock() {
            *c = list;
        }
    }

    /// Applies leader-key overrides and leader shortcuts (`keybinds` + the Keybinds page).
    pub fn set_keybinds(&mut self, keybinds: &KeybindsConfig) {
        self.key_overrides = keybinds
            .modules
            .iter()
            .map(|(id, key)| {
                let mut chars = key.trim().chars();
                let key = match (chars.next(), chars.next()) {
                    (Some(c), None) => Some(c),
                    _ => None,
                };
                (id.to_lowercase(), key)
            })
            .collect();
        self.shortcuts = keybinds
            .shortcuts
            .iter()
            .filter(|s| !s.command.trim().is_empty())
            .cloned()
            .collect();
    }

    /// The leader key a module answers to, after overrides (`None` = no key).
    pub fn key_of(&self, module: &dyn CommandModule) -> Option<char> {
        match self.key_overrides.get(&module.id().to_lowercase()) {
            Some(over) => *over,
            None => Some(module.key()),
        }
    }

    /// Shortcuts that have a leader key, in configured order.
    pub fn leader_shortcuts(&self) -> impl Iterator<Item = (char, &ShortcutConfig)> {
        self.shortcuts
            .iter()
            .filter_map(|s| s.leader_key().map(|k| (k, s)))
    }

    pub fn shortcut_by_key(&self, key: char) -> Option<&ShortcutConfig> {
        self.leader_shortcuts()
            .find(|(k, _)| *k == key)
            .map(|(_, s)| s)
    }

    pub fn all(&self) -> &[Box<dyn CommandModule>] {
        &self.modules
    }

    /// Modules grouped for the leader menu: the sections of [`LEADER_GROUPS`], then "More".
    pub fn leader_groups(&self) -> Vec<(&str, Vec<&dyn CommandModule>)> {
        let mut out: Vec<(&str, Vec<&dyn CommandModule>)> = LEADER_GROUPS
            .iter()
            .map(|(name, ids)| {
                let list = ids
                    .iter()
                    .filter_map(|id| self.modules.iter().find(|m| m.id() == *id))
                    .map(|m| m.as_ref())
                    .collect();
                (*name, list)
            })
            .collect();
        let rest: Vec<&dyn CommandModule> = self
            .modules
            .iter()
            .filter(|m| !LEADER_GROUPS.iter().any(|(_, ids)| ids.contains(&m.id())))
            .map(|m| m.as_ref())
            .collect();
        out.push(("More", rest));
        out.retain(|(_, list)| !list.is_empty());
        out
    }

    pub fn by_id(&self, id: &str) -> Option<&dyn CommandModule> {
        // A module's own id wins over another module's alias (`monitor` is the system monitor,
        // even though the display module also answers to it).
        self.modules
            .iter()
            .find(|m| m.id().eq_ignore_ascii_case(id))
            .or_else(|| {
                self.modules
                    .iter()
                    .find(|m| m.aliases().iter().any(|a| a.eq_ignore_ascii_case(id)))
            })
            .map(|b| b.as_ref())
    }

    pub fn by_key(&self, key: char) -> Option<&dyn CommandModule> {
        self.modules
            .iter()
            .find(|m| self.key_of(m.as_ref()) == Some(key))
            .map(|b| b.as_ref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn keybinds_rebind_and_unbind_modules() {
        let mut reg = ModuleRegistry::from_config(&Config::default());
        assert_eq!(reg.by_key('n').map(|m| m.id()), Some("wifi"));
        let mut modules = BTreeMap::new();
        modules.insert("wifi".to_string(), "Y".to_string());
        modules.insert("bluetooth".to_string(), String::new());
        reg.set_keybinds(&KeybindsConfig {
            modules,
            shortcuts: vec![ShortcutConfig {
                name: "Half volume".into(),
                command: "vol 50".into(),
                leader: "z".into(),
                global: String::new(),
            }],
        });
        assert!(reg.by_key('n').is_none());
        assert_eq!(reg.by_key('Y').map(|m| m.id()), Some("wifi"));
        assert!(reg.by_key('b').is_none());
        assert_eq!(
            reg.shortcut_by_key('z').map(|s| s.command.as_str()),
            Some("vol 50")
        );
        assert!(module_catalog()
            .iter()
            .any(|m| m.id == "wifi" && m.default_key == 'n'));
    }

    #[test]
    fn ids_win_over_other_modules_aliases() {
        let reg = ModuleRegistry::from_config(&Config::default());
        assert_eq!(reg.by_id("monitor").map(|m| m.id()), Some("monitor"));
        assert_eq!(reg.by_id("Monitor").map(|m| m.id()), Some("monitor"));
        assert_eq!(reg.by_id("monitors").map(|m| m.id()), Some("display"));
        assert_eq!(
            crate::vim::parse_ex_command("m", &reg),
            crate::vim::ExCommand::OpenModule("monitor".to_string())
        );
        assert_eq!(
            crate::vim::parse_ex_command("monitor", &reg),
            crate::vim::ExCommand::OpenModule("monitor".to_string())
        );
    }

    #[test]
    fn no_alias_shadows_another_modules_id() {
        let reg = ModuleRegistry::from_config(&Config::default());
        for m in reg.all() {
            for alias in m.aliases() {
                let owner = reg
                    .all()
                    .iter()
                    .find(|o| o.id().eq_ignore_ascii_case(alias));
                assert!(
                    owner.is_none_or(|o| o.id() == m.id()),
                    "alias `{alias}` of {} is another module's id",
                    m.id()
                );
            }
        }
    }

    #[test]
    fn every_built_in_module_has_an_icon() {
        let reg = ModuleRegistry::from_config(&Config::default());
        for m in reg.all() {
            assert!(!m.icon().trim().is_empty(), "module {} has no icon", m.id());
        }
    }

    #[test]
    fn every_built_in_module_has_a_leader_section() {
        let reg = ModuleRegistry::from_config(&Config::default());
        let groups = reg.leader_groups();
        assert!(groups.iter().all(|(name, _)| *name != "More"));
        let listed: usize = groups.iter().map(|(_, l)| l.len()).sum();
        assert_eq!(listed, reg.all().len());
    }

    #[test]
    fn built_in_leader_keys_are_unique() {
        let reg = ModuleRegistry::from_config(&Config::default());
        let mut seen = std::collections::HashSet::new();
        for m in reg.all() {
            assert!(seen.insert(m.key()), "duplicate leader key {}", m.key());
        }
    }
}
