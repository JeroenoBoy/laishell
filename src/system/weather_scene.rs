//! Built-in live pixel-art weather wallpaper renderer (`320 × 180`, 16:9 native aspect).
//!
//! Renders three handcrafted Nordic scenes (`fjord`, `harbor`, `tarn`) directly into an RGBA8
//! pixel buffer in under 1 ms per frame with zero external dependencies, driven by real-time
//! weather and astronomical sun/moon state from [`crate::system::weather`].
//!
//! Displayed on [`crate::ui::wallcanvas::WallCanvas`] with `ScalingFilter::Nearest` so pixels
//! stay razor-sharp on 1080p / 1440p / 4K monitors and inside the bar weather popover.

use crate::config::cache_dir;
use crate::system::kingdom_art::{KINGDOM_H, KINGDOM_W};
use crate::system::kingdom_scenes;
use crate::system::pixel_train;
use crate::system::weather::{EffectiveWeather, WeatherCondition};
use std::fs;
use std::path::PathBuf;

pub const SCENE_W: usize = 320;
pub const SCENE_H: usize = 180;

/// The built-in live pixel-art weather wallpaper scenes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WeatherSceneId {
    Train,
    TrainWindow,
    TrainBridge,
    Citadel,
    Shogun,
    Deadlands,
    Norse,
    Olympus,
    Camp,
    Windmill,
    Lighthouse,
    Portal,
    Dockyard,
    Fjord,
    Harbor,
    Tarn,
}

impl WeatherSceneId {
    pub const ALL: &'static [Self] = &[
        Self::Train,
        Self::TrainWindow,
        Self::TrainBridge,
        Self::Citadel,
        Self::Shogun,
        Self::Deadlands,
        Self::Norse,
        Self::Olympus,
        Self::Camp,
        Self::Windmill,
        Self::Lighthouse,
        Self::Portal,
        Self::Dockyard,
        Self::Fjord,
        Self::Harbor,
        Self::Tarn,
    ];

    /// Native pixel-art resolution `(width, height)` for this scene.
    ///
    /// Kingdom Two Crowns-styled scenes render at `480 × 270` (exact 16:9, `4×4` on 1080p,
    /// `8×8` on 4K) for fine silhouettes, deep mirror reflections, and buttery scrolling.
    pub fn dimensions(self) -> (usize, usize) {
        match self {
            Self::Fjord | Self::Harbor | Self::Tarn => (SCENE_W, SCENE_H),
            _ => (KINGDOM_W, KINGDOM_H),
        }
    }

    /// Stable wallpaper id stored in `RuntimeState::active_wallpaper` and `wallpaper.weather.rules`.
    pub fn id(self) -> &'static str {
        match self {
            Self::Train => "weather:train",
            Self::TrainWindow => "weather:train-window",
            Self::TrainBridge => "weather:train-bridge",
            Self::Citadel => "weather:citadel",
            Self::Shogun => "weather:shogun",
            Self::Deadlands => "weather:deadlands",
            Self::Norse => "weather:norse",
            Self::Olympus => "weather:olympus",
            Self::Camp => "weather:camp",
            Self::Windmill => "weather:windmill",
            Self::Lighthouse => "weather:lighthouse",
            Self::Portal => "weather:portal",
            Self::Dockyard => "weather:dockyard",
            Self::Fjord => "weather:fjord",
            Self::Harbor => "weather:harbor",
            Self::Tarn => "weather:tarn",
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Self::Train => "train",
            Self::TrainWindow => "train-window",
            Self::TrainBridge => "train-bridge",
            Self::Citadel => "citadel",
            Self::Shogun => "shogun",
            Self::Deadlands => "deadlands",
            Self::Norse => "norse",
            Self::Olympus => "olympus",
            Self::Camp => "camp",
            Self::Windmill => "windmill",
            Self::Lighthouse => "lighthouse",
            Self::Portal => "portal",
            Self::Dockyard => "dockyard",
            Self::Fjord => "fjord",
            Self::Harbor => "harbor",
            Self::Tarn => "tarn",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Train => "Pixel Train · Kingdom Journey",
            Self::TrainWindow => "Pixel Train · Window Seat",
            Self::TrainBridge => "Pixel Train · Mirror Viaduct",
            Self::Citadel => "Kingdom · Stone Citadel",
            Self::Shogun => "Kingdom · Shogun Torii",
            Self::Deadlands => "Kingdom · Gothic Crypt",
            Self::Norse => "Kingdom · Norse Longhall",
            Self::Olympus => "Kingdom · Marble Temple",
            Self::Camp => "Kingdom · Monarch's Camp",
            Self::Windmill => "Kingdom · Mill & Meadow",
            Self::Lighthouse => "Kingdom · Cliff Watch",
            Self::Portal => "Kingdom · Ruined Portal",
            Self::Dockyard => "Kingdom · Lantern Wharf",
            Self::Fjord => "Nordic Fjord",
            Self::Harbor => "Harbor Wharves",
            Self::Tarn => "Forest Tarn",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Self::Train => "Steam train gliding past misty pine lakes, ruins & stone tunnels",
            Self::TrainWindow => "Cozy timber carriage window looking out over misty pine lakes",
            Self::TrainBridge => "Arched stone viaduct, lantern station & mirror-lake reflections",
            Self::Citadel => "Brazier-lit stone keep, fluttering banners & mirror moat",
            Self::Shogun => "Bamboo grove, vermilion Torii gate, pagoda & drifting petals",
            Self::Deadlands => "Gnarled pines, gothic iron arch, spectral candles & giant moon",
            Self::Norse => "Snowy pine fjord, timber longhall, runestone & moored drakkar",
            Self::Olympus => "Cypress cliffside, sunlit marble temple & sacred brazier",
            Self::Camp => "Ancient pine glade, crackling royal bonfire & forest stag",
            Self::Windmill => "Turning timber windmill, stone waterwheel & golden millpond",
            Self::Lighthouse => "Weathered cliffside beacon sweeping fog over dark swells",
            Self::Portal => "Overgrown arcane monolith humming with runes in twilight mist",
            Self::Dockyard => "Lantern-hung medieval pier, bobbing galley & harbor belltower",
            Self::Fjord => "Fjord cabin, sailboat & live sky",
            Self::Harbor => "Timber wharves, arched bridge & river",
            Self::Tarn => "Pine-ringed forest lake & lantern pier",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        let s = raw.trim().to_ascii_lowercase();
        let s = s.strip_prefix("weather:").unwrap_or(&s);
        match s {
            "train" | "pixel-train" | "pixel train" | "journey" | "pixel train · journey"
            | "pixel train · kingdom journey" => Some(Self::Train),
            "train-window"
            | "window"
            | "cabin"
            | "interior"
            | "window seat"
            | "pixel train · window seat" => Some(Self::TrainWindow),
            "train-bridge"
            | "bridge"
            | "viaduct"
            | "fuji"
            | "station"
            | "pixel train · viaduct"
            | "pixel train · mirror viaduct" => Some(Self::TrainBridge),
            "citadel" | "castle" | "keep" | "stone citadel" | "kingdom · stone citadel" => {
                Some(Self::Citadel)
            }
            "shogun" | "torii" | "pagoda" | "shogun torii" | "kingdom · shogun torii" => {
                Some(Self::Shogun)
            }
            "deadlands"
            | "dead-lands"
            | "crypt"
            | "gothic"
            | "gothic crypt"
            | "kingdom · gothic crypt" => Some(Self::Deadlands),
            "norse"
            | "viking"
            | "longhall"
            | "norse longhall"
            | "kingdom · norse longhall" => Some(Self::Norse),
            "olympus"
            | "temple"
            | "marble"
            | "marble temple"
            | "kingdom · marble temple" => Some(Self::Olympus),
            "camp"
            | "campfire"
            | "bonfire"
            | "monarch"
            | "monarch's camp"
            | "kingdom · monarch's camp" => Some(Self::Camp),
            "windmill" | "mill" | "meadow" | "mill & meadow" | "kingdom · mill & meadow" => {
                Some(Self::Windmill)
            }
            "lighthouse"
            | "beacon"
            | "cliff"
            | "cliff watch"
            | "kingdom · cliff watch" => Some(Self::Lighthouse),
            "portal"
            | "ruins"
            | "monolith"
            | "ruined portal"
            | "kingdom · ruined portal" => Some(Self::Portal),
            "dockyard"
            | "wharf"
            | "pier"
            | "galley"
            | "lantern wharf"
            | "kingdom · lantern wharf" => Some(Self::Dockyard),
            "fjord" | "nordic fjord" => Some(Self::Fjord),
            "harbor" | "harbour" | "wharves" | "bryggene" | "harbor wharves" => Some(Self::Harbor),
            "tarn" | "tjern" | "lake" | "forest tarn" => Some(Self::Tarn),
            _ => None,
        }
    }

    /// Cached PNG preview path used for Wallpapers grid thumbnails, pywal colors, and lockscreen.
    pub fn preview_png_path(self) -> PathBuf {
        cache_dir()
            .join("weather")
            .join(format!("scene-{}.png", self.slug()))
    }
}

/// Returns the native `(width, height)` pixel dimensions for `scene`.
pub fn scene_dimensions(scene: WeatherSceneId) -> (usize, usize) {
    scene.dimensions()
}

