//! Rasterises a batch of icons into one GPU texture in a single render pass.
//!
//! GTK 4.20+ draws SVG icons as vector paths, and re-rasterises those paths every frame the
//! icon moves, scales or fades: with a launcher full of app icons, every animation frame
//! redraws dozens of SVGs (20–60 ms). Drawing them once to pixels, the way GTK used to load
//! icons, makes a moving icon a plain textured quad.
//!
//! The same sheets hold pre-drawn colour emoji (see `glyph_cache`): decoding a colour emoji
//! from its font costs 1–2 ms, far more than drawing its pixels.

use gtk4::prelude::*;
use gtk4::subclass::prelude::*;
use gtk4::{gdk, glib, graphene};
use std::cell::{Cell, RefCell};

/// Transparent gap around each cell, so filtering at a cell's edge never samples its neighbour.
const PAD: f32 = 2.0;
/// Keep sheets inside the texture size every GPU supports.
const MAX_SHEET_PX: f32 = 8192.0;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct SheetIcon {
        pub sheet: RefCell<Option<gdk::Texture>>,
        /// Top-left of the icon's cell in the sheet, in pixels.
        pub origin: Cell<(f32, f32)>,
        /// Size of the cell in pixels (`size × scale`).
        pub cell: Cell<(f32, f32)>,
        /// Logical size.
        pub size: Cell<(i32, i32)>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for SheetIcon {
        const NAME: &'static str = "LaiSheetIcon";
        type Type = super::SheetIcon;
        type Interfaces = (gdk::Paintable,);
    }

    impl ObjectImpl for SheetIcon {}

    impl PaintableImpl for SheetIcon {
        fn snapshot(&self, snapshot: &gdk::Snapshot, width: f64, height: f64) {
            let Some(snapshot) = snapshot.downcast_ref::<gtk4::Snapshot>() else {
                return;
            };
            let Some(sheet) = self.sheet.borrow().clone() else {
                return;
            };
            let (cw, ch) = self.cell.get();
            let (ox, oy) = self.origin.get();
            let (sx, sy) = (width as f32 / cw, height as f32 / ch);
            snapshot.push_clip(&graphene::Rect::new(0.0, 0.0, width as f32, height as f32));
            snapshot.append_texture(
                &sheet,
                &graphene::Rect::new(
                    -ox * sx,
                    -oy * sy,
                    sheet.width() as f32 * sx,
                    sheet.height() as f32 * sy,
                ),
            );
            snapshot.pop();
        }

        fn intrinsic_width(&self) -> i32 {
            self.size.get().0
        }

        fn intrinsic_height(&self) -> i32 {
            self.size.get().1
        }

        fn flags(&self) -> gdk::PaintableFlags {
            gdk::PaintableFlags::STATIC_SIZE | gdk::PaintableFlags::STATIC_CONTENTS
        }
    }
}

glib::wrapper! {
    /// One icon: a cell of a shared sheet texture.
    pub struct SheetIcon(ObjectSubclass<imp::SheetIcon>) @implements gdk::Paintable;
}

impl SheetIcon {
    fn new(sheet: &gdk::Texture, origin: (f32, f32), cell: (f32, f32), size: (i32, i32)) -> Self {
        let icon: Self = glib::Object::new();
        let imp = icon.imp();
        *imp.sheet.borrow_mut() = Some(sheet.clone());
        imp.origin.set(origin);
        imp.cell.set(cell);
        imp.size.set(size);
        icon
    }
}

/// Draws `icons` (logical `size`, at the screen's `scale`) to pixels with `renderer`, and
/// returns one paintable per icon in the same order. `None` when there is no renderer yet
/// (the window was never shown): use the icons as they are.
pub fn rasterize(
    renderer: Option<&gtk4::gsk::Renderer>,
    icons: &[gdk::Paintable],
    size: i32,
    scale: i32,
) -> Option<Vec<gdk::Paintable>> {
    let renderer = renderer.filter(|r| r.is_realized())?;
    let px = (size * scale.max(1)) as f64;
    let sizes = vec![(size, size); icons.len()];
    Some(draw_sheets(renderer, &sizes, scale, |i, snap| {
        icons[i].snapshot(snap, px, px)
    }))
}

/// Draws `sizes.len()` cells (each its logical size, at `scale`) into as few textures as
/// possible, and returns one paintable per cell. `draw(i, snapshot)` draws cell `i` at the
/// snapshot's origin, in pixels.
pub fn draw_sheets(
    renderer: &gtk4::gsk::Renderer,
    sizes: &[(i32, i32)],
    scale: i32,
    draw: impl Fn(usize, &gtk4::Snapshot),
) -> Vec<gdk::Paintable> {
    let scale = scale.max(1) as f32;
    let max_w = sizes.iter().map(|s| s.0).max().unwrap_or(1).max(1) as f32;
    let max_h = sizes.iter().map(|s| s.1).max().unwrap_or(1).max(1) as f32;
    let (stride_x, stride_y) = (max_w * scale + 2.0 * PAD, max_h * scale + 2.0 * PAD);
    let cols = ((MAX_SHEET_PX / stride_x).floor() as usize).clamp(1, 16);
    let max_rows = ((MAX_SHEET_PX / stride_y).floor() as usize).max(1);
    let mut out = Vec::with_capacity(sizes.len());
    let mut base = 0;
    for chunk in sizes.chunks(cols * max_rows) {
        let rows = chunk.len().div_ceil(cols);
        let snap = gtk4::Snapshot::new();
        let origin = |i: usize| {
            (
                (i % cols) as f32 * stride_x + PAD,
                (i / cols) as f32 * stride_y + PAD,
            )
        };
        for i in 0..chunk.len() {
            let (x, y) = origin(i);
            snap.save();
            snap.translate(&graphene::Point::new(x, y));
            draw(base + i, &snap);
            snap.restore();
        }
        let viewport =
            graphene::Rect::new(0.0, 0.0, cols as f32 * stride_x, rows as f32 * stride_y);
        let sheet = snap
            .to_node()
            .map(|node| renderer.render_texture(node, Some(&viewport)));
        for (i, &(w, h)) in chunk.iter().enumerate() {
            let cell = (w as f32 * scale, h as f32 * scale);
            out.push(match &sheet {
                Some(sheet) => SheetIcon::new(sheet, origin(i), cell, (w, h)).upcast(),
                // Nothing was drawn: an empty cell of the right size.
                None => gdk::Paintable::new_empty(w, h),
            });
        }
        base += chunk.len();
    }
    out
}

/// A software renderer that needs no window, kept for the session. It works before the
/// overlay was ever shown, and its textures are plain memory any renderer can upload.
pub fn offscreen_renderer() -> Option<gtk4::gsk::Renderer> {
    struct Owned(Option<gtk4::gsk::Renderer>);
    impl Drop for Owned {
        /// GSK aborts when a renderer is dropped while still realized.
        fn drop(&mut self) {
            if let Some(r) = self.0.take() {
                r.unrealize();
            }
        }
    }
    thread_local! {
        static RENDERER: RefCell<Owned> = const { RefCell::new(Owned(None)) };
    }
    RENDERER.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.0.is_none() {
            let r: gtk4::gsk::Renderer = gtk4::gsk::CairoRenderer::new().upcast();
            r.realize(None).ok()?;
            slot.0 = Some(r);
        }
        slot.0.clone()
    })
}
