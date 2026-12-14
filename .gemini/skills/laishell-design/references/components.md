# LaiShell Component & CSS Reference (`src/ui/components.rs`)

Complete reference for building LaiShell modules and GTK4 surfaces using the shared component system.

---

## 1. Metadata Builders (`src/ui/components.rs`)

Modules stay pure Rust data (no direct GTK4 dependency) by returning `ModuleItem` values constructed with these helpers. `overlay.rs` passes `header_items()` and `items()` to `components::build_card_view()`.

### `Tone`
```rust
pub enum Tone { Neutral, Accent, Active, Warning, Danger, Muted }
```
Maps to CSS tone classes (`.accent`, `.active`, `.warning`, `.danger`, `.muted`) and `BadgeStyle`.

### `format_facts(pairs: &[(&str, &str)]) -> String`
Encodes `("Key", "Value")` pairs with `FACT_SEP` (`'\n'`) and `FACT_KV` (`'\t'`) for hero cards. Keep to 3–4 pairs with short values.

### `format_keys(pairs: &[(&str, &str)]) -> String`
Encodes `("key", "verb")` pairs with `KEY_SEP` (`'|'`) for progressive-disclosure row hints (e.g., `"↵ connect|i details|x remove"`).

### `back_item(parent_title: impl Into<String>) -> ModuleItem`
Emits a sub-page back pill (`id = "__back"`, `role = "back"`, `󰁍 Back to <parent_title>  [Esc]`). Clicking invokes `step_back(1)`. Put first in `header_items()` on sub-pages only.

### `hero_item(...) -> ModuleItem`
```rust
pub fn hero_item(
    id: impl Into<String>,
    title: impl Into<String>,
    subtitle: impl Into<String>,
    icon: impl Into<String>,
) -> ModuleItem
```
Chain `.with_badge(label, BadgeStyle::...)` and `.with_meta(...)` keys on the returned `ModuleItem`:
- `meta["eyebrow"]` — small uppercase category/status line above the title
- `meta["facts"]` — `format_facts(&[("Key", "Value"), ...])`
- `meta["tone"]` — `"neutral" | "accent" | "active" | "warning" | "danger" | "muted"`
- `meta["on"] = "1"` — tints circular hero mark with accent wash
- `meta["connected"] = "1"` — tints circular hero mark with success green
- `meta["blocked"] = "1"` — tints circular hero mark with danger red
- `meta["scanning"] = "1"` — adds live `.ui-pulse` dot beside `eyebrow`
- `meta["signal"] = "0..100"` — renders large 4-bar signal graphic inside the 52×52 mark instead of a glyph
- `meta["battery"] = "0..100"` — renders 5-cell segmented battery gauge on the right side
- `meta["keys"]` — renders key hints on the right side (shown when hero is selectable & selected)

### `chip_item(...) -> ModuleItem`
```rust
pub fn chip_item(
    id: impl Into<String>,
    key: char,
    title: impl Into<String>,
    subtitle: impl Into<String>,
    icon: impl Into<String>,
    on: bool,
) -> ModuleItem
```
Single-key quick-action chip (`[key] Title / Subtitle  Icon`). Sets `role = "chip"`, `key = key.to_string()`, `on = bit(on)`. Chain `.with_meta("tone", "danger")` for warning/destructive styling or `.with_meta("scanning", "1")` to replace the trailing icon with a pulsing `.ui-pulse` dot.

### `panel_item(...) -> ModuleItem`
```rust
pub fn panel_item(
    id: impl Into<String>,
    title: impl Into<String>,
    subtitle: impl Into<String>,
    icon: impl Into<String>,
) -> ModuleItem
```
Framed dashed-border empty / off-state panel (`role = "panel"`). Optionally attach `.with_meta("keys", format_keys(&[("r", "refresh")]))`. If the first key token is a single character, clicking the panel triggers that shortcut (ensure a matching chip exists in `header_items()`).

### `switch_item(...) -> ModuleItem`
```rust
pub fn switch_item(
    id: impl Into<String>,
    title: impl Into<String>,
    subtitle: impl Into<String>,
    icon: impl Into<String>,
    on: bool,
    section: impl Into<String>,
) -> ModuleItem
```
Control row (`role = "control"`, `control_kind = "switch"`) with an animated `40×22px` pill toggle switch + `On`/`Off` state label and default `↵ toggle` hint. Chain `.with_meta("danger", "1")` for destructive/blocking toggles, or override `meta["keys"]` as needed.

