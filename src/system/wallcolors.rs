//! Wallpaper colour extraction for the `pywal` theme, so it works without pywal installed.
//!
//! Each time a wallpaper is applied its static image is sampled, clustered (k-means) and turned
//! into a palette, written as a pywal-format `colors.json` in the laishell cache. The theme reads
//! whichever is newer: this file or pywal's own `~/.cache/wal/colors.json`, so running `wal`
//! by hand still takes over until the next wallpaper change.

use crate::config::{cache_dir, RuntimeState, WallpaperConfig};
use crate::system::wallpaper::{discover_wallpapers, WallpaperEntry};
use gtk4::gdk_pixbuf::Pixbuf;
use std::fs;
use std::path::{Path, PathBuf};

/// Width the wallpaper is decoded at; plenty for picking a dozen colours.
const SAMPLE_WIDTH: i32 = 96;
const CLUSTERS: usize = 8;

/// `~/.cache/laishell/wallpaper-colors.json`.
pub fn colors_path() -> PathBuf {
    cache_dir().join("wallpaper-colors.json")
}

/// Regenerates the colours for a just-applied wallpaper. Video-only entries have no still
/// image to sample, so they keep the previous colours.
pub fn generate_for_entry(entry: &WallpaperEntry) {
    if let Some(img) = entry.static_path.as_deref() {
        if let Err(e) = generate(img) {
            eprintln!("laishell: wallpaper colours: {e}");
        }
    }
}

/// Generates colours for the active wallpaper when none have been generated yet.
pub fn ensure(cfg: &WallpaperConfig) {
    if colors_path().is_file() {
        return;
    }
    let Some(id) = RuntimeState::load().active_wallpaper else {
        return;
    };
    if let Some(entry) = discover_wallpapers(cfg).into_iter().find(|w| w.id == id) {
        generate_for_entry(&entry);
    }
}

fn generate(image: &Path) -> Result<(), String> {
    let pixels = sample(image)?;
    let json = palette_json(&pixels, image).ok_or("image has no pixels")?;
    let path = colors_path();
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    // Write then rename, so the daemon's file monitor never reads a half-written file.
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json).map_err(|e| e.to_string())?;
    fs::rename(&tmp, &path).map_err(|e| e.to_string())
}

fn sample(image: &Path) -> Result<Vec<[f64; 3]>, String> {
    let pb = Pixbuf::from_file_at_scale(image, SAMPLE_WIDTH, -1, true)
        .map_err(|e| format!("{}: {e}", image.display()))?;
    let (w, h) = (pb.width() as usize, pb.height() as usize);
    let stride = pb.rowstride() as usize;
    let n = pb.n_channels() as usize;
    let bytes = pb.read_pixel_bytes();
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let i = y * stride + x * n;
            if let Some(px) = bytes.get(i..i + 3) {
                out.push([px[0] as f64, px[1] as f64, px[2] as f64]);
            }
        }
    }
    Ok(out)
}

/// Builds the pywal-format JSON from sampled pixels.
fn palette_json(pixels: &[[f64; 3]], image: &Path) -> Option<String> {
    let p = derive_palette(pixels)?;
    let colors: serde_json::Map<String, serde_json::Value> = [
        &p.bg,
        &p.danger,
        &p.success,
        &p.warning,
        &p.accent,
        &p.accent2,
        &p.accent2,
        &p.fg,
        &p.bright_bg,
        &p.danger,
        &p.success,
        &p.warning,
        &p.accent,
        &p.accent2,
        &p.accent2,
        &p.fg,
    ]
    .iter()
    .enumerate()
    .map(|(i, c)| (format!("color{i}"), serde_json::Value::from(c.as_str())))
    .collect();
    let json = serde_json::json!({
        "wallpaper": image.to_string_lossy(),
        "special": { "background": p.bg, "foreground": p.fg, "cursor": p.accent },
        "colors": colors,
    });
    serde_json::to_string_pretty(&json).ok()
}

