use crate::config::{expand_tilde, home_dir, AnimationMode, RuntimeState, WallpaperConfig};
use crate::system::spawn_detached;
use crate::system::stats::is_on_ac_power;
use crate::system::weather;
use crate::system::weather_scene::{self, WeatherSceneId};
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp"];
const VIDEO_EXTS: &[&str] = &["mp4", "webm", "mkv", "mov", "gif"];

#[derive(Debug, Clone)]
pub struct WallpaperEntry {
    /// Stable identifier (e.g. `LaiOS/Cat Waterfall`, relative path, or `weather:fjord`).
    pub id: String,
    pub name: String,
    pub pack: String,
    pub static_path: Option<PathBuf>,
    pub video_path: Option<PathBuf>,
    /// Built-in live pixel-art weather scene, rendered directly by `wallfade`.
    pub weather_scene: Option<WeatherSceneId>,
}

impl WallpaperEntry {
    pub fn has_animation(&self) -> bool {
        self.video_path.is_some() || self.weather_scene.is_some()
    }

    pub fn is_weather_scene(&self) -> bool {
        self.weather_scene.is_some()
    }

    pub fn preview_path(&self) -> Option<&PathBuf> {
        self.static_path.as_ref()
    }
}

/// Builds a [`WallpaperEntry`] for a built-in live pixel-art weather scene.
pub fn weather_scene_entry(scene: WeatherSceneId, cfg: &WallpaperConfig) -> WallpaperEntry {
    let preview = scene.preview_png_path();
    let static_path = if preview.is_file() {
        Some(preview)
    } else {
        let eff = weather::effective_weather(&cfg.weather);
        weather_scene::write_preview_png(scene, &eff)
    };
    WallpaperEntry {
        id: scene.id().to_string(),
        name: scene.name().to_string(),
        pack: "Live Weather".to_string(),
        static_path,
        video_path: None,
        weather_scene: Some(scene),
    }
}

/// Scans all configured wallpaper directories, supporting:
/// 1. Built-in live pixel-art weather scenes (`weather:fjord`, `weather:harbor`, `weather:tarn`)
/// 2. Pack folders: `<root>/<pack>/<name>/wallpaper.{png,jpg,webp}` (+ optional `wallpaper.{mp4,webm}`)
/// 3. Flat/nested media files: `<root>/**/*.(png|jpg|jpeg|webp|mp4|webm)`
pub fn discover_wallpapers(cfg: &WallpaperConfig) -> Vec<WallpaperEntry> {
    let mut entries: BTreeMap<String, WallpaperEntry> = BTreeMap::new();

    for raw_dir in &cfg.directories {
        let root = expand_tilde(raw_dir);
        if !root.is_dir() {
            continue;
        }
        scan_directory(&root, &root, &mut entries);
    }

    let mut result = Vec::with_capacity(entries.len() + WeatherSceneId::ALL.len());
    if cfg.weather.enabled {
        for &scene in WeatherSceneId::ALL {
            result.push(weather_scene_entry(scene, cfg));
        }
    }
    result.extend(entries.into_values());
    result
}

