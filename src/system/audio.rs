use crate::system::run_cmd;
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioKind {
    Sink,
    Source,
}

#[derive(Debug, Clone)]
pub struct AudioNode {
    pub id: u32,
    pub name: String,
    pub kind: AudioKind,
    pub volume_pct: u32,
    pub muted: bool,
    pub is_default: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioProfile {
    pub index: u32,
    pub name: String,
    pub description: String,
    pub available: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioRoute {
    pub device_id: u32,
    pub device_desc: String,
    pub index: u32,
    pub name: String,
    pub description: String,
    pub direction: AudioKind,
    pub available: String,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioCard {
    pub device_id: u32,
    pub description: String,
    pub active_profile_index: Option<u32>,
    pub active_profile_desc: String,
    pub profiles: Vec<AudioProfile>,
    pub routes: Vec<AudioRoute>,
}

#[derive(Debug, Clone)]
pub struct MediaStatus {
    pub status: String,
    pub title: String,
    pub artist: String,
}

pub fn list_audio_nodes() -> Vec<AudioNode> {
    let Ok(out) = run_cmd("wpctl", &["status"]) else {
        return Vec::new();
    };
    parse_wpctl_status(&out)
}

pub fn list_audio_cards() -> Vec<AudioCard> {
    let Ok(out) = run_cmd("pw-dump", &[]) else {
        return Vec::new();
    };
    parse_pw_dump_cards(&out)
}

pub fn parse_pw_dump_cards(raw: &str) -> Vec<AudioCard> {
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };

    let mut cards = Vec::new();
    for obj in items {
        if obj.get("type").and_then(Value::as_str) != Some("PipeWire:Interface:Device") {
            continue;
        }
        let Some(device_id) = obj.get("id").and_then(Value::as_u64).map(|v| v as u32) else {
            continue;
        };
        let Some(info) = obj.get("info") else {
            continue;
        };
        let props = info.get("props");
        let media_class = props
            .and_then(|p| p.get("media.class"))
            .and_then(Value::as_str)
            .unwrap_or("");
        if !media_class.contains("Audio") {
            continue;
        }

        let description = props
            .and_then(|p| {
                p.get("device.description")
                    .or_else(|| p.get("device.nick"))
                    .or_else(|| p.get("device.name"))
            })
            .and_then(Value::as_str)
            .unwrap_or("Audio Device")
            .to_string();

        let params = info.get("params");

        let mut active_profile_index = None;
        let mut active_profile_desc = String::new();
        if let Some(arr) = params
            .and_then(|p| p.get("Profile"))
            .and_then(Value::as_array)
        {
            if let Some(first) = arr.first() {
                active_profile_index = first
                    .get("index")
                    .and_then(Value::as_u64)
                    .map(|v| v as u32);
                active_profile_desc = first
                    .get("description")
                    .or_else(|| first.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
            }
        }

        let mut profiles = Vec::new();
        if let Some(arr) = params
            .and_then(|p| p.get("EnumProfile"))
            .and_then(Value::as_array)
        {
            for p in arr {
                let Some(index) = p.get("index").and_then(Value::as_u64).map(|v| v as u32) else {
                    continue;
                };
                let name = p
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let desc = p
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or(&name)
                    .to_string();
                let available = p
                    .get("available")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown")
                    .to_string();
                profiles.push(AudioProfile {
                    index,
                    name,
                    description: desc,
                    available,
                });
            }
        }

        let active_route_indices: Vec<u32> = params
            .and_then(|p| p.get("Route"))
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|r| r.get("index").and_then(Value::as_u64).map(|v| v as u32))
                    .collect()
            })
            .unwrap_or_default();

        let mut routes = Vec::new();
        if let Some(arr) = params
            .and_then(|p| p.get("EnumRoute"))
            .and_then(Value::as_array)
        {
            for r in arr {
                let Some(index) = r.get("index").and_then(Value::as_u64).map(|v| v as u32) else {
                    continue;
                };
                let dir_str = r.get("direction").and_then(Value::as_str).unwrap_or("");
                let direction = match dir_str {
                    "Output" => AudioKind::Sink,
                    "Input" => AudioKind::Source,
                    _ => continue,
                };
                let name = r
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let desc = r
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or(&name)
                    .to_string();
                let available = r
                    .get("available")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown")
                    .to_string();
                routes.push(AudioRoute {
                    device_id,
                    device_desc: description.clone(),
                    index,
                    name,
                    description: desc,
                    direction,
                    available,
                    active: active_route_indices.contains(&index),
                });
            }
        }

        cards.push(AudioCard {
            device_id,
            description,
            active_profile_index,
            active_profile_desc,
            profiles,
            routes,
        });
    }

    cards.sort_by_key(|c| c.device_id);
    cards
}