/// Renders one RGBA8 frame for `scene` at animation clock `time_secs` using [`scene_dimensions`].
pub fn render_frame(scene: WeatherSceneId, w: &EffectiveWeather, time_secs: f32) -> Vec<u8> {
    let (fw, fh) = scene.dimensions();
    let mut fb = FrameBuf::new(fw, fh);
    let env = SceneEnv::from_weather_sized(w, time_secs, fw, fh);

    match scene {
        WeatherSceneId::Train => {
            pixel_train::render_train_journey(&mut fb, w, &env);
            return fb.pixels;
        }
        WeatherSceneId::TrainWindow => {
            pixel_train::render_train_window(&mut fb, w, &env);
            return fb.pixels;
        }
        WeatherSceneId::TrainBridge => {
            pixel_train::render_train_bridge(&mut fb, w, &env);
            return fb.pixels;
        }
        WeatherSceneId::Citadel => {
            kingdom_scenes::citadel::render(&mut fb, w, &env);
            return fb.pixels;
        }
        WeatherSceneId::Shogun => {
            kingdom_scenes::shogun::render(&mut fb, w, &env);
            return fb.pixels;
        }
        WeatherSceneId::Deadlands => {
            kingdom_scenes::deadlands::render(&mut fb, w, &env);
            return fb.pixels;
        }
        WeatherSceneId::Norse => {
            kingdom_scenes::norse::render(&mut fb, w, &env);
            return fb.pixels;
        }
        WeatherSceneId::Olympus => {
            kingdom_scenes::olympus::render(&mut fb, w, &env);
            return fb.pixels;
        }
        WeatherSceneId::Camp => {
            kingdom_scenes::camp::render(&mut fb, w, &env);
            return fb.pixels;
        }
        WeatherSceneId::Windmill => {
            kingdom_scenes::windmill::render(&mut fb, w, &env);
            return fb.pixels;
        }
        WeatherSceneId::Lighthouse => {
            kingdom_scenes::lighthouse::render(&mut fb, w, &env);
            return fb.pixels;
        }
        WeatherSceneId::Portal => {
            kingdom_scenes::portal::render(&mut fb, w, &env);
            return fb.pixels;
        }
        WeatherSceneId::Dockyard => {
            kingdom_scenes::dockyard::render(&mut fb, w, &env);
            return fb.pixels;
        }
        _ => {}
    }

    draw_sky_and_celestials(&mut fb, w, &env);
    draw_clouds(&mut fb, w, &env, false);

    match scene {
        WeatherSceneId::Fjord => draw_fjord(&mut fb, w, &env),
        WeatherSceneId::Harbor => draw_harbor(&mut fb, w, &env),
        WeatherSceneId::Tarn => draw_tarn(&mut fb, w, &env),
        _ => {}
    }

    draw_clouds(&mut fb, w, &env, true);
    draw_weather_fx(&mut fb, w, &env);
    fb.pixels
}

/// Renders and saves a crisp 2× PNG snapshot for thumbnails, lockscreen, and pywal.
pub fn write_preview_png(scene: WeatherSceneId, w: &EffectiveWeather) -> Option<PathBuf> {
    use gtk4::gdk_pixbuf::{Colorspace, InterpType, Pixbuf};
    use gtk4::glib;

    let (fw, fh) = scene.dimensions();
    let rgba = render_frame(scene, w, 12.0);
    let bytes = glib::Bytes::from_owned(rgba);
    let pb = Pixbuf::from_bytes(
        &bytes,
        Colorspace::Rgb,
        true,
        8,
        fw as i32,
        fh as i32,
        (fw * 4) as i32,
    );
    let scaled = pb
        .scale_simple((fw * 2) as i32, (fh * 2) as i32, InterpType::Nearest)
        .unwrap_or(pb);

    let dest = scene.preview_png_path();
    if let Some(parent) = dest.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let tmp = dest.with_extension("tmp.png");
    if scaled.savev(&tmp, "png", &[]).is_ok() && fs::rename(&tmp, &dest).is_ok() {
        Some(dest)
    } else {
        let _ = fs::remove_file(&tmp);
        None
    }
}

/// Ensures every scene has an up-to-date preview PNG on disk (called on startup or weather refresh).
pub fn refresh_all_previews(w: &EffectiveWeather) {
    for &scene in WeatherSceneId::ALL {
        let _ = write_preview_png(scene, w);
    }
}

// ---------------------------------------------------------------------------
// Pixel framebuffer & color primitives
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
pub(crate) struct Rgb(pub(crate) f32, pub(crate) f32, pub(crate) f32);

impl Rgb {
    pub(crate) const fn hex(c: u32) -> Self {
        Self(
            ((c >> 16) & 0xFF) as f32 / 255.0,
            ((c >> 8) & 0xFF) as f32 / 255.0,
            (c & 0xFF) as f32 / 255.0,
        )
    }

    pub(crate) fn lerp(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        Self(
            self.0 + (other.0 - self.0) * t,
            self.1 + (other.1 - self.1) * t,
            self.2 + (other.2 - self.2) * t,
        )
    }

    pub(crate) fn scale(self, k: f32) -> Self {
        Self(
            (self.0 * k).clamp(0.0, 1.0),
            (self.1 * k).clamp(0.0, 1.0),
            (self.2 * k).clamp(0.0, 1.0),
        )
    }

    pub(crate) fn mul(self, other: Self) -> Self {
        Self(
            (self.0 * other.0).clamp(0.0, 1.0),
            (self.1 * other.1).clamp(0.0, 1.0),
            (self.2 * other.2).clamp(0.0, 1.0),
        )
    }

    pub(crate) fn to_u8(self) -> [u8; 4] {
        [
            (self.0.clamp(0.0, 1.0) * 255.0).round() as u8,
            (self.1.clamp(0.0, 1.0) * 255.0).round() as u8,
            (self.2.clamp(0.0, 1.0) * 255.0).round() as u8,
            255,
        ]
    }
}

/// 4×4 Bayer ordered-dither matrix normalized to [-0.5, 0.5].
pub(crate) const BAYER4: [[f32; 4]; 4] = [
    [-0.46875, 0.03125, -0.34375, 0.15625],
    [0.28125, -0.21875, 0.40625, -0.09375],
    [-0.28125, 0.21875, -0.40625, 0.09375],
    [0.46875, -0.03125, 0.34375, -0.15625],
];

pub(crate) struct FrameBuf {
    pub(crate) w: usize,
    pub(crate) h: usize,
    pub(crate) pixels: Vec<u8>,
}

impl FrameBuf {
    pub(crate) fn new(w: usize, h: usize) -> Self {
        Self {
            w,
            h,
            pixels: vec![0; w * h * 4],
        }
    }

    #[inline]
    pub(crate) fn set(&mut self, x: i32, y: i32, c: Rgb) {
        if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 {
            return;
        }
        let idx = (y as usize * self.w + x as usize) * 4;
        let rgba = c.to_u8();
        self.pixels[idx..idx + 4].copy_from_slice(&rgba);
    }

    #[inline]
    pub(crate) fn get(&self, x: i32, y: i32) -> Rgb {
        let x = x.clamp(0, self.w as i32 - 1) as usize;
        let y = y.clamp(0, self.h as i32 - 1) as usize;
        let idx = (y * self.w + x) * 4;
        Rgb(
            self.pixels[idx] as f32 / 255.0,
            self.pixels[idx + 1] as f32 / 255.0,
            self.pixels[idx + 2] as f32 / 255.0,
        )
    }

    #[inline]
    pub(crate) fn blend(&mut self, x: i32, y: i32, c: Rgb, alpha: f32) {
        if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 || alpha <= 0.001 {
            return;
        }
        if alpha >= 0.999 {
            self.set(x, y, c);
            return;
        }
        let bg = self.get(x, y);
        self.set(x, y, bg.lerp(c, alpha));
    }

    /// Additive glow blend (clamped to `[0, 1]`) for lanterns, torches, embers, and sunbeams.
    #[inline]
    pub(crate) fn add_blend(&mut self, x: i32, y: i32, c: Rgb, alpha: f32) {
        if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 || alpha <= 0.001 {
            return;
        }
        let bg = self.get(x, y);
        self.set(
            x,
            y,
            Rgb(
                (bg.0 + c.0 * alpha).min(1.0),
                (bg.1 + c.1 * alpha).min(1.0),
                (bg.2 + c.2 * alpha).min(1.0),
            ),
        );
    }

    pub(crate) fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: Rgb) {
        for py in y..(y + h) {
            for px in x..(x + w) {
                self.set(px, py, c);
            }
        }
    }

    pub(crate) fn rect_blend(&mut self, x: i32, y: i32, w: i32, h: i32, c: Rgb, alpha: f32) {
        for py in y..(y + h) {
            for px in x..(x + w) {
                self.blend(px, py, c, alpha);
            }
        }
    }

    pub(crate) fn disc(&mut self, cx: i32, cy: i32, r: i32, c: Rgb, alpha: f32) {
        let r2 = r * r;
        for dy in -r..=r {
            for dx in -r..=r {
                if dx * dx + dy * dy <= r2 {
                    self.blend(cx + dx, cy + dy, c, alpha);
                }
            }
        }
    }

    pub(crate) fn line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, c: Rgb, alpha: f32) {
        let dx = (x1 - x0).abs();
        let dy = -(y1 - y0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        let (mut x, mut y) = (x0, y0);
        loop {
            self.blend(x, y, c, alpha);
            if x == x1 && y == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x += sx;
            }
            if e2 <= dx {
                err += dx;
                y += sy;
            }
        }
    }
}

#[inline]
pub(crate) fn hash_u32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^ (x >> 16)
}

#[inline]
pub(crate) fn hash01(seed: u32) -> f32 {
    (hash_u32(seed) & 0x00FF_FFFF) as f32 / 16_777_216.0
}

// ---------------------------------------------------------------------------
// Derived environment palette & lighting
// ---------------------------------------------------------------------------

pub(crate) struct SceneEnv {
    pub(crate) t: f32,
    pub(crate) daylight: f32,
    pub(crate) twilight: f32,
    pub(crate) cloud_frac: f32,
    pub(crate) storminess: f32,
    pub(crate) snow_cover: f32,
    pub(crate) frozen: bool,
    pub(crate) lights_on: bool,
    pub(crate) flash: f32,
    pub(crate) sun_x: f32,
    pub(crate) sun_y: f32,
    pub(crate) moon_x: f32,
    pub(crate) moon_y: f32,
    pub(crate) sky_top: Rgb,
    pub(crate) sky_mid: Rgb,
    pub(crate) sky_horizon: Rgb,
    pub(crate) ambient: Rgb,
    pub(crate) warm_glow: Rgb,
}

