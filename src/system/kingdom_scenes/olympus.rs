//! `weather:olympus` — Marble Temple (*Kingdom Two Crowns: Call of Olympus* style, `480 × 270`).
//!
//! Layers back-to-front:
//! 1. Luminous Mediterranean sky, rim-lit clouds, golden diagonal god-rays & distant seabirds
//! 2. Layered hazy Aegean mountain islands, distant misty sea strait & drifting Greek trireme
//! 3. Atmospheric mist ribbons & clusters of slender Mediterranean cypresses + silvery olive groves
//! 4. Warm limestone embankment & acropolis terrace flagstones
//! 5. Sun-bleached Marble Doric Temple (stepped stylobate, 6 fluted columns with one subtly
//!    cracked & vine-draped, carved triglyph/metope frieze, sculpted pediment with terracotta roof,
//!    and glowing golden inner sanctuary)
//! 6. Flanking bronze sacred tripod braziers with flickering eternal flames, weathered marble
//!    statue & vine-draped broken column ruins, plus rising golden incense embers & sunlit motes
//! 7. Coastal reeds, shimmering Aegean mirror-water reflection & live weather FX

use crate::system::kingdom_art::{
    atmo, draw_distant_birds, draw_flicker_flame, draw_glow_halo, draw_god_rays,
    draw_kingdom_clouds, draw_kingdom_sky, draw_kingdom_water, draw_kingdom_weather_fx,
    draw_mist_band, draw_misty_mountains, draw_shoreline_reeds, draw_stone_embankment,
    KingdomPalette, DEFAULT_WATER_Y,
};
use crate::system::weather::EffectiveWeather;
use crate::system::weather_scene::{hash01, hash_u32, FrameBuf, Rgb, SceneEnv};
use std::f32::consts::{PI, TAU};

/// Ambient-lit architectural palette for the Marble Doric Temple, ruins & bronze braziers.
#[derive(Clone, Copy)]
struct TemplePalette {
    marble_hi: Rgb,
    marble_lit: Rgb,
    marble_mid: Rgb,
    marble_shd: Rgb,
    marble_deep: Rgb,
    terra_lit: Rgb,
    terra_shd: Rgb,
    bronze_lit: Rgb,
    bronze_mid: Rgb,
    bronze_shd: Rgb,
    patina: Rgb,
    vine_lit: Rgb,
    vine_shd: Rgb,
    snow_lit: Rgb,
    snow_shd: Rgb,
}

impl TemplePalette {
    fn from_env(env: &SceneEnv) -> Self {
        let amb = env.ambient;
        Self {
            marble_hi: Rgb::hex(0xf4ecdc).mul(amb),
            marble_lit: Rgb::hex(0xe2d7c2).mul(amb),
            marble_mid: Rgb::hex(0xc4b8a2).mul(amb),
            marble_shd: Rgb::hex(0x8e8372).mul(amb),
            marble_deep: Rgb::hex(0x4c463f).mul(amb),
            terra_lit: Rgb::hex(0xcf6d46).mul(amb),
            terra_shd: Rgb::hex(0x873c27).mul(amb),
            bronze_lit: Rgb::hex(0xc8a258).mul(amb),
            bronze_mid: Rgb::hex(0x7e633b).mul(amb),
            bronze_shd: Rgb::hex(0x403323).mul(amb),
            patina: Rgb::hex(0x5b7f6e).mul(amb),
            vine_lit: Rgb::hex(0x65874c).mul(amb),
            vine_shd: Rgb::hex(0x365436).mul(amb),
            snow_lit: Rgb::hex(0xe4eef8).mul(amb),
            snow_shd: Rgb::hex(0x9fb5ce).mul(amb),
        }
    }
}

pub(crate) fn render(fb: &mut FrameBuf, w: &EffectiveWeather, env: &SceneEnv) {
    let pal = KingdomPalette::olympus().with_snow(env.snow_cover);
    let tp = TemplePalette::from_env(env);
    let water_y = DEFAULT_WATER_Y;
    let ground_y = 183;
    let wind_norm = (w.wind_kmh / 32.0).clamp(0.0, 1.3);

    // 1. Luminous Mediterranean sky, rim-lit clouds, golden diagonal god-rays & seabirds
    draw_kingdom_sky(fb, w, env, &pal, water_y, 0.0);
    draw_kingdom_clouds(fb, env, 0.0, water_y - 26, -0.04);
    draw_god_rays(fb, env, water_y, 1.0);
    draw_distant_birds(fb, env, 50, 5, 8.2);
    draw_distant_birds(fb, env, 31, 3, 5.4);

    // 2. Layered hazy coastal mountain islands & distant Aegean sea channel
    draw_misty_mountains(fb, env, 18.0, 149, 38.0, 51, pal.far_mtn, 0.62);
    draw_mist_band(fb, env, 158, 10, 4.0, 0.22, pal.haze_tint);
    draw_aegean_islands_and_strait(fb, env, &pal, ground_y);

    // 3. Ancient Greek trireme / coastal skiff drifting calmly in the distant mist
    draw_distant_trireme(fb, env, &pal, 167);

    // 4. Far hazy cypress clusters along the coastal ridge + drifting mist ribbon
    for &(cx, h, mw, seed) in &[
        (16, 36, 3, 101u32),
        (28, 28, 2, 102),
        (46, 34, 3, 103),
        (152, 32, 3, 104),
        (170, 38, 3, 105),
        (366, 36, 3, 106),
        (382, 30, 2, 107),
        (426, 34, 3, 108),
        (444, 40, 3, 109),
        (464, 32, 3, 110),
    ] {
        draw_cypress_tree(fb, env, cx, 176, h, mw, seed, &pal, 0.30, wind_norm * 0.5);
    }
    draw_mist_band(fb, env, 175, 10, 0.0, 0.24, pal.haze_tint);

    // 5. Midground cypress clusters & silvery-green olive groves framing the sanctuary
    // Left Mediterranean grove
    draw_cypress_tree(fb, env, 10, 183, 58, 4, 201, &pal, 0.09, wind_norm);
    draw_cypress_tree(fb, env, 23, 183, 45, 3, 202, &pal, 0.11, wind_norm);
    draw_cypress_tree(fb, env, 35, 183, 64, 4, 203, &pal, 0.07, wind_norm);
    draw_olive_tree(fb, env, 46, 183, 28, 16, 9, 211, 0.08);

    // Right Mediterranean olive grove & slender cypresses
    draw_cypress_tree(fb, env, 370, 183, 50, 3, 204, &pal, 0.12, wind_norm);
    draw_olive_tree(fb, env, 412, 183, 32, 20, 11, 212, 0.06);
    draw_cypress_tree(fb, env, 438, 183, 60, 4, 205, &pal, 0.08, wind_norm);
    draw_cypress_tree(fb, env, 452, 183, 46, 3, 206, &pal, 0.10, wind_norm);
    draw_cypress_tree(fb, env, 468, 183, 66, 4, 207, &pal, 0.06, wind_norm);

    // 6. Warm limestone embankment & acropolis terrace coping stones
    draw_stone_embankment(fb, env, 0.0, ground_y, water_y, &pal);
    draw_sanctuary_terrace_apron(fb, env, &tp, 148, 396, ground_y);

    // 7. Hero landmarks: weathered marble statue & broken column ruins on the left terrace
    draw_broken_column_ruins(fb, env, &tp, 58, 76, ground_y);
    draw_marble_statue(fb, env, &tp, 97, ground_y);

    // 8. Hero landmark: Sun-bleached Marble Doric Temple (center-right, cx = 271)
    let sanctuary_glow = if env.lights_on {
        1.08
    } else {
        0.50 + env.twilight * 0.52
    };
    draw_doric_temple(fb, env, &pal, &tp, 271, ground_y, sanctuary_glow);

    // 9. Flanking bronze sacred tripod braziers burning with eternal flames
    let fire_boost = if env.lights_on {
        1.18
    } else {
        0.56 + env.twilight * 0.56
    };
    draw_tripod_brazier(fb, env, &pal, &tp, 160, ground_y, 401, fire_boost);
    draw_tripod_brazier(fb, env, &pal, &tp, 382, ground_y, 409, fire_boost);

    // 10. Subtle foreground Mediterranean olive shrubs & golden rising incense embers / dust motes
    draw_coastal_shrubs(fb, env, &pal, ground_y);
    draw_sanctuary_embers_and_motes(fb, env, &pal, 271, ground_y, sanctuary_glow, wind_norm);

    // 11. Coastal reeds, shimmering deep Aegean mirror water & crisp weather FX
    draw_shoreline_reeds(
        fb,
        env,
        0.0,
        water_y,
        77,
        pal.grass_shd.lerp(pal.moss, 0.5),
    );
    draw_kingdom_water(fb, w, env, &pal, water_y, 0.0);
    draw_kingdom_weather_fx(fb, w, env, water_y, 0.0);
}

