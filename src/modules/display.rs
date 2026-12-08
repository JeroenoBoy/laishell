use crate::modules::{
    BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome,
};
use crate::system::display::{self, BRIGHTNESS_PRESETS, SCALE_PRESETS};
use std::sync::Mutex;

#[derive(Debug, Clone, PartialEq, Eq)]
enum DisplayView {
    Overview,
    BrightnessPicker,
    Monitor(String),
    ModePicker(String),
    ScalePicker(String),
    PositionPicker(String),
}

pub struct DisplayModule {
    view: Mutex<DisplayView>,
}

impl DisplayModule {
    pub fn new() -> Self {
        Self {
            view: Mutex::new(DisplayView::Overview),
        }
    }

    fn current_view(&self) -> DisplayView {
        self.view
            .lock()
            .map(|v| v.clone())
            .unwrap_or(DisplayView::Overview)
    }

    fn set_view(&self, next: DisplayView) {
        if let Ok(mut guard) = self.view.lock() {
            *guard = next;
        }
    }
}

impl Default for DisplayModule {
    fn default() -> Self {
        Self::new()
    }
}

impl CommandModule for DisplayModule {
    fn id(&self) -> &str {
        "display"
    }

    fn name(&self) -> &str {
        "Display Settings"
    }

    fn description(&self) -> &str {
        "Monitor modes, scaling, rotation, VRR, position & brightness"
    }

    fn icon(&self) -> &str {
        "󰍹"
    }

    fn key(&self) -> char {
        'd'
    }

    fn aliases(&self) -> Vec<&str> {
        vec!["disp", "monitor", "monitors", "screen", "brightness"]
    }

    fn on_open(&self) {
        self.set_view(DisplayView::Overview);
    }

    fn go_back(&self) -> bool {
        let next = match self.current_view() {
            DisplayView::Overview => return false,
            DisplayView::BrightnessPicker | DisplayView::Monitor(_) => DisplayView::Overview,
            DisplayView::ModePicker(mon)
            | DisplayView::ScalePicker(mon)
            | DisplayView::PositionPicker(mon) => DisplayView::Monitor(mon),
        };
        self.set_view(next);
        true
    }

    fn breadcrumb_suffix(&self) -> Option<String> {
        match self.current_view() {
            DisplayView::Overview => None,
            DisplayView::BrightnessPicker => Some("Brightness".to_string()),
            DisplayView::Monitor(m) => Some(m),
            DisplayView::ModePicker(m) => Some(format!("{m} › Resolution & Hz")),
            DisplayView::ScalePicker(m) => Some(format!("{m} › Scale")),
            DisplayView::PositionPicker(m) => Some(format!("{m} › Position & Mirror")),
        }
    }

    fn hints(&self) -> Vec<(&'static str, &'static str)> {
        match self.current_view() {
            DisplayView::Overview => vec![
                ("j/k", "move"),
                ("Enter", "open / apply"),
                ("h/l", "adjust"),
                ("t", "monitor on/off"),
                ("d", "rotate"),
            ],
            DisplayView::Monitor(_) => vec![
                ("j/k", "move"),
                ("Enter", "open / apply"),
                ("h/l", "adjust"),
                ("Esc", "back"),
            ],
            _ => vec![
                ("j/k", "move"),
                ("/", "filter"),
                ("Enter", "apply"),
                ("Esc", "back"),
            ],
        }
    }

    fn items(&self, _ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        match self.current_view() {
            DisplayView::Overview => build_overview_items(),
            DisplayView::BrightnessPicker => build_brightness_picker_items(),
            DisplayView::Monitor(mon_name) => build_monitor_menu_items(&mon_name),
            DisplayView::ModePicker(mon_name) => build_mode_picker_items(&mon_name),
            DisplayView::ScalePicker(mon_name) => build_scale_picker_items(&mon_name),
            DisplayView::PositionPicker(mon_name) => build_position_picker_items(&mon_name),
        }
    }

