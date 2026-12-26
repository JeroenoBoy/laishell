//! `weather:citadel` — Stone Citadel (*Kingdom Two Crowns* style, `480 × 270`).
//!
//! Renders a monumental lakeside medieval stone fortress spanning a mossy embankment above a
//! full-width calm mirror moat:
//! - Painterly Kingdom sky, rim-lit clouds, diagonal god-rays, drifting mist, distant mountains,
//!   circling birds, and layered jagged Nordic pine forest ridges flanking the fortress
//! - Tall central stone keep with crenellated battlements, pitched slate spire & twin turrets,
//!   weathered ashlar masonry, hanging ivy, hearth chimney smoke, and glowing arched windows
//! - Arched wooden portcullis gatehouse with wrought-iron lattice bars, flanking wall torches,
//!   curtain walls with pacing silhouette sentries, outer watchtowers with flickering iron
//!   battlements braziers, and wind-rippled crimson-and-gold royal heraldic banners
//! - Snow-capped battlements, frosted roofs, and glistening eaves icicles in freezing weather,
//!   plus shoreline reeds, mirror-moat reflections, and live weather particle overlays.

use std::f32::consts::TAU;

use crate::system::kingdom_art::{
    atmo, draw_conifer_ridge, draw_distant_birds, draw_flicker_flame, draw_glow_halo,
    draw_god_rays, draw_kingdom_clouds, draw_kingdom_sky, draw_kingdom_water,
    draw_kingdom_weather_fx, draw_lantern_post, draw_mist_band, draw_misty_mountains,
    draw_shoreline_reeds, draw_stone_embankment, KingdomPalette, DEFAULT_WATER_Y,
};
use crate::system::weather::EffectiveWeather;
use crate::system::weather_scene::{hash01, hash_u32, FrameBuf, Rgb, SceneEnv};

/// Pre-lit architectural color set for the Stone Citadel (modulated by `env.ambient` and haze).
#[derive(Clone, Copy)]
struct CitadelCols {
    stone_hi: Rgb,
    stone_mid: Rgb,
    stone_shd: Rgb,
    mortar: Rgb,
    recess: Rgb,
    slate_hi: Rgb,
    slate_mid: Rgb,
    slate_shd: Rgb,
    wood_lit: Rgb,
    wood_shd: Rgb,
    iron_dark: Rgb,
    iron_hi: Rgb,
    moss: Rgb,
    moss_dark: Rgb,
    banner_red: Rgb,
    banner_shd: Rgb,
    banner_gold: Rgb,
    snow_hi: Rgb,
    snow_shd: Rgb,
    ice: Rgb,
}

impl CitadelCols {
    fn from_env(pal: &KingdomPalette, env: &SceneEnv, haze: f32) -> Self {
        Self {
            stone_hi: atmo(pal.stone_lit.scale(1.08), env, haze),
            stone_mid: atmo(pal.stone_lit.lerp(pal.stone_shd, 0.42), env, haze),
            stone_shd: atmo(pal.stone_shd, env, haze),
            mortar: atmo(pal.stone_shd.scale(0.62), env, haze),
            recess: atmo(Rgb::hex(0x161a22), env, haze * 0.5),
            slate_hi: atmo(Rgb::hex(0x52657d), env, haze),
            slate_mid: atmo(Rgb::hex(0x364457), env, haze),
            slate_shd: atmo(Rgb::hex(0x212a38), env, haze),
            wood_lit: atmo(Rgb::hex(0x69462d), env, haze),
            wood_shd: atmo(Rgb::hex(0x3d271a), env, haze),
            iron_dark: atmo(Rgb::hex(0x1e222b), env, haze * 0.6),
            iron_hi: atmo(Rgb::hex(0x586273), env, haze * 0.6),
            moss: atmo(pal.moss, env, haze),
            moss_dark: atmo(pal.moss.scale(0.68), env, haze),
            banner_red: atmo(Rgb::hex(0xa6262e), env, haze * 0.5),
            banner_shd: atmo(Rgb::hex(0x63141c), env, haze * 0.5),
            banner_gold: atmo(Rgb::hex(0xdead42), env, haze * 0.4),
            snow_hi: atmo(Rgb::hex(0xe4effa), env, haze * 0.5),
            snow_shd: atmo(Rgb::hex(0x9fb5ce), env, haze * 0.5),
            ice: atmo(Rgb::hex(0xcce6f8), env, haze * 0.4),
        }
    }
}

pub(crate) fn render(fb: &mut FrameBuf, w: &EffectiveWeather, env: &SceneEnv) {
    let pal = KingdomPalette::heartland().with_snow(env.snow_cover);
    let water_y = DEFAULT_WATER_Y; // 194 -> 76px mirror moat
    let ground_y = 184;

    // -----------------------------------------------------------------------
    // 1. Sky, drifting clouds, diagonal god-rays & distant circling birds
    // -----------------------------------------------------------------------
    draw_kingdom_sky(fb, w, env, &pal, water_y, 0.0);
    draw_kingdom_clouds(fb, env, 0.0, water_y - 26, 0.0);
    draw_god_rays(fb, env, water_y, 0.72);
    draw_distant_birds(fb, env, 52, 5, 9.5);
    draw_circling_ravens(fb, env, 240, 48);

    // -----------------------------------------------------------------------
    // 2. Multi-plane atmospheric mountains, mist ribbons & Nordic pine ridges
    // -----------------------------------------------------------------------
    draw_misty_mountains(fb, env, 0.0, 152, 36.0, 11, pal.far_mtn, 0.56);
    draw_misty_mountains(
        fb,
        env,
        135.0,
        162,
        24.0,
        29,
        pal.far_mtn.scale(0.86),
        0.44,
    );
    draw_mist_band(fb, env, 162, 12, 0.0, 0.24, pal.haze_tint);
    draw_conifer_ridge(
        fb,
        env,
        0.0,
        178,
        22,
        46,
        11,
        23,
        pal.far_forest,
        0.34,
        env.snow_cover,
    );
    draw_mist_band(fb, env, 174, 11, 36.0, 0.22, pal.haze_tint);
    draw_conifer_ridge(
        fb,
        env,
        18.0,
        ground_y,
        18,
        36,
        12,
        47,
        pal.mid_forest,
        0.18,
        env.snow_cover,
    );

    // -----------------------------------------------------------------------
    // 3. Hero Landmark: Kingdom Two Crowns Stone Citadel & Watchtowers
    // -----------------------------------------------------------------------
    let warm_lit = env.lights_on || env.twilight > 0.22;
    let glow_boost = if env.lights_on {
        1.0
    } else if env.twilight > 0.22 {
        0.65
    } else {
        0.30
    };

    let cols_back = CitadelCols::from_env(&pal, env, 0.07);
    let cols_fg = CitadelCols::from_env(&pal, env, 0.02);

    // 3a. Cozy hearth smoke curling behind the upper keep roofline
    draw_chimney_smoke(fb, 262, 70, w, env);

    // 3b. Central Stone Keep, Royal Belfry Spire & Twin Sloped Slate Turrets
    draw_central_keep(fb, w, env, &pal, &cols_back, warm_lit, glow_boost, ground_y);

    // 3c. Outer Low Bastion Flank Walls tying the fortress into the forest
    draw_low_bastions(fb, env, &cols_fg, ground_y);

    // 3d. Flanking Defensive Curtain Walls + Pacing Silhouette Sentries
    draw_curtain_walls(fb, env, &pal, &cols_fg, warm_lit, glow_boost, ground_y);

    // 3e. Two Outer Watchtowers with Sloped Slate Spires, Banners & Braziers
    draw_watchtower(
        fb, w, env, &pal, &cols_fg, 98, ground_y, true, warm_lit, glow_boost,
    );
    draw_watchtower(
        fb, w, env, &pal, &cols_fg, 350, ground_y, false, warm_lit, glow_boost,
    );

    // 3f. Central Arched Wooden Portcullis Gatehouse & Wall Torches
    draw_gatehouse(fb, env, &pal, &cols_fg, warm_lit, glow_boost, ground_y);

    // 3g. Foreground flanking pines & wrought-iron lakeside lantern posts
    draw_flanking_pines(fb, env, &pal, ground_y + 2);
    draw_lantern_post(fb, env, 62, ground_y + 1, 18, warm_lit, &pal);
    draw_lantern_post(fb, env, 410, ground_y + 1, 18, warm_lit, &pal);

    // -----------------------------------------------------------------------
    // 4. Foreground Embankment, Gatehouse Causeway, Reeds, Mirror Moat & FX
    // -----------------------------------------------------------------------
    draw_stone_embankment(fb, env, 0.0, ground_y, water_y, &pal);
    draw_gate_causeway(fb, env, &cols_fg, ground_y, water_y);
    draw_shoreline_reeds(fb, env, 0.0, water_y, 73, pal.near_foliage);

    draw_kingdom_water(fb, w, env, &pal, water_y, 0.0);
    draw_kingdom_weather_fx(fb, w, env, water_y, 0.0);
}

