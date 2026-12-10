//! Custom layout for the Wi-Fi module, built keyboard-first.
//!
//! Two kinds of content:
//!
//! - The **header** (`CommandModule::header_items`): a status card and a strip of shortcut
//!   buttons, each showing its key. It is not part of `j/k` navigation; the keys (or a click)
//!   run the buttons.
//! - The **list** (the module's items): what `j/k` moves through. Each item names its *role*
//!   in `meta["wifi"]`:
//!   - `hero`: a status card that is also selectable (the network in use);
//!   - `row`: a network / VPN row; consecutive rows of one `section` share a card;
//!   - `detail`: a `key  value` line; consecutive details of one section share a card.
//!
//! The highlighted item shows the keys that act on it (`meta["keys"]`, see [`KEY_SEP`]).
//! While filtering, the header is hidden and every match is a plain row in one card.

use crate::modules::{BadgeStyle, ModuleItem};
use gtk4::prelude::*;
use std::rc::Rc;

/// Separates entries in `meta["facts"]` (`"Label\tValue\nLabel\tValue"`).
pub const FACT_SEP: char = '\n';
pub const FACT_KV: char = '\t';
/// Separates entries in `meta["keys"]` (`"↵ connect|l details|d forget"`): a key, a space,
/// then what it does.
pub const KEY_SEP: char = '|';

/// What the overlay needs back: top-level widgets to append, and one widget per list item
/// (in item order) for selection highlighting and scrolling.
pub struct WifiBody {
    pub blocks: Vec<gtk4::Widget>,
    pub item_widgets: Vec<gtk4::Widget>,
}

fn role(item: &ModuleItem) -> &str {
    item.meta.get("wifi").map(String::as_str).unwrap_or("row")
}

fn section(item: &ModuleItem) -> Option<&str> {
    item.meta.get("section").map(String::as_str)
}

fn signal(item: &ModuleItem) -> Option<u8> {
    item.meta.get("signal").and_then(|s| s.parse().ok())
}

fn flag(item: &ModuleItem, key: &str) -> bool {
    item.meta.get(key).is_some_and(|v| v == "1")
}

fn label(text: &str, class: &str) -> gtk4::Label {
    let l = gtk4::Label::new(Some(text));
    l.add_css_class(class);
    l.set_xalign(0.0);
    l
}

fn keycap(key: &str) -> gtk4::Label {
    let k = gtk4::Label::new(Some(key));
    k.add_css_class("wifi-key");
    k.set_valign(gtk4::Align::Center);
    k
}

/// Four rising bars, `level` of them lit (0 = out of range: all dim).
fn signal_bars(signal: Option<u8>, large: bool) -> gtk4::Box {
    let lit = match signal {
        None | Some(0) => 0,
        Some(75..) => 4,
        Some(50..) => 3,
        Some(25..) => 2,
        Some(_) => 1,
    };
    let (step, width, gap) = if large { (9, 7, 4) } else { (4, 4, 2) };
    let bars = gtk4::Box::new(gtk4::Orientation::Horizontal, gap);
    bars.add_css_class("wifi-bars");
    if large {
        bars.add_css_class("large");
    }
    bars.set_valign(gtk4::Align::Center);
    bars.set_halign(gtk4::Align::Center);
    for i in 0..4 {
        let bar = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        bar.add_css_class("wifi-bar");
        if i < lit {
            bar.add_css_class("lit");
        }
        bar.set_size_request(width, step * (i + 1) + step / 2);
        bar.set_valign(gtk4::Align::End);
        bars.append(&bar);
    }
    bars
}

/// The leading mark of a row or card: signal bars when the item has a signal, else its glyph.
fn lead(item: &ModuleItem, large: bool) -> gtk4::Box {
    let lead = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    lead.add_css_class(if large { "wifi-hero-mark" } else { "wifi-row-lead" });
    lead.set_valign(gtk4::Align::Center);
    if item.meta.contains_key("signal") {
        lead.append(&signal_bars(signal(item), large));
    } else {
        let glyph = gtk4::Label::new(Some(&item.icon));
        glyph.add_css_class(if large {
            "wifi-hero-glyph"
        } else {
            "wifi-row-glyph"
        });
        if flag(item, "on") {
            glyph.add_css_class("on");
        }
        glyph.set_valign(gtk4::Align::Center);
        glyph.set_halign(gtk4::Align::Center);
        // Fill the mark's square so the glyph sits in its middle (no vexpand: it would
        // propagate up and stretch the card).
        glyph.set_size_request(if large { 64 } else { 30 }, if large { 64 } else { -1 });
        lead.append(&glyph);
    }
    lead
}

