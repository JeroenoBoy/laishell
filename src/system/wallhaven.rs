//! wallhaven.cc search and downloads (`curl`), for the wallpaper picker's online search.
//! Works without an account; an API key (`wallpaper.wallhaven.api_key`) unlocks NSFW purity
//! and your own settings.

use crate::config::{cache_dir, expand_tilde, WallhavenConfig, WallpaperConfig};
use serde::Deserialize;
use std::path::PathBuf;
use std::process::Command;

const API: &str = "https://wallhaven.cc/api/v1/search";

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Thumbs {
    #[serde(default)]
    pub large: String,
    #[serde(default)]
    pub small: String,
}

/// One search result.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Wallpaper {
    pub id: String,
    /// The wallpaper's page on wallhaven.cc.
    #[serde(default)]
    pub url: String,
    /// The full image.
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub resolution: String,
    #[serde(default)]
    pub file_size: u64,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub favorites: u64,
    #[serde(default)]
    pub thumbs: Thumbs,
}

impl Wallpaper {
    /// `jpg` / `png`, from the image URL.
    pub fn extension(&self) -> &str {
        self.path
            .rsplit('.')
            .next()
            .filter(|e| e.len() <= 4)
            .unwrap_or("jpg")
    }

    /// Where its preview is cached.
    pub fn thumb_path(&self) -> PathBuf {
        cache_dir()
            .join("wallhaven")
            .join(format!("{}.jpg", self.id))
    }
}

#[derive(Debug, Default, Deserialize)]
struct Meta {
    #[serde(default)]
    last_page: u32,
}

#[derive(Debug, Deserialize)]
struct Response {
    #[serde(default)]
    data: Vec<Wallpaper>,
    #[serde(default)]
    meta: Meta,
}

/// The search URL for `query` (the API key is sent as a header, not in the URL).
pub fn search_url(query: &str, cfg: &WallhavenConfig, page: u32) -> String {
    let mut params = vec![
        format!("q={}", encode(query)),
        format!("categories={}", cfg.categories),
        format!("purity={}", cfg.purity),
        format!("sorting={}", cfg.sorting),
        format!("page={}", page.max(1)),
    ];
    if cfg.sorting == "toplist" {
        params.push("topRange=1y".to_string());
    }
    if !cfg.atleast.trim().is_empty() {
        params.push(format!("atleast={}", cfg.atleast.trim()));
    }
    if !cfg.ratios.trim().is_empty() {
        params.push(format!("ratios={}", cfg.ratios.trim()));
    }
    format!("{API}?{}", params.join("&"))
}

fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            b' ' => "+".to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn curl(args: &[&str], api_key: Option<&str>) -> Result<Vec<u8>, String> {
    let mut cmd = Command::new("curl");
    cmd.args(["-sSfL", "--max-time", "60"]);
    let header;
    if let Some(key) = api_key.filter(|k| !k.trim().is_empty()) {
        header = format!("X-API-Key: {}", key.trim());
        cmd.args(["-H", &header]);
    }
    let out = cmd.args(args).output().map_err(|e| format!("curl: {e}"))?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if err.contains("401") {
            "wallhaven.cc refused the API key (or NSFW needs one)".to_string()
        } else if err.contains("429") {
            "wallhaven.cc: too many requests, try again in a minute".to_string()
        } else if err.is_empty() {
            "wallhaven.cc did not answer".to_string()
        } else {
            err
        })
    }
}

/// One page of results and the number of pages.
pub fn search(
    query: &str,
    cfg: &WallhavenConfig,
    page: u32,
) -> Result<(Vec<Wallpaper>, u32), String> {
    let body = curl(&[&search_url(query, cfg, page)], cfg.api_key.as_deref())?;
    let r: Response = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
    Ok((r.data, r.meta.last_page.max(1)))
}

/// Downloads `url` to `dest` (through a temporary file, so a broken download leaves nothing).
pub fn download(url: &str, dest: &PathBuf, api_key: Option<&str>) -> Result<(), String> {
    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let tmp = dest.with_extension("part");
    let tmp_s = tmp.to_string_lossy().to_string();
    curl(&["-o", &tmp_s, url], api_key)?;
    std::fs::rename(&tmp, dest).map_err(|e| e.to_string())
}

/// Where downloaded wallpapers go: `wallhaven.download_dir`, else a `wallhaven` folder in the
/// first wallpaper directory (so the picker finds them), else `~/Pictures/Wallpapers/wallhaven`.
pub fn download_dir(cfg: &WallpaperConfig) -> PathBuf {
    if let Some(dir) = cfg
        .wallhaven
        .download_dir
        .as_deref()
        .filter(|d| !d.trim().is_empty())
    {
        return expand_tilde(dir);
    }
    cfg.directories
        .first()
        .map(|d| expand_tilde(d).join("wallhaven"))
        .unwrap_or_else(|| expand_tilde("~/Pictures/Wallpapers/wallhaven"))
}

/// `1.3 MB`.
pub fn size_label(bytes: u64) -> String {
    let mb = bytes as f64 / 1_000_000.0;
    if mb >= 1.0 {
        format!("{mb:.1} MB")
    } else {
        format!("{} KB", bytes / 1000)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_search_urls() {
        let cfg = WallhavenConfig::default();
        let url = search_url("night city & rain", &cfg, 2);
        assert!(url.starts_with("https://wallhaven.cc/api/v1/search?q=night+city+%26+rain"));
        assert!(url.contains("purity=100"));
        assert!(url.contains("page=2"));
        assert!(url.contains("atleast=1920x1080"));
    }

    #[test]
    fn parses_results() {
        let raw = r#"{"data":[{"id":"7396g9","url":"https://wallhaven.cc/w/7396g9",
            "path":"https://w.wallhaven.cc/full/73/wallhaven-7396g9.png","resolution":"4256x2832",
            "file_size":1314329,"thumbs":{"large":"https://th.wallhaven.cc/lg/73/7396g9.jpg"}}],
            "meta":{"current_page":1,"last_page":7}}"#;
        let r: Response = serde_json::from_str(raw).unwrap();
        assert_eq!(r.meta.last_page, 7);
        assert_eq!(r.data[0].extension(), "png");
        assert_eq!(size_label(r.data[0].file_size), "1.3 MB");
    }
}
