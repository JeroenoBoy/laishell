//! Shared LaiShell UI component library.
//!
//! Extracted and unified from Display Settings, Bluetooth, and Wi-Fi so every module and desktop
//! surface speaks one calm, keyboard-first visual grammar:
//!
//! - **Framed cards** (`.ui-card`): `bg_alt` containers with a `1px solid surface` border,
//!   consistent header hairline, section icon + title, and hairline row dividers.
//! - **Hero status cards** (`.ui-hero`): 52px circular emblem (or signal bars), title, subtitle,
//!   right-aligned status badge / segmented gauge / key hints, and an optional 4-column tabular
//!   facts strip.
//! - **Quick-action shortcut chips** (`.ui-chips` / `.ui-chip`): single-key physical keycaps
//!   paired with a title, subtitle, and state-tinted glyph (or live pulsing indicator).
//! - **Unified interactive rows** (`.ui-row`): circular lead chip, title + live dot / lock glyph,
//!   subtitle, optional inline progress bar or Cairo chart, progressive-disclosure keycap hints
//!   (`.ui-hints`, visible on the highlighted row only), and right-side accessories (toggle
//!   switch, value pill, segmented battery gauge, cached battery pill, signal/proximity bars,
//!   pending operation pill, or semantic badge).
//! - **Detail rows** (`.ui-detail`): aligned `icon  key  value  [↵ copy]` rows for inspection
//!   pages and settings.
//! - **Back pill** (`.ui-back`), **tab switcher strip** (`.ui-tabs`), and **framed empty / off
//!   panels** (`.ui-panel`).
//!
//! All colors derive purely from the active [`ThemePalette`](crate::config::ThemePalette) CSS
//! tokens in `crate::theme` — never hard-coded RGB values.

use crate::modules::{BadgeStyle, Graph, ModuleItem};
use gtk4::prelude::*;
use std::rc::Rc;

/// Separates hero `facts` lines (`"Label\tValue\nLabel\tValue"`).
pub const FACT_SEP: char = '\n';
/// Separates a hero fact's label and value (`"Label\tValue"`).
pub const FACT_KV: char = '\t';
/// Separates entries in `meta["keys"]` (`"↵ connect|l details|d forget"`).
pub const KEY_SEP: char = '|';

/// Segments in the hero / connected battery gauge.
pub const BATTERY_CELLS: u8 = 5;

/// Semantic visual tone mapped to theme palette roles in CSS.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tone {
    #[default]
    Neutral,
    Accent,
    Active,
    Warning,
    Danger,
    Muted,
}

impl Tone {
    pub fn css_class(self) -> Option<&'static str> {
        match self {
            Self::Neutral => None,
            Self::Accent => Some("accent"),
            Self::Active => Some("active"),
            Self::Warning => Some("warning"),
            Self::Danger => Some("danger"),
            Self::Muted => Some("muted"),
        }
    }

    pub fn from_meta(s: &str) -> Self {
        match s {
            "accent" => Self::Accent,
            "active" | "success" | "connected" => Self::Active,
            "warning" | "warn" => Self::Warning,
            "danger" | "error" | "blocked" => Self::Danger,
            "muted" => Self::Muted,
            _ => Self::Neutral,
        }
    }

    pub fn from_badge(style: BadgeStyle) -> Self {
        match style {
            BadgeStyle::Normal => Self::Neutral,
            BadgeStyle::Active => Self::Active,
            BadgeStyle::Accent => Self::Accent,
            BadgeStyle::Warning => Self::Warning,
            BadgeStyle::Danger => Self::Danger,
        }
    }
}

// ---------------------------------------------------------------- metadata builders & readers

/// Encodes `"1"` / `"0"` boolean flags in `ModuleItem::meta`.
pub fn bit(v: bool) -> &'static str {
    if v {
        "1"
    } else {
        "0"
    }
}

/// Formats hero facts (`&[("Status", "Connected"), ("IP", "10.0.0.2")]`) for `meta["facts"]`.
pub fn format_facts(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{k}{FACT_KV}{v}"))
        .collect::<Vec<_>>()
        .join(&FACT_SEP.to_string())
}

/// Formats inline key hints (`&[("↵", "connect"), ("l", "details")]`) for `meta["keys"]`.
pub fn format_keys(hints: &[(&str, &str)]) -> String {
    hints
        .iter()
        .map(|(k, what)| {
            if what.is_empty() {
                (*k).to_string()
            } else {
                format!("{k} {what}")
            }
        })
        .collect::<Vec<_>>()
        .join(&KEY_SEP.to_string())
}

/// Creates a `‹ Back to <parent_title>  [Esc]` header item for sub-pages.
pub fn back_item(parent_title: impl Into<String>) -> ModuleItem {
    ModuleItem::new("__back", parent_title).with_meta("role", "back")
}

/// Creates a framed hero status card header item (`role = "hero"`).
pub fn hero_item(
    id: impl Into<String>,
    title: impl Into<String>,
    subtitle: impl Into<String>,
    icon: impl Into<String>,
) -> ModuleItem {
    ModuleItem::new(id, title)
        .with_subtitle(subtitle)
        .with_icon(icon)
        .with_meta("role", "hero")
}

/// Creates a single-key quick-action shortcut chip header item (`role = "chip"`).
pub fn chip_item(
    id: impl Into<String>,
    key: char,
    title: impl Into<String>,
    subtitle: impl Into<String>,
    icon: impl Into<String>,
    on: bool,
) -> ModuleItem {
    ModuleItem::new(id, title)
        .with_subtitle(subtitle)
        .with_icon(icon)
        .with_meta("role", "chip")
        .with_meta("key", key.to_string())
        .with_meta("on", bit(on))
}

/// Creates a framed empty / off-state panel header item (`role = "panel"`).
pub fn panel_item(
    id: impl Into<String>,
    title: impl Into<String>,
    subtitle: impl Into<String>,
    icon: impl Into<String>,
) -> ModuleItem {
    ModuleItem::new(id, title)
        .with_subtitle(subtitle)
        .with_icon(icon)
        .with_meta("role", "panel")
}

/// Creates an interactive boolean toggle control row (`role = "control"`, `control_kind = "switch"`).
pub fn switch_item(
    id: impl Into<String>,
    title: impl Into<String>,
    subtitle: impl Into<String>,
    icon: impl Into<String>,
    on: bool,
    section: impl Into<String>,
) -> ModuleItem {
    ModuleItem::new(id, title)
        .with_subtitle(subtitle)
        .with_icon(icon)
        .with_section(section)
        .with_meta("role", "control")
        .with_meta("control_kind", "switch")
        .with_meta("on", bit(on))
        .with_meta("keys", format_keys(&[("↵", "toggle")]))
}

