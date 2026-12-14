---
name: laishell-design
description: Design and implement GTK4 UI modules, widgets, overlays, notifications, and CSS for LaiShell following its framed-card, keyboard-first design system (`DESIGN.md` and `src/ui/components.rs`). Use whenever adding a new LaiShell module, editing an existing module's UI, styling GTK4 widgets in `src/theme.rs`, or reviewing LaiShell UI craft.
---

# LaiShell Design System Skill

Follow this skill whenever building or modifying any visual surface in **LaiShell** (`src/modules/*.rs`, `src/ui/*.rs`, `src/theme.rs`, `src/bar/*.rs`, `src/notify/*.rs`, `src/polkit/*.rs`).

Before making major visual or layout decisions, read **`DESIGN.md`** at the repo root and inspect **`references/components.md`** for the full `crate::ui::components` builder and CSS catalog.

---

## Core Design Principles

1. **Framed-Card Anatomy Everywhere**
   Every list, status, settings, and detail screen renders through `crate::ui::components::build_card_view()` using the canonical top-to-bottom stack:
   - **Back pill** (`back_item("Parent")`) — sub-pages only, never on top-level views
   - **Framed Hero Card** (`hero_item(id, title, subtitle, icon)`) — `52×52` circular emblem, status context/eyebrow, bold title, muted subtitle, badge/gauge, and 3–4 column tabular facts strip (`format_facts`)
   - **Quick-Action Chip Strip** (`chip_item(id, key, title, subtitle, icon, on)`) — single-key triggers dispatched by `overlay.rs` to `activate(Some(chip), ItemAction::Select, ctx)`
   - **Sectioned Framed Cards** — `items()` grouped by `meta["section"]` with hairline separators, circular leading icons, and progressive-disclosure key hints
   - **Framed Empty Panel** (`panel_item(id, title, subtitle, icon)`) — dashed border, `56×56` medallion, calm copy, and visible recovery keycaps

