use crate::system::run_cmd;
use std::collections::HashMap;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

#[derive(Debug, Clone)]
pub struct WifiNetwork {
    pub ssid: String,
    pub signal: u8,
    pub security: String,
    /// Centre frequency of the access point we see (or are connected to), in MHz.
    pub freq_mhz: u32,
    pub channel: u32,
    /// Maximum bit rate the access point advertises (`"1170 Mbit/s"`).
    pub rate: String,
    pub bssid: String,
    pub active: bool,
    pub saved: bool,
}

impl WifiNetwork {
    pub fn signal_icon(&self) -> &'static str {
        signal_icon(self.signal)
    }

    pub fn is_secured(&self) -> bool {
        !self.security.is_empty() && self.security != "--"
    }

    pub fn band(&self) -> &'static str {
        band_for(self.freq_mhz)
    }
}

pub fn signal_icon(signal: u8) -> &'static str {
    match signal {
        80..=100 => "󰤨",
        55..=79 => "󰤥",
        30..=54 => "󰤢",
        1..=29 => "󰤟",
        _ => "󰤯",
    }
}

/// `5240` → `"5 GHz"`.
pub fn band_for(freq_mhz: u32) -> &'static str {
    match freq_mhz {
        5925.. => "6 GHz",
        4900.. => "5 GHz",
        1.. => "2.4 GHz",
        0 => "",
    }
}

/// A saved NetworkManager Wi-Fi profile. One SSID can have several (`"Home"`, `"Home 1"`).
#[derive(Debug, Clone)]
pub struct SavedNetwork {
    /// Profile name, usually the SSID.
    pub name: String,
    pub uuid: String,
    pub ssid: String,
    pub autoconnect: bool,
    /// Active (or activating) on a device right now.
    pub active: bool,
    /// Unix time of the last successful connection (0 = never).
    pub last_used: u64,
}

pub fn radio_enabled() -> bool {
    run_cmd("nmcli", &["radio", "wifi"])
        .map(|s| s.trim().eq_ignore_ascii_case("enabled"))
        .unwrap_or(false)
}

pub fn set_radio(enabled: bool) -> Result<String, String> {
    let state = if enabled { "on" } else { "off" };
    run_cmd("nmcli", &["radio", "wifi", state])?;
    Ok(format!("Wi-Fi turned {state}"))
}

/// Every saved Wi-Fi profile: the active one first, then the most recently used.
pub fn saved_networks() -> Vec<SavedNetwork> {
    let Ok(out) = run_cmd(
        "nmcli",
        &[
            "-t",
            "-f",
            "TYPE,UUID,AUTOCONNECT,TIMESTAMP,DEVICE,NAME",
            "connection",
            "show",
        ],
    ) else {
        return Vec::new();
    };
    let mut list: Vec<SavedNetwork> = out
        .lines()
        .filter_map(|line| {
            let f = split_nmcli_fields(line);
            if f.len() < 6 || f[0] != "802-11-wireless" {
                return None;
            }
            Some(SavedNetwork {
                uuid: f[1].clone(),
                autoconnect: f[2] == "yes",
                last_used: f[3].parse().unwrap_or(0),
                active: !f[4].is_empty(),
                // Replaced by the real SSID below; the profile name usually is the SSID.
                ssid: f[5].clone(),
                name: f[5].clone(),
            })
        })
        .collect();

    // Profile names can differ from the SSID they join ("Home 1"): ask for every SSID at once.
    if !list.is_empty() {
        let mut args = vec![
            "-t",
            "-f",
            "connection.uuid,802-11-wireless.ssid",
            "connection",
            "show",
        ];
        for n in &list {
            args.push("uuid");
            args.push(&n.uuid);
        }
        if let Ok(out) = run_cmd("nmcli", &args) {
            let pairs = parse_ssid_blocks(&out);
            for n in &mut list {
                if let Some((_, ssid)) = pairs.iter().find(|(u, _)| *u == n.uuid) {
                    n.ssid = ssid.clone();
                }
            }
        }
    }

    list.sort_by(|a, b| {
        b.active
            .cmp(&a.active)
            .then_with(|| b.last_used.cmp(&a.last_used))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    list
}

/// `connection.uuid:<u>` / `802-11-wireless.ssid:<s>` line pairs → `(uuid, ssid)`.
fn parse_ssid_blocks(out: &str) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    let mut uuid: Option<String> = None;
    for line in out.lines() {
        if let Some(v) = line.strip_prefix("connection.uuid:") {
            uuid = Some(v.trim().to_string());
        } else if let Some(v) = line.strip_prefix("802-11-wireless.ssid:") {
            if let Some(u) = uuid.take() {
                if !v.is_empty() {
                    pairs.push((u, v.to_string()));
                }
            }
        }
    }
    pairs
}

/// The profile to use for `ssid` (`saved` is sorted active first, then most recent).
pub fn profile_for<'a>(saved: &'a [SavedNetwork], ssid: &str) -> Option<&'a SavedNetwork> {
    saved.iter().find(|n| n.ssid == ssid)
}

