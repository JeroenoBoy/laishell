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
                ("Enter", "open monitor menu"),
                ("h/l", "scale / brightness"),
                ("t", "enable/disable"),
                ("d", "rotate 90°"),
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
            ModuleItem::new("__brightness", "Screen Brightness")
                .with_subtitle("h / l: ±5% · Enter: open brightness presets")
                .with_icon("󰃠")
                .with_badge(format!("{pct}%"), BadgeStyle::Accent)
                .with_progress(pct as f64 / 100.0)
                .with_search("brightness backlight screen display"),
        );
    }

    for mon in &monitors {
        let title = if mon.description.is_empty() {
            mon.name.clone()
        } else {
            format!("{} — {}", mon.name, mon.description)
        };

        let mirror_note = if !mon.mirror_of.is_empty() && mon.mirror_of != "none" {
            format!(" · Mirror of {}", mon.mirror_of)
        } else {
            String::new()
        };

        let sub = format!(
            "{}x{}@{:.0}Hz · Scale {:.2}x · Pos ({}, {}) · Rot {}{} · Enter: open settings",
            mon.width,
            mon.height,
            mon.refresh_rate,
            mon.scale,
            mon.x,
            mon.y,
            display::transform_label(mon.transform),
            mirror_note
        );

        let (badge, style) = if mon.disabled {
            ("Disabled".to_string(), BadgeStyle::Danger)
        } else if mon.focused {
            (format!("{:.2}x · Open →", mon.scale), BadgeStyle::Active)
        } else {
            (format!("{:.2}x · Open →", mon.scale), BadgeStyle::Normal)
        };

        let scale_progress = ((mon.scale - 1.0) / 1.5).clamp(0.0, 1.0);

        items.push(
            ModuleItem::new(format!("mon:{}", mon.name), title)
                .with_subtitle(sub)
                .with_icon(if mon.disabled { "󰶐" } else { "󰍹" })
                .with_badge(badge, style)
                .with_progress(scale_progress)
                .with_search(format!("{} {} monitor display", mon.name, mon.description))
                .with_meta("open_monitor", mon.name.clone()),
        );
    }

    let vrr = display::get_vrr_mode();
    items.push(
        ModuleItem::new("__vrr", "Adaptive Sync (VRR)")
            .with_subtitle("Hyprland misc:vrr — Enter or h / l to cycle Off / On / Fullscreen")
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

    if monitors.len() >= 2 {
        let layouts = [
            (
                "extend-right",
                "Layout: Extend Right",
                format!("Place {} to the right of {}", monitors[1].name, monitors[0].name),
            ),
            (
                "extend-left",
                "Layout: Extend Left",
                format!("Place {} to the left of {}", monitors[1].name, monitors[0].name),
            ),
            (
                "mirror",
                "Layout: Mirror Displays",
                format!("Mirror {} onto {}", monitors[0].name, monitors[1].name),
            ),
            (
                "primary-only",
                "Layout: Primary Only",
                format!("Use {} only and disable external displays", monitors[0].name),
            ),
            (
                "external-only",
                "Layout: External Only",
                format!("Use {} only and disable {}", monitors[1].name, monitors[0].name),
            ),
        ];
        for (id, title, sub) in layouts {
            items.push(
                ModuleItem::new(format!("layout:{id}"), title)
                    .with_subtitle(sub)
                    .with_icon("󰍺")
                    .with_badge("Layout", BadgeStyle::Normal)
                    .with_search(format!("layout multi monitor {title}") )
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
            ModuleItem::new(format!("bright:{pct}"), format!("Brightness {pct}%"))
                .with_subtitle("Press Enter to set backlight level")
                .with_icon("󰃠")
                .with_badge(
                    if is_close { "Active" } else { "Set" },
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

    let current_mode = format!("{}x{} @ {:.0}Hz", mon.width, mon.height, mon.refresh_rate);
    items.push(
        ModuleItem::new("opt:modes", "Resolution & Refresh Rate")
            .with_subtitle(format!(
                "{} available modes · Enter: pick mode · h/l: cycle",
                mon.available_modes.len()
            ))
            .with_icon("󰹑")
            .with_badge(format!("{current_mode} →"), BadgeStyle::Accent)
            .with_search("resolution refresh rate hz mode fps")
            .with_meta("mon_action_target", mon.name.clone()),
    );

    let scale_progress = ((mon.scale - 1.0) / 1.5).clamp(0.0, 1.0);
    items.push(
        ModuleItem::new("opt:scale", "Display Scale")
            .with_subtitle("h / l: step scale · Enter: choose from all presets or auto")
            .with_icon("󰍉")
            .with_badge(format!("{:.2}x →", mon.scale), BadgeStyle::Active)
            .with_progress(scale_progress)
            .with_search("scale dpi hidpi zoom")
            .with_meta("mon_action_target", mon.name.clone()),
    );

    items.push(
        ModuleItem::new("opt:transform", "Rotation / Orientation")
            .with_subtitle("Enter or h / l to rotate 0° / 90° / 180° / 270°")
            .with_icon("󰑵")
            .with_badge(display::transform_label(mon.transform), BadgeStyle::Normal)
            .with_search("rotation transform orientation portrait landscape")
            .with_meta("mon_action_target", mon.name.clone()),
    );

    let pos_label = if !mon.mirror_of.is_empty() && mon.mirror_of != "none" {
        format!("Mirror {}", mon.mirror_of)
    } else {
        format!("({}, {})", mon.x, mon.y)
    };
    items.push(
        ModuleItem::new("opt:position", "Position & Mirroring")
            .with_subtitle("Enter: set auto / left / right / up / down / 0x0 / mirror")
            .with_icon("󰆾")
            .with_badge(format!("{pos_label} →"), BadgeStyle::Normal)
            .with_search("position layout mirror arrange offset")
            .with_meta("mon_action_target", mon.name.clone()),
    );

    items.push(
        ModuleItem::new("opt:dpms", "Screen Power (DPMS)")
            .with_subtitle("Enter / Space: turn panel power off or on")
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
        ModuleItem::new("opt:enable", "Monitor Enabled")
            .with_subtitle(if mon.current_format.is_empty() {
                "Enter / Space: enable or disable output".to_string()
            } else {
                format!(
                    "Pixel format {} · Enter / Space: enable or disable output",
                    mon.current_format
                )
            })
            .with_icon(if mon.disabled { "󰶐" } else { "󰍹" })
            .with_badge(
                if mon.disabled { "Disabled" } else { "Enabled" },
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
        ModuleItem::new("opt:reset", "Reset to Preferred Auto")
            .with_subtitle(format!("Applies `{},preferred,auto,auto`", mon.name))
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
            ModuleItem::new(format!("mode:{mode}"), mode.clone())
                .with_subtitle(if active {
                    "Currently active mode"
                } else {
                    "Press Enter to apply resolution & refresh rate"
                })
                .with_icon("󰹑")
                .with_badge(
                    if active { "Active" } else { "Apply" },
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
        ModuleItem::new("scale:auto", "Auto Scale")
            .with_subtitle("Let Hyprland pick the optimal HiDPI scale automatically")
            .with_icon("󰍉")
            .with_badge("Auto", BadgeStyle::Normal)
            .with_search("auto scale")
            .with_meta("picker_monitor", mon.name.clone())
            .with_meta("scale_value", "auto"),
    );

    for &preset in SCALE_PRESETS {
        let active = (mon.scale - preset).abs() < 0.03;
        items.push(
            ModuleItem::new(format!("scale:{preset:.2}"), format!("{preset:.2}x"))
                .with_subtitle(format!(
                    "Logical size ~{}x{}",
                    (mon.width as f64 / preset).round() as u32,
                    (mon.height as f64 / preset).round() as u32
                ))
                .with_icon("󰍉")
                .with_badge(
                    if active { "Active" } else { "Set" },
                    if active {
                        BadgeStyle::Active
                    } else {
                        BadgeStyle::Normal
                    },
                )
                .with_progress(((preset - 1.0) / 1.5).clamp(0.0, 1.0))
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
        ("auto", "Auto", "Automatic placement"),
        ("auto-right", "Auto Right", "Place to the right of existing monitors"),
        ("auto-left", "Auto Left", "Place to the left of existing monitors"),
        ("auto-up", "Auto Up", "Place above existing monitors"),
        ("auto-down", "Auto Down", "Place below existing monitors"),
        ("0x0", "Origin (0x0)", "Anchor at top-left (0, 0)"),
    ];

    for (val, label, desc) in positions {
        items.push(
            ModuleItem::new(format!("pos:{val}"), label)
                .with_subtitle(desc)
                .with_icon("󰆾")
                .with_badge(val, BadgeStyle::Normal)
                .with_search(format!("position {val} {label} {desc}"))
                .with_meta("picker_monitor", mon.name.clone())
                .with_meta("position_value", val),
        );
    }

    for other in &monitors {
        if other.name == mon.name {
            continue;
        }
        let mirroring = mon.mirror_of == other.name;
        items.push(
            ModuleItem::new(
                format!("mirror:{}", other.name),
                format!("Mirror {}", other.name),
            )
            .with_subtitle(format!("Clone display output from {}", other.name))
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
