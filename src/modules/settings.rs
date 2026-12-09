//! `o` — Settings, split into sub-menus:
//! - **Bar**: on/off, position, islands or full width, reserve space, above/below windows
//! - **Size & spacing**: height, widget spacing, edge and side gaps
//! - **Widgets**: which widgets sit on the left, center or right, and in what order
//! - **Overlay**: launcher grid/list and columns, leader columns, line numbers, content width
//! - **Power**: keep running with the lid closed
//! - **Keybinds**: leader keys of modules, and shortcuts that run a `:` command from a leader key
//!   and/or a global Hyprland hotkey
//!
//! Changes are saved in the runtime state file (they win over config.yaml) and apply at once.

use crate::config::{
    BarConfig, BarLayer, BarPosition, IdleConfig, KeybindsConfig, SettingsState, ShortcutConfig,
    VimConfig,
};
use crate::modules::lock::{duration as lock_duration, LockModule};
use crate::modules::{
    module_catalog, BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleInfo, ModuleItem,
    ModuleOutcome,
};
use crate::system::keybinds::{self, Combo};
use std::sync::Mutex;

/// Which page of the settings is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SettingsView {
    Menu,
    Bar,
    Size,
    Widgets,
    Overlay,
    Power,
    Keybinds,
    /// Lock & idle (the lock module's rows, shown here).
    Lock,
    /// One shortcut of the Keybinds page, by index.
    Shortcut(usize),
}

impl SettingsView {
    const PAGES: [SettingsView; 7] = [
        SettingsView::Bar,
        SettingsView::Size,
        SettingsView::Widgets,
        SettingsView::Overlay,
        SettingsView::Power,
        SettingsView::Lock,
        SettingsView::Keybinds,
    ];

    fn id(self) -> &'static str {
        match self {
            SettingsView::Menu => "menu",
            SettingsView::Bar => "bar",
            SettingsView::Size => "size",
            SettingsView::Widgets => "widgets",
            SettingsView::Overlay => "overlay",
            SettingsView::Power => "power",
            SettingsView::Keybinds => "keybinds",
            SettingsView::Lock => "lock",
            SettingsView::Shortcut(_) => "shortcut",
        }
    }

    fn title(self) -> &'static str {
        match self {
            SettingsView::Menu => "Settings",
            SettingsView::Bar => "Bar",
            SettingsView::Size => "Size & spacing",
            SettingsView::Widgets => "Widgets",
            SettingsView::Overlay => "Overlay",
            SettingsView::Power => "Power",
            SettingsView::Keybinds | SettingsView::Shortcut(_) => "Keybinds",
            SettingsView::Lock => "Lock & idle",
        }
    }
}

pub struct SettingsModule {
    view: Mutex<SettingsView>,
    /// Name of the shortcut being edited, for the breadcrumb.
    shortcut_label: Mutex<String>,
}

impl Default for SettingsModule {
    fn default() -> Self {
        Self::new()
    }
}

const HEIGHTS: &[i32] = &[16, 18, 20, 22, 24, 26, 28, 32, 36, 40, 48];
const SPACINGS: &[i32] = &[0, 2, 4, 6, 8, 10, 12, 16, 20, 24];
const EDGE_MARGINS: &[i32] = &[0, 2, 3, 4, 6, 8, 10, 12, 16, 20];
const SIDE_MARGINS: &[i32] = &[0, 2, 4, 6, 8, 10, 12, 16, 24, 32, 48, 64];
const GRID_COLUMNS: &[u32] = &[0, 4, 5, 6, 7, 8, 9, 10, 12];
const OVERLAY_WIDTHS: &[i32] = &[0, 800, 960, 1120, 1280, 1440, 1600, 1920];

/// Built-in bar widgets: name, label, icon.
const WIDGETS: &[(&str, &str, &str)] = &[
    ("workspaces", "Workspaces", "󰕰"),
    ("active_window", "Active window title", "󰖯"),
    ("clock", "Clock", "󰥔"),
    ("battery", "Battery", "󰁹"),
    ("cpu", "CPU usage", "󰻠"),
    ("memory", "Memory", "󰍛"),
    ("storage", "Disk usage", "󰋊"),
    ("temp", "Temperature", "󰔏"),
    ("brightness", "Brightness", "󰃠"),
    ("refresh_rate", "Refresh rate", "󰓅"),
    ("network", "Network", "󰖩"),
    ("bluetooth", "Bluetooth", "󰂯"),
    ("audio", "Volume", "󰕾"),
    ("wallpaper", "Wallpaper", "󰸉"),
    ("timer", "Timers & stopwatch", "󰔛"),
    ("notifications", "Notifications", "󰂚"),
    ("mode_indicator", "Mode indicator", "󰌌"),
    ("separator", "Separator", "│"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Zone {
    Left,
    Center,
    Right,
}

impl Zone {
    const ALL: [Zone; 3] = [Zone::Left, Zone::Center, Zone::Right];

    fn id(self) -> &'static str {
        match self {
            Zone::Left => "left",
            Zone::Center => "center",
            Zone::Right => "right",
        }
    }

    fn from_id(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|z| z.id() == s)
    }

    fn label(self) -> &'static str {
        match self {
            Zone::Left => "Left",
            Zone::Center => "Center",
            Zone::Right => "Right",
        }
    }

    fn section(self) -> &'static str {
        match self {
            Zone::Left => "Left side",
            Zone::Center => "Center",
            Zone::Right => "Right side",
        }
    }

    fn neighbour(self, forward: bool) -> Option<Self> {
        match (self, forward) {
            (Zone::Left, true) => Some(Zone::Center),
            (Zone::Center, true) => Some(Zone::Right),
            (Zone::Center, false) => Some(Zone::Left),
            (Zone::Right, false) => Some(Zone::Center),
            _ => None,
        }
    }
}

/// The three widget lists of a bar, editable as one unit.
#[derive(Debug, Clone, PartialEq)]
struct Zones {
    left: Vec<String>,
    center: Vec<String>,
    right: Vec<String>,
}

impl Zones {
    fn from_bar(bar: &BarConfig) -> Self {
        Self {
            left: bar.left.clone(),
            center: bar.center.clone(),
            right: bar.right.clone(),
        }
    }

    fn get(&self, z: Zone) -> &Vec<String> {
        match z {
            Zone::Left => &self.left,
            Zone::Center => &self.center,
            Zone::Right => &self.right,
        }
    }