/// Networks in range, one per SSID (the access point in use, else the strongest), sorted
/// connected first, then saved, then by signal.
pub fn list_networks(saved: &[SavedNetwork]) -> Vec<WifiNetwork> {
    let Ok(out) = run_cmd(
        "nmcli",
        &[
            "-t",
            "-f",
            "IN-USE,SSID,SIGNAL,SECURITY,FREQ,CHAN,RATE,BSSID",
            "dev",
            "wifi",
            "list",
            "--rescan",
            "no",
        ],
    ) else {
        return Vec::new();
    };

    let mut by_ssid: HashMap<String, WifiNetwork> = HashMap::new();
    for line in out.lines() {
        let fields = split_nmcli_fields(line);
        if fields.len() < 8 {
            continue;
        }
        let ssid = fields[1].trim().to_string();
        if ssid.is_empty() {
            continue;
        }
        let entry = WifiNetwork {
            active: fields[0].trim() == "*",
            signal: fields[2].trim().parse::<u8>().unwrap_or(0),
            security: fields[3].trim().to_string(),
            freq_mhz: leading_number(&fields[4]),
            channel: leading_number(&fields[5]),
            rate: fields[6].trim().to_string(),
            bssid: fields[7].trim().to_string(),
            saved: saved.iter().any(|s| s.ssid == ssid),
            ssid: ssid.clone(),
        };

        by_ssid
            .entry(ssid)
            .and_modify(|existing| {
                if entry.active || (!existing.active && entry.signal > existing.signal) {
                    *existing = entry.clone();
                }
            })
            .or_insert(entry);
    }

    let mut list: Vec<WifiNetwork> = by_ssid.into_values().collect();
    list.sort_by(|a, b| {
        b.active
            .cmp(&a.active)
            .then_with(|| b.saved.cmp(&a.saved))
            .then_with(|| b.signal.cmp(&a.signal))
            .then_with(|| a.ssid.cmp(&b.ssid))
    });
    list
}

/// `"5240 MHz"` → `5240`.
fn leading_number(s: &str) -> u32 {
    s.split_whitespace()
        .next()
        .and_then(|n| n.parse().ok())
        .unwrap_or(0)
}

/// Addresses of the connected Wi-Fi device.
#[derive(Debug, Clone, Default)]
pub struct LinkInfo {
    pub device: String,
    /// Without the prefix length.
    pub ip4: Option<String>,
    pub gateway: Option<String>,
    pub dns: Vec<String>,
    /// First global (not link-local) IPv6 address.
    pub ip6: Option<String>,
    pub mac: Option<String>,
}

pub fn link_info() -> Option<LinkInfo> {
    let status = run_cmd(
        "nmcli",
        &["-t", "-f", "DEVICE,TYPE,STATE", "device", "status"],
    )
    .ok()?;
    let device = status.lines().find_map(|line| {
        let f = split_nmcli_fields(line);
        (f.len() >= 3 && f[1] == "wifi" && f[2] == "connected").then(|| f[0].clone())
    })?;
    let out = run_cmd(
        "nmcli",
        &[
            "-t",
            "-f",
            "GENERAL.HWADDR,IP4.ADDRESS,IP4.GATEWAY,IP4.DNS,IP6.ADDRESS",
            "device",
            "show",
            &device,
        ],
    )
    .ok()?;
    let mut info = parse_link_info(&out);
    info.device = device;
    Some(info)
}