/// Layered hazy Cycladic coastal headlands flanking a calm distant Aegean sea strait.
fn draw_aegean_islands_and_strait(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    ground_y: i32,
) {
    let w_px = fb.w as i32;
    let sea_top = 161;
    let sea_far = atmo(pal.water_tint.lerp(pal.haze_tint, 0.25), env, 0.54);
    let sea_near = atmo(pal.water_tint, env, 0.42);
    let glint_col = Rgb::hex(0xffeec4)
        .lerp(Rgb::hex(0xffb474), env.twilight * 0.7)
        .lerp(Rgb::hex(0xc4daf2), (1.0 - env.daylight).clamp(0.0, 1.0));

    // Distant hazy Aegean sea strait visible between coastal headlands
    for y in sea_top..ground_y {
        let fy = (y - sea_top) as f32 / (ground_y - sea_top).max(1) as f32;
        let row_col = sea_far.lerp(sea_near, fy);
        fb.rect(0, y, w_px, 1, row_col);
    }

    // Subtle horizontal sunlit / moonlit horizon glints on the distant strait
    let shimmer_vis = (1.0 - env.storminess * 0.75) * (0.20 + env.daylight * 0.22 + env.twilight * 0.18);
    if shimmer_vis > 0.04 {
        let glint_span = (w_px - 20).max(1) as u32;
        for i in 0..18u32 {
            let s = i.wrapping_mul(73).wrapping_add(19);
            let gx = (hash_u32(s) % glint_span) as i32 + 10;
            let gy = sea_top + 2 + (hash_u32(s.wrapping_add(1)) % 12) as i32;
            let len = 5 + (hash_u32(s.wrapping_add(2)) % 10) as i32;
            let pulse = 0.5 + 0.5 * (env.t * 1.4 + hash01(s.wrapping_add(3)) * TAU).sin();
            fb.rect_blend(gx, gy, len, 1, glint_col, shimmer_vis * pulse * 0.65);
        }
    }

    // Left & right hazy coastal limestone islands framing the open Aegean bay
    let island_col = atmo(pal.far_forest.lerp(pal.far_mtn, 0.42), env, 0.44);
    let island_hi = atmo(pal.stone_lit.lerp(pal.far_mtn, 0.55), env, 0.48);
    let island_cliff = atmo(pal.stone_shd.lerp(pal.far_mtn, 0.45), env, 0.44);

    for x in 0..w_px {
        let fx = x as f32;
        // Left island headland (`x = 0..135`), distant mid islet (`x = 240..340`), right headland (`x = 365..480`)
        let left_lobe = ((1.0 - ((fx - 26.0) / 112.0).powi(2)).max(0.0)).powf(1.3) * 24.0;
        let mid_lobe = ((1.0 - ((fx - 295.0) / 76.0).powi(2)).max(0.0)).powf(1.4) * 16.0;
        let right_lobe = ((1.0 - ((fx - 454.0) / 108.0).powi(2)).max(0.0)).powf(1.25) * 26.0;
        let ridge_noise = (fx * 0.065 + 1.2).sin() * 2.5 + (fx * 0.14).cos() * 1.2;
        let h = (left_lobe.max(mid_lobe).max(right_lobe) + ridge_noise).max(0.0);

        if h > 1.5 {
            let top_y = (sea_top as f32 + 2.0 - h).round() as i32;
            fb.set(x, top_y, island_hi);
            for y in (top_y + 1).max(0)..(sea_top + 4).min(fb.h as i32) {
                let c = if y > sea_top - 2 && (x + y).rem_euclid(5) < 2 {
                    island_cliff
                } else {
                    island_col
                };
                fb.set(x, y, c);
            }
        }
    }
}

