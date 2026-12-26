use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

/// Top-level portable YAML configuration (`~/.config/laishell/config.yaml`).
///
/// Generated automatically by the Nix Home Manager module (`programs.laishell.settings`)
/// or written directly by hand on any Linux distribution.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Active theme name (built-in preset or user-defined entry in `themes`).
    pub theme: String,
    /// Terminal emulator used for `.desktop` apps with `Terminal=true`.
    pub terminal: String,
    /// Optional shell command executed when switching themes.
    /// Supports placeholders: `{name}`, `{bg}`, `{bg_alt}`, `{fg}`, `{accent}`, `{accent2}`.
    pub on_theme_change: Option<String>,
    /// Font family used across bar & overlay.
    pub font_family: String,
    /// Base font size in pixels.
    pub font_size: u32,
    /// Vim modal behavior settings.
    pub vim: VimConfig,
    /// Top/bottom bar layout and widget settings.
    pub bar: BarConfig,
    /// Wallpaper scanner and static/animated engine settings.
    pub wallpaper: WallpaperConfig,
    /// Power / lock command overrides.
    pub power: PowerConfig,
    /// Built-in lockscreen (`laishell lock`).
    pub lock: LockConfig,
    /// Built-in polkit authentication agent (password pop-up for `pkexec`, `systemctl`, …).
    pub polkit: PolkitConfig,
    /// Auto lock, screen-off and suspend after inactivity (replaces hypridle).
    pub idle: IdleConfig,
    /// Clock, timers & stopwatch module (`k`) and the `timer` bar widget.
    pub clock: ClockConfig,
    /// Nix search module (`n`).
    pub nix: NixConfig,
    /// System monitor module (`m`).
    pub monitor: MonitorConfig,
    /// Leader keys of modules and user shortcuts (leader keys and global Hyprland hotkeys).
    pub keybinds: KeybindsConfig,
    /// Built-in notification daemon (pop-ups, history, do not disturb).
    pub notifications: NotificationsConfig,
    /// GitHub module (`h`): pull requests and issues through the `gh` CLI.
    pub github: GithubConfig,
    /// Hyprland module (`y`): config profiles and theme colours for Hyprland.
    pub hyprland: HyprlandConfig,
    /// Screenshot picker (`S`): where captures go and what happens after one.
    pub screenshot: ScreenshotConfig,
    /// User-defined or overridden theme palettes.
    pub themes: HashMap<String, ThemePalette>,
    /// User-defined extensible command-mode modules.
    pub custom_modules: Vec<CustomModuleConfig>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            theme: "laios".to_string(),
            terminal: "kitty".to_string(),
            on_theme_change: None,
            font_family: "JetBrainsMono Nerd Font".to_string(),
            font_size: 11,
            vim: VimConfig::default(),
            bar: BarConfig::default(),
            wallpaper: WallpaperConfig::default(),
            power: PowerConfig::default(),
            lock: LockConfig::default(),
            polkit: PolkitConfig::default(),
            idle: IdleConfig::default(),
            clock: ClockConfig::default(),
            nix: NixConfig::default(),
            monitor: MonitorConfig::default(),
            keybinds: KeybindsConfig::default(),
            notifications: NotificationsConfig::default(),
            github: GithubConfig::default(),
            hyprland: HyprlandConfig::default(),
            screenshot: ScreenshotConfig::default(),
            themes: HashMap::new(),
            custom_modules: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct VimConfig {
    /// View opened when running `laishell toggle` (e.g. `"apps"`, `"leader"`, or any module id).
    pub default_view: String,
    /// Automatically enter FILTER mode when opening the App Launcher (`a` / `Space`).
    pub auto_filter_apps: bool,
    /// Render the App Launcher as a GNOME-style large icon grid (`true`) or compact list (`false`).
    pub apps_grid: bool,
    /// Columns in the GNOME-style App Launcher icon grid. `0` (default) = fit to the screen width.
    pub app_grid_columns: u32,
    /// Close the overlay automatically after launching an app.
    pub close_on_launch: bool,
    /// Require confirmation before running destructive power actions (shutdown/reboot/logout).
    pub confirm_destructive: bool,
    /// No longer used: the leader menu fits its tiles to the content width.
    pub leader_columns: u32,
    /// Show Vim-style hybrid line numbers in list menus: the selected row shows its position
    /// (for `12G`), the others their distance from it (for `5j` / `3k`).
    pub relative_numbers: bool,
    /// Width of the centered content column inside the full-screen overlay (clamped to the screen).
    /// The same for every view; `0` (default) = 1120px.
    pub overlay_width: i32,
    /// How the overlay appears and disappears.
    pub open_animation: OpenAnimation,
    /// How the content changes when switching modules, pages or tabs.
    pub switch_animation: SwitchAnimation,
    /// Speed of the open and switch animations.
    pub animation_speed: AnimationSpeed,
    /// Directories indexed by the file finder (`~` allowed). Empty means your home directory.
    pub file_roots: Vec<String>,
}

impl Default for VimConfig {
    fn default() -> Self {
        Self {
            default_view: "apps".to_string(),
            auto_filter_apps: true,
            apps_grid: true,
            app_grid_columns: 0,
            close_on_launch: true,
            confirm_destructive: true,
            leader_columns: 3,
            relative_numbers: true,
            overlay_width: 0,
            open_animation: OpenAnimation::default(),
            switch_animation: SwitchAnimation::default(),
            animation_speed: AnimationSpeed::default(),
            file_roots: Vec::new(),
        }
    }
}

/// Overlay open / close animation (`vim.open_animation`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OpenAnimation {
    None,
    /// The overlay fades in.
    Fade,
    /// Top bar, content and statusline glide up one after another.
    Rise,
    /// The content grows out of the centre.
    #[default]
    Zoom,
    /// The content falls in from above and settles with a small bounce.
    Drop,
    /// The content comes into focus out of a blur.
    Focus,
}

impl OpenAnimation {
    pub const ALL: [Self; 6] = [
        Self::None,
        Self::Fade,
        Self::Rise,
        Self::Zoom,
        Self::Drop,
        Self::Focus,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "Off",
            Self::Fade => "Fade",
            Self::Rise => "Rise",
            Self::Zoom => "Zoom",
            Self::Drop => "Drop",
            Self::Focus => "Focus",
        }
    }
}

/// Animation between modules, pages and tabs (`vim.switch_animation`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SwitchAnimation {
    None,
    /// Cross-fade.
    Fade,
    /// Sideways: a deeper page comes in from the right, going back from the left.
    #[default]
    Slide,
    /// Rises in going deeper, sinks in going back.
    Lift,
    /// Zooms in going deeper, out going back.
    Zoom,
    /// Sharpens out of a blur.
    Blur,
}

impl SwitchAnimation {
    pub const ALL: [Self; 6] = [
        Self::None,
        Self::Fade,
        Self::Slide,
        Self::Lift,
        Self::Zoom,
        Self::Blur,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "Off",
            Self::Fade => "Fade",
            Self::Slide => "Slide",
            Self::Lift => "Lift",
            Self::Zoom => "Zoom",
            Self::Blur => "Blur",
        }
    }
}

/// Speed of the overlay animations (`vim.animation_speed`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AnimationSpeed {
    Fast,
    #[default]
    Normal,
    Relaxed,
}

impl AnimationSpeed {
    pub const ALL: [Self; 3] = [Self::Fast, Self::Normal, Self::Relaxed];

