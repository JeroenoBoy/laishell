use crate::modules::{
    BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome,
};
use crate::system::display::{
    self, Align, Side, BRIGHTNESS_PRESETS, SCALE_PRESETS,
};
use crate::system::hyprland::HyprMonitor;
use std::sync::Mutex;

#[derive(Debug, Clone, PartialEq, Eq)]
enum DisplayView {
    Main,
    BrightnessPicker,
    ResolutionPicker(String),
    RefreshPicker(String),
    ScalePicker(String),
    TransformPicker(String),
    PositionPicker(String),
    LayoutPicker,
}

pub struct DisplayModule {
    view: Mutex<DisplayView>,
    focus_brightness: Mutex<bool>,
}

impl DisplayModule {
    pub fn new() -> Self {
        Self {
            view: Mutex::new(DisplayView::Main),
            focus_brightness: Mutex::new(false),
        }
    }

    fn current_view(&self) -> DisplayView {
        self.view
            .lock()
            .map(|v| v.clone())
            .unwrap_or(DisplayView::Main)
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
        "Visual layout, resolution, refresh rate, scale, rotation, VRR & brightness"
    }

    fn icon(&self) -> &str {
        "󰍹"
    }

    fn key(&self) -> char {
        'd'
    }

    fn aliases(&self) -> Vec<&str> {
        vec!["disp", "monitors", "screen", "brightness"]
    }

    fn on_open(&self) {
        self.set_view(DisplayView::Main);
        if let Ok(mut b) = self.focus_brightness.lock() {
            *b = false;
        }
    }

    fn opened_as(&self, name: &str) {
        if name.eq_ignore_ascii_case("brightness") {
            if let Ok(mut b) = self.focus_brightness.lock() {
                *b = true;
            }
        }
    }

    fn initial_tab(&self) -> Option<String> {
        let monitors = display::list_monitors();
        if monitors.len() < 2 {
            return None;
        }
        monitors
            .iter()
            .find(|m| m.focused)
            .or_else(|| monitors.first())
            .map(|m| m.name.clone())
    }

    fn initial_selection(&self) -> Option<String> {
        let focus_bright = self.focus_brightness.lock().map(|b| *b).unwrap_or(false);
        if !focus_bright {
            return None;
        }
        let monitors = display::list_monitors();
        if monitors.len() >= 2 {
            let target = monitors
                .iter()
                .find(|m| m.focused)
                .or_else(|| monitors.first())?;
            Some(format!("bright:{}", target.name))
        } else {
            Some("bright:__global".to_string())
        }
    }

    fn go_back(&self) -> bool {
        let next = match self.current_view() {
            DisplayView::Main => return false,
            _ => DisplayView::Main,
        };
        self.set_view(next);
        true
    }

    fn breadcrumb_suffix(&self) -> Option<String> {
        match self.current_view() {
            DisplayView::Main => None,
            DisplayView::BrightnessPicker => Some("Brightness".to_string()),
            DisplayView::ResolutionPicker(m) => Some(format!("{m} › Resolution")),
            DisplayView::RefreshPicker(m) => Some(format!("{m} › Refresh rate")),
            DisplayView::ScalePicker(m) => Some(format!("{m} › Scale")),
            DisplayView::TransformPicker(m) => Some(format!("{m} › Orientation")),
            DisplayView::PositionPicker(m) => Some(format!("{m} › Position & mirroring")),
            DisplayView::LayoutPicker => Some("Multi-monitor presets".to_string()),
        }
    }