    fn activate(
        &self,
        item: Option<&ModuleItem>,
        action: ItemAction,
        _ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        if action == ItemAction::Refresh {
            return ModuleOutcome::Refresh(Some("Refreshed display settings".to_string()));
        }
        let Some(item) = item else {
            return ModuleOutcome::Stay(None);
        };

        if item.id == "__back" {
            self.go_back();
            return ModuleOutcome::Refresh(None);
        }

        // Overview: Screen brightness
        if item.id == "__brightness" {
            return match action {
                ItemAction::Increment => outcome(display::adjust_brightness(5)),
                ItemAction::Decrement => outcome(display::adjust_brightness(-5)),
                ItemAction::Select => {
                    self.set_view(DisplayView::BrightnessPicker);
                    ModuleOutcome::Refresh(None)
                }
                ItemAction::Toggle => {
                    let cur = display::get_brightness_pct().unwrap_or(50);
                    let next = if cur >= 80 { 30 } else { 100 };
                    outcome(display::set_brightness_pct(next))
                }
                _ => ModuleOutcome::Stay(None),
            };
        }

        // Brightness preset item
        if let Some(pct_str) = item.meta.get("brightness_pct") {
            if action == ItemAction::Select {
                if let Ok(pct) = pct_str.parse::<u32>() {
                    return outcome(display::set_brightness_pct(pct));
                }
            }
            return ModuleOutcome::Stay(None);
        }

        // Overview: Adaptive Sync (VRR)
        if item.id == "__vrr" {
            let cur = display::get_vrr_mode();
            let next = match action {
                ItemAction::Select | ItemAction::Toggle | ItemAction::Increment => (cur + 1) % 3,
                ItemAction::Decrement => (cur + 2) % 3,
                _ => return ModuleOutcome::Stay(None),
            };
            return outcome(display::set_vrr_mode(next));
        }

        // "Stop mirroring": one monitor (its name) or every mirroring screen ("*")
        if let Some(target) = item.meta.get("stop_mirror") {
            if action != ItemAction::Select {
                return ModuleOutcome::Stay(None);
            }
            if target == "*" {
                return outcome(display::stop_all_mirroring());
            }
            let monitors = display::list_monitors();
            return match monitors.iter().find(|m| &m.name == target) {
                Some(mon) => outcome(display::stop_mirroring(mon)),
                None => ModuleOutcome::Error(format!("Monitor `{target}` no longer connected")),
            };
        }

        // Overview: Multi-monitor layout preset
        if let Some(layout) = item.meta.get("layout") {
            if action == ItemAction::Select {
                return outcome(display::apply_multi_monitor_layout(layout));
            }
            return ModuleOutcome::Stay(None);
        }

        // Overview: Monitor row -> Enter opens that monitor's display settings menu!
        if let Some(mon_name) = item.meta.get("open_monitor") {
            if action == ItemAction::Select {
                self.set_view(DisplayView::Monitor(mon_name.clone()));
                return ModuleOutcome::Refresh(None);
            }
            let monitors = display::list_monitors();
            let Some(mon) = monitors.iter().find(|m| &m.name == mon_name) else {
                return ModuleOutcome::Error(format!("Monitor `{mon_name}` no longer connected"));
            };
            return match action {
                ItemAction::Increment => outcome(display::apply_monitor_scale(mon, 1)),
                ItemAction::Decrement => outcome(display::apply_monitor_scale(mon, -1)),
                ItemAction::Toggle => outcome(display::toggle_monitor_enabled(mon)),
                ItemAction::Delete => outcome(display::cycle_monitor_transform(mon, 1)),
                _ => ModuleOutcome::Stay(None),
            };
        }

        // Per-monitor settings menu actions
        if let Some(mon_name) = item.meta.get("mon_action_target") {
            let monitors = display::list_monitors();
            let Some(mon) = monitors.iter().find(|m| &m.name == mon_name) else {
                self.set_view(DisplayView::Overview);
                return ModuleOutcome::Error(format!("Monitor `{mon_name}` no longer connected"));
            };

            match item.id.as_str() {
                "opt:modes" => match action {
                    ItemAction::Select => {
                        self.set_view(DisplayView::ModePicker(mon_name.clone()));
                        return ModuleOutcome::Refresh(None);
                    }
                    ItemAction::Increment => return outcome(display::cycle_monitor_mode(mon, 1)),
                    ItemAction::Decrement => return outcome(display::cycle_monitor_mode(mon, -1)),
                    _ => return ModuleOutcome::Stay(None),
                },
                "opt:scale" => match action {
                    ItemAction::Select => {
                        self.set_view(DisplayView::ScalePicker(mon_name.clone()));
                        return ModuleOutcome::Refresh(None);
                    }
                    ItemAction::Increment => return outcome(display::apply_monitor_scale(mon, 1)),
                    ItemAction::Decrement => return outcome(display::apply_monitor_scale(mon, -1)),
                    _ => return ModuleOutcome::Stay(None),
                },
                "opt:transform" => match action {
                    ItemAction::Select | ItemAction::Toggle | ItemAction::Increment => {
                        return outcome(display::cycle_monitor_transform(mon, 1));
                    }
                    ItemAction::Decrement => {
                        return outcome(display::cycle_monitor_transform(mon, -1));
                    }
                    _ => return ModuleOutcome::Stay(None),
                },
                "opt:position" => {
                    if action == ItemAction::Select {
                        self.set_view(DisplayView::PositionPicker(mon_name.clone()));
                        return ModuleOutcome::Refresh(None);
                    }
                    return ModuleOutcome::Stay(None);
                }
                "opt:dpms" => {
                    if matches!(action, ItemAction::Select | ItemAction::Toggle) {
                        return outcome(display::toggle_monitor_dpms(mon));
                    }
                    return ModuleOutcome::Stay(None);
                }
                "opt:enable" => {
                    if matches!(action, ItemAction::Select | ItemAction::Toggle) {
                        return outcome(display::toggle_monitor_enabled(mon));
                    }
                    return ModuleOutcome::Stay(None);
                }
                "opt:reset" => {
                    if action == ItemAction::Select {
                        return outcome(display::reset_monitor_auto(mon));
                    }
                    return ModuleOutcome::Stay(None);
                }
                _ => {}
            }
        }

        // Sub-picker selections: Mode, Scale, Position/Mirror
        if let Some(mon_name) = item.meta.get("picker_monitor") {
            if action != ItemAction::Select {
                return ModuleOutcome::Stay(None);
            }
            let monitors = display::list_monitors();
            let Some(mon) = monitors.iter().find(|m| &m.name == mon_name) else {
                self.set_view(DisplayView::Overview);
                return ModuleOutcome::Error(format!("Monitor `{mon_name}` no longer connected"));
            };

            if let Some(mode) = item.meta.get("mode_value") {
                return outcome(display::set_monitor_mode(mon, mode));
            }
            if let Some(scale_str) = item.meta.get("scale_value") {
                return if scale_str == "auto" {
                    outcome(display::set_monitor_scale_auto(mon))
                } else if let Ok(s) = scale_str.parse::<f64>() {
                    outcome(display::set_monitor_scale(mon, s))
                } else {
                    ModuleOutcome::Error("Invalid scale value".to_string())
                };
            }
            if let Some(pos) = item.meta.get("position_value") {
                return outcome(display::set_monitor_position(mon, pos));
            }
            if let Some(target) = item.meta.get("mirror_target") {
                return outcome(display::mirror_monitor(mon, target));
            }
        }

        ModuleOutcome::Stay(None)
    }
}