    pub fn label(self) -> &'static str {
        match self {
            Self::Fast => "Fast",
            Self::Normal => "Normal",
            Self::Relaxed => "Relaxed",
        }
    }

    /// Multiplier for the base durations.
    pub fn factor(self) -> f64 {
        match self {
            Self::Fast => 0.6,
            Self::Normal => 1.0,
            Self::Relaxed => 1.6,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BarPosition {
    Top,
    Bottom,
}

/// Layer-shell layer the bar is drawn on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BarLayer {
    /// Below all windows: fullscreen apps cover the bar (default).
    #[default]
    Bottom,
    /// Above normal windows; Hyprland may also draw it over fullscreen apps.
    Top,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BarConfig {
    pub enabled: bool,
    pub position: BarPosition,
    /// Render left/center/right as separate floating rounded islands (Quickshell style) vs a single full-width bar.
    pub floating_islands: bool,
    pub height: i32,
    pub margin_top: i32,
    pub margin_bottom: i32,
    pub margin_left: i32,
    pub margin_right: i32,
    pub spacing: i32,
    pub exclusive_zone: bool,
    /// `bottom` (default) keeps the bar underneath fullscreen windows; `top` draws it above windows.
    pub layer: BarLayer,
    /// Optional monitor connector names (e.g. `["eDP-1"]`). Empty means all monitors.
    pub monitors: Vec<String>,
    /// `strftime` format string for the `clock` widget.
    pub clock_format: String,
    /// Widgets on the left side of the bar.
    pub left: Vec<String>,
    /// Widgets in the center of the bar.
    pub center: Vec<String>,
    /// Widgets on the right side of the bar.
    pub right: Vec<String>,
    /// User-defined extensible bar widgets referenced as `custom:<id>`.
    pub custom_widgets: Vec<CustomBarWidgetConfig>,
}

impl Default for BarConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            position: BarPosition::Top,
            floating_islands: true,
            height: 20,
            margin_top: 3,
            margin_bottom: 0,
            margin_left: 4,
            margin_right: 4,
            spacing: 10,
            exclusive_zone: true,
            layer: BarLayer::Bottom,
            monitors: Vec::new(),
            clock_format: "%a %d %b %H:%M".to_string(),
            left: vec![
                "battery".to_string(),
                "memory".to_string(),
                "cpu".to_string(),
                "storage".to_string(),
                "temp".to_string(),
            ],
            center: vec!["workspaces".to_string()],
            right: vec![
                "audio".to_string(),
                "network".to_string(),
                "bluetooth".to_string(),
                "weather".to_string(),
                "clock".to_string(),
                "mode_indicator".to_string(),
            ],
            custom_widgets: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomBarWidgetConfig {
    /// Referenced in `bar.left/center/right` as `custom:<id>`.
    pub id: String,
    /// Optional Nerd Font icon prefix.
    pub icon: String,
    /// Shell command executed periodically; stdout is displayed (or parsed as JSON `{text, tooltip, class}`).
    pub exec: String,
    /// Polling interval in milliseconds.
    pub interval_ms: u64,
    /// Optional click handler: either `open:<module_id>`, `cmd:<ex_command>`, or a shell command.
    pub on_click: Option<String>,
    /// Parse command stdout as JSON (`{"text": "...", "tooltip": "...", "class": "..."}`).
    pub json: bool,
}

impl Default for CustomBarWidgetConfig {
    fn default() -> Self {
        Self {
            id: "custom".to_string(),
            icon: String::new(),
            exec: "echo ok".to_string(),
            interval_ms: 5000,
            on_click: None,
            json: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AnimationMode {
    /// Use animated video wallpaper when plugged into AC power, static image on battery.
    Auto,
    /// Always use animated wallpaper when a video file exists.
    Always,
    /// Always use static image wallpaper (`hyprpaper`).
    Never,
}

impl AnimationMode {
    pub fn next(self) -> Self {
        match self {
            Self::Auto => Self::Always,
            Self::Always => Self::Never,
            Self::Never => Self::Auto,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto (AC)",
            Self::Always => "Animated",
            Self::Never => "Static",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WallpaperConfig {
    /// Directories scanned for wallpapers (supports both folder packs & flat image/video files).
    pub directories: Vec<String>,
    /// Static vs animated policy.
    pub animation_mode: AnimationMode,
    /// Restore last active wallpaper when `laishell daemon` starts.
    pub restore_on_start: bool,
    /// `hyprpaper` fit mode (`cover`, `contain`, `tile`, `fill`).
    pub hyprpaper_fit_mode: String,
    /// Animation when the wallpaper changes: `random` (default), `none`, or one of `fade`,
    /// `zoom`, `circle`, `wipe`, `blinds`, `tiles`, `push`.
    pub transition: String,
    /// Extra options passed to `mpvpaper -o "..."`.
    pub mpvpaper_options: String,
    /// Optional power supply name in `/sys/class/power_supply/` (auto-detected if absent).
    pub ac_power_supply: Option<String>,
    /// Online search on wallhaven.cc (`/` … `Search wallhaven.cc` in the picker, `:wh <query>`).
    pub wallhaven: WallhavenConfig,
    /// Live weather-driven wallpapers (built-in pixel-art scenes + automatic collection switching).
    pub weather: WeatherWallpaperConfig,
}

impl Default for WallpaperConfig {
    fn default() -> Self {
        Self {
            directories: vec!["~/Documents/Wallpapers".to_string()],
            animation_mode: AnimationMode::Auto,
            restore_on_start: true,
            hyprpaper_fit_mode: "cover".to_string(),
            transition: "random".to_string(),
            mpvpaper_options: "no-audio --loop-file=inf --panscan=1.0".to_string(),
            ac_power_supply: Some("ACAD".to_string()),
            wallhaven: WallhavenConfig::default(),
            weather: WeatherWallpaperConfig::default(),
        }
    }
}

/// Temperature unit displayed in weather bar pill, popover, and Wallpapers -> Weather view.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WeatherTempUnit {
    #[default]
    #[serde(alias = "celsius")]
    C,
    #[serde(alias = "fahrenheit")]
    F,
    #[serde(alias = "kelvin")]
    K,
}

impl WeatherTempUnit {
    pub fn format(self, temp_c: f32) -> String {
        match self {
            Self::C => format!("{}°C", temp_c.round() as i32),
            Self::F => format!("{}°F", (temp_c * 9.0 / 5.0 + 32.0).round() as i32),
            Self::K => format!("{} K", (temp_c + 273.15).round() as i32),
        }
    }

    pub fn format_short(self, temp_c: f32) -> String {
        match self {
            Self::C => format!("{}°", temp_c.round() as i32),
            Self::F => format!("{}°", (temp_c * 9.0 / 5.0 + 32.0).round() as i32),
            Self::K => format!("{}K", (temp_c + 273.15).round() as i32),
        }
    }
}

/// Weather-reactive wallpaper settings (`wallpaper.weather` in `config.yaml`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WeatherWallpaperConfig {
    /// Fetch live weather in the background for live scenes, auto-switching, and the bar widget.
    pub enabled: bool,
    /// Automatically switch wallpapers from your collection (or built-in weather scenes) when
    /// live weather or day/night changes.
    pub auto_switch: bool,
    /// Optional city / place name (e.g. `"Trondheim"` or `"Amsterdam"`). When unset and
    /// `latitude`/`longitude` are unset, location is auto-detected via IP geolocation.
    pub location: Option<String>,
    /// Optional explicit latitude in degrees (-90..90). Must be paired with `longitude`.
    pub latitude: Option<f64>,
    /// Optional explicit longitude in degrees (-180..180). Must be paired with `latitude`.
    pub longitude: Option<f64>,
    /// Temperature display unit: `c` (default), `f`, or `k`.
    pub temp_unit: WeatherTempUnit,
    /// Forecast refresh interval in minutes (minimum 5).
    pub refresh_minutes: u32,
    /// Weather-to-wallpaper mapping for `auto_switch`.
    /// Keys may be specific (`clear_day`, `clear_night`, `rain_night`, `clear_dawn`, `clear_dusk`)
    /// or general (`clear`, `partly_cloudy`, `cloudy`, `fog`, `rain`, `snow`, `storm`, `day`,
    /// `night`, `default`). Values may be a wallpaper name/id, pack/folder name, or a built-in
    /// live scene id (`weather:fjord`, `weather:harbor`, `weather:tarn`).
    pub rules: HashMap<String, String>,
}

impl Default for WeatherWallpaperConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            auto_switch: false,
            location: None,
            latitude: None,
            longitude: None,
            temp_unit: WeatherTempUnit::C,
            refresh_minutes: 15,
            rules: HashMap::new(),
        }
    }
}

/// wallhaven.cc search (see https://wallhaven.cc/help/api).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WallhavenConfig {
    /// Optional API key (account settings on wallhaven.cc); needed for NSFW purity.
    pub api_key: Option<String>,
    /// General / anime / people as three 0/1 flags (`110` = general and anime).
    pub categories: String,
    /// SFW / sketchy / NSFW as three 0/1 flags (`100` = SFW only).
    pub purity: String,
    /// `relevance`, `date_added`, `views`, `favorites`, `toplist` or `random`.
    pub sorting: String,
    /// Smallest resolution, e.g. `1920x1080` (`""` = any).
    pub atleast: String,
    /// Aspect ratios, e.g. `16x9,16x10` (`""` = any).
    pub ratios: String,
    /// Where downloads go (default: a `wallhaven` folder in the first wallpaper directory).
    pub download_dir: Option<String>,
}

impl Default for WallhavenConfig {
    fn default() -> Self {
        Self {
            api_key: None,
            categories: "111".to_string(),
            purity: "100".to_string(),
            sorting: "relevance".to_string(),
            atleast: "1920x1080".to_string(),
            ratios: String::new(),
            download_dir: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PowerConfig {
    pub lock_cmd: String,
    pub suspend_cmd: String,
    pub hibernate_cmd: String,
    pub logout_cmd: String,
    pub reboot_cmd: String,
    pub shutdown_cmd: String,
    /// In power-saver mode, pause animated video wallpapers (when `wallpaper.animation_mode`
    /// is `auto`), skip shell animations and transitions, and poll bar/monitor stats less often.
    pub adapt_shell: bool,
    /// Optional shell command run whenever the active power profile changes.
    /// Placeholder: `{profile}` (`power-saver`, `balanced`, `performance`).
    pub on_profile_change: Option<String>,
}

impl Default for PowerConfig {
    fn default() -> Self {
        Self {
            lock_cmd: "laishell lock".to_string(),
            suspend_cmd: "systemctl suspend".to_string(),
            hibernate_cmd: "sh -c 'laishell lock & sleep 1 && systemctl hibernate'".to_string(),
            logout_cmd: "hyprctl dispatch 'hl.dsp.exit()' | grep -qx ok || hyprctl dispatch exit"
                .to_string(),
            reboot_cmd: "systemctl reboot".to_string(),
            shutdown_cmd: "systemctl poweroff".to_string(),
            adapt_shell: true,
            on_profile_change: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemePalette {
    pub bg: String,
    pub bg_alt: String,
    pub surface: String,
    pub border: String,
    pub fg: String,
    pub fg_muted: String,
    pub accent: String,
    pub accent2: String,
    pub success: String,
    pub warning: String,
    pub danger: String,
    pub bar_opacity: f64,
    pub overlay_opacity: f64,
    pub radius: u32,
}

impl Default for ThemePalette {
    fn default() -> Self {
        // Matches Quickshell Theme.qml (gray1..gray8, txt1, blue2, green2, yellow, red2)
        Self {
            bg: "#111122".to_string(),
            bg_alt: "#222233".to_string(),
            surface: "#333344".to_string(),
            border: "#222233".to_string(),
            fg: "#ccccff".to_string(),
            fg_muted: "#8888aa".to_string(),
            accent: "#0066dd".to_string(),
            accent2: "#00bb88".to_string(),
            success: "#00bb88".to_string(),
            warning: "#aa5500".to_string(),
            danger: "#cc0022".to_string(),
            bar_opacity: 0.90,
            overlay_opacity: 0.80,
            radius: 8,
        }
    }
}

/// Declarative custom command-mode module defined in `config.yaml`.
///
/// Users can supply either static `items` or a `list_cmd` shell command that emits either:
/// - JSON array of `{ "id": "...", "title": "...", "subtitle": "...", "badge": "...", "value": "..." }`
/// - or newline-delimited `id\ttitle\tsubtitle` (or plain lines).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomModuleConfig {
    pub id: String,
    pub name: String,
    pub description: String,
    pub icon: String,
    /// Single leader key in Normal mode (e.g. `'r'`, `'c'`, `'m'`).
    pub key: char,
    /// Optional Ex-command aliases (e.g. `["scripts", "sc"]`).
    pub aliases: Vec<String>,
    /// Static items (used when `list_cmd` is not set, or prepended before `list_cmd` items).
    pub items: Vec<CustomModuleItemConfig>,
    /// Dynamic shell command that produces items on stdout.
    pub list_cmd: Option<String>,
    /// Shell command executed on `Enter`. Placeholders: `{id}`, `{title}`, `{subtitle}`, `{value}`.
    pub on_select: Option<String>,
    /// Shell command executed on `Space` / `t` (secondary/toggle action).
    pub on_toggle: Option<String>,
    /// Shell command executed on `d` (delete action).
    pub on_delete: Option<String>,
    /// Shell command executed on `h` (decrement action).
    pub on_decrement: Option<String>,
    /// Shell command executed on `l` (increment action).
    pub on_increment: Option<String>,
    /// Whether `Enter` closes the overlay after executing `on_select`.
    pub close_on_select: bool,
    /// Automatically enter FILTER mode when opening this module.
    pub auto_filter: bool,
}

impl Default for CustomModuleConfig {
    fn default() -> Self {
        Self {
            id: "custom".to_string(),
            name: "Custom".to_string(),
            description: "User-defined module".to_string(),
            icon: "󰒓".to_string(),
            key: 'c',
            aliases: Vec::new(),
            items: Vec::new(),
            list_cmd: None,
            on_select: None,
            on_toggle: None,
            on_delete: None,
            on_decrement: None,
            on_increment: None,
            close_on_select: true,
            auto_filter: false,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomModuleItemConfig {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub badge: String,
    pub value: String,
    /// Per-item shell command override when selected.
    pub exec: Option<String>,
}

/// Persisted runtime state (`~/.cache/laishell/state.yaml`) so interactive choices
/// (theme selection, wallpaper, animation mode) survive restarts without mutating Nix-managed YAML.
///
/// Config options edited from the overlay (lock/idle settings, `o` settings) are not kept in that file
/// but in the overrides file (`~/.config/laishell/overrides.yaml`, see [`overrides_path`]).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RuntimeState {
    pub active_theme: Option<String>,
    pub active_wallpaper: Option<String>,
    pub animation_mode: Option<AnimationMode>,
    /// Runtime override for `wallpaper.weather.auto_switch` (`None` = use config value).
    pub weather_auto_switch: Option<bool>,
    pub app_launches: HashMap<String, u32>,
    /// Theme colours sent to Hyprland, set from the Hyprland module (`None` = `hyprland.sync_theme`).
    pub hypr_sync_theme: Option<bool>,
    /// Settings changed from the overlay (`o`), one group per module; these win over
    /// config.yaml. Only read from `state.yaml` to migrate older setups; saved in the overrides
    /// file.
    #[serde(skip_serializing, alias = "layout")]
    pub settings: SettingsState,
    /// Lock & idle settings where older versions kept them; moved into `settings.lock` on load.
    #[serde(skip_serializing, rename = "lock_settings")]
    legacy_lock_settings: LockSettings,
}

/// Config options changed from the overlay. They live next to `config.yaml` instead of in the
/// cache, and win over `config.yaml`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Overrides {
    /// Was `layout` before the layout page became the settings page.
    #[serde(alias = "layout")]
    settings: SettingsState,
    /// Lock & idle settings from before they became `settings.lock`.
    #[serde(skip_serializing)]
    lock_settings: LockSettings,
}

/// `~/.config/laishell/overrides.yaml`: where options edited in the overlay are saved.
pub fn overrides_path() -> PathBuf {
    config_dir().join("overrides.yaml")
}

impl RuntimeState {
    pub fn path() -> PathBuf {
        cache_dir().join("state.yaml")
    }

    pub fn load() -> Self {
        let mut state: Self = match fs::read_to_string(Self::path()) {
            Ok(content) => serde_yaml::from_str(&content).unwrap_or_default(),
            Err(_) => Self::default(),
        };
        // The overrides file wins; settings still in an older state.yaml are used until the
        // first save moves them over.
        let legacy = std::mem::take(&mut state.legacy_lock_settings);
        state.settings.adopt_legacy_lock(legacy);
        if let Ok(content) = fs::read_to_string(overrides_path()) {
            if let Ok(o) = serde_yaml::from_str::<Overrides>(&content) {
                state.settings = o.into_settings();
            }
        }
        state
    }

    pub fn save(&self) -> Result<(), String> {
        let overrides_file = overrides_path();
        // No empty overrides file is created, but an existing one is rewritten so a reset sticks.
        if !self.settings.is_empty() || overrides_file.exists() {
            write_yaml(
                &overrides_file,
                &Overrides {
                    settings: self.settings.clone(),
                    lock_settings: LockSettings::default(),
                },
            )?;
        }
        write_yaml(&Self::path(), self)
    }
}

fn write_yaml<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let yaml = serde_yaml::to_string(value).map_err(|e| e.to_string())?;
    fs::write(path, yaml).map_err(|e| e.to_string())
}

/// Directory name used before the project was renamed to LaiShell.
const LEGACY_DIR_NAME: &str = "vim-shell";

pub fn xdg_base(var: &str, fallback: &str) -> PathBuf {
    match std::env::var(var) {
        Ok(xdg) if !xdg.is_empty() => PathBuf::from(xdg),
        _ => home_dir().join(fallback),
    }
}

/// `<base>/laishell`, or the pre-rename `<base>/vim-shell` while only that one exists, so an
/// existing setup keeps working without moving any files.
fn app_dir(base: PathBuf) -> PathBuf {
    let current = base.join("laishell");
    let legacy = base.join(LEGACY_DIR_NAME);
    if !current.exists() && legacy.is_dir() {
        legacy
    } else {
        current
    }
}

pub fn config_dir() -> PathBuf {
    app_dir(xdg_base("XDG_CONFIG_HOME", ".config"))
}

pub fn cache_dir() -> PathBuf {
    app_dir(xdg_base("XDG_CACHE_HOME", ".cache"))
}

pub fn home_dir() -> PathBuf {
    std::env::var("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("/"))
}

pub fn expand_tilde(path: &str) -> PathBuf {
    if let Some(rest) = path.strip_prefix("~/") {
        home_dir().join(rest)
    } else if path == "~" {
        home_dir()
    } else {
        PathBuf::from(path)
    }
}

pub fn default_config_path() -> PathBuf {
    config_dir().join("config.yaml")
}

/// `config.yaml` sits next to `config.local.yaml`, so settings can be tried out without
/// touching a config that Home Manager (or anything else) generates.
pub fn local_config_path(config_path: &Path) -> PathBuf {
    let stem = config_path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy();
    config_path.with_file_name(format!("{stem}.local.yaml"))
}

fn read_yaml(path: &Path) -> Option<serde_yaml::Value> {
    let raw = fs::read_to_string(path).ok()?;
    match serde_yaml::from_str::<serde_yaml::Value>(&raw) {
        Ok(value) => Some(value),
        Err(err) => {
            eprintln!("laishell: failed to parse {}: {err}", path.display());
            None
        }
    }
}

/// Deep-merges `over` into `base`: maps are merged key by key, lists and scalars are replaced.
fn merge_yaml(base: &mut serde_yaml::Value, over: serde_yaml::Value) {
    match (base, over) {
        (serde_yaml::Value::Mapping(base), serde_yaml::Value::Mapping(over)) => {
            for (key, value) in over {
                match base.get_mut(&key) {
                    Some(existing) => merge_yaml(existing, value),
                    None => {
                        base.insert(key, value);
                    }
                }
            }
        }
        (base, over) => *base = over,
    }
}

pub fn load_config(path: Option<&Path>) -> (Config, PathBuf) {
    let config_path = path
        .map(Path::to_path_buf)
        .unwrap_or_else(default_config_path);

    let mut value = read_yaml(&config_path);
    let local_path = local_config_path(&config_path);
    if let Some(over) = read_yaml(&local_path) {
        match &mut value {
            Some(base) => merge_yaml(base, over),
            None => value = Some(over),
        }
    }

    let config = match value {
        Some(value) if !value.is_null() => match serde_yaml::from_value::<Config>(value) {
            Ok(cfg) => cfg,
            Err(err) => {
                eprintln!(
                    "laishell: failed to parse {}: {err}; falling back to defaults",
                    config_path.display()
                );
                Config::default()
            }
        },
        _ => Config::default(),
    };

    (config, config_path)
}

/// What is drawn behind the lockscreen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LockBackground {
    /// A blurred screenshot of each monitor (needs `grim`; falls back to `wallpaper`).
    #[default]
    Screenshot,
    /// The active laishell wallpaper (falls back to `color`).
    Wallpaper,
    /// The theme's background colour.
    Color,
    /// The image at `lock.background_image`.
    Image,
}

/// Anchor of a lockscreen element on one axis (hyprlock's `halign` / `valign`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LockAlign {
    #[serde(alias = "left", alias = "top")]
    Start,
    #[default]
    Center,
    #[serde(alias = "right", alias = "bottom")]
    End,
}

/// One piece of text on the lockscreen. Every label has its own font, so a lockscreen can mix
/// families, weights and italics the way a hyprlock config does.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LockLabel {
    /// Pango markup. Placeholders: `{user}`, `{time}`, `{date}`, and the theme colours
    /// `{fg}`, `{fg_muted}`, `{accent}`, `{accent2}`, `{success}`, `{warning}`, `{danger}`.
    pub text: String,
    /// Font family, optionally followed by weight and style, as Pango reads it
    /// (e.g. `"CaskaydiaCove Nerd Font SemiBold Italic"`). Empty = the global `font_family`.
    pub font_family: String,
    /// Size in pixels.
    pub font_size: u32,
    /// Width of the gap between words, as a fraction of the font size: `0.3` is a normal
    /// space, and monospaced fonts use about `0.6`, which makes big text read as two blocks.
    /// `0.0` keeps the font's own space.
    pub word_spacing: f64,
    /// Theme colour name (`fg`, `fg_muted`, `accent`, …) or a hex colour.
    pub color: String,
    pub halign: LockAlign,
    pub valign: LockAlign,
    /// Offset in pixels from the anchor; positive `y` moves up (like hyprlock's `position`).
    pub x: i32,
    pub y: i32,
    /// Re-render every N seconds (for `{time}` / `{date}`). `0` = never.
    pub update: u32,
    /// Only show on the monitor that has the password field.
    pub primary_only: bool,
}

impl Default for LockLabel {
    fn default() -> Self {
        Self {
            text: String::new(),
            font_family: String::new(),
            font_size: 16,
            word_spacing: 0.3,
            color: "fg".to_string(),
            halign: LockAlign::Center,
            valign: LockAlign::Center,
            x: 0,
            y: 0,
            update: 0,
            primary_only: false,
        }
    }
}

impl LockLabel {
    fn centered(text: &str, font_family: &str, font_size: u32, y: i32) -> Self {
        Self {
            text: text.to_string(),
            font_family: font_family.to_string(),
            font_size,
            y,
            ..Self::default()
        }
    }
}

/// Unlock with a fingerprint (through fprintd) instead of the password.
///
/// The reader runs on its own while the screen is locked: a matching finger unlocks straight
/// away, exactly like a correct password, and nothing else has to be typed afterwards.
/// Whichever comes first wins, so a finger and a password are never both needed.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LockFingerprintConfig {
    /// Wait for a finger. Needs fprintd running and a finger enrolled for this user; without
    /// either, only the password field shows up.
    pub enabled: bool,
    /// Shown under the field while the reader waits for a finger (the "or" in password-or-finger).
    /// Empty = nothing.
    pub ready_text: String,
    /// Shown under the field when a finger doesn't match.
    pub fail_text: String,
}

impl Default for LockFingerprintConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            ready_text: "or touch the fingerprint reader".to_string(),
            fail_text: "Fingerprint not recognised".to_string(),
        }
    }
}

/// The lockscreen password field.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LockInputConfig {
    pub width: i32,
    pub height: i32,
    pub halign: LockAlign,
    pub valign: LockAlign,
    /// Offset in pixels from the anchor; positive `y` moves up.
    pub x: i32,
    pub y: i32,
    /// Shown while the field is empty.
    pub placeholder: String,
    /// Shown in the field after a wrong password.
    pub fail_text: String,
    /// Font of the placeholder text. Empty = the global `font_family`.
    pub font_family: String,
    pub font_size: u32,
    /// Outline colour: one colour, or several separated by spaces for a gradient
    /// (theme colour names or hex, e.g. `"accent accent2"` or `"#33ccff #00ff99"`).
    pub border_color: String,
    /// Gradient direction in degrees.
    pub border_angle: f64,
    pub border_width: u32,
    /// Fill colour of the field.
    pub inner_color: String,
    /// Colour of the dots.
    pub font_color: String,
    pub placeholder_color: String,
    /// Outline while the password is checked / after a failure / while Caps Lock is on.
    pub check_color: String,
    pub fail_color: String,
    pub capslock_color: String,
    /// Dot diameter as a fraction of the field height.
    pub dots_size: f64,
    /// Gap between dots as a fraction of the dot size.
    pub dots_spacing: f64,
    /// Corner radius in pixels. `-1` = fully rounded.
    pub rounding: i32,
    /// Warn when Caps Lock is on.
    pub show_caps_lock: bool,
}