fn parse_link_info(out: &str) -> LinkInfo {
    let mut info = LinkInfo::default();
    for line in out.lines() {
        let Some((key, val)) = line.split_once(':') else {
            continue;
        };
        let val = val.trim();
        if val.is_empty() || val == "--" {
            continue;
        }
        let without_prefix = val.split('/').next().unwrap_or(val).to_string();
        match key.split('[').next().unwrap_or(key) {
            "GENERAL.HWADDR" => info.mac = Some(val.to_string()),
            "IP4.ADDRESS" if info.ip4.is_none() => info.ip4 = Some(without_prefix),
            "IP4.GATEWAY" => info.gateway = Some(val.to_string()),
            "IP4.DNS" => info.dns.push(val.to_string()),
            "IP6.ADDRESS" if info.ip6.is_none() && !val.starts_with("fe80") => {
                info.ip6 = Some(without_prefix)
            }
            _ => {}
        }
    }
    info
}

pub fn rescan() -> Result<String, String> {
    run_cmd("nmcli", &["dev", "wifi", "rescan"])?;
    Ok("Wi-Fi rescan triggered".to_string())
}

/// Joins a network that has no saved profile yet.
pub fn connect_new(ssid: &str, password: Option<&str>) -> Result<String, String> {
    match password {
        Some(pw) => run_cmd("nmcli", &["dev", "wifi", "connect", ssid, "password", pw])?,
        None => run_cmd("nmcli", &["dev", "wifi", "connect", ssid])?,
    };
    Ok(format!("Connected to {ssid}"))
}

/// Activates a saved profile.
pub fn connect_saved(uuid: &str, ssid: &str) -> Result<String, String> {
    run_cmd("nmcli", &["connection", "up", "uuid", uuid])?;
    Ok(format!("Connected to {ssid}"))
}

pub fn disconnect(uuid: &str, ssid: &str) -> Result<String, String> {
    run_cmd("nmcli", &["connection", "down", "uuid", uuid])?;
    Ok(format!("Disconnected from {ssid}"))
}

/// Deletes saved profiles (one, or every profile of a network).
pub fn forget(uuids: &[&str], ssid: &str) -> Result<String, String> {
    for uuid in uuids {
        run_cmd("nmcli", &["connection", "delete", "uuid", uuid])?;
    }
    Ok(format!("Forgot {ssid}"))
}

pub fn set_autoconnect(uuid: &str, ssid: &str, on: bool) -> Result<String, String> {
    let val = if on { "yes" } else { "no" };
    run_cmd(
        "nmcli",
        &[
            "connection",
            "modify",
            "uuid",
            uuid,
            "connection.autoconnect",
            val,
        ],
    )?;
    Ok(if on {
        format!("{ssid} will connect automatically")
    } else {
        format!("{ssid} will no longer connect automatically")
    })
}

/// The saved WPA password of a profile (`None` for open and enterprise networks).
pub fn saved_password(uuid: &str) -> Result<Option<String>, String> {
    let out = run_cmd(
        "nmcli",
        &[
            "-s",
            "-g",
            "802-11-wireless-security.psk",
            "connection",
            "show",
            "uuid",
            uuid,
        ],
    )?;
    let pw = out.trim_end_matches('\n');
    Ok((!pw.is_empty()).then(|| pw.to_string()))
}

pub fn active_network_summary() -> (String, String) {
    let Ok(out) = run_cmd(
        "nmcli",
        &["-t", "-f", "TYPE,STATE,CONNECTION", "device", "status"],
    ) else {
        return ("󰤭".to_string(), "Offline".to_string());
    };

    for line in out.lines() {
        let fields = split_nmcli_fields(line);
        if fields.len() >= 3 && fields[1] == "connected" {
            if fields[0] == "ethernet" {
                return ("󰈀".to_string(), fields[2].clone());
            }
            if fields[0] == "wifi" {
                return ("󰤨".to_string(), fields[2].clone());
            }
        }
    }

    if !radio_enabled() {
        ("󰤭".to_string(), "Off".to_string())
    } else {
        ("󰤯".to_string(), "Disconnected".to_string())
    }
}