fn badge(item: &ModuleItem) -> Option<gtk4::Label> {
    let text = item.badge.as_ref()?;
    let lbl = gtk4::Label::new(Some(text));
    lbl.add_css_class("item-badge");
    match item.badge_style {
        BadgeStyle::Normal => {}
        BadgeStyle::Active => lbl.add_css_class("active"),
        BadgeStyle::Accent => lbl.add_css_class("accent"),
        BadgeStyle::Warning => lbl.add_css_class("warning"),
        BadgeStyle::Danger => lbl.add_css_class("danger"),
    }
    lbl.set_valign(gtk4::Align::Center);
    Some(lbl)
}

/// The keys acting on the highlighted item; hidden on other items by CSS.
fn key_hints(item: &ModuleItem) -> Option<gtk4::Box> {
    let keys = item.meta.get("keys")?;
    let strip = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
    strip.add_css_class("wifi-hints");
    strip.set_valign(gtk4::Align::Center);
    for entry in keys.split(KEY_SEP) {
        let (key, what) = entry.split_once(' ').unwrap_or((entry, ""));
        let hint = gtk4::Box::new(gtk4::Orientation::Horizontal, 5);
        hint.append(&keycap(key));
        if !what.is_empty() {
            hint.append(&label(what, "wifi-hint-text"));
        }
        strip.append(&hint);
    }
    Some(strip)
}

fn clickable(widget: &impl IsA<gtk4::Widget>, on_click: impl Fn() + 'static) {
    let click = gtk4::GestureClick::new();
    click.connect_released(move |_, _, _, _| on_click());
    widget.add_controller(click);
}

fn mark(widget: &impl IsA<gtk4::Widget>, selected: bool) {
    if selected {
        widget.add_css_class("selected");
    }
}

// ---------------------------------------------------------------- hero

fn build_hero(item: &ModuleItem, selectable: bool) -> gtk4::Box {
    let card = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    card.add_css_class("wifi-hero");
    if selectable {
        card.add_css_class("selectable");
    }
    if flag(item, "on") {
        card.add_css_class("on");
    }

    let top = gtk4::Box::new(gtk4::Orientation::Horizontal, 18);
    top.add_css_class("wifi-hero-top");
    top.append(&lead(item, true));

    let text = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
    text.set_hexpand(true);
    text.set_valign(gtk4::Align::Center);
    if let Some(eyebrow) = item.meta.get("eyebrow") {
        text.append(&label(eyebrow, "wifi-hero-eyebrow"));
    }
    let title = label(&item.title, "wifi-hero-title");
    title.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    text.append(&title);
    if !item.subtitle.is_empty() {
        let sub = label(&item.subtitle, "wifi-hero-sub");
        sub.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        text.append(&sub);
    }
    top.append(&text);

    let side = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    side.set_valign(gtk4::Align::Center);
    if let Some(b) = badge(item) {
        b.set_halign(gtk4::Align::End);
        side.append(&b);
    }
    if let Some(h) = key_hints(item) {
        h.set_halign(gtk4::Align::End);
        side.append(&h);
    }
    top.append(&side);
    card.append(&top);

    let facts: Vec<(&str, &str)> = item
        .meta
        .get("facts")
        .map(|f| {
            f.split(FACT_SEP)
                .filter_map(|l| l.split_once(FACT_KV))
                .collect()
        })
        .unwrap_or_default();
    if !facts.is_empty() {
        let strip = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
        strip.add_css_class("wifi-hero-facts");
        strip.set_homogeneous(true);
        for (k, v) in facts {
            let fact = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
            fact.append(&label(k, "wifi-fact-key"));
            let val = label(v, "wifi-fact-value");
            val.set_ellipsize(gtk4::pango::EllipsizeMode::End);
            val.set_tooltip_text(Some(v));
            fact.append(&val);
            strip.append(&fact);
        }
        card.append(&strip);
    }
    card
}

// ---------------------------------------------------------------- back button