/// Creates a stepped / editable value control row (`role = "control"`, `control_kind = "value"`).
pub fn value_item(
    id: impl Into<String>,
    title: impl Into<String>,
    subtitle: impl Into<String>,
    icon: impl Into<String>,
    value: impl Into<String>,
    section: impl Into<String>,
) -> ModuleItem {
    ModuleItem::new(id, title)
        .with_subtitle(subtitle)
        .with_icon(icon)
        .with_section(section)
        .with_meta("role", "control")
        .with_meta("control_kind", "value")
        .with_meta("value", value)
        .with_meta("keys", format_keys(&[("h/l", "adjust"), ("↵", "cycle")]))
}

/// Creates a copyable `key  value` detail row (`role = "detail"`).
/// Note: `title` holds the displayed value and `subtitle` holds the key label.
pub fn detail_item(
    id: impl Into<String>,
    key_label: impl Into<String>,
    value: impl Into<String>,
    icon: impl Into<String>,
    section: impl Into<String>,
) -> ModuleItem {
    ModuleItem::new(id, value)
        .with_subtitle(key_label)
        .with_icon(icon)
        .with_section(section)
        .with_meta("role", "detail")
        .with_meta("keys", format_keys(&[("↵", "copy")]))
}

/// Resolves an item's rendering role (`"role"`, falling back to `"bt"` and `"wifi"`).
pub fn item_role(item: &ModuleItem) -> &str {
    item.meta
        .get("role")
        .or_else(|| item.meta.get("bt"))
        .or_else(|| item.meta.get("wifi"))
        .map(String::as_str)
        .unwrap_or("row")
}

pub fn item_section(item: &ModuleItem) -> Option<&str> {
    item.meta.get("section").map(String::as_str)
}

pub fn item_flag(item: &ModuleItem, key: &str) -> bool {
    item.meta.get(key).is_some_and(|v| v == "1")
}

pub fn item_battery(item: &ModuleItem) -> Option<u8> {
    item.meta.get("battery").and_then(|b| b.parse().ok())
}

pub fn item_signal(item: &ModuleItem) -> Option<u8> {
    item.meta.get("signal").and_then(|s| s.parse().ok())
}

pub fn item_rssi_bars(item: &ModuleItem) -> Option<u8> {
    item.meta.get("rssi_bars").and_then(|b| b.parse().ok())
}

fn signal_to_bars(signal: Option<u8>) -> u8 {
    match signal {
        None | Some(0) => 0,
        Some(75..) => 4,
        Some(50..) => 3,
        Some(25..) => 2,
        Some(_) => 1,
    }
}

// ---------------------------------------------------------------- primitives

pub fn label(text: &str, class: &str) -> gtk4::Label {
    let l = gtk4::Label::new(Some(text));
    l.add_css_class(class);
    l.set_xalign(0.0);
    l
}

pub fn clickable(widget: &impl IsA<gtk4::Widget>, on_click: impl Fn() + 'static) {
    let click = gtk4::GestureClick::new();
    click.connect_released(move |_, _, _, _| on_click());
    widget.add_controller(click);
}

/// Physical keycap (`↵`, `Esc`, `t`, `h/l`) rendered consistently everywhere.
pub fn keycap(key: &str) -> gtk4::Label {
    let k = gtk4::Label::new(Some(key));
    k.add_css_class("ui-key");
    k.set_valign(gtk4::Align::Center);
    k
}

/// Inline strip of `[key] action` hints parsed from `KEY_SEP`-delimited text.
/// Hidden on unselected rows by CSS and revealed on `.selected` (or `.shown`).
pub fn key_hints(keys: &str) -> gtk4::Box {
    let strip = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
    strip.add_css_class("ui-hints");
    strip.set_valign(gtk4::Align::Center);
    for entry in keys.split(KEY_SEP).filter(|e| !e.trim().is_empty()) {
        let (key, what) = entry.split_once(' ').unwrap_or((entry, ""));
        let hint = gtk4::Box::new(gtk4::Orientation::Horizontal, 5);
        hint.append(&keycap(key));
        if !what.is_empty() {
            hint.append(&label(what, "ui-hint-text"));
        }
        strip.append(&hint);
    }
    strip
}

pub fn item_key_hints(item: &ModuleItem) -> Option<gtk4::Box> {
    let keys = item.meta.get("keys")?;
    if keys.trim().is_empty() {
        return None;
    }
    Some(key_hints(keys))
}

/// Semantic status pill badge (`Connected`, `Active`, `Muted`, `Off`, etc.).
pub fn badge(text: &str, style: BadgeStyle) -> gtk4::Label {
    let lbl = gtk4::Label::new(Some(text));
    lbl.add_css_class("ui-badge");
    lbl.add_css_class("item-badge");
    if let Some(cls) = Tone::from_badge(style).css_class() {
        lbl.add_css_class(cls);
    }
    lbl.set_valign(gtk4::Align::Center);
    lbl
}

pub fn item_badge(item: &ModuleItem) -> Option<gtk4::Label> {
    let text = item.badge.as_ref()?;
    Some(badge(text, item.badge_style))
}

/// Compact metadata/spec pill (Display resolution, VRR, HDR, scale, etc.).
pub fn spec_pill(text: &str, tone: Tone) -> gtk4::Label {
    let lbl = gtk4::Label::new(Some(text));
    lbl.add_css_class("ui-pill");
    if let Some(cls) = tone.css_class() {
        lbl.add_css_class(cls);
    }
    lbl.set_valign(gtk4::Align::Center);
    lbl
}

/// Animated pulsing live indicator dot (scanning, connecting, live activity).
pub fn pulse_dot(tone: Tone) -> gtk4::Box {
    let dot = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    dot.add_css_class("ui-pulse");
    if let Some(cls) = tone.css_class() {
        dot.add_css_class(cls);
    }
    dot.set_valign(gtk4::Align::Center);
    dot
}

/// Steady 7px live status indicator dot (connected device, running container, focused window).
pub fn status_dot(tone: Tone) -> gtk4::Box {
    let dot = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    dot.add_css_class("ui-dot");
    if let Some(cls) = tone.css_class() {
        dot.add_css_class(cls);
    }
    dot.set_valign(gtk4::Align::Center);
    dot
}

/// Pulsing pill for in-flight async operations (`Connecting…`, `Scanning…`, `Restarting…`).
pub fn pending_pill(text: &str) -> gtk4::Box {
    let pill = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    pill.add_css_class("ui-pending");
    pill.set_valign(gtk4::Align::Center);
    pill.append(&pulse_dot(Tone::Accent));
    pill.append(&label(text, "ui-pending-text"));
    pill
}

/// Relative Vim line-number gutter label.
pub fn line_number_gutter(pos: usize, selected: usize) -> gtk4::Label {
    let lbl = gtk4::Label::new(None);
    lbl.add_css_class("line-number");
    lbl.set_xalign(1.0);
    lbl.set_valign(gtk4::Align::Center);
    super::overlay::set_line_number(&lbl, pos, selected);
    lbl
}

// ---------------------------------------------------------------- controls & visualizations

