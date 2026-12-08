use crate::system::run_cmd;
use std::collections::HashSet;

#[derive(Debug, Clone)]
pub struct BluetoothDevice {
    pub mac: String,
    pub name: String,
    pub paired: bool,
    pub connected: bool,
    pub trusted: bool,
    pub battery: Option<u8>,
    pub icon_kind: String,
}

impl BluetoothDevice {
    pub fn icon(&self) -> &'static str {
        match self.icon_kind.as_str() {
            "audio-headset" | "audio-headphones" => "󰋋",
            "audio-card" | "audio-speakers" => "󰓃",
            "input-keyboard" => "󰌌",
            "input-mouse" => "󰍽",
            "input-gaming" => "󰊗",
            "phone" => "󰏲",
            _ if self.connected => "󰂱",
            _ => "󰂯",
        }
    }

    /// Plain-language device type from BlueZ's `Icon:` property.
    pub fn kind_label(&self) -> &'static str {
        match self.icon_kind.as_str() {
            "audio-headset" => "Headset",
            "audio-headphones" => "Headphones",
            "audio-card" | "audio-speakers" => "Speaker",
            "input-keyboard" => "Keyboard",
            "input-mouse" => "Mouse",
            "input-tablet" => "Tablet",
            "input-gaming" => "Game controller",
            "phone" => "Phone",
            "computer" => "Computer",
            "camera-video" | "camera-photo" => "Camera",
            "printer" => "Printer",
            _ => "Device",
        }
    }

    /// BlueZ falls back to the address (`AA-BB-CC-…`) when a device has no name.
    pub fn has_name(&self) -> bool {
        let normalized = self.name.replace('-', ":");
        !self.name.is_empty() && !normalized.eq_ignore_ascii_case(&self.mac)
    }

    /// Name shown in the UI; unnamed devices get a readable label instead of their address.
    pub fn display_name(&self) -> String {
        if self.has_name() {
            self.name.clone()
        } else {
            format!("Unnamed {}", self.kind_label().to_lowercase())
        }
    }
}

pub fn adapter_powered() -> bool {
    run_cmd("bluetoothctl", &["show"])
        .map(|s| {
            s.lines()
                .any(|l| l.trim().eq_ignore_ascii_case("Powered: yes"))
        })
        .unwrap_or(false)
}

pub fn set_powered(on: bool) -> Result<String, String> {
    let val = if on { "on" } else { "off" };
    run_cmd("bluetoothctl", &["power", val])?;
    Ok(format!("Bluetooth turned {val}"))
}

pub fn list_devices() -> Vec<BluetoothDevice> {
    let Ok(all_out) = run_cmd("bluetoothctl", &["devices"]) else {
        return Vec::new();
    };
    let connected_macs: HashSet<String> = run_cmd("bluetoothctl", &["devices", "Connected"])
        .unwrap_or_default()
        .lines()
        .filter_map(parse_device_line)
        .map(|(mac, _)| mac)
        .collect();
    let paired_macs: HashSet<String> = run_cmd("bluetoothctl", &["devices", "Paired"])
        .unwrap_or_default()
        .lines()
        .filter_map(parse_device_line)
        .map(|(mac, _)| mac)
        .collect();

    let mut devices = Vec::new();
    for line in all_out.lines() {
        let Some((mac, name)) = parse_device_line(line) else {
            continue;
        };
        let connected = connected_macs.contains(&mac);
        let paired = paired_macs.contains(&mac);
        let mut trusted = false;
        let mut battery = None;
        let mut icon_kind = String::new();

        if let Ok(info) = run_cmd("bluetoothctl", &["info", &mac]) {
            for info_line in info.lines() {
                let t = info_line.trim();
                if let Some(v) = t.strip_prefix("Trusted:") {
                    trusted = v.trim().eq_ignore_ascii_case("yes");
                } else if let Some(v) = t.strip_prefix("Icon:") {
                    icon_kind = v.trim().to_string();
                } else if let Some(v) = t.strip_prefix("Battery Percentage:") {
                    // Format: "0x64 (100)"
                    if let Some(start) = v.find('(') {
                        if let Some(end) = v[start + 1..].find(')') {
                            battery = v[start + 1..start + 1 + end].trim().parse::<u8>().ok();
                        }
                    }
                }
            }
        }

        devices.push(BluetoothDevice {
            mac,
            name,
            paired,
            connected,
            trusted,
            battery,
            icon_kind,
        });
    }

    devices.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then_with(|| b.paired.cmp(&a.paired))
            // Named devices before anonymous ones that only report an address
            .then_with(|| b.has_name().cmp(&a.has_name()))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    devices
}

pub fn connect(mac: &str, paired: bool) -> Result<String, String> {
    if !paired {
        let _ = run_cmd("bluetoothctl", &["pair", mac]);
        let _ = run_cmd("bluetoothctl", &["trust", mac]);
    }
    run_cmd("bluetoothctl", &["connect", mac])?;
    Ok(format!("Connected {mac}"))
}

pub fn disconnect(mac: &str) -> Result<String, String> {
    run_cmd("bluetoothctl", &["disconnect", mac])?;
    Ok(format!("Disconnected {mac}"))
}

pub fn remove(mac: &str) -> Result<String, String> {
    run_cmd("bluetoothctl", &["remove", mac])?;
    Ok(format!("Removed {mac}"))
}

pub fn scan_brief() -> Result<String, String> {
    // Runs a short 4-second discovery scan in the background so UI doesn't freeze
    std::thread::spawn(|| {
        let _ = run_cmd("bluetoothctl", &["--timeout", "5", "scan", "on"]);
    });
    Ok("Searching for 5 seconds… press r again to see new devices".to_string())
}

pub fn summary() -> (String, String) {
    if !adapter_powered() {
        return ("󰂲".to_string(), "Off".to_string());
    }
    let connected = run_cmd("bluetoothctl", &["devices", "Connected"])
        .unwrap_or_default()
        .lines()
        .filter_map(parse_device_line)
        .collect::<Vec<_>>();

    match connected.len() {
        0 => ("󰂯".to_string(), "On".to_string()),
        1 => ("󰂱".to_string(), connected[0].1.clone()),
        n => ("󰂱".to_string(), format!("{n} devices")),
    }
}

fn parse_device_line(line: &str) -> Option<(String, String)> {
    let rest = line.trim().strip_prefix("Device ")?;
    let (mac, name) = rest.split_once(' ')?;
    Some((mac.trim().to_string(), name.trim().to_string()))
}
