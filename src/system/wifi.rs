use crate::system::run_cmd;
use std::collections::HashMap;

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