/// Animated toggle switch track + knob (reused across Bluetooth, Display, Settings, Lock).
pub fn toggle_switch(on: bool, danger: bool) -> gtk4::Box {
    let track = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    track.add_css_class("ui-switch-track");
    if on {
        track.add_css_class("on");
        if danger {
            track.add_css_class("danger");
        }
    }
    track.set_valign(gtk4::Align::Center);
    track.set_hexpand(false);
    let knob = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    knob.add_css_class("ui-switch-knob");
    knob.set_valign(gtk4::Align::Center);
    track.append(&knob);
    track
}

/// `On` / `Off` label paired with [`toggle_switch`].
pub fn toggle_control(on: bool, danger: bool) -> gtk4::Box {
    let state = label(if on { "On" } else { "Off" }, "ui-switch-state");
    if on {
        state.add_css_class("on");
        if danger {
            state.add_css_class("danger");
        }
    }
    state.set_valign(gtk4::Align::Center);
    let wrap = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    wrap.set_valign(gtk4::Align::Center);
    wrap.append(&state);
    wrap.append(&toggle_switch(on, danger));
    wrap
}

/// Framed pill showing a stepped / editable setting value (`120 Hz`, `2 min`, `Top`, etc.).
pub fn value_pill(text: &str) -> gtk4::Label {
    let pill = label(text, "ui-value-pill");
    pill.set_valign(gtk4::Align::Center);
    pill.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    pill
}

/// Rounded inline progress bar (volume, brightness, CPU/memory usage, scale).
pub fn progress_bar(progress: f64, width: i32, tone: Tone) -> gtk4::Box {
    let clamped = progress.clamp(0.0, 1.0);
    let track = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    track.add_css_class("ui-bar-track");
    track.set_size_request(width, 6);
    track.set_halign(gtk4::Align::Start);

    let fill = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    fill.add_css_class("ui-bar-fill");
    if let Some(cls) = tone.css_class() {
        fill.add_css_class(cls);
    }
    fill.set_size_request((f64::from(width) * clamped).round() as i32, 6);
    track.append(&fill);
    track
}

/// `▮▮▮▯▯ 62%`: 5-cell segmented battery gauge; warns at ≤35% and alerts at ≤20%.
pub fn battery_gauge(level: u8) -> gtk4::Box {
    let gauge = gtk4::Box::new(gtk4::Orientation::Horizontal, 7);
    gauge.add_css_class("ui-gauge");
    gauge.set_valign(gtk4::Align::Center);
    if level <= 20 {
        gauge.add_css_class("low");
    } else if level <= 35 {
        gauge.add_css_class("warn");
    }
    let cells = gtk4::Box::new(gtk4::Orientation::Horizontal, 3);
    cells.set_valign(gtk4::Align::Center);
    let lit = (u32::from(level) * u32::from(BATTERY_CELLS)).div_ceil(100) as u8;
    for i in 0..BATTERY_CELLS {
        let cell = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
        cell.add_css_class("ui-gauge-cell");
        if i < lit {
            cell.add_css_class("lit");
        }
        cells.append(&cell);
    }
    gauge.append(&cells);
    gauge.append(&label(&format!("{level}%"), "ui-gauge-pct"));
    gauge
}

/// Compact cached battery pill for disconnected paired devices.
pub fn battery_pill(level: u8) -> gtk4::Box {
    let pill = gtk4::Box::new(gtk4::Orientation::Horizontal, 4);
    pill.add_css_class("ui-bat-pill");
    pill.set_valign(gtk4::Align::Center);
    if level <= 20 {
        pill.add_css_class("low");
    } else if level <= 35 {
        pill.add_css_class("warn");
    }
    let ico = gtk4::Label::new(Some(match level {
        0..=20 => "󰁻",
        21..=50 => "󰁾",
        51..=80 => "󰂀",
        _ => "󰁹",
    }));
    ico.add_css_class("ui-bat-pill-icon");
    pill.append(&ico);
    pill.append(&label(&format!("{level}%"), "ui-bat-pill-text"));
    pill
}

/// Rising signal / proximity bars (4 bars by default; `large` fits hero marks).
pub fn signal_bars(lit: u8, total: u8, large: bool, tone: Tone) -> gtk4::Box {
    let (step, width, gap) = if large { (6, 5, 3) } else { (4, 3, 2) };
    let bars = gtk4::Box::new(gtk4::Orientation::Horizontal, gap);
    bars.add_css_class("ui-bars");
    if large {
        bars.add_css_class("large");
    }
    if let Some(cls) = tone.css_class() {
        bars.add_css_class(cls);
    }
    bars.set_valign(gtk4::Align::Center);
    bars.set_halign(gtk4::Align::Center);
    for i in 0..total {
        let bar = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        bar.add_css_class("ui-bar");
        if i < lit {
            bar.add_css_class("lit");
        }
        bar.set_size_request(width, step * (i32::from(i) + 1) + step / 2);
        bar.set_valign(gtk4::Align::End);
        bars.append(&bar);
    }
    bars
}

/// Draws a live row chart (area sparkline or per-core bar chart) in the row's foreground color.
pub fn graph_area(graph: &Graph) -> gtk4::DrawingArea {
    let area = gtk4::DrawingArea::new();
    area.add_css_class("ui-graph");
    area.add_css_class("item-graph");
    area.set_hexpand(true);
    area.set_content_height(if graph.bars { 24 } else { 36 });
    area.set_margin_top(2);
    let graph = graph.clone();
    area.set_draw_func(move |area, cr, w, h| draw_graph(area, cr, w, h, &graph));
    area
}

fn draw_graph(area: &gtk4::DrawingArea, cr: &gtk4::cairo::Context, w: i32, h: i32, graph: &Graph) {
    let c = area.color();
    let (r, g, b) = (
        f64::from(c.red()),
        f64::from(c.green()),
        f64::from(c.blue()),
    );
    let (w, h) = (f64::from(w), f64::from(h));
    let top = graph.top();
    let y_of = |v: f64| h - 1.0 - (v / top).clamp(0.0, 1.0) * (h - 2.0);

    if graph.bars {
        let values = graph.series.first().map(Vec::as_slice).unwrap_or(&[]);
        let n = values.len().max(1) as f64;
        let gap = if n > 24.0 { 1.0 } else { 2.0 };
        let bar_w = ((w - gap * (n - 1.0)) / n).max(1.0);
        for (i, v) in values.iter().enumerate() {
            let x = i as f64 * (bar_w + gap);
            cr.set_source_rgba(r, g, b, 0.14);
            cr.rectangle(x, 0.0, bar_w, h);
            let _ = cr.fill();
            let y = y_of(*v);
            cr.set_source_rgba(r, g, b, 0.85);
            cr.rectangle(x, y, bar_w, h - y);
            let _ = cr.fill();
        }
        return;
    }

    cr.set_source_rgba(r, g, b, 0.12);
    cr.set_line_width(1.0);
    cr.move_to(0.0, h - 0.5);
    cr.line_to(w, h - 0.5);
    let _ = cr.stroke();

    let slots = graph.capacity.max(2) as f64 - 1.0;
    for (si, series) in graph.series.iter().enumerate() {
        if series.len() < 2 {
            continue;
        }
        let offset = (graph.capacity.max(series.len()) - series.len()) as f64;
        let point = |i: usize| ((offset + i as f64) / slots * w, y_of(series[i]));
        cr.new_path();
        let (x0, y0) = point(0);
        cr.move_to(x0, y0);
        for i in 1..series.len() {
            let (x, y) = point(i);
            cr.line_to(x, y);
        }
        if si == 0 {
            let path = cr.copy_path();
            let (xl, _) = point(series.len() - 1);
            cr.line_to(xl, h);
            cr.line_to(x0, h);
            cr.close_path();
            cr.set_source_rgba(r, g, b, 0.26);
            let _ = cr.fill();
            if let Ok(path) = path {
                cr.append_path(&path);
            }
            cr.set_source_rgba(r, g, b, 0.95);
            cr.set_line_width(1.5);
            cr.set_dash(&[], 0.0);
        } else {
            cr.set_source_rgba(r, g, b, 0.55);
            cr.set_line_width(1.2);
            cr.set_dash(&[3.0, 3.0], 0.0);
        }
        let _ = cr.stroke();
    }
    cr.set_dash(&[], 0.0);
}

