//! `weather:windmill` — Mill & Meadow (*Kingdom Two Crowns* style, `480 × 270`).
//!
//! A pastoral autumn farmstead along a calm mirror millpond:
//! - Warm painterly sky, rim-lit clouds, golden diagonal god-rays, and gliding birds
//! - Hazy rolling hills, drifting golden mist bands, autumn conifers & russet oak woodland
//! - Hero medieval stone-and-timber windmill atop a grassy knoll with 4 wide latticed
//!   canvas-and-timber sails whose smooth rotation gently tracks `w.wind_kmh`
//! - Cozy adjoining miller's stone cottage with curling chimney smoke, glowing mullioned
//!   windows, wooden millrace chute, and turning waterwheel splashing foam into the millpond
//! - Swaying golden wheat meadow, bound sheaves, haystacks, timber rail fences, warm iron
//!   lantern posts, drifting autumn leaves (or frost crystals when snowy), mossy embankment,
//!   reeds, and full-width mirror-water reflection.

use crate::system::kingdom_art::{
    draw_conifer_ridge, draw_distant_birds, draw_glow_halo, draw_god_rays, draw_kingdom_clouds,
    draw_kingdom_sky, draw_kingdom_water, draw_kingdom_weather_fx, draw_lantern_post,
    draw_mist_band, draw_misty_mountains, draw_shoreline_reeds, draw_stone_embankment,
    draw_woodland_trees, KingdomPalette, DEFAULT_WATER_Y,
};
use crate::system::weather::EffectiveWeather;
use crate::system::weather_scene::{hash01, hash_u32, FrameBuf, Rgb, SceneEnv};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

pub(crate) fn render(fb: &mut FrameBuf, w: &EffectiveWeather, env: &SceneEnv) {
    let pal = KingdomPalette::autumn().with_snow(env.snow_cover);
    let water_y = DEFAULT_WATER_Y;
    let ground_y = 184;
    let lit = env.lights_on || env.twilight > 0.22;

    // Warm golden-amber autumn mist that cools gently toward silver-white under snow
    let warm_mist = pal
        .haze_tint
        .lerp(Rgb::hex(0xf2c278), 0.42 * (1.0 - env.snow_cover * 0.65));

    // 1. Sky, rim-lit clouds, golden diagonal god-rays & distant gliding birds
    draw_kingdom_sky(fb, w, env, &pal, water_y, 0.0);
    draw_kingdom_clouds(fb, env, 0.0, water_y - 26, 0.0);
    draw_god_rays(fb, env, water_y, 0.90);
    draw_distant_birds(fb, env, 48, 7, 10.2);

    // 2. Deep multi-plane rolling hills, low golden mist & autumn conifer/oak woodland
    draw_misty_mountains(fb, env, 12.0, 158, 22.0, 71, pal.far_mtn, 0.56);
    draw_mist_band(fb, env, 158, 14, 0.0, 0.24, warm_mist);
    draw_misty_mountains(fb, env, 48.0, 169, 15.0, 137, pal.far_forest, 0.38);
    draw_conifer_ridge(
        fb,
        env,
        0.0,
        174,
        16,
        36,
        13,
        83,
        pal.far_forest,
        0.32,
        env.snow_cover,
    );
    draw_mist_band(fb, env, 174, 11, 0.0, 0.22, warm_mist);

    let oak_mid = Rgb::hex(0xb8582a).lerp(Rgb::hex(0xdce8f4), env.snow_cover * 0.58);
    draw_woodland_trees(
        fb,
        env,
        0.0,
        183,
        52,
        109,
        pal.trunk,
        pal.near_foliage,
        oak_mid,
        pal.near_accent,
        0.14,
    );
    draw_mist_band(fb, env, 181, 8, 0.0, 0.14, warm_mist);

    // 3. Continuous mossy stone embankment along the millpond edge
    draw_stone_embankment(fb, env, 0.0, ground_y, water_y, &pal);

    // 4. Gentle grassy knoll on the left-center supporting the windmill
    draw_grassy_knoll(fb, env, &pal, 142, ground_y);

    // 5. Midground meadow props: timber rail fences, haystacks & swaying golden wheat field
    draw_rail_fence(fb, env, 14, 88, ground_y);
    draw_rail_fence(fb, env, 298, 412, ground_y);
    draw_haystack(fb, env, 344, ground_y, 26, 19);
    draw_haystack(fb, env, 392, ground_y, 20, 15);
    draw_wheat_meadow(fb, w, env, 4, 70, ground_y, 31);
    draw_wheat_meadow(fb, w, env, 302, 474, ground_y, 59);

    // 6. Hero medieval stone-and-timber Windmill atop the grassy knoll
    draw_windmill(fb, w, env, &pal, 142, 173, lit);

    // 7. Adjoining miller's stone cottage, chimney smoke & turning waterwheel
    draw_miller_cottage(fb, w, env, &pal, 200, ground_y, lit);
    draw_waterwheel_and_sluice(fb, w, env, &pal, 270, 182, water_y);

    // 8. Foreground pastoral touches: bound wheat sheaves, warm iron lantern posts & reeds
    draw_wheat_sheaf(fb, env, 318, ground_y);
    draw_wheat_sheaf(fb, env, 370, ground_y);
    draw_wheat_sheaf(fb, env, 444, ground_y);

    draw_lantern_post(fb, env, 94, ground_y, 26, lit, &pal);
    draw_lantern_post(fb, env, 292, ground_y, 24, lit, &pal);
    draw_lantern_post(fb, env, 422, ground_y, 24, lit, &pal);

    draw_shoreline_reeds(fb, env, 0.0, water_y, 91, pal.grass_shd);
    draw_wheel_splash_foam(fb, w, env, 270, water_y);

    // 9. Drifting autumn leaves (or shimmering frost crystals when snowy)
    draw_meadow_particles(fb, w, env, water_y);

    // 10. Signature full-width mirror millpond & crisp weather FX overlay
    draw_kingdom_water(fb, w, env, &pal, water_y, 0.0);
    draw_kingdom_weather_fx(fb, w, env, water_y, 0.0);
}

// ---------------------------------------------------------------------------
// Grassy Knoll & Cobble Mill Path
// ---------------------------------------------------------------------------

