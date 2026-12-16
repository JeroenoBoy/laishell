use crate::system::run_cmd;
use serde::Deserialize;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct HyprWorkspace {
    // Special (scratchpad) workspaces have no `id` in newer Hyprland JSON; default to 0.
    #[serde(default)]
    pub id: i32,
    pub name: String,
    #[serde(default)]
    pub windows: u32,
    #[serde(default)]
    pub monitor: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceSnapshot {
    pub workspaces: Vec<HyprWorkspace>,
    /// Active normal workspace id (`> 0`) of the focused monitor, or `None` if unavailable or a
    /// special workspace.
    pub active_id: Option<i32>,
    /// Active normal workspace id per monitor connector name.
    pub active_by_monitor: Vec<(String, i32)>,
}

/// The slice of `hyprctl monitors -j` needed to know each monitor's active workspace.
#[derive(Debug, Clone, Deserialize)]
struct HyprMonitorActiveWorkspace {
    #[serde(default)]
    name: String,
    #[serde(default, rename = "activeWorkspace")]
    active_workspace: Option<HyprWorkspace>,
}

/// Active normal workspace id for every monitor, keyed by connector name.
fn active_workspaces_by_monitor() -> Vec<(String, i32)> {
    let Some(out) = query_json("j/monitors", &["monitors", "-j"]) else {
        return Vec::new();
    };
    let monitors: Vec<HyprMonitorActiveWorkspace> = serde_json::from_str(&out).unwrap_or_default();
    monitors
        .into_iter()
        .filter_map(|m| {
            let ws = m.active_workspace?;
            (ws.id > 0 && !m.name.is_empty()).then_some((m.name, ws.id))
        })
        .collect()
}

#[derive(Debug, Clone, Deserialize)]
pub struct HyprActiveWindow {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub class: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HyprHardwareDetails {
    #[serde(default)]
    pub hdr: bool,
    #[serde(default)]
    pub vrr_capable: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HyprMonitor {
    pub id: i32,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub make: String,
    #[serde(default)]
    pub model: String,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub physical_width: u32,
    #[serde(default)]
    pub physical_height: u32,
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
    #[serde(default)]
    pub hardware_details: Option<HyprHardwareDetails>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone)]
pub enum HyprEvent {
    WorkspacesChanged,
    ActiveWindowChanged(String),
    MonitorsChanged,
    /// Hyprland reloaded its config: monitor rules (mirroring, enable/disable) may have changed.
    ConfigReloaded,
}

fn hypr_socket_path(filename: &str) -> Option<PathBuf> {
    let sig = std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok()?;
    if sig.is_empty() {
        return None;
    }
    let runtime = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".to_string());
    let primary = PathBuf::from(&runtime)
        .join("hypr")
        .join(&sig)
        .join(filename);
    if primary.exists() {
        return Some(primary);
    }
    let fallback = PathBuf::from("/tmp/hypr").join(&sig).join(filename);
    if fallback.exists() {
        return Some(fallback);
    }
    None
}

/// Sends a read-only query directly to Hyprland's `.socket.sock`, avoiding `hyprctl` forks.
fn query_socket(cmd: &str) -> Option<String> {
    let sock_path = hypr_socket_path(".socket.sock")?;
    let mut stream = UnixStream::connect(&sock_path).ok()?;
    let timeout = Some(Duration::from_millis(200));
    let _ = stream.set_read_timeout(timeout);
    let _ = stream.set_write_timeout(timeout);
    stream.write_all(cmd.as_bytes()).ok()?;
    let mut out = String::new();
    stream.read_to_string(&mut out).ok()?;
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

fn query_json(socket_cmd: &str, hyprctl_args: &[&str]) -> Option<String> {
    query_socket(socket_cmd).or_else(|| run_cmd("hyprctl", hyprctl_args).ok())
}

pub fn list_workspaces() -> Vec<HyprWorkspace> {
    let Some(out) = query_json("j/workspaces", &["workspaces", "-j"]) else {
        return Vec::new();
    };
    let mut list: Vec<HyprWorkspace> = serde_json::from_str(&out).unwrap_or_default();
    list.retain(|w| w.id > 0);
    list.sort_by_key(|w| w.id);
    list
}

pub fn active_workspace_id() -> i32 {
    let Some(out) = query_json("j/activeworkspace", &["activeworkspace", "-j"]) else {
        return 1;
    };
    serde_json::from_str::<HyprWorkspace>(&out)
        .ok()
        .map(|w| w.id)
        .filter(|&id| id > 0)
        .unwrap_or(1)
}

/// Queries the current workspaces and active workspace directly over Hyprland's IPC socket.
/// Returns `None` if Hyprland cannot be queried (e.g. outside Hyprland or transient IPC error).
pub fn workspace_snapshot() -> Option<WorkspaceSnapshot> {
    let ws_out = query_json("j/workspaces", &["workspaces", "-j"])?;
    let mut workspaces: Vec<HyprWorkspace> = serde_json::from_str(&ws_out).ok()?;
    workspaces.retain(|w| w.id > 0);
    workspaces.sort_by_key(|w| w.id);

    let active_id = query_json("j/activeworkspace", &["activeworkspace", "-j"])
        .and_then(|out| serde_json::from_str::<HyprWorkspace>(&out).ok())
        .map(|w| w.id)
        .filter(|&id| id > 0);

    Some(WorkspaceSnapshot {
        workspaces,
        active_id,
        active_by_monitor: active_workspaces_by_monitor(),
    })
}

pub fn active_window_title() -> String {
    let Some(out) = query_json("j/activewindow", &["activewindow", "-j"]) else {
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
pub(crate) fn hypr_ok(args: &[&str]) -> Result<(), String> {
    let out = run_cmd("hyprctl", args)?;
    let text = out.trim();
    if text.is_empty() || text.eq_ignore_ascii_case("ok") {
        Ok(())
    } else {
        Err(text.to_string())
    }
}

/// Escapes a string for use inside a double-quoted Lua literal.
pub(crate) fn lua_str(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Hyprland >= 0.55 with a Lua config rejects `hyprctl keyword`, so every mutation first tries the
/// Lua API (`hyprctl eval` / `hyprctl dispatch hl.dsp...`) and falls back to the legacy command.
pub(crate) fn lua_then_legacy(lua: &[&str], legacy: &[&str]) -> Result<(), String> {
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
    let lua = format!(
        "hl.dispatch(hl.dsp.focus({{ workspace = {} }}))",
        lua_str(&id)
    );
    lua_then_legacy(&["eval", &lua], &["dispatch", "workspace", &id])
}

/// Moves workspace `workspace` (an id or name) and its windows to monitor `monitor`
/// (a connector name such as `DP-2`).
pub fn move_workspace_to_monitor(workspace: &str, monitor: &str) -> Result<(), String> {
    let lua = format!(
        "hl.dispatch(hl.dsp.workspace.move({{ workspace = {}, monitor = {} }}))",
        lua_str(workspace),
        lua_str(monitor)
    );
    lua_then_legacy(
        &["eval", &lua],
        &["dispatch", "moveworkspacetomonitor", workspace, monitor],
    )
}

/// Connector names of the monitors a workspace can live on (enabled, not mirroring another),
/// left to right.
pub fn workspace_monitors() -> Vec<String> {
    let mut monitors: Vec<HyprMonitor> = list_monitors()
        .into_iter()
        .filter(|m| !m.disabled && !m.is_mirror())
        .collect();
    monitors.sort_by_key(|m| (m.x, m.y, m.id));
    monitors.into_iter().map(|m| m.name).collect()
}

#[derive(Debug, Clone, Deserialize)]
pub struct HyprClientWorkspace {
    #[serde(default)]
    pub id: i32,
    #[serde(default)]
    pub name: String,
}

/// One open window, as reported by `hyprctl clients -j`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HyprClient {
    pub address: String,
    #[serde(default = "default_true")]
    pub mapped: bool,
    pub workspace: HyprClientWorkspace,
    #[serde(default)]
    pub floating: bool,
    #[serde(default)]
    pub class: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub initial_class: String,
    #[serde(default)]
    pub pid: i64,
    #[serde(default)]
    pub xwayland: bool,
    #[serde(default)]
    pub fullscreen: u8,
    /// 0 = the focused window, 1 = the one before it, and so on (-1 = never focused).
    #[serde(default = "default_history", rename = "focusHistoryID")]
    pub focus_history_id: i32,
}

fn default_history() -> i32 {
    -1
}

/// Every mapped window, most recently focused first (never-focused windows last).
pub fn list_clients() -> Vec<HyprClient> {
    let Ok(out) = run_cmd("hyprctl", &["clients", "-j"]) else {
        return Vec::new();
    };
    let mut list: Vec<HyprClient> = serde_json::from_str(&out).unwrap_or_default();
    list.retain(|c| c.mapped && !c.address.is_empty());
    list.sort_by_key(|c| {
        if c.focus_history_id < 0 {
            i32::MAX
        } else {
            c.focus_history_id
        }
    });
    list
}

/// Focuses a window by its `0x…` address, switching to its workspace (and group tab) if needed.
pub fn focus_window(address: &str) -> Result<(), String> {
    let target = format!("address:{address}");
    let lua = format!(
        "hl.dispatch(hl.dsp.focus({{ window = {} }}))",
        lua_str(&target)
    );
    lua_then_legacy(&["eval", &lua], &["dispatch", "focuswindow", &target])
}

pub fn list_monitors() -> Vec<HyprMonitor> {
    let Ok(out) = run_cmd("hyprctl", &["monitors", "all", "-j"]) else {
        return Vec::new();
    };
    let mut monitors: Vec<HyprMonitor> = serde_json::from_str(&out).unwrap_or_default();
    monitors.sort_by_key(|m| m.id);
    monitors
}

impl HyprMonitor {
    /// Whether this output shows another monitor's picture (`mirrorOf` is that monitor's id).
    pub fn is_mirror(&self) -> bool {
        let m = self.mirror_of.trim();
        !m.is_empty() && m != "none" && m != "-1"
    }

    /// Name of the monitor this one mirrors. Hyprland reports the source's id (older versions:
    /// its name), so both are matched against `monitors`.
    pub fn mirror_source_name(&self, monitors: &[HyprMonitor]) -> Option<String> {
        if !self.is_mirror() {
            return None;
        }
        let key = self.mirror_of.trim();
        monitors
            .iter()
            .find(|m| m.id.to_string() == key || m.name == key)
            .map(|m| m.name.clone())
            .or_else(|| Some(key.to_string()))
    }

    /// Logical desktop dimensions `(width, height)`, accounting for scale and 90°/270° rotation.
    pub fn logical_size(&self) -> (f64, f64) {
        let scale = if self.scale.is_finite() && self.scale > 0.1 {
            self.scale
        } else {
            1.0
        };
        let w = (self.width.max(1) as f64) / scale;
        let h = (self.height.max(1) as f64) / scale;
        if self.transform % 2 == 1 {
            (h, w)
        } else {
            (w, h)
        }
    }

    /// Human-friendly monitor label: model/description when present, else connector name.
    pub fn friendly_name(&self) -> String {
        let desc = self.description.trim();
        if !desc.is_empty() {
            return desc.to_string();
        }
        let combined = format!("{} {}", self.make.trim(), self.model.trim());
        let trimmed = combined.trim();
        if !trimmed.is_empty() {
            trimmed.to_string()
        } else {
            self.name.clone()
        }
    }

    /// Physical screen diagonal in inches, when EDID reports physical dimensions in mm.
    pub fn diagonal_inches(&self) -> Option<f64> {
        if self.physical_width == 0 || self.physical_height == 0 {
            return None;
        }
        let w = self.physical_width as f64;
        let h = self.physical_height as f64;
        Some((w * w + h * h).sqrt() / 25.4)
    }

    pub fn is_vrr_capable(&self) -> bool {
        self.vrr
            || self
                .hardware_details
                .as_ref()
                .is_some_and(|d| d.vrr_capable)
    }

    pub fn is_hdr(&self) -> bool {
        self.hardware_details.as_ref().is_some_and(|d| d.hdr)
    }
}

/// Connector names of outputs that currently mirror another monitor. Empty outside Hyprland.
pub fn mirroring_outputs() -> Vec<String> {
    list_monitors()
        .into_iter()
        .filter(HyprMonitor::is_mirror)
        .map(|m| m.name)
        .collect()
}

/// Converts a legacy monitor rule (`name,mode,pos,scale[,transform,N][,mirror,X]` or `name,disable`)
/// into the body of an `hl.monitor({ ... })` Lua table.
fn monitor_rule_to_lua(rule: &str) -> String {
    let parts: Vec<&str> = rule.split(',').map(str::trim).collect();
    let mut fields = vec![format!(
        "output = {}",
        lua_str(parts.first().copied().unwrap_or(""))
    )];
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
        let mut has_mirror = false;
        let mut i = 4;
        while i + 1 < parts.len() {
            match parts[i] {
                "transform" => fields.push(format!("transform = {}", parts[i + 1])),
                "mirror" => {
                    has_mirror = true;
                    fields.push(format!("mirror = {}", lua_str(parts[i + 1])));
                }
                _ => {}
            }
            i += 2;
        }
        // Hyprland's Lua `hl.monitor` merges into the existing rule for `output`, so
        // omitting `mirror` leaves any active mirror intact. Always clear it explicitly
        // when a non-mirror rule is applied.
        if !has_mirror {
            fields.push("mirror = \"\"".to_string());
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
        None => format!(
            "hl.dispatch(hl.dsp.dpms({{ action = {} }}))",
            lua_str(state)
        ),
    };
    lua_then_legacy(&["eval", &lua], &legacy)
}

fn event_socket_path() -> Option<PathBuf> {
    hypr_socket_path(".socket2.sock")
}

/// Spawns a background listener for Hyprland's `.socket2.sock` event stream.
pub fn spawn_event_listener(tx: async_channel::Sender<HyprEvent>) {
    let Some(sock_path) = event_socket_path() else {
        return;
    };

    let _ = std::thread::Builder::new()
        .name("laishell-hypr-events".to_string())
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
                    "workspace" | "workspacev2" | "createworkspace" | "createworkspacev2"
                    | "destroyworkspace" | "destroyworkspacev2" | "moveworkspace"
                    | "moveworkspacev2" | "focusedmon" | "focusedmonv2" | "openwindow"
                    | "closewindow" | "movewindow" | "movewindowv2" => {
                        Some(HyprEvent::WorkspacesChanged)
                    }
                    "activewindow" => {
                        let title = data
                            .split_once(',')
                            .map(|(cls, t)| if t.is_empty() { cls } else { t })
                            .unwrap_or(data)
                            .to_string();
                        Some(HyprEvent::ActiveWindowChanged(title))
                    }
                    "configreloaded" => Some(HyprEvent::ConfigReloaded),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspaces_parse_when_special_workspace_has_no_id() {
        // Newer Hyprland omits `id` for special (scratchpad) workspaces; one such entry
        // must not make the whole list fail to parse.
        let json = r#"[
            {"address":"1","id":1,"type":"normal","name":"1","monitor":"eDP-1","windows":2},
            {"address":"special:magic","type":"special","name":"special:magic","monitor":"eDP-1","windows":1},
            {"address":"10","id":10,"type":"normal","name":"10","monitor":"eDP-1","windows":1}
        ]"#;
        let list: Vec<HyprWorkspace> = serde_json::from_str(json).unwrap();
        let ids: Vec<i32> = list.iter().filter(|w| w.id > 0).map(|w| w.id).collect();
        assert_eq!(ids, vec![1, 10]);

        let ws: HyprClientWorkspace = serde_json::from_str(
            r#"{"address":"special:magic","type":"special","name":"special:magic"}"#,
        )
        .unwrap();
        assert_eq!(ws.id, 0);
        assert_eq!(ws.name, "special:magic");
    }

    fn monitor(name: &str, mirror_of: &str) -> HyprMonitor {
        serde_json::from_value(serde_json::json!({
            "id": 0, "name": name, "width": 1920, "height": 1080, "refreshRate": 60.0,
            "x": 0, "y": 0, "scale": 1.0, "mirrorOf": mirror_of,
        }))
        .unwrap()
    }

    #[test]
    fn mirror_detection_matches_hyprctl_output() {
        // `hyprctl monitors -j` reports the source monitor's id, or "none".
        assert!(monitor("DP-3", "0").is_mirror());
        assert!(!monitor("eDP-1", "none").is_mirror());
        assert!(!monitor("eDP-1", "").is_mirror());
        assert!(!monitor("eDP-1", "-1").is_mirror());
    }
}

#[cfg(test)]
mod mirror_source_tests {
    use super::*;

    #[test]
    fn mirror_source_resolves_id_to_name() {
        let mk = |id: i32, name: &str, mirror: &str| -> HyprMonitor {
            serde_json::from_value(serde_json::json!({
                "id": id, "name": name, "width": 1920, "height": 1080, "refreshRate": 60.0,
                "x": 0, "y": 0, "scale": 1.0, "mirrorOf": mirror,
            }))
            .unwrap()
        };
        let mons = vec![mk(0, "eDP-1", "none"), mk(1, "DP-3", "0")];
        assert_eq!(mons[1].mirror_source_name(&mons).as_deref(), Some("eDP-1"));
        assert_eq!(mons[0].mirror_source_name(&mons), None);
        // Older Hyprland: the source's name instead of its id.
        let old = vec![mk(0, "eDP-1", "none"), mk(1, "DP-3", "eDP-1")];
        assert_eq!(old[1].mirror_source_name(&old).as_deref(), Some("eDP-1"));
    }

    #[test]
    fn monitor_rule_to_lua_clears_or_sets_mirror() {
        assert_eq!(
            monitor_rule_to_lua("DP-4,preferred,auto-right,1.25,transform,3"),
            "hl.monitor({ output = \"DP-4\", disabled = false, mode = \"preferred\", position = \"auto-right\", scale = \"1.25\", transform = 3, mirror = \"\" })"
        );
        assert_eq!(
            monitor_rule_to_lua("DP-4,preferred,auto,1.25,mirror,eDP-1"),
            "hl.monitor({ output = \"DP-4\", disabled = false, mode = \"preferred\", position = \"auto\", scale = \"1.25\", mirror = \"eDP-1\" })"
        );
        assert_eq!(
            monitor_rule_to_lua("DP-4,disable"),
            "hl.monitor({ output = \"DP-4\", disabled = true })"
        );
    }
}
