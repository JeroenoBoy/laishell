---
name: LaiShell Design System
version: "2.0"
platform: GTK4 + gtk4-layer-shell (Wayland / Hyprland)
palette_mode: dynamic-themeable (19 built-in dark & light presets + custom YAML)
default_theme: laios
tokens:
  colors:
    bg: "#111122"
    bg_alt: "#222233"
    surface: "#333344"
    border: "#222233"
    fg: "#ccccff"
    fg_muted: "#8888aa"
    accent: "#0066dd"
    accent2: "#00bb88"
    success: "#00bb88"
    warning: "#aa5500"
    danger: "#cc0022"
  opacity:
    bar: 0.90
    overlay: 0.80
    notification: 0.94
    confirm_scrim: 0.62
    polkit_backdrop: 0.58
  radii:
    base: 8
    small: "max(6px, radius * 3 / 4)"
    card: "max(14px, radius + 4px)"
    keycap: 6
    pill: 999
  spacing:
    unit: 4
    content_width: 1120
    section_gap: 12
    row_padding_y: 8
    row_padding_x: 12
    card_header_padding: "9px 16px 7px 16px"
    hero_padding: "13px 16px"
  typography:
    family: "<Configured Nerd Font> Propo, <Configured Nerd Font>, monospace"
    hero_title: { size: 17, weight: 800 }
    card_title: { size: 12, weight: 800 }
    row_title: { size: 14, weight: 700 }
    row_title_connected: { size: 15, weight: 800 }
    row_subtitle: { size: 12, weight: 400 }
    fact_key: { size: 11, weight: 600 }
    fact_value: { size: 13, weight: 700, numeric: "tnum" }
    keycap: { size: 11, weight: 800 }
    badge: { size: 11, weight: 700, numeric: "tnum" }
  motion:
    hover_ms: 120
    switch_ms: 160
    workspace_ms: 180
    pulse_ms: 1100
---

# LaiShell Design System (`DESIGN.md`)

> Authoritative visual, structural, and keyboard-first interaction specification for **LaiShell** — a Vim-native Wayland desktop shell built in Rust with GTK4 and `gtk4-layer-shell`.

---

## 1. Visual Theme & Atmosphere

LaiShell pairs **precision instrument clarity** with **tactile keyboard craft**. Derived from the flagship **Display Settings**, **Bluetooth**, and **Wi-Fi** interfaces, every surface in the shell shares a single cohesive architecture:

- **Framed Card Instrument Panels**: Information lives inside crisp, 1px-bordered `bg_alt` cards (`border: 1px solid {surface}`, `border-radius: max(14px, radius + 4px)`) resting on a translucent `overlay_bg` backdrop (`alpha({bg}, overlay_opacity)`). Cards are separated by clean breathing room (`12px` vertical rhythm) and divide their interior with hairline `1px` rules (`alpha({surface}, 0.65–0.85)`).
- **Calm at Rest, Crisp Under Focus**: Unselected rows stay serene and quiet — key hints remain invisible (`opacity: 0`) until a row is highlighted, avoiding visual noise while keeping every shortcut discoverable on the active item.
- **Physical Keycap Tactility**: Keyboard shortcuts are rendered as unmistakable mini keycaps (`.ui-key`, `.leader-key`, `.keycap`) with a subtle `2px`–`3px` bottom bevel (`border-bottom-width: 2px`) so users always know what key acts next without reaching for the mouse.
- **No Decorative Counts**: Do **not** put item counts on cards, section headers, tabs, badges or titles (`Wi-Fi 4`, `Commands 12`, `“foo” · 37 results`). A number that just counts the rows the user can already see is noise. Show a count **only** when the number itself is information the user would act on or otherwise could not see, e.g. pending updates, unread notifications, process totals in a process manager, or per-category totals for tabs that are hidden. `section_card(..., count: None, ...)` is the default, and `build_card_view` shows a header count only when a module explicitly sets `meta["section_count"]`. Never show the same number twice on one screen (a fact *and* a badge). When unsure, leave it out.
- **Theme-Agnostic by Construction**: LaiShell ships 19 built-in themes spanning deep darks (`laios`, `catppuccin-mocha`, `tokyo-night`, `oxocarbon`, `kanagawa`) and paper light (`solarized-light`), plus user YAML themes. **Zero hardcoded light or dark hex literals are permitted in CSS or widget logic** — every tint derives from the active `ThemePalette` via `alpha({token}, opacity)`.