impl Default for LockInputConfig {
    fn default() -> Self {
        Self {
            width: 200,
            height: 50,
            halign: LockAlign::Center,
            valign: LockAlign::Center,
            x: 0,
            y: -70,
            placeholder: "Papers Please!".to_string(),
            fail_text: "Wrong password".to_string(),
            font_family: String::new(),
            font_size: 16,
            border_color: "accent accent2".to_string(),
            border_angle: 45.0,
            border_width: 2,
            inner_color: "bg_alt".to_string(),
            font_color: "fg".to_string(),
            placeholder_color: "fg_muted".to_string(),
            check_color: "warning".to_string(),
            fail_color: "danger".to_string(),
            capslock_color: "warning".to_string(),
            dots_size: 0.22,
            dots_spacing: 0.28,
            rounding: -1,
            show_caps_lock: true,
        }
    }
}

/// Built-in lockscreen (`laishell lock`), drawn with the Wayland session-lock protocol.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LockConfig {
    /// PAM service that checks the password (a file in `/etc/pam.d`).
    pub pam_service: String,
    pub background: LockBackground,
    /// Image for `background: image` (`~` allowed).
    pub background_image: String,
    /// Blur radius in pixels for image backgrounds. `0` = sharp.
    pub blur: u32,
    /// Background brightness multiplier (`1.0` = unchanged; hyprlock's default is about `0.82`).
    pub brightness: f64,
    /// Background contrast (`1.0` = unchanged).
    pub contrast: f64,
    /// Background colour saturation (`1.0` = unchanged, higher = more vivid).
    pub vibrancy: f64,
    /// Darken the background with the theme colour, `0.0` – `1.0`.
    pub dim: f64,
    /// `strftime` format for `{time}`.
    pub time_format: String,
    /// `strftime` format for `{date}`.
    pub date_format: String,
    /// Seconds after locking during which any key press or click unlocks without a password.
    pub grace: u32,
    /// Monitor connector that gets the password field (e.g. `"eDP-1"`). Empty = every monitor.
    pub primary_monitor: String,
    /// Fade in over this many milliseconds. `0` = appear at once.
    pub fade_in_ms: u32,
    pub input: LockInputConfig,
    pub fingerprint: LockFingerprintConfig,
    /// Text on the lockscreen, each with its own font and position.
    pub labels: Vec<LockLabel>,
}