fn draw_grassy_knoll(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    cx: i32,
    ground_y: i32,
) {
    let half_w = 84i32;
    let peak_h = 13.0f32;
    let grass_lit = pal.grass_lit.mul(env.ambient);
    let grass_mid = pal.grass_lit.lerp(pal.grass_shd, 0.42).mul(env.ambient);
    let grass_shd = pal.grass_shd.mul(env.ambient);
    let earth = Rgb::hex(0x4b3c2c)
        .lerp(Rgb::hex(0x9fb2c8), env.snow_cover * 0.6)
        .mul(env.ambient);
    let stone_lit = pal.stone_lit.mul(env.ambient);
    let stone_shd = pal.stone_shd.mul(env.ambient);
    let moss = pal.moss.mul(env.ambient);

    for dx in -half_w..=half_w {
        let x = cx + dx;
        let u = dx as f32 / half_w as f32;
        let bell = 0.5 * (1.0 + (u * PI).cos());
        let h = (bell.powf(1.15) * peak_h).round() as i32;
        if h <= 0 {
            continue;
        }
        let top_y = ground_y - h;

        for y in top_y..=ground_y + 2 {
            let depth = y - top_y;
            let n = hash01(
                (x as u32).wrapping_mul(37) ^ (y as u32).wrapping_mul(73),
            );
            let col = if depth == 0 {
                if dx < 12 {
                    grass_lit.scale(1.06)
                } else {
                    grass_lit
                }
            } else if depth <= 2 {
                if n > 0.55 { grass_lit } else { grass_mid }
            } else if depth <= 5 {
                if n > 0.68 { grass_mid } else { grass_shd }
            } else if n > 0.72 {
                grass_shd
            } else {
                earth
            };
            fb.set(x, y, col);
        }

        // Delicate swaying grass tufts along the knoll crest
        let s = (x as u32).wrapping_mul(83).wrapping_add(19);
        if hash01(s) > 0.42 {
            let bh = 1 + (hash_u32(s.wrapping_add(1)) % 3) as i32;
            let sway = ((env.t * 2.1 + x as f32 * 0.13).sin() * 0.85).round() as i32;
            fb.set(x + sway, top_y - bh, grass_lit);
            if bh >= 2 {
                fb.set(x, top_y - 1, grass_mid);
            }
        }
    }

    // Winding stone-flagged path descending from the mill door down toward the left lantern
    for step in 0..8u32 {
        let frac = step as f32 / 7.0;
        let px = (cx as f32 - 4.0 - frac * 34.0).round() as i32;
        let py = (ground_y as f32 - 11.0 + frac * 11.0).round() as i32;
        let pw = 5 + (step as i32 / 3);
        fb.rect(px - pw / 2, py, pw, 2, stone_shd);
        fb.rect(px - pw / 2 + 1, py, (pw - 2).max(1), 1, stone_lit);
    }

    // Mossy fieldstone retaining boulders tucked into the right slope beside the cottage
    for &(bx, by, bw, bh) in &[(182, 179, 8, 5), (190, 181, 7, 4), (174, 181, 6, 4)] {
        fb.rect(bx, by, bw, bh, stone_shd);
        fb.rect(bx + 1, by, bw - 2, 2, stone_lit);
        fb.rect(bx + 1, by, 3, 1, moss);
    }
}

// ---------------------------------------------------------------------------
// Hero Medieval Stone-and-Timber Windmill + 4 Smoothly Rotating Sails
// ---------------------------------------------------------------------------

