//! `weather:portal` — Kingdom · Ruined Portal (*Kingdom Two Crowns* style, `480 × 270`).
//!
//! Renders the iconic overgrown Ancient Greed / Arcane Ruined Portal nestled in a misty
//! twilight woodland glade overlooking a glassy mirror swamp/lake:
//! - Atmospheric *Kingdom* sky with subtle night aurora (`aurora_boost = 0.25`), rim-lit
//!   drifting clouds, eerie diagonal god-rays, hazy mountain ridges, towering jagged pines,
//!   silver birch glade silhouettes, and layered swamp mist ribbons
//! - Massive weathered circular/arched crumbling stone Monolith Portal with stepped altar
//!   plinth, horned cleft keystone, hanging moss, creeping ivy, and fractured flanking rune pillars
//! - Mesmerizing pulsing violet, magenta, and crimson-amber swirling arcane vortex veil with
//!   carved glowing arch runes, slowly hovering fractured stone shards, and rising arcane motes
//! - Weathered warm amber lantern post at the clearing edge for warm-vs-arcane color contrast
//! - Mossy ancient stone embankment, dark shoreline reeds, full-width mirror-lake reflection,
//!   and live weather / snow / freeze reactivity.

use crate::system::kingdom_art::{
    atmo, draw_conifer_ridge, draw_distant_birds, draw_glow_halo, draw_god_rays,
    draw_kingdom_clouds, draw_kingdom_sky, draw_kingdom_water, draw_kingdom_weather_fx,
    draw_lantern_post, draw_mist_band, draw_misty_mountains, draw_shoreline_reeds,
    draw_stone_embankment, draw_woodland_trees, KingdomPalette, DEFAULT_WATER_Y,
};
use crate::system::weather::EffectiveWeather;
use crate::system::weather_scene::{hash01, hash_u32, FrameBuf, Rgb, SceneEnv, BAYER4};
use std::f32::consts::{PI, TAU};

const PORTAL_CX: i32 = 240;
const PORTAL_CY: i32 = 130;
const GROUND_Y: i32 = 184;

pub(crate) fn render(fb: &mut FrameBuf, w: &EffectiveWeather, env: &SceneEnv) {
    let pal = portal_palette(env);
    let water_y = DEFAULT_WATER_Y;

    // Slow rhythmic arcane breathing shared across vortex, runes, shards, and light bounce
    let pulse = 0.5 + 0.5 * (env.t * 1.35).sin();
    let lantern_lit = env.lights_on || env.twilight > 0.20;

    // 1. Sky, subtle aurora, drifting clouds, eerie god-rays & distant wildlife
    draw_kingdom_sky(fb, w, env, &pal, water_y, 0.25);
    draw_kingdom_clouds(fb, env, 0.0, water_y - 26, 0.14);
    draw_god_rays(fb, env, water_y, 0.68);
    draw_distant_birds(fb, env, 52, 5, 10.5);
    draw_circling_bats(fb, env, PORTAL_CX, 80);

    // 2. Distant hazy mountain peaks & layered valley mist
    draw_misty_mountains(fb, env, 0.0, 150, 38.0, 91, pal.far_mtn, 0.56);
    draw_misty_mountains(fb, env, 36.0, 160, 24.0, 149, pal.far_mtn.scale(0.86), 0.44);
    draw_mist_band(fb, env, 158, 12, 0.0, 0.24, pal.haze_tint);

    // 3. Dense multi-plane towering pines, mossy woodland canopy & silver birch glade flanks
    draw_conifer_ridge(
        fb,
        env,
        0.0,
        174,
        24,
        52,
        10,
        103,
        pal.far_forest,
        0.34,
        env.snow_cover,
    );
    draw_mist_band(
        fb,
        env,
        171,
        14,
        16.0,
        0.28,
        pal.haze_tint.lerp(Rgb::hex(0x886ea8), 0.18),
    );
    draw_conifer_ridge(
        fb,
        env,
        14.0,
        181,
        18,
        40,
        13,
        211,
        pal.mid_forest,
        0.20,
        env.snow_cover,
    );
    draw_woodland_trees(
        fb,
        env,
        0.0,
        GROUND_Y,
        34,
        67,
        pal.trunk,
        pal.near_foliage,
        pal.near_accent,
        pal.moss,
        0.14,
    );
    draw_birch_flanks(fb, env, &pal, GROUND_Y);

    // Thick low-lying swamp/glade mist blanket right behind the monolith
    draw_mist_band(
        fb,
        env,
        180,
        11,
        30.0,
        0.30,
        pal.haze_tint.lerp(Rgb::hex(0x9a88ba), 0.14),
    );

    // 4. Hero landmark: Ancient Greed / Arcane Ruined Monolith Portal
    draw_arcane_aura_back(fb, env, PORTAL_CX, PORTAL_CY, pulse);
    draw_flanking_rune_pillars(fb, env, &pal, GROUND_Y, pulse);
    draw_portal_vortex(fb, env, PORTAL_CX, PORTAL_CY, pulse);
    draw_monolith_portal_arch(fb, env, &pal, PORTAL_CX, PORTAL_CY, GROUND_Y, pulse);
    draw_floating_shards(fb, env, &pal, PORTAL_CX, PORTAL_CY, pulse);
    draw_portal_foreground_glow(fb, env, PORTAL_CX, PORTAL_CY, pulse);
    draw_arcane_motes(fb, env, PORTAL_CX, PORTAL_CY);

    // 5. Clearing-edge storytelling props: warm amber lantern post & ruined stones
    draw_clearing_props(fb, env, &pal, GROUND_Y, lantern_lit);

    // 6. Mossy ancient stone embankment, subtle colored light bounce & dark shoreline reeds
    draw_stone_embankment(fb, env, 0.0, GROUND_Y, water_y, &pal);
    draw_embankment_light_bounce(fb, env, GROUND_Y, water_y, pulse, lantern_lit);
    draw_mist_band(fb, env, water_y - 5, 7, 46.0, 0.16, pal.haze_tint);
    draw_shoreline_reeds(fb, env, 0.0, water_y, 77, pal.near_foliage.scale(0.80));
    draw_edge_swamp_rushes(fb, env, water_y, pal.near_foliage.scale(0.68));

    // 7. Full-width glassy mirror swamp/lake reflecting the portal & warm lantern + weather FX
    draw_kingdom_water(fb, w, env, &pal, water_y, 0.0);
    draw_kingdom_weather_fx(fb, w, env, water_y, 0.0);
}

