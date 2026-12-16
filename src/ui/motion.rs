//! A one-child container that can draw its child moved, scaled, faded or blurred.
//!
//! The pose only changes how the child is drawn (a transform / opacity / blur node around it),
//! never its style or size, so animating it costs one repaint per frame: no CSS restyle and no
//! relayout of what is inside.

use gtk4::prelude::*;
use gtk4::subclass::prelude::*;
use gtk4::{glib, graphene};
use std::cell::{Cell, RefCell};

/// How the child is drawn. [`Pose::REST`] draws it as laid out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    pub opacity: f64,
    /// Offset in pixels.
    pub dx: f64,
    pub dy: f64,
    /// Scale around the centre.
    pub scale: f64,
    /// Blur radius in pixels.
    pub blur: f64,
}

impl Pose {
    pub const REST: Self = Self {
        opacity: 1.0,
        dx: 0.0,
        dy: 0.0,
        scale: 1.0,
        blur: 0.0,
    };

    /// Invisible, otherwise at rest.
    pub const HIDDEN: Self = Self {
        opacity: 0.0,
        ..Self::REST
    };

    pub fn dx(self, dx: f64) -> Self {
        Self { dx, ..self }
    }
    pub fn dy(self, dy: f64) -> Self {
        Self { dy, ..self }
    }
    pub fn scale(self, scale: f64) -> Self {
        Self { scale, ..self }
    }
    pub fn blur(self, blur: f64) -> Self {
        Self { blur, ..self }
    }

    fn lerp(a: Self, b: Self, t: f64) -> Self {
        let l = |x: f64, y: f64| x + (y - x) * t;
        Self {
            opacity: l(a.opacity, b.opacity).clamp(0.0, 1.0),
            dx: l(a.dx, b.dx),
            dy: l(a.dy, b.dy),
            scale: l(a.scale, b.scale),
            blur: l(a.blur, b.blur).max(0.0),
        }
    }

    fn is_rest(&self) -> bool {
        self.opacity >= 0.999
            && self.dx.abs() < 0.01
            && self.dy.abs() < 0.01
            && (self.scale - 1.0).abs() < 0.0001
            && self.blur < 0.05
    }
}

impl Default for Pose {
    fn default() -> Self {
        Self::REST
    }
}

/// Timing curves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ease {
    /// Fast start, long soft landing (quint out).
    Out,
    /// Settles a little past the end and back.
    Back,
    /// Accelerates away (cubic in), for leaving.
    In,
}