    fn get_mut(&mut self, z: Zone) -> &mut Vec<String> {
        match z {
            Zone::Left => &mut self.left,
            Zone::Center => &mut self.center,
            Zone::Right => &mut self.right,
        }
    }

    fn save(self, s: &mut SettingsState) {
        s.left = Some(self.left);
        s.center = Some(self.center);
        s.right = Some(self.right);
    }

    /// Moves a widget to the neighbouring zone: into the near end, so it travels across the bar
    /// one step at a time. `false` when it is already at the outer edge.
    fn shift(&mut self, zone: Zone, idx: usize, forward: bool) -> bool {
        let Some(target) = zone.neighbour(forward) else {
            return false;
        };
        if idx >= self.get(zone).len() {
            return false;
        }
        let name = self.get_mut(zone).remove(idx);
        let dest = self.get_mut(target);
        if forward {
            dest.insert(0, name);
        } else {
            dest.push(name);
        }
        true
    }

    /// Swaps a widget with its neighbour in the same zone. `false` at either end.
    fn reorder(&mut self, zone: Zone, idx: usize, later: bool) -> bool {
        let list = self.get_mut(zone);
        let other = if later {
            idx + 1
        } else {
            match idx.checked_sub(1) {
                Some(i) => i,
                None => return false,
            }
        };
        if other >= list.len() || idx >= list.len() {
            return false;
        }
        list.swap(idx, other);
        true
    }
}

/// Built-in aliases (`ram`, `wifi`, …) and bare custom ids map to one name, so a widget placed
/// under an alias isn't offered again as "not on the bar".
fn canonical(name: &str, bar: &BarConfig) -> String {
    let n = match name {
        "ram" => "memory",
        "disk" => "storage",
        "temperature" => "temp",
        "display" => "brightness",
        "refresh" | "hz" => "refresh_rate",
        "wifi" => "network",
        "bt" => "bluetooth",
        "volume" => "audio",
        "sep" => "separator",
        "notif" | "notification" => "notifications",
        other => other,
    };
    if !n.starts_with("custom:")
        && !WIDGETS.iter().any(|(w, _, _)| *w == n)
        && bar.custom_widgets.iter().any(|c| c.id == n)
    {
        return format!("custom:{n}");
    }
    n.to_string()
}

fn widget_label(name: &str, bar: &BarConfig) -> (String, String) {
    if let Some(id) = name.strip_prefix("custom:") {
        let icon = bar
            .custom_widgets
            .iter()
            .find(|c| c.id == id)
            .map(|c| c.icon.clone())
            .filter(|i| !i.is_empty())
            .unwrap_or_else(|| "󰒓".to_string());
        return (format!("Custom: {id}"), icon);
    }
    WIDGETS
        .iter()
        .find(|(w, _, _)| *w == name)
        .map(|(_, label, icon)| ((*label).to_string(), (*icon).to_string()))
        .unwrap_or_else(|| (name.to_string(), "󰘔".to_string()))
}

/// Stable item id: the widget name plus which occurrence it is (only separators repeat), so
/// the selection follows a widget as it moves between zones or is added.
fn widget_id(name: &str, occurrence: usize) -> String {
    format!("w:{name}#{occurrence}")
}

/// Next / previous preset; wraps when `wrap` (Enter cycles, h/l stop at the ends).
fn step<T: PartialOrd + Copy>(list: &[T], current: T, forward: bool, wrap: bool) -> T {
    if forward {
        match list.iter().position(|v| *v > current) {
            Some(i) => list[i],
            None if wrap => list[0],
            None => *list.last().unwrap_or(&current),
        }
    } else {
        match list.iter().rposition(|v| *v < current) {
            Some(i) => list[i],
            None if wrap => *list.last().unwrap_or(&current),
            None => list[0],
        }
    }
}

fn value_item(
    id: &str,
    title: &str,
    subtitle: &str,
    icon: &str,
    value: String,
    section: &str,
) -> ModuleItem {
    ModuleItem::new(id, title)
        .with_subtitle(subtitle)
        .with_icon(icon)
        .with_badge(value, BadgeStyle::Accent)
        .with_section(section)
}

fn toggle_item(
    id: &str,
    title: &str,
    subtitle: &str,
    icon: &str,
    value: bool,
    section: &str,
) -> ModuleItem {
    let (text, style) = if value {
        ("On", BadgeStyle::Active)
    } else {
        ("Off", BadgeStyle::Normal)
    };
    ModuleItem::new(id, title)
        .with_subtitle(subtitle)
        .with_icon(icon)
        .with_badge(text, style)
        .with_section(section)
}

fn px(v: i32) -> String {
    format!("{v} px")
}

fn grid_columns_label(v: u32) -> String {
    if v == 0 {
        "Fit screen".to_string()
    } else {
        v.to_string()
    }
}

fn overlay_width_label(v: i32) -> String {
    if v <= 0 {
        "Default (1120 px)".to_string()
    } else {
        px(v)
    }
}

fn edge_margin(bar: &BarConfig) -> i32 {
    match bar.position {
        BarPosition::Top => bar.margin_top,
        BarPosition::Bottom => bar.margin_bottom,
    }
}

impl SettingsModule {
    pub fn new() -> Self {
        Self {
            view: Mutex::new(SettingsView::Menu),
            shortcut_label: Mutex::new(String::new()),
        }
    }

    fn view(&self) -> SettingsView {
        self.view.lock().map(|v| *v).unwrap_or(SettingsView::Menu)
    }

    fn set_view(&self, next: SettingsView) {
        if let Ok(mut v) = self.view.lock() {
            *v = next;
        }
    }

    fn current(ctx: &ModuleContext<'_>) -> (BarConfig, VimConfig, IdleConfig) {
        (
            ctx.config.effective_bar(ctx.state),
            ctx.config.effective_vim(ctx.state),
            ctx.config.effective_idle(ctx.state),
        )
    }

