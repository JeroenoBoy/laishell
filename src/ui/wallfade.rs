//! The shell's own wallpaper surface, so wallpaper changes animate.
//!
//! `hyprpaper` cannot animate, and every change (even over its IPC) destroys its layer surface
//! and maps a new one, which the compositor animates in above anything already there. So inside
//! the daemon, still wallpapers are drawn here instead: one background-layer window per monitor
//! holding a [`WallCanvas`], which plays a transition (`wallpaper.transition`) from the old
//! picture to the new one on the GPU.
//!
//! Video wallpapers still use `mpvpaper`, which maps above this surface. Its still image is
//! shown here first, so starting or stopping the video reveals the matching picture.
//!
//! Nothing heavy runs on the UI thread: images are decoded on a worker and daemons are started
//! and stopped (which sleeps while they exit) on their own thread.

use crate::config::WeatherWallpaperConfig;
use crate::system::weather;
use crate::system::weather_scene::{self, WeatherSceneId};
use crate::ui::wallcanvas::{Fit, Transition, WallCanvas};
use gtk4::gdk;
use gtk4::gdk_pixbuf::Pixbuf;
use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::time::{Duration, Instant};

/// Daemon work to run once the new picture is on screen.
pub type Swap = Box<dyn FnOnce() -> Result<(), String> + Send>;

struct Surface {
    monitor: gdk::Monitor,
    window: gtk4::Window,
    canvas: WallCanvas,
}

#[derive(Clone)]
struct LiveWeatherState {
    scene: WeatherSceneId,
    fit: Fit,
    weather_cfg: WeatherWallpaperConfig,
    started_at: Instant,
    generation: u64,
    cached_weather: weather::EffectiveWeather,
    cached_gen: u64,
    cached_at: Instant,
}

thread_local! {
    /// Bumped on every change; superseded work is dropped.
    static GENERATION: Cell<u64> = const { Cell::new(0) };
    static SURFACES: RefCell<Vec<Surface>> = const { RefCell::new(Vec::new()) };
    /// Picture currently shown, for monitors that appear later (`nearest` = pixel art).
    static CURRENT: RefCell<Option<(gdk::Texture, Fit, bool)>> = const { RefCell::new(None) };
    static WATCHING_MONITORS: Cell<bool> = const { Cell::new(false) };
    /// Active live pixel-art weather scene (if currently displayed on the background surface).
    static LIVE_WEATHER: RefCell<Option<LiveWeatherState>> = const { RefCell::new(None) };
}

/// Decoded pixels; plain data so it can cross from the decode thread.
struct Decoded {
    width: i32,
    height: i32,
    stride: usize,
    alpha: bool,
    bytes: glib::Bytes,
}

/// Whether this process can draw the wallpaper (the daemon's GTK thread on a layer-shell
/// compositor). The CLI and tests can't, and fall back to `hyprpaper`.
pub fn available() -> bool {
    gtk4::is_initialized_main_thread()
        && gtk4_layer_shell::is_supported()
        && gdk::Display::default().is_some_and(|d| d.monitors().n_items() > 0)
}

/// Cancels work from earlier changes that hasn't run yet, so it can't undo this one.
pub fn supersede() {
    GENERATION.with(|g| g.set(g.get() + 1));
    LIVE_WEATHER.with(|l| *l.borrow_mut() = None);
}

/// Currently active live weather scene on the shell wallpaper surface, if any.
pub fn active_live_scene() -> Option<WeatherSceneId> {
    LIVE_WEATHER.with(|l| l.borrow().as_ref().map(|s| s.scene))
}

/// Runs daemon work off the UI thread.
pub fn run_detached(swap: Swap) {
    std::thread::spawn(move || {
        if let Err(e) = swap() {
            eprintln!("laishell: wallpaper: {e}");
        }
    });
}

/// Builds a crisp RGBA8 [`gdk::Texture`] for one frame of a live weather scene.
pub fn render_weather_texture(
    scene: WeatherSceneId,
    w: &weather::EffectiveWeather,
    time_secs: f32,
) -> gdk::Texture {
    let (fw, fh) = weather_scene::scene_dimensions(scene);
    let pixels = weather_scene::render_frame(scene, w, time_secs);
    let bytes = glib::Bytes::from_owned(pixels);
    gdk::MemoryTexture::new(
        fw as i32,
        fh as i32,
        gdk::MemoryFormat::R8g8b8a8,
        &bytes,
        fw * 4,
    )
    .upcast()
}