/// Blocks forever, sending `()` on every NetworkManager state change (via `nmcli monitor`).
/// Restarts the monitor if it exits; returns once the receiver is dropped.
pub fn watch_changes(tx: std::sync::mpsc::Sender<()>) {
    use std::io::{BufRead, BufReader};
    loop {
        let child = Command::new("nmcli")
            .arg("monitor")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        if let Ok(mut child) = child {
            if let Some(stdout) = child.stdout.take() {
                for _ in BufReader::new(stdout).lines() {
                    if tx.send(()).is_err() {
                        let _ = child.kill();
                        let _ = child.wait();
                        return;
                    }
                }
            }
            let _ = child.kill();
            let _ = child.wait();
        }
        // nmcli missing or NetworkManager restarting: back off, then retry.
        std::thread::sleep(std::time::Duration::from_secs(5));
        if tx.send(()).is_err() {
            return;
        }
    }
}

/// Names of VPN connections (plugin `vpn` or native `wireguard`) that are fully up.
pub fn active_vpn_names() -> Vec<String> {
    let Ok(out) = run_cmd(
        "nmcli",
        &[
            "-t",
            "-f",
            "TYPE,STATE,NAME",
            "connection",
            "show",
            "--active",
        ],
    ) else {
        return Vec::new();
    };
    out.lines()
        .filter_map(|line| {
            let f = split_nmcli_fields(line);
            (f.len() >= 3 && matches!(f[0].as_str(), "vpn" | "wireguard") && f[1] == "activated")
                .then(|| f[2].clone())
        })
        .collect()
}

/// A NetworkManager VPN profile (plugin-based `vpn` or native `wireguard`).
#[derive(Debug, Clone)]
pub struct VpnConnection {
    pub name: String,
    pub uuid: String,
    /// `"wireguard"`, or the plugin's short name (`"openvpn"`, `"vpnc"`, …).
    pub kind: String,
    pub autoconnect: bool,
    pub active: bool,
    /// Still negotiating (`activating`) rather than fully up.
    pub connecting: bool,
}

impl VpnConnection {
    pub fn kind_label(&self) -> String {
        match self.kind.as_str() {
            "wireguard" => "WireGuard".to_string(),
            "openvpn" => "OpenVPN".to_string(),
            "vpnc" => "Cisco VPNC".to_string(),
            "openconnect" => "OpenConnect".to_string(),
            "l2tp" => "L2TP".to_string(),
            "pptp" => "PPTP".to_string(),
            "strongswan" | "libreswan" => "IPsec".to_string(),
            "fortisslvpn" => "Fortinet SSL".to_string(),
            "" => "VPN".to_string(),
            other => other.to_string(),
        }
    }
}

/// `"org.freedesktop.NetworkManager.openvpn"` → `"openvpn"`.
fn short_service_type(raw: &str) -> String {
    raw.trim().rsplit('.').next().unwrap_or("").to_string()
}

