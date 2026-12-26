//! `weather:lighthouse` — Cliff Watch (*Kingdom Two Crowns* style, `480 × 270`).
//!
//! A windswept northern headland crowned by a towering medieval stone lighthouse and
//! adjoining keeper's cottage, sweeping a dramatic volumetric beacon across drifting
//! coastal fog, offshore sea stacks, a lantern-lit timber pier, a bobbing fishing skiff,
//! and a deep mirror ocean bay.

use crate::system::kingdom_art::{
    atmo, draw_conifer_ridge, draw_distant_birds, draw_flicker_flame, draw_glow_halo,
    draw_god_rays, draw_kingdom_clouds, draw_kingdom_sky, draw_kingdom_water,
    draw_kingdom_weather_fx, draw_lantern_post, draw_mist_band, draw_misty_mountains,
    draw_shoreline_reeds, draw_stone_embankment, KingdomPalette, DEFAULT_WATER_Y,
};
use crate::system::weather::EffectiveWeather;
use crate::system::weather_scene::{hash01, hash_u32, FrameBuf, Rgb, SceneEnv};
use std::f32::consts::TAU;

const LANTERN_CX: i32 = 322;
const LANTERN_CY: i32 = 110;
const CLIFF_TOP_Y: i32 = 166;

pub(crate) fn render(fb: &mut FrameBuf, w: &EffectiveWeather, env: &SceneEnv) {
    let pal = KingdomPalette::norse().with_snow(env.snow_cover);
    let water_y = DEFAULT_WATER_Y;
    let lights_active = env.lights_on || env.twilight > 0.18 || env.storminess > 0.35;
    let fog = w.condition.fog_density();

    // 1. Dramatic northern coastal sky, heavy drifting sea clouds & gliding seabirds
    draw_kingdom_sky(fb, w, env, &pal, water_y, 0.10);
    draw_kingdom_clouds(fb, env, 0.0, water_y - 26, 0.24);
    draw_god_rays(fb, env, water_y, 0.52);
    draw_distant_birds(fb, env, 48, 6, 9.5);
    draw_coastal_gulls(fb, env);

    // 2. Distant hazy coast, misty pine shoreline, offshore sea stacks & thick coastal fog
    draw_misty_mountains(fb, env, 0.0, 168, 22.0, 81, pal.far_mtn, 0.62);
    draw_mist_band(
        fb,
        env,
        173,
        15,
        0.0,
        (0.26 + env.storminess * 0.10).min(0.45),
        pal.haze_tint,
    );
    draw_conifer_ridge(
        fb,
        env,
        0.0,
        182,
        14,
        30,
        13,
        93,
        pal.far_forest,
        0.44,
        env.snow_cover,
    );
    draw_mist_band(
        fb,
        env,
        179,
        14,
        0.0,
        (0.28 + env.storminess * 0.10).min(0.48),
        pal.haze_tint,
    );
    draw_offshore_sea_stacks(fb, env, &pal, water_y);
    draw_mist_band(
        fb,
        env,
        186,
        10,
        0.0,
        (0.20 + fog * 0.14).min(0.42),
        pal.haze_tint,
    );

    // 3. Foreground coastal stone wall, sea-grass reeds, timber mooring pier & bobbing skiff
    draw_stone_embankment(fb, env, 0.0, 185, water_y, &pal);
    draw_shoreline_reeds(fb, env, 0.0, water_y, 67, pal.grass_shd);
    draw_timber_pier(fb, env, &pal, water_y, lights_active);
    draw_fishing_skiff(fb, env, &pal, water_y, lights_active);

    // 4. Craggy rocky promontory, windswept headland pines, lighthouse & keeper's cottage
    draw_back_headland_pines(fb, env, &pal);
    draw_cliff_promontory(fb, env, &pal, water_y);
    draw_keepers_cottage(fb, env, w, &pal, lights_active);
    draw_lighthouse(fb, env, &pal, lights_active);
    draw_front_headland_pines(fb, env, &pal);
    draw_coastal_grass_tufts(fb, env, &pal);
    draw_cliff_sea_foam(fb, w, env, water_y);

    // 5. Dramatic sweeping volumetric lighthouse beam & radiant Fresnel lamp core
    draw_lighthouse_beam(fb, w, env, &pal, water_y);

    // 6. Signature Kingdom mirror ocean bay (reflecting the sweeping beacon!) & weather FX
    draw_kingdom_water(fb, w, env, &pal, water_y, 0.0);
    draw_kingdom_weather_fx(fb, w, env, water_y, 0.0);
}

// ---------------------------------------------------------------------------
// Distant Seabirds / Coastal Gulls
// ---------------------------------------------------------------------------

fn draw_coastal_gulls(fb: &mut FrameBuf, env: &SceneEnv) {
    if env.daylight < 0.22 || env.storminess > 0.72 {
        return;
    }
    let body = atmo(Rgb::hex(0xdce6f0), env, 0.34);
    let wing_tip = atmo(Rgb::hex(0x4b5c6e), env, 0.36);

    // 4 pale gulls gliding lazily above the offshore stacks & cliff headland
    let gulls: [(f32, i32, f32, f32); 4] = [
        (72.0, 74, 24.0, 0.42),
        (118.0, 62, 30.0, 0.36),
        (248.0, 66, 22.0, 0.48),
        (388.0, 58, 26.0, 0.39),
    ];

    for (idx, &(cx, cy, amp, freq)) in gulls.iter().enumerate() {
        let phase = idx as f32 * 1.85;
        let gx = (cx + (env.t * freq + phase).sin() * amp).round() as i32;
        let gy = cy + ((env.t * freq * 1.4 + phase).cos() * 3.5).round() as i32;
        let wing_up = (env.t * 4.2 + phase * 1.7).sin() > 0.15;
        let dy = if wing_up { -1 } else { 0 };

        fb.set(gx, gy, body);
        fb.set(gx - 1, gy + dy, body);
        fb.set(gx + 1, gy + dy, body);
        fb.set(gx - 2, gy + dy * 2, wing_tip);
        fb.set(gx + 2, gy + dy * 2, wing_tip);
    }
}

// ---------------------------------------------------------------------------
// Hazy Offshore Sea Stacks & Rocky Islands
// ---------------------------------------------------------------------------