// ---------------------------------------------------------------- structural surfaces

/// `‹ Back to <Parent>  [Esc]` pill at the top of sub-pages.
pub fn back_button(parent_title: &str) -> gtk4::Box {
    let back = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    back.add_css_class("ui-back");
    back.set_halign(gtk4::Align::Start);
    let arrow = gtk4::Label::new(Some("󰁍"));
    arrow.add_css_class("ui-back-arrow");
    back.append(&arrow);
    back.append(&label(&format!("Back to {parent_title}"), "ui-back-text"));
    back.append(&keycap("Esc"));
    back.set_tooltip_text(Some("Esc"));
    back
}

/// Framed hero status card: 52px emblem (or signal bars), optional status context + pulse,
/// title, subtitle, side badge/battery/key hints, and optional 4-column tabular facts strip.
pub fn hero_card(item: &ModuleItem, selectable: bool, num: Option<&gtk4::Label>) -> gtk4::Box {
    let card = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    card.add_css_class("ui-hero");
    if selectable {
        card.add_css_class("selectable");
    }

    let connected =
        item_flag(item, "connected") || (item_flag(item, "on") && item.meta.contains_key("signal"));
    let blocked =
        item_flag(item, "blocked") || item.meta.get("tone").is_some_and(|t| t == "danger");
    let warning = item.meta.get("tone").is_some_and(|t| t == "warning");
    let on = item_flag(item, "on");

    if connected {
        card.add_css_class("connected");
    } else if blocked {
        card.add_css_class("blocked");
    } else if warning {
        card.add_css_class("warning");
    } else if on {
        card.add_css_class("on");
    } else {
        card.add_css_class("off");
    }

    let top = gtk4::Box::new(gtk4::Orientation::Horizontal, 14);
    top.add_css_class("ui-hero-top");
    if let Some(num) = num {
        top.append(num);
    }

    // Leading 52x52 circular emblem (signal bars when `meta["signal"]` exists, else Nerd Font glyph)
    let mark = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    mark.add_css_class("ui-hero-mark");
    mark.set_valign(gtk4::Align::Center);
    mark.set_halign(gtk4::Align::Center);
    mark.set_homogeneous(true);
    mark.set_size_request(52, 52);

    if item.meta.contains_key("signal") {
        let tone = if connected || on {
            Tone::Active
        } else {
            Tone::Neutral
        };
        mark.append(&signal_bars(
            signal_to_bars(item_signal(item)),
            4,
            true,
            tone,
        ));
    } else {
        let glyph = gtk4::Label::new(Some(&item.icon));
        glyph.add_css_class("ui-hero-glyph");
        glyph.set_valign(gtk4::Align::Center);
        glyph.set_halign(gtk4::Align::Center);
        glyph.set_size_request(52, 52);
        mark.append(&glyph);
    }
    top.append(&mark);

    let text = gtk4::Box::new(gtk4::Orientation::Vertical, 3);
    text.set_hexpand(true);
    text.set_valign(gtk4::Align::Center);

    if let Some(context) = item.meta.get("eyebrow").filter(|s| !s.trim().is_empty()) {
        let ctx_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
        ctx_row.set_valign(gtk4::Align::Center);
        if item_flag(item, "scanning") {
            ctx_row.append(&pulse_dot(Tone::Accent));
        }
        ctx_row.append(&label(context, "ui-hero-context"));
        text.append(&ctx_row);
    }

    let title = label(&item.title, "ui-hero-title");
    title.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    text.append(&title);

    if !item.subtitle.is_empty() {
        let sub = label(&item.subtitle, "ui-hero-sub");
        sub.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        text.append(&sub);
    }
    top.append(&text);

    let side = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
    side.set_valign(gtk4::Align::Center);
    if let Some(b) = item_badge(item) {
        b.set_halign(gtk4::Align::End);
        side.append(&b);
    }
    if let Some(level) = item_battery(item) {
        let g = battery_gauge(level);
        g.set_halign(gtk4::Align::End);
        side.append(&g);
    }
    if let Some(h) = item_key_hints(item) {
        h.set_halign(gtk4::Align::End);
        side.append(&h);
    }
    top.append(&side);
    card.append(&top);

    let facts: Vec<(&str, &str)> = item
        .meta
        .get("facts")
        .map(|f| {
            f.split(FACT_SEP)
                .filter_map(|l| l.split_once(FACT_KV))
                .collect()
        })
        .unwrap_or_default();
    if !facts.is_empty() {
        let strip = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
        strip.add_css_class("ui-hero-facts");
        strip.set_homogeneous(true);
        for (k, v) in facts {
            let fact = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
            fact.append(&label(k, "ui-fact-key"));
            let val = label(v, "ui-fact-value");
            val.set_ellipsize(gtk4::pango::EllipsizeMode::End);
            val.set_tooltip_text(Some(v));
            fact.append(&val);
            strip.append(&fact);
        }
        card.append(&strip);
    }
    card
}