fn draw_windmill(
    fb: &mut FrameBuf,
    w: &EffectiveWeather,
    env: &SceneEnv,
    pal: &KingdomPalette,
    cx: i32,
    base_y: i32,
    lit: bool,
) {
    let stone_lit = pal.stone_lit.mul(env.ambient);
    let stone_mid = pal.stone_lit.lerp(pal.stone_shd, 0.45).mul(env.ambient);
    let stone_shd = pal.stone_shd.mul(env.ambient);
    let mortar = pal.stone_shd.scale(0.64).mul(env.ambient);
    let moss = pal.moss.mul(env.ambient);

    let timber_dark = Rgb::hex(0x36241b).mul(env.ambient);
    let timber_mid = Rgb::hex(0x523727).mul(env.ambient);
    let timber_lit = Rgb::hex(0x745037).mul(env.ambient);
    let plaster_lit = Rgb::hex(0xd2c1a2).mul(env.ambient);
    let plaster_shd = Rgb::hex(0x9a896f).mul(env.ambient);

    let cap_lit = Rgb::hex(0x6c3f30).mul(env.ambient);
    let cap_mid = Rgb::hex(0x4d2c24).mul(env.ambient);
    let cap_shd = Rgb::hex(0x2e1b18).mul(env.ambient);
    let snow_lit = Rgb::hex(0xe4effa).mul(env.ambient);
    let snow_shd = Rgb::hex(0x9cb4ce).mul(env.ambient);
    let iron = Rgb::hex(0x282930).mul(env.ambient);

    // 1. Rear wooden tailpole angling down to the left behind the tower
    fb.line(cx - 12, base_y - 84, cx - 35, base_y - 2, timber_dark, 0.96);
    fb.line(cx - 11, base_y - 84, cx - 34, base_y - 2, timber_mid, 0.85);
    fb.line(cx - 14, base_y - 68, cx - 26, base_y - 42, timber_dark, 0.90);
    fb.line(cx - 16, base_y - 46, cx - 29, base_y - 24, timber_dark, 0.90);

    // 2. Heavy dressed stone foundation plinth
    fb.rect(cx - 24, base_y - 4, 48, 5, stone_shd);
    fb.rect(cx - 23, base_y - 4, 34, 2, stone_lit);

    // 3. Weathered tapered stone lower tower (y = base_y - 45 .. base_y - 4)
    let stone_top = base_y - 45;
    let stone_h = 41i32;
    for dy in 0..stone_h {
        let y = stone_top + dy;
        let frac = dy as f32 / stone_h as f32;
        let hw = (16.0 + frac * 6.5).round() as i32;
        let row = dy / 4;
        let in_row = dy % 4;
        let row_off = if (row as u32).is_multiple_of(2) { 0 } else { 4 };

        for dx in -hw..=hw {
            let x = cx + dx;
            let bx = (dx + 32 + row_off) % 8;
            let bid = (dx + 32 + row_off) / 8;
            let n = hash01(
                (bid as u32).wrapping_mul(79) ^ (row as u32).wrapping_mul(41).wrapping_add(13),
            );
            let side_shade = ((dx as f32 / (hw as f32 + 1.0)) + 1.0) * 0.5;
            let is_mortar = in_row == 0 || bx == 0;

            let mut col = if is_mortar {
                mortar
            } else if dx == -hw || dx == -hw + 1 {
                stone_lit.scale(1.04)
            } else if dx >= hw - 2 {
                stone_shd.scale(0.84)
            } else if side_shade < 0.42 {
                stone_lit.lerp(stone_mid, n * 0.55)
            } else if side_shade < 0.72 {
                stone_mid.lerp(stone_shd, n * 0.45)
            } else {
                stone_shd.lerp(stone_mid, n * 0.25)
            };

            // Clinging mossy patina near lower stone courses
            if dy > stone_h - 14 && !is_mortar && n > 0.70 {
                col = col.lerp(moss, 0.65);
            }
            fb.set(x, y, col);
        }
    }

    // Arched heavy oak mill-doorway at base
    let door_top = base_y - 21;
    let door_h = 19i32;
    for dy in 0..door_h {
        let y = door_top + dy;
        let arch_inset = if dy == 0 {
            3
        } else if dy == 1 {
            1
        } else {
            0
        };
        let hw = 5 - arch_inset;
        // Stone voussoir surround
        fb.set(cx - hw - 1, y, stone_lit);
        fb.set(cx + hw + 1, y, stone_shd);
        if dy == 0 {
            fb.rect(cx - hw, y - 1, hw * 2 + 1, 1, stone_lit);
        }
        // Dark timber planks
        for dx in -hw..=hw {
            let plank = if ((dx + 8) as u32).is_multiple_of(2) {
                timber_dark
            } else {
                timber_mid
            };
            fb.set(cx + dx, y, plank);
        }
    }
    // Wrought-iron door hinges & stone threshold
    fb.rect(cx - 4, door_top + 6, 4, 1, iron);
    fb.rect(cx - 4, door_top + 13, 4, 1, iron);
    fb.rect(cx - 7, base_y - 2, 15, 2, stone_lit);
    if lit {
        // Warm lantern transom peep above door lintel
        fb.rect(cx - 2, door_top + 2, 5, 2, pal.flame_core);
        draw_glow_halo(fb, cx, door_top + 3, 10, pal.flame_outer, 0.22);
    }

    // Stone-story glowing mullioned windows (1 central upper + 2 narrow flanking windows)
    draw_mullioned_window(fb, env, pal, cx - 3, stone_top + 7, 7, 9, lit, true);
    draw_mullioned_window(fb, env, pal, cx - 15, stone_top + 22, 4, 6, lit, false);
    draw_mullioned_window(fb, env, pal, cx + 11, stone_top + 22, 4, 6, lit, false);

    // 4. Cantilevered timber gallery / balcony wrapping the mid-tower
    let gal_y = stone_top;
    // Support corbels underneath the gallery deck
    for kx in [-17, -11, -5, 5, 11, 17] {
        fb.rect(cx + kx, gal_y, 2, 3, timber_dark);
        fb.set(cx + kx, gal_y + 3, timber_dark);
    }
    // Timber deck planks
    fb.rect(cx - 20, gal_y - 2, 41, 2, timber_mid);
    fb.rect(cx - 20, gal_y - 2, 28, 1, timber_lit);
    // Vertical balustrade posts & handrail
    for px in (-19..=19).step_by(4) {
        fb.rect(cx + px, gal_y - 6, 1, 4, timber_dark);
    }
    fb.rect(cx - 20, gal_y - 7, 41, 1, timber_lit);
    if env.snow_cover > 0.15 {
        fb.rect(
            cx - 20,
            gal_y - 8,
            41,
            1,
            timber_lit.lerp(snow_lit, (env.snow_cover * 0.85).clamp(0.0, 0.9)),
        );
    }

    // 5. Timber-framed upper story (y = base_y - 78 .. base_y - 48)
    let upper_top = base_y - 78;
    let upper_h = 30i32;
    for dy in 0..upper_h {
        let y = upper_top + dy;
        let frac = dy as f32 / upper_h as f32;
        let hw = (12.0 + frac * 3.5).round() as i32;
        for dx in -hw..=hw {
            let x = cx + dx;
            let on_edge = dx <= -hw + 1 || dx >= hw - 1;
            let on_girt = dy == 0 || dy == 1 || dy == 14 || dy == 15 || dy == upper_h - 1;
            let on_center_post = dx.abs() <= 1 && dy >= 14;
            let col = if on_edge || on_girt || on_center_post {
                if dx < 0 { timber_mid } else { timber_dark }
            } else if dx < 2 {
                plaster_lit
            } else {
                plaster_lit.lerp(plaster_shd, (dx as f32 / hw as f32).clamp(0.0, 1.0))
            };
            fb.set(x, y, col);
        }
    }
    // Crisp diagonal oak X-bracing on upper timber panels
    fb.line(cx - 11, upper_top + 2, cx - 2, upper_top + 13, timber_dark, 0.92);
    fb.line(cx + 11, upper_top + 2, cx + 2, upper_top + 13, timber_dark, 0.92);
    fb.line(cx - 13, upper_top + 16, cx - 2, upper_top + 28, timber_dark, 0.88);
    fb.line(cx + 13, upper_top + 16, cx + 2, upper_top + 28, timber_dark, 0.88);

    // Upper timber story warm mullioned windows
    draw_mullioned_window(fb, env, pal, cx - 10, upper_top + 17, 5, 7, lit, false);
    draw_mullioned_window(fb, env, pal, cx + 5, upper_top + 17, 5, 7, lit, false);

    // Sack-hoist wooden boom & dangling pulley rope on the right upper wall
    fb.rect(cx + 13, upper_top + 9, 10, 2, timber_mid);
    fb.line(cx + 13, upper_top + 15, cx + 19, upper_top + 10, timber_dark, 0.95);
    let rope_sway = ((env.t * 1.4).sin() * (0.6 + (w.wind_kmh / 35.0).clamp(0.0, 1.4))).round() as i32;
    fb.line(
        cx + 21,
        upper_top + 11,
        cx + 21 + rope_sway,
        upper_top + 28,
        Rgb::hex(0xa8926d).mul(env.ambient),
        0.85,
    );

    // 6. Conical shingled cap (ogee bell silhouette, y = base_y - 106 .. base_y - 77)
    let cap_top = base_y - 106;
    let cap_h = 29i32;
    for dy in 0..cap_h {
        let y = cap_top + dy;
        let frac = dy as f32 / (cap_h - 1) as f32;
        let hw = (1.0 + frac.powf(0.76) * 14.5).round() as i32;
        let shingle_row = dy / 3;
        let in_shingle = dy % 3;

        for dx in -hw..=hw {
            let x = cx + dx;
            let side = ((dx as f32 / (hw as f32 + 1.0)) + 1.0) * 0.5;
            let stagger = (dx + (shingle_row % 2) * 2).rem_euclid(4) == 0;
            let mut col = if in_shingle == 2 && stagger {
                cap_shd
            } else if side < 0.38 {
                cap_lit
            } else if side < 0.72 {
                cap_mid
            } else {
                cap_shd
            };

            // Snow cap settling naturally on upper & sunlit-left shingle slopes
            if env.snow_cover > 0.08 && (dy < 11 || (dx < hw / 3 && in_shingle == 0)) {
                let s = (env.snow_cover * if dy < 11 { 0.92 } else { 0.62 }).clamp(0.0, 0.92);
                let sc = if side < 0.52 { snow_lit } else { snow_shd };
                col = col.lerp(sc, s);
            }
            fb.set(x, y, col);
        }
    }
    // Overhanging eave shadow & icicles when frozen
    fb.rect(cx - 15, upper_top, 31, 1, cap_shd);
    if env.frozen {
        for ix in (-13..=13).step_by(4) {
            let ih = 2 + (hash_u32((ix + 20) as u32) % 3) as i32;
            fb.rect(cx + ix, upper_top + 1, 1, ih, snow_lit);
        }
    }

    // Iron weathervane finial atop the conical cap
    fb.rect(cx, cap_top - 7, 1, 7, iron);
    fb.rect(cx - 2, cap_top - 4, 5, 1, iron);
    fb.rect(cx + 1, cap_top - 6, 4, 2, Rgb::hex(0xb8562d).mul(env.ambient));

    // 7. 4 Wide Latticed Canvas-and-Timber Sails rotating smoothly with `w.wind_kmh`
    let hub_x = cx;
    let hub_y = base_y - 79;

    // Soft cast shadow behind hub so the sails pop forward with depth
    fb.disc(hub_x + 1, hub_y + 2, 6, Rgb::hex(0x0b0a0e), 0.32);

    let wind_speed = 0.22 + (w.wind_kmh / 34.0).clamp(0.0, 0.85);
    let base_ang = (env.t * wind_speed).rem_euclid(TAU);
    draw_windmill_sails(fb, env, hub_x, hub_y, base_ang);

    // Central oak & iron windshaft hub cap
    fb.disc(hub_x, hub_y, 4, timber_dark, 1.0);
    fb.disc(hub_x, hub_y, 3, timber_mid, 1.0);
    fb.disc(hub_x, hub_y, 2, iron, 1.0);
    fb.set(hub_x - 1, hub_y - 1, Rgb::hex(0xa8aeb8).mul(env.ambient));
}