fn outcome(res: Result<String, String>) -> ModuleOutcome {
    match res {
        Ok(msg) => ModuleOutcome::Refresh(Some(msg)),
        Err(e) => ModuleOutcome::Error(e),
    }
}

fn build_overview_items() -> Vec<ModuleItem> {
    let mut items = Vec::new();
    let monitors = display::list_monitors();

    if let Some(pct) = display::get_brightness_pct() {
        items.push(
            ModuleItem::new("__brightness", "Brightness")
                .with_subtitle("h / l to adjust · Enter for presets")
                .with_icon("󰃠")
                .with_badge(format!("{pct}%"), BadgeStyle::Normal)
                .with_progress(pct as f64 / 100.0)
                .with_section("Screen")
                .with_search("brightness backlight screen display"),
        );
    }

    let vrr = display::get_vrr_mode();
    items.push(
        ModuleItem::new("__vrr", "Adaptive sync (VRR)")
            .with_subtitle("Smoother motion in games · Enter to cycle Off / On / Fullscreen only")
            .with_section("Screen")
            .with_icon("󰾪")
            .with_badge(
                display::vrr_label(vrr),
                if vrr > 0 {
                    BadgeStyle::Active
                } else {
                    BadgeStyle::Normal
                },
            )
            .with_search("vrr adaptive sync freesync gsync refresh variable"),
    );

    for mon in &monitors {
        // Friendly model name first; the connector (DP-1, eDP-1…) goes in the subtitle.
        let title = if mon.description.is_empty() {
            mon.name.clone()
        } else {
            mon.description.clone()
        };

        let mut parts = vec![mon.name.clone()];
        if mon.disabled {
            parts.push("Turned off".to_string());
        } else {
            parts.push(format!("{}×{}", mon.width, mon.height));
            parts.push(format!("{:.0} Hz", mon.refresh_rate));
            if (mon.scale - 1.0).abs() > f64::EPSILON {
                parts.push(format!("{}× scale", trim_float(mon.scale)));
            }
            if mon.transform != 0 {
                parts.push(format!(
                    "Rotated {}",
                    display::transform_label(mon.transform)
                ));
            }
            if let Some(source) = mon.mirror_source_name(&monitors) {
                parts.push(format!("Mirroring {source}"));
            }
        }

        let (badge, style) = if mon.disabled {
            ("Off".to_string(), BadgeStyle::Danger)
        } else if mon.focused && monitors.len() > 1 {
            ("Active ›".to_string(), BadgeStyle::Active)
        } else {
            ("Settings ›".to_string(), BadgeStyle::Normal)
        };

        items.push(
            ModuleItem::new(format!("mon:{}", mon.name), title)
                .with_subtitle(parts.join(" · "))
                .with_icon(if mon.disabled { "󰶐" } else { "󰍹" })
                .with_badge(badge, style)
                .with_section("Monitors")
                .with_search(format!("{} {} monitor display", mon.name, mon.description))
                .with_meta("open_monitor", mon.name.clone()),
        );
    }

    // Mirroring is easy to turn on from the layouts below; make turning it off just as easy.
    let mirroring: Vec<String> = monitors
        .iter()
        .filter_map(|m| {
            m.mirror_source_name(&monitors)
                .map(|src| format!("{} → {src}", m.name))
        })
        .collect();
    if !mirroring.is_empty() {
        items.push(
            ModuleItem::new("__stop_mirror", "Stop mirroring")
                .with_subtitle(format!(
                    "Give {} its own picture again, to the right of the others",
                    mirroring.join(", ")
                ))
                .with_icon("󰍹")
                .with_badge("Mirroring", BadgeStyle::Active)
                .with_section("Multi-monitor layout")
                .with_search("stop mirroring unmirror mirror off disable mirror extend")
                .with_meta("stop_mirror", "*"),
        );
    }

    if monitors.len() >= 2 {
        let layouts = [
            (
                "extend-right",
                "Extend to the right",
                format!(
                    "{} sits to the right of {}",
                    monitors[1].name, monitors[0].name
                ),
            ),
            (
                "extend-left",
                "Extend to the left",
                format!(
                    "{} sits to the left of {}",
                    monitors[1].name, monitors[0].name
                ),
            ),
            (
                "mirror",
                "Mirror",
                format!(
                    "Show the same picture on {} and {}",
                    monitors[0].name, monitors[1].name
                ),
            ),
            (
                "primary-only",
                "Main screen only",
                format!("Use only {} and turn the others off", monitors[0].name),
            ),
            (
                "external-only",
                "Second screen only",
                format!(
                    "Use only {} and turn {} off",
                    monitors[1].name, monitors[0].name
                ),
            ),
        ];
        for (id, title, sub) in layouts {
            items.push(
                ModuleItem::new(format!("layout:{id}"), title)
                    .with_subtitle(sub)
                    .with_icon("󰍺")
                    .with_badge("Apply", BadgeStyle::Normal)
                    .with_section("Multi-monitor layout")
                    .with_search(format!("layout multi monitor {title}"))
                    .with_meta("layout", id),
            );
        }
    }

    items
}