impl SceneEnv {
    fn from_weather_sized(w: &EffectiveWeather, t: f32, canvas_w: usize, canvas_h: usize) -> Self {
        let daylight = w.solar.daylight;
        let twilight = w.solar.twilight;
        let cloud_frac = (w.cloud_cover as f32 / 100.0).clamp(0.0, 1.0);
        let storminess = match w.condition {
            WeatherCondition::Thunderstorm => 1.0,
            WeatherCondition::HeavyRain => 0.85,
            WeatherCondition::Rain | WeatherCondition::Sleet => 0.6,
            WeatherCondition::Drizzle | WeatherCondition::Snow => 0.45,
            WeatherCondition::Cloudy | WeatherCondition::Fog => 0.35,
            _ => cloud_frac * 0.2,
        };
        let snow_cover = if w.is_frozen() {
            1.0
        } else if w.condition.snow_intensity() > 0.0 || w.temp_c <= 0.5 {
            0.82
        } else if w.temp_c <= 2.5 {
            0.25
        } else {
            0.0
        };

        // Periodic thunderstorm lightning flash (~every 7.5 seconds)
        let flash = if w.condition.has_lightning() {
            let cyc = (t % 7.5) / 7.5;
            if (0.72..0.745).contains(&cyc) {
                0.75
            } else if (0.755..0.77).contains(&cyc) {
                0.45
            } else {
                0.0
            }
        } else {
            0.0
        };

        // Sky colors: night -> twilight -> day, then muted by overcast/storm
        let night_top = Rgb::hex(0x080d1c);
        let night_mid = Rgb::hex(0x111a33);
        let night_hor = Rgb::hex(0x1d2a49);

        let day_top = Rgb::hex(0x1f5ca8);
        let day_mid = Rgb::hex(0x5293cf);
        let day_hor = Rgb::hex(0xb5dbf0);

        let dusk_top = Rgb::hex(0x232650);
        let dusk_mid = Rgb::hex(0x88425e);
        let dusk_hor = Rgb::hex(0xee9454);

        let mut sky_top = night_top.lerp(day_top, daylight);
        let mut sky_mid = night_mid.lerp(day_mid, daylight);
        let mut sky_horizon = night_hor.lerp(day_hor, daylight);

        let tw = twilight * (1.0 - storminess * 0.65);
        sky_top = sky_top.lerp(dusk_top, tw * 0.72);
        sky_mid = sky_mid.lerp(dusk_mid, tw * 0.85);
        sky_horizon = sky_horizon.lerp(dusk_hor, tw * 0.95);

        // Overcast / storm cooling
        let overcast_top = Rgb::hex(0x131924).lerp(Rgb::hex(0x4c5a6c), daylight);
        let overcast_mid = Rgb::hex(0x1c2432).lerp(Rgb::hex(0x6e7e90), daylight);
        let overcast_hor = Rgb::hex(0x263042).lerp(Rgb::hex(0x96a6b6), daylight);
        let mute = (cloud_frac * 0.55 + storminess * 0.45).clamp(0.0, 0.92);
        sky_top = sky_top.lerp(overcast_top, mute);
        sky_mid = sky_mid.lerp(overcast_mid, mute);
        sky_horizon = sky_horizon.lerp(overcast_hor, mute);

        if flash > 0.0 {
            let fcol = Rgb::hex(0xdce8ff);
            sky_top = sky_top.lerp(fcol, flash * 0.45);
            sky_mid = sky_mid.lerp(fcol, flash * 0.55);
            sky_horizon = sky_horizon.lerp(fcol, flash * 0.6);
        }

        // Ambient tint applied to landscape & structures
        let ambient_night = Rgb::hex(0x3a486e);
        let ambient_day = Rgb::hex(0xf4f7fa);
        let ambient_dusk = Rgb::hex(0xd89378);
        let mut ambient = ambient_night
            .lerp(ambient_day, daylight)
            .lerp(ambient_dusk, tw * 0.55)
            .lerp(Rgb::hex(0x7c8a9b), storminess * 0.4);
        if flash > 0.0 {
            ambient = ambient.lerp(Rgb::hex(0xe8f0ff), flash * 0.5);
        }

        let fw = canvas_w as f32;
        let fh = canvas_h as f32;
        let y_scale = fh / SCENE_H as f32;

        let sun_x = fw * 0.10 + w.solar.sun_azimuth_norm * (fw * 0.80);
        let sun_y = (112.0 - (w.solar.sun_altitude_deg.clamp(-25.0, 70.0) / 70.0) * 92.0) * y_scale;

        let moon_x = (fw - sun_x * 0.78).clamp(fw * 0.12, fw * 0.88);
        let moon_alt = w.solar.moon_altitude_deg.max(16.0);
        let moon_y =
            (104.0 - (moon_alt.clamp(0.0, 70.0) / 70.0) * 76.0).clamp(18.0, 74.0) * y_scale;

        Self {
            t,
            daylight,
            twilight: tw,
            cloud_frac,
            storminess,
            snow_cover,
            frozen: w.is_frozen(),
            lights_on: daylight < 0.52 || storminess > 0.75,
            flash,
            sun_x,
            sun_y,
            moon_x,
            moon_y,
            sky_top,
            sky_mid,
            sky_horizon,
            ambient,
            warm_glow: Rgb::hex(0xffc96b),
        }
    }
}

// ---------------------------------------------------------------------------
// Sky, stars, sun, moon, clouds
// ---------------------------------------------------------------------------

pub(super) fn draw_sky_and_celestials(fb: &mut FrameBuf, w: &EffectiveWeather, env: &SceneEnv) {
    let horizon_y = 118i32;

    for y in 0..horizon_y {
        let fy = y as f32 / horizon_y as f32;
        for x in 0..SCENE_W as i32 {
            let dither = BAYER4[(y as usize) & 3][(x as usize) & 3] * 0.045;
            let k = (fy + dither).clamp(0.0, 1.0);
            let mut col = if k < 0.55 {
                env.sky_top.lerp(env.sky_mid, k / 0.55)
            } else {
                env.sky_mid.lerp(env.sky_horizon, (k - 0.55) / 0.45)
            };

            // Warm horizon bloom around the sun at dawn/dusk
            if env.twilight > 0.05 {
                let dx = (x as f32 - env.sun_x) / 110.0;
                let dy = (y as f32 - (horizon_y as f32 - 6.0)) / 48.0;
                let glow = (1.0 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0);
                col = col.lerp(Rgb::hex(0xffbe73), glow * glow * env.twilight * 0.58);
            }
            fb.set(x, y, col);
        }
    }

    // Starfield on clear / partly cloudy nights
    let star_vis = ((1.0 - env.daylight * 1.65) * (1.0 - env.cloud_frac * 0.85)).clamp(0.0, 1.0);
    if star_vis > 0.05 {
        for i in 0..95u32 {
            let sx = (hash_u32(i * 19 + 7) % SCENE_W as u32) as i32;
            let sy = (hash_u32(i * 37 + 13) % 92) as i32 + 2;
            let phase = hash01(i * 53 + 11) * std::f32::consts::TAU;
            let twinkle = 0.65 + 0.35 * (env.t * (1.2 + hash01(i) * 2.0) + phase).sin();
            let height_fade = 1.0 - (sy as f32 / 100.0).powi(2);
            let alpha = (star_vis * twinkle * height_fade).clamp(0.0, 1.0);
            let tint = match i % 5 {
                0 => Rgb::hex(0xc8dcff),
                1 => Rgb::hex(0xffe8c2),
                _ => Rgb::hex(0xeff4ff),
            };
            fb.blend(sx, sy, tint, alpha);
        }

        // Occasional shooting star on very clear nights
        if w.condition == WeatherCondition::Clear && star_vis > 0.45 {
            let slot = (env.t / 11.0).floor() as u32;
            let frac = (env.t % 11.0) / 11.0;
            if frac < 0.07 {
                let p = frac / 0.07;
                let x0 = 50.0 + hash01(slot.wrapping_mul(91).wrapping_add(3)) * 180.0;
                let y0 = 10.0 + hash01(slot.wrapping_mul(47).wrapping_add(9)) * 32.0;
                let hx = (x0 + p * 44.0) as i32;
                let hy = (y0 + p * 16.0) as i32;
                let tx = (x0 + (p - 0.25).max(0.0) * 44.0) as i32;
                let ty = (y0 + (p - 0.25).max(0.0) * 16.0) as i32;
                fb.line(tx, ty, hx, hy, Rgb::hex(0xf4f8ff), (1.0 - p) * star_vis);
            }
        }
    }

    // Sun (when above horizon and not hidden by heavy overcast)
    let sun_vis = (1.0 - env.cloud_frac * 0.78 - env.storminess * 0.5).clamp(0.0, 1.0);
    if w.solar.sun_altitude_deg > -4.0 && sun_vis > 0.08 {
        let sx = env.sun_x.round() as i32;
        let sy = env.sun_y.round() as i32;
        let sun_col = Rgb::hex(0xfff5d4).lerp(Rgb::hex(0xff9b54), env.twilight * 0.75);
        fb.disc(sx, sy, 16, sun_col, 0.10 * sun_vis);
        fb.disc(sx, sy, 11, sun_col, 0.20 * sun_vis);
        fb.disc(sx, sy, 7, sun_col, 0.92 * sun_vis);
        fb.disc(sx, sy, 5, Rgb::hex(0xfffdf0), 0.95 * sun_vis);
    }

    // Moon with accurate lunar phase
    let moon_vis = ((1.0 - env.daylight * 1.25) * (1.0 - env.cloud_frac * 0.72)).clamp(0.0, 1.0);
    if moon_vis > 0.08 {
        let mx = env.moon_x.round() as i32;
        let my = env.moon_y.round() as i32;
        fb.disc(mx, my, 12, Rgb::hex(0xbad0f5), 0.10 * moon_vis);
        fb.disc(mx, my, 8, Rgb::hex(0xdce8ff), 0.16 * moon_vis);
        let r = 6i32;
        // Phase offset shifts shadow disc across lunar face
        let phase_shift = ((w.solar.moon_phase - 0.5) * 2.0 * (r as f32 * 1.45)).round() as i32;
        for dy in -r..=r {
            for dx in -r..=r {
                if dx * dx + dy * dy <= r * r {
                    let sdx = dx - phase_shift;
                    let lit = w.solar.moon_phase > 0.42 && w.solar.moon_phase < 0.58
                        || sdx * sdx + dy * dy > (r - 1) * (r - 1);
                    if lit {
                        // Subtle pixel craters
                        let crater = ((dx + 2) * (dx + 2) + (dy - 1) * (dy - 1) <= 3)
                            || ((dx - 2) * (dx - 2) + (dy + 2) * (dy + 2) <= 2);
                        let col = if crater {
                            Rgb::hex(0xc9d4e8)
                        } else {
                            Rgb::hex(0xf2f5fc)
                        };
                        fb.blend(mx + dx, my + dy, col, moon_vis);
                    }
                }
            }
        }
    }
}

