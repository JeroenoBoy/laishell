//! `weather:deadlands` — Gothic Crypt (*Kingdom Two Crowns: Dead Lands* style, `480 × 270`).
//!
//! Renders a brooding gothic graveyard & ruined abbey crypt overlooking an obsidian mirror lake:
//! - Moody slate-plum Kingdom sky with drifting clouds, volumetric moon/sunlight shafts, and
//!   silhouetted bats fluttering past the spires
//! - Jagged gothic distant crags, misty Nordic pines, gnarled bare dead trees, and creeping mist
//! - Hero Gothic Stone Mausoleum / Ruined Abbey Crypt with pointed lancet stained-glass windows,
//!   crumbling spires, wrought-iron spiked fencing, ornate gothic iron archway gate, weathered
//!   gravestones, and perched stone gargoyle pedestals
//! - Flickering wrought-iron spectral braziers & candelabra (cool cyan-white fire) contrasted
//!   with warm amber gothic lanterns & candlelight, plus drifting pale spectral wisps
//! - Framing bare crooked dead trees with frost/snow crust when snowy, weathered dark stone
//!   embankment, sparse shoreline reeds, full-width mirror lake reflection, and live weather FX.

use crate::system::kingdom_art::{
    atmo, draw_conifer_ridge, draw_flicker_flame, draw_glow_halo, draw_god_rays,
    draw_kingdom_clouds, draw_kingdom_sky, draw_kingdom_water, draw_kingdom_weather_fx,
    draw_mist_band, draw_misty_mountains, draw_shoreline_reeds, draw_stone_embankment,
    KingdomPalette, DEFAULT_WATER_Y, KINGDOM_W,
};
use crate::system::weather::EffectiveWeather;
use crate::system::weather_scene::{hash01, hash_u32, FrameBuf, Rgb, SceneEnv};
use std::f32::consts::TAU;

/// Ambient-lit architectural & prop tones derived from [`KingdomPalette::deadlands`].
#[derive(Clone, Copy)]
struct CryptColors {
    stone_lit: Rgb,
    stone_mid: Rgb,
    stone_shd: Rgb,
    stone_deep: Rgb,
    slate_lit: Rgb,
    slate_dark: Rgb,
    iron_dark: Rgb,
    iron_hi: Rgb,
    moss: Rgb,
    snow_lit: Rgb,
    snow_shd: Rgb,
    amber_core: Rgb,
    amber_outer: Rgb,
    spectral_cyan: Rgb,
    spectral_violet: Rgb,
}

impl CryptColors {
    fn new(pal: &KingdomPalette, env: &SceneEnv) -> Self {
        Self {
            stone_lit: pal.stone_lit.mul(env.ambient),
            stone_mid: pal.stone_shd.lerp(pal.stone_lit, 0.48).mul(env.ambient),
            stone_shd: pal.stone_shd.mul(env.ambient),
            stone_deep: pal.stone_shd.scale(0.56).mul(env.ambient),
            slate_lit: Rgb::hex(0x4b4e63).mul(env.ambient),
            slate_dark: Rgb::hex(0x252737).mul(env.ambient),
            iron_dark: Rgb::hex(0x141520).mul(env.ambient),
            iron_hi: Rgb::hex(0x4a4f66).mul(env.ambient),
            moss: pal.moss.mul(env.ambient),
            snow_lit: Rgb::hex(0xdce8f4).mul(env.ambient),
            snow_shd: Rgb::hex(0x90a4bd).mul(env.ambient),
            amber_core: Rgb::hex(0xfff1b8),
            amber_outer: Rgb::hex(0xf2822e),
            spectral_cyan: Rgb::hex(0x7eeaf8),
            spectral_violet: Rgb::hex(0x9d72e8),
        }
    }
}

pub(crate) fn render(fb: &mut FrameBuf, w: &EffectiveWeather, env: &SceneEnv) {
    let pal = KingdomPalette::deadlands().with_snow(env.snow_cover);
    let c = CryptColors::new(&pal, env);
    let water_y = DEFAULT_WATER_Y;
    let ground_y = 184i32;
    let lit = env.lights_on || env.twilight > 0.22;

    // 1. Brooding sky, thick drifting clouds, dramatic moon/sunlight shafts & fluttering bats
    draw_kingdom_sky(fb, w, env, &pal, water_y, 0.08);
    draw_kingdom_clouds(fb, env, 0.0, water_y - 26, 0.18);
    draw_god_rays(fb, env, water_y, 0.65);
    draw_gothic_bats(fb, env);

    // 2. Distant misty mountains, jagged gothic crags & far mist ribbon
    draw_misty_mountains(fb, env, 0.0, 152, 34.0, 31, pal.far_mtn, 0.56);
    draw_jagged_crags(fb, env, &pal);
    draw_mist_band(fb, env, 160, 14, 0.0, 0.28, pal.haze_tint);

    // 3. Far twisted pines, midground bare dead trees & eerie low forest mist
    draw_conifer_ridge(
        fb,
        env,
        0.0,
        175,
        22,
        48,
        13,
        43,
        pal.far_forest,
        0.34,
        env.snow_cover,
    );
    draw_dead_trees_mid(fb, env, &pal, ground_y);
    draw_mist_band(fb, env, 173, 13, 0.0, 0.30, pal.haze_tint);

    // 4. Midground ruined abbey cloister walls behind the graveyard
    draw_ruined_abbey_wall(fb, env, &pal, ground_y);

    // 5. Hero architecture: Gothic Mausoleum / Ruined Abbey Crypt, iron archway & graveyard
    draw_gothic_mausoleum(fb, env, &c, ground_y, lit);
    draw_iron_fence_and_graveyard(fb, env, &c, ground_y);
    draw_gothic_iron_archway(fb, env, &c, ground_y, lit);

    // 6. Flickering wrought-iron candelabra, spectral braziers & warm amber lantern accents
    draw_candelabra_and_braziers(fb, env, &pal, &c, ground_y, lit);

    // 7. Creeping graveyard ground mist & hovering pale spectral wisps
    draw_mist_band(fb, env, 181, 8, 0.0, 0.24, Rgb::hex(0x7288a8));
    draw_spectral_wisps(fb, env, lit);

    // 8. Framing bare crooked dead trees on outer left & right edges
    draw_framing_dead_trees(fb, env, &pal, &c, ground_y);

    // 9. Foreground dark stone embankment, sparse reeds, obsidian mirror lake & weather FX
    draw_stone_embankment(fb, env, 0.0, ground_y, water_y, &pal);
    draw_embankment_accents(fb, env, &c, ground_y, water_y);
    draw_shoreline_reeds(fb, env, 0.0, water_y, 77, pal.near_foliage);
    draw_kingdom_water(fb, w, env, &pal, water_y, 0.0);
    draw_kingdom_weather_fx(fb, w, env, water_y, 0.0);
}

// ---------------------------------------------------------------------------
// 1. Jagged Gothic Distant Crags & Silhouetted Bats
// ---------------------------------------------------------------------------

/// Sharper craggy gothic peaks layered in front of the soft mountain backdrop,
/// complete with two tiny distant ruined ridge spires for Kingdom horizon depth.
fn draw_jagged_crags(fb: &mut FrameBuf, env: &SceneEnv, pal: &KingdomPalette) {
    let w_px = fb.w as i32;
    let base_y = 166i32;
    let col = atmo(pal.far_mtn.scale(0.84), env, 0.44);
    let col_lit = atmo(pal.far_mtn.scale(1.08), env, 0.46);
    let snow_crest = atmo(Rgb::hex(0xc8d8ea), env, 0.48);

    for x in 0..w_px {
        let fx = x as f32;
        // Sharp triangular ridge harmonics for dramatic gothic crag peaks
        let p1 = 1.0 - (fx * 0.017 + 0.6).sin().abs();
        let p2 = 1.0 - (fx * 0.039 + 2.3).sin().abs();
        let p3 = (fx * 0.085 + 1.1).cos() * 0.5 + 0.5;
        let ridge = (p1 * 0.56 + p2 * 0.30 + p3 * 0.14).powf(1.35);
        let top_y = (base_y as f32 - 8.0 - ridge * 42.0).round() as i32;

        if top_y < base_y + 6 {
            let crest = if env.snow_cover > 0.35 && ridge > 0.62 {
                col_lit.lerp(snow_crest, ((env.snow_cover - 0.35) * 1.1).clamp(0.0, 0.75))
            } else {
                col_lit
            };
            fb.set(x, top_y, crest);
            for y in (top_y + 1).max(0)..(base_y + 10).min(fb.h as i32) {
                let fade = ((y - top_y) as f32 / 38.0).clamp(0.0, 1.0);
                fb.set(x, y, col.lerp(env.sky_horizon, fade * 0.28));
            }
        }
    }

    // Tiny distant ruined hilltop spire silhouette on left crag & right bluff
    let spire_col = atmo(pal.far_mtn.scale(0.76), env, 0.45);
    draw_distant_ruin_silhouette(fb, 78, 129, spire_col);
    draw_distant_ruin_silhouette(fb, 404, 134, spire_col);
}