/// Renders all 4 wide latticed canvas-and-timber windmill sails via inverse-projection
/// bounding-box rasterization so edges stay razor-sharp with zero gaps at every angle.
fn draw_windmill_sails(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    hub_x: i32,
    hub_y: i32,
    base_ang: f32,
) {
    let spar_dark = Rgb::hex(0x3a261c).mul(env.ambient);
    let spar_lit = Rgb::hex(0x6e4d35).mul(env.ambient);
    let lath_col = Rgb::hex(0x523928).mul(env.ambient);

    // Warm woven sailcloth catching golden twilight or frost tint when cold
    let canvas_base = Rgb::hex(0xe2d3b2)
        .lerp(Rgb::hex(0xf4c488), env.twilight * 0.45)
        .lerp(Rgb::hex(0xdde8f4), env.snow_cover * 0.35)
        .mul(env.ambient);
    let canvas_shd = canvas_base.scale(0.84);

    let sail_len = 52.0f32;
    let sail_start = 11.5f32;
    let sail_w = 11.2f32;

    for b in 0..4u32 {
        let ang = base_ang + (b as f32) * FRAC_PI_2;
        let ca = ang.cos();
        let sa = ang.sin();
        // Trailing sailcloth extends along the perpendicular (-sa, ca)
        let pa = -sa;
        let pb = ca;

        // Compute tight integer bounding box from the 4 corners of this sail blade
        let corners = [
            (-1.6 * pa, -1.6 * pb),
            (11.8 * pa, 11.8 * pb),
            (sail_len * ca - 1.6 * pa, sail_len * sa - 1.6 * pb),
            (sail_len * ca + 11.8 * pa, sail_len * sa + 11.8 * pb),
        ];
        let mut min_x = i32::MAX;
        let mut max_x = i32::MIN;
        let mut min_y = i32::MAX;
        let mut max_y = i32::MIN;
        for &(cx_o, cy_o) in &corners {
            min_x = min_x.min(cx_o.floor() as i32);
            max_x = max_x.max(cx_o.ceil() as i32);
            min_y = min_y.min(cy_o.floor() as i32);
            max_y = max_y.max(cy_o.ceil() as i32);
        }

        let x0 = (hub_x + min_x).max(0);
        let x1 = (hub_x + max_x).min(fb.w as i32 - 1);
        let y0 = (hub_y + min_y).max(0);
        let y1 = (hub_y + max_y).min(fb.h as i32 - 1);

        for py in y0..=y1 {
            let dy = (py - hub_y) as f32;
            for px in x0..=x1 {
                let dx = (px - hub_x) as f32;
                let u = dx * ca + dy * sa;
                if !(-0.5..=sail_len + 0.5).contains(&u) {
                    continue;
                }
                let v = dx * pa + dy * pb;
                if !(-1.35..=sail_w + 0.4).contains(&v) {
                    continue;
                }

                // 1. Heavy central wooden stock / whip spar
                if v.abs() <= 1.25 {
                    let col = if v >= 0.0 { spar_lit } else { spar_dark };
                    fb.set(px, py, col);
                    continue;
                }

                // 2. Trailing latticed frame & taut woven canvas
                if u >= sail_start && u <= sail_len - 0.5 && v > 0.0 {
                    let on_outer_bar = v >= sail_w - 1.15;
                    let on_mid_bar = (v - 5.5).abs() <= 0.58;
                    let u_rel = u - sail_start;
                    let rung_dist = (u_rel - (u_rel / 6.6).round() * 6.6).abs();
                    let on_rung = rung_dist <= 0.62 || u >= sail_len - 1.6;

                    if on_outer_bar || on_mid_bar || on_rung {
                        fb.set(px, py, if on_outer_bar { spar_dark } else { lath_col });
                    } else if v <= sail_w - 1.0 {
                        // Subtle billow shading across woven canvas panels
                        let fold = (v / sail_w).clamp(0.0, 1.0);
                        let col = canvas_base.lerp(canvas_shd, fold * 0.45);
                        fb.blend(px, py, col, 0.88);
                    }
                }
            }
        }
    }
}

/// Crisp pixel-art mullioned window with dark timber frame, cross-bars, and warm glow halo.
#[allow(clippy::too_many_arguments)]
fn draw_mullioned_window(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    lit: bool,
    arched: bool,
) {
    let frame = Rgb::hex(0x2b1e18).mul(env.ambient);
    let sill = pal.stone_lit.mul(env.ambient);
    let glass_unlit = Rgb::hex(0x3a4856).mul(env.ambient);
    let pane_glow = pal.flame_core.lerp(pal.flame_outer, 0.25);

    if lit {
        let flick = 0.90 + 0.10 * (env.t * 4.2 + x as f32 * 0.37).sin();
        draw_glow_halo(
            fb,
            x + w / 2,
            y + h / 2,
            (w.max(h) * 2 + 5).min(24),
            pal.flame_outer,
            0.24 * flick,
        );
    }

    for dy in 0..h {
        let inset = if arched && dy == 0 { 1 } else { 0 };
        for dx in inset..(w - inset) {
            let is_border = dy == 0 || dy == h - 1 || dx == inset || dx == w - 1 - inset;
            let is_mullion = (w >= 5 && dx == w / 2) || (h >= 6 && dy == h / 2);
            let col = if is_border || is_mullion {
                frame
            } else if lit {
                if dy < h / 2 { pal.flame_core } else { pane_glow }
            } else {
                glass_unlit
            };
            fb.set(x + dx, y + dy, col);
        }
    }
    // Projecting stone/timber sill beneath the window
    fb.rect(x - 1, y + h, w + 2, 1, sill);
}

// ---------------------------------------------------------------------------
// Adjoining Miller's Stone Cottage & Lazy Curling Chimney Smoke
// ---------------------------------------------------------------------------

