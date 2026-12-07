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
}

impl MediaPlayer {
    pub fn is_playing(&self) -> bool {
        self.status.eq_ignore_ascii_case("playing")
    }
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

/// Lists players that are currently playing or paused (playing first). May block on network
/// for album art, so call it off the UI thread.
pub fn list_players() -> Vec<MediaPlayer> {
    let fmt = "{{playerName}}\t{{status}}\t{{artist}}\t{{title}}\t{{mpris:artUrl}}\t{{playerInstance}}";
    let Ok(out) = run_cmd("playerctl", &["-a", "metadata", "--format", fmt]) else {
        return Vec::new();
    };
    let mut players: Vec<MediaPlayer> = out
        .lines()
        .filter_map(|line| {
            let f: Vec<&str> = line.split('\t').collect();
            if f.len() < 6 {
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
                art: resolve_art(f[4]),
            })
        })
        .collect();
    players.sort_by_key(|p| !p.is_playing());
    players
}

/// Sends `play-pause`, `next` or `previous` to a specific player.
pub fn control(player_id: &str, action: &str) -> Result<(), String> {
    run_cmd("playerctl", &["-p", player_id, action]).map(|_| ())
}