---

## 2. Color Palette & Semantic Roles

All colors resolve dynamically from `ThemePalette` (`src/config.rs`, `src/theme.rs`). Values shown below are the default **`laios`** palette; every theme maps these exact 11 semantic slots.

| Token | Default (`laios`) | Role & Usage |
| :--- | :--- | :--- |
| `{bg}` | `#111122` | Primary canvas & backdrop base (`overlay-panel` at `overlay_opacity`, `bar-island` at `bar_opacity`); high-contrast text on solid accent/success fills |
| `{bg_alt}` | `#222233` | Elevated framed card surface (`.ui-hero`, `.ui-card`, `.ui-chip`, `.ui-panel`, `.display-stage`, `.media-card`, `.search-pill`, `.overlay-statusline`, `.confirm-card`) |
| `{surface}` | `#333344` | Structural hairlines, 1px card borders, neutral badges/pills, switch track off-state, progress bar track |
| `{border}` | `#222233` | Hovered card borders, dashed borders on nearby/empty panels, separator glyphs |
| `{fg}` | `#ccccff` | Primary ink: titles, fact values, active keycaps, primary labels |
| `{fg_muted}` | `#8888aa` | Secondary ink: subtitles, section headers, fact keys, timestamps, line numbers (`alpha 0.55`) |
| `{accent}` | `#0066dd` | Primary focus & selection: selected row border (`1px solid {accent}`), selection wash (`alpha({accent}, 0.24)`), active switch track, active workspace pill, scanning pulse, primary CTA |
| `{accent2}` | `#00bb88` | Informational & structural accent: section header icons, informational badges/pills (`alpha({accent2}, 0.16–0.18)`), RSSI proximity bars, progress accents, filter mode badge |
| `{success}` | `#00bb88` | Live / connected / healthy state: connected hero emblem, active device row lead, live status dot, battery gauge lit cells, active status badge |
| `{warning}` | `#aa5500` | Caution state: battery `<= 35%`, prompt mode badge, timer finished, warning pills & chips |
| `{danger}` | `#cc0022` | Destructive / error / critical state: blocked adapters, battery `<= 15%`, critical notifications, destructive toggles/actions, confirm modal, auth failure shake |

### Selection & Contrast Rules
- **Full-Perimeter Selection**: Selected rows and cards use `background-color: alpha({accent}, 0.24); border: 1px solid {accent};`. Do **not** use one-sided `box-shadow: inset 3px 0 0 0 ...` accent bars that clip against rounded corners.
- **No Unreadable Hardcoded Colors**: Always pair solid semantic backgrounds (`{accent}`, `{success}`, `{warning}`, `{danger}`) with `{bg}` foreground ink, or use a soft wash (`alpha({token}, 0.18–0.24)`) with `{token}` foreground ink so contrast holds on both dark themes and `solarized-light`.

---

## 3. Typography Rules

- **Font Stack**: Configured via `config.font_family` and resolved by `theme::font_stack()`:
  - When a Nerd Font is configured (e.g. `JetBrainsMono Nerd Font`), LaiShell automatically prefers the proportional-glyph **`"<Font> Propo"`** variant first so Nerd Font icons align symmetrically inside circular badges and chips without horizontal overflow.
  - Fallback chain always ends in `monospace`.