fn build_brightness_picker_items() -> Vec<ModuleItem> {
    let mut items = vec![ModuleItem::new("__back", "← Back to Display Settings")
        .with_subtitle("Return to display overview")
        .with_icon("󰁍")];

    let current = display::get_brightness_pct().unwrap_or(0);
    for &pct in BRIGHTNESS_PRESETS {
        let is_close = (current as i32 - pct as i32).abs() <= 3;
        items.push(
            ModuleItem::new(format!("bright:{pct}"), format!("{pct}%"))
                .with_icon("󰃠")
                .with_badge(
                    if is_close { "Current" } else { "Set" },
                    if is_close {
                        BadgeStyle::Active
                    } else {
                        BadgeStyle::Normal
                    },
                )
                .with_progress(pct as f64 / 100.0)
                .with_search(format!("brightness {pct}%"))
                .with_meta("brightness_pct", pct.to_string()),
        );
    }
    items
}

fn build_monitor_menu_items(mon_name: &str) -> Vec<ModuleItem> {
    let mut items = vec![ModuleItem::new("__back", "← Back to Displays")
        .with_subtitle("Return to display overview (or press Esc)")
        .with_icon("󰁍")];

    let monitors = display::list_monitors();
    let Some(mon) = monitors.iter().find(|m| m.name == mon_name) else {
        return items;
    };

    let current_mode = format!("{}×{} · {:.0} Hz", mon.width, mon.height, mon.refresh_rate);
    items.push(
        ModuleItem::new("opt:modes", "Resolution & refresh rate")
            .with_subtitle(format!(
                "{current_mode} · {} options",
                mon.available_modes.len()
            ))
            .with_icon("󰹑")
            .with_badge("Change ›", BadgeStyle::Normal)
            .with_section("Picture")
            .with_search("resolution refresh rate hz mode fps")
            .with_meta("mon_action_target", mon.name.clone()),
    );

    items.push(
        ModuleItem::new("opt:scale", "Scale")
            .with_subtitle("Makes text and windows larger · h / l to step")
            .with_icon("󰍉")
            .with_badge(format!("{}× ›", trim_float(mon.scale)), BadgeStyle::Normal)
            .with_section("Picture")
            .with_search("scale dpi hidpi zoom")
            .with_meta("mon_action_target", mon.name.clone()),
    );

    items.push(
        ModuleItem::new("opt:transform", "Rotation")
            .with_subtitle("Enter or h / l to turn by 90°")
            .with_icon("󰑵")
            .with_badge(display::transform_label(mon.transform), BadgeStyle::Normal)
            .with_section("Picture")
            .with_search("rotation transform orientation portrait landscape")
            .with_meta("mon_action_target", mon.name.clone()),
    );

    let pos_label = if let Some(source) = mon.mirror_source_name(&monitors) {
        format!("Mirroring {source}")
    } else {
        format!("At {}, {}", mon.x, mon.y)
    };
    items.push(
        ModuleItem::new("opt:position", "Position & mirroring")
            .with_subtitle(format!(
                "{pos_label} · place next to another screen or copy it"
            ))
            .with_icon("󰆾")
            .with_badge("Change ›", BadgeStyle::Normal)
            .with_section("Arrangement")
            .with_search("position layout mirror arrange offset")
            .with_meta("mon_action_target", mon.name.clone()),
    );

    items.push(
        ModuleItem::new("opt:dpms", "Screen power")
            .with_subtitle("Blank the panel without disconnecting it")
            .with_section("Power")
            .with_icon("󰐥")
            .with_badge(
                if mon.dpms_status { "On" } else { "Off" },
                if mon.dpms_status {
                    BadgeStyle::Active
                } else {
                    BadgeStyle::Warning
                },
            )
            .with_search("dpms power sleep screen off on")
            .with_meta("mon_action_target", mon.name.clone()),
    );

    items.push(
        ModuleItem::new("opt:enable", "Use this monitor")
            .with_subtitle("Turning it off moves windows to your other screens")
            .with_section("Power")
            .with_icon(if mon.disabled { "󰶐" } else { "󰍹" })
            .with_badge(
                if mon.disabled { "Off" } else { "On" },
                if mon.disabled {
                    BadgeStyle::Danger
                } else {
                    BadgeStyle::Active
                },
            )
            .with_search("enable disable output toggle")
            .with_meta("mon_action_target", mon.name.clone()),
    );

    items.push(
        ModuleItem::new("opt:reset", "Reset to defaults")
            .with_subtitle("Recommended resolution, automatic position and scale")
            .with_section("Power")
            .with_icon("󰜉")
            .with_badge("Reset", BadgeStyle::Warning)
            .with_search("reset default auto preferred")
            .with_meta("mon_action_target", mon.name.clone()),
    );

    items
}