    /// The top-level menu: one row per page, its badge summing up what is set there.
    fn menu_items(
        ctx: &ModuleContext<'_>,
        bar: &BarConfig,
        vim: &VimConfig,
        idle: &IdleConfig,
        items: &mut Vec<ModuleItem>,
    ) {
        for page in SettingsView::PAGES {
            let (subtitle, icon, summary) = match page {
                SettingsView::Bar => (
                    "Show or hide, position, style, reserve space, above windows",
                    "󰍹",
                    if !bar.enabled {
                        "Off".to_string()
                    } else {
                        format!(
                            "{} · {}",
                            match bar.position {
                                BarPosition::Top => "Top",
                                BarPosition::Bottom => "Bottom",
                            },
                            if bar.floating_islands {
                                "Islands"
                            } else {
                                "Full width"
                            }
                        )
                    },
                ),
                SettingsView::Size => (
                    "Height, widget spacing, edge and side gaps",
                    "󰡏",
                    format!("{} px", bar.height),
                ),
                SettingsView::Widgets => (
                    "What the bar shows on the left, center and right",
                    "󰕰",
                    format!(
                        "{} · {} · {}",
                        bar.left.len(),
                        bar.center.len(),
                        bar.right.len()
                    ),
                ),
                SettingsView::Overlay => (
                    "App launcher grid, menu columns, line numbers, content width",
                    "󰀻",
                    if vim.apps_grid { "Grid" } else { "List" }.to_string(),
                ),
                SettingsView::Power => (
                    "What closing the lid does",
                    "󰌢",
                    if idle.ignore_lid {
                        "Lid: stay on"
                    } else {
                        "Lid: system default"
                    }
                    .to_string(),
                ),
                SettingsView::Lock => {
                    let idle = ctx.config.effective_idle(ctx.state);
                    (
                        "Auto lock, screen off, suspend, keep awake, lockscreen look",
                        "󰌾",
                        if idle.keep_awake {
                            "Keeping awake".to_string()
                        } else if idle.auto_lock {
                            format!("Lock after {}", lock_duration(idle.lock_after))
                        } else {
                            "Auto lock off".to_string()
                        },
                    )
                }
                SettingsView::Keybinds => {
                    let kb = ctx.config.effective_keybinds(ctx.state);
                    let n = kb.shortcuts.len();
                    (
                        "Leader keys of modules, shortcuts and global hotkeys",
                        "󰌌",
                        format!("{n} shortcut{}", if n == 1 { "" } else { "s" }),
                    )
                }
                SettingsView::Menu | SettingsView::Shortcut(_) => continue,
            };
            items.push(
                ModuleItem::new(format!("page:{}", page.id()), page.title())
                    .with_subtitle(subtitle)
                    .with_icon(icon)
                    .with_badge(summary, BadgeStyle::Accent)
                    .with_meta("page", page.id()),
            );
        }

        if !ctx.state.settings.is_empty() {
            items.push(
                ModuleItem::new("reset", "Reset to config.yaml")
                    .with_subtitle("Forget every change made here")
                    .with_icon("󰑓")
                    .with_section("Reset"),
            );
        }
    }

    fn bar_items(bar: &BarConfig, items: &mut Vec<ModuleItem>) {
        let sec = "Bar";
        items.push(toggle_item(
            "bar-enabled",
            "Show bar",
            "Turn the bar on or off on every monitor",
            "󰍹",
            bar.enabled,
            sec,
        ));
        items.push(value_item(
            "position",
            "Position",
            "Screen edge the bar sits on",
            "󰞙",
            match bar.position {
                BarPosition::Top => "Top",
                BarPosition::Bottom => "Bottom",
            }
            .to_string(),
            sec,
        ));
        items.push(value_item(
            "style",
            "Style",
            "Three floating islands, or one bar across the screen",
            "󰕮",
            if bar.floating_islands {
                "Islands"
            } else {
                "Full width"
            }
            .to_string(),
            sec,
        ));
        items.push(toggle_item(
            "exclusive-zone",
            "Reserve space",
            "Keep windows from going under the bar",
            "󰹑",
            bar.exclusive_zone,
            sec,
        ));
        items.push(toggle_item(
            "layer",
            "Above windows",
            "Draw the bar over windows, fullscreen apps too",
            "󰽘",
            bar.layer == BarLayer::Top,
            sec,
        ));
    }

    fn size_items(bar: &BarConfig, items: &mut Vec<ModuleItem>) {
        let sec = "Size & spacing";
        items.push(
            value_item(
                "height",
                "Height",
                "Height of the bar",
                "󰡏",
                px(bar.height),
                sec,
            )
            .with_progress(f64::from(bar.height - 16) / 32.0),
        );
        items.push(value_item(
            "spacing",
            "Widget spacing",
            "Gap between widgets",
            "󰡎",
            px(bar.spacing),
            sec,
        ));
        items.push(value_item(
            "edge-margin",
            "Edge gap",
            "Space between the bar and the screen edge",
            "󰞒",
            px(edge_margin(bar)),
            sec,
        ));
        let side_label = if bar.margin_left == bar.margin_right {
            px(bar.margin_left)
        } else {
            format!("{} / {} px", bar.margin_left, bar.margin_right)
        };
        items.push(value_item(
            "side-margin",
            "Side gap",
            "Space on the left and right of the bar",
            "󰡍",
            side_label,
            sec,
        ));
    }

    fn overlay_items(vim: &VimConfig, items: &mut Vec<ModuleItem>) {
        let ov = "Overlay";
        items.push(toggle_item(
            "apps-grid",
            "App launcher grid",
            "Large icon grid, or a compact list",
            "󰀻",
            vim.apps_grid,
            ov,
        ));
        items.push(value_item(
            "app-columns",
            "Launcher columns",
            "Icons per row in the app grid",
            "󰕰",
            grid_columns_label(vim.app_grid_columns),
            ov,
        ));
        items.push(toggle_item(
            "relative-numbers",
            "Relative line numbers",
            "Number list rows by distance from the selection, for 5j / 3k",
            "󰉻",
            vim.relative_numbers,
            ov,
        ));
        items.push(value_item(
            "overlay-width",
            "Content width",
            "Width of the overlay's centre column (capped to the screen)",
            "󰩨",
            overlay_width_label(vim.overlay_width),
            ov,
        ));
    }

    fn power_items(idle: &IdleConfig, items: &mut Vec<ModuleItem>) {
        items.push(toggle_item(
            "ignore-lid",
            "Keep running with the lid closed",
            "Closing the lid leaves the laptop on instead of suspending",
            "󰌢",
            idle.ignore_lid,
            "Power",
        ));
    }