// ---------------------------------------------------------------------------
// Distant Circling Castle Birds
// ---------------------------------------------------------------------------

fn draw_circling_ravens(fb: &mut FrameBuf, env: &SceneEnv, cx: i32, cy: i32) {
    if env.daylight < 0.12 || env.storminess > 0.72 {
        return;
    }
    let col = atmo(Rgb::hex(0x1a202c), env, 0.34);
    for i in 0..3u32 {
        let phase = i as f32 * (TAU / 3.0) + 0.6;
        let angle = (env.t * (0.28 + i as f32 * 0.04) + phase).rem_euclid(TAU);
        let rx = 46.0 + i as f32 * 11.0;
        let ry = 7.0 + i as f32 * 2.5;
        let bx = (cx as f32 + angle.cos() * rx).round() as i32;
        let by = (cy as f32 + angle.sin() * ry).round() as i32;
        let flap = ((env.t * 4.8 + i as f32 * 2.1).sin() > 0.15) as i32;
        fb.set(bx, by, col);
        fb.set(bx - 1, by - flap, col);
        fb.set(bx + 1, by - flap, col);
        if i == 0 {
            fb.set(bx - 2, by - flap + 1, col);
            fb.set(bx + 2, by - flap + 1, col);
        }
    }
}

// ---------------------------------------------------------------------------
// Cozy Hearth Chimney Smoke
// ---------------------------------------------------------------------------

fn draw_chimney_smoke(
    fb: &mut FrameBuf,
    origin_x: i32,
    origin_y: i32,
    w: &EffectiveWeather,
    env: &SceneEnv,
) {
    let wind_drift = 10.0 + w.wind_kmh.clamp(0.0, 60.0) * 0.85;
    let base_col = Rgb::hex(0xd6dee8)
        .mul(env.ambient)
        .lerp(env.sky_horizon, 0.38);
    let warm_tint = Rgb::hex(0xf0b87a);
    let warm_base = env.lights_on || env.twilight > 0.22;

    for i in 0..11u32 {
        let life = (env.t * 0.21 + i as f32 / 11.0).rem_euclid(1.0);
        let rise = life * 44.0;
        let sway = (life * 6.0 + env.t * 1.15 + i as f32 * 1.7).sin() * (1.0 + life * 2.8);
        let px = (origin_x as f32 + life * life * wind_drift + sway).round() as i32;
        let py = (origin_y as f32 - rise).round() as i32;
        let radius = (1.5 + life * 3.8).round() as i32;
        let alpha = (life * 5.0).min(1.0) * (1.0 - life).powf(1.25) * 0.32;
        let col = if warm_base && life < 0.28 {
            base_col.lerp(warm_tint, (1.0 - life / 0.28) * 0.32)
        } else {
            base_col
        };
        fb.disc(px, py, radius, col, alpha);
    }
}

// ---------------------------------------------------------------------------
// Stone Citadel: Central Keep, Twin Turrets & Royal Standard
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn draw_central_keep(
    fb: &mut FrameBuf,
    w: &EffectiveWeather,
    env: &SceneEnv,
    pal: &KingdomPalette,
    cols: &CitadelCols,
    warm_lit: bool,
    glow_boost: f32,
    ground_y: i32,
) {
    // Central steep pitched slate belfry roof (`x = 222..258`, `y = 64..82`)
    draw_pitched_slate_roof(fb, 222, 258, 64, 82, cols, env, 101);

    // Wrought-iron royal flagpole & large rippling crimson-and-gold royal standard
    fb.rect(240, 44, 1, 21, cols.iron_dark);
    fb.set(240, 43, cols.banner_gold);
    draw_rippling_pennant(fb, 240, 45, 20, 8, w.wind_kmh, env, 11, cols, true);

    // Hearth chimney rising on the right shoulder (`x = 259..265`, `y = 71..86`)
    draw_masonry_wall(fb, 259, 72, 6, 15, cols, 17, 0.0);
    fb.rect(258, 71, 8, 2, cols.stone_hi);
    fb.rect(259, 73, 6, 1, cols.mortar);
    if env.snow_cover > 0.3 {
        let snow_a = ((env.snow_cover - 0.3) / 0.5).clamp(0.0, 1.0);
        fb.rect_blend(258, 70, 8, 1, cols.snow_hi, snow_a);
    }

    // Upper Donjon keep masonry (`x = 212..268`, `y = 86..118`)
    draw_masonry_wall(fb, 212, 86, 56, 32, cols, 23, 0.12);
    // Subtle recessed vertical shade along turret joins
    fb.rect_blend(212, 86, 2, 32, cols.recess, 0.35);
    fb.rect_blend(266, 86, 2, 32, cols.recess, 0.35);

    // Upper Donjon crenellated battlements (`y = 81..86`)
    draw_battlements(fb, 212, 268, 86, 6, 4, 5, cols, env, 31);

    // Three tall arched lancet windows across the Upper Donjon (`y = 95..109`)
    for &wx in &[224, 240, 256] {
        draw_arched_window(fb, wx, 95, 3, 13, warm_lit, glow_boost * 0.9, cols, pal, env);
    }

    // Lower Main Keep Hall (`x = 196..284`, `y = 114..184`)
    draw_masonry_wall(fb, 196, 114, 88, ground_y - 114, cols, 41, 0.30);
    // Horizontal stone stringcourse dividing upper keep and main hall
    fb.rect(195, 114, 90, 2, cols.stone_hi);
    fb.rect(196, 116, 88, 1, cols.mortar);
    if env.snow_cover > 0.35 {
        let snow_a = ((env.snow_cover - 0.35) / 0.5).clamp(0.0, 0.9);
        fb.rect_blend(196, 113, 88, 1, cols.snow_hi, snow_a * 0.75);
    }

    // Corner stone buttresses on the lower keep (`x = 193..198` and `x = 282..287`)
    draw_masonry_wall(fb, 193, 128, 5, ground_y - 128, cols, 53, 0.38);
    draw_masonry_wall(fb, 282, 128, 5, ground_y - 128, cols, 59, 0.38);
    fb.rect(193, 127, 5, 1, cols.stone_hi);
    fb.rect(282, 127, 5, 1, cols.stone_hi);

    // Twin sloped-slate flanking keep turrets (`x = 196..212` and `x = 268..284`)
    for &(tx, seed) in &[(196i32, 61u32), (268i32, 67u32)] {
        let cx = tx + 8;
        draw_masonry_wall(fb, tx, 94, 16, 46, cols, seed, 0.16);
        fb.rect(tx - 1, 93, 18, 2, cols.stone_hi);
        fb.rect(tx, 95, 16, 1, cols.mortar);
        // Right-side shadow edge for cylindrical/octagonal depth
        fb.rect_blend(tx + 13, 95, 3, 45, cols.recess, 0.32);
        // Turret arrow-slit window
        draw_arrow_slit(fb, cx, 102, 10, warm_lit, cols, pal);
        // Sloped slate conical turret roof (`y = 72..94`)
        draw_slate_turret_roof(fb, cx, 93, 10, 21, cols, env, seed);
        // Iron finial & rippling turret pennant
        fb.rect(cx, 62, 1, 11, cols.iron_dark);
        fb.set(cx, 61, cols.banner_gold);
        draw_rippling_pennant(fb, cx, 63, 13, 5, w.wind_kmh, env, seed, cols, false);
    }

    // Four arched gallery windows on the lower keep (`y = 122..134`) — inside mirror-moat reflection!
    for &wx in &[207, 227, 253, 273] {
        draw_arched_window(fb, wx, 122, 3, 12, warm_lit, glow_boost, cols, pal, env);
    }

    // Two hanging crimson-and-gold heraldic tapestries flanking the central gatehouse
    draw_wall_banner(fb, 202, 144, 7, 22, w.wind_kmh, env, 71, cols);
    draw_wall_banner(fb, 271, 144, 7, 22, w.wind_kmh, env, 79, cols);

    // Dangling moss/ivy vines along the lower keep masonry
    draw_ivy_vines(fb, 198, 213, 140, ground_y, cols, 83);
    draw_ivy_vines(fb, 268, 282, 140, ground_y, cols, 89);
}

