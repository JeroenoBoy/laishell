//! Screenshot picker: captures every screen, shows the frozen captures full-screen on each
//! monitor and lets you drag a region or click a window or a screen (like the Windows
//! snipping bar). The pick is copied to the clipboard and saved as a PNG.

use crate::config::{ScreenshotConfig, ThemePalette};
use crate::modules::ModuleItem;
use crate::system::screenshot::{
    self as shot, Frame, Rect, ShotMode, ShotMonitor, ShotRequest, ShotWindow,
};
use crate::ui::components::{action_chip, chip_item};
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

thread_local! {
    /// A capture or picker is in progress (a second request is ignored until it ends).
    static BUSY: Cell<bool> = const { Cell::new(false) };
}

/// Drags smaller than this (logical px) count as a click.
const MIN_DRAG: f64 = 4.0;

#[derive(Clone, Copy)]
struct Rgb(f64, f64, f64);

impl Rgb {
    fn from_hex(hex: &str) -> Self {
        let h = hex.trim().trim_start_matches('#');
        let part = |i: usize| {
            h.get(i..i + 2)
                .and_then(|s| u8::from_str_radix(s, 16).ok())
                .map_or(0.0, |v| f64::from(v) / 255.0)
        };
        Self(part(0), part(2), part(4))
    }

    fn set(self, cr: &gtk4::cairo::Context, alpha: f64) {
        cr.set_source_rgba(self.0, self.1, self.2, alpha);
    }
}

struct Captured {
    monitors: Vec<ShotMonitor>,
    frames: Vec<Frame>,
    windows: Vec<ShotWindow>,
}

/// One monitor's surface in the picker.
struct Surface {
    /// Index into `Captured::monitors`.
    monitor: usize,
    window: gtk4::Window,
    area: gtk4::DrawingArea,
    size_label: gtk4::Label,
    labels: gtk4::Fixed,
}

/// A region drag: monitor index, start and current point (monitor-local).
type Drag = (usize, (f64, f64), (f64, f64));

struct Picker {
    cfg: ScreenshotConfig,
    bg: Rgb,
    accent: Rgb,
    cap: Captured,
    mode: ShotMode,
    /// Pointer position: monitor index and logical coordinates on that monitor.
    pointer: Option<(usize, f64, f64)>,
    /// Region drag: monitor index, start and current point (monitor-local).
    drag: Option<Drag>,
    surfaces: Vec<Surface>,
    toolbar: Option<gtk4::Box>,
    chips: Vec<(ShotMode, gtk4::Box)>,
    done: bool,
}

/// What a click or `Enter` picked.
enum Pick {
    Region(usize, Rect),
    Window(usize),
    Screen(usize),
    All,
}

/// Starts a screenshot: captures every screen on a worker thread, then opens the picker (or,
/// for [`ShotRequest::AllScreens`], saves everything straight away).
pub fn start(
    app: &gtk4::Application,
    cfg: &ScreenshotConfig,
    palette: &ThemePalette,
    request: ShotRequest,
) {
    if BUSY.with(|b| b.replace(true)) {
        return;
    }
    let (tx, rx) = async_channel::bounded::<Result<Captured, String>>(1);
    std::thread::spawn(move || {
        let _ = tx.send_blocking(capture_all());
    });
    let app = app.clone();
    let cfg = cfg.clone();
    let palette = palette.clone();
    glib::spawn_future_local(async move {
        match rx.recv().await {
            Ok(Ok(cap)) => match request {
                ShotRequest::AllScreens => {
                    let parts: Vec<(Rect, &Frame)> = cap
                        .monitors
                        .iter()
                        .map(|m| m.rect)
                        .zip(cap.frames.iter())
                        .collect();
                    let frame = shot::compose(&parts);
                    BUSY.with(|b| b.set(false));
                    match frame {
                        Some(f) => deliver(f, &cfg),
                        None => notify_error("Nothing to capture"),
                    }
                }
                ShotRequest::Pick(mode) => {
                    let mode = mode
                        .or_else(|| ShotMode::parse(&cfg.default_mode))
                        .unwrap_or_default();
                    open_picker(&app, cfg, &palette, cap, mode);
                }
            },
            Ok(Err(e)) => {
                BUSY.with(|b| b.set(false));
                notify_error(&e);
            }
            Err(_) => BUSY.with(|b| b.set(false)),
        }
    });
}