#[derive(Debug)]
struct Derived {
    bg: String,
    bright_bg: String,
    fg: String,
    accent: String,
    accent2: String,
    success: String,
    warning: String,
    danger: String,
}

/// Dark background and light text tinted with the image's dominant hue, the two most vivid
/// image colours as accents, and status colours that keep their meaning (green / amber / red)
/// but borrow an image hue when one is close. Accents are pulled into a lightness band that
/// reads on the dark background.
fn derive_palette(pixels: &[[f64; 3]]) -> Option<Derived> {
    let clusters = kmeans(pixels, CLUSTERS)?;
    let total: f64 = clusters.iter().map(|c| c.1).sum::<f64>().max(1.0);
    let hsl: Vec<([f64; 3], f64)> = clusters
        .iter()
        .map(|(rgb, n)| (rgb_to_hsl(*rgb), n / total))
        .collect();

    let dominant = hsl.iter().max_by(|a, b| a.1.total_cmp(&b.1))?.0;
    let bg = [dominant[0], dominant[1].min(0.30), 0.09];
    let fg = [dominant[0], dominant[1].min(0.20), 0.90];

    // Most vivid first: saturation, weighted by how much of the image the colour covers.
    let mut ranked: Vec<([f64; 3], f64)> = hsl
        .iter()
        .filter(|(c, _)| c[2] > 0.06 && c[2] < 0.97)
        .map(|(c, w)| (*c, c[1] * w.sqrt()))
        .collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    let vivid: Vec<[f64; 3]> = ranked.into_iter().map(|(c, _)| c).collect();
    let readable = |c: [f64; 3]| [c[0], c[1].clamp(0.40, 0.85), c[2].clamp(0.62, 0.75)];

    let accent = vivid
        .first()
        .map_or([dominant[0], 0.5, 0.68], |c| readable(*c));
    let accent2 = vivid
        .iter()
        .skip(1)
        .find(|c| hue_distance(c[0], accent[0]) >= 25.0)
        .map(|c| readable(*c))
        .unwrap_or([(accent[0] + 40.0) % 360.0, accent[1], accent[2]]);

    // Semantic hue, nudged to an image hue within 20°.
    let status = |hue: f64| {
        let h = hsl
            .iter()
            .filter(|(c, _)| c[1] > 0.25)
            .map(|(c, _)| c[0])
            .find(|h| hue_distance(*h, hue) <= 20.0)
            .unwrap_or(hue);
        hsl_to_hex([h, 0.65, 0.65])
    };

    Some(Derived {
        bg: hsl_to_hex(bg),
        bright_bg: hsl_to_hex([bg[0], bg[1], 0.30]),
        fg: hsl_to_hex(fg),
        accent: hsl_to_hex(accent),
        accent2: hsl_to_hex(accent2),
        success: status(130.0),
        warning: status(40.0),
        danger: status(355.0),
    })
}

/// k-means over RGB, seeded deterministically from luminance-sorted pixels so the same
/// wallpaper always gives the same palette. Returns `(centroid, pixel count)` per cluster.
fn kmeans(pixels: &[[f64; 3]], k: usize) -> Option<Vec<([f64; 3], f64)>> {
    if pixels.is_empty() {
        return None;
    }
    let luma = |p: &[f64; 3]| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2];
    let mut sorted = pixels.to_vec();
    sorted.sort_by(|a, b| luma(a).total_cmp(&luma(b)));
    let mut centroids: Vec<[f64; 3]> = (0..k)
        .map(|i| sorted[(i * 2 + 1) * sorted.len() / (k * 2)])
        .collect();

    let mut counts = vec![0.0; k];
    for _ in 0..12 {
        let mut sums = vec![[0.0; 3]; k];
        counts = vec![0.0; k];
        for p in pixels {
            let nearest = (0..k)
                .min_by(|&a, &b| dist2(p, &centroids[a]).total_cmp(&dist2(p, &centroids[b])))
                .unwrap_or(0);
            for c in 0..3 {
                sums[nearest][c] += p[c];
            }
            counts[nearest] += 1.0;
        }
        for i in 0..k {
            if counts[i] > 0.0 {
                centroids[i] = [
                    sums[i][0] / counts[i],
                    sums[i][1] / counts[i],
                    sums[i][2] / counts[i],
                ];
            }
        }
    }
    Some(
        centroids
            .into_iter()
            .zip(counts)
            .filter(|(_, n)| *n > 0.0)
            .collect(),
    )
}