/// `‹ Back to Wi-Fi  [Esc]` above a sub-page.
fn build_back(item: &ModuleItem) -> gtk4::Box {
    let back = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    back.add_css_class("wifi-back");
    back.set_halign(gtk4::Align::Start);
    let arrow = gtk4::Label::new(Some("󰁍"));
    arrow.add_css_class("wifi-back-arrow");
    back.append(&arrow);
    back.append(&label(&format!("Back to {}", item.title), "wifi-back-text"));
    back.append(&keycap("Esc"));
    back.set_tooltip_text(Some("Esc"));
    back
}

// ---------------------------------------------------------------- shortcut buttons

fn build_shortcut(item: &ModuleItem) -> gtk4::Box {
    let chip = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
    chip.add_css_class("wifi-chip");
    if flag(item, "on") {
        chip.add_css_class("on");
    }
    if item.meta.get("tone").is_some_and(|t| t == "danger") {
        chip.add_css_class("danger");
    }
    if let Some(key) = item.meta.get("key") {
        chip.append(&keycap(key));
    }

    let text = gtk4::Box::new(gtk4::Orientation::Vertical, 1);
    text.set_valign(gtk4::Align::Center);
    text.set_hexpand(true);
    let title = label(&item.title, "wifi-chip-title");
    title.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    text.append(&title);
    if !item.subtitle.is_empty() {
        let sub = label(&item.subtitle, "wifi-chip-sub");
        sub.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        text.append(&sub);
    }
    chip.append(&text);

    let icon = gtk4::Label::new(Some(&item.icon));
    icon.add_css_class("wifi-chip-icon");
    icon.set_valign(gtk4::Align::Center);
    chip.append(&icon);
    chip
}

// ---------------------------------------------------------------- list rows

fn build_row(item: &ModuleItem) -> gtk4::Box {
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 14);
    row.add_css_class("wifi-row");
    if flag(item, "away") {
        row.add_css_class("away");
    }
    row.append(&lead(item, false));

    let text = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
    text.set_hexpand(true);
    text.set_valign(gtk4::Align::Center);
    let title_line = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    let title = label(&item.title, "wifi-row-title");
    title.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    title_line.append(&title);
    if flag(item, "secured") {
        let lock = gtk4::Label::new(Some("󰌾"));
        lock.add_css_class("wifi-row-lock");
        title_line.append(&lock);
    }
    text.append(&title_line);
    if !item.subtitle.is_empty() {
        let sub = label(&item.subtitle, "wifi-row-sub");
        sub.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        text.append(&sub);
    }
    row.append(&text);

    if let Some(h) = key_hints(item) {
        row.append(&h);
    }
    if let Some(b) = badge(item) {
        row.append(&b);
    }
    row
}

/// `key  value` (`title` = the value, `subtitle` = what it is).
fn build_detail(item: &ModuleItem) -> gtk4::Box {
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 14);
    row.add_css_class("wifi-row");
    row.add_css_class("wifi-detail");
    let icon = gtk4::Label::new(Some(&item.icon));
    icon.add_css_class("wifi-detail-icon");
    row.append(&icon);
    let key = label(&item.subtitle, "wifi-detail-key");
    key.set_width_chars(16);
    key.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    row.append(&key);
    let val = label(&item.title, "wifi-detail-value");
    val.set_hexpand(true);
    val.set_ellipsize(gtk4::pango::EllipsizeMode::Middle);
    val.set_tooltip_text(Some(&item.title));
    row.append(&val);
    if let Some(h) = key_hints(item) {
        row.append(&h);
    }
    row
}

// ---------------------------------------------------------------- cards

fn card(title: Option<&str>, note: Option<&str>) -> (gtk4::Box, gtk4::Box) {
    let card = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    card.add_css_class("wifi-card");
    if let Some(title) = title {
        let header = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        header.add_css_class("wifi-card-header");
        let t = label(title, "wifi-card-title");
        t.set_hexpand(true);
        header.append(&t);
        if let Some(note) = note {
            header.append(&label(note, "wifi-card-note"));
        }
        card.append(&header);
    }
    let body = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
    body.add_css_class("wifi-card-body");
    card.append(&body);
    (card, body)
}