/// Single-key quick-action shortcut chip (`[t] Power · On  󰂯`).
pub fn action_chip(item: &ModuleItem) -> gtk4::Box {
    let chip = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
    chip.add_css_class("ui-chip");
    let scanning = item_flag(item, "scanning");
    if item_flag(item, "on") {
        chip.add_css_class("on");
    }
    if scanning {
        chip.add_css_class("scanning");
    }
    if let Some(tone) = item
        .meta
        .get("tone")
        .and_then(|t| Tone::from_meta(t).css_class())
    {
        chip.add_css_class(tone);
    }

    if let Some(key) = item.meta.get("key") {
        chip.append(&keycap(key));
    }

    let text = gtk4::Box::new(gtk4::Orientation::Vertical, 1);
    text.set_valign(gtk4::Align::Center);
    text.set_hexpand(true);
    let title = label(&item.title, "ui-chip-title");
    title.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    text.append(&title);
    if !item.subtitle.is_empty() {
        let sub = label(&item.subtitle, "ui-chip-sub");
        sub.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        text.append(&sub);
    }
    chip.append(&text);

    if scanning {
        chip.append(&pulse_dot(Tone::Accent));
    } else if !item.icon.is_empty() {
        let icon = gtk4::Label::new(Some(&item.icon));
        icon.add_css_class("ui-chip-icon");
        icon.set_valign(gtk4::Align::Center);
        chip.append(&icon);
    }
    chip
}

/// Horizontal strip of quick-action chips; distributes all chips evenly across the full width.
pub fn action_chip_strip(items: &[&ModuleItem], on_key: &Rc<dyn Fn(char)>) -> gtk4::Box {
    let strip = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    strip.add_css_class("ui-chips");
    strip.set_homogeneous(true);
    strip.set_hexpand(true);
    strip.set_halign(gtk4::Align::Fill);
    for item in items {
        let chip = action_chip(item);
        chip.set_hexpand(true);
        chip.set_halign(gtk4::Align::Fill);
        if let Some(key) = item.meta.get("key").and_then(|k| k.chars().next()) {
            let cb = Rc::clone(on_key);
            clickable(&chip, move || cb(key));
        }
        strip.append(&chip);
    }
    strip
}

/// Framed empty / off-state panel with medallion icon, title, explanatory copy, and action hints.
pub fn empty_panel(item: &ModuleItem, on_key: &Rc<dyn Fn(char)>) -> gtk4::Box {
    let panel = empty_state(
        &item.icon,
        &item.title,
        &item.subtitle,
        item.meta.get("keys").map(String::as_str),
    );
    if let Some(key) = item
        .meta
        .get("keys")
        .and_then(|k| k.split(' ').next())
        .filter(|k| k.chars().count() == 1)
        .and_then(|k| k.chars().next())
    {
        let cb = Rc::clone(on_key);
        clickable(&panel, move || cb(key));
    }
    panel
}

/// Standalone framed empty state card (used for empty lists, zero search matches, off radios).
pub fn empty_state(icon: &str, title: &str, hint: &str, hints: Option<&str>) -> gtk4::Box {
    let panel = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
    panel.add_css_class("ui-panel");
    panel.set_halign(gtk4::Align::Fill);

    if !icon.is_empty() {
        let glyph = gtk4::Label::new(Some(icon));
        glyph.add_css_class("ui-panel-glyph");
        glyph.set_halign(gtk4::Align::Center);
        glyph.set_valign(gtk4::Align::Center);
        glyph.set_size_request(56, 56);
        panel.append(&glyph);
    }

    let title_lbl = gtk4::Label::new(Some(title));
    title_lbl.add_css_class("ui-panel-title");
    panel.append(&title_lbl);

    if !hint.is_empty() {
        let sub = gtk4::Label::new(Some(hint));
        sub.add_css_class("ui-panel-sub");
        sub.set_wrap(true);
        sub.set_justify(gtk4::Justification::Center);
        panel.append(&sub);
    }

    if let Some(k) = hints.filter(|s| !s.trim().is_empty()) {
        let strip = key_hints(k);
        strip.add_css_class("shown");
        strip.set_halign(gtk4::Align::Center);
        strip.set_margin_top(6);
        panel.append(&strip);
    }
    panel
}

/// Unified pill tab strip (based on Display Stage's monitor switcher), with optional key hint.
/// Each tab entry is `(icon, label, optional_meta_count)`.
pub fn tab_strip(
    tabs: &[(String, String, Option<String>)],
    active: usize,
    key_hint: Option<&str>,
    on_select: Rc<dyn Fn(usize)>,
) -> gtk4::Box {
    let strip = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    strip.add_css_class("ui-tabs");

    let pills = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    pills.set_hexpand(true);
    pills.set_halign(gtk4::Align::Start);

    for (idx, (icon, name, meta)) in tabs.iter().enumerate() {
        let pill = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
        pill.add_css_class("ui-tab");
        if idx == active {
            pill.add_css_class("selected");
        }
        pill.set_tooltip_text(Some(name));

        if !icon.is_empty() {
            let ico = gtk4::Label::new(Some(icon));
            ico.add_css_class("ui-tab-icon");
            pill.append(&ico);
        }

        if !name.is_empty() {
            let name_lbl = gtk4::Label::new(Some(name));
            name_lbl.add_css_class("ui-tab-name");
            pill.append(&name_lbl);
        }

        if let Some(m) = meta.as_deref().filter(|s| !s.is_empty()) {
            let meta_lbl = gtk4::Label::new(Some(m));
            meta_lbl.add_css_class("ui-tab-meta");
            pill.append(&meta_lbl);
        }

        let cb = Rc::clone(&on_select);
        clickable(&pill, move || cb(idx));
        pills.append(&pill);
    }
    strip.append(&pills);

    if let Some(hint) = key_hint.filter(|s| !s.is_empty()) {
        let h = key_hints(hint);
        h.add_css_class("shown");
        strip.append(&h);
    }

    strip
}

/// Framed section card with optional header (icon, title, live note/pulse, count) and body box.
///
/// Pass `count: None` unless the number is genuinely useful to the user (DESIGN.md, "No
/// decorative counts"). Counting the rows the card already shows is never useful.
pub fn section_card(
    title: Option<&str>,
    icon: Option<&str>,
    count: Option<usize>,
    note: Option<&str>,
    pulsing: bool,
    tone: Tone,
) -> (gtk4::Box, gtk4::Box) {
    let card = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    card.add_css_class("ui-card");
    if title.is_none() {
        card.add_css_class("compact");
    }
    if let Some(cls) = tone.css_class() {
        card.add_css_class(cls);
    }

    if let Some(title) = title {
        let header = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        header.add_css_class("ui-card-header");
        let ico_glyph = icon.unwrap_or_else(|| section_icon_for(title));
        let ico = gtk4::Label::new(Some(ico_glyph));
        ico.add_css_class("ui-card-icon");
        header.append(&ico);

        let t = label(title, "ui-card-title");
        t.set_hexpand(true);
        header.append(&t);

        if let Some(note) = note {
            let note_box = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
            note_box.set_valign(gtk4::Align::Center);
            if pulsing {
                note_box.append(&pulse_dot(Tone::Accent));
            }
            note_box.append(&label(note, "ui-card-note"));
            header.append(&note_box);
        }

        if let Some(n) = count {
            header.append(&label(&n.to_string(), "ui-card-count"));
        }
        card.append(&header);
    }

    let body = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
    body.add_css_class("ui-card-body");
    card.append(&body);
    (card, body)
}