pub fn list_vpns() -> Vec<VpnConnection> {
    let Ok(out) = run_cmd(
        "nmcli",
        &[
            "-t",
            "-f",
            "TYPE,UUID,AUTOCONNECT,STATE,NAME",
            "connection",
            "show",
        ],
    ) else {
        return Vec::new();
    };

    let mut list: Vec<VpnConnection> = out
        .lines()
        .filter_map(|line| {
            let f = split_nmcli_fields(line);
            if f.len() < 5 {
                return None;
            }
            let kind = match f[0].as_str() {
                "wireguard" => "wireguard".to_string(),
                "vpn" => run_cmd(
                    "nmcli",
                    &[
                        "-g",
                        "vpn.service-type",
                        "connection",
                        "show",
                        "uuid",
                        &f[1],
                    ],
                )
                .map(|s| short_service_type(&s))
                .unwrap_or_default(),
                _ => return None,
            };
            Some(VpnConnection {
                uuid: f[1].clone(),
                autoconnect: f[2] == "yes",
                active: f[3] == "activated",
                connecting: f[3] == "activating",
                name: f[4].clone(),
                kind,
            })
        })
        .collect();

    list.sort_by(|a, b| {
        (b.active || b.connecting)
            .cmp(&(a.active || a.connecting))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    list
}

/// Whether an `nmcli connection up` failure means NetworkManager wanted a secret we didn't give.
pub fn needs_secret(err: &str) -> bool {
    let e = err.to_lowercase();
    e.contains("secrets were required") || e.contains("no secrets") || e.contains("no agents")
}

/// Brings a VPN up. With `password`, it's handed to NetworkManager through a passwd-file on stdin
/// (never on the command line, where other users could read it from `/proc`).
pub fn vpn_up(uuid: &str, name: &str, password: Option<&str>) -> Result<String, String> {
    match password {
        None => {
            run_cmd("nmcli", &["connection", "up", "uuid", uuid])?;
        }
        Some(pw) => {
            let secrets = format!("vpn.secrets.password:{pw}\n");
            run_cmd_stdin(
                "nmcli",
                &[
                    "connection",
                    "up",
                    "uuid",
                    uuid,
                    "passwd-file",
                    "/dev/stdin",
                ],
                &secrets,
            )?;
        }
    }
    Ok(format!("Connected to VPN {name}"))
}

pub fn vpn_down(uuid: &str, name: &str) -> Result<String, String> {
    run_cmd("nmcli", &["connection", "down", "uuid", uuid])?;
    Ok(format!("Disconnected from VPN {name}"))
}

pub fn vpn_set_autoconnect(uuid: &str, name: &str, on: bool) -> Result<String, String> {
    let val = if on { "yes" } else { "no" };
    run_cmd(
        "nmcli",
        &[
            "connection",
            "modify",
            "uuid",
            uuid,
            "connection.autoconnect",
            val,
        ],
    )?;
    Ok(if on {
        format!("{name} will connect automatically")
    } else {
        format!("{name} will no longer connect automatically")
    })
}

pub fn vpn_forget(uuid: &str, name: &str) -> Result<String, String> {
    run_cmd("nmcli", &["connection", "delete", "uuid", uuid])?;
    Ok(format!("Removed VPN {name}"))
}

/// Which NetworkManager importer handles a config file, by extension.
pub fn import_type_for(path: &Path) -> Option<&'static str> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "ovpn" => Some("openvpn"),
        "conf" => Some("wireguard"),
        _ => None,
    }
}

/// Imports an OpenVPN (`.ovpn`) or WireGuard (`.conf`) config as a new NetworkManager profile.
pub fn vpn_import(path: &Path) -> Result<String, String> {
    if !path.is_file() {
        return Err(format!("No such file: {}", path.display()));
    }
    let Some(kind) = import_type_for(path) else {
        return Err("Unsupported file: use an OpenVPN .ovpn or WireGuard .conf".to_string());
    };
    let file = path.to_string_lossy();
    run_cmd(
        "nmcli",
        &["connection", "import", "type", kind, "file", &file],
    )
    .map_err(|e| {
        if kind == "openvpn" && e.to_lowercase().contains("plugin") {
            format!("{e} (is NetworkManager-openvpn installed?)")
        } else {
            e
        }
    })?;
    let name = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    Ok(format!("Imported VPN {name}"))
}

/// The editable settings of a saved Wi-Fi profile, as NetworkManager stores them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProfileSettings {
    pub name: String,
    pub autoconnect: bool,
    pub priority: i32,
    /// `unknown` (decided automatically), `yes` or `no`.
    pub metered: String,
    pub hidden: bool,
    /// `""` (the default), `permanent`, `preserve`, `random`, `stable`, or a fixed address.
    pub mac: String,
    /// `wpa-psk`, `sae`, `wpa-eap`, … (empty for open networks).
    pub key_mgmt: String,
    /// `auto` (DHCP) or `manual`.
    pub ipv4_method: String,
    /// `"192.168.1.50/24"`, comma separated.
    pub ipv4_addresses: String,
    pub ipv4_gateway: String,
    /// Comma separated; empty = the servers the network hands out.
    pub ipv4_dns: String,
    /// `auto`, `disabled`, `ignore`, …
    pub ipv6_method: String,
}

