//! `weather:norse` — Norse Longhall (*Kingdom Two Crowns: Norse Lands* style, `480 × 270`).
//!
//! A frost-rimmed Nordic fjord settlement framed by steep snow-streaked peaks, aurora-lit skies,
//! and jagged spruce forests:
//! - Grand dark-timber Viking Longhall with steep pitched shingle roof, crossed dragon-head
//!   gable finials, glowing amber doorway & slit windows, hanging painted shields along the
//!   eaves, and smooth curling hearth smoke drifting from the roof louver
//! - Weathered standing Norse Runestone in a pine clearing with carved runes pulsing gently in
//!   soft glacial cyan, flanked by flickering timber-post iron braziers
//! - Timber jetty extending into a calm fjord cove where a moored Viking Drakkar longship
//!   (carved dragon prow, furled striped red-and-cream sail, gunwale shields) bobs gently
//! - Mossy stone embankment, swaying shoreline reeds, icy-blue full-width mirror fjord
//!   reflections, and full weather/day-night/freeze reactivity.

use crate::system::kingdom_art::{
    atmo, draw_conifer_ridge, draw_distant_birds, draw_flicker_flame, draw_glow_halo,
    draw_god_rays, draw_kingdom_clouds, draw_kingdom_sky, draw_kingdom_water,
    draw_kingdom_weather_fx, draw_mist_band, draw_misty_mountains, draw_stone_embankment,
    KingdomPalette, DEFAULT_WATER_Y,
};
use crate::system::weather::EffectiveWeather;
use crate::system::weather_scene::{hash01, hash_u32, FrameBuf, Rgb, SceneEnv};
use std::f32::consts::{PI, TAU};

pub(crate) fn render(fb: &mut FrameBuf, w: &EffectiveWeather, env: &SceneEnv) {
    let pal = KingdomPalette::norse().with_snow(env.snow_cover);
    let water_y = DEFAULT_WATER_Y;
    let ground_y = 184;
    let lights = env.lights_on || env.twilight > 0.22;

    // 1. Crisp northern sky with enhanced night aurora, drifting clouds, god-rays & distant birds
    draw_kingdom_sky(fb, w, env, &pal, water_y, 0.85);
    draw_kingdom_clouds(fb, env, 0.0, water_y - 28, 0.04);
    draw_god_rays(fb, env, water_y, 0.60);
    draw_distant_birds(fb, env, 52, 6, 12.5);

    // 2. Distant hazy mountain horizon + dramatic steep snow-streaked fjord peaks
    draw_misty_mountains(fb, env, 0.0, 156, 40.0, 41, pal.far_mtn, 0.56);
    draw_fjord_peaks(fb, env);
    draw_mist_band(fb, env, 152, 13, 0.0, 0.25, pal.haze_tint);

    // 3. Multi-plane jagged Nordic spruce forests & drifting valley mist
    draw_conifer_ridge(
        fb,
        env,
        0.0,
        174,
        24,
        52,
        11,
        53,
        pal.far_forest,
        0.34,
        env.snow_cover,
    );
    draw_mist_band(fb, env, 171, 10, 0.0, 0.22, pal.haze_tint);
    draw_conifer_ridge(
        fb,
        env,
        0.0,
        182,
        16,
        36,
        13,
        89,
        pal.mid_forest,
        0.18,
        env.snow_cover,
    );

    // Framing foreground Nordic spruces edging the runestone clearing & fjord cove
    draw_hero_spruce(fb, env, 14, ground_y + 1, 58, 17, &pal, 0.05);
    draw_hero_spruce(fb, env, 34, ground_y + 1, 44, 31, &pal, 0.07);
    draw_hero_spruce(fb, env, 114, ground_y, 38, 47, &pal, 0.09);
    draw_hero_spruce(fb, env, 296, ground_y + 1, 46, 61, &pal, 0.06);
    draw_hero_spruce(fb, env, 468, ground_y + 2, 42, 79, &pal, 0.14);

    // 4. Mossy stone embankment, boulders & recessed right-hand fjord cove
    draw_stone_embankment(fb, env, 0.0, ground_y, water_y, &pal);
    draw_shore_boulders(fb, env, ground_y, &pal);
    draw_fjord_cove(fb, env, ground_y, water_y, &pal);

    // 5. Hero landmarks (grounded cleanly above water_y so everything reflects!)
    draw_runestone(fb, env, 74, ground_y, &pal, lights);
    draw_norse_banner(fb, w, env, 122, ground_y, 26);
    draw_longhall(fb, w, env, 202, ground_y, &pal, lights);

    // Timber-post iron braziers lighting the runestone path, longhall yard & jetty head
    draw_norse_brazier(fb, env, 104, ground_y, 16, 101, &pal, lights);
    draw_norse_brazier(fb, env, 282, ground_y, 16, 211, &pal, lights);

    // Wooden jetty extending into the fjord cove + gently bobbing moored Viking Drakkar
    draw_wooden_jetty(fb, env, 308, 374, ground_y + 1, water_y, &pal);
    draw_norse_brazier(fb, env, 366, ground_y + 1, 15, 307, &pal, lights);
    draw_viking_drakkar(fb, w, env, 416, water_y, &pal, lights);

    // 6. Foreground shoreline reeds along the bank, full-width mirror fjord & weather FX
    draw_fjord_reeds(fb, env, water_y, &pal);
    draw_kingdom_water(fb, w, env, &pal, water_y, 0.0);
    draw_kingdom_weather_fx(fb, w, env, water_y, 0.0);
}

// ---------------------------------------------------------------------------
// Steep Glaciated Fjord Peaks & Framing Nordic Spruces
// ---------------------------------------------------------------------------

