use crate::config::ThemePalette;
use crate::system::display::{self, SnapGuide, StageMonitor};
use crate::system::hyprland::HyprMonitor;
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

#[derive(Clone, Copy)]
struct Rgb(f64, f64, f64);

impl Rgb {
    fn from_hex(hex: &str) -> Self {
        let h = hex.trim().trim_start_matches('#');
        let part = |i: usize| {
            h.get(i..i + 2)
                .and_then(|s| u8::from_str_radix(s, 16).ok())
                .map_or(0.0, |v| f64::from(v) / 255.0)
        };
        Self(part(0), part(2), part(4))
    }

    fn set(self, cr: &gtk4::cairo::Context, alpha: f64) {
        cr.set_source_rgba(self.0, self.1, self.2, alpha);
    }
}

#[derive(Clone, Copy)]
struct StageColors {
    bg: Rgb,
    bg_alt: Rgb,
    surface: Rgb,
    border: Rgb,
    fg: Rgb,
    fg_muted: Rgb,
    accent: Rgb,
    accent2: Rgb,
    success: Rgb,
    warning: Rgb,
    danger: Rgb,
}

impl StageColors {
    fn from_palette(p: &ThemePalette) -> Self {
        Self {
            bg: Rgb::from_hex(&p.bg),
            bg_alt: Rgb::from_hex(&p.bg_alt),
            surface: Rgb::from_hex(&p.surface),
            border: Rgb::from_hex(&p.border),
            fg: Rgb::from_hex(&p.fg),
            fg_muted: Rgb::from_hex(&p.fg_muted),
            accent: Rgb::from_hex(&p.accent),
            accent2: Rgb::from_hex(&p.accent2),
            success: Rgb::from_hex(&p.success),
            warning: Rgb::from_hex(&p.warning),
            danger: Rgb::from_hex(&p.danger),
        }
    }
}

#[derive(Clone)]
struct HitRect {
    name: String,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    draggable: bool,
}

#[derive(Clone, Copy, Default)]
struct Viewport {
    scale: f64,
    offset_x: f64,
    offset_y: f64,
}

impl Viewport {
    fn to_canvas(self, lx: f64, ly: f64) -> (f64, f64) {
        (
            lx * self.scale + self.offset_x,
            ly * self.scale + self.offset_y,
        )
    }
}

#[derive(Clone)]
struct DragState {
    name: String,
    orig_x: f64,
    orig_y: f64,
    cur_x: f64,
    cur_y: f64,
    moved: bool,
    draggable: bool,
    guides: Vec<SnapGuide>,
}

struct StageState {
    monitors: Vec<StageMonitor>,
    selected: String,
    hovered: Option<String>,
    drag: Option<DragState>,
    hit_rects: Vec<HitRect>,
    viewport: Viewport,
}

/// Callbacks connecting the visual Display Stage back into the overlay.
pub struct StageCallbacks {
    pub on_select: Rc<dyn Fn(String)>,
    pub on_commit_positions: Rc<dyn Fn(Vec<(String, i32, i32)>)>,
    pub on_identify: Rc<dyn Fn()>,
}