/// Ancient Greek trireme / coastal skiff silhouette drifting calmly across the misty Aegean strait.
fn draw_distant_trireme(fb: &mut FrameBuf, env: &SceneEnv, pal: &KingdomPalette, sea_y: i32) {
    let wrap = (fb.w as i32 + 96) as f32;
    // Calibrated so at t = 12.0 the trireme glides into the scenic left-bay vista (cx ~ 132)
    let cx = ((130.0 + env.t * 4.2).rem_euclid(wrap)).round() as i32 - 48;
    let bob = ((env.t * 1.15).sin() * 0.6).round() as i32;
    let by = sea_y + bob;

    let haze = 0.36;
    let hull_dark = atmo(Rgb::hex(0x3a2c24), env, haze);
    let hull_lit = atmo(Rgb::hex(0x6b4f3a), env, haze);
    let sail_col = atmo(Rgb::hex(0xefe6d2), env, haze * 0.85);
    let sail_shd = atmo(Rgb::hex(0xbdb098), env, haze * 0.9);
    let stripe_col = atmo(Rgb::hex(0xa84b34), env, haze * 0.9);
    let wake_col = atmo(Rgb::hex(0xdce6ee), env, 0.45);

    // Curved galley hull + bronze ram prow (right) + curved swan-neck aphlaston sternpost (left)
    fb.rect(cx - 11, by - 1, 22, 2, hull_dark);
    fb.rect(cx - 9, by - 2, 18, 1, hull_lit);
    // Pointed bronze ram extending right
    fb.rect(cx + 11, by, 4, 1, hull_lit);
    fb.set(cx + 15, by, hull_dark);
    fb.set(cx + 10, by - 2, hull_dark);
    // Upturned curved sternpost on left
    fb.set(cx - 12, by - 2, hull_dark);
    fb.set(cx - 13, by - 3, hull_dark);
    fb.set(cx - 12, by - 4, hull_lit);

    // Slender central mast & yardarm
    fb.rect(cx, by - 15, 1, 14, hull_dark);
    fb.rect(cx - 6, by - 13, 13, 1, hull_dark);

    // Gently billowing square Greek linen sail with terracotta trim stripe
    for dy in 0..9 {
        let fy = dy as f32 / 8.0;
        let billow = ((fy * PI).sin() * 2.2).round() as i32;
        let left = cx - 5 + billow / 2;
        let right = cx + 5 + billow;
        for x in left..=right {
            let c = if dy == 4 {
                stripe_col
            } else if x >= right - 2 {
                sail_col
            } else {
                sail_shd.lerp(sail_col, 0.55)
            };
            fb.set(x, by - 12 + dy, c);
        }
    }

    // Subtle rhythmic bank of oars skimming the calm water
    let stroke = ((env.t * 2.4).sin() * 0.9).round() as i32;
    for i in 0..5 {
        let ox = cx - 6 + i * 3;
        fb.set(ox, by + 1, hull_dark);
        fb.set(ox - 1 + stroke, by + 2, hull_dark);
    }

    // Delicate pale wake trail & soft hazy reflection right below hull
    fb.rect_blend(cx - 22, by + 1, 12, 1, wake_col, 0.28);
    fb.rect_blend(cx - 14, by + 2, 18, 1, wake_col, 0.16);
    fb.rect_blend(cx - 8, by + 2, 18, 2, hull_dark.lerp(pal.water_tint, 0.4), 0.28);
    fb.rect_blend(cx - 4, by + 4, 10, 3, sail_col, 0.14);
}

/// Tall slender flame-shaped Mediterranean cypress tree (*Cupressus sempervirens*).
#[allow(clippy::too_many_arguments)]
fn draw_cypress_tree(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    cx: i32,
    base_y: i32,
    height: i32,
    max_half_w: i32,
    seed: u32,
    pal: &KingdomPalette,
    haze: f32,
    wind_norm: f32,
) {
    let trunk_c = atmo(pal.trunk, env, haze * 0.7);
    let col_shd = atmo(Rgb::hex(0x1b3026), env, haze);
    let col_mid = atmo(Rgb::hex(0x2a4736), env, haze);
    let col_lit = atmo(Rgb::hex(0x466b47), env, haze);
    let snow_c = atmo(Rgb::hex(0xdce8f4), env, haze * 0.65);

    let trunk_h = (height / 8).clamp(4, 8);
    let fol_h = (height - trunk_h).max(12);
    let top_y = base_y - height;

    // Grounded woody trunk
    fb.rect(cx - 1, base_y - trunk_h - 1, 2, trunk_h + 1, trunk_c);

    let sway_amp = (0.55 + wind_norm * 0.85) * (env.t * 1.15 + seed as f32 * 0.73).sin();

    for dy in 0..fol_h {
        let y = top_y + dy;
        let fy = dy as f32 / fol_h as f32;
        // Slender candle-flame profile: sharp needle top -> narrow swelling body -> tucked base
        let envelope = if fy < 0.18 {
            (fy / 0.18).powf(0.85) * 0.45
        } else if fy < 0.78 {
            0.45 + ((fy - 0.18) / 0.60).sin() * 0.55
        } else {
            let t = (fy - 0.78) / 0.22;
            1.0 - t * 0.52
        };

        let row_seed = seed.wrapping_mul(131).wrapping_add((dy as u32).wrapping_mul(17));
        let notch = (hash01(row_seed) - 0.48) * 0.9;
        let hw = (envelope * max_half_w as f32 + notch).max(0.0).round() as i32;
        let sway = (sway_amp * (1.0 - fy).powf(1.8)).round() as i32;
        let rx = cx + sway;

        for dx in -hw..=hw {
            let px = rx + dx;
            let n = hash01(
                (px as u32).wrapping_mul(29) ^ (y as u32).wrapping_mul(67) ^ seed,
            );
            let c = if env.snow_cover > 0.24 && (dy < 3 || (dx == hw && n > 0.65 && fy < 0.65)) {
                col_lit.lerp(snow_c, (env.snow_cover * 0.8).clamp(0.0, 0.88))
            } else if dx < 0 || (dx == 0 && n < 0.35) {
                col_shd
            } else if dx >= hw - 1 && n > 0.32 {
                col_lit
            } else {
                col_mid
            };
            fb.set(px, y, c);
        }
    }
    // Sharp sunlit spire tip
    let tip_x = cx + sway_amp.round() as i32;
    fb.set(tip_x, top_y - 1, col_lit);
}

/// Gnarled Mediterranean olive tree (*Olea europaea*) with silvery-green dappled canopy.
#[allow(clippy::too_many_arguments)]
fn draw_olive_tree(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    cx: i32,
    base_y: i32,
    height: i32,
    crown_rx: i32,
    crown_ry: i32,
    seed: u32,
    haze: f32,
) {
    let trunk_shd = atmo(Rgb::hex(0x3f342a), env, haze * 0.7);
    let trunk_lit = atmo(Rgb::hex(0x6d5d4d), env, haze * 0.7);
    let leaf_shd = atmo(Rgb::hex(0x364f3b), env, haze);
    let leaf_mid = atmo(Rgb::hex(0x5b7656), env, haze);
    let leaf_silver = atmo(Rgb::hex(0x9cb28e), env, haze * 0.85);
    let snow_c = atmo(Rgb::hex(0xe0ebf6), env, haze * 0.65);

    let crown_cy = base_y - height + crown_ry / 2;

    // Gnarled, slightly leaning ash-brown trunk with flared root base and Y-forked boughs
    let trunk_h = (height - crown_ry + 3).max(8);
    for dy in 0..trunk_h {
        let y = base_y - dy;
        let fy = dy as f32 / trunk_h as f32;
        let twist = ((fy * 3.2 + seed as f32).sin() * 1.4).round() as i32;
        let w = if dy < 3 { 4 } else { 3 };
        fb.rect(cx - w / 2 + twist, y, w, 1, trunk_shd);
        fb.set(cx + w / 2 + twist, y, trunk_lit);
    }
    // Twin forked branches reaching into the wide olive crown
    fb.line(cx, crown_cy + 7, cx - crown_rx / 2, crown_cy + 1, trunk_shd, 1.0);
    fb.line(cx + 1, crown_cy + 7, cx + crown_rx / 2, crown_cy + 2, trunk_lit, 1.0);

    // 4 overlapping airy cloud-like foliage lobes with silvery sunlit upper leaves
    let lobes: [(i32, i32, f32, f32); 4] = [
        (-crown_rx / 2, 1, 0.68, 0.78),
        (crown_rx / 2, 2, 0.66, 0.76),
        (0, -3, 0.82, 0.88),
        (-2, 2, 0.56, 0.64),
    ];

    for (li, &(ox, oy, sx, sy)) in lobes.iter().enumerate() {
        let lx = cx + ox;
        let ly = crown_cy + oy;
        let rx = ((crown_rx as f32 * sx).round() as i32).max(4);
        let ry = ((crown_ry as f32 * sy).round() as i32).max(3);
        let ls = seed.wrapping_mul(89).wrapping_add((li as u32).wrapping_mul(31));

        for dy in -ry..=ry {
            for dx in -rx..=rx {
                let nx = dx as f32 / rx as f32;
                let ny = dy as f32 / ry as f32;
                let d2 = nx * nx + ny * ny;
                if d2 > 1.0 {
                    continue;
                }
                let px = lx + dx;
                let py = ly + dy;
                let n = hash01(
                    (px as u32).wrapping_mul(37) ^ (py as u32).wrapping_mul(91) ^ ls,
                );
                if d2 > 0.68 && n < 0.44 {
                    continue; // airy dappled olive leaf edge
                }
                let mut col = if ny < -0.22 && n > 0.42 {
                    leaf_silver
                } else if ny < 0.20 {
                    leaf_mid
                } else {
                    leaf_shd
                };
                if env.snow_cover > 0.22 && ny < -0.35 && n > 0.35 {
                    col = col.lerp(snow_c, (env.snow_cover * 0.82).clamp(0.0, 0.9));
                }
                fb.set(px, py, col);
            }
        }
    }
}

