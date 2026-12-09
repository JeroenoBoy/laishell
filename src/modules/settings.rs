//! `o` — Settings, split into sub-menus:
//! - **Bar**: on/off, position, islands or full width, reserve space, above/below windows
//! - **Size & spacing**: height, widget spacing, edge and side gaps
//! - **Widgets**: which widgets sit on the left, center or right, and in what order
//! - **Overlay**: launcher grid/list and columns, leader columns, line numbers, content width
//! - **Power**: keep running with the lid closed
//!
//! Changes are saved in the runtime state file (they win over config.yaml) and apply at once.

use crate::config::{BarConfig, BarLayer, BarPosition, IdleConfig, SettingsState, VimConfig};
use crate::modules::{
    BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome,
};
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
}

impl SettingsView {
    const PAGES: [SettingsView; 5] = [
        SettingsView::Bar,
        SettingsView::Size,
        SettingsView::Widgets,
        SettingsView::Overlay,
        SettingsView::Power,
    ];

    fn id(self) -> &'static str {
        match self {
            SettingsView::Menu => "menu",
            SettingsView::Bar => "bar",
            SettingsView::Size => "size",
            SettingsView::Widgets => "widgets",
            SettingsView::Overlay => "overlay",
            SettingsView::Power => "power",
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
        }
    }
}

pub struct SettingsModule {
    view: Mutex<SettingsView>,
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
const LEADER_COLUMNS: &[u32] = &[1, 2, 3, 4, 5, 6];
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
    ("network", "Network", "󰖩"),
    ("bluetooth", "Bluetooth", "󰂯"),
    ("audio", "Volume", "󰕾"),
    ("wallpaper", "Wallpaper", "󰸉"),
    ("timer", "Timers & stopwatch", "󰔛"),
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
        "wifi" => "network",
        "bt" => "bluetooth",
        "volume" => "audio",
        "sep" => "separator",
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
        "Automatic".to_string()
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
                SettingsView::Menu => continue,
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
        items.push(value_item(
            "leader-columns",
            "Menu columns",
            "Columns in the leader menu",
            "󰘸",
            vim.leader_columns.to_string(),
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
        };
        zones.save(s);
        Ok(message)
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
        "Bar position, size & widgets, launcher grid & overlay width, lid close"
    }

    fn icon(&self) -> &str {
        "󰕰"
    }

    fn key(&self) -> char {
        'o'
    }

    fn aliases(&self) -> Vec<&str> {
        vec!["layout", "bar", "widgets", "panel", "lid"]
    }

    fn max_content_width(&self) -> Option<i32> {
        Some(640)
    }

    fn on_open(&self) {
        self.set_view(SettingsView::Menu);
    }

    fn go_back(&self) -> bool {
        if self.view() == SettingsView::Menu {
            return false;
        }
        self.set_view(SettingsView::Menu);
        true
    }

    fn breadcrumb_suffix(&self) -> Option<String> {
        match self.view() {
            SettingsView::Menu => None,
            v => Some(v.title().to_string()),
        }
    }

    fn hints(&self) -> Vec<(&'static str, &'static str)> {
        match self.view() {
            SettingsView::Menu => vec![("j/k", "move"), ("Enter/l", "open"), ("Esc", "back")],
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
                "leader-columns" => {
                    let v = step(LEADER_COLUMNS, vim.leader_columns, forward, wrap);
                    s.leader_columns = Some(v);
                    format!("Menu columns → {v}")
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