- **Tabular Numerals (`font-feature-settings: "tnum"`)**: Mandatory on **every** numeric indicator so live updates never jitter horizontally:
  - Hero fact values (`.ui-fact-value`), detail values (`.ui-detail-value`), value pills (`.ui-value-pill`)
  - Opt-in section counts (`.ui-card-count`, see "No Decorative Counts"), the top bar cursor position (`.header-count`), live notes (`.ui-card-note`)
  - Badges & hardware pills (`.ui-badge`, `.ui-pill`), battery percentages (`.ui-gauge-pct`, `.ui-bat-pill-text`)
  - Vim relative line numbers (`.line-number`), bar clock (`.bar-clock`), notification timestamps (`.notif-time`), calculator hero (`.calc-hero-value`).

### Type Scale
| Element | Class | Size | Weight | Color |
| :--- | :--- | :--- | :--- | :--- |
| Leader Greeting | `.leader-greeting-title` | `26px` | `800` | `{fg}` |
| Calculator Result | `.calc-hero-value` | `22px` | `800` | `{fg}` |
| Hero Title | `.ui-hero-title` | `17px` | `800` | `{fg}` |
| Connected Row Title | `.ui-row.connected .ui-row-title` | `15px` | `800` | `{fg}` |
| Standard Row Title | `.ui-row-title` | `14px` | `700` | `{fg}` |
| Chip / Back / Detail Value | `.ui-chip-title`, `.ui-back-text`, `.ui-detail-value` | `13px` | `700` | `{fg}` |
| Section Header Title | `.ui-card-title` | `12px` | `800` | `{fg_muted}` |
| Row Subtitle / Detail Key | `.ui-row-sub`, `.ui-detail-key` | `12px` | `400–600` | `{fg_muted}` |
| Hero Context / Facts Key / Badges | `.ui-hero-context`, `.ui-fact-key`, `.ui-badge` | `11px` | `600–700` | `{fg_muted}` / semantic |
| Keycaps | `.ui-key` / `.keycap` | `11px` / `10px` | `800` | `{fg}` |

---

## 4. Shared Component Library (`src/ui/components.rs`)

All GTK4 widgets and `ModuleItem` metadata builders live in **`src/ui/components.rs`** and are styled exclusively by **`components_css()`** in **`src/theme.rs`**. Every module renders through `build_card_view()` — never build one-off bespoke row/card widgets in individual modules.

### 4.1 Structural Surfaces
1. **Back Pill (`back_item` / `back_button`, `.ui-back`)**
   - Placed at the top of every sub-page (never on root views): `󰁍 Back to <Parent> [Esc]`.
   - Clicking or pressing `Esc` pops one navigation level cleanly.
2. **Framed Hero Status Card (`hero_item` / `hero_card`, `.ui-hero`)**
   - **Top band (`.ui-hero-top`)**: `52×52` circular emblem (`.ui-hero-mark`, renders either a `24px` Nerd Font glyph or `4`-bar signal graphic), optional status context line with live `.ui-pulse` dot, bold `17px` title, muted `12px` subtitle, and right-aligned status badge / 5-cell battery gauge / key hints.
   - **Facts strip (`.ui-hero-facts`)**: Hairline top border (`alpha({surface}, 0.85)`) with a homogeneous 3-to-4-column strip of `Key` (`11px` muted) over `Value` (`13px` bold `tnum`, ellipsized with full-value tooltip).
   - **Tones**: `.on`, `.connected`, `.warning`, `.blocked`, `.off`, and `.selectable` when interactive.
3. **Quick-Action Shortcut Chip Strip (`chip_item` / `action_chip_strip`, `.ui-chips` / `.ui-chip`)**
   - Horizontal row of single-key triggers: `[keycap]` + title/subtitle + trailing icon (or live `.ui-pulse` dot when `scanning=1`).
   - Always distributes all chips evenly across the full available width (`homogeneous = true`, `hexpand = true`, `halign = Fill`).
   - Wired automatically by `overlay.rs`: `VimEffect::ModuleKey(c)` finds the chip in `header_items()` whose `meta["key"] == c` and calls `module.activate(Some(&chip), ItemAction::Select, ctx)`.