/// Dressed sun-bleached limestone terrace flags grounding the temple sanctuary and tripod braziers.
fn draw_sanctuary_terrace_apron(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    tp: &TemplePalette,
    x0: i32,
    x1: i32,
    ground_y: i32,
) {
    let w = (x1 - x0).max(0);
    // Crisp marble coping course across the sanctuary platform
    fb.rect(x0, ground_y, w, 1, tp.marble_lit);
    fb.rect(x0, ground_y + 1, w, 2, tp.marble_mid);
    fb.rect(x0, ground_y + 3, w, 1, tp.marble_shd);
    for x in (x0..x1).step_by(14) {
        fb.set(x, ground_y + 1, tp.marble_shd);
        fb.set(x, ground_y + 2, tp.marble_shd);
    }
    if env.snow_cover > 0.25 {
        for x in x0..x1 {
            let n = hash01((x as u32).wrapping_mul(41).wrapping_add(7));
            if n < env.snow_cover * 0.65 {
                fb.set(x, ground_y, tp.snow_lit);
            }
        }
    }
}

/// Weathered broken Doric column stump & fallen fluted column drum draped in olive vines.
fn draw_broken_column_ruins(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    tp: &TemplePalette,
    stump_cx: i32,
    drum_cx: i32,
    ground_y: i32,
) {
    // 1. Standing broken fluted column stump (`h = 20 px`)
    let top_y = ground_y - 20;
    // Stepped stone plinth
    fb.rect(stump_cx - 5, ground_y - 2, 11, 2, tp.marble_mid);
    fb.rect(stump_cx - 5, ground_y - 2, 11, 1, tp.marble_lit);

    for dy in 0..18 {
        let y = top_y + dy;
        for dx in -3..=3 {
            // Diagonally fractured jagged top edge
            if dy < (dx + 3) / 2 {
                continue;
            }
            let is_top_chip = dy == (dx + 3) / 2;
            let c = if is_top_chip {
                tp.marble_hi
            } else if dx == -3 || dx == 0 {
                tp.marble_shd
            } else if dx == 2 || dx == -1 {
                tp.marble_lit
            } else {
                tp.marble_mid
            };
            fb.set(stump_cx + dx, y, c);
        }
    }
    if env.snow_cover > 0.22 {
        fb.rect(stump_cx - 3, top_y, 5, 1, tp.snow_lit);
    }

    // Olive vine spiraling around the broken column stump
    for dy in 0..15 {
        let y = ground_y - 3 - dy;
        let vx = stump_cx + ((dy as f32 * 0.45).sin() * 3.0).round() as i32;
        fb.set(vx, y, tp.vine_shd);
        if (dy as u32).is_multiple_of(3) {
            fb.set(vx + 1, y - 1, tp.vine_lit);
            fb.set(vx - 1, y, tp.vine_shd);
        }
    }

    // 2. Fallen fluted broken column drum lying horizontally on the grass
    let dy_top = ground_y - 7;
    fb.rect(drum_cx - 7, dy_top, 14, 7, tp.marble_mid);
    // Horizontal fluting highlights & shadows
    fb.rect(drum_cx - 6, dy_top, 12, 1, tp.marble_hi);
    fb.rect(drum_cx - 7, dy_top + 2, 13, 1, tp.marble_lit);
    fb.rect(drum_cx - 7, dy_top + 4, 13, 1, tp.marble_shd);
    fb.rect(drum_cx - 6, dy_top + 6, 12, 1, tp.marble_deep);
    // Oval weathered drum end-face on the right
    fb.rect(drum_cx + 6, dy_top + 1, 2, 5, tp.marble_lit);
    fb.set(drum_cx + 7, dy_top + 2, tp.marble_hi);
    fb.set(drum_cx + 6, dy_top + 3, tp.marble_shd);
    // Trailing olive vines draped over the fallen drum
    for &(ox, oy, lit) in &[
        (-4, 0, true),
        (-3, 1, false),
        (-2, 1, true),
        (-2, 2, false),
        (-1, 3, true),
        (2, 0, true),
        (3, 1, false),
        (3, 2, true),
        (4, 3, false),
    ] {
        fb.set(
            drum_cx + ox,
            dy_top + oy,
            if lit { tp.vine_lit } else { tp.vine_shd },
        );
    }
    if env.snow_cover > 0.22 {
        fb.rect(drum_cx - 5, dy_top - 1, 9, 1, tp.snow_lit);
    }
}