    fn widget_items(bar: &BarConfig, items: &mut Vec<ModuleItem>) {
        let mut seen: Vec<String> = Vec::new();
        for zone in Zone::ALL {
            let list = Zones::from_bar(bar).get(zone).clone();
            if list.is_empty() {
                items.push(
                    ModuleItem::new(format!("empty:{}", zone.id()), "Nothing here")
                        .with_subtitle("Move a widget here with h / l")
                        .with_icon("󰘷")
                        .with_section(zone.section()),
                );
            }
            for (idx, raw) in list.iter().enumerate() {
                let name = canonical(raw, bar);
                let occurrence = seen.iter().filter(|n| **n == name).count();
                seen.push(name.clone());
                let (label, icon) = widget_label(&name, bar);
                items.push(
                    ModuleItem::new(widget_id(&name, occurrence), label)
                        .with_subtitle("h / l move to another side · J / K reorder · d remove")
                        .with_icon(icon)
                        .with_badge(zone.label(), BadgeStyle::Normal)
                        .with_section(zone.section())
                        .with_search(format!("widget bar {name} {}", zone.id()))
                        .with_meta("zone", zone.id())
                        .with_meta("index", idx.to_string()),
                );
            }
        }

        let hidden = "Not on the bar";
        let custom: Vec<String> = bar
            .custom_widgets
            .iter()
            .map(|c| format!("custom:{}", c.id))
            .collect();
        let candidates = WIDGETS
            .iter()
            .map(|(n, _, _)| (*n).to_string())
            .chain(custom);
        for name in candidates {
            let placed = seen.iter().filter(|n| **n == name).count();
            if placed > 0 && name != "separator" {
                continue;
            }
            let (label, icon) = widget_label(&name, bar);
            items.push(
                ModuleItem::new(widget_id(&name, placed), label)
                    .with_subtitle("Enter adds it on the right · h adds it on the left")
                    .with_icon(icon)
                    .with_badge("Hidden", BadgeStyle::Normal)
                    .with_section(hidden)
                    .with_search(format!("widget bar add {name}"))
                    .with_meta("zone", "hidden")
                    .with_meta("name", name),
            );
        }
    }

    /// h / l / J / K / Enter / d on a widget row.
    fn widget_action(
        item: &ModuleItem,
        action: ItemAction,
        bar: &BarConfig,
        s: &mut SettingsState,
    ) -> Result<String, ModuleOutcome> {
        let stay = |msg: &str| Err(ModuleOutcome::Stay(Some(msg.to_string())));
        let mut zones = Zones::from_bar(bar);
        let zone_id = item.meta.get("zone").map(String::as_str).unwrap_or("");

        if zone_id == "hidden" {
            let Some(name) = item.meta.get("name") else {
                return Err(ModuleOutcome::Stay(None));
            };
            let target = match action {
                ItemAction::Decrement => Zone::Left,
                ItemAction::Select | ItemAction::Toggle | ItemAction::Increment => Zone::Right,
                _ => return Err(ModuleOutcome::Stay(None)),
            };
            zones.get_mut(target).push(name.clone());
            zones.save(s);
            return Ok(format!(
                "{} added on the {}",
                item.title,
                target.label().to_lowercase()
            ));
        }

        let Some(zone) = Zone::from_id(zone_id) else {
            return Err(ModuleOutcome::Stay(None));
        };
        let idx: usize = item
            .meta
            .get("index")
            .and_then(|i| i.parse().ok())
            .unwrap_or(0);
        let message = match action {
            ItemAction::Increment | ItemAction::Decrement => {
                let forward = action == ItemAction::Increment;
                if !zones.shift(zone, idx, forward) {
                    return stay(if forward {
                        "Already on the right"
                    } else {
                        "Already on the left"
                    });
                }
                let to = zone.neighbour(forward).map_or("", Zone::label);
                format!("{} → {}", item.title, to.to_lowercase())
            }
            ItemAction::MoveUp | ItemAction::MoveDown => {
                let later = action == ItemAction::MoveDown;
                if !zones.reorder(zone, idx, later) {
                    return stay(if later {
                        "Already last"
                    } else {
                        "Already first"
                    });
                }
                format!(
                    "{} moved {}",
                    item.title,
                    if later { "right" } else { "left" }
                )
            }
            ItemAction::Select | ItemAction::Toggle | ItemAction::Delete => {
                if idx >= zones.get(zone).len() {
                    return Err(ModuleOutcome::Stay(None));
                }
                zones.get_mut(zone).remove(idx);
                format!("{} removed from the bar", item.title)
            }
            ItemAction::Refresh => return Err(ModuleOutcome::Refresh(None)),
            ItemAction::Copy | ItemAction::Shell => return Err(ModuleOutcome::Stay(None)),
        };
        zones.save(s);
        Ok(message)
    }
}

/// Keys the leader menu uses itself, so they can't open a module.
const RESERVED_KEYS: [char; 4] = [':', '/', ' ', 'q'];

fn single_char(s: &str) -> Option<char> {
    let mut chars = s.trim().chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => Some(c),
        _ => None,
    }
}

/// The leader key a module answers to after `keybinds.modules` and the page's changes.
fn module_key(info: &ModuleInfo, kb: &KeybindsConfig) -> Option<char> {
    match kb.modules.get(&info.id) {
        Some(k) => single_char(k),
        None => Some(info.default_key),
    }
}

/// Who answers to `key` in the leader menu, ignoring one module and/or one shortcut.
fn key_owner(
    key: char,
    kb: &KeybindsConfig,
    catalog: &[ModuleInfo],
    except_module: Option<&str>,
    except_shortcut: Option<usize>,
) -> Option<String> {
    let module = catalog
        .iter()
        .filter(|m| Some(m.id.as_str()) != except_module)
        .find(|m| module_key(m, kb) == Some(key))
        .map(|m| m.name.clone());
    module.or_else(|| {
        kb.shortcuts
            .iter()
            .enumerate()
            .filter(|(i, _)| Some(*i) != except_shortcut)
            .find(|(_, s)| s.leader_key() == Some(key))
            .map(|(_, s)| format!("shortcut “{}”", s.label()))
    })
}

fn check_leader_key(input: &str) -> Result<Option<char>, String> {
    let input = input.trim();
    if input.is_empty() {
        return Ok(None);
    }
    let Some(key) = single_char(input) else {
        return Err("A leader key is one character".to_string());
    };
    if RESERVED_KEYS.contains(&key) {
        return Err(format!("`{key}` is used by the leader menu itself"));
    }
    Ok(Some(key))
}

fn shortcut_summary(s: &ShortcutConfig) -> String {
    let mut parts = Vec::new();
    if let Some(k) = s.leader_key() {
        parts.push(format!("Leader {k}"));
    }
    if !s.global.trim().is_empty() {
        parts.push(
            Combo::parse(&s.global)
                .map(|c| c.display())
                .unwrap_or_else(|_| s.global.clone()),
        );
    }
    if parts.is_empty() {
        "No key".to_string()
    } else {
        parts.join(" · ")
    }
}