fn build_mode_picker_items(mon_name: &str) -> Vec<ModuleItem> {
    let mut items = vec![ModuleItem::new("__back", format!("← Back to {mon_name}"))
        .with_subtitle("Return to monitor settings")
        .with_icon("󰁍")];

    let monitors = display::list_monitors();
    let Some(mon) = monitors.iter().find(|m| m.name == mon_name) else {
        return items;
    };

    for mode in &mon.available_modes {
        let active = display::is_mode_active(mon, mode);
        items.push(
            ModuleItem::new(format!("mode:{mode}"), pretty_mode(mode))
                .with_icon("󰹑")
                .with_badge(
                    if active { "Current" } else { "Apply" },
                    if active {
                        BadgeStyle::Active
                    } else {
                        BadgeStyle::Normal
                    },
                )
                .with_search(format!("{mode} resolution refresh hz"))
                .with_meta("picker_monitor", mon.name.clone())
                .with_meta("mode_value", mode.clone()),
        );
    }
    items
}

fn build_scale_picker_items(mon_name: &str) -> Vec<ModuleItem> {
    let mut items = vec![ModuleItem::new("__back", format!("← Back to {mon_name}"))
        .with_subtitle("Return to monitor settings")
        .with_icon("󰁍")];

    let monitors = display::list_monitors();
    let Some(mon) = monitors.iter().find(|m| m.name == mon_name) else {
        return items;
    };

    items.push(
        ModuleItem::new("scale:auto", "Automatic")
            .with_subtitle("Pick a comfortable size for this screen")
            .with_icon("󰍉")
            .with_badge("Auto", BadgeStyle::Normal)
            .with_search("auto scale")
            .with_meta("picker_monitor", mon.name.clone())
            .with_meta("scale_value", "auto"),
    );

    for &preset in SCALE_PRESETS {
        let active = (mon.scale - preset).abs() < 0.03;
        items.push(
            ModuleItem::new(
                format!("scale:{preset:.2}"),
                format!("{}×", trim_float(preset)),
            )
            .with_subtitle(format!(
                "Looks like {}×{}",
                (mon.width as f64 / preset).round() as u32,
                (mon.height as f64 / preset).round() as u32
            ))
            .with_icon("󰍉")
            .with_badge(
                if active { "Current" } else { "Set" },
                if active {
                    BadgeStyle::Active
                } else {
                    BadgeStyle::Normal
                },
            )
            .with_search(format!("{preset:.2}x scale"))
            .with_meta("picker_monitor", mon.name.clone())
            .with_meta("scale_value", format!("{preset:.2}")),
        );
    }

    items
}