/// Builds the complete interactive Display Studio header card:
/// - Selected monitor summary + hardware pills + Identify button
/// - Live proportional 2D monitor canvas (click to select, drag with magnetic snapping to arrange)
/// - Monitor switcher pill strip (when 2+ monitors are connected)
pub fn build_display_stage(
    hypr_monitors: &[HyprMonitor],
    selected_name: Option<&str>,
    palette: &ThemePalette,
    callbacks: StageCallbacks,
) -> gtk4::Box {
    let monitors = display::stage_monitors(hypr_monitors);
    let selected = selected_name
        .and_then(|n| {
            monitors
                .iter()
                .find(|m| m.name == n)
                .map(|m| m.name.clone())
        })
        .or_else(|| monitors.iter().find(|m| m.focused).map(|m| m.name.clone()))
        .or_else(|| monitors.first().map(|m| m.name.clone()))
        .unwrap_or_default();

    let card = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    card.add_css_class("display-stage");

    if monitors.is_empty() {
        return card;
    }

    let colors = StageColors::from_palette(palette);
    let multi = monitors.len() >= 2;
    let active_mon = monitors
        .iter()
        .find(|m| m.name == selected)
        .unwrap_or(&monitors[0]);

    // 1. Top header strip: selected monitor specs + live drag coordinate readout + Identify button
    let header = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    header.add_css_class("display-stage-header");

    let num_pill = gtk4::Label::new(Some(&active_mon.index.to_string()));
    num_pill.add_css_class("display-stage-index");
    num_pill.set_valign(gtk4::Align::Center);
    header.append(&num_pill);

    let title_lbl = gtk4::Label::new(Some(&active_mon.description));
    title_lbl.add_css_class("display-stage-title");
    title_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    title_lbl.set_valign(gtk4::Align::Center);
    header.append(&title_lbl);

    if active_mon.description != active_mon.name {
        let conn_lbl = gtk4::Label::new(Some(&active_mon.name));
        conn_lbl.add_css_class("display-stage-connector");
        conn_lbl.set_valign(gtk4::Align::Center);
        header.append(&conn_lbl);
    }

    let pills = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    pills.set_valign(gtk4::Align::Center);
    pills.set_margin_start(4);

    if active_mon.disabled {
        pills.append(&super::components::spec_pill(
            "Disabled",
            super::components::Tone::Danger,
        ));
    } else {
        pills.append(&super::components::spec_pill(
            &format!(
                "{}×{} · {:.0} Hz",
                active_mon.width, active_mon.height, active_mon.refresh_rate
            ),
            super::components::Tone::Neutral,
        ));
        pills.append(&super::components::spec_pill(
            &format!("{}×", display::format_scale_label(active_mon.scale)),
            super::components::Tone::Neutral,
        ));
        if let Some(diag) = active_mon.diagonal_inches {
            pills.append(&super::components::spec_pill(
                &format!("{diag:.1}\""),
                super::components::Tone::Neutral,
            ));
        }
        if active_mon.vrr_capable {
            pills.append(&super::components::spec_pill(
                "VRR",
                super::components::Tone::Accent,
            ));
        }
        if active_mon.hdr {
            pills.append(&super::components::spec_pill(
                "HDR",
                super::components::Tone::Accent,
            ));
        }
        if let Some(src) = &active_mon.mirror_of {
            pills.append(&super::components::spec_pill(
                &format!("⇄ {src}"),
                super::components::Tone::Active,
            ));
        }
    }
    header.append(&pills);

    let spacer = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    header.append(&spacer);

    let default_hint = if multi { "Drag to arrange" } else { "" };
    let status_lbl = gtk4::Label::new(Some(default_hint));
    status_lbl.add_css_class("display-stage-hint");
    status_lbl.set_valign(gtk4::Align::Center);
    status_lbl.set_visible(multi);
    header.append(&status_lbl);

    if multi {
        let identify_btn = gtk4::Button::new();
        identify_btn.add_css_class("display-stage-btn");
        identify_btn.set_has_frame(false);
        identify_btn.set_focusable(false);
        let btn_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
        btn_row.append(&super::components::label("󰋼", "display-stage-btn-icon"));
        btn_row.append(&super::components::label(
            "Identify",
            "display-stage-btn-text",
        ));
        identify_btn.set_child(Some(&btn_row));
        let on_id = Rc::clone(&callbacks.on_identify);
        identify_btn.connect_clicked(move |_| on_id());
        header.append(&identify_btn);
    }

    card.append(&header);

    // 2. Interactive Cairo arrangement canvas
    let area = gtk4::DrawingArea::new();
    area.add_css_class("display-stage-canvas");
    area.set_hexpand(true);
    area.set_content_height(if multi { 164 } else { 124 });

    let state = Rc::new(RefCell::new(StageState {
        monitors: monitors.clone(),
        selected: selected.clone(),
        hovered: None,
        drag: None,
        hit_rects: Vec::new(),
        viewport: Viewport::default(),
    }));

    {
        let state = Rc::clone(&state);
        area.set_draw_func(move |_, cr, w, h| {
            let mut st = state.borrow_mut();
            draw_stage(cr, f64::from(w), f64::from(h), &mut st, colors);
        });
    }

    // Hover tracking for cursor & subtle highlight
    let motion = gtk4::EventControllerMotion::new();
    {
        let state = Rc::clone(&state);
        let area_ref = area.clone();
        motion.connect_motion(move |_, x, y| {
            let mut st = state.borrow_mut();
            if st.drag.is_some() {
                return;
            }
            let hit = hit_test(&st.hit_rects, x, y);
            let next = hit.as_ref().map(|h| h.name.clone());
            if st.hovered != next {
                st.hovered = next;
                let cursor_name = match hit {
                    Some(h) if h.draggable => Some("grab"),
                    Some(_) => Some("pointer"),
                    None => None,
                };
                area_ref.set_cursor_from_name(cursor_name);
                area_ref.queue_draw();
            }
        });
    }
    {
        let state = Rc::clone(&state);
        let area_ref = area.clone();
        motion.connect_leave(move |_| {
            let mut st = state.borrow_mut();
            if st.hovered.take().is_some() {
                area_ref.set_cursor_from_name(None);
                area_ref.queue_draw();
            }
        });
    }
    area.add_controller(motion);

    // Click to select + drag to arrange with magnetic edge snapping
    let drag = gtk4::GestureDrag::new();
    {
        let state = Rc::clone(&state);
        let area_ref = area.clone();
        drag.connect_drag_begin(move |_, x, y| {
            let mut st = state.borrow_mut();
            if let Some(hit) = hit_test(&st.hit_rects, x, y) {
                if let Some(mon) = st.monitors.iter().find(|m| m.name == hit.name).cloned() {
                    st.drag = Some(DragState {
                        name: mon.name,
                        orig_x: mon.x,
                        orig_y: mon.y,
                        cur_x: mon.x,
                        cur_y: mon.y,
                        moved: false,
                        draggable: hit.draggable,
                        guides: Vec::new(),
                    });
                    if hit.draggable {
                        area_ref.set_cursor_from_name(Some("grabbing"));
                    }
                }
            }
        });
    }
    {
        let state = Rc::clone(&state);
        let area_ref = area.clone();
        let status_ref = status_lbl.clone();
        drag.connect_drag_update(move |_, dx, dy| {
            let mut st = state.borrow_mut();
            let scale = st.viewport.scale.max(0.01);
            let Some(d) = st.drag.clone() else {
                return;
            };
            if !d.draggable {
                return;
            }
            if !d.moved && (dx * dx + dy * dy).sqrt() < 5.0 {
                return;
            }
            let Some(moving) = st.monitors.iter().find(|m| m.name == d.name).cloned() else {
                return;
            };
            let raw_x = d.orig_x + dx / scale;
            let raw_y = d.orig_y + dy / scale;
            // ~14px in canvas pixels feels pleasantly magnetic without being sticky.
            let snap_threshold = (14.0 / scale).clamp(32.0, 220.0);
            let (sx, sy, guides) =
                display::snap_monitor_position(&moving, raw_x, raw_y, &st.monitors, snap_threshold);
            let label = format!(
                "{} → {}, {}",
                moving.name,
                sx.round() as i32,
                sy.round() as i32
            );
            st.drag = Some(DragState {
                cur_x: sx,
                cur_y: sy,
                moved: true,
                guides,
                ..d
            });
            status_ref.set_text(&label);
            status_ref.add_css_class("active");
            area_ref.queue_draw();
        });
    }
    {
        let state = Rc::clone(&state);
        let area_ref = area.clone();
        let status_ref = status_lbl.clone();
        let on_select = Rc::clone(&callbacks.on_select);
        let on_commit = Rc::clone(&callbacks.on_commit_positions);
        let default_hint = default_hint.to_string();
        drag.connect_drag_end(move |_, _, _| {
            let finished = {
                let mut st = state.borrow_mut();
                st.drag.take()
            };
            area_ref.set_cursor_from_name(None);
            status_ref.remove_css_class("active");
            status_ref.set_text(&default_hint);
            area_ref.queue_draw();

            let Some(d) = finished else {
                return;
            };
            if !d.moved {
                on_select(d.name);
                return;
            }
            let positions = {
                let st = state.borrow();
                let rects: Vec<(String, f64, f64, f64, f64)> = st
                    .monitors
                    .iter()
                    .filter(|m| !m.disabled && m.mirror_of.is_none())
                    .map(|m| {
                        if m.name == d.name {
                            (m.name.clone(), d.cur_x, d.cur_y, m.logical_w, m.logical_h)
                        } else {
                            (m.name.clone(), m.x, m.y, m.logical_w, m.logical_h)
                        }
                    })
                    .collect();
                display::resolve_overlaps_and_normalize(&rects, &d.name)
            };
            on_commit(positions);
        });
    }
    area.add_controller(drag);
    card.append(&area);

    // 3. Bottom monitor switcher strip (shown when 2+ monitors are connected)
    if multi {
        let strip = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        strip.add_css_class("display-stage-tabs");

        for mon in &monitors {
            let pill = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
            pill.add_css_class("display-stage-tab");
            if mon.name == selected {
                pill.add_css_class("selected");
            }
            if mon.disabled {
                pill.add_css_class("disabled");
            }

            let idx_lbl = gtk4::Label::new(Some(&mon.index.to_string()));
            idx_lbl.add_css_class("display-stage-tab-num");
            pill.append(&idx_lbl);

            let name_lbl = gtk4::Label::new(Some(&mon.name));
            name_lbl.add_css_class("display-stage-tab-name");
            pill.append(&name_lbl);

            let detail = if mon.disabled {
                "Off".to_string()
            } else if mon.mirror_of.is_some() {
                "Mirror".to_string()
            } else {
                format!("{}×{}", mon.width, mon.height)
            };
            let det_lbl = gtk4::Label::new(Some(&detail));
            det_lbl.add_css_class("display-stage-tab-meta");
            pill.append(&det_lbl);

            let click = gtk4::GestureClick::new();
            let on_select = Rc::clone(&callbacks.on_select);
            let mon_name = mon.name.clone();
            click.connect_released(move |_, _, _, _| on_select(mon_name.clone()));
            pill.add_controller(click);

            strip.append(&pill);
        }

        let sp = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
        sp.set_hexpand(true);
        strip.append(&sp);

        let key_hint = super::components::key_hints("Tab/S-Tab switch");
        key_hint.add_css_class("shown");
        strip.append(&key_hint);

        card.append(&strip);
    }

    card
}