fn draw_distant_ruin_silhouette(fb: &mut FrameBuf, cx: i32, base_y: i32, col: Rgb) {
    fb.rect(cx - 5, base_y - 7, 10, 9, col);
    fb.rect(cx - 2, base_y - 14, 4, 8, col);
    fb.rect(cx - 1, base_y - 18, 2, 4, col);
    fb.set(cx, base_y - 20, col);
    fb.set(cx - 5, base_y - 9, col);
    fb.set(cx + 4, base_y - 10, col);
}

/// Silhouetted gothic bats smoothly gliding & flapping across the upper sky near moon & spires.
fn draw_gothic_bats(fb: &mut FrameBuf, env: &SceneEnv) {
    if env.storminess > 0.85 {
        return;
    }
    let night_factor = (1.0 - env.daylight * 0.9).clamp(0.0, 1.0);
    let count: u32 = if night_factor > 0.35 { 9 } else { 4 };
    let haze = 0.16 + env.daylight * 0.34;
    let bat_col = atmo(Rgb::hex(0x11121c), env, haze);
    let wing_hi = atmo(Rgb::hex(0x282b3e), env, haze);
    let wrap = (KINGDOM_W as i32 + 120) as f32;

    for i in 0..count {
        let s = i.wrapping_mul(83).wrapping_add(19);
        let dir = if i.is_multiple_of(3) { -1.0 } else { 1.0 };
        let speed = 13.0 + hash01(s) * 11.0;
        let start_x = hash01(s.wrapping_add(1)) * wrap;
        let bx = (start_x + env.t * speed * dir).rem_euclid(wrap).round() as i32 - 60;

        let base_y = 26.0 + hash01(s.wrapping_add(2)) * 66.0;
        let phase = hash01(s.wrapping_add(3)) * TAU;
        let glide = (env.t * (1.35 + hash01(s.wrapping_add(4)) * 0.7) + phase).sin() * 4.5;
        let by = (base_y + glide).round() as i32;

        // Smooth 3-state wingbeat (up, level, down)
        let flap = (env.t * (7.2 + hash01(s.wrapping_add(5)) * 2.4) + phase).sin();
        let big = i.is_multiple_of(2);

        // Bat torso + tiny pointed ears
        fb.set(bx, by, bat_col);
        if big {
            fb.set(bx, by - 1, bat_col);
        }

        if flap > 0.32 {
            // Wings swept high
            fb.set(bx - 1, by - 1, bat_col);
            fb.set(bx - 2, by - 2, bat_col);
            fb.set(bx + 1, by - 1, bat_col);
            fb.set(bx + 2, by - 2, bat_col);
            if big {
                fb.set(bx - 3, by - 1, wing_hi);
                fb.set(bx + 3, by - 1, wing_hi);
            }
        } else if flap < -0.32 {
            // Wings swept downward
            fb.set(bx - 1, by, bat_col);
            fb.set(bx - 2, by + 1, bat_col);
            fb.set(bx + 1, by, bat_col);
            fb.set(bx + 2, by + 1, bat_col);
            if big {
                fb.set(bx - 3, by + 2, wing_hi);
                fb.set(bx + 3, by + 2, wing_hi);
            }
        } else {
            // Wings outstretched gliding
            fb.set(bx - 1, by, bat_col);
            fb.set(bx - 2, by - 1, bat_col);
            fb.set(bx + 1, by, bat_col);
            fb.set(bx + 2, by - 1, bat_col);
            if big {
                fb.set(bx - 3, by, wing_hi);
                fb.set(bx + 3, by, wing_hi);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 2. Gnarled Bare Dead Trees & Midground Ruined Abbey Walls
// ---------------------------------------------------------------------------

/// Draws a crisp pixel-art branch segment with optional 1px frost/snow crust on its top edge.
#[allow(clippy::too_many_arguments)]
fn draw_branch_seg(
    fb: &mut FrameBuf,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    thick: i32,
    col: Rgb,
    snow_col: Option<Rgb>,
) {
    let steps = (x1 - x0).abs().max((y1 - y0).abs()).max(1);
    let mostly_horizontal = (x1 - x0).abs() * 2 >= (y1 - y0).abs();
    for s in 0..=steps {
        let t = s as f32 / steps as f32;
        let px = (x0 as f32 + (x1 - x0) as f32 * t).round() as i32;
        let py = (y0 as f32 + (y1 - y0) as f32 * t).round() as i32;
        if thick <= 1 {
            fb.set(px, py, col);
        } else {
            let r = thick / 2;
            fb.rect(px - r, py - r, thick, thick, col);
        }
        if let Some(sc) = snow_col.filter(|_| mostly_horizontal && s > 0 && s < steps) {
            let top_y = py - thick / 2 - 1;
            fb.blend(px, top_y, sc, 0.72);
        }
    }
}

/// Renders a gnarled bare dead tree with crooked trunk, elbowed limbs, and frost/snow crust.
#[allow(clippy::too_many_arguments)]
fn draw_gnarled_tree(
    fb: &mut FrameBuf,
    base_x: i32,
    base_y: i32,
    height: i32,
    seed: u32,
    col: Rgb,
    hi_col: Rgb,
    snow_col: Option<Rgb>,
) {
    let lean = ((hash01(seed) - 0.5) * 10.0).round() as i32;
    let mid_x = base_x + lean / 2;
    let mid_y = base_y - height / 2;
    let top_x = base_x + lean;
    let top_y = base_y - height;

    // Gnarled lower & upper trunk with root flare
    let base_w = if height >= 95 { 4 } else { 2 };
    draw_branch_seg(fb, base_x, base_y, mid_x, mid_y, base_w, col, None);
    draw_branch_seg(
        fb,
        mid_x,
        mid_y,
        top_x,
        top_y + 10,
        (base_w - 1).max(1),
        col,
        None,
    );
    // Subtle 1px rim highlight on one side of the trunk
    fb.line(base_x + base_w / 2, base_y - 2, mid_x + 1, mid_y, hi_col, 0.65);

    // Flared roots gripping the earth
    draw_branch_seg(fb, base_x - 1, base_y - 3, base_x - 6, base_y + 1, 2, col, snow_col);
    draw_branch_seg(fb, base_x + 1, base_y - 3, base_x + 6, base_y + 1, 2, col, snow_col);

    // Crooked reaching limbs + forked skeletal twigs
    let limb_count: u32 = if height >= 95 { 6 } else { 4 };
    for i in 0..limb_count {
        let ls = seed.wrapping_mul(61).wrapping_add(i.wrapping_mul(29));
        let side = if i.is_multiple_of(2) { -1 } else { 1 };
        let frac = 0.36 + (i as f32 / limb_count as f32) * 0.56;
        let sx = (base_x as f32 + lean as f32 * frac).round() as i32;
        let sy = (base_y as f32 - height as f32 * frac).round() as i32;

        let reach = (10.0 + hash01(ls) * (height as f32 * 0.26)).round() as i32;
        let lift = (5.0 + hash01(ls.wrapping_add(1)) * 14.0).round() as i32;
        let elbow_x = sx + side * (reach * 3 / 5);
        let elbow_y = sy - lift / 2 + ((hash01(ls.wrapping_add(2)) - 0.45) * 6.0).round() as i32;
        let tip_x = sx + side * reach;
        let tip_y = sy - lift;

        let seg_thick = if height >= 95 && i < 3 { 2 } else { 1 };
        draw_branch_seg(fb, sx, sy, elbow_x, elbow_y, seg_thick, col, snow_col);
        draw_branch_seg(fb, elbow_x, elbow_y, tip_x, tip_y, 1, col, snow_col);

        // Secondary crooked fork off the elbow
        let twig_x = elbow_x + side * (4 + (hash_u32(ls.wrapping_add(3)) % 7) as i32);
        let twig_y = elbow_y - (5 + (hash_u32(ls.wrapping_add(4)) % 8) as i32);
        draw_branch_seg(fb, elbow_x, elbow_y, twig_x, twig_y, 1, col, None);
    }
}

/// Mid-distance gnarled bare dead trees rising in the clearings behind the graveyard.
fn draw_dead_trees_mid(fb: &mut FrameBuf, env: &SceneEnv, pal: &KingdomPalette, ground_y: i32) {
    let col = atmo(pal.mid_forest.scale(0.85), env, 0.24);
    let hi = atmo(pal.near_accent, env, 0.28);
    let snow_col = if env.snow_cover > 0.30 {
        Some(atmo(Rgb::hex(0xdce8f4), env, 0.26))
    } else {
        None
    };

    let trees: [(i32, i32, u32); 8] = [
        (36, 72, 101),
        (66, 56, 203),
        (100, 68, 307),
        (134, 58, 409),
        (346, 62, 521),
        (382, 74, 631),
        (416, 60, 743),
        (446, 70, 853),
    ];
    for (tx, th, seed) in trees {
        draw_gnarled_tree(fb, tx, ground_y - 2, th, seed, col, hi, snow_col);
    }
}

/// Low crumbled midground abbey cloister walls & ruined gothic arches framing the hero crypt.
fn draw_ruined_abbey_wall(fb: &mut FrameBuf, env: &SceneEnv, pal: &KingdomPalette, ground_y: i32) {
    let wall_c = atmo(pal.stone_shd, env, 0.16);
    let wall_hi = atmo(pal.stone_lit, env, 0.18);
    let wall_dk = atmo(pal.stone_shd.scale(0.62), env, 0.15);
    let snow_c = atmo(Rgb::hex(0xdce8f4), env, 0.16);

    let spans: [(i32, i32, u32); 2] = [(54, 152, 17), (366, 434, 41)];
    for (x0, x1, seed) in spans {
        for x in x0..x1 {
            let rel = (x - x0) as u32;
            let seg = rel / 8;
            let wave = (hash01(seg.wrapping_mul(37).wrapping_add(seed)) * 11.0).round() as i32;
            let top_y = ground_y - 16 - wave;

            // Leave occasional ruined gothic arch cutouts through the cloister wall
            let in_arch = (10..=20).contains(&(rel % 32));
            let arch_dx = ((rel % 32) as i32 - 15).abs();
            let arch_top = ground_y - 19 + arch_dx;

            for y in top_y..ground_y {
                if in_arch && y > arch_top && y < ground_y - 3 {
                    continue;
                }
                let row = ((y - top_y) / 4) as u32;
                let mortar = ((y - top_y) as u32).is_multiple_of(4)
                    || ((x as u32).wrapping_add(row.wrapping_mul(3))).is_multiple_of(8);
                let c = if y == top_y {
                    if env.snow_cover > 0.28 {
                        wall_hi.lerp(snow_c, (env.snow_cover * 0.85).clamp(0.0, 0.85))
                    } else {
                        wall_hi
                    }
                } else if mortar {
                    wall_dk
                } else {
                    wall_c
                };
                fb.set(x, y, c);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 3. Hero Landmark #1: Gothic Stone Mausoleum / Ruined Abbey Crypt
// ---------------------------------------------------------------------------

fn draw_gothic_mausoleum(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    c: &CryptColors,
    ground_y: i32,
    lit: bool,
) {
    let cx = 225i32;
    let wall_l = 178i32;
    let wall_r = 272i32;
    let cornice_y = 115i32;
    let plinth_y = ground_y - 7; // 177

    // 1. Flanking flying buttresses & outer gothic pinnacles
    draw_buttress_wing(fb, env, c, wall_l, plinth_y, -1);
    draw_buttress_wing(fb, env, c, wall_r, plinth_y, 1);

    // 2. Tall West Gothic Bell Spire (left tower, intact needle spire up to y = 56)
    draw_west_bell_spire(fb, env, c, 181, cornice_y);

    // 3. Crumbling East Ruined Turret / Broken Spire (right tower, jagged masonry collapse)
    draw_east_ruined_spire(fb, env, c, 250, cornice_y);

    // 4. Steep pitched slate roof behind central gable + snowdrifts
    draw_crypt_roof_and_gable(fb, env, c, cx, wall_l, wall_r, cornice_y, lit);

    // 5. Main ashlar stone nave facade (`wall_l..wall_r`, `cornice_y..plinth_y`)
    draw_ashlar_rect(fb, wall_l, cornice_y, wall_r - wall_l, plinth_y - cornice_y, c, 701);

    // Horizontal stone stringcourse moldings (cornice & mid-belt)
    fb.rect(wall_l - 2, cornice_y, wall_r - wall_l + 4, 2, c.stone_lit);
    fb.rect(wall_l - 1, cornice_y + 2, wall_r - wall_l + 2, 1, c.stone_deep);
    fb.rect(wall_l - 1, 148, wall_r - wall_l + 2, 1, c.stone_lit);
    fb.rect(wall_l - 1, 149, wall_r - wall_l + 2, 1, c.stone_deep);

    // Subtle icicles hanging under the stone cornice when freezing
    if env.frozen || env.snow_cover > 0.55 {
        for x in (wall_l..wall_r).step_by(7) {
            let ic_len = 2 + (hash_u32((x as u32).wrapping_mul(29)) % 3) as i32;
            fb.line(x, cornice_y + 3, x, cornice_y + 3 + ic_len, c.snow_lit, 0.75);
        }
    }

    // Vertical stone pilaster buttress ribs dividing the nave into 3 gothic bays
    for px in [wall_l, 207, 241, wall_r - 3] {
        fb.rect(px, cornice_y + 2, 3, plinth_y - cornice_y - 2, c.stone_mid);
        fb.rect(px, cornice_y + 2, 1, plinth_y - cornice_y - 2, c.stone_lit);
        fb.rect(px + 2, cornice_y + 2, 1, plinth_y - cornice_y - 2, c.stone_deep);
    }

    // 6. Three pointed Gothic Lancet Stained-Glass Windows
    draw_lancet_window(fb, env, c, 193, 121, 9, 24, lit, false, 11);
    draw_lancet_window(fb, env, c, cx, 119, 13, 27, lit, true, 23);
    draw_lancet_window(fb, env, c, 256, 121, 9, 24, lit, false, 37);

    // Two small warm-candlelit lower crypt slit windows flanking the portal
    draw_crypt_slit(fb, env, c, 193, 158, lit, 51);
    draw_crypt_slit(fb, env, c, 256, 158, lit, 67);

    // 7. Recessed pointed crypt portal doorway with wrought-iron portcullis & warm interior glow
    draw_crypt_portal(fb, env, c, cx, plinth_y, lit);

    // 8. Weathered stepped stone foundation plinth & crypt steps down to ground_y
    fb.rect(wall_l - 12, plinth_y, wall_r - wall_l + 24, 3, c.stone_mid);
    fb.rect(wall_l - 12, plinth_y, wall_r - wall_l + 24, 1, c.stone_lit);
    fb.rect(wall_l - 14, plinth_y + 3, wall_r - wall_l + 28, 4, c.stone_shd);
    fb.rect(wall_l - 14, plinth_y + 3, wall_r - wall_l + 28, 1, c.stone_deep);

    // Central wide crypt stairs descending cleanly into the courtyard
    for step in 0..3 {
        let sy = plinth_y + step * 2;
        let sw = 26 + step * 6;
        fb.rect(cx - sw / 2, sy, sw, 1, c.stone_lit);
        fb.rect(cx - sw / 2, sy + 1, sw, 1, c.stone_deep);
    }
    if env.snow_cover > 0.28 {
        fb.rect_blend(wall_l - 12, plinth_y - 1, 20, 1, c.snow_lit, 0.75);
        fb.rect_blend(wall_r - 8, plinth_y - 1, 20, 1, c.snow_lit, 0.75);
    }
}

/// Weathered gothic ashlar masonry block fill with subtle moss & mortar lines.
fn draw_ashlar_rect(
    fb: &mut FrameBuf,
    x0: i32,
    y0: i32,
    w: i32,
    h: i32,
    c: &CryptColors,
    seed: u32,
) {
    for dy in 0..h {
        let row = (dy / 5) as u32;
        let in_row = (dy % 5) as u32;
        let row_off: i32 = if row.is_multiple_of(2) { 0 } else { 5 };
        let near_bottom = dy > h - 10;
        for dx in 0..w {
            let bx = (dx + row_off).div_euclid(10);
            let in_bx = (dx + row_off).rem_euclid(10);
            let n = hash01(
                (bx as u32)
                    .wrapping_mul(73)
                    .wrapping_add(row.wrapping_mul(41))
                    .wrapping_add(seed),
            );
            let col = if in_row == 0 || in_bx == 0 {
                c.stone_deep
            } else if near_bottom && n > 0.66 {
                c.moss
            } else if in_row == 1 && n > 0.35 {
                c.stone_mid.lerp(c.stone_lit, 0.35 + n * 0.35)
            } else {
                c.stone_shd.lerp(c.stone_mid, n)
            };
            fb.set(x0 + dx, y0 + dy, col);
        }
    }
}

/// Flanking stepped stone flying buttresses & pointed gothic pinnacles.
fn draw_buttress_wing(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    c: &CryptColors,
    edge_x: i32,
    plinth_y: i32,
    dir: i32,
) {
    let outer_x = if dir < 0 { edge_x - 14 } else { edge_x + 6 };
    // Outer buttress pier
    draw_ashlar_rect(fb, outer_x, 134, 8, plinth_y - 134, c, if dir < 0 { 91 } else { 97 });
    fb.rect(outer_x - 1, 133, 10, 2, c.stone_lit);

    // Arched flying stone brace bridging outer pier to main nave wall
    let inner_x = if dir < 0 { edge_x } else { edge_x - 1 };
    let pier_inner = if dir < 0 { outer_x + 7 } else { outer_x };
    fb.line(pier_inner, 144, inner_x, 131, c.stone_mid, 1.0);
    fb.line(pier_inner, 143, inner_x, 130, c.stone_lit, 1.0);
    fb.line(pier_inner, 145, inner_x, 132, c.stone_deep, 1.0);

    // Lower flying brace
    fb.line(pier_inner, 160, inner_x, 150, c.stone_shd, 1.0);
    fb.line(pier_inner, 159, inner_x, 149, c.stone_lit, 0.85);

    // Slender pointed gothic pinnacle crowning the outer pier
    let pin_cx = outer_x + 4;
    for dy in 0..17 {
        let hw = ((16 - dy) * 3 / 16).max(0);
        let y = 133 - dy;
        fb.rect(pin_cx - hw, y, hw * 2 + 1, 1, c.stone_mid);
        fb.set(pin_cx - hw, y, c.stone_lit);
        fb.set(pin_cx + hw, y, c.stone_deep);
    }
    fb.set(pin_cx, 115, c.stone_lit);

    if env.snow_cover > 0.25 {
        fb.rect_blend(outer_x - 1, 132, 10, 1, c.snow_lit, 0.85);
    }
}

/// Tall intact West Gothic Bell Spire with pointed belfry arch, bronze bell & crockets.
fn draw_west_bell_spire(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    c: &CryptColors,
    x0: i32,
    cornice_y: i32,
) {
    let w = 22i32;
    let cx = x0 + w / 2;
    let belfry_top = 87i32;

    // Belfry stone tower body
    draw_ashlar_rect(fb, x0, belfry_top, w, cornice_y - belfry_top, c, 313);
    fb.rect(x0 - 1, belfry_top, w + 2, 2, c.stone_lit);
    fb.rect(x0 - 1, belfry_top + 2, w + 2, 1, c.stone_deep);

    // Pointed belfry opening + tiny hanging dark bell silhouette
    for dy in 0..15 {
        let y = belfry_top + 5 + dy;
        let hw = if dy < 5 { (dy * 3) / 5 } else { 3 };
        fb.rect(cx - hw, y, hw * 2 + 1, 1, c.iron_dark);
    }
    // Bell silhouette inside arch
    fb.rect(cx - 1, belfry_top + 11, 3, 4, c.stone_shd);
    fb.rect(cx - 2, belfry_top + 15, 5, 2, c.stone_lit);
    fb.set(cx, belfry_top + 17, c.stone_mid);

    // Steep tapering needle spire (y = 56..87) with gothic stone crockets
    let spire_tip = 56i32;
    let spire_h = belfry_top - spire_tip;
    for dy in 0..spire_h {
        let y = spire_tip + dy;
        let frac = dy as f32 / spire_h as f32;
        let hw = (frac * (w as f32 * 0.52)).round() as i32;
        for dx in -hw..=hw {
            let col = if dx == -hw {
                if env.snow_cover > 0.28 {
                    c.slate_lit.lerp(c.snow_lit, 0.72)
                } else {
                    c.slate_lit
                }
            } else if dx == hw && env.snow_cover > 0.28 {
                c.slate_dark.lerp(c.snow_shd, 0.55)
            } else if dx > hw / 2 {
                c.slate_dark
            } else {
                c.slate_dark.lerp(c.slate_lit, 0.35)
            };
            fb.set(cx + dx, y, col);
        }
        // Protruding gothic crocket nibs every 5px down the spire edges
        if dy > 4 && (dy as u32).is_multiple_of(5) {
            fb.set(cx - hw - 1, y, c.stone_lit);
            fb.set(cx + hw + 1, y, c.stone_shd);
        }
    }

    // Crooked wrought-iron gothic cross atop the needle spire
    fb.rect(cx, spire_tip - 8, 1, 9, c.iron_dark);
    fb.rect(cx - 3, spire_tip - 5, 7, 1, c.iron_dark);
    fb.set(cx, spire_tip - 8, c.iron_hi);
    fb.set(cx - 2, spire_tip - 5, c.iron_hi);
}

/// Crumbling East Ruined Turret with jagged collapsed stone silhouette & surviving pinnacle.
fn draw_east_ruined_spire(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    c: &CryptColors,
    x0: i32,
    cornice_y: i32,
) {
    // Jagged broken ruin skyline across the 22px width
    let profile: [i32; 22] = [
        92, 90, 88, 91, 94, 96, 95, 92, 88, 86, 89, 93, 95, 94, 90, 85, 81, 77, 74, 78, 83, 88,
    ];
    for (i, &top_y) in profile.iter().enumerate() {
        let x = x0 + i as i32;
        for y in top_y..cornice_y {
            // Broken ruined lancet opening showing sky through the upper masonry
            if (7..=12).contains(&i) && (94..=106).contains(&y) {
                continue;
            }
            let row = ((y - 74) / 4) as u32;
            let mortar = ((y - 74) as u32).is_multiple_of(4)
                || ((i as u32).wrapping_add(row.wrapping_mul(3))).is_multiple_of(6);
            let col = if y == top_y {
                if env.snow_cover > 0.28 {
                    c.stone_lit.lerp(c.snow_lit, 0.78)
                } else {
                    c.stone_lit
                }
            } else if mortar {
                c.stone_deep
            } else if i > 15 {
                c.stone_mid
            } else {
                c.stone_shd.lerp(c.stone_mid, 0.45)
            };
            fb.set(x, y, col);
        }
    }
    // Tiny iron finial surviving on the broken right turret pinnacle
    let pin_x = x0 + 18;
    fb.rect(pin_x, 70, 1, 5, c.iron_dark);
    fb.set(pin_x, 70, c.iron_hi);
}

/// Steep pitched slate roof, central pointed pediment gable, ocular rose window & snowdrifts.
#[allow(clippy::too_many_arguments)]
fn draw_crypt_roof_and_gable(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    c: &CryptColors,
    cx: i32,
    wall_l: i32,
    wall_r: i32,
    cornice_y: i32,
    lit: bool,
) {
    // Pitched slate roof slopes behind the central gable (`y = 95..cornice_y`)
    let ridge_y = 95i32;
    for y in ridge_y..cornice_y {
        let frac = (y - ridge_y) as f32 / (cornice_y - ridge_y).max(1) as f32;
        let inset = ((1.0 - frac) * 10.0).round() as i32;
        let lx = wall_l + inset;
        let rx = wall_r - inset;
        let shingle_row = ((y - ridge_y) as u32).is_multiple_of(3);
        for x in lx..rx {
            // Ruined broken roof gap on the right slope exposing dark rafters
            if (253..=261).contains(&x) && y < ridge_y + 9 {
                if ((x - 253) as u32).is_multiple_of(3) {
                    fb.set(x, y, c.iron_dark);
                }
                continue;
            }
            let col = if env.snow_cover > 0.25 && y <= ridge_y + 3 {
                let target = if y == ridge_y + 3 { c.snow_shd } else { c.snow_lit };
                c.slate_lit.lerp(target, (env.snow_cover * 0.85).clamp(0.0, 0.88))
            } else if shingle_row {
                c.slate_lit
            } else {
                c.slate_dark
            };
            fb.set(x, y, col);
        }
    }

    // Central pointed triangular pediment gable (`cx = 225`, apex `y = 86` down to `cornice_y`)
    let apex_y = 86i32;
    let gable_h = cornice_y - apex_y;
    for dy in 0..=gable_h {
        let y = apex_y + dy;
        let hw = (dy * 24) / gable_h.max(1);
        for dx in -hw..=hw {
            let edge = dx.abs() >= hw - 1;
            let col = if edge {
                if env.snow_cover > 0.25 && dx.abs() == hw {
                    let target = if dx < 0 { c.snow_lit } else { c.snow_shd };
                    c.stone_lit.lerp(target, 0.82)
                } else if dx < 0 {
                    c.stone_lit
                } else {
                    c.stone_shd
                }
            } else {
                c.stone_mid.lerp(c.stone_shd, 0.35)
            };
            fb.set(cx + dx, y, col);
        }
    }

    // Weathered stone gothic cross crowning the central gable apex
    fb.rect(cx - 1, apex_y - 10, 2, 11, c.stone_mid);
    fb.rect(cx - 4, apex_y - 7, 8, 2, c.stone_mid);
    fb.rect(cx - 1, apex_y - 10, 1, 10, c.stone_lit);
    fb.rect(cx - 4, apex_y - 7, 7, 1, c.stone_lit);

    // Circular ocular rose stained-glass window inside the pediment gable
    let ry = 104i32;
    fb.disc(cx, ry, 5, c.stone_deep, 1.0);
    if lit {
        let pulse = 0.88 + 0.12 * (env.t * 1.4 + 0.8).sin();
        draw_glow_halo(fb, cx, ry, 14, c.spectral_violet, 0.28 * pulse);
        fb.disc(cx, ry, 4, c.spectral_violet, 0.92);
        fb.disc(cx, ry, 2, c.spectral_cyan, 0.95);
    } else {
        fb.disc(cx, ry, 4, c.slate_dark.lerp(c.spectral_violet, 0.12), 1.0);
    }
    // Delicate iron cross tracery over rose window
    fb.rect(cx, ry - 4, 1, 9, c.iron_dark);
    fb.rect(cx - 4, ry, 9, 1, c.iron_dark);
}

/// Pointed gothic lancet stained-glass window with stone surround, iron mullions & spectral glow.
#[allow(clippy::too_many_arguments)]
fn draw_lancet_window(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    c: &CryptColors,
    cx: i32,
    top_y: i32,
    width: i32,
    height: i32,
    lit: bool,
    is_center: bool,
    seed: u32,
) {
    let half_w = width / 2;
    let arch_h = (width * 2 / 3).max(4);
    let phase = hash01(seed) * TAU;
    let pulse = 0.90 + 0.10 * (env.t * 1.35 + phase).sin();

    // Soft exterior glow cast around the lancet at night/twilight
    if lit {
        let halo_col = if is_center {
            c.spectral_cyan.lerp(c.spectral_violet, 0.35)
        } else {
            c.spectral_violet.lerp(c.spectral_cyan, 0.35)
        };
        draw_glow_halo(
            fb,
            cx,
            top_y + height / 2,
            if is_center { 22 } else { 15 },
            halo_col,
            (if is_center { 0.30 } else { 0.20 }) * pulse,
        );
    }

    // Carved stone arch recess + stained glass fill
    for dy in 0..height {
        let y = top_y + dy;
        let row_hw = if dy < arch_h {
            ((dy as f32 / arch_h as f32).sqrt() * half_w as f32).round() as i32
        } else {
            half_w
        };
        // Stone frame 1px outside the glass
        fb.set(cx - row_hw - 1, y, c.stone_lit);
        fb.set(cx + row_hw + 1, y, c.stone_deep);

        let fy = dy as f32 / height.max(1) as f32;
        for dx in -row_hw..=row_hw {
            let is_mullion = (is_center && dx == 0 && dy > 2)
                || (dy > arch_h && ((dy - arch_h) as u32).is_multiple_of(6));
            let col = if is_mullion {
                c.iron_dark
            } else if lit {
                let glass = if is_center {
                    c.spectral_cyan.lerp(c.spectral_violet, fy * 0.72)
                } else {
                    c.spectral_violet.lerp(c.spectral_cyan, (1.0 - fy) * 0.55)
                };
                let pane = hash01(
                    ((dx + 16) as u32)
                        .wrapping_mul(29)
                        .wrapping_add((dy as u32).wrapping_mul(53))
                        .wrapping_add(seed),
                );
                glass.scale((0.80 + pane * 0.25) * pulse)
            } else {
                let tint = if is_center {
                    c.spectral_cyan
                } else {
                    c.spectral_violet
                };
                c.slate_dark.lerp(tint, 0.08 + (1.0 - fy) * 0.06)
            };
            fb.set(cx + dx, y, col);
        }
    }

    // Beveled stone windowsill
    fb.rect(cx - half_w - 2, top_y + height, width + 5, 2, c.stone_lit);
    fb.rect(cx - half_w - 2, top_y + height + 2, width + 5, 1, c.stone_deep);
}

/// Narrow recessed lower crypt candle-slit window with warm amber interior flicker.
fn draw_crypt_slit(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    c: &CryptColors,
    cx: i32,
    top_y: i32,
    lit: bool,
    seed: u32,
) {
    fb.rect(cx - 2, top_y - 1, 5, 11, c.stone_deep);
    fb.rect(cx - 2, top_y - 1, 1, 11, c.stone_lit);
    if lit {
        let flick = 0.84 + 0.16 * (env.t * 7.8 + hash01(seed) * TAU).sin();
        draw_glow_halo(fb, cx, top_y + 4, 11, c.amber_outer, 0.22 * flick);
        fb.rect(cx - 1, top_y, 3, 9, c.amber_outer.scale(0.85 * flick));
        fb.rect(cx, top_y + 2, 1, 5, c.amber_core);
    } else {
        fb.rect(cx - 1, top_y, 3, 9, c.iron_dark);
    }
    fb.set(cx, top_y + 4, c.iron_dark); // iron grille bar
}

/// Recessed pointed gothic crypt doorway with iron portcullis & warm interior candlelight.
fn draw_crypt_portal(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    c: &CryptColors,
    cx: i32,
    plinth_y: i32,
    lit: bool,
) {
    let top_y = 152i32;
    let h = plinth_y - top_y;
    let half_w = 9i32;
    let arch_h = 8i32;

    for dy in 0..h {
        let y = top_y + dy;
        let rw = if dy < arch_h {
            ((dy as f32 / arch_h as f32).sqrt() * half_w as f32).round() as i32
        } else {
            half_w
        };
        // Outer stepped stone archivolt
        fb.rect(cx - rw - 2, y, 2, 1, c.stone_lit);
        fb.rect(cx + rw + 1, y, 2, 1, c.stone_deep);
        // Deep crypt interior shadow
        fb.rect(cx - rw, y, rw * 2 + 1, 1, c.iron_dark);
    }

    // Warm candlelight glow spilling from deep inside the crypt threshold
    if lit {
        let flick = 0.86 + 0.14 * (env.t * 8.4 + 1.9).sin();
        draw_glow_halo(fb, cx, plinth_y - 5, 16, c.amber_outer, 0.30 * flick);
        draw_glow_halo(fb, cx, plinth_y - 4, 8, c.amber_core, 0.32 * flick);
        for dy in 10..h {
            let fy = (dy - 10) as f32 / (h - 10).max(1) as f32;
            let glow_c = c.amber_outer.lerp(c.amber_core, fy * 0.45);
            fb.rect_blend(cx - 6, top_y + dy, 13, 1, glow_c, fy * 0.42 * flick);
        }
    }

    // Wrought-iron portcullis bars across the crypt doorway
    for bx in [-6, -3, 0, 3, 6] {
        fb.rect(cx + bx, top_y + 4, 1, h - 4, c.iron_dark);
    }
    fb.rect(cx - 8, top_y + 12, 17, 1, c.iron_dark);
    fb.rect(cx - 8, top_y + 20, 17, 1, c.iron_dark);
}

// ---------------------------------------------------------------------------
// 4. Hero Landmark #2: Ornate Gothic Iron Archway Gate, Fence & Graveyard
// ---------------------------------------------------------------------------

/// Ornate pointed wrought-iron gothic archway gate flanked by gargoyle stone piers
/// and lit by a hanging warm amber gothic lantern at the apex.
fn draw_gothic_iron_archway(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    c: &CryptColors,
    ground_y: i32,
    lit: bool,
) {
    let arch_cx = 337i32;
    let left_pier = 308i32;
    let right_pier = 356i32;
    let pier_top = 146i32;

    // Stone gatehouse piers with beveled caps & perched stone gargoyles
    for (px, facing, seed) in [(left_pier, -1, 811u32), (right_pier, 1, 823u32)] {
        draw_ashlar_rect(fb, px, pier_top, 10, ground_y - pier_top, c, seed);
        fb.rect(px - 1, pier_top - 2, 12, 2, c.stone_lit);
        fb.rect(px - 1, pier_top, 12, 1, c.stone_deep);
        if env.snow_cover > 0.25 {
            fb.rect_blend(px - 1, pier_top - 3, 12, 1, c.snow_lit, 0.85);
        }
        draw_gargoyle(fb, px + 5, pier_top - 2, facing, c, env.snow_cover);
    }

    // Ornate pointed gothic iron archway spanning `318..356`, cresting at `y = 122`
    let span = 19i32;
    for dx in -span..=span {
        let u = dx.abs() as f32 / span as f32;
        let outer_y = (122.0 + u.powf(1.45) * 24.0).round() as i32;
        let inner_y = outer_y + 5;
        let x = arch_cx + dx;

        // Outer & inner gothic iron ribs
        fb.set(x, outer_y, c.iron_dark);
        fb.set(x, outer_y + 1, c.iron_hi);
        fb.set(x, inner_y, c.iron_dark);

        // Scrollwork iron lattice struts between the two ribs
        if dx.unsigned_abs().is_multiple_of(4) {
            fb.line(x, outer_y, x, inner_y, c.iron_dark, 1.0);
        }
        // Decorative fleur-de-lis spikes along the upper arch crest
        if dx.abs() > 2 && dx.unsigned_abs().is_multiple_of(5) {
            fb.rect(x, outer_y - 3, 1, 3, c.iron_dark);
            fb.set(x, outer_y - 3, c.iron_hi);
        }
    }

    // Tall central gothic iron cross-spire crowning the archway apex
    fb.rect(arch_cx, 111, 1, 12, c.iron_dark);
    fb.rect(arch_cx - 3, 115, 7, 1, c.iron_dark);
    fb.set(arch_cx, 111, c.iron_hi);
    fb.set(arch_cx - 1, 119, c.iron_dark);
    fb.set(arch_cx + 1, 119, c.iron_dark);

    // Slightly ajar double wrought-iron gate leaves (`319..334` and `340..355`)
    for (gx0, gx1) in [(319i32, 334i32), (340i32, 355i32)] {
        fb.rect(gx0, 152, gx1 - gx0 + 1, 1, c.iron_dark);
        fb.rect(gx0, 178, gx1 - gx0 + 1, 1, c.iron_dark);
        fb.rect(gx0, 166, gx1 - gx0 + 1, 1, c.iron_dark);
        let mut x = gx0;
        while x <= gx1 {
            let arch_rise = (3 - ((x - arch_cx).abs() / 6)).max(0);
            let top = 148 - arch_rise;
            fb.rect(x, top, 1, ground_y - top, c.iron_dark);
            fb.set(x, top - 1, c.iron_hi); // spear tip glint
            x += 3;
        }
    }

    // Hanging warm amber gothic iron lantern suspended from the archway apex
    fb.rect(arch_cx, 127, 1, 8, c.iron_dark); // iron chain
    fb.rect(arch_cx - 2, 135, 5, 1, c.iron_dark); // lantern cap
    fb.rect(arch_cx - 3, 136, 7, 1, c.iron_hi);
    fb.rect(arch_cx - 2, 142, 5, 1, c.iron_dark); // lantern base
    fb.set(arch_cx, 143, c.iron_dark); // bottom finial
    fb.rect(arch_cx - 2, 136, 1, 6, c.iron_dark);
    fb.rect(arch_cx + 2, 136, 1, 6, c.iron_dark);

    if lit {
        draw_flicker_flame(
            fb,
            arch_cx,
            141,
            env.t,
            901,
            1,
            c.amber_core,
            c.amber_outer,
            1.15,
        );
    } else {
        fb.rect(arch_cx - 1, 137, 3, 5, Rgb::hex(0x6c6e7c).mul(env.ambient));
        fb.set(arch_cx, 139, c.amber_outer.scale(0.55));
    }
}

/// Perched hunched winged gothic stone gargoyle silhouette (`facing = -1` left, `+1` right).
fn draw_gargoyle(
    fb: &mut FrameBuf,
    cx: i32,
    base_y: i32,
    facing: i32,
    c: &CryptColors,
    snow_cover: f32,
) {
    // Haunches & crouched torso
    fb.rect(cx - 2, base_y - 5, 5, 5, c.stone_shd);
    fb.rect(cx - 1, base_y - 6, 4, 4, c.stone_mid);
    // Hunched horned head leaning forward
    let hx = cx + facing * 2;
    fb.rect(hx - 1, base_y - 8, 3, 3, c.stone_mid);
    fb.set(hx + facing, base_y - 7, c.stone_lit); // snout
    fb.set(hx - facing, base_y - 9, c.stone_lit); // horn tip
    // Folded jagged bat-like stone wings rising behind the shoulders
    let wx = cx - facing * 2;
    fb.line(cx, base_y - 5, wx - facing * 2, base_y - 11, c.stone_shd, 1.0);
    fb.line(cx, base_y - 6, wx - facing, base_y - 10, c.stone_lit, 0.9);
    fb.line(wx - facing * 2, base_y - 11, wx, base_y - 4, c.stone_deep, 1.0);
    if snow_cover > 0.30 {
        fb.set(cx, base_y - 7, c.snow_lit);
        fb.set(wx - facing, base_y - 11, c.snow_lit);
    }
}

/// Wrought-iron spiked graveyard fencing, weathered gravestones, crosses, obelisk & gargoyle plinth.
fn draw_iron_fence_and_graveyard(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    c: &CryptColors,
    ground_y: i32,
) {
    // Wrought-iron spiked fence spans (left approach & right graveyard)
    draw_iron_fence_span(fb, 46, 148, ground_y, c, 13);
    draw_iron_fence_span(fb, 368, 434, ground_y, c, 29);

    // Stone fence piers punctuating the ironwork
    for px in [44, 96, 434] {
        fb.rect(px, ground_y - 21, 5, 21, c.stone_shd);
        fb.rect(px, ground_y - 21, 1, 21, c.stone_lit);
        fb.rect(px - 1, ground_y - 22, 7, 2, c.stone_lit);
        if env.snow_cover > 0.28 {
            fb.rect_blend(px - 1, ground_y - 23, 7, 1, c.snow_lit, 0.8);
        }
    }

    // Standalone carved stone gargoyle pedestal flanking the left crypt approach (`x = 148`)
    draw_ashlar_rect(fb, 144, ground_y - 26, 9, 26, c, 619);
    fb.rect(143, ground_y - 28, 11, 2, c.stone_lit);
    fb.rect(143, ground_y - 26, 11, 1, c.stone_deep);
    if env.snow_cover > 0.28 {
        fb.rect_blend(143, ground_y - 29, 11, 1, c.snow_lit, 0.85);
    }
    draw_gargoyle(fb, 148, ground_y - 28, -1, c, env.snow_cover);

    // Left graveyard gravestones & gothic crosses
    draw_gravestone(fb, 58, ground_y, 12, -1, c, env.snow_cover);
    draw_gothic_cross_stone(fb, 80, ground_y, 16, c, env.snow_cover);
    draw_gravestone(fb, 90, ground_y, 9, 1, c, env.snow_cover);
    draw_gravestone(fb, 122, ground_y, 13, -1, c, env.snow_cover);
    draw_gothic_cross_stone(fb, 134, ground_y, 14, c, env.snow_cover);

    // Right graveyard stone obelisk & weathered headstones
    draw_stone_obelisk(fb, 394, ground_y, 31, c, env.snow_cover);
    draw_gravestone(fb, 410, ground_y, 12, 1, c, env.snow_cover);
    draw_gothic_cross_stone(fb, 424, ground_y, 15, c, env.snow_cover);
}

fn draw_iron_fence_span(
    fb: &mut FrameBuf,
    x0: i32,
    x1: i32,
    ground_y: i32,
    c: &CryptColors,
    seed: u32,
) {
    let top_rail = ground_y - 16;
    let bot_rail = ground_y - 4;
    fb.rect(x0, top_rail, x1 - x0, 1, c.iron_dark);
    fb.rect(x0, bot_rail, x1 - x0, 1, c.iron_dark);

    let mut x = x0 + 2;
    let mut idx = 0u32;
    while x < x1 - 1 {
        let s = idx.wrapping_mul(43).wrapping_add(seed);
        let h_roll = hash01(s);
        if h_roll > 0.08 {
            // Occasional slightly leaning ancient picket for gothic character
            let lean = if h_roll < 0.18 { 1 } else { 0 };
            fb.line(x, ground_y, x + lean, top_rail - 3, c.iron_dark, 1.0);
            // Spearhead finial tip
            fb.set(x + lean, top_rail - 4, c.iron_hi);
            fb.set(x + lean - 1, top_rail - 2, c.iron_dark);
            fb.set(x + lean + 1, top_rail - 2, c.iron_dark);
        }
        x += 4;
        idx = idx.wrapping_add(1);
    }
}

/// Weathered leaning rounded stone headstone with subtle engraved cross & snow cap.
fn draw_gravestone(
    fb: &mut FrameBuf,
    cx: i32,
    ground_y: i32,
    h: i32,
    tilt: i32,
    c: &CryptColors,
    snow_cover: f32,
) {
    for dy in 0..h {
        let y = ground_y - dy;
        let ox = if dy > h / 2 { tilt } else { 0 };
        let hw = if dy >= h - 2 { 2 } else { 3 };
        fb.rect(cx - hw + ox, y, hw * 2 + 1, 1, c.stone_shd);
        fb.set(cx - hw + ox, y, c.stone_lit);
        fb.set(cx + hw + ox, y, c.stone_deep);
    }
    // Tiny engraved cross mark
    let mid_y = ground_y - h * 2 / 3;
    fb.rect(cx + tilt, mid_y - 1, 1, 4, c.stone_deep);
    fb.rect(cx + tilt - 1, mid_y, 3, 1, c.stone_deep);

    if snow_cover > 0.28 {
        fb.rect_blend(cx - 2 + tilt, ground_y - h, 5, 1, c.snow_lit, 0.82);
    }
}

/// Weathered stepped stone gothic cross headstone.
fn draw_gothic_cross_stone(
    fb: &mut FrameBuf,
    cx: i32,
    ground_y: i32,
    h: i32,
    c: &CryptColors,
    snow_cover: f32,
) {
    fb.rect(cx - 4, ground_y - 2, 9, 2, c.stone_shd);
    fb.rect(cx - 1, ground_y - h, 3, h - 2, c.stone_mid);
    fb.rect(cx - 1, ground_y - h, 1, h - 2, c.stone_lit);
    fb.rect(cx - 4, ground_y - h + 4, 9, 2, c.stone_mid);
    fb.rect(cx - 4, ground_y - h + 4, 8, 1, c.stone_lit);
    if snow_cover > 0.28 {
        fb.rect_blend(cx - 4, ground_y - h + 3, 9, 1, c.snow_lit, 0.80);
        fb.rect_blend(cx - 1, ground_y - h - 1, 3, 1, c.snow_lit, 0.85);
    }
}

/// Tall mossy gothic memorial stone obelisk in the right graveyard.
fn draw_stone_obelisk(
    fb: &mut FrameBuf,
    cx: i32,
    ground_y: i32,
    h: i32,
    c: &CryptColors,
    snow_cover: f32,
) {
    fb.rect(cx - 5, ground_y - 4, 11, 4, c.stone_shd);
    fb.rect(cx - 5, ground_y - 4, 11, 1, c.stone_lit);
    for dy in 4..h {
        let y = ground_y - dy;
        let frac = (dy - 4) as f32 / (h - 4).max(1) as f32;
        let hw = if dy > h - 5 {
            ((h - dy) * 2 / 5).max(0)
        } else {
            (3.0 - frac * 1.4).round() as i32
        };
        fb.rect(cx - hw, y, hw * 2 + 1, 1, c.stone_mid);
        fb.set(cx - hw, y, c.stone_lit);
        fb.set(cx + hw, y, c.stone_deep);
    }
    if snow_cover > 0.28 {
        fb.rect_blend(cx - 5, ground_y - 5, 11, 1, c.snow_lit, 0.78);
    }
}

// ---------------------------------------------------------------------------
// 5. Spectral Braziers, Tall Wrought-Iron Candelabra & Warm Amber Accents
// ---------------------------------------------------------------------------

fn draw_candelabra_and_braziers(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    c: &CryptColors,
    ground_y: i32,
    lit: bool,
) {
    let spectral_boost = if lit { 1.15 } else { 0.40 };

    // Pair of tall wrought-iron spectral braziers flanking the mausoleum stairs
    for (bx, seed) in [(169i32, 301u32), (281i32, 317u32)] {
        draw_spectral_brazier(fb, env, pal, c, bx, ground_y, seed, spectral_boost);
    }

    // Pair of tall 3-branch wrought-iron candelabra (left graveyard & right courtyard)
    for (cx, height, seed) in [(110i32, 29i32, 401u32), (374i32, 27i32, 419u32)] {
        draw_wrought_candelabra(fb, env, pal, c, cx, ground_y, height, seed, spectral_boost);
    }

    // Warm amber wrought-iron shepherd-crook lantern post on the left approach for color contrast
    draw_amber_gothic_lantern(fb, env, c, 67, ground_y, 28, lit);
}

#[allow(clippy::too_many_arguments)]
fn draw_spectral_brazier(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    c: &CryptColors,
    cx: i32,
    ground_y: i32,
    seed: u32,
    glow_boost: f32,
) {
    let bowl_y = ground_y - 25;
    // Flared iron tripod legs & central stem
    fb.line(cx - 4, ground_y, cx - 1, ground_y - 7, c.iron_dark, 1.0);
    fb.line(cx + 4, ground_y, cx + 1, ground_y - 7, c.iron_dark, 1.0);
    fb.rect(cx - 1, bowl_y + 4, 2, 21, c.iron_dark);
    fb.rect(cx - 1, bowl_y + 5, 1, 18, c.iron_hi);
    // Decorative wrought-iron ring & flared fire bowl
    fb.rect(cx - 3, bowl_y + 9, 7, 1, c.iron_dark);
    fb.rect(cx - 4, bowl_y + 3, 9, 2, c.iron_dark);
    fb.rect(cx - 5, bowl_y, 11, 3, c.iron_dark);
    fb.rect(cx - 5, bowl_y, 11, 1, c.iron_hi);
    // Glowing cyan ember bed inside bowl
    fb.rect(cx - 3, bowl_y - 1, 7, 1, pal.flame_outer);

    draw_flicker_flame(
        fb,
        cx,
        bowl_y - 1,
        env.t,
        seed,
        2,
        pal.flame_core,
        pal.flame_outer,
        glow_boost,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_wrought_candelabra(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    c: &CryptColors,
    cx: i32,
    ground_y: i32,
    height: i32,
    seed: u32,
    glow_boost: f32,
) {
    let top_y = ground_y - height;
    let wax = Rgb::hex(0xd6d2c8).mul(env.ambient);

    // Tall slender iron stand & tripod base
    fb.rect(cx - 3, ground_y - 1, 7, 1, c.iron_dark);
    fb.rect(cx - 2, ground_y - 2, 5, 1, c.iron_hi);
    fb.rect(cx, top_y + 2, 1, height - 3, c.iron_dark);
    fb.set(cx, top_y + 6, c.iron_hi);

    // Curved wrought-iron outer candle arms (`-5` and `+5`)
    fb.rect(cx - 5, top_y + 5, 11, 1, c.iron_dark);
    fb.set(cx - 5, top_y + 4, c.iron_hi);
    fb.set(cx + 5, top_y + 4, c.iron_hi);

    // 3 pale wax candles (center slightly taller) + flickering spectral cyan flames
    let candles: [(i32, i32, u32); 3] = [
        (cx - 5, top_y + 2, seed),
        (cx, top_y - 1, seed.wrapping_add(11)),
        (cx + 5, top_y + 2, seed.wrapping_add(23)),
    ];
    for (kx, ky, ks) in candles {
        fb.rect(kx - 1, ky + 3, 3, 1, c.iron_dark); // drip dish
        fb.rect(kx, ky, 1, 3, wax);
        draw_flicker_flame(
            fb,
            kx,
            ky - 1,
            env.t,
            ks,
            1,
            pal.flame_core,
            pal.flame_outer,
            glow_boost * 0.72,
        );
    }
}

/// Ornate gothic wrought-iron shepherd's-crook lantern post with warm amber flame contrast.
fn draw_amber_gothic_lantern(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    c: &CryptColors,
    x: i32,
    ground_y: i32,
    height: i32,
    lit: bool,
) {
    let top_y = ground_y - height;
    fb.rect(x - 1, ground_y - 2, 4, 2, c.iron_dark);
    fb.rect(x, top_y, 2, height - 2, c.iron_dark);
    fb.rect(x + 1, top_y + 1, 1, height - 4, c.iron_hi);
    // Curved gothic iron bracket arm
    fb.rect(x + 1, top_y - 1, 6, 1, c.iron_dark);
    fb.set(x + 6, top_y, c.iron_dark);
    fb.set(x + 3, top_y + 1, c.iron_hi); // scroll brace

    let lx = x + 6;
    let ly = top_y + 2;
    fb.rect(lx - 1, ly - 1, 3, 1, c.iron_dark);
    fb.rect(lx - 2, ly, 5, 1, c.iron_hi);
    fb.rect(lx - 1, ly + 4, 3, 1, c.iron_dark);
    if lit {
        draw_flicker_flame(fb, lx, ly + 3, env.t, 773, 1, c.amber_core, c.amber_outer, 1.05);
    } else {
        fb.rect(lx - 1, ly + 1, 3, 3, Rgb::hex(0x646876).mul(env.ambient));
    }
}

// ---------------------------------------------------------------------------
// 6. Drifting Pale Spectral Wisps & Framing Crooked Dead Trees
// ---------------------------------------------------------------------------

/// Pale spectral wisps drifting lazily above the graveyard mist with gentle ghostly glow.
fn draw_spectral_wisps(fb: &mut FrameBuf, env: &SceneEnv, lit: bool) {
    let vis = if lit { 0.88 } else { 0.24 };
    let wrap = (KINGDOM_W as i32 + 40) as f32;

    for i in 0..8u32 {
        let s = i.wrapping_mul(109).wrapping_add(27);
        let speed = 2.6 + hash01(s) * 3.8;
        let dir = if i.is_multiple_of(2) { 1.0 } else { -1.0 };
        let phase = hash01(s.wrapping_add(1)) * TAU;
        let base_x = hash01(s.wrapping_add(2)) * wrap;

        let wx = (base_x + env.t * speed * dir + (env.t * 0.55 + phase).sin() * 9.0)
            .rem_euclid(wrap)
            .round() as i32
            - 20;
        let base_y = 152.0 + hash01(s.wrapping_add(3)) * 27.0;
        let wy = (base_y + (env.t * (0.95 + hash01(s.wrapping_add(4)) * 0.65) + phase).sin() * 5.0)
            .round() as i32;

        let pulse = 0.52 + 0.48 * (env.t * (1.7 + hash01(s.wrapping_add(5)) * 1.2) + phase).sin();
        let a = vis * pulse;
        let (core, halo) = if i.is_multiple_of(3) {
            (Rgb::hex(0xe8d8ff), Rgb::hex(0x9b72e8))
        } else {
            (Rgb::hex(0xdcfaff), Rgb::hex(0x5ecce6))
        };

        draw_glow_halo(fb, wx, wy, 7, halo, a * 0.34);
        fb.add_blend(wx, wy, core, a);
        fb.add_blend(wx, wy - 1, halo, a * 0.55);
        // Subtle drifting spirit tail trailing behind motion
        let tail_dx = if dir > 0.0 { -1 } else { 1 };
        fb.add_blend(wx + tail_dx, wy + 1, halo, a * 0.42);
        fb.add_blend(wx + tail_dx * 2, wy + 2, halo, a * 0.20);
    }
}

/// Dramatic framing gnarled bare dead trees anchored at the outer left & right screen edges,
/// reaching crooked limbs across the upper corners with subtle frost/snow crust when snowy.
fn draw_framing_dead_trees(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    c: &CryptColors,
    ground_y: i32,
) {
    let bark = pal.trunk.mul(env.ambient);
    let bark_hi = pal.stone_shd.lerp(pal.trunk, 0.55).mul(env.ambient);
    let snow = if env.snow_cover > 0.30 {
        Some(c.snow_lit)
    } else {
        None
    };

    // Left framing dead oak (`x = 12`) with overhanging upper limbs sweeping right
    draw_gnarled_tree(fb, 12, ground_y + 1, 146, 1301, bark, bark_hi, snow);
    draw_branch_seg(fb, 14, 86, 46, 62, 2, bark, snow);
    draw_branch_seg(fb, 46, 62, 68, 56, 1, bark, snow);
    draw_branch_seg(fb, 36, 70, 52, 48, 1, bark, snow);
    draw_branch_seg(fb, 13, 62, 40, 38, 2, bark, snow);
    draw_branch_seg(fb, 40, 38, 62, 30, 1, bark, snow);

    // Right framing dead oak (`x = 468`) with overhanging upper limbs sweeping left
    draw_gnarled_tree(fb, 468, ground_y + 1, 142, 1409, bark, bark_hi, snow);
    draw_branch_seg(fb, 466, 92, 434, 68, 2, bark, snow);
    draw_branch_seg(fb, 434, 68, 412, 61, 1, bark, snow);
    draw_branch_seg(fb, 444, 75, 428, 52, 1, bark, snow);
    draw_branch_seg(fb, 467, 66, 438, 42, 2, bark, snow);
    draw_branch_seg(fb, 438, 42, 416, 35, 1, bark, snow);
}

/// Subtle weathered stone coping chips & hanging dark dead ivy tendrils on the embankment.
fn draw_embankment_accents(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    c: &CryptColors,
    ground_y: i32,
    water_y: i32,
) {
    let ivy = c.moss.scale(0.85);
    for i in 0..18u32 {
        let s = i.wrapping_mul(67).wrapping_add(11);
        let x = 24 + (hash_u32(s) % 432) as i32;
        let len = 3 + (hash_u32(s.wrapping_add(1)) % 5) as i32;
        let y_end = (ground_y + 4 + len).min(water_y - 1);
        for y in (ground_y + 3)..=y_end {
            let sway = if y == y_end {
                ((env.t * 1.4 + i as f32).sin() * 0.6).round() as i32
            } else {
                0
            };
            fb.set(x + sway, y, ivy);
        }
    }
}