/// Appends a row to a card's body, inserting a subtle hairline separator between adjacent rows.
pub fn append_card_row(body: &gtk4::Box, row: &impl IsA<gtk4::Widget>) {
    if body.first_child().is_some() {
        let sep = gtk4::Separator::new(gtk4::Orientation::Horizontal);
        sep.add_css_class("ui-card-sep");
        body.append(&sep);
    }
    body.append(row);
}

/// Maps section headings across all LaiShell modules to consistent Nerd Font glyphs.
pub fn section_icon_for(title: &str) -> &'static str {
    if title.starts_with("Refresh") {
        return "󰳅";
    }
    if title.starts_with("Place relative") {
        return "󰍺";
    }
    let lower = title.to_ascii_lowercase();
    match title {
        // Bluetooth & Wi-Fi
        "Connected" => "󰂱",
        "Paired devices" | "Profiles" | "Saved networks" => "\u{f00c0}",
        "Nearby devices" => "󰂰",
        "Known networks" | "In range" => "󰤨",
        "Other networks" | "Network" => "󰀂",
        "Not in range" => "󰤮",
        "Connection" | "IPv4" => "󰩟",
        "Security" => "󰌾",
        "IPv6 & privacy" => "󰒃",
        "VPN" => "󰦝",
        "Controllers" => "󰍛",
        "Profiles & services" => "󰓃",
        "Device info" | "Controller info" | "Details" | "Info" | "Status" => "󰋼",
        // Display
        "Resolution & refresh" | "Resolution" | "Resolutions" | "Picture" | "Mode" => "󰍹",
        "Scale" => "󰍉",
        "Scale & layout"
        | "Layout"
        | "Arrangement"
        | "Position"
        | "Multi-monitor presets"
        | "Mirror another screen"
        | "Monitors"
        | "Outputs" => "󰍺",
        "Screen & sync" | "Backlight presets" => "󰃠",
        "Standard" | "Flipped" => "󰑵",
        "Power & actions" => "󰐥",
        "Color & image" | "Display" | "Appearance" | "Look" => "󰏘",
        // Audio
        "Output" | "Outputs & sinks" | "Playback" => "󰕾",
        "Input" | "Inputs" | "Microphones" => "󰍬",
        "Applications" | "Streams" => "󰎈",
        // System monitor & processes
        "CPU" | "Processor" => "󰻠",
        "Memory" | "RAM" | "Swap" => "󰍛",
        "Storage" | "Disks" | "Filesystems" => "󰋊",
        "Temperatures" | "Sensors" | "Battery" | "Power" => "󰂄",
        "Power mode" => "󰾅",
        "Processes" | "Running processes" => "󰒓",
        // Docker & GitHub & Nix
        "Running" | "Active" | "Containers" => "󰡨",
        "Stopped" | "Exited" => "󰓛",
        "Images" => "󰋩",
        "Logs" => "󰌱",
        "Pull requests" | "PRs" => "󰓁",
        "Issues" => "󰋼",
        "Packages" | "Nix" => "󱄅",
        // Settings, Lock, Clock, Notifications, Session
        "Automatic" | "Idle & sleep" | "Timers" | "Stopwatch" | "Alarms" => "󰥔",
        "Lockscreen" | "Session" => "󰌾",
        "Bar" | "Widgets" | "Top bar" | "Left" | "Center" | "Right" => "󰕮",
        "Keybinds" | "Shortcuts" => "󰌌",
        "Notifications" | "Recent" | "Unread" => "󰂚",
        "Controls" | "Adapter settings" | "Settings" | "General" | "Actions" => "󰒓",
        "Reset" | "Danger" | "Danger zone" => "󰀪",
        "Matches" | "Matching settings" | "Results" => "󰍉",
        "Find & launch" => "󰍉",
        "Connections & devices" => "󰖩",
        "System" => "󰍛",
        "Development" => "󰅩",
        _ => {
            if lower.contains("workspace") {
                "󱋬"
            } else if lower.contains("hidden") {
                "󰈉"
            } else if lower.contains("audio") || lower.contains("sound") || lower.contains("volume")
            {
                "󰕾"
            } else if lower.contains("net") || lower.contains("wi-fi") || lower.contains("wifi") {
                "󰖩"
            } else if lower.contains("blue") {
                "󰂯"
            } else if lower.contains("display")
                || lower.contains("monitor")
                || lower.contains("screen")
            {
                "󰍹"
            } else if lower.contains("lock") || lower.contains("idle") {
                "󰌾"
            } else if lower.contains("power") || lower.contains("battery") {
                "󰐥"
            } else if lower.contains("time") || lower.contains("clock") {
                "󰥔"
            } else if lower.contains("docker") || lower.contains("container") {
                "󰡨"
            } else if lower.contains("file") || lower.contains("folder") {
                "󰉋"
            } else {
                "󰒓"
            }
        }
    }
}

// ---------------------------------------------------------------- list rows

/// Leading circular icon chip (or GTK themed icon, or inline signal bars).
fn build_row_lead(
    item: &ModuleItem,
    connected: bool,
    blocked: bool,
    nearby: bool,
) -> Option<gtk4::Widget> {
    if item.meta.contains_key("signal") {
        let lead = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        lead.add_css_class("ui-row-lead");
        lead.set_valign(gtk4::Align::Center);
        lead.set_homogeneous(true);
        lead.set_size_request(36, 36);
        let on = connected || item_flag(item, "on");
        if on {
            lead.add_css_class("active");
        }
        let tone = if on { Tone::Active } else { Tone::Neutral };
        lead.append(&signal_bars(
            signal_to_bars(item_signal(item)),
            4,
            false,
            tone,
        ));
        return Some(lead.upcast());
    }

    if let Some(icon_name) = &item.icon_name {
        let img = if icon_name.starts_with('/') {
            gtk4::Image::from_file(icon_name)
        } else {
            gtk4::Image::from_icon_name(icon_name)
        };
        img.add_css_class("ui-row-img");
        img.set_pixel_size(28);
        img.set_valign(gtk4::Align::Center);
        return Some(img.upcast());
    }

    if item.icon.is_empty() {
        return None;
    }

    let lead = gtk4::Label::new(Some(&item.icon));
    lead.add_css_class("ui-row-lead");
    let on = item_flag(item, "on");
    let tone_meta = item.meta.get("tone").map(|t| Tone::from_meta(t));
    if connected {
        lead.add_css_class("connected");
        lead.add_css_class("active");
    } else if blocked || tone_meta == Some(Tone::Danger) {
        lead.add_css_class("danger");
    } else if tone_meta == Some(Tone::Warning) {
        lead.add_css_class("warning");
    } else if nearby {
        lead.add_css_class("nearby");
    } else if on || tone_meta == Some(Tone::Active) {
        lead.add_css_class("active");
    } else if item.badge.is_some() {
        match item.badge_style {
            BadgeStyle::Active => lead.add_css_class("active"),
            BadgeStyle::Danger => lead.add_css_class("danger"),
            BadgeStyle::Warning => lead.add_css_class("warning"),
            _ => {}
        }
    }
    lead.set_valign(gtk4::Align::Center);
    lead.set_halign(gtk4::Align::Center);
    let side = if connected { 40 } else { 36 };
    lead.set_size_request(side, side);
    Some(lead.upcast())
}