fn build_position_picker_items(mon_name: &str) -> Vec<ModuleItem> {
    let mut items = vec![ModuleItem::new("__back", format!("← Back to {mon_name}"))
        .with_subtitle("Return to monitor settings")
        .with_icon("󰁍")];

    let monitors = display::list_monitors();
    let Some(mon) = monitors.iter().find(|m| m.name == mon_name) else {
        return items;
    };

    let positions = [
        ("auto", "Automatic", "Let Hyprland decide", "󰆾"),
        (
            "auto-right",
            "Right",
            "To the right of your other screens",
            "󰁔",
        ),
        (
            "auto-left",
            "Left",
            "To the left of your other screens",
            "󰁍",
        ),
        ("auto-up", "Above", "Above your other screens", "󰁝"),
        ("auto-down", "Below", "Below your other screens", "󰁅"),
        ("0x0", "Top-left corner", "Pin to position 0, 0", "󰆾"),
    ];

    for (val, label, desc, icon) in positions {
        items.push(
            ModuleItem::new(format!("pos:{val}"), label)
                .with_subtitle(desc)
                .with_icon(icon)
                .with_badge("Place", BadgeStyle::Normal)
                .with_section("Place this screen")
                .with_search(format!("position {val} {label} {desc}"))
                .with_meta("picker_monitor", mon.name.clone())
                .with_meta("position_value", val),
        );
    }

    let mirror_source = mon.mirror_source_name(&monitors);
    if let Some(source) = &mirror_source {
        items.push(
            ModuleItem::new("stop-mirror", "Stop mirroring")
                .with_subtitle(format!(
                    "Stop copying {source}: {} gets its own picture, to the right",
                    mon.name
                ))
                .with_section("Mirror another screen")
                .with_icon("󰍹")
                .with_badge("Turn off", BadgeStyle::Normal)
                .with_search("stop mirroring unmirror mirror off disable")
                .with_meta("stop_mirror", mon.name.clone()),
        );
    }

    for other in &monitors {
        if other.name == mon.name {
            continue;
        }
        let mirroring = mirror_source.as_deref() == Some(other.name.as_str());
        items.push(
            ModuleItem::new(
                format!("mirror:{}", other.name),
                format!("Mirror {}", other.name),
            )
            .with_subtitle(format!("Show the same picture as {}", other.name))
            .with_section("Mirror another screen")
            .with_icon("󰍺")
            .with_badge(
                if mirroring { "Mirroring" } else { "Mirror" },
                if mirroring {
                    BadgeStyle::Active
                } else {
                    BadgeStyle::Normal
                },
            )
            .with_search(format!("mirror clone {}", other.name))
            .with_meta("picker_monitor", mon.name.clone())
            .with_meta("mirror_target", other.name.clone()),
        );
    }

    items
}

/// `1.0` → `"1"`, `1.25` → `"1.25"`, `1.50` → `"1.5"`.
fn trim_float(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// `"2560x1440@143.97Hz"` → `"2560 × 1440 · 144 Hz"`.
fn pretty_mode(raw: &str) -> String {
    let Some((res, rate)) = raw.split_once('@') else {
        return raw.to_string();
    };
    let res = res.replacen('x', " × ", 1);
    match rate.trim_end_matches("Hz").parse::<f64>() {
        Ok(hz) => format!("{res} · {hz:.0} Hz"),
        Err(_) => format!("{res} · {rate}"),
    }
}

#[cfg(test)]
mod label_tests {
    use super::*;

    #[test]
    fn floats_and_modes_are_readable() {
        assert_eq!(trim_float(1.0), "1");
        assert_eq!(trim_float(1.25), "1.25");
        assert_eq!(trim_float(1.5), "1.5");
        assert_eq!(pretty_mode("2560x1440@143.97Hz"), "2560 × 1440 · 144 Hz");
        assert_eq!(pretty_mode("weird"), "weird");
    }
}