/// Weathered classical marble statue (draped Olympic guardian with bronze spear) on stepped plinth.
fn draw_marble_statue(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    tp: &TemplePalette,
    cx: i32,
    ground_y: i32,
) {
    // Two-stepped limestone pedestal (`y = 175..183`)
    fb.rect(cx - 9, ground_y - 3, 19, 3, tp.marble_mid);
    fb.rect(cx - 9, ground_y - 3, 19, 1, tp.marble_lit);
    fb.rect(cx - 7, ground_y - 8, 15, 5, tp.marble_mid);
    fb.rect(cx - 7, ground_y - 8, 15, 1, tp.marble_hi);
    fb.rect(cx - 6, ground_y - 6, 13, 1, tp.marble_shd); // carved inscription groove
    fb.rect(cx - 7, ground_y - 7, 1, 4, tp.marble_shd);
    fb.rect(cx + 7, ground_y - 7, 1, 4, tp.marble_lit);

    // Tall weathered bronze spear held on the right side
    let foot_y = ground_y - 8;
    fb.rect(cx + 6, foot_y - 28, 1, 28, tp.bronze_mid);
    fb.set(cx + 6, foot_y - 29, tp.bronze_lit);
    fb.set(cx + 6, foot_y - 30, tp.marble_hi);
    fb.set(cx + 6, foot_y - 16, tp.patina);

    // Draped classical marble figure (`h = 25 px`, `y = foot_y - 25..foot_y`)
    // Flowing chiton skirt with vertical drapery folds
    for dy in 0..14 {
        let y = foot_y - 1 - dy;
        let hw = if dy < 4 { 4 } else { 3 };
        for dx in -hw..=hw {
            let c = if dx == -hw || dx == -1 {
                tp.marble_shd
            } else if dx == hw || dx == 1 {
                tp.marble_hi
            } else {
                tp.marble_lit
            };
            fb.set(cx + dx, y, c);
        }
    }
    // Draped torso & weathered cloak over left shoulder
    fb.rect(cx - 4, foot_y - 20, 8, 6, tp.marble_lit);
    fb.rect(cx - 4, foot_y - 20, 2, 6, tp.marble_shd);
    fb.rect(cx + 2, foot_y - 20, 2, 5, tp.marble_hi);
    // Outstretched right forearm gripping spear
    fb.rect(cx + 4, foot_y - 18, 3, 2, tp.marble_lit);
    fb.set(cx + 5, foot_y - 18, tp.marble_hi);
    // Classical head & crested Corinthian helm silhouette
    fb.rect(cx - 2, foot_y - 24, 4, 4, tp.marble_lit);
    fb.set(cx - 2, foot_y - 24, tp.marble_shd);
    fb.set(cx + 1, foot_y - 24, tp.marble_hi);
    fb.rect(cx - 2, foot_y - 26, 3, 2, tp.marble_mid);
    fb.set(cx - 3, foot_y - 25, tp.marble_shd); // trailing helmet crest

    // Olive vine creeping up the left corner of the pedestal
    for &(ox, oy, lit) in &[
        (-8, -1, false),
        (-7, -2, true),
        (-7, -4, false),
        (-6, -5, true),
        (-6, -7, false),
        (-5, -8, true),
    ] {
        fb.set(
            cx + ox,
            ground_y + oy,
            if lit { tp.vine_lit } else { tp.vine_shd },
        );
    }

    if env.snow_cover > 0.22 {
        fb.rect(cx - 2, foot_y - 26, 3, 1, tp.snow_lit);
        fb.rect(cx - 4, foot_y - 21, 3, 1, tp.snow_lit);
        fb.rect(cx - 9, ground_y - 4, 4, 1, tp.snow_lit);
    }
}

