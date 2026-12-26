//! Shared *Kingdom Two Crowns*-inspired procedural pixel-art engine (`480 × 270`, 16:9).
//!
//! Provides the cohesive visual grammar shared by every Kingdom-style live wallpaper:
//! - Painterly, dithered multi-band skies with oversized luminous sun/moon halos and aurora
//! - Softly rim-lit drifting pixel clouds & diagonal volumetric god-rays
//! - Deep multi-plane atmospheric perspective (misty mountains → jagged Nordic pine ridges
//!   → low-lying translucent mist ribbons → tall woodland silhouettes → mossy stonework)
//! - Warm flickering firelight, braziers, lanterns & radial additive glow halos
//! - The signature full-width calm **mirror-water shoreline** across the bottom ~28% of the
//!   screen (`y = water_y..270`), reflecting the entire world above with gentle horizontal
//!   ripples, glowing light pillars, and winter ice when frozen
//! - Silky-smooth 30 FPS motion rules: `.round()` integer snapping, `rem_euclid` seamless
//!   wrapping, zero vertical camera jitter, and wrapping hash seeds safe at `t = 0.0` and large `t`.

use crate::system::weather::{EffectiveWeather, WeatherCondition};
use crate::system::weather_scene::{hash01, hash_u32, FrameBuf, Rgb, SceneEnv, BAYER4};

pub const KINGDOM_W: usize = 480;
pub const KINGDOM_H: usize = 270;
/// Default shoreline row (~28% mirror-water band across the bottom, Kingdom Two Crowns ratio).
pub const DEFAULT_WATER_Y: i32 = 194;

/// Cohesive painterly color palette for a Kingdom-style scene.
#[derive(Clone, Copy)]
pub struct KingdomPalette {
    pub sky_tint: Rgb,
    pub haze_tint: Rgb,
    pub far_mtn: Rgb,
    pub far_forest: Rgb,
    pub mid_forest: Rgb,
    pub near_foliage: Rgb,
    pub near_accent: Rgb,
    pub trunk: Rgb,
    pub stone_lit: Rgb,
    pub stone_shd: Rgb,
    pub moss: Rgb,
    pub grass_lit: Rgb,
    pub grass_shd: Rgb,
    pub water_tint: Rgb,
    pub water_deep: Rgb,
    pub flame_core: Rgb,
    pub flame_outer: Rgb,
}

impl KingdomPalette {
    /// Classic Kingdom Two Crowns woodland heartland (mossy stone, deep spruce, warm amber).
    pub fn heartland() -> Self {
        Self {
            sky_tint: Rgb::hex(0xdde8f2),
            haze_tint: Rgb::hex(0x9fb8c9),
            far_mtn: Rgb::hex(0x4a5d73),
            far_forest: Rgb::hex(0x2c424c),
            mid_forest: Rgb::hex(0x1f3439),
            near_foliage: Rgb::hex(0x284737),
            near_accent: Rgb::hex(0x4a6f46),
            trunk: Rgb::hex(0x26211e),
            stone_lit: Rgb::hex(0x7c838a),
            stone_shd: Rgb::hex(0x454c54),
            moss: Rgb::hex(0x466b43),
            grass_lit: Rgb::hex(0x527a46),
            grass_shd: Rgb::hex(0x2b452d),
            water_tint: Rgb::hex(0x1b3344),
            water_deep: Rgb::hex(0x0b1622),
            flame_core: Rgb::hex(0xfff1b8),
            flame_outer: Rgb::hex(0xf27d2e),
        }
    }

    /// Shogun biome: misty jade hills, cedar & bamboo, crimson maple / sakura accents.
    pub fn shogun() -> Self {
        Self {
            sky_tint: Rgb::hex(0xf2dfd5),
            haze_tint: Rgb::hex(0xc4b0b8),
            far_mtn: Rgb::hex(0x525d78),
            far_forest: Rgb::hex(0x304850),
            mid_forest: Rgb::hex(0x213b3b),
            near_foliage: Rgb::hex(0x2d5444),
            near_accent: Rgb::hex(0xe89eb0),
            trunk: Rgb::hex(0x2b2021),
            stone_lit: Rgb::hex(0x8a8784),
            stone_shd: Rgb::hex(0x4d4a4c),
            moss: Rgb::hex(0x4b7454),
            grass_lit: Rgb::hex(0x4e7c56),
            grass_shd: Rgb::hex(0x264236),
            water_tint: Rgb::hex(0x1e3846),
            water_deep: Rgb::hex(0x0c1721),
            flame_core: Rgb::hex(0xffeeb5),
            flame_outer: Rgb::hex(0xe86438),
        }
    }

    /// Dead Lands biome: brooding gothic slate, plum dusk, pale spectral fog, cold cyan-amber fire.
    pub fn deadlands() -> Self {
        Self {
            sky_tint: Rgb::hex(0x9ca4bd),
            haze_tint: Rgb::hex(0x636682),
            far_mtn: Rgb::hex(0x2f3145),
            far_forest: Rgb::hex(0x222333),
            mid_forest: Rgb::hex(0x181926),
            near_foliage: Rgb::hex(0x232433),
            near_accent: Rgb::hex(0x4c455e),
            trunk: Rgb::hex(0x18161f),
            stone_lit: Rgb::hex(0x6a6c7a),
            stone_shd: Rgb::hex(0x363845),
            moss: Rgb::hex(0x344644),
            grass_lit: Rgb::hex(0x39404a),
            grass_shd: Rgb::hex(0x1e222b),
            water_tint: Rgb::hex(0x161a2b),
            water_deep: Rgb::hex(0x080a14),
            flame_core: Rgb::hex(0xd4f7ff),
            flame_outer: Rgb::hex(0x4ea8cc),
        }
    }

    /// Norse Lands biome: glacial steel blue, frost-tipped spruce, dark tarred pine timber.
    pub fn norse() -> Self {
        Self {
            sky_tint: Rgb::hex(0xc9e0f2),
            haze_tint: Rgb::hex(0x8eaac4),
            far_mtn: Rgb::hex(0x4c627a),
            far_forest: Rgb::hex(0x293e4c),
            mid_forest: Rgb::hex(0x1b2d38),
            near_foliage: Rgb::hex(0x233b3e),
            near_accent: Rgb::hex(0xc4d9eb),
            trunk: Rgb::hex(0x241e1b),
            stone_lit: Rgb::hex(0x8894a1),
            stone_shd: Rgb::hex(0x46525e),
            moss: Rgb::hex(0x46635b),
            grass_lit: Rgb::hex(0x526b5c),
            grass_shd: Rgb::hex(0x273835),
            water_tint: Rgb::hex(0x183044),
            water_deep: Rgb::hex(0x08131f),
            flame_core: Rgb::hex(0xfff0b5),
            flame_outer: Rgb::hex(0xf07a2c),
        }
    }

