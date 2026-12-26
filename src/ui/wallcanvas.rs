//! Wallpaper canvas: draws the wallpaper and animates the change from one picture to the next.
//!
//! Everything is drawn as GSK render nodes (textures, clips, masks, gradients), so transitions
//! run on the GPU; each frame only rebuilds a handful of nodes.

use gtk4::prelude::*;
use gtk4::subclass::prelude::*;
use gtk4::{gdk, glib, graphene, gsk};
use std::cell::{Cell, RefCell};
use std::f32::consts::TAU;
use std::time::Duration;

/// Transition names accepted in `wallpaper.transition` (besides `random` and `none`).
pub const TRANSITIONS: &[&str] = &["fade", "zoom", "circle", "wipe", "blinds", "tiles", "push"];

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    /// Plain crossfade.
    Fade,
    /// Old picture swells and fades away while the new one settles in from slightly zoomed.
    Zoom,
    /// Growing circle from a point (relative coordinates).
    Circle { x: f32, y: f32 },
    /// Soft-edged wipe at an angle.
    Wipe { angle: f32 },
    /// Staggered strips sliding open.
    Blinds { vertical: bool, count: u32 },
    /// Grid of tiles popping in along a diagonal, with jitter.
    Tiles { seed: u64, flip: bool },
    /// New picture slides over the old one, which drifts and darkens (parallax).
    Push { dx: f32, dy: f32 },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transition {
    kind: Kind,
    duration: Duration,
}

impl Transition {
    /// The transition named `name` (see [`TRANSITIONS`]) with fresh random parameters; any other
    /// name picks one at random, and `none`/`off` gives `None`.
    pub fn pick(name: &str) -> Option<Self> {
        let mut rng = Rng::seeded();
        let name = name.trim().to_ascii_lowercase();
        let name = match name.as_str() {
            "none" | "off" => return None,
            n if TRANSITIONS.contains(&n) => n,
            _ => TRANSITIONS[rng.below(TRANSITIONS.len())],
        };
        let (kind, ms) = match name {
            "fade" => (Kind::Fade, 700),
            "zoom" => (Kind::Zoom, 950),
            "circle" => (
                Kind::Circle {
                    x: rng.range(0.2, 0.8),
                    y: rng.range(0.2, 0.8),
                },
                1050,
            ),
            "wipe" => (
                Kind::Wipe {
                    angle: rng.range(0.0, TAU),
                },
                1000,
            ),
            "blinds" => (
                Kind::Blinds {
                    vertical: rng.below(2) == 0,
                    count: 7 + rng.below(6) as u32,
                },
                1100,
            ),
            "tiles" => (
                Kind::Tiles {
                    seed: rng.next(),
                    flip: rng.below(2) == 0,
                },
                1300,
            ),
            _ => {
                let (dx, dy) = [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)][rng.below(4)];
                (Kind::Push { dx, dy }, 900)
            }
        };
        Some(Self {
            kind,
            duration: Duration::from_millis(ms),
        })
    }

    pub fn duration(&self) -> Duration {
        self.duration
    }

    /// The same transition, sped up to last at most `max`.
    pub fn capped(self, max: Duration) -> Self {
        Self {
            duration: self.duration.min(max),
            ..self
        }
    }
}

/// How the picture fills the monitor (`hyprpaper_fit_mode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Fit {
    #[default]
    Cover,
    Contain,
    Fill,
}