/// Majestic sun-bleached Marble Doric Temple inspired by *Kingdom Two Crowns: Call of Olympus*.
fn draw_doric_temple(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    tp: &TemplePalette,
    cx: i32,
    ground_y: i32,
    sanctuary_glow: f32,
) {
    let stylo_top = ground_y - 9; // y = 174
    let col_top = stylo_top - 46; // y = 128
    let entab_top = col_top - 11; // y = 117
    let ped_apex_y = entab_top - 22; // y = 95

    let hearth_flick = 0.90 + 0.10 * (env.t * 4.3).sin() + 0.05 * (env.t * 9.7).cos();
    let warm_amber = Rgb::hex(0xffb44c);
    let warm_gold = Rgb::hex(0xffe69c);

    // 1. Recessed Inner Sanctuary (Cella / Naos) behind the colonnade
    let cella_l = cx - 64;
    let cella_r = cx + 64;
    fb.rect(
        cella_l,
        col_top + 4,
        cella_r - cella_l,
        stylo_top - (col_top + 4),
        tp.marble_deep,
    );
    // Subtle ashlar masonry courses inside the shadowed sanctuary wall
    for y in ((col_top + 8)..stylo_top).step_by(5) {
        fb.rect(cella_l + 1, y, cella_r - cella_l - 2, 1, tp.marble_deep.scale(0.84));
    }

    // 2. Glowing Golden Inner Sanctuary Doorway (`cx - 10..cx + 10, y = 140..174`)
    let door_l = cx - 10;
    let door_r = cx + 10;
    let door_top = stylo_top - 33;
    // Carved marble portal jambs & lintel
    fb.rect(door_l - 3, door_top - 3, 26, 3, tp.marble_shd);
    fb.rect(door_l - 3, door_top - 3, 26, 1, tp.marble_lit);
    fb.rect(door_l - 2, door_top, 2, stylo_top - door_top, tp.marble_shd);
    fb.rect(door_r, door_top, 2, stylo_top - door_top, tp.marble_mid);

    // Golden radiant sanctuary interior gradient
    let door_h = (stylo_top - door_top).max(1);
    for dy in 0..door_h {
        let y = door_top + dy;
        let fy = dy as f32 / door_h as f32; // 0 at lintel, 1 at altar floor
        let glow_factor = (0.48 + sanctuary_glow * 0.52) * hearth_flick;
        let base_c = Rgb::hex(0x6b3b1c)
            .lerp(Rgb::hex(0xe89c3a), fy.powf(0.85))
            .lerp(Rgb::hex(0xfff1ba), (fy * fy * 0.72).clamp(0.0, 0.85))
            .scale(glow_factor.clamp(0.35, 1.15));
        for x in door_l..door_r {
            let edge_dist = ((x - cx).abs() as f32 / 10.0).clamp(0.0, 1.0);
            let col = base_c.scale(1.0 - edge_dist * edge_dist * 0.34);
            fb.set(x, y, col);
        }
    }

    // Silhouetted sacred marble altar & flickering eternal flame inside the sanctuary
    fb.rect(cx - 4, stylo_top - 6, 9, 6, tp.marble_shd.lerp(warm_amber, 0.25));
    fb.rect(cx - 5, stylo_top - 7, 11, 1, tp.marble_lit.lerp(warm_gold, 0.35));
    draw_flicker_flame(
        fb,
        cx,
        stylo_top - 8,
        env.t,
        907,
        1,
        pal.flame_core,
        pal.flame_outer,
        sanctuary_glow * 0.82,
    );

    // Soft golden sanctuary light wash spilling onto the inner cella & floor
    draw_glow_halo(
        fb,
        cx,
        stylo_top - 14,
        30,
        warm_amber,
        0.22 * sanctuary_glow * hearth_flick,
    );
    draw_glow_halo(
        fb,
        cx,
        stylo_top - 10,
        15,
        warm_gold,
        0.26 * sanctuary_glow * hearth_flick,
    );

    // 3. Stepped Limestone / Marble Stylobate (3 stately steps, `y = 174..183`)
    for step in 0..3 {
        let inset = step * 4;
        let y = ground_y - 3 - step * 3;
        let sx0 = cx - 86 + inset;
        let sw = (86 - inset) * 2;
        fb.rect(sx0, y, sw, 3, tp.marble_mid);
        fb.rect(sx0, y, sw, 1, tp.marble_hi);
        fb.rect(sx0, y + 2, sw, 1, tp.marble_shd);
        // Dressed marble block joints
        for bx in (sx0 + 10..(sx0 + sw - 4)).step_by(12) {
            let jx = bx + if step == 1 { 6 } else { 0 };
            if jx < sx0 + sw - 2 {
                fb.set(jx, y + 1, tp.marble_shd);
                fb.set(jx, y + 2, tp.marble_deep);
            }
        }
        // Subtle sunlit moss / weathering on lower outer corners
        if step == 0 {
            fb.rect(sx0 + 2, y + 1, 3, 2, tp.vine_shd);
            fb.rect(sx0 + sw - 6, y + 1, 4, 2, tp.vine_shd);
        }
    }
    // Warm golden glow spilled from the sanctuary onto the central steps
    fb.rect_blend(
        cx - 14,
        stylo_top,
        28,
        4,
        warm_gold,
        0.18 * sanctuary_glow * hearth_flick,
    );
    fb.rect_blend(
        cx - 18,
        stylo_top + 3,
        36,
        5,
        warm_amber,
        0.12 * sanctuary_glow * hearth_flick,
    );

    // 4. Six Fluted Doric Columns (`x = 201, 229, 257, 285, 313, 341`)
    let col_offsets = [-70, -42, -14, 14, 42, 70];
    for (idx, &ox) in col_offsets.iter().enumerate() {
        let col_x = cx + ox;
        let is_cracked = idx == 1;
        let inner_warmth = if idx == 2 || idx == 3 {
            0.22 * sanctuary_glow * hearth_flick
        } else if idx == 0 || idx == 5 {
            0.10 * sanctuary_glow
        } else {
            0.0
        };
        draw_doric_column(
            fb,
            tp,
            col_x,
            col_top,
            stylo_top,
            is_cracked,
            idx == 4,
            inner_warmth,
            idx == 2 || idx == 5,
            warm_amber,
        );
    }

    // 5. Entablature: Architrave, Carved Triglyph/Metope Frieze & Projecting Cornice
    let ent_l = cx - 80;
    let ent_w = 160;
    // Architrave (`y = 123..128`)
    fb.rect(ent_l, col_top - 5, ent_w, 5, tp.marble_lit);
    fb.rect(ent_l, col_top - 5, ent_w, 1, tp.marble_hi);
    fb.rect(ent_l, col_top - 1, ent_w, 1, tp.marble_shd);

    // Doric Frieze (`y = 119..123`) — recessed metopes & carved vertical triglyphs
    fb.rect(ent_l, col_top - 9, ent_w, 4, tp.marble_shd);
    for t_off in (-70..=70).step_by(14) {
        let tx = cx + t_off;
        // Carved triglyph block (3 vertical grooves)
        fb.rect(tx - 2, col_top - 9, 5, 4, tp.marble_lit);
        fb.rect(tx - 1, col_top - 8, 1, 3, tp.marble_deep);
        fb.rect(tx + 1, col_top - 8, 1, 3, tp.marble_deep);
        // Subtle carved relief accent in adjacent metope
        if t_off < 70 {
            let mx = tx + 7;
            fb.rect(mx - 1, col_top - 8, 3, 2, tp.marble_mid);
            fb.set(mx, col_top - 8, tp.marble_lit);
        }
    }

    // Projecting Horizontal Cornice (`y = 117..119`)
    fb.rect(cx - 84, entab_top, 168, 2, tp.marble_hi);
    fb.rect(cx - 84, entab_top + 1, 168, 1, tp.marble_mid);
    fb.rect(cx - 82, entab_top + 2, 164, 1, tp.marble_deep); // crisp cornice under-shadow

    // 6. Triangular Pediment, Sculpted Tympanum Relief & Terracotta Roof Accent
    let ped_h = entab_top - ped_apex_y; // 22 px
    let half_base = 86;

    for dy in 0..=ped_h {
        let y = ped_apex_y + dy;
        let hw = ((dy as f32 / ped_h as f32) * half_base as f32).round() as i32;

        // Recessed tympanum shadow interior
        if dy >= 4 && dy < ped_h {
            let inner_hw = (hw - 6).max(0);
            if inner_hw > 0 {
                fb.rect(cx - inner_hw, y, inner_hw * 2 + 1, 1, tp.marble_shd.scale(0.84));
                // Deep under-eave shadow band immediately below the raking cornice
                if dy <= 6 {
                    fb.rect(cx - inner_hw, y, inner_hw * 2 + 1, 1, tp.marble_deep);
                } else {
                    fb.rect(cx - inner_hw, y, 2, 1, tp.marble_deep);
                    fb.rect(cx + inner_hw - 1, y, 2, 1, tp.marble_deep);
                }
            }
        }

        // Raking marble cornice (2-3 px along both slopes)
        for dx in (hw - 4).max(0)..=hw {
            let is_outer = dx >= hw - 1;
            let c_left = if is_outer { tp.marble_lit } else { tp.marble_mid };
            let c_right = if is_outer { tp.marble_hi } else { tp.marble_lit };
            fb.set(cx - dx, y, c_left);
            fb.set(cx + dx, y, c_right);
        }

        // Terracotta roof tiles accent running cleanly along the upper pitched eaves
        let tile_rib = (dy as u32).is_multiple_of(3);
        let tc_left = if tile_rib { tp.terra_lit } else { tp.terra_shd };
        let tc_right = if tile_rib {
            tp.terra_lit.scale(1.1)
        } else {
            tp.terra_lit
        };
        fb.set(cx - hw - 1, y, tc_left);
        fb.set(cx - hw - 2, y, tp.terra_shd);
        fb.set(cx + hw + 1, y, tc_right);
        fb.set(cx + hw + 2, y, tp.terra_shd);

        // Snow blanket along the pitched terracotta roof when snowing/freezing
        if env.snow_cover > 0.16 {
            let snow_blend = ((env.snow_cover - 0.16) * 1.15).clamp(0.0, 0.96);
            let s_top = tp.terra_lit.lerp(tp.snow_lit, snow_blend);
            let s_edge = tp.terra_shd.lerp(tp.snow_shd, snow_blend);
            fb.set(cx - hw - 1, y - 1, s_top);
            fb.set(cx - hw - 2, y - 1, s_edge);
            fb.set(cx + hw + 1, y - 1, s_top);
            fb.set(cx + hw + 2, y - 1, s_edge);
        }
    }

    // Carved Olympic pediment sculpture relief inside the recessed tympanum
    let tymp_floor = entab_top - 1;
    // Central standing deity figure
    fb.rect(cx - 2, tymp_floor - 11, 5, 11, tp.marble_lit);
    fb.rect(cx - 1, tymp_floor - 11, 3, 10, tp.marble_hi);
    fb.rect(cx - 6, tymp_floor - 8, 13, 2, tp.marble_lit); // outstretched arms / wings
    fb.rect(cx - 1, tymp_floor - 13, 3, 2, tp.marble_hi); // head
    // Flanking kneeling/reclining classical relief figures
    for &side in &[-1i32, 1i32] {
        let fx = cx + side * 16;
        fb.rect(fx - 3, tymp_floor - 7, 7, 7, tp.marble_mid);
        fb.rect(fx - 2, tymp_floor - 7, 4, 5, tp.marble_lit);
        fb.set(fx, tymp_floor - 8, tp.marble_hi);
        // Outer reclining corner figures
        let ox = cx + side * 32;
        fb.rect(ox - 4, tymp_floor - 4, 9, 4, tp.marble_mid);
        fb.rect(ox - 2, tymp_floor - 4, 5, 2, tp.marble_lit);
    }

    // Bronze acroteria ornaments crowning the pediment apex & both outer roof corners
    fb.rect(cx - 1, ped_apex_y - 5, 3, 5, tp.bronze_mid);
    fb.set(cx, ped_apex_y - 6, tp.bronze_lit);
    fb.set(cx - 2, ped_apex_y - 3, tp.bronze_lit);
    fb.set(cx + 2, ped_apex_y - 3, tp.bronze_lit);
    for &side in &[-1i32, 1i32] {
        let ax = cx + side * (half_base + 1);
        fb.rect(ax - 1, entab_top - 4, 3, 4, tp.bronze_mid);
        fb.set(ax, entab_top - 5, tp.bronze_lit);
        fb.set(ax + side, entab_top - 3, tp.patina);
    }

    // Winter snowdrifts on cornice & steps + delicate frozen icicles under the cornice
    if env.snow_cover > 0.22 {
        let s = ((env.snow_cover - 0.22) * 1.2).clamp(0.0, 0.92);
        fb.rect_blend(cx - 84, entab_top - 1, 168, 1, tp.snow_lit, s * 0.85);
        fb.rect_blend(cx - 86, ground_y - 4, 172, 1, tp.snow_lit, s * 0.72);
    }
    if env.frozen {
        let ice_c = Rgb::hex(0xd2e8fa).mul(env.ambient);
        for ix in (cx - 80..=cx + 80).step_by(9) {
            let icicle_h = 2 + (hash_u32((ix as u32).wrapping_mul(53).wrapping_add(11)) % 3) as i32;
            fb.rect_blend(ix, entab_top + 2, 1, icicle_h, ice_c, 0.78);
        }
    }
}

