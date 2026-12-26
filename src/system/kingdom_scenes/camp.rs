//! `weather:camp` — Monarch's Camp (*Kingdom Two Crowns* style, `480 × 270`).
//!
//! A tranquil pine-ringed lakeside clearing anchored by a roaring stone-ringed royal
//! campfire, an ancient mossy stone fountain shrine arch, weathered ruins, two pitched
//! canvas traveler tents, a fluttering royal crimson pennant, a silhouetted woodland
//! stag with branching antlers, rising golden sparks, drifting smoke, and full-width
//! mirror-pond reflections.

use std::f32::consts::TAU;

use crate::system::kingdom_art::{
    atmo, draw_conifer_ridge, draw_distant_birds, draw_flicker_flame, draw_glow_halo,
    draw_god_rays, draw_kingdom_clouds, draw_kingdom_sky, draw_kingdom_water,
    draw_kingdom_weather_fx, draw_lantern_post, draw_mist_band, draw_misty_mountains,
    draw_shoreline_reeds, draw_stone_embankment, draw_woodland_trees, KingdomPalette,
    DEFAULT_WATER_Y,
};
use crate::system::weather::EffectiveWeather;
use crate::system::weather_scene::{hash01, hash_u32, FrameBuf, Rgb, SceneEnv};

pub(crate) fn render(fb: &mut FrameBuf, w: &EffectiveWeather, env: &SceneEnv) {
    let pal = KingdomPalette::heartland().with_snow(env.snow_cover);
    let water_y = DEFAULT_WATER_Y;
    let ground_y = 184;
    let lights = env.lights_on || env.twilight > 0.22;

    let fire_flick = 0.90 + 0.06 * (env.t * 7.6).sin() + 0.04 * (env.t * 14.2 + 0.8).cos();
    let fire_strength = if env.lights_on {
        1.05 * fire_flick
    } else {
        (0.44 + env.twilight * 0.54) * fire_flick
    };

    // 1. Painterly Kingdom sky, rim-lit clouds, forest god-rays & distant birds
    draw_kingdom_sky(fb, w, env, &pal, water_y, 0.0);
    draw_kingdom_clouds(fb, env, 0.0, water_y - 24, 0.0);
    draw_god_rays(fb, env, water_y, 0.85);
    draw_distant_birds(fb, env, 46, 5, 10.5);

    // 2. Multi-plane atmospheric mountain ridge, misty Nordic conifers & oak woodland
    draw_misty_mountains(fb, env, 0.0, 152, 34.0, 61, pal.far_mtn, 0.56);
    draw_mist_band(fb, env, 158, 11, 0.0, 0.24, pal.haze_tint);
    draw_conifer_ridge(
        fb,
        env,
        0.0,
        173,
        28,
        60,
        10,
        73,
        pal.far_forest,
        0.36,
        env.snow_cover,
    );
    draw_mist_band(fb, env, 171, 13, 0.0, 0.22, pal.haze_tint);
    draw_conifer_ridge(
        fb,
        env,
        0.0,
        182,
        22,
        48,
        12,
        131,
        pal.mid_forest,
        0.22,
        env.snow_cover,
    );
    draw_woodland_trees(
        fb,
        env,
        0.0,
        185,
        44,
        89,
        pal.trunk,
        pal.mid_forest,
        pal.near_foliage,
        pal.near_accent,
        0.16,
    );
    draw_mist_band(fb, env, 179, 9, 0.0, 0.16, pal.haze_tint);

    // 3. Foreground mossy stone & grass embankment along the shoreline
    draw_stone_embankment(fb, env, 0.0, ground_y, water_y, &pal);

    // 4. Towering foreground pines framing the left and right edges of the clearing
    draw_framing_pines(fb, env, &pal, ground_y, fire_strength);

    // 5. Ancient mossy stone fountain / shrine arch behind the central camp
    draw_shrine_fountain_arch(fb, env, &pal, 242, ground_y, fire_strength);

    // 6. Mossy ancient stone ruins & weathered rubble flanking the clearing
    draw_mossy_ruins(fb, env, &pal, ground_y, fire_strength);

    // 7. Perimeter camp lanterns
    draw_lantern_post(fb, env, 124, ground_y, 24, lights, &pal);
    draw_lantern_post(fb, env, 360, ground_y, 22, lights, &pal);

    // 8. Two pitched canvas traveler tents & camp supplies
    draw_left_tent(fb, env, &pal, 164, ground_y, fire_strength, lights);
    draw_right_tent(fb, env, &pal, 330, ground_y, fire_strength, lights);

    // 9. Fluttering royal crimson pennant, weathered wooden log benches & stacked firewood
    draw_royal_pennant(fb, w, env, &pal, 296, ground_y, fire_strength);
    draw_camp_benches_and_wood(fb, env, &pal, ground_y, fire_strength);

    // 10. Majestic silhouetted woodland stag near the right pine edge
    draw_woodland_stag(fb, env, &pal, 398, ground_y, fire_strength);

    // 11. Drifting campfire smoke plume + roaring central stone-ringed bonfire & golden sparks
    draw_campfire_smoke(fb, w, env, &pal, 242, 166);
    draw_royal_bonfire(fb, w, env, &pal, 242, ground_y, water_y, fire_strength);

    // 12. Swaying shoreline reeds along the pond's edge
    draw_shoreline_reeds(fb, env, 0.0, water_y, 79, pal.grass_shd);

    // 13. Full-width mirror pond, golden bonfire reflection pillar & clear-night fireflies
    draw_kingdom_water(fb, w, env, &pal, water_y, 0.0);
    draw_bonfire_water_shimmer(fb, w, env, &pal, 242, water_y, fire_strength);
    draw_pond_fireflies(fb, w, env, water_y);

    // 14. Crisp weather FX (fog, lightning, rain + oval splash ripples, snow, motes)
    draw_kingdom_weather_fx(fb, w, env, water_y, 0.0);
}

// ---------------------------------------------------------------------------
// Foreground Framing Nordic Pines
// ---------------------------------------------------------------------------

