//! `weather:dockyard` — Kingdom · Lantern Wharf (*Kingdom Two Crowns* style, `480 × 270`).
//!
//! Depicts the iconic *Kingdom Two Crowns* island harbor & shipwright's wharf:
//! - Painterly harbor sky, rim-lit clouds, diagonal golden god-rays, and circling harbor gulls
//! - Hazy distant headland mountains, layered shoreline conifers, and low bay mist ribbons
//! - Cozy timber-and-stone Harbor Belltower & Boathouse on the mossy left stone quay with
//!   pitched slate roofs, a gently swaying bronze bell, glowing amber windows, and curling
//!   chimney smoke
//! - Long weathered timber-piling medieval pier projecting over the calm harbor bay, lined with
//!   wooden cargo barrels, crates, coiled rope, a braced timber loading crane with a swaying
//!   slung crate, and tall pilings hung with swaying iron oil lanterns
//! - Moored Kingdom Island Galley / Caravel bobbing gently on the harbor swell with tall mast,
//!   crow's nest, furled cream canvas sails, crisp rigging, fluttering crimson royal pennants,
//!   and a warm stern cabin lantern
//! - Full-width mirror harbor bay reflection and crisp weather FX

use std::f32::consts::{PI, TAU};

use crate::system::kingdom_art::{
    atmo, draw_conifer_ridge, draw_distant_birds, draw_glow_halo, draw_god_rays,
    draw_kingdom_clouds, draw_kingdom_sky, draw_kingdom_water, draw_kingdom_weather_fx,
    draw_lantern_post, draw_mist_band, draw_misty_mountains, draw_stone_embankment,
    KingdomPalette, DEFAULT_WATER_Y,
};
use crate::system::weather::EffectiveWeather;
use crate::system::weather_scene::{hash01, hash_u32, FrameBuf, Rgb, SceneEnv};

const QUAY_Y: i32 = 183;
const QUAY_END_X: i32 = 168;
const PIER_Y: i32 = 179;
const PIER_START_X: i32 = 164;
const PIER_END_X: i32 = 326;

pub(crate) fn render(fb: &mut FrameBuf, w: &EffectiveWeather, env: &SceneEnv) {
    let pal = KingdomPalette::heartland().with_snow(env.snow_cover);
    let water_y = DEFAULT_WATER_Y;
    let lit = env.lights_on || env.twilight > 0.22;
    let lamp_glow = if lit {
        1.0
    } else if env.storminess > 0.35 || env.cloud_frac > 0.68 {
        0.38
    } else {
        0.0
    };

    // 1. Atmospheric harbor sky, drifting rim-lit clouds, golden god-rays & circling gulls
    draw_kingdom_sky(fb, w, env, &pal, water_y, 0.0);
    draw_kingdom_clouds(fb, env, 0.0, water_y - 26, 0.05);
    draw_god_rays(fb, env, water_y, 0.80);
    draw_distant_birds(fb, env, 48, 6, 9.0);
    draw_harbor_gulls(fb, env);

    // 2. Hazy distant headlands, bay mist ribbons & layered shoreline conifers
    draw_misty_mountains(fb, env, 0.0, 158, 34.0, 101, pal.far_mtn, 0.56);
    draw_mist_band(fb, env, 163, 14, 0.0, 0.22, pal.haze_tint);
    draw_conifer_ridge(
        fb,
        env,
        0.0,
        178,
        16,
        38,
        12,
        113,
        pal.far_forest,
        0.38,
        env.snow_cover,
    );
    draw_mist_band(fb, env, 178, 11, 0.0, 0.28, pal.haze_tint);
    draw_left_shore_pines(fb, env, &pal, QUAY_Y);

    // 3. Mossy stone quay on the left (`0..QUAY_END_X`) opening into calm misty bay water on right
    draw_stone_embankment(fb, env, 0.0, QUAY_Y, water_y, &pal);
    draw_harbor_bay_backdrop(fb, env, &pal, QUAY_END_X, fb.w as i32, 179, water_y);
    draw_quay_stonework_edge(fb, env, &pal, water_y);

    // 4. Hero Landmark 1: Cozy Timber-and-Stone Harbor Belltower & Boathouse on left quay
    draw_boathouse_and_belltower(fb, w, env, &pal, lit, lamp_glow);

    // 5. Hero Landmark 2: Long Weathered Timber-Piling Pier, Crane & Cargo
    draw_timber_pier(fb, env, &pal, water_y, lamp_glow);
    draw_pier_cargo(fb, env);
    draw_timber_crane(fb, env, 248, PIER_Y);

    // 6. Hero Landmark 3: Quay Lantern Posts & Tall Pier Pilings with Hanging Swaying Lanterns
    draw_lantern_post(fb, env, 18, QUAY_Y, 26, lit || lamp_glow > 0.1, &pal);
    draw_lantern_post(fb, env, 138, QUAY_Y, 30, lit || lamp_glow > 0.1, &pal);
    draw_swaying_pier_lanterns(fb, env, &pal, lamp_glow);

    // 7. Hero Landmark 4: Moored Kingdom Island Galley / Caravel bobbing gently on harbor swell
    let bob = ((env.t * 1.05).rem_euclid(TAU).sin() * 0.85).round() as i32;
    draw_mooring_hawser(fb, env, 320, PIER_Y - 1, 346, 175 + bob);
    draw_moored_galley(fb, w, env, &pal, water_y, bob, lit, lamp_glow);

    // 8. Far-left shoreline reeds
    draw_left_shoreline_reeds(fb, env, &pal, water_y);

    // 9. Full-width Kingdom mirror harbor bay & crisp weather FX
    draw_kingdom_water(fb, w, env, &pal, water_y, 0.0);
    draw_kingdom_weather_fx(fb, w, env, water_y, 0.0);
}

// ---------------------------------------------------------------------------
// Background Harbor Atmosphere & Shoreline
// ---------------------------------------------------------------------------

/// Pale coastal harbor gulls gliding in slow lazy arcs over the bay and masts.
fn draw_harbor_gulls(fb: &mut FrameBuf, env: &SceneEnv) {
    if env.daylight < 0.16 || env.storminess > 0.72 {
        return;
    }
    let body_col = atmo(Rgb::hex(0xdce6f0), env, 0.24);
    let wing_tip = atmo(Rgb::hex(0x6e7e90), env, 0.30);

    let gulls: [(f32, f32, f32, f32, f32); 4] = [
        (268.0, 62.0, 42.0, 6.5, 0.24),
        (348.0, 52.0, 52.0, 7.5, -0.20),
        (404.0, 74.0, 34.0, 5.5, 0.27),
        (208.0, 78.0, 30.0, 5.0, -0.22),
    ];

    for (idx, &(cx, cy, rx, ry, speed)) in gulls.iter().enumerate() {
        let phase = idx as f32 * 1.7 + 0.4;
        let ang = (env.t * speed + phase).rem_euclid(TAU);
        let gx = (cx + ang.cos() * rx).round() as i32;
        let gy = (cy + ang.sin() * ry).round() as i32;
        let flap = ((env.t * 4.2 + phase * 1.9).rem_euclid(TAU).sin() > 0.15) as i32;

        fb.set(gx, gy, body_col);
        fb.set(gx - 1, gy - flap, body_col);
        fb.set(gx + 1, gy - flap, body_col);
        fb.set(gx - 2, gy - flap * 2 + 1, wing_tip);
        fb.set(gx + 2, gy - flap * 2 + 1, wing_tip);
    }
}