/// Draws a single fluted Doric marble column with entasis, echinus/abacus capital,
/// warm interior firelight bounce, and optional ancient crack + climbing olive vine.
#[allow(clippy::too_many_arguments)]
fn draw_doric_column(
    fb: &mut FrameBuf,
    tp: &TemplePalette,
    cx: i32,
    top_y: i32,
    base_y: i32,
    cracked_with_vine: bool,
    base_ivy_sprig: bool,
    warm_bounce: f32,
    warm_on_right: bool,
    warm_col: Rgb,
) {
    let shaft_top = top_y + 4;
    let shaft_h = (base_y - shaft_top).max(1);

    // Fluted tapered shaft
    for dy in 0..shaft_h {
        let y = shaft_top + dy;
        let fy = dy as f32 / shaft_h as f32;
        let hw = if fy < 0.35 { 3 } else { 4 };
        for dx in -hw..=hw {
            // Alternating crisp vertical Doric fluting
            let mut c = match dx {
                d if d == -hw => tp.marble_shd,
                -3 => tp.marble_mid,
                -2 => tp.marble_lit,
                -1 => tp.marble_shd.lerp(tp.marble_mid, 0.45),
                0 => tp.marble_hi,
                1 => tp.marble_mid,
                2 => tp.marble_hi,
                3 => tp.marble_lit,
                _ => tp.marble_shd,
            };
            // Subtle warm firelight bounce on the edge facing sanctuary or brazier
            if warm_bounce > 0.02 {
                let on_lit_side = (warm_on_right && dx >= hw - 1) || (!warm_on_right && dx <= -hw + 1);
                if on_lit_side {
                    c = c.lerp(warm_col, warm_bounce.clamp(0.0, 0.35));
                }
            }
            fb.set(cx + dx, y, c);
        }
    }

    // Subtle column base shadow line
    fb.rect(cx - 4, base_y - 1, 9, 1, tp.marble_shd);

    // Necking grooves, flared echinus cushion & square abacus slab
    fb.rect(cx - 3, shaft_top, 7, 1, tp.marble_shd);
    fb.rect(cx - 4, top_y + 2, 9, 2, tp.marble_mid);
    fb.rect(cx - 4, top_y + 2, 9, 1, tp.marble_lit);
    let abacus_l = if cracked_with_vine { cx - 4 } else { cx - 5 };
    let abacus_w = if cracked_with_vine { 10 } else { 11 };
    fb.rect(abacus_l, top_y, abacus_w, 2, tp.marble_hi);
    fb.rect(abacus_l, top_y + 1, abacus_w, 1, tp.marble_mid);

    // Ancient charm: subtle diagonal weathered fracture & climbing olive/ivy vine!
    if cracked_with_vine {
        let crack_y = shaft_top + shaft_h / 2 - 2;
        for &(dx, dy) in &[(-3, 0), (-2, 1), (-1, 1), (0, 2), (1, 3), (2, 3)] {
            fb.set(cx + dx, crack_y + dy, tp.marble_deep);
            fb.set(cx + dx, crack_y + dy + 1, tp.marble_hi);
        }
        // Spiraling olive vine climbing up the column shaft
        for dy in 0..31 {
            let y = base_y - 1 - dy;
            let vx = cx + ((dy as f32 * 0.34).sin() * 3.4).round() as i32;
            fb.set(vx, y, tp.vine_shd);
            if (dy as u32).is_multiple_of(3) {
                fb.set(vx + 1, y - 1, tp.vine_lit);
                fb.set(vx - 1, y, tp.vine_shd);
            }
            if (dy as u32).is_multiple_of(7) {
                // Tiny hanging vine leaf cluster
                fb.set(vx + 2, y, tp.vine_lit);
                fb.set(vx + 2, y + 1, tp.vine_shd);
            }
        }
    } else if base_ivy_sprig {
        // Tiny delicate ivy tuft at the foot of an eastern column for natural balance
        for &(dx, dy, lit) in &[
            (-4, -1, false),
            (-3, -2, true),
            (-4, -3, false),
            (-3, -4, true),
            (-2, -2, false),
        ] {
            fb.set(
                cx + dx,
                base_y + dy,
                if lit { tp.vine_lit } else { tp.vine_shd },
            );
        }
    }
}