// ---------------------------------------------------------------------------
// Outer Low Bastion Flank Walls
// ---------------------------------------------------------------------------

fn draw_low_bastions(fb: &mut FrameBuf, env: &SceneEnv, cols: &CitadelCols, ground_y: i32) {
    // Left flank wall (`x = 76..98`, parapet `y = 166`)
    draw_masonry_wall(fb, 76, 166, 22, ground_y - 166, cols, 97, 0.45);
    draw_battlements(fb, 76, 98, 166, 5, 3, 4, cols, env, 103);
    draw_ivy_vines(fb, 77, 96, 168, ground_y, cols, 107);

    // Right flank wall (`x = 382..404`, parapet `y = 166`)
    draw_masonry_wall(fb, 382, 166, 22, ground_y - 166, cols, 109, 0.45);
    draw_battlements(fb, 382, 404, 166, 5, 3, 4, cols, env, 113);
    draw_ivy_vines(fb, 384, 402, 168, ground_y, cols, 127);
}

// ---------------------------------------------------------------------------
// Defensive Curtain Walls, Pacing Sentries & Curtain Braziers
// ---------------------------------------------------------------------------

fn draw_curtain_walls(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    cols: &CitadelCols,
    warm_lit: bool,
    glow_boost: f32,
    ground_y: i32,
) {
    // Subtle dark inner walkway backing behind the battlements so sentries stand cleanly
    fb.rect(130, 145, 66, 4, cols.recess);
    fb.rect(284, 145, 66, 4, cols.recess);

    // Pacing silhouette sentries patrolling behind the front merlons (zero vertical bounce!)
    draw_patrolling_sentry(fb, 138, 186, 147, 0.25, 0.0, false, env);
    draw_patrolling_sentry(fb, 294, 342, 147, 0.22, 2.35, true, env);

    // Left Curtain Wall (`x = 130..196`, parapet `y = 148`)
    draw_masonry_wall(fb, 130, 148, 66, ground_y - 148, cols, 131, 0.34);
    draw_battlements(fb, 130, 196, 148, 6, 4, 5, cols, env, 137);
    for &ax in &[146, 163, 180] {
        draw_arrow_slit(fb, ax, 158, 9, warm_lit, cols, pal);
    }
    draw_ivy_vines(fb, 132, 193, 154, ground_y, cols, 139);

    // Right Curtain Wall (`x = 284..350`, parapet `y = 148`)
    draw_masonry_wall(fb, 284, 148, 66, ground_y - 148, cols, 149, 0.34);
    draw_battlements(fb, 284, 350, 148, 6, 4, 5, cols, env, 151);
    for &ax in &[300, 317, 334] {
        draw_arrow_slit(fb, ax, 158, 9, warm_lit, cols, pal);
    }
    draw_ivy_vines(fb, 286, 347, 154, ground_y, cols, 157);

    // Curtain-wall iron battlements braziers (reflecting in the mirror moat!)
    draw_brazier(fb, 163, 143, pal, cols, env, 163, 1, glow_boost);
    draw_brazier(fb, 317, 143, pal, cols, env, 167, 1, glow_boost);
}

