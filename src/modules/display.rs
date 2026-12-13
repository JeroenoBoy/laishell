use crate::modules::{
    BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome,
};
use crate::system::display::{self, Align, Side, BRIGHTNESS_PRESETS, SCALE_PRESETS};
use crate::system::hyprland::HyprMonitor;
use crate::ui::components::{
    back_item, bit, chip_item, detail_item, format_keys, switch_item, value_item,
};
use std::sync::Mutex;

const PARENT: &str = "Display";
/// Ids of the quick-action chips (answered through `activate`, like a click on them).
const CHIP_IDENTIFY: &str = "__identify";
const CHIP_PRESETS: &str = "__presets";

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
    /// Back pill (sub-pages) or quick-action chips (main page) of the last built page.
    header: Mutex<Vec<ModuleItem>>,
}

impl DisplayModule {
    pub fn new() -> Self {
        Self {
            view: Mutex::new(DisplayView::Main),
            focus_brightness: Mutex::new(false),
            header: Mutex::new(Vec::new()),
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
                    h.push(("i", "identify"));
                    h.push(("p", "presets"));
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
        let (header, items) = match self.current_view() {
            DisplayView::Main => build_main_page(),
            sub => {
                let items = match sub {
                    DisplayView::BrightnessPicker => build_brightness_picker_items(),
                    DisplayView::ResolutionPicker(m) => build_resolution_picker_items(&m),
                    DisplayView::RefreshPicker(m) => build_refresh_picker_items(&m),
                    DisplayView::ScalePicker(m) => build_scale_picker_items(&m),
                    DisplayView::TransformPicker(m) => build_transform_picker_items(&m),
                    DisplayView::PositionPicker(m) => build_position_picker_items(&m),
                    DisplayView::LayoutPicker => build_layout_picker_items(),
                    DisplayView::Main => Vec::new(),
                };
                (vec![back_item(PARENT)], decorate_picker_items(items))
            }
        };
        if let Ok(mut h) = self.header.lock() {
            *h = header;
        }
        items
    }

    fn header_items(&self) -> Vec<ModuleItem> {
        self.header.lock().map(|h| h.clone()).unwrap_or_default()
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

        // Quick-action chips (`i` identify, `p` presets)
        match item.id.as_str() {
            CHIP_IDENTIFY => return ModuleOutcome::IdentifyDisplays,
            CHIP_PRESETS => {
                self.set_view(DisplayView::LayoutPicker);
                return ModuleOutcome::Refresh(None);
            }
            _ => {}
        }

        // Read-only detail rows copy their value
        if let Some(value) = item.meta.get("copy") {
            return match action {
                ItemAction::Select => ModuleOutcome::CopyToClipboard {
                    text: value.clone(),
                    message: format!("Copied {value}"),
                },
                _ => ModuleOutcome::Stay(None),
            };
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
        if let (Some(mon_name), Some(kind)) =
            (item.meta.get("mon_target"), item.meta.get("mon_setting"))
        {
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
                            let enabled_count = monitors.iter().filter(|m| !m.disabled).count();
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

type Page = (Vec<ModuleItem>, Vec<ModuleItem>);

/// Quick-action chips of the main page: only useful with two or more screens.
fn main_chips(monitor_count: usize) -> Vec<ModuleItem> {
    if monitor_count < 2 {
        return Vec::new();
    }
    vec![
        chip_item(
            CHIP_IDENTIFY,
            'i',
            "Identify",
            "Flash screen numbers",
            "󰋼",
            false,
        ),
        chip_item(
            CHIP_PRESETS,
            'p',
            "Presets",
            "Extend, mirror, one screen",
            "󰍺",
            false,
        ),
    ]
}

fn build_main_page() -> Page {
    let monitors = display::list_monitors();
    let brightness = display::get_brightness_pct();
    let vrr = display::get_vrr_mode();
    let header = main_chips(monitors.len());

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
        return (header, items);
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
    (header, items)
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

/// A picker-opening setting of one monitor (`↵` choose, `h/l` step through the values).
fn setting_row(
    mon: &HyprMonitor,
    setting: &str,
    title: &str,
    subtitle: String,
    icon: &str,
    value: String,
    section: &str,
) -> ModuleItem {
    value_item(
        format!("{}:{}", setting_id(setting), mon.name),
        title,
        subtitle,
        icon,
        format!("{value} ›"),
        section,
    )
    .with_meta("keys", format_keys(&[("h/l", "step"), ("↵", "choose")]))
    .with_meta("mon_target", mon.name.clone())
    .with_meta("mon_setting", setting)
}

/// Row id prefix of a per-monitor setting.
fn setting_id(setting: &str) -> &str {
    match setting {
        "resolution" => "res",
        "refresh" => "hz",
        "transform" => "rot",
        "position" => "pos",
        other => other,
    }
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
            switch_item(
                format!("enable:{id_suffix}"),
                format!("Turn on {}", mon.name),
                format!("{} is currently disabled", mon.friendly_name()),
                "󰶐",
                false,
                "Status",
            )
            .with_search(format!("enable turn on {} {}", mon.name, mon.description))
            .with_meta("keys", format_keys(&[("↵", "turn on")]))
            .with_meta("mon_target", mon.name.clone())
            .with_meta("mon_setting", "enable"),
            tab,
        ));

        items.push(tag_tab(
            reset_row(
                mon,
                "Status",
                "Re-enable with preferred resolution, automatic position and scale",
            ),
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
        res_parts.push(format!("{} sizes available", unique_res.len()));
    }
    items.push(tag_tab(
        setting_row(
            mon,
            "resolution",
            "Resolution",
            res_parts.join(" · "),
            "󰹑",
            format!("{} × {}", mon.width, mon.height),
            "Picture",
        )
        .with_search("resolution size pixels mode width height"),
        tab,
    ));

    let rates = display::refresh_rates_for(mon, mon.width, mon.height);
    let hz_subtitle = if rates.len() > 1 {
        let list: Vec<String> = rates
            .iter()
            .take(4)
            .map(|r| format!("{:.0} Hz", r.refresh_hz))
            .collect();
        format!("Also {}", list.join(", "))
    } else {
        format!(
            "Only {:.0} Hz reported at this resolution",
            mon.refresh_rate
        )
    };
    items.push(tag_tab(
        setting_row(
            mon,
            "refresh",
            "Refresh rate",
            hz_subtitle,
            "󰓅",
            format!("{:.0} Hz", mon.refresh_rate),
            "Picture",
        )
        .with_search("refresh rate hz fps hertz smooth"),
        tab,
    ));

    let (lw, lh) = mon.logical_size();
    let scale_norm = ((mon.scale - 1.0) / 1.5).clamp(0.0, 1.0);
    items.push(tag_tab(
        setting_row(
            mon,
            "scale",
            "Scale",
            format!("Workspace {} × {}", lw.round() as u32, lh.round() as u32),
            "󰍉",
            format!("{}×", display::format_scale_label(mon.scale)),
            "Picture",
        )
        .with_search("scale dpi hidpi zoom size text")
        .with_progress(scale_norm),
        tab,
    ));

    items.push(tag_tab(
        setting_row(
            mon,
            "transform",
            "Orientation",
            display::transform_name(mon.transform).to_string(),
            "󰑵",
            display::transform_label(mon.transform).to_string(),
            "Picture",
        )
        .with_search("rotation orientation transform portrait landscape flip")
        .with_meta("keys", format_keys(&[("h/l", "rotate 90°"), ("↵", "all")]))
        .with_meta("on", bit(mon.transform != 0)),
        tab,
    ));

    // 2. Arrangement section (when 2+ monitors are connected)
    if all_monitors.len() >= 2 {
        let pos_desc = display::describe_position(mon, all_monitors);
        let pos_badge = display::short_position_badge(mon, all_monitors);
        items.push(tag_tab(
            setting_row(
                mon,
                "position",
                "Position & mirroring",
                format!("{pos_desc} · drag above to arrange"),
                "󰆾",
                pos_badge,
                "Arrangement",
            )
            .with_search("position layout mirror arrange offset side left right above below")
            .with_meta(
                "keys",
                format_keys(&[("h/l", "move side"), ("↵", "align & mirror")]),
            )
            .with_meta("on", bit(mon.is_mirror())),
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
                    .with_meta("on", "1")
                    .with_meta("keys", format_keys(&[("↵", "stop")]))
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
                .with_meta("keys", format_keys(&[("↵", "open"), ("p", "presets")]))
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
                .with_meta("keys", format_keys(&[("↵", "flash"), ("i", "identify")]))
                .with_meta("identify_displays", "1"),
            tab,
        ));
    }

    // 4. Power & actions section
    if all_monitors.len() >= 2 {
        items.push(tag_tab(
            switch_item(
                format!("enable:{id_suffix}"),
                "Use this monitor",
                "Turning it off moves open windows to your other screens",
                "󰍹",
                true,
                "Power & actions",
            )
            .with_search("enable disable output monitor power toggle off")
            .with_meta("mon_target", mon.name.clone())
            .with_meta("mon_setting", "enable"),
            tab,
        ));
    }

    items.push(tag_tab(
        switch_item(
            format!("dpms:{id_suffix}"),
            "Screen power (DPMS)",
            "Blank the panel without disconnecting the output",
            "󰐥",
            mon.dpms_status,
            "Power & actions",
        )
        .with_search("dpms power sleep blank screen off on")
        .with_meta("mon_target", mon.name.clone())
        .with_meta("mon_setting", "dpms"),
        tab,
    ));

    items.push(tag_tab(
        ModuleItem::new(
            format!("copycfg:{id_suffix}"),
            "Copy Hyprland monitor config",
        )
        .with_subtitle("Copy hl.monitor({ ... }) Lua rules for your current setup")
        .with_icon("󰆏")
        .with_badge("Copy", BadgeStyle::Normal)
        .with_section("Power & actions")
        .with_search("copy export config lua hyprland monitor rules clipboard")
        .with_meta("keys", format_keys(&[("↵", "copy"), ("y", "copy")]))
        .with_meta("copy_config", "1"),
        tab,
    ));

    items.push(tag_tab(
        reset_row(
            mon,
            "Power & actions",
            "Preferred resolution, automatic position and scale",
        ),
        tab,
    ));

    // 5. Read-only facts, copied with Enter
    for (key, label, value, icon) in monitor_facts(mon) {
        items.push(tag_tab(
            detail_item(
                format!("detail:{key}:{id_suffix}"),
                label,
                value.clone(),
                icon,
                "Details",
            )
            .with_search(format!("{label} {value} details info"))
            .with_meta("copy", value),
            tab,
        ));
    }
}

/// Connector, model, active mode and position of a monitor, for the Details section.
fn monitor_facts(mon: &HyprMonitor) -> Vec<(&'static str, &'static str, String, &'static str)> {
    vec![
        ("name", "Connector", mon.name.clone(), "󰟀"),
        ("model", "Model", mon.friendly_name(), "󰍹"),
        (
            "mode",
            "Mode",
            format!(
                "{} × {} @ {:.0} Hz",
                mon.width, mon.height, mon.refresh_rate
            ),
            "󰹑",
        ),
        ("pos", "Position", format!("{}, {}", mon.x, mon.y), "󰆾"),
    ]
}

fn reset_row(mon: &HyprMonitor, section: &str, subtitle: &str) -> ModuleItem {
    ModuleItem::new(format!("reset:{}", mon.name), "Reset to defaults")
        .with_subtitle(subtitle)
        .with_icon("󰜉")
        .with_badge("Reset", BadgeStyle::Warning)
        .with_section(section)
        .with_search("reset default auto preferred restore")
        .with_meta("tone", "warning")
        .with_meta("keys", format_keys(&[("↵", "reset")]))
        .with_meta("mon_target", mon.name.clone())
        .with_meta("mon_setting", "reset")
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
            value_item(
                format!("bright:{suffix}"),
                "Brightness",
                "Backlight of the built-in panel",
                "󰃠",
                format!("{pct}% ›"),
                "Screen & sync",
            )
            .with_progress(pct as f64 / 100.0)
            .with_search("brightness backlight dim screen light")
            .with_meta(
                "keys",
                format_keys(&[("h/l", "±5%"), ("␣", "dim / full"), ("↵", "presets")]),
            )
            .with_meta("brightness_row", "1"),
            tab,
        ));
    }

    let vrr_sub = if mon.is_some_and(HyprMonitor::is_vrr_capable) {
        "Panel supports VRR · Off, Always on or Fullscreen only"
    } else {
        "Variable refresh rate · Off, Always on or Fullscreen only"
    };
    items.push(tag_tab(
        value_item(
            format!("vrr:{suffix}"),
            "Adaptive sync (VRR)",
            vrr_sub,
            "󰿪",
            display::vrr_label(vrr),
            "Screen & sync",
        )
        .with_search("vrr adaptive sync freesync gsync variable refresh")
        .with_meta("keys", format_keys(&[("h/l", "cycle"), ("↵", "next")]))
        .with_meta("on", bit(vrr > 0))
        .with_meta("vrr_row", "1"),
        tab,
    ));
}

/// Picker rows share one gesture: Enter applies. The one in effect is marked `on`.
fn decorate_picker_items(mut items: Vec<ModuleItem>) -> Vec<ModuleItem> {
    for item in &mut items {
        item.meta
            .entry("keys".to_string())
            .or_insert_with(|| format_keys(&[("↵", "apply")]));
        if matches!(item.badge.as_deref(), Some("Current" | "Mirroring")) {
            item.meta.insert("on".to_string(), "1".to_string());
        }
    }
    items
}

fn build_brightness_picker_items() -> Vec<ModuleItem> {
    let mut items = Vec::new();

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
    let mut items = Vec::new();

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
    let mut items = Vec::new();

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
            ModuleItem::new(format!("hz:{}", m.raw), format!("{:.0} Hz", m.refresh_hz))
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
    let mut items = Vec::new();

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
    let mut items = Vec::new();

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
        let section = if t < 4 {
            "Rotation"
        } else {
            "Mirrored / flipped"
        };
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
    let mut items = Vec::new();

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
        (
            "0x0",
            "Pin to origin (0, 0)",
            "Top-left corner of virtual desktop",
            "󰆾",
        ),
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
    let mut items = Vec::new();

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
        append_monitor_controls(
            &mut items,
            &mon,
            std::slice::from_ref(&mon),
            None,
            Some(70),
            1,
        );
        assert_eq!(
            items
                .first()
                .and_then(|it| it.meta.get("section"))
                .map(String::as_str),
            Some("Screen & sync")
        );
    }

    fn monitor(name: &str, x: i32) -> HyprMonitor {
        serde_json::from_value(serde_json::json!({
            "id": 0, "name": name, "width": 1920, "height": 1080,
            "refreshRate": 60.0, "x": x, "y": 0, "scale": 1.0,
            "transform": 0, "focused": true, "dpmsStatus": true, "disabled": false
        }))
        .unwrap()
    }

    #[test]
    fn chips_need_two_screens_and_use_free_keys() {
        assert!(main_chips(1).is_empty());
        let chips = main_chips(2);
        let keys: Vec<&str> = chips.iter().map(|c| c.meta["key"].as_str()).collect();
        assert_eq!(keys, vec!["i", "p"]);
        let cfg = crate::config::Config::default();
        let mut state = crate::config::RuntimeState::default();
        let mut ctx = ModuleContext {
            config: &cfg,
            state: &mut state,
        };
        let module = DisplayModule::new();
        assert!(matches!(
            module.activate(Some(&chips[0]), ItemAction::Select, &mut ctx),
            ModuleOutcome::IdentifyDisplays
        ));
        assert!(matches!(
            module.activate(Some(&chips[1]), ItemAction::Select, &mut ctx),
            ModuleOutcome::Refresh(_)
        ));
        assert_eq!(module.current_view(), DisplayView::LayoutPicker);
    }

    #[test]
    fn main_rows_use_switches_values_and_details() {
        let a = monitor("DP-1", 0);
        let b = monitor("DP-2", 1920);
        let all = [a.clone(), b];
        let mut items = Vec::new();
        append_monitor_controls(&mut items, &a, &all, Some("DP-1"), Some(70), 1);
        let kind = |prefix: &str| {
            items
                .iter()
                .find(|i| i.id.starts_with(prefix))
                .unwrap_or_else(|| panic!("no row {prefix}"))
                .meta
                .get("control_kind")
                .or_else(|| {
                    items
                        .iter()
                        .find(|i| i.id.starts_with(prefix))
                        .unwrap()
                        .meta
                        .get("role")
                })
                .cloned()
                .unwrap()
        };
        for value in ["bright:", "vrr:", "res:", "hz:", "scale:", "rot:", "pos:"] {
            assert_eq!(kind(value), "value", "{value}");
        }
        for switch in ["dpms:", "enable:"] {
            assert_eq!(kind(switch), "switch", "{switch}");
        }
        assert_eq!(kind("detail:mode:"), "detail");
        // Every row says what its keys do, and the setting ids the activate handler relies on survive.
        assert!(items.iter().all(|i| i.meta.contains_key("keys")));
        let res = items.iter().find(|i| i.id == "res:DP-1").unwrap();
        assert_eq!(res.meta["mon_setting"], "resolution");
        assert_eq!(res.meta["value"], "1920 × 1080 ›");
        assert!(items
            .iter()
            .all(|i| i.meta.get("tab").map(String::as_str) == Some("DP-1")));
    }

    #[test]
    fn detail_rows_copy_their_value() {
        let a = monitor("DP-1", 0);
        let mut items = Vec::new();
        append_monitor_controls(&mut items, &a, std::slice::from_ref(&a), None, None, 0);
        let mode = items.iter().find(|i| i.id == "detail:mode:DP-1").unwrap();
        let cfg = crate::config::Config::default();
        let mut state = crate::config::RuntimeState::default();
        let mut ctx = ModuleContext {
            config: &cfg,
            state: &mut state,
        };
        match DisplayModule::new().activate(Some(mode), ItemAction::Select, &mut ctx) {
            ModuleOutcome::CopyToClipboard { text, .. } => {
                assert_eq!(text, "1920 × 1080 @ 60 Hz");
            }
            other => panic!("expected a copy, got {other:?}"),
        }
    }

    #[test]
    fn picker_pages_get_a_back_pill_and_apply_hints() {
        let items = decorate_picker_items(vec![
            ModuleItem::new("a", "A").with_badge("Current", BadgeStyle::Active),
            ModuleItem::new("b", "B").with_badge("Apply", BadgeStyle::Normal),
        ]);
        assert_eq!(items[0].meta["on"], "1");
        assert!(!items[1].meta.contains_key("on"));
        assert!(items.iter().all(|i| i.meta["keys"] == "↵ apply"));

        let cfg = crate::config::Config::default();
        let state = &mut crate::config::RuntimeState::default();
        let ctx = ModuleContext {
            config: &cfg,
            state,
        };
        let module = DisplayModule::new();
        module.set_view(DisplayView::LayoutPicker);
        module.items(&ctx);
        let header = module.header_items();
        assert_eq!(header.len(), 1);
        assert_eq!(header[0].meta["role"], "back");
        assert_eq!(header[0].title, "Display");
    }
}