/// Blends Dead Lands gothic slate with lush mossy forest greens and warm lantern flame tones,
/// preserving strong day-vs-night luminance contrast and full snow reactivity.
fn portal_palette(env: &SceneEnv) -> KingdomPalette {
    let mut pal = KingdomPalette::deadlands();
    pal.sky_tint = pal.sky_tint.lerp(Rgb::hex(0xc8d6e4), 0.42);
    pal.haze_tint = pal.haze_tint.lerp(Rgb::hex(0x8296a8), 0.36);
    pal.far_mtn = pal.far_mtn.lerp(Rgb::hex(0x3e4c61), 0.35);
    pal.far_forest = pal.far_forest.lerp(Rgb::hex(0x273f43), 0.48);
    pal.mid_forest = pal.mid_forest.lerp(Rgb::hex(0x1d3434), 0.52);
    pal.near_foliage = pal.near_foliage.lerp(Rgb::hex(0x274736), 0.58);
    pal.near_accent = pal.near_accent.lerp(Rgb::hex(0x4c754d), 0.52);
    pal.moss = pal.moss.lerp(Rgb::hex(0x4a7546), 0.64);
    pal.grass_lit = pal.grass_lit.lerp(Rgb::hex(0x4e7846), 0.58);
    pal.grass_shd = pal.grass_shd.lerp(Rgb::hex(0x26402b), 0.55);
    // Warm amber firelight for `draw_lantern_post` contrasting against the violet-crimson portal
    pal.flame_core = Rgb::hex(0xfff1b8);
    pal.flame_outer = Rgb::hex(0xf2842e);
    pal.with_snow(env.snow_cover)
}

/// Subtle twilight/night bats slowly circling high above the ruined monolith silhouette.
fn draw_circling_bats(fb: &mut FrameBuf, env: &SceneEnv, cx: i32, cy: i32) {
    if env.daylight > 0.36 || env.storminess > 0.72 {
        return;
    }
    let vis = ((0.36 - env.daylight) / 0.36).clamp(0.0, 1.0);
    let col = atmo(Rgb::hex(0x141220), env, 0.25);

    for i in 0..4u32 {
        let s = i.wrapping_mul(53).wrapping_add(19);
        let speed = 0.38 + hash01(s) * 0.26;
        let phase = hash01(s.wrapping_add(1)) * TAU;
        let angle = env.t * speed + phase;
        let rx = 44.0 + hash01(s.wrapping_add(2)) * 34.0;
        let ry = 10.0 + hash01(s.wrapping_add(3)) * 8.0;
        let bx = cx + (angle.cos() * rx).round() as i32;
        let by = cy + (angle.sin() * ry).round() as i32;
        let wing = if (env.t * 8.5 + phase).sin() > 0.0 {
            -1
        } else {
            1
        };
        fb.blend(bx, by, col, vis * 0.85);
        fb.blend(bx - 1, by + wing, col, vis * 0.82);
        fb.blend(bx - 2, by + wing, col, vis * 0.65);
        fb.blend(bx + 1, by + wing, col, vis * 0.82);
        fb.blend(bx + 2, by + wing, col, vis * 0.65);
    }
}

/// Slender pale-barked silver birch & gnarled pine silhouettes framing the misty glade edges.
fn draw_birch_flanks(fb: &mut FrameBuf, env: &SceneEnv, pal: &KingdomPalette, ground_y: i32) {
    let bark = atmo(Rgb::hex(0x9ca4a8), env, 0.10);
    let bark_shd = atmo(Rgb::hex(0x5d676e), env, 0.10);
    let notch = atmo(Rgb::hex(0x23252d), env, 0.08);
    let leaf_dark = atmo(pal.near_foliage.scale(0.86), env, 0.08);
    let leaf_mid = atmo(pal.near_foliage.scale(1.06), env, 0.08);
    let leaf_hi = atmo(pal.near_accent, env, 0.06);
    let snow_col = atmo(Rgb::hex(0xdce8f4), env, 0.08);

    // Hand-placed flanking trunks so the central portal clearing (`x = 124..356`) stays framed
    let birches: &[(i32, i32, i32, u32)] = &[
        (22, 68, 3, 11),
        (46, 56, 2, 23),
        (78, 62, 3, 37),
        (98, 48, 2, 51),
        (382, 50, 2, 67),
        (404, 64, 3, 83),
        (434, 58, 2, 97),
        (458, 70, 3, 113),
    ];

    for &(tx, th, tw, seed) in birches {
        let top_y = ground_y - th;
        let lean_dir = if tx < PORTAL_CX { 1 } else { -1 };

        // Tapered birch trunk with slight organic bend & dark lenticel bark marks
        for dy in 0..th {
            let y = top_y + dy;
            let frac = 1.0 - (dy as f32 / th.max(1) as f32);
            let bend = ((frac * frac * 2.5) * lean_dir as f32).round() as i32;
            let x = tx + bend;
            let cur_w = if dy < th / 4 { (tw - 1).max(1) } else { tw };
            for dx in 0..cur_w {
                let c = if dx == 0 { bark } else { bark_shd };
                fb.set(x + dx, y, c);
            }
            if (dy as u32).wrapping_add(seed).is_multiple_of(5) {
                fb.set(x, y, notch);
                if cur_w >= 3 {
                    fb.set(x + 1, y, notch);
                }
            }
        }

        // Exposed mossy root flare
        fb.rect(tx - 1, ground_y - 2, tw + 2, 2, bark_shd);

        // Airy dappled birch foliage clusters near the crown
        for c_idx in 0..3u32 {
            let cs = seed.wrapping_mul(31).wrapping_add(c_idx.wrapping_mul(17));
            let ox = ((hash01(cs) - 0.5) * 18.0).round() as i32;
            let oy = ((hash01(cs.wrapping_add(1)) - 0.35) * 16.0).round() as i32;
            let rx = 9 + (hash_u32(cs.wrapping_add(2)) % 6) as i32;
            let ry = 6 + (hash_u32(cs.wrapping_add(3)) % 4) as i32;
            let cx = tx + lean_dir * 2 + ox;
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
                        (px as u32).wrapping_mul(41) ^ (py as u32).wrapping_mul(73) ^ cs,
                    );
                    if d2 > 0.68 && n < 0.45 {
                        continue;
                    }
                    let col = if env.snow_cover > 0.30 && ny < -0.35 && n > 0.45 {
                        leaf_hi.lerp(snow_col, (env.snow_cover * 0.8).clamp(0.0, 0.85))
                    } else if ny < -0.20 && n > 0.52 {
                        leaf_hi
                    } else if ny < 0.25 {
                        leaf_mid
                    } else {
                        leaf_dark
                    };
                    fb.set(px, py, col);
                }
            }
        }
    }
}

