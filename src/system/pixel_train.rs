//! Live procedural pixel-art "Pixel Train" wallpapers in *Kingdom Two Crowns* style (`480 × 270`).
//!
//! Combines the nostalgic vintage steam locomotive & carriage journey with the signature
//! *Kingdom Two Crowns* aesthetic:
//! - Painterly, dithered multi-band skies, oversized luminous sun/moon halos, and drifting mist
//! - Towering jagged Nordic pine silhouettes, atmospheric perspective, and diagonal god-rays
//! - Warm amber lantern/window/firebox glow pools contrasting cool slate/indigo shadows
//! - A generous calm **mirror-water shoreline** across the bottom ~28% of the screen reflecting
//!   the train, golden windows, headlamp beam, forests, and sky with silky horizontal ripples
//! - Smooth 30 FPS motion: zero vertical bounce, zero window jitter, `.round()` coordinates,
//!   and seamless off-screen wrapping.

use crate::system::kingdom_art::{
    atmo, draw_conifer_ridge, draw_distant_birds, draw_flicker_flame, draw_glow_halo,
    draw_god_rays, draw_kingdom_clouds, draw_kingdom_sky, draw_kingdom_water,
    draw_kingdom_weather_fx, draw_lantern_post, draw_mist_band, draw_misty_mountains,
    draw_shoreline_reeds, draw_stone_embankment, draw_woodland_trees, KingdomPalette,
    DEFAULT_WATER_Y, KINGDOM_H, KINGDOM_W,
};
use crate::system::weather::EffectiveWeather;
use crate::system::weather_scene::{hash01, hash_u32, FrameBuf, Rgb, SceneEnv};
use chrono::Datelike;

// ---------------------------------------------------------------------------
// Seasons & Biomes
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TrainSeason {
    Spring,
    Summer,
    Autumn,
    Winter,
}

impl TrainSeason {
    fn from_weather(w: &EffectiveWeather, env: &SceneEnv) -> Self {
        if env.frozen || env.snow_cover >= 0.55 {
            return Self::Winter;
        }
        let month = chrono::Local::now().month();
        let southern = w.lat < 0.0;
        let m = if southern { ((month + 5) % 12) + 1 } else { month };
        match m {
            3..=5 => Self::Spring,
            6..=8 => Self::Summer,
            9..=11 => Self::Autumn,
            _ => Self::Winter,
        }
    }

    fn palette(self, env: &SceneEnv) -> KingdomPalette {
        let base = match self {
            Self::Spring => KingdomPalette::shogun(),
            Self::Summer => KingdomPalette::heartland(),
            Self::Autumn => KingdomPalette::autumn(),
            Self::Winter => KingdomPalette::norse(),
        };
        base.with_snow(env.snow_cover)
    }

