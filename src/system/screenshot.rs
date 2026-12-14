//! Screenshots: capture every output with `grim`, describe monitors and windows in layout
//! coordinates (from `hyprctl`), crop the selection and save it as a PNG.

use crate::system::run_cmd;
use serde::Deserialize;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// What a click (or `Enter`) picks in the screenshot picker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ShotMode {
    /// Drag a rectangle.
    #[default]
    Region,
    /// The window under the pointer.
    Window,
    /// The monitor under the pointer.
    Screen,
}

impl ShotMode {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "region" | "area" | "cut" | "snip" | "rect" | "r" => Some(Self::Region),
            "window" | "win" | "w" => Some(Self::Window),
            "screen" | "monitor" | "output" | "display" | "s" => Some(Self::Screen),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Region => "Region",
            Self::Window => "Window",
            Self::Screen => "Screen",
        }
    }
}

/// What `:screenshot <arg>` asks for: open the picker in a mode, or save every screen at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShotRequest {
    Pick(Option<ShotMode>),
    AllScreens,
}

impl ShotRequest {
    pub fn parse(arg: &str) -> Result<Self, String> {
        let a = arg.trim();
        if a.is_empty() {
            return Ok(Self::Pick(None));
        }
        if matches!(
            a.to_ascii_lowercase().as_str(),
            "all" | "full" | "everything"
        ) {
            return Ok(Self::AllScreens);
        }
        ShotMode::parse(a)
            .map(|m| Self::Pick(Some(m)))
            .ok_or_else(|| format!("Unknown screenshot mode `{a}` (region, window, screen, all)"))
    }
}

/// A captured image: tightly packed 8-bit RGB rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

impl Frame {
    pub fn stride(&self) -> usize {
        self.width as usize * 3
    }

    /// The pixels inside `rect` (in this frame's pixels, clamped to the frame).
    pub fn crop(&self, rect: PixelRect) -> Frame {
        let x0 = rect.x.min(self.width);
        let y0 = rect.y.min(self.height);
        let x1 = rect.x.saturating_add(rect.w).min(self.width);
        let y1 = rect.y.saturating_add(rect.h).min(self.height);
        let (w, h) = (x1 - x0, y1 - y0);
        let mut rgb = Vec::with_capacity(w as usize * h as usize * 3);
        let stride = self.stride();
        for row in y0..y1 {
            let start = row as usize * stride + x0 as usize * 3;
            rgb.extend_from_slice(&self.rgb[start..start + w as usize * 3]);
        }
        Frame {
            width: w,
            height: h,
            rgb,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// A rectangle in logical layout coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }

    /// The rectangle spanned by two corners, in any order.
    pub fn from_points(a: (f64, f64), b: (f64, f64)) -> Self {
        Self {
            x: a.0.min(b.0),
            y: a.1.min(b.1),
            w: (a.0 - b.0).abs(),
            h: (a.1 - b.1).abs(),
        }
    }

    pub fn contains(&self, px: f64, py: f64) -> bool {
        px >= self.x && py >= self.y && px < self.x + self.w && py < self.y + self.h
    }

    pub fn intersect(&self, o: &Rect) -> Option<Rect> {
        let x0 = self.x.max(o.x);
        let y0 = self.y.max(o.y);
        let x1 = (self.x + self.w).min(o.x + o.w);
        let y1 = (self.y + self.h).min(o.y + o.h);
        (x1 > x0 && y1 > y0).then(|| Rect::new(x0, y0, x1 - x0, y1 - y0))
    }

    pub fn translate(&self, dx: f64, dy: f64) -> Rect {
        Rect::new(self.x + dx, self.y + dy, self.w, self.h)
    }

    /// Converts a rectangle in logical units to pixels at `scale` (rounded outwards).
    pub fn to_pixels(&self, scale_x: f64, scale_y: f64) -> PixelRect {
        let x0 = (self.x * scale_x).floor().max(0.0);
        let y0 = (self.y * scale_y).floor().max(0.0);
        let x1 = ((self.x + self.w) * scale_x).ceil().max(x0);
        let y1 = ((self.y + self.h) * scale_y).ceil().max(y0);
        PixelRect {
            x: x0 as u32,
            y: y0 as u32,
            w: (x1 - x0) as u32,
            h: (y1 - y0) as u32,
        }
    }
}

/// An enabled monitor in logical layout coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct ShotMonitor {
    pub name: String,
    pub rect: Rect,
    pub focused: bool,
    /// Workspaces shown on it (the active one and an open special workspace).
    pub workspaces: Vec<i32>,
}

/// A window that can be picked, in logical layout coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct ShotWindow {
    pub title: String,
    pub class: String,
    pub rect: Rect,
}

