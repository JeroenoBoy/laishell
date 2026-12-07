use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Default)]
pub struct CpuSnapshot {
    pub idle: u64,
    pub total: u64,
}

#[derive(Debug, Clone, Default)]
pub struct MemoryStats {
    pub used_gib: f64,
    pub total_gib: f64,
    pub percent: u8,
}

#[derive(Debug, Clone)]
pub struct BatteryStats {
    pub percent: u8,
    pub status: String,
    pub charging: bool,
}

pub fn read_cpu_snapshot() -> Option<CpuSnapshot> {
    let raw = fs::read_to_string("/proc/stat").ok()?;
    let line = raw.lines().next()?;
    let parts: Vec<u64> = line
        .split_whitespace()
        .skip(1)
        .filter_map(|v| v.parse::<u64>().ok())
        .collect();
    if parts.len() < 4 {
        return None;
    }
    let idle = parts[3] + parts.get(4).copied().unwrap_or(0);
    let total: u64 = parts.iter().sum();
    Some(CpuSnapshot { idle, total })
}

pub fn cpu_usage_percent(prev: &CpuSnapshot, curr: &CpuSnapshot) -> u8 {
    let total_delta = curr.total.saturating_sub(prev.total);
    let idle_delta = curr.idle.saturating_sub(prev.idle);
    if total_delta == 0 {
        return 0;
    }
    let busy = total_delta.saturating_sub(idle_delta);
    ((busy as f64 / total_delta as f64) * 100.0).round() as u8
}

pub fn read_memory_stats() -> Option<MemoryStats> {
    let raw = fs::read_to_string("/proc/meminfo").ok()?;
    let mut total_kb: u64 = 0;
    let mut avail_kb: u64 = 0;

    for line in raw.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            total_kb = rest
                .split_whitespace()
                .next()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
        } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
            avail_kb = rest
                .split_whitespace()
                .next()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
        }
    }

    if total_kb == 0 {
        return None;
    }
    let used_kb = total_kb.saturating_sub(avail_kb);
    let percent = ((used_kb as f64 / total_kb as f64) * 100.0).round() as u8;
    Some(MemoryStats {
        used_gib: used_kb as f64 / (1024.0 * 1024.0),
        total_gib: total_kb as f64 / (1024.0 * 1024.0),
        percent,
    })
}

pub fn is_charging_status(status: &str, ac_online: bool) -> bool {
    matches!(status, "Charging" | "Full") || (status == "Not charging" && ac_online)
}

fn is_ac_mains_online() -> bool {
    let ps_dir = Path::new("/sys/class/power_supply");
    if let Ok(entries) = fs::read_dir(ps_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            let kind = fs::read_to_string(path.join("type")).unwrap_or_default();
            if kind.trim() == "Mains" {
                if let Ok(raw) = fs::read_to_string(path.join("online")) {
                    if raw.trim() == "1" {
                        return true;
                    }
                }
            }
        }
    }
    false
}

pub fn read_battery_stats() -> Option<BatteryStats> {
    let ps_dir = Path::new("/sys/class/power_supply");
    let entries = fs::read_dir(ps_dir).ok()?;
    let ac_online = is_ac_mains_online();
    for entry in entries.flatten() {
        let path = entry.path();
        let kind = fs::read_to_string(path.join("type")).unwrap_or_default();
        if kind.trim() != "Battery" {
            continue;
        }
        let capacity = fs::read_to_string(path.join("capacity"))
            .ok()
            .and_then(|s| s.trim().parse::<u8>().ok())?;
        let status = fs::read_to_string(path.join("status"))
            .unwrap_or_else(|_| "Unknown".to_string())
            .trim()
            .to_string();
        let charging = is_charging_status(&status, ac_online);
        return Some(BatteryStats {
            percent: capacity,
            status,
            charging,
        });
    }
    None
}

/// Checks if AC / Mains power is currently connected.
pub fn is_on_ac_power(preferred_supply: Option<&str>) -> bool {
    let ps_dir = Path::new("/sys/class/power_supply");
    if let Some(name) = preferred_supply {
        let p = ps_dir.join(name).join("online");
        if let Ok(raw) = fs::read_to_string(p) {
            return raw.trim() == "1";
        }
    }

    if is_ac_mains_online() {
        return true;
    }

    // Desktops without a battery are effectively always on AC
    read_battery_stats().is_none()
}

#[derive(Debug, Clone)]
pub struct StorageStats {
    pub used_gib: f64,
    pub total_gib: f64,
    pub percent: u8,
}

/// Reads root (`/`) filesystem usage via `df -P -B1 /`.
pub fn read_storage_stats() -> Option<StorageStats> {
    let out = crate::system::run_cmd("df", &["-P", "-B1", "/"]).ok()?;
    let line = out.lines().nth(1)?;
    let parts: Vec<&str> = line.split_whitespace().collect();
    if parts.len() < 5 {
        return None;
    }
    let total = parts[1].parse::<u64>().ok()?;
    let used = parts[2].parse::<u64>().ok()?;
    if total == 0 {
        return None;
    }
    let percent = ((used as f64 / total as f64) * 100.0).ceil().min(100.0) as u8;
    let gib = 1024.0 * 1024.0 * 1024.0;
    Some(StorageStats {
        used_gib: used as f64 / gib,
        total_gib: total as f64 / gib,
        percent,
    })
}

/// Averages all `/sys/class/thermal/thermal_zone*/temp` readings (matching Quickshell's `cpu_temp.sh`).
pub fn read_cpu_temp_celsius() -> Option<f64> {
    let entries = fs::read_dir("/sys/class/thermal").ok()?;
    let mut sum = 0.0;
    let mut count = 0u32;

    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        if !name_str.starts_with("thermal_zone") {
            continue;
        }
        if let Ok(raw) = fs::read_to_string(entry.path().join("temp")) {
            if let Ok(milli_c) = raw.trim().parse::<f64>() {
                if milli_c > 0.0 {
                    sum += milli_c / 1000.0;
                    count += 1;
                }
            }
        }
    }

    if count == 0 {
        None
    } else {
        Some(sum / count as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_charging_when_ac_connected_not_charging() {
        assert!(is_charging_status("Charging", true));
        assert!(is_charging_status("Full", true));
        assert!(is_charging_status("Not charging", true));
        assert!(!is_charging_status("Not charging", false));
        assert!(!is_charging_status("Discharging", false));
        assert!(!is_charging_status("Discharging", true));
    }
}