fn draw_framing_pines(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    ground_y: i32,
    fire_strength: f32,
) {
    let specs: [(i32, i32, u32, i32); 6] = [
        (12, 108, 17, 1),
        (38, 92, 31, 1),
        (60, 74, 47, 1),
        (428, 76, 67, -1),
        (450, 96, 83, -1),
        (472, 110, 97, -1),
    ];

    let trunk_c = pal.trunk.mul(env.ambient);
    let dark_c = atmo(pal.mid_forest.scale(0.68), env, 0.04);
    let mid_c = atmo(pal.near_foliage.scale(0.86), env, 0.04);
    let lit_c = atmo(pal.near_accent.scale(0.88), env, 0.04);
    let snow_c = Rgb::hex(0xdce8f4).mul(env.ambient);
    let fire_rim = pal.flame_outer;

    for (tx, th, seed, fire_dir) in specs {
        let top_y = ground_y - th;
        let trunk_w = if th > 90 { 4 } else { 3 };
        fb.rect(tx - trunk_w / 2, top_y + 12, trunk_w, th - 10, trunk_c);
        // Subtle root flare grounded on the turf
        fb.rect(tx - trunk_w / 2 - 1, ground_y - 3, trunk_w + 2, 4, trunk_c);

        // Warm firelight edge on the inner trunk facing the clearing
        let rim_x = if fire_dir > 0 {
            tx + trunk_w / 2
        } else {
            tx - trunk_w / 2
        };
        let dist_fade = (1.0 - ((tx - 242).abs() as f32 / 245.0)).clamp(0.08, 0.45);
        for y in (ground_y - 36)..ground_y {
            fb.add_blend(rim_x, y, fire_rim, dist_fade * fire_strength * 0.24);
        }

        // Layered jagged spruce bough tiers
        let tiers = (th / 6).clamp(8, 18);
        for tier in 0..tiers {
            let tf = tier as f32 / tiers as f32;
            let ty = top_y + 3 + (tf * (th - 16) as f32).round() as i32;
            let max_bw = (3.0 + tf * (th as f32 * 0.21)).round() as i32;
            let ts = seed.wrapping_mul(37).wrapping_add((tier as u32).wrapping_mul(19));
            let asym = (hash_u32(ts) % 3) as i32 - 1;

            for dy in 0..6 {
                let y = ty + dy;
                if y >= ground_y - 6 {
                    break;
                }
                let bw = ((max_bw as f32) * (dy as f32 + 1.0) / 6.0).round() as i32;
                let left = tx - bw + asym.min(0);
                let right = tx + bw + asym.max(0);
                for x in left..=right {
                    let is_inner_rim =
                        (fire_dir > 0 && x >= right - 1) || (fire_dir < 0 && x <= left + 1);
                    let mut c = if dy == 0 && env.snow_cover > 0.26 && (x - tx).abs() <= bw {
                        lit_c.lerp(snow_c, (env.snow_cover * 0.85).clamp(0.0, 0.88))
                    } else if (fire_dir > 0 && x < tx) || (fire_dir < 0 && x > tx) {
                        dark_c
                    } else if is_inner_rim {
                        lit_c
                    } else {
                        mid_c
                    };
                    if is_inner_rim && y > ground_y - 54 {
                        c = c.lerp(fire_rim, dist_fade * fire_strength * 0.26);
                    }
                    fb.set(x, y, c);
                }
            }
        }
        fb.set(tx, top_y, lit_c);
        fb.set(tx, top_y + 1, mid_c);
        fb.set(tx, top_y + 2, mid_c);
    }
}

// ---------------------------------------------------------------------------
// Ancient Mossy Stone Fountain / Shrine Arch (Center Backdrop)
// ---------------------------------------------------------------------------