impl Default for LockConfig {
    fn default() -> Self {
        let cove = "CaskaydiaCove Nerd Font";
        Self {
            pam_service: "login".to_string(),
            background: LockBackground::Screenshot,
            background_image: String::new(),
            blur: 20,
            brightness: 0.82,
            contrast: 0.9,
            vibrancy: 1.17,
            dim: 0.0,
            time_format: "%H:%M".to_string(),
            date_format: "%A %d %B".to_string(),
            grace: 0,
            primary_monitor: String::new(),
            fade_in_ms: 200,
            input: LockInputConfig::default(),
            fingerprint: LockFingerprintConfig::default(),
            labels: vec![
                LockLabel {
                    valign: LockAlign::Start,
                    update: 1,
                    ..LockLabel::centered("{time}", "Sans", 22, -24)
                },
                LockLabel::centered(
                    "Hi, <span foreground=\"{accent}\">{user}</span> :)",
                    "Sans",
                    34,
                    157,
                ),
                LockLabel::centered(
                    "Are you not me?",
                    &format!("{cove} SemiBold Italic"),
                    20,
                    116,
                ),
                LockLabel::centered("Fuck off!", &format!("{cove} Black Italic"), 64, 60),
                LockLabel::centered("Kindly.", &format!("{cove} Italic"), 13, 6),
            ],
        }
    }
}

