use crate::system::run_cmd;
use serde::Deserialize;
use std::io::{BufRead, BufReader};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;

#[derive(Debug, Clone, Deserialize)]
pub struct HyprWorkspace {
    pub id: i32,
    pub name: String,
    #[serde(default)]
    pub windows: u32,
    #[serde(default)]
    pub monitor: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct HyprActiveWindow {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub class: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HyprMonitor {
    pub id: i32,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub width: u32,
    pub height: u32,
    pub refresh_rate: f64,
    pub x: i32,
    pub y: i32,
    pub scale: f64,
    #[serde(default)]
    pub transform: u8,
    #[serde(default)]
    pub focused: bool,
    #[serde(default)]
    pub disabled: bool,
    #[serde(default = "default_true")]
    pub dpms_status: bool,
    #[serde(default)]
    pub vrr: bool,
    #[serde(default)]
    pub mirror_of: String,
    #[serde(default)]
    pub current_format: String,
    #[serde(default)]
    pub available_modes: Vec<String>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone)]
pub enum HyprEvent {
    WorkspacesChanged,
    ActiveWindowChanged(String),
    MonitorsChanged,
}

pub fn list_workspaces() -> Vec<HyprWorkspace> {
    let Ok(out) = run_cmd("hyprctl", &["workspaces", "-j"]) else {
        return Vec::new();
    };
    let mut list: Vec<HyprWorkspace> = serde_json::from_str(&out).unwrap_or_default();
    list.retain(|w| w.id > 0);
    list.sort_by_key(|w| w.id);
    list
}

pub fn active_workspace_id() -> i32 {
    let Ok(out) = run_cmd("hyprctl", &["activeworkspace", "-j"]) else {
        return 1;
    };
    serde_json::from_str::<HyprWorkspace>(&out)
        .map(|w| w.id)
        .unwrap_or(1)
}

pub fn active_window_title() -> String {
    let Ok(out) = run_cmd("hyprctl", &["activewindow", "-j"]) else {
        return String::new();
    };
    let Ok(win) = serde_json::from_str::<HyprActiveWindow>(&out) else {
        return String::new();
    };
    if !win.title.is_empty() {
        win.title
    } else {
        win.class
    }
}

/// Runs a mutating `hyprctl` request. `hyprctl` exits 0 even on failure and prints the error
/// instead, so anything other than `ok` is reported as an error.
fn hypr_ok(args: &[&str]) -> Result<(), String> {
    let out = run_cmd("hyprctl", args)?;
    let text = out.trim();
    if text.is_empty() || text.eq_ignore_ascii_case("ok") {
        Ok(())
    } else {
        Err(text.to_string())
    }
}

/// Escapes a string for use inside a double-quoted Lua literal.
fn lua_str(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Hyprland >= 0.55 with a Lua config rejects `hyprctl keyword`, so every mutation first tries the
/// Lua API (`hyprctl eval` / `hyprctl dispatch hl.dsp...`) and falls back to the legacy command.
fn lua_then_legacy(lua: &[&str], legacy: &[&str]) -> Result<(), String> {
    match hypr_ok(lua) {
        Ok(()) => Ok(()),
        Err(lua_err) => hypr_ok(legacy).map_err(|legacy_err| {
            if legacy_err.contains("non-legacy") {
                lua_err
            } else {
                legacy_err
            }
        }),
    }
}

pub fn switch_workspace(id: i32) -> Result<(), String> {
    let id = id.to_string();
    let lua = format!("hl.dispatch(hl.dsp.focus({{ workspace = {} }}))", lua_str(&id));
    lua_then_legacy(&["eval", &lua], &["dispatch", "workspace", &id])
}

pub fn list_monitors() -> Vec<HyprMonitor> {
    let Ok(out) = run_cmd("hyprctl", &["monitors", "all", "-j"]) else {
        return Vec::new();
    };
    let mut monitors: Vec<HyprMonitor> = serde_json::from_str(&out).unwrap_or_default();
    monitors.sort_by_key(|m| m.id);
    monitors
}

/// Converts a legacy monitor rule (`name,mode,pos,scale[,transform,N][,mirror,X]` or `name,disable`)
/// into the body of an `hl.monitor({ ... })` Lua table.
fn monitor_rule_to_lua(rule: &str) -> String {
    let parts: Vec<&str> = rule.split(',').map(str::trim).collect();
    let mut fields = vec![format!("output = {}", lua_str(parts.first().copied().unwrap_or("")))];
    if parts.get(1) == Some(&"disable") {
        fields.push("disabled = true".to_string());
    } else {
        fields.push("disabled = false".to_string());
        if let Some(mode) = parts.get(1) {
            fields.push(format!("mode = {}", lua_str(mode)));
        }
        if let Some(pos) = parts.get(2) {
            fields.push(format!("position = {}", lua_str(pos)));
        }
        if let Some(scale) = parts.get(3) {
            fields.push(format!("scale = {}", lua_str(scale)));
        }
        let mut i = 4;
        while i + 1 < parts.len() {
            match parts[i] {
                "transform" => fields.push(format!("transform = {}", parts[i + 1])),
                "mirror" => fields.push(format!("mirror = {}", lua_str(parts[i + 1]))),
                _ => {}
            }
            i += 2;
        }
    }
    format!("hl.monitor({{ {} }})", fields.join(", "))
}

pub fn set_monitor_keyword(rule: &str) -> Result<(), String> {
    let lua = monitor_rule_to_lua(rule);
    lua_then_legacy(&["eval", &lua], &["keyword", "monitor", rule])
}

pub fn get_misc_vrr() -> u8 {
    let Ok(out) = run_cmd("hyprctl", &["getoption", "misc:vrr", "-j"]) else {
        return 0;
    };
    serde_json::from_str::<serde_json::Value>(&out)
        .ok()
        .and_then(|v| v.get("int").and_then(|i| i.as_u64()))
        .map(|n| n.min(2) as u8)
        .unwrap_or(0)
}

pub fn set_misc_vrr(mode: u8) -> Result<(), String> {
    let clamped = mode.min(2);
    let n = clamped.to_string();
    let lua = format!("hl.config({{ misc = {{ vrr = {n} }} }})");
    lua_then_legacy(&["eval", &lua], &["keyword", "misc:vrr", &n])
}

pub fn set_dpms(state: &str, monitor: Option<&str>) -> Result<(), String> {
    let mut legacy = vec!["dispatch", "dpms", state];
    if let Some(m) = monitor {
        legacy.push(m);
    }
    let lua = match monitor {
        Some(m) => format!(
            "hl.dispatch(hl.dsp.dpms({{ action = {}, monitor = {} }}))",
            lua_str(state),
            lua_str(m)
        ),
        None => format!("hl.dispatch(hl.dsp.dpms({{ action = {} }}))", lua_str(state)),
    };
    lua_then_legacy(&["eval", &lua], &legacy)
}

fn event_socket_path() -> Option<PathBuf> {
    let sig = std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok()?;
    if sig.is_empty() {
        return None;
    }
    let runtime = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".to_string());
    let primary = PathBuf::from(&runtime)
        .join("hypr")
        .join(&sig)
        .join(".socket2.sock");
    if primary.exists() {
        return Some(primary);
    }
    let fallback = PathBuf::from("/tmp/hypr").join(&sig).join(".socket2.sock");
    if fallback.exists() {
        return Some(fallback);
    }
    None
}

/// Spawns a background listener for Hyprland's `.socket2.sock` event stream.
pub fn spawn_event_listener(tx: async_channel::Sender<HyprEvent>) {
    let Some(sock_path) = event_socket_path() else {
        return;
    };

    let _ = std::thread::Builder::new()
        .name("vim-shell-hypr-events".to_string())
        .spawn(move || {
            let Ok(stream) = UnixStream::connect(&sock_path) else {
                return;
            };
            let reader = BufReader::new(stream);
            for line in reader.lines().map_while(Result::ok) {
                let Some((event, data)) = line.split_once(">>") else {
                    continue;
                };
                let msg = match event {
                    "workspace"
                    | "workspacev2"
                    | "createworkspace"
                    | "createworkspacev2"
                    | "destroyworkspace"
                    | "destroyworkspacev2"
                    | "moveworkspace"
                    | "focusedmon"
                    | "openwindow"
                    | "closewindow"
                    | "movewindow" => Some(HyprEvent::WorkspacesChanged),
                    "activewindow" => {
                        let title = data
                            .split_once(',')
                            .map(|(cls, t)| if t.is_empty() { cls } else { t })
                            .unwrap_or(data)
                            .to_string();
                        Some(HyprEvent::ActiveWindowChanged(title))
                    }
                    "monitoradded" | "monitorremoved" | "monitoraddedv2" => {
                        Some(HyprEvent::MonitorsChanged)
                    }
                    _ => None,
                };
                if let Some(ev) = msg {
                    if tx.send_blocking(ev).is_err() {
                        break;
                    }
                }
            }
        });
}
