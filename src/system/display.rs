use crate::system::hyprland::{self, HyprMonitor};
use crate::system::run_cmd;

pub const SCALE_PRESETS: &[f64] = &[1.0, 1.25, 1.33, 1.5, 1.67, 1.75, 2.0, 2.25, 2.5];
pub const BRIGHTNESS_PRESETS: &[u32] = &[10, 25, 50, 75, 100];

pub fn list_monitors() -> Vec<HyprMonitor> {
    hyprland::list_monitors()
}

pub fn format_monitor_rule(
    name: &str,
    mode: &str,
    position: &str,
    scale: f64,
    transform: u8,
) -> String {
    format!("{name},{mode},{position},{scale:.2},transform,{transform}")
}

pub fn set_monitor_scale(mon: &HyprMonitor, scale: f64) -> Result<String, String> {
    let clamped = scale.clamp(0.5, 4.0);
    let mode = format!("{}x{}@{:.2}", mon.width, mon.height, mon.refresh_rate);
    let pos = format!("{}x{}", mon.x, mon.y);
    let rule = format_monitor_rule(&mon.name, &mode, &pos, clamped, mon.transform);
    hyprland::set_monitor_keyword(&rule)?;
    Ok(format!("{} scale → {:.2}x", mon.name, clamped))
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
    Ok(format!("{} rotation → {}", mon.name, transform_label(t)))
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
        "{},preferred,auto,{:.2},mirror,{target}",
        mon.name, mon.scale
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
        "{},preferred,auto-right,{:.2}",
        mon.name,
        mon.scale.max(0.5)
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
    let rule = format!("{},preferred,auto,auto", mon.name);
    hyprland::set_monitor_keyword(&rule)?;
    Ok(format!("Reset {} to preferred auto", mon.name))
}

pub fn toggle_monitor_enabled(mon: &HyprMonitor) -> Result<String, String> {
    if mon.disabled {
        let rule = format!("{},preferred,auto,{:.2}", mon.name, mon.scale.max(1.0));
        hyprland::set_monitor_keyword(&rule)?;
        Ok(format!("Enabled monitor {}", mon.name))
    } else {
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
                "{},preferred,0x0,{:.2}",
                primary.name, primary.scale
            ))?;
            hyprland::set_monitor_keyword(&format!(
                "{},preferred,auto-right,{:.2}",
                secondary.name, secondary.scale
            ))?;
            Ok(format!(
                "Extended {} right of {}",
                secondary.name, primary.name
            ))
        }
        "extend-left" => {
            hyprland::set_monitor_keyword(&format!(
                "{},preferred,0x0,{:.2}",
                primary.name, primary.scale
            ))?;
            hyprland::set_monitor_keyword(&format!(
                "{},preferred,auto-left,{:.2}",
                secondary.name, secondary.scale
            ))?;
            Ok(format!(
                "Extended {} left of {}",
                secondary.name, primary.name
            ))
        }
        "mirror" => {
            hyprland::set_monitor_keyword(&format!(
                "{},preferred,0x0,{:.2}",
                primary.name, primary.scale
            ))?;
            mirror_monitor(secondary, &primary.name)
        }
        "primary-only" => {
            hyprland::set_monitor_keyword(&format!(
                "{},preferred,auto,{:.2}",
                primary.name, primary.scale
            ))?;
            for other in &monitors[1..] {
                hyprland::set_monitor_keyword(&format!("{},disable", other.name))?;
            }
            Ok(format!("Switched to {} only", primary.name))
        }
        "external-only" => {
            hyprland::set_monitor_keyword(&format!(
                "{},preferred,auto,{:.2}",
                secondary.name, secondary.scale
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