fn scan_directory(root: &Path, dir: &Path, out: &mut BTreeMap<String, WallpaperEntry>) {
    let Ok(read_dir) = fs::read_dir(dir) else {
        return;
    };

    // Detect if this directory itself is a wallpaper pack folder (`wallpaper.<ext>`).
    let mut pack_static: Option<PathBuf> = None;
    let mut pack_video: Option<PathBuf> = None;
    let mut subdirs = Vec::new();
    let mut loose_files = Vec::new();

    for entry in read_dir.flatten() {
        let path = entry.path();
        if path.is_dir() {
            subdirs.push(path);
        } else if path.is_file() {
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_lowercase();
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_lowercase();

            if stem == "wallpaper" && IMAGE_EXTS.contains(&ext.as_str()) {
                pack_static = Some(path);
            } else if stem == "wallpaper" && VIDEO_EXTS.contains(&ext.as_str()) {
                pack_video = Some(path);
            } else if IMAGE_EXTS.contains(&ext.as_str()) || VIDEO_EXTS.contains(&ext.as_str()) {
                loose_files.push(path);
            }
        }
    }

    if pack_static.is_some() || pack_video.is_some() {
        let rel = dir.strip_prefix(root).unwrap_or(dir);
        let id = rel.to_string_lossy().to_string();
        let name = dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Wallpaper")
            .to_string();
        let pack = rel
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("Default")
            .to_string();

        out.insert(
            id.clone(),
            WallpaperEntry {
                id,
                name,
                pack,
                static_path: pack_static,
                video_path: pack_video,
                weather_scene: None,
            },
        );
        return;
    }

    // Group loose files sharing the same stem (e.g. `city.png` + `city.mp4` become one entry!)
    let mut by_stem: BTreeMap<String, (Option<PathBuf>, Option<PathBuf>, String)> = BTreeMap::new();
    for file in loose_files {
        let stem = file
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("wallpaper")
            .to_string();
        let ext = file
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();
        let rel_parent = dir.strip_prefix(root).unwrap_or(Path::new(""));
        let pack = rel_parent
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Wallpapers")
            .to_string();
        let id = if rel_parent.as_os_str().is_empty() {
            stem.clone()
        } else {
            format!("{}/{stem}", rel_parent.to_string_lossy())
        };

        let slot = by_stem.entry(id).or_insert((None, None, pack));
        if IMAGE_EXTS.contains(&ext.as_str()) {
            slot.0 = Some(file);
        } else if VIDEO_EXTS.contains(&ext.as_str()) {
            slot.1 = Some(file);
        }
    }

    for (id, (static_path, video_path, pack)) in by_stem {
        let name = id.rsplit('/').next().unwrap_or(&id).to_string();
        out.insert(
            id.clone(),
            WallpaperEntry {
                id,
                name,
                pack,
                static_path,
                video_path,
                weather_scene: None,
            },
        );
    }

    for sub in subdirs {
        scan_directory(root, &sub, out);
    }
}

pub fn effective_animation_mode(cfg: &WallpaperConfig, state: &RuntimeState) -> AnimationMode {
    state.animation_mode.unwrap_or(cfg.animation_mode)
}

pub fn should_use_animation(cfg: &WallpaperConfig, state: &RuntimeState) -> bool {
    match effective_animation_mode(cfg, state) {
        AnimationMode::Always => true,
        AnimationMode::Never => false,
        AnimationMode::Auto => {
            !crate::system::power::is_power_saving()
                && is_on_ac_power(cfg.ac_power_supply.as_deref())
        }
    }
}

/// What a wallpaper entry is shown with.
enum Backend {
    Static(PathBuf),
    Video(PathBuf),
}

/// How long rapid fire runs, how often it switches, and the longest transition it plays so
/// each one finishes before the next starts.
const RAPID_FIRE_FOR: Duration = Duration::from_secs(5);
const RAPID_FIRE_STEP: Duration = Duration::from_millis(900);
const RAPID_FIRE_TRANSITION: Duration = Duration::from_millis(650);

