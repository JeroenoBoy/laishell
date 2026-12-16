//! Emoji and symbol glyphs of the emoji board, drawn to pixels once and kept for the session.
//!
//! Drawing a colour emoji the first time decodes a large bitmap from the emoji font and
//! scales it down: 1–2.5 ms per glyph, on the UI thread, inside GTK. A tab of the board shows
//! a few hundred of them, so it opened in about half a second. Here each glyph is drawn once
//! into a shared texture sheet (see `icon_sheet`), in the background shortly after start-up,
//! and the board shows those pixels instead of laying out text.
//!
//! The pixels depend on the font, the text colour (for plain symbols) and the screen scale.
//! Glyphs are kept per look, for the two most recent looks (after a theme switch, or with
//! monitors of different scales), and drawn again as needed.

use super::icon_sheet;
use gtk4::prelude::*;
use gtk4::{gdk, glib, pango};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

/// Font size of `.emoji-glyph` in the theme.
const GLYPH_PX: f64 = 28.0;
/// Font size and weight of `.emoji-text` in the theme.
const TEXT_PX: f64 = 15.0;
const TEXT_WEIGHT: pango::Weight = pango::Weight::Semibold;
/// Background drawing works in slices this long, so the main loop stays responsive.
const SLICE: Duration = Duration::from_millis(8);
/// Jobs per step of background work (glyphs per texture sheet).
const BATCH: usize = 6;
/// Looks whose glyphs are kept.
const LOOKS: usize = 2;

type Set = HashMap<String, gdk::Paintable>;

enum Job {
    /// Draw a glyph into the cache.
    Glyph(String),
    /// Lay out a text emoticon once, so Pango has found and loaded its fonts.
    Text(String),
}

#[derive(Default)]
struct Cache {
    /// Drawn glyphs per look (font, colour and scale), most recently used last.
    sets: Vec<(String, Set)>,
    /// Background work still to do.
    queue: VecDeque<Job>,
    running: bool,
}

thread_local! {
    static CACHE: RefCell<Cache> = RefCell::new(Cache::default());
}

/// What the glyphs look like in `widget`'s style at `scale`.
struct Look {
    font: pango::FontDescription,
    color: gdk::RGBA,
    scale: i32,
    key: String,
}

fn look(widget: &gtk4::Widget, scale: i32) -> Look {
    let mut font = widget
        .pango_context()
        .font_description()
        .unwrap_or_default();
    font.set_absolute_size(GLYPH_PX * pango::SCALE as f64);
    let color = widget.color();
    let scale = scale.max(1);
    let key = format!("{font}|{color}|{scale}");
    Look {
        font,
        color,
        scale,
        key,
    }
}

/// The glyphs drawn with `look`, made the most recently used set.
fn set_for<'a>(cache: &'a mut Cache, look: &Look) -> &'a mut Set {
    match cache.sets.iter().position(|(k, _)| *k == look.key) {
        Some(i) => {
            let set = cache.sets.remove(i);
            cache.sets.push(set);
        }
        None => {
            if cache.sets.len() >= LOOKS {
                cache.sets.remove(0);
            }
            cache.sets.push((look.key.clone(), Set::new()));
        }
    }
    &mut cache.sets.last_mut().expect("a set was just pushed").1
}

/// Draws those of `texts` not drawn with `look` yet into one sheet.
fn draw_missing(cache: &mut Cache, widget: &gtk4::Widget, look: &Look, texts: &[&str]) {
    let have = set_for(cache, look);
    let mut missing: Vec<&str> = texts
        .iter()
        .copied()
        .filter(|t| !have.contains_key(*t))
        .collect();
    missing.sort_unstable();
    missing.dedup();
    if missing.is_empty() {
        return;
    }
    let Some(renderer) = icon_sheet::offscreen_renderer() else {
        return;
    };
    let layouts: Vec<(pango::Layout, pango::Rectangle)> = missing
        .iter()
        .map(|text| {
            let layout = widget.create_pango_layout(Some(text));
            layout.set_font_description(Some(&look.font));
            let (_, logical) = layout.pixel_extents();
            (layout, logical)
        })
        .collect();
    let sizes: Vec<(i32, i32)> = layouts
        .iter()
        .map(|(_, r)| (r.width().max(1), r.height().max(1)))
        .collect();
    let scale = look.scale as f32;
    let drawn = icon_sheet::draw_sheets(&renderer, &sizes, look.scale, |i, snap| {
        let (layout, logical) = &layouts[i];
        snap.scale(scale, scale);
        snap.translate(&gtk4::graphene::Point::new(
            -logical.x() as f32,
            -logical.y() as f32,
        ));
        snap.append_layout(layout, &look.color);
    });
    let set = set_for(cache, look);
    for (text, paintable) in missing.into_iter().zip(drawn) {
        set.insert(text.to_string(), paintable);
    }
}