fn hit_test(rects: &[HitRect], x: f64, y: f64) -> Option<HitRect> {
    rects
        .iter()
        .rev()
        .find(|r| x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h)
        .cloned()
}

fn rounded_rect(cr: &gtk4::cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w * 0.5).min(h * 0.5).max(0.0);
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -std::f64::consts::FRAC_PI_2, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, std::f64::consts::FRAC_PI_2);
    cr.arc(
        x + r,
        y + h - r,
        r,
        std::f64::consts::FRAC_PI_2,
        std::f64::consts::PI,
    );
    cr.arc(
        x + r,
        y + r,
        r,
        std::f64::consts::PI,
        3.0 * std::f64::consts::FRAC_PI_2,
    );
    cr.close_path();
}

fn draw_stage(cr: &gtk4::cairo::Context, w: f64, h: f64, st: &mut StageState, c: StageColors) {
    st.hit_rects.clear();

    // Subtle canvas background + dot grid
    c.bg.set(cr, 0.55);
    rounded_rect(cr, 0.0, 0.0, w, h, 8.0);
    let _ = cr.fill();

    let step = 18.0;
    c.fg_muted.set(cr, 0.14);
    let mut gx = step;
    while gx < w - 4.0 {
        let mut gy = step;
        while gy < h - 4.0 {
            cr.arc(gx, gy, 1.0, 0.0, std::f64::consts::TAU);
            let _ = cr.fill();
            gy += step;
        }
        gx += step;
    }

    let active: Vec<&StageMonitor> = st
        .monitors
        .iter()
        .filter(|m| !m.disabled && m.mirror_of.is_none())
        .collect();
    let mirrors: Vec<&StageMonitor> = st
        .monitors
        .iter()
        .filter(|m| !m.disabled && m.mirror_of.is_some())
        .collect();
    let disabled: Vec<&StageMonitor> = st.monitors.iter().filter(|m| m.disabled).collect();

    let multi_active = active.len() >= 2;

    if !active.is_empty() {
        // Compute logical bounding box (using original positions while dragging so the camera
        // doesn't jitter under the user's cursor!).
        let mut min_x = f64::INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for m in &active {
            min_x = min_x.min(m.x);
            min_y = min_y.min(m.y);
            max_x = max_x.max(m.x + m.logical_w);
            max_y = max_y.max(m.y + m.logical_h);
        }

        let box_w = (max_x - min_x).max(320.0);
        let box_h = (max_y - min_y).max(200.0);
        let pad_x = if multi_active { 44.0 } else { 34.0 };
        let pad_y = if disabled.is_empty() { 16.0 } else { 24.0 };
        let avail_w = (w - pad_x * 2.0).max(80.0);
        let avail_h = (h - pad_y * 2.0 - 6.0).max(48.0);
        let max_scale = if multi_active { 0.14 } else { 0.078 };
        let scale = (avail_w / box_w).min(avail_h / box_h).min(max_scale);

        let drawn_w = box_w * scale;
        let drawn_h = box_h * scale;
        let offset_x = (w - drawn_w) * 0.5 - min_x * scale;
        let offset_y = (h - drawn_h - 6.0) * 0.5 - min_y * scale;
        st.viewport = Viewport {
            scale,
            offset_x,
            offset_y,
        };

        // Draw magnetic snap guides during drag
        if let Some(d) = &st.drag {
            if d.moved {
                c.accent2.set(cr, 0.78);
                cr.set_line_width(1.25);
                cr.set_dash(&[4.0, 4.0], 0.0);
                for g in &d.guides {
                    if g.vertical {
                        let (x, y0) = st.viewport.to_canvas(g.coord, g.from);
                        let (_, y1) = st.viewport.to_canvas(g.coord, g.to);
                        cr.move_to(x, y0 - 8.0);
                        cr.line_to(x, y1 + 8.0);
                    } else {
                        let (x0, y) = st.viewport.to_canvas(g.from, g.coord);
                        let (x1, _) = st.viewport.to_canvas(g.to, g.coord);
                        cr.move_to(x0 - 8.0, y);
                        cr.line_to(x1 + 8.0, y);
                    }
                    let _ = cr.stroke();
                }
                cr.set_dash(&[], 0.0);
            }
        }

        // Draw unselected monitors first, then selected/dragged monitor on top
        let dragged_name = st.drag.as_ref().map(|d| d.name.as_str());
        let mut order: Vec<&StageMonitor> = active.clone();
        order.sort_by_key(|m| {
            let is_drag = dragged_name == Some(m.name.as_str());
            let is_sel = m.name == st.selected;
            (u8::from(is_drag), u8::from(is_sel))
        });

        for m in order {
            let (lx, ly, is_dragging) = match &st.drag {
                Some(d) if d.name == m.name && d.moved => (d.cur_x, d.cur_y, true),
                _ => (m.x, m.y, false),
            };
            let (rx, ry) = st.viewport.to_canvas(lx, ly);
            let rw = (m.logical_w * scale).max(64.0);
            let rh = (m.logical_h * scale).max(46.0);

            // If any monitor mirrors this one, draw a sleek offset backing frame behind it
            let mirrored_by: Vec<&StageMonitor> = mirrors
                .iter()
                .copied()
                .filter(|mm| mm.mirror_of.as_deref() == Some(m.name.as_str()))
                .collect();
            for (k, mm) in mirrored_by.iter().enumerate() {
                let shift = (k as f64 + 1.0) * 9.0;
                let mx = rx + shift;
                let my = ry - shift * 0.65;
                let mm_sel = mm.name == st.selected;
                c.surface.set(cr, if mm_sel { 0.85 } else { 0.55 });
                rounded_rect(cr, mx, my, rw, rh, 8.0);
                let _ = cr.fill();
                if mm_sel {
                    c.accent.set(cr, 0.95);
                    cr.set_line_width(2.0);
                } else {
                    c.success.set(cr, 0.75);
                    cr.set_line_width(1.25);
                }
                rounded_rect(cr, mx, my, rw, rh, 8.0);
                let _ = cr.stroke();
                st.hit_rects.push(HitRect {
                    name: mm.name.clone(),
                    x: mx,
                    y: my,
                    w: rw,
                    h: rh,
                    draggable: false,
                });
            }

            let is_sel = m.name == st.selected || is_dragging;
            let is_hov = st.hovered.as_deref() == Some(m.name.as_str());
            draw_monitor_frame(
                cr,
                rx,
                ry,
                rw,
                rh,
                m,
                is_sel,
                is_hov,
                is_dragging,
                multi_active,
                !mirrored_by.is_empty(),
                c,
            );

            st.hit_rects.push(HitRect {
                name: m.name.clone(),
                x: rx,
                y: ry,
                w: rw,
                h: rh,
                draggable: multi_active,
            });
        }
    }

    // Draw disabled monitors as clickable dimmed pills along the bottom-right corner
    if !disabled.is_empty() {
        let pill_h = 24.0;
        let mut right_x = w - 12.0;
        let py = h - pill_h - 8.0;
        for m in disabled.iter().rev() {
            let label = format!("{} · {} (Off)", m.index, m.name);
            cr.select_font_face(
                "sans-serif",
                gtk4::cairo::FontSlant::Normal,
                gtk4::cairo::FontWeight::Bold,
            );
            cr.set_font_size(11.0);
            let ext = cr.text_extents(&label).ok();
            let pw = ext.map_or(110.0, |e| e.width() + 20.0);
            let px = right_x - pw;
            let is_sel = m.name == st.selected;

            c.bg_alt.set(cr, 0.88);
            rounded_rect(cr, px, py, pw, pill_h, 12.0);
            let _ = cr.fill();

            if is_sel {
                c.accent.set(cr, 0.95);
                cr.set_line_width(1.6);
            } else {
                c.danger.set(cr, 0.55);
                cr.set_line_width(1.0);
            }
            rounded_rect(cr, px, py, pw, pill_h, 12.0);
            let _ = cr.stroke();

            c.fg_muted.set(cr, if is_sel { 1.0 } else { 0.85 });
            cr.move_to(px + 10.0, py + 16.0);
            let _ = cr.show_text(&label);

            st.hit_rects.push(HitRect {
                name: m.name.clone(),
                x: px,
                y: py,
                w: pw,
                h: pill_h,
                draggable: false,
            });
            right_x = px - 8.0;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_monitor_frame(
    cr: &gtk4::cairo::Context,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    m: &StageMonitor,
    selected: bool,
    hovered: bool,
    dragging: bool,
    show_multi_meta: bool,
    has_mirrors: bool,
    c: StageColors,
) {
    // Soft drop shadow
    cr.set_source_rgba(0.0, 0.0, 0.0, if dragging { 0.40 } else { 0.24 });
    rounded_rect(cr, x + 1.0, y + 3.0, w, h, 8.0);
    let _ = cr.fill();

    // Subtle monitor stand bar underneath
    let stand_w = (w * 0.28).clamp(18.0, 48.0);
    let stand_x = x + (w - stand_w) * 0.5;
    if selected {
        c.accent.set(cr, 0.65);
    } else {
        c.border.set(cr, 0.65);
    }
    rounded_rect(cr, stand_x, y + h + 3.0, stand_w, 3.0, 1.5);
    let _ = cr.fill();

    // Monitor fill
    if selected {
        c.bg_alt.set(cr, 0.94);
        rounded_rect(cr, x, y, w, h, 8.0);
        let _ = cr.fill();
        c.accent.set(cr, if dragging { 0.24 } else { 0.16 });
        rounded_rect(cr, x, y, w, h, 8.0);
        let _ = cr.fill();
    } else if hovered {
        c.surface.set(cr, 0.78);
        rounded_rect(cr, x, y, w, h, 8.0);
        let _ = cr.fill();
    } else {
        c.surface.set(cr, 0.54);
        rounded_rect(cr, x, y, w, h, 8.0);
        let _ = cr.fill();
    }

    // Crisp bezel stroke
    if selected {
        c.accent.set(cr, 0.98);
        cr.set_line_width(2.0);
    } else if hovered {
        c.fg_muted.set(cr, 0.75);
        cr.set_line_width(1.4);
    } else {
        c.border.set(cr, 0.9);
        cr.set_line_width(1.2);
    }
    rounded_rect(cr, x + 0.5, y + 0.5, w - 1.0, h - 1.0, 8.0);
    let _ = cr.stroke();

    // Clip inner contents cleanly to the monitor frame
    let _ = cr.save();
    rounded_rect(
        cr,
        x + 2.0,
        y + 2.0,
        (w - 4.0).max(1.0),
        (h - 4.0).max(1.0),
        6.0,
    );
    cr.clip();

    // Top-left index badge (`1`, `2`, …)
    let badge_s = 19.0;
    let bx = x + 7.0;
    let by = y + 7.0;
    if selected {
        c.accent.set(cr, 0.95);
    } else {
        c.bg_alt.set(cr, 0.85);
    }
    rounded_rect(cr, bx, by, badge_s, badge_s, 5.0);
    let _ = cr.fill();

    let num_str = m.index.to_string();
    cr.select_font_face(
        "sans-serif",
        gtk4::cairo::FontSlant::Normal,
        gtk4::cairo::FontWeight::Bold,
    );
    cr.set_font_size(11.5);
    if selected {
        c.bg.set(cr, 1.0);
    } else {
        c.fg.set(cr, 0.9);
    }
    if let Ok(ext) = cr.text_extents(&num_str) {
        cr.move_to(
            bx + (badge_s - ext.width()) * 0.5 - ext.x_bearing(),
            by + (badge_s + ext.height()) * 0.5,
        );
        let _ = cr.show_text(&num_str);
    }

    // Top-right status indicators: focused dot, rotation badge, or mirror tag
    let mut right_edge = x + w - 8.0;
    if m.focused && show_multi_meta {
        c.success.set(cr, 0.95);
        cr.arc(right_edge - 3.5, y + 15.0, 3.5, 0.0, std::f64::consts::TAU);
        let _ = cr.fill();
        right_edge -= 12.0;
    }
    if has_mirrors {
        draw_mini_tag(cr, right_edge, y + 7.0, "⇄", c.success, c.bg);
        right_edge -= 24.0;
    }
    if m.transform != 0 {
        let rot = display::transform_label(m.transform);
        draw_mini_tag(cr, right_edge, y + 7.0, rot, c.warning, c.bg);
    }

    // Centered monitor name + mode + scale
    let show_mode = h >= 64.0 && w >= 92.0;
    let show_extra = h >= 86.0 && w >= 104.0;

    let title_y = if show_extra {
        y + h * 0.50 - 6.0
    } else if show_mode {
        y + h * 0.52 - 3.0
    } else {
        y + h * 0.56
    };

    cr.select_font_face(
        "sans-serif",
        gtk4::cairo::FontSlant::Normal,
        gtk4::cairo::FontWeight::Bold,
    );
    cr.set_font_size(if w < 90.0 { 11.5 } else { 13.5 });
    c.fg.set(cr, if selected { 1.0 } else { 0.92 });
    draw_centered_text(cr, x + w * 0.5, title_y, &m.name);

    if show_mode {
        let mode_str = format!("{}×{} · {:.0}Hz", m.width, m.height, m.refresh_rate);
        cr.select_font_face(
            "sans-serif",
            gtk4::cairo::FontSlant::Normal,
            gtk4::cairo::FontWeight::Normal,
        );
        cr.set_font_size(10.5);
        c.fg_muted.set(cr, 0.92);
        draw_centered_text(cr, x + w * 0.5, title_y + 15.0, &mode_str);
    }

    if show_extra {
        let extra = if show_multi_meta {
            format!(
                "{}× · {}, {}",
                display::format_scale_label(m.scale),
                m.x.round() as i32,
                m.y.round() as i32
            )
        } else {
            format!(
                "{}× · {}×{} logical",
                display::format_scale_label(m.scale),
                m.logical_w.round() as u32,
                m.logical_h.round() as u32
            )
        };
        cr.set_font_size(10.0);
        c.fg_muted.set(cr, 0.72);
        draw_centered_text(cr, x + w * 0.5, title_y + 30.0, &extra);
    }

    let _ = cr.restore();
}

fn draw_mini_tag(
    cr: &gtk4::cairo::Context,
    right_x: f64,
    top_y: f64,
    text: &str,
    bg: Rgb,
    fg: Rgb,
) {
    cr.select_font_face(
        "sans-serif",
        gtk4::cairo::FontSlant::Normal,
        gtk4::cairo::FontWeight::Bold,
    );
    cr.set_font_size(9.5);
    let tw = cr.text_extents(text).map_or(16.0, |e| e.width());
    let pw = tw + 8.0;
    let ph = 16.0;
    bg.set(cr, 0.9);
    rounded_rect(cr, right_x - pw, top_y, pw, ph, 4.0);
    let _ = cr.fill();
    fg.set(cr, 1.0);
    cr.move_to(right_x - pw + 4.0, top_y + 11.5);
    let _ = cr.show_text(text);
}

fn draw_centered_text(cr: &gtk4::cairo::Context, cx: f64, baseline_y: f64, text: &str) {
    if let Ok(ext) = cr.text_extents(text) {
        cr.move_to(cx - ext.width() * 0.5 - ext.x_bearing(), baseline_y);
        let _ = cr.show_text(text);
    }
}

/// Briefly flashes a crisp non-interactive badge (`1  eDP-1  2880 × 1920 · 60 Hz`) on every
/// connected physical monitor so multi-monitor users can instantly tell outputs apart.
pub fn flash_identify_osd(app: &gtk4::Application) -> usize {
    let Some(gdk_display) = gdk::Display::default() else {
        return 0;
    };
    let hypr_monitors = display::list_monitors();
    let gdk_monitors = gdk_display.monitors();
    let mut windows: Vec<gtk4::Window> = Vec::new();

    for i in 0..gdk_monitors.n_items() {
        let Some(obj) = gdk_monitors.item(i) else {
            continue;
        };
        let Ok(gdk_mon) = obj.downcast::<gdk::Monitor>() else {
            continue;
        };
        let connector = gdk_mon
            .connector()
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("Display {}", i + 1));

        let (idx, model, detail) = match hypr_monitors
            .iter()
            .enumerate()
            .find(|(_, m)| m.name == connector)
        {
            Some((pos, m)) => (
                pos + 1,
                m.friendly_name(),
                format!("{} × {} · {:.0} Hz", m.width, m.height, m.refresh_rate),
            ),
            None => {
                let geom = gdk_mon.geometry();
                (
                    i as usize + 1,
                    gdk_mon
                        .model()
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| connector.clone()),
                    format!("{} × {}", geom.width(), geom.height()),
                )
            }
        };

        let win = gtk4::Window::builder()
            .application(app)
            .decorated(false)
            .build();
        win.add_css_class("display-identify-window");
        win.init_layer_shell();
        win.set_monitor(Some(&gdk_mon));
        win.set_namespace(Some("laishell-display-identify"));
        win.set_layer(Layer::Overlay);
        win.set_keyboard_mode(KeyboardMode::None);
        win.set_exclusive_zone(-1);
        win.set_anchor(Edge::Bottom, true);
        win.set_anchor(Edge::Left, true);
        win.set_margin(Edge::Bottom, 48);
        win.set_margin(Edge::Left, 48);
        win.set_can_target(false);

        let card = gtk4::Box::new(gtk4::Orientation::Horizontal, 16);
        card.add_css_class("display-identify-osd");

        let num = gtk4::Label::new(Some(&idx.to_string()));
        num.add_css_class("display-identify-num");
        num.set_valign(gtk4::Align::Center);
        card.append(&num);

        let col = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
        col.set_valign(gtk4::Align::Center);

        let conn_lbl = gtk4::Label::new(Some(&connector));
        conn_lbl.add_css_class("display-identify-name");
        conn_lbl.set_xalign(0.0);
        col.append(&conn_lbl);

        let sub = if model != connector {
            format!("{model} · {detail}")
        } else {
            detail
        };
        let sub_lbl = gtk4::Label::new(Some(&sub));
        sub_lbl.add_css_class("display-identify-sub");
        sub_lbl.set_xalign(0.0);
        col.append(&sub_lbl);

        card.append(&col);
        win.set_child(Some(&card));
        win.present();
        windows.push(win);
    }

    let count = windows.len();
    if count > 0 {
        glib::timeout_add_local_once(Duration::from_millis(2500), move || {
            for w in windows {
                w.close();
            }
        });
    }
    count
}