thread_local! {
    /// Bumped by every rapid-fire run and every regular wallpaper change, which cancels a run.
    static RAPID_FIRE_RUN: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Rapid fire: flicks through random wallpapers for five seconds with quick transitions, then
/// settles on the last one (applied like any other, so it's saved and can play animated).
/// Needs the daemon, which draws the transitions; any other wallpaper change cancels it.
pub fn rapid_fire(cfg: &WallpaperConfig) -> Result<String, String> {
    use crate::ui::wallfade;

    if !wallfade::available() {
        return Err("Rapid fire needs the laishell daemon".to_string());
    }
    let active = RuntimeState::load().active_wallpaper;
    let mut list: Vec<WallpaperEntry> = discover_wallpapers(cfg)
        .into_iter()
        .filter(|w| w.static_path.is_some() && Some(&w.id) != active.as_ref())
        .collect();
    if list.is_empty() {
        return Err("Rapid fire needs at least two still wallpapers".to_string());
    }
    shuffle(&mut list);
    let steps = (RAPID_FIRE_FOR.as_millis() / RAPID_FIRE_STEP.as_millis()) as usize + 1;
    list.truncate(steps);
    let count = list.len();

    let run = RAPID_FIRE_RUN.with(|r| {
        r.set(r.get() + 1);
        r.get()
    });
    wallfade::supersede();
    let cfg = cfg.clone();
    let mut queue = list.into_iter().enumerate();
    let mut step = move || -> gtk4::glib::ControlFlow {
        if RAPID_FIRE_RUN.with(|r| r.get()) != run {
            return gtk4::glib::ControlFlow::Break;
        }
        let Some((i, entry)) = queue.next() else {
            return gtk4::glib::ControlFlow::Break;
        };
        if i + 1 == count {
            // Land on the last one for real: saved, colours generated, video if wanted.
            let mut state = RuntimeState::load();
            if let Err(e) = apply_entry(&entry, &cfg, &mut state) {
                eprintln!("laishell: rapid fire: {e}");
            }
            return gtk4::glib::ControlFlow::Break;
        }
        let Some(still) = entry.static_path.as_deref() else {
            return gtk4::glib::ControlFlow::Continue;
        };
        // The first picture also stops a video wallpaper, which would hide the show.
        let after: wallfade::Swap = if i == 0 {
            Box::new(|| {
                kill_wallpaper_daemons();
                Ok(())
            })
        } else {
            Box::new(|| Ok(()))
        };
        let _ = wallfade::show(
            still,
            &cfg.hyprpaper_fit_mode,
            &cfg.transition,
            Some(RAPID_FIRE_TRANSITION),
            after,
        );
        gtk4::glib::ControlFlow::Continue
    };
    if step() == gtk4::glib::ControlFlow::Continue {
        gtk4::glib::timeout_add_local(RAPID_FIRE_STEP, step);
    }
    Ok(format!("Rapid fire · {count} wallpapers"))
}

/// Fisher–Yates with a clock-seeded xorshift; only variety matters.
fn shuffle<T>(items: &mut [T]) {
    let mut x = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x2545_F491_4F6C_DD1D)
        | 1;
    for i in (1..items.len()).rev() {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        items.swap(i, (x % (i as u64 + 1)) as usize);
    }
}

/// Applies the given wallpaper entry manually.
///
/// Inside the daemon still images and live pixel-art weather scenes are drawn by the shell itself
/// (`ui::wallfade`) so changes animate, and videos play through `mpvpaper` above that surface.
/// Elsewhere (CLI, tests) `hyprpaper` or `mpvpaper` is started directly. Cancels a running rapid
/// fire and pauses weather auto-switch so a manual pick isn't immediately overridden.
pub fn apply_wallpaper(
    entry: &WallpaperEntry,
    cfg: &WallpaperConfig,
    state: &mut RuntimeState,
) -> Result<String, String> {
    RAPID_FIRE_RUN.with(|r| r.set(r.get() + 1));
    if weather::effective_auto_switch(&cfg.weather, state) {
        state.weather_auto_switch = Some(false);
    }
    apply_entry(entry, cfg, state)
}

/// Applies a built-in live pixel-art weather scene (`weather:fjord`, `weather:harbor`, `weather:tarn`).
pub fn apply_weather_scene(
    scene: WeatherSceneId,
    cfg: &WallpaperConfig,
    state: &mut RuntimeState,
) -> Result<String, String> {
    let entry = weather_scene_entry(scene, cfg);
    apply_wallpaper(&entry, cfg, state)
}

