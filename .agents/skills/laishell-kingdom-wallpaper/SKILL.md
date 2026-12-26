---
name: laishell-kingdom-wallpaper
description: Design and implement live procedural pixel-art weather wallpapers in LaiShell following the Kingdom Two Crowns visual style (`480 × 270`, atmospheric layered forests, drifting mist, volumetric glow, full-width mirror-water reflection, smooth 30 FPS motion). Covers `src/system/kingdom_art.rs` primitives, composition & lighting rules, integer-safe smoothness guidelines, and wiring new scenes into `WeatherSceneId`, `weather_popover.rs`, and `modules/wallpaper.rs`. Use whenever creating, restyling, or polishing a live pixel-art wallpaper scene in LaiShell.
---

# Creating a *Kingdom Two Crowns*-Style Live Wallpaper in LaiShell

Every modern live wallpaper in LaiShell renders procedurally into a crisp **`480 × 270`** RGBA8 pixel buffer (`16:9`, exact `4×4` scaling on 1080p and `8×8` on 4K) at **~30 FPS**, displayed with `ScalingFilter::Nearest` on `WallCanvas` and driven in real time by Open-Meteo weather, sun/moon astronomy, and calendar seasons.

---

## 1. Visual Grammar (*Kingdom Two Crowns* Aesthetic)

To keep every wallpaper cohesive and unmistakably *Kingdom Two Crowns*, always respect these six visual pillars:

1. **Generous Mirror-Water Shoreline (`~28–32%` of height)**
   - Keep `water_y` around **`186..=196`** (`DEFAULT_WATER_Y = 194`, leaving `76px` of calm mirror lake).
   - Render the **entire** sky, mountains, forests, structures, glowing lanterns/braziers, flames, and sparks *above* `water_y` FIRST, then call `draw_kingdom_water(fb, w, env, &pal, water_y, scroll_x)` so every spire, torch, window, and moon reflects into the rippling water automatically!
   - Call `draw_kingdom_weather_fx(fb, w, env, water_y, scroll_x)` **after** `draw_kingdom_water` so rain streaks fall across the lake and create expanding oval splash ripples on the water surface.

2. **Deep Multi-Plane Atmospheric Perspective**
   - Layer strictly back-to-front, pushing distant silhouettes toward `env.sky_horizon` with `atmo(col, env, haze)`:
     - Sky (`draw_kingdom_sky`) → rim-lit clouds (`draw_kingdom_clouds`) → diagonal volumetric shafts (`draw_god_rays`) → distant birds (`draw_distant_birds`)
     - Distant misty mountain ridges (`haze = 0.50..0.65`)
     - Low translucent mist ribbon (`draw_mist_band`, `alpha = 0.22..0.32`)
     - Far jagged Nordic conifer ridge (`draw_conifer_ridge`, `haze = 0.30..0.42`)
     - Midground mist ribbon (`draw_mist_band`, `alpha = 0.18..0.28`)
     - Midground forest / architectural silhouette (`haze = 0.12..0.24`)
     - Hero landmark architecture / props / animated living elements (`haze = 0.0..0.06`, full ambient lighting)
     - Foreground mossy embankment (`draw_stone_embankment`) & gently swaying reeds (`draw_shoreline_reeds`)
     - Full-width mirror lake (`draw_kingdom_water`) → Weather overlay (`draw_kingdom_weather_fx`)

3. **Moody, Painterly Palettes (Never Flat Neon)**
   - Start from a `KingdomPalette` preset (`heartland()`, `shogun()`, `deadlands()`, `norse()`, `olympus()`, `autumn()`) and always apply `.with_snow(env.snow_cover)` so freezing/snowy weather transforms the scene naturally.
   - Multiply world colors by `env.ambient` (never draw unlit bright RGB surfaces at night — reserve high brightness strictly for emissive light sources!).

4. **Warm-vs-Cool Dramatic Lighting & Additive Glow**
   - Contrast cool slate/indigo/teal shadows with warm amber-gold (or spectral cyan/violet) light pools using `draw_glow_halo` and `draw_flicker_flame`.
   - When `env.lights_on || env.twilight > 0.22`, illuminate windows, lanterns, braziers, torches, campfires, and runes. Even during bright daylight, keep subtle warm embers or banners/sails/waterwheels alive!

5. **Crisp Pixel Craft & Organic Silhouettes**
   - Use 1–2 px highlights on sunlit/moonlit roof ridges, stone bevels, timber beams, and water edges.
   - Break flat rectangles with crenellations, masonry joints, moss patches, dangling vines, broken bricks, weathered planks, and irregular foliage edges (`hash01`).
   - Add **2–4 subtle continuous ambient animations** per scene: flickering flames + rising embers, waving banners/flags, drifting chimney smoke, gently bobbing boats, rotating mill sails/waterwheels, circling distant birds/bats, pulsing runes, or swaying hanging lanterns.

6. **Live Weather & Day/Night Reactivity (Mandatory Tests)**
   - Every scene MUST pass `weather_scene::tests::renders_all_scenes_and_reacts_to_day_night_and_freeze`:
     - Clear day average luminance must exceed clear night by **`> 15.0`**.
     - Frozen (`temp_c = -8.0`, `env.frozen == true`) must visibly differ from mild day (`temp_c = 18.0`) — `.with_snow(env.snow_cover)` + `draw_kingdom_water` ice glaze guarantees this, and adding frost/icicles/snowdrifts on roofs makes it even richer!