/// Builds the Wi-Fi body: `header` (not navigable) above `items` (the visible list, in order).
pub fn build(
    header: &[ModuleItem],
    items: &[&ModuleItem],
    selected: usize,
    filtering: bool,
    on_click: Rc<dyn Fn(usize)>,
    on_key: Rc<dyn Fn(char)>,
    on_back: Rc<dyn Fn()>,
) -> WifiBody {
    let mut blocks: Vec<gtk4::Widget> = Vec::new();
    let mut item_widgets: Vec<gtk4::Widget> = Vec::with_capacity(items.len());

    // Header: status card(s), then one strip of shortcut buttons.
    // A back button first, so the way out is always in the same place.
    for item in header.iter().filter(|it| role(it) == "back") {
        let back = build_back(item);
        let cb = Rc::clone(&on_back);
        clickable(&back, move || cb());
        blocks.push(back.upcast());
    }
    let chips: Vec<&ModuleItem> = header
        .iter()
        .filter(|it| !matches!(role(it), "hero" | "back"))
        .collect();
    let mut strip: Option<gtk4::Widget> = (!chips.is_empty()).then(|| {
        let s = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        s.add_css_class("wifi-chips");
        // A full row of buttons shares the width; one or two keep their natural size.
        let fill = chips.len() >= 3;
        s.set_homogeneous(fill);
        if !fill {
            s.set_halign(gtk4::Align::Start);
        }
        for item in &chips {
            let chip = build_shortcut(item);
            chip.set_hexpand(fill);
            if let Some(key) = item.meta.get("key").and_then(|k| k.chars().next()) {
                let cb = Rc::clone(&on_key);
                clickable(&chip, move || cb(key));
            }
            s.append(&chip);
        }
        s.upcast()
    });
    let header_hero = header.iter().any(|it| role(it) == "hero");
    for item in header.iter().filter(|it| role(it) == "hero") {
        blocks.push(build_hero(item, false).upcast());
    }
    // The buttons go right under the status card; when that card is the first list item
    // (the network in use), they follow it there.
    let list_hero_first = !filtering && items.first().is_some_and(|it| role(it) == "hero");
    if header_hero || !list_hero_first {
        blocks.extend(strip.take());
    }

    if filtering {
        let (c, body) = card(Some("Matches"), Some(&items.len().to_string()));
        for (pos, item) in items.iter().enumerate() {
            let w = if role(item) == "detail" {
                build_detail(item)
            } else {
                build_row(item)
            };
            attach(&w, pos, selected, &on_click, &mut item_widgets);
            body.append(&w);
        }
        blocks.push(c.upcast());
        return WifiBody {
            blocks,
            item_widgets,
        };
    }

    let mut pos = 0;
    while pos < items.len() {
        let item = items[pos];
        if role(item) == "hero" {
            let hero = build_hero(item, true);
            attach(&hero, pos, selected, &on_click, &mut item_widgets);
            blocks.push(hero.upcast());
            blocks.extend(strip.take());
            pos += 1;
            continue;
        }
        // A card per run of same-section rows (or details).
        let kind = role(item);
        let sec = section(item);
        let run = items[pos..]
            .iter()
            .take_while(|it| role(it) == kind && section(it) == sec)
            .count();
        let count = items[pos..pos + run]
            .iter()
            .filter(|it| !it.id.starts_with("__"))
            .count();
        let note = item
            .meta
            .get("section_note")
            .cloned()
            .or_else(|| (kind == "row" && count > 0).then(|| count.to_string()));
        let (c, body) = card(sec, note.as_deref());
        for (offset, it) in items[pos..pos + run].iter().enumerate() {
            let w = if kind == "detail" {
                build_detail(it)
            } else {
                build_row(it)
            };
            attach(&w, pos + offset, selected, &on_click, &mut item_widgets);
            body.append(&w);
        }
        blocks.push(c.upcast());
        pos += run;
    }
    WifiBody {
        blocks,
        item_widgets,
    }
}

/// Wires a list item's widget: highlight, click to activate, and its slot in `item_widgets`.
fn attach(
    w: &gtk4::Box,
    pos: usize,
    selected: usize,
    on_click: &Rc<dyn Fn(usize)>,
    item_widgets: &mut Vec<gtk4::Widget>,
) {
    mark(w, pos == selected);
    let cb = Rc::clone(on_click);
    clickable(w, move || cb(pos));
    item_widgets.push(w.clone().upcast());
}