/// Closer conifer grove framing the far-left island headland behind the boathouse.
fn draw_left_shore_pines(fb: &mut FrameBuf, env: &SceneEnv, pal: &KingdomPalette, ground_y: i32) {
    let col = atmo(pal.mid_forest, env, 0.14);
    let dark = atmo(pal.mid_forest.scale(0.74), env, 0.12);
    let lit = atmo(pal.mid_forest.scale(1.22), env, 0.14);
    let snow = atmo(Rgb::hex(0xdce8f4), env, 0.10);

    let trees: [(i32, i32, u32); 9] = [
        (4, 58, 11),
        (14, 70, 23),
        (24, 54, 37),
        (33, 46, 53),
        (45, 50, 71),
        (60, 44, 89),
        (78, 48, 107),
        (96, 42, 127),
        (112, 36, 149),
    ];

    for &(tx, th, seed) in &trees {
        let top_y = ground_y - th;
        fb.rect(tx, top_y + 4, 2, th - 2, dark);
        let tiers = (th / 5).clamp(5, 13);
        for tier in 0..tiers {
            let tf = tier as f32 / tiers as f32;
            let ty = top_y + 2 + (tf * (th - 6) as f32).round() as i32;
            let max_bw = (2.0 + tf * (th as f32 * 0.25)).round() as i32;
            let asym =
                ((hash_u32(seed.wrapping_add((tier as u32).wrapping_mul(17))) % 3) as i32) - 1;
            for dy in 0..5 {
                let y = ty + dy;
                if y > ground_y {
                    break;
                }
                let bw = ((max_bw as f32) * (dy as f32 + 1.0) / 5.0).round() as i32;
                let left = tx - bw + asym.min(0);
                let right = tx + bw + asym.max(0);
                for x in left..=right {
                    let c = if dy == 0 && env.snow_cover > 0.25 {
                        lit.lerp(snow, (env.snow_cover * 0.85).clamp(0.0, 0.9))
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
}

/// Calm hazy harbor bay surface stretching behind the timber pier and moored galley.
fn draw_harbor_bay_backdrop(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    x0: i32,
    x1: i32,
    top_y: i32,
    water_y: i32,
) {
    let span = (water_y - top_y).max(1) as f32;
    let far_water = env.sky_horizon.lerp(pal.water_tint.mul(env.ambient), 0.34);
    let near_water = pal
        .water_tint
        .mul(env.ambient)
        .lerp(env.sky_horizon, 0.26);
    let ice_tint = Rgb::hex(0xa8c2dc).mul(env.ambient);
    let glint_col = env.sky_horizon.lerp(Rgb::hex(0xe4f0fa), 0.35);

    for y in top_y..water_y {
        let fy = (y - top_y) as f32 / span;
        let mut row_col = far_water.lerp(near_water, fy.powf(0.85));
        if env.frozen {
            row_col = row_col.lerp(ice_tint, 0.32);
        }
        let shimmer = if env.frozen {
            0.0
        } else {
            ((y as f32 * 0.9 - env.t * 1.35).rem_euclid(TAU).sin() * 0.5 + 0.5).powi(5) * 0.14
        };
        for x in x0..x1 {
            let mut c = row_col;
            if shimmer > 0.02 {
                let xm = ((x as f32 * 0.06 + y as f32 * 0.9 + env.t * 0.7)
                    .rem_euclid(TAU)
                    .sin()
                    * 0.5
                    + 0.5)
                    .powi(3);
                c = c.lerp(glint_col, shimmer * xm);
            }
            if y == top_y {
                fb.blend(x, y, c, 0.65);
            } else {
                fb.set(x, y, c);
            }
        }
    }
}

/// Dressed stone cobble apron & heavy corner bulkhead where the stone quay meets the open bay.
fn draw_quay_stonework_edge(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    water_y: i32,
) {
    let s_lit = pal.stone_lit.mul(env.ambient);
    let s_shd = pal.stone_shd.mul(env.ambient);
    let s_dark = s_shd.scale(0.66);
    let moss = pal.moss.mul(env.ambient);
    let snow = Rgb::hex(0xdce8f4).mul(env.ambient);

    // Flat paved granite quay coping along the wharf apron (`x = 28..QUAY_END_X`)
    for x in 28..QUAY_END_X {
        let joint = (x - 28).rem_euclid(9) == 0;
        let n = hash01((x as u32).wrapping_mul(61).wrapping_add(19));
        let top_c = if env.snow_cover > 0.22 && n > 0.32 {
            s_lit.lerp(snow, (env.snow_cover * 0.85).clamp(0.0, 0.9))
        } else if joint {
            s_dark
        } else {
            s_lit.scale(0.92 + n * 0.14)
        };
        fb.set(x, QUAY_Y, top_c);
        fb.set(x, QUAY_Y + 1, if joint { s_dark } else { s_lit.scale(0.84) });
        fb.set(x, QUAY_Y + 2, s_shd);
    }

    // Heavy dressed cornerstone bulkhead wall (`x = 161..170, y = QUAY_Y..water_y`)
    for y in QUAY_Y..water_y {
        let row = (y - QUAY_Y) / 3;
        let in_row = (y - QUAY_Y) % 3;
        let edge_x = if y > water_y - 3 { 170 } else { 169 };
        for x in 161..edge_x {
            let is_edge = x == edge_x - 1;
            let is_mortar = in_row == 0 || (x == 164 && row.rem_euclid(2) == 0);
            let col = if is_edge || is_mortar {
                s_dark
            } else if y == QUAY_Y {
                if env.snow_cover > 0.25 { snow } else { s_lit }
            } else if y > water_y - 4 {
                s_shd.lerp(moss, 0.55)
            } else if in_row == 1 {
                s_lit.scale(0.94)
            } else {
                s_shd.lerp(s_lit, 0.35)
            };
            fb.set(x, y, col);
        }
    }

    // Iron mooring ring bolted into the stone bulkhead face
    let iron = Rgb::hex(0x272a30).mul(env.ambient);
    let iron_hi = Rgb::hex(0x5a606c).mul(env.ambient);
    fb.rect(164, QUAY_Y + 4, 2, 2, iron_hi);
    fb.set(163, QUAY_Y + 6, iron);
    fb.set(166, QUAY_Y + 6, iron);
    fb.rect(164, QUAY_Y + 7, 2, 1, iron);

    // Timber bumper piling bolted right against the stone quay corner
    let timber = Rgb::hex(0x4b382a).mul(env.ambient);
    let timber_hi = Rgb::hex(0x6d5440).mul(env.ambient);
    let timber_wet = Rgb::hex(0x272d22).mul(env.ambient);
    for y in (QUAY_Y - 2)..water_y {
        let is_wet = y >= water_y - 4;
        fb.set(169, y, if is_wet { timber_wet } else { timber.scale(0.8) });
        fb.set(170, y, if is_wet { timber_wet } else { timber });
        fb.set(
            171,
            y,
            if is_wet {
                timber_wet.scale(1.1)
            } else {
                timber_hi
            },
        );
    }
    fb.rect(
        169,
        QUAY_Y - 2,
        3,
        1,
        if env.snow_cover > 0.25 { snow } else { timber_hi },
    );
}

// ---------------------------------------------------------------------------
// Hero Landmark 1: Harbor Belltower & Boathouse
// ---------------------------------------------------------------------------

fn draw_boathouse_and_belltower(
    fb: &mut FrameBuf,
    w: &EffectiveWeather,
    env: &SceneEnv,
    pal: &KingdomPalette,
    lit: bool,
    lamp_glow: f32,
) {
    let stone_lit = pal.stone_lit.mul(env.ambient);
    let stone_shd = pal.stone_shd.mul(env.ambient);
    let stone_dark = stone_shd.scale(0.68);
    let moss = pal.moss.mul(env.ambient);
    let plaster_lit = Rgb::hex(0xc6ba9e).mul(env.ambient);
    let plaster_shd = Rgb::hex(0x948973).mul(env.ambient);
    let oak_dark = Rgb::hex(0x3a2a20).mul(env.ambient);
    let oak_mid = Rgb::hex(0x5b4231).mul(env.ambient);
    let oak_hi = Rgb::hex(0x7c5c43).mul(env.ambient);
    let slate_lit = Rgb::hex(0x4a5d6e).mul(env.ambient);
    let slate_mid = Rgb::hex(0x32414f).mul(env.ambient);
    let slate_shd = Rgb::hex(0x212c37).mul(env.ambient);
    let snow = Rgb::hex(0xdce8f4).mul(env.ambient);
    let snow_shd = Rgb::hex(0x9cb3cc).mul(env.ambient);
    let iron = Rgb::hex(0x25282e).mul(env.ambient);

    // ---- 1. Curling Chimney Smoke (drawn behind roof ridge & chimney cap) ----
    draw_chimney_smoke(fb, w, env, 45, 111);

    // ---- 2. Stone Chimney Stack (`x = 41..49, y = 112..138`) ----
    for y in 113i32..138 {
        for x in 41i32..49 {
            let n = hash01((x as u32).wrapping_mul(41) ^ (y as u32).wrapping_mul(73));
            let c = if x == 41 || (y - 113).rem_euclid(4) == 0 {
                stone_dark
            } else if x >= 47 {
                stone_lit.scale(0.95 + n * 0.1)
            } else {
                stone_shd.lerp(stone_lit, 0.3 + n * 0.3)
            };
            fb.set(x, y, c);
        }
    }
    fb.rect(40, 111, 10, 2, stone_lit);
    fb.rect(41, 113, 8, 1, stone_dark);
    if env.snow_cover > 0.25 {
        fb.rect(40, 110, 10, 1, snow);
    }

    // ---- 3. Main Boathouse / Harbor Tavern (`x = 32..106, y = 148..QUAY_Y`) ----
    // Lower dressed stone foundation plinth (`y = 171..QUAY_Y`)
    for y in 171i32..QUAY_Y {
        let row = (y - 171) / 3;
        let in_row = (y - 171) % 3;
        let off: i32 = if row.rem_euclid(2) == 0 { 0 } else { 4 };
        for x in 32i32..106 {
            let bx = (x + off).rem_euclid(8);
            let bid = (x + off).div_euclid(8);
            let n = hash01((bid as u32).wrapping_mul(89) ^ (row as u32).wrapping_mul(37));
            let c = if in_row == 0 || bx == 0 {
                stone_dark
            } else if y >= QUAY_Y - 3 && n > 0.56 {
                moss
            } else if in_row == 1 {
                stone_lit.scale(0.9 + n * 0.16)
            } else {
                stone_shd.lerp(stone_lit, 0.25 + n * 0.35)
            };
            fb.set(x, y, c);
        }
    }

    // Upper half-timbered tavern story (`x = 34..105, y = 148..171`)
    for y in 148..171 {
        for x in 34..105 {
            let n = hash01((x as u32).wrapping_mul(53) ^ (y as u32).wrapping_mul(97));
            let shade = if y < 151 { 0.80 } else { 0.92 + n * 0.12 };
            let base = if x < 40 { plaster_shd } else { plaster_lit };
            fb.set(x, y, base.scale(shade));
        }
    }

    // Horizontal & vertical dark oak timber framing beams
    fb.rect(33, 170, 73, 2, oak_dark);
    fb.rect(33, 170, 73, 1, oak_mid);
    fb.rect(34, 148, 71, 2, oak_dark);
    for &post_x in &[34, 56, 73, 102] {
        fb.rect(post_x, 148, 3, 23, oak_dark);
        fb.rect(post_x + 2, 149, 1, 21, oak_mid);
    }
    // Diagonal timber knee-braces
    fb.line(37, 150, 42, 156, oak_dark, 1.0);
    fb.line(55, 150, 50, 156, oak_dark, 1.0);
    fb.line(76, 150, 81, 156, oak_dark, 1.0);
    fb.line(101, 150, 96, 156, oak_dark, 1.0);

    // Arched boathouse cargo double-door (`x = 77..97, y = 160..QUAY_Y`)
    for y in 160..QUAY_Y {
        let dy = y - 160;
        let inset = match dy {
            0 => 4,
            1 => 2,
            2 => 1,
            _ => 0,
        };
        let lx = 77 + inset;
        let rx = 97 - inset;
        fb.set(lx - 1, y, stone_lit);
        fb.set(rx, y, stone_lit);
        if dy == 0 {
            fb.rect(lx, y - 1, rx - lx, 1, stone_lit);
        }
        for x in lx..rx {
            let seam = (x - 77).rem_euclid(4) == 0 || x == 87;
            let c = if seam {
                oak_dark
            } else if (x - 77).rem_euclid(4) == 3 {
                oak_hi.scale(0.88)
            } else {
                oak_mid
            };
            fb.set(x, y, c);
        }
    }
    // Iron strap hinges & brass ring handles on boathouse doors
    fb.rect(78, 166, 5, 1, iron);
    fb.rect(78, 175, 5, 1, iron);
    fb.rect(91, 166, 5, 1, iron);
    fb.rect(91, 175, 5, 1, iron);
    fb.set(85, 172, Rgb::hex(0xa88a48).mul(env.ambient));
    fb.set(89, 172, Rgb::hex(0xa88a48).mul(env.ambient));

    // Glowing amber tavern windows on main floor
    draw_glow_window(fb, env, pal, 41, 157, 11, 9, lit, lamp_glow, 17);
    draw_glow_window(fb, env, pal, 60, 157, 10, 9, lit, lamp_glow, 31);

    // Small warm sconce lantern mounted above boathouse door lintel
    fb.rect(86, 153, 2, 2, iron);
    if lit || lamp_glow > 0.1 {
        let fl = 0.88 + 0.12 * (env.t * 6.8 + 1.1).rem_euclid(TAU).sin();
        let boost = if lit { 1.0 } else { lamp_glow };
        draw_glow_halo(fb, 87, 156, 16, pal.flame_outer, 0.24 * fl * boost);
        draw_glow_halo(fb, 87, 156, 7, pal.flame_core, 0.42 * fl * boost);
        fb.rect(86, 155, 2, 2, pal.flame_outer);
        fb.set(87, 155, pal.flame_core);
    } else {
        fb.rect(86, 155, 2, 2, Rgb::hex(0x6c7c88).mul(env.ambient));
    }

    // ---- 4. Pitched Slate Roof (`x = 27..108, y = 126..150`) ----
    let roof_top = 126;
    let roof_bot = 149;
    for y in roof_top..=roof_bot {
        let frac = (y - roof_top) as f32 / (roof_bot - roof_top) as f32;
        let lx = (36.0 - frac * 10.0).round() as i32;
        let rx = (103.0 + frac * 5.0).round() as i32;
        let course = (y - roof_top) % 3;
        for x in lx..=rx {
            let shingle_gap = (x + ((y - roof_top) / 3) * 3).rem_euclid(5) == 0;
            let n = hash01((x as u32).wrapping_mul(31) ^ (y as u32).wrapping_mul(83));
            let base = if y == roof_top || y == roof_top + 1 {
                slate_lit.scale(1.12)
            } else if course == 0 || shingle_gap {
                slate_shd
            } else if course == 1 {
                slate_lit.scale(0.94 + n * 0.12)
            } else {
                slate_mid.scale(0.95 + n * 0.1)
            };
            let c = if env.snow_cover > 0.20
                && (y <= roof_top + 4
                    || (y >= roof_bot - 2 && n > 0.35)
                    || (frac < 0.45 && n > 0.55))
            {
                base.lerp(
                    if y <= roof_top + 2 { snow } else { snow_shd },
                    (env.snow_cover * 0.88).clamp(0.0, 0.92),
                )
            } else {
                base
            };
            fb.set(x, y, c);
        }
    }
    // Overhanging timber eaves trim + winter icicles
    fb.rect(26, roof_bot + 1, 83, 1, oak_dark);
    if env.snow_cover > 0.35 {
        for x in (28..106).step_by(6) {
            let ih = 2 + (hash_u32((x as u32).wrapping_mul(29)) % 3) as i32;
            fb.rect_blend(x, roof_bot + 2, 1, ih, Rgb::hex(0xd8eeff), 0.72);
        }
    }

    // Cozy timber-framed gable dormer (`x = 55..74, y = 130..147`)
    for dy in 0..7 {
        let half = dy + 2;
        for x in (64 - half)..=(64 + half) {
            let edge = x == 64 - half || x == 64 + half || dy == 0;
            let c = if edge {
                if env.snow_cover > 0.25 && dy <= 2 {
                    snow
                } else {
                    oak_hi
                }
            } else {
                slate_mid
            };
            fb.set(x, 130 + dy, c);
        }
    }
    fb.rect(58, 137, 13, 10, plaster_shd);
    fb.rect(57, 137, 1, 10, oak_dark);
    fb.rect(71, 137, 1, 10, oak_dark);
    draw_glow_window(fb, env, pal, 60, 138, 9, 7, lit, lamp_glow, 47);

    // ---- 5. Harbor Belltower (`x = 104..134, y = 66..QUAY_Y`) ----
    // Lower stone tower shaft (`y = 144..QUAY_Y`)
    for y in 144..QUAY_Y {
        let row = (y - 144) / 4;
        let in_row = (y - 144) % 4;
        let off: i32 = if row.rem_euclid(2) == 0 { 0 } else { 4 };
        for x in 104i32..134 {
            let is_quoin = !(107..131).contains(&x);
            let bx = (x + off).rem_euclid(8);
            let n = hash01((x as u32).wrapping_mul(71) ^ (row as u32).wrapping_mul(43));
            let c = if in_row == 0 || (bx == 0 && !is_quoin) {
                stone_dark
            } else if is_quoin {
                if row.rem_euclid(2) == 0 {
                    stone_lit.scale(1.04)
                } else {
                    stone_shd.lerp(stone_lit, 0.5)
                }
            } else if y >= QUAY_Y - 3 && n > 0.52 {
                moss
            } else if x > 122 {
                stone_lit.scale(0.95 + n * 0.12)
            } else {
                stone_shd.lerp(stone_lit, 0.30 + n * 0.30)
            };
            fb.set(x, y, c);
        }
    }
    // Stone stringcourse ledge at y = 143..145
    fb.rect(103, 143, 32, 2, stone_lit);
    fb.rect(103, 145, 32, 1, stone_dark);

    // Narrow tower watch slit window (`x = 117..121, y = 154..164`)
    draw_glow_window(fb, env, pal, 117, 154, 5, 10, lit, lamp_glow, 61);

    // Upper timber-and-stone watch room (`x = 105..133, y = 117..143`)
    for y in 117..143 {
        for x in 105..133 {
            let n = hash01((x as u32).wrapping_mul(47) ^ (y as u32).wrapping_mul(67));
            let base = if x > 123 { plaster_lit } else { plaster_shd };
            fb.set(x, y, base.scale(0.90 + n * 0.14));
        }
    }
    // Heavy oak corner columns & bracing on upper watch room
    fb.rect(105, 117, 3, 26, oak_dark);
    fb.rect(130, 117, 3, 26, oak_dark);
    fb.rect(132, 118, 1, 24, oak_hi);
    fb.rect(104, 116, 30, 2, oak_mid);
    fb.rect(104, 118, 30, 1, oak_dark);
    fb.line(108, 119, 113, 125, oak_dark, 1.0);
    fb.line(129, 119, 124, 125, oak_dark, 1.0);

    // Glowing watch-room window (`x = 115..123, y = 125..135`)
    draw_glow_window(fb, env, pal, 115, 125, 9, 10, lit, lamp_glow, 79);

    // ---- 6. Open Timber Belfry & Hanging Swaying Bronze Bell (`y = 95..116`) ----
    fb.rect(107, 95, 24, 4, oak_dark);
    fb.rect(106, 95, 3, 21, oak_dark);
    fb.rect(108, 96, 1, 19, oak_mid);
    fb.rect(129, 95, 3, 21, oak_dark);
    fb.rect(131, 96, 1, 19, oak_hi);
    fb.line(109, 99, 113, 96, oak_dark, 1.0);
    fb.line(128, 99, 124, 96, oak_dark, 1.0);
    // Low timber belfry railing (`y = 113..116`)
    fb.rect(109, 113, 20, 1, oak_hi);
    for bx in (110..128).step_by(3) {
        fb.rect(bx, 114, 1, 2, oak_mid);
    }

    // Warm belfry beacon glow behind/above the bronze bell
    if lit || lamp_glow > 0.1 {
        let fl = 0.90 + 0.10 * (env.t * 5.2 + 0.7).rem_euclid(TAU).sin();
        let boost = if lit { 0.95 } else { lamp_glow * 0.7 };
        draw_glow_halo(fb, 119, 104, 24, pal.flame_outer, 0.22 * fl * boost);
        draw_glow_halo(fb, 119, 103, 10, pal.flame_core, 0.36 * fl * boost);
    }

    // Hanging bronze bell with subtle breeze sway
    let bell_sway = ((env.t * 1.15).rem_euclid(TAU).sin() * 1.05).round() as i32;
    let bx = 119 + bell_sway;
    fb.rect(114, 98, 10, 2, oak_mid);
    fb.rect(118, 97, 2, 4, iron);

    let bronze_lit = Rgb::hex(0xd6aa5e)
        .mul(env.ambient)
        .lerp(pal.flame_core, if lit { 0.34 } else { 0.0 });
    let bronze_mid = Rgb::hex(0x9a743b)
        .mul(env.ambient)
        .lerp(pal.flame_outer, if lit { 0.22 } else { 0.0 });
    let bronze_shd = Rgb::hex(0x5a4324).mul(env.ambient);

    let bell_rows: [(i32, i32); 9] = [
        (101, 2),
        (102, 2),
        (103, 3),
        (104, 3),
        (105, 3),
        (106, 4),
        (107, 4),
        (108, 5),
        (109, 5),
    ];
    for &(by, hw) in &bell_rows {
        for dx in -hw..=hw {
            let c = if dx >= hw - 1 {
                bronze_lit
            } else if dx <= -hw + 1 {
                bronze_shd
            } else {
                bronze_mid
            };
            fb.set(bx + dx, by, c);
        }
    }
    fb.rect(bx - 5, 110, 11, 1, bronze_shd);
    fb.rect(bx - 1, 110, 3, 2, bronze_lit);

    // ---- 7. Steep Pyramidal Slate Belltower Spire (`y = 66..95`) ----
    let spire_top = 66;
    let spire_bot = 95;
    for y in spire_top..=spire_bot {
        let frac = (y - spire_top) as f32 / (spire_bot - spire_top) as f32;
        let hw = (1.0 + frac * 17.5).round() as i32;
        let course = (y - spire_top) % 3;
        for dx in -hw..=hw {
            let x = 119 + dx;
            let n = hash01((x as u32).wrapping_mul(37) ^ (y as u32).wrapping_mul(59));
            let base = if dx == hw || dx == hw - 1 {
                slate_lit.scale(1.15)
            } else if course == 0 {
                slate_shd
            } else if dx > 0 {
                slate_lit.scale(0.92 + n * 0.14)
            } else {
                slate_mid.scale(0.9 + n * 0.1)
            };
            let c = if env.snow_cover > 0.20
                && (y <= spire_top + 8 || (dx > 0 && n > 0.42) || y >= spire_bot - 1)
            {
                base.lerp(snow, (env.snow_cover * 0.85).clamp(0.0, 0.90))
            } else {
                base
            };
            fb.set(x, y, c);
        }
    }
    // Spire eaves trim & wrought-iron weathervane finial
    fb.rect(101, spire_bot + 1, 37, 1, oak_dark);
    fb.rect(119, 57, 1, 10, iron);
    fb.rect(115, 61, 9, 1, iron);
    fb.set(124, 60, iron);
    fb.set(124, 62, iron);
    fb.set(115, 60, Rgb::hex(0xc99c4c).mul(env.ambient));
}

/// Renders a cozy mullioned amber-glowing timber casement window.
#[allow(clippy::too_many_arguments)]
fn draw_glow_window(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    lit: bool,
    lamp_glow: f32,
    seed: u32,
) {
    let frame = Rgb::hex(0x2e2119).mul(env.ambient);
    let sill = Rgb::hex(0x634b39).mul(env.ambient);
    let glass_day = Rgb::hex(0x3a4d5c)
        .mul(env.ambient)
        .lerp(env.sky_horizon, 0.24);
    let snow = Rgb::hex(0xdce8f4).mul(env.ambient);

    fb.rect(x - 1, y - 1, w + 2, h + 2, frame);
    if lit || lamp_glow > 0.1 {
        let phase = hash01(seed) * TAU;
        let flick = 0.92 + 0.08 * (env.t * 4.5 + phase).rem_euclid(TAU).sin();
        let boost = if lit { 1.0 } else { lamp_glow * 0.65 };
        let cx = x + w / 2;
        let cy = y + h / 2;
        draw_glow_halo(fb, cx, cy, (w + h) + 6, pal.flame_outer, 0.19 * flick * boost);
        draw_glow_halo(
            fb,
            cx,
            cy,
            (w + h) / 2 + 2,
            pal.flame_core,
            0.24 * flick * boost,
        );

        let pane_top = pal
            .flame_outer
            .lerp(pal.flame_core, 0.35)
            .scale(boost.max(0.55));
        let pane_bot = pal.flame_core.scale(boost.max(0.65));
        for py in 0..h {
            let fy = py as f32 / h.max(1) as f32;
            let row_c = pane_top.lerp(pane_bot, fy * 0.78);
            for px in 0..w {
                fb.set(x + px, y + py, row_c);
            }
        }
    } else {
        fb.rect(x, y, w, h, glass_day);
        fb.set(x + 1, y + 1, env.sky_horizon.lerp(Rgb::hex(0xffffff), 0.25));
    }

    // Timber cross mullions
    fb.rect(x + w / 2, y, 1, h, frame);
    if h >= 7 {
        fb.rect(x, y + h / 2, w, 1, frame);
    }
    // Projecting wooden windowsill (+ snow dusting in winter)
    fb.rect(x - 2, y + h + 1, w + 4, 2, sill);
    if env.snow_cover > 0.25 {
        fb.rect(x - 1, y + h, w + 2, 1, snow);
    }
}

/// Smooth curling chimney smoke puffs rising from the boathouse hearth.
fn draw_chimney_smoke(
    fb: &mut FrameBuf,
    w: &EffectiveWeather,
    env: &SceneEnv,
    origin_x: i32,
    origin_y: i32,
) {
    let smoke_col = Rgb::hex(0xc9d2dc)
        .mul(env.ambient)
        .lerp(env.sky_horizon, 0.42);
    let wind_drift = 14.0 + (w.wind_kmh * 0.65).clamp(0.0, 26.0);

    for i in 0..12u32 {
        let s = i.wrapping_mul(43).wrapping_add(17);
        let life = (env.t * 0.21 + i as f32 / 12.0).rem_euclid(1.0);
        let curl = (life * 6.5 + hash01(s) * TAU).sin() * (1.8 + life * 4.5);
        let sx = origin_x + (life * wind_drift + curl).round() as i32;
        let sy = origin_y - (life * 44.0).round() as i32;
        let r = (1.2 + life * 3.8).round() as i32;
        let fade_in = (life * 5.0).min(1.0);
        let fade_out = (1.0 - life).powf(1.3);
        let alpha = fade_in * fade_out * 0.34;
        fb.disc(sx, sy, r, smoke_col, alpha);
    }
}

// ---------------------------------------------------------------------------
// Hero Landmark 2: Weathered Timber-Piling Medieval Pier, Cargo & Loading Crane
// ---------------------------------------------------------------------------

fn draw_timber_pier(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    water_y: i32,
    lamp_glow: f32,
) {
    let wood_dark = Rgb::hex(0x36281f).mul(env.ambient);
    let wood_mid = Rgb::hex(0x554032).mul(env.ambient);
    let wood_lit = Rgb::hex(0x765c48).mul(env.ambient);
    let wood_wet = Rgb::hex(0x232a21).mul(env.ambient);
    let snow = Rgb::hex(0xdce8f4).mul(env.ambient);

    // 1. Diagonal cross-bracing timbers behind the main pilings (`x = 176..320`)
    let pilings: [i32; 7] = [176, 200, 224, 248, 272, 296, 320];
    for pair in pilings.windows(2) {
        let x0 = pair[0] + 2;
        let x1 = pair[1] - 1;
        fb.line(x0, PIER_Y + 4, x1, water_y - 2, wood_dark, 0.92);
        fb.line(x1, PIER_Y + 4, x0, water_y - 2, wood_dark.scale(0.85), 0.85);
    }

    // 2. Heavy vertical weathered timber pilings plunging down to `water_y`
    for &px in &pilings {
        for y in (PIER_Y + 3)..water_y {
            let wet = y >= water_y - 4;
            let shadow_top = y <= PIER_Y + 5;
            let k = if shadow_top { 0.72 } else { 1.0 };
            fb.set(px - 2, y, if wet { wood_wet } else { wood_dark.scale(k) });
            fb.set(px - 1, y, if wet { wood_wet } else { wood_dark.scale(k) });
            fb.set(
                px,
                y,
                if wet {
                    wood_wet.scale(1.12)
                } else {
                    wood_mid.scale(k)
                },
            );
            fb.set(
                px + 1,
                y,
                if wet {
                    wood_wet.scale(1.2)
                } else {
                    wood_lit.scale(k)
                },
            );
        }
        fb.rect_blend(px - 3, water_y - 1, 6, 1, Rgb::hex(0x060b10), 0.45);
    }

    // 3. Horizontal under-deck timber stringer beam & drop shadow
    fb.rect(
        PIER_START_X + 2,
        PIER_Y + 3,
        PIER_END_X - PIER_START_X - 2,
        2,
        wood_dark,
    );
    fb.rect(
        PIER_START_X + 2,
        PIER_Y + 3,
        PIER_END_X - PIER_START_X - 2,
        1,
        wood_mid.scale(0.82),
    );
    fb.rect_blend(
        QUAY_END_X,
        PIER_Y + 5,
        PIER_END_X - QUAY_END_X,
        2,
        Rgb::hex(0x070c12),
        0.34,
    );

    // 4. Planked wooden pier deck (`x = PIER_START_X..=PIER_END_X, y = PIER_Y..PIER_Y+3`)
    for x in PIER_START_X..=PIER_END_X {
        let gap = (x - PIER_START_X).rem_euclid(7) == 0;
        let plank_id = (x - PIER_START_X).div_euclid(7);
        let n = hash01((plank_id as u32).wrapping_mul(83).wrapping_add(13));
        let top_c = if gap {
            wood_dark
        } else if env.snow_cover > 0.24 && n > 0.36 {
            wood_lit.lerp(snow, (env.snow_cover * 0.80).clamp(0.0, 0.88))
        } else {
            wood_lit.scale(0.88 + n * 0.22)
        };
        fb.set(x, PIER_Y, top_c);
        fb.set(
            x,
            PIER_Y + 1,
            if gap {
                wood_dark
            } else {
                wood_mid.scale(0.92 + n * 0.14)
            },
        );
        fb.set(x, PIER_Y + 2, wood_dark);
    }

    // Two timber boarding steps linking the stone quay (`QUAY_Y`) onto the pier deck (`PIER_Y`)
    fb.rect(160, QUAY_Y - 2, 6, 2, wood_mid);
    fb.rect(160, QUAY_Y - 2, 6, 1, wood_lit);
    fb.rect(162, QUAY_Y - 4, 5, 2, wood_mid);
    fb.rect(162, QUAY_Y - 4, 5, 1, wood_lit);

    // 5. Low weathered mooring bollards along the pier edge
    for &bx in &[167, 214, 274, 320] {
        fb.rect(bx - 1, PIER_Y - 4, 3, 4, wood_dark);
        fb.rect(bx + 1, PIER_Y - 4, 1, 4, wood_lit);
        fb.rect(
            bx - 2,
            PIER_Y - 5,
            5,
            1,
            if env.snow_cover > 0.30 { snow } else { wood_lit },
        );
    }

    // 6. Warm golden bounce light on the pier planks & bay water directly under pier lanterns
    if lamp_glow > 0.05 {
        for &lx in &[183i32, 237, 321] {
            for dx in -16i32..=16 {
                let fall = 1.0 - (dx.abs() as f32 / 17.0);
                let a = fall * fall * 0.26 * lamp_glow;
                fb.add_blend(lx + dx, PIER_Y, pal.flame_outer, a);
                fb.add_blend(lx + dx, PIER_Y + 1, pal.flame_outer, a * 0.6);
            }
            for y in (water_y - 6)..water_y {
                let vf = (y - (water_y - 6)) as f32 / 6.0;
                for dx in -14i32..=14 {
                    let hf = 1.0 - (dx.abs() as f32 / 15.0);
                    let a = hf * hf * (0.35 + vf * 0.65) * 0.16 * lamp_glow;
                    fb.add_blend(lx + dx, y, pal.flame_outer, a);
                }
            }
        }
    }
}

/// Wooden cargo barrels, crates & coiled harbor rope arranged along the quay and pier.
fn draw_pier_cargo(fb: &mut FrameBuf, env: &SceneEnv) {
    // Barrels stacked right on the open stone quay apron beside the belltower
    draw_barrel(fb, env, 146, QUAY_Y, 7, 9);
    draw_barrel(fb, env, 154, QUAY_Y, 7, 9);
    draw_barrel(fb, env, 150, QUAY_Y - 9, 7, 8);
    // Mid-pier barrels
    draw_barrel(fb, env, 200, PIER_Y, 7, 9);
    draw_barrel(fb, env, 207, PIER_Y, 6, 8);

    // Stacked wooden crates on pier
    draw_crate(fb, env, 186, PIER_Y, 10, 9);
    draw_crate(fb, env, 189, PIER_Y - 9, 8, 7);
    draw_crate(fb, env, 289, PIER_Y, 11, 9);
    draw_crate(fb, env, 300, PIER_Y, 8, 7);
    draw_crate(fb, env, 293, PIER_Y - 9, 8, 7);

    // Coiled harbor rope beside bollards
    draw_rope_coil(fb, env, 219, PIER_Y);
    draw_rope_coil(fb, env, 309, PIER_Y);
}

fn draw_barrel(fb: &mut FrameBuf, env: &SceneEnv, x: i32, base_y: i32, w: i32, h: i32) {
    let stave_dark = Rgb::hex(0x463020).mul(env.ambient);
    let stave_mid = Rgb::hex(0x6d4a30).mul(env.ambient);
    let stave_lit = Rgb::hex(0x8f6442).mul(env.ambient);
    let hoop = Rgb::hex(0x282b31).mul(env.ambient);
    let snow = Rgb::hex(0xdce8f4).mul(env.ambient);

    for dy in 0..h {
        let y = base_y - h + dy;
        let bulge = if dy == 0 || dy == h - 1 { 1 } else { 0 };
        let is_hoop = dy == 2 || dy == h - 3;
        for dx in bulge..(w - bulge) {
            let c = if is_hoop {
                hoop
            } else if dx == w - bulge - 1 {
                stave_lit
            } else if dx == bulge || dx.rem_euclid(2) == 0 {
                stave_dark
            } else {
                stave_mid
            };
            fb.set(x + dx, y, c);
        }
    }
    if env.snow_cover > 0.30 {
        fb.rect(x + 1, base_y - h - 1, (w - 2).max(1), 1, snow);
    }
}

fn draw_crate(fb: &mut FrameBuf, env: &SceneEnv, x: i32, base_y: i32, w: i32, h: i32) {
    let frame = Rgb::hex(0x523b28).mul(env.ambient);
    let lit = Rgb::hex(0x886747).mul(env.ambient);
    let plank = Rgb::hex(0x6e5137).mul(env.ambient);
    let shd = Rgb::hex(0x3a291c).mul(env.ambient);
    let snow = Rgb::hex(0xdce8f4).mul(env.ambient);

    let top = base_y - h;
    fb.rect(x, top, w, h, plank);
    for dy in (2..h - 1).step_by(2) {
        fb.rect(x + 1, top + dy, w - 2, 1, shd);
    }
    fb.line(x + 1, top + 1, x + w - 2, base_y - 2, frame, 1.0);
    fb.rect(x, top, w, 1, lit);
    fb.rect(x, base_y - 1, w, 1, shd);
    fb.rect(x, top, 1, h, frame);
    fb.rect(x + w - 1, top, 1, h, lit);
    if env.snow_cover > 0.30 {
        fb.rect(x, top - 1, w, 1, snow);
    }
}

fn draw_rope_coil(fb: &mut FrameBuf, env: &SceneEnv, x: i32, base_y: i32) {
    let rope_lit = Rgb::hex(0xb89c6c).mul(env.ambient);
    let rope_mid = Rgb::hex(0x8c734c).mul(env.ambient);
    let rope_shd = Rgb::hex(0x594830).mul(env.ambient);

    fb.rect(x, base_y - 1, 9, 1, rope_shd);
    fb.rect(x + 1, base_y - 2, 7, 1, rope_mid);
    fb.rect(x + 2, base_y - 3, 5, 1, rope_lit);
    fb.set(x + 4, base_y - 2, rope_shd);
    fb.set(x - 1, base_y - 1, rope_mid);
    fb.set(x - 2, base_y - 1, rope_shd);
}

/// Braced medieval timber harbor loading crane with spoked windlass wheel & swaying slung crate.
fn draw_timber_crane(fb: &mut FrameBuf, env: &SceneEnv, mast_x: i32, deck_y: i32) {
    let oak_dark = Rgb::hex(0x37271d).mul(env.ambient);
    let oak_mid = Rgb::hex(0x5a412e).mul(env.ambient);
    let oak_hi = Rgb::hex(0x7c5b41).mul(env.ambient);
    let iron = Rgb::hex(0x282b33).mul(env.ambient);
    let rope = Rgb::hex(0xa88f64).mul(env.ambient);
    let snow = Rgb::hex(0xdce8f4).mul(env.ambient);

    let mast_top = deck_y - 48; // y = 131
    let boom_tip_x = mast_x + 34; // x = 282
    let boom_tip_y = mast_top - 8; // y = 123

    // Triangular timber base support struts
    fb.line(mast_x - 10, deck_y - 1, mast_x, deck_y - 16, oak_dark, 1.0);
    fb.line(mast_x - 9, deck_y - 1, mast_x, deck_y - 15, oak_mid, 1.0);
    fb.line(mast_x + 13, deck_y - 1, mast_x + 3, deck_y - 16, oak_dark, 1.0);
    fb.line(mast_x + 12, deck_y - 1, mast_x + 3, deck_y - 15, oak_hi, 1.0);

    // Vertical main crane timber mast
    fb.rect(mast_x, mast_top, 4, deck_y - mast_top, oak_dark);
    fb.rect(mast_x + 1, mast_top + 1, 2, deck_y - mast_top - 1, oak_mid);
    fb.rect(mast_x + 3, mast_top + 1, 1, deck_y - mast_top - 1, oak_hi);
    fb.rect(mast_x, mast_top + 2, 4, 2, iron);
    fb.rect(mast_x, deck_y - 18, 4, 2, iron);

    // Angled crane jib boom + compression strut + iron tie cable
    fb.line(mast_x + 2, mast_top + 6, boom_tip_x, boom_tip_y, oak_dark, 1.0);
    fb.line(mast_x + 2, mast_top + 5, boom_tip_x, boom_tip_y - 1, oak_hi, 1.0);
    fb.line(mast_x + 3, mast_top + 22, mast_x + 22, mast_top - 1, oak_mid, 1.0);
    fb.line(mast_x + 2, mast_top, boom_tip_x - 1, boom_tip_y - 1, iron, 0.85);
    if env.snow_cover > 0.30 {
        fb.line(mast_x + 5, mast_top + 3, boom_tip_x - 2, boom_tip_y - 2, snow, 0.78);
    }

    // Spoked wooden hoist windlass wheel mounted at mast side
    let wcx = mast_x - 4;
    let wcy = deck_y - 14;
    for a_idx in 0..16u32 {
        let ang = (a_idx as f32 / 16.0) * TAU;
        let wx = wcx + (ang.cos() * 5.0).round() as i32;
        let wy = wcy + (ang.sin() * 5.0).round() as i32;
        fb.set(wx, wy, if wy < wcy { oak_hi } else { oak_dark });
    }
    fb.line(wcx - 4, wcy, wcx + 4, wcy, oak_mid, 1.0);
    fb.line(wcx, wcy - 4, wcx, wcy + 4, oak_mid, 1.0);
    fb.rect(wcx - 1, wcy - 1, 2, 2, iron);

    // Hoist rope from windlass up to jib pulley and down to swaying slung cargo crate
    fb.line(wcx + 2, wcy - 3, boom_tip_x - 1, boom_tip_y + 1, rope, 0.78);
    fb.rect(boom_tip_x - 1, boom_tip_y + 1, 3, 3, iron);

    let crate_sway = ((env.t * 0.92 + 0.6).rem_euclid(TAU).sin() * 1.4).round() as i32;
    let sling_x = boom_tip_x + crate_sway;
    let crate_top = boom_tip_y + 23; // y = 146
    fb.line(boom_tip_x, boom_tip_y + 3, sling_x, crate_top - 3, rope, 0.92);
    fb.line(sling_x, crate_top - 3, sling_x - 4, crate_top, rope, 0.9);
    fb.line(sling_x, crate_top - 3, sling_x + 4, crate_top, rope, 0.9);
    draw_crate(fb, env, sling_x - 4, crate_top + 8, 9, 8);
}

// ---------------------------------------------------------------------------
// Hero Landmark 3: Tall Pier Pilings with Hanging Swaying Iron Oil Lanterns
// ---------------------------------------------------------------------------

fn draw_swaying_pier_lanterns(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    lamp_glow: f32,
) {
    let wood_dark = Rgb::hex(0x35271e).mul(env.ambient);
    let wood_mid = Rgb::hex(0x553f30).mul(env.ambient);
    let wood_hi = Rgb::hex(0x785c45).mul(env.ambient);
    let iron = Rgb::hex(0x252830).mul(env.ambient);
    let iron_hi = Rgb::hex(0x4f5563).mul(env.ambient);
    let glass_off = Rgb::hex(0x5a6c7a).mul(env.ambient);
    let snow = Rgb::hex(0xdce8f4).mul(env.ambient);

    // (piling_x, height_above_pier, arm_dir, sway_freq, sway_phase)
    let posts: [(i32, i32, i32, f32, f32); 3] = [
        (176, 35, 1, 1.32, 0.4),
        (230, 33, 1, 1.52, 2.1),
        (314, 37, 1, 1.24, 4.0),
    ];

    for &(px, height, dir, freq, phase) in &posts {
        let top_y = PIER_Y - height;
        fb.rect(px - 1, top_y, 3, height, wood_dark);
        fb.rect(px, top_y + 1, 1, height - 1, wood_mid);
        fb.rect(px + 1, top_y + 1, 1, height - 1, wood_hi);
        fb.rect(
            px - 2,
            top_y,
            5,
            1,
            if env.snow_cover > 0.28 { snow } else { wood_hi },
        );
        fb.rect(px - 1, top_y + 3, 3, 1, iron);

        // Curved wrought-iron lantern bracket arm
        let arm_y = top_y + 2;
        let tip_x = px + dir * 7;
        fb.line(px + dir, arm_y, tip_x, arm_y, iron, 1.0);
        fb.line(px + dir, arm_y + 4, px + dir * 4, arm_y + 1, iron_hi, 0.95);
        fb.set(tip_x, arm_y + 1, iron);

        // Gently swaying hanging iron oil lantern
        let sway = ((env.t * freq + phase).rem_euclid(TAU).sin() * 1.4).round() as i32;
        let lx = tip_x + sway;
        let ly = arm_y + 5;
        fb.line(tip_x, arm_y + 1, lx, ly - 2, iron, 0.95);

        fb.rect(lx - 1, ly - 2, 3, 1, iron);
        fb.rect(lx - 2, ly - 1, 5, 1, iron_hi);
        fb.rect(lx - 2, ly + 4, 5, 1, iron);
        fb.set(lx, ly + 5, iron);

        if lamp_glow > 0.05 {
            let flick = 0.87
                + 0.13 * (env.t * 7.4 + phase * 2.1).rem_euclid(TAU).sin()
                + 0.05 * (env.t * 14.1 + phase).rem_euclid(TAU).cos();
            draw_glow_halo(fb, lx, ly + 1, 28, pal.flame_outer, 0.27 * flick * lamp_glow);
            draw_glow_halo(fb, lx, ly + 1, 11, pal.flame_core, 0.45 * flick * lamp_glow);
            fb.rect(lx - 1, ly, 3, 4, pal.flame_outer);
            fb.rect(lx, ly + 1, 1, 2, pal.flame_core);
        } else {
            fb.rect(lx - 1, ly, 3, 4, glass_off);
        }
        fb.set(lx - 2, ly, iron);
        fb.set(lx - 2, ly + 3, iron);
        fb.set(lx + 2, ly, iron);
        fb.set(lx + 2, ly + 3, iron);
    }
}

// ---------------------------------------------------------------------------
// Hero Landmark 4: Moored Kingdom Island Galley / Caravel
// ---------------------------------------------------------------------------

/// Slack catenary mooring hawser rope tying the pier end bollard to the bobbing galley.
fn draw_mooring_hawser(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
) {
    let rope = Rgb::hex(0x9a8258).mul(env.ambient);
    let rope_shd = Rgb::hex(0x5c4b32).mul(env.ambient);
    let steps = (x1 - x0).abs().max(1);
    for i in 0..=steps {
        let f = i as f32 / steps as f32;
        let x = x0 + ((x1 - x0) as f32 * f).round() as i32;
        let sag = f * (1.0 - f) * 14.0;
        let y = y0 + ((y1 - y0) as f32 * f + sag).round() as i32;
        fb.set(x, y, rope);
        fb.set(x, y + 1, rope_shd);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_moored_galley(
    fb: &mut FrameBuf,
    w: &EffectiveWeather,
    env: &SceneEnv,
    pal: &KingdomPalette,
    water_y: i32,
    bob: i32,
    lit: bool,
    lamp_glow: f32,
) {
    let hull_dark = Rgb::hex(0x2e1f17).mul(env.ambient);
    let hull_mid = Rgb::hex(0x4f3626).mul(env.ambient);
    let hull_lit = Rgb::hex(0x735139).mul(env.ambient);
    let hull_tar = Rgb::hex(0x1f1918).mul(env.ambient);
    let trim_red = Rgb::hex(0x8e2c26).mul(env.ambient);
    let trim_gold = Rgb::hex(0xc49c4b).mul(env.ambient);
    let mast_dark = Rgb::hex(0x3a2a1e).mul(env.ambient);
    let mast_lit = Rgb::hex(0x6d503a).mul(env.ambient);
    let sail_lit = Rgb::hex(0xe4d9be).mul(env.ambient);
    let sail_mid = Rgb::hex(0xbdb095).mul(env.ambient);
    let sail_shd = Rgb::hex(0x837864).mul(env.ambient);
    let rope = Rgb::hex(0x7f6c4e).mul(env.ambient);
    let snow = Rgb::hex(0xdce8f4).mul(env.ambient);

    let main_x = 396;
    let miz_x = 356;
    let main_top = 84 + bob;
    let miz_top = 115 + bob;
    let deck_y = 171 + bob;
    let stern_y = 160 + bob;

    // ---- 1. Standing & Running Rigging Lines (drawn behind sails & masts) ----
    fb.line(main_x - 1, 108 + bob, 380, deck_y, rope, 0.78);
    fb.line(main_x + 1, 108 + bob, 412, deck_y, rope, 0.78);
    fb.line(main_x - 1, 108 + bob, 386, deck_y, rope, 0.65);
    fb.line(main_x + 1, 108 + bob, 406, deck_y, rope, 0.65);
    for ry in ((115 + bob)..(deck_y - 2)).step_by(5) {
        let f = (ry - (108 + bob)) as f32 / (deck_y - (108 + bob)).max(1) as f32;
        let lx = main_x - 1 - (f * 15.0).round() as i32;
        let rx = main_x + 1 + (f * 15.0).round() as i32;
        fb.line(lx, ry, lx + (f * 5.0).round() as i32, ry, rope, 0.45);
        fb.line(rx - (f * 5.0).round() as i32, ry, rx, ry, rope, 0.45);
    }
    // Forestays to prow & bowsprit
    fb.line(main_x, main_top + 6, 468, 152 + bob, rope, 0.76);
    fb.line(main_x, 106 + bob, 451, 162 + bob, rope, 0.72);
    // Backstays to mizzen & stern castle
    fb.line(main_x, main_top + 6, miz_x, miz_top + 4, rope, 0.72);
    fb.line(miz_x, miz_top + 4, 342, stern_y, rope, 0.74);
    // Main yardarm lifts
    fb.line(main_x, main_top + 10, 366, 120 + bob, rope, 0.62);
    fb.line(main_x, main_top + 10, 426, 120 + bob, rope, 0.62);

    // ---- 2. Tall Main Mast, Crow's Nest, Mizzen Mast & Bowsprit ----
    fb.rect(main_x - 1, 109 + bob, 3, deck_y - (109 + bob), mast_dark);
    fb.rect(main_x + 1, 109 + bob, 1, deck_y - (109 + bob), mast_lit);
    fb.rect(main_x, main_top + 3, 2, (109 + bob) - (main_top + 3), mast_dark);
    fb.set(main_x + 1, main_top + 3, mast_lit);
    fb.rect(main_x, main_top, 1, 4, trim_gold);

    // Wooden crow's nest (`x = 390..402, y = 104..110 + bob`)
    let cn_y = 104 + bob;
    fb.rect(main_x - 5, cn_y + 5, 11, 2, mast_dark);
    fb.rect(main_x - 6, cn_y, 13, 5, mast_dark);
    for cx in (main_x - 5)..=(main_x + 5) {
        if (cx - main_x).rem_euclid(2) == 0 {
            fb.rect(cx, cn_y + 1, 1, 4, mast_lit);
        }
    }
    fb.rect(
        main_x - 6,
        cn_y,
        13,
        1,
        if env.snow_cover > 0.28 { snow } else { mast_lit },
    );

    // Mizzen mast on stern castle
    fb.rect(miz_x, miz_top + 2, 2, stern_y - miz_top, mast_dark);
    fb.rect(miz_x + 1, miz_top + 2, 1, stern_y - miz_top, mast_lit);
    fb.rect(miz_x, miz_top, 1, 2, trim_gold);

    // Angled bowsprit spar extending forward-right
    fb.line(446, 166 + bob, 470, 150 + bob, mast_dark, 1.0);
    fb.line(446, 165 + bob, 469, 149 + bob, mast_lit, 1.0);

    // ---- 3. Yardarms & Furled Cream Canvas Sails ----
    draw_furled_yard(
        fb,
        env,
        364,
        428,
        120 + bob,
        5,
        mast_dark,
        mast_lit,
        sail_lit,
        sail_mid,
        sail_shd,
        rope,
        snow,
    );
    draw_furled_yard(
        fb,
        env,
        378,
        414,
        98 + bob,
        4,
        mast_dark,
        mast_lit,
        sail_lit,
        sail_mid,
        sail_shd,
        rope,
        snow,
    );

    // Slanted lateen mizzen yard + furled cream canvas roll
    fb.line(344, 134 + bob, 369, 121 + bob, mast_dark, 1.0);
    fb.line(344, 133 + bob, 369, 120 + bob, mast_lit, 1.0);
    for i in 0..21i32 {
        let f = i as f32 / 20.0;
        let sx = 346 + (f * 21.0).round() as i32;
        let sy = 134 + bob - (f * 12.0).round() as i32;
        let band = i.rem_euclid(5) == 0;
        fb.set(sx, sy, if band { rope } else { sail_lit });
        fb.set(sx, sy + 1, if band { rope } else { sail_mid });
        fb.set(sx, sy + 2, sail_shd);
    }

    // ---- 4. Fluttering Crimson Royal Pennant Flags ----
    draw_fluttering_pennant(fb, w, env, main_x + 1, main_top + 1, 24, 4, 0.0);
    draw_fluttering_pennant(fb, w, env, miz_x + 1, miz_top + 1, 14, 3, 1.8);

    // ---- 5. Carved Wooden Caravel Hull, Stern Castle & Forecastle ----
    for x in 340i32..=456 {
        let top_y = if x < 370 {
            stern_y + ((x - 340) as f32 * 0.08).round() as i32
        } else if x < 424 {
            let d = (x - 397).abs() as f32 / 27.0;
            deck_y - (d * d * 2.0).round() as i32
        } else if x < 449 {
            (168 + bob) - ((x - 424) as f32 * 0.22).round() as i32
        } else {
            (162 + bob) - ((x - 449) as f32 * 0.65).round() as i32
        };

        let bot_y = if x < 348 {
            (water_y - 1) - ((348 - x) as f32 * 1.1).round() as i32 + bob.min(0)
        } else if x > 440 {
            (water_y - 1) - ((x - 440) as f32 * 1.55).round() as i32 + bob.min(0)
        } else {
            water_y - 1
        };

        let clamped_bot = bot_y.min(water_y - 1);
        for y in top_y..=clamped_bot {
            if y >= water_y {
                continue;
            }
            let plank_seam = (y - bob).rem_euclid(3) == 0;
            let is_tar = y >= water_y - 5;
            let is_sheer = y == top_y + 2 || y == top_y + 3;
            let c = if y == top_y {
                if env.snow_cover > 0.28 && x > 344 && x < 448 {
                    hull_lit.lerp(snow, (env.snow_cover * 0.72).clamp(0.0, 0.85))
                } else {
                    hull_lit
                }
            } else if is_tar {
                if plank_seam {
                    hull_tar.scale(0.8)
                } else {
                    hull_tar
                }
            } else if is_sheer && (342..=448).contains(&x) {
                if y == top_y + 2 { trim_red } else { trim_gold }
            } else if plank_seam {
                hull_dark
            } else if x > 446 {
                hull_lit
            } else if x < 348 {
                hull_dark.lerp(hull_mid, 0.45)
            } else {
                hull_mid
            };
            fb.set(x, y, c);
        }
    }

    // Carved golden figurehead curl at prow tip
    fb.rect(455, 157 + bob, 3, 2, trim_gold);
    fb.set(458, 156 + bob, trim_gold);

    // Stern castle deck balustrade rail (`x = 340..370`)
    fb.rect(
        340,
        stern_y - 3,
        30,
        1,
        if env.snow_cover > 0.30 { snow } else { hull_lit },
    );
    for rx in (341..370).step_by(4) {
        fb.rect(rx, stern_y - 2, 1, 2, hull_mid);
    }

    // 5 painted Kingdom round shields hung along the midship gunwale rail
    for i in 0..5i32 {
        let sx = 376 + i * 10;
        let sy = deck_y + 4;
        let shield_col = if i.rem_euclid(2) == 0 {
            trim_red
        } else {
            Rgb::hex(0x2d4e70).mul(env.ambient)
        };
        fb.disc(sx, sy, 3, hull_dark, 1.0);
        fb.disc(sx, sy, 2, shield_col, 1.0);
        fb.set(sx, sy, trim_gold);
    }

    // Glowing stern cabin windows (`x = 347..352` and `x = 357..362`)
    for &wx in &[347, 357] {
        let wy = stern_y + 6;
        fb.rect(wx - 1, wy - 1, 7, 6, hull_dark);
        if lit || lamp_glow > 0.1 {
            let boost = if lit { 0.95 } else { lamp_glow * 0.6 };
            draw_glow_halo(fb, wx + 2, wy + 2, 12, pal.flame_outer, 0.18 * boost);
            fb.rect(wx, wy, 5, 4, pal.flame_outer.lerp(pal.flame_core, 0.45));
            fb.rect(wx + 1, wy + 1, 3, 2, pal.flame_core);
        } else {
            fb.rect(wx, wy, 5, 4, Rgb::hex(0x3a4d5c).mul(env.ambient));
        }
        fb.rect(wx + 2, wy, 1, 4, hull_dark);
    }

    // Warm hanging stern cabin iron lantern off the stern rail
    let iron = Rgb::hex(0x252830).mul(env.ambient);
    let stern_sway = ((env.t * 1.65 + 1.9).rem_euclid(TAU).sin() * 0.9).round() as i32;
    let slx = 336 + stern_sway;
    let sly = stern_y - 3;
    fb.line(340, stern_y - 2, 336, stern_y - 6, iron, 1.0);
    fb.line(336, stern_y - 6, slx, sly - 1, iron, 1.0);
    fb.rect(slx - 1, sly - 1, 3, 1, iron);
    fb.rect(slx - 1, sly + 3, 3, 1, iron);
    if lamp_glow > 0.05 {
        let flick = 0.88 + 0.12 * (env.t * 8.1 + 2.4).rem_euclid(TAU).sin();
        draw_glow_halo(fb, slx, sly + 1, 24, pal.flame_outer, 0.26 * flick * lamp_glow);
        draw_glow_halo(fb, slx, sly + 1, 10, pal.flame_core, 0.44 * flick * lamp_glow);
        fb.rect(slx - 1, sly, 3, 3, pal.flame_outer);
        fb.set(slx, sly + 1, pal.flame_core);
    } else {
        fb.rect(slx - 1, sly, 3, 3, Rgb::hex(0x5d6e7c).mul(env.ambient));
    }

    // Subtle crisp harbor waterline foam & contact AO right at `water_y - 1`
    let foam = env.sky_horizon.lerp(Rgb::hex(0xdceeff), 0.30);
    for x in 348..=440 {
        let shimmer = (x as f32 * 0.22 + env.t * 2.2).rem_euclid(TAU).sin();
        if shimmer > 0.35 {
            fb.blend(x, water_y - 1, foam, 0.34);
        } else {
            fb.blend(x, water_y - 1, Rgb::hex(0x050a10), 0.38);
        }
    }
}

/// Yardarm spar with neatly lashed furled cream canvas sails bundled underneath.
#[allow(clippy::too_many_arguments)]
fn draw_furled_yard(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    x0: i32,
    x1: i32,
    y: i32,
    thickness: i32,
    mast_dark: Rgb,
    mast_lit: Rgb,
    sail_lit: Rgb,
    sail_mid: Rgb,
    sail_shd: Rgb,
    rope: Rgb,
    snow: Rgb,
) {
    fb.rect(x0, y, x1 - x0 + 1, 2, mast_dark);
    fb.rect(x0 + 1, y, (x1 - x0 - 1).max(1), 1, mast_lit);

    let sx0 = x0 + 4;
    let sx1 = x1 - 4;
    let span = (sx1 - sx0).max(1) as f32;
    for x in sx0..=sx1 {
        let f = (x - sx0) as f32 / span;
        let bulge = (f * PI).sin();
        let lump = ((x - sx0) as f32 * 0.72).sin() * 0.5 + 0.5;
        let h = ((thickness as f32 - 1.2) * (0.45 + bulge * 0.55) + lump * 0.9)
            .round()
            .max(1.0) as i32;
        let is_gasket = (x - sx0).rem_euclid(9) == 0;
        for dy in 0..h {
            let c = if is_gasket {
                rope
            } else if dy == 0 {
                if env.snow_cover > 0.30 {
                    sail_lit.lerp(snow, (env.snow_cover * 0.75).clamp(0.0, 0.85))
                } else {
                    sail_lit
                }
            } else if dy == h - 1 {
                sail_shd
            } else {
                sail_mid
            };
            fb.set(x, y + 1 + dy, c);
        }
    }
}

/// Smoothly waving Kingdom crimson-and-gold royal pennant streaming from a masthead.
#[allow(clippy::too_many_arguments)]
fn draw_fluttering_pennant(
    fb: &mut FrameBuf,
    w: &EffectiveWeather,
    env: &SceneEnv,
    x0: i32,
    y0: i32,
    len: i32,
    base_h: i32,
    phase: f32,
) {
    let red_lit = Rgb::hex(0xc4362e).mul(env.ambient);
    let red_shd = Rgb::hex(0x7c1f1d).mul(env.ambient);
    let gold = Rgb::hex(0xe2b857).mul(env.ambient);
    let speed = 4.2 + (w.wind_kmh * 0.14).clamp(0.0, 4.5);

    for dx in 0..len {
        let f = dx as f32 / len.max(1) as f32;
        let wave = ((env.t * speed - dx as f32 * 0.34 + phase)
            .rem_euclid(TAU)
            .sin()
            * (0.35 + f * 2.1))
            .round() as i32;
        let cur_h = ((base_h as f32) * (1.0 - f * 0.68)).round().max(1.0) as i32;
        let y_top = y0 + wave;
        for dy in 0..cur_h {
            if dx >= len - 3 && cur_h >= 2 && dy == cur_h / 2 {
                continue;
            }
            let c = if dy == 0 && dx < len - 4 {
                gold
            } else if dy == cur_h - 1 {
                red_shd
            } else {
                red_lit
            };
            fb.set(x0 + dx, y_top + dy, c);
        }
    }
}

// ---------------------------------------------------------------------------
// Far-Left Shoreline Reeds
// ---------------------------------------------------------------------------

/// Swaying shoreline reeds & cattails anchored along the far-left mossy harbor bank.
fn draw_left_shoreline_reeds(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    water_y: i32,
) {
    let c_dark = pal.grass_shd.mul(env.ambient).scale(0.82);
    let c_lit = pal.grass_lit.mul(env.ambient).scale(0.95);
    let head = Rgb::hex(0x4f3628).mul(env.ambient);

    let clusters: [(i32, u32); 4] = [(6, 19), (15, 43), (25, 71), (34, 97)];
    for &(cx, seed) in &clusters {
        let blades = 4 + (hash_u32(seed) % 3) as i32;
        for b in 0..blades {
            let bs = seed.wrapping_add((b as u32).wrapping_mul(23).wrapping_add(5));
            let bx = cx + b * 2 - blades;
            let h = 7 + (hash_u32(bs) % 9) as i32;
            let sway = ((env.t * 1.85 + bx as f32 * 0.11 + b as f32)
                .rem_euclid(TAU)
                .sin()
                * 1.3)
                .round() as i32;
            let col = if b.rem_euclid(2) == 0 { c_lit } else { c_dark };
            fb.line(bx, water_y - 1, bx + sway, water_y - 1 - h, col, 0.92);
            if b == 1 && h >= 10 {
                fb.rect(bx + sway, water_y - h, 2, 3, head);
            }
        }
    }
}