fn draw_miller_cottage(
    fb: &mut FrameBuf,
    w: &EffectiveWeather,
    env: &SceneEnv,
    pal: &KingdomPalette,
    x0: i32,
    ground_y: i32,
    lit: bool,
) {
    let cw = 58i32;
    let wall_h = 26i32;
    let wall_top = ground_y - wall_h + 1;

    let stone_lit = pal.stone_lit.mul(env.ambient);
    let stone_mid = pal.stone_lit.lerp(pal.stone_shd, 0.45).mul(env.ambient);
    let stone_shd = pal.stone_shd.mul(env.ambient);
    let mortar = pal.stone_shd.scale(0.66).mul(env.ambient);
    let moss = pal.moss.mul(env.ambient);
    let timber_dark = Rgb::hex(0x36241b).mul(env.ambient);
    let timber_mid = Rgb::hex(0x573a29).mul(env.ambient);
    let timber_lit = Rgb::hex(0x785239).mul(env.ambient);

    let roof_lit = Rgb::hex(0x743e2d).mul(env.ambient);
    let roof_mid = Rgb::hex(0x542d23).mul(env.ambient);
    let roof_shd = Rgb::hex(0x361e1a).mul(env.ambient);
    let snow_lit = Rgb::hex(0xe4effa).mul(env.ambient);
    let snow_shd = Rgb::hex(0x9fb6d0).mul(env.ambient);

    // 1. Stone chimney rising through the left roof slope + lazy curling smoke
    let chim_x = x0 + 10;
    let chim_top = wall_top - 33;
    draw_chimney_smoke(fb, w, env, chim_x + 4, chim_top - 1);

    fb.rect(chim_x, chim_top, 8, 22, stone_shd);
    fb.rect(chim_x, chim_top, 4, 22, stone_lit);
    fb.rect(chim_x - 1, chim_top, 10, 2, stone_lit);
    fb.rect(chim_x - 1, chim_top + 2, 10, 1, mortar);
    if env.snow_cover > 0.15 {
        fb.rect(
            chim_x - 1,
            chim_top - 1,
            10,
            1,
            stone_lit.lerp(snow_lit, env.snow_cover.clamp(0.0, 0.9)),
        );
    }

    // 2. Coursed stone ground-floor walls
    for dy in 0..wall_h {
        let y = wall_top + dy;
        let row = dy / 4;
        let in_row = dy % 4;
        let row_off = if (row as u32).is_multiple_of(2) { 0 } else { 4 };
        for dx in 0..cw {
            let x = x0 + dx;
            let bx = (dx + row_off) % 8;
            let bid = (dx + row_off) / 8;
            let n = hash01(
                (bid as u32).wrapping_mul(67) ^ (row as u32).wrapping_mul(53).wrapping_add(7),
            );
            let is_mortar = in_row == 0 || bx == 0;
            let mut col = if is_mortar {
                mortar
            } else if dx < 3 {
                stone_lit
            } else if dx > cw - 5 {
                stone_shd.scale(0.88)
            } else if n > 0.55 {
                stone_lit.lerp(stone_mid, 0.45)
            } else {
                stone_mid.lerp(stone_shd, 0.5)
            };
            if dy > wall_h - 6 && !is_mortar && n > 0.62 {
                col = col.lerp(moss, 0.65);
            }
            fb.set(x, y, col);
        }
    }

    // Timber wall-plate beam & vertical framing posts
    fb.rect(x0, wall_top, cw, 2, timber_dark);
    fb.rect(x0, wall_top, 2, wall_h, timber_dark);
    fb.rect(x0 + cw - 2, wall_top, 2, wall_h, timber_dark);

    // 3. Steeply pitched rustic shingled roof
    let roof_h = 22i32;
    let roof_top = wall_top - roof_h;
    for dy in 0..roof_h {
        let y = roof_top + dy;
        let frac = dy as f32 / (roof_h - 1) as f32;
        let half_expand = (frac * 10.0).round() as i32;
        let rx0 = x0 + 6 - half_expand;
        let rx1 = x0 + cw - 6 + half_expand;
        let srow = dy / 3;
        let in_s = dy % 3;

        for x in rx0..=rx1 {
            let stagger = (x + (srow % 2) * 2).rem_euclid(4) == 0;
            let mut col = if dy <= 1 {
                timber_lit
            } else if in_s == 2 && stagger {
                roof_shd
            } else if x < x0 + cw / 2 {
                roof_lit
            } else {
                roof_mid
            };

            if env.snow_cover > 0.10 {
                let snow_band = dy < 9 || (in_s == 0 && hash01((x as u32).wrapping_mul(29) ^ (dy as u32)) > 0.35);
                if snow_band {
                    let s = (env.snow_cover * if dy < 8 { 0.92 } else { 0.65 }).clamp(0.0, 0.92);
                    col = col.lerp(if x < x0 + cw / 2 { snow_lit } else { snow_shd }, s);
                }
            }
            fb.set(x, y, col);
        }
    }
    // Overhanging eave shadow & winter icicles
    fb.rect(x0 - 4, wall_top, cw + 8, 1, roof_shd);
    if env.frozen {
        for ix in (x0 - 2..=x0 + cw + 2).step_by(5) {
            let ih = 2 + (hash_u32((ix as u32).wrapping_mul(19)) % 3) as i32;
            fb.rect(ix, wall_top + 1, 1, ih, snow_lit);
        }
    }

    // 4. Cozy attic dormer gable protruding from the right roof slope
    let dm_x = x0 + 31;
    let dm_y = wall_top - 10;
    fb.rect(dm_x, dm_y, 13, 10, Rgb::hex(0xc4b192).mul(env.ambient));
    fb.rect(dm_x, dm_y, 1, 10, timber_dark);
    fb.rect(dm_x + 12, dm_y, 1, 10, timber_dark);
    for dy in 0..7 {
        let inset = 6 - dy;
        let rx0 = dm_x - 1 + inset;
        let rw = 15 - inset * 2;
        let rc = if env.snow_cover > 0.25 && dy < 3 {
            snow_lit
        } else if dy < 3 {
            roof_lit
        } else {
            roof_mid
        };
        fb.rect(rx0, dm_y - 6 + dy, rw, 1, rc);
    }
    draw_mullioned_window(fb, env, pal, dm_x + 4, dm_y + 2, 5, 6, lit, false);

    // 5. Cottage arched timber doorway, porch awning & stacked flour sacks / barrel
    let door_x = x0 + 11;
    let door_y = ground_y - 15;
    fb.rect(door_x - 1, door_y - 1, 11, 17, timber_dark);
    for dx in 0..9 {
        let pc = if (dx as u32).is_multiple_of(2) {
            timber_mid
        } else {
            timber_dark
        };
        fb.rect(door_x + dx, door_y, 1, 16, pc);
    }
    // Small sloping porch awning above door
    fb.rect(door_x - 2, door_y - 3, 13, 2, roof_mid);
    fb.rect(door_x - 2, door_y - 3, 13, 1, if env.snow_cover > 0.2 { snow_lit } else { roof_lit });

    // Flour sacks & oak barrel beside the miller's door
    let sack_lit = Rgb::hex(0xd4c39c).mul(env.ambient);
    let sack_shd = Rgb::hex(0x9a8969).mul(env.ambient);
    fb.rect(x0 + 3, ground_y - 5, 5, 6, sack_shd);
    fb.rect(x0 + 3, ground_y - 5, 3, 4, sack_lit);
    fb.rect(x0 + 4, ground_y - 6, 3, 1, sack_lit);
    // Oak barrel with iron hoops
    fb.rect(x0 + 21, ground_y - 6, 5, 7, timber_mid);
    fb.rect(x0 + 22, ground_y - 6, 2, 7, timber_lit);
    fb.rect(x0 + 21, ground_y - 5, 5, 1, Rgb::hex(0x282930).mul(env.ambient));
    fb.rect(x0 + 21, ground_y - 2, 5, 1, Rgb::hex(0x282930).mul(env.ambient));

    // 6. Warm glowing cottage mullioned windows with wooden shutters
    let win_x = x0 + 31;
    let win_y = wall_top + 7;
    // Open wooden shutters flanking the main cottage window
    fb.rect(win_x - 3, win_y, 3, 8, timber_mid);
    fb.rect(win_x + 9, win_y, 3, 8, timber_dark);
    draw_mullioned_window(fb, env, pal, win_x, win_y, 9, 8, lit, false);
    draw_mullioned_window(fb, env, pal, x0 + 45, wall_top + 8, 6, 7, lit, false);
}