/// Standard interactive row (devices, networks, audio sinks, processes, containers, settings, etc.).
pub fn standard_row(item: &ModuleItem) -> gtk4::Box {
    let connected = item_flag(item, "connected");
    let paired = !item.meta.contains_key("paired") || item_flag(item, "paired");
    let blocked = item_flag(item, "blocked");
    let away = item_flag(item, "away");
    let anonymous = item.meta.contains_key("named") && !item_flag(item, "named");
    let is_log = item.meta.get("style").is_some_and(|s| s == "log");
    let pending = item.meta.get("pending").map(String::as_str);

    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 14);
    row.add_css_class("ui-row");
    if connected {
        row.add_css_class("connected");
    } else if !paired {
        row.add_css_class("nearby");
    }
    if blocked {
        row.add_css_class("blocked");
    }
    if away {
        row.add_css_class("away");
    }
    if anonymous {
        row.add_css_class("anonymous");
    }
    if pending.is_some() {
        row.add_css_class("pending");
    }
    if is_log {
        row.add_css_class("log-row");
    }

    if !is_log {
        if let Some(lead) = build_row_lead(item, connected, blocked, !paired) {
            row.append(&lead);
        }
    }

    let text = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
    text.set_hexpand(true);
    text.set_valign(gtk4::Align::Center);

    let title_line = gtk4::Box::new(gtk4::Orientation::Horizontal, 7);
    title_line.set_valign(gtk4::Align::Center);
    let title = label(&item.title, "ui-row-title");
    if is_log {
        title.set_wrap(true);
        title.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
        title.set_selectable(false);
    } else {
        title.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        title.set_tooltip_text(Some(&item.title));
    }
    title_line.append(&title);

    if connected || item_flag(item, "live_dot") {
        title_line.append(&status_dot(Tone::Active));
    }
    if item_flag(item, "secured") {
        let lock = gtk4::Label::new(Some("󰌾"));
        lock.add_css_class("ui-row-lock");
        title_line.append(&lock);
    }
    text.append(&title_line);

    if !item.subtitle.is_empty() {
        let sub = label(&item.subtitle, "ui-row-sub");
        sub.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        text.append(&sub);
    }

    if let Some(progress) = item.progress {
        let tone = item
            .meta
            .get("tone")
            .map(|t| Tone::from_meta(t))
            .unwrap_or_else(|| Tone::from_badge(item.badge_style));
        let bar = progress_bar(progress, 180, tone);
        bar.set_margin_top(3);
        text.append(&bar);
    }

    if let Some(graph) = &item.graph {
        text.append(&graph_area(graph));
    }

    row.append(&text);

    if let Some(h) = item_key_hints(item) {
        row.append(&h);
    }

    if let Some(op_text) = pending {
        row.append(&pending_pill(op_text));
        return row;
    }

    // Optional control_kind on standard rows (allows any module to attach a switch or value pill)
    match item.meta.get("control_kind").map(String::as_str) {
        Some("switch") => {
            let on = item_flag(item, "on");
            let danger = item.meta.get("tone").is_some_and(|t| t == "danger");
            row.append(&toggle_control(on, danger));
            return row;
        }
        Some("value") => {
            if let Some(b) = item_badge(item) {
                row.append(&b);
            } else if let Some(val) = item.meta.get("value") {
                row.append(&value_pill(val));
            }
            return row;
        }
        _ => {}
    }

    if let Some(level) = item_battery(item) {
        if connected {
            row.append(&battery_gauge(level));
        } else {
            row.append(&battery_pill(level));
        }
    }

    if let Some(bars) = item_rssi_bars(item) {
        row.append(&signal_bars(bars, 4, false, Tone::Accent));
    }

    if let Some(b) = item_badge(item) {
        row.append(&b);
    }

    row
}

/// Interactive setting / toggle / stepped value row (`role = "control"`).
pub fn control_row(item: &ModuleItem) -> gtk4::Box {
    let row = standard_row(item);
    row.add_css_class("ui-control");
    row
}

/// Copyable `icon  key  value  [↵ copy]` detail row (`role = "detail"`).
pub fn detail_row(item: &ModuleItem) -> gtk4::Box {
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 14);
    row.add_css_class("ui-row");
    row.add_css_class("ui-detail");

    if !item.icon.is_empty() {
        let icon = gtk4::Label::new(Some(&item.icon));
        icon.add_css_class("ui-detail-icon");
        icon.set_size_request(36, 36);
        icon.set_valign(gtk4::Align::Center);
        icon.set_halign(gtk4::Align::Center);
        row.append(&icon);
    }

    let key = label(&item.subtitle, "ui-detail-key");
    let width_chars = item
        .meta
        .get("key_width")
        .and_then(|w| w.parse::<i32>().ok())
        .unwrap_or(20);
    key.set_width_chars(width_chars);
    key.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    row.append(&key);

    let val = label(&item.title, "ui-detail-value");
    val.set_hexpand(true);
    val.set_ellipsize(gtk4::pango::EllipsizeMode::Middle);
    val.set_tooltip_text(Some(&item.title));
    row.append(&val);

    if let Some(h) = item_key_hints(item) {
        row.append(&h);
    }
    if let Some(b) = item_badge(item) {
        row.append(&b);
    }
    row
}

/// Builds the appropriate list-item row widget based on `item_role(item)`.
pub fn row_widget(item: &ModuleItem) -> gtk4::Box {
    match item_role(item) {
        "control" => control_row(item),
        "detail" => detail_row(item),
        _ => standard_row(item),
    }
}

// ---------------------------------------------------------------- unified card-view builder

/// Result of [`build_card_view`]: top-level widgets to append to the overlay, plus per-item
/// widget handles for keyboard selection highlighting and relative line-number updates.
pub struct CardViewBody {
    pub blocks: Vec<gtk4::Widget>,
    pub item_widgets: Vec<gtk4::Widget>,
    pub line_numbers: Vec<gtk4::Label>,
}

fn attach_list_widget(
    w: &gtk4::Box,
    pos: usize,
    selected: usize,
    on_click: &Rc<dyn Fn(usize)>,
    item_widgets: &mut Vec<gtk4::Widget>,
) {
    if pos == selected {
        w.add_css_class("selected");
    }
    let cb = Rc::clone(on_click);
    clickable(w, move || cb(pos));
    item_widgets.push(w.clone().upcast());
}