pub(super) fn draw_clouds(
    fb: &mut FrameBuf,
    w: &EffectiveWeather,
    env: &SceneEnv,
    foreground: bool,
) {
    let count = ((env.cloud_frac * 9.0).round() as usize).min(9);
    if count == 0 {
        return;
    }
    let wind = (w.wind_kmh / 12.0).clamp(0.35, 3.8);
    let speed = if foreground { 3.2 } else { 1.4 } * wind;

    let top_col = Rgb::hex(0x2c3854)
        .lerp(Rgb::hex(0xf3f7fc), env.daylight)
        .lerp(Rgb::hex(0xffb485), env.twilight * 0.72)
        .lerp(Rgb::hex(0x4e5968), env.storminess * 0.62);
    let bot_col = Rgb::hex(0x161f33)
        .lerp(Rgb::hex(0x9fb2c8), env.daylight)
        .lerp(Rgb::hex(0x7c4a64), env.twilight * 0.65)
        .lerp(Rgb::hex(0x28303d), env.storminess * 0.72);
    let top_col = if env.flash > 0.0 {
        top_col.lerp(Rgb::hex(0xe8f0ff), env.flash * 0.5)
    } else {
        top_col
    };

    let alpha = if foreground {
        (0.55 + env.cloud_frac * 0.35).min(0.92)
    } else {
        (0.35 + env.cloud_frac * 0.35).min(0.75)
    };

    let start = if foreground { 0 } else { 100 };
    let layer_count = if foreground { count.div_ceil(2) } else { count };
    for i in 0..layer_count {
        let seed = (start + i as u32) * 41 + 17;
        let span = SCENE_W as f32 + 120.0;
        let x0 = (hash01(seed) * span + env.t * speed * (0.7 + hash01(seed + 1) * 0.6)) % span - 60.0;
        let y0 = if foreground {
            18.0 + hash01(seed + 2) * 38.0
        } else {
            10.0 + hash01(seed + 2) * 46.0
        };
        let scale = if foreground {
            0.9 + hash01(seed + 3) * 0.6
        } else {
            0.65 + hash01(seed + 3) * 0.55
        };

        // Multi-puff pixel cloud silhouette
        let puffs = [
            (-16.0, 3.0, 9.0),
            (-7.0, -2.0, 12.0),
            (5.0, -3.0, 13.0),
            (16.0, 1.0, 10.0),
            (24.0, 4.0, 7.0),
        ];
        for (px, py, pr) in puffs {
            let cx = (x0 + px * scale).round() as i32;
            let cy = (y0 + py * scale).round() as i32;
            let r = (pr * scale).round().max(3.0) as i32;
            let r2 = r * r;
            for dy in -r..=r {
                for dx in -r..=r {
                    // Flattened cloud underside
                    if dy > r / 2 {
                        continue;
                    }
                    if dx * dx + dy * dy <= r2 {
                        let shade = ((dy + r) as f32 / (r as f32 * 1.5)).clamp(0.0, 1.0);
                        let col = top_col.lerp(bot_col, shade);
                        fb.blend(cx + dx, cy + dy, col, alpha);
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Shared terrain, water, pine tree, smoke & lantern helpers
// ---------------------------------------------------------------------------

fn draw_pine(fb: &mut FrameBuf, cx: i32, base_y: i32, height: i32, col: Rgb, snow: f32) {
    // Trunk
    let trunk_h = (height / 5).max(2);
    fb.rect(cx - 1, base_y - trunk_h, 2, trunk_h, col.scale(0.55));
    // Tiered boughs
    let foliage_h = (height - trunk_h).max(4);
    for dy in 0..foliage_h {
        let frac = dy as f32 / foliage_h as f32;
        let tier_bump = ((dy % 4) as f32 * 0.45) as i32;
        let half_w = ((frac * height as f32 * 0.34) as i32 + tier_bump).max(0);
        let y = base_y - height + dy;
        for dx in -half_w..=half_w {
            let c = if dx < 0 { col.scale(1.08) } else { col.scale(0.88) };
            fb.set(cx + dx, y, c);
            if snow > 0.25 && dy % 4 == 0 && dx.abs() <= (half_w - 1).max(0) {
                fb.blend(cx + dx, y, Rgb::hex(0xe4edf7), snow * 0.78);
            }
        }
    }
}

fn draw_water(fb: &mut FrameBuf, water_y: i32, w: &EffectiveWeather, env: &SceneEnv, base_tint: Rgb) {
    let wind_ripple = (w.wind_kmh / 18.0).clamp(0.4, 2.4);

    if env.frozen {
        // Frozen ice sheet with subtle sky tint, snow patches, and diagonal cracks
        let ice_top = Rgb::hex(0xa8c6dc).mul(env.ambient).lerp(env.sky_horizon, 0.32);
        let ice_bot = Rgb::hex(0x7c9cb8).mul(env.ambient).lerp(env.sky_mid, 0.22);
        for y in water_y..SCENE_H as i32 {
            let fy = (y - water_y) as f32 / (SCENE_H as i32 - water_y).max(1) as f32;
            for x in 0..SCENE_W as i32 {
                let dither = BAYER4[(y as usize) & 3][(x as usize) & 3] * 0.05;
                let mut col = ice_top.lerp(ice_bot, (fy + dither).clamp(0.0, 1.0));
                // Drifted snow patches on ice
                let patch = ((x as f32 * 0.045).sin() * (y as f32 * 0.14).cos()).abs();
                if patch > 0.58 {
                    col = col.lerp(Rgb::hex(0xdfe9f5).mul(env.ambient), 0.45);
                }
                fb.set(x, y, col);
            }
        }
        // Subtle crisp ice cracks
        let crack = Rgb::hex(0x52718e).mul(env.ambient);
        fb.line(58, water_y + 10, 112, water_y + 24, crack, 0.55);
        fb.line(112, water_y + 24, 146, water_y + 19, crack, 0.45);
        fb.line(196, water_y + 16, 258, water_y + 38, crack, 0.5);
        fb.line(222, water_y + 26, 202, water_y + 42, crack, 0.4);
        return;
    }

    // Mirror-ripple reflection of the scene directly above `water_y`
    for y in water_y..SCENE_H as i32 {
        let depth = (y - water_y) as f32 / (SCENE_H as i32 - water_y).max(1) as f32;
        let src_y = (water_y - 1 - ((y - water_y) as f32 * 0.85) as i32).clamp(0, water_y - 1);
        let wave_x = ((y as f32 * 0.65 + env.t * 2.4 * wind_ripple).sin() * (1.2 + depth * 2.5)).round() as i32;

        for x in 0..SCENE_W as i32 {
            let reflected = fb.get(x + wave_x, src_y);
            let deep = base_tint.mul(env.ambient);
            let mut col = reflected.lerp(deep, 0.34 + depth * 0.38);

            // Horizontal wave highlight lines
            let shimmer = ((x as f32 * 0.12 + env.t * 1.8 * wind_ripple + y as f32 * 0.9).sin()
                + (x as f32 * 0.05 - env.t * 1.1).cos())
                * 0.5;
            if shimmer > 0.72 && ((x + y) & 1) == 0 {
                col = col.lerp(env.sky_horizon, 0.25);
            }

            // Sun or moon specular shimmer path on water
            let celestial_x = if w.solar.sun_altitude_deg > -2.0 {
                Some((env.sun_x, Rgb::hex(0xffe19c).lerp(Rgb::hex(0xff9b54), env.twilight * 0.6), 1.0 - env.cloud_frac * 0.8))
            } else if env.daylight < 0.45 {
                Some((env.moon_x, Rgb::hex(0xdce8ff), (1.0 - env.daylight * 1.4) * (1.0 - env.cloud_frac * 0.75)))
            } else {
                None
            };
            if let Some((cx, glow, vis)) = celestial_x {
                if vis > 0.1 {
                    let spread = 6.0 + depth * 22.0;
                    let dist = (x as f32 - cx).abs();
                    if dist < spread {
                        let band = ((y as f32 * 1.1 - env.t * 3.2).sin() + 1.0) * 0.5;
                        let factor = (1.0 - dist / spread) * band * vis * 0.68;
                        col = col.lerp(glow, factor.clamp(0.0, 0.8));
                    }
                }
            }

            fb.set(x, y, col);
        }
    }
}

fn draw_chimney_smoke(fb: &mut FrameBuf, x: i32, y: i32, w: &EffectiveWeather, env: &SceneEnv) {
    if !w.has_chimney_smoke() {
        return;
    }
    let drift = (w.wind_kmh / 10.0).clamp(0.4, 2.8);
    let col = Rgb::hex(0xd4dde8).mul(env.ambient);
    for i in 0..8 {
        let phase = ((env.t * 0.55 + i as f32 * 0.125) % 1.0).clamp(0.0, 1.0);
        let px = x + (phase * 14.0 * drift + (phase * 6.0).sin() * 1.5) as i32;
        let py = y - (phase * 22.0) as i32;
        let r = if phase < 0.35 { 1 } else if phase < 0.75 { 2 } else { 3 };
        fb.disc(px, py, r, col, (1.0 - phase) * 0.48);
    }
}

fn draw_festive_string(fb: &mut FrameBuf, x0: i32, x1: i32, y: i32, env: &SceneEnv) {
    let palette = [
        Rgb::hex(0xff5b5b),
        Rgb::hex(0xffd45b),
        Rgb::hex(0x63e28c),
        Rgb::hex(0x6bb8ff),
    ];
    let step = 4;
    for (idx, x) in (x0..=x1).step_by(step).enumerate() {
        let twinkle = 0.7 + 0.3 * (env.t * 3.0 + idx as f32 * 1.3).sin();
        let c = palette[idx % palette.len()];
        fb.blend(x, y, c, 0.95 * twinkle);
        if env.lights_on {
            fb.blend(x, y + 1, c, 0.32 * twinkle);
        }
    }
}

// ---------------------------------------------------------------------------
// Scene 1: Nordic Fjord
// ---------------------------------------------------------------------------

fn draw_fjord(fb: &mut FrameBuf, w: &EffectiveWeather, env: &SceneEnv) {
    let water_y = 114i32;

    // Distant jagged snow-capped mountain range
    let mtn_base = Rgb::hex(0x3a4d6b).mul(env.ambient).lerp(env.sky_horizon, 0.34);
    let mtn_snow = Rgb::hex(0xdce6f2).mul(env.ambient).lerp(env.sky_horizon, 0.22);
    for x in 0..SCENE_W as i32 {
        let fx = x as f32;
        let ridge = 78.0
            - (fx * 0.028).sin().abs() * 24.0
            - (fx * 0.071 + 1.2).sin() * 11.0
            - (fx * 0.145 + 0.4).cos().abs() * 5.0;
        let top = ridge.round() as i32;
        let snow_line = top + 9 + ((fx * 0.11).sin() * 3.0) as i32 + (env.snow_cover * 14.0) as i32;
        for y in top..water_y {
            let col = if y < snow_line && y < 86 + (env.snow_cover * 22.0) as i32 {
                mtn_snow
            } else {
                mtn_base
            };
            fb.set(x, y, col);
        }
    }

    // Mid-ground dramatic fjord cliffs framing left and right
    let cliff_col = Rgb::hex(0x283644).mul(env.ambient).lerp(env.sky_horizon, 0.14);
    let cliff_hi = Rgb::hex(0x3b4d5d).mul(env.ambient);
    for x in 0..SCENE_W as i32 {
        let fx = x as f32;
        // Left cliff tapering into fjord
        let left_h = if x < 145 {
            let t = 1.0 - (fx / 145.0).powf(1.55);
            water_y as f32 - t * (46.0 + (fx * 0.09).sin() * 6.0)
        } else {
            water_y as f32 + 5.0
        };
        // Right cliff rising steeply
        let right_h = if x > 180 {
            let t = ((fx - 180.0) / 140.0).powf(1.35);
            water_y as f32 - t * (54.0 + (fx * 0.08 + 2.0).cos() * 7.0)
        } else {
            water_y as f32 + 5.0
        };
        let top = (left_h.min(right_h)).round() as i32;
        for y in top..water_y {
            let is_top = y < top + 3;
            let mut c = if is_top && env.snow_cover > 0.3 {
                Rgb::hex(0xdde7f3).mul(env.ambient)
            } else if ((x + y * 2) % 7) == 0 {
                cliff_hi
            } else {
                cliff_col
            };
            if is_top && env.snow_cover <= 0.3 {
                c = cliff_hi;
            }
            fb.set(x, y, c);
        }
    }

    // Pines along the right cliff ridge
    let pine_mid = Rgb::hex(0x1f3830).mul(env.ambient);
    for &(px, py, h) in &[
        (225, 107, 13),
        (242, 102, 15),
        (258, 96, 16),
        (276, 89, 17),
        (294, 82, 18),
        (310, 77, 16),
    ] {
        draw_pine(fb, px, py, h, pine_mid, env.snow_cover);
    }

    // Fjord water + reflections (or frozen ice sheet!)
    draw_water(fb, water_y, w, env, Rgb::hex(0x1c3d59));

    // Sailboat & kayaker on unfrozen fjord
    if !env.frozen {
        // Gentle sailboat gliding across the fjord
        let bx = (130.0 + ((env.t * 4.5) % 160.0)) as i32;
        let bob = (env.t * 2.2).sin().round() as i32;
        let by = water_y + 12 + bob;
        let hull = Rgb::hex(0x7c3e2b).mul(env.ambient);
        let sail = Rgb::hex(0xf4efe4).mul(env.ambient);
        let mast = Rgb::hex(0x4a3529).mul(env.ambient);
        // Hull
        fb.rect(bx - 6, by, 13, 2, hull);
        fb.rect(bx - 4, by + 2, 9, 1, hull.scale(0.8));
        // Mast + mainsail + jib
        fb.rect(bx, by - 13, 1, 13, mast);
        for dy in 0..11 {
            let w_sail = (dy * 7 / 11).max(1);
            fb.rect(bx + 1, by - 12 + dy, w_sail, 1, sail);
        }
        for dy in 2..10 {
            let w_jib = ((dy - 2) * 4 / 8).max(1);
            fb.rect(bx - w_jib, by - 10 + dy, w_jib, 1, sail.scale(0.92));
        }
        // Tiny red pennant
        fb.rect(bx - 2, by - 13, 2, 1, Rgb::hex(0xd94848).mul(env.ambient));
        // Water wake & reflection
        fb.rect_blend(bx - 8, by + 3, 17, 1, Rgb::hex(0xcde2f2).mul(env.ambient), 0.35);
        fb.rect_blend(bx - 3, by + 4, 8, 5, sail, 0.18);

        // Small kayaker paddling in the foreground channel
        let kx = (240.0 - ((env.t * 6.2) % 150.0)) as i32;
        let ky = water_y + 30;
        let kayak = Rgb::hex(0xd9802b).mul(env.ambient);
        fb.rect(kx - 4, ky, 9, 1, kayak);
        fb.rect(kx - 2, ky + 1, 5, 1, kayak.scale(0.85));
        fb.rect(kx, ky - 2, 2, 2, Rgb::hex(0x283649).mul(env.ambient));
        // Animated paddle stroke
        let stroke = (env.t * 5.0).sin();
        let py = ky - 1 + if stroke > 0.0 { 1 } else { -1 };
        fb.line(kx - 2, py, kx + 3, ky - 1 - (py - (ky - 1)), Rgb::hex(0xc8b293).mul(env.ambient), 0.9);
        fb.rect_blend(kx + 4, ky + 1, 6, 1, Rgb::hex(0xcde2f2).mul(env.ambient), 0.3);
    }

    // Foreground rocky shore on left + cozy red Nordic cabin
    let shore_col = Rgb::hex(0x273236).mul(env.ambient);
    let grass_col = Rgb::hex(0x2d4838)
        .lerp(Rgb::hex(0xdde8f4), env.snow_cover * 0.9)
        .mul(env.ambient);
    for x in 0..118i32 {
        let fx = x as f32;
        let slope = 128.0 + (fx / 118.0).powf(2.2) * 52.0 - (fx * 0.08).sin() * 3.0;
        let top = slope.round() as i32;
        for y in top..SCENE_H as i32 {
            let c = if y < top + 4 { grass_col } else { shore_col };
            fb.set(x, y, c);
        }
    }

    // Pines behind & beside the cabin
    let pine_fg = Rgb::hex(0x162e27).mul(env.ambient);
    draw_pine(fb, 14, 134, 28, pine_fg, env.snow_cover);
    draw_pine(fb, 26, 132, 22, pine_fg.scale(1.1), env.snow_cover);
    draw_pine(fb, 86, 142, 24, pine_fg, env.snow_cover);

    // Red Nordic cabin (`x = 38..74`, base `y = 138`)
    let cx = 40;
    let cy = 122;
    let wall_red = Rgb::hex(0xa8332c).mul(env.ambient);
    let wall_dark = Rgb::hex(0x7c231f).mul(env.ambient);
    let trim = Rgb::hex(0xe4e0d8).mul(env.ambient);
    let roof = Rgb::hex(0x2d323a).mul(env.ambient);

    // Chimney + cold-weather smoke
    fb.rect(cx + 22, cy - 11, 4, 10, Rgb::hex(0x4a4545).mul(env.ambient));
    draw_chimney_smoke(fb, cx + 24, cy - 12, w, env);

    // Cabin walls
    fb.rect(cx, cy, 30, 16, wall_red);
    fb.rect(cx + 21, cy, 9, 16, wall_dark);
    // White corner trim
    fb.rect(cx, cy, 1, 16, trim);
    fb.rect(cx + 20, cy, 1, 16, trim);
    fb.rect(cx + 29, cy, 1, 16, trim);

    // Pitched roof
    for dy in 0..10 {
        let inset = 9 - dy;
        let x0 = cx - 2 + inset;
        let w_row = 34 - inset * 2;
        let c = if env.snow_cover > 0.3 && dy < 4 {
            Rgb::hex(0xe8eff8).mul(env.ambient)
        } else {
            roof
        };
        fb.rect(x0, cy - 10 + dy, w_row, 1, c);
    }
    if env.snow_cover > 0.3 {
        fb.rect(cx - 2, cy - 1, 34, 2, Rgb::hex(0xe8eff8).mul(env.ambient));
    }

    // Door & glowing windows
    fb.rect(cx + 23, cy + 7, 4, 9, Rgb::hex(0x4b2f21).mul(env.ambient));
    let win_col = if env.lights_on {
        env.warm_glow
    } else {
        Rgb::hex(0x4b6884).mul(env.ambient)
    };
    for &wx in &[cx + 4, cx + 12] {
        fb.rect(wx - 1, cy + 4, 6, 6, trim);
        fb.rect(wx, cy + 5, 4, 4, win_col);
        if env.lights_on {
            // Soft warm window halo
            fb.disc(wx + 2, cy + 7, 7, env.warm_glow, 0.14);
        }
    }

    // Festive Christmas lights along eaves (Dec 20 – Jan 4)
    if w.festive_lights {
        draw_festive_string(fb, cx - 1, cx + 30, cy, env);
    }
}

// ---------------------------------------------------------------------------
// Scene 2: Harbor Wharves (Bryggene & Arched Bridge)
// ---------------------------------------------------------------------------

fn draw_harbor(fb: &mut FrameBuf, w: &EffectiveWeather, env: &SceneEnv) {
    let water_y = 120i32;

    // Distant soft forested ridge
    let ridge_col = Rgb::hex(0x394b5e).mul(env.ambient).lerp(env.sky_horizon, 0.3);
    for x in 0..SCENE_W as i32 {
        let fx = x as f32;
        let top = (88.0 - (fx * 0.022).sin() * 14.0 - (fx * 0.055 + 1.0).cos() * 6.0).round() as i32;
        for y in top..water_y {
            fb.set(x, y, ridge_col);
        }
    }

    // Iconic colorful Nordic wharf houses on pilings (`x = 120..316`)
    let houses: &[(i32, i32, i32, u32, u32)] = &[
        (124, 28, 34, 0xc77b2f, 0x4b2d26), // ochre
        (153, 30, 38, 0xa8372e, 0x323740), // Nordic red
        (184, 26, 32, 0x456278, 0x3b3532), // slate blue
        (211, 32, 40, 0xd49d3a, 0x4a2f28), // mustard
        (244, 28, 35, 0x8d4035, 0x303640), // rust
        (273, 32, 37, 0x4f6b58, 0x3a322d), // sage green
    ];

    let piling_col = Rgb::hex(0x3a2c22).mul(env.ambient);
    for &(hx, hw, hh, wall_hex, roof_hex) in houses {
        let base_y = water_y - 6;
        let top_y = base_y - hh;
        // Wooden pilings down to water
        for px in (hx + 2..hx + hw - 2).step_by(6) {
            fb.rect(px, base_y, 2, 7, piling_col);
        }
        fb.rect(hx, base_y, hw, 2, piling_col.scale(1.15));

        let wall = Rgb::hex(wall_hex).mul(env.ambient);
        let wall_shade = wall.scale(0.84);
        let roof = Rgb::hex(roof_hex).mul(env.ambient);
        let trim = Rgb::hex(0xded9cf).mul(env.ambient);

        // Main timber facade with vertical siding ribs
        for x in hx..(hx + hw) {
            let c = if (x - hx) % 3 == 0 { wall_shade } else { wall };
            fb.rect(x, top_y, 1, hh, c);
        }

        // Gabled pitched roof
        let gable_h = hw / 2;
        for dy in 0..gable_h {
            let x0 = hx + dy;
            let w_row = (hw - dy * 2).max(1);
            let y = top_y - dy;
            fb.rect(x0, y, w_row, 1, wall);
            // Roof edges
            let edge_col = if env.snow_cover > 0.3 {
                Rgb::hex(0xe8eff8).mul(env.ambient)
            } else {
                roof
            };
            fb.rect(x0 - 1, y, 2, 1, edge_col);
            fb.rect(x0 + w_row - 1, y, 2, 1, edge_col);
        }

        // Chimney on alternating houses + cold smoke
        if (hx % 2) == 0 {
            fb.rect(hx + hw - 7, top_y - gable_h + 2, 3, 7, Rgb::hex(0x4c4340).mul(env.ambient));
            draw_chimney_smoke(fb, hx + hw - 6, top_y - gable_h + 1, w, env);
        }

        // Multi-story wharf windows (deterministic lit pattern at dusk/night)
        let cols = (hw - 6) / 8;
        let rows = (hh - 8) / 10;
        for r in 0..rows {
            for c in 0..cols {
                let wx = hx + 4 + c * 8;
                let wy = top_y + 5 + r * 10;
                let lit = env.lights_on && hash01((hx * 7 + r * 13 + c * 29) as u32) > 0.25;
                let wcol = if lit {
                    env.warm_glow
                } else {
                    Rgb::hex(0x28384a).mul(env.ambient)
                };
                fb.rect(wx - 1, wy - 1, 6, 7, trim);
                fb.rect(wx, wy, 4, 5, wcol);
                if lit {
                    fb.disc(wx + 2, wy + 2, 5, env.warm_glow, 0.10);
                }
            }
        }

        if w.festive_lights {
            draw_festive_string(fb, hx + 1, hx + hw - 2, base_y - 1, env);
        }
    }

    // Left bank quay & trees
    let quay = Rgb::hex(0x3a3c42).mul(env.ambient);
    fb.rect(0, water_y - 8, 36, 9, quay);
    if env.snow_cover > 0.3 {
        fb.rect(0, water_y - 9, 36, 2, Rgb::hex(0xe6eef8).mul(env.ambient));
    }
    let pine_col = Rgb::hex(0x1b342b).mul(env.ambient);
    draw_pine(fb, 10, water_y - 8, 22, pine_col, env.snow_cover);
    draw_pine(fb, 24, water_y - 8, 17, pine_col.scale(1.1), env.snow_cover);

    // Iconic red arched wooden bridge spanning left bank to wharves (`x = 28..126`)
    let bridge_deck = water_y - 12;
    let bridge_wood = Rgb::hex(0x694c3a).mul(env.ambient);
    let portal_red = Rgb::hex(0xb3352e).mul(env.ambient);
    // Bridge piers
    fb.rect(48, bridge_deck + 2, 5, 11, Rgb::hex(0x4e5259).mul(env.ambient));
    fb.rect(96, bridge_deck + 2, 5, 11, Rgb::hex(0x4e5259).mul(env.ambient));
    // Slight arched deck & railing
    for x in 28..126 {
        let t = (x - 28) as f32 / 98.0;
        let arch = ((t * std::f32::consts::PI).sin() * 4.0).round() as i32;
        let y = bridge_deck - arch;
        fb.rect(x, y, 1, 3, bridge_wood);
        if x % 3 == 0 {
            fb.rect(x, y - 3, 1, 3, bridge_wood.scale(1.15));
        }
        fb.set(x, y - 3, bridge_wood.scale(1.2));
        if env.snow_cover > 0.35 {
            fb.set(x, y - 4, Rgb::hex(0xe8eff8).mul(env.ambient));
        }
    }
    // Red portal arches on the bridge (Gamle Bybro nod)
    for &ax in &[50, 98] {
        fb.rect(ax, bridge_deck - 18, 2, 16, portal_red);
        fb.rect(ax + 10, bridge_deck - 18, 2, 16, portal_red);
        fb.rect(ax - 1, bridge_deck - 20, 14, 3, portal_red.scale(1.1));
        if env.snow_cover > 0.35 {
            fb.rect(ax - 1, bridge_deck - 21, 14, 1, Rgb::hex(0xe8eff8).mul(env.ambient));
        }
        // Bridge lantern
        let lx = ax + 5;
        let ly = bridge_deck - 15;
        if env.lights_on {
            fb.disc(lx, ly, 6, env.warm_glow, 0.20);
            fb.rect(lx, ly, 2, 2, Rgb::hex(0xfff1b0));
        } else {
            fb.rect(lx, ly, 2, 2, Rgb::hex(0x525a64).mul(env.ambient));
        }
    }

    // Animated pedestrians strolling across the bridge
    let walker_col = Rgb::hex(0x1d2534).mul(env.ambient);
    for i in 0..2 {
        let dir = if i == 0 { 1.0 } else { -1.0 };
        let phase = ((env.t * 4.2 + i as f32 * 45.0) % 90.0) / 90.0;
        let wx = if dir > 0.0 {
            32 + (phase * 88.0) as i32
        } else {
            120 - (phase * 88.0) as i32
        };
        let t = (wx - 28) as f32 / 98.0;
        let arch = ((t * std::f32::consts::PI).sin() * 4.0).round() as i32;
        let wy = bridge_deck - arch - 4;
        let step = ((env.t * 6.0 + i as f32) as i32) & 1;
        fb.set(wx, wy - 2, walker_col); // head
        fb.rect(wx, wy - 1, 2, 2, if i == 0 { Rgb::hex(0x9e3a3a).mul(env.ambient) } else { Rgb::hex(0x3a5c7e).mul(env.ambient) });
        fb.set(wx + step, wy + 1, walker_col); // legs
    }

    // Seabirds gliding across the sky during non-stormy daytime
    if env.daylight > 0.3 && env.storminess < 0.7 {
        let bird_col = Rgb::hex(0xe6ecf2).mul(env.ambient);
        for i in 0..4 {
            let bx = (((env.t * (10.0 + i as f32 * 2.5)) + i as f32 * 78.0) % (SCENE_W as f32 + 20.0) - 10.0) as i32;
            let by = 26 + (i * 9) + ((env.t * 1.6 + i as f32).sin() * 3.0) as i32;
            let flap = if ((env.t * 5.0 + i as f32 * 1.4).sin()) > 0.0 { -1 } else { 1 };
            fb.set(bx, by, bird_col);
            fb.set(bx - 1, by + flap, bird_col);
            fb.set(bx - 2, by + flap, bird_col);
            fb.set(bx + 1, by + flap, bird_col);
            fb.set(bx + 2, by + flap, bird_col);
        }
    }

    // River water reflecting the colorful wharf buildings (or frozen ice with skaters!)
    draw_water(fb, water_y, w, env, Rgb::hex(0x1f364b));

    if env.frozen {
        // Two tiny ice skaters gliding in graceful figure-8 loops on Nidelva
        for i in 0..2 {
            let a = env.t * 0.75 + i as f32 * std::f32::consts::PI;
            let sx = 120 + i * 75 + (a.cos() * 28.0) as i32;
            let sy = water_y + 24 + ((a * 2.0).sin() * 9.0) as i32;
            let coat = if i == 0 {
                Rgb::hex(0xc94242).mul(env.ambient)
            } else {
                Rgb::hex(0x3a6a9c).mul(env.ambient)
            };
            // Tiny shadow on ice
            fb.rect_blend(sx - 2, sy + 2, 5, 1, Rgb::hex(0x3d546b).mul(env.ambient), 0.45);
            fb.set(sx, sy - 3, Rgb::hex(0x282424).mul(env.ambient));
            fb.rect(sx - 1, sy - 2, 3, 3, coat);
            fb.set(sx - 1, sy + 1, Rgb::hex(0x1c2026).mul(env.ambient));
            fb.set(sx + 1, sy + 1, Rgb::hex(0x1c2026).mul(env.ambient));
        }
    }
}

// ---------------------------------------------------------------------------
// Scene 3: Forest Tarn (Tjern)
// ---------------------------------------------------------------------------

fn draw_tarn(fb: &mut FrameBuf, w: &EffectiveWeather, env: &SceneEnv) {
    let water_y = 116i32;

    // Distant misty forest hills
    let far_hill = Rgb::hex(0x364d57).mul(env.ambient).lerp(env.sky_horizon, 0.38);
    let mid_hill = Rgb::hex(0x243b39).mul(env.ambient).lerp(env.sky_horizon, 0.22);
    for x in 0..SCENE_W as i32 {
        let fx = x as f32;
        let far_y = (86.0 - (fx * 0.021).sin() * 14.0 - (fx * 0.052 + 0.7).cos() * 5.0).round() as i32;
        let mid_y = (98.0 - (fx * 0.032 + 2.0).sin() * 9.0 - (fx * 0.09).cos() * 3.0).round() as i32;
        for y in far_y..water_y {
            fb.set(x, y, far_hill);
        }
        for y in mid_y..water_y {
            fb.set(x, y, mid_hill);
        }
    }

    // Far-shore spruce treeline across the tarn
    let far_tree = Rgb::hex(0x1b332d).mul(env.ambient).lerp(env.sky_horizon, 0.14);
    for i in 0..24 {
        let tx = 8 + i * 13 + (hash_u32(i as u32 * 17) % 6) as i32;
        let th = 14 + (hash_u32(i as u32 * 31 + 5) % 14) as i32;
        draw_pine(fb, tx, water_y, th, far_tree, env.snow_cover);
    }

    // Calm forest tarn water (or frozen winter ice!)
    draw_water(fb, water_y, w, env, Rgb::hex(0x1a3338));

    // Ducks swimming calmly during daytime on unfrozen tarn
    if !env.frozen && env.daylight > 0.25 && env.storminess < 0.75 {
        for i in 0..3 {
            let speed = 2.6 + i as f32 * 0.6;
            let dx = (96.0 + ((env.t * speed + i as f32 * 52.0) % 145.0)) as i32;
            let dy = water_y + 16 + i * 9;
            let body = if i == 0 {
                Rgb::hex(0x6e5440).mul(env.ambient)
            } else {
                Rgb::hex(0x886c52).mul(env.ambient)
            };
            let head = if i == 0 {
                Rgb::hex(0x285942).mul(env.ambient)
            } else {
                body.scale(0.9)
            };
            fb.rect(dx - 2, dy, 4, 2, body);
            fb.rect(dx + 2, dy - 1, 2, 2, head);
            fb.set(dx + 4, dy, Rgb::hex(0xd99e32).mul(env.ambient)); // beak
            // V-wake ripples
            let wake = Rgb::hex(0xbcd5dc).mul(env.ambient);
            fb.blend(dx - 4, dy + 1, wake, 0.35);
            fb.blend(dx - 6, dy + 2, wake, 0.25);
            fb.blend(dx - 5, dy, wake, 0.25);
        }
    }

    // Frozen tarn visitor: quiet roe deer near the right snowy bank
    if env.frozen {
        let rx = 205;
        let ry = water_y + 22;
        let deer = Rgb::hex(0x6b4c38).mul(env.ambient);
        let dark = Rgb::hex(0x3a2a20).mul(env.ambient);
        // Legs
        fb.rect(rx - 3, ry, 1, 5, dark);
        fb.rect(rx - 1, ry, 1, 5, dark);
        fb.rect(rx + 2, ry, 1, 5, dark);
        fb.rect(rx + 4, ry, 1, 5, dark);
        // Body, neck, head (head dips slightly every few seconds)
        fb.rect(rx - 4, ry - 3, 9, 3, deer);
        let graze = if (env.t * 0.4).sin() > 0.6 { 1 } else { 0 };
        fb.rect(rx - 5, ry - 6 + graze, 2, 4, deer);
        fb.rect(rx - 7, ry - 7 + graze, 3, 2, deer);
        fb.set(rx - 5, ry - 8 + graze, dark); // ear
        fb.set(rx + 5, ry - 3, Rgb::hex(0xe4e0d8).mul(env.ambient)); // tail
    }

    // Foreground framing left & right shores + boulders
    let bank = Rgb::hex(0x1f2f28)
        .lerp(Rgb::hex(0xd8e4f0), env.snow_cover * 0.85)
        .mul(env.ambient);
    let earth = Rgb::hex(0x222926).mul(env.ambient);
    for x in 0..84i32 {
        let top = (130.0 + (x as f32 / 84.0).powf(2.0) * 50.0).round() as i32;
        for y in top..SCENE_H as i32 {
            fb.set(x, y, if y < top + 3 { bank } else { earth });
        }
    }
    for x in 236..SCENE_W as i32 {
        let t = (SCENE_W as i32 - 1 - x) as f32 / 84.0;
        let top = (128.0 + t.powf(2.0) * 52.0).round() as i32;
        for y in top..SCENE_H as i32 {
            fb.set(x, y, if y < top + 3 { bank } else { earth });
        }
    }

    // Wooden lakeside dock jutting out from left shore (`x = 46..102`)
    let pier_y = 144;
    let wood = Rgb::hex(0x634733).mul(env.ambient);
    let wood_hi = Rgb::hex(0x7c5a42).mul(env.ambient);
    for &px in &[56, 74, 94] {
        fb.rect(px, pier_y + 2, 2, 12, wood.scale(0.75));
    }
    fb.rect(44, pier_y, 58, 3, wood);
    for x in (46..100).step_by(4) {
        fb.rect(x, pier_y, 2, 1, wood_hi);
    }
    if env.snow_cover > 0.35 {
        fb.rect(45, pier_y - 1, 56, 1, Rgb::hex(0xe8eff8).mul(env.ambient));
    }

    // Lantern post at end of dock
    let lx = 96;
    let ly = pier_y - 16;
    fb.rect(lx, ly, 2, 17, wood.scale(0.8));
    fb.rect(lx + 1, ly, 5, 1, wood.scale(0.8));
    if env.lights_on {
        let flicker = 0.88 + 0.12 * (env.t * 7.5).sin();
        fb.disc(lx + 5, ly + 3, 12, env.warm_glow, 0.14 * flicker);
        fb.disc(lx + 5, ly + 3, 6, env.warm_glow, 0.28 * flicker);
        fb.rect(lx + 4, ly + 2, 3, 3, Rgb::hex(0xfff4bc));
        // Warm reflection shimmer directly beneath lantern on water
        for dy in 18..30 {
            let wobble = ((env.t * 3.5 + dy as f32 * 0.7).sin() * 2.0) as i32;
            fb.rect_blend(lx + 3 + wobble, ly + dy, 4, 1, env.warm_glow, 0.28 * flicker);
        }
    } else {
        fb.rect(lx + 4, ly + 2, 3, 3, Rgb::hex(0x5a6874).mul(env.ambient));
    }

    // Foreground tall spruces framing the sides
    let fg_pine = Rgb::hex(0x122620).mul(env.ambient);
    draw_pine(fb, 14, 144, 46, fg_pine, env.snow_cover);
    draw_pine(fb, 34, 140, 34, fg_pine.scale(1.12), env.snow_cover);
    draw_pine(fb, 286, 142, 38, fg_pine.scale(1.1), env.snow_cover);
    draw_pine(fb, 306, 148, 48, fg_pine, env.snow_cover);

    // Festive lights strung along the dock rail in late Dec / early Jan
    if w.festive_lights {
        draw_festive_string(fb, 50, 94, pier_y - 1, env);
    }

    // Swaying reeds on right bank
    let reed = Rgb::hex(0x304a34).mul(env.ambient);
    for i in 0..9 {
        let rx = 246 + i * 5;
        let sway = ((env.t * 1.8 + i as f32 * 0.7).sin() * 1.5).round() as i32;
        fb.line(rx, 154, rx + sway, 142 - (i % 3) * 2, reed, 0.9);
    }

    // Warm clear-night fireflies drifting over the reeds & shore
    if !env.frozen && !w.solar.is_day && w.temp_c >= 14.0 && w.condition.rain_intensity() == 0.0 {
        for i in 0..14u32 {
            let phase = hash01(i * 71 + 3) * std::f32::consts::TAU;
            let pulse = ((env.t * (1.8 + hash01(i) * 1.4) + phase).sin() * 0.5 + 0.5).powi(2);
            let fx = (40.0 + hash01(i * 19 + 1) * 240.0 + (env.t * 0.6 + phase).cos() * 10.0) as i32;
            let fy = (122.0 + hash01(i * 29 + 7) * 44.0 + (env.t * 0.9 + phase).sin() * 5.0) as i32;
            fb.disc(fx, fy, 2, Rgb::hex(0xe8ff78), pulse * 0.25);
            fb.blend(fx, fy, Rgb::hex(0xf8ffb8), pulse * 0.95);
        }
    }
}

// ---------------------------------------------------------------------------
// Foreground weather effects: fog, rain, snow, lightning
// ---------------------------------------------------------------------------

pub(super) fn draw_weather_fx(fb: &mut FrameBuf, w: &EffectiveWeather, env: &SceneEnv) {
    // Fog & valley mist bands
    let fog = w.condition.fog_density();
    if fog > 0.05 {
        let fog_col = Rgb::hex(0xc8d4e0).mul(env.ambient).lerp(env.sky_horizon, 0.45);
        for band in 0..4 {
            let y0 = 96 + band * 16;
            let shift = (env.t * (3.0 + band as f32 * 1.2)) as i32;
            for y in y0..(y0 + 18).min(SCENE_H as i32) {
                let edge = 1.0 - ((y - y0 - 9).abs() as f32 / 10.0).clamp(0.0, 1.0);
                for x in 0..SCENE_W as i32 {
                    let wave = ((x + shift) as f32 * 0.03 + band as f32 * 1.7).sin() * 0.5 + 0.5;
                    let a = fog * edge * (0.18 + wave * 0.24);
                    fb.blend(x, y, fog_col, a);
                }
            }
        }
    }

    // Forked pixel lightning bolt during thunderstorm flash
    if env.flash > 0.35 {
        let bolt_seed = (env.t / 7.5).floor() as u32;
        let mut bx = 65 + (hash_u32(bolt_seed.wrapping_mul(83).wrapping_add(5)) % 190) as i32;
        let mut by = 6;
        let bolt_col = Rgb::hex(0xf2f7ff);
        let glow_col = Rgb::hex(0xa8c8ff);
        for seg in 0..8u32 {
            let nx = bx
                + ((hash_u32(bolt_seed.wrapping_mul(31).wrapping_add(seg.wrapping_mul(17))) % 15)
                    as i32
                    - 7);
            let ny = by + 13;
            fb.line(bx - 1, by, nx - 1, ny, glow_col, 0.45);
            fb.line(bx + 1, by, nx + 1, ny, glow_col, 0.45);
            fb.line(bx, by, nx, ny, bolt_col, 0.98);
            if seg == 3 {
                fb.line(nx, ny, nx + 14, ny + 18, glow_col, 0.75);
            }
            bx = nx;
            by = ny;
        }
    }

    // Rain / Drizzle / HeavyRain / Sleet streaks + water splash rings
    let rain = w.condition.rain_intensity();
    if rain > 0.05 {
        let drops = (45.0 + rain * 165.0) as u32;
        let slant = (1.0 + (w.wind_kmh / 18.0).clamp(0.0, 3.0)).round() as i32;
        let speed = 155.0 + rain * 85.0;
        let col = Rgb::hex(0x9ec0de).mul(env.ambient).lerp(Rgb::hex(0xdceeff), 0.35);
        for i in 0..drops {
            let seed = i * 97 + 13;
            let len = if i % 3 == 0 { 6 } else { 4 };
            let y = ((hash01(seed + 1) * SCENE_H as f32 + env.t * speed * (0.85 + hash01(seed + 2) * 0.35))
                % (SCENE_H as f32 + 12.0)) as i32
                - 6;
            let x = ((hash01(seed) * SCENE_W as f32 + env.t * (slant as f32 * 24.0))
                % SCENE_W as f32) as i32;
            let alpha = if i % 3 == 0 { 0.58 } else { 0.34 };
            fb.line(x, y, x + slant, y + len, col, alpha);
        }

        // Expanding splash rings on the lower water/ground
        let splashes = (12.0 + rain * 22.0) as u32;
        for i in 0..splashes {
            let cycle = (env.t * 2.6 + hash01(i * 43 + 7) * 5.0) % 1.0;
            let slot = (env.t * 2.6 + hash01(i * 43 + 7) * 5.0).floor() as u32;
            let sx = (hash_u32(slot.wrapping_mul(59).wrapping_add(i.wrapping_mul(23)))
                % SCENE_W as u32) as i32;
            let sy = 122
                + (hash_u32(slot.wrapping_mul(37).wrapping_add(i.wrapping_mul(19))) % 54) as i32;
            let r = (cycle * 3.0) as i32;
            let a = (1.0 - cycle) * 0.42;
            fb.blend(sx - r, sy, col, a);
            fb.blend(sx + r, sy, col, a);
            if r == 0 {
                fb.blend(sx, sy - 1, col, a);
            }
        }
    }

    // Snowflakes (2 parallax layers with gentle sinusoidal drift)
    let snow = w.condition.snow_intensity();
    if snow > 0.05 {
        let flakes = (65.0 + snow * 120.0) as u32;
        let wind_x = 8.0 + w.wind_kmh * 0.55;
        let flake_col = Rgb::hex(0xf0f6ff).lerp(env.ambient, 0.25);
        for i in 0..flakes {
            let seed = i * 73 + 29;
            let fg = i % 4 == 0;
            let fall = if fg { 34.0 } else { 19.0 } * (0.75 + hash01(seed + 1) * 0.5);
            let y = ((hash01(seed + 2) * SCENE_H as f32 + env.t * fall) % SCENE_H as f32) as i32;
            let sway = (env.t * 1.8 + hash01(seed + 3) * std::f32::consts::TAU).sin() * if fg { 5.0 } else { 2.5 };
            let x = ((hash01(seed) * SCENE_W as f32 + env.t * wind_x * if fg { 1.0 } else { 0.55 } + sway)
                .rem_euclid(SCENE_W as f32)) as i32;
            if fg {
                fb.rect_blend(x, y, 2, 2, flake_col, 0.88);
            } else {
                fb.blend(x, y, flake_col, 0.58);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::WeatherWallpaperConfig;
    use crate::system::weather::{effective_weather, SolarState};

    fn avg_luma(rgba: &[u8]) -> f32 {
        let mut sum = 0.0f64;
        for px in rgba.as_chunks::<4>().0 {
            sum += 0.299 * px[0] as f64 + 0.587 * px[1] as f64 + 0.114 * px[2] as f64;
        }
        (sum / (rgba.len() / 4) as f64) as f32
    }

    #[test]
    fn parses_scene_ids_and_slugs() {
        assert_eq!(WeatherSceneId::parse("weather:train"), Some(WeatherSceneId::Train));
        assert_eq!(WeatherSceneId::parse("window"), Some(WeatherSceneId::TrainWindow));
        assert_eq!(WeatherSceneId::parse("viaduct"), Some(WeatherSceneId::TrainBridge));
        assert_eq!(WeatherSceneId::parse("weather:citadel"), Some(WeatherSceneId::Citadel));
        assert_eq!(WeatherSceneId::parse("shogun"), Some(WeatherSceneId::Shogun));
        assert_eq!(WeatherSceneId::parse("deadlands"), Some(WeatherSceneId::Deadlands));
        assert_eq!(WeatherSceneId::parse("norse"), Some(WeatherSceneId::Norse));
        assert_eq!(WeatherSceneId::parse("olympus"), Some(WeatherSceneId::Olympus));
        assert_eq!(WeatherSceneId::parse("camp"), Some(WeatherSceneId::Camp));
        assert_eq!(WeatherSceneId::parse("windmill"), Some(WeatherSceneId::Windmill));
        assert_eq!(WeatherSceneId::parse("lighthouse"), Some(WeatherSceneId::Lighthouse));
        assert_eq!(WeatherSceneId::parse("portal"), Some(WeatherSceneId::Portal));
        assert_eq!(WeatherSceneId::parse("dockyard"), Some(WeatherSceneId::Dockyard));
        assert_eq!(WeatherSceneId::parse("weather:fjord"), Some(WeatherSceneId::Fjord));
        assert_eq!(WeatherSceneId::parse("Harbor"), Some(WeatherSceneId::Harbor));
        assert_eq!(WeatherSceneId::parse("tjern"), Some(WeatherSceneId::Tarn));
        assert_eq!(WeatherSceneId::parse("unknown"), None);
    }

    #[test]
    fn renders_all_scenes_and_reacts_to_day_night_and_freeze() {
        let cfg = WeatherWallpaperConfig::default();
        let mut day = effective_weather(&cfg);
        day.condition = WeatherCondition::Clear;
        day.temp_c = 18.0;
        day.cloud_cover = 10;
        day.solar = SolarState::from_angles(48.0, 0.45, true, 0.25, -30.0);

        let mut night = day.clone();
        night.solar = SolarState::from_angles(-30.0, 0.1, false, 0.5, 40.0);

        let mut frozen = day.clone();
        frozen.temp_c = -8.0;

        for &scene in WeatherSceneId::ALL {
            let (fw, fh) = scene.dimensions();
            let f_day = render_frame(scene, &day, 3.0);
            let f_night = render_frame(scene, &night, 3.0);
            let f_frozen = render_frame(scene, &frozen, 3.0);

            assert_eq!(f_day.len(), fw * fh * 4);
            assert!(
                avg_luma(&f_day) > avg_luma(&f_night) + 15.0,
                "scene {scene:?} day should be brighter than night"
            );
            assert_ne!(f_day, f_frozen, "scene {scene:?} should change when frozen");
        }
    }

    #[test]
    fn pixel_train_cycles_through_all_biomes_and_tunnels() {
        let cfg = WeatherWallpaperConfig::default();
        let mut day = effective_weather(&cfg);
        day.condition = WeatherCondition::Clear;
        day.temp_c = 16.0;
        day.solar = SolarState::from_angles(35.0, 0.5, true, 0.25, -30.0);

        let lake = render_frame(WeatherSceneId::Train, &day, 10.0);
        let tunnel = render_frame(WeatherSceneId::Train, &day, 39.7);
        let meadow = render_frame(WeatherSceneId::Train, &day, 52.0);
        let seaside = render_frame(WeatherSceneId::Train, &day, 94.0);
        let town = render_frame(WeatherSceneId::Train, &day, 136.0);
        let bridge = render_frame(WeatherSceneId::Train, &day, 178.0);

        assert!(avg_luma(&lake) > avg_luma(&tunnel) + 25.0, "tunnel should darken scene");
        assert_ne!(lake, meadow);
        assert_ne!(meadow, seaside);
        assert_ne!(seaside, town);
        assert_ne!(town, bridge);
    }

    #[test]
    fn renders_all_scenes_at_t_zero_and_all_conditions_without_overflow() {
        let cfg = WeatherWallpaperConfig::default();
        let base = effective_weather(&cfg);
        let conditions = [
            WeatherCondition::Clear,
            WeatherCondition::Cloudy,
            WeatherCondition::Fog,
            WeatherCondition::Rain,
            WeatherCondition::HeavyRain,
            WeatherCondition::Thunderstorm,
            WeatherCondition::Snow,
        ];
        // Including t=0.0 (initial live wallpaper frame), mid-journey, tunnel, and large t.
        let times = [0.0f32, 5.5, 39.7, 86_400.0];
        for &cond in &conditions {
            let mut w = base.clone();
            w.condition = cond;
            w.cloud_cover = 100;
            w.temp_c = if cond == WeatherCondition::Snow { -5.0 } else { 12.4 };
            w.solar = if cond == WeatherCondition::Thunderstorm {
                SolarState::from_angles(-20.0, 0.2, false, 0.5, 35.0)
            } else {
                SolarState::from_angles(22.0, 0.55, true, 0.25, -20.0)
            };
            for &scene in WeatherSceneId::ALL {
                let (fw, fh) = scene.dimensions();
                for &t in &times {
                    let frame = render_frame(scene, &w, t);
                    assert_eq!(frame.len(), fw * fh * 4);
                }
            }
        }
    }
}