/// Soft atmospheric violet-magenta backlight halo behind the crumbling monolith arch.
fn draw_arcane_aura_back(fb: &mut FrameBuf, env: &SceneEnv, cx: i32, cy: i32, pulse: f32) {
    let night_boost = 0.52 + (1.0 - env.daylight) * 0.48;
    let breath = 0.84 + 0.16 * pulse;
    draw_glow_halo(
        fb,
        cx,
        cy + 2,
        62,
        Rgb::hex(0x6e28b5),
        0.22 * night_boost * breath,
    );
    draw_glow_halo(
        fb,
        cx,
        cy + 4,
        38,
        Rgb::hex(0xc42e7c),
        0.24 * night_boost * breath,
    );
}

/// Four weathered, fractured rune pillars flanking the central portal glade.
fn draw_flanking_rune_pillars(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    ground_y: i32,
    pulse: f32,
) {
    let s_lit = pal.stone_lit.mul(env.ambient);
    let s_mid = pal.stone_shd.lerp(pal.stone_lit, 0.45).mul(env.ambient);
    let s_shd = pal.stone_shd.mul(env.ambient);
    let s_dark = pal.stone_shd.scale(0.62).mul(env.ambient);
    let moss = pal.moss.mul(env.ambient);
    let snow = Rgb::hex(0xdce8f4).mul(env.ambient);

    let night_boost = 0.58 + (1.0 - env.daylight) * 0.42;
    let rune_violet = Rgb::hex(0xc05cff);
    let rune_magenta = Rgb::hex(0xff529c);
    let rune_amber = Rgb::hex(0xff9e54);

    // (x_left, width, height, fracture_y_offset, seed)
    let pillars: &[(i32, i32, i32, i32, u32)] = &[
        (136, 10, 28, -1, 17), // outer left mossy broken stub
        (162, 13, 56, 18, 31), // inner left tall cracked obelisk
        (305, 13, 52, 22, 47), // inner right fractured rune pillar
        (334, 11, 34, -1, 61), // outer right mossy obelisk
    ];

    for (p_idx, &(px, pw, ph, crack_dy, seed)) in pillars.iter().enumerate() {
        let top_y = ground_y - ph;
        let toward_portal = px < PORTAL_CX;

        // Grounded wider base plinth
        fb.rect(px - 2, ground_y - 4, pw + 4, 4, s_shd);
        fb.rect(px - 2, ground_y - 4, pw + 4, 1, s_lit);
        fb.rect(px - 1, ground_y - 1, pw + 2, 1, s_dark);

        for dy in 0..(ph - 4) {
            let y = top_y + dy;
            // Jagged fractured crown contour on upper 8px
            let chip_l = if dy < 7 {
                ((hash_u32(seed.wrapping_add((dy as u32).wrapping_mul(7))) % 3) as i32)
                    .min((7 - dy) / 2)
            } else {
                0
            };
            let chip_r = if dy < 9 {
                ((hash_u32(
                    seed.wrapping_add((dy as u32).wrapping_mul(11))
                        .wrapping_add(3),
                ) % 4) as i32)
                    .min((9 - dy) / 2)
            } else {
                0
            };

            let x0 = px + chip_l;
            let x1 = px + pw - 1 - chip_r;
            if x1 <= x0 {
                continue;
            }

            // Diagonal fracture gap glowing with arcane rift light
            let is_crack_band = crack_dy > 0 && (dy - crack_dy).abs() <= 1;

            for x in x0..=x1 {
                let n = hash01(
                    (x as u32).wrapping_mul(37) ^ (y as u32).wrapping_mul(89) ^ seed,
                );
                if is_crack_band {
                    let diag = (x - px) / 4;
                    if (dy - crack_dy) == (diag - 1).clamp(-1, 1) {
                        let glow_c = rune_violet.lerp(rune_magenta, pulse);
                        fb.set(x, y, glow_c.scale(0.65 + 0.35 * night_boost));
                        continue;
                    }
                }

                let col = if dy == 0 && env.snow_cover > 0.24 {
                    s_lit.lerp(snow, (env.snow_cover * 0.85).clamp(0.0, 0.90))
                } else if dy == 0 || x == x0 {
                    s_lit.scale(0.95 + n * 0.12)
                } else if x == x1 || ((dy as u32).is_multiple_of(9) && n > 0.35) {
                    s_dark
                } else if (dy < 6 || dy > ph - 14) && n > 0.66 {
                    moss
                } else {
                    s_shd.lerp(s_mid, 0.30 + n * 0.55)
                };

                // Subtle arcane bounce light on the pillar edge facing the central portal
                let facing_edge = (toward_portal && x >= x1 - 1) || (!toward_portal && x <= x0 + 1);
                let final_col = if facing_edge {
                    col.lerp(Rgb::hex(0x9a38b8), 0.22 * night_boost * (0.75 + 0.25 * pulse))
                } else {
                    col
                };
                fb.set(x, y, final_col);
            }
        }

        // Crisp snow cap on top of broken pillar ledges
        if env.snow_cover > 0.24 {
            fb.rect_blend(
                px + 1,
                top_y,
                (pw - 3).max(2),
                2,
                snow,
                (env.snow_cover * 0.85).clamp(0.0, 0.9),
            );
        }

        // Carved glowing vertical runes etched into the stone face
        let cx_p = px + pw / 2;
        let rune_count = if ph >= 48 { 3usize } else { 1usize };
        for r_idx in 0..rune_count {
            let ry = top_y + 12 + (r_idx as i32) * 11;
            if ry >= ground_y - 9 {
                break;
            }
            let wave = 0.5 + 0.5 * (env.t * 1.7 + p_idx as f32 * 1.1 + r_idx as f32 * 0.9).sin();
            let r_col = if (p_idx + r_idx).is_multiple_of(2) {
                rune_violet.lerp(rune_magenta, wave)
            } else {
                rune_magenta.lerp(rune_amber, wave * 0.55)
            };
            let glow_i = (0.16 + 0.14 * wave) * night_boost;
            draw_glow_halo(fb, cx_p, ry + 1, 6, r_col, glow_i);
            draw_rune_glyph(fb, cx_p, ry, (p_idx + r_idx) as u32, r_col.scale(0.85 + 0.15 * wave));
        }
    }
}