/// Classical Greek bronze sacred tripod brazier burning with an eternal flickering flame.
#[allow(clippy::too_many_arguments)]
fn draw_tripod_brazier(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    tp: &TemplePalette,
    cx: i32,
    ground_y: i32,
    seed: u32,
    fire_boost: f32,
) {
    // Stepped marble altar plinth (`y = 180..183`)
    fb.rect(cx - 7, ground_y - 2, 15, 2, tp.marble_mid);
    fb.rect(cx - 7, ground_y - 2, 15, 1, tp.marble_lit);
    fb.rect(cx - 5, ground_y - 3, 11, 1, tp.marble_hi);

    // Three sculpted splayed bronze legs (`y = 169..180`)
    let foot_y = ground_y - 3;
    let bowl_y = foot_y - 12;
    fb.line(cx - 4, foot_y, cx - 3, bowl_y + 2, tp.bronze_shd, 1.0);
    fb.line(cx + 4, foot_y, cx + 3, bowl_y + 2, tp.bronze_lit, 1.0);
    fb.rect(cx, bowl_y + 2, 1, 10, tp.bronze_mid);
    // Decorative bronze ring struts + verdigris patina hints
    fb.rect(cx - 3, foot_y - 5, 7, 1, tp.bronze_mid);
    fb.set(cx + 2, foot_y - 5, tp.bronze_lit);
    fb.set(cx - 3, foot_y - 2, tp.patina);

    // Hammered wide bronze fire basin (`y = 165..169`)
    fb.rect(cx - 6, bowl_y, 13, 1, tp.bronze_lit);
    fb.rect(cx - 5, bowl_y + 1, 11, 2, tp.bronze_mid);
    fb.rect(cx - 3, bowl_y + 3, 7, 1, tp.bronze_shd);
    fb.set(cx - 5, bowl_y + 1, tp.bronze_shd);
    fb.set(cx + 5, bowl_y + 1, tp.bronze_lit);
    fb.set(cx - 4, bowl_y + 2, tp.patina);

    // Glowing hot coal / ember bed inside the bronze basin
    fb.rect(cx - 4, bowl_y - 1, 9, 1, pal.flame_outer);
    fb.rect(cx - 2, bowl_y - 1, 5, 1, pal.flame_core);

    // Warm eternal flame + additive light pool reflecting down into the Aegean mirror water
    draw_flicker_flame(
        fb,
        cx,
        bowl_y - 1,
        env.t,
        seed,
        2,
        pal.flame_core,
        pal.flame_outer,
        fire_boost,
    );
    // Warm firelight glow cast downward onto the limestone terrace steps
    draw_glow_halo(
        fb,
        cx,
        ground_y - 3,
        18,
        pal.flame_outer,
        0.16 * fire_boost,
    );
}

/// Low Mediterranean olive shrubs and grass tufts framing the ruins and terrace flanks.
fn draw_coastal_shrubs(fb: &mut FrameBuf, env: &SceneEnv, pal: &KingdomPalette, ground_y: i32) {
    let shd = pal.grass_shd.mul(env.ambient);
    let mid = pal.near_foliage.mul(env.ambient);
    let hi = pal.near_accent.mul(env.ambient);
    let flower = Rgb::hex(0xe8d99c).mul(env.ambient);

    for &(sx, rx, ry, seed) in &[
        (14, 10, 5, 501u32),
        (42, 8, 4, 502),
        (65, 6, 3, 503),
        (114, 7, 4, 504),
        (400, 9, 4, 505),
        (430, 11, 5, 506),
        (462, 10, 5, 507),
    ] {
        for dy in -ry..=1 {
            for dx in -rx..=rx {
                let nx = dx as f32 / rx as f32;
                let ny = dy as f32 / (ry as f32 + 1.0);
                let d2 = nx * nx + ny * ny;
                if d2 > 1.0 {
                    continue;
                }
                let px = sx + dx;
                let py = ground_y + dy;
                let n = hash01(
                    (px as u32).wrapping_mul(43) ^ (py as u32).wrapping_mul(79) ^ seed,
                );
                if d2 > 0.65 && n < 0.45 {
                    continue;
                }
                let c = if ny < -0.35 && n > 0.84 && env.snow_cover < 0.25 {
                    flower
                } else if ny < -0.15 && n > 0.45 {
                    hi
                } else if ny < 0.25 {
                    mid
                } else {
                    shd
                };
                fb.set(px, py, c);
            }
        }
    }
}

/// Golden sunlit dust motes & sacred incense embers rising gently from the temple altar.
fn draw_sanctuary_embers_and_motes(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    temple_cx: i32,
    ground_y: i32,
    glow_strength: f32,
    wind_norm: f32,
) {
    let ember_gold = pal.flame_core.lerp(Rgb::hex(0xffda78), 0.45);
    let ember_warm = pal.flame_outer;

    // 1. Subtle wisp of golden incense smoke curling gently up from the sanctuary doorway
    let incense_col = Rgb::hex(0xffe9be)
        .mul(env.ambient.lerp(Rgb(1.0, 1.0, 1.0), 0.45))
        .lerp(env.sky_horizon, 0.25);
    for step in 0..18 {
        let fy = step as f32 / 18.0;
        let wy = (ground_y - 17) - step;
        let drift = ((env.t * 1.3 - fy * 4.2).sin() * (1.2 + fy * 3.5) + fy * wind_norm * 4.0)
            .round() as i32;
        let a = (1.0 - fy) * (fy * 5.0).min(1.0) * (0.14 + glow_strength * 0.08);
        fb.add_blend(temple_cx + drift, wy, incense_col, a);
        if step > 4 {
            fb.add_blend(temple_cx + drift + 1, wy, incense_col, a * 0.55);
        }
    }

    // 2. 16 golden sunlit dust motes / sacred altar embers floating upward smoothly
    for i in 0..16u32 {
        let s = i.wrapping_mul(103).wrapping_add(29);
        let speed = 0.14 + hash01(s) * 0.16;
        let life = (env.t * speed + hash01(s.wrapping_add(1))).rem_euclid(1.0);
        let phase = hash01(s.wrapping_add(2)) * TAU;

        // Concentrate half around the temple sanctuary doorway, half gently across the colonnade
        let spawn_x = if i.is_multiple_of(2) {
            temple_cx as f32 + (hash01(s.wrapping_add(3)) - 0.5) * 26.0
        } else {
            temple_cx as f32 + (hash01(s.wrapping_add(3)) - 0.5) * 190.0
        };
        let rise_h = 34.0 + hash01(s.wrapping_add(4)) * 44.0;
        let sway = (life * TAU * 1.2 + phase).sin() * (2.5 + life * 5.0)
            + life * wind_norm * 6.0;
        let mx = (spawn_x + sway).round() as i32;
        let my = ((ground_y - 14) as f32 - life * rise_h).round() as i32;

        let fade_in = (life * 6.0).min(1.0);
        let fade_out = ((1.0 - life) * 2.8).min(1.0);
        let twinkle = 0.65 + 0.35 * (env.t * 3.2 + phase).sin();
        let alpha = fade_in * fade_out * twinkle * (0.42 + glow_strength * 0.40);
        let col = ember_gold.lerp(ember_warm, life * 0.65);

        if alpha > 0.05 {
            fb.add_blend(mx, my, col, alpha);
            if i.is_multiple_of(4) && alpha > 0.35 {
                fb.add_blend(mx - 1, my, col, alpha * 0.30);
                fb.add_blend(mx + 1, my, col, alpha * 0.30);
                fb.add_blend(mx, my - 1, col, alpha * 0.30);
            }
        }
    }
}