/// Animates the shell's wallpaper to a live pixel-art weather scene and ticks it smoothly
/// across every connected monitor (~30 FPS when animated, 60 s refresh in static/power-saver mode).
pub fn show_live_weather(
    scene: WeatherSceneId,
    fit_mode: &str,
    transition: &str,
    animated: bool,
    weather_cfg: &WeatherWallpaperConfig,
    after: Swap,
) -> Result<(), Swap> {
    if !available() {
        return Err(after);
    }
    let generation = GENERATION.with(|g| {
        let next = g.get() + 1;
        g.set(next);
        next
    });
    let fit = Fit::parse(fit_mode);
    let allow_transition = gtk4::Settings::default().is_none_or(|s| s.is_gtk_enable_animations())
        && crate::system::power::animations_enabled();
    let transition = if allow_transition {
        Transition::pick(transition)
    } else {
        None
    };

    let started_at = Instant::now();
    let w_gen = weather::generation();
    let eff = weather::effective_weather(weather_cfg);
    let tex = render_weather_texture(scene, &eff, 0.0);

    sync_surfaces();
    CURRENT.with(|c| *c.borrow_mut() = Some((tex.clone(), fit, true)));
    SURFACES.with(|s| {
        for surface in s.borrow().iter() {
            surface
                .canvas
                .set_picture_filtered(&tex, fit, true, transition);
        }
    });

    LIVE_WEATHER.with(|l| {
        *l.borrow_mut() = Some(LiveWeatherState {
            scene,
            fit,
            weather_cfg: weather_cfg.clone(),
            started_at,
            generation,
            cached_weather: eff,
            cached_gen: w_gen,
            cached_at: started_at,
        });
    });

    let wait = transition.map_or(Duration::ZERO, |t| t.duration());
    glib::timeout_add_local_once(wait + Duration::from_millis(100), move || {
        if GENERATION.with(Cell::get) == generation {
            run_detached(after);
        }
    });

    // ~30 FPS when animated for smooth 1-pixel-per-frame scrolling, or 1 frame/minute in static/power-saver mode.
    let interval = if animated {
        Duration::from_millis(33)
    } else {
        Duration::from_secs(60)
    };
    glib::timeout_add_local(interval, move || {
        if GENERATION.with(Cell::get) != generation {
            return glib::ControlFlow::Break;
        }
        let step = LIVE_WEATHER.with(|l| {
            let mut guard = l.borrow_mut();
            let st = guard.as_mut()?;
            if st.generation != generation {
                return None;
            }
            let now = Instant::now();
            let cur_w_gen = weather::generation();
            if cur_w_gen != st.cached_gen
                || now.duration_since(st.cached_at) >= Duration::from_secs(10)
            {
                st.cached_weather = weather::effective_weather(&st.weather_cfg);
                st.cached_gen = cur_w_gen;
                st.cached_at = now;
            }
            let elapsed = now.duration_since(st.started_at).as_secs_f32();
            Some((st.scene, st.fit, elapsed, st.cached_weather.clone()))
        });
        let Some((scene, fit, elapsed, eff)) = step else {
            return glib::ControlFlow::Break;
        };
        let frame = render_weather_texture(scene, &eff, elapsed);
        CURRENT.with(|c| *c.borrow_mut() = Some((frame.clone(), fit, true)));
        SURFACES.with(|s| {
            for surface in s.borrow().iter() {
                surface.canvas.update_live_frame(&frame, fit, true);
            }
        });
        glib::ControlFlow::Continue
    });

    Ok(())
}

/// Re-renders the active live weather wallpaper immediately (e.g. when forecast updates or a
/// preview hour/preset is selected, even while paused in static/power-saver mode).
pub fn refresh_live_weather_now(weather_cfg: Option<&WeatherWallpaperConfig>) {
    let step = LIVE_WEATHER.with(|l| {
        let mut guard = l.borrow_mut();
        let st = guard.as_mut()?;
        if let Some(cfg) = weather_cfg {
            st.weather_cfg = cfg.clone();
        }
        let now = Instant::now();
        st.cached_weather = weather::effective_weather(&st.weather_cfg);
        st.cached_gen = weather::generation();
        st.cached_at = now;
        let elapsed = now.duration_since(st.started_at).as_secs_f32();
        Some((st.scene, st.fit, elapsed, st.cached_weather.clone()))
    });
    let Some((scene, fit, elapsed, eff)) = step else {
        return;
    };
    let frame = render_weather_texture(scene, &eff, elapsed);
    CURRENT.with(|c| *c.borrow_mut() = Some((frame.clone(), fit, true)));
    SURFACES.with(|s| {
        for surface in s.borrow().iter() {
            surface.canvas.update_live_frame(&frame, fit, true);
        }
    });
}