fn capture_all() -> Result<Captured, String> {
    let monitors = shot::list_monitors()?;
    if monitors.is_empty() {
        return Err("No monitors to capture".into());
    }
    // One grim per output, in parallel
    let frames: Vec<Result<Frame, String>> = std::thread::scope(|s| {
        let handles: Vec<_> = monitors
            .iter()
            .map(|m| s.spawn(move || shot::capture_output(&m.name)))
            .collect();
        handles
            .into_iter()
            .map(|h| {
                h.join()
                    .unwrap_or_else(|_| Err("Capture thread panicked".into()))
            })
            .collect()
    });
    let frames = frames.into_iter().collect::<Result<Vec<_>, _>>()?;
    let windows = shot::list_windows(&monitors);
    Ok(Captured {
        monitors,
        frames,
        windows,
    })
}

fn gdk_monitors() -> Vec<gdk::Monitor> {
    let Some(display) = gdk::Display::default() else {
        return Vec::new();
    };
    let list = display.monitors();
    (0..list.n_items())
        .filter_map(|i| list.item(i))
        .filter_map(|o| o.downcast::<gdk::Monitor>().ok())
        .collect()
}

fn open_picker(
    app: &gtk4::Application,
    cfg: ScreenshotConfig,
    palette: &ThemePalette,
    cap: Captured,
    mode: ShotMode,
) {
    let gdk_mons = gdk_monitors();
    let focused = cap.monitors.iter().position(|m| m.focused).unwrap_or(0);
    let picker = Rc::new(RefCell::new(Picker {
        cfg,
        bg: Rgb::from_hex(&palette.bg),
        accent: Rgb::from_hex(&palette.accent),
        mode,
        pointer: None,
        drag: None,
        surfaces: Vec::new(),
        toolbar: None,
        chips: Vec::new(),
        done: false,
        cap,
    }));

    let count = picker.borrow().cap.monitors.len();
    for idx in 0..count {
        let name = picker.borrow().cap.monitors[idx].name.clone();
        let Some(gdk_mon) = gdk_mons
            .iter()
            .find(|m| m.connector().is_some_and(|c| c == name.as_str()))
        else {
            continue;
        };
        let surface = build_surface(app, &picker, idx, gdk_mon, idx == focused);
        picker.borrow_mut().surfaces.push(surface);
    }
    if picker.borrow().surfaces.is_empty() {
        BUSY.with(|b| b.set(false));
        notify_error("Could not match the screens to capture");
        return;
    }
    // Screen mode starts on the focused screen, so Enter works before the pointer moves
    picker.borrow_mut().pointer = Some((focused, 0.0, 0.0));
    refresh(&picker);
}

