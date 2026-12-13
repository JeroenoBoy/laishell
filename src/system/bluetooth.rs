use crate::system::run_cmd;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

/// How long a device discovery scan runs before stopping automatically.
pub const SCAN_SECS: u64 = 12;

static SCANNING: AtomicBool = AtomicBool::new(false);
/// Bumped while a search runs (and when it starts/ends) so the open module reloads live.
static SCAN_GEN: AtomicU64 = AtomicU64::new(0);
/// Monotonic id for the active scan so a cancelled scan thread never clears a newer one.
static SCAN_SEQ: AtomicU64 = AtomicU64::new(0);
/// Active `bluetoothctl --timeout ... scan on` process, if any.
static SCAN_CHILD: Mutex<Option<Child>> = Mutex::new(None);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BluetoothProfile {
    pub name: String,
    pub uuid: String,
}

impl BluetoothProfile {
    /// Short human-readable tag for common user-facing Bluetooth profiles (filters out low-level
    /// GATT/GAP/PnP/Device-Info noise so summaries stay concise).
    pub fn short_tag(&self) -> Option<&'static str> {
        let lower = self.uuid.to_ascii_lowercase();
        let short = lower
            .strip_prefix("0000")
            .and_then(|s| s.strip_suffix("-0000-1000-8000-00805f9b34fb"));
        match short {
            Some("110b") | Some("110d") => Some("A2DP"),
            Some("110a") => Some("Audio Source"),
            Some("110c") | Some("110e") | Some("110f") => Some("AVRCP"),
            Some("111e") | Some("111f") => Some("HFP"),
            Some("1108") | Some("1112") | Some("1131") => Some("HSP"),
            Some("1124") | Some("1812") => Some("HID"),
            Some("180f") => Some("Battery"),
            Some("1101") => Some("SPP"),
            Some("1105") | Some("1106") => Some("OBEX"),
            Some("112e") | Some("112f") => Some("Phonebook"),
            Some("1115") | Some("1116") | Some("1117") => Some("Network"),
            Some("184e") | Some("184f") | Some("1850") | Some("1853") => Some("LE Audio"),
            _ if lower == "03b80e5a-ede8-4b33-a751-6ce34ec4c700" => Some("MIDI"),
            _ => None,
        }
    }

    /// Clean label for the Profiles & Services section on the Device Details page.
    pub fn friendly_name(&self) -> String {
        let lower = self.uuid.to_ascii_lowercase();
        let short = lower
            .strip_prefix("0000")
            .and_then(|s| s.strip_suffix("-0000-1000-8000-00805f9b34fb"));
        let canonical = match short {
            Some("110b") => Some("Audio Sink (A2DP)"),
            Some("110a") => Some("Audio Source (A2DP)"),
            Some("110d") => Some("Advanced Audio Distribution (A2DP)"),
            Some("110c") => Some("A/V Remote Control Target (AVRCP)"),
            Some("110e") => Some("A/V Remote Control (AVRCP)"),
            Some("110f") => Some("A/V Remote Control Controller (AVRCP)"),
            Some("111e") => Some("Handsfree (HFP)"),
            Some("111f") => Some("Handsfree Audio Gateway (HFP)"),
            Some("1108") | Some("1131") => Some("Headset (HSP)"),
            Some("1124") => Some("Human Interface Device (HID)"),
            Some("1812") => Some("HID over GATT (BLE HID)"),
            Some("180f") => Some("Battery Service"),
            Some("1101") => Some("Serial Port (SPP)"),
            Some("1105") => Some("OBEX Object Push"),
            Some("1106") => Some("OBEX File Transfer"),
            Some("112f") => Some("Phonebook Access (PBAP)"),
            Some("1800") => Some("Generic Access Profile (GAP)"),
            Some("1801") => Some("Generic Attribute Profile (GATT)"),
            Some("180a") => Some("Device Information"),
            Some("1200") => Some("Plug & Play Information"),
            _ if lower == "03b80e5a-ede8-4b33-a751-6ce34ec4c700" => Some("Bluetooth LE MIDI"),
            _ => None,
        };
        match canonical {
            Some(label) => label.to_string(),
            None if !self.name.is_empty() => self.name.clone(),
            None => "Unknown service".to_string(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct BluetoothDevice {
    pub mac: String,
    pub name: String,
    pub alias: String,
    pub paired: bool,
    pub bonded: bool,
    pub connected: bool,
    pub trusted: bool,
    pub blocked: bool,
    pub battery: Option<u8>,
    pub rssi: Option<i16>,
    pub icon_kind: String,
    pub class: Option<String>,
    pub address_type: String,
    pub modalias: Option<String>,
    pub profiles: Vec<BluetoothProfile>,
}

impl BluetoothDevice {
    pub fn icon(&self) -> &'static str {
        match self.icon_kind.as_str() {
            "audio-headset" | "audio-headphones" => "󰋋",
            "audio-card" | "audio-speakers" => "󰓃",
            "input-keyboard" => "󰌌",
            "input-mouse" => "󰍽",
            "input-tablet" => "󰓶",
            "input-gaming" => "󰊗",
            "phone" => "󰏲",
            "computer" => "󰌢",
            "camera-video" | "camera-photo" => "󰄀",
            "printer" => "󰐪",
            "watch" => "󰢗",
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
            "watch" => "Watch",
            _ => "Device",
        }
    }

    fn is_address_label(candidate: &str, mac: &str) -> bool {
        let normalized = candidate.replace('-', ":");
        candidate.is_empty() || normalized.eq_ignore_ascii_case(mac)
    }

    /// BlueZ falls back to the address (`AA-BB-CC-…`) when a device has no name.
    pub fn has_name(&self) -> bool {
        !Self::is_address_label(&self.alias, &self.mac)
            || !Self::is_address_label(&self.name, &self.mac)
    }

    /// Name shown in the UI: prefers the user-configured alias, then hardware name, then a
    /// readable fallback instead of a raw MAC address.
    pub fn display_name(&self) -> String {
        if !Self::is_address_label(&self.alias, &self.mac) {
            self.alias.clone()
        } else if !Self::is_address_label(&self.name, &self.mac) {
            self.name.clone()
        } else {
            format!("Unnamed {}", self.kind_label().to_lowercase())
        }
    }

    /// `true` when the user has given the device a custom alias different from its hardware name.
    pub fn has_custom_alias(&self) -> bool {
        !Self::is_address_label(&self.name, &self.mac)
            && !Self::is_address_label(&self.alias, &self.mac)
            && self.alias != self.name
    }

    /// 1..=4 proximity bars derived from RSSI (dBm).
    pub fn rssi_bars(&self) -> Option<u8> {
        let dbm = self.rssi?;
        Some(match dbm {
            -55..=i16::MAX => 4,
            -68..=-56 => 3,
            -80..=-69 => 2,
            _ => 1,
        })
    }

    /// Plain-language proximity label derived from RSSI (dBm).
    pub fn rssi_label(&self) -> Option<&'static str> {
        match self.rssi_bars()? {
            4 => Some("Strong signal"),
            3 => Some("Good signal"),
            2 => Some("Fair signal"),
            _ => Some("Weak signal"),
        }
    }

    /// Concise summary of high-level profiles, e.g. `"A2DP · AVRCP"` or `"HID"`.
    pub fn profile_summary(&self) -> Option<String> {
        let mut tags: Vec<&'static str> = Vec::new();
        for profile in &self.profiles {
            if let Some(tag) = profile.short_tag() {
                if !tags.contains(&tag) {
                    tags.push(tag);
                }
            }
        }
        if tags.is_empty() {
            None
        } else {
            tags.truncate(3);
            Some(tags.join(" · "))
        }
    }
}

/// The active local controller, from `bluetoothctl show`.
#[derive(Debug, Clone, Default)]
pub struct AdapterInfo {
    /// `false` when no adapter answered at all.
    pub present: bool,
    pub address: String,
    pub address_type: String,
    pub name: String,
    pub alias: String,
    pub class: Option<String>,
    pub powered: bool,
    pub discoverable: bool,
    pub discoverable_timeout: Option<u32>,
    pub pairable: bool,
    pub discovering: bool,
    pub modalias: Option<String>,
    pub roles: Vec<String>,
}

impl AdapterInfo {
    pub fn display_name(&self) -> &str {
        if !self.alias.is_empty() {
            &self.alias
        } else if !self.name.is_empty() {
            &self.name
        } else {
            "Bluetooth"
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControllerEntry {
    pub address: String,
    pub name: String,
    pub default: bool,
}

/// Parses `bluetoothctl show` output into an [`AdapterInfo`].
pub fn parse_adapter_info(out: &str) -> AdapterInfo {
    let mut info = AdapterInfo::default();
    let yes = |v: &str| v.trim().eq_ignore_ascii_case("yes");

    for line in out.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("Controller ") {
            info.present = true;
            let mut parts = rest.split_whitespace();
            if let Some(addr) = parts.next() {
                info.address = addr.to_string();
            }
            if let Some(kind) = parts.next() {
                info.address_type = kind.trim_matches(&['(', ')'][..]).to_string();
            }
        } else if let Some(v) = t.strip_prefix("Name:") {
            info.name = v.trim().to_string();
        } else if let Some(v) = t.strip_prefix("Alias:") {
            info.alias = v.trim().to_string();
        } else if let Some(v) = t.strip_prefix("Class:") {
            info.class = v.split_whitespace().next().map(str::to_string);
        } else if let Some(v) = t.strip_prefix("Powered:") {
            info.powered = yes(v);
        } else if let Some(v) = t.strip_prefix("Discoverable:") {
            info.discoverable = yes(v);
        } else if let Some(v) = t.strip_prefix("DiscoverableTimeout:") {
            info.discoverable_timeout = parse_paren_u32(v);
        } else if let Some(v) = t.strip_prefix("Pairable:") {
            info.pairable = yes(v);
        } else if let Some(v) = t.strip_prefix("Discovering:") {
            info.discovering = yes(v);
        } else if let Some(v) = t.strip_prefix("Modalias:") {
            let val = v.trim();
            if !val.is_empty() {
                info.modalias = Some(val.to_string());
            }
        } else if let Some(v) = t.strip_prefix("Roles:") {
            let role = v.trim();
            if !role.is_empty() && !info.roles.iter().any(|r| r == role) {
                info.roles.push(role.to_string());
            }
        }
    }
    info
}

pub fn parse_controllers(out: &str) -> Vec<ControllerEntry> {
    let mut entries = Vec::new();
    for line in out.lines() {
        let Some(rest) = line.trim().strip_prefix("Controller ") else {
            continue;
        };
        let Some((addr, after)) = rest.split_once(' ') else {
            continue;
        };
        let trimmed = after.trim();
        let (name, default) = match trimmed.strip_suffix("[default]") {
            Some(prefix) => (prefix.trim().to_string(), true),
            None => (trimmed.to_string(), false),
        };
        entries.push(ControllerEntry {
            address: addr.trim().to_string(),
            name,
            default,
        });
    }
    entries
}

/// Parses `bluetoothctl info <mac>` output into a [`BluetoothDevice`].
pub fn parse_device_info(mac: &str, fallback_name: &str, out: &str) -> BluetoothDevice {
    let mut dev = BluetoothDevice {
        mac: mac.to_string(),
        name: fallback_name.to_string(),
        alias: fallback_name.to_string(),
        paired: false,
        bonded: false,
        connected: false,
        trusted: false,
        blocked: false,
        battery: None,
        rssi: None,
        icon_kind: String::new(),
        class: None,
        address_type: String::new(),
        modalias: None,
        profiles: Vec::new(),
    };
    let yes = |v: &str| v.trim().eq_ignore_ascii_case("yes");

    for line in out.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("Device ") {
            let mut parts = rest.split_whitespace();
            let _addr = parts.next();
            if let Some(kind) = parts.next() {
                dev.address_type = kind.trim_matches(&['(', ')'][..]).to_string();
            }
        } else if let Some(v) = t.strip_prefix("Name:") {
            let val = v.trim();
            if !val.is_empty() {
                dev.name = val.to_string();
            }
        } else if let Some(v) = t.strip_prefix("Alias:") {
            let val = v.trim();
            if !val.is_empty() {
                dev.alias = val.to_string();
            }
        } else if let Some(v) = t.strip_prefix("Class:") {
            dev.class = v.split_whitespace().next().map(str::to_string);
        } else if let Some(v) = t.strip_prefix("Icon:") {
            dev.icon_kind = v.trim().to_string();
        } else if let Some(v) = t.strip_prefix("Paired:") {
            dev.paired = yes(v);
        } else if let Some(v) = t.strip_prefix("Bonded:") {
            dev.bonded = yes(v);
        } else if let Some(v) = t.strip_prefix("Trusted:") {
            dev.trusted = yes(v);
        } else if let Some(v) = t.strip_prefix("Blocked:") {
            dev.blocked = yes(v);
        } else if let Some(v) = t.strip_prefix("Connected:") {
            dev.connected = yes(v);
        } else if let Some(v) = t.strip_prefix("Battery Percentage:") {
            dev.battery = parse_paren_u32(v).and_then(|n| u8::try_from(n).ok());
        } else if let Some(v) = t.strip_prefix("RSSI:") {
            dev.rssi = parse_paren_i16(v);
        } else if let Some(v) = t.strip_prefix("Modalias:") {
            let val = v.trim();
            if !val.is_empty() {
                dev.modalias = Some(val.to_string());
            }
        } else if let Some(v) = t.strip_prefix("UUID:") {
            if let Some(profile) = parse_uuid_line(v) {
                if !dev
                    .profiles
                    .iter()
                    .any(|p| p.uuid.eq_ignore_ascii_case(&profile.uuid))
                {
                    dev.profiles.push(profile);
                }
            }
        }
    }
    dev
}

fn parse_paren_u32(v: &str) -> Option<u32> {
    if let Some(start) = v.find('(') {
        if let Some(end) = v[start + 1..].find(')') {
            if let Ok(n) = v[start + 1..start + 1 + end].trim().parse::<u32>() {
                return Some(n);
            }
        }
    }
    v.trim().parse::<u32>().ok()
}

fn parse_paren_i16(v: &str) -> Option<i16> {
    if let Some(start) = v.find('(') {
        if let Some(end) = v[start + 1..].find(')') {
            if let Ok(n) = v[start + 1..start + 1 + end].trim().parse::<i16>() {
                return Some(n);
            }
        }
    }
    v.trim().parse::<i16>().ok()
}

fn parse_uuid_line(v: &str) -> Option<BluetoothProfile> {
    let start = v.rfind('(')?;
    let end = v[start + 1..].find(')')?;
    let uuid = v[start + 1..start + 1 + end].trim().to_string();
    if uuid.is_empty() {
        return None;
    }
    let name = v[..start].trim().to_string();
    Some(BluetoothProfile { name, uuid })
}

pub fn adapter_info() -> AdapterInfo {
    let Ok(out) = run_cmd("bluetoothctl", &["show"]) else {
        return AdapterInfo::default();
    };
    parse_adapter_info(&out)
}

pub fn list_controllers() -> Vec<ControllerEntry> {
    run_cmd("bluetoothctl", &["list"])
        .map(|out| parse_controllers(&out))
        .unwrap_or_default()
}

pub fn select_controller(mac: &str) -> Result<String, String> {
    run_cmd("bluetoothctl", &["select", mac])?;
    Ok(format!("Selected controller {mac}"))
}

pub fn adapter_powered() -> bool {
    adapter_info().powered
}

pub fn set_powered(on: bool) -> Result<String, String> {
    if !on {
        stop_scan();
    }
    let val = if on { "on" } else { "off" };
    run_cmd("bluetoothctl", &["power", val])?;
    Ok(format!("Bluetooth turned {val}"))
}

pub fn set_discoverable(on: bool) -> Result<String, String> {
    let val = if on { "on" } else { "off" };
    run_cmd("bluetoothctl", &["discoverable", val])?;
    Ok(if on {
        "Adapter is now discoverable".to_string()
    } else {
        "Adapter hidden from nearby devices".to_string()
    })
}

pub fn set_pairable(on: bool) -> Result<String, String> {
    let val = if on { "on" } else { "off" };
    run_cmd("bluetoothctl", &["pairable", val])?;
    Ok(if on {
        "Adapter is now pairable".to_string()
    } else {
        "Adapter pairing closed".to_string()
    })
}

pub fn set_adapter_alias(alias: &str) -> Result<String, String> {
    let trimmed = alias.trim();
    if trimmed.is_empty() {
        run_cmd("bluetoothctl", &["reset-alias"])?;
        Ok("Adapter name reset to default".to_string())
    } else {
        run_cmd("bluetoothctl", &["system-alias", trimmed])?;
        Ok(format!("Adapter renamed to {trimmed}"))
    }
}

pub fn device_info(mac: &str) -> Option<BluetoothDevice> {
    let out = run_cmd("bluetoothctl", &["info", mac]).ok()?;
    if !out.contains("Device ") {
        return None;
    }
    Some(parse_device_info(mac, mac, &out))
}

pub fn list_devices() -> Vec<BluetoothDevice> {
    let Ok(all_out) = run_cmd("bluetoothctl", &["devices"]) else {
        return Vec::new();
    };
    let entries: Vec<(String, String)> = all_out.lines().filter_map(parse_device_line).collect();
    if entries.is_empty() {
        return Vec::new();
    }

    // Fetch `bluetoothctl info` concurrently in small batches so scanning with 10-20 nearby BLE
    // devices stays snappy instead of multiplying subprocess latency linearly.
    let mut devices: Vec<BluetoothDevice> = if entries.len() <= 2 {
        entries
            .into_iter()
            .map(|(mac, name)| fetch_device(&mac, &name))
            .collect()
    } else {
        let workers = entries.len().min(6);
        let chunk_size = entries.len().div_ceil(workers);
        std::thread::scope(|scope| {
            let handles: Vec<_> = entries
                .chunks(chunk_size)
                .map(|chunk| {
                    scope.spawn(move || {
                        chunk
                            .iter()
                            .map(|(mac, name)| fetch_device(mac, name))
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            handles
                .into_iter()
                .flat_map(|h| h.join().unwrap_or_default())
                .collect()
        })
    };

    devices.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then_with(|| b.paired.cmp(&a.paired))
            .then_with(|| a.blocked.cmp(&b.blocked))
            // Named devices before anonymous ones that only report an address
            .then_with(|| b.has_name().cmp(&a.has_name()))
            // Stronger nearby signal first when both report RSSI
            .then_with(|| b.rssi.cmp(&a.rssi))
            .then_with(|| {
                a.display_name()
                    .to_lowercase()
                    .cmp(&b.display_name().to_lowercase())
            })
    });
    devices
}

fn fetch_device(mac: &str, fallback_name: &str) -> BluetoothDevice {
    match run_cmd("bluetoothctl", &["info", mac]) {
        Ok(info) => parse_device_info(mac, fallback_name, &info),
        Err(_) => BluetoothDevice {
            mac: mac.to_string(),
            name: fallback_name.to_string(),
            alias: fallback_name.to_string(),
            paired: false,
            bonded: false,
            connected: false,
            trusted: false,
            blocked: false,
            battery: None,
            rssi: None,
            icon_kind: String::new(),
            class: None,
            address_type: String::new(),
            modalias: None,
            profiles: Vec::new(),
        },
    }
}

/// Turns noisy multi-line `bluetoothctl` / BlueZ D-Bus errors into a concise status message.
pub fn clean_bluez_error(raw: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    if lower.contains("br-connection-page-timeout") || lower.contains("page timeout") {
        return "Device didn't respond (powered off or out of range)".to_string();
    }
    if lower.contains("br-connection-refused") || lower.contains("connection refused") {
        return "Connection refused by device".to_string();
    }
    if lower.contains("br-connection-canceled") || lower.contains("authenticationcanceled") {
        return "Connection canceled".to_string();
    }
    if lower.contains("authenticationfailed") || lower.contains("authenticationrejected") {
        return "Pairing authentication failed".to_string();
    }
    if lower.contains("br-connection-profile-unavailable") {
        return "No supported audio/device profile available".to_string();
    }
    if lower.contains("org.bluez.error.notready") {
        return "Bluetooth adapter is not ready".to_string();
    }
    if lower.contains("org.bluez.error.inprogress") {
        return "Another Bluetooth operation is already in progress".to_string();
    }
    if lower.contains("org.bluez.error.doesnotexist") {
        return "Device is no longer available".to_string();
    }
    // Fall back to the last non-empty line, stripping any `Failed to ...: org.bluez.Error.X` noise.
    raw.lines()
        .rev()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("Bluetooth operation failed")
        .to_string()
}

pub fn connect(mac: &str, paired: bool) -> Result<String, String> {
    if !paired {
        if let Err(err) = run_cmd("bluetoothctl", &["pair", mac]) {
            if !err.to_ascii_lowercase().contains("already exists") {
                return Err(clean_bluez_error(&err));
            }
        }
        let _ = run_cmd("bluetoothctl", &["trust", mac]);
    }
    run_cmd("bluetoothctl", &["connect", mac]).map_err(|e| clean_bluez_error(&e))?;
    Ok(format!("Connected {mac}"))
}

pub fn disconnect(mac: &str) -> Result<String, String> {
    run_cmd("bluetoothctl", &["disconnect", mac]).map_err(|e| clean_bluez_error(&e))?;
    Ok(format!("Disconnected {mac}"))
}

pub fn set_trusted(mac: &str, trusted: bool) -> Result<String, String> {
    let cmd = if trusted { "trust" } else { "untrust" };
    run_cmd("bluetoothctl", &[cmd, mac]).map_err(|e| clean_bluez_error(&e))?;
    Ok(if trusted {
        "Auto-connect enabled".to_string()
    } else {
        "Auto-connect disabled".to_string()
    })
}

pub fn set_blocked(mac: &str, blocked: bool) -> Result<String, String> {
    let cmd = if blocked { "block" } else { "unblock" };
    run_cmd("bluetoothctl", &[cmd, mac]).map_err(|e| clean_bluez_error(&e))?;
    Ok(if blocked {
        "Device blocked".to_string()
    } else {
        "Device unblocked".to_string()
    })
}

/// Renames a device by setting BlueZ's `org.bluez.Device1.Alias` property over D-Bus.
/// Passing an empty string resets the alias back to the device's hardware name.
pub fn set_device_alias(mac: &str, alias: &str) -> Result<String, String> {
    let suffix = format!("/dev_{}", mac.trim().replace(':', "_").to_ascii_uppercase());
    let tree = run_cmd("busctl", &["tree", "--list", "org.bluez"])?;
    let path = tree
        .lines()
        .map(str::trim)
        .find(|line| line.to_ascii_uppercase().ends_with(&suffix))
        .ok_or_else(|| format!("Device {mac} not found in BlueZ"))?;
    let trimmed = alias.trim();
    run_cmd(
        "busctl",
        &[
            "set-property",
            "org.bluez",
            path,
            "org.bluez.Device1",
            "Alias",
            "s",
            trimmed,
        ],
    )?;
    if trimmed.is_empty() {
        Ok("Device name reset to default".to_string())
    } else {
        Ok(format!("Renamed device to {trimmed}"))
    }
}

pub fn remove(mac: &str) -> Result<String, String> {
    run_cmd("bluetoothctl", &["remove", mac])?;
    Ok(format!("Removed {mac}"))
}

/// Starts a short discovery in the background. While it runs, [`scan_generation`] ticks every
/// second so the open Bluetooth module picks up devices as they appear.
pub fn scan_brief() -> Result<String, String> {
    if SCANNING.swap(true, Ordering::SeqCst) {
        return Ok("Already searching…".to_string());
    }
    let seq = SCAN_SEQ.fetch_add(1, Ordering::SeqCst) + 1;
    SCAN_GEN.fetch_add(1, Ordering::SeqCst);

    let secs = SCAN_SECS.to_string();
    match Command::new("bluetoothctl")
        .args(["--timeout", &secs, "scan", "on"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => {
            if let Ok(mut slot) = SCAN_CHILD.lock() {
                if let Some(mut old) = slot.replace(child) {
                    let _ = old.kill();
                    let _ = old.wait();
                }
            }
        }
        Err(e) => {
            SCANNING.store(false, Ordering::SeqCst);
            SCAN_GEN.fetch_add(1, Ordering::SeqCst);
            return Err(format!("Failed to start scan: {e}"));
        }
    }

    std::thread::spawn(move || {
        for _ in 0..SCAN_SECS {
            std::thread::sleep(Duration::from_secs(1));
            if SCAN_SEQ.load(Ordering::SeqCst) != seq || !SCANNING.load(Ordering::SeqCst) {
                return;
            }
            SCAN_GEN.fetch_add(1, Ordering::SeqCst);
        }
        if SCAN_SEQ.load(Ordering::SeqCst) == seq {
            if let Ok(mut slot) = SCAN_CHILD.lock() {
                if let Some(mut child) = slot.take() {
                    let _ = child.wait();
                }
            }
            SCANNING.store(false, Ordering::SeqCst);
            SCAN_GEN.fetch_add(1, Ordering::SeqCst);
        }
    });

    Ok(format!(
        "Searching for {SCAN_SECS}s… new devices appear as they are found"
    ))
}

/// Stops an in-progress discovery scan, if one is running.
pub fn stop_scan() -> bool {
    let was_scanning = SCANNING.swap(false, Ordering::SeqCst);
    SCAN_SEQ.fetch_add(1, Ordering::SeqCst);
    if let Ok(mut slot) = SCAN_CHILD.lock() {
        if let Some(mut child) = slot.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
    if was_scanning {
        let _ = run_cmd("bluetoothctl", &["scan", "off"]);
        SCAN_GEN.fetch_add(1, Ordering::SeqCst);
    }
    was_scanning
}

/// Starts scanning if idle, or stops the active scan.
pub fn toggle_scan() -> Result<String, String> {
    if is_scanning() {
        stop_scan();
        Ok("Stopped searching".to_string())
    } else {
        scan_brief()
    }
}

pub fn is_scanning() -> bool {
    SCANNING.load(Ordering::SeqCst)
}

/// Changes while a search runs; cheap to poll.
pub fn scan_generation() -> u64 {
    SCAN_GEN.load(Ordering::SeqCst)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_adapter_show_output() {
        let sample = "\
Controller 4C:77:CB:ED:92:65 (public)
\tName: LaiOS
\tAlias: DeskBox
\tClass: 0x007c010c (8126732)
\tPowered: yes
\tDiscoverable: yes
\tDiscoverableTimeout: 0x000000b4 (180)
\tPairable: yes
\tModalias: usb:v1D6Bp0246d0557
\tDiscovering: no
\tRoles: central
\tRoles: peripheral
";
        let info = parse_adapter_info(sample);
        assert!(info.present);
        assert_eq!(info.address, "4C:77:CB:ED:92:65");
        assert_eq!(info.address_type, "public");
        assert_eq!(info.name, "LaiOS");
        assert_eq!(info.alias, "DeskBox");
        assert_eq!(info.class.as_deref(), Some("0x007c010c"));
        assert!(info.powered);
        assert!(info.discoverable);
        assert_eq!(info.discoverable_timeout, Some(180));
        assert!(info.pairable);
        assert!(!info.discovering);
        assert_eq!(info.modalias.as_deref(), Some("usb:v1D6Bp0246d0557"));
        assert_eq!(info.roles, vec!["central", "peripheral"]);
    }

    #[test]
    fn parses_device_info_and_profiles() {
        let sample = "\
Device F8:DF:15:A6:A8:BE (public)
\tName: Jeroeno Extremo
\tAlias: Desk Speaker
\tClass: 0x00240414 (2360340)
\tIcon: audio-card
\tPaired: yes
\tBonded: yes
\tTrusted: yes
\tBlocked: no
\tConnected: yes
\tRSSI: 0xffffffc2 (-62)
\tBattery Percentage: 0x52 (82)
\tUUID: Audio Sink                (0000110b-0000-1000-8000-00805f9b34fb)
\tUUID: A/V Remote Control        (0000110e-0000-1000-8000-00805f9b34fb)
\tUUID: Handsfree                 (0000111e-0000-1000-8000-00805f9b34fb)
\tUUID: Generic Attribute Profile (00001801-0000-1000-8000-00805f9b34fb)
\tModalias: bluetooth:v0057p0024d0000
";
        let dev = parse_device_info("F8:DF:15:A6:A8:BE", "Jeroeno Extremo", sample);
        assert_eq!(dev.address_type, "public");
        assert_eq!(dev.name, "Jeroeno Extremo");
        assert_eq!(dev.alias, "Desk Speaker");
        assert!(dev.has_custom_alias());
        assert_eq!(dev.display_name(), "Desk Speaker");
        assert!(dev.paired && dev.bonded && dev.trusted && dev.connected && !dev.blocked);
        assert_eq!(dev.battery, Some(82));
        assert_eq!(dev.rssi, Some(-62));
        assert_eq!(dev.rssi_bars(), Some(3));
        assert_eq!(dev.rssi_label(), Some("Good signal"));
        assert_eq!(dev.profile_summary().as_deref(), Some("A2DP · AVRCP · HFP"));
        assert_eq!(dev.profiles.len(), 4);
    }

    #[test]
    fn parses_controller_list() {
        let sample = "\
Controller 4C:77:CB:ED:92:65 LaiOS [default]
Controller AA:BB:CC:DD:EE:FF USB Dongle
";
        let list = parse_controllers(sample);
        assert_eq!(list.len(), 2);
        assert!(list[0].default);
        assert_eq!(list[0].name, "LaiOS");
        assert!(!list[1].default);
        assert_eq!(list[1].name, "USB Dongle");
    }
}
