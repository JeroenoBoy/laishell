//! `weather:shogun` — Shogun Torii (*Kingdom Two Crowns: Shogun* style, `480 × 270`).
//!
//! Layers back-to-front:
//! 1. Painterly Shogun sky, rim-lit clouds, diagonal golden god-rays & distant cranes
//! 2. Distant misty mountain ridges + graceful snow-capped volcanic peak
//! 3. Low mist ribbons, towering Japanese cedar ridge & dual-plane swaying bamboo groves
//! 4. Mossy stone shrine terrace, gnarled sakura/maple trees & 3-tiered wooden pagoda
//!    with warm shoji lattice glow and gently swinging red paper lanterns
//! 5. Lakeside stone embankment, mossy carved `tōrō` lanterns with flickering flames,
//!    and a shallow cove cradling the iconic vermilion lakeside Torii gate with fluttering
//!    white paper `shide` streamers
//! 6. Full-width mirror-water reflection, subtle golden koi ripples, drifting `tōrō nagashi`
//!    floating lanterns, dancing sakura petals / maple leaves, and live weather FX

use std::f32::consts::TAU;

use crate::system::kingdom_art::{
    atmo, draw_conifer_ridge, draw_distant_birds, draw_flicker_flame, draw_glow_halo,
    draw_god_rays, draw_kingdom_clouds, draw_kingdom_sky, draw_kingdom_water,
    draw_kingdom_weather_fx, draw_mist_band, draw_misty_mountains, draw_shoreline_reeds,
    draw_stone_embankment, KingdomPalette, DEFAULT_WATER_Y,
};
use crate::system::weather::EffectiveWeather;
use crate::system::weather_scene::{hash01, hash_u32, FrameBuf, Rgb, SceneEnv};

pub(crate) fn render(fb: &mut FrameBuf, w: &EffectiveWeather, env: &SceneEnv) {
    let pal = KingdomPalette::shogun().with_snow(env.snow_cover);
    let water_y = DEFAULT_WATER_Y;
    let lit = env.lights_on || env.twilight > 0.16;

    // 1. Sky, drifting clouds, warm golden shafts & distant gliding cranes
    draw_kingdom_sky(fb, w, env, &pal, water_y, 0.0);
    draw_kingdom_clouds(fb, env, 0.0, water_y - 26, 0.0);
    draw_god_rays(fb, env, water_y, 0.72);
    draw_distant_birds(fb, env, 54, 5, 10.5);

    // 2. Distant hazy mountain ranges & iconic snow-capped volcanic peak
    draw_misty_mountains(fb, env, 0.0, 158, 26.0, 21, pal.far_mtn, 0.58);
    draw_volcanic_peak(fb, env, &pal, 254, 162, 74, 96);
    draw_mist_band(fb, env, 159, 13, 0.0, 0.27, pal.haze_tint);

    // 3. Far Japanese cedar ridge & mid-valley mist
    draw_conifer_ridge(
        fb,
        env,
        0.0,
        175,
        18,
        42,
        11,
        33,
        pal.far_forest,
        0.36,
        env.snow_cover,
    );
    draw_mist_band(fb, env, 173, 12, 0.0, 0.23, pal.haze_tint);

    // 4. Layered vertical bamboo groves (distant hazy plane -> lush foreground stalks)
    draw_bamboo_grove(fb, env, w, &pal, 184, false);
    draw_bamboo_grove(fb, env, w, &pal, 185, true);

    // 5. Left-center mossy stone terrace, gnarled sakura/maple trees & 3-tier Shogun pagoda
    draw_shrine_terrace(fb, env, &pal, 185);
    draw_sakura_tree(fb, env, &pal, 190, 176, 0.82, 41);
    draw_pagoda(fb, env, &pal, 136, 176, lit);
    draw_sakura_tree(fb, env, &pal, 84, 178, 1.05, 19);

    // 6. Mossy shoreline embankment & carved stone `tōrō` shrine lanterns
    draw_stone_embankment(fb, env, 0.0, 184, water_y, &pal);
    draw_toro_lantern(fb, env, &pal, 54, 184, lit, 101);
    draw_toro_lantern(fb, env, &pal, 214, 184, lit, 207);
    draw_toro_lantern(fb, env, &pal, 266, 184, lit, 313);
    draw_toro_lantern(fb, env, &pal, 430, 184, lit, 419);

    // 7. Shallow Torii bay inlet & iconic weathered vermilion lakeside Torii gate
    draw_torii_cove_and_gate(fb, env, w, &pal, 344, water_y, lit);

    // 8. Shoreline reeds & whisper-thin lake mist right above the meniscus
    draw_shoreline_reeds(fb, env, 0.0, water_y, 67, pal.grass_lit);
    draw_mist_band(fb, env, water_y - 3, 5, 0.0, 0.13, pal.haze_tint);

    // 9. Signature full-width Kingdom mirror-water reflection
    draw_kingdom_water(fb, w, env, &pal, water_y, 0.0);

    // 10. Living pond accents: subtle golden koi & drifting `tōrō nagashi` water lanterns
    if !env.frozen {
        draw_koi_pond(fb, env, water_y);
        draw_floating_lanterns(fb, env, &pal, water_y, lit);
    }

    // 11. Drifting cherry blossom petals / autumn maple leaves / winter frost motes
    draw_drifting_petals(fb, w, env);

    // 12. Crisp full-res weather FX (rain + lake ripples, snow, fog, lightning, fireflies)
    draw_kingdom_weather_fx(fb, w, env, water_y, 0.0);
}

// ---------------------------------------------------------------------------
// Distant Graceful Volcanic Peak (Mt. Fuji-inspired silhouette)
// ---------------------------------------------------------------------------