/// Lazy curling chimney smoke drifting gently with `w.wind_kmh`.
fn draw_chimney_smoke(
    fb: &mut FrameBuf,
    w: &EffectiveWeather,
    env: &SceneEnv,
    ox: i32,
    oy: i32,
) {
    let smoke_col = Rgb::hex(0xc8ccd4)
        .lerp(Rgb::hex(0xf0c29e), env.twilight * 0.42)
        .mul(env.ambient)
        .lerp(env.sky_horizon, 0.35);

    let wind_drift = 10.0 + (w.wind_kmh * 0.65).clamp(0.0, 28.0);
    let count = 14u32;

    for i in 0..count {
        let seed = i.wrapping_mul(53).wrapping_add(17);
        let life = (env.t * 0.22 + (i as f32) / (count as f32)).rem_euclid(1.0);
        let curl = (life * 5.0 + hash01(seed) * TAU).sin() * (1.8 + life * 6.5);
        let px = (ox as f32 + life * wind_drift + curl).round() as i32;
        let py = (oy as f32 - life * 34.0 - life * life * 8.0).round() as i32;
        let r = (2.0 + life * 4.2).round() as i32;
        let alpha = (life * 5.0).min(1.0) * (1.0 - life).powf(1.35) * 0.30;
        fb.disc(px, py, r, smoke_col, alpha);
    }
}

// ---------------------------------------------------------------------------
// Wooden Millrace Sluice, Turning Waterwheel & Delicate White Foam Splashes
// ---------------------------------------------------------------------------

fn draw_waterwheel_and_sluice(
    fb: &mut FrameBuf,
    w: &EffectiveWeather,
    env: &SceneEnv,
    pal: &KingdomPalette,
    cx: i32,
    cy: i32,
    water_y: i32,
) {
    let dark_pit = Rgb::hex(0x10141a).mul(env.ambient);
    let stone_shd = pal.stone_shd.mul(env.ambient);
    let wood_dark = Rgb::hex(0x2d1e16).mul(env.ambient);
    let wood_wet = Rgb::hex(0x4c3323).mul(env.ambient);
    let wood_hi = Rgb::hex(0x74533a).mul(env.ambient);
    let stream_col = Rgb::hex(0xa8d4ec)
        .lerp(Rgb::hex(0xeaf6ff), 0.45)
        .mul(env.ambient)
        .lerp(env.sky_horizon, 0.22);
    let foam_col = Rgb::hex(0xeef6fc).mul(env.ambient).lerp(Rgb::hex(0xffffff), 0.25);

    // 1. Dark recessed stone wheel-pit arch embedded into the shoreline embankment
    for y in (cy - 4)..water_y {
        let dy = y - (cy - 4);
        let hw = (14 + dy / 3).min(16);
        fb.rect(cx - hw, y, hw * 2, 1, dark_pit);
        fb.set(cx - hw - 1, y, stone_shd);
        fb.set(cx + hw, y, stone_shd);
    }

    // 2. Wooden millrace sluice chute feeding water from the cottage wall onto the wheel
    fb.rect(cx - 14, cy - 17, 15, 3, wood_dark);
    fb.rect(cx - 14, cy - 17, 14, 1, wood_hi);
    fb.rect(cx - 11, cy - 14, 2, 14, wood_dark); // timber chute post
    if !env.frozen {
        // Sparkling water lip flowing along the sluice trough
        fb.rect(cx - 13, cy - 18, 13, 1, stream_col);
    } else {
        // Frozen trough ice & icicles
        let ice = Rgb::hex(0xd6ebfc).mul(env.ambient);
        fb.rect(cx - 13, cy - 18, 13, 1, ice);
        fb.rect(cx - 1, cy - 14, 1, 4, ice);
        fb.rect(cx - 5, cy - 14, 1, 3, ice);
    }

    // 3. Turning wooden waterwheel (clamped cleanly above `water_y` so bottom paddles submerge!)
    let wheel_speed = if env.frozen {
        0.16
    } else {
        0.92 + (w.wind_kmh / 70.0).clamp(0.0, 0.35)
    };
    let ang0 = (env.t * wheel_speed).rem_euclid(TAU);

    let r_outer = 14i32;
    let r_inner = 10i32;

    // 8 rotating wooden spokes
    for i in 0..8u32 {
        let a = ang0 + (i as f32) * (TAU / 8.0);
        let x1 = cx + (a.cos() * (r_outer - 1) as f32).round() as i32;
        let y1 = cy + (a.sin() * (r_outer - 1) as f32).round() as i32;
        draw_clipped_line(fb, cx, cy, x1, y1, water_y - 1, wood_wet);
    }

    // 12 wooden paddle buckets projecting cleanly around the rim
    for i in 0..12u32 {
        let a = ang0 + (i as f32) * (TAU / 12.0);
        let ca = a.cos();
        let sa = a.sin();
        let px0 = cx + (ca * (r_inner as f32)).round() as i32;
        let py0 = cy + (sa * (r_inner as f32)).round() as i32;
        let px1 = cx + (ca * (r_outer as f32 + 1.8)).round() as i32;
        let py1 = cy + (sa * (r_outer as f32 + 1.8)).round() as i32;
        // Wet sheen on descending paddles catching the millrace flow
        let pcol = if ca > 0.15 && !env.frozen {
            wood_hi.lerp(stream_col, 0.25)
        } else {
            wood_dark
        };
        draw_clipped_line(fb, px0, py0, px1, py1, water_y - 1, pcol);
    }

    // Concentric oak wheel rims (outer & inner rings)
    for dy in -r_outer..=r_outer {
        let y = cy + dy;
        if y >= water_y {
            continue;
        }
        for dx in -r_outer..=r_outer {
            let d2 = dx * dx + dy * dy;
            let on_outer = (156..=198).contains(&d2);
            let on_inner = (84..=112).contains(&d2);
            if on_outer || on_inner {
                let col = if dy < -4 && dx < 6 {
                    wood_hi
                } else if on_outer {
                    wood_wet
                } else {
                    wood_dark
                };
                fb.set(cx + dx, y, col);
            }
        }
    }

    // Heavy iron-bound wooden axle hub
    fb.disc(cx, cy, 3, wood_dark, 1.0);
    fb.disc(cx, cy, 2, Rgb::hex(0x3a3e48).mul(env.ambient), 1.0);
    fb.set(cx - 1, cy - 1, Rgb::hex(0x9aa4b2).mul(env.ambient));

    // 4. Pouring water cascade from sluice trough onto the wheel's upper-right buckets
    if !env.frozen {
        for i in 0..10u32 {
            let s = i.wrapping_mul(41).wrapping_add(7);
            let life = (env.t * 2.6 + (i as f32) * 0.1 + hash01(s) * 0.15).rem_euclid(1.0);
            let sx = (cx as f32 + 0.5 + life * 8.5 + (hash01(s.wrapping_add(1)) - 0.5) * 1.6)
                .round() as i32;
            let sy = (cy as f32 - 16.5 + life * life * 16.0).round() as i32;
            if sy < water_y {
                fb.blend(sx, sy, if i.is_multiple_of(2) { foam_col } else { stream_col }, 0.85);
            }
        }
    }
}