/// Evaluates `wallpaper.weather.rules` (and weather folder convention) for the current weather
/// and transitions to the matched wallpaper if it differs from the currently active one.
/// Returns `Ok(Some(msg))` when a wallpaper change happened, `Ok(None)` when unchanged or no rule
/// matched.
pub fn apply_weather_auto_switch(
    cfg: &WallpaperConfig,
    state: &mut RuntimeState,
) -> Result<Option<String>, String> {
    if !cfg.weather.enabled || !weather::effective_auto_switch(&cfg.weather, state) {
        return Ok(None);
    }
    let eff = weather::effective_weather(&cfg.weather);
    let library = discover_wallpapers(cfg);
    let Some((target_id, matched)) = weather::resolve_auto_switch_target(
        &cfg.weather,
        &eff,
        &library,
        state.active_wallpaper.as_deref(),
    ) else {
        return Ok(None);
    };
    if state.active_wallpaper.as_deref() == Some(target_id.as_str()) {
        // Still refresh live weather scene if one is active.
        crate::ui::wallfade::refresh_live_weather_now(Some(&cfg.weather));
        return Ok(None);
    }
    let Some(entry) = library.into_iter().find(|w| w.id == target_id) else {
        return Ok(None);
    };
    RAPID_FIRE_RUN.with(|r| r.set(r.get() + 1));
    let msg = apply_entry(&entry, cfg, state)?;
    Ok(Some(format!("{msg} ({matched})")))
}

/// Enables or disables weather-driven automatic wallpaper switching and persists the choice.
pub fn set_weather_auto_switch(
    enabled: bool,
    cfg: &WallpaperConfig,
    state: &mut RuntimeState,
) -> Result<String, String> {
    state.weather_auto_switch = Some(enabled);
    let _ = state.save();
    if enabled {
        if let Some(applied) = apply_weather_auto_switch(cfg, state)? {
            return Ok(format!("Weather auto-switch on · {applied}"));
        }
        Ok("Weather auto-switch enabled (add rules in wallpaper.weather.rules or condition folders)"
            .to_string())
    } else {
        Ok("Weather auto-switch paused".to_string())
    }
}

fn apply_entry(
    entry: &WallpaperEntry,
    cfg: &WallpaperConfig,
    state: &mut RuntimeState,
) -> Result<String, String> {
    use crate::ui::wallfade;

    let want_animated = should_use_animation(cfg, state);
    let fit_mode = cfg.hyprpaper_fit_mode.clone();

    if let Some(scene) = entry.weather_scene {
        let eff = weather::effective_weather(&cfg.weather);
        let mode_label = if want_animated { "Live" } else { "Static" };
        let msg = format!("{mode_label} weather scene: {}", scene.name());

        if wallfade::available() {
            let swap: wallfade::Swap = Box::new(|| {
                kill_wallpaper_daemons();
                Ok(())
            });
            let _ = wallfade::show_live_weather(
                scene,
                &fit_mode,
                &cfg.transition,
                want_animated,
                &cfg.weather,
                swap,
            );
            // Render fresh preview PNG + pywal colors off the UI thread so transition stays smooth.
            let fit_bg = fit_mode.clone();
            let eff_bg = eff.clone();
            std::thread::spawn(move || {
                if let Some(png) = weather_scene::write_preview_png(scene, &eff_bg) {
                    let _ = write_hyprpaper_conf(&png, &fit_bg);
                    let preview_entry = WallpaperEntry {
                        id: scene.id().to_string(),
                        name: scene.name().to_string(),
                        pack: "Live Weather".to_string(),
                        static_path: Some(png),
                        video_path: None,
                        weather_scene: Some(scene),
                    };
                    crate::system::wallcolors::generate_for_entry(&preview_entry);
                }
            });
        } else {
            let png = weather_scene::write_preview_png(scene, &eff)
                .ok_or_else(|| format!("Failed to render weather scene {}", scene.name()))?;
            start_hyprpaper(&png, &fit_mode)?;
            let preview_entry = WallpaperEntry {
                id: scene.id().to_string(),
                name: scene.name().to_string(),
                pack: "Live Weather".to_string(),
                static_path: Some(png),
                video_path: None,
                weather_scene: Some(scene),
            };
            crate::system::wallcolors::generate_for_entry(&preview_entry);
        }

        state.active_wallpaper = Some(entry.id.clone());
        let _ = state.save();
        return Ok(msg);
    }

    let (backend, msg) = match (&entry.static_path, &entry.video_path) {
        (_, Some(video)) if want_animated => (
            Backend::Video(video.clone()),
            format!("Animated wallpaper: {}", entry.name),
        ),
        (Some(img), _) => (
            Backend::Static(img.clone()),
            format!("Static wallpaper: {}", entry.name),
        ),
        (None, Some(video)) => (
            Backend::Video(video.clone()),
            format!("Animated wallpaper (video-only): {}", entry.name),
        ),
        (None, None) => return Err("Wallpaper entry has no valid image or video file".to_string()),
    };

    if let Some(img) = &entry.static_path {
        // Kept current so a plain `hyprpaper` (e.g. before the shell starts) shows the same image.
        let _ = write_hyprpaper_conf(img, &fit_mode);
    }

    if wallfade::available() {
        wallfade::supersede();
        let static_img = match &backend {
            Backend::Static(img) => Some(img.clone()),
            Backend::Video(_) => None,
        };
        let swap: wallfade::Swap = match backend {
            // The shell draws it; just stop any daemon still covering it.
            Backend::Static(_) => Box::new(|| {
                kill_wallpaper_daemons();
                Ok(())
            }),
            Backend::Video(video) => {
                let options = cfg.mpvpaper_options.clone();
                Box::new(move || start_mpvpaper(&video, &options))
            }
        };
        // For videos the still fades in first, so the video starts over a matching picture.
        let shown = match entry.static_path.as_deref() {
            Some(still) => wallfade::show(still, &fit_mode, &cfg.transition, None, swap),
            None => Err(swap),
        };
        if let Err(swap) = shown {
            match static_img {
                // GTK can't read it: let hyprpaper try.
                Some(img) => {
                    wallfade::run_detached(Box::new(move || start_hyprpaper(&img, &fit_mode)))
                }
                None => wallfade::run_detached(swap),
            }
        }
    } else {
        match backend {
            Backend::Static(img) => start_hyprpaper(&img, &fit_mode)?,
            Backend::Video(video) => start_mpvpaper(&video, &cfg.mpvpaper_options)?,
        }
    }

    state.active_wallpaper = Some(entry.id.clone());
    if gtk4::is_initialized_main_thread() {
        // Decoding the wallpaper for its colours would stall the crossfade; the daemon's file
        // monitor picks the result up whenever it lands.
        let entry = entry.clone();
        std::thread::spawn(move || crate::system::wallcolors::generate_for_entry(&entry));
    } else {
        crate::system::wallcolors::generate_for_entry(entry);
    }
    let _ = state.save();
    Ok(msg)
}