// ---------------------------------------------------------------------------
// Outer Watchtowers (Sloped Slate Spire + Corner Brazier + Watch Sentry)
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn draw_watchtower(
    fb: &mut FrameBuf,
    w: &EffectiveWeather,
    env: &SceneEnv,
    pal: &KingdomPalette,
    cols: &CitadelCols,
    x0: i32,
    ground_y: i32,
    is_left: bool,
    warm_lit: bool,
    glow_boost: f32,
) {
    let width = 32;
    let cx = x0 + width / 2;
    let deck_y = 122;
    let seed = if is_left { 173u32 } else { 179u32 };

    // Recessed upper turret pavilion & sloped slate spire (`y = 98..120`)
    let spire_cx = if is_left { cx + 2 } else { cx - 2 };
    draw_masonry_wall(fb, spire_cx - 7, 110, 14, 12, cols, seed.wrapping_add(3), 0.1);
    draw_slate_turret_roof(fb, spire_cx, 111, 10, 16, cols, env, seed.wrapping_add(5));
    fb.rect(spire_cx, 85, 1, 11, cols.iron_dark);
    fb.set(spire_cx, 84, cols.banner_gold);
    draw_rippling_pennant(
        fb,
        spire_cx,
        86,
        12,
        5,
        w.wind_kmh,
        env,
        seed.wrapping_add(7),
        cols,
        false,
    );

    // Standing watch archer beside the corner brazier on the upper battlement deck
    let sentry_x = if is_left { x0 + 9 } else { x0 + width - 9 };
    draw_sentry(fb, sentry_x, deck_y - 1, !is_left, 0.0, true, env);

    // Main stone watchtower shaft (`y = 122..ground_y`)
    draw_masonry_wall(fb, x0, deck_y, width, ground_y - deck_y, cols, seed, 0.28);
    // Subtle cylindrical/corner edge shading so towers stand forward from curtain walls
    fb.rect_blend(x0, deck_y, 2, ground_y - deck_y, cols.stone_hi, 0.25);
    fb.rect_blend(x0 + width - 3, deck_y, 3, ground_y - deck_y, cols.recess, 0.34);

    // Flared battered stone plinth base (`y = 174..ground_y`)
    for dy in 0..(ground_y - 174) {
        let flare = (dy / 3).min(3);
        let y = 174 + dy;
        fb.rect(x0 - flare, y, width + flare * 2, 1, cols.stone_shd);
        if dy == 0 {
            fb.rect(x0 - flare, y, width + flare * 2, 1, cols.stone_hi);
        } else if (dy as u32).is_multiple_of(3) {
            fb.rect(x0 - flare, y, width + flare * 2, 1, cols.mortar);
        }
    }

    // Overhanging crenellated battlement crown (`y = 117..122`)
    draw_battlements(fb, x0 - 1, x0 + width + 1, deck_y, 7, 2, 5, cols, env, seed);

    // Warm glowing watch-chamber arched window (`y = 130..140`)
    draw_arched_window(fb, cx, 130, 3, 10, warm_lit, glow_boost, cols, pal, env);

    // Vertical hanging crimson-and-gold heraldic wall banner (`y = 146..166`)
    draw_wall_banner(
        fb,
        cx - 4,
        146,
        8,
        20,
        w.wind_kmh,
        env,
        seed.wrapping_add(11),
        cols,
    );

    // Flanking narrow arrow slits beside the banner
    draw_arrow_slit(fb, x0 + 5, 152, 8, warm_lit, cols, pal);
    draw_arrow_slit(fb, x0 + width - 6, 152, 8, warm_lit, cols, pal);

    // Moss & dangling vines near tower base
    draw_ivy_vines(fb, x0 + 1, x0 + width - 2, 166, ground_y, cols, seed.wrapping_add(13));

    // Flickering iron battlements brazier centered atop the outer corner merlon
    let brazier_x = if is_left { x0 + 2 } else { x0 + width - 3 };
    draw_brazier(
        fb,
        brazier_x,
        deck_y - 5,
        pal,
        cols,
        env,
        seed.wrapping_add(19),
        2,
        glow_boost,
    );
}

// ---------------------------------------------------------------------------
// Central Arched Wooden Portcullis Gatehouse
// ---------------------------------------------------------------------------

fn draw_gatehouse(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    cols: &CitadelCols,
    warm_lit: bool,
    glow_boost: f32,
    ground_y: i32,
) {
    let x0 = 214;
    let width = 52;
    let top_y = 141;
    let cx = 240;

    // Subtle drop shadow cast behind the projecting gatehouse bastion onto the keep wall
    fb.rect_blend(x0 - 2, top_y + 2, 2, ground_y - top_y - 2, cols.recess, 0.45);
    fb.rect_blend(x0 + width, top_y + 2, 2, ground_y - top_y - 2, cols.recess, 0.45);

    // Main gatehouse masonry mass (`x = 214..266`, `y = 141..184`)
    draw_masonry_wall(fb, x0, top_y, width, ground_y - top_y, cols, 191, 0.22);
    // Flanking sturdy corner piers
    fb.rect_blend(x0, top_y, 2, ground_y - top_y, cols.stone_hi, 0.25);
    fb.rect_blend(x0 + width - 2, top_y, 2, ground_y - top_y, cols.recess, 0.30);

    // Gatehouse crenellated battlements (`x = 212..268`, `y = 136..141`)
    draw_battlements(fb, x0 - 2, x0 + width + 2, top_y, 6, 4, 5, cols, env, 193);

    // Arched gateway opening (`cx = 240`, `arch_cy = 165`, `r = 13`)
    let arch_cy = 165;
    let arch_r = 13;

    // 1. Stone voussoir arch stones framing the gateway (`r = 13..16`)
    for dy in -16..=0 {
        for dx in -16..=16 {
            let d2 = dx * dx + dy * dy;
            if d2 >= arch_r * arch_r && d2 <= 16 * 16 {
                let angle_idx = ((dx + 16) / 4) as u32;
                let c = if angle_idx.is_multiple_of(2) {
                    cols.stone_hi
                } else {
                    cols.stone_mid
                };
                fb.set(cx + dx, arch_cy + dy, c);
            }
        }
    }
    // Royal escutcheon shield crest & keystone directly above the arch
    fb.rect(cx - 2, 146, 5, 4, cols.banner_red);
    fb.rect(cx - 1, 150, 3, 1, cols.banner_red);
    fb.set(cx, 147, cols.banner_gold);
    fb.set(cx, 148, cols.banner_gold);
    fb.set(cx - 1, 148, cols.banner_gold);
    fb.set(cx + 1, 148, cols.banner_gold);

    // 2. Recessed archway interior: dark vaulted tunnel upper + wooden double oak doors lower
    let door_split_y = 168;
    for y in (arch_cy - arch_r)..ground_y {
        let half_span = if y < arch_cy {
            let dy = arch_cy - y;
            ((arch_r * arch_r - dy * dy).max(0) as f32).sqrt().round() as i32
        } else {
            arch_r
        };
        for dx in -half_span..=half_span {
            let px = cx + dx;
            if y < door_split_y {
                // Dark vaulted tunnel recess (subtle warm courtyard glow inside at dusk/night)
                let col = if warm_lit {
                    let lift = ((y - (arch_cy - arch_r)) as f32 / (door_split_y - (arch_cy - arch_r)) as f32)
                        .clamp(0.0, 1.0);
                    cols.recess.lerp(pal.flame_outer.scale(0.55), lift * 0.42 * glow_boost)
                } else {
                    cols.recess
                };
                fb.set(px, y, col);
            } else {
                // Sturdy oak plank double gate doors with central seam & iron strap hinges
                let is_center_seam = dx == 0;
                let is_plank_seam = ((dx + arch_r) as u32).is_multiple_of(3);
                let is_hinge = (y == 172 || y == 179) && (dx.abs() >= 4);
                let col = if is_center_seam {
                    if warm_lit {
                        pal.flame_outer.lerp(pal.flame_core, 0.35)
                    } else {
                        cols.recess
                    }
                } else if is_hinge {
                    if ((dx + 16) as u32).is_multiple_of(3) {
                        cols.iron_hi
                    } else {
                        cols.iron_dark
                    }
                } else if is_plank_seam {
                    cols.wood_shd.scale(0.72)
                } else if dx < 0 {
                    cols.wood_lit
                } else {
                    cols.wood_shd.lerp(cols.wood_lit, 0.45)
                };
                fb.set(px, y, col);
            }
        }
    }

    // Subtle warm golden light threshold seeping under the closed oak gates at night
    if warm_lit {
        fb.rect_blend(cx - 11, ground_y - 1, 23, 1, pal.flame_core, 0.42 * glow_boost);
        draw_glow_halo(fb, cx, 164, 16, pal.flame_outer, 0.16 * glow_boost);
    }

    // 3. Wrought-iron spiked portcullis lattice bars across the upper archway (`y = 152..169`)
    for &bar_x in &[229, 233, 237, 240, 243, 247, 251] {
        let dx = bar_x - cx;
        let top_bar_y = arch_cy - ((arch_r * arch_r - dx * dx).max(0) as f32).sqrt().round() as i32;
        for y in top_bar_y..=168 {
            fb.set(bar_x, y, cols.iron_dark);
            if y < 167 {
                fb.blend(bar_x - 1, y, cols.iron_hi, 0.45);
            }
        }
        // Sharpened downward iron spike tip
        fb.set(bar_x, 169, cols.iron_hi);
    }
    for &cross_y in &[157, 162, 167] {
        let dy = (arch_cy - cross_y).max(0);
        let span = ((arch_r * arch_r - dy * dy).max(0) as f32).sqrt().round() as i32;
        fb.rect(cx - span, cross_y, span * 2 + 1, 1, cols.iron_dark);
        fb.rect_blend(cx - span, cross_y - 1, span * 2 + 1, 1, cols.iron_hi, 0.35);
    }

    // 4. Twin iron battlements braziers centered atop the gatehouse corner merlons
    draw_brazier(fb, 215, top_y - 5, pal, cols, env, 197, 2, glow_boost);
    draw_brazier(fb, 265, top_y - 5, pal, cols, env, 199, 2, glow_boost);

    // 5. Twin iron wall-torch sconces flanking the archway (casting twin golden moat pillars!)
    for &(tx, seed) in &[(220i32, 211u32), (260i32, 223u32)] {
        fb.rect(tx, 163, 2, 5, cols.iron_dark);
        fb.set(tx, 162, cols.iron_hi);
        draw_flicker_flame(
            fb,
            tx,
            162,
            env.t,
            seed,
            1,
            pal.flame_core,
            pal.flame_outer,
            glow_boost,
        );
    }
}