/// Draws a crisp 3×5 carved pixel rune glyph (diamond, chevron, hourglass, or twin-bar sigil).
fn draw_rune_glyph(fb: &mut FrameBuf, cx: i32, cy: i32, kind: u32, col: Rgb) {
    let core = col.lerp(Rgb::hex(0xfff0f8), 0.35);
    match kind % 4 {
        0 => {
            // Arcane diamond
            fb.set(cx, cy - 1, col);
            fb.set(cx - 1, cy, col);
            fb.set(cx, cy, core);
            fb.set(cx + 1, cy, col);
            fb.set(cx, cy + 1, col);
            fb.set(cx, cy + 2, col.scale(0.75));
        }
        1 => {
            // Crown chevron
            fb.set(cx, cy - 1, core);
            fb.set(cx - 1, cy, col);
            fb.set(cx + 1, cy, col);
            fb.set(cx, cy + 1, col);
            fb.set(cx - 1, cy + 2, col.scale(0.8));
            fb.set(cx + 1, cy + 2, col.scale(0.8));
        }
        2 => {
            // Vertical monolith slit + crossbars
            fb.set(cx - 1, cy - 1, col);
            fb.set(cx + 1, cy - 1, col);
            fb.set(cx, cy, core);
            fb.set(cx, cy + 1, core);
            fb.set(cx - 1, cy + 2, col);
            fb.set(cx + 1, cy + 2, col);
        }
        _ => {
            // Twin glowing bars + eye
            fb.set(cx - 1, cy - 1, col);
            fb.set(cx, cy - 1, col);
            fb.set(cx + 1, cy - 1, col);
            fb.set(cx, cy + 1, core);
            fb.set(cx - 1, cy + 2, col);
            fb.set(cx + 1, cy + 2, col);
        }
    }
}

/// Mesmerizing pulsing violet, magenta & crimson-amber arcane energy vortex inside the stone arch.
fn draw_portal_vortex(fb: &mut FrameBuf, env: &SceneEnv, cx: i32, cy: i32, pulse: f32) {
    let rx = 25.0f32;
    let ry = 32.0f32;
    let y_max = GROUND_Y - 12;

    let c_void = Rgb::hex(0x140724);
    let c_violet = Rgb::hex(0x5d1fa6);
    let c_magenta = Rgb::hex(0xcc2982);
    let c_crimson = Rgb::hex(0xe23650);
    let c_amber = Rgb::hex(0xff9244);
    let c_core = Rgb::hex(0xffe6c2);

    // Richly vivid at night/twilight, slightly calmer during bright noon
    let intensity = (0.78 + (1.0 - env.daylight) * 0.22) * (0.90 + 0.10 * pulse);

    let x0 = cx - 25;
    let x1 = cx + 25;
    let y0 = cy - 32;

    for y in y0..=y_max {
        let ny = (y - cy) as f32 / ry;
        let row = &BAYER4[(y.rem_euclid(4)) as usize];
        for x in x0..=x1 {
            let nx = (x - cx) as f32 / rx;
            let r2 = nx * nx + ny * ny;
            // Below center, the aperture becomes straight vertical stone piers down to the dais
            let inside = if y <= cy + 4 {
                r2 <= 1.0
            } else {
                nx.abs() <= 0.96
            };
            if !inside {
                continue;
            }

            let r = r2.sqrt().min(1.15);
            let angle = ny.atan2(nx);

            // Concentric swirling pixel energy rings
            let swirl_a = (r * 13.5 - env.t * 2.0 + angle * 2.0).sin() * 0.5 + 0.5;
            let swirl_b = (r * 21.0 + env.t * 1.35 - angle * 3.0).cos() * 0.5 + 0.5;
            let curtain = (nx * 11.0 + (env.t * 1.1 + ny * 3.0).sin()).sin() * 0.5 + 0.5;
            let energy = (swirl_a * 0.56 + swirl_b * 0.28 + curtain * 0.16).clamp(0.0, 1.0);

            // Ordered Bayer4 pixel-art dither on the radial energy band
            let dither = row[(x.rem_euclid(4)) as usize] * 0.11;
            let radial = (1.0 - (r / 1.08)).clamp(0.0, 1.0);
            let band = (radial * 0.72 + energy * 0.34 + dither).clamp(0.0, 1.0);

            let col = if band < 0.24 {
                c_void.lerp(c_violet, band / 0.24)
            } else if band < 0.52 {
                c_violet.lerp(c_magenta, (band - 0.24) / 0.28)
            } else if band < 0.76 {
                c_magenta.lerp(c_crimson, (band - 0.52) / 0.24)
            } else if band < 0.91 {
                c_crimson.lerp(c_amber, (band - 0.76) / 0.15)
            } else {
                c_amber.lerp(c_core, (band - 0.91) / 0.09)
            };

            // Softly darken right near the stone threshold floor for grounded depth
            let floor_fade = if y > y_max - 5 {
                0.76 + (y_max - y) as f32 * 0.048
            } else {
                1.0
            };

            fb.set(x, y, col.scale(intensity * floor_fade));
        }
    }

    // Orbiting inner rune-sparks circling slowly inside the energy veil
    for i in 0..8u32 {
        let base_a = (i as f32 / 8.0) * TAU;
        let a = base_a + env.t * 0.55;
        let ring_r = if i.is_multiple_of(2) { 14.5 } else { 9.0 };
        let sx = cx + (a.cos() * ring_r).round() as i32;
        let sy = cy + (a.sin() * ring_r * 1.25).round() as i32;
        let tw = 0.55 + 0.45 * (env.t * 2.8 + i as f32 * 1.4).sin();
        let spark_col = if i.is_multiple_of(2) {
            Rgb::hex(0xffb8e6)
        } else {
            Rgb::hex(0xffcf88)
        };
        fb.add_blend(sx, sy, spark_col, 0.65 * tw);
        fb.add_blend(sx - 1, sy, c_magenta, 0.25 * tw);
        fb.add_blend(sx + 1, sy, c_magenta, 0.25 * tw);
    }
}