    fn particle_color(self) -> Rgb {
        match self {
            Self::Spring => Rgb::hex(0xf4b6c8), // drifting sakura petals
            Self::Summer => Rgb::hex(0xf2e88c), // warm forest pollen / fireflies
            Self::Autumn => Rgb::hex(0xdc6832), // burnt autumn maple leaves
            Self::Winter => Rgb::hex(0xe4effa), // fine wind-blown frost crystals
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TrainBiome {
    Lake,        // Misty pine lake & snow-capped peak
    Meadow,      // Rolling twilight hills, wooden windmills & woodland
    Seaside,     // Coastal pines, rocky bluffs & sweeping stone beacon
    Town,        // Lantern-lit medieval stone citadel & timber gables
    RiverBridge, // Deep misty gorge & iron Warren truss viaduct
}

impl TrainBiome {
    const CYCLE: [Self; 5] = [
        Self::Lake,
        Self::Meadow,
        Self::Seaside,
        Self::Town,
        Self::RiverBridge,
    ];

    fn from_segment(seg: usize) -> Self {
        Self::CYCLE[seg % Self::CYCLE.len()]
    }
}

/// Segment & tunnel timing for continuous biome cycling.
const SEGMENT_SECS: f32 = 42.0;
const TUNNEL_SECS: f32 = 4.6;

fn journey_phase(t: f32) -> (TrainBiome, f32, Option<f32>) {
    let seg_idx = (t / SEGMENT_SECS).floor().max(0.0) as usize;
    let in_seg = t.rem_euclid(SEGMENT_SECS);
    let tunnel_start = SEGMENT_SECS - TUNNEL_SECS;
    if in_seg >= tunnel_start {
        let p = ((in_seg - tunnel_start) / TUNNEL_SECS).clamp(0.0, 1.0);
        let biome = if p < 0.5 {
            TrainBiome::from_segment(seg_idx)
        } else {
            TrainBiome::from_segment(seg_idx + 1)
        };
        (biome, in_seg, Some(p))
    } else {
        (TrainBiome::from_segment(seg_idx), in_seg, None)
    }
}

// ---------------------------------------------------------------------------
// Scene 1: `weather:train` — Kingdom Two Crowns Pixel Train Journey (480×270)
// ---------------------------------------------------------------------------

pub(super) fn render_train_journey(fb: &mut FrameBuf, w: &EffectiveWeather, env: &SceneEnv) {
    let season = TrainSeason::from_weather(w, env);
    let pal = season.palette(env);
    let (biome, in_seg, tunnel) = journey_phase(env.t);
    let water_y = DEFAULT_WATER_Y; // 194 -> 76 px calm Kingdom mirror lake!
    let rail_y = 185i32;

    // Smooth ~0.8 px/frame scroll at 30 FPS (buttery 1-pixel cadence)
    let scroll = env.t * 24.0;

    draw_kingdom_sky(fb, w, env, &pal, water_y, 0.0);
    draw_kingdom_clouds(fb, env, scroll, water_y - 24, 0.0);
    draw_god_rays(fb, env, water_y, 0.85);
    draw_distant_birds(fb, env, 56, 5, 11.0);

    draw_biome_world(fb, env, &pal, biome, scroll, water_y);

    // Trackside timber station gliding past once per segment (non-bridge biomes)
    if biome != TrainBiome::RiverBridge {
        draw_kingdom_station_passing(fb, env, &pal, in_seg, rail_y);
    }

    // Trackside iron lantern posts & telegraph wire behind the train
    if biome != TrainBiome::RiverBridge {
        draw_trackside_lanterns(fb, env, &pal, scroll, rail_y, env.lights_on);
    }

    // Mossy stone lakeside causeway OR iron gorge truss behind train
    if biome == TrainBiome::RiverBridge {
        draw_iron_bridge_back(fb, env, scroll, rail_y, water_y);
    } else {
        draw_railway_embankment(fb, env, &pal, scroll, rail_y, water_y);
    }

    // Star of the show: vintage steam locomotive + tender + 2 glowing carriages (ZERO bounce!)
    let in_tunnel_dark = tunnel.is_some_and(|p| (0.28..0.72).contains(&p));
    let lights_boost = env.lights_on || in_tunnel_dark || env.twilight > 0.25;
    draw_steam_train(fb, env, &pal, 118, rail_y, scroll, lights_boost, in_tunnel_dark);

    // Front iron bridge girders OR shoreline reeds in front of embankment
    if biome == TrainBiome::RiverBridge {
        draw_iron_bridge_front(fb, env, scroll, rail_y);
    } else {
        draw_shoreline_reeds(fb, env, scroll * 0.98, water_y, 41, pal.grass_shd);
    }

    // Drifting seasonal leaves / sakura / embers above the water
    draw_seasonal_particles(fb, env, season, scroll, water_y);

    // Signature Kingdom Two Crowns full-width mirror-water reflection across bottom 76px!
    draw_kingdom_water(fb, w, env, &pal, water_y, scroll);

    // Crisp 480×270 weather FX (rain + oval lake ripples, snow, fog, fireflies, lightning)
    draw_kingdom_weather_fx(fb, w, env, water_y, scroll);

    // Mossy stone mountain tunnel sweep seamlessly swapping biomes
    if let Some(p) = tunnel {
        draw_tunnel_sweep(fb, env, &pal, p, scroll);
    }
}

// ---------------------------------------------------------------------------
// Scene 2: `weather:train-window` — Cozy Carriage Window Seat (480×270)
// ---------------------------------------------------------------------------

pub(super) fn render_train_window(fb: &mut FrameBuf, w: &EffectiveWeather, env: &SceneEnv) {
    let mut world = FrameBuf::new(KINGDOM_W, KINGDOM_H);
    let season = TrainSeason::from_weather(w, env);
    let pal = season.palette(env);
    let (biome, _in_seg, tunnel) = journey_phase(env.t);
    let water_y = DEFAULT_WATER_Y;
    // Calm, silky-smooth window-view scroll (zero vertical jitter!)
    let scroll = env.t * 20.0;

    draw_kingdom_sky(&mut world, w, env, &pal, water_y, 0.0);
    draw_kingdom_clouds(&mut world, env, scroll, water_y - 24, 0.0);
    draw_god_rays(&mut world, env, water_y, 0.9);
    draw_biome_world(&mut world, env, &pal, biome, scroll, water_y);
    if biome != TrainBiome::RiverBridge {
        draw_trackside_lanterns(&mut world, env, &pal, scroll, 188, env.lights_on);
    } else {
        draw_iron_bridge_front(&mut world, env, scroll, 186);
    }
    draw_seasonal_particles(&mut world, env, season, scroll, water_y);
    draw_kingdom_water(&mut world, w, env, &pal, water_y, scroll);
    draw_kingdom_weather_fx(&mut world, w, env, water_y, scroll);

    if let Some(p) = tunnel {
        draw_window_tunnel_darkness(&mut world, p, scroll);
    }

    // 1:1 native-crisp blit into the wide panoramic carriage window (ZERO vertical sway!)
    let win_x0 = 46i32;
    let win_x1 = 434i32;
    let win_y0 = 24i32;
    let win_y1 = 198i32;
    let src_y_off = 44i32;

    for y in win_y0..win_y1 {
        let sy = (src_y_off + (y - win_y0)).clamp(0, KINGDOM_H as i32 - 1);
        for x in win_x0..win_x1 {
            let c = world.get(x, sy);
            // Subtle cool carriage-glass tint
            fb.set(x, y, c.lerp(Rgb::hex(0x9ac0d6), 0.05));
        }
    }

    draw_window_glass_fx(fb, w, env, win_x0, win_y0, win_x1, win_y1, tunnel);
    draw_cabin_interior(fb, env, &pal, win_x0, win_y0, win_x1, win_y1, tunnel);
}

// ---------------------------------------------------------------------------
// Scene 3: `weather:train-bridge` — Mirror Viaduct & Lakeside Station (480×270)
// ---------------------------------------------------------------------------

pub(super) fn render_train_bridge(fb: &mut FrameBuf, w: &EffectiveWeather, env: &SceneEnv) {
    let season = TrainSeason::from_weather(w, env);
    let pal = season.palette(env);
    let water_y = 186i32; // Generous 84px calm mountain mirror lake!
    let track_y = 158i32;

    draw_kingdom_sky(fb, w, env, &pal, water_y, 0.15);
    draw_kingdom_clouds(fb, env, 0.0, water_y - 36, 0.0);
    draw_god_rays(fb, env, water_y, 0.95);
    draw_distant_birds(fb, env, 52, 6, 9.5);

    // Distant snow-capped peak (Mt. Fuji silhouette) + misty alpine ridges
    draw_snow_peak(fb, env, 336, 152, 82);
    draw_misty_mountains(fb, env, 0.0, 156, 36.0, 91, pal.far_mtn, 0.56);
    draw_mist_band(fb, env, 154, 18, 0.0, 0.30, pal.haze_tint);
    draw_misty_mountains(fb, env, 18.0, 168, 22.0, 203, pal.far_forest, 0.36);

    // Layered Kingdom Nordic pine shoreline
    draw_conifer_ridge(fb, env, 0.0, 178, 18, 38, 11, 77, pal.far_forest, 0.34, env.snow_cover);
    draw_mist_band(fb, env, 176, 12, 0.0, 0.24, pal.haze_tint);
    draw_conifer_ridge(fb, env, 0.0, water_y - 2, 16, 32, 13, 141, pal.mid_forest, 0.18, env.snow_cover);

    // Grand mossy stone-arch & iron-truss viaduct spanning the lake (x = 92..480)
    draw_viaduct_back(fb, env, &pal, 92, KINGDOM_W as i32, track_y, water_y);

    // Quaint lantern-lit timber & stone lakeside station on the left rocky promontory
    draw_viaduct_station(fb, env, &pal, track_y, water_y);

    // Vintage steam train glides smoothly across the viaduct, entering & exiting off-screen!
    let cycle = 28.0f32;
    let phase = (env.t.rem_euclid(cycle)) / cycle;
    let train_x = (-285.0 + phase * (KINGDOM_W as f32 + 310.0)).round() as i32;
    let wheel_dist = env.t * 24.0;
    let lights = env.lights_on || env.twilight > 0.22;
    draw_steam_train(fb, env, &pal, train_x, track_y, wheel_dist, lights, false);

    // Front viaduct ironwork + rocky reeds framing
    draw_viaduct_front(fb, env, 92, KINGDOM_W as i32, track_y);
    draw_shoreline_reeds(fb, env, 0.0, water_y, 63, pal.grass_shd);
    draw_seasonal_particles(fb, env, season, env.t * 8.0, water_y);

    // Full-width Kingdom Two Crowns mirror lake reflecting the viaduct, golden train & mountain!
    draw_kingdom_water(fb, w, env, &pal, water_y, 0.0);

    // Crisp weather FX on top (raindrops create ripples on the lake!)
    draw_kingdom_weather_fx(fb, w, env, water_y, 0.0);
}

// ---------------------------------------------------------------------------
// Kingdom-Styled Scrolling Biomes (for `weather:train` & `weather:train-window`)
// ---------------------------------------------------------------------------

fn draw_biome_world(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    biome: TrainBiome,
    scroll: f32,
    water_y: i32,
) {
    match biome {
        TrainBiome::Lake => {
            // Iconic snow-capped peak wrapping cleanly off-screen
            let peak_x = 580 - (((scroll * 0.035).round() as i32 + 220).rem_euclid(700));
            draw_snow_peak(fb, env, peak_x, 146, 76);

            draw_misty_mountains(fb, env, scroll * 0.06, 154, 34.0, 17, pal.far_mtn, 0.56);
            draw_mist_band(fb, env, 150, 16, scroll * 0.1, 0.28, pal.haze_tint);
            draw_conifer_ridge(
                fb,
                env,
                scroll * 0.14,
                168,
                22,
                46,
                11,
                31,
                pal.far_forest,
                0.38,
                env.snow_cover,
            );
            draw_mist_band(fb, env, 168, 12, scroll * 0.22, 0.24, pal.haze_tint);
            draw_conifer_ridge(
                fb,
                env,
                scroll * 0.30,
                182,
                26,
                56,
                13,
                59,
                pal.mid_forest,
                0.18,
                env.snow_cover,
            );
            draw_woodland_trees(
                fb,
                env,
                scroll * 0.48,
                water_y - 8,
                56,
                89,
                pal.trunk,
                pal.near_foliage,
                pal.near_foliage.scale(1.22),
                pal.near_accent,
                0.08,
            );
        }
        TrainBiome::Meadow => {
            draw_misty_mountains(fb, env, scroll * 0.05, 148, 28.0, 41, pal.far_mtn, 0.54);
            draw_mist_band(fb, env, 148, 14, scroll * 0.08, 0.24, pal.haze_tint);
            draw_misty_mountains(fb, env, scroll * 0.12, 166, 20.0, 73, pal.far_forest, 0.32);
            draw_conifer_ridge(
                fb,
                env,
                scroll * 0.20,
                172,
                16,
                32,
                15,
                101,
                pal.far_forest,
                0.26,
                env.snow_cover,
            );
            draw_meadow_windmills(fb, env, pal, scroll * 0.34, 174);
            draw_woodland_trees(
                fb,
                env,
                scroll * 0.45,
                water_y - 8,
                72,
                113,
                pal.trunk,
                pal.near_foliage,
                pal.grass_lit,
                pal.near_accent,
                0.08,
            );
            draw_mist_band(fb, env, 178, 10, scroll * 0.4, 0.18, pal.haze_tint);
        }
        TrainBiome::Seaside => {
            // Open coastal horizon + distant rocky bluffs & stone lighthouse
            draw_misty_mountains(fb, env, scroll * 0.04, 152, 24.0, 61, pal.far_mtn, 0.62);
            draw_mist_band(fb, env, 156, 14, scroll * 0.06, 0.28, pal.haze_tint);
            // Sweeping stone coastal lighthouse wrapping seamlessly off-screen
            let lh_x = 560 - (((scroll * 0.14).round() as i32 + 320).rem_euclid(640));
            draw_coastal_beacon(fb, env, pal, lh_x, 166);
            draw_conifer_ridge(
                fb,
                env,
                scroll * 0.24,
                178,
                20,
                42,
                14,
                127,
                pal.mid_forest,
                0.24,
                env.snow_cover,
            );
            draw_mist_band(fb, env, 176, 12, scroll * 0.3, 0.22, pal.haze_tint);
        }
        TrainBiome::Town => {
            draw_misty_mountains(fb, env, scroll * 0.05, 148, 30.0, 83, pal.far_mtn, 0.56);
            draw_conifer_ridge(
                fb,
                env,
                scroll * 0.12,
                164,
                18,
                38,
                12,
                139,
                pal.far_forest,
                0.38,
                env.snow_cover,
            );
            draw_mist_band(fb, env, 164, 12, scroll * 0.16, 0.24, pal.haze_tint);
            draw_medieval_townline(fb, env, pal, scroll * 0.32, 184);
        }
        TrainBiome::RiverBridge => {
            draw_misty_mountains(fb, env, scroll * 0.07, 154, 44.0, 131, pal.far_mtn, 0.52);
            draw_mist_band(fb, env, 156, 18, scroll * 0.12, 0.32, pal.haze_tint);
            draw_conifer_ridge(
                fb,
                env,
                scroll * 0.18,
                176,
                28,
                58,
                11,
                157,
                pal.far_forest,
                0.34,
                env.snow_cover,
            );
            draw_mist_band(fb, env, 178, 16, scroll * 0.25, 0.30, pal.haze_tint);
        }
    }
}

/// Snow-capped volcanic cone silhouette blended gently into atmospheric haze.
fn draw_snow_peak(fb: &mut FrameBuf, env: &SceneEnv, cx: i32, base_y: i32, height: i32) {
    let slope_col = atmo(Rgb::hex(0x4b5c78), env, 0.48);
    let slope_shd = atmo(Rgb::hex(0x36445c), env, 0.52);
    let snow_lit = atmo(Rgb::hex(0xeef5fc), env, 0.22);
    let snow_shd = atmo(Rgb::hex(0xb0c4dc), env, 0.30);

    for dy in 0..height {
        let y = base_y - height + dy;
        if y < 0 || y >= fb.h as i32 {
            continue;
        }
        let f = dy as f32 / height as f32;
        let half_w = (7.0 + f.powf(1.32) * (height as f32 * 1.38)).round() as i32;
        let x0 = (cx - half_w).max(0);
        let x1 = (cx + half_w).min(fb.w as i32 - 1);
        for x in x0..=x1 {
            let jitter = ((x - cx) as f32 * 0.22).sin() * 0.045;
            let is_snow = f < 0.34 + jitter;
            let lit = x >= cx;
            let c = if is_snow {
                if lit { snow_lit } else { snow_shd }
            } else if lit {
                slope_col
            } else {
                slope_shd
            };
            fb.set(x, y, c);
        }
    }
}

/// Slow-turning medieval timber windmills dotted across the Meadow biome.
fn draw_meadow_windmills(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    scroll: f32,
    base_y: i32,
) {
    let step = 185i32;
    let si = scroll.round() as i32;
    let start = si.div_euclid(step) - 1;
    let body = atmo(pal.stone_lit, env, 0.22);
    let shd = atmo(pal.stone_shd, env, 0.22);
    let roof = atmo(Rgb::hex(0x52342c), env, 0.22);
    let sail = atmo(Rgb::hex(0xded5c4), env, 0.20);

    for i in 0..5 {
        let idx = start + i;
        let mx = idx * step - si + 45;
        if mx < -36 || mx > fb.w as i32 + 36 {
            continue;
        }
        let h = 28i32;
        // Tapered stone mill tower
        for dy in 0..h {
            let hw = 4 + (dy * 4) / h;
            fb.rect(mx - hw, base_y - h + dy, hw * 2, 1, body);
            fb.rect(mx - hw, base_y - h + dy, hw / 2 + 1, 1, shd);
        }
        // Conical timber cap
        for dy in 0..7 {
            let hw = 1 + dy;
            fb.rect(mx - hw, base_y - h - 7 + dy, hw * 2, 1, roof);
        }
        // Warm glowing doorway/window at night
        if env.lights_on {
            fb.rect(mx - 1, base_y - 12, 3, 4, pal.flame_core);
            draw_glow_halo(fb, mx, base_y - 10, 12, pal.flame_outer, 0.24);
        }
        // Smoothly rotating 4 timber sails
        let hub_y = base_y - h - 1;
        let ang = env.t * 0.55 + idx as f32 * 1.1;
        for b in 0..4 {
            let a = ang + b as f32 * std::f32::consts::FRAC_PI_2;
            let tx = mx + (a.cos() * 19.0).round() as i32;
            let ty = hub_y + (a.sin() * 19.0).round() as i32;
            fb.line(mx, hub_y, tx, ty, sail, 0.92);
            // Cross-lattice vane
            let px = (-a.sin() * 3.0).round() as i32;
            let py = (a.cos() * 3.0).round() as i32;
            let mid_x = mx + (a.cos() * 12.0).round() as i32;
            let mid_y = hub_y + (a.sin() * 12.0).round() as i32;
            fb.line(mid_x, mid_y, tx + px, ty + py, sail.scale(0.85), 0.72);
        }
    }
}

/// Weathered stone coastal beacon with slowly pulsing volumetric lamp beam.
fn draw_coastal_beacon(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    cx: i32,
    base_y: i32,
) {
    if cx < -60 || cx > fb.w as i32 + 60 {
        return;
    }
    let stone = atmo(pal.stone_lit, env, 0.24);
    let shd = atmo(pal.stone_shd, env, 0.24);
    let roof = atmo(Rgb::hex(0x6e2a28), env, 0.24);

    // Rocky headland bluff
    for dy in 0..24 {
        let w = 22 + dy * 2;
        fb.rect(cx - w / 2, base_y - 4 + dy, w, 1, shd);
    }
    // Tall tapered stone beacon tower
    for dy in 0..42 {
        let hw = 4 + (dy * 3) / 42;
        let col = if (dy / 7) % 2 == 0 { stone } else { shd };
        fb.rect(cx - hw, base_y - 44 + dy, hw * 2, 1, col);
    }
    let lamp_y = base_y - 47;
    fb.rect(cx - 5, lamp_y + 3, 10, 2, shd);
    fb.rect(cx - 3, lamp_y - 1, 6, 4, pal.flame_core);
    fb.rect(cx - 4, lamp_y - 3, 8, 2, roof);
    fb.rect(cx - 2, lamp_y - 5, 4, 2, roof);

    // Sweeping volumetric lighthouse beam!
    let sweep = (env.t * 0.75).sin();
    let beam_str = if env.lights_on { 0.34 } else { 0.14 };
    draw_glow_halo(fb, cx, lamp_y + 1, 20, pal.flame_outer, beam_str * 0.85);
    let dir = if sweep >= 0.0 { 1.0f32 } else { -1.0 };
    let reach = (24.0 + sweep.abs() * 76.0).round() as i32;
    for d in 3..reach {
        let frac = d as f32 / reach as f32;
        let half_h = (1.5 + frac * 11.0).round() as i32;
        let bx = cx + (dir * d as f32).round() as i32;
        let a = (1.0 - frac).powf(1.3) * beam_str * 0.55;
        for dy in -half_h..=half_h {
            let v = 1.0 - (dy.abs() as f32 / (half_h as f32 + 1.0));
            fb.add_blend(bx, lamp_y + 1 + dy, pal.flame_core, a * v);
        }
    }
}

/// Lantern-lit medieval stone citadel & timber rooftops along the Town biome.
fn draw_medieval_townline(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    scroll: f32,
    base_y: i32,
) {
    let step = 42i32;
    let si = scroll.round() as i32;
    let start = si.div_euclid(step) - 2;
    let count = (fb.w as i32 / step) + 6;
    let stone_a = atmo(pal.stone_lit, env, 0.20);
    let stone_b = atmo(pal.stone_shd, env, 0.20);
    let roof_c = atmo(Rgb::hex(0x3a2d38), env, 0.20);

    for i in 0..count {
        let idx = start + i;
        let s = (idx as u32).wrapping_mul(263).wrapping_add(19);
        let bx = idx * step - si;
        let bw = 24 + (hash_u32(s) % 18) as i32;
        let bh = 24 + (hash_u32(s.wrapping_add(1)) % 36) as i32;
        let top = base_y - bh;

        // Masonry wall
        fb.rect(bx, top, bw, bh, stone_b);
        fb.rect(bx + 2, top + 2, bw - 4, bh - 2, stone_a.lerp(stone_b, 0.45));

        // Either crenellated watchtower or pitched timber gable roof
        if hash_u32(s.wrapping_add(2)).is_multiple_of(3) {
            for mx in (bx..bx + bw).step_by(5) {
                fb.rect(mx, top - 4, 3, 4, stone_a);
            }
            // Flickering battlement brazier
            if env.lights_on {
                draw_flicker_flame(
                    fb,
                    bx + bw / 2,
                    top - 5,
                    env.t,
                    s,
                    1,
                    pal.flame_core,
                    pal.flame_outer,
                    0.75,
                );
            }
        } else {
            let rh = (bw / 2).min(15);
            for dy in 0..rh {
                let inset = (dy * (bw / 2)) / rh.max(1);
                fb.rect(bx - 2 + inset, top - dy, (bw + 4 - inset * 2).max(1), 1, roof_c);
            }
        }

        // Warm glowing medieval windows
        if env.lights_on {
            for wy in (top + 6..base_y - 6).step_by(9) {
                for wx in (bx + 4..bx + bw - 5).step_by(7) {
                    let ws = s.wrapping_add((wx as u32).wrapping_mul(11) ^ (wy as u32));
                    if hash01(ws) > 0.35 {
                        fb.rect(wx, wy, 3, 4, pal.flame_core);
                        draw_glow_halo(fb, wx + 1, wy + 2, 7, pal.flame_outer, 0.16);
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Trackbed, Embankment, Passing Station, Iron Truss Bridge & Lantern Posts
// ---------------------------------------------------------------------------

fn draw_railway_embankment(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    scroll: f32,
    rail_y: i32,
    water_y: i32,
) {
    // Mossy stone masonry embankment leading down into the mirror lake
    draw_stone_embankment(fb, env, scroll, rail_y + 1, water_y, pal);

    // Timber cross-ties & gleaming steel rail head
    let si = scroll.round() as i32;
    let sleeper = Rgb::hex(0x3a2c24).mul(env.ambient);
    let rail_hi = Rgb::hex(0xc4d0dc).mul(env.ambient);
    let rail_web = Rgb::hex(0x5b6472).mul(env.ambient);

    let start = si.div_euclid(8) - 1;
    let count = (fb.w as i32 / 8) + 4;
    for i in 0..count {
        let sx = (start + i) * 8 - si;
        fb.rect(sx, rail_y + 1, 4, 2, sleeper);
    }
    fb.rect(0, rail_y, fb.w as i32, 1, rail_hi);
    fb.rect(0, rail_y + 1, fb.w as i32, 1, rail_web);
}

fn draw_trackside_lanterns(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    scroll: f32,
    rail_y: i32,
    lit: bool,
) {
    let step = 128i32;
    let si = (scroll * 0.96).round() as i32;
    let start = si.div_euclid(step) - 1;
    let count = (fb.w as i32 / step) + 4;
    let wire_col = Rgb::hex(0x28303d).mul(env.ambient);

    for i in 0..count {
        let px = (start + i) * step - si;
        draw_lantern_post(fb, env, px, rail_y, 34, lit, pal);
        // Gently sagging telegraph wire to next post
        let nx = px + step;
        for dx in 0..step {
            let x = px + dx;
            if x < 0 || x >= fb.w as i32 {
                continue;
            }
            let u = dx as f32 / step as f32;
            let sag = (4.0 * u * (1.0 - u) * 7.0).round() as i32;
            fb.blend(x, rail_y - 31 + sag, wire_col, 0.45);
        }
        let _ = nx;
    }
}

fn draw_kingdom_station_passing(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    in_seg: f32,
    rail_y: i32,
) {
    if !(11.0..30.0).contains(&in_seg) {
        return;
    }
    let sx = (fb.w as f32 + 40.0 - (in_seg - 11.0) * 32.0).round() as i32;
    if sx < -120 || sx > fb.w as i32 + 40 {
        return;
    }
    let timber = Rgb::hex(0x4a3428).mul(env.ambient);
    let roof = Rgb::hex(0x2c303a).mul(env.ambient);
    let stone = pal.stone_lit.mul(env.ambient);
    let sw = 96i32;

    // Platform & timber shelter canopy
    fb.rect(sx, rail_y - 4, sw, 4, stone);
    for px in [sx + 10, sx + 46, sx + 82] {
        fb.rect(px, rail_y - 30, 3, 26, timber);
    }
    // Pitched overhang roof
    for dy in 0..8 {
        fb.rect(sx - 4 + dy, rail_y - 30 - dy, sw + 8 - dy * 2, 1, roof);
    }
    // Warm hanging lanterns under station eaves
    for lx in [sx + 24, sx + 64] {
        if env.lights_on || env.twilight > 0.2 {
            draw_glow_halo(fb, lx, rail_y - 24, 18, pal.flame_outer, 0.26);
            fb.rect(lx - 1, rail_y - 25, 3, 3, pal.flame_core);
        }
    }
}

fn draw_iron_bridge_back(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    scroll: f32,
    rail_y: i32,
    water_y: i32,
) {
    let steel = Rgb::hex(0x3a4350).mul(env.ambient);
    let steel_hi = Rgb::hex(0x6d798a).mul(env.ambient);
    let pier = Rgb::hex(0x4d525c).mul(env.ambient);
    let si = scroll.round() as i32;

    // Massive stone bridge piers descending into the gorge river
    let p_step = 112i32;
    let p_start = si.div_euclid(p_step) - 1;
    for i in 0..7 {
        let px = (p_start + i) * p_step - si;
        fb.rect(px - 8, rail_y + 4, 16, (water_y - rail_y).max(1), pier);
        fb.rect(px - 9, rail_y + 3, 18, 3, steel_hi);
    }
    // Bridge deck + upper back chord
    fb.rect(0, rail_y, fb.w as i32, 6, steel);
    fb.rect(0, rail_y, fb.w as i32, 1, steel_hi);
    fb.rect(0, rail_y - 44, fb.w as i32, 3, steel.scale(0.85));
}

fn draw_iron_bridge_front(fb: &mut FrameBuf, env: &SceneEnv, scroll: f32, rail_y: i32) {
    let steel = Rgb::hex(0x272d38).mul(env.ambient);
    let hi = Rgb::hex(0x525d6e).mul(env.ambient);
    let si = scroll.round() as i32;
    let span = 44i32;
    let top_y = rail_y - 46;

    fb.rect(0, top_y, fb.w as i32, 3, steel);
    fb.rect(0, top_y, fb.w as i32, 1, hi);
    fb.rect(0, rail_y + 2, fb.w as i32, 4, steel);

    let start = si.div_euclid(span) - 1;
    let count = (fb.w as i32 / span) + 4;
    for i in 0..count {
        let x0 = (start + i) * span - si;
        let mid = x0 + span / 2;
        let x1 = x0 + span;
        fb.rect(x0, top_y, 2, rail_y - top_y + 4, steel);
        fb.line(x0, rail_y + 2, mid, top_y + 2, steel, 0.95);
        fb.line(mid, top_y + 2, x1, rail_y + 2, steel, 0.95);
    }
}

fn draw_viaduct_back(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    x0: i32,
    x1: i32,
    track_y: i32,
    water_y: i32,
) {
    let stone_a = pal.stone_lit.mul(env.ambient);
    let stone_b = pal.stone_shd.mul(env.ambient);
    let moss = pal.moss.mul(env.ambient);
    let span = 56i32;

    // Continuous stone deck parapet
    fb.rect(x0, track_y, x1 - x0, 6, stone_a);
    fb.rect(x0, track_y + 5, x1 - x0, 3, stone_b);

    // Roman-medieval stone viaduct arches plunging into the mirror lake
    let mut ax = x0;
    while ax < x1 {
        let pier_w = 12i32;
        fb.rect(ax, track_y + 6, pier_w, (water_y - track_y - 6).max(1), stone_b);
        fb.rect(ax + 2, track_y + 6, 4, (water_y - track_y - 6).max(1), stone_a.lerp(stone_b, 0.4));
        // Moss patches clinging to ancient stone piers
        fb.rect(ax + 1, track_y + 8, 5, 3, moss);

        // Semicircular stone arch between piers
        let arch_cx = ax + pier_w + (span - pier_w) / 2;
        let arch_r = (span - pier_w) / 2;
        for y in (track_y + 6)..(track_y + 6 + arch_r).min(water_y) {
            let dy = (track_y + 6 + arch_r) - y;
            for x in (ax + pier_w)..(ax + span).min(x1) {
                let dx = x - arch_cx;
                if dx * dx + dy * dy >= arch_r * arch_r {
                    fb.set(x, y, if y < track_y + 10 { stone_a } else { stone_b });
                }
            }
        }
        ax += span;
    }
}

fn draw_viaduct_front(fb: &mut FrameBuf, env: &SceneEnv, x0: i32, x1: i32, track_y: i32) {
    let iron = Rgb::hex(0x2c3442).mul(env.ambient);
    let hi = Rgb::hex(0x637082).mul(env.ambient);
    // Low riveted iron safety handrail in front of viaduct deck (keeps train silhouette crystal clear!)
    fb.rect(x0, track_y - 3, x1 - x0, 1, hi);
    fb.rect(x0, track_y, x1 - x0, 2, iron);
    let mut x = x0;
    while x < x1 {
        fb.rect(x, track_y - 3, 1, 4, iron);
        x += 10;
    }
}

fn draw_viaduct_station(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    track_y: i32,
    water_y: i32,
) {
    let stone_a = pal.stone_lit.mul(env.ambient);
    let stone_b = pal.stone_shd.mul(env.ambient);
    let timber = Rgb::hex(0x463126).mul(env.ambient);
    let roof = Rgb::hex(0x3a252a).mul(env.ambient);
    let grass = pal.grass_lit.mul(env.ambient);

    // Rocky mossy headland foundation down to mirror water
    for y in track_y..water_y {
        let edge = 94 + ((y - track_y) / 3);
        fb.rect(0, y, edge, 1, if (y - track_y) < 4 { grass } else { stone_b });
    }
    fb.rect(0, track_y, 96, 3, stone_a);

    // Quaint stone & timber station house + clock tower
    fb.rect(12, track_y - 26, 56, 26, stone_a);
    fb.rect(12, track_y - 26, 6, 26, stone_b);
    for dy in 0..11 {
        fb.rect(8 + dy, track_y - 26 - dy, 64 - dy * 2, 1, roof);
    }
    // Watch/signal tower on left
    fb.rect(16, track_y - 46, 18, 22, stone_b);
    for dy in 0..10 {
        fb.rect(14 + dy, track_y - 46 - dy, 22 - dy * 2, 1, roof);
    }

    // Glowing station windows & flickering platform lanterns
    let lit = env.lights_on || env.twilight > 0.2;
    for wx in [21, 36, 52] {
        let wy = if wx == 21 { track_y - 40 } else { track_y - 16 };
        let col = if lit { pal.flame_core } else { Rgb::hex(0x3b4d62).mul(env.ambient) };
        fb.rect(wx, wy, 6, 7, col);
        fb.rect(wx - 1, wy - 1, 8, 1, timber);
        if lit {
            draw_glow_halo(fb, wx + 3, wy + 3, 18, pal.flame_outer, 0.28);
        }
    }
    draw_lantern_post(fb, env, 76, track_y, 26, lit, pal);
}

// ---------------------------------------------------------------------------
// Refined Vintage Steam Locomotive + Tender + Two Glowing Carriages (ZERO bounce!)
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn draw_steam_train(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    origin_x: i32,
    rail_y: i32,
    wheel_dist: f32,
    lights_on: bool,
    in_tunnel: bool,
) {
    // Solidly planted on steel rails — ZERO vertical bounce!
    let base_y = rail_y;
    let angle = wheel_dist * 0.24;

    let black = Rgb::hex(0x1b1e26).mul(env.ambient);
    let iron = Rgb::hex(0x363d4a).mul(env.ambient);
    let steel = Rgb::hex(0x9eaaba).mul(env.ambient);
    let crimson = Rgb::hex(0x9e2d30).mul(env.ambient);
    let crimson_dk = Rgb::hex(0x631c20).mul(env.ambient);
    let cream = Rgb::hex(0xe5d8c1).mul(env.ambient);
    let brass = Rgb::hex(0xd6a446).mul(env.ambient);
    let roof_c = Rgb::hex(0x282d38).mul(env.ambient);
    let win_col = if lights_on {
        pal.flame_core
    } else {
        Rgb::hex(0x3a5068).mul(env.ambient)
    };

    // --- 1. Two Red-and-Cream Passenger Carriages ---
    for car in 0..2 {
        let cx = origin_x + car * 78;
        // Undercarriage & spoked bogie wheels
        fb.rect(cx + 3, base_y - 5, 68, 3, black);
        for wx in [cx + 11, cx + 21, cx + 53, cx + 63] {
            draw_wheel(fb, wx, base_y - 2, 3, angle, iron, steel);
        }
        // Lower crimson livery + brass belt + cream window band
        fb.rect(cx + 1, base_y - 12, 72, 7, crimson);
        fb.rect(cx + 1, base_y - 13, 72, 1, brass);
        fb.rect(cx + 1, base_y - 21, 72, 8, cream);
        fb.rect(cx + 1, base_y - 22, 72, 1, crimson_dk);
        // Curved roof + clerestory vents
        fb.rect(cx, base_y - 25, 74, 3, roof_c);
        fb.rect(cx + 4, base_y - 26, 66, 1, roof_c.scale(1.22));
        for vx in [cx + 14, cx + 35, cx + 56] {
            fb.rect(vx, base_y - 28, 5, 2, iron);
        }
        // Gangway coupler bellows
        fb.rect(cx + 73, base_y - 21, 6, 15, black);

        // 5 warm glowing panoramic carriage windows + golden halos (which reflect into the lake!)
        for wi in 0..5 {
            let wx = cx + 6 + wi * 13;
            let wy = base_y - 20;
            if lights_on {
                draw_glow_halo(fb, wx + 4, wy + 3, 14, pal.flame_outer, 0.22);
            }
            fb.rect(wx, wy, 9, 6, win_col);
            fb.rect(wx, wy, 9, 1, brass.scale(0.85));
            // Subtle dark passenger silhouette
            if lights_on && (car + wi) % 2 == 0 {
                fb.rect(wx + 3, wy + 2, 3, 4, Rgb::hex(0x4d3424));
            }
        }
    }

    // Glowing crimson tail lamp on rear of last carriage
    fb.rect(origin_x - 2, base_y - 12, 3, 3, Rgb::hex(0xff3c38));
    if lights_on {
        draw_glow_halo(fb, origin_x - 1, base_y - 11, 10, Rgb::hex(0xff3830), 0.30);
    }

    // --- 2. Coal Tender ---
    let tx = origin_x + 156;
    fb.rect(tx, base_y - 17, 28, 12, black);
    fb.rect(tx, base_y - 11, 28, 2, crimson);
    fb.rect(tx, base_y - 12, 28, 1, brass);
    // Heaped coal pile
    fb.rect(tx + 4, base_y - 20, 20, 3, Rgb::hex(0x14171e).mul(env.ambient));
    fb.rect(tx + 8, base_y - 22, 12, 2, Rgb::hex(0x242833).mul(env.ambient));
    for wx in [tx + 6, tx + 21] {
        draw_wheel(fb, wx, base_y - 2, 3, angle, crimson_dk, steel);
    }
    fb.rect(tx + 27, base_y - 8, 4, 3, black);

    // --- 3. Vintage Steam Locomotive ---
    let lx = origin_x + 186;

    // Engineer's cab
    fb.rect(lx, base_y - 25, 20, 19, black);
    fb.rect(lx + 1, base_y - 14, 18, 6, crimson);
    fb.rect(lx - 1, base_y - 28, 22, 3, roof_c);
    fb.rect(lx + 1, base_y - 29, 18, 1, crimson_dk);
    fb.rect(lx + 5, base_y - 22, 10, 7, win_col);
    if lights_on {
        draw_glow_halo(fb, lx + 10, base_y - 18, 16, pal.flame_outer, 0.25);
        // Flickering orange firebox glow beneath the boiler onto the rails!
        let flick = 0.85 + 0.15 * (env.t * 11.0).sin();
        draw_glow_halo(fb, lx + 12, base_y - 3, 14, Rgb::hex(0xff6b22), 0.32 * flick);
    }

    // Matte-black cylindrical boiler with brass boiler bands
    fb.rect(lx + 20, base_y - 21, 36, 13, black);
    fb.rect(lx + 20, base_y - 20, 36, 2, iron);
    for bx in [lx + 27, lx + 38, lx + 49] {
        fb.rect(bx, base_y - 21, 1, 13, brass);
    }
    // Steam dome & tall flared smokestack
    fb.rect(lx + 29, base_y - 26, 7, 5, black);
    fb.rect(lx + 30, base_y - 27, 5, 1, brass);
    fb.rect(lx + 46, base_y - 31, 5, 10, black);
    fb.rect(lx + 45, base_y - 33, 7, 2, iron);
    // Smokebox front + brass headlamp
    fb.rect(lx + 56, base_y - 20, 3, 11, iron);
    fb.rect(lx + 56, base_y - 23, 4, 4, brass);
    fb.rect(lx + 59, base_y - 22, 2, 2, Rgb::hex(0xfff7d4));

    // Slanted cowcatcher & pilot beam
    fb.rect(lx + 56, base_y - 8, 5, 3, crimson);
    for dy in 0..6 {
        fb.line(lx + 58, base_y - 7 + dy, lx + 64 + dy / 2, base_y - 1, iron, 0.95);
    }

    // Large spoked driving wheels + smooth eccentric coupling rod
    let drive_xs = [lx + 26, lx + 38, lx + 50];
    for wx in drive_xs {
        draw_wheel(fb, wx, base_y - 4, 4, angle, crimson_dk, steel);
    }
    draw_wheel(fb, lx + 59, base_y - 2, 2, angle * 1.6, iron, steel);
    let rod_dx = (angle.cos() * 2.2).round() as i32;
    let rod_dy = (angle.sin() * 2.2).round() as i32;
    fb.line(
        drive_xs[0] + rod_dx,
        base_y - 4 + rod_dy,
        drive_xs[2] + rod_dx,
        base_y - 4 + rod_dy,
        steel,
        0.96,
    );

    // Long warm volumetric headlamp cone cutting forward through the mist!
    let beam_str = if in_tunnel {
        0.52
    } else if lights_on {
        0.34
    } else {
        0.08
    };
    if beam_str > 0.05 {
        let hx = lx + 61;
        let hy = base_y - 21;
        draw_glow_halo(fb, hx, hy, 14, pal.flame_core, beam_str * 0.9);
        let reach = if in_tunnel { 155 } else { 118 };
        for d in 2..reach {
            let f = d as f32 / reach as f32;
            let half_h = (2.0 + f * 20.0).round() as i32;
            let cy = hy + (f * 7.0).round() as i32;
            let a = (1.0 - f).powf(1.4) * beam_str * 0.55;
            for dy in -half_h..=half_h {
                let v = 1.0 - (dy.abs() as f32 / (half_h as f32 + 1.0));
                fb.add_blend(hx + d, cy + dy, pal.flame_core, a * v);
            }
        }
    }

    // Silky drifting steam plume + occasional glowing orange chimney embers!
    let stack_x = lx + 48;
    let stack_y = base_y - 34;
    let smoke_col = Rgb::hex(0xe6ecf4)
        .mul(env.ambient)
        .lerp(env.sky_horizon, 0.35);
    for i in 0..20u32 {
        let life = ((env.t * 0.58 + i as f32 / 20.0).fract()).clamp(0.0, 1.0);
        let px = stack_x - (life * 112.0).round() as i32;
        let py = stack_y
            - (life.powf(0.68) * 32.0).round() as i32
            + ((life * 6.0 + env.t * 1.4).sin() * 2.2).round() as i32;
        let r = (2.0 + life * 7.5).round() as i32;
        let a = (1.0 - life).powf(1.25) * 0.44;
        fb.disc(px, py, r, smoke_col, a);
    }
    if lights_on {
        for i in 0..7u32 {
            let s = i.wrapping_mul(53).wrapping_add(7);
            let life = (env.t * (0.85 + hash01(s) * 0.4) + hash01(s.wrapping_add(1))).fract();
            let ex = stack_x - (life * 86.0).round() as i32;
            let ey = stack_y - (life * 28.0).round() as i32
                + ((life * 10.0 + i as f32).sin() * 3.0).round() as i32;
            fb.add_blend(ex, ey, pal.flame_core.lerp(pal.flame_outer, life), (1.0 - life) * 0.9);
        }
    }
}

fn draw_wheel(
    fb: &mut FrameBuf,
    cx: i32,
    cy: i32,
    r: i32,
    angle: f32,
    hub_col: Rgb,
    rim_col: Rgb,
) {
    let r2 = r * r;
    let inner = (r - 1).max(0) * (r - 1).max(0);
    for dy in -r..=r {
        for dx in -r..=r {
            let d2 = dx * dx + dy * dy;
            if d2 <= r2 {
                fb.set(cx + dx, cy + dy, if d2 >= inner { rim_col } else { hub_col });
            }
        }
    }
    // Rotating spoke highlight
    let sx = cx + (angle.cos() * (r as f32 - 0.6)).round() as i32;
    let sy = cy + (angle.sin() * (r as f32 - 0.6)).round() as i32;
    fb.set(sx, sy, rim_col);
    fb.set(cx, cy, rim_col);
}

// ---------------------------------------------------------------------------
// Seasonal Particles & Mossy Stone Mountain Tunnel Sweep
// ---------------------------------------------------------------------------

fn draw_seasonal_particles(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    season: TrainSeason,
    scroll: f32,
    water_y: i32,
) {
    let col = season.particle_color().mul(env.ambient);
    let w_px = fb.w as f32;
    for i in 0..22u32 {
        let s = i.wrapping_mul(89).wrapping_add(13);
        let px = ((hash01(s) * w_px - scroll * 0.55 - env.t * (8.0 + hash01(s + 1) * 10.0))
            .rem_euclid(w_px))
        .round() as i32;
        let py = ((hash01(s + 2) * (water_y as f32 - 20.0)
            + env.t * (6.0 + hash01(s + 3) * 6.0)
            + (env.t * 2.0 + i as f32).sin() * 4.0)
            .rem_euclid((water_y - 8).max(16) as f32))
        .round() as i32;
        fb.blend(px, py, col, 0.72);
        if i % 3 == 0 {
            fb.blend(px + 1, py, col.scale(0.85), 0.45);
        }
    }
}

fn draw_tunnel_sweep(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    progress: f32,
    scroll: f32,
) {
    let w_px = fb.w as i32;
    let h_px = fb.h as i32;
    let (cover_x0, cover_x1) = if progress < 0.25 {
        let u = progress / 0.25;
        let edge = (w_px as f32 * (1.0 - u)).round() as i32;
        (edge, w_px)
    } else if progress < 0.75 {
        (0, w_px)
    } else {
        let u = (progress - 0.75) / 0.25;
        let edge = (w_px as f32 * (1.0 - u)).round() as i32;
        (0, edge)
    };

    let rock_dk = Rgb::hex(0x0b0d14);
    let rock_mid = Rgb::hex(0x1b202b).mul(env.ambient).lerp(rock_dk, 0.5);
    let stone_arch = pal.stone_shd.mul(env.ambient);

    for y in 0..h_px {
        for x in cover_x0.max(0)..cover_x1.min(w_px) {
            // Keep warm carriage glow visible inside the tunnel interior!
            let existing = fb.get(x, y);
            let luma = existing.0 * 0.3 + existing.1 * 0.58 + existing.2 * 0.12;
            let keep = if y > 138 && y < 224 && luma > 0.42 {
                (luma - 0.35).clamp(0.0, 0.85)
            } else {
                0.0
            };
            let brick = ((x + scroll.round() as i32) / 14 + (y / 8)) % 2 == 0;
            let base = if brick { rock_dk } else { rock_mid };
            fb.set(x, y, base.lerp(existing, keep));
        }
    }

    // Dressed stone portal rim at the sweeping edge
    let portal_edge = if progress < 0.25 {
        Some(cover_x0)
    } else if progress >= 0.75 {
        Some(cover_x1)
    } else {
        None
    };
    if let Some(ex) = portal_edge {
        fb.rect(ex - 4, 0, 8, h_px, stone_arch);
        fb.rect(ex - 2, 0, 3, h_px, pal.stone_lit.mul(env.ambient));
    }
}

fn draw_window_tunnel_darkness(fb: &mut FrameBuf, progress: f32, scroll: f32) {
    let w_px = fb.w as i32;
    let h_px = fb.h as i32;
    let alpha = if progress < 0.22 {
        progress / 0.22
    } else if progress < 0.78 {
        1.0
    } else {
        (1.0 - progress) / 0.22
    };
    let dark = Rgb::hex(0x090b12);
    let lamp_x = w_px - (((scroll * 1.4).round() as i32).rem_euclid(w_px + 120)) + 40;

    for y in 0..h_px {
        for x in 0..w_px {
            fb.blend(x, y, dark, alpha * 0.94);
        }
    }
    if alpha > 0.35 {
        draw_glow_halo(fb, lamp_x, 96, 22, Rgb::hex(0xffb454), alpha * 0.35);
    }
}

// ---------------------------------------------------------------------------
// Cozy Oak-and-Brass Carriage Interior for `weather:train-window` (480×270)
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn draw_window_glass_fx(
    fb: &mut FrameBuf,
    w: &EffectiveWeather,
    env: &SceneEnv,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    tunnel: Option<f32>,
) {
    // Subtle diagonal glass reflection sheen
    for y in y0..y1 {
        let sx = x0 + 62 + (y - y0) / 2;
        for dx in 0..14 {
            fb.add_blend(sx + dx, y, Rgb::hex(0xdceeff), 0.045);
        }
    }

    // Rain droplets streaking down the windowpane
    let rain = w.condition.rain_intensity();
    if rain > 0.05 {
        let drops = (18.0 + rain * 36.0) as u32;
        let col = Rgb::hex(0xd4eaff);
        for i in 0..drops {
            let s = i.wrapping_mul(73).wrapping_add(19);
            let dx = x0 + 6 + (hash_u32(s) % ((x1 - x0 - 12).max(1) as u32)) as i32;
            let speed = 14.0 + hash01(s.wrapping_add(1)) * 22.0;
            let dy = y0
                + ((hash01(s.wrapping_add(2)) * (y1 - y0) as f32 + env.t * speed)
                    .rem_euclid((y1 - y0 - 8).max(1) as f32))
                .round() as i32;
            fb.line(dx, dy, dx - 1, dy + 5, col, 0.55);
            fb.blend(dx - 1, dy + 6, Rgb::hex(0xffffff), 0.72);
        }
    }

    // Delicate winter frost crystals framing window corners when cold/frozen
    if env.frozen || env.snow_cover > 0.45 {
        let frost = Rgb::hex(0xdceeff);
        let amt = if env.frozen { 0.45 } else { env.snow_cover * 0.35 };
        for y in y0..y1 {
            for x in x0..x1 {
                let edge = (x - x0).min(x1 - 1 - x).min(y - y0).min(y1 - 1 - y);
                if edge < 14 {
                    let n = hash01((x as u32).wrapping_mul(37) ^ (y as u32).wrapping_mul(91));
                    if n > edge as f32 / 14.0 {
                        fb.blend(x, y, frost, (1.0 - edge as f32 / 14.0) * amt);
                    }
                }
            }
        }
    }

    // Warm ghost reflection inside glass at night / in tunnels
    if env.lights_on || tunnel.is_some() {
        fb.rect_blend(x0, y0, x1 - x0, y1 - y0, Rgb::hex(0x3a2414), 0.08);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_cabin_interior(
    fb: &mut FrameBuf,
    env: &SceneEnv,
    pal: &KingdomPalette,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    tunnel: Option<f32>,
) {
    let w_px = fb.w as i32;
    let h_px = fb.h as i32;
    let warm_lamp = env.lights_on || tunnel.is_some() || env.twilight > 0.2;
    let tint = if warm_lamp {
        Rgb::hex(0xe8c49a).lerp(Rgb::hex(0xffffff), env.daylight * 0.45)
    } else {
        Rgb::hex(0xdde4ec).mul(env.ambient).lerp(Rgb::hex(0xffffff), 0.25)
    };

    let wood = Rgb::hex(0x523424).mul(tint);
    let wood_dk = Rgb::hex(0x301d14).mul(tint);
    let wood_hi = Rgb::hex(0x754b34).mul(tint);
    let brass = Rgb::hex(0xd6a648).mul(tint);
    let curtain = Rgb::hex(0x6e282d).mul(tint);
    let curtain_shd = Rgb::hex(0x47181d).mul(tint);
    let seat_a = Rgb::hex(0x2d4842).mul(tint);
    let seat_b = Rgb::hex(0x1d312d).mul(tint);

    // Rich oak paneling surrounding the window aperture
    fb.rect(0, 0, w_px, y0, wood);
    fb.rect(0, y0, x0, h_px - y0, wood);
    fb.rect(x1, y0, w_px - x1, h_px - y0, wood);
    fb.rect(x0, y1, x1 - x0, h_px - y1, wood_dk);

    // Vertical tongue-and-groove wood plank seams
    for x in (6..w_px).step_by(12) {
        if x < x0 || x >= x1 {
            fb.rect(x, 0, 1, h_px, wood_dk);
        } else {
            fb.rect(x, 0, 1, y0, wood_dk);
            fb.rect(x, y1, 1, h_px - y1, wood_dk.scale(0.85));
        }
    }

    // Window oak casing & central brass mullion bar
    fb.rect(x0 - 4, y0 - 4, (x1 - x0) + 8, 4, wood_hi);
    fb.rect(x0 - 4, y1, (x1 - x0) + 8, 5, wood_hi);
    fb.rect(x0 - 4, y0, 4, y1 - y0, wood_dk);
    fb.rect(x1, y0, 4, y1 - y0, wood_dk);
    // Brass luggage rail above window
    fb.rect(24, 9, w_px - 48, 3, brass);
    fb.rect(24, 12, w_px - 48, 1, wood_dk);

    // Gently gathered velvet curtains on both window edges
    for side in [0, 1] {
        for y in y0..y1 {
            let t = (y - y0) as f32 / (y1 - y0) as f32;
            let gather = (1.0 - (t * std::f32::consts::PI).sin() * 0.42) * 20.0;
            let sway = ((env.t * 1.1 + t * 2.5).sin() * 0.7).round() as i32;
            let cw = (gather.round() as i32 + sway).max(8);
            let cx = if side == 0 { x0 } else { x1 - cw };
            fb.rect(cx, y, cw, 1, curtain);
            fb.rect(if side == 0 { cx + cw - 3 } else { cx }, y, 2, 1, curtain_shd);
        }
    }

    // Cozy tufted carriage seats on left & right foreground
    fb.rect(0, 190, 92, h_px - 190, seat_a);
    fb.rect(86, 194, 8, h_px - 194, seat_b);
    fb.rect(4, 190, 82, 5, Rgb::hex(0xdcd4c4).mul(tint));

    fb.rect(w_px - 92, 190, 92, h_px - 190, seat_a);
    fb.rect(w_px - 94, 194, 8, h_px - 194, seat_b);
    fb.rect(w_px - 86, 190, 82, 5, Rgb::hex(0xdcd4c4).mul(tint));

    // Oak window table with steaming porcelain tea mug & glowing tangerines
    let tbl_y = 204i32;
    fb.rect(144, tbl_y, 192, 12, wood_hi);
    fb.rect(144, tbl_y + 12, 192, 4, wood);
    fb.rect(158, tbl_y + 16, 164, h_px - (tbl_y + 16), wood_dk);

    // Porcelain teacup + saucer + curling warm steam wisps
    let cup_x = 204i32;
    let cup_y = tbl_y - 11;
    fb.rect(cup_x - 3, tbl_y - 1, 20, 2, Rgb::hex(0xd8d2c6).mul(tint));
    fb.rect(cup_x, cup_y, 14, 10, Rgb::hex(0xf0eadc).mul(tint));
    fb.rect(cup_x + 14, cup_y + 2, 3, 5, Rgb::hex(0xd8d2c6).mul(tint));
    fb.rect(cup_x + 2, cup_y + 1, 10, 2, Rgb::hex(0x9a5828).mul(tint));
    for i in 0..8u32 {
        let life = (env.t * 0.45 + i as f32 / 8.0).fract();
        let sx = cup_x + 7 + ((life * 6.0 + env.t * 1.4).sin() * 3.0).round() as i32;
        let sy = cup_y - 2 - (life * 22.0).round() as i32;
        fb.blend(sx, sy, Rgb::hex(0xf5f5f5), (1.0 - life) * 0.36);
    }

    // Two bright tangerines with tiny green leaves
    for (ox, oy) in [(272, tbl_y - 5), (288, tbl_y - 4)] {
        fb.disc(ox, oy, 5, Rgb::hex(0xe87b24).mul(tint), 1.0);
        fb.disc(ox - 1, oy - 2, 2, Rgb::hex(0xffa947).mul(tint), 0.9);
        fb.rect(ox, oy - 6, 3, 2, Rgb::hex(0x3b6e34).mul(tint));
    }

    // Warm brass wall sconce lantern on left pillar casting soft Kingdom glow!
    let sx = 22i32;
    let sy = 96i32;
    fb.rect(sx - 3, sy - 6, 6, 12, brass);
    if warm_lamp {
        let flick = 0.90 + 0.10 * (env.t * 6.5).sin();
        draw_glow_halo(fb, sx, sy, 48, pal.flame_outer, 0.24 * flick);
        draw_glow_halo(fb, sx, sy, 18, pal.flame_core, 0.38 * flick);
        fb.rect(sx - 2, sy - 3, 4, 6, pal.flame_core);
    } else {
        fb.rect(sx - 2, sy - 3, 4, 6, Rgb::hex(0x9cb4c4));
    }
}