/// Built-in polkit authentication agent.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PolkitConfig {
    /// Register as the session's polkit agent. Turn this off when another agent
    /// (e.g. `hyprpolkitagent`) should handle authentication.
    pub enabled: bool,
    /// Show the polkit action id and the program asking for permission.
    pub show_details: bool,
}

impl Default for PolkitConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            show_details: true,
        }
    }
}

/// Nix search (`n`, `:nix <query>`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NixConfig {
    /// Channel searched first: `unstable` or a release like `26.05` (h / l on the module's
    /// first page switches for the session).
    pub channel: String,
    /// Results fetched per kind (packages, options, flake packages, flake options).
    pub results: usize,
}

impl Default for NixConfig {
    fn default() -> Self {
        Self {
            channel: "unstable".to_string(),
            results: 50,
        }
    }
}

/// System monitor (`m`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MonitorConfig {
    /// Time between readings, in milliseconds (250 at least).
    pub interval_ms: u64,
    /// Processes listed under "Top processes" on the overview.
    pub top_processes: usize,
}

impl Default for MonitorConfig {
    fn default() -> Self {
        Self {
            interval_ms: 1000,
            top_processes: 8,
        }
    }
}

/// Leader keys and shortcuts (`o` › Keybinds edits them; changes go to the overrides file).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeybindsConfig {
    /// Leader key per module id, replacing the built-in one (`github: "G"`). `""` = no key.
    pub modules: BTreeMap<String, String>,
    /// Commands bound to a leader key and/or a global Hyprland hotkey.
    pub shortcuts: Vec<ShortcutConfig>,
}

/// A shortcut runs any `:` command (`vol 50`, `wifi`, `theme nord`, `open windows`…).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShortcutConfig {
    /// Shown in the leader menu and the settings page (defaults to the command).
    pub name: String,
    /// The `:` command, without the colon.
    pub command: String,
    /// One character pressed in the leader menu (`""` = none).
    pub leader: String,
    /// Hyprland hotkey such as `"SUPER + SHIFT + V"`, active even while the overlay is closed
    /// (`""` = none). laishell registers it with Hyprland at runtime.
    pub global: String,
}

impl ShortcutConfig {
    pub fn label(&self) -> &str {
        if self.name.trim().is_empty() {
            &self.command
        } else {
            &self.name
        }
    }

    pub fn leader_key(&self) -> Option<char> {
        let mut chars = self.leader.trim().chars();
        match (chars.next(), chars.next()) {
            (Some(c), None) => Some(c),
            _ => None,
        }
    }
}

/// Corner the notification pop-ups stack in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NotificationPosition {
    #[default]
    TopRight,
    TopLeft,
    TopCenter,
    BottomRight,
    BottomLeft,
    BottomCenter,
}

/// Built-in notification daemon (`org.freedesktop.Notifications`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NotificationsConfig {
    /// Run the notification daemon. If another one (swaync, mako, dunst) already runs, laishell
    /// leaves it alone unless `replace` is set.
    pub enabled: bool,
    /// Take the notification service over from a running daemon.
    pub replace: bool,
    pub position: NotificationPosition,
    /// How long a pop-up stays when the app doesn't say (milliseconds).
    pub timeout_ms: u32,
    /// How long critical pop-ups stay; `0` = until dismissed.
    pub critical_timeout_ms: u32,
    /// Pop-ups shown at once; older ones wait in the notification center.
    pub max_popups: usize,
    /// Notifications kept in the notification center (`i`).
    pub history: usize,
    /// Pop-up width in pixels.
    pub width: i32,
    /// Gap between the pop-ups and the screen edge.
    pub margin: i32,
    /// Show app images (album art, avatars) in pop-ups.
    pub show_images: bool,
    /// Start in do-not-disturb mode (only critical pop-ups; everything still lands in history).
    pub do_not_disturb: bool,
}

impl Default for NotificationsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            replace: false,
            position: NotificationPosition::TopRight,
            timeout_ms: 5000,
            critical_timeout_ms: 0,
            max_popups: 4,
            history: 100,
            width: 380,
            margin: 12,
            show_images: true,
            do_not_disturb: false,
        }
    }
}

/// GitHub module (`h`), backed by the `gh` CLI (run `gh auth login` once).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GithubConfig {
    /// Repositories (`owner/name`) whose open pull requests and issues are listed as well.
    pub repos: Vec<String>,
    /// Results fetched per list.
    pub limit: usize,
    /// Lists older than this are fetched again when the module opens (seconds).
    pub cache_secs: u64,
    /// Issues not updated for this many days are hidden (`0` = show all).
    pub max_issue_age_days: u32,
    /// Repositories (`owner/name`) left out of both lists. `d` on a row adds to this at runtime.
    pub hidden_repos: Vec<String>,
}

impl Default for GithubConfig {
    fn default() -> Self {
        Self {
            repos: Vec::new(),
            limit: 30,
            cache_secs: 120,
            max_issue_age_days: 183,
            hidden_repos: Vec::new(),
        }
    }
}

/// Screenshot picker (`S`): freezes every screen, then picks a region, window or screen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScreenshotConfig {
    /// Folder screenshots are saved to. `~` is expanded. Empty = `~/Pictures/Screenshots`
    /// (or `XDG_PICTURES_DIR/Screenshots`).
    pub dir: String,
    /// Save each screenshot as a PNG file.
    pub save: bool,
    /// Copy each screenshot to the clipboard.
    pub copy: bool,
    /// Send a notification after a screenshot is taken.
    pub notify: bool,
    /// Mode the picker starts in: `region`, `window` or `screen`.
    pub default_mode: String,
    /// Wait this long after the overlay closes before capturing, so it has faded out (ms).
    pub delay_ms: u64,
}

impl Default for ScreenshotConfig {
    fn default() -> Self {
        Self {
            dir: String::new(),
            save: true,
            copy: true,
            notify: true,
            default_mode: "region".to_string(),
            delay_ms: 180,
        }
    }
}

/// Hyprland module (`y`): switch between config profiles and send theme colours to Hyprland.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HyprlandConfig {
    /// Folder holding the profiles: one `.lua` (or `.conf`) file each, named after the profile.
    /// `~` is expanded. Empty = `~/.config/hypr/profiles`.
    pub profiles_dir: String,
    /// Colour Hyprland's borders, group bars and shadows from the active laishell theme.
    pub sync_theme: bool,
    /// Also set Hyprland's window rounding from the theme's corner radius.
    pub sync_rounding: bool,
}