---

## 2. Smoothness & Integer-Safety Rules (Zero Crashes, Zero Jitter)

- **NO vertical camera/object bounce**: Never shift ground structures, trains, or cameras vertically by `±1 px` on a fast periodic tick. Keep structures firmly grounded; only gentle slow bobbing (`sin(t * 1.1) * 0.8` rounded) belongs on floating boats/buoys.
- **Always `.round() as i32`** for moving coordinates — never truncate `as i32`, which creates asymmetric step pacing around 0 and jerky motion.
- **Always `rem_euclid`** for scrolling or looping ranges so coordinates stay smooth across `t = 0.0` and large `t = 86_400.0`.
- **Wrap landmarks completely off-screen**: Add `±margin` larger than the landmark's half-width to the wrap modulus so nothing ever pops into view mid-screen.
- **Debug-mode overflow safety**: Every procedural hash/seed expression MUST use `.wrapping_mul(...)` and `.wrapping_add(...)` on `u32` (never bare `idx as u32 * 13`, which panics with `SIGABRT` in debug builds when `idx < 0`!).
- **Stay fast (< 3 ms per frame)**: Avoid `powf`/`sin` inside full-screen nested `x × y` pixel loops when a per-row or per-column calculation suffices.

---

## 3. Shared Engine Reference (`src/system/kingdom_art.rs`)

Available building blocks:
- `KINGDOM_W` (`480`), `KINGDOM_H` (`270`), `DEFAULT_WATER_Y` (`194`)
- `KingdomPalette::{heartland, shogun, deadlands, norse, olympus, autumn}` + `.with_snow(env.snow_cover)`
- `atmo(col, env, haze)`
- `draw_kingdom_sky(fb, w, env, &pal, water_y, aurora_boost)`
- `draw_kingdom_clouds(fb, env, scroll_x, max_y, extra_density)`
- `draw_god_rays(fb, env, ground_y, intensity)`
- `draw_distant_birds(fb, env, base_y, count, speed)`
- `draw_misty_mountains(fb, env, scroll_x, base_y, amp, seed, base_col, haze)`
- `draw_conifer_ridge(fb, env, scroll_x, base_y, min_h, max_h, step, seed, base_col, haze, snow_cover)`
- `draw_woodland_trees(fb, env, scroll_x, ground_y, step, seed, trunk, leaf_a, leaf_b, accent, haze)`
- `draw_mist_band(fb, env, y_center, half_h, scroll_x, alpha, tint)`
- `draw_glow_halo(fb, cx, cy, radius, color, intensity)`
- `draw_flicker_flame(fb, cx, cy, t, seed, scale, core, outer, glow_boost)`
- `draw_lantern_post(fb, env, x, ground_y, height, lit, &pal)`
- `draw_stone_embankment(fb, env, scroll_x, top_y, water_y, &pal)`
- `draw_shoreline_reeds(fb, env, scroll_x, water_y, seed, col)`
- `draw_kingdom_water(fb, w, env, &pal, water_y, scroll_x)`
- `draw_kingdom_weather_fx(fb, w, env, water_y, scroll_x)`

Low-level pixel primitives in `crate::system::weather_scene`:
- `FrameBuf::{set, get, blend, add_blend, rect, rect_blend, disc, line}`
- `Rgb::{hex, lerp, scale, mul}`, `BAYER4`, `hash_u32`, `hash01`, `SceneEnv`

---

## 4. Checklist for Adding a Brand-New Scene

1. **Create scene module**: `src/system/kingdom_scenes/<slug>.rs` exposing:
   ```rust
   pub(crate) fn render(fb: &mut FrameBuf, w: &EffectiveWeather, env: &SceneEnv)
   ```
   and export `pub(crate) mod <slug>;` in `src/system/kingdom_scenes/mod.rs`.
2. **Register in `src/system/weather_scene.rs`**:
   - Add variant to `WeatherSceneId` and `WeatherSceneId::ALL`.
   - Add arms to `id()` (`"weather:<slug>"`), `slug()`, `name()`, `subtitle()`, `parse()`.
   - `dimensions()` already returns `(KINGDOM_W, KINGDOM_H)` for every non-legacy scene.
   - Dispatch to `kingdom_scenes::<slug>::render(&mut fb, w, &env)` inside `render_frame()`.
   - Add a `WeatherSceneId::parse` assertion in `weather_scene::tests`.
3. **Add UI labels & icon**:
   - Short pill label in `src/ui/weather_popover.rs` (`WeatherSceneId::ALL` match).
   - Nerd Font icon in `src/modules/wallpaper.rs` (`scene_icon`).
4. **Verify**:
   ```bash
   direnv exec . cargo clippy --all-targets
   direnv exec . cargo test weather_scene
   ```
   Confirm zero warnings, zero debug-mode overflows across `t = 0.0` / `86_400.0` / all weather conditions, clear day/night contrast, and crisp frozen transformation.
