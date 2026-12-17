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

use crate::ui::wallcanvas::{Fit, Transition, WallCanvas};
use gtk4::gdk;
use gtk4::gdk_pixbuf::Pixbuf;
use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::time::Duration;

/// Daemon work to run once the new picture is on screen.
pub type Swap = Box<dyn FnOnce() -> Result<(), String> + Send>;

struct Surface {
    monitor: gdk::Monitor,
    window: gtk4::Window,
    canvas: WallCanvas,
}

thread_local! {
    /// Bumped on every change; superseded work is dropped.
    static GENERATION: Cell<u64> = const { Cell::new(0) };
    static SURFACES: RefCell<Vec<Surface>> = const { RefCell::new(Vec::new()) };
    /// Picture currently shown, for monitors that appear later.
    static CURRENT: RefCell<Option<(gdk::Texture, Fit)>> = const { RefCell::new(None) };
    static WATCHING_MONITORS: Cell<bool> = const { Cell::new(false) };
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
}

/// Runs daemon work off the UI thread.
pub fn run_detached(swap: Swap) {
    std::thread::spawn(move || {
        if let Err(e) = swap() {
            eprintln!("laishell: wallpaper: {e}");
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
        CURRENT.with(|c| *c.borrow_mut() = Some((texture.clone(), fit)));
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
    if let Some((texture, fit)) = CURRENT.with(|c| c.borrow().clone()) {
        canvas.set_picture(&texture, fit, None);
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