impl Default for HyprlandConfig {
    fn default() -> Self {
        Self {
            profiles_dir: String::new(),
            sync_theme: true,
            sync_rounding: false,
        }
    }
}

/// Clock, timers & stopwatch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClockConfig {
    /// `strftime` format of the big clock in the module (e.g. `"%I:%M:%S %p"` for 12-hour).
    pub time_format: String,
    /// Quick-start timers listed under "New timer" (`5m`, `1h30m`, `25m focus`, …).
    pub timer_presets: Vec<String>,
    /// Send a desktop notification (`notify-send`) when a timer is done.
    pub notify: bool,
    /// Sound played when a timer is done (`pw-play`, falling back to `paplay`).
    /// Unset = the freedesktop alarm sound if installed; `""` = silent.
    pub sound: Option<String>,
    /// Shell command run when a timer is done; `{label}` is replaced by the timer's name (quoted).
    pub on_timer_done: Option<String>,
}

impl Default for ClockConfig {
    fn default() -> Self {
        Self {
            time_format: "%H:%M:%S".to_string(),
            timer_presets: vec!["1m".into(), "5m".into(), "10m".into(), "25m".into()],
            notify: true,
            sound: None,
            on_timer_done: None,
        }
    }
}

/// What happens when you stop using the computer. Times are in seconds; `0` = never.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct IdleConfig {
    /// Let laishell watch for inactivity. Turn off if hypridle (or similar) does this instead.
    pub enabled: bool,
    /// Lock the screen after `lock_after` seconds without input.
    pub auto_lock: bool,
    pub lock_after: u32,
    /// Turn the screens off after this long (they come back on at the next input).
    pub screen_off_after: u32,
    /// Suspend after this long.
    pub suspend_after: u32,
    /// Lock before the computer goes to sleep (suspend, hibernate, lid close).
    pub lock_before_sleep: bool,
    /// Don't count time while an app asks to stay awake (video playing, presentation…).
    pub respect_inhibitors: bool,
    /// Pause every timer above until turned off again ("caffeine").
    pub keep_awake: bool,
    /// Keep the computer running when the lid is closed (logind would otherwise suspend it).
    pub ignore_lid: bool,
}

impl Default for IdleConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            auto_lock: true,
            lock_after: 120,
            screen_off_after: 400,
            suspend_after: 600,
            lock_before_sleep: true,
            respect_inhibitors: true,
            keep_awake: false,
            ignore_lid: false,
        }
    }
}

fn is_default<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

/// The bar (`o` › Bar, Size & spacing, Widgets).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BarSettings {
    pub enabled: Option<bool>,
    pub position: Option<BarPosition>,
    pub floating_islands: Option<bool>,
    pub layer: Option<BarLayer>,
    pub height: Option<i32>,
    pub spacing: Option<i32>,
    /// Gap between the bar and the screen edge it sits on (`margin_top` for a top bar).
    pub edge_margin: Option<i32>,
    /// `margin_left` and `margin_right` together.
    pub side_margin: Option<i32>,
    pub exclusive_zone: Option<bool>,
    pub left: Option<Vec<String>>,
    pub center: Option<Vec<String>>,
    pub right: Option<Vec<String>>,
}

/// The overlay as a whole (`o` › Overlay): applies to every module's view.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OverlaySettings {
    /// `vim.relative_numbers`.
    pub relative_numbers: Option<bool>,
    /// `vim.overlay_width`.
    pub width: Option<i32>,
    /// `vim.leader_columns`.
    pub leader_columns: Option<u32>,
    /// `vim.open_animation`.
    pub open_animation: Option<OpenAnimation>,
    /// `vim.switch_animation`.
    pub switch_animation: Option<SwitchAnimation>,
    /// `vim.animation_speed`.
    pub animation_speed: Option<AnimationSpeed>,
}

/// App launcher module (`apps`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppsSettings {
    /// `vim.apps_grid`.
    pub grid: Option<bool>,
    /// `vim.app_grid_columns`.
    pub grid_columns: Option<u32>,
}

/// Power module (`power`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PowerSettings {
    /// Keep running with the lid closed (`idle.ignore_lid`).
    pub ignore_lid: Option<bool>,
    /// Adapt shell behaviour in power-saver mode (`power.adapt_shell`).
    pub adapt_shell: Option<bool>,
}

/// Lock & idle (`lock`): the `idle` and `lock` options the overlay can change.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LockSettings {
    pub auto_lock: Option<bool>,
    pub lock_after: Option<u32>,
    pub screen_off_after: Option<u32>,
    pub suspend_after: Option<u32>,
    pub lock_before_sleep: Option<bool>,
    pub respect_inhibitors: Option<bool>,
    pub keep_awake: Option<bool>,
    pub background: Option<LockBackground>,
    pub blur: Option<u32>,
    pub dim: Option<f64>,
    pub grace: Option<u32>,
    pub time_format: Option<String>,
    pub fingerprint: Option<bool>,
}

/// Leader keys and shortcuts (`o` › Keybinds).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeybindSettings {
    /// Leader key per module id, merged over `keybinds.modules`.
    pub modules: Option<BTreeMap<String, String>>,
    /// Replaces `keybinds.shortcuts` as a whole.
    pub shortcuts: Option<Vec<ShortcutConfig>>,
}

/// Which group of [`SettingsState`] a settings page edits: one per module, plus the bar,
/// the overlay as a whole and the keybinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsGroup {
    Bar,
    Overlay,
    Apps,
    Lock,
    Power,
    Keybinds,
}

/// Settings changed from the overlay, one group per module. `None` = use config.yaml.
///
/// Saved in `overrides.yaml` as `settings: { bar: …, apps: …, lock: … }`. The flat layout of
/// older versions (`settings: { height: …, apps_grid: … }` and a top-level `lock_settings:`)
/// still loads.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "SettingsRepr")]
pub struct SettingsState {
    #[serde(skip_serializing_if = "is_default")]
    pub bar: BarSettings,
    #[serde(skip_serializing_if = "is_default")]
    pub overlay: OverlaySettings,
    #[serde(skip_serializing_if = "is_default")]
    pub apps: AppsSettings,
    #[serde(skip_serializing_if = "is_default")]
    pub lock: LockSettings,
    #[serde(skip_serializing_if = "is_default")]
    pub power: PowerSettings,
    #[serde(skip_serializing_if = "is_default")]
    pub keybinds: KeybindSettings,
}

/// What a `settings:` mapping may hold: the per-module groups, or the older flat fields.
#[derive(Default, Deserialize)]
#[serde(default)]
struct SettingsRepr {
    bar: BarSettings,
    overlay: OverlaySettings,
    apps: AppsSettings,
    lock: LockSettings,
    power: PowerSettings,
    keybinds: KeybindSettings,
    // The flat layout from before the per-module groups.
    bar_enabled: Option<bool>,
    position: Option<BarPosition>,
    floating_islands: Option<bool>,
    layer: Option<BarLayer>,
    height: Option<i32>,
    spacing: Option<i32>,
    edge_margin: Option<i32>,
    side_margin: Option<i32>,
    exclusive_zone: Option<bool>,
    left: Option<Vec<String>>,
    center: Option<Vec<String>>,
    right: Option<Vec<String>>,
    apps_grid: Option<bool>,
    app_grid_columns: Option<u32>,
    leader_columns: Option<u32>,
    relative_numbers: Option<bool>,
    overlay_width: Option<i32>,
    ignore_lid: Option<bool>,
    module_keys: Option<BTreeMap<String, String>>,
    shortcuts: Option<Vec<ShortcutConfig>>,
}

impl From<SettingsRepr> for SettingsState {
    fn from(r: SettingsRepr) -> Self {
        // A value in its group wins over the same value in the flat layout.
        let mut s = Self {
            bar: r.bar,
            overlay: r.overlay,
            apps: r.apps,
            lock: r.lock,
            power: r.power,
            keybinds: r.keybinds,
        };
        let bar = &mut s.bar;
        bar.enabled = bar.enabled.or(r.bar_enabled);
        bar.position = bar.position.or(r.position);
        bar.floating_islands = bar.floating_islands.or(r.floating_islands);
        bar.layer = bar.layer.or(r.layer);
        bar.height = bar.height.or(r.height);
        bar.spacing = bar.spacing.or(r.spacing);
        bar.edge_margin = bar.edge_margin.or(r.edge_margin);
        bar.side_margin = bar.side_margin.or(r.side_margin);
        bar.exclusive_zone = bar.exclusive_zone.or(r.exclusive_zone);
        bar.left = bar.left.take().or(r.left);
        bar.center = bar.center.take().or(r.center);
        bar.right = bar.right.take().or(r.right);
        let ov = &mut s.overlay;
        ov.relative_numbers = ov.relative_numbers.or(r.relative_numbers);
        ov.width = ov.width.or(r.overlay_width);
        ov.leader_columns = ov.leader_columns.or(r.leader_columns);
        s.apps.grid = s.apps.grid.or(r.apps_grid);
        s.apps.grid_columns = s.apps.grid_columns.or(r.app_grid_columns);
        s.power.ignore_lid = s.power.ignore_lid.or(r.ignore_lid);
        s.keybinds.modules = s.keybinds.modules.take().or(r.module_keys);
        s.keybinds.shortcuts = s.keybinds.shortcuts.take().or(r.shortcuts);
        s
    }
}