impl SettingsModule {
    fn keybind_items(&self, kb: &KeybindsConfig, items: &mut Vec<ModuleItem>) {
        let leader = "Leader keys";
        for info in module_catalog() {
            let key = module_key(&info, kb);
            let changed = key != Some(info.default_key);
            let subtitle = if changed {
                format!(
                    "Built-in key {} · Enter changes · d restores",
                    info.default_key
                )
            } else {
                "Enter changes the key".to_string()
            };
            let (badge, style) = match key {
                Some(k) => (k.to_string(), BadgeStyle::Accent),
                None => ("None".to_string(), BadgeStyle::Normal),
            };
            items.push(
                ModuleItem::new(format!("key:{}", info.id), info.name.clone())
                    .with_subtitle(subtitle)
                    .with_icon(info.icon.clone())
                    .with_badge(badge, style)
                    .with_section(leader)
                    .with_search(format!("key leader {} {}", info.name, info.id))
                    .with_meta("module", info.id.clone()),
            );
        }

        let sec = "Shortcuts";
        for (i, s) in kb.shortcuts.iter().enumerate() {
            items.push(
                ModuleItem::new(format!("sc:{i}"), s.label().to_string())
                    .with_subtitle(format!(":{} · Enter edits · d deletes", s.command.trim()))
                    .with_icon("󰌌")
                    .with_badge(shortcut_summary(s), BadgeStyle::Accent)
                    .with_section(sec)
                    .with_search(format!("shortcut {} {} {}", s.label(), s.command, s.global))
                    .with_meta("shortcut", i.to_string()),
            );
        }
        items.push(
            ModuleItem::new("sc-add", "Add shortcut")
                .with_subtitle("Run any : command from a leader key or a global hotkey")
                .with_icon("󰐕")
                .with_section(sec),
        );
    }

    fn shortcut_items(idx: usize, kb: &KeybindsConfig, items: &mut Vec<ModuleItem>) {
        let Some(s) = kb.shortcuts.get(idx) else {
            items.push(
                ModuleItem::new("sc-gone", "This shortcut no longer exists")
                    .with_subtitle("Esc goes back")
                    .with_icon("󰅚"),
            );
            return;
        };
        let sec = "Shortcut";
        let row = |id: &str, title: &str, sub: &str, icon: &str, value: String| {
            let style = if value == "None" {
                BadgeStyle::Normal
            } else {
                BadgeStyle::Accent
            };
            ModuleItem::new(id, title)
                .with_subtitle(sub)
                .with_icon(icon)
                .with_badge(value, style)
                .with_section(sec)
        };
        let or_none = |v: &str| {
            if v.trim().is_empty() {
                "None".to_string()
            } else {
                v.trim().to_string()
            }
        };
        items.push(row(
            "sc-name",
            "Name",
            "Shown in the leader menu",
            "󰑕",
            s.label().to_string(),
        ));
        items.push(row(
            "sc-command",
            "Command",
            "Any : command: vol 50, open windows, theme nord, dnd, wall random…",
            "󰘳",
            format!(":{}", s.command.trim()),
        ));
        items.push(row(
            "sc-leader",
            "Leader key",
            "Press it in the leader menu · d clears",
            "󰌌",
            or_none(&s.leader),
        ));
        items.push(row(
            "sc-global",
            "Global hotkey",
            "Works anywhere, e.g. SUPER + SHIFT + V · d clears",
            "󰘳",
            Combo::parse(&s.global)
                .map(|c| c.display())
                .unwrap_or_else(|_| or_none(&s.global)),
        ));
        items.push(
            ModuleItem::new("sc-delete", "Delete shortcut")
                .with_subtitle("Removes its leader key and hotkey too")
                .with_icon("󰆴")
                .with_section("Actions"),
        );
    }

    fn save_shortcuts(ctx: &mut ModuleContext<'_>, list: Vec<ShortcutConfig>) {
        ctx.state.settings.shortcuts = Some(list);
    }

    fn set_module_key(ctx: &mut ModuleContext<'_>, id: &str, key: Option<char>, default_key: char) {
        let map = ctx
            .state
            .settings
            .module_keys
            .get_or_insert_with(Default::default);
        let in_config = ctx.config.keybinds.modules.contains_key(id);
        if key == Some(default_key) && !in_config {
            map.remove(id);
        } else {
            map.insert(id.to_string(), key.map(String::from).unwrap_or_default());
        }
        if map.is_empty() {
            ctx.state.settings.module_keys = None;
        }
    }