impl ProfileSettings {
    /// Whether the profile stores a WPA password that can be changed here.
    pub fn has_password(&self) -> bool {
        matches!(self.key_mgmt.as_str(), "wpa-psk" | "sae")
    }
}

const PROFILE_FIELDS: &[&str] = &[
    "connection.id",
    "connection.autoconnect",
    "connection.autoconnect-priority",
    "connection.metered",
    "802-11-wireless.hidden",
    "802-11-wireless.cloned-mac-address",
    "802-11-wireless-security.key-mgmt",
    "ipv4.method",
    "ipv4.addresses",
    "ipv4.gateway",
    "ipv4.dns",
    "ipv6.method",
];

/// Undoes `nmcli -t` escaping (`\:` and `\\`).
fn unescape_terse(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.extend(chars.next()),
            c => out.push(c),
        }
    }
    out
}

/// Parses `nmcli -t -g <PROFILE_FIELDS>` output: one value per line, in field order.
fn parse_profile_settings(out: &str) -> ProfileSettings {
    let mut lines = out.lines().map(unescape_terse);
    let mut next = || lines.next().unwrap_or_default();
    ProfileSettings {
        name: next(),
        autoconnect: next() == "yes",
        priority: next().trim().parse().unwrap_or(0),
        metered: next(),
        hidden: next() == "yes",
        mac: next(),
        key_mgmt: next(),
        ipv4_method: next(),
        ipv4_addresses: next(),
        ipv4_gateway: next(),
        ipv4_dns: next(),
        ipv6_method: next(),
    }
}

pub fn profile_settings(uuid: &str) -> Result<ProfileSettings, String> {
    let fields = PROFILE_FIELDS.join(",");
    let out = run_cmd(
        "nmcli",
        &["-t", "-g", &fields, "connection", "show", "uuid", uuid],
    )?;
    Ok(parse_profile_settings(&out))
}

/// How a settings change reached the network.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied {
    /// Saved; the profile is not in use, so it takes effect on the next connect.
    Saved,
    /// Saved and applied to the live connection.
    Live,
    /// Saved, but the live connection only picks it up after reconnecting.
    NeedsReconnect,
}

/// Changes settings (`nmcli` property, value) of a saved profile in one go. When the profile
/// is in use, the change is applied to the connection right away where NetworkManager can.
pub fn modify_profile(uuid: &str, changes: &[(&str, &str)]) -> Result<Applied, String> {
    let mut args = vec!["connection", "modify", "uuid", uuid];
    for (key, value) in changes {
        args.push(key);
        args.push(value);
    }
    run_cmd("nmcli", &args)?;

    // Only an active profile has a device.
    let device = run_cmd(
        "nmcli",
        &[
            "-t",
            "-g",
            "GENERAL.DEVICES",
            "connection",
            "show",
            "uuid",
            uuid,
        ],
    )
    .ok()
    .map(|d| d.trim().to_string())
    .filter(|d| !d.is_empty());
    Ok(match device {
        None => Applied::Saved,
        Some(dev) => match run_cmd("nmcli", &["device", "reapply", &dev]) {
            Ok(_) => Applied::Live,
            Err(_) => Applied::NeedsReconnect,
        },
    })
}

/// Like [`run_cmd`], feeding `input` to the child's stdin.
fn run_cmd_stdin(program: &str, args: &[&str], input: &str) -> Result<String, String> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed to run `{program}`: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        // A write error only means the child exited early; its exit status says why.
        let _ = stdin.write_all(input.as_bytes());
    }
    let output = child
        .wait_with_output()
        .map_err(|e| format!("Failed to run `{program}`: {e}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let detail = if !stderr.is_empty() { stderr } else { stdout };
        Err(if detail.is_empty() {
            format!("`{program}` exited with {}", output.status)
        } else {
            detail
        })
    }
}