impl SettingsState {
    pub fn is_empty(&self) -> bool {
        is_default(self)
    }

    /// `true` when the group holds no changes.
    pub fn group_is_empty(&self, group: SettingsGroup) -> bool {
        match group {
            SettingsGroup::Bar => is_default(&self.bar),
            SettingsGroup::Overlay => is_default(&self.overlay),
            SettingsGroup::Apps => is_default(&self.apps),
            SettingsGroup::Lock => is_default(&self.lock),
            SettingsGroup::Power => is_default(&self.power),
            SettingsGroup::Keybinds => is_default(&self.keybinds),
        }
    }

    /// Forgets the group's changes, so config.yaml applies again.
    pub fn reset_group(&mut self, group: SettingsGroup) {
        match group {
            SettingsGroup::Bar => self.bar = BarSettings::default(),
            SettingsGroup::Overlay => self.overlay = OverlaySettings::default(),
            SettingsGroup::Apps => self.apps = AppsSettings::default(),
            SettingsGroup::Lock => self.lock = LockSettings::default(),
            SettingsGroup::Power => self.power = PowerSettings::default(),
            SettingsGroup::Keybinds => self.keybinds = KeybindSettings::default(),
        }
    }

    /// Takes lock settings saved under the old top-level `lock_settings:` key.
    fn adopt_legacy_lock(&mut self, legacy: LockSettings) {
        if is_default(&self.lock) {
            self.lock = legacy;
        }
    }
}

impl Overrides {
    fn into_settings(self) -> SettingsState {
        let mut s = self.settings;
        s.adopt_legacy_lock(self.lock_settings);
        s
    }
}

impl Config {
    /// Bar settings with the overlay's changes applied.
    pub fn effective_bar(&self, state: &RuntimeState) -> BarConfig {
        let s = &state.settings.bar;
        let mut bar = self.bar.clone();
        bar.enabled = s.enabled.unwrap_or(bar.enabled);
        bar.position = s.position.unwrap_or(bar.position);
        bar.floating_islands = s.floating_islands.unwrap_or(bar.floating_islands);
        bar.layer = s.layer.unwrap_or(bar.layer);
        bar.height = s.height.unwrap_or(bar.height);
        bar.spacing = s.spacing.unwrap_or(bar.spacing);
        bar.exclusive_zone = s.exclusive_zone.unwrap_or(bar.exclusive_zone);
        if let Some(m) = s.side_margin {
            bar.margin_left = m;
            bar.margin_right = m;
        }
        if let Some(m) = s.edge_margin {
            // The gap to the edge the bar sits on; the opposite margin goes to 0.
            let (near, far) = match bar.position {
                BarPosition::Top => (&mut bar.margin_top, &mut bar.margin_bottom),
                BarPosition::Bottom => (&mut bar.margin_bottom, &mut bar.margin_top),
            };
            *near = m;
            *far = 0;
        }
        for (zone, over) in [
            (&mut bar.left, &s.left),
            (&mut bar.center, &s.center),
            (&mut bar.right, &s.right),
        ] {
            if let Some(list) = over {
                zone.clone_from(list);
            }
        }
        bar
    }

    /// The whole config with the overlay's bar layout applied (what the bars are built from).
    pub fn with_effective_bar(&self, state: &RuntimeState) -> Config {
        let mut cfg = self.clone();
        cfg.bar = self.effective_bar(state);
        cfg
    }

    /// Overlay settings with the overlay's and the app launcher's changes applied.
    pub fn effective_vim(&self, state: &RuntimeState) -> VimConfig {
        let (ov, apps) = (&state.settings.overlay, &state.settings.apps);
        let mut vim = self.vim.clone();
        vim.apps_grid = apps.grid.unwrap_or(vim.apps_grid);
        vim.app_grid_columns = apps.grid_columns.unwrap_or(vim.app_grid_columns);
        vim.leader_columns = ov.leader_columns.unwrap_or(vim.leader_columns);
        vim.relative_numbers = ov.relative_numbers.unwrap_or(vim.relative_numbers);
        vim.overlay_width = ov.width.unwrap_or(vim.overlay_width);
        vim.open_animation = ov.open_animation.unwrap_or(vim.open_animation);
        vim.switch_animation = ov.switch_animation.unwrap_or(vim.switch_animation);
        vim.animation_speed = ov.animation_speed.unwrap_or(vim.animation_speed);
        vim
    }

    /// Keybinds with the Keybinds page's changes applied.
    pub fn effective_keybinds(&self, state: &RuntimeState) -> KeybindsConfig {
        let s = &state.settings.keybinds;
        let mut kb = self.keybinds.clone();
        if let Some(keys) = &s.modules {
            for (id, key) in keys {
                kb.modules.insert(id.clone(), key.clone());
            }
        }
        if let Some(list) = &s.shortcuts {
            kb.shortcuts.clone_from(list);
        }
        kb
    }

    /// Idle settings with the lock & idle and power changes applied.
    pub fn effective_idle(&self, state: &RuntimeState) -> IdleConfig {
        let s = &state.settings.lock;
        let mut idle = self.idle.clone();
        idle.auto_lock = s.auto_lock.unwrap_or(idle.auto_lock);
        idle.lock_after = s.lock_after.unwrap_or(idle.lock_after);
        idle.screen_off_after = s.screen_off_after.unwrap_or(idle.screen_off_after);
        idle.suspend_after = s.suspend_after.unwrap_or(idle.suspend_after);
        idle.lock_before_sleep = s.lock_before_sleep.unwrap_or(idle.lock_before_sleep);
        idle.respect_inhibitors = s.respect_inhibitors.unwrap_or(idle.respect_inhibitors);
        idle.keep_awake = s.keep_awake.unwrap_or(idle.keep_awake);
        idle.ignore_lid = state.settings.power.ignore_lid.unwrap_or(idle.ignore_lid);
        idle
    }

    /// Lockscreen settings with the overlay's changes applied.
    pub fn effective_lock(&self, state: &RuntimeState) -> LockConfig {
        let s = &state.settings.lock;
        let mut lock = self.lock.clone();
        lock.background = s.background.unwrap_or(lock.background);
        lock.blur = s.blur.unwrap_or(lock.blur);
        lock.dim = s.dim.unwrap_or(lock.dim);
        lock.grace = s.grace.unwrap_or(lock.grace);
        lock.fingerprint.enabled = s.fingerprint.unwrap_or(lock.fingerprint.enabled);
        if let Some(fmt) = &s.time_format {
            lock.time_format = fmt.clone();
        }
        lock
    }