fn draw_shrine_fountain_arch(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    cx: i32,
    ground_y: i32,
    fire_strength: f32,
) {
    let s_lit = pal.stone_lit.mul(env.ambient);
    let s_mid = pal.stone_shd.lerp(pal.stone_lit, 0.45).mul(env.ambient);
    let s_shd = pal.stone_shd.mul(env.ambient);
    let s_deep = pal.stone_shd.scale(0.58).mul(env.ambient);
    let moss = pal.moss.mul(env.ambient);
    let snow = Rgb::hex(0xdce8f4).mul(env.ambient);
    let fire_c = pal.flame_outer;
    let gold_c = Rgb::hex(0xf6cf74);

    // Wide two-tier weathered stone plinth grounded firmly at ground_y
    fb.rect(cx - 40, ground_y - 3, 80, 4, s_shd);
    fb.rect(cx - 38, ground_y - 6, 76, 3, s_mid);
    fb.rect(cx - 38, ground_y - 6, 76, 1, s_lit);

    // Left and right carved stone piers (arch springline at y = 148)
    let spring_y = ground_y - 36;
    let pier_centers = [cx - 28, cx + 28];
    for (p_idx, &px) in pier_centers.iter().enumerate() {
        let half_w = 6;
        for y in spring_y..(ground_y - 6) {
            let row = (y - spring_y) / 5;
            let in_row = (y - spring_y) % 5;
            for dx in -half_w..=half_w {
                let x = px + dx;
                let seed = (x as u32)
                    .wrapping_mul(43)
                    .wrapping_add((row as u32).wrapping_mul(97))
                    .wrapping_add((p_idx as u32).wrapping_mul(17));
                let n = hash01(seed);
                let is_joint = in_row == 0 || (dx == 0 && (row as u32).is_multiple_of(2));
                let inner_edge = (p_idx == 0 && dx >= half_w - 2) || (p_idx == 1 && dx <= -half_w + 2);
                let mut c = if is_joint {
                    s_deep
                } else if dx == -half_w || dx == half_w {
                    s_shd
                } else if n > 0.78 && y < ground_y - 12 {
                    moss
                } else if in_row == 1 {
                    s_lit.scale(0.92 + n * 0.14)
                } else {
                    s_mid.scale(0.88 + n * 0.20)
                };
                if inner_edge {
                    let fire_fall = (1.0 - ((ground_y - y) as f32 / 44.0)).clamp(0.12, 1.0);
                    c = c.lerp(fire_c, fire_fall * fire_strength * 0.36);
                }
                fb.set(x, y, c);
            }
        }
        // Carved pier capital cornice at springline
        fb.rect(px - 8, spring_y - 3, 17, 3, s_mid);
        fb.rect(px - 8, spring_y - 3, 17, 1, s_lit);
        fb.rect(px - 7, spring_y, 15, 1, s_deep);
        if env.snow_cover > 0.25 {
            fb.rect_blend(
                px - 8,
                spring_y - 4,
                17,
                2,
                snow,
                (env.snow_cover * 0.82).clamp(0.0, 0.85),
            );
        }
    }

    // Semicircular carved stone arch (outer R=34, inner R=22)
    let r_out = 34i32;
    let r_in = 22i32;
    let r_out2 = r_out * r_out;
    let r_in2 = r_in * r_in;

    for dy in -r_out..=0 {
        let y = spring_y + dy;
        for dx in -r_out..=r_out {
            let d2 = dx * dx + dy * dy;
            if d2 > r_out2 || d2 < r_in2 {
                continue;
            }
            let x = cx + dx;
            let dist = (d2 as f32).sqrt();
            let angle = (dy as f32).atan2(dx as f32);
            let voussoir = ((angle * 6.5).floor() as i32) as u32;
            let n = hash01(voussoir.wrapping_mul(73).wrapping_add(19));
            let is_seam = (angle * 6.5).fract().abs() < 0.08;
            let is_outer_rim = dist > (r_out as f32 - 2.2);
            let is_inner_rim = dist < (r_in as f32 + 2.2);

            let mut c = if is_seam {
                s_deep
            } else if is_outer_rim {
                if env.snow_cover > 0.25 && dy < -14 {
                    s_lit.lerp(snow, (env.snow_cover * 0.85).clamp(0.0, 0.9))
                } else {
                    s_lit
                }
            } else if is_inner_rim {
                s_shd
            } else if n > 0.72 && dy < -10 {
                moss
            } else {
                s_mid.scale(0.86 + n * 0.24)
            };

            // Warm golden firelight uplighting the inner soffit of the stone arch!
            if is_inner_rim || dist < (r_in as f32 + 5.0) {
                let soffit = (1.0 - (dist - r_in as f32) / 5.5).clamp(0.0, 1.0);
                c = c.lerp(fire_c, soffit * fire_strength * 0.42);
            }
            fb.set(x, y, c);
        }
    }

    // Proud carved keystone & subtle royal crown emblem at arch apex
    let ky = spring_y - r_out - 2;
    fb.rect(cx - 4, ky, 9, 13, s_mid);
    fb.rect(cx - 5, ky, 11, 3, s_lit);
    fb.rect(cx - 4, ky + 12, 9, 1, s_deep);
    if env.snow_cover > 0.25 {
        fb.rect_blend(cx - 5, ky - 1, 11, 2, snow, (env.snow_cover * 0.85).clamp(0.0, 0.9));
    }
    // Tiny carved crown rune in the keystone that softly shimmers at dusk/night
    let rune_glow = if env.lights_on || env.twilight > 0.22 {
        0.55 + 0.25 * (env.t * 1.8).sin()
    } else {
        0.18
    };
    let rune_col = s_lit.lerp(gold_c, rune_glow);
    fb.rect(cx - 2, ky + 6, 5, 2, rune_col);
    fb.set(cx - 2, ky + 5, rune_col);
    fb.set(cx, ky + 4, rune_col);
    fb.set(cx + 2, ky + 5, rune_col);
    if env.lights_on {
        draw_glow_halo(fb, cx, ky + 6, 7, gold_c, 0.16 * rune_glow);
    }

    // Dangling moss & ivy tendrils hanging from the arch underside
    let vines: [(i32, i32, i32); 5] = [(-18, -14, 9), (-11, -20, 12), (4, -22, 10), (14, -18, 11), (20, -10, 7)];
    for (idx, &(vx, vy, len)) in vines.iter().enumerate() {
        let sway = ((env.t * 1.15 + idx as f32 * 1.7).sin() * 0.9).round() as i32;
        for step in 0..len {
            let ox = if step > len / 2 { sway } else { 0 };
            let col = if (step as u32).is_multiple_of(2) {
                moss
            } else {
                moss.scale(0.75)
            };
            fb.set(cx + vx + ox, spring_y + vy + step, col);
        }
    }

    // Tiered ancient stone fountain pedestal & water basin centered beneath the arch
    let basin_y = ground_y - 19;
    // Carved back stele & spout niche
    fb.rect(cx - 9, basin_y - 14, 19, 14, s_shd);
    fb.rect(cx - 8, basin_y - 13, 17, 12, s_mid);
    fb.rect(cx - 10, basin_y - 15, 21, 2, s_lit);
    // Carved spout boss
    fb.rect(cx - 2, basin_y - 9, 5, 3, s_lit);
    fb.set(cx, basin_y - 7, s_deep);

    // Wide carved fountain bowl
    fb.rect(cx - 15, basin_y, 31, 2, s_lit);
    fb.rect(cx - 14, basin_y + 2, 29, 4, s_mid);
    fb.rect(cx - 11, basin_y + 6, 23, 2, s_shd);
    // Pedestal stem down behind hearth
    fb.rect(cx - 6, basin_y + 8, 13, 6, s_shd);
    // Moss accents on basin edges
    fb.rect(cx - 14, basin_y + 1, 4, 2, moss);
    fb.rect(cx + 11, basin_y + 2, 3, 2, moss);

    // Animated fountain water trickle — or glittering pale-blue icicles when frozen!
    if env.frozen {
        let ice_hi = Rgb::hex(0xdcf2ff).mul(env.ambient);
        let ice_mid = Rgb::hex(0x8ec0e0).mul(env.ambient);
        // Frozen spout icicle & frozen basin surface
        fb.rect(cx - 13, basin_y, 27, 1, ice_hi);
        fb.line(cx, basin_y - 6, cx, basin_y, ice_hi, 0.92);
        fb.set(cx - 1, basin_y - 5, ice_mid);
        fb.set(cx + 1, basin_y - 4, ice_mid);
        // Hanging icicles along the fountain rim & arch soffit
        for &(ix, iy, ilen) in &[
            (cx - 12, basin_y + 2, 4),
            (cx - 6, basin_y + 2, 5),
            (cx + 7, basin_y + 2, 4),
            (cx + 12, basin_y + 2, 3),
            (cx - 15, spring_y - 16, 4),
            (cx + 15, spring_y - 16, 4),
        ] {
            for k in 0..ilen {
                fb.blend(ix, iy + k, if k == 0 { ice_hi } else { ice_mid }, 0.86);
            }
        }
    } else {
        let water_hi = Rgb::hex(0x98c8e6)
            .mul(env.ambient)
            .lerp(fire_c, fire_strength * 0.38);
        let water_mid = Rgb::hex(0x4a7896)
            .mul(env.ambient)
            .lerp(fire_c, fire_strength * 0.25);
        // Shimmering basin water line
        fb.rect(cx - 13, basin_y, 27, 1, water_mid);
        for dy in 0..7 {
            let phase = ((env.t * 9.0 - dy as f32 * 0.9).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
            let col = water_mid.lerp(water_hi, phase);
            fb.set(cx, basin_y - 6 + dy, col);
        }
        // Subtle splash sparkle where the trickle hits the basin
        let splash = ((env.t * 6.5).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
        fb.add_blend(cx - 1, basin_y - 1, water_hi, 0.45 * splash);
        fb.add_blend(cx + 1, basin_y - 1, water_hi, 0.45 * (1.0 - splash));
    }
}

// ---------------------------------------------------------------------------
// Mossy Ancient Stone Ruins (Left Flank & Right Cairn)
// ---------------------------------------------------------------------------

fn draw_mossy_ruins(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    ground_y: i32,
    fire_strength: f32,
) {
    let s_lit = pal.stone_lit.mul(env.ambient);
    let s_mid = pal.stone_shd.lerp(pal.stone_lit, 0.44).mul(env.ambient);
    let s_shd = pal.stone_shd.mul(env.ambient);
    let s_deep = pal.stone_shd.scale(0.56).mul(env.ambient);
    let moss = pal.moss.mul(env.ambient);
    let snow = Rgb::hex(0xdce8f4).mul(env.ambient);
    let fire_c = pal.flame_outer;

    // Broken stone ruin wall & snapped pillar on the left (x = 70..112)
    let profile: [i32; 42] = [
        18, 22, 24, 24, 29, 31, 31, 31, 30, 26, 22, 20, 18, 18, 19, 21, 21, 20, 16, 15, 14, 14,
        15, 16, 16, 13, 12, 11, 10, 9, 9, 8, 8, 7, 6, 6, 5, 5, 4, 4, 3, 2,
    ];

    for (i, &h) in profile.iter().enumerate() {
        let x = 70 + i as i32;
        let top_y = ground_y - h;
        for y in top_y..=ground_y {
            let row = (ground_y - y) / 4;
            let in_row = (ground_y - y) % 4;
            let row_off = if (row as u32).is_multiple_of(2) { 0 } else { 4 };
            let bx = (x + row_off).rem_euclid(8);
            let bid = (x + row_off).div_euclid(8);
            let n = hash01((bid as u32).wrapping_mul(89) ^ (row as u32).wrapping_mul(37));

            let is_top = y == top_y;
            let is_east_edge = i + 1 < profile.len() && h > profile[i + 1] + 1;
            let mut c = if is_top {
                if env.snow_cover > 0.25 {
                    s_lit.lerp(snow, (env.snow_cover * 0.85).clamp(0.0, 0.88))
                } else if n > 0.42 {
                    moss
                } else {
                    s_lit
                }
            } else if in_row == 0 || bx == 0 {
                s_deep
            } else if y < top_y + 4 && n > 0.56 {
                moss
            } else if in_row == 3 {
                s_lit.scale(0.88 + n * 0.14)
            } else {
                s_mid.lerp(s_shd, 0.35 + n * 0.30)
            };

            // Warm bonfire rim on right-facing broken edges
            if is_east_edge || i > 26 {
                let rim = if is_east_edge { 0.34 } else { 0.16 };
                c = c.lerp(fire_c, rim * fire_strength);
            }
            fb.set(x, y, c);
        }
    }

    // Small moss-draped fallen ashlar stones & ancient cairn on right clearing edge (x = 420..438)
    let boulders: [(i32, i32, i32, i32); 4] = [
        (110, ground_y - 4, 8, 5),
        (116, ground_y - 2, 6, 3),
        (420, ground_y - 7, 11, 8),
        (429, ground_y - 4, 9, 5),
    ];
    for (idx, &(bx, by, bw, bh)) in boulders.iter().enumerate() {
        fb.rect(bx, by, bw, bh, s_shd);
        fb.rect(bx + 1, by, bw - 2, bh - 1, s_mid);
        fb.rect(bx + 1, by, bw - 2, 1, if env.snow_cover > 0.25 { snow } else { moss });
        let rim_x = if idx < 2 { bx + bw - 1 } else { bx };
        fb.rect_blend(rim_x, by + 1, 1, bh - 2, fire_c, 0.24 * fire_strength);
    }
}

// ---------------------------------------------------------------------------
// Two Pitched Canvas Traveler Tents & Supplies
// ---------------------------------------------------------------------------

fn draw_left_tent(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    cx: i32,
    ground_y: i32,
    fire_strength: f32,
    lights: bool,
) {
    let half_w = 21i32;
    let height = 28i32;
    let top_y = ground_y - height;

    let canvas_lit = Rgb::hex(0xd4c4a2).mul(env.ambient);
    let canvas_mid = Rgb::hex(0xa89878).mul(env.ambient);
    let canvas_shd = Rgb::hex(0x6e6454).mul(env.ambient);
    let trim_red = Rgb::hex(0x9e2a2e).mul(env.ambient);
    let wood = Rgb::hex(0x3a2a20).mul(env.ambient);
    let rope = Rgb::hex(0x6b5c48).mul(env.ambient);
    let snow = Rgb::hex(0xdce8f4).mul(env.ambient);
    let fire_c = pal.flame_outer;

    // Guy ropes pegged into the turf
    fb.line(cx - half_w + 2, ground_y - 6, cx - half_w - 6, ground_y, rope, 0.85);
    fb.line(cx + half_w - 2, ground_y - 6, cx + half_w + 5, ground_y, rope, 0.85);
    fb.rect(cx - half_w - 7, ground_y - 2, 2, 3, wood);
    fb.rect(cx + half_w + 5, ground_y - 2, 2, 3, wood);

    // Crossed timber ridgepole tips poking above apex
    fb.line(cx - 3, top_y - 3, cx + 2, top_y + 2, wood, 0.95);
    fb.line(cx + 3, top_y - 3, cx - 2, top_y + 2, wood, 0.95);

    // Triangular A-frame canvas body
    for dy in 0..=height {
        let y = top_y + dy;
        let frac = dy as f32 / height as f32;
        let span = (frac * half_w as f32).round() as i32;
        for dx in -span..=span {
            let x = cx + dx;
            let is_seam = dx == 0 || (dx.abs() == (span * 2 / 3) && dy > 6);
            let is_hem = dy >= height - 2;
            let mut c = if is_hem {
                trim_red
            } else if is_seam {
                canvas_shd
            } else if dx < 0 {
                canvas_shd.lerp(canvas_mid, (1.0 + dx as f32 / span.max(1) as f32) * 0.55)
            } else {
                canvas_mid.lerp(canvas_lit, (dx as f32 / span.max(1) as f32) * 0.72)
            };

            // Warm bonfire glow bathing the right slope of the left tent
            if dx >= -2 {
                let east = ((dx + 2) as f32 / (span + 3).max(1) as f32).clamp(0.0, 1.0);
                c = c.lerp(fire_c, (0.12 + east * 0.34) * fire_strength);
            }

            // Snow dusting on upper slopes
            if env.snow_cover > 0.25 && dy < height - 6 && dx.abs() >= (span - 2).max(0) {
                c = c.lerp(snow, (env.snow_cover * 0.84).clamp(0.0, 0.88));
            }
            fb.set(x, y, c);
        }
    }

    // Open parted entrance flap (slightly right of center, catching cozy glow)
    let door_h = 15i32;
    let door_top = ground_y - door_h;
    let interior = if lights {
        Rgb::hex(0x2e1c14).lerp(pal.flame_outer, 0.24 * fire_strength)
    } else {
        Rgb::hex(0x1b1512).mul(env.ambient)
    };
    for dy in 0..=door_h {
        let y = door_top + dy;
        let dw = ((dy as f32 / door_h as f32) * 6.0).round() as i32;
        for dx in -dw..=dw {
            fb.set(cx + 2 + dx, y, interior);
        }
        // Rolled canvas door trim
        fb.set(cx + 2 - dw - 1, y, canvas_lit.lerp(fire_c, 0.28 * fire_strength));
        fb.set(cx + 2 + dw + 1, y, canvas_lit.lerp(fire_c, 0.36 * fire_strength));
    }

    // Small weathered wooden supply barrel & crate tucked left of the tent (x = 132..140)
    let bx = cx - half_w - 11;
    fb.rect(bx, ground_y - 8, 7, 9, wood);
    fb.rect(bx + 1, ground_y - 7, 5, 7, Rgb::hex(0x5c422c).mul(env.ambient));
    fb.rect(bx, ground_y - 6, 7, 1, Rgb::hex(0x282830).mul(env.ambient));
    fb.rect(bx, ground_y - 2, 7, 1, Rgb::hex(0x282830).mul(env.ambient));
    fb.rect_blend(bx + 6, ground_y - 7, 1, 7, fire_c, 0.22 * fire_strength);
}

fn draw_right_tent(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    cx: i32,
    ground_y: i32,
    fire_strength: f32,
    lights: bool,
) {
    let half_w = 19i32;
    let height = 25i32;
    let top_y = ground_y - height;

    let canvas_lit = Rgb::hex(0xd6c8a8).mul(env.ambient);
    let canvas_mid = Rgb::hex(0xa49678).mul(env.ambient);
    let canvas_shd = Rgb::hex(0x665e50).mul(env.ambient);
    let crimson = Rgb::hex(0xa6262c).mul(env.ambient);
    let gold = Rgb::hex(0xdcb452).mul(env.ambient);
    let wood = Rgb::hex(0x3a2a20).mul(env.ambient);
    let rope = Rgb::hex(0x6b5c48).mul(env.ambient);
    let snow = Rgb::hex(0xdce8f4).mul(env.ambient);
    let fire_c = pal.flame_outer;

    // Guy ropes
    fb.line(cx - half_w + 1, ground_y - 9, cx - half_w - 5, ground_y, rope, 0.82);
    fb.line(cx + half_w - 1, ground_y - 9, cx + half_w + 5, ground_y, rope, 0.82);

    // Pavilion pole & tiny golden finial
    fb.rect(cx, top_y - 4, 1, 5, wood);
    fb.rect(cx - 1, top_y - 5, 3, 2, gold);

    // Sloped royal pavilion roof (y = top_y..ground_y - 10)
    let eave_y = ground_y - 10;
    let roof_h = eave_y - top_y;
    for dy in 0..=roof_h {
        let y = top_y + dy;
        let frac = dy as f32 / roof_h as f32;
        let span = (1.0 + frac * (half_w as f32 - 1.0)).round() as i32;
        for dx in -span..=span {
            let x = cx + dx;
            let stripe = (((dx + 32) / 5) as u32).is_multiple_of(2);
            let mut c = if dx < 0 {
                if stripe {
                    canvas_lit
                } else {
                    crimson.lerp(canvas_lit, 0.22)
                }
            } else if stripe {
                canvas_mid
            } else {
                crimson.scale(0.75)
            };

            // Warm bonfire glow on left-facing pavilion slope
            if dx <= 2 {
                let west = ((2 - dx) as f32 / (span + 3).max(1) as f32).clamp(0.0, 1.0);
                c = c.lerp(fire_c, (0.14 + west * 0.36) * fire_strength);
            }
            if env.snow_cover > 0.25 && dy < roof_h - 1 && dx.abs() >= (span - 3).max(0) {
                c = c.lerp(snow, (env.snow_cover * 0.85).clamp(0.0, 0.88));
            }
            fb.set(x, y, c);
        }
    }

    // Scalloped crimson & gold valance along the eaves
    for dx in -half_w..=half_w {
        let x = cx + dx;
        let drop = if ((dx + 32) as u32).is_multiple_of(4) { 2 } else { 1 };
        fb.rect(x, eave_y + 1, 1, drop, crimson.lerp(fire_c, if dx < 0 { 0.28 * fire_strength } else { 0.0 }));
        if drop == 2 {
            fb.set(x, eave_y + 2, gold);
        }
    }

    // Vertical tent walls beneath the eaves
    let wall_w = half_w - 2;
    for y in (eave_y + 2)..=ground_y {
        for dx in -wall_w..=wall_w {
            let x = cx + dx;
            let mut c = if dx < 0 { canvas_mid } else { canvas_shd };
            if dx < 0 {
                let west = (-dx as f32 / wall_w as f32).clamp(0.0, 1.0);
                c = c.lerp(fire_c, (0.12 + west * 0.32) * fire_strength);
            }
            fb.set(x, y, c);
        }
    }

    // Parted entrance flap with warm interior glow
    let door_col = if lights {
        Rgb::hex(0x3a2012).lerp(pal.flame_core, 0.32 * fire_strength)
    } else {
        Rgb::hex(0x1b1512).mul(env.ambient)
    };
    fb.rect(cx - 5, eave_y + 3, 7, ground_y - eave_y - 2, door_col);
    if lights {
        draw_glow_halo(fb, cx - 2, ground_y - 4, 8, pal.flame_outer, 0.16 * fire_strength);
    }
}

// ---------------------------------------------------------------------------
// Weathered Wooden Log Benches & Stacked Firewood
// ---------------------------------------------------------------------------

fn draw_camp_benches_and_wood(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    ground_y: i32,
    fire_strength: f32,
) {
    let bark_dark = Rgb::hex(0x2e2119).mul(env.ambient);
    let bark_mid = Rgb::hex(0x4c3728).mul(env.ambient);
    let bark_lit = Rgb::hex(0x6e5138).mul(env.ambient);
    let cut_wood = Rgb::hex(0x9a7852).mul(env.ambient);
    let snow = Rgb::hex(0xdce8f4).mul(env.ambient);
    let fire_c = pal.flame_outer;

    // Left log bench (x = 194..216) & Right log bench (x = 268..290)
    let benches: [(i32, i32, bool); 2] = [(194, 22, true), (268, 22, false)];
    for (bx, bw, fire_on_right) in benches {
        let top_y = ground_y - 5;
        // Notched stump legs grounded at ground_y
        fb.rect(bx + 3, top_y + 3, 3, 3, bark_dark);
        fb.rect(bx + bw - 6, top_y + 3, 3, 3, bark_dark);
        // Hewn log seat
        fb.rect(bx, top_y, bw, 4, bark_mid);
        fb.rect(bx, top_y + 3, bw, 1, bark_dark);
        fb.rect(bx + 1, top_y, bw - 2, 1, bark_lit);
        // Grain lines
        fb.rect(bx + 4, top_y + 1, 6, 1, bark_dark);
        fb.rect(bx + 12, top_y + 2, 5, 1, bark_dark);
        // Cut log end-grain circles
        fb.rect(bx, top_y + 1, 2, 2, cut_wood);
        fb.rect(bx + bw - 2, top_y + 1, 2, 2, cut_wood);

        // Warm firelight highlight on the side facing the central bonfire
        if fire_on_right {
            fb.rect_blend(bx + bw - 8, top_y, 8, 2, fire_c, 0.34 * fire_strength);
            fb.rect_blend(bx + bw - 2, top_y, 2, 4, fire_c, 0.42 * fire_strength);
        } else {
            fb.rect_blend(bx, top_y, 8, 2, fire_c, 0.34 * fire_strength);
            fb.rect_blend(bx, top_y, 2, 4, fire_c, 0.42 * fire_strength);
        }

        if env.snow_cover > 0.3 {
            let sx = if fire_on_right { bx + 1 } else { bx + bw - 8 };
            fb.rect_blend(sx, top_y - 1, 7, 1, snow, (env.snow_cover * 0.72).clamp(0.0, 0.78));
        }
    }

    // Stacked firewood pyramid beside right bench (x = 292..304)
    let log_rows: [(i32, i32, i32); 3] = [(292, ground_y - 2, 4), (294, ground_y - 4, 3), (296, ground_y - 6, 2)];
    for (lx, ly, count) in log_rows {
        for k in 0..count {
            let x = lx + k * 3;
            fb.rect(x, ly, 3, 2, bark_dark);
            fb.set(x + 1, ly, cut_wood.lerp(fire_c, 0.28 * fire_strength));
        }
    }
}

// ---------------------------------------------------------------------------
// Fluttering Royal Crimson Pennant Standard
// ---------------------------------------------------------------------------

fn draw_royal_pennant(
    fb: &mut FrameBuf,
    w: &EffectiveWeather,
    env: &SceneEnv,
    pal: &KingdomPalette,
    pole_x: i32,
    ground_y: i32,
    fire_strength: f32,
) {
    let pole_h = 54i32;
    let top_y = ground_y - pole_h;
    let pole_dark = Rgb::hex(0x28211e).mul(env.ambient);
    let pole_lit = Rgb::hex(0x524238).mul(env.ambient);
    let gold = Rgb::hex(0xebbf54).mul(env.ambient).lerp(pal.flame_core, 0.22 * fire_strength);
    let red_base = Rgb::hex(0xa81f28).mul(env.ambient);
    let red_hi = Rgb::hex(0xd8363c).mul(env.ambient);
    let red_shd = Rgb::hex(0x6c141c).mul(env.ambient);

    // Small stone base cairn & timber staff
    fb.rect(pole_x - 2, ground_y - 2, 6, 3, pal.stone_shd.mul(env.ambient));
    fb.rect(pole_x, top_y, 2, pole_h, pole_dark);
    fb.rect(pole_x, top_y + 2, 1, pole_h - 4, pole_lit.lerp(pal.flame_outer, 0.26 * fire_strength));

    // Royal golden finial spear/crown at top
    fb.rect(pole_x - 1, top_y - 2, 4, 2, gold);
    fb.rect(pole_x, top_y - 4, 2, 2, gold);

    // Smoothly waving swallowtail crimson pennant (length 26px)
    let flag_len = 26i32;
    let wind_spd = 2.8 + (w.wind_kmh * 0.09).clamp(0.0, 3.0);
    let wave_amp = 1.6 + (w.wind_kmh * 0.04).clamp(0.0, 1.4);

    for dx in 0..flag_len {
        let frac = dx as f32 / flag_len as f32;
        let phase = env.t * wind_spd - dx as f32 * 0.27;
        let wave = phase.sin();
        let dy_off = (wave * (0.25 + frac * wave_amp)).round() as i32;
        let h_here = (9.0 - frac * 3.5).round() as i32;
        let y0 = top_y + 2 + dy_off;

        // Bifurcated swallowtail notch at the trailing tip
        let notch = if dx >= flag_len - 6 {
            let nf = (dx - (flag_len - 6)) as f32 / 6.0;
            (nf * (h_here as f32 * 0.45)).round() as i32
        } else {
            0
        };

        let shade_col = if wave > 0.25 {
            red_hi
        } else if wave < -0.25 {
            red_shd
        } else {
            red_base
        };
        let lit_col = shade_col.lerp(pal.flame_outer, (1.0 - frac) * 0.28 * fire_strength);

        for row in 0..h_here {
            let center_dist = (row - h_here / 2).abs();
            if notch > 0 && center_dist < notch {
                continue;
            }
            let is_border = row == 0 || row == h_here - 1;
            let is_crown = (4..=8).contains(&dx)
                && (row == 4 || (row == 3 && (dx == 4 || dx == 6 || dx == 8)));
            let c = if is_border || is_crown { gold } else { lit_col };
            fb.set(pole_x + 2 + dx, y0 + row, c);
        }
    }
}

// ---------------------------------------------------------------------------
// Majestic Silhouetted Woodland Stag with Branching Antlers
// ---------------------------------------------------------------------------

fn draw_woodland_stag(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    cx: i32,
    ground_y: i32,
    fire_strength: f32,
) {
    let body_c = Rgb::hex(0x1b1920).mul(env.ambient);
    let body_hi = Rgb::hex(0x322b2a).mul(env.ambient);
    let antler_c = Rgb::hex(0x2c2726).mul(env.ambient);
    let rim_c = pal.flame_outer.lerp(pal.flame_core, 0.20);
    let rim_a = (0.34 * fire_strength).clamp(0.08, 0.48);

    // 1. Four slender legs firmly grounded on ground_y (zero vertical bounce)
    // Front pair (left-facing)
    fb.line(cx - 7, ground_y - 11, cx - 8, ground_y - 5, body_c, 1.0);
    fb.line(cx - 8, ground_y - 5, cx - 8, ground_y, body_c, 1.0);
    fb.line(cx - 4, ground_y - 11, cx - 4, ground_y - 5, body_c, 1.0);
    fb.line(cx - 4, ground_y - 5, cx - 5, ground_y, body_c, 1.0);

    // Hind pair (graceful hock angle)
    fb.line(cx + 6, ground_y - 11, cx + 8, ground_y - 5, body_c, 1.0);
    fb.line(cx + 8, ground_y - 5, cx + 6, ground_y, body_c, 1.0);
    fb.line(cx + 9, ground_y - 11, cx + 11, ground_y - 5, body_c, 1.0);
    fb.line(cx + 11, ground_y - 5, cx + 10, ground_y, body_c, 1.0);

    // 2. Sculpted barrel torso, chest, shoulder withers & subtle stub tail
    fb.rect(cx - 8, ground_y - 17, 19, 6, body_c);
    fb.rect(cx - 7, ground_y - 18, 17, 2, body_c);
    fb.rect(cx - 9, ground_y - 16, 4, 5, body_c);
    fb.rect(cx - 6, ground_y - 12, 14, 2, body_c);
    // Subtle lighter flank muscle highlight & tiny raised tail
    fb.rect(cx - 4, ground_y - 16, 11, 2, body_hi);
    fb.rect(cx + 11, ground_y - 17, 2, 2, body_c);
    fb.set(cx + 12, ground_y - 16, body_hi);

    // 3. Slow calm head-lowering / tilting rhythm (smoothstep over ~26s cycle)
    let cycle = (env.t * 0.24).sin();
    let raw = ((cycle - 0.22) / 0.78).clamp(0.0, 1.0);
    let dip = raw * raw * (3.0 - 2.0 * raw);
    let head_dx = -(dip * 3.0).round() as i32;
    let head_dy = (dip * 5.0).round() as i32;

    let sh_x = cx - 8;
    let sh_y = ground_y - 17;
    let hx = cx - 10 + head_dx;
    let hy = ground_y - 25 + head_dy;

    // Graceful neck connecting shoulder to head base cleanly across all tilt angles
    for ox in -1..=2 {
        fb.line(sh_x + ox, sh_y + 1, hx + ox / 2, hy + 1, body_c, 1.0);
    }
    fb.line(sh_x - 2, sh_y + 2, hx - 1, hy + 1, body_c, 1.0);

    // Sculpted head, tapered muzzle & alert pointed ear
    fb.rect(hx - 2, hy - 2, 5, 4, body_c);
    fb.rect(hx - 5, hy - 1, 4, 3, body_c);
    fb.rect(hx - 7, hy, 3, 2, body_c);
    // Pointed ear angled back
    fb.set(hx + 2, hy - 3, body_c);
    fb.set(hx + 3, hy - 4, body_c);
    fb.set(hx + 3, hy - 3, body_hi);

    // 4. Majestic branching royal antlers moving smoothly with the head
    let ax = hx;
    let ay = hy - 2;
    // Left (forward) main beam & branching tines
    fb.line(ax - 1, ay, ax - 5, ay - 6, antler_c, 1.0);
    fb.line(ax - 5, ay - 6, ax - 8, ay - 12, antler_c, 1.0);
    fb.line(ax - 3, ay - 3, ax - 7, ay - 4, antler_c, 1.0); // brow tine
    fb.line(ax - 5, ay - 6, ax - 4, ay - 11, antler_c, 1.0); // royal crown fork
    fb.line(ax - 6, ay - 9, ax - 10, ay - 10, antler_c, 1.0); // outer tine

    // Right (rear) main beam & branching tines
    fb.line(ax + 1, ay, ax + 4, ay - 6, antler_c, 1.0);
    fb.line(ax + 4, ay - 6, ax + 7, ay - 12, antler_c, 1.0);
    fb.line(ax + 3, ay - 4, ax + 1, ay - 9, antler_c, 1.0); // inner tine
    fb.line(ax + 5, ay - 8, ax + 9, ay - 10, antler_c, 1.0); // outer crown fork

    // 5. Warm amber firelight rim-light tracing the stag's left silhouette facing the bonfire
    fb.line(sh_x - 2, sh_y + 1, hx - 1, hy + 1, rim_c, rim_a);
    fb.blend(cx - 9, ground_y - 15, rim_c, rim_a);
    fb.blend(cx - 9, ground_y - 14, rim_c, rim_a);
    fb.blend(cx - 9, ground_y - 13, rim_c, rim_a * 0.85);
    fb.line(cx - 8, ground_y - 10, cx - 8, ground_y - 2, rim_c, rim_a * 0.72);
    fb.blend(hx - 6, hy, rim_c, rim_a);
    fb.blend(hx - 5, hy - 1, rim_c, rim_a * 0.9);
    fb.line(ax - 2, ay - 1, ax - 7, ay - 10, rim_c, rim_a * 0.65);
    // Delicate firelight glint in the stag's eye
    fb.add_blend(hx - 2, hy - 1, pal.flame_core, 0.42 * fire_strength);
}

// ---------------------------------------------------------------------------
// Drifting Campfire Smoke Plume
// ---------------------------------------------------------------------------

fn draw_campfire_smoke(
    fb: &mut FrameBuf,
    w: &EffectiveWeather,
    env: &SceneEnv,
    pal: &KingdomPalette,
    cx: i32,
    base_y: i32,
) {
    let wind_push = 7.0 + (w.wind_kmh * 0.48).clamp(0.0, 26.0);
    let smoke_cool = Rgb::hex(0x7c8694).mul(env.ambient).lerp(env.sky_horizon, 0.28);
    let smoke_warm = smoke_cool.lerp(pal.flame_outer, 0.32);

    for i in 0..18u32 {
        let s = i.wrapping_mul(131).wrapping_add(29);
        let speed = 0.13 + hash01(s) * 0.06;
        let life = (env.t * speed + hash01(s.wrapping_add(1))).rem_euclid(1.0);
        let phase = hash01(s.wrapping_add(2)) * TAU;

        let rise = life * 82.0;
        let curl = (life * TAU * 1.15 + phase).sin() * (2.5 + life * 7.5);
        let drift = wind_push * life * life;

        let px = (cx as f32 + curl + drift).round() as i32;
        let py = (base_y as f32 - rise).round() as i32;
        let r = (2.2 + life * 6.4).round() as i32;

        let fade = (life * 4.5).min(1.0) * (1.0 - life) * (1.0 - life);
        let alpha = fade * (0.14 + (1.0 - env.daylight) * 0.05);
        let col = smoke_warm.lerp(smoke_cool, (life * 2.2).clamp(0.0, 1.0));
        fb.disc(px, py, r, col, alpha);
    }
}

// ---------------------------------------------------------------------------
// Roaring Central Royal Stone-Ringed Campfire / Bonfire & Rising Golden Sparks
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn draw_royal_bonfire(
    fb: &mut FrameBuf,
    w: &EffectiveWeather,
    env: &SceneEnv,
    pal: &KingdomPalette,
    cx: i32,
    ground_y: i32,
    water_y: i32,
    fire_strength: f32,
) {
    // 1. Wide warm radial glow halos bathing the clearing, ruins, tents & shrine arch
    draw_glow_halo(
        fb,
        cx,
        ground_y - 14,
        82,
        pal.flame_outer,
        0.24 * fire_strength,
    );
    draw_glow_halo(
        fb,
        cx,
        ground_y - 11,
        46,
        pal.flame_outer.lerp(pal.flame_core, 0.35),
        0.30 * fire_strength,
    );
    draw_glow_halo(
        fb,
        cx,
        ground_y - 9,
        22,
        pal.flame_core,
        0.34 * fire_strength,
    );

    // Warm elliptical firelight pool cast across the foreground turf & stone embankment
    for y in (ground_y - 1)..water_y {
        let dy = (y - (ground_y + 1)) as f32;
        let v_fall = (1.0 - (dy.abs() / 11.0)).clamp(0.0, 1.0);
        let half_span = (54.0 * (0.45 + v_fall * 0.55)).round() as i32;
        for dx in -half_span..=half_span {
            let h_fall = 1.0 - (dx.abs() as f32 / half_span.max(1) as f32);
            let a = h_fall * h_fall * v_fall * 0.30 * fire_strength;
            fb.add_blend(cx + dx, y, pal.flame_outer, a);
        }
    }

    // 2. Glowing coal & ember bed inside the stone hearth
    let coal_pulse = 0.80 + 0.20 * (env.t * 4.4).sin();
    let ember_red = Rgb::hex(0xd43818);
    let ember_gold = Rgb::hex(0xffb444);
    for dx in -12i32..=12 {
        let edge = 1.0 - (dx.abs() as f32 / 13.0);
        let n = hash01(((dx + 40) as u32).wrapping_mul(53));
        let c = ember_red.lerp(ember_gold, (edge * 0.65 + n * 0.35) * coal_pulse);
        fb.rect(cx + dx, ground_y - 3, 1, 3, c);
    }

    // 3. Crossed charred oak bonfire logs
    let char_dark = Rgb::hex(0x1f1410);
    let char_glow = Rgb::hex(0xd95820);
    for dy in 0..=2 {
        fb.line(cx - 12, ground_y - 1 - dy, cx + 6, ground_y - 8 - dy, char_dark, 1.0);
        fb.line(cx + 12, ground_y - 1 - dy, cx - 6, ground_y - 8 - dy, char_dark, 1.0);
    }
    fb.line(cx - 7, ground_y - 4, cx + 3, ground_y - 8, char_glow, 0.78);
    fb.line(cx + 7, ground_y - 4, cx - 3, ground_y - 8, char_glow, 0.78);

    // 4. Roaring multi-tongue royal bonfire flames (scale 3 centerpiece + companion tongues)
    draw_flicker_flame(
        fb,
        cx - 6,
        ground_y - 4,
        env.t,
        211,
        2,
        pal.flame_core,
        pal.flame_outer,
        fire_strength * 0.85,
    );
    draw_flicker_flame(
        fb,
        cx + 6,
        ground_y - 4,
        env.t,
        307,
        2,
        pal.flame_core,
        pal.flame_outer,
        fire_strength * 0.85,
    );
    draw_flicker_flame(
        fb,
        cx,
        ground_y - 5,
        env.t,
        101,
        3,
        pal.flame_core,
        pal.flame_outer,
        fire_strength * 1.05,
    );

    // 5. Rounded mossy/soot-darkened stone hearth ring in front of the log base
    let s_lit = pal.stone_lit.mul(env.ambient);
    let s_shd = pal.stone_shd.mul(env.ambient);
    let stones: [(i32, i32, i32, i32); 9] = [
        (-16, -2, 5, 4),
        (-12, -1, 5, 4),
        (-8, 0, 5, 4),
        (-4, 0, 5, 4),
        (0, 0, 5, 4),
        (4, 0, 5, 4),
        (8, 0, 5, 4),
        (12, -1, 5, 4),
        (16, -2, 5, 4),
    ];
    for &(ox, oy, sw, sh) in &stones {
        let sx = cx + ox - sw / 2;
        let sy = ground_y + oy - 2;
        fb.rect(sx, sy, sw, sh, s_shd);
        fb.rect(sx + 1, sy, sw - 2, sh - 1, s_lit.lerp(s_shd, 0.45));
        // Warm fiery highlight along the top inner lip of every hearth stone
        fb.rect_blend(
            sx + 1,
            sy,
            sw - 2,
            1,
            pal.flame_outer.lerp(pal.flame_core, 0.35),
            0.55 * fire_strength,
        );
    }

    // 6. Abundant rising golden sparks swirling upward into the dark pine canopy
    let wind_drift = 4.0 + (w.wind_kmh * 0.35).clamp(0.0, 20.0);
    for i in 0..28u32 {
        let s = i.wrapping_mul(83).wrapping_add(17);
        let speed = 0.26 + hash01(s) * 0.28;
        let life = (env.t * speed + hash01(s.wrapping_add(1))).rem_euclid(1.0);
        let phase = hash01(s.wrapping_add(2)) * TAU;
        let start_x = (hash01(s.wrapping_add(3)) - 0.5) * 18.0;

        let swirl = (life * TAU * 1.45 + phase).sin() * (3.5 + life * 11.0);
        let ex = (cx as f32 + start_x + swirl + wind_drift * life * life).round() as i32;
        let ey = ((ground_y - 14) as f32 - life * (52.0 + hash01(s.wrapping_add(4)) * 46.0))
            .round() as i32;

        let flicker = 0.65 + 0.35 * (env.t * 12.0 + phase).sin();
        let a = (1.0 - life) * (1.0 - life * 0.45) * flicker * (0.65 + 0.35 * fire_strength);
        let col = pal.flame_core.lerp(pal.flame_outer, (life * 1.15).clamp(0.0, 1.0));

        fb.add_blend(ex, ey, col, a);
        if i.is_multiple_of(5) && life < 0.65 {
            fb.add_blend(ex + 1, ey, pal.flame_outer, a * 0.45);
            fb.add_blend(ex, ey + 1, pal.flame_outer, a * 0.38);
        }
    }
}

// ---------------------------------------------------------------------------
// Shimmering Golden Bonfire Reflection Pillar & Clear-Night Pond Fireflies
// ---------------------------------------------------------------------------

fn draw_bonfire_water_shimmer(
    fb: &mut FrameBuf,
    w: &EffectiveWeather,
    env: &SceneEnv,
    pal: &KingdomPalette,
    cx: i32,
    water_y: i32,
    fire_strength: f32,
) {
    let h_px = fb.h as i32;
    let reflect_h = (h_px - water_y).max(1);
    let ice_damp = if env.frozen { 0.30 } else { 1.0 };
    let wind_wobble = 1.0 + (w.wind_kmh / 24.0).clamp(0.0, 1.4);
    let base_boost = (0.34 * fire_strength * ice_damp).clamp(0.04, 0.44);

    for dy in 1..reflect_h {
        let y = water_y + dy;
        let depth = dy as f32 / reflect_h as f32;
        let ripple = ((dy as f32 * 0.48 + env.t * 2.4).sin() * (1.5 + depth * 4.5) * wind_wobble)
            .round() as i32;
        let band_pulse = ((dy as f32 * 0.62 - env.t * 2.9).sin() * 0.5 + 0.5).powi(2);
        let half_w = ((26.0 - depth * 12.0) * (0.75 + 0.25 * band_pulse))
            .max(5.0)
            .round() as i32;
        let v_fade = (1.0 - depth * 0.72) * (0.45 + 0.55 * band_pulse);

        for dx in -half_w..=half_w {
            let nx = dx.abs() as f32 / half_w.max(1) as f32;
            let core_weight = (1.0 - nx * nx).max(0.0);
            let col = pal.flame_outer.lerp(pal.flame_core, core_weight * (1.0 - depth * 0.55));
            let a = core_weight * v_fade * base_boost;
            fb.add_blend(cx + dx + ripple, y, col, a);
        }
    }
}

fn draw_pond_fireflies(
    fb: &mut FrameBuf,
    w: &EffectiveWeather,
    env: &SceneEnv,
    water_y: i32,
) {
    if w.condition.rain_intensity() >= 0.15
        || w.condition.snow_intensity() >= 0.15
        || env.daylight >= 0.48
    {
        return;
    }

    let night_vis = ((0.48 - env.daylight) / 0.48).clamp(0.0, 1.0);
    let w_px = fb.w as i32;
    let fly_core = Rgb::hex(0xf8ffab);
    let fly_halo = Rgb::hex(0xd6ef5e);

    for i in 0..14u32 {
        let s = i.wrapping_mul(109).wrapping_add(41);
        let phase = hash01(s) * TAU;
        let pulse = ((env.t * (1.1 + hash01(s.wrapping_add(1)) * 1.2) + phase).sin() * 0.5 + 0.5)
            .powi(2);
        let fx = ((hash01(s.wrapping_add(2)) * w_px as f32
            + (env.t * 0.38 + phase).cos() * 16.0)
            .rem_euclid(w_px as f32))
        .round() as i32;
        let fy = ((water_y as f32 - 8.0 + (hash01(s.wrapping_add(3)) - 0.35) * 26.0)
            + (env.t * 0.82 + phase).sin() * 4.5)
            .round() as i32;

        let a = pulse * night_vis * 0.82;
        if a > 0.05 {
            draw_glow_halo(fb, fx, fy, 4, fly_halo, a * 0.30);
            fb.add_blend(fx, fy, fly_core, a);
        }
    }
}