/// Massive weathered circular/arched crumbling stone Monolith Portal with stepped altar dais,
/// cleft horned keystone, carved glowing arch runes, hanging moss, ivy vines, and winter frost.
fn draw_monolith_portal_arch(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    cx: i32,
    cy: i32,
    ground_y: i32,
    pulse: f32,
) {
    let s_lit = pal.stone_lit.mul(env.ambient);
    let s_mid = pal.stone_shd.lerp(pal.stone_lit, 0.48).mul(env.ambient);
    let s_shd = pal.stone_shd.mul(env.ambient);
    let s_dark = pal.stone_shd.scale(0.58).mul(env.ambient);
    let moss_lit = pal.moss.scale(1.12).mul(env.ambient);
    let moss_shd = pal.moss.scale(0.76).mul(env.ambient);
    let snow = Rgb::hex(0xdce8f4).mul(env.ambient);

    let night_boost = 0.55 + (1.0 - env.daylight) * 0.45;
    let arcane_rim = Rgb::hex(0xd9489e).lerp(Rgb::hex(0xff7852), pulse * 0.45);

    // A. Three-tier weathered ancient stepped stone altar dais (`y = 171..184`)
    let tiers: &[(i32, i32, i32)] = &[
        (114, 5, ground_y - 5),  // lowest widest terrace
        (96, 4, ground_y - 9),   // middle step
        (78, 4, ground_y - 13),  // top portal threshold
    ];
    for (t_idx, &(tw, th, ty)) in tiers.iter().enumerate() {
        let x0 = cx - tw / 2;
        let x1 = cx + tw / 2;
        for y in ty..(ty + th) {
            for x in x0..x1 {
                // Organic weathered corner chips
                let edge_dist = (x - x0).min(x1 - 1 - x);
                let chip = hash01(
                    (x as u32).wrapping_mul(59)
                        ^ (y as u32).wrapping_mul(101)
                        ^ (t_idx as u32).wrapping_mul(17),
                );
                if edge_dist == 0 && y == ty && chip > 0.52 {
                    continue;
                }
                let block_joint = (x - x0 + t_idx as i32 * 5).rem_euclid(11) == 0;
                let mut col = if block_joint {
                    s_dark
                } else if y == ty {
                    if env.snow_cover > 0.25 && (x - cx).abs() > 22 && chip > 0.35 {
                        s_lit.lerp(snow, (env.snow_cover * 0.85).clamp(0.0, 0.90))
                    } else if chip > 0.68 && (x - cx).abs() > 18 {
                        moss_lit
                    } else {
                        s_lit.scale(0.92 + chip * 0.14)
                    }
                } else if y == ty + th - 1 {
                    s_dark.lerp(s_shd, 0.45)
                } else {
                    s_shd.lerp(s_mid, 0.30 + chip * 0.50)
                };

                // Violet-magenta arcane bounce glow across the central altar steps
                let center_d = ((x - cx).abs() as f32 / 34.0).clamp(0.0, 1.0);
                if center_d < 1.0 && y == ty {
                    let bounce = (1.0 - center_d * center_d) * (0.28 + 0.18 * pulse) * night_boost;
                    col = col.lerp(arcane_rim, bounce.clamp(0.0, 0.55));
                }
                fb.set(x, y, col);
            }
        }
    }

    // B. Massive crumbling circular/arched stone monolith ring + heavy flared buttress piers
    let rx_in = 24.0f32;
    let ry_in = 31.0f32;
    let rx_out = 40.0f32;
    let ry_out = 44.0f32;
    let pier_bottom = ground_y - 12;

    for y in (cy - 48)..=pier_bottom {
        for x in (cx - 44)..=(cx + 44) {
            let dx = (x - cx) as f32;
            let dy = (y - cy) as f32;

            // Inner portal aperture cutout
            let in_norm = if y <= cy + 4 {
                ((dx / rx_in).powi(2) + (dy / ry_in).powi(2)).sqrt()
            } else {
                dx.abs() / rx_in
            };
            if in_norm < 1.0 {
                continue;
            }

            // Outer weathered monolith silhouette (arch above, flared grounded piers below)
            let is_stone = if y <= cy + 6 {
                let angle = dy.atan2(dx);
                let sector = ((angle + PI) * 10.5).floor() as i32;
                let rough = (hash01((sector as u32).wrapping_mul(83).wrapping_add(19)) - 0.5) * 0.12;

                // Three deliberate dramatic crumbling fracture notches in the upper stone arch
                let notch1 = if (angle + 0.72).abs() < 0.14 { 0.16 } else { 0.0 };
                let notch2 = if (angle + 2.38).abs() < 0.12 { 0.13 } else { 0.0 };
                let notch3 = if (angle + 1.08).abs() < 0.08 { 0.10 } else { 0.0 };
                let max_r = 1.0 + rough - notch1 - notch2 - notch3;

                let out_norm = ((dx / rx_out).powi(2) + (dy / ry_out).powi(2)).sqrt();
                out_norm <= max_r
            } else {
                // Heavy flared monolith piers anchoring the arch to the altar dais
                let flare = ((y - (cy + 6)) as f32 / (pier_bottom - (cy + 6)).max(1) as f32) * 5.0;
                let outer_edge = 39.0 + flare;
                let side_salt = if x < cx { 19u32 } else { 0u32 };
                let edge_jag =
                    (hash01((y as u32).wrapping_mul(37).wrapping_add(side_salt)) - 0.5) * 2.2;
                dx.abs() >= rx_in && dx.abs() <= outer_edge + edge_jag
            };

            if !is_stone {
                continue;
            }

            let angle = dy.atan2(dx);
            let n = hash01((x as u32).wrapping_mul(43) ^ (y as u32).wrapping_mul(97) ^ 0x51a7);

            // Carved radial voussoir masonry joints on the arch & horizontal courses on the piers
            let is_joint = if y <= cy + 6 {
                let rad_line = ((angle + PI) * 7.0).fract();
                let ring_seam = (((dx / 32.0).powi(2) + (dy / 37.0).powi(2)).sqrt() - 1.0).abs();
                (rad_line < 0.055 && n > 0.20) || (ring_seam < 0.028 && n > 0.35)
            } else {
                let row_y = (y - cy).rem_euclid(7) == 0;
                let col_x = (x + (y / 7) * 5).rem_euclid(10) == 0;
                (row_y && n > 0.18) || (col_x && n > 0.45)
            };

            let near_inner = in_norm < 1.13;
            let top_left_lit = dx * 0.55 + dy * 0.85 < -18.0;
            let snow_ledge = env.snow_cover > 0.24
                && y < cy - 24
                && ((dx / rx_out).powi(2) + (dy / ry_out).powi(2)).sqrt() > 0.85
                && n > 0.28;

            let mut col = if is_joint {
                s_dark
            } else if snow_ledge {
                s_lit.lerp(snow, (env.snow_cover * 0.88).clamp(0.0, 0.92))
            } else if n > 0.78 && dy > -26.0 && !near_inner {
                if n > 0.88 {
                    moss_lit
                } else {
                    moss_shd
                }
            } else if top_left_lit && n > 0.32 {
                s_lit.scale(0.92 + n * 0.14)
            } else if dx > 28.0 && dy > -10.0 {
                s_shd.scale(0.84 + n * 0.16)
            } else {
                s_shd.lerp(s_mid, 0.28 + n * 0.54)
            };

            // Vivid arcane rim-light kissing the inner carved lip facing the vortex
            if near_inner {
                let rim_t = ((1.13 - in_norm) / 0.13).clamp(0.0, 1.0);
                col = col.lerp(
                    arcane_rim,
                    rim_t * (0.42 + 0.18 * pulse) * night_boost,
                );
            }

            fb.set(x, y, col);
        }
    }

    // C. Towering horned / cleft ancient keystone monolith crown (`y = 73..90`)
    draw_portal_keystone_crown(fb, env, pal, cx, cy - 42, pulse);

    // D. Carved glowing rune sigils spaced organically around the stone arch & piers
    let arch_runes: &[(i32, i32, u32)] = &[
        (cx - 31, cy + 28, 0),
        (cx - 32, cy + 12, 1),
        (cx - 31, cy - 6, 2),
        (cx - 24, cy - 22, 3),
        (cx - 11, cy - 34, 0),
        (cx + 11, cy - 34, 1),
        (cx + 24, cy - 22, 2),
        (cx + 31, cy - 6, 3),
        (cx + 32, cy + 12, 0),
        (cx + 31, cy + 28, 1),
    ];
    for (idx, &(rx, ry, kind)) in arch_runes.iter().enumerate() {
        let wave = 0.5 + 0.5 * (env.t * 1.85 - idx as f32 * 0.65).sin();
        let r_col = if idx.is_multiple_of(3) {
            Rgb::hex(0xff8e4a).lerp(Rgb::hex(0xff4c92), wave)
        } else {
            Rgb::hex(0xbe5cff).lerp(Rgb::hex(0xff52a8), wave)
        };
        draw_glow_halo(fb, rx, ry + 1, 5, r_col, (0.14 + 0.14 * wave) * night_boost);
        draw_rune_glyph(fb, rx, ry, kind, r_col.scale(0.82 + 0.18 * wave));
    }

    // E. Draped ivy vines, hanging moss curtains, and frozen icicles under the arch soffit
    draw_portal_moss_and_vines(fb, env, pal, cx, cy, ground_y);
}