fn draw_volcanic_peak(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    cx: i32,
    base_y: i32,
    peak_h: i32,
    half_w: i32,
) {
    let rock_shd = atmo(pal.far_mtn.scale(0.84), env, 0.48);
    let rock_lit = atmo(pal.far_mtn.scale(1.12), env, 0.44);
    let snow_lit = atmo(
        Rgb::hex(0xf2f4fa).lerp(Rgb::hex(0xffcfb0), env.twilight * 0.55),
        env,
        0.34,
    );
    let snow_shd = atmo(
        Rgb::hex(0x9fb4cf).lerp(Rgb::hex(0xc495a8), env.twilight * 0.45),
        env,
        0.42,
    );

    let peak_h_f = peak_h.max(1) as f32;
    let half_w_f = half_w.max(1) as f32;
    let base_snow_depth = 0.32 + env.snow_cover * 0.24;

    for dx in -half_w..=half_w {
        let x = cx + dx;
        if x < 0 || x >= fb.w as i32 {
            continue;
        }
        let u = (dx.abs() as f32 / half_w_f).clamp(0.0, 1.0);
        // Gentle flattened caldera crest transitioning smoothly into graceful concave flanks
        let profile = if u < 0.055 {
            1.0 - (u / 0.055) * 0.015
        } else {
            let t = (u - 0.055) / 0.945;
            (1.0 - t).powf(1.68) * 0.985
        };
        let top_y = (base_y as f32 - profile * peak_h_f).round() as i32;
        if top_y >= base_y {
            continue;
        }

        // Serrated volcanic snow gullies descending from the summit
        let gully = (dx as f32 * 0.19).sin() * 0.055 + (dx as f32 * 0.43 + 0.8).cos() * 0.028;
        let snow_limit = (base_snow_depth + gully).clamp(0.18, 0.68);
        let lit_side = dx >= -3;
        let rim = if lit_side { snow_lit } else { snow_shd };

        fb.set(x, top_y, rim);
        for y in (top_y + 1).max(0)..=base_y.min(fb.h as i32 - 1) {
            let drop_from_summit = ((y - (base_y - peak_h)) as f32 / peak_h_f).clamp(0.0, 1.0);
            let base_mist = ((y - top_y) as f32 / peak_h_f).clamp(0.0, 1.0);
            let col = if drop_from_summit < snow_limit {
                let edge_blend = ((drop_from_summit - (snow_limit - 0.05)) / 0.05).clamp(0.0, 1.0);
                let s_col = if lit_side { snow_lit } else { snow_shd };
                let r_col = if lit_side { rock_lit } else { rock_shd };
                s_col.lerp(r_col, edge_blend * 0.65)
            } else {
                let r_col = if lit_side { rock_lit } else { rock_shd };
                r_col.lerp(env.sky_horizon, base_mist * 0.42)
            };
            fb.set(x, y, col);
        }
    }
}

// ---------------------------------------------------------------------------
// Swaying Vertical Bamboo Groves (Back + Foreground Parallax Planes)
// ---------------------------------------------------------------------------

fn draw_bamboo_grove(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    w: &EffectiveWeather,
    pal: &KingdomPalette,
    ground_y: i32,
    near_layer: bool,
) {
    let haze = if near_layer { 0.08 } else { 0.28 };
    let stalk_dark = atmo(Rgb::hex(0x1e4033), env, haze);
    let stalk_mid = atmo(
        if near_layer {
            Rgb::hex(0x36694a)
        } else {
            Rgb::hex(0x285242)
        },
        env,
        haze,
    );
    let stalk_hi = atmo(Rgb::hex(0x5d8f62), env, haze);
    let node_ring = atmo(Rgb::hex(0x8bb07c), env, haze * 0.8);
    let leaf_dark = atmo(Rgb::hex(0x244c38), env, haze);
    let leaf_lit = atmo(Rgb::hex(0x4b7d54), env, haze);
    let frost_col = atmo(Rgb::hex(0xdce8f4), env, haze * 0.7);
    let wind_scale = 0.9 + (w.wind_kmh / 18.0).clamp(0.0, 2.2);

    // Grove clusters framing the left bank, mid-left shrine backdrop, and right bank
    let clusters: &[(i32, i32, u32)] = if near_layer {
        &[(2, 70, 14), (206, 236, 5), (402, 476, 15)]
    } else {
        &[(0, 92, 22), (186, 246, 12), (384, 478, 20)]
    };

    for (ci, &(x_min, x_max, count)) in clusters.iter().enumerate() {
        let span = (x_max - x_min).max(1) as f32;
        for i in 0..count {
            let seed = (ci as u32)
                .wrapping_mul(257)
                .wrapping_add(i.wrapping_mul(131))
                .wrapping_add(if near_layer { 911 } else { 409 });

            let frac_x = (i as f32 + hash01(seed) * 0.78) / count.max(1) as f32;
            let base_x = x_min + (frac_x * span).round() as i32;
            let height = if near_layer {
                68 + (hash_u32(seed.wrapping_add(1)) % 56) as i32
            } else {
                54 + (hash_u32(seed.wrapping_add(1)) % 48) as i32
            };
            let thickness = if near_layer && i.is_multiple_of(3) {
                3
            } else if near_layer {
                2
            } else {
                1
            };
            let lean = (hash01(seed.wrapping_add(2)) - 0.5) * 9.0;
            let phase = hash01(seed.wrapping_add(3)) * TAU;
            let freq = 1.05 + hash01(seed.wrapping_add(4)) * 0.55;
            let sway = (env.t * freq + phase).sin() * 2.1 * wind_scale;
            let seg_len = 9 + (hash_u32(seed.wrapping_add(5)) % 4) as i32;

            for dy in 0..height {
                let y = ground_y - dy;
                if y < 0 {
                    break;
                }
                let f = dy as f32 / height.max(1) as f32;
                let bend = f * f * (lean + sway);
                let sx = base_x + bend.round() as i32;
                let is_node = dy > 4 && dy.rem_euclid(seg_len) == 0;

                if is_node {
                    fb.rect(sx, y, thickness, 1, node_ring);
                    fb.rect(sx, y + 1, thickness, 1, stalk_dark);

                    // Delicate bamboo leaf sprigs sprouting from upper nodes
                    if f > 0.36 {
                        let node_seed = seed.wrapping_add((dy as u32).wrapping_mul(37));
                        let side = if hash01(node_seed) > 0.48 { 1 } else { -1 };
                        draw_bamboo_sprig(
                            fb,
                            sx + if side > 0 { thickness - 1 } else { 0 },
                            y,
                            side,
                            leaf_dark,
                            leaf_lit,
                            frost_col,
                            env.snow_cover,
                            node_seed,
                        );
                    }
                } else if thickness >= 3 {
                    fb.set(sx, y, stalk_dark);
                    fb.set(sx + 1, y, stalk_mid);
                    fb.set(sx + 2, y, stalk_hi);
                } else if thickness == 2 {
                    fb.set(sx, y, stalk_dark);
                    fb.set(sx + 1, y, stalk_hi);
                } else {
                    fb.set(sx, y, stalk_mid);
                }
            }

            // Crown tuft of slender drooping bamboo leaves at the top of each stalk
            let top_x = base_x + (lean + sway).round() as i32;
            let top_y = ground_y - height;
            draw_bamboo_sprig(
                fb,
                top_x,
                top_y + 2,
                -1,
                leaf_dark,
                leaf_lit,
                frost_col,
                env.snow_cover,
                seed.wrapping_add(73),
            );
            draw_bamboo_sprig(
                fb,
                top_x + thickness - 1,
                top_y + 1,
                1,
                leaf_dark,
                leaf_lit,
                frost_col,
                env.snow_cover,
                seed.wrapping_add(89),
            );
        }
    }

    // Ground bamboo undergrowth shadow along left and right edges
    let under = atmo(pal.mid_forest, env, 0.12);
    fb.rect(0, ground_y - 2, 74, 3, under);
    fb.rect(398, ground_y - 2, 82, 3, under);
}