fn draw_fjord_peaks(fb: &mut FrameBuf, env: &SceneEnv) {
    // (center_x, base_y, half_width, height, haze, seed)
    let peaks: [(i32, i32, i32, i32, f32, u32); 4] = [
        (42, 166, 68, 88, 0.44, 13),
        (128, 168, 58, 70, 0.48, 29),
        (308, 166, 52, 56, 0.52, 43),
        (424, 168, 82, 96, 0.42, 67),
    ];

    let rock_base_shd = Rgb::hex(0x2d3f54);
    let rock_base_lit = Rgb::hex(0x526b85);
    let snow_base_lit = Rgb::hex(0xe4effa);
    let snow_base_shd = Rgb::hex(0x9bb5cf);
    // Alpine peaks always keep crisp glacial streaks, deepening heavily under snow cover
    let snow_amount = (0.34 + env.snow_cover * 0.66).clamp(0.0, 1.0);

    for &(cx, base_y, half_w, height, haze, seed) in &peaks {
        let shd = atmo(rock_base_shd, env, haze);
        let lit = atmo(rock_base_lit, env, haze);
        let s_lit = atmo(snow_base_lit, env, haze * 0.72);
        let s_shd = atmo(snow_base_shd, env, haze * 0.78);
        let top_y = base_y - height;

        for dy in 0..height {
            let y = top_y + dy;
            if y < 0 || y >= fb.h as i32 {
                continue;
            }
            let fy = dy as f32 / height.max(1) as f32;
            // Steep concave alpine horn profile with subtle craggy ledges
            let curve = fy.powf(0.86);
            let crag_l = ((dy as f32 * 0.23 + seed as f32).sin() * 2.2).round() as i32;
            let crag_r = ((dy as f32 * 0.19 + seed as f32 * 1.7).cos() * 2.4).round() as i32;
            let span_l = ((half_w as f32 * curve) as i32 + crag_l).max(0);
            let span_r = ((half_w as f32 * curve * 1.04) as i32 + crag_r).max(0);

            // Jagged central ridge (arête) dividing shadow & sunlit slopes
            let arete = cx + ((dy as f32 * 0.14 + seed as f32 * 0.5).sin() * (fy * 7.0)).round() as i32;
            let base_mist = ((fy - 0.58) / 0.42).clamp(0.0, 1.0) * 0.42;

            for x in (cx - span_l)..=(cx + span_r) {
                let on_lit = x >= arete;
                // Diagonal snow couloir streaks clinging to steep granite chutes
                let diag = if on_lit {
                    (x - arete) * 2 - dy
                } else {
                    (arete - x) * 2 - dy
                };
                let chute = hash01(
                    ((diag.div_euclid(5)) as u32)
                        .wrapping_mul(73)
                        .wrapping_add(seed.wrapping_mul(31)),
                );
                let summit_cap = fy < (0.14 + snow_amount * 0.20);
                let streak_snow = fy < (0.58 + snow_amount * 0.24)
                    && chute > (0.80 - snow_amount * 0.36);

                let mut col = if summit_cap || streak_snow {
                    if on_lit {
                        s_lit
                    } else {
                        s_shd
                    }
                } else if on_lit {
                    lit
                } else {
                    shd
                };

                // Crisp highlight edge on the upper sunlit arête
                if x == arete && fy < 0.72 {
                    col = col.lerp(s_lit, 0.35 + snow_amount * 0.35);
                }
                if base_mist > 0.01 {
                    col = col.lerp(env.sky_horizon, base_mist);
                }
                fb.set(x, y, col);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_hero_spruce(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    tx: i32,
    ground_y: i32,
    height: i32,
    seed: u32,
    pal: &KingdomPalette,
    haze: f32,
) {
    let col = atmo(pal.near_foliage, env, haze);
    let dark = atmo(pal.near_foliage.scale(0.68), env, haze);
    let lit = atmo(pal.near_foliage.scale(1.20), env, haze);
    let trunk = atmo(pal.trunk, env, haze);
    let snow = atmo(Rgb::hex(0xdce8f4), env, haze * 0.65);

    let top_y = ground_y - height;
    fb.rect(tx - 1, top_y + 6, 3, (height - 5).max(1), trunk);

    let tiers = (height / 5).clamp(5, 14);
    for tier in 0..tiers {
        let tf = tier as f32 / tiers as f32;
        let ty = top_y + 2 + (tf * (height - 8) as f32).round() as i32;
        let max_bw = (2.0 + tf * (height as f32 * 0.25)).round() as i32;
        let ts = seed
            .wrapping_mul(83)
            .wrapping_add((tier as u32).wrapping_mul(19));
        let asym = (hash_u32(ts) % 3) as i32 - 1;

        for dy in 0..5 {
            let y = ty + dy;
            if y >= ground_y {
                break;
            }
            let bw = ((max_bw as f32) * (dy as f32 + 1.0) / 5.0).round() as i32;
            let left = tx - bw + asym.min(0);
            let right = tx + bw + asym.max(0);
            for x in left..=right {
                let c = if dy == 0 && env.snow_cover > 0.16 && (x - tx).abs() <= bw {
                    lit.lerp(snow, (env.snow_cover * 0.90).clamp(0.0, 0.92))
                } else if x < tx {
                    dark
                } else if x > tx + bw - 2 {
                    lit
                } else {
                    col
                };
                fb.set(x, y, c);
            }
        }
    }
    fb.set(tx, top_y, lit);
    fb.set(tx, top_y + 1, col);
}

// ---------------------------------------------------------------------------
// Mossy Boulders, Recessed Fjord Cove & Shoreline Reeds
// ---------------------------------------------------------------------------

fn draw_shore_boulders(fb: &mut FrameBuf, env: &SceneEnv, ground_y: i32, pal: &KingdomPalette) {
    let s_lit = pal.stone_lit.mul(env.ambient);
    let s_shd = pal.stone_shd.mul(env.ambient);
    let moss = pal.moss.mul(env.ambient);
    let snow = Rgb::hex(0xdce8f4).mul(env.ambient);

    // (cx, cy, rx, ry)
    let rocks: [(i32, i32, i32, i32); 7] = [
        (24, ground_y + 1, 8, 4),
        (52, ground_y + 1, 5, 3),
        (95, ground_y + 1, 6, 3),
        (126, ground_y + 2, 5, 3),
        (289, ground_y + 1, 6, 3),
        (312, ground_y + 2, 7, 4),
        (468, ground_y + 2, 11, 5),
    ];

    for (idx, &(cx, cy, rx, ry)) in rocks.iter().enumerate() {
        let seed = (idx as u32).wrapping_mul(59).wrapping_add(11);
        for dy in -ry..=ry {
            for dx in -rx..=rx {
                let nx = dx as f32 / rx.max(1) as f32;
                let ny = dy as f32 / ry.max(1) as f32;
                if nx * nx + ny * ny > 1.0 {
                    continue;
                }
                let n = hash01(
                    ((cx + dx) as u32)
                        .wrapping_mul(37)
                        .wrapping_add(((cy + dy) as u32).wrapping_mul(71))
                        ^ seed,
                );
                let col = if ny < -0.45 && env.snow_cover > 0.14 {
                    s_lit.lerp(snow, (env.snow_cover * 0.85).clamp(0.0, 0.90))
                } else if ny < -0.35 && n > 0.45 {
                    moss
                } else if dx < 0 {
                    s_shd.scale(0.85 + n * 0.2)
                } else {
                    s_lit.scale(0.88 + n * 0.18)
                };
                fb.set(cx + dx, cy + dy, col);
            }
        }
    }
}

/// Sculpts a recessed calm fjord cove on the right (`x = 322..464`) so the wooden jetty
/// extends out over water and the moored Drakkar sits visibly along the shoreline.
fn draw_fjord_cove(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    ground_y: i32,
    water_y: i32,
    pal: &KingdomPalette,
) {
    let cove_top = ground_y + 2;
    let w_tint = pal.water_tint.mul(env.ambient).lerp(env.sky_horizon, 0.18);
    let w_deep = pal.water_deep.mul(env.ambient);
    let shore_stone = pal.stone_shd.mul(env.ambient);
    let stone_hi = pal.stone_lit.mul(env.ambient);
    let ice = Rgb::hex(0xa8c2dc).mul(env.ambient);

    for y in cove_top..water_y {
        let frac = (y - cove_top) as f32 / (water_y - cove_top).max(1) as f32;
        let x_left = 320 + ((1.0 - frac) * 10.0).round() as i32;
        let x_right = 468 - ((1.0 - frac) * 10.0).round() as i32;
        let base_w = w_deep.lerp(w_tint, 0.35 + frac * 0.55);

        for x in x_left..x_right {
            let ripple = ((x as f32 * 0.08 + y as f32 * 0.9 + env.t * 1.8).sin() * 0.5 + 0.5) * 0.12;
            let mut col = base_w.lerp(env.sky_horizon, ripple);
            if env.frozen {
                col = col.lerp(ice, 0.34);
            }
            if y == cove_top {
                col = col.scale(0.75);
            }
            fb.set(x, y, col);
        }

        // Tapered wet rocky headland banks framing the cove edges
        fb.set(x_left - 1, y, shore_stone.scale(0.8));
        fb.set(x_left - 2, y, stone_hi.scale(0.85));
        fb.set(x_right, y, shore_stone.scale(0.78));
    }
}

/// Swaying shoreline reeds & cattails restricted to the mossy bank & rocky point so
/// the timber pier and moored Drakkar stay cleanly framed.
fn draw_fjord_reeds(fb: &mut FrameBuf, env: &SceneEnv, water_y: i32, pal: &KingdomPalette) {
    let c_dark = pal.grass_shd.mul(env.ambient).scale(0.78);
    let c_lit = pal.grass_lit.mul(env.ambient).scale(0.95);
    let head = Rgb::hex(0x4a3428).mul(env.ambient);

    let clumps: [i32; 11] = [10, 28, 46, 88, 120, 154, 186, 232, 272, 314, 470];
    for (ci, &base_x) in clumps.iter().enumerate() {
        let s = (ci as u32).wrapping_mul(193).wrapping_add(61);
        let blades = 3 + (hash_u32(s) % 4) as i32;
        for b in 0..blades {
            let bs = s
                .wrapping_add(11)
                .wrapping_add((b as u32).wrapping_mul(17));
            let bx = base_x + b * 2 - blades;
            let h = 6 + (hash_u32(bs) % 8) as i32;
            let sway = ((env.t * 1.85 + bx as f32 * 0.09 + b as f32).sin() * 1.2).round() as i32;
            let col = if (b & 1) == 0 { c_lit } else { c_dark };
            fb.line(bx, water_y, bx + sway, water_y - h, col, 0.92);
            if b == 1 && h >= 10 {
                fb.rect(bx + sway, water_y - h + 1, 2, 3, head);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Hero 1: Weathered Standing Norse Runestone with Pulsing Glacial Cyan Runes
// ---------------------------------------------------------------------------

fn draw_runestone(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    cx: i32,
    ground_y: i32,
    pal: &KingdomPalette,
    lights: bool,
) {
    let s_lit = pal.stone_lit.mul(env.ambient);
    let s_mid = pal.stone_shd.lerp(pal.stone_lit, 0.45).mul(env.ambient);
    let s_shd = pal.stone_shd.mul(env.ambient);
    let moss = pal.moss.mul(env.ambient);
    let snow = Rgb::hex(0xe4effa).mul(env.ambient);

    let pulse = 0.62 + 0.38 * (env.t * 1.45).sin();
    let rune_vis = (if lights { 0.96 } else { 0.36 + env.twilight * 0.52 }) * pulse;
    let rune_outer = Rgb::hex(0x24b8e6);
    let rune_core = Rgb::hex(0x9cf8ff);

    // Soft glacial cyan atmosphere halo behind the runestone
    draw_glow_halo(fb, cx, ground_y - 18, 28, rune_outer, rune_vis * 0.24);

    // Low stepped mossy stone cairn & ritual border pebbles
    fb.rect(cx - 12, ground_y - 2, 25, 3, s_shd);
    fb.rect(cx - 10, ground_y - 4, 21, 2, s_mid);
    fb.rect(cx - 10, ground_y - 4, 21, 1, s_lit);
    fb.rect(cx - 16, ground_y - 3, 3, 4, s_shd);
    fb.set(cx - 15, ground_y - 4, s_lit);
    fb.rect(cx + 14, ground_y - 4, 3, 5, s_shd);
    fb.set(cx + 15, ground_y - 5, s_lit);

    // Tapered weathered granite monolith (y = ground_y - 35 .. ground_y - 3)
    let top_y = ground_y - 35;
    let bot_y = ground_y - 3;
    let total_h = (bot_y - top_y).max(1);

    for y in top_y..=bot_y {
        let fy = (y - top_y) as f32 / total_h as f32;
        let half_w = if fy < 0.16 {
            (2.0 + (fy / 0.16) * 4.2).round() as i32
        } else {
            (6.0 + (fy - 0.16) * 2.8).round() as i32
        };
        let chip = ((hash_u32((y as u32).wrapping_mul(41).wrapping_add(7)) % 3) as i32) - 1;
        let lx = cx - half_w + chip.min(0);
        let rx = cx + half_w + chip.max(0);

        for x in lx..=rx {
            let n = hash01(
                (x as u32)
                    .wrapping_mul(29)
                    .wrapping_add((y as u32).wrapping_mul(83)),
            );
            let col = if y <= top_y + 3 && env.snow_cover > 0.12 {
                s_lit.lerp(snow, (env.snow_cover * 0.90).clamp(0.0, 0.92))
            } else if x == rx || (y == top_y + 1 && x >= cx) {
                s_lit.scale(0.95 + n * 0.12)
            } else if x == lx || x == lx + 1 {
                s_shd.scale(0.75 + n * 0.15)
            } else if fy > 0.78 && n > 0.56 {
                moss
            } else if n < 0.12 {
                s_shd.scale(0.72) // weathered chiselled crack
            } else {
                s_mid.scale(0.88 + n * 0.22)
            };
            fb.set(x, y, col);
        }
    }

    // Soft glacial cyan glow over the carved stone face
    draw_glow_halo(fb, cx, ground_y - 19, 13, rune_core, rune_vis * 0.30);

    // Carved glowing Elder Futhark glyphs down the center of the monolith
    let rune_px: &[(i32, i32)] = &[
        // Upper Othala / diamond bindrune
        (0, -29),
        (-1, -28),
        (1, -28),
        (-2, -27),
        (2, -27),
        (-1, -26),
        (1, -26),
        (0, -25),
        (-1, -24),
        (1, -24),
        // Middle Algiz / protection rune
        (0, -22),
        (0, -21),
        (0, -20),
        (0, -19),
        (0, -18),
        (-1, -21),
        (-2, -22),
        (1, -21),
        (2, -22),
        // Lower Ansuz / wisdom rune + carved serpent border dots
        (-1, -15),
        (-1, -14),
        (-1, -13),
        (-1, -12),
        (-1, -11),
        (0, -15),
        (1, -14),
        (0, -13),
        (1, -12),
        (-4, -23),
        (4, -23),
        (-4, -16),
        (4, -16),
    ];

    let carved_col = s_shd
        .scale(0.65)
        .lerp(rune_outer.lerp(rune_core, 0.65), rune_vis.clamp(0.25, 1.0));
    for &(ox, oy) in rune_px {
        fb.set(cx + ox, ground_y + oy, carved_col);
        if rune_vis > 0.35 {
            fb.add_blend(cx + ox, ground_y + oy, rune_core, rune_vis * 0.45);
        }
    }

    // 4 subtle glacial rune-motes drifting lazily upward around the monolith
    for i in 0..4u32 {
        let s = i.wrapping_mul(53).wrapping_add(19);
        let life = (env.t * (0.24 + hash01(s) * 0.12) + hash01(s.wrapping_add(1))).fract();
        let angle = life * TAU * 1.1 + hash01(s.wrapping_add(2)) * TAU;
        let mx = cx + (angle.cos() * (5.0 + life * 5.0)).round() as i32;
        let my = ground_y - 8 - (life * 32.0).round() as i32;
        let a = (life * 4.0).min(1.0) * (1.0 - life).powf(1.2) * rune_vis * 0.85;
        fb.add_blend(mx, my, rune_core, a);
    }
}

// ---------------------------------------------------------------------------
// Hero 2: Grand Dark-Timber Viking Longhall (Dragon Finials, Shields & Smoke)
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn draw_longhall(
    fb: &mut FrameBuf,
    w: &EffectiveWeather,
    env: &SceneEnv,
    cx: i32,
    ground_y: i32,
    pal: &KingdomPalette,
    lights: bool,
) {
    let timber_dark = Rgb::hex(0x241b17).mul(env.ambient);
    let timber_mid = Rgb::hex(0x3a2b22).mul(env.ambient);
    let timber_lit = Rgb::hex(0x543f31).mul(env.ambient);
    let timber_hi = Rgb::hex(0x705642).mul(env.ambient);
    let roof_dark = Rgb::hex(0x1f1e24).mul(env.ambient);
    let roof_mid = Rgb::hex(0x322b2b).mul(env.ambient);
    let roof_lit = Rgb::hex(0x4a3d38).mul(env.ambient);
    let stone_lit = pal.stone_lit.mul(env.ambient);
    let stone_shd = pal.stone_shd.mul(env.ambient);
    let snow_lit = Rgb::hex(0xe4effa).mul(env.ambient);
    let snow_shd = Rgb::hex(0x9fb8d1).mul(env.ambient);
    let icicle_col = Rgb::hex(0xc4e2f8).mul(env.ambient);
    let brass_hi = Rgb::hex(0xd6a64e).mul(env.ambient);

    // 1. Curling hearth smoke behind the roof louver (drawn first so louver caps sit cleanly)
    draw_hearth_smoke(fb, w, env, cx, ground_y - 68, pal, lights);

    // 2. Dressed stone foundation plinth (x = cx - 72 .. cx + 72, y = ground_y - 5 .. ground_y)
    let plinth_l = cx - 72;
    let plinth_r = cx + 72;
    let plinth_top = ground_y - 5;
    for y in plinth_top..ground_y {
        let in_row = y - plinth_top;
        for x in plinth_l..=plinth_r {
            let block_x = (x + if in_row >= 3 { 4 } else { 0 }).rem_euclid(9);
            let is_mortar = in_row == 2 || block_x == 0;
            let n = hash01(
                (x.div_euclid(9) as u32)
                    .wrapping_mul(67)
                    .wrapping_add((y as u32).wrapping_mul(29)),
            );
            let col = if is_mortar {
                stone_shd.scale(0.68)
            } else if in_row == 0 {
                stone_lit.scale(0.95 + n * 0.12)
            } else {
                stone_shd.lerp(stone_lit, 0.28 + n * 0.32)
            };
            fb.set(x, y, col);
        }
    }

    // 3. Dark-timber horizontal log walls & stout stave corner/bay posts
    let wall_l = cx - 70;
    let wall_r = cx + 70;
    let wall_top = ground_y - 26;
    let wall_bot = plinth_top;
    for y in wall_top..wall_bot {
        let log_row = (y - wall_top).rem_euclid(3);
        for x in wall_l..=wall_r {
            let grain = hash01(
                ((x / 3) as u32)
                    .wrapping_mul(43)
                    .wrapping_add((y as u32).wrapping_mul(19)),
            );
            let col = match log_row {
                0 => timber_dark,
                1 => timber_mid.scale(0.90 + grain * 0.18),
                _ => timber_lit.scale(0.84 + grain * 0.18),
            };
            fb.set(x, y, col);
        }
    }
    // Vertical carved stave posts
    for &px in &[
        cx - 70,
        cx - 46,
        cx - 22,
        cx + 20,
        cx + 44,
        cx + 68,
    ] {
        fb.rect(px, wall_top, 3, wall_bot - wall_top, timber_dark);
        fb.rect(px + 1, wall_top + 1, 1, wall_bot - wall_top - 2, timber_lit);
    }

    // 4. Steep pitched wooden shingle main roof (eaves y = ground_y - 25 .. ridge y = ground_y - 59)
    let eave_y = ground_y - 25;
    let ridge_y = ground_y - 59;
    let roof_h = (eave_y - ridge_y).max(1);
    let eave_half_w = 78;
    let ridge_half_w = 54;

    for y in ridge_y..=eave_y {
        let fy = (y - ridge_y) as f32 / roof_h as f32;
        // Subtle Norse concave sweep toward the eaves
        let half_w = ridge_half_w + ((eave_half_w - ridge_half_w) as f32 * fy.powf(1.12)).round() as i32;
        let course = (y - ridge_y) / 3;
        let in_course = (y - ridge_y).rem_euclid(3);
        let row_off = if (course & 1) == 0 { 0 } else { 2 };

        for x in (cx - half_w)..=(cx + half_w) {
            let sx = (x + row_off).rem_euclid(4);
            let sid = (x + row_off).div_euclid(4);
            let sh = hash01(
                (sid as u32)
                    .wrapping_mul(71)
                    .wrapping_add((course as u32).wrapping_mul(37)),
            );

            // Natural snow accumulation draping from the ridge down the steep shingle slopes
            let on_snow = env.snow_cover > 0.08
                && (y >= eave_y - 1 || fy < 0.14 + env.snow_cover * 0.62 + sh * 0.12);

            let col = if on_snow {
                if fy < 0.12 || in_course == 0 {
                    snow_lit
                } else {
                    snow_shd.lerp(snow_lit, 0.55)
                }
            } else if in_course == 2 || sx == 0 {
                roof_dark
            } else if in_course == 0 && sh > 0.45 {
                roof_lit.scale(0.92 + sh * 0.16)
            } else {
                roof_mid.scale(0.88 + sh * 0.22)
            };
            fb.set(x, y, col);
        }

        // Heavy sloped timber bargeboards along the left and right gable edges
        fb.rect(cx - half_w - 1, y, 2, 1, timber_dark);
        fb.set(cx - half_w + 1, y, timber_lit);
        fb.rect(cx + half_w, y, 2, 1, timber_dark);
        fb.set(cx + half_w - 1, y, timber_lit);
    }

    // Main horizontal ridge beam + decorative Norse ridge-crest teeth
    fb.rect(cx - ridge_half_w, ridge_y - 1, ridge_half_w * 2 + 1, 2, timber_dark);
    fb.rect(cx - ridge_half_w, ridge_y - 1, ridge_half_w * 2 + 1, 1, timber_hi);
    for x in ((cx - ridge_half_w + 4)..=(cx + ridge_half_w - 4)).step_by(5) {
        fb.set(x, ridge_y - 2, timber_lit);
        if env.snow_cover > 0.25 {
            fb.set(x, ridge_y - 3, snow_lit);
        }
    }

    // Eave shadow & horizontal fascia beam
    fb.rect(cx - eave_half_w, eave_y + 1, eave_half_w * 2 + 1, 2, timber_dark);
    fb.rect(cx - eave_half_w + 1, eave_y, eave_half_w * 2 - 1, 1, timber_lit);

    // Hanging frozen icicles along the main eaves when freezing
    if env.frozen {
        for x in ((cx - eave_half_w + 3)..=(cx + eave_half_w - 3)).step_by(4) {
            let ih = 2 + (hash_u32((x as u32).wrapping_mul(37).wrapping_add(11)) % 3) as i32;
            fb.rect(x, eave_y + 3, 1, ih, icicle_col);
        }
    }

    // 5. Roof smoke louver / cupola perched centrally on the main ridge
    let luv_l = cx - 8;
    let luv_y = ridge_y - 7;
    fb.rect(luv_l, luv_y + 2, 17, 5, timber_dark);
    for x in (luv_l + 2..luv_l + 15).step_by(3) {
        let vent_col = if lights {
            pal.flame_outer.scale(0.65)
        } else {
            timber_dark.scale(0.6)
        };
        fb.rect(x, luv_y + 3, 2, 3, vent_col);
    }
    // Louver mini pitched cap roof
    fb.rect(luv_l - 2, luv_y + 1, 21, 2, timber_mid);
    fb.rect(luv_l, luv_y, 17, 1, if env.snow_cover > 0.12 { snow_lit } else { timber_hi });

    // 6. Crossed carved dragon-head gable finials on both main ridge ends
    draw_dragon_finial(fb, cx - ridge_half_w, ridge_y - 1, -1, timber_dark, timber_hi, brass_hi);
    draw_dragon_finial(fb, cx + ridge_half_w, ridge_y - 1, 1, timber_dark, timber_hi, brass_hi);

    // 7. Central projecting stave-gable entrance porch (x = cx - 22 .. cx + 22)
    let porch_peak_y = ground_y - 46;
    let porch_eave_y = ground_y - 25;
    let porch_h = (porch_eave_y - porch_peak_y).max(1);
    for y in porch_peak_y..=porch_eave_y {
        let fy = (y - porch_peak_y) as f32 / porch_h as f32;
        let half_w = (2.0 + fy * 21.0).round() as i32;
        for x in (cx - half_w + 2)..=(cx + half_w - 2) {
            let stave = (x - cx).rem_euclid(3) == 0;
            let col = if stave { timber_dark } else { timber_mid };
            fb.set(x, y, col);
        }
        // Porch sloping roof bargeboards + optional snow trim
        fb.rect(cx - half_w - 1, y, 3, 1, timber_dark);
        fb.set(cx - half_w, y, timber_hi);
        fb.rect(cx + half_w - 1, y, 3, 1, timber_dark);
        fb.set(cx + half_w, y, timber_hi);
        if env.snow_cover > 0.12 && y < porch_eave_y - 1 {
            fb.set(cx - half_w - 1, y - 1, snow_lit);
            fb.set(cx + half_w + 1, y - 1, snow_lit);
        }
    }
    // Carved diamond truss emblem in the porch pediment
    let diam_y = porch_peak_y + 12;
    fb.line(cx, diam_y - 4, cx + 5, diam_y, timber_hi, 0.95);
    fb.line(cx + 5, diam_y, cx, diam_y + 4, timber_hi, 0.95);
    fb.line(cx, diam_y + 4, cx - 5, diam_y, timber_hi, 0.95);
    fb.line(cx - 5, diam_y, cx, diam_y - 4, timber_hi, 0.95);
    fb.set(cx, diam_y, brass_hi);

    // Compact crossed timber bargeboard finials crowning the central porch peak
    for step in 0..=5 {
        fb.set(cx - 1 - step, porch_peak_y - step, timber_dark);
        fb.set(cx - step, porch_peak_y - step, timber_hi);
        fb.set(cx + 1 + step, porch_peak_y - step, timber_dark);
        fb.set(cx + step, porch_peak_y - step, timber_hi);
    }
    fb.set(cx - 6, porch_peak_y - 5, brass_hi);
    fb.set(cx + 6, porch_peak_y - 5, brass_hi);

    // 8. Glowing amber grand doorway & timber steps
    let door_w = 16;
    let door_h = 20;
    let door_l = cx - door_w / 2;
    let door_top = ground_y - 4 - door_h;
    let hearth_flick = 0.90 + 0.10 * (env.t * 6.4).sin() + 0.05 * (env.t * 13.7).cos();

    // Heavy carved doorframe
    fb.rect(door_l - 2, door_top - 2, door_w + 4, door_h + 2, timber_dark);
    fb.rect(door_l - 2, door_top - 2, door_w + 4, 2, timber_hi);
    fb.rect(door_l - 1, door_top, 1, door_h, timber_lit);
    fb.rect(door_l + door_w, door_top, 1, door_h, timber_lit);

    // Door interior warm hearthfire glow
    for dy in 0..door_h {
        let fy = dy as f32 / door_h as f32;
        for dx in 0..door_w {
            // Subtle arched top corners
            if dy == 0 && (dx < 2 || dx >= door_w - 2) {
                continue;
            }
            if dy == 1 && (dx == 0 || dx == door_w - 1) {
                continue;
            }
            let edge = ((dx as f32 - (door_w as f32 - 1.0) * 0.5).abs() / (door_w as f32 * 0.5))
                .clamp(0.0, 1.0);
            let core_w = (1.0 - edge * 0.68) * (0.40 + fy * 0.60);
            let c = if lights {
                Rgb::hex(0x9e3814)
                    .lerp(pal.flame_outer, core_w)
                    .lerp(pal.flame_core, (core_w * 1.15 - 0.35).clamp(0.0, 1.0))
                    .scale(hearth_flick)
            } else {
                Rgb::hex(0x3a2016)
                    .lerp(pal.flame_outer, core_w * 0.55)
                    .mul(env.ambient.lerp(Rgb(1.0, 1.0, 1.0), 0.45))
            };
            fb.set(door_l + dx, door_top + dy, c);
        }
    }
    // Subtle dark wooden lintel/mullion arch detail inside doorway
    fb.rect_blend(cx, door_top + 1, 1, door_h - 1, timber_dark, 0.35);
    if lights {
        draw_glow_halo(
            fb,
            cx,
            door_top + door_h / 2 + 2,
            32,
            pal.flame_outer,
            0.26 * hearth_flick,
        );
        draw_glow_halo(
            fb,
            cx,
            door_top + door_h / 2 + 2,
            14,
            pal.flame_core,
            0.30 * hearth_flick,
        );
    }

    // Timber entrance threshold steps
    fb.rect(cx - 12, ground_y - 3, 25, 2, timber_lit);
    fb.rect(cx - 14, ground_y - 1, 29, 2, timber_mid);

    // 9. Four glowing amber Viking slit windows flanking the porch
    let win_xs: [i32; 4] = [cx - 56, cx - 34, cx + 34, cx + 56];
    let win_y = ground_y - 18;
    for (wi, &wx) in win_xs.iter().enumerate() {
        fb.rect(wx - 3, win_y - 1, 7, 11, timber_dark);
        fb.rect(wx - 3, win_y - 1, 7, 1, timber_hi);
        fb.rect(wx - 3, win_y + 9, 7, 1, timber_lit);
        let wf = 0.90 + 0.10 * (env.t * 5.8 + wi as f32 * 1.7).sin();
        if lights {
            draw_glow_halo(fb, wx, win_y + 4, 15, pal.flame_outer, 0.22 * wf);
            for dy in 0..8 {
                let fy = dy as f32 / 7.0;
                let c = pal.flame_outer.lerp(pal.flame_core, 0.25 + fy * 0.55).scale(wf);
                fb.rect(wx - 1, win_y + 1 + dy, 3, 1, c);
            }
            // Horizontal dark iron window bar
            fb.rect(wx - 1, win_y + 4, 3, 1, timber_dark);
        } else {
            let dim = Rgb::hex(0x4a3022)
                .lerp(pal.flame_outer, 0.22)
                .mul(env.ambient.lerp(Rgb(1.0, 1.0, 1.0), 0.3));
            fb.rect(wx - 1, win_y + 1, 3, 8, dim);
            fb.rect(wx - 1, win_y + 4, 3, 1, timber_dark);
        }
    }

    // 10. Row of hanging round painted Viking shields along the eaves!
    let shield_xs: [i32; 8] = [
        cx - 65,
        cx - 53,
        cx - 41,
        cx - 29,
        cx + 29,
        cx + 41,
        cx + 53,
        cx + 65,
    ];
    let shield_pal: [(Rgb, Rgb); 4] = [
        (Rgb::hex(0xa22c26), Rgb::hex(0xdcd0b8)), // crimson & bone
        (Rgb::hex(0x2c567a), Rgb::hex(0xcf9b3a)), // fjord blue & ochre
        (Rgb::hex(0x2f5a44), Rgb::hex(0xd6ccb6)), // pine green & cream
        (Rgb::hex(0x3a404c), Rgb::hex(0xa63c28)), // iron slate & rust
    ];
    for (si, &sx) in shield_xs.iter().enumerate() {
        let (ca, cb) = shield_pal[si % shield_pal.len()];
        draw_viking_shield(fb, env, sx, eave_y, 3, ca, cb, si.is_multiple_of(2));
    }
}

/// Sweeping carved Norse dragon-head gable finial (`dir = -1` left, `+1` right).
fn draw_dragon_finial(
    fb: &mut FrameBuf,
    x: i32,
    y: i32,
    dir: i32,
    dark: Rgb,
    lit: Rgb,
    brass: Rgb,
) {
    // Sweeping crossed timber neck extending past the roof ridge
    let neck: &[(i32, i32)] = &[
        (-1, 1),
        (0, 0),
        (1, -1),
        (2, -2),
        (3, -3),
        (4, -5),
        (5, -6),
        (6, -8),
        (7, -9),
        (8, -10),
    ];
    for &(dx, dy) in neck {
        let px = x + dx * dir;
        let py = y + dy;
        fb.set(px, py, dark);
        fb.set(px, py - 1, dark);
        fb.set(px - dir, py, lit);
    }

    // Dragon head, open jaws & swept-back horn crest
    let hx = x + 8 * dir;
    let hy = y - 10;
    fb.set(hx + dir, hy - 1, dark);
    fb.set(hx + 2 * dir, hy - 1, dark); // upper snout
    fb.set(hx + 3 * dir, hy - 2, lit); // curled nose tip
    fb.set(hx + 2 * dir, hy + 1, dark); // lower jaw
    fb.set(hx + dir, hy + 1, dark);
    fb.set(hx - dir, hy - 2, dark); // swept-back horn
    fb.set(hx - 2 * dir, hy - 3, lit);
    fb.set(hx - 2 * dir, hy - 1, lit); // mane spike
    fb.set(hx + dir, hy, brass); // glinting brass eye
}

/// Crisp round painted Viking shield (`r = 2` for longship gunwale, `r = 3` for longhall eaves).
#[allow(clippy::too_many_arguments)]
fn draw_viking_shield(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    cx: i32,
    cy: i32,
    r: i32,
    col_a: Rgb,
    col_b: Rgb,
    quartered: bool,
) {
    let rim = Rgb::hex(0x282c34).mul(env.ambient);
    let boss = Rgb::hex(0xb8c4d0).mul(env.ambient);
    let ca = col_a.mul(env.ambient);
    let cb = col_b.mul(env.ambient);
    let r2 = r * r;

    for dy in -r..=r {
        for dx in -r..=r {
            let d2 = dx * dx + dy * dy;
            if d2 > r2 + 1 {
                continue;
            }
            let c = if dx == 0 && dy == 0 {
                boss
            } else if d2 >= r2 - 1 {
                rim
            } else if quartered {
                if (dx < 0) ^ (dy < 0) {
                    ca
                } else {
                    cb
                }
            } else if dx + dy < 0 {
                ca
            } else {
                cb
            };
            fb.set(cx + dx, cy + dy, c);
        }
    }
}

/// Smooth continuous curling hearth smoke drifting from the longhall roof louver.
fn draw_hearth_smoke(
    fb: &mut FrameBuf,
    w: &EffectiveWeather,
    env: &SceneEnv,
    origin_x: i32,
    origin_y: i32,
    pal: &KingdomPalette,
    lights: bool,
) {
    let base_col = Rgb::hex(0xc4d0dc)
        .mul(env.ambient)
        .lerp(env.sky_horizon, 0.34);
    let wind_drift = 10.0 + (w.wind_kmh * 0.55).clamp(0.0, 22.0);
    let puffs = 14u32;

    for i in 0..puffs {
        let frac_off = i as f32 / puffs as f32;
        let life = (env.t * 0.16 + frac_off).fract();
        let curl = (life * TAU * 1.25 + env.t * 0.65 + frac_off * TAU).sin() * (2.2 + life * 6.8);
        let px = origin_x + (life * wind_drift + curl).round() as i32;
        let py = origin_y - (life * 54.0).round() as i32;
        let radius = (2.0 + life * 5.2).round() as i32;
        let alpha = (life * 5.0).min(1.0) * (1.0 - life).powf(1.35) * 0.30;
        let col = if lights && life < 0.16 {
            base_col.lerp(pal.flame_outer, (1.0 - life / 0.16) * 0.38)
        } else {
            base_col
        };
        fb.disc(px, py, radius, col, alpha);
    }
}

// ---------------------------------------------------------------------------
// Timber-Post Iron Braziers & Fluttering Nordic Banner
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn draw_norse_brazier(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    x: i32,
    ground_y: i32,
    height: i32,
    seed: u32,
    pal: &KingdomPalette,
    lights: bool,
) {
    let wood_d = Rgb::hex(0x281e19).mul(env.ambient);
    let wood_l = Rgb::hex(0x4a382c).mul(env.ambient);
    let iron = Rgb::hex(0x1e222a).mul(env.ambient);
    let iron_hi = Rgb::hex(0x4a5260).mul(env.ambient);
    let top_y = ground_y - height;

    // Carved timber post & stone collar
    fb.rect(x - 2, ground_y - 2, 5, 2, pal.stone_shd.mul(env.ambient));
    fb.rect(x - 1, top_y + 3, 3, (height - 4).max(1), wood_d);
    fb.rect(x, top_y + 4, 1, (height - 6).max(1), wood_l);

    // Flared wrought-iron fire basket
    fb.rect(x - 3, top_y, 7, 2, iron);
    fb.rect(x - 2, top_y + 2, 5, 2, iron);
    fb.set(x - 3, top_y, iron_hi);
    fb.set(x + 3, top_y, iron_hi);
    fb.rect(x - 2, top_y, 5, 1, pal.flame_outer.scale(0.85));

    // Flickering firelight + rising sparks
    let glow_boost = if lights { 1.15 } else { 0.46 };
    draw_flicker_flame(
        fb,
        x,
        top_y - 1,
        env.t,
        seed,
        2,
        pal.flame_core,
        pal.flame_outer,
        glow_boost,
    );
}

fn draw_norse_banner(
    fb: &mut FrameBuf,
    w: &EffectiveWeather,
    env: &SceneEnv,
    x: i32,
    ground_y: i32,
    height: i32,
) {
    let pole = Rgb::hex(0x30241e).mul(env.ambient);
    let spear = Rgb::hex(0xa8b8c8).mul(env.ambient);
    let cloth_a = Rgb::hex(0x9a2a24).mul(env.ambient);
    let cloth_b = Rgb::hex(0xd6c6a4).mul(env.ambient);

    let top_y = ground_y - height;
    fb.rect(x, top_y, 2, height, pole);
    fb.set(x, top_y - 1, spear);
    fb.set(x, top_y - 2, spear);

    let wave_speed = 3.2 + (w.wind_kmh * 0.08).clamp(0.0, 2.5);
    for dx in 1..=11 {
        let wave = ((env.t * wave_speed - dx as f32 * 0.45).sin() * (0.4 + dx as f32 * 0.14))
            .round() as i32;
        let len = if dx > 8 { 5 - (dx - 8) } else { 5 };
        for dy in 0..len {
            // Swallowtail notch at the trailing edge
            if dx >= 10 && dy == 2 {
                continue;
            }
            let c = if dy == 2 || dx == 1 { cloth_b } else { cloth_a };
            fb.set(x + 1 + dx, top_y + 2 + dy + wave, c);
        }
    }
}

// ---------------------------------------------------------------------------
// Hero 3: Wooden Jetty & Gently Bobbing Viking Drakkar Longship
// ---------------------------------------------------------------------------

fn draw_wooden_jetty(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    x0: i32,
    x1: i32,
    deck_y: i32,
    water_y: i32,
    pal: &KingdomPalette,
) {
    let wood_d = Rgb::hex(0x281e18).mul(env.ambient);
    let wood_m = Rgb::hex(0x463427).mul(env.ambient);
    let wood_l = Rgb::hex(0x634b38).mul(env.ambient);
    let snow = Rgb::hex(0xe0ecf8).mul(env.ambient);
    let icicle = Rgb::hex(0xc4e2f8).mul(env.ambient);

    // Timber pilings plunging cleanly into the cove down to water_y
    let pilings: [i32; 5] = [x0 + 6, x0 + 22, x0 + 38, x0 + 54, x1 - 2];
    for &px in &pilings {
        for y in deck_y..water_y {
            let wet = if y >= water_y - 3 { 0.62 } else { 1.0 };
            fb.set(px, y, wood_d.scale(wet));
            fb.set(px + 1, y, wood_m.scale(wet));
            fb.set(px + 2, y, wood_d.scale(wet));
        }
    }

    // Back timber railing posts & horizontal rail along the inner pier
    for &rx in &[x0 + 8, x0 + 24, x0 + 40] {
        fb.rect(rx, deck_y - 6, 2, 6, wood_d);
        fb.set(rx + 1, deck_y - 6, wood_l);
    }
    fb.rect(x0 + 8, deck_y - 5, 34, 1, wood_m);

    // Supply barrel & crate resting on the jetty
    fb.rect(x0 + 28, deck_y - 5, 6, 5, wood_m);
    fb.rect(x0 + 28, deck_y - 4, 6, 1, wood_d);
    fb.rect(x0 + 28, deck_y - 2, 6, 1, wood_d);
    fb.rect(x0 + 30, deck_y - 5, 2, 5, wood_l);

    // Weathered plank deck & stringer beam
    for x in x0..=x1 {
        let plank_gap = (x - x0).rem_euclid(4) == 0;
        let top_c = if env.snow_cover > 0.14
            && hash01((x as u32).wrapping_mul(31).wrapping_add(5)) < env.snow_cover * 0.85
        {
            snow
        } else if plank_gap {
            wood_d
        } else {
            wood_l
        };
        fb.set(x, deck_y, top_c);
        fb.set(x, deck_y + 1, if plank_gap { wood_d } else { wood_m });
        fb.set(x, deck_y + 2, wood_d);
    }

    // Iron-banded mooring bollard at pier head
    fb.rect(x1 - 2, deck_y - 4, 3, 4, wood_d);
    fb.set(x1 - 1, deck_y - 4, wood_l);
    fb.rect(x1 - 2, deck_y - 2, 3, 1, pal.stone_lit.mul(env.ambient));

    if env.frozen {
        for x in ((x0 + 12)..=(x1 - 4)).step_by(6) {
            let ih = 2 + (hash_u32((x as u32).wrapping_mul(53).wrapping_add(3)) % 2) as i32;
            fb.rect(x, deck_y + 3, 1, ih, icicle);
        }
    }
}

/// Moored Viking Drakkar longship bobbing smoothly along the mirror-fjord shoreline.
fn draw_viking_drakkar(
    fb: &mut FrameBuf,
    w: &EffectiveWeather,
    env: &SceneEnv,
    cx: i32,
    water_y: i32,
    pal: &KingdomPalette,
    lights: bool,
) {
    // Smooth gentle floating bobbing — zero jitter, stays strictly above water_y
    let bob = ((env.t * 1.1).sin() * 0.85).round() as i32;
    let keel_y = (water_y - 2 + bob).min(water_y - 1);

    let hull_d = Rgb::hex(0x241a14).mul(env.ambient);
    let hull_m = Rgb::hex(0x463122).mul(env.ambient);
    let hull_l = Rgb::hex(0x6b4d36).mul(env.ambient);
    let rope = Rgb::hex(0x6e5f4b).mul(env.ambient);
    let mast_c = Rgb::hex(0x4c3828).mul(env.ambient);
    let mast_hi = Rgb::hex(0x70563d).mul(env.ambient);
    let brass = Rgb::hex(0xd8a84e).mul(env.ambient);
    let sail_red = Rgb::hex(0xb02e28).mul(env.ambient);
    let sail_cream = Rgb::hex(0xe6dcc6).mul(env.ambient);
    let snow = Rgb::hex(0xe4effa).mul(env.ambient);

    // 1. Sagging hemp mooring rope from jetty bollard (373, 183) to stern cleat
    let stern_tie_x = cx - 32;
    let stern_tie_y = keel_y - 9;
    let mid_x = (373 + stern_tie_x) / 2;
    let mid_y = ((183 + stern_tie_y) / 2) + 2;
    fb.line(373, 183, mid_x, mid_y, rope, 0.90);
    fb.line(mid_x, mid_y, stern_tie_x, stern_tie_y, rope, 0.90);

    // 2. Tall central mast, rigging stays & fluttering masthead pennant
    let mast_top = keel_y - 53;
    let deck_y = keel_y - 7;
    fb.rect(cx, mast_top, 2, (deck_y - mast_top).max(1), mast_c);
    fb.rect(cx + 1, mast_top + 2, 1, (deck_y - mast_top - 4).max(1), mast_hi);

    // Forestay (to prow) & backstay (to stern)
    fb.line(cx + 1, mast_top + 3, cx + 33, keel_y - 16, rope, 0.72);
    fb.line(cx, mast_top + 3, cx - 33, keel_y - 14, rope, 0.72);

    // Masthead crimson swallowtail pennant
    let pen_speed = 3.8 + (w.wind_kmh * 0.08).clamp(0.0, 2.4);
    for dx in 1..=10 {
        let dy = ((env.t * pen_speed - dx as f32 * 0.5).sin() * (0.3 + dx as f32 * 0.14)).round()
            as i32;
        fb.set(cx + 1 + dx, mast_top + 1 + dy, sail_red);
        if dx < 8 {
            fb.set(cx + 1 + dx, mast_top + 2 + dy, sail_cream);
        }
    }

    // 3. Horizontal yardarm & furled striped red-and-cream sail
    let yard_y = keel_y - 38;
    let yard_l = cx - 24;
    let yard_r = cx + 25;
    fb.rect(yard_l, yard_y, yard_r - yard_l + 1, 2, mast_c);
    fb.rect(yard_l + 1, yard_y, yard_r - yard_l - 1, 1, mast_hi);
    // Rigging brace lines from yard tips down to deck
    fb.line(yard_l + 2, yard_y + 2, cx - 20, deck_y, rope, 0.45);
    fb.line(yard_r - 2, yard_y + 2, cx + 20, deck_y, rope, 0.45);

    // Furled bundled sail draped along the yardarm with red/cream stripes & dark lashings
    for x in (yard_l + 2)..=(yard_r - 2) {
        let local = x - (yard_l + 2);
        let in_lashing = local.rem_euclid(8) == 0;
        let bulge = if in_lashing {
            2
        } else {
            let phase = (local.rem_euclid(8) as f32 / 8.0) * PI;
            (3.0 + phase.sin() * 2.4).round() as i32
        };
        let stripe_red = ((local / 4) & 1) == 0;
        let base_c = if stripe_red { sail_red } else { sail_cream };

        for dy in 1..=bulge {
            let c = if in_lashing {
                rope.scale(0.85)
            } else if dy == 1 && env.snow_cover > 0.25 {
                base_c.lerp(snow, (env.snow_cover * 0.72).clamp(0.0, 0.78))
            } else if dy == bulge {
                base_c.scale(0.68) // shadowed lower cloth fold
            } else if dy == 1 {
                base_c.scale(1.06)
            } else {
                base_c
            };
            fb.set(x, yard_y + dy, c);
        }
    }

    // 4. Clinker-built curved Drakkar hull (sweeping upward at bow & stern)
    for dx in -34..=34 {
        let nx = dx as f32 / 34.0;
        let sheer = (nx * nx * 6.8).round() as i32;
        let top_y = keel_y - 7 - sheer;
        let bot_y = keel_y - (nx.abs().powf(2.6) * 4.5).round() as i32;

        for y in top_y..=bot_y {
            let strake = ((y - top_y) & 1) == 0;
            let col = if y == top_y {
                hull_l
            } else if y >= bot_y - 1 {
                hull_d
            } else if strake {
                hull_m
            } else {
                hull_d.lerp(hull_m, 0.45)
            };
            fb.set(cx + dx, y, col);
        }
    }

    // Subtle lapping pale cove waterline highlight under the keel
    let foam = env.sky_horizon.lerp(Rgb::hex(0xdceeff), 0.32);
    let foam_shift = (env.t * 4.0).rem_euclid(4.0).round() as i32;
    for dx in -28..=28 {
        if ((dx + foam_shift) & 3) != 0 {
            fb.blend(cx + dx, (keel_y + 1).min(water_y - 1), foam, 0.28);
        }
    }

    // 5. Curled serpent-tail sternpost (left)
    let stern_pts: &[(i32, i32)] = &[
        (-34, -12),
        (-35, -13),
        (-36, -15),
        (-37, -17),
        (-37, -19),
        (-36, -21),
        (-34, -22),
        (-32, -21),
        (-32, -19),
        (-34, -19),
    ];
    for &(ox, oy) in stern_pts {
        fb.set(cx + ox, keel_y + oy, hull_d);
        fb.set(cx + ox + 1, keel_y + oy, hull_l);
    }

    // 6. Proud curved carved dragon-head prow (right)
    let prow_neck: &[(i32, i32)] = &[
        (33, -12),
        (34, -13),
        (35, -15),
        (36, -17),
        (37, -19),
        (38, -21),
        (38, -23),
        (37, -25),
        (38, -26),
    ];
    for &(ox, oy) in prow_neck {
        fb.set(cx + ox, keel_y + oy, hull_d);
        fb.set(cx + ox + 1, keel_y + oy, hull_m);
        fb.set(cx + ox - 1, keel_y + oy, hull_l);
    }
    // Dragon snout, open roaring jaw, swept horns & brass eye
    let hx = cx + 38;
    let hy = keel_y - 26;
    fb.rect(hx, hy - 1, 5, 2, hull_d);
    fb.set(hx + 5, hy - 2, hull_l); // curled nose crest
    fb.rect(hx + 1, hy + 2, 4, 1, hull_d); // lower jaw
    fb.set(hx + 2, hy + 1, sail_red); // tongue glint
    fb.set(hx + 2, hy, brass); // brass dragon eye
    fb.set(hx - 2, hy - 2, hull_l); // swept horn
    fb.set(hx - 3, hy - 3, hull_l);
    fb.set(hx - 2, hy + 1, hull_l); // mane crest
    fb.set(hx - 1, hy + 4, hull_l);

    // 7. Row of 7 painted round Viking shields mounted along the gunwale
    let shield_colors: [(Rgb, Rgb); 2] = [
        (Rgb::hex(0xa22c26), Rgb::hex(0xe2d6be)), // crimson & cream
        (Rgb::hex(0x28557c), Rgb::hex(0xd4a03c)), // fjord blue & gold
    ];
    for i in 0..7i32 {
        let sx = cx - 24 + i * 8;
        let nx = (sx - cx) as f32 / 34.0;
        let sy = keel_y - 6 - (nx * nx * 4.5).round() as i32;
        let (ca, cb) = shield_colors[(i as usize) % 2];
        draw_viking_shield(fb, env, sx, sy, 2, ca, cb, (i & 1) == 0);
    }

    // 8. Warm hanging deck lantern near the mast at night / twilight
    if lights {
        let lx = cx - 5;
        let ly = keel_y - 14;
        let flick = 0.88 + 0.12 * (env.t * 6.8 + 1.3).sin();
        fb.line(cx, ly - 3, lx, ly - 1, hull_d, 0.9);
        draw_glow_halo(fb, lx, ly + 1, 14, pal.flame_outer, 0.24 * flick);
        draw_glow_halo(fb, lx, ly + 1, 6, pal.flame_core, 0.36 * flick);
        fb.rect(lx - 1, ly, 2, 2, pal.flame_outer);
        fb.set(lx, ly, pal.flame_core);
    }
}