/// Horned, weathered keystone crest crowning the monolith arch with a glowing vertical rune cleft.
fn draw_portal_keystone_crown(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    cx: i32,
    crown_base_y: i32,
    pulse: f32,
) {
    let s_lit = pal.stone_lit.mul(env.ambient);
    let s_shd = pal.stone_shd.mul(env.ambient);
    let s_dark = pal.stone_shd.scale(0.58).mul(env.ambient);
    let snow = Rgb::hex(0xdce8f4).mul(env.ambient);
    let night_boost = 0.58 + (1.0 - env.daylight) * 0.42;

    // Twin weathered horn spires flanking the central cleft
    for side in [-1i32, 1i32] {
        for dy in 0..14 {
            let y = crown_base_y - dy;
            let outer_x = cx + side * (11 - dy / 2);
            let inner_x = cx + side * (2 + dy / 4);
            let (x0, x1) = if outer_x < inner_x {
                (outer_x, inner_x)
            } else {
                (inner_x, outer_x)
            };
            for x in x0..=x1 {
                let n = hash01((x as u32).wrapping_mul(61) ^ (y as u32).wrapping_mul(107));
                let col = if dy >= 12 && env.snow_cover > 0.25 {
                    s_lit.lerp(snow, (env.snow_cover * 0.85).clamp(0.0, 0.90))
                } else if x == x0 {
                    s_lit
                } else if x == x1 {
                    s_dark
                } else {
                    s_shd.lerp(s_lit, 0.25 + n * 0.45)
                };
                fb.set(x, y, col);
            }
        }
    }

    // Pulsing vertical arcane fissure splitting the keystone center
    let rift_col = Rgb::hex(0xd44aff).lerp(Rgb::hex(0xff8e4c), pulse);
    draw_glow_halo(
        fb,
        cx,
        crown_base_y - 4,
        10,
        rift_col,
        (0.20 + 0.14 * pulse) * night_boost,
    );
    for dy in 0..9 {
        let y = crown_base_y + 1 - dy;
        let bright = 1.0 - (dy as f32 / 10.0) * 0.45;
        fb.set(cx, y, rift_col.scale(bright));
        if dy < 5 {
            fb.blend(cx - 1, y, Rgb::hex(0xa838e0), 0.55 * bright);
            fb.blend(cx + 1, y, Rgb::hex(0xa838e0), 0.55 * bright);
        }
    }
}

/// Hanging moss tendrils, creeping ivy vines on the arch piers, and subtle frozen soffit icicles.
fn draw_portal_moss_and_vines(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    cx: i32,
    cy: i32,
    ground_y: i32,
) {
    let moss_lit = pal.moss.scale(1.16).mul(env.ambient);
    let moss_mid = pal.moss.mul(env.ambient);
    let moss_dark = pal.moss.scale(0.66).mul(env.ambient);
    let ivy_col = pal.near_foliage.lerp(pal.moss, 0.55).mul(env.ambient);
    let ice_col = Rgb::hex(0xc8e4ff).mul(env.ambient);

    // 13 hanging moss curtains draping from arch edges & fractured notches
    let drapes: &[(i32, i32, i32, u32)] = &[
        (cx - 36, cy - 10, 11, 13),
        (cx - 30, cy - 24, 9, 29),
        (cx - 22, cy - 34, 12, 43),
        (cx - 14, cy - 39, 8, 59),
        (cx - 6, cy - 31, 7, 71),
        (cx + 5, cy - 31, 8, 83),
        (cx + 15, cy - 38, 10, 97),
        (cx + 24, cy - 32, 13, 109),
        (cx + 33, cy - 18, 11, 127),
        (cx + 37, cy + 2, 10, 139),
        (cx - 38, cy + 8, 12, 151),
        (cx - 26, cy + 32, 7, 163),
        (cx + 28, cy + 30, 8, 179),
    ];

    for &(dx, start_y, len, seed) in drapes {
        let phase = hash01(seed) * TAU;
        let tip_sway = ((env.t * 1.15 + phase).sin() * 0.75).round() as i32;
        for step in 0..len {
            let frac = step as f32 / len.max(1) as f32;
            let ox = (tip_sway as f32 * frac * frac).round() as i32;
            let py = start_y + step;
            let col = if step < 2 {
                moss_lit
            } else if step < len - 2 {
                moss_mid
            } else {
                moss_dark
            };
            fb.set(dx + ox, py, col);
            if step < len / 2 && (seed.wrapping_add(step as u32)).is_multiple_of(2) {
                fb.set(dx + ox + 1, py, moss_dark);
            }
        }
    }

    // Creeping ivy vines winding up the outer stone piers
    for &(start_x, dir) in &[(cx - 40, 1i32), (cx + 40, -1i32)] {
        for step in 0..34i32 {
            let y = ground_y - 12 - step;
            let wave = ((step as f32 * 0.32).sin() * 3.2).round() as i32;
            let x = start_x + dir * (2 + wave.abs());
            fb.set(x, y, ivy_col);
            if (step as u32).is_multiple_of(3) {
                fb.set(x + dir, y, moss_lit);
                fb.set(x, y - 1, moss_dark);
            }
        }
    }

    // Delicate winter icicles hanging from the upper inner stone soffit when frozen
    if env.frozen {
        for i in 0..7i32 {
            let ix = cx - 15 + i * 5;
            let norm_x = (ix - cx) as f32 / 24.0;
            let arch_y = cy - ((1.0 - norm_x * norm_x).max(0.0).sqrt() * 31.0).round() as i32;
            let ilen = 3 + (hash_u32((i as u32).wrapping_mul(29).wrapping_add(5)) % 4) as i32;
            for dy in 0..ilen {
                let a = 0.85 - dy as f32 * 0.14;
                fb.blend(ix, arch_y + dy, ice_col, a.clamp(0.25, 0.9));
            }
        }
    }
}