/// The pixels of each of `texts` as drawn in `widget` at `scale`, drawing those not cached yet
/// (all in one pass). `None` for a text that could not be drawn.
pub fn glyphs(
    widget: &impl IsA<gtk4::Widget>,
    scale: i32,
    texts: &[&str],
) -> Vec<Option<gdk::Paintable>> {
    let widget = widget.upcast_ref::<gtk4::Widget>();
    let look = look(widget, scale);
    CACHE.with(|c| {
        let mut cache = c.borrow_mut();
        draw_missing(&mut cache, widget, &look, texts);
        let set = set_for(&mut cache, &look);
        texts.iter().map(|t| set.get(*t).cloned()).collect()
    })
}

/// Prepares the board in the background, a slice at a time while the main loop is idle:
/// draws every glyph of `glyphs`, and lays out every text emoticon of `texts` once (finding
/// fonts for their unusual characters among all installed fonts is what makes that tab slow
/// to show the first time). Waits while `widget` is on screen, where the slices would compete
/// with animation frames.
pub fn prewarm(widget: &impl IsA<gtk4::Widget>, glyphs: Vec<String>, texts: Vec<String>) {
    let start = CACHE.with(|c| {
        let mut cache = c.borrow_mut();
        cache.queue.extend(glyphs.into_iter().map(Job::Glyph));
        cache.queue.extend(texts.into_iter().map(Job::Text));
        !std::mem::replace(&mut cache.running, true)
    });
    if start {
        let weak = widget.upcast_ref::<gtk4::Widget>().downgrade();
        schedule(weak, Duration::from_millis(500));
    }
}

fn schedule(weak: glib::WeakRef<gtk4::Widget>, delay: Duration) {
    glib::timeout_add_local_full(delay, glib::Priority::LOW, move || {
        tick(&weak);
        glib::ControlFlow::Break
    });
}

/// One slice of background work.
fn tick(weak: &glib::WeakRef<gtk4::Widget>) {
    let Some(widget) = weak.upgrade() else {
        CACHE.with(|c| c.borrow_mut().running = false);
        return;
    };
    if widget.is_mapped() {
        schedule(weak.clone(), Duration::from_millis(500));
        return;
    }
    let look = look(&widget, widget.scale_factor());
    let mut text_font = look.font.clone();
    text_font.set_absolute_size(TEXT_PX * pango::SCALE as f64);
    text_font.set_weight(TEXT_WEIGHT);
    let started = Instant::now();
    let more = CACHE.with(|c| {
        let mut cache = c.borrow_mut();
        while started.elapsed() < SLICE {
            let mut batch = Vec::with_capacity(BATCH);
            for _ in 0..BATCH {
                match cache.queue.pop_front() {
                    Some(Job::Glyph(g)) => batch.push(g),
                    Some(Job::Text(t)) => {
                        let layout = widget.create_pango_layout(Some(&t));
                        layout.set_font_description(Some(&text_font));
                        let _ = layout.pixel_size();
                    }
                    None => break,
                }
            }
            let refs: Vec<&str> = batch.iter().map(String::as_str).collect();
            draw_missing(&mut cache, &widget, &look, &refs);
            if cache.queue.is_empty() {
                break;
            }
        }
        cache.running = !cache.queue.is_empty();
        cache.running
    });
    if more {
        schedule(weak.clone(), Duration::from_millis(1));
    }
}