    /// Enter / d / h / l on the Keybinds page and on a shortcut's page.
    fn keybind_action(
        &self,
        item: &ModuleItem,
        action: ItemAction,
        ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        let kb = ctx.config.effective_keybinds(ctx.state);
        let enter = matches!(action, ItemAction::Select | ItemAction::Increment);
        let delete = action == ItemAction::Delete;

        if let Some(id) = item.meta.get("module") {
            let catalog = module_catalog();
            let Some(info) = catalog.iter().find(|m| m.id == *id) else {
                return ModuleOutcome::Stay(None);
            };
            if enter {
                return ModuleOutcome::Prompt {
                    prompt: format!(
                        "Leader key for {} (one character, empty = none):",
                        info.name
                    ),
                    secret: false,
                    context_id: format!("modkey:{id}"),
                };
            }
            if delete {
                if module_key(info, &kb) == Some(info.default_key) {
                    return ModuleOutcome::Stay(Some("Already the built-in key".to_string()));
                }
                if let Some(owner) = key_owner(info.default_key, &kb, &catalog, Some(id), None) {
                    return ModuleOutcome::Error(format!(
                        "`{}` is taken by {owner}; give it another key first",
                        info.default_key
                    ));
                }
                if let Some(map) = ctx.state.settings.module_keys.as_mut() {
                    map.remove(id);
                    if map.is_empty() {
                        ctx.state.settings.module_keys = None;
                    }
                }
                return self.saved(
                    ctx,
                    format!("{} → {} (built-in)", info.name, info.default_key),
                );
            }
            return ModuleOutcome::Stay(None);
        }

        if let Some(idx) = item
            .meta
            .get("shortcut")
            .and_then(|i| i.parse::<usize>().ok())
        {
            if enter {
                self.set_view(SettingsView::Shortcut(idx));
                return ModuleOutcome::Refresh(None);
            }
            if delete {
                let label = kb.shortcuts.get(idx).map(|s| s.label().to_string());
                return ModuleOutcome::Confirm {
                    prompt: format!("Delete shortcut “{}”? [y/N]", label.unwrap_or_default()),
                    action_id: format!("sc-delete:{idx}"),
                };
            }
            return ModuleOutcome::Stay(None);
        }

        if item.id == "sc-add" && enter {
            return ModuleOutcome::Prompt {
                prompt: "Command to run (without the colon, e.g. vol 50 or open windows):"
                    .to_string(),
                secret: false,
                context_id: "sc-new".to_string(),
            };
        }

        let SettingsView::Shortcut(idx) = self.view() else {
            return ModuleOutcome::Stay(None);
        };
        let Some(current) = kb.shortcuts.get(idx).cloned() else {
            return ModuleOutcome::Stay(None);
        };
        let field = item.id.strip_prefix("sc-").unwrap_or("");
        match (field, enter, delete) {
            ("delete", true, _) | ("delete", _, true) => ModuleOutcome::Confirm {
                prompt: format!("Delete shortcut “{}”? [y/N]", current.label()),
                action_id: format!("sc-delete:{idx}"),
            },
            ("leader" | "global", _, true) => {
                let mut list = kb.shortcuts.clone();
                if field == "leader" {
                    list[idx].leader.clear();
                } else {
                    list[idx].global.clear();
                }
                Self::save_shortcuts(ctx, list);
                self.saved(
                    ctx,
                    format!(
                        "{} cleared",
                        if field == "leader" {
                            "Leader key"
                        } else {
                            "Hotkey"
                        }
                    ),
                )
            }
            ("name" | "command" | "leader" | "global", true, _) => {
                let prompt = match field {
                    "name" => "Name (empty = the command):".to_string(),
                    "command" => format!("Command (now :{}):", current.command.trim()),
                    "leader" => "Leader key (one character, empty = none):".to_string(),
                    _ => "Global hotkey, e.g. SUPER + SHIFT + V (empty = none):".to_string(),
                };
                ModuleOutcome::Prompt {
                    prompt,
                    secret: false,
                    context_id: format!("sc-{field}:{idx}"),
                }
            }
            _ => ModuleOutcome::Stay(None),
        }
    }

    fn saved(&self, ctx: &mut ModuleContext<'_>, message: String) -> ModuleOutcome {
        if let Err(e) = ctx.state.save() {
            return ModuleOutcome::Error(format!("Could not save settings: {e}"));
        }
        ModuleOutcome::SettingsChanged(Some(message))
    }

    fn keybind_prompt(
        &self,
        context_id: &str,
        input: &str,
        ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        let kb = ctx.config.effective_keybinds(ctx.state);
        let catalog = module_catalog();

        if let Some(id) = context_id.strip_prefix("modkey:") {
            let Some(info) = catalog.iter().find(|m| m.id == id) else {
                return ModuleOutcome::Stay(None);
            };
            let key = match check_leader_key(input) {
                Ok(k) => k,
                Err(e) => return ModuleOutcome::Error(e),
            };
            let old = module_key(info, &kb);
            if key == old {
                return ModuleOutcome::Stay(None);
            }
            let mut message = match key {
                Some(k) => format!("{} → {k}", info.name),
                None => format!("{} has no leader key now", info.name),
            };
            if let Some(k) = key {
                // A module already on that key swaps with this one; a shortcut has to move first.
                if let Some(other) = catalog
                    .iter()
                    .find(|m| m.id != id && module_key(m, &kb) == Some(k))
                {
                    Self::set_module_key(ctx, &other.id, old, other.default_key);
                    message.push_str(&match old {
                        Some(o) => format!(" · {} → {o}", other.name),
                        None => format!(" · {} has no key now", other.name),
                    });
                } else if let Some(owner) = key_owner(k, &kb, &catalog, Some(id), None) {
                    return ModuleOutcome::Error(format!("`{k}` is taken by {owner}"));
                }
            }
            Self::set_module_key(ctx, id, key, info.default_key);
            return self.saved(ctx, message);
        }

        if context_id == "sc-new" {
            let command = input.trim().trim_start_matches(':').trim();
            if command.is_empty() {
                return ModuleOutcome::Stay(None);
            }
            let mut list = kb.shortcuts.clone();
            list.push(ShortcutConfig {
                command: command.to_string(),
                ..ShortcutConfig::default()
            });
            let idx = list.len() - 1;
            Self::save_shortcuts(ctx, list);
            self.set_view(SettingsView::Shortcut(idx));
            return self.saved(
                ctx,
                format!("Added :{command} · now give it a leader key or a hotkey"),
            );
        }

        let Some((field, idx)) = context_id
            .strip_prefix("sc-")
            .and_then(|r| r.split_once(':'))
            .and_then(|(f, i)| Some((f, i.parse::<usize>().ok()?)))
        else {
            return ModuleOutcome::Stay(None);
        };
        let mut list = kb.shortcuts.clone();
        if idx >= list.len() {
            return ModuleOutcome::Stay(None);
        }
        let input = input.trim();
        let message = match field {
            "name" => {
                list[idx].name = input.to_string();
                format!("Renamed to {}", list[idx].label())
            }
            "command" => {
                let command = input.trim_start_matches(':').trim();
                if command.is_empty() {
                    return ModuleOutcome::Error("The command can't be empty".to_string());
                }
                list[idx].command = command.to_string();
                format!("Runs :{command}")
            }
            "leader" => {
                let key = match check_leader_key(input) {
                    Ok(k) => k,
                    Err(e) => return ModuleOutcome::Error(e),
                };
                if let Some(k) = key {
                    if let Some(owner) = key_owner(k, &kb, &catalog, None, Some(idx)) {
                        return ModuleOutcome::Error(format!(
                            "`{k}` is taken by {owner}; rebind that first"
                        ));
                    }
                }
                list[idx].leader = key.map(String::from).unwrap_or_default();
                match key {
                    Some(k) => format!("Leader key {k}"),
                    None => "Leader key cleared".to_string(),
                }
            }
            "global" => {
                if input.is_empty() {
                    list[idx].global.clear();
                    "Hotkey cleared".to_string()
                } else {
                    let combo = match Combo::parse(input) {
                        Ok(c) => c,
                        Err(e) => return ModuleOutcome::Error(e),
                    };
                    if let Some(other) = list.iter().enumerate().find(|(i, s)| {
                        *i != idx && Combo::parse(&s.global).ok().as_ref() == Some(&combo)
                    }) {
                        return ModuleOutcome::Error(format!(
                            "{} already runs “{}”",
                            combo.display(),
                            other.1.label()
                        ));
                    }
                    list[idx].global = combo.display();
                    let clash = keybinds::conflicts(&combo);
                    if clash.is_empty() {
                        format!("Hotkey {}", combo.display())
                    } else {
                        format!(
                            "Hotkey {} · also bound in your Hyprland config ({}); both will run",
                            combo.display(),
                            clash.join(", ")
                        )
                    }
                }
            }
            _ => return ModuleOutcome::Stay(None),
        };
        Self::save_shortcuts(ctx, list);
        self.saved(ctx, message)
    }
}

