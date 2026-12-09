use crate::system::hyprland::{self, HyprMonitor};
use crate::system::run_cmd;

pub const SCALE_PRESETS: &[f64] = &[1.0, 1.25, 1.33, 1.5, 1.67, 1.75, 2.0, 2.25, 2.5];
pub const BRIGHTNESS_PRESETS: &[u32] = &[10, 25, 50, 75, 100];

/// Parsed entry from Hyprland's `availableModes` (e.g. `"2880x1920@120.00Hz"`).
#[derive(Debug, Clone, PartialEq)]
pub struct MonitorMode {
    pub width: u32,
    pub height: u32,
    pub refresh_hz: f64,
    pub raw: String,
}

/// Snapshot of a monitor for the interactive 2D arrangement stage.
#[derive(Debug, Clone)]
pub struct StageMonitor {
    /// 1-based display badge number (`1`, `2`, …).
    pub index: usize,
    pub name: String,
    pub description: String,
    pub x: f64,
    pub y: f64,
    pub logical_w: f64,
    pub logical_h: f64,
    pub width: u32,
    pub height: u32,
    pub refresh_rate: f64,
    pub scale: f64,
    pub transform: u8,
    pub focused: bool,
    pub disabled: bool,
    pub dpms_on: bool,
    pub mirror_of: Option<String>,
    pub vrr_capable: bool,
    pub hdr: bool,
    pub diagonal_inches: Option<f64>,
}

/// Relative placement side of one monitor against an anchor monitor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Right,
    Below,
    Left,
    Above,
}

impl Side {
    pub const ALL: [Side; 4] = [Side::Right, Side::Below, Side::Left, Side::Above];

    pub fn label(self) -> &'static str {
        match self {
            Side::Right => "Right",
            Side::Below => "Below",
            Side::Left => "Left",
            Side::Above => "Above",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Side::Right => "right",
            Side::Below => "below",
            Side::Left => "left",
            Side::Above => "above",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "right" => Some(Side::Right),
            "below" => Some(Side::Below),
            "left" => Some(Side::Left),
            "above" => Some(Side::Above),
            _ => None,
        }
    }
}

/// Cross-axis alignment when placing a monitor beside/above/below another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Start,
    Center,
    End,
}

impl Align {
    pub fn id(self) -> &'static str {
        match self {
            Align::Start => "start",
            Align::Center => "center",
            Align::End => "end",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "start" => Some(Align::Start),
            "center" => Some(Align::Center),
            "end" => Some(Align::End),
            _ => None,
        }
    }
}

/// Alignment guide line drawn on the arrangement canvas when dragging snaps to an edge/center.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SnapGuide {
    /// `true` = vertical line at `x = coord` spanning `y in [from, to]`;
    /// `false` = horizontal line at `y = coord` spanning `x in [from, to]`.
    pub vertical: bool,
    pub coord: f64,
    pub from: f64,
    pub to: f64,
}

pub fn list_monitors() -> Vec<HyprMonitor> {
    hyprland::list_monitors()
}

/// Formats a Hyprland scale value cleanly while preserving exact fractional ratios like `5/3`
/// (`1.666667`) that Hyprland uses for crisp integer logical sizes.
pub fn format_scale(scale: f64) -> String {
    let clamped = scale.clamp(0.5, 4.0);
    // If it matches a 2-decimal preset closely (e.g. 1.0, 1.25, 1.5), keep it tidy.
    let rounded2 = (clamped * 100.0).round() / 100.0;
    if (clamped - rounded2).abs() < 0.0005 {
        let s = format!("{rounded2:.2}");
        return s
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string();
    }
    let s = format!("{clamped:.6}");
    s.trim_end_matches('0')
        .trim_end_matches('.')
        .to_string()
}

/// Friendly display label for a scale value (`1.6666666` → `"1.67"`, `1.0` → `"1"`).
pub fn format_scale_label(scale: f64) -> String {
    let s = format!("{scale:.2}");
    s.trim_end_matches('0')
        .trim_end_matches('.')
        .to_string()
}

pub fn format_monitor_rule(
    name: &str,
    mode: &str,
    position: &str,
    scale: f64,
    transform: u8,
) -> String {
    let scale_str = format_scale(scale);
    format!("{name},{mode},{position},{scale_str},transform,{transform}")
}

pub fn parse_mode(raw: &str) -> Option<MonitorMode> {
    let trimmed = raw.trim();
    let (res, rate_part) = trimmed.split_once('@')?;
    let (w_str, h_str) = res.split_once('x')?;
    let width = w_str.trim().parse::<u32>().ok()?;
    let height = h_str.trim().parse::<u32>().ok()?;
    let refresh_hz = rate_part
        .trim()
        .trim_end_matches("Hz")
        .trim()
        .parse::<f64>()
        .ok()?;
    if width == 0 || height == 0 || !refresh_hz.is_finite() || refresh_hz <= 0.0 {
        return None;
    }
    Some(MonitorMode {
        width,
        height,
        refresh_hz,
        raw: trimmed.to_string(),
    })
}

/// Deduplicated resolutions supported by `mon`, largest pixel area first.
pub fn unique_resolutions(mon: &HyprMonitor) -> Vec<(u32, u32)> {
    let mut res: Vec<(u32, u32)> = Vec::new();
    for raw in &mon.available_modes {
        if let Some(m) = parse_mode(raw) {
            if !res.contains(&(m.width, m.height)) {
                res.push((m.width, m.height));
            }
        }
    }
    if res.is_empty() && mon.width > 0 && mon.height > 0 {
        res.push((mon.width, mon.height));
    }
    res.sort_by(|a, b| {
        let area_a = u64::from(a.0) * u64::from(a.1);
        let area_b = u64::from(b.0) * u64::from(b.1);
        area_b.cmp(&area_a).then_with(|| b.0.cmp(&a.0))
    });
    res
}