pub fn apply_random(cfg: &WallpaperConfig, state: &mut RuntimeState) -> Result<String, String> {
    let list = discover_wallpapers(cfg);
    if list.is_empty() {
        return Err("No wallpapers found in configured directories".to_string());
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as usize)
        .unwrap_or(0);
    let mut idx = nanos % list.len();
    if list.len() > 1 && state.active_wallpaper.as_deref() == Some(list[idx].id.as_str()) {
        idx = (idx + 1) % list.len();
    }
    apply_wallpaper(&list[idx], cfg, state)
}

pub fn apply_by_query(
    query: &str,
    cfg: &WallpaperConfig,
    state: &mut RuntimeState,
) -> Result<String, String> {
    if let Some(scene) = WeatherSceneId::parse(query) {
        return apply_weather_scene(scene, cfg, state);
    }
    let list = discover_wallpapers(cfg);
    let q = query.to_lowercase();
    let found = list
        .iter()
        .find(|w| w.id.to_lowercase() == q || w.name.to_lowercase() == q)
        .or_else(|| {
            list.iter()
                .find(|w| w.id.to_lowercase().contains(&q) || w.name.to_lowercase().contains(&q))
        })
        .ok_or_else(|| format!("Wallpaper matching `{query}` not found"))?;
    apply_wallpaper(found, cfg, state)
}

pub fn restore_last_wallpaper(cfg: &WallpaperConfig, state: &mut RuntimeState) {
    if !cfg.restore_on_start {
        return;
    }
    if weather::effective_auto_switch(&cfg.weather, state) {
        if let Ok(Some(_)) = apply_weather_auto_switch(cfg, state) {
            return;
        }
    }
    let Some(active_id) = state.active_wallpaper.clone() else {
        return;
    };
    if let Some(scene) = WeatherSceneId::parse(&active_id) {
        let entry = weather_scene_entry(scene, cfg);
        let _ = apply_entry(&entry, cfg, state);
        return;
    }
    let list = discover_wallpapers(cfg);
    if let Some(entry) = list.into_iter().find(|w| w.id == active_id) {
        let _ = apply_entry(&entry, cfg, state);
    }
}