// ---------------------------------------------------------------------------
// Gatehouse Stone Causeway Landing on the Embankment
// ---------------------------------------------------------------------------

fn draw_gate_causeway(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    cols: &CitadelCols,
    ground_y: i32,
    water_y: i32,
) {
    let x0 = 223;
    let width = 34;
    // Flagstone threshold apron crossing the grassy turf down to the moat wall
    fb.rect(x0, ground_y, width, 4, cols.stone_mid);
    fb.rect(x0, ground_y, width, 1, cols.stone_hi);
    for dx in (0..width).step_by(6) {
        fb.rect(x0 + dx, ground_y, 1, 4, cols.mortar);
    }
    // Dressed stone bridge abutment face (`y = ground_y + 4..water_y`)
    draw_masonry_wall(fb, x0 - 1, ground_y + 4, width + 2, water_y - ground_y - 4, cols, 229, 0.18);
    // Flanking stone bollards at the moat landing
    for &bx in &[x0, x0 + width - 3] {
        fb.rect(bx, ground_y - 3, 3, 5, cols.stone_shd);
        fb.rect(bx, ground_y - 3, 2, 1, cols.stone_hi);
        if env.snow_cover > 0.3 {
            fb.rect(bx, ground_y - 4, 3, 1, cols.snow_hi);
        }
    }
    // Subtle dark water-edge shadow
    fb.rect_blend(x0 - 1, water_y - 1, width + 2, 1, cols.recess, 0.45);
}

// ---------------------------------------------------------------------------
// Foreground Flanking Nordic Pines (Proscenium Framing)
// ---------------------------------------------------------------------------

fn draw_flanking_pines(fb: &mut FrameBuf, env: &SceneEnv, pal: &KingdomPalette, base_y: i32) {
    let dark = atmo(pal.near_foliage.scale(0.72), env, 0.04);
    let mid = atmo(pal.near_foliage, env, 0.04);
    let lit = atmo(pal.near_accent, env, 0.04);
    let trunk = atmo(pal.trunk, env, 0.04);
    let snow = atmo(Rgb::hex(0xdce8f4), env, 0.04);

    let trees: &[(i32, i32, u32)] = &[
        (10, 56, 301),
        (28, 46, 307),
        (48, 38, 311),
        (432, 40, 313),
        (452, 48, 317),
        (470, 58, 331),
    ];

    for &(tx, th, seed) in trees {
        let top_y = base_y - th;
        fb.rect(tx - 1, top_y + 8, 3, th - 6, trunk);
        let tiers = (th / 5).clamp(5, 13);
        for tier in 0..tiers {
            let tf = tier as f32 / tiers as f32;
            let ty = top_y + 2 + (tf * (th - 8) as f32).round() as i32;
            let max_bw = (2.0 + tf * (th as f32 * 0.25)).round() as i32;
            let asym = ((hash_u32(seed.wrapping_add((tier as u32).wrapping_mul(17))) % 3) as i32) - 1;
            for dy in 0..5 {
                let y = ty + dy;
                if y >= base_y {
                    break;
                }
                let bw = ((max_bw as f32) * (dy as f32 + 1.0) / 5.0).round() as i32;
                let left = tx - bw + asym.min(0);
                let right = tx + bw + asym.max(0);
                for x in left..=right {
                    let col = if dy == 0 && env.snow_cover > 0.28 {
                        lit.lerp(snow, (env.snow_cover * 0.85).clamp(0.0, 0.92))
                    } else if x < tx {
                        dark
                    } else if x > tx + bw - 2 {
                        lit
                    } else {
                        mid
                    };
                    fb.set(x, y, col);
                }
            }
        }
        fb.set(tx, top_y, lit);
        fb.set(tx, top_y + 1, mid);
    }
}

// ---------------------------------------------------------------------------
// Reusable Pixel-Art Architectural Primitives
// ---------------------------------------------------------------------------

/// Weathered dressed-stone ashlar masonry wall with staggered courses, bevel highlights,
/// subtle vertical ambient occlusion, and damp lower-course moss patches.
#[allow(clippy::too_many_arguments)]
fn draw_masonry_wall(
    fb: &mut FrameBuf,
    x0: i32,
    y0: i32,
    w: i32,
    h: i32,
    cols: &CitadelCols,
    seed: u32,
    moss_strength: f32,
) {
    if w <= 0 || h <= 0 {
        return;
    }
    let course_h = 4;
    let block_w = 8;

    for dy in 0..h {
        let y = y0 + dy;
        let course = (dy / course_h) as u32;
        let in_course = dy % course_h;
        let row_shift = if course.is_multiple_of(2) { 0 } else { block_w / 2 };
        let v_frac = dy as f32 / h.max(1) as f32;
        let ao = 1.0 - v_frac * 0.22;

        for dx in 0..w {
            let x = x0 + dx;
            let bx = dx + row_shift;
            let in_block = bx.rem_euclid(block_w);
            let block_id = bx.div_euclid(block_w) as u32;
            let h_seed = block_id
                .wrapping_mul(97)
                .wrapping_add(course.wrapping_mul(43))
                .wrapping_add(seed.wrapping_mul(131));
            let n = hash01(h_seed);
            let fine = hash01(
                (x as u32)
                    .wrapping_mul(29)
                    .wrapping_add((y as u32).wrapping_mul(67))
                    .wrapping_add(seed),
            );

            let is_mortar = in_course == 0 || in_block == 0;
            let col = if is_mortar {
                cols.mortar.scale(ao)
            } else if moss_strength > 0.01
                && ((v_frac > 0.68 && n > 1.0 - moss_strength * 0.95)
                    || (in_course == 1 && n > 1.0 - moss_strength * 0.45 && fine > 0.42))
            {
                if fine > 0.52 {
                    cols.moss
                } else {
                    cols.moss_dark
                }
            } else if in_course == 1 || in_block == 1 {
                cols.stone_hi.lerp(cols.stone_mid, 0.35 + (1.0 - n) * 0.35).scale(ao)
            } else if n < 0.28 {
                cols.stone_shd.scale(ao * (0.90 + fine * 0.12))
            } else {
                cols.stone_shd.lerp(cols.stone_mid, 0.35 + n * 0.55).scale(ao)
            };

            fb.set(x, y, col);
        }
    }
}