/// Seven fractured ancient stone shards hovering very slowly near the monolith & rune pillars.
fn draw_floating_shards(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    cx: i32,
    cy: i32,
    pulse: f32,
) {
    let s_lit = pal.stone_lit.mul(env.ambient);
    let s_mid = pal.stone_shd.lerp(pal.stone_lit, 0.45).mul(env.ambient);
    let s_shd = pal.stone_shd.mul(env.ambient);
    let s_dark = pal.stone_shd.scale(0.55).mul(env.ambient);
    let snow = Rgb::hex(0xdce8f4).mul(env.ambient);
    let night_boost = 0.55 + (1.0 - env.daylight) * 0.45;
    let lev_glow = Rgb::hex(0xbe52ff).lerp(Rgb::hex(0xff5a9c), pulse * 0.5);

    // (offset_x, offset_y, half_w, half_h, phase, seed)
    let shards: &[(i32, i32, i32, i32, f32, u32)] = &[
        (-52, -28, 4, 4, 0.4, 11),  // upper-left broken arch chunk
        (-60, 2, 3, 4, 1.9, 23),    // hovering near left rune pillar
        (-36, -46, 3, 3, 3.2, 37),  // high left crown fragment
        (38, -44, 4, 3, 4.5, 53),   // high right broken arch chunk
        (54, -22, 4, 4, 2.6, 67),   // upper-right fractured stone
        (60, 6, 3, 4, 5.4, 83),     // hovering near right rune pillar
        (46, -34, 2, 3, 1.1, 97),   // tiny orbiting sliver
    ];

    for &(ox, oy, hw, hh, phase, seed) in shards {
        // Ultra-smooth slow arcane levitation (`sin(env.t * 0.9 + phase) * 2.0` rounded)
        let bob_y = ((env.t * 0.9 + phase).sin() * 2.0).round() as i32;
        let drift_x = ((env.t * 0.45 + phase * 1.3).cos() * 1.2).round() as i32;
        let sx = cx + ox + drift_x;
        let sy = cy + oy + bob_y;

        // Subtle arcane levitation aura beneath each hovering fragment
        draw_glow_halo(
            fb,
            sx,
            sy + hh,
            hw + 5,
            lev_glow,
            (0.14 + 0.08 * pulse) * night_boost,
        );

        for dy in -hh..=hh {
            for dx in -hw..=hw {
                // Faceted angular rock diamond/polygon silhouette
                let manhattan =
                    (dx.abs() as f32 / (hw as f32 + 0.6)) + (dy.abs() as f32 / (hh as f32 + 0.6));
                let corner_n = hash01(
                    ((dx + 12) as u32).wrapping_mul(31)
                        ^ ((dy + 12) as u32).wrapping_mul(67)
                        ^ seed,
                );
                if manhattan > 1.28 || (manhattan > 1.04 && corner_n < 0.48) {
                    continue;
                }

                let col = if dy == -hh && env.snow_cover > 0.25 {
                    s_lit.lerp(snow, (env.snow_cover * 0.85).clamp(0.0, 0.9))
                } else if dy <= -hh + 1 || dx == -hw {
                    s_lit
                } else if dy >= hh - 1 {
                    // Glowing violet underside rim from arcane levitation energy
                    s_dark.lerp(lev_glow, (0.45 + 0.25 * pulse) * night_boost)
                } else if dx >= hw - 1 {
                    s_shd
                } else {
                    s_mid.scale(0.88 + corner_n * 0.20)
                };
                fb.set(sx + dx, sy + dy, col);
            }
        }
    }
}

/// Focused foreground additive glow over the vortex eye so the rift core blooms cleanly
/// and casts a shimmering magenta-crimson column into the mirror lake below.
fn draw_portal_foreground_glow(fb: &mut FrameBuf, env: &SceneEnv, cx: i32, cy: i32, pulse: f32) {
    let night_boost = 0.56 + (1.0 - env.daylight) * 0.44;
    let breath = 0.85 + 0.15 * pulse;
    draw_glow_halo(
        fb,
        cx,
        cy + 1,
        32,
        Rgb::hex(0xd6368a),
        0.18 * night_boost * breath,
    );
    draw_glow_halo(
        fb,
        cx,
        cy,
        17,
        Rgb::hex(0xff8c48),
        0.28 * night_boost * breath,
    );
}

/// Rising glowing violet, magenta & crimson-amber arcane motes drifting up into the forest mist.
fn draw_arcane_motes(fb: &mut FrameBuf, env: &SceneEnv, cx: i32, cy: i32) {
    let night_boost = 0.62 + (1.0 - env.daylight) * 0.38;
    let c_violet = Rgb::hex(0xc46eff);
    let c_magenta = Rgb::hex(0xff52a8);
    let c_amber = Rgb::hex(0xffa458);

    for i in 0..28u32 {
        let s = i.wrapping_mul(109).wrapping_add(23);
        let speed = 0.14 + hash01(s) * 0.18;
        let phase = hash01(s.wrapping_add(1));
        let life = (env.t * speed + phase).rem_euclid(1.0);

        // Spawn across the portal vortex and flanking rune pillars
        let origin_x = if i.is_multiple_of(5) {
            cx + if i.is_multiple_of(10) { -72 } else { 72 }
                + ((hash01(s.wrapping_add(2)) - 0.5) * 16.0).round() as i32
        } else {
            cx + ((hash01(s.wrapping_add(2)) - 0.5) * 44.0).round() as i32
        };
        let origin_y = cy + 28 - (hash01(s.wrapping_add(3)) * 34.0).round() as i32;

        let rise_h = 46.0 + hash01(s.wrapping_add(4)) * 52.0;
        let swirl_amp = 4.0 + hash01(s.wrapping_add(5)) * 10.0;
        let mx = origin_x
            + ((life * TAU + phase * TAU).sin() * swirl_amp * (0.4 + life * 0.8)).round() as i32;
        let my = origin_y - (life * rise_h).round() as i32;

        // Smooth fade in and fade out over particle lifetime
        let alpha = ((life * 5.0).min(1.0) * (1.0 - life).powf(1.3)) * 0.92 * night_boost;
        if alpha <= 0.02 {
            continue;
        }

        let col = match i % 3 {
            0 => c_violet,
            1 => c_magenta,
            _ => c_amber,
        };
        draw_glow_halo(fb, mx, my, 3, col, alpha * 0.35);
        fb.add_blend(mx, my, col.lerp(Rgb::hex(0xffffff), 0.35), alpha);
    }
}