/// Stops running wallpaper daemons. Nix wraps these binaries, so the live process is often
/// named `.mpvpaper-wrapped` (comm is cut to 15 chars); matching only `mpvpaper` left the old
/// animated wallpaper running underneath every new one.
fn kill_wallpaper_daemons() {
    for name in [
        "mpvpaper",
        ".mpvpaper-wrapp",
        "hyprpaper",
        ".hyprpaper-wrap",
    ] {
        let _ = Command::new("pkill").arg("-x").arg(name).status();
    }
    // Give the compositor a moment to drop the old background surfaces.
    std::thread::sleep(std::time::Duration::from_millis(150));
}

fn write_hyprpaper_conf(image: &Path, fit_mode: &str) -> Result<PathBuf, String> {
    let hypr_dir = home_dir().join(".config/hypr");
    let _ = fs::create_dir_all(&hypr_dir);
    let conf_path = hypr_dir.join("hyprpaper.conf");

    // Hyprpaper v0.8+ block syntax
    let config_text = format!(
        "wallpaper {{\n  monitor =\n  path = {}\n  fit_mode = {fit_mode}\n}}\nsplash = false\n",
        image.display()
    );
    fs::write(&conf_path, config_text)
        .map_err(|e| format!("Failed to write {}: {e}", conf_path.display()))?;
    Ok(conf_path)
}

fn start_hyprpaper(image: &Path, fit_mode: &str) -> Result<(), String> {
    kill_wallpaper_daemons();
    let conf_path = write_hyprpaper_conf(image, fit_mode)?;
    spawn_detached("hyprpaper", [OsStr::new("--config"), conf_path.as_os_str()])
}

fn start_mpvpaper(video: &Path, options: &str) -> Result<(), String> {
    kill_wallpaper_daemons();

    spawn_detached(
        "mpvpaper",
        [
            OsStr::new("-fp"),
            OsStr::new("-o"),
            OsStr::new(options),
            OsStr::new("*"),
            video.as_os_str(),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::shuffle;

    #[test]
    fn shuffle_keeps_every_item() {
        let mut items: Vec<u32> = (0..50).collect();
        shuffle(&mut items);
        let mut sorted = items.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, (0..50).collect::<Vec<_>>());
    }
}

/// Deletes a wallpaper's files from disk (its image and/or video). A pack folder left empty
/// afterwards (`<pack>/<name>/`) is removed too. Clears the saved active wallpaper if it was
/// this one, so nothing tries to reapply a file that's gone.
pub fn delete_wallpaper(
    entry: &WallpaperEntry,
    state: &mut RuntimeState,
) -> Result<String, String> {
    if entry.is_weather_scene() {
        return Err(format!("{} is a built-in live weather scene", entry.name));
    }
    let files: Vec<&PathBuf> = entry.static_path.iter().chain(&entry.video_path).collect();
    if files.is_empty() {
        return Err(format!("{} has no files to delete", entry.name));
    }
    for file in &files {
        fs::remove_file(file).map_err(|e| format!("Couldn't delete {}: {e}", file.display()))?;
    }
    // Pack folders hold one wallpaper each; drop the folder once it's empty.
    if let Some(dir) = files[0].parent() {
        let is_pack = files.iter().all(|f| {
            f.file_stem()
                .and_then(|s| s.to_str())
                .map(str::to_lowercase)
                .as_deref()
                == Some("wallpaper")
        });
        if is_pack {
            let _ = fs::remove_dir(dir);
        }
    }
    if state.active_wallpaper.as_deref() == Some(entry.id.as_str()) {
        state.active_wallpaper = None;
        let _ = state.save();
    }
    Ok(format!("Deleted {}", entry.name))
}