fn draw_offshore_sea_stacks(fb: &mut FrameBuf, env: &SceneEnv, pal: &KingdomPalette, water_y: i32) {
    // 1. Far-left twin basalt sea stacks with an eroded natural sea arch
    let haze_far = 0.44;
    let rock_far = atmo(pal.stone_shd.scale(0.86), env, haze_far);
    let rock_far_hi = atmo(pal.stone_lit.scale(0.88), env, haze_far);
    let rock_far_dk = atmo(pal.stone_shd.scale(0.62), env, haze_far * 0.85);
    let snow_far = atmo(Rgb::hex(0xdce8f4), env, haze_far * 0.72);

    // Tall sea-stack needle (x = 26..54, peak at y = 140)
    for x in 26..=54 {
        let nx = (x - 40) as f32 / 14.0;
        let crag = (x as f32 * 0.45).sin() * 2.4 + (x as f32 * 1.1).cos() * 1.3;
        let h = ((1.0 - nx * nx).max(0.0).powf(0.68) * 46.0 + crag).max(0.0);
        let top_y = (water_y as f32 - h).round() as i32;
        for y in top_y..water_y {
            let n = hash01((x as u32).wrapping_mul(37) ^ (y as u32).wrapping_mul(73));
            let col = if y <= top_y + 2 && env.snow_cover > 0.25 && n > 0.35 {
                rock_far_hi.lerp(snow_far, (env.snow_cover * 0.75).clamp(0.0, 0.8))
            } else if x < 39 && (y == top_y || n > 0.62) {
                rock_far_hi
            } else if x > 44 || y > water_y - 5 {
                rock_far_dk
            } else {
                rock_far
            };
            fb.set(x, y, col);
        }
    }

    // Adjoining sea-arch crag (x = 55..90, peak at y = 158, arched opening x = 67..77)
    for x in 55..=90 {
        let nx = (x - 72) as f32 / 18.0;
        let crag = (x as f32 * 0.38 + 1.2).sin() * 2.2;
        let h = ((1.0 - nx * nx).max(0.0).powf(0.62) * 32.0 + crag).max(0.0);
        let top_y = (water_y as f32 - h).round() as i32;
        for y in top_y..water_y {
            // Eroded arch tunnel revealing misty sky/horizon behind
            let adx = (x - 72) as f32 / 5.5;
            let ady = (y - (water_y - 4)) as f32 / 11.0;
            if y > water_y - 16 && adx * adx + ady * ady < 0.85 {
                continue;
            }
            let n = hash01((x as u32).wrapping_mul(53) ^ (y as u32).wrapping_mul(97));
            let col = if y <= top_y + 1 && env.snow_cover > 0.30 {
                rock_far_hi.lerp(snow_far, 0.65)
            } else if x < 70 && n > 0.58 {
                rock_far_hi
            } else if x > 76 || y > water_y - 4 {
                rock_far_dk
            } else {
                rock_far
            };
            fb.set(x, y, col);
        }
    }

    // 2. Mid-left rocky skerry island (x = 150..202) with two tiny windswept pines
    let haze_mid = 0.36;
    let rock_mid = atmo(pal.stone_shd.scale(0.84), env, haze_mid);
    let rock_mid_hi = atmo(pal.stone_lit.scale(0.86), env, haze_mid);
    let rock_mid_dk = atmo(pal.stone_shd.scale(0.58), env, haze_mid * 0.85);
    let pine_mid = atmo(pal.mid_forest, env, haze_mid);

    for x in 150..=202 {
        let nx = (x - 176) as f32 / 26.0;
        let ridge = (x as f32 * 0.24 + 0.7).sin() * 3.0 + (x as f32 * 0.72).cos() * 1.4;
        let h = ((1.0 - nx * nx).max(0.0).powf(0.75) * 24.0 + ridge).max(0.0);
        let top_y = (water_y as f32 - h).round() as i32;
        for y in top_y..water_y {
            let n = hash01((x as u32).wrapping_mul(41) ^ (y as u32).wrapping_mul(89));
            let col = if y <= top_y + 2 && env.snow_cover > 0.22 {
                rock_mid_hi.lerp(snow_far, (env.snow_cover * 0.72).clamp(0.0, 0.8))
            } else if x < 174 && (y == top_y || n > 0.64) {
                rock_mid_hi
            } else if x > 184 || y > water_y - 5 {
                rock_mid_dk
            } else {
                rock_mid
            };
            fb.set(x, y, col);
        }
    }

    // Tiny windswept pine silhouettes on the skerry crown
    for &(px, py, ph) in &[(168, water_y - 21, 12), (179, water_y - 23, 15)] {
        for dy in 0..ph {
            let frac = dy as f32 / ph.max(1) as f32;
            let lean = (frac * 2.2).round() as i32;
            let half_w = ((1.0 - frac) * 3.2).round() as i32;
            let y = py - dy;
            for dx in -half_w..=(half_w + 1) {
                if dy.rem_euclid(2) == 0 || dx.abs() <= 1 {
                    fb.set(px + lean + dx, y, pine_mid);
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Left Timber & Stone Mooring Pier + Lantern Post
// ---------------------------------------------------------------------------

fn draw_timber_pier(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    water_y: i32,
    lit: bool,
) {
    let deck_y = 182;
    let wood_dk = Rgb::hex(0x28211e).mul(env.ambient);
    let wood_mid = Rgb::hex(0x463932).mul(env.ambient);
    let wood_hi = Rgb::hex(0x6b5a4e).mul(env.ambient);
    let stone_lit = pal.stone_lit.mul(env.ambient);
    let stone_shd = pal.stone_shd.mul(env.ambient);
    let snow = Rgb::hex(0xdce8f4).mul(env.ambient);

    // Stone quay abutment blending into left sea wall (x = 34..54)
    for y in (deck_y - 1)..water_y {
        let row = (y - deck_y + 1) / 3;
        for x in 34..=54 {
            let edge_taper = if x < 40 { 40 - x } else { 0 };
            if y < deck_y + edge_taper / 2 {
                continue;
            }
            let bx = (x + if row.rem_euclid(2) == 0 { 0 } else { 4 }).rem_euclid(8);
            let col = if (y - deck_y + 1).rem_euclid(3) == 0 || bx == 0 {
                stone_shd.scale(0.68)
            } else if y <= deck_y + 1 {
                stone_lit
            } else {
                stone_shd.lerp(stone_lit, 0.35)
            };
            fb.set(x, y, col);
        }
    }

    // Timber pilings & diagonal cross-bracing descending to water_y
    let pilings = [58, 76, 94, 112, 122];
    for (idx, &px) in pilings.iter().enumerate() {
        fb.rect(px, deck_y + 2, 3, water_y - deck_y - 2, wood_dk);
        fb.rect(px, deck_y + 2, 1, water_y - deck_y - 3, wood_mid);
        // Dark wet tidal band near waterline
        fb.rect(px, water_y - 3, 3, 3, wood_dk.scale(0.62));
        // Diagonal timber brace between adjacent pilings
        if idx + 1 < pilings.len() {
            let nx = pilings[idx + 1];
            fb.line(px + 2, deck_y + 4, nx, water_y - 2, wood_dk, 0.92);
        }
    }

    // Horizontal stringer & planked pier deck (x = 46..126)
    fb.rect(46, deck_y + 2, 80, 2, wood_dk);
    for x in 46i32..126 {
        let is_seam = x.rem_euclid(5) == 0;
        fb.set(x, deck_y, if is_seam { wood_dk } else { wood_hi });
        fb.set(x, deck_y + 1, if is_seam { wood_dk } else { wood_mid });
        if env.snow_cover > 0.25 && !is_seam && x.rem_euclid(7) != 0 {
            let s = (env.snow_cover * 0.72).clamp(0.0, 0.85);
            fb.set(x, deck_y - 1, wood_hi.lerp(snow, s));
        }
    }

    // Stacked maritime barrel & timber crate on pier (x = 64..74)
    fb.rect(64, deck_y - 5, 5, 5, wood_mid);
    fb.rect(64, deck_y - 5, 5, 1, wood_hi);
    fb.rect(64, deck_y - 3, 5, 1, wood_dk);
    fb.rect(70, deck_y - 6, 4, 6, wood_mid);
    fb.rect(70, deck_y - 5, 4, 1, wood_dk);
    fb.rect(70, deck_y - 2, 4, 1, wood_dk);
    fb.set(71, deck_y - 6, wood_hi);

    // Stout mooring bollard at pier tip (x = 120)
    fb.rect(119, deck_y - 4, 3, 4, wood_dk);
    fb.rect(119, deck_y - 4, 1, 3, wood_hi);
    fb.rect(118, deck_y - 4, 5, 1, wood_hi);

    // Classic Kingdom wrought-iron hanging lantern post on pier!
    draw_lantern_post(fb, env, 96, deck_y, 22, lit, pal);
}

// ---------------------------------------------------------------------------
// Gently Bobbing Fishing Skiff Moored Along the Sea Wall
// ---------------------------------------------------------------------------

fn draw_fishing_skiff(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    water_y: i32,
    lit: bool,
) {
    // Slow, silky-smooth swell bobbing (zero frantic jitter!)
    let bob = ((env.t * 1.15).sin() * 0.85).round() as i32;
    let bx = 156i32;
    let keel_y = water_y - 1 + bob;

    let hull_dk = Rgb::hex(0x231d1b).mul(env.ambient);
    let hull_mid = Rgb::hex(0x4a372d).mul(env.ambient);
    let hull_hi = Rgb::hex(0x7c6252).mul(env.ambient);
    let sail_col = Rgb::hex(0xb8a68e).mul(env.ambient);
    let sail_shd = Rgb::hex(0x7a6d5c).mul(env.ambient);
    let rope_col = Rgb::hex(0x6d5c48).mul(env.ambient);

    // Slack mooring line from pier bollard (121, 180) to skiff bow (139, keel_y - 5)
    let x0 = 121.0f32;
    let y0 = 180.0f32;
    let x1 = (bx - 17) as f32;
    let y1 = (keel_y - 5) as f32;
    for step in 0..=22 {
        let f = step as f32 / 22.0;
        let rx = (x0 + (x1 - x0) * f).round() as i32;
        let sag = (f * (1.0 - f)) * 12.0;
        let ry = (y0 + (y1 - y0) * f + sag).round() as i32;
        if ry < water_y {
            fb.set(rx, ry, rope_col);
        }
    }

    // Short wooden mast, angled yardarm, furled sail & fluttering coastal pennant
    let mast_x = bx + 1;
    let mast_top = keel_y - 25;
    fb.rect(mast_x, mast_top, 1, 22, hull_mid);
    // Stay rigging lines
    fb.line(mast_x, mast_top + 2, bx - 15, keel_y - 5, hull_dk, 0.55);
    fb.line(mast_x, mast_top + 3, bx + 15, keel_y - 5, hull_dk, 0.55);

    // Angled spar & loosely furled canvas sail
    fb.line(mast_x - 6, mast_top + 6, mast_x + 8, mast_top + 11, hull_hi, 0.92);
    for dx in -5..=7 {
        let sy = mast_top + 7 + ((dx + 6) * 5 / 14);
        let thick = if dx.abs() <= 3 { 3 } else { 2 };
        for dy in 0..thick {
            fb.set(mast_x + dx, sy + dy, if dy == 0 { sail_col } else { sail_shd });
        }
    }

    // Small crimson-ochre pennant fluttering smoothly in the sea breeze
    let pennant_col = Rgb::hex(0xa83e36).mul(env.ambient);
    for dx in 1..=6 {
        let wave = ((env.t * 4.5 - dx as f32 * 0.65).sin() * 0.9).round() as i32;
        fb.set(mast_x + dx, mast_top + 1 + wave, pennant_col);
        if dx <= 3 {
            fb.set(mast_x + dx, mast_top + 2 + wave, pennant_col.scale(0.8));
        }
    }

    // Clinker-built Nordic skiff hull with upturned bow & stern
    for dy in 0..5 {
        let y = keel_y - dy;
        if y >= water_y {
            continue;
        }
        let half_w = 12 + dy + if dy == 4 { 2 } else { 0 };
        for dx in -half_w..=half_w {
            let col = if dy == 4 {
                hull_hi
            } else if dy == 3 && dx.rem_euclid(4) == 0 {
                hull_hi.scale(0.85)
            } else if dy <= 1 {
                hull_dk
            } else {
                hull_mid
            };
            fb.set(bx + dx, y, col);
        }
    }
    // Upturned Nordic prow & sternposts
    fb.set(bx - 17, keel_y - 5, hull_hi);
    fb.set(bx - 18, keel_y - 6, hull_mid);
    fb.set(bx + 17, keel_y - 5, hull_hi);
    fb.set(bx + 18, keel_y - 6, hull_mid);
    // Small thwart bench & wooden oar resting along gunwale
    fb.rect(bx - 5, keel_y - 5, 10, 1, hull_dk);

    // Tiny warm lantern hung at the skiff's bow
    let lx = bx - 15;
    let ly = keel_y - 7;
    if lit {
        let flick = 0.88 + 0.12 * (env.t * 6.4 + 2.1).sin();
        draw_glow_halo(fb, lx, ly, 12, pal.flame_outer, 0.22 * flick);
        draw_glow_halo(fb, lx, ly, 5, pal.flame_core, 0.36 * flick);
        fb.set(lx, ly, pal.flame_core);
    } else {
        fb.set(lx, ly, hull_hi);
    }
}

// ---------------------------------------------------------------------------
// Craggy Rocky Promontory & Cliffside Retaining Path
// ---------------------------------------------------------------------------

fn cliff_surface_y(x: i32) -> i32 {
    if x < 216 {
        return DEFAULT_WATER_Y;
    }
    if x < 252 {
        // Jagged tidal boulders rising steeply out of the bay
        let t = (x - 216) as f32 / 36.0;
        let crag = (x as f32 * 0.37).sin() * 2.2 + (x as f32 * 0.85).cos() * 1.1;
        (194.0 - t.powf(0.85) * 18.0 + crag).round() as i32
    } else if x < 296 {
        // Steep rocky flank climbing up to the lighthouse plateau
        let t = (x - 252) as f32 / 44.0;
        let step = (x as f32 * 0.29).sin() * 1.6;
        (176.0 - t * 10.0 + step).round() as i32
    } else if x <= 394 {
        // Broad stone plateau supporting lighthouse & keeper's cottage
        let undul = if (305..=386).contains(&x) {
            0.0
        } else {
            (x as f32 * 0.35).sin() * 1.2
        };
        (CLIFF_TOP_Y as f32 + undul).round() as i32
    } else {
        // Eastern wooded headland bluff rising gently to frame right edge
        let t = ((x - 394) as f32 / 86.0).clamp(0.0, 1.0);
        let crag = (x as f32 * 0.22).sin() * 2.0 + (x as f32 * 0.61).cos() * 1.1;
        (CLIFF_TOP_Y as f32 - t * 10.0 + crag).round() as i32
    }
}

fn draw_cliff_promontory(fb: &mut FrameBuf, env: &SceneEnv, pal: &KingdomPalette, water_y: i32) {
    let w_px = fb.w as i32;
    let rock_lit = pal.stone_lit.mul(env.ambient);
    let rock_mid = pal.stone_shd.lerp(pal.stone_lit, 0.38).mul(env.ambient);
    let rock_shd = pal.stone_shd.scale(0.76).mul(env.ambient);
    let rock_deep = pal.stone_shd.scale(0.46).mul(env.ambient);
    let grass_lit = pal.grass_lit.mul(env.ambient);
    let grass_shd = pal.grass_shd.mul(env.ambient);
    let moss = pal.moss.mul(env.ambient);
    let snow = Rgb::hex(0xdce8f4).mul(env.ambient);

    for x in 216..w_px {
        let top_y = cliff_surface_y(x).min(water_y);
        let strata_shift = ((x as f32 * 0.085).sin() * 4.5).round() as i32;

        for y in top_y..water_y {
            let depth = y - top_y;
            let n = hash01((x as u32).wrapping_mul(43) ^ (y as u32).wrapping_mul(89));
            let block_n = hash01(
                ((x / 5) as u32).wrapping_mul(71) ^ (((y + strata_shift) / 4) as u32).wrapping_mul(37),
            );
            let strata_row = (y + strata_shift).rem_euclid(7);
            let crack = ((x + y / 2).rem_euclid(19) == 0) && n > 0.45;

            let col = if depth == 0 {
                if env.snow_cover > 0.25 {
                    grass_lit.lerp(snow, (env.snow_cover * 0.85).clamp(0.0, 0.92))
                } else {
                    grass_lit
                }
            } else if depth <= 2 {
                if env.snow_cover > 0.45 && depth == 1 {
                    snow.scale(0.92)
                } else {
                    grass_shd
                }
            } else if y >= water_y - 4 {
                // Dark wave-washed tidal rock base
                rock_deep.scale(0.82 + n * 0.20)
            } else if crack || strata_row == 0 {
                rock_deep
            } else if strata_row == 1 && block_n > 0.35 {
                // Sunlit horizontal cliff ledge highlight (or frost shelf in winter)
                if env.snow_cover > 0.35 && block_n > 0.72 {
                    rock_lit.lerp(snow, 0.65)
                } else {
                    rock_lit
                }
            } else if depth <= 6 && block_n > 0.66 {
                moss
            } else if block_n > 0.56 {
                rock_mid.scale(0.92 + n * 0.14)
            } else {
                rock_shd.scale(0.88 + n * 0.18)
            };
            fb.set(x, y, col);
        }
    }

    // Weathered stone retaining wall & stepped cliff path climbing from left sea wall up to lighthouse
    for step in 0..10 {
        let sx = 252 + step * 5;
        let sy = (183 - step * 2).max(CLIFF_TOP_Y);
        fb.rect(sx, sy, 6, 2, rock_lit);
        fb.rect(sx, sy + 2, 6, 3, rock_shd);
        // Low stone parapet post every other step
        if step.rem_euclid(2) == 0 && step < 9 {
            fb.rect(sx + 1, sy - 3, 2, 3, rock_mid);
            fb.set(sx + 1, sy - 3, rock_lit);
        }
    }
}

// ---------------------------------------------------------------------------
// Windswept Coastal Pines Leaning Inland on the Headland
// ---------------------------------------------------------------------------

fn draw_windswept_pine(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    spec: (i32, i32, i32, u32),
    haze: f32,
) {
    let (base_x, base_y, height, seed) = spec;
    let trunk_c = atmo(pal.trunk, env, haze * 0.7);
    let col = atmo(pal.near_foliage, env, haze);
    let col_dk = atmo(pal.mid_forest.scale(0.82), env, haze * 0.85);
    let col_lit = atmo(pal.near_foliage.scale(1.26), env, haze);
    let snow_col = atmo(Rgb::hex(0xdce8f4), env, haze * 0.68);

    // Subtle slow breeze sway on the very top crown (zero trunk bounce!)
    let tip_sway = ((env.t * 1.35 + seed as f32 * 0.7).sin() * 0.9).round() as i32;

    // Slightly leaning wind-sculpted trunk (leans inland to the right)
    for dy in 0..(height - 3) {
        let f = dy as f32 / height.max(1) as f32;
        let lean = (f * f * 5.2).round() as i32;
        let y = base_y - dy;
        fb.set(base_x + lean, y, trunk_c);
        if dy < height / 2 {
            fb.set(base_x + lean + 1, y, trunk_c);
        }
    }

    // Asymmetrical windswept conifer bough tiers (shorter windward left, trailing leeward right)
    let tiers = (height / 5).clamp(4, 9);
    for tier in 0..tiers {
        let tf = tier as f32 / tiers as f32;
        let ty = base_y - height + 3 + (tf * (height - 8) as f32).round() as i32;
        let h_from_base = (base_y - ty).max(0) as f32 / height.max(1) as f32;
        let lean = (h_from_base * h_from_base * 5.2).round() as i32
            + if tier <= 1 { tip_sway } else { 0 };
        let cx = base_x + lean;
        let left_w = (1.2 + tf * (height as f32 * 0.16)).round() as i32;
        let right_w = (2.2 + tf * (height as f32 * 0.30)).round() as i32;
        let ts = seed.wrapping_mul(31).wrapping_add((tier as u32).wrapping_mul(17));
        let ragged = (hash_u32(ts) % 3) as i32;

        for dy in 0..4 {
            let y = ty + dy;
            if y >= base_y {
                break;
            }
            let spread = (dy as f32 + 1.0) / 4.0;
            let lx = cx - ((left_w as f32 * spread).round() as i32);
            let rx = cx + ((right_w as f32 * spread).round() as i32) + if dy == 3 { ragged } else { 0 };
            for x in lx..=rx {
                let c = if dy == 0 && env.snow_cover > 0.25 && x > lx {
                    col_lit.lerp(snow_col, (env.snow_cover * 0.85).clamp(0.0, 0.9))
                } else if x < cx {
                    col_dk
                } else if dy == 0 || x >= rx - 1 {
                    col_lit
                } else {
                    col
                };
                fb.set(x, y, c);
            }
        }
    }

    // Pointed wind-bent crown tip
    let tip_x = base_x + 5 + tip_sway;
    let tip_y = base_y - height;
    fb.set(tip_x, tip_y, col_lit);
    fb.set(tip_x, tip_y + 1, col);
}

fn draw_back_headland_pines(fb: &mut FrameBuf, env: &SceneEnv, pal: &KingdomPalette) {
    let trees: [(i32, i32, i32, u32); 6] = [
        (282, 169, 26, 11),
        (392, 166, 30, 23),
        (414, 163, 36, 37),
        (436, 160, 32, 49),
        (458, 158, 38, 61),
        (475, 157, 28, 73),
    ];
    for spec in trees {
        draw_windswept_pine(fb, env, pal, spec, 0.14);
    }
}

fn draw_front_headland_pines(fb: &mut FrameBuf, env: &SceneEnv, pal: &KingdomPalette) {
    let trees: [(i32, i32, i32, u32); 5] = [
        (246, 178, 24, 101),
        (264, 173, 19, 113),
        (404, 163, 32, 127),
        (428, 160, 38, 139),
        (450, 158, 34, 151),
    ];
    for spec in trees {
        draw_windswept_pine(fb, env, pal, spec, 0.0);
    }
}

// ---------------------------------------------------------------------------
// Hero Landmark 1: Towering Medieval Stone Lighthouse (cx = 322)
// ---------------------------------------------------------------------------

fn draw_lighthouse(fb: &mut FrameBuf, env: &SceneEnv, pal: &KingdomPalette, lit: bool) {
    let cx = LANTERN_CX;
    let base_y = CLIFF_TOP_Y;

    // Weathered limestone, maritime crimson, wrought iron, and copper dome colors
    let lime_lit = Rgb::hex(0xb8c0c6).mul(env.ambient);
    let lime_mid = Rgb::hex(0x88949e).mul(env.ambient);
    let lime_shd = Rgb::hex(0x4c5866).mul(env.ambient);
    let mortar = Rgb::hex(0x313a46).mul(env.ambient);
    let band_lit = Rgb::hex(0xa8423e).mul(env.ambient);
    let band_shd = Rgb::hex(0x5e2527).mul(env.ambient);
    let dome_lit = Rgb::hex(0xb6423c).mul(env.ambient);
    let dome_mid = Rgb::hex(0x842f2d).mul(env.ambient);
    let dome_shd = Rgb::hex(0x481a1c).mul(env.ambient);
    let patina = Rgb::hex(0x5b8a7d).mul(env.ambient);
    let iron_dk = Rgb::hex(0x1f242c).mul(env.ambient);
    let iron_hi = Rgb::hex(0x485260).mul(env.ambient);
    let wood_dk = Rgb::hex(0x281e1a).mul(env.ambient);
    let wood_mid = Rgb::hex(0x4d382c).mul(env.ambient);
    let moss = pal.moss.mul(env.ambient);
    let snow = Rgb::hex(0xdce8f4).mul(env.ambient);

    // 1. Tapered Dressed-Stone Medieval Tower Shaft (y = 123..=166)
    let shaft_top = 123;
    let shaft_h = (base_y - shaft_top).max(1) as f32;
    for y in shaft_top..=base_y {
        let fy = (y - shaft_top) as f32 / shaft_h; // 0.0 at gallery -> 1.0 at cliff base
        // Subtle flared battered plinth at the bottom 10px
        let plinth_flare = if fy > 0.78 {
            ((fy - 0.78) / 0.22) * 2.5
        } else {
            0.0
        };
        let half_w = (9.0 + fy * 4.5 + plinth_flare).round() as i32;
        let row = (y - shaft_top) / 4;
        let in_row = (y - shaft_top).rem_euclid(4);
        let row_off = if row.rem_euclid(2) == 0 { 0 } else { 3 };
        let is_crimson_band = (136..=145).contains(&y);
        let is_stringcourse = y == 135 || y == 146 || y == 156;

        let span_w = if is_stringcourse { half_w + 1 } else { half_w };

        for dx in -span_w..=span_w {
            let x = cx + dx;
            let nx = dx as f32 / span_w.max(1) as f32; // -1 left (lit) .. +1 right (shaded)
            let bx = (dx + span_w + row_off).rem_euclid(6);
            let block_id = (dx + span_w + row_off).div_euclid(6);
            let n = hash01(
                (block_id as u32).wrapping_mul(67) ^ (row as u32).wrapping_mul(41),
            );

            let col = if is_stringcourse {
                if nx < -0.1 {
                    lime_lit
                } else if nx < 0.45 {
                    lime_mid
                } else {
                    lime_shd
                }
            } else if in_row == 0 || bx == 0 {
                if is_crimson_band {
                    band_shd.scale(0.75)
                } else {
                    mortar
                }
            } else if is_crimson_band {
                // Weathered crimson maritime masonry band
                let base = if nx < -0.15 {
                    band_lit
                } else if nx < 0.42 {
                    band_lit.lerp(band_shd, 0.45)
                } else {
                    band_shd
                };
                if n > 0.84 {
                    base.lerp(lime_mid, 0.35) // salt-weathered stone flecks
                } else {
                    base.scale(0.92 + n * 0.14)
                }
            } else if y >= base_y - 5 && n > 0.62 {
                moss.lerp(lime_shd, 0.35)
            } else if nx < -0.25 {
                lime_lit.scale(0.94 + n * 0.10)
            } else if nx < 0.35 {
                lime_mid.scale(0.90 + n * 0.16)
            } else {
                lime_shd.scale(0.88 + n * 0.18)
            };
            fb.set(x, y, col);
        }

        // Crisp 1px left rim highlight on the cylindrical tower curvature
        if !is_stringcourse && !is_crimson_band {
            fb.set(cx - half_w + 1, y, lime_lit.scale(1.06));
        }
    }

    // 2. Arched Stone Entrance Doorway & Flickering Wall Sconce at Tower Base
    for dy in 0..11 {
        let y = base_y - dy;
        let half_w = if dy >= 8 { 3 - (dy - 8) } else { 3 };
        for dx in -half_w..=half_w {
            let is_plank = (dx + 4).rem_euclid(2) == 0;
            fb.set(cx + dx, y, if is_plank { wood_dk } else { wood_mid });
        }
        // Stone voussoir arch outline
        fb.set(cx - half_w - 1, y, lime_lit);
        fb.set(cx + half_w + 1, y, lime_shd);
    }
    fb.rect(cx - 2, base_y - 11, 5, 1, lime_lit);
    // Iron hinge straps & latch
    fb.rect(cx - 2, base_y - 7, 3, 1, iron_dk);
    fb.rect(cx - 2, base_y - 3, 3, 1, iron_dk);
    // Warm flickering iron sconce beside the arched door
    let sconce_x = cx - 10;
    let sconce_y = base_y - 8;
    fb.rect(sconce_x, sconce_y, 2, 3, iron_dk);
    if lit {
        draw_flicker_flame(
            fb,
            sconce_x,
            sconce_y - 1,
            env.t,
            409,
            1,
            pal.flame_core,
            pal.flame_outer,
            0.85,
        );
    }

    // 3. Narrow Spiral-Stair Slit Windows Glowing Warm Amber
    let slits: [(i32, i32); 3] = [(cx - 4, 149), (cx + 4, 140), (cx - 3, 129)];
    let win_glow = if lit {
        1.0
    } else if env.daylight < 0.55 {
        0.55
    } else {
        0.0
    };
    for (idx, &(wx, wy)) in slits.iter().enumerate() {
        // Recessed dark stone embrasure
        fb.rect(wx - 1, wy - 1, 4, 6, mortar);
        fb.rect(wx - 1, wy + 5, 4, 1, lime_lit); // narrow stone sill
        if win_glow > 0.05 {
            let flick = 0.90 + 0.10 * (env.t * 5.2 + idx as f32 * 2.3).sin();
            draw_glow_halo(fb, wx, wy + 2, 9, pal.flame_outer, 0.24 * win_glow * flick);
            fb.rect(wx, wy, 2, 4, pal.flame_outer.lerp(pal.flame_core, 0.55));
            fb.rect(wx, wy + 1, 1, 2, pal.flame_core);
        } else {
            fb.rect(wx, wy, 2, 4, iron_dk);
        }
    }

    // 4. Corbelled Stone Cornice & Overhanging Gallery Slab (y = 119..=123)
    // Stepped stone corbel brackets under the overhanging gallery deck
    fb.rect(cx - 11, 122, 23, 1, lime_shd);
    for dx in (-12..=12).step_by(3) {
        fb.rect(cx + dx, 122, 2, 2, if dx < 0 { lime_mid } else { lime_shd });
    }
    // Overhanging stone gallery walkway slab
    fb.rect(cx - 14, 120, 29, 2, lime_mid);
    fb.rect(cx - 14, 120, 15, 1, lime_lit);
    fb.rect(cx + 1, 121, 14, 1, lime_shd);
    if env.snow_cover > 0.28 {
        let s = (env.snow_cover * 0.80).clamp(0.0, 0.88);
        fb.rect_blend(cx - 14, 119, 29, 1, snow, s);
    }

    // 5. Glass Lantern Room with Fresnel Lens Core (y = 104..=119)
    // Solid iron service drum at bottom of lantern room
    fb.rect(cx - 8, 114, 17, 6, iron_dk);
    fb.rect(cx - 7, 114, 5, 5, iron_hi);

    // Front wrought-iron gallery handrail & vertical balusters wrapping around the lantern drum
    fb.rect(cx - 14, 116, 29, 1, iron_hi);
    for dx in (-14..=14).step_by(3) {
        fb.rect(cx + dx, 117, 1, 3, iron_dk);
    }

    // Glass glazing chamber (y = 104..=113, x = cx - 8..=cx + 8)
    let glass_base = if lit {
        Rgb::hex(0xf6be52)
    } else {
        Rgb::hex(0x88b4cc).mul(env.ambient)
    };
    let glass_core = if lit {
        Rgb::hex(0xfffbe0)
    } else {
        Rgb::hex(0xd6ebf7).mul(env.ambient)
    };
    for y in 104..=113 {
        for dx in -7..=7 {
            let dist = ((dx as f32 / 7.0).powi(2) + ((y - LANTERN_CY) as f32 / 5.0).powi(2))
                .sqrt()
                .min(1.0);
            let col = glass_core.lerp(glass_base, dist);
            fb.set(cx + dx, y, col);
        }
    }
    // Iron corner & vertical window mullions framing the glass panes
    for &mx in &[cx - 8, cx - 3, cx + 3, cx + 8] {
        fb.rect(mx, 104, 1, 10, iron_dk);
    }
    fb.rect(cx - 8, 108, 17, 1, iron_dk.lerp(glass_base, 0.35));

    // 6. Conical Weathered Crimson/Copper Dome, Cupola & Finial Spire (y = 84..=104)
    // Projecting eaves ring above the glass lantern room
    fb.rect(cx - 10, 103, 21, 1, dome_shd);
    fb.rect(cx - 9, 102, 19, 1, dome_lit);

    // Curved conical dome (y = 93..=101)
    for dy in 0..9 {
        let y = 101 - dy;
        let fy = dy as f32 / 8.0; // 0 at eaves -> 1 at cupola
        let half_w = ((1.0 - fy * fy).max(0.0).sqrt() * 8.5 + 1.0).round() as i32;
        for dx in -half_w..=half_w {
            let nx = dx as f32 / half_w.max(1) as f32;
            let is_rib = dx == 0 || dx.abs() == (half_w / 2).max(1);
            let col = if env.snow_cover > 0.30 && dy >= 2 && nx < 0.25 {
                dome_lit.lerp(snow, (env.snow_cover * 0.78).clamp(0.0, 0.86))
            } else if is_rib {
                dome_shd
            } else if nx < -0.22 {
                dome_lit
            } else if nx < 0.35 {
                if dy == 4 && dx == -1 {
                    patina // subtle weathered copper verdigris glint
                } else {
                    dome_mid
                }
            } else {
                dome_shd
            };
            fb.set(cx + dx, y, col);
        }
    }

    // Cupola ventilator orb & copper lightning finial + weathervane
    fb.rect(cx - 2, 91, 5, 2, dome_mid);
    fb.rect(cx - 1, 90, 3, 2, dome_lit);
    fb.rect(cx, 84, 1, 6, iron_hi);
    // Weathervane arrow pointing inland with the coastal breeze
    fb.rect(cx - 3, 86, 7, 1, iron_hi);
    fb.set(cx + 3, 85, iron_hi);
    fb.set(cx + 3, 87, iron_hi);
    fb.set(cx - 3, 85, dome_lit);
}

// ---------------------------------------------------------------------------
// Hero Landmark 2: Adjoining Stone Keeper's Cottage & Curling Chimney Smoke
// ---------------------------------------------------------------------------

fn draw_keepers_cottage(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    w: &EffectiveWeather,
    pal: &KingdomPalette,
    lit: bool,
) {
    let x0 = 338;
    let x1 = 385;
    let base_y = CLIFF_TOP_Y;
    let wall_top = 150;
    let roof_peak = 138;

    let stone_lit = pal.stone_lit.mul(env.ambient);
    let stone_mid = pal.stone_shd.lerp(pal.stone_lit, 0.42).mul(env.ambient);
    let stone_shd = pal.stone_shd.mul(env.ambient);
    let mortar = pal.stone_shd.scale(0.55).mul(env.ambient);
    let slate_lit = Rgb::hex(0x4e6274).mul(env.ambient);
    let slate_mid = Rgb::hex(0x324150).mul(env.ambient);
    let slate_shd = Rgb::hex(0x1f2a36).mul(env.ambient);
    let wood_dk = Rgb::hex(0x281e1a).mul(env.ambient);
    let wood_mid = Rgb::hex(0x4d382c).mul(env.ambient);
    let snow = Rgb::hex(0xdce8f4).mul(env.ambient);

    // 1. Stone Chimney & Curling Wind-Drifted Smoke (x = 373..=378)
    let chim_x = 375;
    let chim_top = 132;
    let wind_drift = 10.0 + (w.wind_kmh * 0.45).clamp(0.0, 20.0);
    let smoke_col = Rgb::hex(0xc8d4e0).mul(env.ambient).lerp(env.sky_horizon, 0.42);
    for i in 0..10u32 {
        let seed = i.wrapping_mul(53).wrapping_add(19);
        let life = (env.t * 0.28 + i as f32 * 0.10).rem_euclid(1.0);
        let sway = (life * TAU + hash01(seed) * TAU).sin() * (1.8 + life * 4.5);
        let sx = (chim_x as f32 + life * wind_drift + sway).round() as i32;
        let sy = (chim_top as f32 - 2.0 - life * 28.0).round() as i32;
        let r = (1.2 + life * 3.2).round() as i32;
        let alpha = (1.0 - life).powf(1.3) * (life * 6.0).min(1.0) * 0.36;
        fb.disc(sx, sy, r, smoke_col, alpha);
    }

    // Chimney masonry stack
    fb.rect(chim_x - 2, chim_top, 6, 14, stone_mid);
    fb.rect(chim_x - 2, chim_top, 2, 14, stone_lit);
    fb.rect(chim_x + 2, chim_top, 2, 14, stone_shd);
    fb.rect(chim_x - 3, chim_top, 8, 2, stone_lit);
    fb.rect(chim_x - 1, chim_top - 1, 4, 1, mortar);

    // 2. Dressed Stone Cottage Walls (x = 338..=385, y = 150..=166)
    for y in wall_top..=base_y {
        let row = (y - wall_top) / 4;
        let in_row = (y - wall_top).rem_euclid(4);
        let off: i32 = if row.rem_euclid(2) == 0 { 0 } else { 3 };
        for x in x0..=x1 {
            let bx = (x - x0 + off).rem_euclid(6);
            let bid = (x - x0 + off).div_euclid(6);
            let n = hash01((bid as u32).wrapping_mul(83) ^ (row as u32).wrapping_mul(29));
            let col = if in_row == 0 || bx == 0 {
                mortar
            } else if x <= x0 + 2 || x >= x1 - 2 {
                // Dressed corner quoins
                if row.rem_euclid(2) == 0 {
                    stone_lit
                } else {
                    stone_shd
                }
            } else if y == wall_top + 1 {
                stone_shd.scale(0.82) // eaves shadow
            } else if n > 0.65 {
                stone_lit
            } else if n > 0.25 {
                stone_mid
            } else {
                stone_shd
            };
            fb.set(x, y, col);
        }
    }

    // 3. Steep Pitched Coastal Slate Roof (y = 138..=150)
    for y in roof_peak..=wall_top {
        let dy = y - roof_peak;
        let left_eave = (x0 - 2 + (wall_top - y) / 2).max(336);
        let right_eave = x1 + 3 - (wall_top - y);
        for x in left_eave..=right_eave {
            let is_ridge = y <= roof_peak + 1;
            let is_shingle_line = dy.rem_euclid(3) == 0;
            let shingle_var = hash01(
                ((x / 3) as u32).wrapping_mul(47) ^ ((y / 3) as u32).wrapping_mul(61),
            );
            let col = if env.snow_cover > 0.22 && y <= wall_top - 2 {
                let s = (env.snow_cover * 0.85).clamp(0.0, 0.92);
                let base = if is_ridge { slate_lit } else { slate_mid };
                base.lerp(snow, s * (0.72 + shingle_var * 0.28))
            } else if is_ridge {
                slate_lit
            } else if is_shingle_line {
                slate_shd
            } else if shingle_var > 0.55 {
                slate_lit
            } else {
                slate_mid
            };
            fb.set(x, y, col);
        }
    }
    // Overhanging wooden eaves trim & winter icicles
    fb.rect(x0 - 2, wall_top, x1 - x0 + 6, 1, wood_dk);
    if env.frozen {
        for x in ((x0 - 1)..=(x1 + 2)).step_by(4) {
            let icicle_len = 2 + (hash_u32((x as u32).wrapping_mul(29)) % 3) as i32;
            fb.rect(x, wall_top + 1, 1, icicle_len, Rgb::hex(0xc4e2f8).mul(env.ambient));
        }
    }

    // 4. Timber Door & Two Warm Glowing Mullioned Windows
    // Oak cottage door (x = 357..=363)
    fb.rect(356, base_y - 10, 9, 11, mortar);
    for dx in 0..7 {
        fb.rect(
            357 + dx,
            base_y - 9,
            1,
            10,
            if dx.rem_euclid(2) == 0 { wood_dk } else { wood_mid },
        );
    }
    fb.rect(356, base_y - 10, 9, 1, stone_lit); // stone lintel
    fb.set(362, base_y - 4, pal.flame_core.mul(env.ambient)); // brass handle

    // Mullioned glowing windows (left x = 344..351, right x = 369..376)
    let win_vis = if lit {
        1.0
    } else if env.daylight < 0.52 {
        0.52
    } else {
        0.0
    };
    for (idx, &wx) in [344, 369].iter().enumerate() {
        let wy = 154;
        fb.rect(wx - 1, wy - 1, 9, 8, wood_dk);
        fb.rect(wx - 1, wy + 7, 9, 1, stone_lit); // stone sill
        if win_vis > 0.05 {
            let flick = 0.90 + 0.10 * (env.t * 4.4 + idx as f32 * 1.9).sin();
            draw_glow_halo(fb, wx + 3, wy + 3, 18, pal.flame_outer, 0.22 * win_vis * flick);
            draw_glow_halo(fb, wx + 3, wy + 3, 8, pal.flame_core, 0.34 * win_vis * flick);
            fb.rect(wx, wy, 7, 6, pal.flame_outer.lerp(pal.flame_core, 0.62));
            fb.rect(wx + 1, wy + 1, 5, 4, pal.flame_core);
        } else {
            fb.rect(wx, wy, 7, 6, Rgb::hex(0x3a4d5e).mul(env.ambient));
        }
        // Dark timber cross-mullions
        fb.rect(wx + 3, wy, 1, 6, wood_dk);
        fb.rect(wx, wy + 3, 7, 1, wood_dk);
    }
}

// ---------------------------------------------------------------------------
// Windswept Coastal Sea-Grass Tufts on Cliff Ledges
// ---------------------------------------------------------------------------

fn draw_coastal_grass_tufts(fb: &mut FrameBuf, env: &SceneEnv, pal: &KingdomPalette) {
    let g_lit = pal.grass_lit.mul(env.ambient);
    let g_shd = pal.grass_shd.mul(env.ambient);

    for x in (232..474).step_by(9) {
        if (306..=387).contains(&x) {
            continue; // keep lighthouse & cottage footprint clean
        }
        let s = (x as u32).wrapping_mul(79).wrapping_add(13);
        if hash01(s) < 0.35 {
            continue;
        }
        let gy = cliff_surface_y(x);
        let blades = 2 + (hash_u32(s.wrapping_add(1)) % 3) as i32;
        for b in 0..blades {
            let h = 3 + (hash_u32(s.wrapping_add((b as u32).wrapping_mul(11))) % 4) as i32;
            let sway = ((env.t * 2.4 + x as f32 * 0.13 + b as f32).sin() * 1.1 + 0.8).round() as i32;
            let bx = x + b * 2 - 2;
            fb.line(
                bx,
                gy,
                bx + sway,
                gy - h,
                if b.rem_euclid(2) == 0 { g_lit } else { g_shd },
                0.92,
            );
        }
    }
}

// ---------------------------------------------------------------------------
// White Sea-Foam Mist & Surf Spray at the Rocky Cliff Base
// ---------------------------------------------------------------------------

fn draw_cliff_sea_foam(fb: &mut FrameBuf, w: &EffectiveWeather, env: &SceneEnv, water_y: i32) {
    let wind_boost = (0.75 + (w.wind_kmh / 32.0).clamp(0.0, 1.35)).min(2.0);
    let foam_bright = Rgb::hex(0xe8f3fc).mul(env.ambient).lerp(env.sky_horizon, 0.25);
    let foam_mist = Rgb::hex(0xb8cfe2).mul(env.ambient).lerp(env.sky_horizon, 0.38);

    // 1. Surging lacy white sea-foam shelf where ocean swells kiss the cliff base
    for x in 210..476 {
        let wave1 = (env.t * 1.85 + x as f32 * 0.095).sin();
        let wave2 = (env.t * 1.15 - x as f32 * 0.17).cos();
        let surge = ((wave1 * 0.6 + wave2 * 0.4) * 0.5 + 0.5) * wind_boost;
        let crest = (surge * 2.6).round() as i32;
        if crest <= 0 {
            continue;
        }
        let n = hash01((x as u32).wrapping_mul(59).wrapping_add(7));
        if n > 0.22 {
            let alpha = if env.frozen { 0.48 } else { (0.40 + surge * 0.26).min(0.82) };
            fb.blend(x, water_y - 1, foam_bright, alpha);
            if crest >= 2 && n > 0.45 {
                fb.blend(x, water_y - 2, foam_mist, alpha * 0.72);
            }
            if crest >= 3 && n > 0.68 {
                fb.blend(x, water_y - 3, foam_mist, alpha * 0.48);
            }
        }
    }

    // 2. Periodic feather-soft sea-spray mist plumes erupting off key rocky outcrops
    if env.frozen {
        return;
    }
    let spray_sites: [(i32, f32); 5] = [
        (224, 0.0),
        (244, 1.7),
        (272, 3.2),
        (398, 2.4),
        (438, 4.5),
    ];
    for (idx, &(sx, phase_off)) in spray_sites.iter().enumerate() {
        let cycle = (env.t * 0.48 + phase_off).rem_euclid(1.0);
        // Quick rise, soft misty fade
        let burst = (cycle * 3.8).min(1.0) * (1.0 - cycle).powf(1.35);
        if burst <= 0.04 {
            continue;
        }
        let lift = cycle * (7.0 + wind_boost * 5.0);
        let drift = cycle * (4.0 + wind_boost * 4.5);
        for p in 0..5u32 {
            let ps = (idx as u32)
                .wrapping_mul(73)
                .wrapping_add(p.wrapping_mul(29))
                .wrapping_add(11);
            let ox = (hash01(ps) - 0.5) * 14.0 + drift;
            let oy = lift * (0.55 + hash01(ps.wrapping_add(1)) * 0.65);
            let px = (sx as f32 + ox).round() as i32;
            let py = (water_y as f32 - 2.0 - oy).round() as i32;
            if py < water_y - 16 || py >= water_y {
                continue;
            }
            let r = if p.is_multiple_of(2) { 2 } else { 1 };
            fb.disc(px, py, r, foam_mist, burst * 0.32);
            if p == 0 {
                fb.blend(px, py, foam_bright, burst * 0.55);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Dramatic Sweeping Volumetric Lighthouse Light Cone & Fresnel Lamp Core
// ---------------------------------------------------------------------------

fn draw_lighthouse_beam(
    fb: &mut FrameBuf,
    w: &EffectiveWeather,
    env: &SceneEnv,
    pal: &KingdomPalette,
    water_y: i32,
) {
    // Smooth continuous rotation driven by `(env.t * 0.65).sin()`
    let angle = env.t * 0.65;
    let sweep = -angle.sin();
    let facing = angle.cos();

    let fog = w.condition.fog_density();
    let rain = w.condition.rain_intensity();
    let night_factor = (1.0 - env.daylight).clamp(0.0, 1.0);
    let dim_factor = night_factor
        .max(env.twilight * 0.85)
        .max(env.storminess * 0.68)
        .max(fog * 0.72);
    let beam_vis = (0.16 + dim_factor * 0.84).clamp(0.0, 1.0);
    let scatter = (1.0 + fog * 0.40 + rain * 0.22).clamp(1.0, 1.55);

    let core_col = Rgb::hex(0xfff5c4);
    let outer_col = pal.flame_outer.lerp(Rgb::hex(0xffcc66), 0.55);

    // Primary volumetric beam sweeping smoothly left <-> right across the misty bay & headland
    let primary_str = beam_vis * (0.78 + 0.22 * facing.max(0.0));
    draw_volumetric_cone(
        fb,
        env,
        sweep,
        290.0,
        primary_str,
        scatter,
        water_y,
        core_col,
        outer_col,
    );

    // Subtle opposing Fresnel counter-beam so both sea & headland feel alive with light
    let counter_str = beam_vis * (0.44 + 0.16 * (-facing).max(0.0));
    draw_volumetric_cone(
        fb,
        env,
        -sweep,
        210.0,
        counter_str,
        scatter,
        water_y,
        core_col,
        outer_col,
    );

    // Radiant additive lamp core flaring brightly when the optic swings past the viewer!
    let head_on_flare = 1.0 + 0.55 * facing.max(0.0).powi(3) + 0.25 * (-facing).max(0.0).powi(3);
    let outer_r = (36.0 * head_on_flare.min(1.42)).round() as i32;
    let mid_r = (18.0 * head_on_flare.min(1.30)).round() as i32;

    draw_glow_halo(
        fb,
        LANTERN_CX,
        LANTERN_CY,
        outer_r,
        outer_col,
        (0.24 * beam_vis * head_on_flare).min(0.42),
    );
    draw_glow_halo(
        fb,
        LANTERN_CX,
        LANTERN_CY,
        mid_r,
        core_col,
        (0.38 * beam_vis * head_on_flare).min(0.62),
    );
    draw_glow_halo(
        fb,
        LANTERN_CX,
        LANTERN_CY,
        7,
        Rgb::hex(0xfffde6),
        (0.56 * beam_vis).min(0.75),
    );

    // Crisp horizontal Fresnel lens star-glint across the lantern glass
    let glint_half = (8.0 + 10.0 * facing.max(0.0).powi(2)).round() as i32;
    for dx in -glint_half..=glint_half {
        let fall = 1.0 - (dx.abs() as f32 / (glint_half + 1) as f32);
        fb.add_blend(
            LANTERN_CX + dx,
            LANTERN_CY,
            Rgb::hex(0xfffde6),
            fall * fall * 0.55 * beam_vis,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_volumetric_cone(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    dir_x: f32,
    max_len: f32,
    strength: f32,
    scatter: f32,
    water_y: i32,
    core_col: Rgb,
    outer_col: Rgb,
) {
    let abs_dir = dir_x.abs();
    if abs_dir < 0.04 || strength <= 0.01 {
        return;
    }

    let w_px = fb.w as i32;
    let reach = (28.0 + (max_len - 28.0) * abs_dir).round() as i32;
    let reach_f = reach.max(1) as f32;
    let step_x: i32 = if dir_x >= 0.0 { 1 } else { -1 };
    // Slight downward maritime tilt so the golden light sweeps across mist & reflects in the bay
    let slope_y = 0.095 + (1.0 - abs_dir) * 0.05;

    for dist in 3..=reach {
        let x = LANTERN_CX + step_x * dist;
        if x < 0 || x >= w_px {
            break;
        }
        let p = dist as f32 / reach_f;
        let frac = dist as f32 / max_len.max(1.0);
        let half_h = 3.5 + frac * 35.0 + (1.0 - abs_dir) * p * 11.0;
        let cy = LANTERN_CY as f32 + dist as f32 * slope_y;

        // Smooth distance attenuation + drifting volumetric coastal-mist streaks (per column)
        let dist_fade = (1.0 - p) * (1.0 - p * 0.35);
        let mist_wisp = 0.86
            + 0.14
                * ((x as f32 * 0.042 + env.t * 0.55).sin() * 0.65
                    + (x as f32 * 0.095 - env.t * 0.32).cos() * 0.35);
        let col_alpha = dist_fade * strength * scatter * mist_wisp * 0.32;
        if col_alpha <= 0.004 {
            continue;
        }

        let inv_h = 1.0 / half_h.max(1.0);
        let y0 = ((cy - half_h).floor() as i32).max(0);
        let y1 = ((cy + half_h).ceil() as i32).min(water_y - 1);

        for y in y0..=y1 {
            let ny = ((y as f32 - cy) * inv_h).abs().min(1.0);
            let edge = 1.0 - ny * ny;
            let a = col_alpha * edge * edge;
            if a > 0.004 {
                let tint = core_col.lerp(outer_col, (ny * 0.65 + p * 0.45).clamp(0.0, 1.0));
                fb.add_blend(x, y, tint, a);
            }
        }
    }
}