fn build_surface(
    app: &gtk4::Application,
    picker: &Rc<RefCell<Picker>>,
    idx: usize,
    gdk_mon: &gdk::Monitor,
    with_toolbar: bool,
) -> Surface {
    let win = gtk4::Window::builder()
        .application(app)
        .decorated(false)
        .build();
    win.add_css_class("shot-window");
    win.init_layer_shell();
    win.set_monitor(Some(gdk_mon));
    win.set_namespace(Some("laishell-screenshot"));
    win.set_layer(Layer::Overlay);
    win.set_exclusive_zone(-1);
    win.set_keyboard_mode(if with_toolbar {
        KeyboardMode::Exclusive
    } else {
        KeyboardMode::OnDemand
    });
    for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
        win.set_anchor(edge, true);
    }

    let overlay = gtk4::Overlay::new();

    let texture = texture_of(&picker.borrow().cap.frames[idx]);
    let picture = gtk4::Picture::for_paintable(&texture);
    picture.set_content_fit(gtk4::ContentFit::Fill);
    picture.set_can_shrink(true);
    overlay.set_child(Some(&picture));

    let area = gtk4::DrawingArea::new();
    area.set_hexpand(true);
    area.set_vexpand(true);
    area.set_cursor_from_name(Some("crosshair"));
    {
        let p = Rc::clone(picker);
        area.set_draw_func(move |_, cr, w, h| {
            if let Ok(p) = p.try_borrow() {
                draw(&p, idx, cr, f64::from(w), f64::from(h));
            }
        });
    }
    overlay.add_overlay(&area);

    let labels = gtk4::Fixed::new();
    labels.set_can_target(false);
    let size_label = gtk4::Label::new(None);
    size_label.add_css_class("shot-size");
    size_label.set_visible(false);
    labels.put(&size_label, 0.0, 0.0);
    overlay.add_overlay(&labels);

    if with_toolbar {
        let (bar, chips) = build_toolbar(picker);
        overlay.add_overlay(&bar);
        let mut pm = picker.borrow_mut();
        pm.toolbar = Some(bar);
        pm.chips = chips;
    }

    // Pointer
    let motion = gtk4::EventControllerMotion::new();
    {
        let p = Rc::clone(picker);
        motion.connect_motion(move |_, x, y| {
            if let Ok(mut pm) = p.try_borrow_mut() {
                pm.pointer = Some((idx, x, y));
            }
            refresh(&p);
        });
    }
    area.add_controller(motion);

    let drag = gtk4::GestureDrag::new();
    drag.set_button(gdk::BUTTON_PRIMARY);
    {
        let p = Rc::clone(picker);
        drag.connect_drag_begin(move |_, x, y| {
            let Ok(mut pm) = p.try_borrow_mut() else {
                return;
            };
            pm.pointer = Some((idx, x, y));
            if pm.mode == ShotMode::Region {
                pm.drag = Some((idx, (x, y), (x, y)));
            }
            drop(pm);
            refresh(&p);
        });
    }
    {
        let p = Rc::clone(picker);
        drag.connect_drag_update(move |g, ox, oy| {
            let Some((sx, sy)) = g.start_point() else {
                return;
            };
            let Ok(mut pm) = p.try_borrow_mut() else {
                return;
            };
            let (w, h) = pm.cap.monitors[idx].rect_size();
            let end = ((sx + ox).clamp(0.0, w), (sy + oy).clamp(0.0, h));
            if let Some(d) = pm.drag.as_mut() {
                d.2 = end;
            }
            pm.pointer = Some((idx, end.0, end.1));
            drop(pm);
            refresh(&p);
        });
    }
    {
        let p = Rc::clone(picker);
        drag.connect_drag_end(move |_, ox, oy| {
            let pick = {
                let mut pm = p.borrow_mut();
                match pm.mode {
                    ShotMode::Region => pm.drag.take().and_then(|(m, a, b)| {
                        let r = Rect::from_points(a, b);
                        (r.w >= MIN_DRAG && r.h >= MIN_DRAG).then_some(Pick::Region(m, r))
                    }),
                    // A click (not a drag) on a window or a screen picks it
                    _ if ox.abs() < MIN_DRAG && oy.abs() < MIN_DRAG => pm.hover_pick(),
                    _ => None,
                }
            };
            match pick {
                Some(pick) => finish(&p, pick),
                None => refresh(&p),
            }
        });
    }
    area.add_controller(drag);

    // Right click cancels, like Esc
    let right = gtk4::GestureClick::new();
    right.set_button(gdk::BUTTON_SECONDARY);
    {
        let p = Rc::clone(picker);
        right.connect_released(move |_, _, _, _| cancel(&p));
    }
    area.add_controller(right);

    let keys = gtk4::EventControllerKey::new();
    {
        let p = Rc::clone(picker);
        keys.connect_key_pressed(move |_, key, _, _| {
            on_key(&p, key);
            glib::Propagation::Stop
        });
    }
    win.add_controller(keys);

    win.set_child(Some(&overlay));
    win.present();
    Surface {
        monitor: idx,
        window: win,
        area,
        size_label,
        labels,
    }
}