/// Delicate white foam bar & arcing water spray droplets splashing at the waterwheel's edge.
fn draw_wheel_splash_foam(
    fb: &mut FrameBuf,
    w: &EffectiveWeather,
    env: &SceneEnv,
    cx: i32,
    water_y: i32,
) {
    let foam_bright = Rgb::hex(0xf2f8ff).mul(env.ambient).lerp(Rgb::hex(0xffffff), 0.28);
    let foam_soft = Rgb::hex(0xb8dcf0).mul(env.ambient).lerp(env.sky_horizon, 0.25);

    if env.frozen {
        // Icy frosted rim right where the wheel meets the frozen millpond
        for dx in -13..=13 {
            let n = hash01(((cx + dx) as u32).wrapping_mul(31).wrapping_add(5));
            if n > 0.35 {
                fb.blend(cx + dx, water_y - 1, foam_soft, 0.55);
            }
        }
        return;
    }

    // Churning white foam waterline beneath the submerged paddles
    for dx in -14i32..=15 {
        let wave = ((env.t * 5.2 + dx as f32 * 0.45).sin() * 0.5 + 0.5)
            * (1.0 - (dx.abs() as f32 / 16.5).powi(2)).max(0.0);
        if wave > 0.16 {
            fb.blend(cx + dx, water_y - 1, foam_bright, (wave * 0.88).clamp(0.0, 0.92));
        }
        if wave > 0.45 {
            fb.blend(cx + dx, water_y - 2, foam_soft, (wave * 0.65).clamp(0.0, 0.72));
        }
    }

    // 16 animated spray & foam droplets splashing cleanly out from the wheel's contact zone
    let activity = 1.0 + (w.wind_kmh / 55.0).clamp(0.0, 0.45);
    for i in 0..16u32 {
        let s = i.wrapping_mul(73).wrapping_add(11);
        let speed = (1.35 + hash01(s) * 0.95) * activity;
        let life = (env.t * speed + hash01(s.wrapping_add(1))).rem_euclid(1.0);
        let dir = if i.is_multiple_of(3) { -1.0 } else { 1.0 };
        let start_x = cx as f32 + dir * (4.0 + hash01(s.wrapping_add(2)) * 8.0);
        let vx = dir * (4.5 + hash01(s.wrapping_add(3)) * 10.5);
        let peak_h = 4.0 + hash01(s.wrapping_add(4)) * 7.5;

        let dx = (start_x + vx * life).round() as i32;
        let arc_y = 4.0 * life * (1.0 - life) * peak_h;
        let dy = (water_y as f32 - 1.0 - arc_y).round() as i32;
        let alpha = (1.0 - life * 0.85) * 0.88;
        if dy < water_y {
            fb.blend(
                dx,
                dy,
                if i.is_multiple_of(2) { foam_bright } else { foam_soft },
                alpha,
            );
        }
    }
}