4. **Framed Section Card (`section_card`, `.ui-card`)**
   - Header bar (`.ui-card-header`): `14px` section icon (resolved via `section_icon_for`), `12px` bold muted title, optional live note (with optional pulse dot), and an opt-in right-aligned tabular count (`.ui-card-count`) that is off by default. Only set `meta["section_count"]` when the number is useful in itself; never to count the card's own rows.
   - Body (`.ui-card-body`): `5px` inner padding with `1px` hairline separators (`.ui-card-sep`) inserted between adjacent rows via `append_card_row()`.
5. **Pill Tab Strip (`tab_strip`, `.ui-tabs` / `.ui-tab`)**
   - Rounded pill tabs with icon, label, optional tabular meta (not a row count of the active tab), and right-aligned keyboard hint (`Tab/S-Tab switch`). Used in tabbed list modules (GitHub, Nix, Processes) and harmonized with Display Stage's monitor switcher (Emoji board retains its dedicated `.tab-bar` / `.tab-chip` strip and open grid).
6. **Framed Empty / Off-State Panel (`panel_item` / `empty_state`, `.ui-panel`)**
   - Dashed `1px` border card with `56×56` medallion glyph, `16px` title, centered explanatory subtitle, and visible recovery keycaps (`.ui-hints.shown`).

### 4.2 Interactive Rows & Controls
- **Standard Row (`standard_row`, `.ui-row`)**: Optional relative line-number gutter (`.line-number`), `36×36` circular icon lead (`40×40` on `.connected` rows; dashed outline on `.nearby` rows; `28px` GTK icon for apps; inline 4-bar signal graphic when `meta["signal"]` is set), title + live dot / lock glyph, subtitle, optional inline progress bar or Cairo sparkline/bar graph, progressive-disclosure `.ui-hints`, and trailing status widget (pending pill, toggle switch, value pill, battery gauge/pill, RSSI bars, or badge).
- **Toggle Control Row (`switch_item` / `control_row`, `.ui-switch-track` / `.ui-switch-knob`)**: `40×22px` animated pill switch with `16×16px` knob (`160ms` transition) + `On`/`Off` state label. Supports `danger=1` for destructive/blocking toggles.
- **Value Control Row (`value_item` / `control_row`, `.ui-value-pill`)**: Crisp rounded pill showing the current stepped/enum value (`144Hz`, `1.25×`, `5 min`), paired with `h/l` or `↵` key hints.
- **Read-Only Detail Row (`detail_item` / `detail_row`, `.ui-detail`)**: Circular `36×36` icon, `12px` muted key, and right-aligned `13px` bold tabular value (selectable by keyboard so `y` copies the value).

### 4.3 Data Visualization & Status Primitives
- **Segmented Battery Gauge (`battery_gauge`, `.ui-gauge`)**: 5 discrete `6×13px` cells + tabular `%`, shifting tone at `<= 35%` (`.warn`) and `<= 15%` (`.low`).
- **Compact Battery Pill (`battery_pill`, `.ui-bat-pill`)**: Cached battery glyph + tabular `%` for secondary rows.
- **Rising Signal / Proximity Bars (`signal_bars`, `.ui-bars`)**: 4 stepped vertical bars (small `3px` for rows, large `5px` for hero marks).
- **Inline Progress Bar (`progress_bar`, `.ui-bar-track` / `.ui-bar-fill`)**: `6px` rounded pill track with semantic fill tone.
- **Live Cairo Graph (`graph_area`, `.ui-graph`)**: Theme-foreground area sparkline (primary filled + secondary dashed) or per-core bar chart.
- **Tactile Keycap (`keycap`, `.ui-key`) & Key Hints (`key_hints`, `.ui-hints`)**: Parses `format_keys` entries separated by `KEY_SEP` (`'|'`, e.g., `"↵ connect|i details|x remove"`) into paired `[keycap] verb` tokens.