fn build_toolbar(picker: &Rc<RefCell<Picker>>) -> (gtk4::Box, Vec<(ShotMode, gtk4::Box)>) {
    let bar = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    bar.add_css_class("shot-toolbar");
    bar.set_halign(gtk4::Align::Center);
    bar.set_valign(gtk4::Align::Start);

    let entries: [(Option<ShotMode>, ModuleItem); 5] = [
        (
            Some(ShotMode::Region),
            chip_item("region", 'r', "Region", "Drag an area", "󰩭", false),
        ),
        (
            Some(ShotMode::Window),
            chip_item("window", 'w', "Window", "Click a window", "󰖯", false),
        ),
        (
            Some(ShotMode::Screen),
            chip_item("screen", 's', "Screen", "Click a screen", "󰍹", false),
        ),
        (
            None,
            chip_item("all", 'a', "All screens", "Capture now", "󰍺", false),
        ),
        (
            None,
            ModuleItem::new("cancel", "Cancel")
                .with_icon("󰅖")
                .with_meta("key", "Esc"),
        ),
    ];
    let mut chips = Vec::new();
    for (mode, item) in entries {
        let chip = action_chip(&item);
        chip.set_cursor_from_name(Some("pointer"));
        let click = gtk4::GestureClick::new();
        let p = Rc::clone(picker);
        let id = item.id.clone();
        click.connect_released(move |_, _, _, _| match (mode, id.as_str()) {
            (Some(m), _) => set_mode(&p, m),
            (None, "all") => finish(&p, Pick::All),
            _ => cancel(&p),
        });
        chip.add_controller(click);
        bar.append(&chip);
        if let Some(m) = mode {
            chips.push((m, chip));
        }
    }
    (bar, chips)
}

fn on_key(p: &Rc<RefCell<Picker>>, key: gdk::Key) {
    match key {
        gdk::Key::Escape => cancel(p),
        gdk::Key::Return | gdk::Key::KP_Enter => {
            let pick = p.borrow().hover_pick();
            if let Some(pick) = pick {
                finish(p, pick);
            }
        }
        _ => match key.to_unicode() {
            Some('q') => cancel(p),
            Some('r') => set_mode(p, ShotMode::Region),
            Some('w') => set_mode(p, ShotMode::Window),
            Some('s') => set_mode(p, ShotMode::Screen),
            Some('a') => finish(p, Pick::All),
            _ => {}
        },
    }
}

fn set_mode(p: &Rc<RefCell<Picker>>, mode: ShotMode) {
    {
        let mut pm = p.borrow_mut();
        pm.mode = mode;
        pm.drag = None;
    }
    refresh(p);
}

impl ShotMonitor {
    fn rect_size(&self) -> (f64, f64) {
        (self.rect.w, self.rect.h)
    }
}

impl Picker {
    /// The pointer in layout coordinates.
    fn pointer_global(&self) -> Option<(f64, f64)> {
        let (m, x, y) = self.pointer?;
        let r = self.cap.monitors.get(m)?.rect;
        Some((r.x + x, r.y + y))
    }

    /// The topmost window under the pointer.
    fn hovered_window(&self) -> Option<usize> {
        let (gx, gy) = self.pointer_global()?;
        self.cap
            .windows
            .iter()
            .position(|w| w.rect.contains(gx, gy))
    }

    /// What `Enter` or a click picks in the current mode.
    fn hover_pick(&self) -> Option<Pick> {
        match self.mode {
            ShotMode::Region => None,
            ShotMode::Window => self.hovered_window().map(Pick::Window),
            ShotMode::Screen => self.pointer.map(|(m, _, _)| Pick::Screen(m)),
        }
    }