/// Crenellated stone battlements with corbel machicolations, optional snow caps & icicles.
#[allow(clippy::too_many_arguments)]
fn draw_battlements(
    fb: &mut FrameBuf,
    x0: i32,
    x1: i32,
    deck_y: i32,
    merlon_w: i32,
    gap_w: i32,
    merlon_h: i32,
    cols: &CitadelCols,
    env: &SceneEnv,
    seed: u32,
) {
    let span = (x1 - x0).max(0);
    if span == 0 {
        return;
    }

    // Overhanging corbel stringcourse & shadow under-lip
    fb.rect(x0, deck_y, span, 2, cols.stone_hi);
    fb.rect(x0, deck_y + 2, span, 1, cols.stone_shd);
    fb.rect_blend(x0, deck_y + 3, span, 1, cols.recess, 0.55);

    // Alternating carved stone machicolation corbel brackets
    for dx in (1..span - 1).step_by(5) {
        fb.rect(x0 + dx, deck_y + 2, 2, 2, cols.stone_mid);
        fb.set(x0 + dx, deck_y + 2, cols.stone_hi);
    }

    // Crisp crenellated merlons
    let period = (merlon_w + gap_w).max(2);
    let snow_a = ((env.snow_cover - 0.28) / 0.52).clamp(0.0, 1.0);
    let mut x = x0;
    while x < x1 {
        let mw = merlon_w.min(x1 - x);
        if mw <= 0 {
            break;
        }
        fb.rect(x, deck_y - merlon_h, mw, merlon_h, cols.stone_mid);
        fb.rect(x, deck_y - merlon_h, mw, 1, cols.stone_hi);
        fb.rect(x, deck_y - merlon_h, 1, merlon_h, cols.stone_hi);
        if mw >= 2 {
            fb.rect(x + mw - 1, deck_y - merlon_h + 1, 1, merlon_h - 1, cols.stone_shd);
        }
        if snow_a > 0.05 {
            fb.rect_blend(x, deck_y - merlon_h - 1, mw, 1, cols.snow_hi, snow_a);
            fb.rect_blend(x, deck_y - merlon_h, mw, 1, cols.snow_shd, snow_a * 0.55);
        }
        // Snow resting lightly on the embrasure floor between merlons
        if snow_a > 0.15 {
            let gx = x + mw;
            let gw = gap_w.min(x1 - gx);
            if gw > 0 {
                fb.rect_blend(gx, deck_y - 1, gw, 1, cols.snow_hi, snow_a * 0.75);
            }
        }
        x += period;
    }

    // Glistening winter icicles hanging beneath the corbel overhang when snowy or frozen
    if env.snow_cover > 0.45 || env.frozen {
        draw_icicles(fb, x0 + 1, x1 - 1, deck_y + 3, cols, env, seed);
    }
}

/// Steep pitched blue-slate keep roof with shingle banding, ridge bevel, and winter snow.
#[allow(clippy::too_many_arguments)]
fn draw_pitched_slate_roof(
    fb: &mut FrameBuf,
    x0: i32,
    x1: i32,
    top_y: i32,
    base_y: i32,
    cols: &CitadelCols,
    env: &SceneEnv,
    seed: u32,
) {
    let h = (base_y - top_y).max(1);
    let cx = (x0 + x1) / 2;
    let half_w = ((x1 - x0) / 2).max(1);
    let snow_a = ((env.snow_cover - 0.28) / 0.52).clamp(0.0, 1.0);

    for dy in 0..h {
        let y = top_y + dy;
        let frac = (dy as f32 + 1.0) / h as f32;
        let hw = (half_w as f32 * frac).round() as i32;
        let row_l = cx - hw;
        let row_r = cx + hw;
        let is_band = (dy as u32).is_multiple_of(3);

        for x in row_l..=row_r {
            let n = hash01(
                (x as u32)
                    .wrapping_mul(41)
                    .wrapping_add((y as u32).wrapping_mul(83))
                    .wrapping_add(seed),
            );
            let mut c = if x <= row_l + 1 {
                cols.slate_hi
            } else if x < cx {
                if is_band {
                    cols.slate_hi.lerp(cols.slate_mid, 0.55)
                } else {
                    cols.slate_mid.scale(0.96 + n * 0.12)
                }
            } else if is_band {
                cols.slate_shd.scale(0.88)
            } else {
                cols.slate_shd.lerp(cols.slate_mid, n * 0.32)
            };

            if snow_a > 0.05 && (dy < 3 || x <= row_l + 2 || (dy < h - 3 && n > 0.55)) {
                let s_col = if x < cx { cols.snow_hi } else { cols.snow_shd };
                c = c.lerp(s_col, snow_a * if dy < 4 { 0.92 } else { 0.62 });
            }
            fb.set(x, y, c);
        }
    }
}

/// Concave-flared medieval sloped slate turret roof with eaves trim, snow cover & icicles.
#[allow(clippy::too_many_arguments)]
fn draw_slate_turret_roof(
    fb: &mut FrameBuf,
    cx: i32,
    base_y: i32,
    half_w: i32,
    height: i32,
    cols: &CitadelCols,
    env: &SceneEnv,
    seed: u32,
) {
    let top_y = base_y - height;
    let snow_a = ((env.snow_cover - 0.28) / 0.52).clamp(0.0, 1.0);

    for dy in 0..=height {
        let y = top_y + dy;
        let frac = dy as f32 / height.max(1) as f32;
        let hw = (half_w as f32 * frac.powf(0.86)).round() as i32;
        let is_band = (dy as u32).is_multiple_of(3);

        for dx in -hw..=hw {
            let x = cx + dx;
            let n = hash01(
                (x as u32)
                    .wrapping_mul(53)
                    .wrapping_add((y as u32).wrapping_mul(97))
                    .wrapping_add(seed),
            );
            let mut c = if dx == -hw {
                cols.slate_hi
            } else if dx <= 0 {
                if is_band {
                    cols.slate_hi.lerp(cols.slate_mid, 0.5)
                } else {
                    cols.slate_mid
                }
            } else if is_band {
                cols.slate_shd.scale(0.86)
            } else {
                cols.slate_shd.lerp(cols.slate_mid, n * 0.28)
            };

            if snow_a > 0.05 && (dy <= 4 || dx <= -hw + 1 || (dx <= 1 && n > 0.48)) {
                let s_col = if dx <= 0 { cols.snow_hi } else { cols.snow_shd };
                c = c.lerp(s_col, snow_a * 0.85);
            }
            fb.set(x, y, c);
        }
    }

    // Crisp overhanging eaves trim + winter eaves icicles
    fb.rect(cx - half_w, base_y, half_w * 2 + 1, 1, cols.slate_shd);
    if env.snow_cover > 0.45 || env.frozen {
        draw_icicles(fb, cx - half_w + 1, cx + half_w - 1, base_y + 1, cols, env, seed);
    }
}