#[allow(clippy::too_many_arguments)]
fn draw_bamboo_sprig(
    fb: &mut FrameBuf,
    ox: i32,
    oy: i32,
    dir: i32,
    dark: Rgb,
    lit: Rgb,
    frost: Rgb,
    snow_cover: f32,
    seed: u32,
) {
    let blades = 2 + (hash_u32(seed) % 2) as i32;
    for b in 0..blades {
        let bs = seed.wrapping_add((b as u32).wrapping_mul(29));
        let len = 4 + (hash_u32(bs) % 4) as i32;
        let lift = b * 2 - 1;
        for step in 1..=len {
            let droop = if step >= len - 1 { 1 } else { 0 };
            let px = ox + dir * step;
            let py = oy - lift + droop + (step / 3);
            let c = if step == 1 {
                dark
            } else if snow_cover > 0.30 && b == blades - 1 && step < len {
                lit.lerp(frost, (snow_cover * 0.72).clamp(0.0, 0.85))
            } else {
                lit
            };
            fb.set(px, py, c);
            if step == 2 && len >= 5 {
                fb.set(px, py + 1, dark);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Mossy Stone Shrine Terrace, Steps & Gnarled Sakura / Maple Trees
// ---------------------------------------------------------------------------

fn draw_shrine_terrace(fb: &mut FrameBuf, env: &SceneEnv, pal: &KingdomPalette, ground_y: i32) {
    let x0 = 72;
    let x1 = 204;
    let top_y = 176;
    let s_lit = pal.stone_lit.mul(env.ambient);
    let s_shd = pal.stone_shd.mul(env.ambient);
    let mortar = s_shd.scale(0.62);
    let moss = pal.moss.mul(env.ambient);
    let snow = Rgb::hex(0xdce8f4).mul(env.ambient);

    // Dressed stone retaining terrace supporting the pagoda
    for y in top_y..=ground_y {
        let row = (y - top_y) / 3;
        let in_row = (y - top_y).rem_euclid(3);
        let row_off: i32 = if row.rem_euclid(2) == 0 { 0 } else { 5 };
        for x in x0..=x1 {
            let bx = (x + row_off).rem_euclid(10);
            let bid = (x + row_off).div_euclid(10);
            let n = hash01((bid as u32).wrapping_mul(61) ^ (row as u32).wrapping_mul(109));
            let col = if y == top_y {
                if env.snow_cover > 0.22 {
                    s_lit.lerp(snow, (env.snow_cover * 0.82).clamp(0.0, 0.9))
                } else if n > 0.58 {
                    moss
                } else {
                    s_lit.scale(1.08)
                }
            } else if in_row == 0 || bx == 0 {
                mortar
            } else if y <= top_y + 2 && n > 0.65 {
                moss
            } else {
                s_shd.lerp(s_lit, 0.30 + n * 0.42)
            };
            fb.set(x, y, col);
        }
    }

    // Weathered stone steps descending on the right flank of the terrace
    for step in 0..4 {
        let sx = 186 + step * 4;
        let sy = top_y + step * 2 + 1;
        let sw = 18 - step * 3;
        fb.rect(sx, sy, sw, 2, s_lit.scale(0.95));
        fb.rect(sx, sy + 2, sw, 1, mortar);
        if env.snow_cover > 0.25 {
            fb.rect_blend(sx, sy, sw, 1, snow, env.snow_cover * 0.65);
        }
    }

    // Low vermilion-and-ebony shrine balustrade (`tamagaki`) along terrace edge
    let rail_red = Rgb::hex(0xa82e24).mul(env.ambient);
    let rail_dark = Rgb::hex(0x2b1e20).mul(env.ambient);
    for &(rx0, rx1) in &[(74, 106), (166, 184)] {
        fb.rect(rx0, top_y - 5, rx1 - rx0 + 1, 1, rail_red);
        fb.rect(rx0, top_y - 3, rx1 - rx0 + 1, 1, rail_dark);
        let mut px = rx0;
        while px <= rx1 {
            fb.rect(px, top_y - 6, 2, 6, rail_dark);
            fb.set(px, top_y - 6, rail_red);
            px += 8;
        }
    }
}

fn draw_sakura_tree(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    base_x: i32,
    base_y: i32,
    scale: f32,
    seed: u32,
) {
    let bark = pal.trunk.mul(env.ambient);
    let bark_hi = pal.trunk.scale(1.45).mul(env.ambient);
    let snow = Rgb::hex(0xe2edf8).mul(env.ambient);

    // Sakura blossom & autumn crimson palette shifting gracefully with winter snow cover
    let s = (env.snow_cover * 0.72).clamp(0.0, 0.85);
    let bloom_shd = Rgb::hex(0x7c364d).mul(env.ambient).lerp(snow.scale(0.76), s);
    let bloom_mid = Rgb::hex(0xd17492).mul(env.ambient).lerp(snow.scale(0.92), s);
    let bloom_hi = Rgb::hex(0xf7bfd1).mul(env.ambient).lerp(snow, s);
    let maple_acc = Rgb::hex(0xc44138).mul(env.ambient).lerp(snow.scale(0.88), s);

    let trunk_h = (34.0 * scale).round() as i32;
    let lean_dir = if seed.is_multiple_of(2) { -1 } else { 1 };

    // Gnarled curving trunk with root flare
    fb.rect(base_x - 3, base_y - 2, 7, 3, bark);
    for dy in 0..trunk_h {
        let f = dy as f32 / trunk_h.max(1) as f32;
        let curve = ((f * 2.4).sin() * 3.5 * lean_dir as f32).round() as i32;
        let tw = ((4.2 - f * 1.8) * scale).round().max(2.0) as i32;
        let tx = base_x + curve - tw / 2;
        let ty = base_y - dy;
        fb.rect(tx, ty, tw, 1, bark);
        fb.set(tx + tw - 1, ty, bark_hi);
    }

    let crown_x = base_x + (2.5 * lean_dir as f32).round() as i32;
    let crown_y = base_y - trunk_h;

    // Spreading organic boughs
    let branches: [(i32, i32, i32, i32); 4] = [
        (-16, -12, 13, 8),
        (16, -10, 14, 8),
        (-4, -20, 15, 9),
        (22 * lean_dir, -2, 11, 7),
    ];

    for (bi, &(bx_off, by_off, _, _)) in branches.iter().enumerate() {
        let ex = crown_x + (bx_off as f32 * scale).round() as i32;
        let ey = crown_y + (by_off as f32 * scale).round() as i32;
        fb.line(crown_x, crown_y + 4, ex, ey, bark, 1.0);
        fb.line(crown_x + 1, crown_y + 4, ex + 1, ey, bark_hi, 0.7);
        if bi == 0 {
            fb.line(crown_x, crown_y + 5, ex, ey + 1, bark, 1.0);
        }
    }

    // Painterly layered blossom clusters
    for (bi, &(bx_off, by_off, rx_base, ry_base)) in branches.iter().enumerate() {
        let cx = crown_x + (bx_off as f32 * scale).round() as i32;
        let cy = crown_y + (by_off as f32 * scale).round() as i32;
        let rx = (rx_base as f32 * scale).round().max(5.0) as i32;
        let ry = (ry_base as f32 * scale).round().max(4.0) as i32;
        let cseed = seed.wrapping_mul(73).wrapping_add((bi as u32).wrapping_mul(41));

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
                    (px as u32).wrapping_mul(37) ^ (py as u32).wrapping_mul(97) ^ cseed,
                );
                if d2 > 0.68 && n < 0.44 {
                    continue; // airy dappled blossom rim
                }
                let col = if ny < -0.28 && n > 0.36 {
                    bloom_hi
                } else if ny > 0.32 && n < 0.35 {
                    bloom_shd
                } else if n > 0.84 {
                    maple_acc
                } else if ny < 0.12 {
                    bloom_mid
                } else {
                    bloom_shd.lerp(bloom_mid, 0.55)
                };
                fb.set(px, py, col);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 3-Tiered Wooden Japanese Pagoda / Shogun Shrine
// ---------------------------------------------------------------------------

fn draw_pagoda(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    cx: i32,
    base_y: i32,
    lit: bool,
) {
    let wood_dark = Rgb::hex(0x281f22).mul(env.ambient);
    let wood_mid = Rgb::hex(0x473332).mul(env.ambient);
    let vermilion = Rgb::hex(0xb83528).mul(env.ambient);
    let vermilion_shd = Rgb::hex(0x751f1b).mul(env.ambient);
    let plaster = Rgb::hex(0xd6ccba).mul(env.ambient);
    let plaster_shd = Rgb::hex(0xa89f92).mul(env.ambient);
    let tile_dark = Rgb::hex(0x242c3b).mul(env.ambient);
    let tile_mid = Rgb::hex(0x374357).mul(env.ambient);
    let tile_hi = Rgb::hex(0x5b6c85).mul(env.ambient);
    let bronze = Rgb::hex(0x8a7d5c).mul(env.ambient);
    let bronze_hi = Rgb::hex(0xc9b47a).mul(env.ambient);
    let snow = Rgb::hex(0xe2edf8).mul(env.ambient);

    // Warm shoji paper glow colors
    let shoji_day = Rgb::hex(0xd9ccb2).mul(env.ambient);
    let shoji_glow = Rgb::hex(0xffcb74).lerp(pal.flame_core, 0.35);

    // Carved stone foundation plinth
    fb.rect(cx - 27, base_y - 4, 54, 4, pal.stone_shd.mul(env.ambient));
    fb.rect(cx - 26, base_y - 4, 52, 1, pal.stone_lit.mul(env.ambient));

    // Three stacked pagoda stories: (body_w, body_h, eave_half_w, roof_h, shoji_panels)
    let tiers: [(i32, i32, i32, i32, i32); 3] = [
        (42, 18, 34, 8, 3),
        (32, 14, 27, 7, 2),
        (22, 12, 21, 7, 1),
    ];

    let mut cur_y = base_y - 4;
    let mut lantern_anchors: [(i32, i32, u32); 4] = [(0, 0, 0); 4];
    let mut anchor_idx = 0usize;

    for (ti, &(body_w, body_h, eave_hw, roof_h, panels)) in tiers.iter().enumerate() {
        let left = cx - body_w / 2;
        let top = cur_y - body_h;

        // Upper story wrap-around wooden balcony railing
        if ti > 0 {
            let rail_w = body_w + 8;
            let rl = cx - rail_w / 2;
            fb.rect(rl, cur_y - 4, rail_w, 1, vermilion);
            fb.rect(rl, cur_y - 2, rail_w, 2, wood_dark);
            let mut rx = rl;
            while rx < rl + rail_w {
                fb.rect(rx, cur_y - 5, 1, 5, vermilion_shd);
                rx += 5;
            }
        }

        // Plaster walls & deep eaves shadow under the roof above
        fb.rect(left, top, body_w, body_h, plaster);
        fb.rect(left, top, body_w, 3, plaster_shd);
        fb.rect(left, top, 3, body_h, plaster_shd);

        // Vermilion corner pillars & structural timber beams
        fb.rect(left, top, 2, body_h, vermilion);
        fb.rect(left + body_w - 2, top, 2, body_h, vermilion_shd);
        fb.rect(left, cur_y - 2, body_w, 2, wood_dark);
        fb.rect(left - 1, top, body_w + 2, 2, wood_mid);

        // Shoji paper lattice windows (`kumiko`) with warm golden glow
        let win_w = 7;
        let win_h = (body_h - 6).clamp(6, 10);
        let win_y = top + 4;
        let total_span = panels * win_w + (panels - 1) * 4;
        let start_wx = cx - total_span / 2;

        for p in 0..panels {
            let wx = start_wx + p * (win_w + 4);
            let wcx = wx + win_w / 2;
            let wcy = win_y + win_h / 2;
            if lit {
                let flick = 0.92 + 0.08 * (env.t * 3.1 + (ti as f32) * 1.7 + p as f32).sin();
                draw_glow_halo(fb, wcx, wcy, 15, pal.flame_outer, 0.22 * flick);
                draw_glow_halo(fb, wcx, wcy, 7, pal.flame_core, 0.34 * flick);
                fb.rect(wx, win_y, win_w, win_h, shoji_glow);
            } else {
                fb.rect(wx, win_y, win_w, win_h, shoji_day);
            }
            // Crisp dark wooden shoji frame & interior lattice muntins
            fb.rect(wx - 1, win_y - 1, win_w + 2, 1, wood_dark);
            fb.rect(wx - 1, win_y + win_h, win_w + 2, 1, wood_dark);
            fb.rect(wx - 1, win_y, 1, win_h, wood_dark);
            fb.rect(wx + win_w, win_y, 1, win_h, wood_dark);
            fb.rect(wx + win_w / 2, win_y, 1, win_h, wood_mid);
            fb.rect(wx, win_y + win_h / 2, win_w, 1, wood_mid);
        }

        // Sweeping upturned dark-tiled roof (`kawara`)
        let roof_base_y = top;
        let roof_top_y = roof_base_y - roof_h;
        let top_hw = (body_w / 2 - if ti == 2 { 5 } else { 2 }).max(3);

        // Wooden bracket soffit under the eaves
        fb.rect(
            cx - eave_hw + 4,
            roof_base_y + 1,
            (eave_hw - 4) * 2,
            2,
            wood_dark,
        );

        for dy in 0..=roof_h {
            let f = dy as f32 / roof_h.max(1) as f32; // 0 = ridge, 1 = eave
            let hw = (top_hw as f32 + (eave_hw - top_hw) as f32 * f.powf(0.85)).round() as i32;
            let row_y = roof_top_y + dy;

            for dx in -hw..=hw {
                // Upturned curved roof corners near the outer eave tips
                let edge_frac = ((dx.abs() as f32 / eave_hw.max(1) as f32) - 0.62).max(0.0) / 0.38;
                let upturn = (edge_frac * edge_frac * 3.2 * f).round() as i32;
                let py = row_y - upturn;
                let px = cx + dx;

                let is_rib = dx.rem_euclid(3) == 0;
                let col = if dy == 0 {
                    tile_hi
                } else if dy == 1 && env.snow_cover > 0.20 {
                    tile_hi.lerp(snow, (env.snow_cover * 0.88).clamp(0.0, 0.94))
                } else if dy == 2 && env.snow_cover > 0.45 && !is_rib {
                    tile_mid.lerp(snow, (env.snow_cover * 0.55).clamp(0.0, 0.7))
                } else if dy == roof_h {
                    tile_dark
                } else if dx > 0 && is_rib {
                    tile_hi
                } else if is_rib {
                    tile_dark
                } else {
                    tile_mid
                };
                fb.set(px, py, col);
            }
        }

        // Save hanging red paper lantern anchors beneath Tier 0 & Tier 1 outer eaves
        if ti < 2 && anchor_idx + 1 < lantern_anchors.len() {
            let lx_off = eave_hw - 4;
            let base_seed = (ti as u32).wrapping_mul(17);
            lantern_anchors[anchor_idx] = (cx - lx_off, roof_base_y + 1, base_seed.wrapping_add(5));
            lantern_anchors[anchor_idx + 1] =
                (cx + lx_off, roof_base_y + 1, base_seed.wrapping_add(11));
            anchor_idx += 2;
        }

        cur_y = roof_top_y;
    }

    // Ornate bronze `sōrin` spire finial crowning the top ridge
    let spire_base = cur_y;
    fb.rect(cx - 2, spire_base - 2, 5, 2, bronze);
    fb.rect(cx, spire_base - 17, 1, 15, bronze_hi);
    for ring in 0..4 {
        let ry = spire_base - 5 - ring * 3;
        fb.rect(cx - 1, ry, 3, 1, bronze_hi);
    }
    fb.set(cx, spire_base - 18, Rgb::hex(0xf2d994).mul(env.ambient));

    // Gently swaying red paper lanterns (`chōchin`) hanging from pagoda eaves
    for &(ax, ay, seed) in &lantern_anchors[..anchor_idx] {
        draw_hanging_paper_lantern(fb, env, pal, ax, ay, lit, seed);
    }
}

fn draw_hanging_paper_lantern(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    ax: i32,
    ay: i32,
    lit: bool,
    seed: u32,
) {
    let phase = hash01(seed) * TAU;
    let sway = ((env.t * 1.85 + phase).sin() * 1.05).round() as i32;
    let lx = ax + sway;
    let ly = ay + 4;
    let cord = Rgb::hex(0x211b1e).mul(env.ambient);

    fb.line(ax, ay, lx, ly - 2, cord, 0.95);
    fb.rect(lx - 1, ly - 2, 3, 1, cord);
    fb.rect(lx - 1, ly + 2, 3, 1, cord);

    if lit {
        let flick = 0.88 + 0.12 * (env.t * 5.8 + phase).sin();
        draw_glow_halo(fb, lx, ly, 16, Rgb::hex(0xf04e30), 0.24 * flick);
        draw_glow_halo(fb, lx, ly, 7, pal.flame_core, 0.38 * flick);
        fb.rect(lx - 1, ly - 1, 3, 3, Rgb::hex(0xe84830));
        fb.set(lx, ly, pal.flame_core);
    } else {
        fb.rect(lx - 1, ly - 1, 3, 3, Rgb::hex(0xa82e26).mul(env.ambient));
        fb.set(lx, ly, Rgb::hex(0xd45a46).mul(env.ambient));
    }
}

// ---------------------------------------------------------------------------
// Mossy Carved Stone `Tōrō` Shrine Lanterns
// ---------------------------------------------------------------------------

fn draw_toro_lantern(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    x: i32,
    ground_y: i32,
    lit: bool,
    seed: u32,
) {
    let s_lit = pal.stone_lit.mul(env.ambient);
    let s_shd = pal.stone_shd.mul(env.ambient);
    let moss = pal.moss.mul(env.ambient);
    let snow = Rgb::hex(0xe2edf8).mul(env.ambient);

    // Stepped granite pedestal & tapered pillar
    fb.rect(x - 3, ground_y - 2, 7, 2, s_shd);
    fb.rect(x - 2, ground_y - 3, 5, 1, s_lit);
    fb.rect(x - 1, ground_y - 10, 3, 7, s_shd);
    fb.rect(x, ground_y - 10, 1, 7, s_lit);
    // Flared firebox platform (`chūdai`)
    fb.rect(x - 3, ground_y - 12, 7, 2, s_lit);
    fb.rect(x - 2, ground_y - 11, 5, 1, s_shd);

    // Firebox (`hibukuro`) frame & warm flickering flame
    let fire_y = ground_y - 13;
    fb.rect(x - 2, fire_y - 3, 5, 4, Rgb::hex(0x1f1d24).mul(env.ambient));
    fb.rect(x - 2, fire_y - 3, 1, 4, s_shd);
    fb.rect(x + 2, fire_y - 3, 1, 4, s_lit);

    if lit {
        draw_flicker_flame(
            fb,
            x,
            fire_y,
            env.t,
            seed,
            1,
            pal.flame_core,
            pal.flame_outer,
            0.78,
        );
    } else {
        // Subtle warm candle core visible even in overcast daytime
        fb.set(x, fire_y - 1, pal.flame_outer.mul(env.ambient).scale(1.1));
    }

    // Sweeping mossy pagoda cap (`kasa`) + lotus finial (`hōju`)
    let cap_y = fire_y - 4;
    fb.rect(x - 4, cap_y, 9, 1, s_shd);
    fb.rect(x - 3, cap_y - 1, 7, 1, s_lit);
    fb.rect(x - 2, cap_y - 2, 5, 1, if env.snow_cover > 0.22 { snow } else { moss });
    fb.set(x - 4, cap_y - 1, s_lit);
    fb.set(x + 4, cap_y - 1, s_lit);
    fb.rect(x, cap_y - 4, 1, 2, s_lit);
}

// ---------------------------------------------------------------------------
// Shallow Torii Bay Inlet & Hero Vermilion Lakeside Torii Gate
// ---------------------------------------------------------------------------

fn draw_torii_cove_and_gate(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    w: &EffectiveWeather,
    pal: &KingdomPalette,
    cx: i32,
    water_y: i32,
    lit: bool,
) {
    // 1. Carve a serene shallow shoreline inlet so the Torii rises directly from the water
    let cove_l = cx - 52;
    let cove_r = cx + 52;
    let shallow_top = water_y - 5;
    let cove_water = pal
        .water_tint
        .mul(env.ambient)
        .lerp(env.sky_horizon, 0.30);
    let cove_edge = pal.stone_shd.mul(env.ambient);
    let cove_moss = pal.moss.mul(env.ambient);

    for x in cove_l..=cove_r {
        let edge_dist = (x - cove_l).min(cove_r - x);
        let recess = (edge_dist / 3).min(4);
        let bank_y = water_y - 1 - recess;
        // Soft recessed mossy stone shoreline shelf
        fb.rect(x, 184, 1, (bank_y - 184).max(0), cove_edge);
        if bank_y >= 185 {
            fb.set(x, 184, cove_moss);
            fb.set(x, 185, cove_moss.scale(0.8));
        }
        // Calm shallow bay water behind the Torii plinths
        for y in bank_y.max(shallow_top)..water_y {
            let shimmer =
                if y == water_y - 2 && (x + (env.t * 4.0).round() as i32).rem_euclid(17) == 0 {
                    0.22
                } else {
                    0.0
                };
            fb.set(x, y, cove_water.lerp(env.sky_horizon, shimmer));
        }
    }

    // Small stepped stone boat-landing stairs on the left edge of the Torii cove
    let step_lit = pal.stone_lit.mul(env.ambient);
    for s in 0..3 {
        fb.rect(cove_l - 8 + s * 3, 185 + s * 2, 10 - s * 2, 2, step_lit);
    }

    // 2. Hero Weathered Vermilion Torii Gate (Myōjin style)
    let red_hi = Rgb::hex(0xd6432f).mul(env.ambient);
    let red_mid = Rgb::hex(0xa82a20).mul(env.ambient);
    let red_shd = Rgb::hex(0x631614).mul(env.ambient);
    let black_lacq = Rgb::hex(0x1f1d24).mul(env.ambient);
    let black_hi = Rgb::hex(0x414454).mul(env.ambient);
    let gold = Rgb::hex(0xdcb45c).mul(env.ambient);
    let stone_plinth = pal.stone_shd.mul(env.ambient);
    let stone_hi = pal.stone_lit.mul(env.ambient);
    let moss = pal.moss.mul(env.ambient);
    let snow = Rgb::hex(0xe4effa).mul(env.ambient);

    let pillar_top_y = 126;
    let pillar_bot_y = water_y - 1;
    let half_span = 24;

    // Twin slightly inward-leaning weathered vermilion pillars (`hashira`)
    for &side in &[-1i32, 1i32] {
        let base_px = cx + side * half_span;

        // Mossy submerged stone plinth (`kamebara`) & black lacquered base shoe (`nemaki`)
        fb.rect(base_px - 5, pillar_bot_y - 3, 10, 4, stone_plinth);
        fb.rect(base_px - 4, pillar_bot_y - 4, 8, 1, stone_hi);
        fb.rect(base_px - 4, pillar_bot_y - 3, 3, 2, moss);
        fb.rect(base_px - 4, pillar_bot_y - 11, 8, 7, black_lacq);
        fb.rect(base_px + 2, pillar_bot_y - 11, 1, 7, black_hi);
        // Subtle foam meniscus hugging the plinth in the shallow water
        fb.rect_blend(
            base_px - 6,
            pillar_bot_y,
            12,
            1,
            env.sky_horizon.lerp(Rgb::hex(0xe8f4ff), 0.45),
            0.48,
        );

        // Tapered vermilion column (`6px` wide) with weathered wood grain & cylindrical shading
        let col_h = (pillar_bot_y - 11 - pillar_top_y).max(1);
        for dy in 0..col_h {
            let y = pillar_top_y + dy;
            let f = dy as f32 / col_h as f32;
            // Subtle authentic inward lean toward top
            let lean = ((1.0 - f) * 1.4 * (-side as f32)).round() as i32;
            let px = base_px + lean - 3;
            let grain = hash01((y as u32).wrapping_mul(43).wrapping_add(if side < 0 { 11 } else { 29 }));
            let mid_c = if grain > 0.78 { red_mid.scale(0.88) } else { red_mid };

            fb.set(px, y, red_shd);
            fb.set(px + 1, y, mid_c);
            fb.set(px + 2, y, red_hi);
            fb.set(px + 3, y, red_hi.scale(1.06));
            fb.set(px + 4, y, mid_c);
            fb.set(px + 5, y, red_shd);

            // Moss specks climbing up from the lacquered base collar
            if f > 0.85 && grain > 0.62 {
                fb.set(px + 1, y, moss);
            }
        }
        // Dark collar ring (`daiwa`) at the top of each pillar
        fb.rect(base_px - side - 4, pillar_top_y, 8, 2, black_lacq);
    }

    // Lower horizontal tie-beam (`nuki`) piercing both pillars with wooden wedges (`kusabi`)
    let nuki_y = 136;
    let nuki_hw = 36;
    fb.rect(cx - nuki_hw, nuki_y, nuki_hw * 2, 5, red_mid);
    fb.rect(cx - nuki_hw, nuki_y, nuki_hw * 2, 1, red_hi);
    fb.rect(cx - nuki_hw, nuki_y + 4, nuki_hw * 2, 1, red_shd);
    for &side in &[-1i32, 1i32] {
        let wx = cx + side * (half_span - 1);
        fb.rect(wx - 4, nuki_y - 1, 8, 1, black_lacq);
        fb.rect(wx - 4, nuki_y + 5, 8, 1, black_lacq);
    }

    // Central ornate shrine plaque (`gakuzuka`) between `nuki` and `kasagi`
    let plaque_y = 127;
    fb.rect(cx - 4, plaque_y, 9, 9, black_lacq);
    fb.rect(cx - 3, plaque_y + 1, 7, 7, Rgb::hex(0x141218).mul(env.ambient));
    // Gold border & delicate vertical calligraphy strokes
    fb.rect(cx - 4, plaque_y, 9, 1, gold);
    fb.rect(cx - 4, plaque_y + 8, 9, 1, gold);
    fb.set(cx, plaque_y + 2, gold);
    fb.rect(cx - 1, plaque_y + 4, 3, 1, gold);
    fb.set(cx, plaque_y + 6, gold);

    // Sweeping curved upper lintel (`shimaki` vermilion under-beam + `kasagi` dark upturned cap)
    let kasagi_hw: i32 = 43;
    let kasagi_base_y = 123;
    for dx in -kasagi_hw..=kasagi_hw {
        let u = dx.abs() as f32 / kasagi_hw as f32;
        let curve = ((u - 0.28).max(0.0) / 0.72).powi(2) * 5.2;
        let lift = curve.round() as i32;
        let x = cx + dx;
        let y_top = kasagi_base_y - lift;

        // Black lacquered `kasagi` sweeping cap (3px thick)
        fb.set(x, y_top, black_hi);
        fb.set(x, y_top + 1, black_lacq);
        fb.set(x, y_top + 2, black_lacq);

        // Snow blanket resting along the upturned `kasagi` eaves when wintry
        if env.snow_cover > 0.20 && dx.abs() <= kasagi_hw - 2 {
            let s_col = black_hi.lerp(snow, (env.snow_cover * 0.88).clamp(0.0, 0.95));
            fb.set(x, y_top - 1, s_col);
            fb.set(x, y_top, s_col.scale(0.92));
        }

        // Vermilion `shimaki` under-lintel (slightly narrower than the dark cap)
        if dx.abs() <= kasagi_hw - 3 {
            fb.set(x, y_top + 3, red_hi);
            fb.set(x, y_top + 4, red_mid);
            fb.set(x, y_top + 5, red_shd);
        }
    }

    // Sacred braided straw rope (`shimenawa`) draped beneath the `nuki` crossbeam
    let rope_lit = Rgb::hex(0xc9a86a).mul(env.ambient);
    let rope_shd = Rgb::hex(0x7d6238).mul(env.ambient);
    let rope_span = half_span - 4;
    for dx in -rope_span..=rope_span {
        let u = dx as f32 / rope_span as f32;
        let sag = ((1.0 - u * u) * 3.8).round() as i32;
        let rx = cx + dx;
        let ry = nuki_y + 5 + sag;
        let twist = dx.rem_euclid(3) == 0;
        fb.set(rx, ry, if twist { rope_shd } else { rope_lit });
        fb.set(rx, ry + 1, rope_shd);
    }

    // 3 fluttering white paper `shide` zig-zag streamers hanging from the `shimenawa`
    let paper_hi = Rgb::hex(0xf4f1e8)
        .mul(env.ambient)
        .lerp(env.sky_horizon, 0.14);
    let paper_shd = Rgb::hex(0xb8b8c4).mul(env.ambient);
    let wind_speed = 2.4 + (w.wind_kmh / 12.0).clamp(0.0, 3.0);
    let wind_amp = 1.1 + (w.wind_kmh / 18.0).clamp(0.0, 1.8);

    for (si, &offset_x) in [-11i32, 0i32, 11i32].iter().enumerate() {
        let u = offset_x as f32 / rope_span as f32;
        let sag = ((1.0 - u * u) * 3.8).round() as i32;
        let ax = cx + offset_x;
        let ay = nuki_y + 7 + sag;
        let phase = si as f32 * 1.45;
        let gust = (env.t * wind_speed + phase).sin() * wind_amp;

        // 4-fold classic lightning-bolt `shide` silhouette
        for fold in 0..4u32 {
            let f = (fold as f32 + 0.5) / 4.0;
            let zig = if fold.is_multiple_of(2) { -1 } else { 1 };
            let sway = (gust * f * f).round() as i32;
            let fx = ax + zig + sway;
            let fy = ay + (fold as i32) * 2;
            fb.set(fx, fy, paper_hi);
            fb.set(fx + 1, fy, paper_hi);
            fb.set(fx, fy + 1, paper_shd);
        }
    }

    // Two swaying vermilion shrine lanterns hanging from the outer `nuki` wingtips
    draw_hanging_paper_lantern(fb, env, pal, cx - nuki_hw + 3, nuki_y + 5, lit, 503);
    draw_hanging_paper_lantern(fb, env, pal, cx + nuki_hw - 4, nuki_y + 5, lit, 509);
}

// ---------------------------------------------------------------------------
// Subtle Underwater Golden Koi & Expanding Pond Ripples
// ---------------------------------------------------------------------------

fn draw_koi_pond(fb: &mut FrameBuf, env: &SceneEnv, water_y: i32) {
    // 3 koi swimming along serene elliptical orbits beneath the calm foreground surface
    let koi_specs: [(f32, f32, f32, f32, f32, f32, Rgb); 3] = [
        (164.0, (water_y + 30) as f32, 34.0, 7.5, 0.24, 0.4, Rgb::hex(0xf2a83b)),
        (238.0, (water_y + 44) as f32, 42.0, 9.0, -0.19, 2.3, Rgb::hex(0xe85a38)),
        (112.0, (water_y + 50) as f32, 26.0, 6.5, 0.29, 4.1, Rgb::hex(0xf0e9dc)),
    ];

    // Keep underwater koi softly dimmed by ambient + gentle pond-water depth absorption
    let pond_light = env.ambient.lerp(Rgb(0.45, 0.48, 0.55), 0.18);
    let ripple_col = env.sky_horizon.lerp(Rgb::hex(0xdceeff), 0.35);

    for (ki, &(ox, oy, rx, ry, speed, phase, base_col)) in koi_specs.iter().enumerate() {
        let ang = env.t * speed + phase;
        let x = ox + ang.cos() * rx;
        let y = oy + ang.sin() * ry;
        let vx = -ang.sin() * rx * speed;
        let vy = ang.cos() * ry * speed;
        let len = (vx * vx + vy * vy).sqrt().max(0.001);
        let dx = vx / len;
        let dy = vy / len;

        let col = base_col.mul(pond_light);
        let tail_wiggle = (env.t * 5.2 + ki as f32 * 2.1).sin() * 1.1;

        // Soft 5-segment tapered underwater fish silhouette
        for seg in 0..5 {
            let back = seg as f32 * 1.45;
            let wig = if seg >= 3 { tail_wiggle * (seg - 2) as f32 * 0.45 } else { 0.0 };
            let px = (x - dx * back - dy * wig).round() as i32;
            let py = (y - dy * back + dx * wig).round() as i32;
            let a = match seg {
                0 => 0.48,
                1 => 0.54,
                2 => 0.46,
                3 => 0.34,
                _ => 0.24,
            };
            fb.blend(px, py, col, a);
            if seg == 1 {
                fb.blend(px, py + 1, col.scale(0.82), a * 0.65);
            }
        }

        // Delicate periodic surface ring ripple trailing near the turning koi
        let rip_cycle = (env.t * 0.38 + ki as f32 * 0.37).fract();
        if rip_cycle < 0.72 {
            let r_prog = rip_cycle / 0.72;
            let r_rad = (2.0 + r_prog * 7.5).round() as i32;
            let r_alpha = (1.0 - r_prog) * 0.22;
            let rcx = x.round() as i32;
            let rcy = y.round() as i32;
            fb.blend(rcx - r_rad, rcy, ripple_col, r_alpha);
            fb.blend(rcx + r_rad, rcy, ripple_col, r_alpha);
            if r_rad >= 3 {
                fb.blend(rcx - r_rad / 2, rcy - 1, ripple_col, r_alpha * 0.6);
                fb.blend(rcx + r_rad / 2, rcy - 1, ripple_col, r_alpha * 0.6);
                fb.blend(rcx - r_rad / 2, rcy + 1, ripple_col, r_alpha * 0.6);
                fb.blend(rcx + r_rad / 2, rcy + 1, ripple_col, r_alpha * 0.6);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Drifting Paper Floating Lanterns (`Tōrō Nagashi`)
// ---------------------------------------------------------------------------

fn draw_floating_lanterns(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    water_y: i32,
    lit: bool,
) {
    let w_f = fb.w as f32;
    let wrap = w_f + 48.0;
    let wood = Rgb::hex(0x2c1e1c).mul(env.ambient);
    let rim_red = Rgb::hex(0xb83428).mul(env.ambient);
    let paper_day = Rgb::hex(0xe8dec8).mul(env.ambient);
    let paper_lit = Rgb::hex(0xffe09a).lerp(pal.flame_core, 0.35);

    // 4 serene floating paper lanterns drifting across the mirror lake near the Torii
    let lanterns: [(f32, i32, f32, u32); 4] = [
        (292.0, water_y + 11, 2.4, 701),
        (372.0, water_y + 18, 1.9, 709),
        (224.0, water_y + 24, 2.8, 719),
        (418.0, water_y + 14, 2.1, 727),
    ];

    for &(start_x, base_y, speed, seed) in &lanterns {
        let phase = hash01(seed) * TAU;
        let lx = ((start_x + env.t * speed).rem_euclid(wrap)).round() as i32 - 24;
        let bob = ((env.t * 1.15 + phase).sin() * 0.6).round() as i32;
        let ly = base_y + bob;

        // Warm water reflection streak & halo directly beneath the lantern
        if lit {
            let flick = 0.88 + 0.12 * (env.t * 5.2 + phase).sin();
            draw_glow_halo(fb, lx, ly - 1, 14, pal.flame_outer, 0.22 * flick);
            draw_glow_halo(fb, lx, ly - 1, 6, pal.flame_core, 0.36 * flick);
            for dy in 2..=8 {
                let rip = ((env.t * 2.6 + dy as f32 * 0.9 + phase).sin() * 1.1).round() as i32;
                let a = (1.0 - dy as f32 / 9.0) * 0.42 * flick;
                fb.add_blend(lx - 1 + rip, ly + dy, pal.flame_outer, a * 0.7);
                fb.add_blend(lx + rip, ly + dy, pal.flame_core, a);
                fb.add_blend(lx + 1 + rip, ly + dy, pal.flame_outer, a * 0.7);
            }
        }

        // Small wooden floating tray & paper cube lantern
        fb.rect(lx - 3, ly, 7, 1, wood);
        fb.rect(lx - 2, ly + 1, 5, 1, wood.scale(0.75));
        fb.rect(lx - 2, ly - 3, 5, 3, if lit { paper_lit } else { paper_day });
        fb.rect(lx - 2, ly - 4, 5, 1, rim_red);
        if lit {
            fb.set(lx, ly - 2, pal.flame_core);
        }
    }
}

// ---------------------------------------------------------------------------
// Drifting Sakura Petals / Crimson Maple Leaves / Frost Flakes
// ---------------------------------------------------------------------------

fn draw_drifting_petals(fb: &mut FrameBuf, w: &EffectiveWeather, env: &SceneEnv) {
    let w_f = fb.w as f32;
    let h_f = fb.h as f32;
    let wrap_x = w_f + 32.0;
    let wrap_y = h_f + 24.0;
    let wind_x = 12.0 + (w.wind_kmh * 0.65).clamp(0.0, 26.0);
    let winter = env.snow_cover > 0.35;

    // Gentle ambient lighting with soft twilight sheen so petals remain visible at dusk/moonlight
    let petal_light = env.ambient.lerp(Rgb(0.55, 0.50, 0.58), 0.16);
    let sakura_a = Rgb::hex(0xf7bfd1).mul(petal_light);
    let sakura_b = Rgb::hex(0xe88ca8).mul(petal_light);
    let sakura_hi = Rgb::hex(0xffe0ec).mul(petal_light);
    let maple_red = Rgb::hex(0xd44638).mul(petal_light);
    let frost_a = Rgb::hex(0xe0eefb).mul(petal_light);
    let frost_b = Rgb::hex(0xf2d0de).mul(petal_light);

    let count = if winter { 28u32 } else { 42u32 };

    for i in 0..count {
        let s = i.wrapping_mul(163).wrapping_add(47);
        let fg = i.is_multiple_of(3);
        let phase = hash01(s) * TAU;
        let speed_mul = 0.72 + hash01(s.wrapping_add(1)) * 0.62;
        let fall_speed = (if fg { 14.5 } else { 9.5 }) * speed_mul;
        let drift_speed = wind_x * (if fg { 1.05 } else { 0.68 }) * speed_mul;

        let flutter_x = (env.t * (1.7 + hash01(s.wrapping_add(2)) * 1.2) + phase).sin()
            * if fg { 9.0 } else { 5.0 };
        let flutter_y = (env.t * 2.3 + phase * 1.4).cos() * 2.4;

        let px = ((hash01(s.wrapping_add(3)) * wrap_x + env.t * drift_speed + flutter_x)
            .rem_euclid(wrap_x))
        .round() as i32
            - 16;
        let py = ((hash01(s.wrapping_add(4)) * wrap_y + env.t * fall_speed + flutter_y)
            .rem_euclid(wrap_y))
        .round() as i32
            - 12;

        let col = if winter {
            if i.is_multiple_of(4) {
                frost_b
            } else {
                frost_a
            }
        } else if i.is_multiple_of(9) {
            maple_red
        } else if i.is_multiple_of(3) {
            sakura_hi
        } else if i.is_multiple_of(2) {
            sakura_a
        } else {
            sakura_b
        };

        let alpha = if fg { 0.88 } else { 0.60 };
        fb.blend(px, py, col, alpha);
        if fg {
            // Subtle tumbling 2-pixel petal flutter
            let dy = i32::from((env.t * 3.8 + phase).sin() > 0.0);
            fb.blend(px + 1, py + dy, col.scale(0.88), alpha * 0.82);
        }
    }
}