pub fn parse_wpctl_status(raw: &str) -> Vec<AudioNode> {
    let mut nodes = Vec::new();
    let mut in_audio = false;
    let mut section: Option<AudioKind> = None;

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed == "Audio" {
            in_audio = true;
            section = None;
            continue;
        }
        if matches!(trimmed, "Video" | "Settings") {
            in_audio = false;
            section = None;
            continue;
        }
        if !in_audio {
            continue;
        }

        if trimmed.contains("Sinks:") {
            section = Some(AudioKind::Sink);
            continue;
        }
        if trimmed.contains("Sources:") {
            section = Some(AudioKind::Source);
            continue;
        }
        if trimmed.contains("Devices:")
            || trimmed.contains("Filters:")
            || trimmed.contains("Streams:")
        {
            section = None;
            continue;
        }

        let Some(kind) = section else {
            continue;
        };

        // Strip tree-drawing characters (`│`, `├`, `└`, `─`, spaces)
        let cleaned = line
            .trim_start_matches(['│', '├', '└', '─', ' ', '\t'])
            .trim();
        if cleaned.is_empty() {
            continue;
        }

        let (is_default, rest) = if let Some(after) = cleaned.strip_prefix('*') {
            (true, after.trim())
        } else {
            (false, cleaned)
        };

        let Some((id_str, after_id)) = rest.split_once('.') else {
            continue;
        };
        let Ok(id) = id_str.trim().parse::<u32>() else {
            continue;
        };

        let (name_part, meta_part) = match after_id.rsplit_once('[') {
            Some((n, m)) => (n.trim(), Some(m.trim_end_matches(']'))),
            None => (after_id.trim(), None),
        };

        let mut volume_pct = 0u32;
        let mut muted = false;
        if let Some(meta) = meta_part {
            muted = meta.contains("MUTED");
            if let Some(vol_idx) = meta.find("vol:") {
                let after_vol = meta[vol_idx + 4..].trim();
                let num_str = after_vol.split_whitespace().next().unwrap_or("0");
                if let Ok(v) = num_str.parse::<f64>() {
                    volume_pct = (v * 100.0).round() as u32;
                }
            }
        }

        nodes.push(AudioNode {
            id,
            name: name_part.to_string(),
            kind,
            volume_pct,
            muted,
            is_default,
        });
    }

    nodes
}

pub fn set_default(id: u32) -> Result<String, String> {
    run_cmd("wpctl", &["set-default", &id.to_string()])?;
    Ok(format!("Set audio device #{id} as default"))
}

pub fn set_default_by_query(kind: AudioKind, query: &str) -> Result<String, String> {
    let q = query.trim();
    if let Ok(id) = q.parse::<u32>() {
        return set_default(id);
    }
    let q_lower = q.to_lowercase();
    let nodes = list_audio_nodes();
    if let Some(node) = nodes
        .iter()
        .find(|n| n.kind == kind && n.name.to_lowercase().contains(&q_lower))
    {
        set_default(node.id)?;
        return Ok(format!("Default {} → {}", kind_label(kind), node.name));
    }
    // Also check routes (e.g. `:sink headphones` or `:source headset`)
    let cards = list_audio_cards();
    for card in cards {
        if let Some(route) = card.routes.iter().find(|r| {
            r.direction == kind
                && (r.description.to_lowercase().contains(&q_lower)
                    || r.name.to_lowercase().contains(&q_lower))
        }) {
            return set_route(route.device_id, route.index, &route.description);
        }
    }
    Err(format!("No {} matching `{q}` found", kind_label(kind)))
}

fn kind_label(kind: AudioKind) -> &'static str {
    match kind {
        AudioKind::Sink => "output",
        AudioKind::Source => "input",
    }
}

pub fn set_route(device_id: u32, route_index: u32, label: &str) -> Result<String, String> {
    run_cmd(
        "wpctl",
        &[
            "set-route",
            &device_id.to_string(),
            &route_index.to_string(),
        ],
    )?;
    Ok(format!("Audio port → {label}"))
}

pub fn set_profile(device_id: u32, profile_index: u32, label: &str) -> Result<String, String> {
    run_cmd(
        "wpctl",
        &[
            "set-profile",
            &device_id.to_string(),
            &profile_index.to_string(),
        ],
    )?;
    Ok(format!("Audio profile → {label}"))
}

pub fn adjust_volume(target: &str, delta_pct: i32) -> Result<String, String> {
    let arg = if delta_pct >= 0 {
        format!("{}%+", delta_pct)
    } else {
        format!("{}%-", delta_pct.unsigned_abs())
    };
    run_cmd("wpctl", &["set-volume", "-l", "1.5", target, &arg])?;
    Ok(format!("Volume adjusted ({arg})"))
}

pub fn set_volume_pct(target: &str, pct: u32) -> Result<String, String> {
    let clamped = pct.min(150);
    let arg = format!("{clamped}%");
    run_cmd("wpctl", &["set-volume", "-l", "1.5", target, &arg])?;
    Ok(format!("Volume set to {clamped}%"))
}