/// Delicate glistening icicles hanging along stone ledges and turret eaves.
fn draw_icicles(
    fb: &mut FrameBuf,
    x0: i32,
    x1: i32,
    y_start: i32,
    cols: &CitadelCols,
    env: &SceneEnv,
    seed: u32,
) {
    let alpha = if env.frozen {
        0.92
    } else {
        ((env.snow_cover - 0.45) / 0.45).clamp(0.25, 0.85)
    };
    let mut x = x0;
    while x <= x1 {
        let s = (x as u32).wrapping_mul(73).wrapping_add(seed.wrapping_mul(29));
        let h = hash_u32(s) % 5;
        if h >= 2 {
            for dy in 0..h as i32 {
                let col = if dy == 0 { cols.snow_hi } else { cols.ice };
                fb.blend(x, y_start + dy, col, alpha * (1.0 - dy as f32 * 0.14));
            }
        }
        x += 2 + (hash_u32(s.wrapping_add(1)) % 3) as i32;
    }
}

/// Tall gothic arched castle window with leaded mullions & warm firelit interior glow.
#[allow(clippy::too_many_arguments)]
fn draw_arched_window(
    fb: &mut FrameBuf,
    cx: i32,
    top_y: i32,
    half_w: i32,
    height: i32,
    warm_lit: bool,
    glow_boost: f32,
    cols: &CitadelCols,
    pal: &KingdomPalette,
    env: &SceneEnv,
) {
    let arch_h = half_w.max(2);
    let sill_y = top_y + height;

    // Carved dark stone recess surround & bright bottom sill
    fb.rect(cx - half_w - 1, top_y + 1, half_w * 2 + 3, height, cols.mortar);
    fb.rect(cx - half_w - 1, sill_y, half_w * 2 + 3, 1, cols.stone_hi);

    let flick = 0.90 + 0.10 * (env.t * 5.2 + cx as f32 * 0.37).sin();
    let day_glass = Rgb::hex(0x233345).mul(env.ambient);
    let day_glint = env.sky_horizon.lerp(Rgb::hex(0x9fc2dc), 0.35).mul(env.ambient);

    for dy in 0..height {
        let y = top_y + dy;
        let span = if dy < arch_h {
            let r = arch_h as f32;
            let o = (arch_h - dy) as f32;
            ((r * r - o * o).max(0.0).sqrt()).round() as i32
        } else {
            half_w
        };
        let v = dy as f32 / height.max(1) as f32;
        for dx in -span..=span {
            let is_mullion = dx == 0 || dy == height / 2;
            let col = if is_mullion {
                cols.iron_dark
            } else if warm_lit {
                pal.flame_outer
                    .lerp(pal.flame_core, (0.35 + v * 0.55) * flick)
                    .scale(0.88 + glow_boost * 0.15)
            } else if dy == arch_h && dx == -span + 1 {
                day_glint
            } else if env.cloud_frac > 0.65 && v > 0.55 {
                day_glass.lerp(pal.flame_outer, 0.25)
            } else {
                day_glass.scale(0.85 + v * 0.25)
            };
            fb.set(cx + dx, y, col);
        }
    }

    // Soft amber light pool spilled onto surrounding stone masonry
    if warm_lit {
        draw_glow_halo(
            fb,
            cx,
            top_y + height / 2,
            13,
            pal.flame_outer,
            0.22 * glow_boost * flick,
        );
        draw_glow_halo(
            fb,
            cx,
            top_y + height / 2,
            6,
            pal.flame_core,
            0.28 * glow_boost * flick,
        );
    }
}

/// Medieval crosslet arrow-slit loophole with subtle warm ember hint at night.
fn draw_arrow_slit(
    fb: &mut FrameBuf,
    cx: i32,
    top_y: i32,
    height: i32,
    warm_lit: bool,
    cols: &CitadelCols,
    pal: &KingdomPalette,
) {
    let mid_y = top_y + height / 2;
    let inner = if warm_lit {
        cols.recess.lerp(pal.flame_outer, 0.42)
    } else {
        cols.recess
    };
    fb.rect(cx - 1, top_y, 3, height, cols.mortar);
    fb.rect(cx, top_y, 1, height, inner);
    fb.rect(cx - 1, mid_y, 3, 1, inner);
    fb.set(cx + 1, top_y + height - 1, cols.stone_hi);
}

/// Wrought-iron battlements brazier with glowing ember bed, flickering flame, and masonry light pool.
#[allow(clippy::too_many_arguments)]
fn draw_brazier(
    fb: &mut FrameBuf,
    cx: i32,
    base_y: i32,
    pal: &KingdomPalette,
    cols: &CitadelCols,
    env: &SceneEnv,
    seed: u32,
    flame_scale: i32,
    glow_boost: f32,
) {
    // Iron tripod base & stem
    fb.rect(cx - 2, base_y, 5, 1, cols.iron_dark);
    fb.rect(cx - 1, base_y - 2, 3, 2, cols.iron_dark);
    fb.set(cx - 1, base_y - 2, cols.iron_hi);

    // Flared iron fire-basket bowl
    fb.rect(cx - 3, base_y - 4, 7, 2, cols.iron_dark);
    fb.rect(cx - 3, base_y - 4, 2, 1, cols.iron_hi);
    fb.rect(cx - 2, base_y - 5, 5, 1, pal.flame_outer);
    fb.rect(cx - 1, base_y - 5, 3, 1, pal.flame_core);

    // Downward warm light spill onto stone battlements below
    if glow_boost > 0.45 {
        draw_glow_halo(fb, cx, base_y + 2, 12, pal.flame_outer, 0.16 * glow_boost);
    }

    draw_flicker_flame(
        fb,
        cx,
        base_y - 5,
        env.t,
        seed,
        flame_scale,
        pal.flame_core,
        pal.flame_outer,
        glow_boost,
    );
}

/// Wind-rippled crimson-and-gold royal heraldic pennant / standard flying from a spire pole.
#[allow(clippy::too_many_arguments)]
fn draw_rippling_pennant(
    fb: &mut FrameBuf,
    pole_x: i32,
    top_y: i32,
    len: i32,
    height: i32,
    wind_kmh: f32,
    env: &SceneEnv,
    seed: u32,
    cols: &CitadelCols,
    is_royal: bool,
) {
    let wind_n = (wind_kmh / 24.0).clamp(0.28, 2.2);
    let wave_speed = 3.0 + wind_n * 3.8;
    let wave_amp = 0.65 + wind_n * 1.15;
    let phase = hash01(seed) * TAU;

    for dx in 1..=len {
        let frac = dx as f32 / len.max(1) as f32;
        let arg = frac * 5.2 - env.t * wave_speed + phase;
        let dy_wave = (arg.sin() * wave_amp * frac).round() as i32;
        let fold = 0.84 + 0.22 * (arg + 0.85).cos();

        // Taper height gently toward the flying tip (with forked swallowtail notch on royal banner)
        let local_h = if is_royal {
            ((height as f32) * (1.0 - frac * 0.22)).round() as i32
        } else {
            ((height as f32) * (1.0 - frac * 0.72)).round().max(1.0) as i32
        };

        let y_start = top_y + dy_wave + (height - local_h) / 2;
        for row in 0..local_h {
            // Swallowtail V-cutout at the royal standard tip
            if is_royal && dx > len - 4 {
                let dist_mid = (row - local_h / 2).abs();
                if dist_mid < (dx - (len - 4)) {
                    continue;
                }
            }
            let is_border = row == 0 || row == local_h - 1;
            let is_emblem = is_royal
                && (dx == 5 || dx == 6 || dx == 7)
                && (row == local_h / 2 || (dx == 6 && (row - local_h / 2).abs() <= 1));
            let base = if is_border || is_emblem {
                cols.banner_gold
            } else if fold < 0.88 {
                cols.banner_shd.lerp(cols.banner_red, 0.45)
            } else {
                cols.banner_red
            };
            fb.set(pole_x + dx, y_start + row, base.scale(fold.clamp(0.75, 1.12)));
        }
    }
}