impl Fit {
    pub fn parse(mode: &str) -> Self {
        match mode.trim().to_ascii_lowercase().as_str() {
            "contain" => Self::Contain,
            "fill" => Self::Fill,
            _ => Self::Cover,
        }
    }
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct WallCanvas {
        pub current: RefCell<Option<gdk::Texture>>,
        pub previous: RefCell<Option<gdk::Texture>>,
        pub current_nearest: Cell<bool>,
        pub previous_nearest: Cell<bool>,
        pub fit: Cell<Fit>,
        pub transition: Cell<Option<Transition>>,
        pub progress: Cell<f32>,
        pub generation: Cell<u64>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for WallCanvas {
        const NAME: &'static str = "LaishellWallCanvas";
        type Type = super::WallCanvas;
        type ParentType = gtk4::Widget;
    }

    impl ObjectImpl for WallCanvas {}

    impl WidgetImpl for WallCanvas {
        fn snapshot(&self, snapshot: &gtk4::Snapshot) {
            let obj = self.obj();
            let (w, h) = (obj.width() as f32, obj.height() as f32);
            let Some(current) = self.current.borrow().clone() else {
                return;
            };
            if w <= 0.0 || h <= 0.0 {
                return;
            }
            let fit = self.fit.get();
            let cur_filter = if self.current_nearest.get() {
                gsk::ScalingFilter::Nearest
            } else {
                gsk::ScalingFilter::Linear
            };
            let prev_filter = if self.previous_nearest.get() {
                gsk::ScalingFilter::Nearest
            } else {
                gsk::ScalingFilter::Linear
            };
            snapshot.push_clip(&graphene::Rect::new(0.0, 0.0, w, h));
            let previous = self.previous.borrow().clone();
            match (previous, self.transition.get()) {
                (Some(prev), Some(t)) => {
                    let frame = Frame {
                        s: snapshot,
                        fit,
                        w,
                        h,
                        cur_filter,
                        prev_filter,
                    };
                    frame.transition(t.kind, &prev, &current, self.progress.get());
                }
                _ => Frame {
                    s: snapshot,
                    fit,
                    w,
                    h,
                    cur_filter,
                    prev_filter,
                }
                .paint(&current, cur_filter),
            }
            snapshot.pop();
        }
    }
}

glib::wrapper! {
    pub struct WallCanvas(ObjectSubclass<imp::WallCanvas>)
        @extends gtk4::Widget,
        @implements gtk4::Accessible, gtk4::Buildable, gtk4::ConstraintTarget;
}

impl Default for WallCanvas {
    fn default() -> Self {
        Self::new()
    }
}

impl WallCanvas {
    pub fn new() -> Self {
        let canvas: Self = glib::Object::new();
        canvas.set_hexpand(true);
        canvas.set_vexpand(true);
        canvas.set_can_target(false);
        canvas
    }

    /// Shows `texture`, animating from the current picture with `transition` (or at once).
    pub fn set_picture(&self, texture: &gdk::Texture, fit: Fit, transition: Option<Transition>) {
        self.set_picture_filtered(texture, fit, false, transition);
    }