pub fn set_volume_arg(target: &str, arg: &str) -> Result<String, String> {
    let trimmed = arg.trim();
    if trimmed.eq_ignore_ascii_case("mute") || trimmed.eq_ignore_ascii_case("toggle") {
        return toggle_mute(target);
    }
    if let Some(rest) = trimmed.strip_prefix('+') {
        let delta = rest
            .trim_end_matches('%')
            .parse::<i32>()
            .map_err(|_| "Invalid volume delta".to_string())?;
        adjust_volume(target, delta)
    } else if let Some(rest) = trimmed.strip_prefix('-') {
        let delta = rest
            .trim_end_matches('%')
            .parse::<i32>()
            .map_err(|_| "Invalid volume delta".to_string())?;
        adjust_volume(target, -delta)
    } else {
        let pct = trimmed
            .trim_end_matches('%')
            .parse::<u32>()
            .map_err(|_| "Invalid volume percentage (0-150)".to_string())?;
        set_volume_pct(target, pct)
    }
}

pub fn toggle_mute(target: &str) -> Result<String, String> {
    run_cmd("wpctl", &["set-mute", target, "toggle"])?;
    Ok("Toggled mute".to_string())
}

pub fn default_sink_summary() -> (String, String, bool) {
    if let Ok(out) = run_cmd("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"]) {
        // Output: "Volume: 0.22 [MUTED]" or "Volume: 0.50"
        let muted = out.contains("MUTED");
        let pct = out
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse::<f64>().ok())
            .map(|v| (v * 100.0).round() as u32)
            .unwrap_or(0);
        let icon = if muted || pct == 0 {
            "󰖁"
        } else if pct < 40 {
            "󰕿"
        } else if pct < 75 {
            "󰖀"
        } else {
            "󰕾"
        };
        let text = if muted {
            format!("{pct}% M")
        } else {
            format!("{pct}%")
        };
        return (icon.to_string(), text, muted);
    }
    ("󰖁".to_string(), "--".to_string(), true)
}

pub fn media_status() -> Option<MediaStatus> {
    let status = run_cmd("playerctl", &["status"]).ok()?.trim().to_string();
    if status.is_empty() {
        return None;
    }
    let title = run_cmd("playerctl", &["metadata", "title"])
        .unwrap_or_default()
        .trim()
        .to_string();
    let artist = run_cmd("playerctl", &["metadata", "artist"])
        .unwrap_or_default()
        .trim()
        .to_string();
    Some(MediaStatus {
        status,
        title,
        artist,
    })
}

pub fn media_action(action: &str) -> Result<String, String> {
    run_cmd("playerctl", &[action])?;
    Ok(format!("Media: {action}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_wpctl_status_output() {
        let sample = r#"
Audio
 ├─ Devices:
 │      45. Radeon High Definition Audio Controller [alsa]
 │  
 ├─ Sinks:
 │  *   50. Ryzen HD Audio Controller Analog Stereo [vol: 0.22 MUTED]
 │      52. External USB DAC [vol: 0.80]
 │  
 ├─ Sources:
 │  *   51. Ryzen HD Audio Controller Analog Stereo [vol: 0.55]
 │  
 └─ Streams:
"#;
        let nodes = parse_wpctl_status(sample);
        assert_eq!(nodes.len(), 3);
        assert_eq!(nodes[0].id, 50);
        assert!(nodes[0].is_default);
        assert!(nodes[0].muted);
        assert_eq!(nodes[0].volume_pct, 22);
        assert_eq!(nodes[0].kind, AudioKind::Sink);

        assert_eq!(nodes[1].id, 52);
        assert!(!nodes[1].is_default);
        assert!(!nodes[1].muted);
        assert_eq!(nodes[1].volume_pct, 80);

        assert_eq!(nodes[2].id, 51);
        assert_eq!(nodes[2].kind, AudioKind::Source);
        assert_eq!(nodes[2].volume_pct, 55);
    }

    #[test]
    fn parses_pw_dump_cards_and_routes() {
        let sample = r#"
[
  {
    "id": 46,
    "type": "PipeWire:Interface:Device",
    "info": {
      "props": {
        "media.class": "Audio/Device",
        "device.description": "Ryzen HD Audio Controller"
      },
      "params": {
        "Profile": [{"index": 1, "name": "duplex", "description": "Analog Stereo Duplex"}],
        "EnumProfile": [
          {"index": 0, "name": "off", "description": "Off", "available": "yes"},
          {"index": 1, "name": "duplex", "description": "Analog Stereo Duplex", "available": "yes"}
        ],
        "Route": [{"index": 2, "device": 3}],
        "EnumRoute": [
          {"index": 0, "name": "mic", "description": "Internal Microphone", "direction": "Input", "available": "unknown"},
          {"index": 2, "name": "spk", "description": "Speakers", "direction": "Output", "available": "unknown"},
          {"index": 3, "name": "hp", "description": "Headphones", "direction": "Output", "available": "no"}
        ]
      }
    }
  }
]
"#;
        let cards = parse_pw_dump_cards(sample);
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].device_id, 46);
        assert_eq!(cards[0].active_profile_index, Some(1));
        assert_eq!(cards[0].profiles.len(), 2);
        assert_eq!(cards[0].routes.len(), 3);
        assert!(cards[0].routes[1].active);
        assert_eq!(cards[0].routes[1].description, "Speakers");
        assert_eq!(cards[0].routes[0].direction, AudioKind::Source);
    }
}