/// All refresh rates supported by `mon` at `(width, height)`, highest Hz first, deduplicated
/// within 0.5 Hz.
pub fn refresh_rates_for(mon: &HyprMonitor, width: u32, height: u32) -> Vec<MonitorMode> {
    let mut modes: Vec<MonitorMode> = mon
        .available_modes
        .iter()
        .filter_map(|raw| parse_mode(raw))
        .filter(|m| m.width == width && m.height == height)
        .collect();
    modes.sort_by(|a, b| {
        b.refresh_hz
            .partial_cmp(&a.refresh_hz)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut deduped: Vec<MonitorMode> = Vec::new();
    for m in modes {
        if !deduped
            .iter()
            .any(|existing| (existing.refresh_hz - m.refresh_hz).abs() < 0.5)
        {
            deduped.push(m);
        }
    }
    deduped
}

/// Native / preferred resolution of `mon` (the first mode reported by Hyprland, falling back to
/// the largest available resolution).
pub fn native_resolution(mon: &HyprMonitor) -> Option<(u32, u32)> {
    mon.available_modes
        .first()
        .and_then(|raw| parse_mode(raw))
        .map(|m| (m.width, m.height))
        .or_else(|| unique_resolutions(mon).first().copied())
}

/// Clean aspect ratio string (`2880, 1920` → `"3:2"`, `1920, 1080` → `"16:9"`, `3440, 1440` → `"21:9"`).
pub fn aspect_ratio_label(w: u32, h: u32) -> String {
    if w == 0 || h == 0 {
        return String::new();
    }
    let ratio = w as f64 / h as f64;
    const KNOWN: &[(f64, &str)] = &[
        (32.0 / 9.0, "32:9"),
        (43.0 / 18.0, "21:9"),
        (64.0 / 27.0, "21:9"),
        (21.0 / 9.0, "21:9"),
        (16.0 / 9.0, "16:9"),
        (16.0 / 10.0, "16:10"),
        (3.0 / 2.0, "3:2"),
        (4.0 / 3.0, "4:3"),
        (5.0 / 4.0, "5:4"),
        (1.0, "1:1"),
    ];
    for &(r, label) in KNOWN {
        if (ratio - r).abs() < 0.035 {
            return label.to_string();
        }
    }
    fn gcd(mut a: u32, mut b: u32) -> u32 {
        while b != 0 {
            let t = a % b;
            a = b;
            b = t;
        }
        a.max(1)
    }
    let g = gcd(w, h);
    format!("{}:{}", w / g, h / g)
}

pub fn set_monitor_scale(mon: &HyprMonitor, scale: f64) -> Result<String, String> {
    let clamped = scale.clamp(0.5, 4.0);
    let mode = format!("{}x{}@{:.2}", mon.width, mon.height, mon.refresh_rate);
    let pos = format!("{}x{}", mon.x, mon.y);
    let rule = format_monitor_rule(&mon.name, &mode, &pos, clamped, mon.transform);
    hyprland::set_monitor_keyword(&rule)?;
    Ok(format!("{} scale → {}×", mon.name, format_scale_label(clamped)))
}

pub fn set_monitor_scale_auto(mon: &HyprMonitor) -> Result<String, String> {
    let mode = format!("{}x{}@{:.2}", mon.width, mon.height, mon.refresh_rate);
    let pos = format!("{}x{}", mon.x, mon.y);
    let rule = format!("{},{mode},{pos},auto,transform,{}", mon.name, mon.transform);
    hyprland::set_monitor_keyword(&rule)?;
    Ok(format!("{} scale → auto", mon.name))
}

pub fn apply_monitor_scale(mon: &HyprMonitor, delta: i32) -> Result<String, String> {
    let current_idx = SCALE_PRESETS
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            (*a - mon.scale)
                .abs()
                .partial_cmp(&(*b - mon.scale).abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|(i, _)| i)
        .unwrap_or(0);

    let next_idx = if delta >= 0 {
        (current_idx + 1).min(SCALE_PRESETS.len() - 1)
    } else {
        current_idx.saturating_sub(1)
    };
    set_monitor_scale(mon, SCALE_PRESETS[next_idx])
}

pub fn set_monitor_mode(mon: &HyprMonitor, raw_mode: &str) -> Result<String, String> {
    let mode = raw_mode.trim().trim_end_matches("Hz");
    let pos = format!("{}x{}", mon.x, mon.y);
    let rule = format_monitor_rule(&mon.name, mode, &pos, mon.scale, mon.transform);
    hyprland::set_monitor_keyword(&rule)?;
    Ok(format!("{} mode → {raw_mode}", mon.name))
}

/// Switches `mon` to `(width, height)`, automatically choosing the closest refresh rate to its
/// current rate (or the highest rate supported at that resolution).
pub fn set_monitor_resolution(mon: &HyprMonitor, width: u32, height: u32) -> Result<String, String> {
    let rates = refresh_rates_for(mon, width, height);
    let chosen = rates
        .iter()
        .min_by(|a, b| {
            (a.refresh_hz - mon.refresh_rate)
                .abs()
                .partial_cmp(&(b.refresh_hz - mon.refresh_rate).abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .or_else(|| rates.first());
    if let Some(m) = chosen {
        set_monitor_mode(mon, &m.raw)?;
        Ok(format!(
            "{} → {}×{} · {:.0} Hz",
            mon.name, m.width, m.height, m.refresh_hz
        ))
    } else {
        let mode = format!("{width}x{height}@{:.2}", mon.refresh_rate.max(60.0));
        set_monitor_mode(mon, &mode)?;
        Ok(format!("{} → {width}×{height}", mon.name))
    }
}

pub fn cycle_monitor_resolution(mon: &HyprMonitor, delta: i32) -> Result<String, String> {
    let sizes = unique_resolutions(mon);
    if sizes.len() <= 1 {
        return Err(format!("No other resolutions reported for {}", mon.name));
    }
    let cur = sizes
        .iter()
        .position(|&(w, h)| w == mon.width && h == mon.height)
        .unwrap_or(0);
    // `l` (delta > 0) moves toward larger resolution (index 0); `h` moves smaller.
    let next = if delta > 0 {
        if cur == 0 {
            sizes.len() - 1
        } else {
            cur - 1
        }
    } else {
        (cur + 1) % sizes.len()
    };
    let (w, h) = sizes[next];
    set_monitor_resolution(mon, w, h)
}

pub fn cycle_monitor_refresh_rate(mon: &HyprMonitor, delta: i32) -> Result<String, String> {
    let rates = refresh_rates_for(mon, mon.width, mon.height);
    if rates.len() <= 1 {
        return Err(format!(
            "Only one refresh rate available at {}×{}",
            mon.width, mon.height
        ));
    }
    let cur = rates
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            (a.refresh_hz - mon.refresh_rate)
                .abs()
                .partial_cmp(&(b.refresh_hz - mon.refresh_rate).abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|(i, _)| i)
        .unwrap_or(0);
    // `rates` is sorted highest Hz first: `l` (+1) steps UP in Hz (toward index 0).
    let next = if delta > 0 {
        if cur == 0 {
            rates.len() - 1
        } else {
            cur - 1
        }
    } else {
        (cur + 1) % rates.len()
    };
    let m = &rates[next];
    set_monitor_mode(mon, &m.raw)?;
    Ok(format!("{} refresh rate → {:.0} Hz", mon.name, m.refresh_hz))
}

pub fn cycle_monitor_mode(mon: &HyprMonitor, delta: i32) -> Result<String, String> {
    if mon.available_modes.is_empty() {
        return Err(format!("No available modes reported for {}", mon.name));
    }
    let current_prefix = format!("{}x{}@", mon.width, mon.height);
    let current_idx = mon
        .available_modes
        .iter()
        .position(|m| {
            if let Some(rate_str) = m.strip_prefix(&current_prefix) {
                let rate = rate_str
                    .trim_end_matches("Hz")
                    .parse::<f64>()
                    .unwrap_or(0.0);
                (rate - mon.refresh_rate).abs() < 1.0
            } else {
                false
            }
        })
        .unwrap_or(0);

    let len = mon.available_modes.len();
    let next_idx = if delta >= 0 {
        (current_idx + 1) % len
    } else if current_idx == 0 {
        len - 1
    } else {
        current_idx - 1
    };

    let raw_mode = &mon.available_modes[next_idx];
    set_monitor_mode(mon, raw_mode)
}

pub fn is_mode_active(mon: &HyprMonitor, raw_mode: &str) -> bool {
    let current_prefix = format!("{}x{}@", mon.width, mon.height);
    if let Some(rate_str) = raw_mode.strip_prefix(&current_prefix) {
        let rate = rate_str
            .trim_end_matches("Hz")
            .parse::<f64>()
            .unwrap_or(0.0);
        (rate - mon.refresh_rate).abs() < 1.0
    } else {
        false
    }
}

pub fn set_monitor_transform(mon: &HyprMonitor, transform: u8) -> Result<String, String> {
    let t = transform % 8;
    let mode = format!("{}x{}@{:.2}", mon.width, mon.height, mon.refresh_rate);
    let pos = format!("{}x{}", mon.x, mon.y);
    let rule = format_monitor_rule(&mon.name, &mode, &pos, mon.scale, t);
    hyprland::set_monitor_keyword(&rule)?;
    Ok(format!("{} orientation → {}", mon.name, transform_name(t)))
}

pub fn cycle_monitor_transform(mon: &HyprMonitor, delta: i32) -> Result<String, String> {
    let next_transform = if delta >= 0 {
        (mon.transform + 1) % 4
    } else {
        (mon.transform + 3) % 4
    };
    set_monitor_transform(mon, next_transform)
}

pub fn set_monitor_position(mon: &HyprMonitor, position: &str) -> Result<String, String> {
    let mode = format!("{}x{}@{:.2}", mon.width, mon.height, mon.refresh_rate);
    let rule = format_monitor_rule(&mon.name, &mode, position, mon.scale, mon.transform);
    hyprland::set_monitor_keyword(&rule)?;
    Ok(format!("{} position → {position}", mon.name))
}

pub fn mirror_monitor(mon: &HyprMonitor, target: &str) -> Result<String, String> {
    let rule = format!(
        "{},preferred,auto,{},mirror,{target}",
        mon.name,
        format_scale(mon.scale)
    );
    hyprland::set_monitor_keyword(&rule)?;
    Ok(format!("{} mirroring {target}", mon.name))
}

/// Ends mirroring: the screen gets its own picture again, placed to the right of the others.
pub fn stop_mirroring(mon: &HyprMonitor) -> Result<String, String> {
    if !mon.is_mirror() {
        return Err(format!("{} is not mirroring another screen", mon.name));
    }
    let rule = format!(
        "{},preferred,auto-right,{},transform,{}",
        mon.name,
        format_scale(mon.scale.max(0.5)),
        mon.transform
    );
    hyprland::set_monitor_keyword(&rule)?;
    Ok(format!("{} shows its own picture again", mon.name))
}

/// Stops every mirror; errors if no screen is mirroring.
pub fn stop_all_mirroring() -> Result<String, String> {
    let mirrors: Vec<HyprMonitor> = list_monitors()
        .into_iter()
        .filter(|m| m.is_mirror())
        .collect();
    if mirrors.is_empty() {
        return Err("No screen is mirroring".to_string());
    }
    for mon in &mirrors {
        stop_mirroring(mon)?;
    }
    let names: Vec<&str> = mirrors.iter().map(|m| m.name.as_str()).collect();
    Ok(format!("Stopped mirroring on {}", names.join(", ")))
}

pub fn reset_monitor_auto(mon: &HyprMonitor) -> Result<String, String> {
    let rule = format!("{},preferred,auto,auto,transform,0", mon.name);
    hyprland::set_monitor_keyword(&rule)?;
    Ok(format!("Reset {} to preferred auto", mon.name))
}

pub fn toggle_monitor_enabled(mon: &HyprMonitor) -> Result<String, String> {
    if mon.disabled {
        let scale = if mon.scale > 0.1 {
            format_scale(mon.scale)
        } else {
            "auto".to_string()
        };
        let rule = format!("{},preferred,auto,{scale}", mon.name);
        hyprland::set_monitor_keyword(&rule)?;
        Ok(format!("Enabled monitor {}", mon.name))
    } else {
        let enabled_count = list_monitors().iter().filter(|m| !m.disabled).count();
        if enabled_count <= 1 {
            return Err("Can't turn off your only active monitor".to_string());
        }
        let rule = format!("{},disable", mon.name);
        hyprland::set_monitor_keyword(&rule)?;
        Ok(format!("Disabled monitor {}", mon.name))
    }
}

pub fn toggle_monitor_dpms(mon: &HyprMonitor) -> Result<String, String> {
    let next = if mon.dpms_status { "off" } else { "on" };
    hyprland::set_dpms(next, Some(&mon.name))?;
    Ok(format!("{} DPMS → {next}", mon.name))
}

pub fn set_dpms_command(state: &str, monitor: Option<&str>) -> Result<String, String> {
    let normalized = match state.to_lowercase().as_str() {
        "on" | "1" | "true" => "on",
        "off" | "0" | "false" => "off",
        "toggle" => "toggle",
        _ => return Err("Expected dpms state: on, off, or toggle".to_string()),
    };
    hyprland::set_dpms(normalized, monitor)?;
    match monitor {
        Some(m) => Ok(format!("{m} DPMS → {normalized}")),
        None => Ok(format!("DPMS → {normalized}")),
    }
}

pub fn get_vrr_mode() -> u8 {
    hyprland::get_misc_vrr()
}

pub fn vrr_label(mode: u8) -> &'static str {
    match mode {
        0 => "Off",
        1 => "Always On",
        2 => "Fullscreen Only",
        _ => "Off",
    }
}

pub fn set_vrr_mode(mode: u8) -> Result<String, String> {
    let clamped = mode.min(2);
    hyprland::set_misc_vrr(clamped)?;
    Ok(format!("Adaptive Sync (VRR) → {}", vrr_label(clamped)))
}

pub fn set_vrr_arg(arg: &str) -> Result<String, String> {
    let mode = match arg.trim().to_lowercase().as_str() {
        "0" | "off" | "false" | "disable" => 0,
        "1" | "on" | "true" | "always" => 1,
        "2" | "fullscreen" | "fs" | "games" => 2,
        _ => return Err("Expected VRR mode: off, on, or fullscreen".to_string()),
    };
    set_vrr_mode(mode)
}

/// Converts Hyprland monitors into stage-ready rectangles for the visual canvas.
pub fn stage_monitors(monitors: &[HyprMonitor]) -> Vec<StageMonitor> {
    monitors
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let (lw, lh) = m.logical_size();
            StageMonitor {
                index: i + 1,
                name: m.name.clone(),
                description: m.friendly_name(),
                x: m.x as f64,
                y: m.y as f64,
                logical_w: lw,
                logical_h: lh,
                width: m.width,
                height: m.height,
                refresh_rate: m.refresh_rate,
                scale: m.scale,
                transform: m.transform,
                focused: m.focused,
                disabled: m.disabled,
                dpms_on: m.dpms_status,
                mirror_of: m.mirror_source_name(monitors),
                vrr_capable: m.is_vrr_capable(),
                hdr: m.is_hdr(),
                diagonal_inches: m.diagonal_inches(),
            }
        })
        .collect()
}

/// Magnetically snaps a moving monitor rectangle against edges and centers of other active
/// monitors, returning `(snapped_x, snapped_y, snap_guides)`.
pub fn snap_monitor_position(
    moving: &StageMonitor,
    target_x: f64,
    target_y: f64,
    others: &[StageMonitor],
    threshold: f64,
) -> (f64, f64, Vec<SnapGuide>) {
    let mw = moving.logical_w;
    let mh = moving.logical_h;

    let mut best_dx: Option<(f64, f64, f64, f64)> = None; // (abs_dist, snapped_x, guide_x, other_span_min/max handled later)
    let mut best_x_guide: Option<SnapGuide> = None;

    let mut best_dy: Option<(f64, f64)> = None;
    let mut best_y_guide: Option<SnapGuide> = None;

    for o in others {
        if o.name == moving.name || o.disabled || o.mirror_of.is_some() {
            continue;
        }
        let ox = o.x;
        let oy = o.y;
        let ow = o.logical_w;
        let oh = o.logical_h;

        // X candidates: (snapped_x, guide_coord)
        let x_candidates = [
            (ox + ow, ox + ow),                 // moving.left -> other.right
            (ox - mw, ox),                      // moving.right -> other.left
            (ox, ox),                           // left edges aligned
            (ox + ow - mw, ox + ow),            // right edges aligned
            (ox + (ow - mw) * 0.5, ox + ow * 0.5), // centers aligned
        ];
        for (cand_x, guide_x) in x_candidates {
            let d = (cand_x - target_x).abs();
            if d <= threshold && best_dx.is_none_or(|(bd, _, _, _)| d < bd) {
                best_dx = Some((d, cand_x, guide_x, oy));
                let y_from = target_y.min(oy);
                let y_to = (target_y + mh).max(oy + oh);
                best_x_guide = Some(SnapGuide {
                    vertical: true,
                    coord: guide_x,
                    from: y_from,
                    to: y_to,
                });
            }
        }

        // Y candidates: (snapped_y, guide_coord)
        let y_candidates = [
            (oy + oh, oy + oh),                 // moving.top -> other.bottom
            (oy - mh, oy),                      // moving.bottom -> other.top
            (oy, oy),                           // top edges aligned
            (oy + oh - mh, oy + oh),            // bottom edges aligned
            (oy + (oh - mh) * 0.5, oy + oh * 0.5), // centers aligned
        ];
        for (cand_y, guide_y) in y_candidates {
            let d = (cand_y - target_y).abs();
            if d <= threshold && best_dy.is_none_or(|(bd, _)| d < bd) {
                best_dy = Some((d, cand_y));
                let x_from = target_x.min(ox);
                let x_to = (target_x + mw).max(ox + ow);
                best_y_guide = Some(SnapGuide {
                    vertical: false,
                    coord: guide_y,
                    from: x_from,
                    to: x_to,
                });
            }
        }
    }

    let snapped_x = best_dx.map_or(target_x, |(_, sx, _, _)| sx);
    let snapped_y = best_dy.map_or(target_y, |(_, sy)| sy);
    let mut guides = Vec::new();
    if let Some(mut gx) = best_x_guide {
        gx.from = gx.from.min(snapped_y);
        gx.to = gx.to.max(snapped_y + mh);
        guides.push(gx);
    }
    if let Some(mut gy) = best_y_guide {
        gy.from = gy.from.min(snapped_x);
        gy.to = gy.to.max(snapped_x + mw);
        guides.push(gy);
    }
    (snapped_x, snapped_y, guides)
}

/// Prevents the moved monitor from overlapping any other monitor (pushing it to the nearest
/// non-overlapping touching edge), then normalizes all coordinates so the bounding box starts at
/// `(0, 0)`. Returns `(name, x, y)` in integer Hyprland coordinates.
pub fn resolve_overlaps_and_normalize(
    rects: &[(String, f64, f64, f64, f64)],
    moved_name: &str,
) -> Vec<(String, i32, i32)> {
    let mut work: Vec<(String, f64, f64, f64, f64)> = rects.to_vec();
    if let Some(idx) = work.iter().position(|(n, _, _, _, _)| n == moved_name) {
        // Resolve overlap against each other monitor up to a few passes.
        for _ in 0..4 {
            let (_, mx, my, mw, mh) = work[idx];
            let mut pushed = false;
            for (j, (_, ox, oy, ow, oh)) in work.iter().enumerate() {
                if j == idx {
                    continue;
                }
                let overlap_x = (mx + mw).min(ox + ow) - mx.max(*ox);
                let overlap_y = (my + mh).min(oy + oh) - my.max(*oy);
                if overlap_x > 1.0 && overlap_y > 1.0 {
                    // Push out along the smallest separation axis.
                    let push_left = (mx + mw) - *ox;
                    let push_right = (*ox + *ow) - mx;
                    let push_up = (my + mh) - *oy;
                    let push_down = (*oy + *oh) - my;
                    let min_push = push_left
                        .min(push_right)
                        .min(push_up)
                        .min(push_down);
                    if (min_push - push_right).abs() < 0.01 {
                        work[idx].1 = *ox + *ow;
                    } else if (min_push - push_left).abs() < 0.01 {
                        work[idx].1 = *ox - mw;
                    } else if (min_push - push_down).abs() < 0.01 {
                        work[idx].2 = *oy + *oh;
                    } else {
                        work[idx].2 = *oy - mh;
                    }
                    pushed = true;
                    break;
                }
            }
            if !pushed {
                break;
            }
        }
    }

    let min_x = work
        .iter()
        .map(|(_, x, _, _, _)| *x)
        .fold(f64::INFINITY, f64::min);
    let min_y = work
        .iter()
        .map(|(_, _, y, _, _)| *y)
        .fold(f64::INFINITY, f64::min);
    let off_x = if min_x.is_finite() { min_x } else { 0.0 };
    let off_y = if min_y.is_finite() { min_y } else { 0.0 };

    work.into_iter()
        .map(|(name, x, y, _, _)| (name, (x - off_x).round() as i32, (y - off_y).round() as i32))
        .collect()
}

/// Computes normalized `(name, x, y)` positions when placing `mon_name` on `side` of `anchor_name`
/// with cross-axis `align`.
pub fn compute_relative_positions(
    monitors: &[HyprMonitor],
    mon_name: &str,
    anchor_name: &str,
    side: Side,
    align: Align,
) -> Option<Vec<(String, i32, i32)>> {
    let mon = monitors.iter().find(|m| m.name == mon_name)?;
    let anchor = monitors.iter().find(|m| m.name == anchor_name)?;
    let (mw, mh) = mon.logical_size();
    let (aw, ah) = anchor.logical_size();
    let ax = anchor.x as f64;
    let ay = anchor.y as f64;

    let (nx, ny) = match side {
        Side::Right => (
            ax + aw,
            match align {
                Align::Start => ay,
                Align::Center => ay + (ah - mh) * 0.5,
                Align::End => ay + ah - mh,
            },
        ),
        Side::Left => (
            ax - mw,
            match align {
                Align::Start => ay,
                Align::Center => ay + (ah - mh) * 0.5,
                Align::End => ay + ah - mh,
            },
        ),
        Side::Below => (
            match align {
                Align::Start => ax,
                Align::Center => ax + (aw - mw) * 0.5,
                Align::End => ax + aw - mw,
            },
            ay + ah,
        ),
        Side::Above => (
            match align {
                Align::Start => ax,
                Align::Center => ax + (aw - mw) * 0.5,
                Align::End => ax + aw - mw,
            },
            ay - mh,
        ),
    };

    let mut rects: Vec<(String, f64, f64, f64, f64)> = monitors
        .iter()
        .filter(|m| !m.disabled && !m.is_mirror())
        .map(|m| {
            let (w, h) = m.logical_size();
            if m.name == mon_name {
                (m.name.clone(), nx, ny, w, h)
            } else {
                (m.name.clone(), m.x as f64, m.y as f64, w, h)
            }
        })
        .collect();
    if !rects.iter().any(|(n, _, _, _, _)| n == mon_name) {
        rects.push((mon_name.to_string(), nx, ny, mw, mh));
    }

    Some(resolve_overlaps_and_normalize(&rects, mon_name))
}

/// Commits exact `(x, y)` coordinates for monitors whose position changed (preserving each
/// monitor's current mode, exact scale, and transform).
pub fn apply_stage_positions(
    monitors: &[HyprMonitor],
    positions: &[(String, i32, i32)],
) -> Result<String, String> {
    let mut updated = Vec::new();
    for (name, x, y) in positions {
        let Some(mon) = monitors.iter().find(|m| &m.name == name) else {
            continue;
        };
        if mon.disabled {
            continue;
        }
        if mon.x == *x && mon.y == *y && !mon.is_mirror() {
            continue;
        }
        let mode = format!("{}x{}@{:.2}", mon.width, mon.height, mon.refresh_rate);
        let pos = format!("{x}x{y}");
        let rule = format_monitor_rule(&mon.name, &mode, &pos, mon.scale, mon.transform);
        hyprland::set_monitor_keyword(&rule)?;
        updated.push(format!("{} → ({x}, {y})", mon.name));
    }
    if updated.is_empty() {
        Ok("Display arrangement unchanged".to_string())
    } else {
        Ok(format!("Arranged {}", updated.join(", ")))
    }
}

/// Places `mon_name` relative to `anchor_name` on `side` with `align` and commits to Hyprland.
pub fn place_monitor_relative(
    monitors: &[HyprMonitor],
    mon_name: &str,
    anchor_name: &str,
    side: Side,
    align: Align,
) -> Result<String, String> {
    let positions = compute_relative_positions(monitors, mon_name, anchor_name, side, align)
        .ok_or_else(|| format!("Monitor `{mon_name}` or `{anchor_name}` not found"))?;
    apply_stage_positions(monitors, &positions)?;
    Ok(format!(
        "Placed {mon_name} {} of {anchor_name}",
        side.label().to_lowercase()
    ))
}

/// Detects which side `mon` currently sits on relative to `anchor`.
pub fn current_side_relative_to(mon: &HyprMonitor, anchor: &HyprMonitor) -> Side {
    let (mw, mh) = mon.logical_size();
    let (aw, ah) = anchor.logical_size();
    let dx = (mon.x as f64 + mw * 0.5) - (anchor.x as f64 + aw * 0.5);
    let dy = (mon.y as f64 + mh * 0.5) - (anchor.y as f64 + ah * 0.5);
    if dx.abs() >= dy.abs() {
        if dx >= 0.0 {
            Side::Right
        } else {
            Side::Left
        }
    } else if dy >= 0.0 {
        Side::Below
    } else {
        Side::Above
    }
}

/// Quick `h/l` side cycler: moves `mon` around the primary/other enabled monitor.
pub fn cycle_monitor_side(
    monitors: &[HyprMonitor],
    mon_name: &str,
    delta: i32,
) -> Result<String, String> {
    let mon = monitors
        .iter()
        .find(|m| m.name == mon_name)
        .ok_or_else(|| format!("Monitor `{mon_name}` not found"))?;
    let anchor = monitors
        .iter()
        .find(|m| m.name != mon_name && !m.disabled && !m.is_mirror())
        .ok_or_else(|| "Need another active monitor to arrange relative to".to_string())?;
    let cur = current_side_relative_to(mon, anchor);
    let idx = Side::ALL.iter().position(|&s| s == cur).unwrap_or(0);
    let next = if delta >= 0 {
        Side::ALL[(idx + 1) % Side::ALL.len()]
    } else {
        Side::ALL[(idx + Side::ALL.len() - 1) % Side::ALL.len()]
    };
    place_monitor_relative(monitors, mon_name, &anchor.name, next, Align::Start)
}

/// Human-readable description of a monitor's position in the current layout.
pub fn describe_position(mon: &HyprMonitor, monitors: &[HyprMonitor]) -> String {
    if mon.disabled {
        return "Disabled".to_string();
    }
    if let Some(src) = mon.mirror_source_name(monitors) {
        return format!("Mirroring {src}");
    }
    let others: Vec<&HyprMonitor> = monitors
        .iter()
        .filter(|m| m.name != mon.name && !m.disabled && !m.is_mirror())
        .collect();
    if let Some(anchor) = others.first() {
        let side = current_side_relative_to(mon, anchor);
        let prep = match side {
            Side::Right => "Right of",
            Side::Left => "Left of",
            Side::Above => "Above",
            Side::Below => "Below",
        };
        format!("{prep} {} · {}, {}", anchor.name, mon.x, mon.y)
    } else {
        format!("At {}, {}", mon.x, mon.y)
    }
}

/// Short badge label for a monitor's position (`"Right"`, `"Left"`, `"Mirroring"`, etc.).
pub fn short_position_badge(mon: &HyprMonitor, monitors: &[HyprMonitor]) -> String {
    if mon.is_mirror() {
        return "Mirroring".to_string();
    }
    let others: Vec<&HyprMonitor> = monitors
        .iter()
        .filter(|m| m.name != mon.name && !m.disabled && !m.is_mirror())
        .collect();
    if let Some(anchor) = others.first() {
        current_side_relative_to(mon, anchor).label().to_string()
    } else {
        format!("{}, {}", mon.x, mon.y)
    }
}

/// Generates copy-ready Hyprland Lua `hl.monitor({ ... })` rules for all connected displays.
pub fn export_hyprland_config(monitors: &[HyprMonitor]) -> String {
    let mut blocks = Vec::new();
    for m in monitors {
        let mut fields = vec![format!("    output = {},", hyprland::lua_str(&m.name))];
        if m.disabled {
            fields.push("    disabled = true,".to_string());
        } else if let Some(src) = m.mirror_source_name(monitors) {
            fields.push("    mode = \"preferred\",".to_string());
            fields.push("    position = \"auto\",".to_string());
            fields.push(format!(
                "    scale = {},",
                hyprland::lua_str(&format_scale(m.scale))
            ));
            fields.push(format!("    mirror = {},", hyprland::lua_str(&src)));
            if m.transform != 0 {
                fields.push(format!("    transform = {},", m.transform));
            }
        } else {
            let mode = format!("{}x{}@{:.2}", m.width, m.height, m.refresh_rate);
            let pos = format!("{}x{}", m.x, m.y);
            let scale = format_scale(m.scale);
            fields.push(format!("    mode = {},", hyprland::lua_str(&mode)));
            fields.push(format!("    position = {},", hyprland::lua_str(&pos)));
            fields.push(format!("    scale = {},", hyprland::lua_str(&scale)));
            if m.transform != 0 {
                fields.push(format!("    transform = {},", m.transform));
            }
        }
        blocks.push(format!("hl.monitor({{\n{}\n}})", fields.join("\n")));
    }
    blocks.join("\n\n")
}

pub fn apply_multi_monitor_layout(layout: &str) -> Result<String, String> {
    let monitors = list_monitors();
    if monitors.len() < 2 {
        return Err("Multi-monitor layout requires at least 2 displays".to_string());
    }
    let primary = &monitors[0];
    let secondary = &monitors[1];
    match layout {
        "extend-right" => {
            hyprland::set_monitor_keyword(&format!(
                "{},preferred,0x0,{}",
                primary.name,
                format_scale(primary.scale)
            ))?;
            hyprland::set_monitor_keyword(&format!(
                "{},preferred,auto-right,{}",
                secondary.name,
                format_scale(secondary.scale)
            ))?;
            Ok(format!(
                "Extended {} right of {}",
                secondary.name, primary.name
            ))
        }
        "extend-left" => {
            hyprland::set_monitor_keyword(&format!(
                "{},preferred,0x0,{}",
                primary.name,
                format_scale(primary.scale)
            ))?;
            hyprland::set_monitor_keyword(&format!(
                "{},preferred,auto-left,{}",
                secondary.name,
                format_scale(secondary.scale)
            ))?;
            Ok(format!(
                "Extended {} left of {}",
                secondary.name, primary.name
            ))
        }
        "mirror" => {
            hyprland::set_monitor_keyword(&format!(
                "{},preferred,0x0,{}",
                primary.name,
                format_scale(primary.scale)
            ))?;
            mirror_monitor(secondary, &primary.name)
        }
        "primary-only" => {
            hyprland::set_monitor_keyword(&format!(
                "{},preferred,auto,{}",
                primary.name,
                format_scale(primary.scale)
            ))?;
            for other in &monitors[1..] {
                hyprland::set_monitor_keyword(&format!("{},disable", other.name))?;
            }
            Ok(format!("Switched to {} only", primary.name))
        }
        "external-only" => {
            hyprland::set_monitor_keyword(&format!(
                "{},preferred,auto,{}",
                secondary.name,
                format_scale(secondary.scale)
            ))?;
            hyprland::set_monitor_keyword(&format!("{},disable", primary.name))?;
            Ok(format!("Switched to {} only", secondary.name))
        }
        _ => Err(format!("Unknown layout `{layout}`")),
    }
}

pub fn transform_label(t: u8) -> &'static str {
    match t {
        0 => "0°",
        1 => "90°",
        2 => "180°",
        3 => "270°",
        4 => "Flipped 0°",
        5 => "Flipped 90°",
        6 => "Flipped 180°",
        7 => "Flipped 270°",
        _ => "Flipped",
    }
}

pub fn transform_name(t: u8) -> &'static str {
    match t {
        0 => "Landscape (0°)",
        1 => "Portrait (90°)",
        2 => "Landscape flipped (180°)",
        3 => "Portrait flipped (270°)",
        4 => "Mirrored landscape (0°)",
        5 => "Mirrored portrait (90°)",
        6 => "Mirrored landscape (180°)",
        7 => "Mirrored portrait (270°)",
        _ => "Rotated",
    }
}