impl CommandModule for SettingsModule {
    fn id(&self) -> &str {
        "settings"
    }

    fn name(&self) -> &str {
        "Settings"
    }

    fn description(&self) -> &str {
        "Bar, widgets, overlay, lid close, leader keys & shortcuts"
    }

    fn icon(&self) -> &str {
        "󰕰"
    }

    fn key(&self) -> char {
        'o'
    }

    fn aliases(&self) -> Vec<&str> {
        vec![
            "layout",
            "bar",
            "widgets",
            "panel",
            "lid",
            "keybinds",
            "keys",
            "shortcuts",
            "lockscreen",
            "idle",
            "autolock",
            "caffeine",
        ]
    }

    fn submit_prompt(
        &self,
        context_id: &str,
        input: &str,
        ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        self.keybind_prompt(context_id, input, ctx)
    }

    fn confirm(&self, action_id: &str, ctx: &mut ModuleContext<'_>) -> ModuleOutcome {
        let Some(idx) = action_id
            .strip_prefix("sc-delete:")
            .and_then(|i| i.parse::<usize>().ok())
        else {
            return ModuleOutcome::Stay(None);
        };
        let mut list = ctx.config.effective_keybinds(ctx.state).shortcuts;
        if idx >= list.len() {
            return ModuleOutcome::Stay(None);
        }
        let removed = list.remove(idx);
        Self::save_shortcuts(ctx, list);
        if matches!(self.view(), SettingsView::Shortcut(_)) {
            self.set_view(SettingsView::Keybinds);
        }
        self.saved(ctx, format!("Deleted shortcut “{}”", removed.label()))
    }

    fn on_open(&self) {
        self.set_view(SettingsView::Menu);
    }

    /// `:idle`, `:keybinds`, `:widgets`… open straight on their page.
    fn opened_as(&self, name: &str) {
        let page = match name.to_lowercase().as_str() {
            "lockscreen" | "idle" | "autolock" | "caffeine" => SettingsView::Lock,
            "keybinds" | "keys" | "shortcuts" => SettingsView::Keybinds,
            "widgets" => SettingsView::Widgets,
            "bar" | "panel" => SettingsView::Bar,
            "lid" => SettingsView::Power,
            _ => return,
        };
        self.set_view(page);
    }

    fn go_back(&self) -> bool {
        match self.view() {
            SettingsView::Menu => false,
            SettingsView::Shortcut(_) => {
                self.set_view(SettingsView::Keybinds);
                true
            }
            _ => {
                self.set_view(SettingsView::Menu);
                true
            }
        }
    }

    fn breadcrumb_suffix(&self) -> Option<String> {
        match self.view() {
            SettingsView::Menu => None,
            SettingsView::Shortcut(_) => Some(format!(
                "Keybinds › {}",
                self.shortcut_label
                    .lock()
                    .map(|l| l.clone())
                    .unwrap_or_default()
            )),
            v => Some(v.title().to_string()),
        }
    }

    fn hints(&self) -> Vec<(&'static str, &'static str)> {
        match self.view() {
            SettingsView::Menu => vec![("j/k", "move"), ("Enter/l", "open"), ("Esc", "back")],
            SettingsView::Lock => LockModule.hints(),
            SettingsView::Keybinds => vec![
                ("j/k", "move"),
                ("Enter", "change / edit"),
                ("d", "restore / delete"),
                ("/", "filter"),
                ("Esc", "back"),
            ],
            SettingsView::Shortcut(_) => vec![
                ("j/k", "move"),
                ("Enter", "edit"),
                ("d", "clear"),
                ("Esc", "back"),
            ],
            SettingsView::Widgets => vec![
                ("j/k", "move"),
                ("h/l", "change side"),
                ("J/K", "reorder"),
                ("Enter", "add / remove"),
                ("d", "remove"),
                ("Esc", "back"),
            ],
            _ => vec![
                ("j/k", "move"),
                ("Enter/Space", "toggle / next"),
                ("h/l", "less / more"),
                ("Esc", "back"),
            ],
        }
    }