/// Vertical hanging crimson-and-gold heraldic wall tapestry billowing softly in the wind.
#[allow(clippy::too_many_arguments)]
fn draw_wall_banner(
    fb: &mut FrameBuf,
    x0: i32,
    top_y: i32,
    w: i32,
    h: i32,
    wind_kmh: f32,
    env: &SceneEnv,
    seed: u32,
    cols: &CitadelCols,
) {
    // Mounting iron crossbar & gold finials
    fb.rect(x0 - 1, top_y - 1, w + 2, 1, cols.iron_dark);
    fb.set(x0 - 1, top_y - 1, cols.banner_gold);
    fb.set(x0 + w, top_y - 1, cols.banner_gold);

    let wind_n = (wind_kmh / 26.0).clamp(0.25, 2.0);
    let speed = 2.4 + wind_n * 2.8;
    let amp = 0.45 + wind_n * 0.75;
    let phase = hash01(seed) * TAU;
    let mid_x = w / 2;

    for dy in 0..h {
        let frac = dy as f32 / h.max(1) as f32;
        let arg = frac * 4.2 - env.t * speed + phase;
        let sway = (arg.sin() * amp * frac * frac).round() as i32;
        let fold = 0.86 + 0.18 * (arg + 0.6).cos();

        // Pointed swallowtail lower tip
        let tip_trim = if dy > h - 5 { dy - (h - 5) } else { 0 };
        let x_start = tip_trim.min(mid_x);
        let x_end = (w - 1 - tip_trim).max(mid_x);

        // Subtle cast drop-shadow against stone wall
        fb.blend(x0 + x_end + sway + 1, top_y + dy, cols.recess, 0.35);

        for dx in x_start..=x_end {
            let is_trim = dx == x_start || dx == x_end || dy == 0;
            let is_stripe = dx == mid_x && dy >= 3 && dy <= h - 6;
            let is_cross = (dy == 6 || dy == 7) && (dx - mid_x).abs() <= 1;
            let col = if is_trim || is_stripe || is_cross {
                cols.banner_gold
            } else if dx > mid_x {
                cols.banner_shd.lerp(cols.banner_red, 0.55)
            } else {
                cols.banner_red
            };
            fb.set(x0 + dx + sway, top_y + dy, col.scale(fold.clamp(0.76, 1.1)));
        }
    }
}

/// Dangling dark-green moss & ivy tendrils clinging to weathered stone masonry.
fn draw_ivy_vines(
    fb: &mut FrameBuf,
    x0: i32,
    x1: i32,
    top_y: i32,
    bottom_y: i32,
    cols: &CitadelCols,
    seed: u32,
) {
    let mut x = x0;
    while x <= x1 {
        let s = (x as u32).wrapping_mul(89).wrapping_add(seed.wrapping_mul(47));
        if hash01(s) > 0.68 {
            let len = 5 + (hash_u32(s.wrapping_add(1)) % 14) as i32;
            let y_anchor = top_y + (hash_u32(s.wrapping_add(2)) % 8) as i32;
            for dy in 0..len {
                let y = y_anchor + dy;
                if y >= bottom_y {
                    break;
                }
                let jitter = ((hash_u32(s.wrapping_add((dy as u32).wrapping_mul(11))) % 3) as i32) - 1;
                let col = if (dy as u32).is_multiple_of(2) {
                    cols.moss
                } else {
                    cols.moss_dark
                };
                fb.set(x + (jitter / 2), y, col);
                if (dy as u32).is_multiple_of(3) {
                    fb.set(x + jitter, y, cols.moss_dark);
                }
            }
        }
        x += 3;
    }
}

/// Smoothly patrolling curtain-wall sentry with brief lookout pauses at each end.
#[allow(clippy::too_many_arguments)]
fn draw_patrolling_sentry(
    fb: &mut FrameBuf,
    x_min: i32,
    x_max: i32,
    feet_y: i32,
    speed: f32,
    phase: f32,
    is_archer: bool,
    env: &SceneEnv,
) {
    let theta = (env.t * speed + phase).rem_euclid(TAU);
    let raw = theta.sin();
    // Clamp slightly beyond [-1, 1] so the guard pauses briefly at each lookout point
    let pos_norm = (raw * 1.18).clamp(-1.0, 1.0) * 0.5 + 0.5;
    let sx = (x_min as f32 + pos_norm * (x_max - x_min) as f32).round() as i32;
    let facing_right = theta.cos() >= 0.0;
    let walking = raw.abs() < 0.84;
    let walk_phase = if walking { env.t * 6.0 + phase } else { 0.0 };
    draw_sentry(fb, sx, feet_y, facing_right, walk_phase, is_archer, env);
}

/// Crisp *Kingdom Two Crowns*-style dark silhouette sentry/archer (strictly zero vertical bounce).
fn draw_sentry(
    fb: &mut FrameBuf,
    cx: i32,
    feet_y: i32,
    facing_right: bool,
    walk_phase: f32,
    is_archer: bool,
    env: &SceneEnv,
) {
    let body = Rgb::hex(0x161a24).mul(env.ambient);
    let cloak = Rgb::hex(0x232a38).mul(env.ambient);
    let steel = Rgb::hex(0x6b788e).mul(env.ambient);
    let dir = if facing_right { 1 } else { -1 };

    // Animated leg stride (horizontal foot spread only — head/torso stay rock steady!)
    let stride = if walk_phase > 0.0 && walk_phase.sin() > 0.0 {
        1
    } else {
        0
    };
    fb.set(cx - stride, feet_y, body);
    fb.set(cx + stride, feet_y, body);
    fb.rect(cx - 1, feet_y - 1, 3, 1, body);

    // Cloaked armored torso (`y = feet_y - 5..=feet_y - 2`)
    fb.rect(cx - 1, feet_y - 5, 3, 4, body);
    fb.rect(cx - dir, feet_y - 4, 1, 3, cloak);

    // Helmeted/hooded head (`y = feet_y - 7..=feet_y - 6`)
    fb.rect(cx - 1, feet_y - 7, 2, 2, body);
    fb.set(cx + dir.max(0) - 1, feet_y - 7, steel);

    if is_archer {
        // Longbow held upright in front + subtle arrow quiver on back
        let bx = cx + dir * 2;
        fb.rect(bx, feet_y - 7, 1, 5, cloak);
        fb.set(bx - dir, feet_y - 8, cloak);
        fb.set(bx - dir, feet_y - 2, cloak);
        fb.set(cx - dir * 2, feet_y - 5, steel);
    } else {
        // Tall upright guard spear rising proudly above the battlements with steel tip glint
        let sx = cx + dir * 2;
        fb.rect(sx, feet_y - 10, 1, 10, body);
        fb.set(sx, feet_y - 11, steel);
        fb.set(sx, feet_y - 12, steel);
    }
}