2. **Keyboard-First Discipline (Non-Negotiable)**
   - **NEVER shadow Vim navigation keys** in `chip_item` or module shortcuts:
     `j`, `k`, `h`, `l`, `g`, `G`, `m`, `z`, `-`, `0-9`, `Space`, `/`, `:`, `q`, `Esc`, `Tab`, `Shift-Tab`, `Enter`.
   - **Chip-vs-row precedence**: In `ModuleNormal`, module header chip keys are checked **before** built-in row actions (`d` Delete, `s` Shell, `t` Toggle, `y` Copy, `r` Refresh). Only claim one of those keys for a chip when intentionally replacing that row action (avoid `d` on modules with deletable/dismissible rows). In `auto_filter` modules (or while typing in Filter mode), users can still trigger header chips with `Ctrl+<key>` without leaving the search input.
   - Prefer non-conflicting single-key shortcuts (`r` refresh, `a` all/hidden/awake, `n` new/DND, `p` preview/pair/processes/presets, `i` info/identify, `o` open/logs/mute output, `c` clear/channel, `x` remove/prune, `b` bar, `w` wallhaven, `L` lock, `M` mute mic, `R` restart/reset/random, `s` sleep/suspend when rows don't use Shell).
   - Every `chip_item(id, key, ...)` emitted in `header_items(&self)` **must** have a unique `id` handled in `activate(Some(item), ItemAction::Select, ctx)` (the overlay matches `meta["key"]` and invokes `activate` with that chip item).
   - Attach per-row `meta["keys"] = format_keys(&[("↵", "verb"), ("x", "verb")])` (joined with `KEY_SEP = '|'`), so shortcuts remain hidden on idle rows and illuminate cleanly on the selected row (`.ui-row.selected .ui-hints`).

3. **Dynamic Theme Purity (Dark + Light Safe)**
   - **Never** hardcode hex colors (`#ffffff`, `#000000`, `#ff0022`) in CSS or widget code.
   - Always derive surfaces, borders, text, and washes from `ThemePalette` tokens (`{bg}`, `{bg_alt}`, `{surface}`, `{border}`, `{fg}`, `{fg_muted}`, `{accent}`, `{accent2}`, `{success}`, `{warning}`, `{danger}`) via `alpha({token}, opacity)`.
   - Solid semantic backgrounds (`{accent}`, `{success}`, `{warning}`, `{danger}`) pair with `{bg}` text; soft washes (`alpha({token}, 0.18..0.24)`) pair with `{token}` text.
   - Selected rows use full-perimeter `1px solid {accent}` border + `alpha({accent}, 0.24)` wash — **never** one-sided `box-shadow: inset 3px 0 0 0 ...` accent bars that clip against rounded corners.

4. **Tabular Numerals & Clean Alignment**
   - Any numeric count, percentage, metric, clock, frequency, or line number must use `font-feature-settings: "tnum"` (already built into `.ui-fact-value`, `.ui-detail-value`, `.ui-badge`, `.ui-pill`, `.ui-card-count`, `.ui-gauge-pct`, `.ui-value-pill`, `.line-number`).
   - Prefer `Propo` Nerd Fonts (handled automatically by `theme::font_stack`) so icons center cleanly inside circular badges.

5. **No Decorative Counts (Not Allowed Unless Actually Useful)**
   - Do **not** add item counts to cards, section headers, tabs, hero titles, badges or tab titles (`Devices 4`, `Commands 12`, `37 results`, `All apps (58)`). A number that counts the rows the user is already looking at is noise, not information. This is a common AI design habit; resist it.
   - A count is allowed **only** when the number itself is useful and not otherwise visible: pending updates, unread notifications, failed units, process totals in a process manager, per-category totals for tabs that are hidden. If you cannot name what the user would do differently because of the number, leave it out.
   - `section_card(..., count: None, ...)` by default. `build_card_view` shows a header count only when a module explicitly sets `meta["section_count"]`; do not set it to the length of the section.
   - Never show the same number twice on one screen (e.g. a hero fact `Items 1200` *and* a badge `1200 entries`).

---

## Quick Recipe: Building a Module View

Import builders from `crate::ui::components`:

```rust
use crate::ui::components::{
    back_item, chip_item, detail_item, format_facts, format_keys, hero_item, panel_item,
    switch_item, value_item,
};
```

1. **Implement `header_items(&self) -> Vec<ModuleItem>`**:
   - Note: `header_items(&self)` takes no `ModuleContext`. If the header depends on `ctx` or freshly polled state, compute and cache the header vector inside `items(&self, ctx)` (e.g. in a `Mutex<Vec<ModuleItem>>`) and return a clone from `header_items(&self)`.
   - Sub-page? Push `back_item("Parent Title")` first.
   - Push `hero_item("__hero", title, subtitle, icon)` with `.with_meta("eyebrow", ...)`, `.with_meta("facts", format_facts(&[("Key", "Value"), ...]))`, and `.with_badge(label, BadgeStyle::...)`.
   - Push 1–4 `chip_item("__chip:r", 'r', "Refresh", "Rescan", icon, false)` quick actions with stable `id`s (chain `.with_meta("tone", "danger")` or `.with_meta("scanning", "1")` as needed).
   - When the module has no rows (e.g., radio off or empty history), push `panel_item("__panel", title, subtitle, icon).with_meta("keys", format_keys(&[("r", "refresh")]))` (only attach a clickable single-char key if a matching chip is in `header_items()`).
2. **Handle chips in `activate(&self, item: Option<&ModuleItem>, action: ItemAction, ctx: &mut ModuleContext)`**:
   - When the user presses a chip's shortcut key (or clicks it), `overlay.rs` calls `activate(Some(chip), ItemAction::Select, ctx)`. Match on `item.id` and return `ModuleOutcome::Refresh(...)` or `ModuleOutcome::Stay(...)`.
3. **Implement `items(&self, ctx: &ModuleContext) -> Vec<ModuleItem>`**:
   - Set `.with_section("Section Name")` to group rows into framed cards.
   - Use `switch_item(id, title, subtitle, icon, on, section)` for boolean toggles, `value_item(id, title, subtitle, icon, value, section)` for stepped/enum values, `detail_item(id, key_label, value, icon, section)` for read-only key/value rows, and standard `ModuleItem`s with `meta["keys"]` for actionable entries.
   - Avoid bespoke CSS unless building a brand-new shared component in `src/ui/components.rs` + `components_css()` in `src/theme.rs`.

---

## Pre-Ship Checklist

- [ ] Uses `crate::ui::components` builders — no duplicated row/card widget code or module-specific CSS clones.
- [ ] Sub-pages include `back_item("<Parent>")` and return cleanly on `Esc`.
- [ ] Hero facts strip has 3–4 concise entries; no overflowing text or multi-line bloat.
- [ ] Every `chip_item` key avoids reserved Vim keys (`j/k/h/l/g/G/m/-/0-9/Space///:/q/Esc/Tab/Enter`), does not accidentally shadow needed row actions (`d/s/t/y`), and its `id` is handled in `activate(..., ItemAction::Select, ctx)`.
- [ ] No decorative item counts on cards, headers, tabs, titles or badges; any count shown is useful on its own and appears once.
- [ ] Interactive rows set `meta["keys"]` via `format_keys` for progressive-disclosure hints.
- [ ] Zero hardcoded hex colors; legible on both `laios` (dark) and `solarized-light`.
- [ ] Verified with `direnv exec . cargo test` and `direnv exec . cargo clippy --all-targets`.