/// Bresenham line helper clipped strictly to `y <= max_y` (keeps submerged wheel spokes clean).
fn draw_clipped_line(
    fb: &mut FrameBuf,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    max_y: i32,
    col: Rgb,
) {
    let dx = (x1 - x0).abs();
    let dy = -(y1 - y0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    let (mut x, mut y) = (x0, y0);
    loop {
        if y <= max_y {
            fb.set(x, y, col);
        }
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

// ---------------------------------------------------------------------------
// Pastoral Meadow Props: Rail Fences, Haystacks, Swaying Wheat & Sheaves
// ---------------------------------------------------------------------------

fn draw_rail_fence(fb: &mut FrameBuf, env: &SceneEnv, x0: i32, x1: i32, ground_y: i32) {
    let post_dark = Rgb::hex(0x3a281d).mul(env.ambient);
    let post_lit = Rgb::hex(0x634530).mul(env.ambient);
    let rail = Rgb::hex(0x523927).mul(env.ambient);
    let snow = Rgb::hex(0xdce8f4).mul(env.ambient);

    // Two weathered horizontal split rails
    fb.rect(x0, ground_y - 7, x1 - x0, 1, post_lit);
    fb.rect(x0, ground_y - 6, x1 - x0, 1, rail);
    fb.rect(x0, ground_y - 3, x1 - x0, 1, rail);
    if env.snow_cover > 0.22 {
        fb.rect(
            x0,
            ground_y - 8,
            x1 - x0,
            1,
            post_lit.lerp(snow, (env.snow_cover * 0.78).clamp(0.0, 0.85)),
        );
    }

    // Irregular weathered oak fence posts
    let mut px = x0;
    while px <= x1 {
        let h = 9 + (hash_u32((px as u32).wrapping_mul(37).wrapping_add(11)) % 3) as i32;
        fb.rect(px, ground_y - h, 2, h, post_dark);
        fb.rect(px, ground_y - h, 1, h - 1, post_lit);
        px += 14;
    }
}

fn draw_haystack(fb: &mut FrameBuf, env: &SceneEnv, cx: i32, ground_y: i32, w: i32, h: i32) {
    let hay_lit = Rgb::hex(0xd4a448)
        .lerp(Rgb::hex(0xdce8f4), env.snow_cover * 0.55)
        .mul(env.ambient);
    let hay_mid = Rgb::hex(0xa87a32)
        .lerp(Rgb::hex(0x9fb4cc), env.snow_cover * 0.45)
        .mul(env.ambient);
    let hay_shd = Rgb::hex(0x694a22).mul(env.ambient);
    let pole = Rgb::hex(0x3f2b1e).mul(env.ambient);
    let snow = Rgb::hex(0xe4effa).mul(env.ambient);

    // Center wooden stack pole poking slightly above the crown
    fb.rect(cx, ground_y - h - 4, 2, 5, pole);

    let half_w = w / 2;
    for dy in 0..h {
        let y = ground_y - h + dy;
        let f = dy as f32 / (h - 1).max(1) as f32;
        // Classic rounded beehive dome tapering slightly inward at the very bottom
        let profile = if f < 0.78 {
            (f / 0.78).sqrt()
        } else {
            1.0 - (f - 0.78) * 0.45
        };
        let hw = (2.0 + profile * (half_w as f32 - 2.0)).round() as i32;
        for dx in -hw..=hw {
            let x = cx + dx;
            let n = hash01(
                (x as u32).wrapping_mul(47) ^ (y as u32).wrapping_mul(89),
            );
            let mut col = if dy < 3 && env.snow_cover > 0.15 {
                hay_lit.lerp(snow, (env.snow_cover * 0.90).clamp(0.0, 0.92))
            } else if dx < -hw / 4 && n > 0.30 {
                hay_lit
            } else if dx > hw / 3 {
                if n > 0.65 { hay_mid } else { hay_shd }
            } else if n > 0.55 {
                hay_lit
            } else {
                hay_mid
            };
            if dy > h - 3 {
                col = col.scale(0.82);
            }
            fb.set(x, y, col);
        }
    }
}

/// Rolling golden wheat stalks swaying smoothly in a continuous wind wave.
fn draw_wheat_meadow(
    fb: &mut FrameBuf,
    w: &EffectiveWeather,
    env: &SceneEnv,
    x0: i32,
    x1: i32,
    ground_y: i32,
    seed: u32,
) {
    let stalk = Rgb::hex(0x9a7532)
        .lerp(Rgb::hex(0x9eb2c6), env.snow_cover * 0.55)
        .mul(env.ambient);
    let head_a = Rgb::hex(0xe2b44c)
        .lerp(Rgb::hex(0xdbe8f5), env.snow_cover * 0.62)
        .mul(env.ambient);
    let head_b = Rgb::hex(0xc48b34)
        .lerp(Rgb::hex(0xb8cde2), env.snow_cover * 0.55)
        .mul(env.ambient);

    let wave_speed = 1.65 + (w.wind_kmh / 18.0).clamp(0.0, 2.3);
    let sway_amp = 1.15 + (w.wind_kmh / 16.0).clamp(0.0, 2.1);

    let mut x = x0;
    while x <= x1 {
        let s = (x as u32).wrapping_mul(71).wrapping_add(seed.wrapping_mul(29));
        if hash01(s) > 0.18 {
            let h = 7 + (hash_u32(s.wrapping_add(1)) % 7) as i32;
            let phase = hash01(s.wrapping_add(2)) * 1.1;
            let sway = ((env.t * wave_speed + x as f32 * 0.08 + phase).sin() * sway_amp).round() as i32;
            let tip_x = x + sway;
            let tip_y = ground_y - h;
            fb.line(x, ground_y, tip_x, tip_y, stalk, 0.90);
            // Golden drooping wheat ear at the tip
            let hcol = if hash_u32(s.wrapping_add(3)).is_multiple_of(2) {
                head_a
            } else {
                head_b
            };
            fb.set(tip_x, tip_y, hcol);
            fb.set(tip_x + if sway >= 0 { 1 } else { -1 }, tip_y + 1, hcol);
        }
        x += 3;
    }
}

/// Classic bound golden wheat sheaf (pinched hourglass silhouette tied with twine).
fn draw_wheat_sheaf(fb: &mut FrameBuf, env: &SceneEnv, cx: i32, ground_y: i32) {
    let gold_hi = Rgb::hex(0xe8bc52)
        .lerp(Rgb::hex(0xe0ecf8), env.snow_cover * 0.55)
        .mul(env.ambient);
    let gold_mid = Rgb::hex(0xb98632)
        .lerp(Rgb::hex(0xa8bdd2), env.snow_cover * 0.48)
        .mul(env.ambient);
    let gold_shd = Rgb::hex(0x785222).mul(env.ambient);
    let twine = Rgb::hex(0x472d1c).mul(env.ambient);

    for dy in 0..13 {
        let y = ground_y - 12 + dy;
        // Narrow waist at dy == 6, fanned crown above, splayed base below
        let hw = match dy {
            0 => 3,
            1..=2 => 5,
            3..=4 => 4,
            5..=7 => 2,
            8..=9 => 3,
            _ => 4,
        };
        for dx in -hw..=hw {
            let col = if dy == 6 {
                twine
            } else if dy <= 3 && dx <= 0 {
                gold_hi
            } else if dx < 0 {
                gold_mid
            } else if dx >= hw - 1 {
                gold_shd
            } else {
                gold_mid
            };
            fb.set(cx + dx, y, col);
        }
    }
}

// ---------------------------------------------------------------------------
// Drifting Autumn Leaves (or Shimmering Frost Crystals When Snowy)
// ---------------------------------------------------------------------------

fn draw_meadow_particles(fb: &mut FrameBuf, w: &EffectiveWeather, env: &SceneEnv, water_y: i32) {
    let w_px = fb.w as f32;
    let h_span = (water_y - 36).max(32) as f32;
    let snowy = env.snow_cover >= 0.45;

    let leaf_palette = [
        Rgb::hex(0xd65428).mul(env.ambient),
        Rgb::hex(0xe49232).mul(env.ambient),
        Rgb::hex(0xb43824).mul(env.ambient),
        Rgb::hex(0xdeba44).mul(env.ambient),
    ];
    let frost_a = Rgb::hex(0xdcf0ff).mul(env.ambient).lerp(Rgb::hex(0xffffff), 0.25);
    let frost_b = Rgb::hex(0xb2d4f4).mul(env.ambient);

    let wind_vx = 11.0 + (w.wind_kmh * 0.62).clamp(0.0, 26.0);

    for i in 0..26u32 {
        let s = i.wrapping_mul(113).wrapping_add(23);
        let speed_scale = 0.72 + hash01(s) * 0.58;
        let phase = hash01(s.wrapping_add(1)) * TAU;
        let px = ((hash01(s.wrapping_add(2)) * w_px + env.t * wind_vx * speed_scale)
            .rem_euclid(w_px))
        .round() as i32;
        let fall_speed = if snowy { 9.5 } else { 7.5 } * speed_scale;
        let flutter = (env.t * (1.8 + hash01(s.wrapping_add(3)) * 1.4) + phase).sin() * 6.5;
        let py = (32.0
            + (hash01(s.wrapping_add(4)) * h_span + env.t * fall_speed + flutter)
                .rem_euclid(h_span))
        .round() as i32;

        if py >= water_y - 2 {
            continue;
        }

        if snowy {
            let twinkle = 0.52 + 0.48 * (env.t * 3.8 + phase).sin();
            let col = if i.is_multiple_of(2) { frost_a } else { frost_b };
            fb.add_blend(px, py, col, twinkle * 0.65);
        } else {
            let col = leaf_palette[(i as usize) % leaf_palette.len()];
            let tumble = ((env.t * 4.2 + phase).sin() > 0.0) as i32;
            fb.blend(px, py, col, 0.90);
            fb.blend(px + 1, py + tumble, col.scale(0.84), 0.78);
        }
    }
}