---

## 5. Layout Principles

- **Single Canonical Column Width**: Every overlay view shares one centered content column (`AUTO_MIN_CONTENT_WIDTH = 1120px`, shrinking gracefully to `monitor_width - 80px` on narrower displays, min `480px`).
- **Consistent Vertical Rhythm (`12px` block spacing)**:
  1. Top bar (`mode-badge` + clickable breadcrumbs + Vim-style cursor position `3/12`)
  2. Inline/centered search pill (`/` Filter or `:` Ex Command)
  3. Optional specialized stage (Display 2D Arrangement Stage) or tab strip
  4. Header stack: `Back Pill` (sub-pages only) → `Hero Card` → `Action Chip Strip`
  5. Sectioned `Framed Cards` (or App/Emoji/Thumbnail Grid)
  6. Bottom `overlay-statusline` with mode keycaps & transient notices
- **Filtering Focus**: When a user enters `/` filter mode and types a query, decorative header blocks (`hero`, `chips`, `back`) collapse automatically so matching results immediately occupy the top of the viewport.
- **Multi-Surface Cohesion**:
  - **Top/Bottom Bar (`.bar-island`)**: Compact floating pill islands (`bar_opacity`), smooth animated workspace pills (`.ws-btn.active`), tabular clock, and semantic battery alert tiers (`bar-warn`, `bar-danger`, `bar-crit`).
  - **Notification Popups (`.notif-card`)**: Same framed-card anatomy as overlay cards — `1px` border, hairline-separated `.notif-header` with `24×24` circular `.notif-app-chip`, bold app name, tabular timestamp, close button, `.notif-body-wrap`, and `.notif-action` buttons.
  - **Polkit Auth Modal (`.polkit-card`)**: Framed dialog with hairline-separated `.polkit-header` (`44×44` circular shield emblem), structured key/value `.polkit-details`, accent-ring password entry, and `.polkit-footer` with physical `.ui-key` (`Esc` / `↵`) keycaps inside the action buttons.
  - **Confirmation Modal (`.confirm-card`)**: Centered over a dimmed `.confirm-scrim` (`alpha({bg}, 0.62)`) with `44×44` circular warning emblem, clear question + detail, and explicit `[y]` / `[N]` choices (with `N` as the safe Enter default).

---

## 6. Keyboard-First Navigation Doctrine

LaiShell is **keyboard-first before everything else**. Every pixel of UI must accelerate keyboard mastery while still supporting effortless pointer interaction.

### Reserved Global & Navigation Keys (NEVER Shadow in Module Shortcuts)
| Key(s) | Action |
| :--- | :--- |
| `j` / `k` / `↑` / `↓` | Move selection down / up (supports Vim counts like `5j`) |
| `h` / `l` / `←` / `→` | Step/adjust value, move in 2D grids, or navigate back/into sub-pages |
| `0`–`9` | Vim count prefix (`5j`, `12k`) |
| `gg` / `G` | Jump to first item (scrolling all the way to the top of the viewport) / last item |
| `zz` / `zt` / `zb` | Center / top-align / bottom-align the selected item in the viewport |
| `-` | Step back to parent view |
| `Space` | Primary toggle / select on the current row |
| `Ctrl-d` / `Ctrl-u` | Half-page scroll down / up |
| `m` | EasyMotion-style prefix-free jump labels across visible items |
| `/` | Enter Filter mode (fuzzy search) |
| `:` | Enter Ex Command mode (`:vol 50`, `:theme nord`, `:wall`, `:lock`, etc.) |
| `Tab` / `Shift-Tab` | Switch tabs / monitors / primary panes |
| `Enter` (`↵`) | Primary item action (activate, toggle, drill in) |
| `Esc` / `Ctrl-[` | Clear filter → pop sub-page → close overlay |
| `q` | Close overlay |