    /// The highlighted area on monitor `idx`, in its local coordinates, and the pick's
    /// rectangle in layout coordinates (for its size).
    fn highlight(&self, idx: usize) -> Option<(Rect, Rect)> {
        let mon = self.cap.monitors.get(idx)?.rect;
        let global = match self.mode {
            ShotMode::Region => {
                let (m, a, b) = self.drag?;
                let r = Rect::from_points(a, b);
                let mr = self.cap.monitors.get(m)?.rect;
                r.translate(mr.x, mr.y)
            }
            ShotMode::Window => self.cap.windows.get(self.hovered_window()?)?.rect,
            ShotMode::Screen => self.cap.monitors.get(self.pointer?.0)?.rect,
        };
        let local = mon.intersect(&global)?.translate(-mon.x, -mon.y);
        Some((local, global))
    }

    /// Logical to pixel density of the screen at layout point (`gx`, `gy`).
    fn density_at(&self, gx: f64, gy: f64) -> f64 {
        self.cap
            .monitors
            .iter()
            .zip(&self.cap.frames)
            .find(|(m, _)| m.rect.contains(gx, gy))
            .map_or(1.0, |(m, f)| f64::from(f.width) / m.rect.w.max(1.0))
    }

    fn render(&self, pick: &Pick) -> Option<Frame> {
        let parts: Vec<(Rect, &Frame)> = self
            .cap
            .monitors
            .iter()
            .map(|m| m.rect)
            .zip(self.cap.frames.iter())
            .collect();
        match *pick {
            Pick::Region(m, r) => {
                let mr = self.cap.monitors.get(m)?.rect;
                shot::crop_global(&parts, r.translate(mr.x, mr.y))
            }
            Pick::Window(w) => shot::crop_global(&parts, self.cap.windows.get(w)?.rect),
            Pick::Screen(m) => self.cap.frames.get(m).cloned(),
            Pick::All => shot::compose(&parts),
        }
    }
}

fn draw(p: &Picker, idx: usize, cr: &gtk4::cairo::Context, w: f64, h: f64) {
    let hl = p.highlight(idx).map(|(local, _)| local);
    // Dim everything but the highlighted area
    cr.set_fill_rule(gtk4::cairo::FillRule::EvenOdd);
    cr.rectangle(0.0, 0.0, w, h);
    if let Some(r) = hl {
        cr.rectangle(r.x, r.y, r.w, r.h);
    }
    p.bg.set(cr, 0.5);
    let _ = cr.fill();
    if let Some(r) = hl {
        p.accent.set(cr, 1.0);
        cr.set_line_width(2.0);
        cr.rectangle(
            r.x + 1.0,
            r.y + 1.0,
            (r.w - 2.0).max(0.0),
            (r.h - 2.0).max(0.0),
        );
        let _ = cr.stroke();
    }
}

/// Redraws every screen, updates the mode chips and the size label.
fn refresh(p: &Rc<RefCell<Picker>>) {
    let Ok(pm) = p.try_borrow() else {
        return;
    };
    if pm.done {
        return;
    }
    for (mode, chip) in &pm.chips {
        if *mode == pm.mode {
            chip.add_css_class("on");
        } else {
            chip.remove_css_class("on");
        }
    }
    if let Some(bar) = &pm.toolbar {
        // Out of the way while dragging
        bar.set_opacity(if pm.drag.is_some() { 0.0 } else { 1.0 });
        bar.set_can_target(pm.drag.is_none());
    }
    // The size label sits on the screen with the pointer, under the highlighted area
    let label_mon = pm.pointer.map(|(m, _, _)| m);
    for s in &pm.surfaces {
        s.area.queue_draw();
        let mon_idx = s.monitor;
        let shown = (label_mon == Some(mon_idx) && pm.mode != ShotMode::Screen)
            .then(|| pm.highlight(mon_idx))
            .flatten();
        match shown {
            Some((local, global)) => {
                let d = pm.density_at(global.x + 1.0, global.y + 1.0);
                let mut text = format!(
                    "{} × {}",
                    (global.w * d).round() as i64,
                    (global.h * d).round() as i64
                );
                if pm.mode == ShotMode::Window {
                    if let Some(win) = pm.hovered_window().and_then(|i| pm.cap.windows.get(i)) {
                        let name = if win.title.is_empty() {
                            &win.class
                        } else {
                            &win.title
                        };
                        text = format!("{} · {text}", ellipsize(name, 60));
                    }
                }
                s.size_label.set_text(&text);
                s.size_label.set_visible(true);
                let (_, mon_h) = pm.cap.monitors[mon_idx].rect_size();
                let below = local.y + local.h + 8.0;
                let y = if below + 36.0 < mon_h {
                    below
                } else {
                    (local.y - 40.0).max(8.0)
                };
                s.labels.move_(&s.size_label, local.x.max(8.0), y);
            }
            None => s.size_label.set_visible(false),
        }
    }
}