    /// Power settings with the overlay's changes applied.
    pub fn effective_power(&self, state: &RuntimeState) -> PowerConfig {
        let mut power = self.power.clone();
        power.adapt_shell = state
            .settings
            .power
            .adapt_shell
            .unwrap_or(power.adapt_shell);
        power
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_config_parses() {
        // config.example.yaml documents every option, so it has to stay loadable.
        let cfg: Config =
            serde_yaml::from_str(include_str!("../config.example.yaml")).expect("parse example");
        assert!(cfg.lock.fingerprint.enabled);
        assert_eq!(cfg.lock.input.border_color, "accent accent2");
    }

    #[test]
    fn example_config_matches_the_built_in_defaults() {
        // Anything the example spells out must agree with Default, or a fresh config and the
        // documented one drift apart.
        let example: Config =
            serde_yaml::from_str(include_str!("../config.example.yaml")).expect("parse example");
        let default = Config::default();
        assert_eq!(example.lock.blur, default.lock.blur);
        assert_eq!(example.lock.brightness, default.lock.brightness);
        assert_eq!(example.lock.contrast, default.lock.contrast);
        assert_eq!(example.lock.vibrancy, default.lock.vibrancy);
        assert_eq!(example.lock.input.font_size, default.lock.input.font_size);
        assert_eq!(example.lock.input.dots_size, default.lock.input.dots_size);
        assert_eq!(
            example.lock.fingerprint.ready_text,
            default.lock.fingerprint.ready_text
        );
        assert_eq!(example.lock.input.y, default.lock.input.y);
        // The lockscreen block is a layout, so sizes and offsets have to match one by one.
        let sizes: Vec<u32> = example.lock.labels.iter().map(|l| l.font_size).collect();
        let offsets: Vec<i32> = example.lock.labels.iter().map(|l| l.y).collect();
        assert_eq!(
            sizes,
            default
                .lock
                .labels
                .iter()
                .map(|l| l.font_size)
                .collect::<Vec<_>>()
        );
        assert_eq!(
            offsets,
            default.lock.labels.iter().map(|l| l.y).collect::<Vec<_>>()
        );
        assert!(default.lock.labels.iter().all(|l| l.word_spacing > 0.0));
    }

    #[test]
    fn lock_labels_parse_hyprlock_style() {
        let raw = r#"
lock:
  blur: 0
  labels:
    - text: "Kindly."
      font_family: "CaskaydiaCove Nerd Font Italic"
      font_size: 15
      valign: top
      halign: right
      y: -50
"#;
        let cfg: Config = serde_yaml::from_str(raw).expect("parse lock yaml");
        assert_eq!(cfg.lock.blur, 0);
        assert_eq!(cfg.lock.pam_service, "login");
        let label = &cfg.lock.labels[0];
        assert_eq!(label.valign, LockAlign::Start);
        assert_eq!(label.halign, LockAlign::End);
        assert_eq!(label.y, -50);
        assert_eq!(label.color, "fg");
        assert!(cfg.polkit.enabled);
    }

    #[test]
    fn app_dir_falls_back_to_pre_rename_directory() {
        let base = std::env::temp_dir().join(format!("laishell-dir-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();

        // Fresh install: the new name.
        assert_eq!(app_dir(base.clone()), base.join("laishell"));
        // Only the old directory exists: keep using it.
        fs::create_dir_all(base.join(LEGACY_DIR_NAME)).unwrap();
        assert_eq!(app_dir(base.clone()), base.join(LEGACY_DIR_NAME));
        // Once the new one exists it wins.
        fs::create_dir_all(base.join("laishell")).unwrap();
        assert_eq!(app_dir(base.clone()), base.join("laishell"));

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn default_config_roundtrips_yaml() {
        let cfg = Config::default();
        let yaml = serde_yaml::to_string(&cfg).expect("serialize default config");
        let parsed: Config = serde_yaml::from_str(&yaml).expect("deserialize default config");
        assert_eq!(parsed.theme, "laios");
        assert_eq!(parsed.vim.default_view, "apps");
        assert_eq!(parsed.bar.height, 20);
        assert!(parsed.bar.floating_islands);
        assert!(parsed.bar.center.contains(&"workspaces".to_string()));
    }

    #[test]
    fn settings_state_overrides_bar_vim_and_idle() {
        let cfg = Config::default();
        let mut state = RuntimeState::default();
        assert_eq!(cfg.effective_bar(&state).height, cfg.bar.height);

        state.settings.bar.position = Some(BarPosition::Bottom);
        state.settings.bar.edge_margin = Some(6);
        state.settings.bar.side_margin = Some(12);
        state.settings.bar.center = Some(vec!["clock".to_string()]);
        state.settings.overlay.leader_columns = Some(4);
        let bar = cfg.effective_bar(&state);
        assert_eq!(bar.position, BarPosition::Bottom);
        assert_eq!((bar.margin_bottom, bar.margin_top), (6, 0));
        assert_eq!((bar.margin_left, bar.margin_right), (12, 12));
        assert_eq!(bar.center, vec!["clock"]);
        assert_eq!(bar.left, cfg.bar.left);
        assert_eq!(cfg.effective_vim(&state).leader_columns, 4);

        // State files from before the layout page still load.
        let old: RuntimeState = serde_yaml::from_str("active_theme: laios\n").unwrap();
        assert!(old.settings.is_empty());

        // Overrides saved before the layout page became the settings page still load.
        let o: Overrides = serde_yaml::from_str("layout:\n  height: 30\n").unwrap();
        assert_eq!(o.settings.bar.height, Some(30));

        state.settings.power.ignore_lid = Some(true);
        assert!(cfg.effective_idle(&state).ignore_lid);
        assert!(!cfg.idle.ignore_lid);
    }

    #[test]
    fn settings_are_saved_per_module() {
        let mut s = SettingsState::default();
        s.apps.grid = Some(false);
        s.lock.blur = Some(8);
        let yaml = serde_yaml::to_string(&Overrides {
            settings: s.clone(),
            lock_settings: LockSettings::default(),
        })
        .unwrap();
        assert!(yaml.contains("apps:\n    grid: false"), "{yaml}");
        // Groups without changes are left out.
        assert!(!yaml.contains("bar:"), "{yaml}");
        let back: Overrides = serde_yaml::from_str(&yaml).unwrap();
        assert_eq!(back.into_settings(), s);

        s.reset_group(SettingsGroup::Apps);
        assert!(s.group_is_empty(SettingsGroup::Apps));
        assert!(!s.group_is_empty(SettingsGroup::Lock));
    }

    #[test]
    fn flat_overrides_move_into_their_module() {
        let o: Overrides = serde_yaml::from_str(
            "lock_settings:\n  blur: 4\nsettings:\n  apps_grid: false\n  ignore_lid: true\n  \
             overlay_width: 960\n  module_keys:\n    wifi: W\n",
        )
        .unwrap();
        let s = o.into_settings();
        assert_eq!(s.apps.grid, Some(false));
        assert_eq!(s.power.ignore_lid, Some(true));
        assert_eq!(s.overlay.width, Some(960));
        assert_eq!(s.lock.blur, Some(4));
        assert_eq!(
            s.keybinds.modules.as_ref().and_then(|m| m.get("wifi")),
            Some(&"W".to_string())
        );

        // Lock settings an old state.yaml still holds.
        let mut state: RuntimeState = serde_yaml::from_str("lock_settings:\n  grace: 5\n").unwrap();
        let legacy = std::mem::take(&mut state.legacy_lock_settings);
        state.settings.adopt_legacy_lock(legacy);
        assert_eq!(state.settings.lock.grace, Some(5));
    }

    #[test]
    fn local_config_path_sits_next_to_the_config() {
        assert_eq!(
            local_config_path(Path::new("/home/x/.config/laishell/config.yaml")),
            PathBuf::from("/home/x/.config/laishell/config.local.yaml")
        );
    }

    #[test]
    fn local_config_overrides_only_what_it_names() {
        let dir = std::env::temp_dir().join(format!("laishell-local-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let base = dir.join("config.yaml");
        let local = dir.join("config.local.yaml");
        fs::write(
            &base,
            "theme: tokyo-night\nlock:\n  blur: 8\n  labels:\n    - text: Wide\n      font_size: 100\n      y: 350\n",
        )
        .unwrap();
        fs::write(
            &local,
            "lock:\n  labels:\n    - text: Tight\n      font_size: 56\n      y: 60\n",
        )
        .unwrap();

        let (cfg, path) = load_config(Some(&base));
        assert_eq!(path, base);
        assert_eq!(cfg.theme, "tokyo-night");
        // Untouched keys keep the generated config's values…
        assert_eq!(cfg.lock.blur, 8);
        // …and a list is replaced wholesale rather than merged entry by entry.
        assert_eq!(cfg.lock.labels.len(), 1);
        assert_eq!(cfg.lock.labels[0].text, "Tight");
        assert_eq!(cfg.lock.labels[0].font_size, 56);
        // Everything the local file doesn't mention still defaults.
        assert_eq!(cfg.lock.input.width, LockInputConfig::default().width);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_local_config_changes_nothing() {
        let dir = std::env::temp_dir().join(format!("laishell-nolocal-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let base = dir.join("config.yaml");
        fs::write(&base, "theme: laios\nlock:\n  blur: 12\n").unwrap();

        let (cfg, _) = load_config(Some(&base));
        assert_eq!(cfg.theme, "laios");
        assert_eq!(cfg.lock.blur, 12);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn partial_yaml_uses_defaults() {
        let raw = r#"
theme: tokyo-night
bar:
  height: 40
  left:
    - workspaces
custom_modules:
  - id: scripts
    name: Scripts
    key: r
    items:
      - id: hello
        title: Say Hello
        exec: echo hi
"#;
        let cfg: Config = serde_yaml::from_str(raw).expect("parse partial yaml");
        assert_eq!(cfg.theme, "tokyo-night");
        assert_eq!(cfg.bar.height, 40);
        assert_eq!(cfg.bar.left, vec!["workspaces"]);
        assert_eq!(cfg.terminal, "kitty");
        assert_eq!(cfg.custom_modules.len(), 1);
        assert_eq!(cfg.custom_modules[0].key, 'r');
    }
}