    /// Call of Olympus biome: warm Mediterranean sun-bleached limestone, cypress & olive groves.
    pub fn olympus() -> Self {
        Self {
            sky_tint: Rgb::hex(0xf2e8d4),
            haze_tint: Rgb::hex(0xc2c9cf),
            far_mtn: Rgb::hex(0x5e6e85),
            far_forest: Rgb::hex(0x3a5254),
            mid_forest: Rgb::hex(0x2b453d),
            near_foliage: Rgb::hex(0x3b5c42),
            near_accent: Rgb::hex(0x7c8f58),
            trunk: Rgb::hex(0x3b2f26),
            stone_lit: Rgb::hex(0xd4cbb8),
            stone_shd: Rgb::hex(0x857c6c),
            moss: Rgb::hex(0x5e7849),
            grass_lit: Rgb::hex(0x7b8f50),
            grass_shd: Rgb::hex(0x445735),
            water_tint: Rgb::hex(0x1c4560),
            water_deep: Rgb::hex(0x0b1f33),
            flame_core: Rgb::hex(0xfff6c4),
            flame_outer: Rgb::hex(0xf59436),
        }
    }

    /// Autumn forest variation (warm russet & burnt amber foliage, moody slate mist).
    pub fn autumn() -> Self {
        Self {
            sky_tint: Rgb::hex(0xf0dfd0),
            haze_tint: Rgb::hex(0xb8a49c),
            far_mtn: Rgb::hex(0x575870),
            far_forest: Rgb::hex(0x473942),
            mid_forest: Rgb::hex(0x36282e),
            near_foliage: Rgb::hex(0x8c422b),
            near_accent: Rgb::hex(0xd48332),
            trunk: Rgb::hex(0x281e1c),
            stone_lit: Rgb::hex(0x827d78),
            stone_shd: Rgb::hex(0x474345),
            moss: Rgb::hex(0x636b3c),
            grass_lit: Rgb::hex(0x8a753d),
            grass_shd: Rgb::hex(0x453b27),
            water_tint: Rgb::hex(0x22303f),
            water_deep: Rgb::hex(0x0d1520),
            flame_core: Rgb::hex(0xfff0b2),
            flame_outer: Rgb::hex(0xf07829),
        }
    }

    /// Blends seasonal snow cover smoothly across foliage, stone, and grass.
    pub fn with_snow(mut self, snow_cover: f32) -> Self {
        if snow_cover > 0.05 {
            let s = (snow_cover * 0.78).clamp(0.0, 0.85);
            let snow = Rgb::hex(0xdce8f4);
            let snow_shd = Rgb::hex(0x8da3bd);
            self.grass_lit = self.grass_lit.lerp(snow, s);
            self.grass_shd = self.grass_shd.lerp(snow_shd, s * 0.8);
            self.moss = self.moss.lerp(snow, s * 0.7);
            self.near_accent = self.near_accent.lerp(snow, s * 0.75);
            self.far_mtn = self.far_mtn.lerp(snow_shd, s * 0.45);
        }
        self
    }
}

/// Applies Kingdom Two Crowns atmospheric perspective: multiplies by ambient lighting
/// and pushes color toward `env.sky_horizon` by `haze` (0.0 = foreground, 0.75 = distant peak).
#[inline]
pub fn atmo(col: Rgb, env: &SceneEnv, haze: f32) -> Rgb {
    col.mul(env.ambient).lerp(env.sky_horizon, haze.clamp(0.0, 0.92))
}

// ---------------------------------------------------------------------------
// 1. Kingdom Painterly Sky, Stars, Oversized Moon/Sun Halo & Aurora
// ---------------------------------------------------------------------------