fn dist2(a: &[f64; 3], b: &[f64; 3]) -> f64 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)
}

fn hue_distance(a: f64, b: f64) -> f64 {
    let d = (a - b).abs() % 360.0;
    d.min(360.0 - d)
}

/// RGB (0–255) to HSL (hue in degrees, saturation and lightness 0–1).
fn rgb_to_hsl(rgb: [f64; 3]) -> [f64; 3] {
    let [r, g, b] = rgb.map(|c| c / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let d = max - min;
    if d < 1e-9 {
        return [0.0, 0.0, l];
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    let h = if max == r {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    [h, s.clamp(0.0, 1.0), l]
}

fn hsl_to_hex([h, s, l]: [f64; 3]) -> String {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = h.rem_euclid(360.0) / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    let to = |v: f64| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    format!("#{:02x}{:02x}{:02x}", to(r), to(g), to(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lightness(hex: &str) -> f64 {
        let v = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).unwrap() as f64;
        rgb_to_hsl([v(1), v(3), v(5)])[2]
    }

    #[test]
    fn hsl_round_trips() {
        for hex in ["#ff0000", "#3366cc", "#808080", "#fbf1c7"] {
            let v = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).unwrap() as f64;
            assert_eq!(hsl_to_hex(rgb_to_hsl([v(1), v(3), v(5)])), hex);
        }
    }

    #[test]
    fn derives_a_dark_readable_palette_from_a_blue_and_orange_image() {
        let mut px = vec![[20.0, 40.0, 110.0]; 700];
        px.extend(vec![[240.0, 140.0, 30.0]; 200]);
        px.extend(vec![[200.0, 210.0, 230.0]; 100]);
        let p = derive_palette(&px).unwrap();

        assert!(lightness(&p.bg) < 0.15, "bg {}", p.bg);
        assert!(lightness(&p.fg) > 0.85, "fg {}", p.fg);
        let hue = |hex: &str| {
            let v = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).unwrap() as f64;
            rgb_to_hsl([v(1), v(3), v(5)])[0]
        };
        // The dominant, saturated blue leads; the orange becomes the second accent.
        assert!(
            hue_distance(hue(&p.accent), 225.0) < 15.0,
            "accent {}",
            p.accent
        );
        assert!(
            hue_distance(hue(&p.accent2), 33.0) < 15.0,
            "accent2 {}",
            p.accent2
        );
        assert!((0.6..=0.76).contains(&lightness(&p.accent2)));
    }

    #[test]
    fn writes_pywal_format_that_the_theme_can_read() {
        let px = vec![
            [30.0, 30.0, 30.0],
            [200.0, 60.0, 90.0],
            [90.0, 200.0, 120.0],
        ];
        let json = palette_json(&px, Path::new("/tmp/w.png")).unwrap();
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert!(v["special"]["background"]
            .as_str()
            .unwrap()
            .starts_with('#'));
        assert!(v["colors"]["color15"].is_string());
        assert_eq!(v["wallpaper"], "/tmp/w.png");
    }

    #[test]
    fn grey_image_still_gives_a_palette() {
        assert!(derive_palette(&vec![[128.0, 128.0, 128.0]; 50]).is_some());
        assert!(derive_palette(&[]).is_none());
    }
}