/// Animates the shell's wallpaper to `image` with the transition named `transition` (see
/// [`Transition::pick`]), at most `max_duration` long if given, then runs `after` on a worker
/// thread. Hands `after` back when the image can't be shown here, for the caller to fall back.
pub fn show(
    image: &Path,
    fit_mode: &str,
    transition: &str,
    max_duration: Option<Duration>,
    after: Swap,
) -> Result<(), Swap> {
    if !available() || Pixbuf::file_info(image).is_none() {
        return Err(after);
    }
    LIVE_WEATHER.with(|l| *l.borrow_mut() = None);
    let generation = GENERATION.with(Cell::get);
    let fit = Fit::parse(fit_mode);
    let animate = gtk4::Settings::default().is_none_or(|s| s.is_gtk_enable_animations())
        && crate::system::power::animations_enabled();
    let transition = if animate {
        Transition::pick(transition).map(|t| match max_duration {
            Some(max) => t.capped(max),
            None => t,
        })
    } else {
        None
    };
    let target = largest_monitor();
    let path = image.to_path_buf();
    let contain = fit == Fit::Contain;

    glib::spawn_future_local(async move {
        let decoded = gio::spawn_blocking(move || decode(&path, target, contain))
            .await
            .ok()
            .flatten();
        if GENERATION.with(Cell::get) != generation {
            return; // A newer wallpaper was picked while decoding.
        }
        let Some(d) = decoded else {
            run_detached(after);
            return;
        };
        let format = if d.alpha {
            gdk::MemoryFormat::R8g8b8a8
        } else {
            gdk::MemoryFormat::R8g8b8
        };
        let texture: gdk::Texture =
            gdk::MemoryTexture::new(d.width, d.height, format, &d.bytes, d.stride).upcast();
        sync_surfaces();
        CURRENT.with(|c| *c.borrow_mut() = Some((texture.clone(), fit, false)));
        SURFACES.with(|s| {
            for surface in s.borrow().iter() {
                surface.canvas.set_picture(&texture, fit, transition);
            }
        });
        let wait = transition.map_or(Duration::ZERO, |t| t.duration());
        glib::timeout_add_local_once(wait + Duration::from_millis(100), move || {
            if GENERATION.with(Cell::get) == generation {
                run_detached(after);
            }
        });
    });
    Ok(())
}

fn largest_monitor() -> (i32, i32) {
    monitors().iter().fold((1, 1), |(w, h), m| {
        let g = m.geometry();
        let s = m.scale_factor().max(1);
        (w.max(g.width() * s), h.max(g.height() * s))
    })
}

fn monitors() -> Vec<gdk::Monitor> {
    gdk::Display::default()
        .map(|d| d.monitors().iter::<gdk::Monitor>().flatten().collect())
        .unwrap_or_default()
}

/// One surface per connected monitor: creates missing ones, drops unplugged ones.
fn sync_surfaces() {
    let monitors = monitors();
    SURFACES.with(|s| {
        let mut surfaces = s.borrow_mut();
        surfaces.retain(|surface| {
            let keep = monitors.contains(&surface.monitor);
            if !keep {
                surface.window.destroy();
            }
            keep
        });
        for m in &monitors {
            if !surfaces.iter().any(|s| &s.monitor == m) {
                surfaces.push(new_surface(m));
            }
        }
    });

    if !WATCHING_MONITORS.replace(true) {
        if let Some(display) = gdk::Display::default() {
            display.monitors().connect_items_changed(|_, _, _, _| {
                // Monitor objects settle after the signal; resync once idle.
                glib::idle_add_local_once(sync_surfaces);
            });
        }
    }
}

fn new_surface(monitor: &gdk::Monitor) -> Surface {
    let window = gtk4::Window::builder().decorated(false).build();
    window.init_layer_shell();
    window.set_namespace(Some("laishell-wallpaper"));
    window.set_layer(Layer::Background);
    window.set_monitor(Some(monitor));
    window.set_keyboard_mode(KeyboardMode::None);
    window.set_exclusive_zone(-1);
    for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
        window.set_anchor(edge, true);
    }
    window.set_can_target(false);

    let canvas = WallCanvas::new();
    if let Some((texture, fit, nearest)) = CURRENT.with(|c| c.borrow().clone()) {
        canvas.set_picture_filtered(&texture, fit, nearest, None);
    }
    window.set_child(Some(&canvas));
    window.present();

    Surface {
        monitor: monitor.clone(),
        window,
        canvas,
    }
}

/// Decodes the image no larger than the biggest monitor needs. Runs on a worker thread.
fn decode(image: &Path, (mon_w, mon_h): (i32, i32), contain: bool) -> Option<Decoded> {
    let (_, img_w, img_h) = Pixbuf::file_info(image)?;
    if img_w <= 0 || img_h <= 0 {
        return None;
    }
    let (sx, sy) = (mon_w as f64 / img_w as f64, mon_h as f64 / img_h as f64);
    let scale = if contain { sx.min(sy) } else { sx.max(sy) }.min(1.0);
    let w = ((img_w as f64 * scale).round() as i32).max(1);
    let h = ((img_h as f64 * scale).round() as i32).max(1);
    let pb = Pixbuf::from_file_at_scale(image, w, h, false).ok()?;
    if pb.bits_per_sample() != 8 {
        return None;
    }
    Some(Decoded {
        width: pb.width(),
        height: pb.height(),
        stride: pb.rowstride() as usize,
        alpha: pb.has_alpha(),
        bytes: pb.read_pixel_bytes(),
    })
}