    fn items(&self, ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        let (bar, vim, idle) = Self::current(ctx);
        let mut items = Vec::new();
        match self.view() {
            SettingsView::Menu => Self::menu_items(ctx, &bar, &vim, &idle, &mut items),
            SettingsView::Bar => Self::bar_items(&bar, &mut items),
            SettingsView::Size => Self::size_items(&bar, &mut items),
            SettingsView::Widgets => Self::widget_items(&bar, &mut items),
            SettingsView::Overlay => Self::overlay_items(&vim, &mut items),
            SettingsView::Power => Self::power_items(&idle, &mut items),
            SettingsView::Lock => return LockModule.items(ctx),
            SettingsView::Keybinds => {
                self.keybind_items(&ctx.config.effective_keybinds(ctx.state), &mut items)
            }
            SettingsView::Shortcut(idx) => {
                let kb = ctx.config.effective_keybinds(ctx.state);
                if let (Ok(mut l), Some(s)) = (self.shortcut_label.lock(), kb.shortcuts.get(idx)) {
                    *l = s.label().to_string();
                }
                Self::shortcut_items(idx, &kb, &mut items)
            }
        }
        items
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
        if action == ItemAction::Refresh {
            return ModuleOutcome::Refresh(None);
        }
        let forward = !matches!(action, ItemAction::Decrement);
        let wrap = matches!(action, ItemAction::Select | ItemAction::Toggle);
        // Settings rows only react to Enter / Space / h / l.
        let adjusts = matches!(
            action,
            ItemAction::Select | ItemAction::Toggle | ItemAction::Increment | ItemAction::Decrement
        );

        if self.view() == SettingsView::Lock {
            return LockModule.activate(Some(item), action, ctx);
        }
        if matches!(
            self.view(),
            SettingsView::Keybinds | SettingsView::Shortcut(_)
        ) {
            return self.keybind_action(item, action, ctx);
        }

        if let Some(page) = item.meta.get("page") {
            if !matches!(action, ItemAction::Select | ItemAction::Increment) {
                return ModuleOutcome::Stay(None);
            }
            if let Some(v) = SettingsView::PAGES.into_iter().find(|v| v.id() == page) {
                self.set_view(v);
            }
            return ModuleOutcome::Refresh(None);
        }

        let (bar, vim, idle) = Self::current(ctx);
        let s: &mut SettingsState = &mut ctx.state.settings;

        let message = if item.id.starts_with("w:") {
            match Self::widget_action(item, action, &bar, s) {
                Ok(m) => m,
                Err(outcome) => return outcome,
            }
        } else if item.id.starts_with("empty:") || !adjusts {
            return ModuleOutcome::Stay(None);
        } else {
            match item.id.as_str() {
                "bar-enabled" => {
                    let v = !bar.enabled;
                    s.bar_enabled = Some(v);
                    format!("Bar {}", if v { "on" } else { "off" })
                }
                "position" => {
                    let v = match bar.position {
                        BarPosition::Top => BarPosition::Bottom,
                        BarPosition::Bottom => BarPosition::Top,
                    };
                    // Keep the gap to the edge when the bar changes sides.
                    s.edge_margin = Some(edge_margin(&bar));
                    s.position = Some(v);
                    format!(
                        "Bar → {}",
                        if v == BarPosition::Top {
                            "top"
                        } else {
                            "bottom"
                        }
                    )
                }
                "style" => {
                    let v = !bar.floating_islands;
                    s.floating_islands = Some(v);
                    format!("Bar style → {}", if v { "islands" } else { "full width" })
                }
                "height" => {
                    let v = step(HEIGHTS, bar.height, forward, wrap);
                    s.height = Some(v);
                    format!("Bar height → {v} px")
                }
                "spacing" => {
                    let v = step(SPACINGS, bar.spacing, forward, wrap);
                    s.spacing = Some(v);
                    format!("Widget spacing → {v} px")
                }
                "edge-margin" => {
                    let v = step(EDGE_MARGINS, edge_margin(&bar), forward, wrap);
                    s.edge_margin = Some(v);
                    format!("Edge gap → {v} px")
                }
                "side-margin" => {
                    let v = step(SIDE_MARGINS, bar.margin_left, forward, wrap);
                    s.side_margin = Some(v);
                    format!("Side gap → {v} px")
                }
                "exclusive-zone" => {
                    let v = !bar.exclusive_zone;
                    s.exclusive_zone = Some(v);
                    format!("Reserve space {}", if v { "on" } else { "off" })
                }
                "layer" => {
                    let v = if bar.layer == BarLayer::Top {
                        BarLayer::Bottom
                    } else {
                        BarLayer::Top
                    };
                    s.layer = Some(v);
                    if v == BarLayer::Top {
                        "Bar drawn above windows"
                    } else {
                        "Bar drawn below windows"
                    }
                    .to_string()
                }
                "apps-grid" => {
                    let v = !vim.apps_grid;
                    s.apps_grid = Some(v);
                    format!("App launcher → {}", if v { "grid" } else { "list" })
                }
                "app-columns" => {
                    let v = step(GRID_COLUMNS, vim.app_grid_columns, forward, wrap);
                    s.app_grid_columns = Some(v);
                    format!("Launcher columns → {}", grid_columns_label(v))
                }
                "relative-numbers" => {
                    let v = !vim.relative_numbers;
                    s.relative_numbers = Some(v);
                    format!("Relative line numbers {}", if v { "on" } else { "off" })
                }
                "ignore-lid" => {
                    let v = !idle.ignore_lid;
                    s.ignore_lid = Some(v);
                    if v {
                        "Closing the lid keeps the laptop on"
                    } else {
                        "Closing the lid does the system default again"
                    }
                    .to_string()
                }
                "overlay-width" => {
                    let v = step(OVERLAY_WIDTHS, vim.overlay_width.max(0), forward, wrap);
                    s.overlay_width = Some(v);
                    format!("Content width → {}", overlay_width_label(v))
                }
                "reset" => {
                    if action != ItemAction::Select {
                        return ModuleOutcome::Stay(None);
                    }
                    *s = SettingsState::default();
                    "Settings reset to config.yaml".to_string()
                }
                _ => return ModuleOutcome::Stay(None),
            }
        };

        if let Err(e) = ctx.state.save() {
            return ModuleOutcome::Error(format!("Could not save settings: {e}"));
        }
        ModuleOutcome::SettingsChanged(Some(message))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zones() -> Zones {
        Zones {
            left: vec!["battery".into(), "cpu".into()],
            center: vec!["workspaces".into()],
            right: vec!["clock".into()],
        }
    }

    #[test]
    fn shifting_moves_into_the_near_end() {
        let mut z = zones();
        assert!(z.shift(Zone::Left, 1, true));
        assert_eq!(z.center, vec!["cpu", "workspaces"]);
        assert!(z.shift(Zone::Right, 0, false));
        assert_eq!(z.center, vec!["cpu", "workspaces", "clock"]);
        assert!(z.right.is_empty());
        assert!(!z.shift(Zone::Left, 0, false));
    }

    #[test]
    fn reorders_within_a_zone() {
        let mut z = zones();
        assert!(z.reorder(Zone::Left, 0, true));
        assert_eq!(z.left, vec!["cpu", "battery"]);
        assert!(!z.reorder(Zone::Left, 1, true));
        assert!(!z.reorder(Zone::Left, 0, false));
    }

    #[test]
    fn pages_open_and_step_back_to_the_menu() {
        let m = SettingsModule::new();
        assert_eq!(m.breadcrumb_suffix(), None);
        assert!(!m.go_back());
        m.set_view(SettingsView::Widgets);
        assert_eq!(m.breadcrumb_suffix().as_deref(), Some("Widgets"));
        assert!(m.go_back());
        assert_eq!(m.view(), SettingsView::Menu);
        m.set_view(SettingsView::Size);
        m.on_open();
        assert_eq!(m.view(), SettingsView::Menu);
    }

    #[test]
    fn aliases_count_as_placed() {
        let bar = BarConfig::default();
        assert_eq!(canonical("ram", &bar), "memory");
        assert_eq!(canonical("wifi", &bar), "network");
        assert_eq!(canonical("custom:kernel", &bar), "custom:kernel");
    }
}