/// Builds a complete keyboard-first framed-card body for ANY list module:
///
/// 1. Optional `back` pill from `header` (`role = "back"`)
/// 2. Optional `hero` status card(s) from `header` (`role = "hero"`)
/// 3. Optional `chip` quick-action strip from `header` (`role = "chip"`, placed right after a
///    leading selectable hero card if the first list item is itself a `hero`)
/// 4. Optional `panel` empty/off card from `header` (`role = "panel"`)
/// 5. While filtering: one `"Matches"` framed card
/// 6. Otherwise: consecutive items sharing a `section` (or unsectioned runs) share a framed
///    `.ui-card` separated by `.ui-card-sep` hairlines.
#[allow(clippy::too_many_arguments)]
pub fn build_card_view(
    header: &[ModuleItem],
    items: &[&ModuleItem],
    selected: usize,
    filtering: bool,
    numbered: bool,
    on_click: Rc<dyn Fn(usize)>,
    on_key: Rc<dyn Fn(char)>,
    on_back: Rc<dyn Fn()>,
) -> CardViewBody {
    let mut blocks: Vec<gtk4::Widget> = Vec::new();
    let mut item_widgets: Vec<gtk4::Widget> = Vec::with_capacity(items.len());
    let line_numbers: Vec<gtk4::Label> = if numbered {
        (0..items.len())
            .map(|pos| line_number_gutter(pos, selected))
            .collect()
    } else {
        Vec::new()
    };

    // 1. Sub-page back button
    for item in header.iter().filter(|it| item_role(it) == "back") {
        let back = back_button(&item.title);
        let cb = Rc::clone(&on_back);
        clickable(&back, move || cb());
        blocks.push(back.upcast());
    }

    // 2. Quick-action shortcut chips (held so they can land right below a selectable hero)
    let chips: Vec<&ModuleItem> = header.iter().filter(|it| item_role(it) == "chip").collect();
    let mut chip_strip: Option<gtk4::Widget> =
        (!chips.is_empty()).then(|| action_chip_strip(&chips, &on_key).upcast());

    // 3. Non-selectable header hero card(s)
    let header_hero = header.iter().any(|it| item_role(it) == "hero");
    for item in header.iter().filter(|it| item_role(it) == "hero") {
        blocks.push(hero_card(item, false, None).upcast());
    }

    let list_hero_first = !filtering && items.first().is_some_and(|it| item_role(it) == "hero");
    if header_hero || !list_hero_first {
        blocks.extend(chip_strip.take());
    }

    // 4. Empty / off-state panel(s)
    for item in header.iter().filter(|it| item_role(it) == "panel") {
        blocks.push(empty_panel(item, &on_key).upcast());
    }

    if items.is_empty() {
        return CardViewBody {
            blocks,
            item_widgets,
            line_numbers,
        };
    }

    // 5. Filtered flat card
    if filtering {
        let (card, body) =
            section_card(Some("Matches"), Some("󰍉"), None, None, false, Tone::Neutral);
        for (pos, item) in items.iter().enumerate() {
            let w = row_widget(item);
            if let Some(num) = line_numbers.get(pos) {
                w.prepend(num);
            }
            attach_list_widget(&w, pos, selected, &on_click, &mut item_widgets);
            append_card_row(&body, &w);
        }
        blocks.push(card.upcast());
        return CardViewBody {
            blocks,
            item_widgets,
            line_numbers,
        };
    }

    // 6. Sectioned framed cards (with optional selectable hero items)
    let mut pos = 0;
    while pos < items.len() {
        let first = items[pos];
        if item_role(first) == "hero" {
            let hero = hero_card(first, true, line_numbers.get(pos));
            attach_list_widget(&hero, pos, selected, &on_click, &mut item_widgets);
            blocks.push(hero.upcast());
            blocks.extend(chip_strip.take());
            pos += 1;
            continue;
        }

        let sec = item_section(first);
        let run = items[pos..]
            .iter()
            .take_while(|it| item_role(it) != "hero" && item_section(it) == sec)
            .count();

        let custom_icon = first.meta.get("section_icon").map(String::as_str);
        let note = first.meta.get("section_note").map(String::as_str);
        let pulsing = item_flag(first, "section_scanning");
        // Counts are opt-in: a module sets `section_count` only when the number itself tells the
        // user something (e.g. pending updates). Never count the rows a card visibly contains.
        let count = first
            .meta
            .get("section_count")
            .and_then(|n| n.parse::<usize>().ok());
        let tone = first
            .meta
            .get("section_tone")
            .map(|t| Tone::from_meta(t))
            .unwrap_or_else(|| {
                if sec == Some("Connected") || sec == Some("Running") {
                    Tone::Active
                } else {
                    Tone::Neutral
                }
            });

        let (card, body) = section_card(sec, custom_icon, count, note, pulsing, tone);
        for (offset, it) in items[pos..pos + run].iter().enumerate() {
            let w = row_widget(it);
            if let Some(num) = line_numbers.get(pos + offset) {
                w.prepend(num);
            }
            attach_list_widget(&w, pos + offset, selected, &on_click, &mut item_widgets);
            append_card_row(&body, &w);
        }
        blocks.push(card.upcast());
        pos += run;
    }

    CardViewBody {
        blocks,
        item_widgets,
        line_numbers,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_facts_and_keys() {
        assert_eq!(
            format_facts(&[("Power", "On"), ("Connected", "2")]),
            "Power\tOn\nConnected\t2"
        );
        assert_eq!(
            format_keys(&[("↵", "connect"), ("l", "details"), ("d", "forget")]),
            "↵ connect|l details|d forget"
        );
    }

    #[test]
    fn role_resolution_falls_back_cleanly() {
        let generic = ModuleItem::new("a", "A").with_meta("role", "control");
        assert_eq!(item_role(&generic), "control");
        let bt = ModuleItem::new("b", "B").with_meta("bt", "device");
        assert_eq!(item_role(&bt), "device");
        let wifi = ModuleItem::new("c", "C").with_meta("wifi", "detail");
        assert_eq!(item_role(&wifi), "detail");
        let plain = ModuleItem::new("d", "D");
        assert_eq!(item_role(&plain), "row");
    }

    #[test]
    fn builder_helpers_attach_expected_metadata() {
        let sw = switch_item("s1", "Auto lock", "Lock when away", "󰌾", true, "Automatic");
        assert_eq!(item_role(&sw), "control");
        assert_eq!(
            sw.meta.get("control_kind").map(String::as_str),
            Some("switch")
        );
        assert!(item_flag(&sw, "on"));
        assert_eq!(item_section(&sw), Some("Automatic"));

        let val = value_item("v1", "Refresh", "Display Hz", "󰍹", "120 Hz", "Display");
        assert_eq!(
            val.meta.get("control_kind").map(String::as_str),
            Some("value")
        );
        assert_eq!(val.meta.get("value").map(String::as_str), Some("120 Hz"));

        let chip = chip_item("c1", 'r', "Refresh", "Rescan", "󰑐", false);
        assert_eq!(item_role(&chip), "chip");
        assert_eq!(chip.meta.get("key").map(String::as_str), Some("r"));
    }
}