/// Renders the full painterly Kingdom Two Crowns sky above `water_y`.
///
/// Includes smooth 4×4 Bayer ordered dithering, twinkling stars, subtle Milky Way,
/// optional cold-night aurora ribbons, and an iconic oversized sun/moon with layered
/// translucent concentric atmospheric halo rings.
pub fn draw_kingdom_sky(
    fb: &mut FrameBuf,
    w: &EffectiveWeather,
    env: &SceneEnv,
    pal: &KingdomPalette,
    water_y: i32,
    aurora_boost: f32,
) {
    let w_px = fb.w as i32;
    let h_sky = water_y.clamp(1, fb.h as i32);

    // Subtle biome sky tinting (keeps natural day/dusk/night while giving each realm character)
    let top = env.sky_top.lerp(env.sky_top.mul(pal.sky_tint), 0.35);
    let mid = env.sky_mid.lerp(env.sky_mid.mul(pal.sky_tint), 0.30);
    let hor = env.sky_horizon.lerp(pal.haze_tint.mul(env.ambient), 0.18);

    // Vertical banded gradient with crisp Bayer4 ordered dithering
    for y in 0..h_sky {
        let fy = y as f32 / h_sky as f32;
        let base = if fy < 0.52 {
            top.lerp(mid, (fy / 0.52).powf(0.95))
        } else {
            mid.lerp(hor, ((fy - 0.52) / 0.48).powf(1.15))
        };
        let row = &BAYER4[(y as usize) & 3];
        for x in 0..w_px {
            let d = row[(x as usize) & 3] * (1.0 / 34.0);
            fb.set(x, y, Rgb(base.0 + d, base.1 + d, base.2 + d));
        }
    }

    // Crisp night stars + faint diagonal Milky Way band
    let star_vis = ((1.0 - env.daylight * 2.5) * (1.0 - env.cloud_frac * 0.88)).clamp(0.0, 1.0);
    if star_vis > 0.04 {
        // Subtle Milky Way dust shimmer
        let mw_vis = ((1.0 - env.daylight * 3.5) * (1.0 - env.cloud_frac)).clamp(0.0, 1.0);
        if mw_vis > 0.05 {
            let mw_c = Rgb::hex(0x9ab4e6);
            let mw_w = Rgb::hex(0xd4c2e6);
            for y in 4..(h_sky * 2 / 3) {
                let cx = w_px as f32 * 0.78 - y as f32 * 1.6;
                let x0 = (cx - 48.0).max(0.0) as i32;
                let x1 = (cx + 48.0).min(w_px as f32) as i32;
                for x in x0..x1 {
                    let dist = ((x as f32 - cx) / 46.0).abs();
                    if dist >= 1.0 {
                        continue;
                    }
                    let n1 = hash01(
                        ((x / 3) as u32).wrapping_mul(37) ^ ((y / 3) as u32).wrapping_mul(91),
                    );
                    let n2 = hash01((x as u32).wrapping_mul(17) ^ (y as u32).wrapping_mul(53));
                    if n1 > 0.42 {
                        let a = (1.0 - dist * dist) * (n1 - 0.42) * mw_vis * 0.20;
                        let col = if n2 > 0.72 { mw_w } else { mw_c };
                        fb.add_blend(x, y, col, a);
                    }
                }
            }
        }

        // Starfield (180 stars with soft twinkle)
        for i in 0..180u32 {
            let s = i.wrapping_mul(197).wrapping_add(31);
            let sx = (hash_u32(s) % w_px as u32) as i32;
            let sy = (hash_u32(s.wrapping_add(1)) % (h_sky as u32 * 4 / 5).max(1)) as i32;
            let alt_fade = 1.0 - (sy as f32 / h_sky as f32).powf(1.5);
            let tw = 0.58 + 0.42 * (env.t * (1.1 + hash01(s.wrapping_add(2)) * 2.2) + i as f32).sin();
            let bright = (0.32 + hash01(s.wrapping_add(3)) * 0.68) * star_vis * alt_fade * tw;
            let tint = match i % 5 {
                0 => Rgb::hex(0xffe7c2),
                1 => Rgb::hex(0xc4deff),
                _ => Rgb::hex(0xf4f7ff),
            };
            fb.add_blend(sx, sy, tint, bright);
            if i % 19 == 0 && bright > 0.55 {
                fb.add_blend(sx - 1, sy, tint, bright * 0.35);
                fb.add_blend(sx + 1, sy, tint, bright * 0.35);
                fb.add_blend(sx, sy - 1, tint, bright * 0.35);
                fb.add_blend(sx, sy + 1, tint, bright * 0.35);
            }
        }
    }

    // Northern Aurora Borealis on cold clear nights (or when `aurora_boost > 0`)
    let cold_aurora: f32 = if w.temp_c <= 2.0 { 0.85 } else { 0.0 };
    let aurora_vis = ((1.0 - env.daylight * 3.0)
        * (1.0 - env.cloud_frac * 0.8)
        * cold_aurora.max(aurora_boost))
    .clamp(0.0, 1.0);
    if aurora_vis > 0.06 {
        let c_green = Rgb::hex(0x4ef0a8);
        let c_teal = Rgb::hex(0x3ad4e8);
        let c_violet = Rgb::hex(0x9b68e8);
        for x in 0..w_px {
            let fx = x as f32 * 0.015;
            let wave1 = (fx + env.t * 0.22).sin() * 14.0 + (fx * 2.1 - env.t * 0.14).cos() * 7.0;
            let wave2 = (fx * 1.4 - env.t * 0.18 + 1.8).sin() * 11.0;
            let band_y = (44.0 + wave1 + wave2 * 0.5).round() as i32;
            let curtain_h = 28 + ((fx * 3.0 + env.t * 0.3).sin() * 10.0) as i32;
            let shimmer = 0.5 + 0.5 * (fx * 4.5 + env.t * 0.45).sin();
            for dy in 0..curtain_h {
                let py = band_y - dy;
                if py < 2 || py >= h_sky - 20 {
                    continue;
                }
                let v = dy as f32 / curtain_h.max(1) as f32;
                let fade = (1.0 - v).powf(1.4) * (v * 5.0).min(1.0);
                let col = if v < 0.45 {
                    c_green.lerp(c_teal, v / 0.45)
                } else {
                    c_teal.lerp(c_violet, (v - 0.45) / 0.55)
                };
                fb.add_blend(x, py, col, fade * shimmer * aurora_vis * 0.24);
            }
        }
    }

    // Iconic oversized Kingdom Sun / Moon with soft concentric atmospheric halo
    let sun_vis = (w.solar.sun_altitude_deg + 8.0).clamp(0.0, 20.0) / 20.0
        * (1.0 - env.storminess * 0.72);
    if sun_vis > 0.04 {
        let sx = env.sun_x.round() as i32;
        let sy = env.sun_y.round().min((h_sky - 8) as f32) as i32;
        let core = Rgb::hex(0xfffbe0).lerp(Rgb::hex(0xffb25e), env.twilight * 0.85);
        let halo = Rgb::hex(0xffe19c).lerp(Rgb::hex(0xf27042), env.twilight * 0.9);
        draw_glow_halo(fb, sx, sy, 54, halo, sun_vis * 0.24);
        draw_glow_halo(fb, sx, sy, 26, core, sun_vis * 0.36);
        fb.disc(sx, sy, 12, core, (sun_vis * 0.96).min(1.0));
        fb.disc(sx, sy, 9, Rgb::hex(0xfffef2), (sun_vis * 0.9).min(1.0));
    }

    let moon_vis = ((1.0 - env.daylight * 1.8) * (1.0 - env.cloud_frac * 0.65)).clamp(0.0, 1.0);
    if moon_vis > 0.05 {
        let mx = env.moon_x.round() as i32;
        let my = env.moon_y.round().min((h_sky - 24) as f32) as i32;
        let moon_col = Rgb::hex(0xf4f0de).lerp(Rgb::hex(0xffc99e), env.twilight * 0.45);
        let halo_col = Rgb::hex(0x88b0e0).lerp(Rgb::hex(0xd68a78), env.twilight * 0.4);
        draw_glow_halo(fb, mx, my, 58, halo_col, moon_vis * 0.22);
        draw_glow_halo(fb, mx, my, 28, moon_col, moon_vis * 0.26);

        // Textured lunar disc with phase shadow
        let r = 13i32;
        let phase_shift = ((w.solar.moon_phase - 0.5) * 2.0) * (r as f32 * 1.45);
        for dy in -r..=r {
            for dx in -r..=r {
                if dx * dx + dy * dy <= r * r {
                    let sdx = dx as f32 - phase_shift;
                    let lit = (sdx * sdx + (dy * dy) as f32) <= (r * r) as f32
                        || (w.solar.moon_phase > 0.43 && w.solar.moon_phase < 0.57);
                    let crater = hash01(
                        ((dx + 20) as u32).wrapping_mul(31) ^ ((dy + 20) as u32).wrapping_mul(67),
                    );
                    let c = if lit {
                        moon_col.scale(0.90 + crater * 0.12)
                    } else {
                        env.sky_mid.lerp(moon_col, 0.12)
                    };
                    fb.blend(mx + dx, my + dy, c, moon_vis * 0.96);
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 2. Painterly Rim-Lit Clouds & Volumetric God-Rays
// ---------------------------------------------------------------------------

/// Flat-bottomed, softly rim-lit Kingdom-style pixel clouds drifting smoothly.
pub fn draw_kingdom_clouds(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    scroll_x: f32,
    max_y: i32,
    extra_density: f32,
) {
    let density = (0.30 + env.cloud_frac * 0.70 + extra_density).clamp(0.0, 1.0);
    let count = (5.0 + density * 9.0).round() as u32;
    let w_px = fb.w as i32;
    let wrap = w_px + 180;

    let lit = Rgb::hex(0xf4f7fc)
        .mul(env.ambient)
        .lerp(Rgb::hex(0xffb580), env.twilight * 0.72)
        .lerp(Rgb::hex(0x6c7c92), env.storminess * 0.55);
    let body = lit.lerp(env.sky_mid, 0.34).scale(0.86);
    let under = body.lerp(env.sky_top, 0.42).scale(0.80);

    for i in 0..count {
        let s = i.wrapping_mul(149).wrapping_add(17);
        let speed = 1.6 + hash01(s) * 2.8;
        let base_x = hash01(s.wrapping_add(1)) * wrap as f32;
        let cx = ((base_x - scroll_x * 0.04 + env.t * speed).rem_euclid(wrap as f32)).round() as i32
            - 90;
        let cy = 18 + (hash01(s.wrapping_add(2)) * (max_y - 68).max(20) as f32).round() as i32;
        let half_w = 24 + (hash01(s.wrapping_add(3)) * 42.0).round() as i32;
        let puffs = 3 + (hash_u32(s.wrapping_add(4)) % 3) as i32;
        let alpha = (0.28 + density * 0.48) * (0.75 + hash01(s.wrapping_add(5)) * 0.25);

        // Soft flat bottom shelf
        fb.rect_blend(cx - half_w, cy, half_w * 2, 4, under, alpha * 0.78);
        fb.rect_blend(cx - half_w + 6, cy - 3, (half_w - 6) * 2, 4, body, alpha * 0.88);

        // Rounded layered cloud domes with rim light on upper edge
        for p in 0..puffs {
            let frac = if puffs <= 1 {
                0.0
            } else {
                (p as f32 / (puffs - 1) as f32) * 2.0 - 1.0
            };
            let px = cx + (frac * (half_w as f32 * 0.58)).round() as i32;
            let pr = (10.0 + (1.0 - frac.abs() * 0.55) * 12.0 * (0.7 + hash01(s + p as u32) * 0.5))
                .round() as i32;
            let py = cy - (pr / 2) + 2;

            for dy in -pr..=2 {
                let y = py + dy;
                if y < 0 || y > cy + 2 {
                    continue;
                }
                let span = ((pr * pr - dy * dy).max(0) as f32).sqrt() as i32;
                let col = if dy < -pr + 3 {
                    lit
                } else if dy < 0 {
                    body
                } else {
                    under
                };
                for dx in -span..=span {
                    fb.blend(px + dx, y, col, alpha);
                }
            }
        }
    }
}

/// Diagonal volumetric sunbeams or moonbeams slanting gently through the atmosphere.
pub fn draw_god_rays(fb: &mut FrameBuf, env: &SceneEnv, ground_y: i32, intensity: f32) {
    let clear = (1.0 - env.storminess * 0.85) * (1.0 - env.cloud_frac * 0.45);
    let vis = clear * intensity;
    if vis <= 0.03 {
        return;
    }

    let is_day = env.daylight >= 0.28;
    let ray_col = if is_day {
        Rgb::hex(0xffe8b0).lerp(Rgb::hex(0xffa45c), env.twilight * 0.75)
    } else {
        Rgb::hex(0x88b8e8)
    };
    let strength = if is_day {
        vis * (0.09 + env.twilight * 0.06)
    } else {
        vis * 0.055
    };

    let w_px = fb.w as i32;
    let h_lim = ground_y.clamp(1, fb.h as i32);

    // 5 subtle slanted light shafts drifting very slowly
    for i in 0..5u32 {
        let base_x = 56.0 + i as f32 * 88.0 + (env.t * 0.18 + i as f32 * 1.4).sin() * 12.0;
        let half_w = 14.0 + (i % 3) as f32 * 7.0;
        let pulse = 0.65 + 0.35 * (env.t * 0.35 + i as f32 * 2.1).sin();
        for y in 0..h_lim {
            let fy = y as f32 / h_lim as f32;
            let cx = base_x + y as f32 * 0.36;
            let w_here = half_w * (0.7 + fy * 0.85);
            let x0 = (cx - w_here).max(0.0) as i32;
            let x1 = (cx + w_here).min(w_px as f32) as i32;
            let v_fade = (1.0 - fy * 0.45) * (fy * 4.0).min(1.0);
            for x in x0..x1 {
                let d = ((x as f32 - cx) / w_here).abs();
                let a = (1.0 - d * d) * v_fade * pulse * strength;
                fb.add_blend(x, y, ray_col, a);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 3. Multi-Plane Atmospheric Mountains, Signature Jagged Pines & Mist Ribbons
// ---------------------------------------------------------------------------

/// Layered distant mountain ridge heavily blended into horizon haze.
#[allow(clippy::too_many_arguments)]
pub fn draw_misty_mountains(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    scroll_x: f32,
    base_y: i32,
    amp: f32,
    seed: u32,
    base_col: Rgb,
    haze: f32,
) {
    let w_px = fb.w as i32;
    let col = atmo(base_col, env, haze);
    let ridge_hi = col.lerp(env.sky_horizon, 0.25);
    let seed_f = seed as f32 * 0.37;

    for x in 0..w_px {
        let wx = x as f32 + scroll_x;
        let h = ((wx * 0.0085 + seed_f).sin() * 0.48
            + (wx * 0.019 + seed_f * 1.9).sin() * 0.32
            + (wx * 0.043 + seed_f * 3.1).cos() * 0.14
            + (wx * 0.095 + seed_f * 5.7).sin() * 0.06)
            * 0.5
            + 0.5;
        let top_y = (base_y as f32 - h * amp).round() as i32;
        if top_y < base_y + 12 {
            fb.set(x, top_y, ridge_hi);
            for y in (top_y + 1).max(0)..(base_y + 16).min(fb.h as i32) {
                // Soft vertical mist fade near mountain base
                let base_fade = ((y - top_y) as f32 / (amp * 0.95).max(8.0)).clamp(0.0, 1.0);
                fb.set(x, y, col.lerp(env.sky_horizon, base_fade * 0.35));
            }
        }
    }
}

/// Iconic *Kingdom Two Crowns* jagged towering Nordic conifer / spruce forest silhouette!
///
/// Renders staggered pointed spires with stepped bough tiers, optional snow-dusted tips,
/// and smooth seamless parallax scrolling (`scroll_x`).
#[allow(clippy::too_many_arguments)]
pub fn draw_conifer_ridge(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    scroll_x: f32,
    base_y: i32,
    min_h: i32,
    max_h: i32,
    step: i32,
    seed: u32,
    base_col: Rgb,
    haze: f32,
    snow_cover: f32,
) {
    let w_px = fb.w as i32;
    let col = atmo(base_col, env, haze);
    let col_dark = atmo(base_col.scale(0.76), env, haze * 0.85);
    let col_lit = atmo(base_col.scale(1.18), env, haze);
    let snow_col = atmo(Rgb::hex(0xdce8f4), env, haze * 0.65);

    let scroll_i = scroll_x.round() as i32;
    let start_idx = scroll_i.div_euclid(step) - 2;
    let count = (w_px / step) + 6;

    for i in 0..count {
        let idx = start_idx + i;
        let h_seed = (idx as u32).wrapping_mul(317).wrapping_add(seed.wrapping_mul(53));
        let jitter = (hash_u32(h_seed) % (step as u32).max(1)) as i32 - step / 2;
        let tx = idx * step - scroll_i + jitter;
        if tx < -24 || tx > w_px + 24 {
            continue;
        }
        let h_span = (max_h - min_h).max(1) as f32;
        let th = min_h + (hash01(h_seed.wrapping_add(1)) * h_span).round() as i32;
        let top_y = base_y - th;

        // Tapered trunk extending down into undergrowth
        fb.rect(tx, top_y + 3, 2, th.max(1) + 4, col_dark);

        // Stepped jagged spruce bough tiers (narrow sharp spire -> wider ragged lower boughs)
        let tiers = (th / 5).clamp(4, 14);
        for tier in 0..tiers {
            let tf = tier as f32 / tiers as f32;
            let ty = top_y + 2 + (tf * (th - 6) as f32).round() as i32;
            let max_bw = (2.0 + tf * (th as f32 * 0.24)).round() as i32;
            let asym = ((hash_u32(h_seed.wrapping_add(tier as u32 * 13)) % 3) as i32) - 1;

            for dy in 0..5 {
                let y = ty + dy;
                if y >= base_y + 2 {
                    break;
                }
                let bw = ((max_bw as f32) * (dy as f32 + 1.0) / 5.0).round() as i32;
                let left = tx - bw + asym.min(0);
                let right = tx + bw + asym.max(0);
                for x in left..=right {
                    let c = if dy == 0 && snow_cover > 0.28 && (x - tx).abs() <= bw {
                        col_lit.lerp(snow_col, (snow_cover * 0.85).clamp(0.0, 0.9))
                    } else if x < tx {
                        col_dark
                    } else if x > tx + bw - 2 {
                        col_lit
                    } else {
                        col
                    };
                    fb.set(x, y, c);
                }
            }
        }
        // Sharp 1px needle tip
        fb.set(tx, top_y, col_lit);
        fb.set(tx, top_y + 1, col);
    }

    // Solid forest floor underbrush line so no gaps peek beneath trunks
    fb.rect(0, base_y - 3, w_px, 6, col_dark);
}

/// Tall foreground/midground leafy woodland trees (oak/birch/sakura/maple canopy + trunks).
#[allow(clippy::too_many_arguments)]
pub fn draw_woodland_trees(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    scroll_x: f32,
    ground_y: i32,
    step: i32,
    seed: u32,
    trunk_col: Rgb,
    leaf_a: Rgb,
    leaf_b: Rgb,
    accent: Rgb,
    haze: f32,
) {
    let w_px = fb.w as i32;
    let trunk_c = atmo(trunk_col, env, haze * 0.6);
    let trunk_hi = atmo(trunk_col.scale(1.35), env, haze * 0.6);
    let la = atmo(leaf_a, env, haze);
    let lb = atmo(leaf_b, env, haze);
    let acc = atmo(accent, env, haze * 0.7);

    let scroll_i = scroll_x.round() as i32;
    let start_idx = scroll_i.div_euclid(step) - 2;
    let count = (w_px / step) + 6;

    for i in 0..count {
        let idx = start_idx + i;
        let s = (idx as u32).wrapping_mul(419).wrapping_add(seed.wrapping_mul(71));
        if hash01(s) < 0.25 {
            continue; // natural glade openings
        }
        let jitter = (hash_u32(s.wrapping_add(1)) % (step as u32 / 2).max(1)) as i32;
        let tx = idx * step - scroll_i + jitter;
        if tx < -36 || tx > w_px + 36 {
            continue;
        }
        let th = 36 + (hash_u32(s.wrapping_add(2)) % 34) as i32;
        let tw = 3 + (hash_u32(s.wrapping_add(3)) % 3) as i32;
        let top_y = ground_y - th;

        // Slightly gnarled vertical trunk + root flare
        fb.rect(tx - tw / 2, top_y + 10, tw, th - 10, trunk_c);
        fb.rect(tx + tw / 2 - 1, top_y + 12, 1, th - 14, trunk_hi);
        fb.rect(tx - tw / 2 - 1, ground_y - 3, tw + 2, 3, trunk_c);

        // Multi-cluster painterly crown
        let clusters = 4 + (hash_u32(s.wrapping_add(4)) % 3) as i32;
        for c in 0..clusters {
            let cs = s.wrapping_add(11 + c as u32 * 23);
            let ox = ((hash01(cs) - 0.5) * 28.0).round() as i32;
            let oy = ((hash01(cs.wrapping_add(1)) - 0.5) * 16.0).round() as i32;
            let rx = 9 + (hash_u32(cs.wrapping_add(2)) % 9) as i32;
            let ry = 6 + (hash_u32(cs.wrapping_add(3)) % 6) as i32;
            let cx = tx + ox;
            let cy = top_y + 8 + oy;

            for dy in -ry..=ry {
                for dx in -rx..=rx {
                    let nx = dx as f32 / rx as f32;
                    let ny = dy as f32 / ry as f32;
                    let d2 = nx * nx + ny * ny;
                    if d2 > 1.0 {
                        continue;
                    }
                    let px = cx + dx;
                    let py = cy + dy;
                    let n = hash01(
                        (px as u32).wrapping_mul(29) ^ (py as u32).wrapping_mul(83) ^ cs,
                    );
                    if d2 > 0.72 && n < 0.42 {
                        continue; // organic dappled leaf edge
                    }
                    let col = if ny < -0.25 && n > 0.62 {
                        acc
                    } else if ny < 0.15 {
                        lb
                    } else {
                        la
                    };
                    fb.set(px, py, col);
                }
            }
        }
    }
}

/// Low-lying translucent horizontal mist ribbon drifting between forest layers or above water.
pub fn draw_mist_band(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    y_center: i32,
    half_h: i32,
    scroll_x: f32,
    alpha: f32,
    tint: Rgb,
) {
    if alpha <= 0.01 || half_h <= 0 {
        return;
    }
    let w_px = fb.w as i32;
    let col = tint.mul(env.ambient).lerp(env.sky_horizon, 0.58);
    let y0 = (y_center - half_h).max(0);
    let y1 = (y_center + half_h).min(fb.h as i32);
    let shift = scroll_x * 0.25 + env.t * 4.5;

    for y in y0..y1 {
        let v = 1.0 - ((y - y_center).abs() as f32 / half_h as f32).clamp(0.0, 1.0);
        let v_smooth = v * v;
        for x in 0..w_px {
            let fx = (x as f32 + shift) * 0.018;
            let wave = (fx.sin() * 0.55 + (fx * 2.3 - env.t * 0.25).cos() * 0.45) * 0.5 + 0.5;
            let a = v_smooth * (0.45 + wave * 0.55) * alpha;
            fb.blend(x, y, col, a);
        }
    }
}

// ---------------------------------------------------------------------------
// 4. Warm Firelight, Radial Glow Halos & Stone Shoreline Embankment
// ---------------------------------------------------------------------------

/// Smooth multi-ring radial additive glow halo for lanterns, torches, headlamps, and runes.
pub fn draw_glow_halo(fb: &mut FrameBuf, cx: i32, cy: i32, radius: i32, color: Rgb, intensity: f32) {
    if radius <= 0 || intensity <= 0.005 {
        return;
    }
    let r_f = radius as f32;
    let r2 = radius * radius;
    let y0 = (cy - radius).max(0);
    let y1 = (cy + radius).min(fb.h as i32 - 1);
    let x0 = (cx - radius).max(0);
    let x1 = (cx + radius).min(fb.w as i32 - 1);

    for y in y0..=y1 {
        let dy = y - cy;
        let dy2 = dy * dy;
        for x in x0..=x1 {
            let dx = x - cx;
            let d2 = dx * dx + dy2;
            if d2 > r2 {
                continue;
            }
            let d = (d2 as f32).sqrt() / r_f;
            let falloff = (1.0 - d) * (1.0 - d);
            fb.add_blend(x, y, color, falloff * intensity);
        }
    }
}

/// Flickering pixel fire / torch flame + rising glowing embers!
#[allow(clippy::too_many_arguments)]
pub fn draw_flicker_flame(
    fb: &mut FrameBuf,
    cx: i32,
    cy: i32,
    t: f32,
    seed: u32,
    scale: i32,
    core: Rgb,
    outer: Rgb,
    glow_boost: f32,
) {
    let phase = hash01(seed) * std::f32::consts::TAU;
    let flick = 0.85 + 0.15 * (t * 9.5 + phase).sin() + 0.08 * (t * 17.3 + phase * 1.7).cos();
    let sway = ((t * 6.0 + phase).sin() * 1.1).round() as i32;

    // Warm radial light pool
    draw_glow_halo(
        fb,
        cx,
        cy - scale,
        scale * 7 + 8,
        outer,
        0.26 * flick * glow_boost,
    );
    draw_glow_halo(
        fb,
        cx,
        cy - scale,
        scale * 3 + 4,
        core,
        0.34 * flick * glow_boost,
    );

    // Tapered teardrop flame tongues
    let h = (scale * 3 + 3).max(4);
    for dy in 0..h {
        let fy = dy as f32 / h as f32;
        let half_w = ((1.0 - fy).powf(0.8) * (scale as f32 + 1.5)).round() as i32;
        let ox = ((fy * fy) * sway as f32).round() as i32;
        for dx in -half_w..=half_w {
            let c = if fy < 0.45 && dx.abs() <= (half_w / 2).max(0) {
                core
            } else {
                outer.lerp(core, (1.0 - fy) * 0.45)
            };
            fb.set(cx + dx + ox, cy - dy, c);
        }
    }

    // 4 rising embers drifting gently upward
    for i in 0..4u32 {
        let es = seed.wrapping_mul(41).wrapping_add(i.wrapping_mul(19));
        let life = (t * (0.65 + hash01(es) * 0.45) + hash01(es.wrapping_add(1))).fract();
        let ex = cx
            + ((life * 5.0 + hash01(es.wrapping_add(2)) * std::f32::consts::TAU).sin()
                * (2.0 + life * 5.0))
                .round() as i32;
        let ey = cy - h - (life * (18.0 + scale as f32 * 5.0)).round() as i32;
        let a = (1.0 - life).powf(1.2) * 0.9;
        fb.add_blend(ex, ey, core.lerp(outer, life), a);
    }
}

/// Textured Kingdom Two Crowns grassy & mossy stone embankment right above `water_y`.
#[allow(clippy::too_many_arguments)]
pub fn draw_stone_embankment(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    scroll_x: f32,
    top_y: i32,
    water_y: i32,
    pal: &KingdomPalette,
) {
    let w_px = fb.w as i32;
    let scroll_i = scroll_x.round() as i32;
    let g_lit = pal.grass_lit.mul(env.ambient);
    let g_shd = pal.grass_shd.mul(env.ambient);
    let s_lit = pal.stone_lit.mul(env.ambient);
    let s_shd = pal.stone_shd.mul(env.ambient);
    let moss = pal.moss.mul(env.ambient);

    // Top turf & swaying grass tufts
    fb.rect(0, top_y, w_px, 3, g_lit);
    fb.rect(0, top_y + 3, w_px, 2, g_shd);
    for x in 0..w_px {
        let wx = x + scroll_i;
        let h = (hash_u32((wx as u32).wrapping_mul(67).wrapping_add(5)) % 4) as i32;
        if h > 0 {
            let sway = if h >= 3 {
                ((env.t * 2.2 + wx as f32 * 0.14).sin() * 0.8).round() as i32
            } else {
                0
            };
            fb.set(x + sway, top_y - h, g_lit);
            if h >= 2 {
                fb.set(x, top_y - 1, g_shd);
            }
        }
    }

    // Dressed stone masonry retaining wall down to water_y
    let wall_top = top_y + 5;
    if water_y > wall_top {
        for y in wall_top..water_y {
            let row = (y - wall_top) / 4;
            let in_row = (y - wall_top) % 4;
            let row_off = if row % 2 == 0 { 0 } else { 6 };
            for x in 0..w_px {
                let wx = x + scroll_i + row_off;
                let block_x = wx.rem_euclid(12);
                let block_id = wx.div_euclid(12);
                let n = hash01(
                    (block_id as u32).wrapping_mul(97) ^ (row as u32).wrapping_mul(43),
                );
                let is_mortar = in_row == 0 || block_x == 0;
                let col = if is_mortar {
                    s_shd.scale(0.68)
                } else if y <= wall_top + 2 && n > 0.55 {
                    moss
                } else if in_row == 1 {
                    s_lit.scale(0.92 + n * 0.16)
                } else {
                    s_shd.lerp(s_lit, 0.25 + n * 0.35)
                };
                fb.set(x, y, col);
            }
        }
    }

    // Soft ambient occlusion overhang shadow right at the water edge
    fb.rect_blend(0, water_y - 1, w_px, 1, Rgb::hex(0x060a10), 0.45);
}

/// Delicate shoreline cattails & reeds swaying gently along the water's edge.
pub fn draw_shoreline_reeds(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    scroll_x: f32,
    water_y: i32,
    seed: u32,
    col: Rgb,
) {
    let w_px = fb.w as i32;
    let c_dark = col.mul(env.ambient).scale(0.75);
    let c_lit = col.mul(env.ambient).scale(1.08);
    let head = Rgb::hex(0x4a3428).mul(env.ambient);

    let scroll_i = scroll_x.round() as i32;
    let step = 28i32;
    let start = scroll_i.div_euclid(step) - 1;
    let count = (w_px / step) + 4;

    for i in 0..count {
        let idx = start + i;
        let s = (idx as u32).wrapping_mul(211).wrapping_add(seed.wrapping_mul(37));
        if hash01(s) < 0.42 {
            continue;
        }
        let base_x = idx * step - scroll_i + (hash_u32(s.wrapping_add(1)) % 18) as i32;
        let blades = 3 + (hash_u32(s.wrapping_add(2)) % 4) as i32;
        for b in 0..blades {
            let bs = s.wrapping_add(11 + b as u32 * 17);
            let bx = base_x + b * 2 - blades;
            if bx < -4 || bx >= w_px + 4 {
                continue;
            }
            let h = 6 + (hash_u32(bs) % 9) as i32;
            let sway = ((env.t * 1.9 + bx as f32 * 0.09 + b as f32).sin() * 1.3).round() as i32;
            fb.line(bx, water_y, bx + sway, water_y - h, if b % 2 == 0 { c_lit } else { c_dark }, 0.92);
            if b == 1 && h >= 10 {
                fb.rect(bx + sway, water_y - h + 1, 2, 3, head);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 5. THE Signature Kingdom Two Crowns Mirror-Water Reflection!
// ---------------------------------------------------------------------------

/// Reflects the rendered scene directly above `water_y` into `water_y..fb.h` with
/// Kingdom Two Crowns's iconic glassy mirror surface, gentle sinusoidal ripples,
/// shimmering golden vertical light streaks, and winter ice glaze when frozen.
pub fn draw_kingdom_water(
    fb: &mut FrameBuf,
    w: &EffectiveWeather,
    env: &SceneEnv,
    pal: &KingdomPalette,
    water_y: i32,
    scroll_x: f32,
) {
    let w_px = fb.w;
    let h_px = fb.h as i32;
    let wy = water_y.clamp(1, h_px - 1);
    let reflect_h = (h_px - wy) as usize;
    if reflect_h == 0 {
        return;
    }

    // Snapshot the strip immediately above `water_y` so reflection sampling is read-only & fast
    let mut above = vec![Rgb(0.0, 0.0, 0.0); w_px * reflect_h];
    for dy in 0..reflect_h {
        // Compress slightly vertically (1.12x) so tall forest spires & moon appear in the lake!
        let src_y = (wy - 1 - ((dy as f32 * 1.12).round() as i32)).clamp(0, wy - 1);
        for x in 0..w_px {
            above[dy * w_px + x] = fb.get(x as i32, src_y);
        }
    }

    let water_tint = pal.water_tint.mul(env.ambient).lerp(env.sky_horizon, 0.22);
    let water_deep = pal.water_deep.mul(env.ambient);
    let shore_hi = env.sky_horizon.lerp(Rgb::hex(0xdceeff), 0.35);
    let wind_amp = 0.65 + (w.wind_kmh / 28.0).clamp(0.0, 1.4);

    for dy in 0..reflect_h {
        let y = wy + dy as i32;
        let depth = dy as f32 / reflect_h as f32;

        // Smooth horizontal water ripple wave (tight near shore, gentler swell deeper down)
        let wave_phase = dy as f32 * 0.44 + env.t * 2.15;
        let row_amp = (0.65 + depth * 2.1) * wind_amp;
        let base_ripple = (wave_phase.sin() * row_amp
            + (dy as f32 * 0.85 - env.t * 1.4).cos() * row_amp * 0.45)
            .round() as i32;

        // Occasional thin horizontal glint shimmer lines across calm water
        let glint_band = ((dy as f32 * 0.72 - env.t * 1.7).sin() * 0.5 + 0.5).powi(6);

        let depth_tint = water_tint.lerp(water_deep, depth.powf(0.85));
        let reflect_mix = if env.frozen {
            0.34 - depth * 0.14
        } else {
            0.78 - depth * 0.36
        };

        for x in 0..w_px {
            // Subtle per-column local ripple variation so reflections feel alive
            let local_wave = ((x as f32 * 0.045 + scroll_x * 0.03 + dy as f32 * 0.25 + env.t * 1.6)
                .sin()
                * (0.4 + depth * 0.8))
                .round() as i32;
            let rx = (x as i32 + base_ripple + local_wave).clamp(0, w_px as i32 - 1) as usize;
            let refl = above[dy * w_px + rx];

            // Bright lights (fire, lanterns, glowing windows, moon) keep higher reflectivity!
            let luma = refl.0 * 0.30 + refl.1 * 0.58 + refl.2 * 0.12;
            let glow_keep = ((luma - 0.52) * 1.9).clamp(0.0, 0.45);

            let mut col = depth_tint.lerp(refl, (reflect_mix + glow_keep).clamp(0.0, 0.94));

            // Horizontal water shimmer highlights (stronger under bright moon/fire reflections)
            if !env.frozen && glint_band > 0.25 {
                let x_mod = ((x as f32 * 0.09 + scroll_x * 0.08 + dy as f32 * 1.3).sin() * 0.5
                    + 0.5)
                    .powi(3);
                let shimmer = glint_band * x_mod * (0.06 + luma * 0.18);
                col = col.lerp(shore_hi.lerp(refl, 0.65), shimmer.clamp(0.0, 0.42));
            }

            // Frozen lake ice sheen & faint crack veins
            if env.frozen {
                let ice_col = Rgb::hex(0xa8c2dc).mul(env.ambient);
                col = col.lerp(ice_col, 0.28 + depth * 0.14);
                if (x as i32 + dy as i32 * 3 + scroll_x.round() as i32).rem_euclid(59) == 0 {
                    col = col.lerp(Rgb::hex(0xe8f4ff), 0.28);
                }
            }

            // Crisp bright 1px shoreline meniscus right at y == water_y
            if dy == 0 {
                col = col.lerp(shore_hi, 0.42);
            } else if dy == 1 {
                col = col.scale(0.84);
            }

            fb.set(x as i32, y, col);
        }
    }
}

// ---------------------------------------------------------------------------
// 6. Crisp 480×270 Weather FX (Fog, Lightning, Rain + Lake Ripples, Snow, Motes)
// ---------------------------------------------------------------------------

/// Full-resolution `480 × 270` weather & atmospheric particle overlay.
pub fn draw_kingdom_weather_fx(
    fb: &mut FrameBuf,
    w: &EffectiveWeather,
    env: &SceneEnv,
    water_y: i32,
    scroll_x: f32,
) {
    let w_px = fb.w as i32;
    let h_px = fb.h as i32;

    // 1. Extra fog ribbons when foggy
    let fog = w.condition.fog_density();
    if fog > 0.05 {
        draw_mist_band(fb, env, water_y - 36, 26, scroll_x * 0.3, fog * 0.36, Rgb::hex(0xd2dde8));
        draw_mist_band(fb, env, water_y - 8, 22, scroll_x * 0.55, fog * 0.42, Rgb::hex(0xdce6f0));
    }

    // 2. Forked lightning bolt during thunderstorm flashes
    if env.flash > 0.35 {
        let bolt_seed = (env.t / 7.5).floor() as u32;
        let mut bx = 80 + (hash_u32(bolt_seed.wrapping_mul(83).wrapping_add(5)) % 320) as i32;
        let mut by = 6;
        let bolt_col = Rgb::hex(0xf6faff);
        let glow_col = Rgb::hex(0xa8ccff);
        for seg in 0..9u32 {
            let nx = bx
                + ((hash_u32(bolt_seed.wrapping_mul(31).wrapping_add(seg.wrapping_mul(17))) % 21)
                    as i32
                    - 10);
            let ny = by + 18;
            fb.line(bx - 1, by, nx - 1, ny, glow_col, 0.42);
            fb.line(bx + 1, by, nx + 1, ny, glow_col, 0.42);
            fb.line(bx, by, nx, ny, bolt_col, 0.98);
            if seg == 3 {
                fb.line(nx, ny, nx + 20, ny + 26, glow_col, 0.72);
            }
            bx = nx;
            by = ny;
        }
    }

    // 3. Crisp slanted rain streaks + oval splash ripples on the mirror lake!
    let rain = w.condition.rain_intensity();
    if rain > 0.05 {
        let drops = (65.0 + rain * 210.0) as u32;
        let slant = (1.0 + (w.wind_kmh / 16.0).clamp(0.0, 3.5)).round() as i32;
        let speed = 195.0 + rain * 110.0;
        let col = Rgb::hex(0xa6c8e4).mul(env.ambient).lerp(Rgb::hex(0xdceeff), 0.35);
        for i in 0..drops {
            let seed = i.wrapping_mul(97).wrapping_add(13);
            let len = if i % 3 == 0 { 8 } else { 5 };
            let y = ((hash01(seed.wrapping_add(1)) * h_px as f32
                + env.t * speed * (0.82 + hash01(seed.wrapping_add(2)) * 0.36))
                .rem_euclid(h_px as f32 + 16.0))
            .round() as i32
                - 8;
            let x = ((hash01(seed) * w_px as f32
                + env.t * (slant as f32 * 28.0)
                - scroll_x * 0.45)
                .rem_euclid(w_px as f32))
            .round() as i32;
            let alpha = if i % 3 == 0 { 0.52 } else { 0.28 };
            fb.line(x, y, x + slant, y + len, col, alpha);
        }

        // Expanding flat oval ripples on the mirror lake surface
        let splashes = (16.0 + rain * 30.0) as u32;
        let lake_span = (h_px - water_y - 4).max(8) as u32;
        for i in 0..splashes {
            let rate = env.t * 2.4 + hash01(i.wrapping_mul(43).wrapping_add(7)) * 5.0;
            let cycle = rate.fract();
            let slot = rate.floor() as u32;
            let sx = (hash_u32(slot.wrapping_mul(59).wrapping_add(i.wrapping_mul(23)))
                % w_px as u32) as i32;
            let sy = water_y
                + 2
                + (hash_u32(slot.wrapping_mul(37).wrapping_add(i.wrapping_mul(19))) % lake_span)
                    as i32;
            let rx = (1.0 + cycle * 4.5).round() as i32;
            let a = (1.0 - cycle) * 0.46;
            fb.blend(sx - rx, sy, col, a);
            fb.blend(sx + rx, sy, col, a);
            if rx >= 2 {
                fb.blend(sx - rx / 2, sy - 1, col, a * 0.55);
                fb.blend(sx + rx / 2, sy - 1, col, a * 0.55);
            }
        }
    }

    // 4. Two-layer drifting snowfall
    let snow = w.condition.snow_intensity();
    if snow > 0.05 {
        let flakes = (85.0 + snow * 160.0) as u32;
        let wind_x = 10.0 + w.wind_kmh * 0.55;
        let flake_col = Rgb::hex(0xf2f7ff).lerp(env.ambient, 0.22);
        for i in 0..flakes {
            let seed = i.wrapping_mul(73).wrapping_add(29);
            let fg = i % 4 == 0;
            let fall = if fg { 36.0 } else { 20.0 } * (0.75 + hash01(seed.wrapping_add(1)) * 0.5);
            let y = ((hash01(seed.wrapping_add(2)) * h_px as f32 + env.t * fall)
                .rem_euclid(h_px as f32))
            .round() as i32;
            let sway = (env.t * 1.6 + hash01(seed.wrapping_add(3)) * std::f32::consts::TAU).sin()
                * if fg { 6.0 } else { 3.0 };
            let x = ((hash01(seed) * w_px as f32
                + env.t * wind_x * if fg { 1.0 } else { 0.55 }
                - scroll_x * if fg { 0.35 } else { 0.15 }
                + sway)
                .rem_euclid(w_px as f32))
            .round() as i32;
            if fg {
                fb.rect_blend(x, y, 2, 2, flake_col, 0.85);
            } else {
                fb.blend(x, y, flake_col, 0.56);
            }
        }
    }

    // 5. Calm clear-night fireflies / sunlit golden pollen motes drifting above shoreline
    if rain < 0.15 && snow < 0.15 {
        let is_night = env.daylight < 0.42;
        let count = if is_night { 18u32 } else { 14u32 };
        let mote_col = if is_night {
            Rgb::hex(0xf6ff9e)
        } else {
            Rgb::hex(0xffe6a8)
        };
        for i in 0..count {
            let s = i.wrapping_mul(67).wrapping_add(11);
            let phase = hash01(s) * std::f32::consts::TAU;
            let pulse = ((env.t * (1.2 + hash01(s.wrapping_add(1)) * 1.1) + phase).sin() * 0.5
                + 0.5)
                .powi(2);
            let mx = ((hash01(s.wrapping_add(2)) * w_px as f32
                - scroll_x * 0.22
                + (env.t * 0.45 + phase).cos() * 14.0)
                .rem_euclid(w_px as f32))
            .round() as i32;
            let my = ((water_y as f32 - 12.0 - hash01(s.wrapping_add(3)) * 74.0)
                + (env.t * 0.75 + phase).sin() * 7.0)
                .round() as i32;
            let a = pulse * if is_night { 0.85 } else { 0.32 };
            if is_night {
                draw_glow_halo(fb, mx, my, 4, Rgb::hex(0xd8f066), a * 0.32);
            }
            fb.add_blend(mx, my, mote_col, a);
        }
    }

    // Subtle thunderstorm sky flash wash
    if env.flash > 0.05 && matches!(w.condition, WeatherCondition::Thunderstorm) {
        fb.rect_blend(0, 0, w_px, h_px, Rgb::hex(0xe8f2ff), env.flash * 0.14);
    }
}

/// Draws a graceful V-silhouette flock of distant birds gliding smoothly across the sky.
pub fn draw_distant_birds(fb: &mut FrameBuf, env: &SceneEnv, base_y: i32, count: u32, speed: f32) {
    if env.daylight < 0.15 || env.storminess > 0.75 {
        return;
    }
    let w_px = fb.w as i32;
    let wrap = w_px + 120;
    let col = atmo(Rgb::hex(0x1c2430), env, 0.38);
    let flock_x = ((env.t * speed).rem_euclid(wrap as f32)).round() as i32 - 60;

    for i in 0..count {
        let s = i.wrapping_mul(37).wrapping_add(13);
        let bx = flock_x + (i as i32) * 9 + ((hash_u32(s) % 5) as i32 - 2);
        let by = base_y + ((i as i32 % 3) - 1) * 4 + ((env.t * 1.4 + i as f32).sin() * 1.5).round() as i32;
        let flap = ((env.t * 5.5 + i as f32 * 1.3).sin() > 0.0) as i32;
        fb.set(bx, by, col);
        fb.set(bx - 1, by - flap, col);
        fb.set(bx - 2, by - flap * 2 + 1, col);
        fb.set(bx + 1, by - flap, col);
        fb.set(bx + 2, by - flap * 2 + 1, col);
    }
}

/// Draws a classic medieval stone/iron hanging lantern post with warm flickering glow.
pub fn draw_lantern_post(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    x: i32,
    ground_y: i32,
    height: i32,
    lit: bool,
    pal: &KingdomPalette,
) {
    let post = Rgb::hex(0x28252b).mul(env.ambient);
    let hi = Rgb::hex(0x4a4752).mul(env.ambient);
    let top_y = ground_y - height;
    fb.rect(x, top_y, 2, height, post);
    fb.rect(x + 1, top_y + 1, 1, height - 2, hi);
    // Curved iron bracket arm
    fb.rect(x + 2, top_y + 1, 5, 1, post);
    fb.set(x + 6, top_y + 2, post);
    // Lantern housing
    let lx = x + 6;
    let ly = top_y + 4;
    fb.rect(lx - 1, ly - 1, 3, 1, post);
    fb.rect(lx - 1, ly + 3, 3, 1, post);
    if lit {
        let flick = 0.88 + 0.12 * (env.t * 7.2 + x as f32 * 0.3).sin();
        draw_glow_halo(fb, lx, ly + 1, 22, pal.flame_outer, 0.24 * flick);
        draw_glow_halo(fb, lx, ly + 1, 9, pal.flame_core, 0.42 * flick);
        fb.rect(lx - 1, ly, 3, 3, pal.flame_outer);
        fb.set(lx, ly + 1, pal.flame_core);
    } else {
        fb.rect(lx - 1, ly, 3, 3, Rgb::hex(0x526270).mul(env.ambient));
    }
}