#[derive(Deserialize)]
struct RawWorkspaceRef {
    #[serde(default)]
    id: i32,
    #[serde(default)]
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawMonitor {
    name: String,
    width: u32,
    height: u32,
    #[serde(default)]
    x: i32,
    #[serde(default)]
    y: i32,
    #[serde(default = "one")]
    scale: f64,
    #[serde(default)]
    transform: u8,
    #[serde(default)]
    focused: bool,
    #[serde(default)]
    disabled: bool,
    active_workspace: Option<RawWorkspaceRef>,
    special_workspace: Option<RawWorkspaceRef>,
}

fn one() -> f64 {
    1.0
}

fn yes() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawClient {
    #[serde(default = "yes")]
    mapped: bool,
    #[serde(default)]
    hidden: bool,
    /// Newer Hyprland: whether any part is on screen (scrolling layouts park windows off-screen).
    #[serde(default = "yes")]
    visible: bool,
    #[serde(default)]
    at: [f64; 2],
    #[serde(default)]
    size: [f64; 2],
    workspace: RawWorkspaceRef,
    #[serde(default)]
    floating: bool,
    #[serde(default)]
    fullscreen: u8,
    #[serde(default)]
    pinned: bool,
    #[serde(default)]
    class: String,
    #[serde(default)]
    title: String,
    #[serde(default = "minus_one", rename = "focusHistoryID")]
    focus_history_id: i32,
}

fn minus_one() -> i32 {
    -1
}

/// Parses `hyprctl monitors -j`, skipping disabled outputs.
pub fn parse_monitors(json: &str) -> Result<Vec<ShotMonitor>, String> {
    let raw: Vec<RawMonitor> =
        serde_json::from_str(json).map_err(|e| format!("Unexpected hyprctl output: {e}"))?;
    Ok(raw
        .into_iter()
        .filter(|m| !m.disabled)
        .map(|m| {
            let scale = if m.scale.is_finite() && m.scale > 0.1 {
                m.scale
            } else {
                1.0
            };
            let (mut w, mut h) = (f64::from(m.width) / scale, f64::from(m.height) / scale);
            if m.transform % 2 == 1 {
                std::mem::swap(&mut w, &mut h);
            }
            let mut workspaces = Vec::new();
            for ws in [m.active_workspace, m.special_workspace]
                .into_iter()
                .flatten()
            {
                if ws.id != 0 && !ws.name.is_empty() {
                    workspaces.push(ws.id);
                }
            }
            ShotMonitor {
                name: m.name,
                rect: Rect::new(f64::from(m.x), f64::from(m.y), w.round(), h.round()),
                focused: m.focused,
                workspaces,
            }
        })
        .collect())
}

/// Parses `hyprctl clients -j` into the windows on screen, topmost first.
pub fn parse_windows(json: &str, monitors: &[ShotMonitor]) -> Result<Vec<ShotWindow>, String> {
    let raw: Vec<RawClient> =
        serde_json::from_str(json).map_err(|e| format!("Unexpected hyprctl output: {e}"))?;
    let shown: Vec<i32> = monitors
        .iter()
        .flat_map(|m| m.workspaces.iter().copied())
        .collect();
    let mut list: Vec<RawClient> = raw
        .into_iter()
        .filter(|c| c.mapped && !c.hidden && c.visible && c.size[0] > 0.0 && c.size[1] > 0.0)
        .filter(|c| c.pinned || shown.contains(&c.workspace.id))
        .collect();
    // Hyprland doesn't report stacking order: fullscreen above floating above tiled, and the
    // more recently focused window above the others within each layer.
    list.sort_by_key(|c| {
        let layer = if c.fullscreen > 0 {
            0
        } else if c.floating || c.pinned {
            1
        } else {
            2
        };
        let recency = if c.focus_history_id < 0 {
            i32::MAX
        } else {
            c.focus_history_id
        };
        (layer, recency)
    });
    Ok(list
        .into_iter()
        .map(|c| ShotWindow {
            title: c.title,
            class: c.class,
            rect: Rect::new(c.at[0], c.at[1], c.size[0], c.size[1]),
        })
        .collect())
}

pub fn list_monitors() -> Result<Vec<ShotMonitor>, String> {
    parse_monitors(&run_cmd("hyprctl", &["monitors", "-j"])?)
}

pub fn list_windows(monitors: &[ShotMonitor]) -> Vec<ShotWindow> {
    run_cmd("hyprctl", &["clients", "-j"])
        .ok()
        .and_then(|out| parse_windows(&out, monitors).ok())
        .unwrap_or_default()
}

/// Reads a binary PPM (`P6`, 8-bit), as written by `grim -t ppm`.
pub fn parse_ppm(bytes: &[u8]) -> Result<Frame, String> {
    let mut pos = 0;
    let mut fields = Vec::with_capacity(4);
    while fields.len() < 4 {
        // Skip whitespace and comments
        while pos < bytes.len() {
            match bytes[pos] {
                b'#' => {
                    while pos < bytes.len() && bytes[pos] != b'\n' {
                        pos += 1;
                    }
                }
                c if c.is_ascii_whitespace() => pos += 1,
                _ => break,
            }
        }
        let start = pos;
        while pos < bytes.len() && !bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if start == pos {
            return Err("Truncated screenshot header".into());
        }
        fields.push(String::from_utf8_lossy(&bytes[start..pos]).to_string());
    }
    // Exactly one whitespace byte separates the header from the pixels
    pos += 1;
    if fields[0] != "P6" {
        return Err(format!("Unsupported screenshot format `{}`", fields[0]));
    }
    let num = |s: &str| s.parse::<u32>().map_err(|_| format!("Bad PPM value `{s}`"));
    let (width, height, max) = (num(&fields[1])?, num(&fields[2])?, num(&fields[3])?);
    if max != 255 {
        return Err("Only 8-bit screenshots are supported".into());
    }
    let len = width as usize * height as usize * 3;
    let rgb = bytes
        .get(pos..pos + len)
        .ok_or("Screenshot is shorter than its header says")?
        .to_vec();
    Ok(Frame { width, height, rgb })
}

/// Captures one output with `grim` (without the cursor).
pub fn capture_output(name: &str) -> Result<Frame, String> {
    let mut child = Command::new("grim")
        .args(["-t", "ppm", "-o", name, "-"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Could not run grim ({e}). Is it installed?"))?;
    let mut bytes = Vec::new();
    if let Some(mut out) = child.stdout.take() {
        out.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    if !status.success() {
        let mut err = String::new();
        if let Some(mut e) = child.stderr.take() {
            let _ = e.read_to_string(&mut err);
        }
        return Err(format!("grim failed on {name}: {}", err.trim()));
    }
    parse_ppm(&bytes)
}

/// Every monitor drawn into one image at the highest pixel density among them.
/// `parts` pairs each monitor's layout rectangle with its capture.
pub fn compose(parts: &[(Rect, &Frame)]) -> Option<Frame> {
    let density = parts
        .iter()
        .map(|(r, f)| f64::from(f.width) / r.w.max(1.0))
        .fold(0.0_f64, f64::max);
    let x0 = parts.iter().map(|(r, _)| r.x).fold(f64::INFINITY, f64::min);
    let y0 = parts.iter().map(|(r, _)| r.y).fold(f64::INFINITY, f64::min);
    let x1 = parts
        .iter()
        .map(|(r, _)| r.x + r.w)
        .fold(f64::NEG_INFINITY, f64::max);
    let y1 = parts
        .iter()
        .map(|(r, _)| r.y + r.h)
        .fold(f64::NEG_INFINITY, f64::max);
    if parts.is_empty() || density <= 0.0 {
        return None;
    }
    let width = ((x1 - x0) * density).round() as u32;
    let height = ((y1 - y0) * density).round() as u32;
    let mut out = Frame {
        width,
        height,
        rgb: vec![0; width as usize * height as usize * 3],
    };
    let stride = out.stride();
    for (rect, frame) in parts {
        let dst = Rect::new(rect.x - x0, rect.y - y0, rect.w, rect.h).to_pixels(density, density);
        if dst.w == 0 || dst.h == 0 || frame.width == 0 || frame.height == 0 {
            continue;
        }
        let src_stride = frame.stride();
        for dy in 0..dst.h {
            let ty = dst.y + dy;
            if ty >= height {
                break;
            }
            let sy = (u64::from(dy) * u64::from(frame.height) / u64::from(dst.h)) as usize;
            for dx in 0..dst.w {
                let tx = dst.x + dx;
                if tx >= width {
                    break;
                }
                let sx = (u64::from(dx) * u64::from(frame.width) / u64::from(dst.w)) as usize;
                let s = sy * src_stride + sx * 3;
                let d = ty as usize * stride + tx as usize * 3;
                out.rgb[d..d + 3].copy_from_slice(&frame.rgb[s..s + 3]);
            }
        }
    }
    Some(out)
}

/// The pixels under `rect` (layout coordinates). A rectangle inside one monitor is cut from that
/// monitor's capture at its own density; one spanning monitors is cut from [`compose`].
pub fn crop_global(parts: &[(Rect, &Frame)], rect: Rect) -> Option<Frame> {
    for (mon, frame) in parts {
        if mon.intersect(&rect) == Some(rect) {
            let local = rect.translate(-mon.x, -mon.y);
            let (sx, sy) = (
                f64::from(frame.width) / mon.w.max(1.0),
                f64::from(frame.height) / mon.h.max(1.0),
            );
            return Some(frame.crop(local.to_pixels(sx, sy)));
        }
    }
    let whole = compose(parts)?;
    let x0 = parts.iter().map(|(r, _)| r.x).fold(f64::INFINITY, f64::min);
    let y0 = parts.iter().map(|(r, _)| r.y).fold(f64::INFINITY, f64::min);
    let x1 = parts
        .iter()
        .map(|(r, _)| r.x + r.w)
        .fold(f64::NEG_INFINITY, f64::max);
    let density = f64::from(whole.width) / (x1 - x0).max(1.0);
    let local = rect.translate(-x0, -y0);
    let out = whole.crop(local.to_pixels(density, density));
    (out.width > 0 && out.height > 0).then_some(out)
}

/// The folder screenshots are saved to: `dir` from the config, else `$XDG_PICTURES_DIR/Screenshots`.
pub fn save_dir(configured: &str) -> PathBuf {
    if !configured.trim().is_empty() {
        return crate::config::expand_tilde(configured.trim());
    }
    pictures_dir().join("Screenshots")
}

fn pictures_dir() -> PathBuf {
    let home = crate::config::expand_tilde("~");
    if let Ok(dir) = std::env::var("XDG_PICTURES_DIR") {
        if !dir.trim().is_empty() {
            return crate::config::expand_tilde(dir.trim());
        }
    }
    // xdg-user-dirs writes `XDG_PICTURES_DIR="$HOME/Pictures"`
    let dirs_file = std::env::var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| home.join(".config"))
        .join("user-dirs.dirs");
    if let Ok(text) = std::fs::read_to_string(dirs_file) {
        if let Some(dir) = parse_user_dirs(&text, &home) {
            return dir;
        }
    }
    home.join("Pictures")
}

fn parse_user_dirs(text: &str, home: &Path) -> Option<PathBuf> {
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| l.starts_with("XDG_PICTURES_DIR="))?;
    let value = line["XDG_PICTURES_DIR=".len()..].trim().trim_matches('"');
    let value = value
        .strip_prefix("$HOME")
        .map(|rest| format!("{}{rest}", home.display()))
        .unwrap_or_else(|| value.to_string());
    (!value.is_empty()).then(|| PathBuf::from(value))
}

/// `Screenshot_2026-12-14_15-04-05.png` in `dir`, with `-2`, `-3`… if that name is taken.
pub fn file_name_in(dir: &Path, stamp: &str) -> PathBuf {
    let base = format!("Screenshot_{stamp}");
    let mut path = dir.join(format!("{base}.png"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{base}-{n}.png"));
        n += 1;
    }
    path
}

/// Encodes `frame` as PNG and writes it to `path`, creating the folder if needed.
pub fn save_png(frame: &Frame, path: &Path) -> Result<(), String> {
    use gtk4::gdk_pixbuf::{Colorspace, Pixbuf};
    use gtk4::glib;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
    }
    let pixbuf = Pixbuf::from_bytes(
        &glib::Bytes::from(&frame.rgb[..]),
        Colorspace::Rgb,
        false,
        8,
        frame.width as i32,
        frame.height as i32,
        frame.stride() as i32,
    );
    pixbuf
        .savev(path, "png", &[])
        .map_err(|e| format!("Could not save {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MONITORS: &str = r#"[
      {"id":0,"name":"eDP-1","width":2880,"height":1920,"x":0,"y":0,"scale":1.6666666,
       "transform":0,"focused":true,"disabled":false,
       "activeWorkspace":{"id":2,"name":"2"},"specialWorkspace":{"id":0,"name":""}},
      {"id":1,"name":"DP-1","width":1920,"height":1080,"x":1728,"y":0,"scale":1.0,
       "transform":1,"focused":false,"disabled":false,
       "activeWorkspace":{"id":5,"name":"5"},"specialWorkspace":{"id":-98,"name":"special:term"}},
      {"id":2,"name":"HDMI-A-1","width":1920,"height":1080,"x":0,"y":0,"scale":1.0,
       "disabled":true,"activeWorkspace":{"id":9,"name":"9"}}
    ]"#;

    #[test]
    fn monitors_use_logical_size_and_skip_disabled() {
        let m = parse_monitors(MONITORS).unwrap();
        assert_eq!(m.len(), 2);
        assert_eq!(m[0].rect, Rect::new(0.0, 0.0, 1728.0, 1152.0));
        // Rotated 90°
        assert_eq!(m[1].rect, Rect::new(1728.0, 0.0, 1080.0, 1920.0));
        assert_eq!(m[1].workspaces, vec![5, -98]);
        assert!(m[0].focused);
    }

    #[test]
    fn windows_are_visible_ones_topmost_first() {
        let monitors = parse_monitors(MONITORS).unwrap();
        let clients = r#"[
          {"mapped":true,"hidden":false,"visible":true,"at":[10,40],"size":[800,600],
           "workspace":{"id":2,"name":"2"},"floating":false,"class":"kitty","title":"a",
           "focusHistoryID":0},
          {"mapped":true,"hidden":false,"visible":true,"at":[100,100],"size":[300,200],
           "workspace":{"id":2,"name":"2"},"floating":true,"class":"pavucontrol","title":"b",
           "focusHistoryID":3},
          {"mapped":true,"hidden":false,"visible":false,"at":[-1400,40],"size":[1400,1000],
           "workspace":{"id":2,"name":"2"},"class":"offscreen","title":"c","focusHistoryID":1},
          {"mapped":true,"hidden":false,"at":[0,0],"size":[100,100],
           "workspace":{"id":7,"name":"7"},"class":"elsewhere","title":"d","focusHistoryID":2},
          {"mapped":true,"hidden":false,"at":[1800,50],"size":[500,500],
           "workspace":{"id":-98,"name":"special:term"},"class":"scratch","title":"e",
           "focusHistoryID":4}
        ]"#;
        let w = parse_windows(clients, &monitors).unwrap();
        let classes: Vec<&str> = w.iter().map(|w| w.class.as_str()).collect();
        assert_eq!(classes, vec!["pavucontrol", "kitty", "scratch"]);
        assert_eq!(w[1].rect, Rect::new(10.0, 40.0, 800.0, 600.0));
    }

    #[test]
    fn ppm_round_trip() {
        let mut bytes = b"P6\n# grim\n2 2\n255\n".to_vec();
        bytes.extend_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
        let f = parse_ppm(&bytes).unwrap();
        assert_eq!((f.width, f.height), (2, 2));
        assert_eq!(f.rgb[9..], [10, 11, 12]);
        assert!(parse_ppm(b"P6\n2 2\n255\n\x01").is_err());
        assert!(parse_ppm(b"P3\n1 1\n255\n").is_err());
    }

    #[test]
    fn crop_clamps_to_frame() {
        let f = Frame {
            width: 3,
            height: 2,
            rgb: (0..18).collect(),
        };
        let c = f.crop(PixelRect {
            x: 1,
            y: 1,
            w: 10,
            h: 10,
        });
        assert_eq!((c.width, c.height), (2, 1));
        assert_eq!(c.rgb, vec![12, 13, 14, 15, 16, 17]);
    }

    #[test]
    fn logical_rect_to_pixels_rounds_outwards() {
        let r = Rect::new(10.2, 5.0, 20.0, 10.5).to_pixels(1.5, 1.5);
        assert_eq!(
            r,
            PixelRect {
                x: 15,
                y: 7,
                w: 31,
                h: 17
            }
        );
        assert_eq!(
            Rect::from_points((30.0, 5.0), (10.0, 25.0)),
            Rect::new(10.0, 5.0, 20.0, 20.0)
        );
    }

    #[test]
    fn compose_places_monitors_side_by_side() {
        let a = Frame {
            width: 2,
            height: 1,
            rgb: vec![1; 6],
        };
        let b = Frame {
            width: 1,
            height: 1,
            rgb: vec![2; 3],
        };
        // `b` has half the density of `a`, so it is scaled up to 2×2
        let out = compose(&[
            (Rect::new(0.0, 0.0, 1.0, 0.5), &a),
            (Rect::new(1.0, 0.0, 1.0, 1.0), &b),
        ])
        .unwrap();
        assert_eq!((out.width, out.height), (4, 2));
        assert_eq!(&out.rgb[0..6], &[1; 6]);
        assert_eq!(&out.rgb[6..12], &[2; 6]);
        assert_eq!(&out.rgb[12..18], &[0; 6]);
    }

    #[test]
    fn crop_global_uses_one_monitor_when_it_can() {
        let a = Frame {
            width: 4,
            height: 2,
            rgb: (0..24).collect(),
        };
        let b = Frame {
            width: 2,
            height: 2,
            rgb: vec![7; 12],
        };
        let parts = [
            (Rect::new(0.0, 0.0, 2.0, 1.0), &a),
            (Rect::new(2.0, 0.0, 1.0, 1.0), &b),
        ];
        // Inside `a` (density 2): logical (1,0,1,1) is pixels x 2..4, y 0..2
        let c = crop_global(&parts, Rect::new(1.0, 0.0, 1.0, 1.0)).unwrap();
        assert_eq!((c.width, c.height), (2, 2));
        assert_eq!(&c.rgb[0..6], &[6, 7, 8, 9, 10, 11]);
        // Spanning both
        let c = crop_global(&parts, Rect::new(1.0, 0.0, 2.0, 1.0)).unwrap();
        assert_eq!((c.width, c.height), (4, 2));
        assert_eq!(&c.rgb[3..6], &[9, 10, 11]);
        assert_eq!(&c.rgb[6..9], &[7, 7, 7]);
    }

    #[test]
    fn requests_parse() {
        assert_eq!(ShotRequest::parse(""), Ok(ShotRequest::Pick(None)));
        assert_eq!(
            ShotRequest::parse("window"),
            Ok(ShotRequest::Pick(Some(ShotMode::Window)))
        );
        assert_eq!(ShotRequest::parse("all"), Ok(ShotRequest::AllScreens));
        assert!(ShotRequest::parse("banana").is_err());
    }

    #[test]
    fn user_dirs_expand_home() {
        let home = Path::new("/home/me");
        let text = "# comment\nXDG_PICTURES_DIR=\"$HOME/Bilder\"\n";
        assert_eq!(
            parse_user_dirs(text, home),
            Some(PathBuf::from("/home/me/Bilder"))
        );
    }

    #[test]
    fn file_names_avoid_collisions() {
        let dir = std::env::temp_dir().join(format!("laishell-shot-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let first = file_name_in(&dir, "x");
        assert!(first.ends_with("Screenshot_x.png"));
        std::fs::write(&first, b"").unwrap();
        assert!(file_name_in(&dir, "x").ends_with("Screenshot_x-2.png"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