### Safe Mnemonic Shortcut Keys for `chip_item` & Item Actions
- **Precedence rule**: In `ModuleNormal`, module header chip keys are checked **before** built-in row actions (`d` Delete, `s` Shell, `t` Toggle, `y` Copy, `r` Refresh). Only assign one of those letters to a chip when the module intentionally replaces that row action (for example, `r` for Refresh is safe, whereas `d` should be avoided whenever rows support deletion/dismissal). In `auto_filter` modules (or while actively typing in Filter mode), users can still trigger header chips with `Ctrl+<key>` without leaving the search input.
- **Recommended non-conflicting chip keys**: `r` (refresh/reload), `a` (all/hidden/add/awake), `n` (new/DND), `p` (preview/pair/processes/presets), `i` (info/identify), `o` (open/logs/mute output), `c` (clear/channel), `x` (remove/prune), `b` (bar), `w` (wallhaven), `L` (lock), `M` (mute mic), `R` (restart/reset/random), `s` (sleep/suspend when rows don't use Shell).
- **Progressive Disclosure**: Never crowd every row with 5 buttons. Attach `meta["keys"] = format_keys(&[("↵", "toggle"), ("i", "details"), ("x", "remove")])` so hints illuminate **only** on the selected row.
- **Relative Line Numbers**: Enabled automatically on linear list modules when not in auto-filter mode, enabling instant `4j` / `7k` jumps.
- **No Unwanted Auto-Sleep**: While the shell overlay is open (and the session is unlocked), `IdleController::set_overlay_open(true)` pauses all idle stages (`Lock`, `ScreenOff`, `Suspend`) and acquires a systemd-logind `"idle"` block inhibitor so the laptop never sleeps mid-configuration; closing the overlay or locking the session restores all timers immediately.

---

## 7. Motion & State Feedback

- **Fast, Snappy Transitions**: Hover and selection transitions run at `120ms ease`; toggle switches at `160ms ease`; workspace indicator stretch at `180ms ease`. Nothing blocks keyboard repeat.
- **In-Flight Async Feedback**: Long-running operations (Bluetooth connect/pair, Wi-Fi connect, Docker restart) immediately show a `.ui-pending` pulsing badge (`Connecting…`) and post a statusline notice instead of freezing the UI.
- **Live Activity Pulse**: Active discovery/scanning uses a calm `8px` `.ui-pulse` dot (`1.1s ease-in-out infinite`) in the hero context line, active chip, and section card header note.
- **Failure Feedback**: Authentication failures (Lockscreen, Polkit) trigger a crisp `400ms` horizontal shake (`@keyframes lock-shake`) and red border highlight.

---

## 8. Do's & Don'ts

- **DO** build every list/settings/status module using `crate::ui::components` (`hero_item`, `chip_item`, `back_item`, `switch_item`, `value_item`, `detail_item`, `panel_item`, `format_facts`, `format_keys`).
- **DO** emit `back_item("<Parent>")` at the top of `header_items()` on every sub-page.
- **DO** keep hero fact strips to 3–4 short, high-signal key/value pairs with concise values.
- **DO** use `font-feature-settings: "tnum"` on every numeric metric.
- **DO** test contrast mentally against both dark themes (`laios`, `catppuccin-mocha`, `oxocarbon`) and `solarized-light`.
- **DON'T** hardcode hex colors (like `#ffffff`, `#000000`, `#ff0022`) in CSS or Rust UI code.
- **DON'T** write bespoke module-specific CSS classes when `.ui-*` already provides the pattern.
- **DON'T** shadow Vim navigation keys (`j`, `k`, `h`, `l`, `g`, `G`, `m`, `/`, `:`, `q`, `Esc`, `Tab`) with module shortcuts.
- **DON'T** show action hints on unselected rows — let `.ui-row.selected .ui-hints` reveal them cleanly.
- **DON'T** nest cards inside cards; keep card hierarchy flat (Hero → Chips → Section Cards).