    /// Shows `texture` with explicit nearest-neighbor (pixel art) or linear scaling.
    pub fn set_picture_filtered(
        &self,
        texture: &gdk::Texture,
        fit: Fit,
        nearest: bool,
        transition: Option<Transition>,
    ) {
        let imp = self.imp();
        imp.generation.set(imp.generation.get() + 1);
        let generation = imp.generation.get();
        imp.fit.set(fit);
        let prev_nearest = imp.current_nearest.replace(nearest);
        let previous = imp.current.replace(Some(texture.clone()));

        let (Some(previous), Some(transition), true) = (previous, transition, self.is_mapped())
        else {
            imp.previous.replace(None);
            imp.transition.set(None);
            self.queue_draw();
            return;
        };
        imp.previous_nearest.set(prev_nearest);
        imp.previous.replace(Some(previous));
        imp.transition.set(Some(transition));
        imp.progress.set(0.0);
        self.queue_draw();

        let start = Cell::new(None::<i64>);
        let total = transition.duration.as_micros().max(1) as f64;
        self.add_tick_callback(move |canvas, clock| {
            let imp = canvas.imp();
            if imp.generation.get() != generation {
                return glib::ControlFlow::Break;
            }
            let now = clock.frame_time();
            let t0 = start.get().unwrap_or(now);
            start.set(Some(t0));
            let p = ((now - t0) as f64 / total).clamp(0.0, 1.0) as f32;
            imp.progress.set(p);
            if p >= 1.0 {
                imp.previous.replace(None);
                imp.transition.set(None);
            }
            canvas.queue_draw();
            if p >= 1.0 {
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
    }

    /// Swaps the active texture in-place for live animated scenes (keeps any ongoing transition
    /// running so transitions reveal an already-animating scene).
    pub fn update_live_frame(&self, texture: &gdk::Texture, fit: Fit, nearest: bool) {
        let imp = self.imp();
        imp.fit.set(fit);
        imp.current_nearest.set(nearest);
        imp.current.replace(Some(texture.clone()));
        self.queue_draw();
    }
}

/// One frame's drawing context.
struct Frame<'a> {
    s: &'a gtk4::Snapshot,
    fit: Fit,
    w: f32,
    h: f32,
    cur_filter: gsk::ScalingFilter,
    prev_filter: gsk::ScalingFilter,
}

impl Frame<'_> {
    fn bounds(&self) -> graphene::Rect {
        graphene::Rect::new(0.0, 0.0, self.w, self.h)
    }

    fn paint(&self, tex: &gdk::Texture, filter: gsk::ScalingFilter) {
        let (tw, th) = (tex.width() as f32, tex.height() as f32);
        let rect = match self.fit {
            Fit::Fill => self.bounds(),
            fit => {
                let (sx, sy) = (self.w / tw, self.h / th);
                let k = if fit == Fit::Contain {
                    sx.min(sy)
                } else {
                    sx.max(sy)
                };
                let (rw, rh) = (tw * k, th * k);
                graphene::Rect::new((self.w - rw) / 2.0, (self.h - rh) / 2.0, rw, rh)
            }
        };
        self.s.append_scaled_texture(tex, filter, &rect);
    }

    /// Paints scaled by `k` around the centre.
    fn paint_scaled(&self, tex: &gdk::Texture, filter: gsk::ScalingFilter, k: f32) {
        if (k - 1.0).abs() < 1e-4 {
            return self.paint(tex, filter);
        }
        self.s.save();
        self.s
            .translate(&graphene::Point::new(self.w / 2.0, self.h / 2.0));
        self.s.scale(k, k);
        self.s
            .translate(&graphene::Point::new(-self.w / 2.0, -self.h / 2.0));
        self.paint(tex, filter);
        self.s.restore();
    }

    fn paint_offset(&self, tex: &gdk::Texture, filter: gsk::ScalingFilter, x: f32, y: f32) {
        self.s.save();
        self.s.translate(&graphene::Point::new(x, y));
        self.paint(tex, filter);
        self.s.restore();
    }

    fn with_opacity(&self, opacity: f32, draw: impl FnOnce()) {
        if opacity >= 0.999 {
            return draw();
        }
        if opacity <= 0.001 {
            return;
        }
        self.s.push_opacity(opacity as f64);
        draw();
        self.s.pop();
    }

    fn transition(&self, kind: Kind, prev: &gdk::Texture, cur: &gdk::Texture, p: f32) {
        let (w, h) = (self.w, self.h);
        match kind {
            Kind::Fade => {
                self.paint(prev, self.prev_filter);
                self.with_opacity(ease_in_out(p), || self.paint(cur, self.cur_filter));
            }
            Kind::Zoom => {
                let e = ease_in_out(p);
                self.paint_scaled(cur, self.cur_filter, 1.0 + 0.07 * (1.0 - e));
                self.with_opacity(1.0 - e, || {
                    self.paint_scaled(prev, self.prev_filter, 1.0 + 0.14 * e)
                });
            }
            Kind::Circle { x, y } => {
                let e = ease_in_out(p);
                let (cx, cy) = (x * w, y * h);
                let reach = [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)]
                    .iter()
                    .map(|(px, py)| ((px - cx).powi(2) + (py - cy).powi(2)).sqrt())
                    .fold(0.0, f32::max);
                let r = e * reach;
                self.paint(prev, self.prev_filter);
                if r > 0.5 {
                    let circle = gsk::RoundedRect::from_rect(
                        graphene::Rect::new(cx - r, cy - r, 2.0 * r, 2.0 * r),
                        r,
                    );
                    self.s.push_rounded_clip(&circle);
                    self.paint_scaled(cur, self.cur_filter, 1.0 + 0.06 * (1.0 - e));
                    self.s.pop();
                }
            }
            Kind::Wipe { angle } => {
                let e = ease_in_out(p);
                let (dx, dy) = (angle.cos(), angle.sin());
                let half = (dx.abs() * w + dy.abs() * h) / 2.0;
                let feather = half * 0.45;
                // Revealed where the distance along (dx, dy) is below `edge`, fading over `feather`.
                let edge = -half - feather + e * (2.0 * half + feather);
                let (cx, cy) = (w / 2.0, h / 2.0);
                let start = graphene::Point::new(cx + dx * edge, cy + dy * edge);
                let end =
                    graphene::Point::new(cx + dx * (edge + feather), cy + dy * (edge + feather));
                self.paint(prev, self.prev_filter);
                self.s.push_mask(gsk::MaskMode::Alpha);
                self.s.append_linear_gradient(
                    &self.bounds(),
                    &start,
                    &end,
                    &[
                        gsk::ColorStop::new(0.0, gdk::RGBA::new(1.0, 1.0, 1.0, 1.0)),
                        gsk::ColorStop::new(1.0, gdk::RGBA::new(1.0, 1.0, 1.0, 0.0)),
                    ],
                );
                self.s.pop();
                self.paint(cur, self.cur_filter);
                self.s.pop();
            }
            Kind::Blinds { vertical, count } => {
                let n = count.max(1) as f32;
                let stagger = 0.6 / n;
                self.paint(prev, self.prev_filter);
                for i in 0..count {
                    let local =
                        (p * (1.0 + (n - 1.0) * stagger) - i as f32 * stagger).clamp(0.0, 1.0);
                    let l = ease_out(local);
                    if l <= 0.0 {
                        continue;
                    }
                    let rect = if vertical {
                        let sw = w / n;
                        graphene::Rect::new(i as f32 * sw, 0.0, sw * l + 1.0, h)
                    } else {
                        let sh = h / n;
                        graphene::Rect::new(0.0, i as f32 * sh, w, sh * l + 1.0)
                    };
                    self.s.push_clip(&rect);
                    self.paint(cur, self.cur_filter);
                    self.s.pop();
                }
            }
            Kind::Tiles { seed, flip } => {
                let cols = 16usize;
                let rows = ((cols as f32 * h / w).round() as usize).max(1);
                let (tw, th) = (w / cols as f32, h / rows as f32);
                self.paint(prev, self.prev_filter);
                for r in 0..rows {
                    for c in 0..cols {
                        let col = if flip { cols - 1 - c } else { c };
                        let diag = (col as f32 / cols as f32 + r as f32 / rows as f32) / 2.0;
                        let jitter = hash01(seed, (r * cols + c) as u64);
                        let delay = diag * 0.55 + jitter * 0.2;
                        let local = ((p - delay) / 0.25).clamp(0.0, 1.0);
                        if local <= 0.0 {
                            continue;
                        }
                        let k = ease_out_back(local).max(0.0);
                        let (x, y) = (c as f32 * tw, r as f32 * th);
                        let (gw, gh) = (tw * k + 0.5, th * k + 0.5);
                        let rect =
                            graphene::Rect::new(x + (tw - gw) / 2.0, y + (th - gh) / 2.0, gw, gh);
                        self.s.push_clip(&rect);
                        self.with_opacity(ease_out(local), || self.paint(cur, self.cur_filter));
                        self.s.pop();
                    }
                }
            }
            Kind::Push { dx, dy } => {
                let e = ease_in_out_cubic(p);
                // Old picture drifts a third of the way and darkens beneath the incoming one.
                self.paint_offset(prev, self.prev_filter, -dx * w * 0.33 * e, -dy * h * 0.33 * e);
                self.s
                    .append_color(&gdk::RGBA::new(0.0, 0.0, 0.0, 0.45 * e), &self.bounds());
                self.paint_offset(cur, self.cur_filter, dx * w * (1.0 - e), dy * h * (1.0 - e));
            }
        }
    }
}

fn ease_in_out(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

fn ease_in_out_cubic(t: f32) -> f32 {
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

/// Overshoots slightly before settling, for the tile pop.
fn ease_out_back(t: f32) -> f32 {
    let c1 = 1.4;
    let c3 = c1 + 1.0;
    1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
}

fn splitmix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

fn hash01(seed: u64, i: u64) -> f32 {
    (splitmix(seed ^ i.wrapping_mul(0x9E37_79B9_7F4A_7C15)) >> 40) as f32 / (1u64 << 24) as f32
}

/// Tiny PRNG; transitions only need variety, not quality.
struct Rng(u64);

impl Rng {
    fn seeded() -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0);
        Self(splitmix(nanos))
    }

    fn next(&mut self) -> u64 {
        self.0 = splitmix(self.0);
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * hash01(self.next(), 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_named_random_and_none() {
        assert_eq!(Transition::pick("none"), None);
        assert!(matches!(
            Transition::pick("circle").map(|t| t.kind),
            Some(Kind::Circle { .. })
        ));
        for _ in 0..20 {
            let t = Transition::pick("random").expect("random gives a transition");
            assert!(t.duration() > Duration::ZERO);
        }
    }

    #[test]
    fn easings_start_at_zero_and_land_on_one() {
        for f in [ease_in_out, ease_in_out_cubic, ease_out, ease_out_back] {
            assert!(f(0.0).abs() < 1e-5);
            assert!((f(1.0) - 1.0).abs() < 1e-5);
        }
        assert_eq!(Fit::parse("Contain"), Fit::Contain);
        assert_eq!(Fit::parse("tile"), Fit::Cover);
    }
}