### `value_item(...) -> ModuleItem`
```rust
pub fn value_item(
    id: impl Into<String>,
    title: impl Into<String>,
    subtitle: impl Into<String>,
    icon: impl Into<String>,
    value: impl Into<String>,
    section: impl Into<String>,
) -> ModuleItem
```
Control row (`role = "control"`, `control_kind = "value"`) with a tabular `.ui-value-pill` badge for stepped/pickable values (refresh rate, scale, timeout, sort order) and default `h/l adjust|↵ cycle` hints.

### `detail_item(...) -> ModuleItem`
```rust
pub fn detail_item(
    id: impl Into<String>,
    key_label: impl Into<String>,
    value: impl Into<String>,
    icon: impl Into<String>,
    section: impl Into<String>,
) -> ModuleItem
```
Read-only key/value detail row (`role = "detail"`, `36×36` icon + muted key + bold tabular value, default `↵ copy` hint). Note that `title` holds `value` and `subtitle` holds `key_label`.

---

## 2. Standard Row `meta` Keys

Any normal `ModuleItem` in `items()` renders as a framed-card `.ui-row` and supports:
- `meta["section"]` — section card title (icon auto-resolved by `components::section_icon_for`)
- `meta["section_note"]` — optional right-aligned status note in section header
- `meta["section_pulsing"] = "1"` — live pulse dot next to `section_note`
- `meta["keys"]` — progressive-disclosure key hints (visible on `.selected` row only)
- `meta["connected"] = "1"` — larger `40×40` green icon chip + live status dot + bold `15px` title
- `meta["on"] = "1"` — active green icon chip
- `meta["tone"]` — `"neutral" | "accent" | "active" | "warning" | "danger" | "muted"`
- `meta["paired"] = "0"` — dashed nearby-device icon chip
- `meta["blocked"] = "1"` — danger icon chip
- `meta["away"] = "1"` — muted title (e.g. saved network out of range)
- `meta["named"] = "0"` — italic muted title (unnamed device)
- `meta["secured"] = "1"` — inline lock glyph beside title
- `meta["live_dot"] = "1"` — inline green status dot beside title
- `meta["pending"] = "Connecting…"` — replaces trailing controls with pulsing `.ui-pending` pill
- `meta["battery"] = "0..100"` — 5-cell gauge (when `connected=1`) or compact `.ui-bat-pill`
- `meta["signal"] = "0..100"` — 4-bar signal graphic in leading chip
- `meta["rssi"] = "-100..-30"` — 4-bar proximity indicator on trailing edge
- `meta["style"] = "log"` — dense monospace wrapping row (e.g. Docker logs)
- `item.progress: Option<f64>` — inline `6px` progress bar (`0.0..=1.0`)
- `item.graph: Option<Graph>` — live Cairo sparkline or per-core bar chart

---

## 3. Direct GTK4 Widget Primitives (`src/ui/components.rs`)

For UI chrome inside `src/ui/`, `src/notify/`, `src/polkit/`, or `src/bar/`:
- `keycap(key: &str)` — `.ui-key` (add `.add_css_class("ui-key-primary")` for solid-accent primary action buttons)
- `key_hints(hints: &str)` — `.ui-hints`
- `badge(text: &str, style: BadgeStyle)` — `.ui-badge`
- `spec_pill(text: &str, tone: Tone)` — `.ui-pill`
- `pulse_dot(tone: Tone)` / `status_dot(tone: Tone)` — `.ui-pulse` / `.ui-dot`
- `pending_pill(text: &str)` — `.ui-pending`
- `toggle_switch(on: bool, danger: bool)` / `toggle_control(on: bool, danger: bool)`
- `value_pill(text: &str)` — `.ui-value-pill`
- `progress_bar(fraction: f64, width: i32, tone: Tone)` — `.ui-bar-track` / `.ui-bar-fill`
- `battery_gauge(level: u8)` / `battery_pill(level: u8)` — `.ui-gauge` / `.ui-bat-pill`
- `signal_bars(lit: u8, total: u8, large: bool, tone: Tone)` — `.ui-bars` / `.ui-bar`
- `graph_area(graph: &Graph)` — `.ui-graph`
- `back_button(parent: &str)` — `.ui-back`
- `hero_card(item, selectable, num)` — `.ui-hero`
- `action_chip(item)` / `action_chip_strip(items, on_key)` — `.ui-chip` / `.ui-chips`
- `empty_state(icon, title, hint, hints)` — `.ui-panel`
- `tab_strip(tabs, active, key_hint, on_select)` — `.ui-tabs` / `.ui-tab`
- `section_card(title, icon, count, note, pulsing, tone)` + `append_card_row(body, row)` — `.ui-card` (pass `count: None`; see "No decorative counts" in SKILL.md)
- `build_card_view(...)` — full framed-card page engine