fn split_nmcli_fields(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut escaped = false;
    for ch in line.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == ':' {
            fields.push(std::mem::take(&mut current));
        } else {
            current.push(ch);
        }
    }
    fields.push(current);
    fields
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_settings_parse_in_field_order() {
        let out = "Home\\: 5G\nyes\n10\nunknown\nno\nstable\nwpa-psk\nmanual\n192.168.1.50/24\n192.168.1.1\n1.1.1.1,9.9.9.9\nauto\n";
        let s = parse_profile_settings(out);
        assert_eq!(s.name, "Home: 5G");
        assert!(s.autoconnect);
        assert_eq!(s.priority, 10);
        assert_eq!(s.mac, "stable");
        assert!(s.has_password());
        assert_eq!(s.ipv4_method, "manual");
        assert_eq!(s.ipv4_addresses, "192.168.1.50/24");
        assert_eq!(s.ipv4_dns, "1.1.1.1,9.9.9.9");
        assert_eq!(s.ipv6_method, "auto");
    }

    #[test]
    fn bands_from_frequency() {
        assert_eq!(band_for(2422), "2.4 GHz");
        assert_eq!(band_for(5240), "5 GHz");
        assert_eq!(band_for(5955), "6 GHz");
        assert_eq!(band_for(0), "");
    }

    #[test]
    fn ssids_are_read_per_profile() {
        let out = "connection.uuid:a\n802-11-wireless.ssid:Home: Up\n\n\
                   connection.uuid:b\n802-11-wireless.ssid:Cafe\n";
        assert_eq!(
            parse_ssid_blocks(out),
            vec![
                ("a".to_string(), "Home: Up".to_string()),
                ("b".to_string(), "Cafe".to_string())
            ]
        );
    }

    #[test]
    fn scan_fields_unescape_the_bssid() {
        let f = split_nmcli_fields("*:Home:74:WPA2:5240 MHz:48:1170 Mbit/s:F0\\:2F\\:74");
        assert_eq!(f.len(), 8);
        assert_eq!(leading_number(&f[4]), 5240);
        assert_eq!(f[7], "F0:2F:74");
    }

    #[test]
    fn link_info_is_parsed() {
        let info = parse_link_info(
            "GENERAL.HWADDR:4C:77:CB:ED:92:61\nIP4.ADDRESS[1]:192.168.178.19/24\n\
             IP4.GATEWAY:192.168.178.1\nIP4.DNS[1]:1.1.1.1\nIP4.DNS[2]:9.9.9.9\n\
             IP6.ADDRESS[1]:fe80::1/64\nIP6.ADDRESS[2]:2001:db8::5/64\n",
        );
        assert_eq!(info.mac.as_deref(), Some("4C:77:CB:ED:92:61"));
        assert_eq!(info.ip4.as_deref(), Some("192.168.178.19"));
        assert_eq!(info.gateway.as_deref(), Some("192.168.178.1"));
        assert_eq!(info.dns, vec!["1.1.1.1", "9.9.9.9"]);
        assert_eq!(info.ip6.as_deref(), Some("2001:db8::5"));
    }

    #[test]
    fn service_type_is_shortened() {
        assert_eq!(
            short_service_type("org.freedesktop.NetworkManager.openvpn\n"),
            "openvpn"
        );
        assert_eq!(short_service_type(""), "");
    }

    #[test]
    fn import_type_by_extension() {
        assert_eq!(import_type_for(Path::new("/x/work.ovpn")), Some("openvpn"));
        assert_eq!(import_type_for(Path::new("wg0.CONF")), Some("wireguard"));
        assert_eq!(import_type_for(Path::new("notes.txt")), None);
    }

    #[test]
    fn secret_errors_are_detected() {
        assert!(needs_secret(
            "Error: Connection activation failed: Secrets were required, but not provided."
        ));
        assert!(!needs_secret("Error: unknown connection"));
    }
}
