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
    pub active: bool,
    pub saved: bool,
}

impl WifiNetwork {
    pub fn signal_icon(&self) -> &'static str {
        match self.signal {
            80..=100 => "󰤨",
            55..=79 => "󰤥",
            30..=54 => "󰤢",
            1..=29 => "󰤟",
            _ => "󰤯",
        }
    }

    pub fn is_secured(&self) -> bool {
        !self.security.is_empty() && self.security != "--"
    }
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

pub fn saved_wifi_connections() -> Vec<String> {
    let Ok(out) = run_cmd("nmcli", &["-t", "-f", "NAME,TYPE", "connection", "show"]) else {
        return Vec::new();
    };
    out.lines()
        .filter_map(|line| {
            let (name, kind) = split_nmcli_last(line)?;
            if kind == "802-11-wireless" {
                Some(unescape_nmcli(name))
            } else {
                None
            }
        })
        .collect()
}

pub fn list_networks() -> Vec<WifiNetwork> {
    let saved_list = saved_wifi_connections();
    let Ok(out) = run_cmd(
        "nmcli",
        &[
            "-t",
            "-f",
            "IN-USE,SSID,SIGNAL,SECURITY",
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
        if fields.len() < 4 {
            continue;
        }
        let active = fields[0].trim() == "*";
        let ssid = fields[1].trim().to_string();
        if ssid.is_empty() {
            continue;
        }
        let signal = fields[2].trim().parse::<u8>().unwrap_or(0);
        let security = fields[3].trim().to_string();
        let saved = saved_list.iter().any(|s| s == &ssid);

        let entry = WifiNetwork {
            ssid: ssid.clone(),
            signal,
            security,
            active,
            saved,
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

pub fn rescan() -> Result<String, String> {
    run_cmd("nmcli", &["dev", "wifi", "rescan"])?;
    Ok("Wi-Fi rescan triggered".to_string())
}

pub fn connect(ssid: &str, password: Option<&str>) -> Result<String, String> {
    if let Some(pw) = password {
        run_cmd("nmcli", &["dev", "wifi", "connect", ssid, "password", pw])?;
    } else {
        // Prefer activating existing saved profile if present
        if run_cmd("nmcli", &["connection", "up", ssid]).is_err() {
            run_cmd("nmcli", &["dev", "wifi", "connect", ssid])?;
        }
    }
    Ok(format!("Connected to {ssid}"))
}

pub fn disconnect(ssid: &str) -> Result<String, String> {
    run_cmd("nmcli", &["connection", "down", ssid])?;
    Ok(format!("Disconnected from {ssid}"))
}

pub fn forget(ssid: &str) -> Result<String, String> {
    run_cmd("nmcli", &["connection", "delete", ssid])?;
    Ok(format!("Forgot network {ssid}"))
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

fn split_nmcli_last(line: &str) -> Option<(&str, &str)> {
    line.rsplit_once(':')
}

fn unescape_nmcli(s: &str) -> String {
    s.replace("\\:", ":")
}

#[cfg(test)]
mod tests {
    use super::*;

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