/// Weathered warm amber lantern post at the left edge of the clearing plus mossy ruined
/// boundary stones & subtle woodland mushrooms for rich Kingdom Two Crowns storytelling.
fn draw_clearing_props(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    ground_y: i32,
    lantern_lit: bool,
) {
    let s_lit = pal.stone_lit.mul(env.ambient);
    let s_shd = pal.stone_shd.mul(env.ambient);
    let moss = pal.moss.mul(env.ambient);
    let snow = Rgb::hex(0xdce8f4).mul(env.ambient);

    // 1. Weathered warm amber lantern post at the left edge of the clearing (`x = 112`)
    draw_lantern_post(fb, env, 112, ground_y, 30, lantern_lit, pal);

    // Small mossy stone plinth + creeping vine at the lantern post's base
    fb.rect(109, ground_y - 3, 8, 3, s_shd);
    fb.rect(109, ground_y - 3, 8, 1, s_lit);
    fb.set(110, ground_y - 3, moss);
    fb.set(115, ground_y - 2, moss);
    fb.set(112, ground_y - 9, moss);
    fb.set(113, ground_y - 14, moss);

    // Extra soft warm halo on the lantern so warm-vs-arcane contrast sings in the mirror lake
    if lantern_lit {
        let flick = 0.88 + 0.12 * (env.t * 6.8 + 1.1).sin();
        draw_glow_halo(fb, 118, ground_y - 25, 30, pal.flame_outer, 0.16 * flick);
    }

    // 2. Mossy crumbled boundary wall fragment on the right clearing edge (`x = 358..379`)
    let wall_x = 358;
    for dx in 0..20i32 {
        let h = match dx {
            0..=3 => 7,
            4..=8 => 10,
            9..=13 => 8,
            14..=17 => 5,
            _ => 3,
        };
        for dy in 0..h {
            let y = ground_y - h + dy;
            let n = hash01(((wall_x + dx) as u32).wrapping_mul(47) ^ (y as u32).wrapping_mul(79));
            let col = if dy == 0 {
                if env.snow_cover > 0.25 && n > 0.35 {
                    s_lit.lerp(snow, (env.snow_cover * 0.85).clamp(0.0, 0.9))
                } else if n > 0.50 {
                    moss
                } else {
                    s_lit
                }
            } else if dx == 0 || (dy as u32).is_multiple_of(4) && n > 0.55 {
                s_shd.scale(0.70)
            } else {
                s_shd.lerp(s_lit, 0.22 + n * 0.38)
            };
            fb.set(wall_x + dx, y, col);
        }
    }

    // Tiny bioluminescent forest toadstools beside the right ruin at twilight/night
    if env.daylight < 0.45 {
        let glow_a = ((0.45 - env.daylight) / 0.45).clamp(0.0, 1.0);
        let cap_col = Rgb::hex(0x9be8d8);
        for &(mx, mh) in &[(352, 3), (355, 2), (381, 3)] {
            fb.rect(mx, ground_y - mh, 1, mh, Rgb::hex(0x526468).mul(env.ambient));
            fb.rect(mx - 1, ground_y - mh - 1, 3, 1, cap_col.scale(0.65 + 0.35 * glow_a));
            draw_glow_halo(fb, mx, ground_y - mh - 1, 4, cap_col, 0.14 * glow_a);
        }
    }
}

/// Subtle arcane violet-magenta & warm amber light bounce kissing the ancient embankment masonry.
fn draw_embankment_light_bounce(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    ground_y: i32,
    water_y: i32,
    pulse: f32,
    lantern_lit: bool,
) {
    let night_boost = 0.48 + (1.0 - env.daylight) * 0.52;

    // Arcane violet-magenta spill across central embankment below the portal
    let arcane_col = Rgb::hex(0xc444a8).lerp(Rgb::hex(0xff6b72), pulse * 0.35);
    for y in ground_y..(water_y - 1) {
        let v_fade = 1.0 - ((y - ground_y) as f32 / (water_y - ground_y).max(1) as f32);
        for x in (PORTAL_CX - 48)..=(PORTAL_CX + 48) {
            let d = ((x - PORTAL_CX).abs() as f32 / 48.0).clamp(0.0, 1.0);
            let a = (1.0 - d * d) * v_fade * (0.14 + 0.08 * pulse) * night_boost;
            fb.add_blend(x, y, arcane_col, a);
        }
    }

    // Warm golden amber light pool below the weathered clearing lantern
    if lantern_lit {
        let flick = 0.88 + 0.12 * (env.t * 6.8 + 1.1).sin();
        let warm_col = Rgb::hex(0xf59a42);
        for y in ground_y..(water_y - 1) {
            let v_fade = 1.0 - ((y - ground_y) as f32 / (water_y - ground_y).max(1) as f32);
            for x in 96i32..=140 {
                let d = ((x - 118).abs() as f32 / 22.0).clamp(0.0, 1.0);
                let a = (1.0 - d * d) * v_fade * 0.20 * flick;
                fb.add_blend(x, y, warm_col, a);
            }
        }
    }
}

/// Extra silhouetted dark swamp rushes & cattails framing the outer left and right shoreline edges.
fn draw_edge_swamp_rushes(fb: &mut FrameBuf, env: &SceneEnv, water_y: i32, base_col: Rgb) {
    let dark = base_col.mul(env.ambient).scale(0.72);
    let mid = base_col.mul(env.ambient);
    let head = Rgb::hex(0x3f2c24).mul(env.ambient);

    let clusters: &[(i32, i32, u32)] = &[
        (10, 6, 11),
        (28, 5, 23),
        (52, 4, 37),
        (424, 4, 53),
        (446, 5, 71),
        (466, 6, 89),
    ];

    for &(cx, blades, seed) in clusters {
        for b in 0..blades {
            let bs = seed.wrapping_add((b as u32).wrapping_mul(19));
            let bx = cx + b * 3 - blades;
            let h = 10 + (hash_u32(bs) % 10) as i32;
            let sway = ((env.t * 1.75 + bx as f32 * 0.08 + b as f32).sin() * 1.4).round() as i32;
            let col = if (b as u32).is_multiple_of(2) {
                mid
            } else {
                dark
            };
            fb.line(bx, water_y, bx + sway, water_y - h, col, 0.94);
            if b == 1 || (b == blades - 2 && h >= 14) {
                fb.rect(bx + sway, water_y - h + 2, 2, 3, head);
            }
        }
    }
}