fn ellipsize(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let cut: String = s.chars().take(max.saturating_sub(1)).collect();
        format!("{cut}…")
    }
}

fn texture_of(frame: &Frame) -> gdk::MemoryTexture {
    gdk::MemoryTexture::new(
        frame.width as i32,
        frame.height as i32,
        gdk::MemoryFormat::R8g8b8,
        &glib::Bytes::from(&frame.rgb[..]),
        frame.stride(),
    )
}

fn close_all(p: &Rc<RefCell<Picker>>) -> Option<ScreenshotConfig> {
    let mut pm = p.borrow_mut();
    if pm.done {
        return None;
    }
    pm.done = true;
    let surfaces = std::mem::take(&mut pm.surfaces);
    let cfg = pm.cfg.clone();
    drop(pm);
    // Destroy after the current event has been handled
    glib::idle_add_local_once(move || {
        for s in surfaces {
            s.window.destroy();
        }
        BUSY.with(|b| b.set(false));
    });
    Some(cfg)
}

fn cancel(p: &Rc<RefCell<Picker>>) {
    close_all(p);
}

fn finish(p: &Rc<RefCell<Picker>>, pick: Pick) {
    if p.borrow().done {
        return;
    }
    let frame = p.borrow().render(&pick);
    let Some(cfg) = close_all(p) else {
        return;
    };
    match frame {
        Some(f) if f.width > 0 && f.height > 0 => deliver(f, &cfg),
        _ => notify_error("Nothing was selected"),
    }
}

/// Copies `frame` to the clipboard and saves it (on a worker thread), as configured.
fn deliver(frame: Frame, cfg: &ScreenshotConfig) {
    let copied = cfg.copy
        && gdk::Display::default().is_some_and(|d| {
            d.clipboard().set_texture(&texture_of(&frame));
            true
        });
    if !cfg.save {
        if cfg.notify && copied {
            notify("Screenshot copied", "Paste it anywhere", None);
        }
        return;
    }
    let dir = shot::save_dir(&cfg.dir);
    let stamp = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S").to_string();
    let notify_on = cfg.notify;
    std::thread::spawn(move || {
        let path = shot::file_name_in(&dir, &stamp);
        match shot::save_png(&frame, &path) {
            Ok(()) if notify_on => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                let body = if copied {
                    format!("{name}, also copied to the clipboard")
                } else {
                    name
                };
                notify("Screenshot saved", &body, Some(path));
            }
            Ok(()) => {}
            Err(e) => notify_error(&e),
        }
    });
}

fn notify(summary: &str, body: &str, image: Option<PathBuf>) {
    let mut cmd = std::process::Command::new("notify-send");
    cmd.args(["--app-name=laishell", "--icon=camera-photo-symbolic"]);
    if let Some(path) = image {
        cmd.arg(format!("--hint=string:image-path:{}", path.display()));
    }
    cmd.args([summary, body]);
    let _ = cmd
        .spawn()
        .map(|mut c| std::thread::spawn(move || c.wait()));
}

fn notify_error(msg: &str) {
    let _ = std::process::Command::new("notify-send")
        .args([
            "--app-name=laishell",
            "--urgency=critical",
            "--icon=dialog-error-symbolic",
            "Screenshot failed",
            msg,
        ])
        .spawn()
        .map(|mut c| std::thread::spawn(move || c.wait()));
}
