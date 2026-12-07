//! MPRIS media players via `playerctl`, including cached album art for the launcher's media bar.

use crate::system::run_cmd;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaPlayer {
    /// `playerctl -p` identifier (e.g. `spotify`, `firefox.instance123`).
    pub id: String,
    pub status: String,
    pub artist: String,
    pub title: String,
    /// Local path of the album art (downloaded and cached if the player reports a URL).
    pub art: Option<PathBuf>,
    /// Playback position and track length in microseconds (0 when unknown).
    pub position_us: u64,
    pub length_us: u64,
}

impl MediaPlayer {
    pub fn is_playing(&self) -> bool {
        self.status.eq_ignore_ascii_case("playing")
    }

    /// Same player showing the same track in the same state (ignoring playback position).
    pub fn same_card(&self, other: &Self) -> bool {
        self.id == other.id
            && self.status == other.status
            && self.artist == other.artist
            && self.title == other.title
            && self.art == other.art
    }

    /// Playback progress in `0.0..=1.0` (0 when the length is unknown).
    pub fn progress(&self) -> f64 {
        if self.length_us == 0 {
            0.0
        } else {
            (self.position_us as f64 / self.length_us as f64).clamp(0.0, 1.0)
        }
    }
}

/// Formats microseconds as `m:ss`.
pub fn format_time(us: u64) -> String {
    let s = us / 1_000_000;
    format!("{}:{:02}", s / 60, s % 60)
}

fn art_cache_dir() -> PathBuf {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    base.join("vim-shell").join("media-art")
}

/// Resolves an MPRIS `artUrl` (`file://…` or `http(s)://…`) to a local file, downloading if needed.
fn resolve_art(url: &str) -> Option<PathBuf> {
    let url = url.trim();
    if url.is_empty() {
        return None;
    }
    if let Some(path) = url.strip_prefix("file://") {
        let p = PathBuf::from(path);
        return p.exists().then_some(p);
    }
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return None;
    }
    let mut hasher = DefaultHasher::new();
    url.hash(&mut hasher);
    let dir = art_cache_dir();
    let dest = dir.join(format!("{:016x}", hasher.finish()));
    if dest.exists() {
        return Some(dest);
    }
    std::fs::create_dir_all(&dir).ok()?;
    let tmp = dest.with_extension("part");
    run_cmd(
        "curl",
        &["-sfL", "--max-time", "4", "-o", tmp.to_str()?, url],
    )
    .ok()?;
    std::fs::rename(&tmp, &dest).ok()?;
    Some(dest)
}

/// Lists players that are currently playing or paused (ordered by id), with album art.
/// May block on network for art, so call it off the UI thread.
pub fn list_players() -> Vec<MediaPlayer> {
    query_players(true)
}

/// Same as [`list_players`] but never touches the network (no album art).
pub fn list_players_basic() -> Vec<MediaPlayer> {
    query_players(false)
}

fn query_players(with_art: bool) -> Vec<MediaPlayer> {
    let fmt = "{{playerName}}\t{{status}}\t{{artist}}\t{{title}}\t{{mpris:artUrl}}\t{{playerInstance}}\t{{position}}\t{{mpris:length}}";
    let Ok(out) = run_cmd("playerctl", &["-a", "metadata", "--format", fmt]) else {
        return Vec::new();
    };
    let mut players: Vec<MediaPlayer> = out
        .lines()
        .filter_map(|line| {
            let f: Vec<&str> = line.split('\t').collect();
            if f.len() < 8 {
                return None;
            }
            let status = f[1].trim().to_string();
            if !(status.eq_ignore_ascii_case("playing") || status.eq_ignore_ascii_case("paused")) {
                return None;
            }
            let title = f[3].trim().to_string();
            if title.is_empty() && f[2].trim().is_empty() {
                return None;
            }
            Some(MediaPlayer {
                id: f[5].trim().to_string(),
                status,
                artist: f[2].trim().to_string(),
                title,
                art: if with_art { resolve_art(f[4]) } else { None },
                position_us: f[6].trim().parse().unwrap_or(0),
                length_us: f[7].trim().parse().unwrap_or(0),
            })
        })
        .collect();
    // Stable order (callers decide how to present it) so lists never reshuffle on pause/play.
    players.sort_by(|a, b| a.id.cmp(&b.id));
    players
}

/// Seeks relative to the current position (`secs` may be negative).
pub fn seek(player_id: &str, secs: i32) -> Result<(), String> {
    let arg = if secs >= 0 {
        format!("{secs}+")
    } else {
        format!("{}-", -secs)
    };
    run_cmd("playerctl", &["-p", player_id, "position", &arg]).map(|_| ())
}

/// Sends `play-pause`, `next` or `previous` to a specific player.
pub fn control(player_id: &str, action: &str) -> Result<(), String> {
    run_cmd("playerctl", &["-p", player_id, action]).map(|_| ())
}