pub fn get_brightness_pct() -> Option<u32> {
    let curr = run_cmd("brightnessctl", &["get"])
        .ok()?
        .trim()
        .parse::<f64>()
        .ok()?;
    let max = run_cmd("brightnessctl", &["max"])
        .ok()?
        .trim()
        .parse::<f64>()
        .ok()?;
    if max <= 0.0 {
        return None;
    }
    Some(((curr / max) * 100.0).round() as u32)
}

pub fn set_brightness_pct(pct: u32) -> Result<String, String> {
    let clamped = pct.clamp(1, 100);
    let arg = format!("{clamped}%");
    run_cmd("brightnessctl", &["set", &arg])?;
    let now = get_brightness_pct().unwrap_or(clamped);
    Ok(format!("Brightness → {now}%"))
}

pub fn adjust_brightness(delta_pct: i32) -> Result<String, String> {
    let arg = if delta_pct >= 0 {
        format!("+{}%", delta_pct)
    } else {
        format!("{}%-", delta_pct.unsigned_abs())
    };
    run_cmd("brightnessctl", &["set", &arg])?;
    let now = get_brightness_pct().unwrap_or(0);
    Ok(format!("Brightness → {now}%"))
}

pub fn set_brightness_arg(arg: &str) -> Result<String, String> {
    let trimmed = arg.trim();
    if let Some(rest) = trimmed.strip_prefix('+') {
        let delta = rest
            .trim_end_matches('%')
            .parse::<i32>()
            .map_err(|_| "Invalid brightness delta".to_string())?;
        adjust_brightness(delta)
    } else if let Some(rest) = trimmed.strip_prefix('-') {
        let delta = rest
            .trim_end_matches('%')
            .parse::<i32>()
            .map_err(|_| "Invalid brightness delta".to_string())?;
        adjust_brightness(-delta)
    } else {
        let pct = trimmed
            .trim_end_matches('%')
            .parse::<u32>()
            .map_err(|_| "Invalid brightness percentage (1-100)".to_string())?;
        set_brightness_pct(pct)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_mon(
        id: i32,
        name: &str,
        w: u32,
        h: u32,
        hz: f64,
        x: i32,
        y: i32,
        scale: f64,
        transform: u8,
    ) -> HyprMonitor {
        serde_json::from_value(serde_json::json!({
            "id": id,
            "name": name,
            "description": format!("Monitor {name}"),
            "width": w,
            "height": h,
            "refreshRate": hz,
            "x": x,
            "y": y,
            "scale": scale,
            "transform": transform,
            "availableModes": [
                "2880x1920@120.00Hz",
                "2880x1920@60.00Hz",
                "1920x1080@120.00Hz",
                "1920x1080@60.00Hz"
            ]
        }))
        .unwrap()
    }

    #[test]
    fn mode_parsing_and_grouping_works() {
        let m = parse_mode("2880x1920@120.00Hz").unwrap();
        assert_eq!((m.width, m.height), (2880, 1920));
        assert!((m.refresh_hz - 120.0).abs() < 0.01);

        let mon = mk_mon(0, "eDP-1", 2880, 1920, 60.0, 0, 0, 1.6666666, 0);
        assert_eq!(unique_resolutions(&mon), vec![(2880, 1920), (1920, 1080)]);
        let rates = refresh_rates_for(&mon, 2880, 1920);
        assert_eq!(rates.len(), 2);
        assert!((rates[0].refresh_hz - 120.0).abs() < 0.1);
        assert!((rates[1].refresh_hz - 60.0).abs() < 0.1);
    }

    #[test]
    fn aspect_ratios_are_clean() {
        assert_eq!(aspect_ratio_label(2880, 1920), "3:2");
        assert_eq!(aspect_ratio_label(1920, 1080), "16:9");
        assert_eq!(aspect_ratio_label(2560, 1600), "16:10");
        assert_eq!(aspect_ratio_label(3440, 1440), "21:9");
        assert_eq!(aspect_ratio_label(1024, 768), "4:3");
    }

    #[test]
    fn scale_formatting_preserves_fractional_ratios() {
        assert_eq!(format_scale(1.0), "1");
        assert_eq!(format_scale(1.25), "1.25");
        assert_eq!(format_scale(1.5), "1.5");
        assert_eq!(format_scale(1.6666666), "1.666667");
        assert_eq!(format_scale_label(1.6666666), "1.67");
    }

    #[test]
    fn logical_size_handles_rotation_and_scale() {
        let landscape = mk_mon(0, "eDP-1", 2880, 1920, 60.0, 0, 0, 1.5, 0);
        assert_eq!(landscape.logical_size(), (1920.0, 1280.0));
        let portrait = mk_mon(1, "DP-1", 2560, 1440, 144.0, 1920, 0, 1.0, 1);
        assert_eq!(portrait.logical_size(), (1440.0, 2560.0));
    }

    #[test]
    fn magnetic_snapping_snaps_to_neighbor_edges() {
        let a = mk_mon(0, "eDP-1", 1920, 1080, 60.0, 0, 0, 1.0, 0);
        let b = mk_mon(1, "DP-1", 2560, 1440, 144.0, 1920, 0, 1.0, 0);
        let stages = stage_monitors(&[a, b]);
        let (sx, sy, guides) = snap_monitor_position(&stages[1], 1932.0, 10.0, &stages, 28.0);
        assert!((sx - 1920.0).abs() < 0.01);
        assert!((sy - 0.0).abs() < 0.01);
        assert_eq!(guides.len(), 2);
    }

    #[test]
    fn relative_placement_normalizes_origin_to_zero() {
        let a = mk_mon(0, "eDP-1", 1920, 1080, 60.0, 0, 0, 1.0, 0);
        let b = mk_mon(1, "DP-1", 2560, 1440, 144.0, 1920, 0, 1.0, 0);
        let pos = compute_relative_positions(&[a, b], "DP-1", "eDP-1", Side::Left, Align::End)
            .unwrap();
        // DP-1 is 2560x1440 to the left of eDP-1 (1920x1080), bottom-aligned:
        // Before normalization: DP-1 at (-2560, -360), eDP-1 at (0, 0).
        // After normalization: DP-1 at (0, 0), eDP-1 at (2560, 360).
        let dp = pos.iter().find(|p| p.0 == "DP-1").unwrap();
        let edp = pos.iter().find(|p| p.0 == "eDP-1").unwrap();
        assert_eq!((dp.1, dp.2), (0, 0));
        assert_eq!((edp.1, edp.2), (2560, 360));
    }

    #[test]
    fn export_hyprland_config_formats_rules() {
        let a = mk_mon(0, "eDP-1", 2880, 1920, 120.0, 0, 0, 1.5, 0);
        let b = mk_mon(1, "DP-1", 2560, 1440, 144.0, 1920, 0, 1.0, 1);
        let mut c = mk_mon(2, "HDMI-A-1", 1920, 1080, 60.0, 0, 0, 1.0, 0);
        c.mirror_of = "0".to_string();
        let mut d = mk_mon(3, "DP-2", 1920, 1080, 60.0, 0, 0, 1.0, 0);
        d.disabled = true;

        let cfg = export_hyprland_config(&[a, b, c, d]);
        let expected = "\
hl.monitor({
    output = \"eDP-1\",
    mode = \"2880x1920@120.00\",
    position = \"0x0\",
    scale = \"1.5\",
})

hl.monitor({
    output = \"DP-1\",
    mode = \"2560x1440@144.00\",
    position = \"1920x0\",
    scale = \"1\",
    transform = 1,
})

hl.monitor({
    output = \"HDMI-A-1\",
    mode = \"preferred\",
    position = \"auto\",
    scale = \"1\",
    mirror = \"eDP-1\",
})

hl.monitor({
    output = \"DP-2\",
    disabled = true,
})";
        assert_eq!(cfg, expected);
    }
}