impl Ease {
    pub fn apply(self, t: f64) -> f64 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Self::Out => 1.0 - (1.0 - t).powi(5),
            Self::Back => {
                const C1: f64 = 1.3;
                const C3: f64 = C1 + 1.0;
                let u = t - 1.0;
                1.0 + C3 * u.powi(3) + C1 * u.powi(2)
            }
            Self::In => t.powi(3),
        }
    }
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Motion {
        pub pose: Cell<Pose>,
        pub tick: RefCell<Option<gtk4::TickCallbackId>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Motion {
        const NAME: &'static str = "LaiMotion";
        type Type = super::Motion;
        type ParentType = gtk4::Widget;

        fn class_init(klass: &mut Self::Class) {
            klass.set_layout_manager_type::<gtk4::BinLayout>();
        }
    }

    impl ObjectImpl for Motion {
        fn dispose(&self) {
            if let Some(id) = self.tick.take() {
                id.remove();
            }
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for Motion {
        // Expand like the child, so wrapping a widget never changes the layout.
        fn compute_expand(&self, hexpand: &mut bool, vexpand: &mut bool) {
            if let Some(child) = self.obj().first_child() {
                *hexpand = child.compute_expand(gtk4::Orientation::Horizontal);
                *vexpand = child.compute_expand(gtk4::Orientation::Vertical);
            }
        }

        fn snapshot(&self, snapshot: &gtk4::Snapshot) {
            let obj = self.obj();
            let Some(child) = obj.first_child() else {
                return;
            };
            let p = self.pose.get();
            if p.is_rest() {
                obj.snapshot_child(&child, snapshot);
                return;
            }
            if p.opacity <= 0.001 {
                return;
            }
            let mut pops = 0;
            if p.opacity < 0.999 {
                snapshot.push_opacity(p.opacity);
                pops += 1;
            }
            if p.blur >= 0.05 {
                snapshot.push_blur(p.blur);
                pops += 1;
            }
            let (cx, cy) = (obj.width() as f32 / 2.0, obj.height() as f32 / 2.0);
            snapshot.save();
            snapshot.translate(&graphene::Point::new(cx + p.dx as f32, cy + p.dy as f32));
            snapshot.scale(p.scale as f32, p.scale as f32);
            snapshot.translate(&graphene::Point::new(-cx, -cy));
            obj.snapshot_child(&child, snapshot);
            snapshot.restore();
            for _ in 0..pops {
                snapshot.pop();
            }
        }
    }
}

glib::wrapper! {
    pub struct Motion(ObjectSubclass<imp::Motion>)
        @extends gtk4::Widget,
        @implements gtk4::Accessible, gtk4::Buildable, gtk4::ConstraintTarget;
}

impl Motion {
    pub fn new(child: &impl IsA<gtk4::Widget>) -> Self {
        let motion: Self = glib::Object::new();
        child.set_parent(&motion);
        motion
    }

    pub fn pose(&self) -> Pose {
        self.imp().pose.get()
    }

    /// Jumps to `pose`, stopping any animation.
    pub fn set_pose(&self, pose: Pose) {
        self.stop();
        self.put(pose);
    }

    fn put(&self, pose: Pose) {
        if self.imp().pose.replace(pose) != pose {
            self.queue_draw();
        }
    }

    pub fn stop(&self) {
        if let Some(id) = self.imp().tick.take() {
            id.remove();
        }
    }

    /// Animates from the current pose to `to`.
    ///
    /// The first frame after this call only shows the start pose; the clock starts on the
    /// next one. That first frame is often a slow one (a page just built, a window just
    /// mapped), and counting it would make the animation skip its opening.
    pub fn animate_to(&self, to: Pose, duration_ms: f64, delay_ms: f64, ease: Ease) {
        self.stop();
        let from = self.pose();
        if duration_ms <= 0.0 || from == to {
            self.put(to);
            return;
        }
        let start: Cell<Option<i64>> = Cell::new(None);
        let primed = Cell::new(false);
        let id = self.add_tick_callback(move |w, clock| {
            let now = clock.frame_time();
            if !primed.replace(true) {
                return glib::ControlFlow::Continue;
            }
            let t0 = start.get().unwrap_or_else(|| {
                start.set(Some(now));
                now
            });
            let elapsed = (now - t0) as f64 / 1000.0 - delay_ms;
            let t = (elapsed / duration_ms).clamp(0.0, 1.0);
            w.put(Pose::lerp(from, to, ease.apply(t)));
            if t >= 1.0 {
                // Finished: forget the id (it must not be removed a second time).
                drop(w.imp().tick.take());
                return glib::ControlFlow::Break;
            }
            glib::ControlFlow::Continue
        });
        *self.imp().tick.borrow_mut() = Some(id);
    }

    /// Starts at `from` and animates to rest.
    pub fn animate_in(&self, from: Pose, duration_ms: f64, delay_ms: f64, ease: Ease) {
        self.set_pose(from);
        self.animate_to(Pose::REST, duration_ms, delay_ms, ease);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eases_start_and_end_in_place() {
        for e in [Ease::Out, Ease::Back, Ease::In] {
            assert!(e.apply(0.0).abs() < 1e-9);
            assert!((e.apply(1.0) - 1.0).abs() < 1e-9);
        }
        // Back overshoots on its way in.
        assert!((0..100).any(|i| Ease::Back.apply(i as f64 / 100.0) > 1.0));
    }

    #[test]
    fn lerp_clamps_opacity() {
        let p = Pose::lerp(Pose::HIDDEN, Pose::REST, 1.2);
        assert_eq!(p.opacity, 1.0);
    }
}