    fn hints(&self) -> Vec<(&'static str, &'static str)> {
        match self.current_view() {
            DisplayView::Main => {
                let multi = display::list_monitors().len() >= 2;
                let mut h = vec![
                    ("j/k", "move"),
                    ("h/l", "adjust"),
                    ("Enter", "open / apply"),
                ];
                if multi {
                    h.push(("Tab", "next monitor"));
                }
                h.push(("y", "copy config"));
                h.push(("r", "refresh"));
                h
            }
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
            DisplayView::Main => build_main_items(),
            DisplayView::BrightnessPicker => build_brightness_picker_items(),
            DisplayView::ResolutionPicker(m) => build_resolution_picker_items(&m),
            DisplayView::RefreshPicker(m) => build_refresh_picker_items(&m),
            DisplayView::ScalePicker(m) => build_scale_picker_items(&m),
            DisplayView::TransformPicker(m) => build_transform_picker_items(&m),
            DisplayView::PositionPicker(m) => build_position_picker_items(&m),
            DisplayView::LayoutPicker => build_layout_picker_items(),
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
        if action == ItemAction::Copy {
            return copy_hyprland_config_outcome();
        }
        let Some(item) = item else {
            return ModuleOutcome::Stay(None);
        };

        if item.id == "__back" {
            self.go_back();
            return ModuleOutcome::Refresh(None);
        }

        // Brightness row (works in single and multi-monitor tabs)
        if item.meta.contains_key("brightness_row") {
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

        // Brightness preset selection
        if let Some(pct_str) = item.meta.get("brightness_pct") {
            if action == ItemAction::Select {
                if let Ok(pct) = pct_str.parse::<u32>() {
                    return outcome(display::set_brightness_pct(pct));
                }
            }
            return ModuleOutcome::Stay(None);
        }

        // Adaptive Sync (VRR) row
        if item.meta.contains_key("vrr_row") {
            let cur = display::get_vrr_mode();
            let next = match action {
                ItemAction::Select | ItemAction::Toggle | ItemAction::Increment => (cur + 1) % 3,
                ItemAction::Decrement => (cur + 2) % 3,
                _ => return ModuleOutcome::Stay(None),
            };
            return outcome(display::set_vrr_mode(next));
        }

        // Identify displays OSD
        if item.meta.contains_key("identify_displays") {
            if matches!(action, ItemAction::Select | ItemAction::Toggle) {
                return ModuleOutcome::IdentifyDisplays;
            }
            return ModuleOutcome::Stay(None);
        }

        // Copy Hyprland config row
        if item.meta.contains_key("copy_config") {
            if matches!(action, ItemAction::Select | ItemAction::Copy) {
                return copy_hyprland_config_outcome();
            }
            return ModuleOutcome::Stay(None);
        }

        // Open multi-monitor layout presets picker
        if item.meta.contains_key("open_layouts") {
            if action == ItemAction::Select {
                self.set_view(DisplayView::LayoutPicker);
                return ModuleOutcome::Refresh(None);
            }
            return ModuleOutcome::Stay(None);
        }

        // Stop mirroring: single monitor name or "*" for all
        if let Some(target) = item.meta.get("stop_mirror") {
            if !matches!(action, ItemAction::Select | ItemAction::Toggle) {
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

        // Multi-monitor layout preset selection
        if let Some(layout) = item.meta.get("layout") {
            if action == ItemAction::Select {
                return outcome(display::apply_multi_monitor_layout(layout));
            }
            return ModuleOutcome::Stay(None);
        }

        // Per-monitor setting rows in Main view
        if let (Some(mon_name), Some(kind)) = (
            item.meta.get("mon_target"),
            item.meta.get("mon_setting"),
        ) {
            let monitors = display::list_monitors();
            let Some(mon) = monitors.iter().find(|m| &m.name == mon_name) else {
                return ModuleOutcome::Error(format!("Monitor `{mon_name}` no longer connected"));
            };

            match kind.as_str() {
                "resolution" => match action {
                    ItemAction::Select => {
                        self.set_view(DisplayView::ResolutionPicker(mon_name.clone()));
                        return ModuleOutcome::Refresh(None);
                    }
                    ItemAction::Increment => {
                        return outcome(display::cycle_monitor_resolution(mon, 1));
                    }
                    ItemAction::Decrement => {
                        return outcome(display::cycle_monitor_resolution(mon, -1));
                    }
                    _ => return ModuleOutcome::Stay(None),
                },
                "refresh" => match action {
                    ItemAction::Select => {
                        self.set_view(DisplayView::RefreshPicker(mon_name.clone()));
                        return ModuleOutcome::Refresh(None);
                    }
                    ItemAction::Increment => {
                        return outcome(display::cycle_monitor_refresh_rate(mon, 1));
                    }
                    ItemAction::Decrement => {
                        return outcome(display::cycle_monitor_refresh_rate(mon, -1));
                    }
                    _ => return ModuleOutcome::Stay(None),
                },
                "scale" => match action {
                    ItemAction::Select => {
                        self.set_view(DisplayView::ScalePicker(mon_name.clone()));
                        return ModuleOutcome::Refresh(None);
                    }
                    ItemAction::Increment => return outcome(display::apply_monitor_scale(mon, 1)),
                    ItemAction::Decrement => return outcome(display::apply_monitor_scale(mon, -1)),
                    _ => return ModuleOutcome::Stay(None),
                },
                "transform" => match action {
                    ItemAction::Select => {
                        self.set_view(DisplayView::TransformPicker(mon_name.clone()));
                        return ModuleOutcome::Refresh(None);
                    }
                    ItemAction::Toggle | ItemAction::Increment => {
                        return outcome(display::cycle_monitor_transform(mon, 1));
                    }
                    ItemAction::Decrement => {
                        return outcome(display::cycle_monitor_transform(mon, -1));
                    }
                    _ => return ModuleOutcome::Stay(None),
                },
                "position" => match action {
                    ItemAction::Select => {
                        self.set_view(DisplayView::PositionPicker(mon_name.clone()));
                        return ModuleOutcome::Refresh(None);
                    }
                    ItemAction::Increment => {
                        return outcome(display::cycle_monitor_side(&monitors, mon_name, 1));
                    }
                    ItemAction::Decrement => {
                        return outcome(display::cycle_monitor_side(&monitors, mon_name, -1));
                    }
                    _ => return ModuleOutcome::Stay(None),
                },
                "dpms" => {
                    if matches!(action, ItemAction::Select | ItemAction::Toggle) {
                        if mon.dpms_status {
                            return ModuleOutcome::Confirm {
                                prompt: format!(
                                    "Turn off {} screen? The panel will go blank until woken or turned back on.",
                                    mon.name
                                ),
                                action_id: format!("dpms-off:{}", mon.name),
                            };
                        }
                        return outcome(display::set_dpms_command("on", Some(&mon.name)));
                    }
                    return ModuleOutcome::Stay(None);
                }
                "enable" => {
                    if matches!(action, ItemAction::Select | ItemAction::Toggle) {
                        if !mon.disabled {
                            let enabled_count =
                                monitors.iter().filter(|m| !m.disabled).count();
                            if enabled_count <= 1 {
                                return ModuleOutcome::Error(
                                    "Can't turn off your only active monitor".to_string(),
                                );
                            }
                            return ModuleOutcome::Confirm {
                                prompt: format!(
                                    "Disable {}? Open windows on this monitor will move to your other screens.",
                                    mon.name
                                ),
                                action_id: format!("disable:{}", mon.name),
                            };
                        }
                        return outcome(display::toggle_monitor_enabled(mon));
                    }
                    return ModuleOutcome::Stay(None);
                }
                "reset" => {
                    if action == ItemAction::Select {
                        return outcome(display::reset_monitor_auto(mon));
                    }
                    return ModuleOutcome::Stay(None);
                }
                _ => {}
            }
        }

        // Sub-picker selections: Resolution, Refresh, Scale, Transform, Position/Relative, Mirror
        if let Some(mon_name) = item.meta.get("picker_monitor") {
            if action != ItemAction::Select {
                return ModuleOutcome::Stay(None);
            }
            let monitors = display::list_monitors();
            let Some(mon) = monitors.iter().find(|m| &m.name == mon_name) else {
                self.set_view(DisplayView::Main);
                return ModuleOutcome::Error(format!("Monitor `{mon_name}` no longer connected"));
            };

            if let (Some(w), Some(h)) = (
                item.meta.get("res_w").and_then(|s| s.parse::<u32>().ok()),
                item.meta.get("res_h").and_then(|s| s.parse::<u32>().ok()),
            ) {
                return outcome(display::set_monitor_resolution(mon, w, h));
            }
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
            if let Some(t) = item
                .meta
                .get("transform_value")
                .and_then(|s| s.parse::<u8>().ok())
            {
                return outcome(display::set_monitor_transform(mon, t));
            }
            if let (Some(anchor), Some(side), Some(align)) = (
                item.meta.get("rel_anchor"),
                item.meta.get("rel_side").and_then(|s| Side::from_id(s)),
                item.meta.get("rel_align").and_then(|s| Align::from_id(s)),
            ) {
                return outcome(display::place_monitor_relative(
                    &monitors, mon_name, anchor, side, align,
                ));
            }
            if let Some(pos) = item.meta.get("position_value") {
                return outcome(display::set_monitor_position(mon, pos));
            }
            if let Some(target) = item.meta.get("mirror_target") {
                if mon.mirror_source_name(&monitors).as_deref() == Some(target.as_str()) {
                    return outcome(display::stop_mirroring(mon));
                }
                return outcome(display::mirror_monitor(mon, target));
            }
        }

        ModuleOutcome::Stay(None)
    }

    fn confirm(&self, action_id: &str, _ctx: &mut ModuleContext<'_>) -> ModuleOutcome {
        if let Some(mon_name) = action_id.strip_prefix("disable:") {
            let monitors = display::list_monitors();
            return match monitors.iter().find(|m| m.name == mon_name) {
                Some(mon) if !mon.disabled => outcome(display::toggle_monitor_enabled(mon)),
                Some(_) => ModuleOutcome::Refresh(Some(format!("{mon_name} is already disabled"))),
                None => ModuleOutcome::Error(format!("Monitor `{mon_name}` no longer connected")),
            };
        }
        if let Some(mon_name) = action_id.strip_prefix("dpms-off:") {
            return outcome(display::set_dpms_command("off", Some(mon_name)));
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

fn copy_hyprland_config_outcome() -> ModuleOutcome {
    let monitors = display::list_monitors();
    if monitors.is_empty() {
        return ModuleOutcome::Error("No connected monitors to export".to_string());
    }
    let text = display::export_hyprland_config(&monitors);
    let count = monitors.len();
    ModuleOutcome::CopyToClipboard {
        text,
        message: format!(
            "Copied Hyprland Lua config for {count} display{}",
            if count == 1 { "" } else { "s" }
        ),
    }
}

fn build_main_items() -> Vec<ModuleItem> {
    let monitors = display::list_monitors();
    let brightness = display::get_brightness_pct();
    let vrr = display::get_vrr_mode();

    if monitors.is_empty() {
        let mut items = Vec::new();
        append_screen_controls(&mut items, None, None, brightness, vrr);
        if items.is_empty() {
            items.push(
                ModuleItem::new("__none", "No displays detected")
                    .with_subtitle("Requires Hyprland (hyprctl) or brightnessctl")
                    .with_icon("󰶐"),
            );
        }
        return items;
    }

    let tabbed = monitors.len() >= 2;
    let mut items = Vec::new();
    for mon in &monitors {
        let tab = if tabbed {
            Some(mon.name.as_str())
        } else {
            None
        };
        append_monitor_controls(&mut items, mon, &monitors, tab, brightness, vrr);
    }
    items
}

fn tag_tab(mut item: ModuleItem, tab: Option<&str>) -> ModuleItem {
    if let Some(t) = tab {
        item = item
            .with_meta("tab", t)
            .with_meta("tab_icon", "󰍹")
            .with_meta("stage_monitor", t);
    }
    item
}

fn append_monitor_controls(
    items: &mut Vec<ModuleItem>,
    mon: &HyprMonitor,
    all_monitors: &[HyprMonitor],
    tab: Option<&str>,
    brightness: Option<u32>,
    vrr: u8,
) {
    let id_suffix = &mon.name;

    // 1. Screen & sync section (Brightness + VRR) at the top
    append_screen_controls(items, Some(mon), tab, brightness, vrr);

    if mon.disabled {
        items.push(tag_tab(
            ModuleItem::new(
                format!("enable:{id_suffix}"),
                format!("Turn on {}", mon.name),
            )
            .with_subtitle(format!(
                "{} is currently disabled · Enter to re-enable it",
                mon.friendly_name()
            ))
            .with_icon("󰶐")
            .with_badge("Off", BadgeStyle::Danger)
            .with_section("Status")
            .with_search(format!("enable turn on {} {}", mon.name, mon.description))
            .with_meta("mon_target", mon.name.clone())
            .with_meta("mon_setting", "enable"),
            tab,
        ));

        items.push(tag_tab(
            ModuleItem::new(format!("reset:{id_suffix}"), "Reset to defaults")
                .with_subtitle("Re-enable with preferred resolution, automatic position and scale")
                .with_icon("󰜉")
                .with_badge("Reset", BadgeStyle::Warning)
                .with_section("Status")
                .with_search("reset default auto enable")
                .with_meta("mon_target", mon.name.clone())
                .with_meta("mon_setting", "reset"),
            tab,
        ));
        return;
    }

    // 2. Picture section: Resolution, Refresh Rate, Scale, Orientation
    let unique_res = display::unique_resolutions(mon);
    let native = display::native_resolution(mon);
    let is_native = native == Some((mon.width, mon.height));
    let aspect = display::aspect_ratio_label(mon.width, mon.height);
    let mut res_parts = Vec::new();
    if !aspect.is_empty() {
        res_parts.push(aspect);
    }
    if is_native {
        res_parts.push("Native".to_string());
    }
    if unique_res.len() > 1 {
        res_parts.push(format!("{} sizes · h/l to step", unique_res.len()));
    }
    items.push(tag_tab(
        ModuleItem::new(format!("res:{id_suffix}"), "Resolution")
            .with_subtitle(res_parts.join(" · "))
            .with_icon("󰹑")
            .with_badge(
                format!("{} × {} ›", mon.width, mon.height),
                BadgeStyle::Normal,
            )
            .with_section("Picture")
            .with_search("resolution size pixels mode width height")
            .with_meta("mon_target", mon.name.clone())
            .with_meta("mon_setting", "resolution"),
        tab,
    ));

    let rates = display::refresh_rates_for(mon, mon.width, mon.height);
    let hz_subtitle = if rates.len() > 1 {
        let list: Vec<String> = rates
            .iter()
            .take(4)
            .map(|r| format!("{:.0} Hz", r.refresh_hz))
            .collect();
        format!("{} · h/l to step", list.join(", "))
    } else {
        format!("Only {:.0} Hz reported at this resolution", mon.refresh_rate)
    };
    let hz_style = if mon.refresh_rate >= 100.0 {
        BadgeStyle::Accent
    } else {
        BadgeStyle::Normal
    };
    items.push(tag_tab(
        ModuleItem::new(format!("hz:{id_suffix}"), "Refresh rate")
            .with_subtitle(hz_subtitle)
            .with_icon("󰓅")
            .with_badge(format!("{:.0} Hz ›", mon.refresh_rate), hz_style)
            .with_section("Picture")
            .with_search("refresh rate hz fps hertz smooth")
            .with_meta("mon_target", mon.name.clone())
            .with_meta("mon_setting", "refresh"),
        tab,
    ));

    let (lw, lh) = mon.logical_size();
    let scale_norm = ((mon.scale - 1.0) / 1.5).clamp(0.0, 1.0);
    items.push(tag_tab(
        ModuleItem::new(format!("scale:{id_suffix}"), "Scale")
            .with_subtitle(format!(
                "Workspace {} × {} · h/l to step",
                lw.round() as u32,
                lh.round() as u32
            ))
            .with_icon("󰍉")
            .with_progress(scale_norm)
            .with_badge(
                format!("{}× ›", display::format_scale_label(mon.scale)),
                BadgeStyle::Normal,
            )
            .with_section("Picture")
            .with_search("scale dpi hidpi zoom size text")
            .with_meta("mon_target", mon.name.clone())
            .with_meta("mon_setting", "scale"),
        tab,
    ));

    items.push(tag_tab(
        ModuleItem::new(format!("rot:{id_suffix}"), "Orientation")
            .with_subtitle(format!(
                "{} · h/l to rotate 90° · Enter for all orientations",
                display::transform_name(mon.transform)
            ))
            .with_icon("󰑵")
            .with_badge(
                format!("{} ›", display::transform_label(mon.transform)),
                if mon.transform != 0 {
                    BadgeStyle::Active
                } else {
                    BadgeStyle::Normal
                },
            )
            .with_section("Picture")
            .with_search("rotation orientation transform portrait landscape flip")
            .with_meta("mon_target", mon.name.clone())
            .with_meta("mon_setting", "transform"),
        tab,
    ));

    // 2. Arrangement section (when 2+ monitors are connected)
    if all_monitors.len() >= 2 {
        let pos_desc = display::describe_position(mon, all_monitors);
        let pos_badge = display::short_position_badge(mon, all_monitors);
        let is_mirroring = mon.is_mirror();
        items.push(tag_tab(
            ModuleItem::new(format!("pos:{id_suffix}"), "Position & mirroring")
                .with_subtitle(format!(
                    "{pos_desc} · drag above, h/l to move side, Enter for alignment & mirror"
                ))
                .with_icon("󰆾")
                .with_badge(
                    format!("{pos_badge} ›"),
                    if is_mirroring {
                        BadgeStyle::Active
                    } else {
                        BadgeStyle::Normal
                    },
                )
                .with_section("Arrangement")
                .with_search("position layout mirror arrange offset side left right above below")
                .with_meta("mon_target", mon.name.clone())
                .with_meta("mon_setting", "position"),
            tab,
        ));

        let mirroring: Vec<String> = all_monitors
            .iter()
            .filter_map(|m| {
                m.mirror_source_name(all_monitors)
                    .map(|src| format!("{} → {src}", m.name))
            })
            .collect();
        if !mirroring.is_empty() {
            items.push(tag_tab(
                ModuleItem::new(format!("unmirror:{id_suffix}"), "Stop mirroring")
                    .with_subtitle(format!(
                        "Give {} its own desktop again, placed to the right",
                        mirroring.join(", ")
                    ))
                    .with_icon("󰍹")
                    .with_badge("Mirroring", BadgeStyle::Active)
                    .with_section("Arrangement")
                    .with_search("stop mirroring unmirror extend separate")
                    .with_meta("stop_mirror", "*"),
                tab,
            ));
        }

        items.push(tag_tab(
            ModuleItem::new(format!("layouts:{id_suffix}"), "Multi-monitor presets")
                .with_subtitle("Extend right / left, Mirror, Primary only, External only")
                .with_icon("󰍺")
                .with_badge("Presets ›", BadgeStyle::Normal)
                .with_section("Arrangement")
                .with_search("layout preset extend mirror primary external only multi")
                .with_meta("open_layouts", "1"),
            tab,
        ));

        items.push(tag_tab(
            ModuleItem::new(format!("identify:{id_suffix}"), "Identify screens")
                .with_subtitle("Flash display numbers and connector names on every screen")
                .with_icon("󰋼")
                .with_badge("Flash", BadgeStyle::Accent)
                .with_section("Arrangement")
                .with_search("identify flash number overlay which monitor")
                .with_meta("identify_displays", "1"),
            tab,
        ));
    }

    // 4. Power & actions section
    if all_monitors.len() >= 2 {
        items.push(tag_tab(
            ModuleItem::new(format!("enable:{id_suffix}"), "Use this monitor")
                .with_subtitle("Turning it off moves open windows to your other screens")
                .with_icon("󰍹")
                .with_badge("On", BadgeStyle::Active)
                .with_section("Power & actions")
                .with_search("enable disable output monitor power toggle off")
                .with_meta("mon_target", mon.name.clone())
                .with_meta("mon_setting", "enable"),
            tab,
        ));
    }

    items.push(tag_tab(
        ModuleItem::new(format!("dpms:{id_suffix}"), "Screen power (DPMS)")
            .with_subtitle("Blank the panel without disconnecting the output")
            .with_icon("󰐥")
            .with_badge(
                if mon.dpms_status { "On" } else { "Off" },
                if mon.dpms_status {
                    BadgeStyle::Active
                } else {
                    BadgeStyle::Warning
                },
            )
            .with_section("Power & actions")
            .with_search("dpms power sleep blank screen off on")
            .with_meta("mon_target", mon.name.clone())
            .with_meta("mon_setting", "dpms"),
        tab,
    ));

    items.push(tag_tab(
        ModuleItem::new(format!("copycfg:{id_suffix}"), "Copy Hyprland monitor config")
            .with_subtitle("Copy hl.monitor({ ... }) Lua rules for your current setup (shortcut: y)")
            .with_icon("󰆏")
            .with_badge("Copy", BadgeStyle::Normal)
            .with_section("Power & actions")
            .with_search("copy export config lua hyprland monitor rules clipboard")
            .with_meta("copy_config", "1"),
        tab,
    ));

    items.push(tag_tab(
        ModuleItem::new(format!("reset:{id_suffix}"), "Reset to defaults")
            .with_subtitle("Preferred resolution, automatic position and scale")
            .with_icon("󰜉")
            .with_badge("Reset", BadgeStyle::Warning)
            .with_section("Power & actions")
            .with_search("reset default auto preferred restore")
            .with_meta("mon_target", mon.name.clone())
            .with_meta("mon_setting", "reset"),
        tab,
    ));
}

fn append_screen_controls(
    items: &mut Vec<ModuleItem>,
    mon: Option<&HyprMonitor>,
    tab: Option<&str>,
    brightness: Option<u32>,
    vrr: u8,
) {
    let suffix = tab.unwrap_or("__global");
    if let Some(pct) = brightness {
        items.push(tag_tab(
            ModuleItem::new(format!("bright:{suffix}"), "Brightness")
                .with_subtitle("h/l ±5% · Space dim/full · Enter for presets")
                .with_icon("󰃠")
                .with_badge(format!("{pct}% ›"), BadgeStyle::Normal)
                .with_progress(pct as f64 / 100.0)
                .with_section("Screen & sync")
                .with_search("brightness backlight dim screen light")
                .with_meta("brightness_row", "1"),
            tab,
        ));
    }

    let vrr_sub = if mon.is_some_and(HyprMonitor::is_vrr_capable) {
        "Panel supports VRR · h/l or Enter to cycle Off / Always On / Fullscreen"
    } else {
        "Variable refresh rate · h/l or Enter to cycle Off / Always On / Fullscreen"
    };
    items.push(tag_tab(
        ModuleItem::new(format!("vrr:{suffix}"), "Adaptive sync (VRR)")
            .with_subtitle(vrr_sub)
            .with_icon("󰿪")
            .with_badge(
                display::vrr_label(vrr),
                if vrr > 0 {
                    BadgeStyle::Active
                } else {
                    BadgeStyle::Normal
                },
            )
            .with_section("Screen & sync")
            .with_search("vrr adaptive sync freesync gsync variable refresh")
            .with_meta("vrr_row", "1"),
        tab,
    ));
}

fn build_brightness_picker_items() -> Vec<ModuleItem> {
    let mut items = vec![ModuleItem::new("__back", "← Back to Display Settings")
        .with_subtitle("Return to display settings (Esc)")
        .with_icon("󰁍")];

    let current = display::get_brightness_pct().unwrap_or(0);
    for &pct in BRIGHTNESS_PRESETS {
        let is_close = (current as i32 - pct as i32).abs() <= 3;
        items.push(
            ModuleItem::new(format!("bright-preset:{pct}"), format!("{pct}%"))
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
                .with_section("Backlight presets")
                .with_search(format!("brightness {pct}%"))
                .with_meta("brightness_pct", pct.to_string()),
        );
    }
    items
}

fn build_resolution_picker_items(mon_name: &str) -> Vec<ModuleItem> {
    let mut items = vec![ModuleItem::new("__back", format!("← Back to {mon_name}"))
        .with_subtitle("Return to monitor settings (Esc)")
        .with_icon("󰁍")
        .with_meta("stage_monitor", mon_name.to_string())];

    let monitors = display::list_monitors();
    let Some(mon) = monitors.iter().find(|m| m.name == mon_name) else {
        return items;
    };

    let native = display::native_resolution(mon);
    for (w, h) in display::unique_resolutions(mon) {
        let active = mon.width == w && mon.height == h;
        let is_native = native == Some((w, h));
        let aspect = display::aspect_ratio_label(w, h);
        let rates = display::refresh_rates_for(mon, w, h);
        let max_hz = rates.first().map(|r| r.refresh_hz).unwrap_or(60.0);

        let mut parts = Vec::new();
        if !aspect.is_empty() {
            parts.push(aspect.clone());
        }
        if is_native {
            parts.push("Native".to_string());
        }
        parts.push(if rates.len() > 1 {
            format!("up to {max_hz:.0} Hz ({} rates)", rates.len())
        } else {
            format!("{max_hz:.0} Hz")
        });

        let (badge, style) = if active {
            ("Current", BadgeStyle::Active)
        } else if is_native {
            ("Native", BadgeStyle::Accent)
        } else {
            ("Apply", BadgeStyle::Normal)
        };

        items.push(
            ModuleItem::new(format!("res:{w}x{h}"), format!("{w} × {h}"))
                .with_subtitle(parts.join(" · "))
                .with_icon("󰹑")
                .with_badge(badge, style)
                .with_section("Resolutions")
                .with_search(format!("{w}x{h} {w} {h} {aspect} resolution"))
                .with_meta("stage_monitor", mon.name.clone())
                .with_meta("picker_monitor", mon.name.clone())
                .with_meta("res_w", w.to_string())
                .with_meta("res_h", h.to_string()),
        );
    }
    items
}

fn build_refresh_picker_items(mon_name: &str) -> Vec<ModuleItem> {
    let mut items = vec![ModuleItem::new("__back", format!("← Back to {mon_name}"))
        .with_subtitle("Return to monitor settings (Esc)")
        .with_icon("󰁍")
        .with_meta("stage_monitor", mon_name.to_string())];

    let monitors = display::list_monitors();
    let Some(mon) = monitors.iter().find(|m| m.name == mon_name) else {
        return items;
    };

    let rates = display::refresh_rates_for(mon, mon.width, mon.height);
    for m in rates {
        let active = (m.refresh_hz - mon.refresh_rate).abs() < 1.0;
        let is_high = m.refresh_hz >= 100.0;
        let sub = format!("{} × {} · {:.2} Hz", m.width, m.height, m.refresh_hz);
        let (badge, style) = if active {
            ("Current", BadgeStyle::Active)
        } else if is_high {
            ("Smooth", BadgeStyle::Accent)
        } else {
            ("Apply", BadgeStyle::Normal)
        };
        items.push(
            ModuleItem::new(
                format!("hz:{}", m.raw),
                format!("{:.0} Hz", m.refresh_hz),
            )
            .with_subtitle(sub)
            .with_icon("󰓅")
            .with_badge(badge, style)
            .with_section(format!("Refresh rates for {} × {}", mon.width, mon.height))
            .with_search(format!("{:.0} hz refresh rate {}", m.refresh_hz, m.raw))
            .with_meta("stage_monitor", mon.name.clone())
            .with_meta("picker_monitor", mon.name.clone())
            .with_meta("mode_value", m.raw),
        );
    }
    items
}

fn build_scale_picker_items(mon_name: &str) -> Vec<ModuleItem> {
    let mut items = vec![ModuleItem::new("__back", format!("← Back to {mon_name}"))
        .with_subtitle("Return to monitor settings (Esc)")
        .with_icon("󰁍")
        .with_meta("stage_monitor", mon_name.to_string())];

    let monitors = display::list_monitors();
    let Some(mon) = monitors.iter().find(|m| m.name == mon_name) else {
        return items;
    };

    items.push(
        ModuleItem::new("scale:auto", "Automatic")
            .with_subtitle("Let Hyprland pick a crisp scale for this panel")
            .with_icon("󰍉")
            .with_badge("Auto", BadgeStyle::Accent)
            .with_section("Scale")
            .with_search("auto automatic scale default")
            .with_meta("stage_monitor", mon.name.clone())
            .with_meta("picker_monitor", mon.name.clone())
            .with_meta("scale_value", "auto"),
    );

    for &preset in SCALE_PRESETS {
        let active = (mon.scale - preset).abs() < 0.03;
        let pct = (preset * 100.0).round() as u32;
        items.push(
            ModuleItem::new(
                format!("scale:{preset:.2}"),
                format!("{}×  ({pct}%)", display::format_scale_label(preset)),
            )
            .with_subtitle(format!(
                "Workspace {} × {}",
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
            .with_progress(((preset - 1.0) / 1.5).clamp(0.0, 1.0))
            .with_section("Scale")
            .with_search(format!("{preset:.2}x {pct}% scale dpi"))
            .with_meta("stage_monitor", mon.name.clone())
            .with_meta("picker_monitor", mon.name.clone())
            .with_meta("scale_value", format!("{preset:.2}")),
        );
    }

    items
}

fn build_transform_picker_items(mon_name: &str) -> Vec<ModuleItem> {
    let mut items = vec![ModuleItem::new("__back", format!("← Back to {mon_name}"))
        .with_subtitle("Return to monitor settings (Esc)")
        .with_icon("󰁍")
        .with_meta("stage_monitor", mon_name.to_string())];

    let monitors = display::list_monitors();
    let Some(mon) = monitors.iter().find(|m| m.name == mon_name) else {
        return items;
    };

    let options: &[(u8, &str, &str)] = &[
        (0, "Landscape (0°)", "Standard upright orientation"),
        (1, "Portrait (90°)", "Rotated 90° counter-clockwise"),
        (2, "Landscape flipped (180°)", "Upside down"),
        (3, "Portrait flipped (270°)", "Rotated 90° clockwise"),
        (4, "Mirrored landscape (0°)", "Horizontally flipped"),
        (5, "Mirrored portrait (90°)", "Flipped and rotated 90°"),
        (6, "Mirrored landscape (180°)", "Flipped and rotated 180°"),
        (7, "Mirrored portrait (270°)", "Flipped and rotated 270°"),
    ];

    for &(t, title, desc) in options {
        let active = mon.transform == t;
        let section = if t < 4 { "Rotation" } else { "Mirrored / flipped" };
        items.push(
            ModuleItem::new(format!("transform:{t}"), title)
                .with_subtitle(desc)
                .with_icon("󰑵")
                .with_badge(
                    if active { "Current" } else { "Apply" },
                    if active {
                        BadgeStyle::Active
                    } else {
                        BadgeStyle::Normal
                    },
                )
                .with_section(section)
                .with_search(format!("{title} {desc} transform {t}"))
                .with_meta("stage_monitor", mon.name.clone())
                .with_meta("picker_monitor", mon.name.clone())
                .with_meta("transform_value", t.to_string()),
        );
    }
    items
}

fn build_position_picker_items(mon_name: &str) -> Vec<ModuleItem> {
    let mut items = vec![ModuleItem::new("__back", format!("← Back to {mon_name}"))
        .with_subtitle("Return to monitor settings (Esc)")
        .with_icon("󰁍")
        .with_meta("stage_monitor", mon_name.to_string())];

    let monitors = display::list_monitors();
    let Some(mon) = monitors.iter().find(|m| m.name == mon_name) else {
        return items;
    };

    // Snapped relative placements against each other active monitor
    let others: Vec<&HyprMonitor> = monitors
        .iter()
        .filter(|m| m.name != mon.name && !m.disabled && !m.is_mirror())
        .collect();

    for anchor in &others {
        let sec = format!("Place relative to {}", anchor.name);
        let placements = [
            (
                Side::Right,
                Align::Start,
                format!("Right of {} (top aligned)", anchor.name),
                "󰁔",
            ),
            (
                Side::Right,
                Align::Center,
                format!("Right of {} (centered)", anchor.name),
                "󰁔",
            ),
            (
                Side::Left,
                Align::Start,
                format!("Left of {} (top aligned)", anchor.name),
                "󰁍",
            ),
            (
                Side::Left,
                Align::Center,
                format!("Left of {} (centered)", anchor.name),
                "󰁍",
            ),
            (
                Side::Above,
                Align::Center,
                format!("Above {} (centered)", anchor.name),
                "󰁝",
            ),
            (
                Side::Below,
                Align::Center,
                format!("Below {} (centered)", anchor.name),
                "󰁅",
            ),
        ];

        for (side, align, title, icon) in placements {
            items.push(
                ModuleItem::new(
                    format!("rel:{}:{}:{}", anchor.name, side.id(), align.id()),
                    title.clone(),
                )
                .with_subtitle(format!(
                    "Snaps {} cleanly beside {} and normalizes coordinates",
                    mon.name, anchor.name
                ))
                .with_icon(icon)
                .with_badge("Snap", BadgeStyle::Normal)
                .with_section(sec.clone())
                .with_search(format!("position {title} {} {}", side.label(), anchor.name))
                .with_meta("stage_monitor", mon.name.clone())
                .with_meta("picker_monitor", mon.name.clone())
                .with_meta("rel_anchor", anchor.name.clone())
                .with_meta("rel_side", side.id())
                .with_meta("rel_align", align.id()),
            );
        }
    }

    // Mirroring controls
    let mirror_source = mon.mirror_source_name(&monitors);
    if let Some(source) = &mirror_source {
        items.push(
            ModuleItem::new("stop-mirror", "Stop mirroring")
                .with_subtitle(format!(
                    "Stop copying {source}: {} gets its own desktop, placed to the right",
                    mon.name
                ))
                .with_section("Mirror another screen")
                .with_icon("󰍹")
                .with_badge("Turn off", BadgeStyle::Active)
                .with_search("stop mirroring unmirror mirror off disable")
                .with_meta("stage_monitor", mon.name.clone())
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
            .with_subtitle(format!(
                "Show the same picture as {} ({})",
                other.name,
                other.friendly_name()
            ))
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
            .with_search(format!("mirror clone duplicate {}", other.name))
            .with_meta("stage_monitor", mon.name.clone())
            .with_meta("picker_monitor", mon.name.clone())
            .with_meta("mirror_target", other.name.clone()),
        );
    }

    // Hyprland automatic / explicit coordinate helpers
    let raw_positions = [
        ("auto", "Automatic", "Let Hyprland decide position", "󰆾"),
        ("0x0", "Pin to origin (0, 0)", "Top-left corner of virtual desktop", "󰆾"),
    ];
    for (val, label, desc, icon) in raw_positions {
        items.push(
            ModuleItem::new(format!("pos:{val}"), label)
                .with_subtitle(desc)
                .with_icon(icon)
                .with_badge("Apply", BadgeStyle::Normal)
                .with_section("Other")
                .with_search(format!("position {val} {label} {desc}"))
                .with_meta("stage_monitor", mon.name.clone())
                .with_meta("picker_monitor", mon.name.clone())
                .with_meta("position_value", val),
        );
    }

    items
}

fn build_layout_picker_items() -> Vec<ModuleItem> {
    let mut items = vec![ModuleItem::new("__back", "← Back to Display Settings")
        .with_subtitle("Return to display settings (Esc)")
        .with_icon("󰁍")];

    let monitors = display::list_monitors();
    if monitors.len() < 2 {
        return items;
    }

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
                    "Give {} its own desktop again, placed to the right",
                    mirroring.join(", ")
                ))
                .with_icon("󰍹")
                .with_badge("Mirroring", BadgeStyle::Active)
                .with_section("Multi-monitor presets")
                .with_search("stop mirroring unmirror extend")
                .with_meta("stop_mirror", "*"),
        );
    }

    let layouts = [
        (
            "extend-right",
            "Extend to the right",
            format!("{} sits to the right of {}", monitors[1].name, monitors[0].name),
        ),
        (
            "extend-left",
            "Extend to the left",
            format!("{} sits to the left of {}", monitors[1].name, monitors[0].name),
        ),
        (
            "mirror",
            "Mirror displays",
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
                .with_section("Multi-monitor presets")
                .with_search(format!("layout multi monitor {title}"))
                .with_meta("layout", id),
        );
    }

    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigation_returns_to_main_from_every_picker() {
        let module = DisplayModule::new();
        assert!(!module.go_back());

        for view in [
            DisplayView::BrightnessPicker,
            DisplayView::ResolutionPicker("eDP-1".into()),
            DisplayView::RefreshPicker("eDP-1".into()),
            DisplayView::ScalePicker("eDP-1".into()),
            DisplayView::TransformPicker("eDP-1".into()),
            DisplayView::PositionPicker("eDP-1".into()),
            DisplayView::LayoutPicker,
        ] {
            module.set_view(view);
            assert!(module.breadcrumb_suffix().is_some());
            assert!(module.go_back());
            assert_eq!(module.current_view(), DisplayView::Main);
            assert!(module.breadcrumb_suffix().is_none());
        }
    }

    #[test]
    fn screen_and_sync_section_appears_first() {
        let mon: HyprMonitor = serde_json::from_value(serde_json::json!({
            "id": 0, "name": "eDP-1", "width": 2880, "height": 1920,
            "refreshRate": 120.0, "x": 0, "y": 0, "scale": 1.5,
            "transform": 0, "focused": true, "dpmsStatus": true, "disabled": false
        }))
        .unwrap();
        let mut items = Vec::new();
        append_monitor_controls(&mut items, &mon, &[mon.clone()], None, Some(70), 1);
        assert_eq!(
            items.first().and_then(|it| it.meta.get("section")).map(String::as_str),
            Some("Screen & sync")
        );
    }
}
