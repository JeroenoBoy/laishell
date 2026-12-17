use super::anim;
use super::motion::Motion;
use crate::calc;
use crate::config::{Config, RuntimeState};
use crate::modules::{
    BadgeStyle, ItemAction, ModuleContext, ModuleItem, ModuleOutcome, ModuleRegistry,
    ModuleViewMode,
};
use crate::system::media::{self, MediaPlayer};
use crate::system::{audio, bluetooth, display, power, wallpaper, wifi};
use crate::theme;
use crate::vim::{
    ex_command_completions, CommandCompletion, ExCommand, ExReturnMode, GridSection, KeyInput,
    ScrollAlign, VimEffect, VimMode, VimState,
};
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::time::Duration;

/// Columns used by the emoji board (`CompactGrid`).
const COMPACT_GRID_COLUMNS: usize = 12;
/// Positions past the selection a compact grid builds ahead, so moving down never waits.
const COMPACT_LOOKAHEAD: usize = 48;
/// Columns used by wallpaper thumbnail grids.
const THUMBNAIL_GRID_COLUMNS: usize = 4;

/// Callback events emitted by the overlay up to the UI coordinator.
#[derive(Debug, Clone)]
pub enum OverlaySignal {
    ApplyTheme(String),
    ReloadConfig,
    VisibilityChanged(bool),
    /// A monitor setting changed (mirror, enable/disable, layout…): the bars need refitting.
    DisplayChanged,
    /// Lock / idle settings changed in the overlay.
    LockSettingsChanged,
    /// Settings changed (`o`): rebuild the bars, re-apply the lid switch setting.
    SettingsChanged,
    /// Active system power profile changed: update bar, live wallpaper, and shell power policy.
    PowerProfileChanged,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum BodyKind {
    Ex,
    Leader,
    Empty,
    Items,
}

/// A compact grid (the emoji board) being built row by row: the next position to build, in
/// which section, and that section's grid once started.
struct CompactBuild {
    sections: Vec<GridSection>,
    sec: usize,
    next: usize,
    grid: Option<gtk4::Grid>,
    sectioned: bool,
}

/// The launcher grid on screen with a tile per item, by item id.
struct IconGrid {
    grid: gtk4::Grid,
    tiles: std::collections::HashMap<String, gtk4::Box>,
    cols: usize,
}

/// Which view is on screen, for the switch animations: module, page within it and tab.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ViewSig {
    module: Option<String>,
    page: Option<String>,
    depth: usize,
    category: usize,
}

/// Identity of the currently built body. While it is unchanged, key presses only move the
/// selection highlight instead of rebuilding every row/tile.
#[derive(Debug, Clone, PartialEq, Eq)]
struct BodyKey {
    kind: BodyKind,
    module: Option<String>,
    query: String,
    len: usize,
    calc: Option<String>,
    category: usize,
}

pub struct CommandOverlay {
    window: gtk4::ApplicationWindow,
    /// Transparent surfaces covering every other monitor while the overlay is open, so pointer
    /// input there can't reach the windows behind it.
    input_shields: Rc<RefCell<Vec<gtk4::Window>>>,
    /// The icon grid currently shown, so filtering can rearrange its tiles in place.
    icon_grid: RefCell<Option<IconGrid>>,
    /// The compact grid on screen and how far it is built.
    compact: RefCell<Option<CompactBuild>>,
    /// The pieces the open / close and switch animations move.
    stage: anim::Stage,
    /// Bumped on every show / close, so a pending hide or open animation from before is dropped.
    anim_gen: Rc<Cell<u64>>,
    /// The close animation is playing; the window is hidden when it ends.
    closing: Rc<Cell<bool>>,
    /// The view last rendered, to tell when (and which way) a switch animation should play.
    last_view: RefCell<Option<ViewSig>>,
    body: gtk4::Box,
    mode_badge: gtk4::Label,
    breadcrumb: gtk4::Box,
    /// `(item_id, category_idx)` selected on the way into nested module views, popped when stepping back.
    nav_stack: RefCell<Vec<(String, usize)>>,
    /// Module last opened from the leader menu (highlighted when you come back).
    last_module: RefCell<Option<String>>,
    /// True when the active module was opened directly (keybind / `laishell open`), so `Esc`
    /// closes the overlay instead of falling back to the leader menu.
    opened_directly: bool,
    /// True when the overlay was opened straight into the Ex-command line (`laishell command`),
    /// so `Esc` there closes the launcher instead of dropping back to the filter bar.
    opened_with_command: bool,
    calc_slot: gtk4::Box,
    tab_slot: gtk4::Box,
    search_pill: gtk4::Box,
    search_icon: gtk4::Label,
    search_text: gtk4::Label,
    count_label: gtk4::Label,
    content_scroll: gtk4::ScrolledWindow,
    content_box: gtk4::Box,
    media_bar: gtk4::Box,
    media_players: RefCell<Vec<MediaPlayer>>,
    media_cards: RefCell<Vec<MediaCardWidgets>>,
    media_focus: Cell<Option<usize>>,
    /// Player ids in the order the cards were first shown; kept until the overlay closes.
    media_order: RefCell<Vec<String>>,
    media_polling: Cell<bool>,
    /// A poll for modules with live content (Containers) is running.
    live_polling: Cell<bool>,
    /// Dimmed layer with the y/N confirmation card, shown in CONFIRM mode.
    confirm_layer: gtk4::Box,
    /// Holds the jump labels shown in JUMP mode, positioned over their items.
    jump_layer: gtk4::Fixed,
    confirm_title: gtk4::Label,
    confirm_detail: gtk4::Label,
    /// Dimmed layer with the command overview card, shown in HELP mode (`?`).
    help_layer: gtk4::Box,
    help_icon: gtk4::Label,
    help_title: gtk4::Label,
    help_detail: gtk4::Label,
    help_scroll: gtk4::ScrolledWindow,
    help_body: gtk4::Box,
    /// Module the overview was last built for; cleared when it closes so it is rebuilt fresh.
    help_built: RefCell<Option<String>>,
    hints_box: gtk4::Box,
    last_hints: RefCell<Vec<(String, String)>>,
    status_label: gtk4::Label,

    /// One widget per selectable position (calc banner, tile, row, card, completion).
    item_widgets: RefCell<Vec<gtk4::Widget>>,
    /// The active module's [`header_items`](crate::modules::CommandModule::header_items).
    header_items: Vec<ModuleItem>,
    /// Line-number gutter label per list row (empty outside list views), indexed like
    /// `item_widgets` and renumbered whenever the selection moves.
    line_numbers: RefCell<Vec<gtk4::Label>>,
    body_key: RefCell<Option<BodyKey>>,
    body_dirty: Cell<bool>,
    rendered_sel: Cell<Option<usize>>,
    /// A slow module action is queued (its "Connecting…" message is on screen).
    busy: Cell<bool>,
    /// The statusline shows a progress message rather than a result.
    status_busy: Cell<bool>,
    scroll_tick_active: Cell<bool>,
    /// Width of the centred content column (from the overlay's monitor), set on every show.
    content_width: Cell<i32>,

    vim: VimState,
    visible: bool,
    config: Config,
    state: RuntimeState,
    registry: ModuleRegistry,
    signal_tx: async_channel::Sender<OverlaySignal>,
}

impl CommandOverlay {
    pub fn new(
        app: &gtk4::Application,
        config: Config,
        state: RuntimeState,
        mut registry: ModuleRegistry,
        signal_tx: async_channel::Sender<OverlaySignal>,
    ) -> Rc<RefCell<Self>> {
        registry.set_keybinds(&config.effective_keybinds(&state));
        let window = gtk4::ApplicationWindow::new(app);
        window.set_decorated(false);
        window.set_visible(false);

        // Full-screen overlay: covers every edge and ignores other surfaces' exclusive zones (the bar).
        window.init_layer_shell();
        window.set_namespace(Some("laishell-overlay"));
        window.set_layer(Layer::Overlay);
        window.set_keyboard_mode(KeyboardMode::Exclusive);
        window.set_exclusive_zone(-1);
        window.set_anchor(Edge::Top, true);
        window.set_anchor(Edge::Bottom, true);
        window.set_anchor(Edge::Left, true);
        window.set_anchor(Edge::Right, true);

        let backdrop = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        backdrop.add_css_class("overlay-backdrop");
        backdrop.set_hexpand(true);
        backdrop.set_vexpand(true);

        let content_w = compute_content_width(config.effective_vim(&state).overlay_width);
        let panel = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        panel.add_css_class("overlay-panel");
        panel.set_hexpand(true);
        panel.set_vexpand(true);
        panel.set_halign(gtk4::Align::Fill);
        panel.set_valign(gtk4::Align::Fill);

        // Tier 1: top chrome bar (mode badge, breadcrumb, inline search slot, item/count indicator)
        let topbar = gtk4::CenterBox::new();
        topbar.add_css_class("overlay-topbar");
        let topbar_start = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);

        let mode_badge = gtk4::Label::new(Some("Leader"));
        mode_badge.add_css_class("mode-badge");
        // Keep the badge a compact pill instead of stretching to the search pill's height.
        mode_badge.set_valign(gtk4::Align::Center);

        let breadcrumb = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
        breadcrumb.add_css_class("header-breadcrumb");
        breadcrumb.set_valign(gtk4::Align::Center);

        let count_label = gtk4::Label::new(None);
        count_label.add_css_class("header-count");
        count_label.set_valign(gtk4::Align::Center);

        topbar_start.append(&mode_badge);
        topbar_start.append(&breadcrumb);
        topbar.set_start_widget(Some(&topbar_start));
        topbar.set_end_widget(Some(&count_label));

        // The search pill is always centered in the top row, at the same height in every mode.
        let search_pill = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
        search_pill.add_css_class("search-pill");
        search_pill.set_size_request((content_w - 160).clamp(380, 620), -1);
        search_pill.set_hexpand(false);
        search_pill.set_halign(gtk4::Align::Center);

        let search_icon = gtk4::Label::new(Some("󰍉"));
        search_icon.add_css_class("search-pill-icon");

        let search_text = gtk4::Label::new(None);
        search_text.add_css_class("search-pill-text");
        search_text.set_hexpand(true);
        search_text.set_xalign(0.0);
        search_text.set_ellipsize(gtk4::pango::EllipsizeMode::Start);

        search_pill.append(&search_icon);
        search_pill.append(&search_text);
        topbar.set_center_widget(Some(&search_pill));

        // Centered column: calculator result (under the search bar) + scrollable content
        let body = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        body.add_css_class("overlay-body");
        body.set_halign(gtk4::Align::Center);
        body.set_vexpand(true);
        body.set_size_request(content_w, -1);

        let calc_slot = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        calc_slot.set_halign(gtk4::Align::Center);
        calc_slot.set_size_request((content_w - 160).clamp(380, 620), -1);
        calc_slot.set_visible(false);

        // Scrollable main content
        let content_scroll = gtk4::ScrolledWindow::new();
        content_scroll.add_css_class("overlay-content");
        content_scroll.set_vexpand(true);
        content_scroll.set_hexpand(true);
        content_scroll.set_policy(gtk4::PolicyType::Never, gtk4::PolicyType::Automatic);

        let content_box = gtk4::Box::new(gtk4::Orientation::Vertical, 6);
        content_box.set_margin_top(10);
        content_box.set_margin_bottom(12);
        content_box.set_margin_start(16);
        content_box.set_margin_end(16);
        content_scroll.set_child(Some(&content_box));

        body.append(&calc_slot);
        let tab_slot = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
        tab_slot.set_visible(false);
        body.append(&tab_slot);
        let content_motion = Motion::new(&content_scroll);
        body.append(&content_motion);

        // Now-playing cards, pinned to the bottom of the launcher view
        let media_bar = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
        media_bar.add_css_class("media-bar");
        media_bar.set_visible(false);
        body.append(&media_bar);

        // Bottom Vim statusline
        let footer = gtk4::Box::new(gtk4::Orientation::Horizontal, 14);
        footer.add_css_class("overlay-statusline");

        let hints_box = gtk4::Box::new(gtk4::Orientation::Horizontal, 14);
        hints_box.add_css_class("status-hints-box");
        hints_box.set_hexpand(true);
        hints_box.set_halign(gtk4::Align::Start);
        hints_box.set_overflow(gtk4::Overflow::Hidden);

        let status_label = gtk4::Label::new(None);
        status_label.add_css_class("status-message");
        status_label.set_xalign(1.0);
        status_label.set_ellipsize(gtk4::pango::EllipsizeMode::End);

        footer.append(&hints_box);
        footer.append(&status_label);

        let topbar_motion = Motion::new(&topbar);
        let body_motion = Motion::new(&body);
        let footer_motion = Motion::new(&footer);
        panel.append(&topbar_motion);
        panel.append(&body_motion);
        panel.append(&footer_motion);
        backdrop.append(&panel);

        // Confirmation modal: a dimmed layer over the whole panel with a centred y/N card
        let confirm_layer = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        confirm_layer.add_css_class("confirm-scrim");
        confirm_layer.set_hexpand(true);
        confirm_layer.set_vexpand(true);
        confirm_layer.set_visible(false);

        let confirm_card = gtk4::Box::new(gtk4::Orientation::Vertical, 16);
        confirm_card.add_css_class("confirm-card");
        confirm_card.set_halign(gtk4::Align::Center);
        confirm_card.set_valign(gtk4::Align::Center);
        confirm_card.set_vexpand(true);
        confirm_card.set_size_request(460, -1);

        let confirm_head = gtk4::Box::new(gtk4::Orientation::Horizontal, 14);
        let confirm_icon = gtk4::Label::new(Some("󰀦"));
        confirm_icon.add_css_class("confirm-icon");
        confirm_icon.set_valign(gtk4::Align::Start);
        let confirm_text = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
        confirm_text.set_valign(gtk4::Align::Center);
        confirm_text.set_hexpand(true);
        let confirm_title = gtk4::Label::new(None);
        confirm_title.add_css_class("confirm-title");
        confirm_title.set_xalign(0.0);
        confirm_title.set_wrap(true);
        confirm_title.set_max_width_chars(44);
        let confirm_detail = gtk4::Label::new(None);
        confirm_detail.add_css_class("confirm-detail");
        confirm_detail.set_xalign(0.0);
        confirm_detail.set_wrap(true);
        confirm_detail.set_max_width_chars(52);
        confirm_text.append(&confirm_title);
        confirm_text.append(&confirm_detail);
        confirm_head.append(&confirm_icon);
        confirm_head.append(&confirm_text);

        let confirm_choices = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        confirm_choices.set_halign(gtk4::Align::End);
        let choice = |key: &str, label: &str, classes: &[&str]| {
            let b = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
            b.add_css_class("confirm-choice");
            for c in classes {
                b.add_css_class(c);
            }
            let cap = gtk4::Label::new(Some(key));
            cap.add_css_class("keycap");
            cap.set_valign(gtk4::Align::Center);
            let text = gtk4::Label::new(Some(label));
            b.append(&cap);
            b.append(&text);
            b
        };
        let confirm_no = choice("N", "No", &["default"]);
        let confirm_yes = choice("y", "Yes", &["yes"]);
        confirm_choices.append(&confirm_no);
        confirm_choices.append(&confirm_yes);

        confirm_card.append(&confirm_head);
        confirm_card.append(&confirm_choices);
        confirm_layer.append(&confirm_card);

        // Command overview (`?`): every key and `:` command of the active module in one card
        let help_layer = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        help_layer.add_css_class("confirm-scrim");
        help_layer.set_hexpand(true);
        help_layer.set_vexpand(true);
        help_layer.set_visible(false);

        let help_card = gtk4::Box::new(gtk4::Orientation::Vertical, 14);
        help_card.add_css_class("help-card");
        help_card.set_halign(gtk4::Align::Center);
        help_card.set_valign(gtk4::Align::Center);
        help_card.set_vexpand(true);
        help_card.set_size_request(680, -1);

        let help_head = gtk4::Box::new(gtk4::Orientation::Horizontal, 14);
        help_head.add_css_class("help-head");
        let help_icon = gtk4::Label::new(None);
        help_icon.add_css_class("help-icon");
        help_icon.set_valign(gtk4::Align::Center);
        let help_text = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
        help_text.set_valign(gtk4::Align::Center);
        help_text.set_hexpand(true);
        let help_title = gtk4::Label::new(None);
        help_title.add_css_class("help-title");
        help_title.set_xalign(0.0);
        let help_detail = gtk4::Label::new(None);
        help_detail.add_css_class("help-detail");
        help_detail.set_xalign(0.0);
        help_detail.set_wrap(true);
        help_detail.set_max_width_chars(64);
        help_text.append(&help_title);
        help_text.append(&help_detail);
        help_head.append(&help_icon);
        help_head.append(&help_text);

        let help_scroll = gtk4::ScrolledWindow::new();
        help_scroll.set_policy(gtk4::PolicyType::Never, gtk4::PolicyType::Automatic);
        help_scroll.set_propagate_natural_height(true);
        help_scroll.set_max_content_height(560);
        let help_body = gtk4::Box::new(gtk4::Orientation::Vertical, 12);
        help_scroll.set_child(Some(&help_body));

        help_card.append(&help_head);
        help_card.append(&help_scroll);
        help_layer.append(&help_card);

        // Jump mode (`m`): EasyMotion-style labels drawn over the items on screen
        let jump_layer = gtk4::Fixed::new();
        jump_layer.set_can_target(false);
        jump_layer.set_visible(false);

        let root = gtk4::Overlay::new();
        // The dimmed backdrop colour is its own layer, so it can fade without the content.
        let scrim = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        scrim.add_css_class("overlay-scrim");
        scrim.set_hexpand(true);
        scrim.set_vexpand(true);
        let scrim_motion = Motion::new(&scrim);
        root.set_child(Some(&scrim_motion));
        root.add_overlay(&backdrop);
        root.add_overlay(&jump_layer);
        root.add_overlay(&confirm_layer);
        root.add_overlay(&help_layer);
        window.set_child(Some(&root));

        let overlay = Rc::new(RefCell::new(Self {
            window: window.clone(),
            input_shields: Rc::new(RefCell::new(Vec::new())),
            icon_grid: RefCell::new(None),
            compact: RefCell::new(None),
            stage: anim::Stage {
                scrim: scrim_motion,
                topbar: topbar_motion,
                body: body_motion,
                footer: footer_motion,
                content: content_motion,
            },
            anim_gen: Rc::new(Cell::new(0)),
            closing: Rc::new(Cell::new(false)),
            last_view: RefCell::new(None),
            body,
            mode_badge,
            breadcrumb,
            nav_stack: RefCell::new(Vec::new()),
            last_module: RefCell::new(None),
            opened_directly: false,
            opened_with_command: false,
            calc_slot,
            tab_slot,
            search_pill: search_pill.clone(),
            search_icon,
            search_text,
            count_label,
            content_scroll,
            content_box,
            media_bar,
            media_players: RefCell::new(Vec::new()),
            media_cards: RefCell::new(Vec::new()),
            media_focus: Cell::new(None),
            media_order: RefCell::new(Vec::new()),
            media_polling: Cell::new(false),
            live_polling: Cell::new(false),
            confirm_layer,
            jump_layer,
            confirm_title,
            confirm_detail,
            help_layer,
            help_icon,
            help_title,
            help_detail,
            help_scroll,
            help_body,
            help_built: RefCell::new(None),
            hints_box,
            last_hints: RefCell::new(Vec::new()),
            status_label,
            item_widgets: RefCell::new(Vec::new()),
            header_items: Vec::new(),
            line_numbers: RefCell::new(Vec::new()),
            body_key: RefCell::new(None),
            body_dirty: Cell::new(true),
            rendered_sel: Cell::new(None),
            busy: Cell::new(false),
            status_busy: Cell::new(false),
            scroll_tick_active: Cell::new(false),
            content_width: Cell::new(content_w),
            vim: VimState::default(),
            visible: false,
            config,
            state,
            registry,
            signal_tx,
        }));

        // Clicking Yes / No in the confirmation modal answers like the y / n keys
        for (widget, key) in [(&confirm_yes, 'y'), (&confirm_no, 'n')] {
            let click = gtk4::GestureClick::new();
            let ov = Rc::clone(&overlay);
            click.connect_released(move |_, _, _, _| {
                let Ok(mut this) = ov.try_borrow_mut() else {
                    return;
                };
                if matches!(this.vim.mode, VimMode::Confirm { .. }) {
                    this.on_key(KeyInput::Char(key), &ov);
                }
            });
            widget.add_controller(click);
        }

        // Clicking the GNOME search pill focuses filter mode (or opens apps from leader)
        let pill_click = gtk4::GestureClick::new();
        {
            let ov = Rc::clone(&overlay);
            pill_click.connect_released(move |_, _, _, _| {
                let mut borrow = ov.borrow_mut();
                match borrow.vim.mode {
                    VimMode::Leader => borrow.open_module("apps", true, &ov),
                    VimMode::ModuleNormal => {
                        borrow.vim.mode = VimMode::Filter;
                        borrow.render(&ov);
                    }
                    _ => {}
                }
            });
        }
        search_pill.add_controller(pill_click);

        // Global keyboard capture controller for Vim modal handling
        let key_ctrl = gtk4::EventControllerKey::new();
        key_ctrl.set_propagation_phase(gtk4::PropagationPhase::Capture);
        {
            let ov = Rc::clone(&overlay);
            key_ctrl.connect_key_pressed(move |_, key, _keycode, mods| {
                if let Some(input) = translate_gdk_key(key, mods) {
                    ov.borrow_mut().on_key(input, &ov);
                    return gtk4::glib::Propagation::Stop;
                }
                gtk4::glib::Propagation::Proceed
            });
        }
        window.add_controller(key_ctrl);

        // Click on the empty side margins of the full-screen overlay closes it
        let click_ctrl = gtk4::GestureClick::new();
        {
            let ov = Rc::clone(&overlay);
            let body_ref = overlay.borrow().body.clone();
            let backdrop_ref = backdrop.clone();
            click_ctrl.connect_released(move |_, _, x, y| {
                if let Some(bounds) = body_ref.compute_bounds(&backdrop_ref) {
                    let in_rows =
                        y >= bounds.y() as f64 && y <= (bounds.y() + bounds.height()) as f64;
                    let in_cols =
                        x >= bounds.x() as f64 && x <= (bounds.x() + bounds.width()) as f64;
                    if in_rows && !in_cols {
                        ov.borrow_mut().close();
                    }
                }
            });
        }
        backdrop.add_controller(click_ctrl);

        // Scrolling near the end of a partly built compact grid builds the next rows
        {
            let weak = Rc::downgrade(&overlay);
            let adj = overlay.borrow().content_scroll.vadjustment();
            adj.connect_value_changed(move |adj| {
                if adj.value() + 2.0 * adj.page_size() < adj.upper() {
                    return;
                }
                let Some(rc) = weak.upgrade() else {
                    return;
                };
                let Ok(ov) = rc.try_borrow() else {
                    return;
                };
                let rows = ov.compact_screen_rows();
                ov.build_compact_rows(rows, 0, &rc);
            });
        }

        // Once the shell has settled, prepare the launcher icons and the emoji board in the
        // background, so even their first open finds everything drawn.
        if overlay.borrow().registry.by_id("apps").is_some() {
            let content = overlay.borrow().content_box.clone();
            glib::timeout_add_local_once(Duration::from_secs(1), move || {
                prewarm_app_icons(content.scale_factor());
            });
        }
        if overlay.borrow().registry.by_id("emoji").is_some() {
            let content = overlay.borrow().content_box.clone();
            glib::timeout_add_local_once(Duration::from_secs(2), move || {
                let items = crate::modules::emoji::shared();
                let (texts, glyphs): (Vec<_>, Vec<_>) =
                    items.iter().partition(|it| it.meta.contains_key("text"));
                let icons =
                    |list: Vec<&ModuleItem>| list.iter().map(|it| it.icon.clone()).collect();
                super::glyph_cache::prewarm(&content, icons(glyphs), icons(texts));
            });
        }

        overlay
    }

    /// Feeds wallpaper names to `:wallpaper` / `:p` argument completion.
    fn refresh_wallpaper_names(&self) {
        let names = wallpaper::discover_wallpapers(&self.config.wallpaper)
            .into_iter()
            .map(|w| (w.name, w.pack))
            .collect();
        crate::vim::set_wallpaper_names(names);
    }

    /// Overlay settings from config.yaml with the layout page's changes applied.
    fn vim_config(&self) -> crate::config::VimConfig {
        self.config.effective_vim(&self.state)
    }

    /// Configured launcher columns, or as many as fit the current content width.
    fn app_grid_columns(&self) -> usize {
        match self.vim_config().app_grid_columns {
            0 => auto_app_columns(self.content_width.get()),
            n => n as usize,
        }
    }

    fn apply_content_width(&mut self) {
        let w = compute_content_width(self.vim_config().overlay_width);
        self.content_width.set(w);
        // The monitor may have changed since the items were loaded: refit the launcher grid.
        let refit = self
            .vim
            .active_module_id
            .as_deref()
            .and_then(|id| self.registry.by_id(id))
            .is_some_and(|m| {
                m.view_mode() == ModuleViewMode::IconGrid
                    && m.grid_columns().is_none()
                    && !(m.id() == "apps" && !self.vim_config().apps_grid)
            });
        if refit {
            self.vim.grid_columns = self.app_grid_columns();
        }
        self.body.set_size_request(w, -1);
        let pill_w = (w - 160).clamp(380, 620);
        self.search_pill.set_size_request(pill_w, -1);
        self.calc_slot.set_size_request(pill_w, -1);
    }

    pub fn update_config(
        &mut self,
        config: Config,
        state: RuntimeState,
        mut registry: ModuleRegistry,
    ) {
        registry.set_keybinds(&config.effective_keybinds(&state));
        self.config = config;
        self.state = state;
        self.registry = registry;
        self.apply_content_width();
        self.body_dirty.set(true);
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn toggle(&mut self, self_rc: &Rc<RefCell<Self>>) {
        if self.visible {
            self.close();
        } else {
            let default_view = self.config.vim.default_view.clone();
            if default_view.eq_ignore_ascii_case("leader")
                || default_view.eq_ignore_ascii_case("menu")
                || default_view.is_empty()
            {
                self.open_leader(self_rc);
            } else {
                self.open_module(&default_view, false, self_rc);
            }
        }
    }

    /// Opens the leader menu, or closes the overlay if the leader menu is already showing.
    pub fn toggle_leader(&mut self, self_rc: &Rc<RefCell<Self>>) {
        if self.visible && self.vim.active_module_id.is_none() && self.vim.mode == VimMode::Leader {
            self.close();
        } else {
            self.open_leader(self_rc);
        }
    }

    pub fn open_leader(&mut self, self_rc: &Rc<RefCell<Self>>) {
        self.opened_directly = false;
        self.opened_with_command = false;
        self.nav_stack.borrow_mut().clear();
        self.state = RuntimeState::load();
        self.vim.reset_to_leader();
        self.show();
        self.render(self_rc);
    }

    pub fn open_module(&mut self, id: &str, force_filter: bool, self_rc: &Rc<RefCell<Self>>) {
        if id.eq_ignore_ascii_case("leader") || id.eq_ignore_ascii_case("menu") {
            self.open_leader(self_rc);
            return;
        }
        // Action modules (Screenshot) run instead of opening a page
        if let Some(outcome) = self.registry.by_id(id).and_then(|m| m.launch()) {
            self.handle_outcome(outcome, self_rc);
            return;
        }
        self.opened_directly = false;
        self.opened_with_command = false;
        self.state = RuntimeState::load();
        let Some(module_id) = self.registry.by_id(id).map(|m| {
            m.on_open();
            m.opened_as(id);
            m.id().to_string()
        }) else {
            self.vim.reset_to_leader();
            self.vim.set_status(format!("Unknown module `{id}`"), true);
            self.show();
            self.render(self_rc);
            return;
        };

        self.nav_stack.borrow_mut().clear();
        *self.last_module.borrow_mut() = Some(module_id.clone());
        self.vim.active_module_id = Some(module_id.clone());
        self.vim.category_idx = 0;
        self.vim.filter_query.clear();
        self.vim.calc_item = None;
        self.vim.selected = 0;
        self.vim.count_prefix = None;
        self.vim.pending_g = false;
        self.vim.pending_z = false;

        let auto_filter = self
            .registry
            .by_id(&module_id)
            .map(|m| m.auto_filter(&self.config))
            .unwrap_or(false);

        self.vim.auto_filter = auto_filter;
        self.vim.mode = if force_filter || auto_filter {
            VimMode::Filter
        } else {
            VimMode::ModuleNormal
        };

        self.reload_active_module_items();
        if let Some(tab) = self
            .registry
            .by_id(&module_id)
            .and_then(|m| m.initial_tab())
        {
            if let Some(idx) = self.vim.categories.iter().position(|(n, _)| n == &tab) {
                self.vim.category_idx = idx;
                self.vim.recompute_filter();
            }
        }
        if let Some(id) = self
            .registry
            .by_id(&module_id)
            .and_then(|m| m.initial_selection())
        {
            self.vim.select_by_id(&id);
        }
        self.show();
        self.render(self_rc);
    }

    /// Opens a module from outside the overlay (keybind, bar click, `laishell open`).
    /// `Esc` from such a module closes the overlay rather than showing the leader menu.
    pub fn open_module_direct(&mut self, id: &str, self_rc: &Rc<RefCell<Self>>) {
        self.open_module(id, false, self_rc);
        self.opened_directly = self.vim.active_module_id.is_some();
    }

    /// Opens a module with its search bar prefilled (used by `:find <query>`).
    pub fn open_module_query(&mut self, id: &str, query: &str, self_rc: &Rc<RefCell<Self>>) {
        self.open_module(id, true, self_rc);
        if self.vim.active_module_id.is_some() {
            self.vim.filter_query = query.to_string();
            self.vim.recompute_filter();
            self.vim.selected = 0;
            self.body_dirty.set(true);
            self.render(self_rc);
        }
    }

    /// Opens the App Launcher with the `:` Ex-command line active (as if `:` had been
    /// typed into its empty search bar), optionally pre-filled with `initial`.
    /// Closes the overlay if it is already showing an Ex-command line.
    pub fn open_command(&mut self, initial: &str, self_rc: &Rc<RefCell<Self>>) {
        if self.visible && matches!(self.vim.mode, VimMode::ExCommand { .. }) {
            self.close();
            return;
        }
        self.open_module("apps", true, self_rc);
        if self.vim.active_module_id.as_deref() != Some("apps") {
            return;
        }
        self.vim
            .enter_ex_mode(ExReturnMode::Filter, initial.trim_start());
        self.opened_directly = true;
        self.opened_with_command = true;
        self.body_dirty.set(true);
        self.render(self_rc);
    }

    pub fn execute_ex_raw(&mut self, raw: &str, self_rc: &Rc<RefCell<Self>>) {
        let cmd = crate::vim::parse_ex_command(raw, &self.registry);
        self.run_ex_command(cmd, self_rc);
    }

    /// Closes the overlay, playing the close animation first when one is chosen.
    pub fn close(&mut self) {
        self.close_with(true);
    }

    /// Hides the overlay at once, without the close animation.
    fn close_now(&mut self) {
        self.close_with(false);
    }

    fn close_with(&mut self, animate: bool) {
        // Already on its way out: the pending hide finishes the job.
        if animate && self.closing.get() {
            return;
        }
        let was_open = self.visible;
        self.media_order.borrow_mut().clear();
        self.set_media_focus(None);
        self.visible = false;
        self.opened_with_command = false;
        if let Some(toplevel) = self.toplevel() {
            toplevel.restore_system_shortcuts();
        }
        let gen = self.anim_gen.get() + 1;
        self.anim_gen.set(gen);
        let (open_style, _, speed) = self.animations();
        let duration = if animate && was_open && self.window.is_visible() {
            anim::close_duration_ms(open_style, speed)
        } else {
            0
        };
        if duration == 0 {
            self.closing.set(false);
            hide_overlay_window(&self.window, &self.input_shields);
        } else {
            // Hand the keyboard back right away (to an app just launched, say) and hide the
            // window once the animation has played.
            self.window.set_keyboard_mode(KeyboardMode::None);
            self.stage.close(open_style, speed);
            self.closing.set(true);
            let window = self.window.clone();
            let shields = Rc::clone(&self.input_shields);
            let gen_cell = Rc::clone(&self.anim_gen);
            let closing = Rc::clone(&self.closing);
            glib::timeout_add_local_once(
                Duration::from_millis(u64::from(duration) + 16),
                move || {
                    if gen_cell.get() == gen {
                        closing.set(false);
                        hide_overlay_window(&window, &shields);
                    }
                },
            );
        }
        self.vim.reset_to_leader();
        let _ = self
            .signal_tx
            .send_blocking(OverlaySignal::VisibilityChanged(false));
    }

    /// The chosen animations; all off when the desktop asks for no animations.
    fn animations(
        &self,
    ) -> (
        crate::config::OpenAnimation,
        crate::config::SwitchAnimation,
        crate::config::AnimationSpeed,
    ) {
        let vim = self.vim_config();
        let enabled = gtk4::Settings::default().is_none_or(|s| s.is_gtk_enable_animations())
            && crate::system::power::animations_enabled();
        if enabled {
            (
                vim.open_animation,
                vim.switch_animation,
                vim.animation_speed,
            )
        } else {
            (
                crate::config::OpenAnimation::None,
                crate::config::SwitchAnimation::None,
                vim.animation_speed,
            )
        }
    }

    /// Plays the opening; `resume` when reopened while the close animation still plays.
    fn start_open_animation(&self, resume: bool) {
        let (open, _, speed) = self.animations();
        self.stage.open(open, speed, resume);
    }

    /// Plays the switch animation when the view changed since the last render: into or out of
    /// a module or one of its pages (the whole column), or to another tab (the list only).
    fn animate_view_switch(&self) {
        let module = self.vim.active_module_id.clone();
        let page = module
            .as_deref()
            .and_then(|id| self.registry.by_id(id))
            .and_then(|m| m.breadcrumb_suffix());
        let depth = page.as_deref().map_or(0, |p| p.split(" › ").count());
        let sig = ViewSig {
            module,
            page,
            depth,
            category: self.vim.category_idx,
        };
        let Some(prev) = self.last_view.replace(Some(sig.clone())) else {
            return;
        };
        // A background refresh while closing would replace the close animation of the column.
        if !self.visible || self.closing.get() {
            return;
        }
        let (_, switch, speed) = self.animations();
        if prev == sig || switch == crate::config::SwitchAnimation::None {
            return;
        }
        use anim::Direction::{Back, Forward};
        if prev.module != sig.module {
            let dir = if sig.module.is_none() { Back } else { Forward };
            self.stage.switch(switch, speed, dir, true);
        } else if prev.page != sig.page {
            let dir = if sig.depth < prev.depth {
                Back
            } else {
                Forward
            };
            self.stage.switch(switch, speed, dir, true);
        } else {
            let dir = if sig.category < prev.category {
                Back
            } else {
                Forward
            };
            self.stage.switch(switch, speed, dir, false);
        }
    }

    fn toplevel(&self) -> Option<gdk::Toplevel> {
        self.window
            .surface()
            .and_then(|s| s.downcast::<gdk::Toplevel>().ok())
    }

    fn show(&mut self) {
        self.refresh_wallpaper_names();
        self.apply_content_width();
        self.body_dirty.set(true);
        self.visible = true;
        let was_visible = self.window.is_visible();
        // Opening from hidden, or reopening while the close animation still plays.
        let fresh = !was_visible || self.closing.get();
        // Cancels a pending hide from the close animation.
        self.anim_gen.set(self.anim_gen.get() + 1);
        self.closing.set(false);
        if fresh {
            self.window.set_keyboard_mode(KeyboardMode::Exclusive);
            *self.last_view.borrow_mut() = None;
            self.start_open_animation(was_visible);
        }
        if !was_visible {
            // Pin the overlay to the monitor its width was computed for, and block pointer
            // input on every other monitor (keyboard input is already exclusive).
            let target = overlay_monitor();
            self.window.set_monitor(target.as_ref());
            let app = self.window.application();
            let mut shields = self.input_shields.borrow_mut();
            for shield in shields.drain(..) {
                shield.destroy();
            }
            for mon in all_monitors() {
                if target.as_ref() != Some(&mon) {
                    shields.push(input_shield(app.clone(), &mon));
                }
            }
        }
        self.window.set_visible(true);
        self.window.present();
        if fresh {
            // Ask the compositor to stop handling its own keybinds (workspace, focus, group…)
            // while the overlay is open. Binds marked `dont_inhibit` (laishell's) still work.
            if let Some(toplevel) = self.toplevel() {
                toplevel.inhibit_system_shortcuts(None::<&gdk::Event>);
            }
        }
        let _ = self
            .signal_tx
            .send_blocking(OverlaySignal::VisibilityChanged(true));
    }

    fn reload_active_module_items(&mut self) {
        let Some(mod_id) = self.vim.active_module_id.clone() else {
            return;
        };
        let Some(module) = self.registry.by_id(&mod_id) else {
            return;
        };
        let mut view_mode = module.view_mode();
        if mod_id == "apps" && !self.vim_config().apps_grid {
            view_mode = ModuleViewMode::List;
        }
        self.vim.grid_columns = match view_mode {
            ModuleViewMode::List => 1,
            _ if module.grid_columns().is_some() => module.grid_columns().unwrap_or(1).max(1),
            ModuleViewMode::IconGrid => self.app_grid_columns(),
            ModuleViewMode::CompactGrid => COMPACT_GRID_COLUMNS,
            ModuleViewMode::ThumbnailGrid => THUMBNAIL_GRID_COLUMNS,
        };
        self.vim.shelf_nav = view_mode == ModuleViewMode::List && module.shelf_navigation();
        self.vim.max_results = module.max_results();
        self.vim.max_search_results = module.max_search_results();
        let ctx = ModuleContext {
            config: &self.config,
            state: &mut self.state,
        };
        match module.shared_items(&ctx) {
            Some(shared) => self.vim.set_shared_items(shared, view_mode),
            None => {
                let items = module.items(&ctx);
                self.vim.set_items(items, view_mode);
            }
        }
        // After `items`, so a module can build both from one query.
        self.header_items = module.header_items();
        self.vim.module_keys = self
            .header_items
            .iter()
            .filter_map(|it| it.meta.get("key")?.chars().next())
            .collect();
        self.body_dirty.set(true);
    }

    fn theme_names(&self) -> Vec<String> {
        theme::all_themes(&self.config)
            .into_iter()
            .map(|t| t.name)
            .collect()
    }

    fn copy_to_clipboard(text: &str) {
        if let Some(disp) = gdk::Display::default() {
            disp.clipboard().set_text(text);
        }
    }

    fn on_key(&mut self, key: KeyInput, self_rc: &Rc<RefCell<Self>>) {
        // Now-playing cards, when focused, own the keyboard
        if self.media_focus.get().is_some() && self.handle_media_key(key.clone(), self_rc) {
            return;
        }
        // Leader menu: Enter reopens the module you used last (it is highlighted)
        if key == KeyInput::Enter && self.vim.mode == VimMode::Leader {
            let last = self.last_module.borrow().clone();
            if let Some(id) = last {
                self.open_module(&id, false, self_rc);
                return;
            }
        }
        // `Ctrl-t` jumps from the launcher to the now-playing cards
        if key == KeyInput::Ctrl('t')
            && self.vim.active_module_id.as_deref() == Some("apps")
            && !matches!(self.vim.mode, VimMode::ExCommand { .. })
            && !self.media_players.borrow().is_empty()
        {
            self.set_media_focus(Some(0));
            self.render(self_rc);
            return;
        }
        let theme_names = self.theme_names();
        let is_escape = matches!(key, KeyInput::Escape | KeyInput::Ctrl('['));

        // Opened via `laishell command`: `Esc` on its active Ex-command line closes
        // the launcher instead of falling back to the app filter.
        if is_escape
            && self.opened_with_command
            && matches!(self.vim.mode, VimMode::ExCommand { .. })
        {
            self.close();
            return;
        }

        let effect = self.vim.handle_key(key, &self.registry, &theme_names);
        match effect {
            VimEffect::None => {}
            VimEffect::Redraw => self.render(self_rc),
            VimEffect::CloseOverlay => self.close(),
            VimEffect::ReturnToLeader => {
                // Allow nested module subviews (e.g. Display › eDP-1 › Resolution) to step back first
                let stepped_back = self
                    .vim
                    .active_module_id
                    .as_deref()
                    .and_then(|id| self.registry.by_id(id))
                    .map(|m| m.go_back())
                    .unwrap_or(false);
                if stepped_back {
                    self.vim.filter_query.clear();
                    self.vim.selected = 0;
                    self.reload_active_module_items();
                    self.restore_nav_frame();
                    self.render(self_rc);
                } else if is_escape && self.opened_directly {
                    // Opened via keybind: `Esc` dismisses instead of revealing the leader menu
                    self.close();
                } else {
                    // `Esc` goes to the leader menu (Esc there closes the overlay)
                    self.opened_directly = false;
                    self.vim.reset_to_leader();
                    self.render(self_rc);
                }
            }
            VimEffect::OpenModule { id, start_filter } => {
                self.open_module(&id, start_filter, self_rc);
            }
            VimEffect::TriggerAction(action) => {
                self.trigger_module_action(action, self_rc);
            }
            VimEffect::SubmitPrompt { context_id, input } => {
                let Some(mod_id) = self.vim.active_module_id.clone() else {
                    return;
                };
                let busy = if input.is_empty() {
                    None
                } else {
                    self.registry
                        .by_id(&mod_id)
                        .and_then(|m| m.busy_prompt_message(&context_id))
                };
                let job = move |this: &mut Self, rc: &Rc<RefCell<Self>>| {
                    if let Some(module) = this.registry.by_id(&mod_id) {
                        let mut ctx = ModuleContext {
                            config: &this.config,
                            state: &mut this.state,
                        };
                        let outcome = module.submit_prompt(&context_id, &input, &mut ctx);
                        this.handle_outcome(outcome, rc);
                    }
                };
                match busy {
                    Some(msg) => self.run_after_busy(msg, self_rc, job),
                    None => job(self, self_rc),
                }
            }
            VimEffect::ConfirmAction { action_id } => {
                if let Some(mod_id) = self.vim.active_module_id.clone() {
                    let depth_before = self.view_depth(&mod_id);
                    if let Some(module) = self.registry.by_id(&mod_id) {
                        let mut ctx = ModuleContext {
                            config: &self.config,
                            state: &mut self.state,
                        };
                        let outcome = module.confirm(&action_id, &mut ctx);
                        self.handle_outcome(outcome, self_rc);
                        // A confirmed action may leave a menu whose subject is gone
                        if self.view_depth(&mod_id) < depth_before {
                            self.restore_nav_frame();
                            self.render(self_rc);
                        }
                        if mod_id == "display" {
                            self.notify_display_changed();
                        }
                    }
                }
            }
            VimEffect::ExecuteExCommand(cmd) => {
                self.run_ex_command(cmd, self_rc);
            }
            VimEffect::ModuleKey(c) => self.trigger_shortcut(c, self_rc),
            VimEffect::StartJump => {
                let visible = self.on_screen_positions();
                self.vim.start_jump(visible);
                self.render(self_rc);
            }
            VimEffect::ScrollSelected(align) => {
                self.render(self_rc);
                self.align_selection(align);
            }
            VimEffect::ScrollHelp(steps) => {
                let adj = self.help_scroll.vadjustment();
                let max = adj.upper() - adj.page_size();
                let to = match steps {
                    isize::MIN => adj.lower(),
                    isize::MAX => max,
                    n => adj.value() + n as f64 * 48.0,
                };
                adj.set_value(to.clamp(adj.lower(), max.max(adj.lower())));
            }
        }
    }

    /// Item positions whose widget is at least partly inside the scrolled viewport
    /// (the calculator banner, outside the scroll area, always counts).
    fn on_screen_positions(&self) -> Vec<usize> {
        const EDGE: f32 = 6.0;
        let adj = self.content_scroll.vadjustment();
        let (top, bottom) = (adj.value() as f32, (adj.value() + adj.page_size()) as f32);
        self.item_widgets
            .borrow()
            .iter()
            .enumerate()
            .filter(|(_, w)| {
                if !w.is_mapped() {
                    return false;
                }
                if !w.is_ancestor(&self.content_box) {
                    return true;
                }
                w.compute_bounds(&self.content_box)
                    .is_some_and(|b| b.y() + b.height() > top + EDGE && b.y() < bottom - EDGE)
            })
            .map(|(pos, _)| pos)
            .collect()
    }

    /// Draws a label at the top-left corner of every jump target still matching what was typed.
    fn render_jump_labels(&self) {
        while let Some(child) = self.jump_layer.first_child() {
            self.jump_layer.remove(&child);
        }
        let VimMode::Jump { targets, typed } = &self.vim.mode else {
            self.jump_layer.set_visible(false);
            return;
        };
        let widgets = self.item_widgets.borrow();
        for (label, pos) in targets {
            let Some(rest) = label.strip_prefix(typed.as_str()) else {
                continue;
            };
            let Some(bounds) = widgets
                .get(*pos)
                .and_then(|w| w.compute_bounds(&self.jump_layer))
            else {
                continue;
            };
            let lbl = gtk4::Label::new(Some(rest));
            lbl.add_css_class("jump-label");
            if !typed.is_empty() {
                lbl.add_css_class("partial");
            }
            self.jump_layer
                .put(&lbl, bounds.x() as f64 + 2.0, bounds.y() as f64 + 2.0);
        }
        self.jump_layer.set_visible(true);
    }

    /// Shows `msg` in the statusline, lets GTK paint it, then runs `job` (which may block, e.g.
    /// `nmcli` connecting). Further actions are ignored until the job has started.
    fn run_after_busy(
        &mut self,
        msg: String,
        self_rc: &Rc<RefCell<Self>>,
        job: impl FnOnce(&mut Self, &Rc<RefCell<Self>>) + 'static,
    ) {
        self.busy.set(true);
        self.status_busy.set(true);
        self.vim.set_status(msg, false);
        self.render(self_rc);
        let ov = Rc::clone(self_rc);
        // A short delay (rather than idle) so the frame with the message is actually presented.
        glib::timeout_add_local_once(Duration::from_millis(40), move || {
            let mut this = ov.borrow_mut();
            this.busy.set(false);
            this.status_busy.set(false);
            this.vim.clear_status();
            job(&mut this, &ov);
            if this.visible {
                this.render(&ov);
            }
        });
    }

    fn trigger_module_action(&mut self, action: ItemAction, self_rc: &Rc<RefCell<Self>>) {
        let selected_item = self.vim.selected_item().cloned();
        self.trigger_item_action(selected_item, action, self_rc);
    }

    /// A header shortcut key (see `CommandModule::header_items`): activates that header item.
    fn trigger_shortcut(&mut self, key: char, self_rc: &Rc<RefCell<Self>>) {
        let item = self
            .header_items
            .iter()
            .find(|it| it.meta.get("key").and_then(|k| k.chars().next()) == Some(key))
            .cloned();
        if let Some(item) = item {
            self.trigger_item_action(Some(item), ItemAction::Select, self_rc);
        }
    }

    fn trigger_item_action(
        &mut self,
        selected_item: Option<ModuleItem>,
        action: ItemAction,
        self_rc: &Rc<RefCell<Self>>,
    ) {
        if self.busy.get() {
            return;
        }
        let Some(mod_id) = self.vim.active_module_id.clone() else {
            return;
        };
        let busy = self
            .registry
            .by_id(&mod_id)
            .and_then(|m| m.busy_message(selected_item.as_ref(), action));
        match busy {
            Some(msg) => self.run_after_busy(msg, self_rc, move |this, rc| {
                this.run_module_action(&mod_id, action, selected_item, rc);
            }),
            None => self.run_module_action(&mod_id, action, selected_item, self_rc),
        }
    }

    fn run_module_action(
        &mut self,
        mod_id: &str,
        action: ItemAction,
        selected_item: Option<ModuleItem>,
        self_rc: &Rc<RefCell<Self>>,
    ) {
        let depth_before = self.view_depth(mod_id);
        let category_before = self.vim.category_idx;
        let outcome = if let Some(module) = self.registry.by_id(mod_id) {
            let mut ctx = ModuleContext {
                config: &self.config,
                state: &mut self.state,
            };
            module.activate(selected_item.as_ref(), action, &mut ctx)
        } else {
            return;
        };
        let is_identify = matches!(outcome, ModuleOutcome::IdentifyDisplays);
        self.handle_outcome(outcome, self_rc);
        if mod_id == "display" && !is_identify {
            self.notify_display_changed();
        }
        // Entering a nested view: remember which item and tab we came from for the way back
        let depth_after = self.view_depth(mod_id);
        if depth_after > depth_before {
            if let Some(item) = selected_item {
                self.nav_stack.borrow_mut().push((item.id, category_before));
            }
            // A new menu starts at its top (or at the newest line for a followed log), unfiltered.
            if !self.vim.filter_query.is_empty() {
                self.vim.filter_query.clear();
                self.vim.recompute_filter();
            }
            if self.vim.mode == VimMode::Filter {
                self.vim.mode = VimMode::ModuleNormal;
            }
            let follows = self
                .registry
                .by_id(mod_id)
                .is_some_and(|m| m.follows_tail());
            self.vim.selected = if follows {
                self.vim.filtered_len().saturating_sub(1)
            } else {
                0
            };
            self.render(self_rc);
        } else if depth_after < depth_before {
            self.restore_nav_frame();
            self.render(self_rc);
        }
    }

    /// Runs an Ex command a module handles itself (`:docker stop web`). The module is shown
    /// (kept as is when already open) so its confirmations, progress and results are visible.
    fn run_module_command(&mut self, module: &str, args: &str, self_rc: &Rc<RefCell<Self>>) {
        let Some(mod_id) = self.registry.by_id(module).map(|m| m.id().to_string()) else {
            self.vim
                .set_status(format!("Unknown module `{module}`"), true);
            return;
        };
        let is_action = self
            .registry
            .by_id(&mod_id)
            .is_some_and(|m| m.launch().is_some());
        if is_action {
            if let Some(module) = self.registry.by_id(&mod_id) {
                let mut ctx = ModuleContext {
                    config: &self.config,
                    state: &mut self.state,
                };
                let outcome = module.run_command(args, &mut ctx);
                self.handle_outcome(outcome, self_rc);
            }
            return;
        }
        if !self.visible || self.vim.active_module_id.as_deref() != Some(mod_id.as_str()) {
            self.open_module(&mod_id, false, self_rc);
        }
        if self.vim.mode == VimMode::Filter {
            self.vim.mode = VimMode::ModuleNormal;
        }
        let depth_before = self.view_depth(&mod_id);
        let Some(module) = self.registry.by_id(&mod_id) else {
            return;
        };
        let mut ctx = ModuleContext {
            config: &self.config,
            state: &mut self.state,
        };
        let outcome = module.run_command(args, &mut ctx);
        self.handle_outcome(outcome, self_rc);
        // A command that opened a nested view (followed logs) starts where that view starts
        if self.visible && self.view_depth(&mod_id) > depth_before {
            let follows = self
                .registry
                .by_id(&mod_id)
                .is_some_and(|m| m.follows_tail());
            self.vim.selected = if follows {
                self.vim.filtered_len().saturating_sub(1)
            } else {
                0
            };
            self.render(self_rc);
        }
    }

    /// How many nested views deep a module currently is (0 = its top level).
    fn view_depth(&self, mod_id: &str) -> usize {
        self.registry
            .by_id(mod_id)
            .and_then(|m| m.breadcrumb_suffix())
            .map(|s| s.split(" › ").count())
            .unwrap_or(0)
    }

    /// Pops one saved navigation frame and restores both its tab (if tabbed) and item selection.
    fn restore_nav_frame(&mut self) {
        if let Some((id, cat)) = self.nav_stack.borrow_mut().pop() {
            if !self.vim.categories.is_empty() {
                self.vim.category_idx = cat.min(self.vim.categories.len() - 1);
                self.vim.recompute_filter();
            }
            self.vim.select_by_id(&id);
        }
    }

    /// Closes the overlay, waits for it to fade out, then starts the screenshot picker.
    fn start_screenshot(&mut self, request: crate::system::screenshot::ShotRequest) {
        let Some(app) = self.window.application() else {
            return;
        };
        let was_visible = self.visible;
        if was_visible {
            self.close_now();
        }
        let theme_name = self
            .state
            .active_theme
            .as_deref()
            .unwrap_or(&self.config.theme);
        let palette = theme::resolve_theme(&self.config, theme_name).palette;
        let cfg = self.config.screenshot.clone();
        let delay = if was_visible { cfg.delay_ms } else { 0 };
        glib::timeout_add_local_once(Duration::from_millis(delay), move || {
            super::screenshot::start(&app, &cfg, &palette, request);
        });
    }

    fn flash_identify_displays(&mut self) {
        if let Some(app) = self.window.application() {
            let n = super::display_stage::flash_identify_osd(&app);
            if n > 0 {
                self.vim.set_status(
                    format!("Identifying {n} display{}", if n == 1 { "" } else { "s" }),
                    false,
                );
            } else {
                self.vim
                    .set_status("No Wayland monitors available to identify", true);
            }
        }
    }

    fn handle_outcome(&mut self, outcome: ModuleOutcome, self_rc: &Rc<RefCell<Self>>) {
        match outcome {
            ModuleOutcome::Close(_) => self.close(),
            ModuleOutcome::Refresh(msg) => {
                self.reload_active_module_items();
                if let Some(m) = msg {
                    self.vim.set_status(m, false);
                }
                self.render(self_rc);
            }
            ModuleOutcome::Stay(msg) => {
                if let Some(m) = msg {
                    self.vim.set_status(m, false);
                }
                self.render(self_rc);
            }
            ModuleOutcome::Error(err) => {
                self.vim.set_status(err, true);
                self.render(self_rc);
            }
            ModuleOutcome::CopyToClipboard { text, message } => {
                Self::copy_to_clipboard(&text);
                self.vim.set_status(message, false);
                self.render(self_rc);
            }
            ModuleOutcome::CopyAndClose { text, message } => {
                Self::copy_to_clipboard(&text);
                self.close();
                self.vim.set_status(message, false);
            }
            ModuleOutcome::Prompt {
                prompt,
                secret,
                context_id,
            } => {
                self.vim.mode = VimMode::PromptInput {
                    prompt,
                    secret,
                    context_id,
                    buffer: String::new(),
                };
                self.render(self_rc);
            }
            ModuleOutcome::EditText {
                prompt,
                context_id,
                initial,
            } => {
                self.vim.mode = VimMode::PromptInput {
                    prompt,
                    secret: false,
                    context_id,
                    buffer: initial,
                };
                self.render(self_rc);
            }
            ModuleOutcome::Confirm { prompt, action_id } => {
                self.vim.mode = VimMode::Confirm { prompt, action_id };
                self.render(self_rc);
            }
            ModuleOutcome::ApplyTheme(name) => {
                self.state.active_theme = Some(name.clone());
                let _ = self.state.save();
                let _ = self
                    .signal_tx
                    .send_blocking(OverlaySignal::ApplyTheme(name.clone()));
                self.reload_active_module_items();
                self.vim.set_status(format!("Theme → {name}"), false);
                self.render(self_rc);
            }
            ModuleOutcome::LockSettingsChanged(msg) => {
                let _ = self
                    .signal_tx
                    .send_blocking(OverlaySignal::LockSettingsChanged);
                self.reload_active_module_items();
                if let Some(m) = msg {
                    self.vim.set_status(m, false);
                }
                self.render(self_rc);
            }
            ModuleOutcome::SettingsChanged(msg) => {
                self.registry
                    .set_keybinds(&self.config.effective_keybinds(&self.state));
                let _ = self.signal_tx.send_blocking(OverlaySignal::SettingsChanged);
                self.apply_content_width();
                self.reload_active_module_items();
                if let Some(m) = msg {
                    self.vim.set_status(m, false);
                }
                self.render(self_rc);
            }
            ModuleOutcome::PowerProfileChanged(msg) => {
                let _ = self
                    .signal_tx
                    .send_blocking(OverlaySignal::PowerProfileChanged);
                self.reload_active_module_items();
                if let Some(m) = msg {
                    self.vim.set_status(m, false);
                }
                self.render(self_rc);
            }
            ModuleOutcome::Screenshot(request) => {
                self.start_screenshot(request);
            }
            ModuleOutcome::IdentifyDisplays => {
                self.flash_identify_displays();
                self.render(self_rc);
            }
            ModuleOutcome::ReloadConfig => {
                let _ = self.signal_tx.send_blocking(OverlaySignal::ReloadConfig);
                self.vim.set_status("Reloaded config.yaml", false);
                self.render(self_rc);
            }
        }
    }

    /// Asks the daemon to refit the bars after a monitor change (mirroring an output does not
    /// always emit a Hyprland hotplug event). Cheap when nothing changed: the bar manager only
    /// rebuilds if the set of monitors that should have a bar differs.
    fn notify_display_changed(&self) {
        let _ = self.signal_tx.send_blocking(OverlaySignal::DisplayChanged);
    }

    fn finish_ex_result(
        &mut self,
        res: Result<String, String>,
        refresh_module: Option<&str>,
        self_rc: &Rc<RefCell<Self>>,
    ) {
        match res {
            Ok(msg) => {
                self.vim.set_status(msg, false);
                if refresh_module == Some("display") {
                    self.notify_display_changed();
                }
            }
            Err(e) => self.vim.set_status(e, true),
        }
        if self.visible {
            if let Some(target_mod) = refresh_module {
                if self.vim.active_module_id.as_deref() == Some(target_mod) {
                    self.reload_active_module_items();
                }
            }
            self.render(self_rc);
        }
    }

    fn run_ex_command(&mut self, cmd: ExCommand, self_rc: &Rc<RefCell<Self>>) {
        match cmd {
            ExCommand::Quit => self.close(),
            ExCommand::Reload => {
                let _ = self.signal_tx.send_blocking(OverlaySignal::ReloadConfig);
                self.vim.set_status("Reloaded config.yaml", false);
                if self.visible {
                    self.render(self_rc);
                }
            }
            ExCommand::Find(query) => self.open_module_query("files", &query, self_rc),
            ExCommand::FindWindow(query) => self.open_module_query("windows", &query, self_rc),
            ExCommand::RunApp(query) => self.open_module_query("apps", &query, self_rc),
            ExCommand::OpenLeader => self.open_leader(self_rc),
            ExCommand::OpenModule(id) => self.open_module(&id, false, self_rc),
            ExCommand::ModuleCommand { module, args } => {
                self.run_module_command(&module, &args, self_rc)
            }
            ExCommand::SetTheme(name) => {
                let resolved = theme::resolve_theme(&self.config, &name);
                self.handle_outcome(ModuleOutcome::ApplyTheme(resolved.name), self_rc);
            }
            ExCommand::WallpaperQuery(q) => {
                let res = wallpaper::apply_by_query(&q, &self.config.wallpaper, &mut self.state);
                self.finish_ex_result(res, Some("wallpaper"), self_rc);
            }
            ExCommand::WallpaperRandom => {
                let res = wallpaper::apply_random(&self.config.wallpaper, &mut self.state);
                self.finish_ex_result(res, Some("wallpaper"), self_rc);
            }
            ExCommand::WallpaperRapidFire => {
                let res = wallpaper::rapid_fire(&self.config.wallpaper);
                self.finish_ex_result(res, Some("wallpaper"), self_rc);
            }
            ExCommand::WallpaperToggleMode => {
                let curr = wallpaper::effective_animation_mode(&self.config.wallpaper, &self.state);
                let next = curr.next();
                self.state.animation_mode = Some(next);
                let _ = self.state.save();
                wallpaper::restore_last_wallpaper(&self.config.wallpaper, &mut self.state);
                self.finish_ex_result(
                    Ok(format!("Wallpaper mode → {}", next.label())),
                    Some("wallpaper"),
                    self_rc,
                );
            }
            ExCommand::SetVolume(arg) => {
                let res = audio::set_volume_arg("@DEFAULT_AUDIO_SINK@", &arg);
                self.finish_ex_result(res, Some("audio"), self_rc);
            }
            ExCommand::ToggleMute => {
                let res = audio::toggle_mute("@DEFAULT_AUDIO_SINK@");
                self.finish_ex_result(res, Some("audio"), self_rc);
            }
            ExCommand::SetMicVolume(arg) => {
                let res = audio::set_volume_arg("@DEFAULT_AUDIO_SOURCE@", &arg);
                self.finish_ex_result(res, Some("audio"), self_rc);
            }
            ExCommand::ToggleMicMute => {
                let res = audio::toggle_mute("@DEFAULT_AUDIO_SOURCE@");
                self.finish_ex_result(res, Some("audio"), self_rc);
            }
            ExCommand::SetAudioSink(query) => {
                let res = audio::set_default_by_query(audio::AudioKind::Sink, &query);
                self.finish_ex_result(res, Some("audio"), self_rc);
            }
            ExCommand::SetAudioSource(query) => {
                let res = audio::set_default_by_query(audio::AudioKind::Source, &query);
                self.finish_ex_result(res, Some("audio"), self_rc);
            }
            ExCommand::SetBrightness(arg) => {
                let res = display::set_brightness_arg(&arg);
                self.finish_ex_result(res, Some("display"), self_rc);
            }
            ExCommand::SetScale { scale, monitor } => {
                let monitors = display::list_monitors();
                let target = if let Some(ref name) = monitor {
                    monitors.iter().find(|m| m.name.eq_ignore_ascii_case(name))
                } else {
                    monitors.iter().find(|m| m.focused).or(monitors.first())
                };
                let res = match target {
                    Some(mon) => display::set_monitor_scale(mon, scale),
                    None => Err("No matching monitor found".to_string()),
                };
                self.finish_ex_result(res, Some("display"), self_rc);
            }
            ExCommand::SetRotate { transform, monitor } => {
                let monitors = display::list_monitors();
                let target = if let Some(ref name) = monitor {
                    monitors.iter().find(|m| m.name.eq_ignore_ascii_case(name))
                } else {
                    monitors.iter().find(|m| m.focused).or(monitors.first())
                };
                let res = match target {
                    Some(mon) => display::set_monitor_transform(mon, transform),
                    None => Err("No matching monitor found".to_string()),
                };
                self.finish_ex_result(res, Some("display"), self_rc);
            }
            ExCommand::SetVrr(arg) => {
                let res = display::set_vrr_arg(&arg);
                self.finish_ex_result(res, Some("display"), self_rc);
            }
            ExCommand::StopMirroring => {
                let res = display::stop_all_mirroring();
                self.finish_ex_result(res, Some("display"), self_rc);
            }
            ExCommand::IdentifyDisplays => {
                self.flash_identify_displays();
                if self.visible {
                    self.render(self_rc);
                }
            }
            ExCommand::SetDpms { state, monitor } => {
                let res = display::set_dpms_command(&state, monitor.as_deref());
                self.finish_ex_result(res, Some("display"), self_rc);
            }
            ExCommand::SetWifi(on) => {
                let res = wifi::set_radio(on);
                self.finish_ex_result(res, Some("wifi"), self_rc);
            }
            ExCommand::SetBluetooth(on) => {
                let res = bluetooth::set_powered(on);
                self.finish_ex_result(res, Some("bluetooth"), self_rc);
            }
            ExCommand::Calc(expr) => {
                let res = calc::evaluate_explicit(&expr).map(|r| {
                    Self::copy_to_clipboard(&r.value_str);
                    format!("{} = {} (copied)", r.expression, r.value_str)
                });
                self.finish_ex_result(res, None, self_rc);
            }
            ExCommand::Power(verb) => {
                if let Some(action) = power::PowerAction::from_id(&verb) {
                    if let Err(e) = power::execute_power_action(action, &self.config.power) {
                        self.vim.set_status(e, true);
                        if self.visible {
                            self.render(self_rc);
                        }
                    } else {
                        self.close();
                    }
                }
            }
            ExCommand::SetPowerProfile(arg) => {
                let res = power::set_profile_arg(&arg).map(|p| {
                    let _ = self
                        .signal_tx
                        .send_blocking(OverlaySignal::PowerProfileChanged);
                    format!("Power mode → {}", p.label())
                });
                let refresh = match self.vim.active_module_id.as_deref() {
                    Some("settings") => Some("settings"),
                    Some("wallpaper") => Some("wallpaper"),
                    _ => Some("power"),
                };
                self.finish_ex_result(res, refresh, self_rc);
            }
            ExCommand::Unknown(text) => {
                if !text.is_empty() {
                    self.vim
                        .set_status(format!("Unknown command `:{text}`"), true);
                }
                if self.visible {
                    self.render(self_rc);
                }
            }
        }
    }

    fn render(&self, self_rc: &Rc<RefCell<Self>>) {
        // 1. Update mode badge
        self.mode_badge.set_text(self.vim.mode.badge_label());
        for cls in [
            "mode-normal",
            "mode-filter",
            "mode-command",
            "mode-prompt",
            "mode-confirm",
        ] {
            self.mode_badge.remove_css_class(cls);
        }
        self.mode_badge.add_css_class(self.vim.mode.css_class());

        // Confirmation modal: the question on top, anything after it as the explanation
        match &self.vim.mode {
            VimMode::Confirm { prompt, .. } => {
                let (title, detail) = split_confirm_prompt(prompt);
                self.confirm_title.set_text(title);
                self.confirm_detail.set_text(detail);
                self.confirm_detail.set_visible(!detail.is_empty());
                self.confirm_layer.set_visible(true);
            }
            _ => self.confirm_layer.set_visible(false),
        }
        self.render_help();

        // 2. Update breadcrumb + GNOME-style centered search / command pill
        let active_mod = self
            .vim
            .active_module_id
            .as_deref()
            .and_then(|id| self.registry.by_id(id));

        self.render_breadcrumb(self_rc);

        self.search_pill.remove_css_class("focused");
        self.search_text.remove_css_class("placeholder");
        match &self.vim.mode {
            VimMode::Filter => {
                self.search_pill.add_css_class("focused");
                self.search_icon.set_text("󰍉");
                if self.vim.filter_query.is_empty() {
                    self.search_text.add_css_class("placeholder");
                    if self.vim.active_module_id.as_deref() == Some("apps") {
                        self.search_text
                            .set_text("Type to search apps, calculate, or press : for commands...");
                    } else {
                        self.search_text
                            .set_text("Type to filter items, or press : for commands...");
                    }
                } else {
                    self.search_text
                        .set_text(&format!("{}▏", self.vim.filter_query));
                }
            }
            VimMode::ExCommand { .. } => {
                self.search_pill.add_css_class("focused");
                self.search_icon.set_text(":");
                if self.vim.command_buffer.is_empty() {
                    self.search_text.add_css_class("placeholder");
                    self.search_text
                        .set_text("Type a command (vol, bright, sink, b, w, d, theme)...");
                } else {
                    self.search_text
                        .set_text(&format!("{}▏", self.vim.command_buffer));
                }
            }
            VimMode::PromptInput {
                prompt,
                secret,
                buffer,
                ..
            } => {
                self.search_pill.add_css_class("focused");
                self.search_icon.set_text("󰌋");
                let shown = if *secret {
                    "•".repeat(buffer.chars().count())
                } else {
                    buffer.clone()
                };
                self.search_text.set_text(&format!("{prompt} {shown}▏"));
            }
            VimMode::Help { .. } => {
                self.search_icon.set_text("󰋖");
                self.search_text.add_css_class("placeholder");
                self.search_text
                    .set_text("Every key and command on this page · Esc to close");
            }
            VimMode::Confirm { .. } => {
                self.search_icon.set_text("󰀦");
                self.search_text.add_css_class("placeholder");
                self.search_text
                    .set_text("Waiting for your answer · y yes, N no");
            }
            VimMode::Leader => {
                self.search_icon.set_text("󰍉");
                self.search_text.add_css_class("placeholder");
                self.search_text.set_text(
                    "Press a key to open a module, Space to search apps, or : for commands",
                );
            }
            VimMode::Jump { typed, .. } => {
                self.search_pill.add_css_class("focused");
                self.search_icon.set_text("󰆾");
                if typed.is_empty() {
                    self.search_text.add_css_class("placeholder");
                    self.search_text
                        .set_text("Type a label to jump to that item · Esc to cancel");
                } else {
                    self.search_text.set_text(&format!("{typed}▏"));
                }
            }
            VimMode::ModuleNormal => {
                self.search_icon.set_text("󰍉");
                if !self.vim.filter_query.is_empty() {
                    self.search_text.set_text(&self.vim.filter_query);
                } else {
                    self.search_text.add_css_class("placeholder");
                    self.search_text
                        .set_text("Press / to search, : for commands, or h/j/k/l to navigate");
                }
            }
        }

        // 3. Count / prefix badge
        let is_ex_mode = matches!(self.vim.mode, VimMode::ExCommand { .. });
        let ex_completions = if is_ex_mode {
            ex_command_completions(
                &self.vim.command_buffer,
                &self.registry,
                &self.theme_names(),
            )
        } else {
            Vec::new()
        };

        let mut count_parts = Vec::new();
        if let Some(c) = self.vim.count_prefix {
            count_parts.push(format!("{c}"));
        }
        if self.vim.pending_g {
            count_parts.push("g".to_string());
        }
        if self.vim.pending_z {
            count_parts.push("z".to_string());
        }
        if is_ex_mode {
            let total = ex_completions.len();
            if total > 0 {
                count_parts.push(format!(
                    "{}/{}",
                    self.vim.ex_selected.min(total - 1) + 1,
                    total
                ));
            } else {
                count_parts.push("0/0".to_string());
            }
        } else if active_mod.is_some() {
            let total = self.vim.filtered_len();
            if total > 0 {
                count_parts.push(format!("{}/{}", self.vim.selected + 1, total));
            } else {
                count_parts.push("0/0".to_string());
            }
        }
        self.count_label.set_text(&count_parts.join("  "));

        // 4. Body: rebuild only when the content changed; otherwise just move the highlight
        let (kind, query, len) = if is_ex_mode {
            (
                BodyKind::Ex,
                self.vim.command_buffer.clone(),
                ex_completions.len(),
            )
        } else if active_mod.is_none() {
            (BodyKind::Leader, String::new(), 0)
        } else if self.vim.filtered_len() == 0 {
            (BodyKind::Empty, self.vim.filter_query.clone(), 0)
        } else {
            (
                BodyKind::Items,
                self.vim.filter_query.clone(),
                self.vim.filtered_len(),
            )
        };
        let sel = match kind {
            BodyKind::Ex => Some(self.vim.ex_selected.min(len.saturating_sub(1))),
            BodyKind::Items => Some(self.vim.selected.min(len.saturating_sub(1))),
            _ => None,
        };
        let key = BodyKey {
            kind,
            module: self.vim.active_module_id.clone(),
            query,
            len,
            calc: self.vim.calc_item.as_ref().map(|c| c.title.clone()),
            category: self.vim.category_idx,
        };

        let prev = self.body_key.borrow().clone();
        // Typing in an icon grid (the launcher) only changes which tiles show and in what order:
        // rearrange the tiles already there instead of rebuilding them.
        let regrid = !self.body_dirty.get()
            && key.kind == BodyKind::Items
            && key.calc.is_none()
            && self.vim.view_mode == ModuleViewMode::IconGrid
            && self
                .icon_grid
                .borrow()
                .as_ref()
                .is_some_and(|ig| ig.cols == self.vim.grid_columns.max(1))
            && prev.as_ref().is_some_and(|p| {
                p.kind == BodyKind::Items
                    && p.module == key.module
                    && p.category == key.category
                    && p.calc.is_none()
            });
        if prev.as_ref() == Some(&key) && !self.body_dirty.get() {
            if let Some(s) = sel {
                self.build_compact_rows(0, s + COMPACT_LOOKAHEAD, self_rc);
            }
            self.sync_selection(sel);
        } else if regrid {
            self.layout_icon_grid();
            if prev.as_ref().is_some_and(|p| p.query != key.query) {
                self.content_scroll.vadjustment().set_value(0.0);
            }
            *self.body_key.borrow_mut() = Some(key);
            self.rendered_sel.set(sel);
        } else {
            let context_changed = prev.as_ref().is_none_or(|p| {
                p.kind != key.kind || p.module != key.module || p.query != key.query
            });
            self.icon_grid.borrow_mut().take();
            self.compact.borrow_mut().take();

            while let Some(child) = self.calc_slot.first_child() {
                self.calc_slot.remove(&child);
            }
            self.calc_slot.set_visible(false);
            while let Some(child) = self.tab_slot.first_child() {
                self.tab_slot.remove(&child);
            }
            self.tab_slot.set_visible(false);
            if key.kind == BodyKind::Items
                && self.vim.active_module_id.as_deref() == Some("display")
            {
                self.render_display_stage(self_rc);
            } else if key.kind == BodyKind::Items && self.vim.has_tabs() {
                self.render_tab_bar(self_rc);
            }
            while let Some(child) = self.content_box.first_child() {
                self.content_box.remove(&child);
            }
            self.line_numbers.borrow_mut().clear();
            self.item_widgets.borrow_mut().clear();

            match key.kind {
                BodyKind::Ex => self.render_ex_completions(&ex_completions, self_rc),
                BodyKind::Leader => self.render_leader_grid(self_rc),
                // Modules with header items (hero card, action chips, off/empty panel) still
                // render their header when the list has no rows and no filter is active.
                BodyKind::Empty
                    if self.vim.filter_query.trim().is_empty() && !self.header_items.is_empty() =>
                {
                    self.render_list_view(self_rc)
                }
                BodyKind::Empty => {
                    let query = self.vim.filter_query.trim();
                    let (title, hint, keys) = if query.is_empty() {
                        (
                            "Nothing here yet",
                            "Refresh to check again, or head back to the previous view."
                                .to_string(),
                            "r refresh|Esc back",
                        )
                    } else if self.vim.active_module_id.as_deref() == Some("apps") {
                        (
                            "No apps found",
                            format!("Nothing matches “{query}” · try a shorter name, or type : for commands"),
                            "⌫ edit|: command|Esc clear",
                        )
                    } else {
                        (
                            "No matches",
                            format!("Nothing matches “{query}”"),
                            "⌫ edit|Esc clear",
                        )
                    };
                    let empty = super::components::empty_state("󰍉", title, &hint, Some(keys));
                    self.content_box.append(&empty);
                }
                BodyKind::Items => match self.vim.view_mode {
                    ModuleViewMode::IconGrid => self.render_icon_grid(self_rc),
                    ModuleViewMode::CompactGrid => self.render_compact_grid(self_rc),
                    ModuleViewMode::ThumbnailGrid => self.render_thumbnail_grid(self_rc),
                    ModuleViewMode::List => self.render_list_view(self_rc),
                },
            }

            if context_changed {
                self.content_scroll.vadjustment().set_value(0.0);
            }
            self.body_dirty.set(false);
            *self.body_key.borrow_mut() = Some(key);
            self.rendered_sel.set(sel);
        }
        self.animate_view_switch();
        self.reveal_selection(sel, self_rc);
        self.render_jump_labels();

        // Media cards live at the bottom of the launcher only
        let apps_active = self.vim.active_module_id.as_deref() == Some("apps");
        self.media_bar
            .set_visible(apps_active && !self.media_players.borrow().is_empty());
        if apps_active {
            self.start_media_polling(self_rc);
        }
        if active_mod.is_some_and(|m| m.live_generation().is_some()) {
            self.start_live_polling(self_rc);
        }

        // 5. Statusline hints & transient status/error
        let mut hints: Vec<(&str, &str)> = match &self.vim.mode {
            VimMode::Leader => vec![
                ("a–z", "open"),
                ("Space", "search apps"),
                (":", "command"),
                ("Esc", "close"),
            ],
            VimMode::Filter if self.vim.view_mode.is_grid() => vec![
                ("type", "search"),
                ("↑↓←→", "move"),
                ("Enter", "open"),
                (":", "command"),
                ("Esc", "back"),
            ],
            VimMode::Filter => vec![
                ("type", "filter"),
                ("↑↓", "move"),
                ("Enter", "select"),
                (":", "command"),
                ("Esc", "back"),
            ],
            VimMode::ExCommand { .. } => vec![
                ("Enter", "run"),
                ("Tab", "complete"),
                ("↑↓", "pick"),
                ("Esc", "cancel"),
            ],
            VimMode::PromptInput { .. } => {
                vec![("Enter", "submit"), ("Ctrl-u", "clear"), ("Esc", "cancel")]
            }
            VimMode::Help { .. } => vec![
                ("j/k", "scroll"),
                ("g/G", "top / end"),
                ("Esc / ?", "close"),
            ],
            VimMode::Confirm { .. } => vec![("y", "yes"), ("N / Enter / Esc", "no")],
            VimMode::ModuleNormal => {
                let mut hints = active_mod.map(|m| m.hints()).unwrap_or_default();
                hints.push(("m", "jump"));
                hints.push(("?", "all keys"));
                hints
            }
            VimMode::Jump { .. } => vec![
                ("a–z", "jump to label"),
                ("Backspace", "undo key"),
                ("Esc", "cancel"),
            ],
        };
        if self.media_focus.get().is_some() {
            hints = vec![
                ("←→", "choose player"),
                ("Enter", "play / pause"),
                (", .", "prev / next"),
                ("[ ]", "seek"),
                ("Esc", "back"),
            ];
        } else if apps_active && !self.media_players.borrow().is_empty() {
            hints.push(("Ctrl-t", "players"));
        }
        self.render_hints(&hints);

        self.status_label.remove_css_class("status-message");
        self.status_label.remove_css_class("status-error");
        self.status_label.remove_css_class("status-busy");
        if let Some(msg) = &self.vim.status_message {
            let (text, class) = if self.status_busy.get() {
                (format!("󰔟 {msg}"), "status-busy")
            } else if self.vim.status_is_error {
                (msg.clone(), "status-error")
            } else {
                (msg.clone(), "status-message")
            };
            self.status_label.set_text(&text);
            self.status_label.add_css_class(class);
        } else if self.vim.view_mode == ModuleViewMode::CompactGrid
            && matches!(self.vim.mode, VimMode::ModuleNormal | VimMode::Filter)
        {
            // Compact grids show no titles, so name the highlighted item in the statusline.
            let text = self
                .vim
                .selected_item()
                .map(|it| format!("{}  {}  {}", it.icon, it.title, it.subtitle))
                .unwrap_or_default();
            self.status_label.add_css_class("status-message");
            self.status_label.set_text(&text);
        } else {
            self.status_label.set_text("");
        }
    }

    /// Shows or hides the command overview (`?`). Built once per opening, from the module's
    /// header shortcuts, footer hints, per-row keys and `:` commands, then the keys that work
    /// on every page.
    fn render_help(&self) {
        use super::components::{append_card_row, keycap, label, section_card, Tone, KEY_SEP};

        let module = match self.vim.mode {
            VimMode::Help { .. } => self
                .vim
                .active_module_id
                .as_deref()
                .and_then(|id| self.registry.by_id(id)),
            _ => None,
        };
        let Some(module) = module else {
            self.help_layer.set_visible(false);
            self.help_built.replace(None);
            return;
        };
        if self.help_built.borrow().as_deref() == Some(module.id()) {
            self.help_layer.set_visible(true);
            return;
        }
        self.help_built.replace(Some(module.id().to_string()));

        self.help_icon.set_text(module.icon());
        self.help_title.set_text(module.name());
        self.help_detail.set_text(module.description());
        while let Some(child) = self.help_body.first_child() {
            self.help_body.remove(&child);
        }

        // `[j] / [k]` keycaps for a hint key such as `j/k`, `Ctrl-d / Ctrl-u` or `/`
        let caps = |keys: &str| {
            let strip = gtk4::Box::new(gtk4::Orientation::Horizontal, 4);
            strip.add_css_class("help-keys");
            strip.set_size_request(150, -1);
            let parts: Vec<&str> = if keys.trim() == "/" {
                vec!["/"]
            } else {
                keys.split('/')
                    .map(str::trim)
                    .filter(|k| !k.is_empty())
                    .collect()
            };
            for (i, k) in parts.iter().enumerate() {
                if i > 0 {
                    strip.append(&label("/", "help-sep"));
                }
                strip.append(&keycap(k));
            }
            strip
        };
        let key_row = |keys: &str, what: &str, note: &str| {
            let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
            row.add_css_class("help-row");
            row.append(&caps(keys));
            let text = label(what, "help-what");
            text.set_hexpand(!note.is_empty());
            text.set_wrap(true);
            row.append(&text);
            if !note.is_empty() {
                let n = label(note, "ui-row-sub");
                n.set_xalign(1.0);
                row.append(&n);
            }
            row
        };
        let add_section = |title: &str, icon: &str, rows: Vec<gtk4::Box>| {
            if rows.is_empty() {
                return;
            }
            let (card, body) =
                section_card(Some(title), Some(icon), None, None, false, Tone::Neutral);
            for row in &rows {
                append_card_row(&body, row);
            }
            self.help_body.append(&card);
        };

        // Keys that belong to this page: header shortcuts, then the module's own footer hints
        // (the generic movement ones are listed under "Everywhere").
        let mut seen: Vec<String> = Vec::new();
        let mut page = Vec::new();
        for item in &self.header_items {
            let Some(key) = item.meta.get("key").filter(|k| k.chars().count() == 1) else {
                continue;
            };
            if seen.contains(key) {
                continue;
            }
            seen.push(key.clone());
            page.push(key_row(key, &item.title, &item.subtitle));
        }
        const GENERIC: &[&str] = &["j/k", "/", ":", "Esc", "q", "m", "↑↓", "?"];
        for (key, what) in module.hints() {
            if GENERIC.contains(&key) || seen.iter().any(|s| s == key) {
                continue;
            }
            seen.push(key.to_string());
            page.push(key_row(key, what, ""));
        }
        add_section("On this page", "󰌌", page);

        // Keys shown on rows when they are selected (`↵ connect`, `x forget`…), once each
        let mut row_keys: Vec<(String, String)> = Vec::new();
        for item in self.vim.all_items.iter() {
            let Some(keys) = item.meta.get("keys") else {
                continue;
            };
            for entry in keys.split(KEY_SEP).map(str::trim).filter(|e| !e.is_empty()) {
                let (key, what) = entry.split_once(' ').unwrap_or((entry, ""));
                let pair = (key.to_string(), what.trim().to_string());
                if !row_keys.contains(&pair) {
                    row_keys.push(pair);
                }
            }
        }
        add_section(
            "On the selected row",
            "󰁔",
            row_keys.iter().map(|(k, w)| key_row(k, w, "")).collect(),
        );

        let commands = crate::vim::module_commands(module, &self.registry)
            .into_iter()
            .map(|c| {
                let row = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
                row.add_css_class("help-row");
                let cmd = label(&c.label, "help-command");
                cmd.set_wrap(true);
                row.append(&cmd);
                row.append(&label(&c.description, "ui-row-sub"));
                row
            })
            .collect();
        add_section("Commands", "󰘳", commands);

        let mut everywhere = vec![
            key_row("j / k", "Move down / up", "with a count: 5j"),
            key_row("gg / G", "First / last item", ""),
            key_row("Ctrl-d / Ctrl-u", "Half a page down / up", ""),
            key_row(
                "zz / zt / zb",
                "Scroll the selection to the centre / top / bottom",
                "",
            ),
        ];
        if self.vim.view_mode.is_grid() || self.vim.shelf_nav {
            everywhere.push(key_row("h / l", "Move left / right", ""));
        }
        if self.vim.has_tabs() {
            everywhere.push(key_row("Tab / S-Tab", "Next / previous category", ""));
        }
        everywhere.extend([
            key_row("m", "Jump to an item by its label", ""),
            key_row("/", "Filter the items", ""),
            key_row(":", "Run a command", ""),
            key_row("- / Backspace", "Back to the leader menu", ""),
            key_row("Esc", "Clear the filter, or go back", ""),
            key_row("q", "Close the overlay", ""),
            key_row("?", "Show or hide this overview", ""),
        ]);
        add_section("Everywhere", "󰘧", everywhere);

        self.help_scroll.vadjustment().set_value(0.0);
        self.help_layer.set_visible(true);
    }

    /// Clickable breadcrumb trail: `LaiShell › Module › Sub-view › …`.
    /// Footer key hints as keycap chips (`[Enter] connect  [t] Wi-Fi on/off …`).
    fn render_hints(&self, hints: &[(&str, &str)]) {
        let owned: Vec<(String, String)> = hints
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        if *self.last_hints.borrow() == owned {
            return;
        }
        while let Some(child) = self.hints_box.first_child() {
            self.hints_box.remove(&child);
        }
        for (key, desc) in &owned {
            let pair = gtk4::Box::new(gtk4::Orientation::Horizontal, 5);
            let cap = gtk4::Label::new(Some(key));
            cap.add_css_class("keycap");
            cap.set_valign(gtk4::Align::Center);
            let text = gtk4::Label::new(Some(desc));
            text.add_css_class("status-hints");
            text.set_ellipsize(gtk4::pango::EllipsizeMode::End);
            pair.append(&cap);
            pair.append(&text);
            self.hints_box.append(&pair);
        }
        *self.last_hints.borrow_mut() = owned;
    }

    fn render_breadcrumb(&self, self_rc: &Rc<RefCell<Self>>) {
        while let Some(child) = self.breadcrumb.first_child() {
            self.breadcrumb.remove(&child);
        }
        let module = self
            .vim
            .active_module_id
            .as_deref()
            .and_then(|id| self.registry.by_id(id));

        // (label, action) where action: None = current page
        enum Crumb {
            Root,
            ModuleRoot(String),
            Back(usize),
        }
        let mut crumbs: Vec<(String, Option<Crumb>)> = Vec::new();
        match module {
            None => crumbs.push(("LaiShell".to_string(), None)),
            Some(m) => {
                crumbs.push(("LaiShell".to_string(), Some(Crumb::Root)));
                let suffix = m.breadcrumb_suffix();
                let parts: Vec<String> = suffix
                    .as_deref()
                    .map(|s| s.split(" › ").map(str::to_string).collect())
                    .unwrap_or_default();
                let module_label = format!("{}  {}", m.icon(), m.name());
                if parts.is_empty() {
                    crumbs.push((module_label, None));
                } else {
                    crumbs.push((module_label, Some(Crumb::ModuleRoot(m.id().to_string()))));
                    let n = parts.len();
                    for (i, part) in parts.into_iter().enumerate() {
                        let back = n - 1 - i;
                        crumbs.push((
                            part,
                            if back == 0 {
                                None
                            } else {
                                Some(Crumb::Back(back))
                            },
                        ));
                    }
                }
            }
        }

        let last = crumbs.len().saturating_sub(1);
        for (i, (label, action)) in crumbs.into_iter().enumerate() {
            let lbl = gtk4::Label::new(Some(&label));
            lbl.add_css_class(if action.is_some() {
                "crumb-link"
            } else {
                "crumb-current"
            });
            if let Some(action) = action {
                let ov = Rc::clone(self_rc);
                let click = gtk4::GestureClick::new();
                click.connect_released(move |_, _, _, _| {
                    let mut borrow = ov.borrow_mut();
                    match &action {
                        Crumb::Root => borrow.open_leader(&ov),
                        Crumb::ModuleRoot(id) => {
                            let id = id.clone();
                            borrow.open_module(&id, false, &ov);
                        }
                        Crumb::Back(steps) => borrow.step_back(*steps, &ov),
                    }
                });
                lbl.add_controller(click);
            }
            self.breadcrumb.append(&lbl);
            if i != last {
                let sep = gtk4::Label::new(Some("›"));
                sep.add_css_class("crumb-sep");
                self.breadcrumb.append(&sep);
            }
        }
    }

    /// Steps back through nested module views `steps` times, restoring the item you came from.
    fn step_back(&mut self, steps: usize, self_rc: &Rc<RefCell<Self>>) {
        for _ in 0..steps {
            let stepped = self
                .vim
                .active_module_id
                .as_deref()
                .and_then(|id| self.registry.by_id(id))
                .map(|m| m.go_back())
                .unwrap_or(false);
            if !stepped {
                break;
            }
            self.vim.filter_query.clear();
            self.vim.selected = 0;
            self.reload_active_module_items();
            self.restore_nav_frame();
        }
        self.render(self_rc);
    }

    /// Interactive 2D monitor arrangement stage pinned above the Display Settings controls.
    fn render_display_stage(&self, self_rc: &Rc<RefCell<Self>>) {
        let monitors = display::list_monitors();
        if monitors.is_empty() {
            return;
        }
        let selected_name: Option<String> = self
            .vim
            .categories
            .get(self.vim.category_idx)
            .map(|(n, _)| n.clone())
            .or_else(|| {
                self.vim
                    .visible_item(0)
                    .and_then(|it| it.meta.get("stage_monitor"))
                    .cloned()
            });

        let active_theme_name = self
            .state
            .active_theme
            .as_deref()
            .unwrap_or(&self.config.theme);
        let palette = theme::resolve_theme(&self.config, active_theme_name).palette;

        let ov_select = Rc::clone(self_rc);
        let on_select: Rc<dyn Fn(String)> = Rc::new(move |mon_name: String| {
            let Ok(mut borrow) = ov_select.try_borrow_mut() else {
                return;
            };
            // If inside a sub-picker (e.g. Resolution), step back to Main first so we switch monitors cleanly.
            while borrow.view_depth("display") > 0 {
                let stepped = borrow
                    .registry
                    .by_id("display")
                    .is_some_and(|m| m.go_back());
                if !stepped {
                    break;
                }
                borrow.nav_stack.borrow_mut().pop();
                borrow.vim.filter_query.clear();
                borrow.reload_active_module_items();
            }
            if let Some(idx) = borrow
                .vim
                .categories
                .iter()
                .position(|(n, _)| n == &mon_name)
            {
                borrow.vim.category_idx = idx;
                borrow.vim.selected = 0;
                borrow.vim.recompute_filter();
                borrow.body_dirty.set(true);
            }
            borrow.render(&ov_select);
        });

        let ov_commit = Rc::clone(self_rc);
        let on_commit_positions: Rc<dyn Fn(Vec<(String, i32, i32)>)> =
            Rc::new(move |positions: Vec<(String, i32, i32)>| {
                let Ok(mut borrow) = ov_commit.try_borrow_mut() else {
                    return;
                };
                let mons = display::list_monitors();
                match display::apply_stage_positions(&mons, &positions) {
                    Ok(msg) => {
                        borrow.reload_active_module_items();
                        borrow.vim.set_status(msg, false);
                        borrow.notify_display_changed();
                    }
                    Err(e) => borrow.vim.set_status(e, true),
                }
                borrow.render(&ov_commit);
            });

        let ov_identify = Rc::clone(self_rc);
        let on_identify: Rc<dyn Fn()> = Rc::new(move || {
            let Ok(mut borrow) = ov_identify.try_borrow_mut() else {
                return;
            };
            borrow.flash_identify_displays();
            borrow.render(&ov_identify);
        });

        let stage = super::display_stage::build_display_stage(
            &monitors,
            selected_name.as_deref(),
            &palette,
            super::display_stage::StageCallbacks {
                on_select,
                on_commit_positions,
                on_identify,
            },
        );
        self.tab_slot.append(&stage);
        self.tab_slot.set_visible(true);
    }

    /// Category tabs: original icon chips for the emoji board (`CompactGrid`), unified pill
    /// switcher with `Tab / Shift-Tab` keycaps for list modules (GitHub, Nix, Processes).
    fn render_tab_bar(&self, self_rc: &Rc<RefCell<Self>>) {
        if self.vim.view_mode == ModuleViewMode::CompactGrid {
            let bar = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
            bar.add_css_class("tab-bar");
            bar.set_halign(gtk4::Align::Center);
            for (idx, (name, icon)) in self.vim.categories.iter().enumerate() {
                let chip = gtk4::Label::new(Some(icon));
                chip.add_css_class("tab-chip");
                if idx == self.vim.category_idx {
                    chip.add_css_class("selected");
                }
                chip.set_tooltip_text(Some(name));
                let click = gtk4::GestureClick::new();
                let ov = Rc::clone(self_rc);
                click.connect_released(move |_, _, _, _| {
                    let mut borrow = ov.borrow_mut();
                    borrow.vim.category_idx = idx;
                    borrow.vim.selected = 0;
                    borrow.vim.recompute_filter();
                    borrow.render(&ov);
                });
                chip.add_controller(click);
                bar.append(&chip);
            }
            self.tab_slot.append(&bar);

            if let Some((name, _)) = self.vim.categories.get(self.vim.category_idx) {
                let title = gtk4::Label::new(Some(&format!("{name} · Tab / Shift-Tab to switch")));
                title.add_css_class("tab-title");
                self.tab_slot.append(&title);
            }
            self.tab_slot.set_visible(true);
            return;
        }

        let compact = self.vim.categories.len() > 5;
        let tabs: Vec<(String, String, Option<String>)> = self
            .vim
            .categories
            .iter()
            .map(|(name, icon)| {
                let label = if compact { String::new() } else { name.clone() };
                (icon.clone(), label, None)
            })
            .collect();

        let ov = Rc::clone(self_rc);
        let on_select: Rc<dyn Fn(usize)> = Rc::new(move |idx| {
            let mut borrow = ov.borrow_mut();
            borrow.vim.category_idx = idx;
            borrow.vim.selected = 0;
            borrow.vim.recompute_filter();
            borrow.render(&ov);
        });

        let hint = (!compact).then_some("Tab/S-Tab switch");
        let strip = super::components::tab_strip(&tabs, self.vim.category_idx, hint, on_select);
        if compact {
            strip.set_halign(gtk4::Align::Center);
            strip.add_css_class("compact");
        }
        self.tab_slot.append(&strip);

        if compact {
            if let Some((name, _)) = self.vim.categories.get(self.vim.category_idx) {
                let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
                row.set_halign(gtk4::Align::Center);
                row.add_css_class("tab-title-row");
                let title = super::components::label(
                    &format!("{name} · {}", self.vim.filtered_len()),
                    "tab-title",
                );
                row.append(&title);
                let hints = super::components::key_hints("Tab/S-Tab switch");
                hints.add_css_class("shown");
                row.append(&hints);
                self.tab_slot.append(&row);
            }
        }
        self.tab_slot.set_visible(true);
    }

    /// Polls a module with live content (finished background jobs, followed logs) while it is
    /// shown: reloads its items when its generation changes and shows job results. Stops — and
    /// tells the module via `on_hidden` — once the overlay closes or another module opens.
    fn start_live_polling(&self, self_rc: &Rc<RefCell<Self>>) {
        let Some(mod_id) = self.vim.active_module_id.clone() else {
            return;
        };
        if self.live_polling.replace(true) {
            return;
        }
        let weak = Rc::downgrade(self_rc);
        let mut last_gen = self
            .registry
            .by_id(&mod_id)
            .and_then(|m| m.live_generation());
        glib::timeout_add_local(Duration::from_millis(250), move || {
            let Some(rc) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let Ok(mut ov) = rc.try_borrow_mut() else {
                return glib::ControlFlow::Continue;
            };
            let still_shown =
                ov.visible && ov.vim.active_module_id.as_deref() == Some(mod_id.as_str());
            if !still_shown {
                ov.live_polling.set(false);
                if let Some(m) = ov.registry.by_id(&mod_id) {
                    m.on_hidden();
                }
                // Switched straight to another live module: its render found this loop still
                // running and didn't start its own, so hand over.
                let next_is_live = ov.visible
                    && ov
                        .vim
                        .active_module_id
                        .as_deref()
                        .and_then(|id| ov.registry.by_id(id))
                        .is_some_and(|m| m.live_generation().is_some());
                if next_is_live {
                    ov.start_live_polling(&rc);
                }
                return glib::ControlFlow::Break;
            }
            // Wait while the user types a prompt or answers a confirmation.
            if ov.busy.get()
                || matches!(
                    ov.vim.mode,
                    VimMode::PromptInput { .. }
                        | VimMode::Confirm { .. }
                        | VimMode::Help { .. }
                        | VimMode::ExCommand { .. }
                        | VimMode::Jump { .. }
                )
            {
                return glib::ControlFlow::Continue;
            }
            let Some(module) = ov.registry.by_id(&mod_id) else {
                return glib::ControlFlow::Continue;
            };
            let gen = module.live_generation();
            let notice = module.take_notice();
            let follows = module.follows_tail();
            if gen == last_gen && notice.is_none() {
                return glib::ControlFlow::Continue;
            }
            last_gen = gen;
            let total = ov.vim.filtered_len();
            let at_end = total == 0 || ov.vim.selected + 1 >= total;
            ov.reload_active_module_items();
            if follows && at_end {
                ov.vim.selected = ov.vim.filtered_len().saturating_sub(1);
            }
            if let Some((msg, is_err)) = notice {
                ov.vim.set_status(msg, is_err);
            }
            ov.render(&rc);
            glib::ControlFlow::Continue
        });
    }

    /// Starts polling MPRIS players while the launcher is visible.
    fn start_media_polling(&self, self_rc: &Rc<RefCell<Self>>) {
        if self.media_polling.replace(true) {
            return;
        }
        self.fetch_media(self_rc);
        let weak = Rc::downgrade(self_rc);
        // Smooth progress between the 1s polls
        let glide_weak = Rc::downgrade(self_rc);
        glib::timeout_add_local(Duration::from_millis(100), move || {
            let Some(rc) = glide_weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let Ok(ov) = rc.try_borrow() else {
                return glib::ControlFlow::Continue;
            };
            if !ov.visible {
                return glib::ControlFlow::Break;
            }
            for w in ov.media_cards.borrow().iter() {
                glide_media_progress(w);
            }
            glib::ControlFlow::Continue
        });
        glib::timeout_add_local(Duration::from_secs(1), move || {
            let Some(rc) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let Ok(ov) = rc.try_borrow() else {
                return glib::ControlFlow::Continue;
            };
            if !ov.visible {
                ov.media_polling.set(false);
                return glib::ControlFlow::Break;
            }
            if ov.vim.active_module_id.as_deref() == Some("apps") {
                ov.fetch_media(&rc);
            }
            glib::ControlFlow::Continue
        });
    }

    /// Queries players on a worker thread (art may need downloading) and applies the result.
    fn fetch_media(&self, self_rc: &Rc<RefCell<Self>>) {
        let (tx, rx) = async_channel::bounded(1);
        std::thread::spawn(move || {
            let _ = tx.send_blocking(media::list_players());
        });
        let weak = Rc::downgrade(self_rc);
        glib::spawn_future_local(async move {
            let Ok(players) = rx.recv().await else {
                return;
            };
            let Some(rc) = weak.upgrade() else {
                return;
            };
            let borrowed = rc.try_borrow();
            if let Ok(ov) = borrowed {
                ov.apply_media(players, &rc);
            }
        });
    }

    fn apply_media(&self, players: Vec<MediaPlayer>, self_rc: &Rc<RefCell<Self>>) {
        // Cards keep their first-seen positions until the overlay is closed: the first poll puts
        // playing players first, later polls never reshuffle, new players go to the end.
        let mut players = players;
        {
            let mut order = self.media_order.borrow_mut();
            if order.is_empty() {
                players.sort_by_key(|p| !p.is_playing());
            }
            for p in &players {
                if !order.contains(&p.id) {
                    order.push(p.id.clone());
                }
            }
            players.sort_by_key(|p| {
                order
                    .iter()
                    .position(|id| *id == p.id)
                    .unwrap_or(usize::MAX)
            });
        }
        let apps_active = self.vim.active_module_id.as_deref() == Some("apps");
        let changed = {
            let old = self.media_players.borrow();
            old.len() != players.len() || old.iter().zip(&players).any(|(a, b)| !a.same_card(b))
        };
        if changed {
            while let Some(child) = self.media_bar.first_child() {
                self.media_bar.remove(&child);
            }
            let mut cards = Vec::new();
            for player in &players {
                let widgets = build_media_card(player, self_rc);
                self.media_bar.append(&widgets.card);
                cards.push(widgets);
            }
            *self.media_cards.borrow_mut() = cards;
            if self.media_focus.get().is_some() {
                self.set_media_focus(if players.is_empty() { None } else { Some(0) });
            }
        } else {
            for (w, p) in self.media_cards.borrow().iter().zip(&players) {
                update_media_progress(w, p);
            }
        }
        *self.media_players.borrow_mut() = players;
        self.media_bar
            .set_visible(apps_active && !self.media_players.borrow().is_empty());
    }

    /// Highlights a media card (keyboard focus) or clears the focus.
    fn set_media_focus(&self, focus: Option<usize>) {
        let cards = self.media_cards.borrow();
        let focus = focus.filter(|i| *i < cards.len());
        for (i, c) in cards.iter().enumerate() {
            if Some(i) == focus {
                c.card.add_css_class("selected");
            } else {
                c.card.remove_css_class("selected");
            }
        }
        self.media_focus.set(focus);
    }

    /// Keys while the now-playing cards have focus. Returns `true` when the key was consumed.
    fn handle_media_key(&mut self, key: KeyInput, self_rc: &Rc<RefCell<Self>>) -> bool {
        let Some(idx) = self.media_focus.get() else {
            return false;
        };
        let count = self.media_cards.borrow().len();
        let player_id = self.media_players.borrow().get(idx).map(|p| p.id.clone());
        let cmd = |c: MediaCommand| {
            if let Some(id) = player_id.clone() {
                run_media_command(Rc::downgrade(self_rc), id, c);
            }
        };
        match key {
            KeyInput::Escape
            | KeyInput::Ctrl('[')
            | KeyInput::Ctrl('t')
            | KeyInput::Up
            | KeyInput::Char('k') => {
                self.set_media_focus(None);
            }
            KeyInput::Left | KeyInput::Char('h') => {
                self.set_media_focus(Some(idx.saturating_sub(1)));
            }
            KeyInput::Right | KeyInput::Char('l') | KeyInput::Tab => {
                self.set_media_focus(Some((idx + 1).min(count.saturating_sub(1))));
            }
            KeyInput::Enter | KeyInput::Char(' ') | KeyInput::Char('p') => {
                cmd(MediaCommand::Control("play-pause"));
            }
            KeyInput::Char(',') | KeyInput::Char('<') | KeyInput::Char('b') => {
                cmd(MediaCommand::Control("previous"));
            }
            KeyInput::Char('.') | KeyInput::Char('>') | KeyInput::Char('n') => {
                cmd(MediaCommand::Control("next"));
            }
            KeyInput::Char('[') | KeyInput::Char('-') => cmd(MediaCommand::Seek(-5)),
            KeyInput::Char(']') | KeyInput::Char('=') | KeyInput::Char('+') => {
                cmd(MediaCommand::Seek(5))
            }
            KeyInput::Char('q') => {
                self.close();
                return true;
            }
            _ => {}
        }
        self.render(self_rc);
        true
    }

    /// Moves the `selected` highlight without rebuilding the body.
    fn sync_selection(&self, sel: Option<usize>) {
        let widgets = self.item_widgets.borrow();
        if let Some(w) = self.rendered_sel.get().and_then(|old| widgets.get(old)) {
            w.remove_css_class("selected");
        }
        if let Some(w) = sel.and_then(|new| widgets.get(new)) {
            w.add_css_class("selected");
        }
        if let Some(sel) = sel {
            for (pos, lbl) in self.line_numbers.borrow().iter().enumerate() {
                set_line_number(lbl, pos, sel);
            }
        }
        self.rendered_sel.set(sel);
    }

    /// Scrolls the minimum distance needed to bring widget `sel` into view.
    /// Returns `false` when the widget has not been laid out yet.
    fn try_reveal(&self, sel: usize) -> bool {
        const MARGIN: f64 = 8.0;
        let widgets = self.item_widgets.borrow();
        let Some(w) = widgets.get(sel) else {
            return true;
        };
        // The calculator banner lives outside the scroll area and is always visible.
        if !w.is_ancestor(&self.content_box) {
            return true;
        }
        if w.height() <= 0 {
            return false;
        }
        let Some(bounds) = w.compute_bounds(&self.content_box) else {
            return false;
        };
        let adj = self.content_scroll.vadjustment();
        let top = bounds.y() as f64 - MARGIN;
        let bottom = (bounds.y() + bounds.height()) as f64 + MARGIN;
        if top < adj.value() {
            // Snap to the very top when moving up to the first item (so hero cards and action
            // chips above it come into view) or when only a small margin/heading remains above.
            adj.set_value(if sel == 0 || top < 48.0 { 0.0 } else { top });
        } else if bottom > adj.value() + adj.page_size() {
            adj.set_value(bottom - adj.page_size());
        }
        true
    }

    /// Explicitly aligns the scroll viewport for Vim `zz` (center), `zt` (top), `zb` (bottom),
    /// and `gg` (all the way to the top of the scroll area, revealing hero cards & chips).
    fn align_selection(&self, align: ScrollAlign) {
        let adj = self.content_scroll.vadjustment();
        if align == ScrollAlign::ViewportTop {
            adj.set_value(adj.lower());
            return;
        }
        let Some(sel) = self.rendered_sel.get() else {
            return;
        };
        let widgets = self.item_widgets.borrow();
        let Some(w) = widgets.get(sel) else {
            return;
        };
        if !w.is_ancestor(&self.content_box) || w.height() <= 0 {
            return;
        }
        let Some(bounds) = w.compute_bounds(&self.content_box) else {
            return;
        };
        const MARGIN: f64 = 8.0;
        let offset = self.content_box.margin_top() as f64;
        let y = bounds.y() as f64 + offset;
        let h = bounds.height() as f64;
        let page = adj.page_size();
        let max_val = (adj.upper() - page).max(adj.lower());
        let target = match align {
            ScrollAlign::Center => y + h / 2.0 - page / 2.0,
            ScrollAlign::Top => y - MARGIN,
            ScrollAlign::Bottom => y + h + MARGIN - page,
            ScrollAlign::ViewportTop => adj.lower(),
        };
        adj.set_value(target.clamp(adj.lower(), max_val));
    }

    /// Keeps the selection visible, only scrolling when it left the viewport.
    /// Freshly built widgets have no allocation yet, so retry on frame ticks.
    fn reveal_selection(&self, sel: Option<usize>, self_rc: &Rc<RefCell<Self>>) {
        let Some(sel) = sel else {
            return;
        };
        if self.try_reveal(sel) || self.scroll_tick_active.replace(true) {
            return;
        }
        let weak = Rc::downgrade(self_rc);
        let frames = Cell::new(0u32);
        self.content_box.add_tick_callback(move |_, _| {
            frames.set(frames.get() + 1);
            let Some(rc) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let Ok(ov) = rc.try_borrow() else {
                return glib::ControlFlow::Continue;
            };
            let done = ov.rendered_sel.get().is_none_or(|s| ov.try_reveal(s)) || frames.get() > 60;
            if done {
                ov.scroll_tick_active.set(false);
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
    }

    fn render_ex_completions(
        &self,
        completions: &[CommandCompletion],
        self_rc: &Rc<RefCell<Self>>,
    ) {
        if completions.is_empty() {
            let empty = super::components::empty_state(
                "󰆍",
                "No matching commands",
                "Press Enter to run your command as typed, or Backspace to edit.",
                Some("↵ run|Esc cancel"),
            );
            self.content_box.append(&empty);
            return;
        }

        let selected = self.vim.ex_selected.min(completions.len() - 1);
        let (card, body) = super::components::section_card(
            Some("Commands"),
            Some("󰆍"),
            None,
            None,
            false,
            super::components::Tone::Neutral,
        );

        for (pos, comp) in completions.iter().enumerate() {
            let is_selected = pos == selected;
            let badge_style = match comp.category.as_str() {
                "Module" => BadgeStyle::Active,
                "Setting" | "Audio" | "Display" | "Network" | "Bluetooth" | "Wallpaper"
                | "Calc" => BadgeStyle::Accent,
                "Power" => BadgeStyle::Danger,
                "Theme" => BadgeStyle::Warning,
                _ => BadgeStyle::Normal,
            };
            let item = ModuleItem::new(format!("ex:{pos}"), comp.label.clone())
                .with_subtitle(comp.description.clone())
                .with_icon(comp.icon.clone())
                .with_badge(comp.category.clone(), badge_style)
                .with_meta(
                    "keys",
                    if comp.insert_text.ends_with(' ') {
                        "Tab complete|↵ run"
                    } else {
                        "↵ run"
                    },
                );

            let row = super::components::standard_row(&item);
            if is_selected {
                row.add_css_class("selected");
            }
            let click = gtk4::GestureClick::new();
            let ov = Rc::clone(self_rc);
            let insert_text = comp.insert_text.clone();
            click.connect_released(move |_, _, _, _| {
                let mut borrow = ov.borrow_mut();
                if insert_text.ends_with(' ') {
                    borrow.vim.command_buffer = insert_text.clone();
                    borrow.vim.ex_selected = 0;
                    borrow.render(&ov);
                } else {
                    let cmd = crate::vim::parse_ex_command(&insert_text, &borrow.registry);
                    borrow.vim.command_buffer.clear();
                    borrow.vim.ex_selected = 0;
                    borrow.run_ex_command(cmd, &ov);
                }
            });
            row.add_controller(click);
            super::components::append_card_row(&body, &row);
            self.item_widgets.borrow_mut().push(row.upcast());
        }
        self.content_box.append(&card);
    }

    fn render_leader_grid(&self, self_rc: &Rc<RefCell<Self>>) {
        let cols = self.vim_config().leader_columns.max(1) as i32;
        let last = self.last_module.borrow().clone();

        // One framed card per section (Find & launch, Connections & devices, …), shortcuts last.
        let mut sections: Vec<(String, Vec<LeaderCard>)> = self
            .registry
            .leader_groups()
            .into_iter()
            .map(|(name, modules)| {
                let cards = modules
                    .into_iter()
                    .map(|m| LeaderCard {
                        key: self
                            .registry
                            .key_of(m)
                            .map(|k| k.to_string())
                            .unwrap_or_else(|| "·".to_string()),
                        icon: m.icon().to_string(),
                        title: m.name().to_string(),
                        desc: m.description().to_string(),
                        selected: last.as_deref() == Some(m.id()),
                        target: LeaderTarget::Module(m.id().to_string()),
                    })
                    .collect();
                (name.to_string(), cards)
            })
            .collect();
        let shortcuts: Vec<LeaderCard> = self
            .registry
            .leader_shortcuts()
            .map(|(key, s)| LeaderCard {
                key: key.to_string(),
                icon: "󰌌".to_string(),
                title: s.label().to_string(),
                desc: format!(":{}", s.command.trim()),
                selected: false,
                target: LeaderTarget::Command(s.command.clone()),
            })
            .collect();
        if !shortcuts.is_empty() {
            sections.push(("Shortcuts".to_string(), shortcuts));
        }

        // which-key style: one framed card per section, flowing top-to-bottom into balanced columns.
        let fit = ((self.content_width.get() + LEADER_GAP) / (LEADER_COL_MIN + LEADER_GAP)).max(1);
        let cols = cols.min(fit).max(1) as usize;
        let heights = sections.iter().map(|(_, c)| c.len() + 2).collect();
        let panel = gtk4::Box::new(gtk4::Orientation::Horizontal, LEADER_GAP);
        panel.add_css_class("leader-panel");
        panel.set_homogeneous(true);
        panel.set_valign(gtk4::Align::Start);
        panel.set_margin_start(4);
        panel.set_margin_end(4);
        let total: usize = sections.iter().map(|(_, c)| c.len()).sum();
        self.content_box.append(&leader_greeting(total));

        let mut sections = sections.into_iter();
        for count in balance_columns(heights, cols) {
            let column = gtk4::Box::new(gtk4::Orientation::Vertical, LEADER_GAP);
            column.set_hexpand(true);
            for (name, cards) in sections.by_ref().take(count) {
                let (card, body) = super::components::section_card(
                    Some(&name),
                    Some(leader_section_icon(&name)),
                    None,
                    None,
                    false,
                    super::components::Tone::Neutral,
                );
                card.add_css_class("leader-section");
                for entry in cards {
                    super::components::append_card_row(&body, &build_leader_card(entry, self_rc));
                }
                column.append(&card);
            }
            panel.append(&column);
        }
        self.content_box.append(&panel);
    }

    fn render_icon_grid(&self, self_rc: &Rc<RefCell<Self>>) {
        let cols = self.vim.grid_columns.max(1);

        // 1. Optional full-width Calculator Hero Banner above the app grid
        if let Some(calc) = &self.vim.calc_item {
            let hero = gtk4::Box::new(gtk4::Orientation::Horizontal, 16);
            hero.add_css_class("calc-hero");
            if self.vim.selected == 0 {
                hero.add_css_class("selected");
            }
            hero.set_hexpand(true);

            let icon_lbl = gtk4::Label::new(Some(&calc.icon));
            icon_lbl.add_css_class("calc-hero-icon");
            icon_lbl.set_valign(gtk4::Align::Center);
            hero.append(&icon_lbl);

            let text_col = gtk4::Box::new(gtk4::Orientation::Vertical, 3);
            text_col.set_hexpand(true);
            text_col.set_valign(gtk4::Align::Center);

            let val_lbl = gtk4::Label::new(Some(&calc.title));
            val_lbl.add_css_class("calc-hero-value");
            val_lbl.set_xalign(0.0);
            val_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
            text_col.append(&val_lbl);

            if !calc.subtitle.is_empty() {
                let sub_lbl = gtk4::Label::new(Some(&calc.subtitle));
                sub_lbl.add_css_class("calc-hero-sub");
                sub_lbl.set_xalign(0.0);
                sub_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                text_col.append(&sub_lbl);
            }
            hero.append(&text_col);

            if let Some(badge) = &calc.badge {
                let badge_lbl = super::components::badge(badge, calc.badge_style);
                badge_lbl.set_valign(gtk4::Align::Center);
                hero.append(&badge_lbl);
            }

            let click = gtk4::GestureClick::new();
            let ov = Rc::clone(self_rc);
            click.connect_released(move |_, _, _, _| {
                let mut borrow = ov.borrow_mut();
                borrow.vim.selected = 0;
                borrow.trigger_module_action(ItemAction::Select, &ov);
            });
            hero.add_controller(click);
            self.calc_slot.append(&hero);
            self.calc_slot.set_visible(true);
            self.item_widgets.borrow_mut().push(hero.upcast());
        }

        // 2. GNOME-style large app icon grid. A tile is built for every item once; filtering
        //    then only moves and hides tiles (see `layout_icon_grid`).
        let grid = gtk4::Grid::new();
        grid.set_row_spacing(14);
        grid.set_column_spacing(14);
        grid.set_column_homogeneous(true);
        grid.set_row_homogeneous(true);
        grid.set_margin_top(6);
        grid.set_margin_bottom(8);

        let names: Vec<Option<&str>> = self
            .vim
            .all_items
            .iter()
            .map(|item| item.icon_name.as_deref())
            .collect();
        let icons = app_icons(
            &names,
            self.content_box.scale_factor(),
            self.window.renderer().as_ref(),
        );

        let mut tiles = HashMap::with_capacity(self.vim.all_items.len());
        for (item, icon) in self.vim.all_items.iter().zip(icons) {
            let tile = self.app_tile(item, icon, self_rc);
            tile.set_visible(false);
            grid.attach(&tile, 0, 0, 1, 1);
            tiles.insert(item.id.clone(), tile);
        }
        pin_grid_columns(&grid, cols);
        self.content_box.append(&grid);
        *self.icon_grid.borrow_mut() = Some(IconGrid { grid, tiles, cols });
        self.layout_icon_grid();
    }

    /// Places the tiles of the filtered items in order, hides the rest and marks the
    /// selection. Cheap: no widget is created and no icon is loaded.
    fn layout_icon_grid(&self) {
        let ig = self.icon_grid.borrow();
        let Some(ig) = ig.as_ref() else {
            return;
        };
        let Some(layout) = ig.grid.layout_manager() else {
            return;
        };
        let offset = usize::from(self.vim.calc_item.is_some());
        let mut widgets = self.item_widgets.borrow_mut();
        widgets.truncate(offset);
        let mut shown = std::collections::HashSet::with_capacity(self.vim.filtered_indices.len());
        for i in 0..self.vim.filtered_indices.len() {
            let pos = i + offset;
            let Some(tile) = self
                .vim
                .visible_item(pos)
                .and_then(|item| ig.tiles.get(&item.id))
            else {
                continue;
            };
            if let Ok(child) = layout
                .layout_child(tile)
                .downcast::<gtk4::GridLayoutChild>()
            {
                child.set_column((i % ig.cols) as i32);
                child.set_row((i / ig.cols) as i32);
            }
            if pos == self.vim.selected {
                tile.add_css_class("selected");
            } else {
                tile.remove_css_class("selected");
            }
            tile.set_visible(true);
            shown.insert(tile.clone());
            widgets.push(tile.clone().upcast());
        }
        for tile in ig.tiles.values() {
            if !shown.contains(tile) {
                tile.set_visible(false);
                // Park hidden tiles at the origin: GtkGrid still counts the rows of hidden
                // children, and with homogeneous rows the space of those empty rows would be
                // shared out to the few visible ones, stretching them tall.
                if let Ok(child) = layout
                    .layout_child(tile)
                    .downcast::<gtk4::GridLayoutChild>()
                {
                    child.set_column(0);
                    child.set_row(0);
                }
            }
        }
    }

    /// One launcher tile: icon (or glyph) over a two-line name. Clicking it launches.
    fn app_tile(
        &self,
        item: &ModuleItem,
        icon: Option<gdk::Paintable>,
        self_rc: &Rc<RefCell<Self>>,
    ) -> gtk4::Box {
        let tile = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
        tile.add_css_class("app-tile");
        tile.set_hexpand(true);
        // The name is pushed to the bottom with vexpand; stop that from stretching the grid row.
        tile.set_vexpand(false);
        tile.set_halign(gtk4::Align::Fill);
        tile.set_valign(gtk4::Align::Fill);

        if !item.subtitle.is_empty() {
            tile.set_tooltip_text(Some(&item.subtitle));
        } else {
            tile.set_tooltip_text(Some(&item.title));
        }

        // Large 56px icon, or a Nerd Font glyph
        if let Some(icon) = icon {
            let img = gtk4::Image::from_paintable(Some(&icon));
            img.add_css_class("app-tile-icon");
            img.set_pixel_size(56);
            img.set_halign(gtk4::Align::Center);
            img.set_valign(gtk4::Align::Center);
            tile.append(&img);
        } else {
            let glyph = if item.icon.is_empty() {
                "󰀻"
            } else {
                &item.icon
            };
            let glyph_lbl = gtk4::Label::new(Some(glyph));
            glyph_lbl.add_css_class("app-tile-glyph");
            glyph_lbl.set_size_request(56, 56);
            glyph_lbl.set_halign(gtk4::Align::Center);
            glyph_lbl.set_valign(gtk4::Align::Center);
            tile.append(&glyph_lbl);
        }

        let title = gtk4::Label::new(Some(&item.title));
        title.add_css_class("app-tile-title");
        title.set_wrap(true);
        title.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
        title.set_lines(2);
        title.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        title.set_justify(gtk4::Justification::Center);
        title.set_xalign(0.5);
        title.set_max_width_chars(14);
        tile.append(&title);

        let click = gtk4::GestureClick::new();
        let ov = Rc::clone(self_rc);
        let id = item.id.clone();
        click.connect_released(move |_, _, _, _| {
            let mut borrow = ov.borrow_mut();
            if borrow.vim.select_by_id(&id) {
                borrow.trigger_module_action(ItemAction::Select, &ov);
            }
        });
        tile.add_controller(click);
        tile
    }

    /// Emoji board and other compact grids. Only the rows on screen (plus a margin) are built
    /// up front; the rest are added as the selection or the scrollbar gets near them (see
    /// `build_compact_rows`). A tab holds hundreds of glyphs, and laying out a colour emoji is
    /// costly, so this keeps opening, switching tabs and typing proportional to the screen
    /// instead of the list.
    fn render_compact_grid(&self, self_rc: &Rc<RefCell<Self>>) {
        let sections = self.vim.grid_sections();
        let Some(first) = sections.first().map(|s| s.start) else {
            return;
        };
        *self.compact.borrow_mut() = Some(CompactBuild {
            sections,
            sec: 0,
            next: first,
            grid: None,
            sectioned: self.vim.filter_query.trim().is_empty(),
        });
        let rows = self.compact_screen_rows();
        self.build_compact_rows(rows, self.vim.selected + COMPACT_LOOKAHEAD, self_rc);
    }

    /// Rows that fit the content area, plus a margin.
    fn compact_screen_rows(&self) -> usize {
        // The shortest compact row (text emoticons) is about 40px tall.
        const MIN_ROW: i32 = 40;
        let h = match self.content_scroll.height() {
            h if h > 0 => h,
            _ => self.window.height().max(900),
        };
        (h / MIN_ROW) as usize + 4
    }

    /// Appends rows to the compact grid: at least `rows` of them, and until position `until`
    /// exists. Does nothing once every row is built.
    fn build_compact_rows(&self, rows: usize, until: usize, self_rc: &Rc<RefCell<Self>>) {
        let mut slot = self.compact.borrow_mut();
        let Some(cb) = slot.as_mut() else {
            return;
        };
        let mut built = 0;
        let scale = self.content_box.scale_factor();
        while let Some(sec) = cb.sections.get(cb.sec).copied() {
            if cb.next >= sec.end {
                cb.sec += 1;
                cb.grid = None;
                if let Some(s) = cb.sections.get(cb.sec) {
                    cb.next = s.start;
                }
                continue;
            }
            if built >= rows && cb.next > until {
                break;
            }
            let grid = match &cb.grid {
                Some(g) => g.clone(),
                None => {
                    if cb.sectioned {
                        if let Some(title) = self
                            .vim
                            .visible_item(sec.start)
                            .and_then(|it| it.meta.get("section"))
                        {
                            let heading = gtk4::Label::new(Some(title));
                            heading.add_css_class("section-title");
                            heading.set_xalign(0.0);
                            self.content_box.append(&heading);
                        }
                    }
                    let g = gtk4::Grid::new();
                    g.set_row_spacing(6);
                    g.set_column_spacing(6);
                    g.set_column_homogeneous(true);
                    g.set_margin_bottom(8);
                    pin_grid_columns(&g, sec.cols.max(1));
                    self.content_box.append(&g);
                    cb.grid = Some(g.clone());
                    g
                }
            };
            let cols = sec.cols.max(1);
            let row_end = (cb.next + cols - (cb.next - sec.start) % cols).min(sec.end);
            // Single glyphs show pre-drawn pixels (see `glyph_cache`); text emoticons stay text.
            let row: Vec<&ModuleItem> = (cb.next..row_end)
                .filter_map(|pos| self.vim.visible_item(pos))
                .collect();
            let glyph_texts: Vec<&str> = row
                .iter()
                .filter(|it| !it.meta.contains_key("text"))
                .map(|it| it.icon.as_str())
                .collect();
            let mut glyphs =
                super::glyph_cache::glyphs(&self.content_box, scale, &glyph_texts).into_iter();
            for pos in cb.next..row_end {
                let Some(item) = self.vim.visible_item(pos) else {
                    continue;
                };
                let glyph = if item.meta.contains_key("text") {
                    None
                } else {
                    glyphs.next().flatten()
                };
                let tile = self.compact_tile(item, pos, glyph, self_rc);
                let i = pos - sec.start;
                grid.attach(&tile, (i % cols) as i32, (i / cols) as i32, 1, 1);
                self.item_widgets.borrow_mut().push(tile.upcast());
            }
            cb.next = row_end;
            built += 1;
        }
    }

    /// One glyph tile of a compact grid; clicking it copies.
    fn compact_tile(
        &self,
        item: &ModuleItem,
        pos: usize,
        drawn: Option<gdk::Paintable>,
        self_rc: &Rc<RefCell<Self>>,
    ) -> gtk4::Box {
        let tile = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        tile.add_css_class("emoji-tile");
        if pos == self.vim.selected {
            tile.add_css_class("selected");
        }
        tile.set_tooltip_text(Some(&item.title));

        let glyph: gtk4::Widget = match drawn {
            Some(paintable) => {
                let pic = gtk4::Picture::for_paintable(&paintable);
                pic.set_can_shrink(false);
                pic.upcast()
            }
            None => {
                let is_text = item.meta.contains_key("text");
                let label = gtk4::Label::new(Some(&item.icon));
                label.add_css_class(if is_text { "emoji-text" } else { "emoji-glyph" });
                if is_text {
                    label.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                }
                label.upcast()
            }
        };
        glyph.set_halign(gtk4::Align::Center);
        glyph.set_valign(gtk4::Align::Center);
        tile.append(&glyph);

        let click = gtk4::GestureClick::new();
        let ov = Rc::clone(self_rc);
        click.connect_released(move |_, _, _, _| {
            let mut borrow = ov.borrow_mut();
            borrow.vim.selected = pos;
            borrow.trigger_module_action(ItemAction::Select, &ov);
        });
        tile.add_controller(click);
        tile
    }

    /// Unified framed-card list renderer powered by [`super::components::build_card_view`].
    ///
    /// Renders optional header blocks (`back`, `hero`, `chip`, `panel`) above sectioned framed
    /// cards (`row`, `control`, `detail`, selectable `hero`) for every list module (Display,
    /// Bluetooth, Wi-Fi, Audio, Monitor, Settings, Lock, Docker, GitHub, Power, etc.).
    fn render_list_view(&self, self_rc: &Rc<RefCell<Self>>) {
        let items: Vec<&ModuleItem> = (0..self.vim.filtered_len())
            .filter_map(|pos| self.vim.visible_item(pos))
            .collect();
        let ov = Rc::clone(self_rc);
        let on_click: Rc<dyn Fn(usize)> = Rc::new(move |pos| {
            let Ok(mut borrow) = ov.try_borrow_mut() else {
                return;
            };
            borrow.vim.selected = pos;
            borrow.trigger_module_action(ItemAction::Select, &ov);
        });
        let ov = Rc::clone(self_rc);
        let on_key: Rc<dyn Fn(char)> = Rc::new(move |key| {
            let Ok(mut borrow) = ov.try_borrow_mut() else {
                return;
            };
            borrow.trigger_shortcut(key, &ov);
        });
        let ov = Rc::clone(self_rc);
        let on_back: Rc<dyn Fn()> = Rc::new(move || {
            let Ok(mut borrow) = ov.try_borrow_mut() else {
                return;
            };
            borrow.step_back(1, &ov);
        });
        let filtering = !self.vim.filter_query.trim().is_empty();
        // Finders open in FILTER mode, where digits and j/k go to the query, so counts are unusable.
        let numbered = self.vim_config().relative_numbers && !self.vim.auto_filter;
        let header: &[ModuleItem] = if filtering { &[] } else { &self.header_items };
        let selected = self.vim.selected.min(items.len().saturating_sub(1));
        let body = super::components::build_card_view(
            header, &items, selected, filtering, numbered, on_click, on_key, on_back,
        );
        for block in &body.blocks {
            self.content_box.append(block);
        }
        self.item_widgets.borrow_mut().extend(body.item_widgets);
        self.line_numbers.borrow_mut().extend(body.line_numbers);
    }

    fn render_thumbnail_grid(&self, self_rc: &Rc<RefCell<Self>>) {
        let cols = self.vim.grid_columns.max(1);
        let header = self.vim.header_len();
        let total = self.vim.filtered_len();
        let filtering = !self.vim.filter_query.trim().is_empty();

        // Optional shared hero / quick-action chips from module `header_items()`
        if !filtering && !self.header_items.is_empty() {
            let ov_key = Rc::clone(self_rc);
            let on_key: Rc<dyn Fn(char)> = Rc::new(move |key| {
                let Ok(mut borrow) = ov_key.try_borrow_mut() else {
                    return;
                };
                borrow.trigger_shortcut(key, &ov_key);
            });
            let ov_back = Rc::clone(self_rc);
            let on_back: Rc<dyn Fn()> = Rc::new(move || {
                let Ok(mut borrow) = ov_back.try_borrow_mut() else {
                    return;
                };
                borrow.step_back(1, &ov_back);
            });
            let on_click: Rc<dyn Fn(usize)> = Rc::new(|_| {});
            let hdr = super::components::build_card_view(
                &self.header_items,
                &[],
                0,
                false,
                false,
                on_click,
                on_key,
                on_back,
            );
            for block in &hdr.blocks {
                self.content_box.append(block);
            }
        }

        // Header row: action chips (e.g. wallpaper shuffle / playback mode) above all cards
        if header > 0 {
            let bar = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
            bar.add_css_class("action-bar");
            bar.set_homogeneous(true);
            bar.set_hexpand(true);
            bar.set_halign(gtk4::Align::Fill);
            for pos in 0..header {
                let Some(item) = self.vim.visible_item(pos) else {
                    continue;
                };
                let chip = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
                chip.add_css_class("action-chip");
                chip.set_hexpand(true);
                chip.set_halign(gtk4::Align::Fill);
                if pos == self.vim.selected {
                    chip.add_css_class("selected");
                }
                let icon = gtk4::Label::new(Some(&item.icon));
                icon.add_css_class("action-chip-icon");
                chip.append(&icon);

                let text = gtk4::Box::new(gtk4::Orientation::Vertical, 3);
                text.set_valign(gtk4::Align::Center);
                text.set_hexpand(true);
                let title = gtk4::Label::new(Some(&item.title));
                title.add_css_class("item-title");
                title.set_xalign(0.0);
                title.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                text.append(&title);
                if !item.subtitle.is_empty() {
                    let sub = gtk4::Label::new(Some(&item.subtitle));
                    sub.add_css_class("item-subtitle");
                    sub.set_xalign(0.0);
                    sub.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                    text.append(&sub);
                }
                chip.append(&text);
                if let Some(badge) = &item.badge {
                    let b = super::components::badge(badge, item.badge_style);
                    b.set_valign(gtk4::Align::Center);
                    chip.append(&b);
                }

                let click = gtk4::GestureClick::new();
                let ov = Rc::clone(self_rc);
                click.connect_released(move |_, _, _, _| {
                    let mut borrow = ov.borrow_mut();
                    borrow.vim.selected = pos;
                    borrow.trigger_module_action(ItemAction::Select, &ov);
                });
                chip.add_controller(click);
                bar.append(&chip);
                self.item_widgets.borrow_mut().push(chip.upcast());
            }
            self.content_box.append(&bar);
        }

        let grid = gtk4::Grid::new();
        grid.set_row_spacing(12);
        grid.set_column_spacing(12);
        grid.set_column_homogeneous(true);
        grid.set_margin_top(6);
        grid.set_margin_bottom(6);

        // Previews fill their card at 16:9: card width = column share minus gaps, padding and
        // border (with a little slack so the scrollbar never forces a horizontal overflow).
        let thumb_cols = self.vim.grid_columns.max(1) as i32;
        let card_w = (self.content_width.get() - 12 * (thumb_cols - 1)) / thumb_cols;
        let pic_w = (card_w - 28).max(160);
        let pic_h = pic_w * 9 / 16;

        // Cards appear immediately; thumbnails come from a cache filled by worker threads.

        for pos in header..total {
            let Some(item) = self.vim.visible_item(pos) else {
                continue;
            };
            let is_selected = pos == self.vim.selected;

            let card = gtk4::Box::new(gtk4::Orientation::Vertical, 6);
            card.add_css_class("thumb-card");
            if is_selected {
                card.add_css_class("selected");
            }

            if let Some(palette) = item.meta.get("palette") {
                card.append(&build_palette_preview(palette));
            } else if let Some(preview_path) = &item.preview_image {
                let pic = gtk4::Picture::new();
                pic.set_size_request(pic_w, pic_h);
                pic.set_content_fit(gtk4::ContentFit::Cover);
                pic.set_can_shrink(true);
                super::thumbs::set_thumbnail(&pic, preview_path);
                card.append(&pic);
            } else {
                let placeholder = gtk4::Label::new(Some(&item.icon));
                placeholder.set_size_request(pic_w, pic_h);
                card.append(&placeholder);
            }

            let meta_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
            let title = gtk4::Label::new(Some(&item.title));
            title.add_css_class("item-title");
            title.set_xalign(0.0);
            title.set_hexpand(true);
            title.set_ellipsize(gtk4::pango::EllipsizeMode::End);
            meta_row.append(&title);

            if let Some(badge) = &item.badge {
                meta_row.append(&super::components::badge(badge, item.badge_style));
            }
            card.append(&meta_row);

            if !item.subtitle.is_empty() {
                let sub = gtk4::Label::new(Some(&item.subtitle));
                sub.add_css_class("item-subtitle");
                sub.set_xalign(0.0);
                sub.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                card.append(&sub);
            }

            let click = gtk4::GestureClick::new();
            let ov = Rc::clone(self_rc);
            click.connect_released(move |_, _, _, _| {
                let mut borrow = ov.borrow_mut();
                borrow.vim.selected = pos;
                borrow.trigger_module_action(ItemAction::Select, &ov);
            });
            card.add_controller(click);

            let i = pos - header;
            grid.attach(&card, (i % cols) as i32, (i / cols) as i32, 1, 1);
            self.item_widgets.borrow_mut().push(card.upcast());
        }

        pin_grid_columns(&grid, cols);
        self.content_box.append(&grid);
    }
}

/// `"Remove web? It is running"` → (`"Remove web?"`, `"It is running"`).
fn split_confirm_prompt(prompt: &str) -> (&str, &str) {
    match prompt.find("? ") {
        Some(i) => (prompt[..=i].trim(), prompt[i + 2..].trim()),
        None => (prompt.trim(), ""),
    }
}

/// Parses `#rrggbb` into cairo-friendly floats.
fn hex_rgb(hex: &str) -> (f64, f64, f64) {
    let h = hex.trim().trim_start_matches('#');
    let part = |i: usize| {
        h.get(i..i + 2)
            .and_then(|s| u8::from_str_radix(s, 16).ok())
            .map_or(0.0, |v| v as f64 / 255.0)
    };
    (part(0), part(2), part(4))
}

/// Draws a theme preview: background, sample text and the palette as swatches.
/// `palette` is `bg,bg_alt,surface,fg,accent,accent2,success,warning,danger` (hex).
fn build_palette_preview(palette: &str) -> gtk4::DrawingArea {
    let colors: Vec<(f64, f64, f64)> = palette.split(',').map(hex_rgb).collect();
    let area = gtk4::DrawingArea::new();
    area.set_content_width(240);
    area.set_content_height(112);
    area.set_hexpand(true);
    area.set_draw_func(move |_, cr, w, h| {
        let (w, h) = (w as f64, h as f64);
        let c = |i: usize| colors.get(i).copied().unwrap_or((0.0, 0.0, 0.0));
        let rounded = |x: f64, y: f64, rw: f64, rh: f64, r: f64| {
            cr.new_sub_path();
            cr.arc(x + rw - r, y + r, r, -std::f64::consts::FRAC_PI_2, 0.0);
            cr.arc(x + rw - r, y + rh - r, r, 0.0, std::f64::consts::FRAC_PI_2);
            cr.arc(
                x + r,
                y + rh - r,
                r,
                std::f64::consts::FRAC_PI_2,
                std::f64::consts::PI,
            );
            cr.arc(
                x + r,
                y + r,
                r,
                std::f64::consts::PI,
                3.0 * std::f64::consts::FRAC_PI_2,
            );
            cr.close_path();
        };

        // Background panel
        let (r, g, b) = c(0);
        cr.set_source_rgb(r, g, b);
        rounded(0.0, 0.0, w, h, 10.0);
        let _ = cr.fill();

        // Mock window strip (bg_alt) with a surface-colored pill
        let (r, g, b) = c(1);
        cr.set_source_rgb(r, g, b);
        rounded(10.0, 10.0, w - 20.0, 44.0, 8.0);
        let _ = cr.fill();
        let (r, g, b) = c(2);
        cr.set_source_rgb(r, g, b);
        rounded(18.0, 34.0, w * 0.45, 12.0, 6.0);
        let _ = cr.fill();

        // Sample text
        let (r, g, b) = c(3);
        cr.set_source_rgb(r, g, b);
        cr.select_font_face(
            "monospace",
            gtk4::cairo::FontSlant::Normal,
            gtk4::cairo::FontWeight::Bold,
        );
        cr.set_font_size(16.0);
        cr.move_to(18.0, 28.0);
        let _ = cr.show_text("Aa  LaiShell");

        // Accent swatches
        let swatches = [4usize, 5, 6, 7, 8, 3, 2];
        let gap = 8.0;
        let size =
            ((w - 20.0 - gap * (swatches.len() as f64 - 1.0)) / swatches.len() as f64).min(26.0);
        let total = size * swatches.len() as f64 + gap * (swatches.len() as f64 - 1.0);
        let mut x = (w - total) / 2.0;
        for idx in swatches {
            let (r, g, b) = c(idx);
            cr.set_source_rgb(r, g, b);
            cr.arc(
                x + size / 2.0,
                h - 26.0,
                size / 2.0,
                0.0,
                2.0 * std::f64::consts::PI,
            );
            let _ = cr.fill();
            x += size + gap;
        }
    });
    area
}

/// Default width of the content column (every view uses the same width).
const AUTO_MIN_CONTENT_WIDTH: i32 = 1120;
/// Target width of one launcher tile including its gap (1120px → 8 columns).
const APP_TILE_SLOT: i32 = 140;

fn compute_content_width(configured: i32) -> i32 {
    let width = if configured > 0 {
        configured.max(480)
    } else {
        AUTO_MIN_CONTENT_WIDTH
    };
    let Some(mon_w) = overlay_monitor_width() else {
        return width;
    };
    // One fixed width (`overlay_width`, else 1120px); only a narrower monitor shrinks it.
    let fit = (mon_w - 80).max(480);
    width.min(fit)
}

/// Launcher columns that fit `content_w` (one per ~140px, 4–16).
fn auto_app_columns(content_w: i32) -> usize {
    (content_w / APP_TILE_SLOT).clamp(4, 16) as usize
}

/// Logical width of the monitor the overlay opens on.
fn overlay_monitor_width() -> Option<i32> {
    overlay_monitor().map(|m| m.geometry().width())
}

fn all_monitors() -> Vec<gdk::Monitor> {
    let Some(display) = gdk::Display::default() else {
        return Vec::new();
    };
    let list = display.monitors();
    (0..list.n_items())
        .filter_map(|i| list.item(i))
        .filter_map(|o| o.downcast::<gdk::Monitor>().ok())
        .collect()
}

/// The monitor the overlay opens on: Hyprland's focused monitor, falling back to the largest
/// monitor outside Hyprland.
fn overlay_monitor() -> Option<gdk::Monitor> {
    let monitors = all_monitors();
    let focused = crate::system::hyprland::list_monitors()
        .into_iter()
        .find(|m| m.focused)
        .map(|m| m.name);
    if let Some(name) = focused {
        if let Some(mon) = monitors
            .iter()
            .find(|m| m.connector().is_some_and(|c| c == name.as_str()))
        {
            return Some(mon.clone());
        }
    }
    monitors.into_iter().max_by_key(|m| {
        let g = m.geometry();
        g.width() as i64 * g.height() as i64
    })
}

/// A transparent full-screen surface on `monitor` that swallows pointer input while the
/// overlay is open, so nothing on that monitor can be clicked, scrolled or hovered.
fn input_shield(app: Option<gtk4::Application>, monitor: &gdk::Monitor) -> gtk4::Window {
    let win = gtk4::Window::builder().decorated(false).build();
    if let Some(app) = app {
        win.set_application(Some(&app));
    }
    win.init_layer_shell();
    win.set_namespace(Some("laishell-overlay-shield"));
    win.set_layer(Layer::Overlay);
    win.set_monitor(Some(monitor));
    win.set_keyboard_mode(KeyboardMode::None);
    win.set_exclusive_zone(-1);
    for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
        win.set_anchor(edge, true);
    }
    // An empty box that fills the surface so it has an input region everywhere.
    let filler = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    filler.set_hexpand(true);
    filler.set_vexpand(true);
    win.set_child(Some(&filler));
    win.present();
    win
}

/// Widgets of one now-playing card that need updating while the track plays.
struct MediaCardWidgets {
    card: gtk4::Box,
    progress: gtk4::ProgressBar,
    time: gtk4::Label,
    /// Last polled `(position_us, polled_at, playing, length_us)`, used to glide between polls.
    base: Cell<(u64, std::time::Instant, bool, u64)>,
}

#[derive(Clone, Copy)]
enum MediaCommand {
    Control(&'static str),
    Seek(i32),
}

/// Sends a command to a player on a worker thread, then refreshes the cards shortly after.
fn run_media_command(weak: Weak<RefCell<CommandOverlay>>, id: String, cmd: MediaCommand) {
    std::thread::spawn(move || {
        let _ = match cmd {
            MediaCommand::Control(action) => media::control(&id, action),
            MediaCommand::Seek(secs) => media::seek(&id, secs),
        };
    });
    glib::timeout_add_local_once(Duration::from_millis(350), move || {
        if let Some(rc) = weak.upgrade() {
            let borrowed = rc.try_borrow();
            if let Ok(ov) = borrowed {
                ov.fetch_media(&rc);
            }
        }
    });
}

fn show_media_progress(w: &MediaCardWidgets, position_us: u64, length_us: u64) {
    let fraction = if length_us == 0 {
        0.0
    } else {
        (position_us as f64 / length_us as f64).clamp(0.0, 1.0)
    };
    w.progress.set_fraction(fraction);
    w.time.set_text(&if length_us > 0 {
        format!(
            "{} / {}",
            media::format_time(position_us),
            media::format_time(length_us)
        )
    } else {
        media::format_time(position_us)
    });
}

fn update_media_progress(w: &MediaCardWidgets, player: &MediaPlayer) {
    w.base.set((
        player.position_us,
        std::time::Instant::now(),
        player.is_playing(),
        player.length_us,
    ));
    show_media_progress(w, player.position_us, player.length_us);
}

/// Advances playing cards between polls so the progress bar glides instead of ticking.
fn glide_media_progress(w: &MediaCardWidgets) {
    let (pos, at, playing, len) = w.base.get();
    if playing {
        let now = pos + at.elapsed().as_micros() as u64;
        show_media_progress(w, if len > 0 { now.min(len) } else { now }, len);
    }
}

/// One now-playing card: album art, full-width title/artist, transport buttons and progress.
fn build_media_card(
    player: &MediaPlayer,
    self_rc: &Rc<RefCell<CommandOverlay>>,
) -> MediaCardWidgets {
    let card = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
    card.add_css_class("media-card");
    card.set_size_request(430, -1);
    if player.is_playing() {
        card.add_css_class("playing");
    }

    let texture = player
        .art
        .as_ref()
        .and_then(|path| gdk::Texture::from_filename(path).ok());
    match texture {
        Some(texture) => {
            // `Image` honors `pixel-size` for paintables; `Picture` would grow to the art's size.
            let img = gtk4::Image::from_paintable(Some(&texture));
            img.add_css_class("media-art");
            img.set_pixel_size(64);
            img.set_overflow(gtk4::Overflow::Hidden);
            img.set_valign(gtk4::Align::Center);
            img.set_halign(gtk4::Align::Center);
            card.append(&img);
        }
        None => {
            let fallback = gtk4::Label::new(Some("󰎆"));
            fallback.add_css_class("media-art");
            fallback.add_css_class("media-art-fallback");
            fallback.set_size_request(64, 64);
            fallback.set_valign(gtk4::Align::Center);
            card.append(&fallback);
        }
    }

    let column = gtk4::Box::new(gtk4::Orientation::Vertical, 3);
    column.set_valign(gtk4::Align::Center);
    column.set_hexpand(true);

    let full_title = if player.title.is_empty() {
        "Unknown title"
    } else {
        &player.title
    };
    let title = gtk4::Label::new(Some(full_title));
    title.add_css_class("media-title");
    title.set_xalign(0.0);
    title.set_hexpand(true);
    title.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    title.set_tooltip_text(Some(full_title));
    column.append(&title);

    let artist = gtk4::Label::new(Some(&player.artist));
    artist.add_css_class("media-artist");
    artist.set_xalign(0.0);
    artist.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    column.append(&artist);

    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    let controls = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    let play_glyph = if player.is_playing() { "󰏤" } else { "󰐊" };
    for (glyph, action) in [("󰒮", "previous"), (play_glyph, "play-pause"), ("󰒭", "next")] {
        let btn = gtk4::Button::with_label(glyph);
        btn.add_css_class("media-btn");
        btn.set_has_frame(false);
        btn.set_focusable(false);
        let id = player.id.clone();
        let weak = Rc::downgrade(self_rc);
        btn.connect_clicked(move |_| {
            run_media_command(weak.clone(), id.clone(), MediaCommand::Control(action));
        });
        controls.append(&btn);
    }
    row.append(&controls);

    let progress = gtk4::ProgressBar::new();
    progress.add_css_class("media-progress");
    progress.set_hexpand(true);
    progress.set_valign(gtk4::Align::Center);
    row.append(&progress);

    let time = gtk4::Label::new(None);
    time.add_css_class("media-time");
    row.append(&time);

    column.append(&row);
    card.append(&column);

    let widgets = MediaCardWidgets {
        card,
        progress,
        time,
        base: Cell::new((0, std::time::Instant::now(), false, 0)),
    };
    update_media_progress(&widgets, player);
    widgets
}

/// Vim `number relativenumber`: the cursor row shows its 1-based position, others their distance.
pub(super) fn set_line_number(lbl: &gtk4::Label, pos: usize, sel: usize) {
    let text = if pos == sel {
        pos + 1
    } else {
        pos.abs_diff(sel)
    }
    .to_string();
    lbl.set_text(&text);
    if pos == sel {
        lbl.add_css_class("current");
    } else {
        lbl.remove_css_class("current");
    }
}

fn translate_gdk_key(key: gdk::Key, mods: gdk::ModifierType) -> Option<KeyInput> {
    if mods.contains(gdk::ModifierType::CONTROL_MASK) {
        if key == gdk::Key::bracketleft {
            return Some(KeyInput::Ctrl('['));
        }
        if let Some(ch) = key.to_unicode() {
            return Some(KeyInput::Ctrl(ch.to_ascii_lowercase()));
        }
    }

    match key {
        gdk::Key::Escape => Some(KeyInput::Escape),
        gdk::Key::Return | gdk::Key::KP_Enter => Some(KeyInput::Enter),
        gdk::Key::BackSpace => Some(KeyInput::Backspace),
        gdk::Key::Tab => Some(KeyInput::Tab),
        gdk::Key::ISO_Left_Tab => Some(KeyInput::BackTab),
        gdk::Key::Up => Some(KeyInput::Up),
        gdk::Key::Down => Some(KeyInput::Down),
        gdk::Key::Left => Some(KeyInput::Left),
        gdk::Key::Right => Some(KeyInput::Right),
        _ => key
            .to_unicode()
            .filter(|c| !c.is_control())
            .map(KeyInput::Char),
    }
}

/// What a leader-menu card opens.
enum LeaderTarget {
    Module(String),
    /// A shortcut's `:` command.
    Command(String),
}

struct LeaderCard {
    key: String,
    icon: String,
    title: String,
    desc: String,
    selected: bool,
    target: LeaderTarget,
}

/// Narrowest leader-menu column; fewer columns are shown when the overlay is too narrow.
const LEADER_COL_MIN: i32 = 340;
const LEADER_GAP: i32 = 18;

/// Glyph shown next to a leader-menu section's name.
fn leader_section_icon(section: &str) -> &'static str {
    match section {
        "Find & launch" => "󰍉",
        "Connections & devices" => "󰖩",
        "System" => "󰍛",
        "Development" => "󰅩",
        "Look" => "󰏘",
        "Session" => "󰐥",
        "Shortcuts" => "󰌌",
        _ => "󰏗",
    }
}

/// "Good morning, Jeroen" over today's date and how many entries the menu holds.
fn leader_greeting(entries: usize) -> gtk4::Box {
    let now = chrono::Local::now();
    let part = match chrono::Timelike::hour(&now) {
        5..=11 => "Good morning",
        12..=17 => "Good afternoon",
        18..=22 => "Good evening",
        _ => "Good night",
    };
    let who = std::env::var("USER").unwrap_or_default();
    let mut chars = who.chars();
    let greeting = match chars.next() {
        Some(c) => format!(
            "{part}, {}",
            c.to_uppercase().chain(chars).collect::<String>()
        ),
        None => part.to_string(),
    };

    let header = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
    header.add_css_class("leader-greeting");
    header.set_margin_start(8);
    header.set_margin_top(10);
    header.set_margin_bottom(18);
    let title = gtk4::Label::new(Some(&greeting));
    title.add_css_class("leader-greeting-title");
    title.set_xalign(0.0);
    header.append(&title);
    let sub = gtk4::Label::new(Some(&format!(
        "{} · {entries} things, one key away",
        now.format("%A %-d %B")
    )));
    sub.add_css_class("leader-greeting-sub");
    sub.set_xalign(0.0);
    header.append(&sub);
    header
}

/// One which-key row: the key as a keycap, the module icon, its name and a one-line
/// description (the full text is the tooltip).
fn build_leader_card(card: LeaderCard, self_rc: &Rc<RefCell<CommandOverlay>>) -> gtk4::Box {
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 14);
    row.add_css_class("leader-row");
    if card.selected {
        row.add_css_class("selected");
    }
    row.set_tooltip_text(Some(&card.desc));

    let icon = gtk4::Label::new(Some(&card.icon));
    icon.add_css_class("leader-row-icon");
    icon.set_valign(gtk4::Align::Center);
    row.append(&icon);

    let text = gtk4::Box::new(gtk4::Orientation::Vertical, 3);
    text.set_valign(gtk4::Align::Center);
    text.set_hexpand(true);
    let name = gtk4::Label::new(Some(&card.title));
    name.add_css_class("leader-title");
    name.set_xalign(0.0);
    name.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    name.set_max_width_chars(1);
    text.append(&name);
    let desc = gtk4::Label::new(Some(&card.desc));
    desc.add_css_class("leader-desc");
    desc.set_xalign(0.0);
    desc.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    // Never wider than the column: long descriptions end in "…".
    desc.set_max_width_chars(1);
    text.append(&desc);
    row.append(&text);

    let key = gtk4::Label::new(Some(&card.key));
    key.add_css_class("leader-key");
    key.set_valign(gtk4::Align::Center);
    row.append(&key);

    let click = gtk4::GestureClick::new();
    let ov = Rc::clone(self_rc);
    click.connect_released(move |_, _, _, _| match &card.target {
        LeaderTarget::Module(id) => ov.borrow_mut().open_module(id, false, &ov),
        LeaderTarget::Command(cmd) => ov.borrow_mut().execute_ex_raw(cmd, &ov),
    });
    row.add_controller(click);
    row
}

/// Splits sections (by height, in order) into at most `cols` contiguous columns so the
/// tallest column is as short as possible. Returns how many sections go in each column.
fn balance_columns(heights: Vec<usize>, cols: usize) -> Vec<usize> {
    let cols = cols.clamp(1, heights.len().max(1));
    let fits = |limit: usize| {
        let (mut used, mut n) = (0, 1);
        for &h in &heights {
            if h > limit {
                return false;
            }
            if used + h > limit {
                n += 1;
                used = 0;
            }
            used += h;
        }
        n <= cols
    };
    let mut limit = heights.iter().copied().max().unwrap_or(0);
    while !fits(limit) {
        limit += 1;
    }
    let mut out = Vec::new();
    let (mut used, mut count) = (0, 0);
    for (i, &h) in heights.iter().enumerate() {
        // Start a new column when this one is full, or when every remaining section is
        // needed to give each remaining column one.
        let left_cols = cols - out.len() - 1;
        let left_secs = heights.len() - i;
        if count > 0 && (used + h > limit || left_secs <= left_cols) {
            out.push(count);
            used = 0;
            count = 0;
        }
        used += h;
        count += 1;
    }
    if count > 0 {
        out.push(count);
    }
    out
}

/// Size of a launcher icon.
const APP_ICON_PX: i32 = 56;

thread_local! {
    /// Launcher icons drawn to pixels, by icon name and scale. Kept until the icon theme
    /// changes, so opening the launcher neither looks icons up nor draws them again.
    static APP_ICONS: RefCell<HashMap<(String, i32), gdk::Paintable>> =
        RefCell::new(HashMap::new());
}

/// The launcher icon for each of `names`, drawn to pixels (see `icon_sheet`) and cached.
/// Icons not cached yet are looked up together (their files decode on worker threads
/// meanwhile) and drawn in one pass. Without a `renderer` (never shown yet) the icons are
/// returned undrawn and not cached.
fn app_icons(
    names: &[Option<&str>],
    scale: i32,
    renderer: Option<&gtk4::gsk::Renderer>,
) -> Vec<Option<gdk::Paintable>> {
    watch_icon_theme();
    APP_ICONS.with(|c| {
        let mut cache = c.borrow_mut();
        let mut missing: Vec<&str> = names
            .iter()
            .flatten()
            .copied()
            .filter(|n| !cache.contains_key(&(n.to_string(), scale)))
            .collect();
        missing.sort_unstable();
        missing.dedup();
        let looked_up: Vec<(&str, gdk::Paintable)> = missing
            .into_iter()
            .filter_map(|n| Some((n, icon_paintable(n, APP_ICON_PX, scale)?)))
            .collect();
        let raw: Vec<gdk::Paintable> = looked_up.iter().map(|(_, p)| p.clone()).collect();
        match super::icon_sheet::rasterize(renderer, &raw, APP_ICON_PX, scale) {
            Some(drawn) => {
                for ((name, _), icon) in looked_up.into_iter().zip(drawn) {
                    cache.insert((name.to_string(), scale), icon);
                }
            }
            None => {
                let raw: HashMap<&str, gdk::Paintable> = looked_up.into_iter().collect();
                return names
                    .iter()
                    .map(|n| {
                        let n = (*n)?;
                        cache
                            .get(&(n.to_string(), scale))
                            .or_else(|| raw.get(n))
                            .cloned()
                    })
                    .collect();
            }
        }
        names
            .iter()
            .map(|n| cache.get(&((*n)?.to_string(), scale)).cloned())
            .collect()
    })
}

/// Keeps all `cols` columns of a column-homogeneous grid, however few tiles it shows.
///
/// `GtkGrid` only counts columns that hold a visible child, so a search with two results
/// would split the whole width between two columns and blow the tiles up. An empty,
/// zero-size placeholder in every column of the first row holds the column count; it draws
/// nothing and lets clicks through to the tile it shares the cell with.
fn pin_grid_columns(grid: &gtk4::Grid, cols: usize) {
    for col in 0..cols {
        let pin = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
        pin.set_can_target(false);
        pin.set_can_focus(false);
        grid.attach(&pin, col as i32, 0, 1, 1);
    }
}

/// Empties [`APP_ICONS`] whenever the icon theme changes.
fn watch_icon_theme() {
    thread_local! {
        static WATCHING: Cell<bool> = const { Cell::new(false) };
    }
    if !WATCHING.with(|w| w.replace(true)) {
        if let Some(display) = gdk::Display::default() {
            gtk4::IconTheme::for_display(&display)
                .connect_changed(|_| APP_ICONS.with(|c| c.borrow_mut().clear()));
        }
    }
}

/// Looks every launcher icon up and draws it into [`APP_ICONS`] in the background, a few per
/// step, so even the first launcher open finds them ready.
fn prewarm_app_icons(scale: i32) {
    watch_icon_theme();
    let mut names: Vec<String> = crate::system::apps::discover_apps(&HashMap::new())
        .into_iter()
        .filter_map(|app| app.icon)
        .collect();
    names.sort_unstable();
    names.dedup();
    // Their files start decoding on GTK's worker threads now; holding the paintables keeps
    // the decoded images until they are drawn.
    let mut queue: std::collections::VecDeque<(String, gdk::Paintable)> = names
        .into_iter()
        .filter_map(|n| {
            let icon = icon_paintable(&n, APP_ICON_PX, scale)?;
            Some((n, icon))
        })
        .collect();
    // Steps of about 8 ms, so the bar and other windows keep their frames.
    glib::timeout_add_local_full(Duration::from_millis(50), glib::Priority::LOW, move || {
        let started = std::time::Instant::now();
        let renderer = super::icon_sheet::offscreen_renderer();
        while started.elapsed() < Duration::from_millis(8) {
            let Some((name, raw)) = queue.pop_front() else {
                break;
            };
            APP_ICONS.with(|c| {
                let mut cache = c.borrow_mut();
                let key = (name, scale);
                if cache.contains_key(&key) {
                    return;
                }
                let drawn = super::icon_sheet::rasterize(
                    renderer.as_ref(),
                    std::slice::from_ref(&raw),
                    APP_ICON_PX,
                    scale,
                );
                if let Some(icon) = drawn.and_then(|d| d.into_iter().next()) {
                    cache.insert(key, icon);
                }
            });
        }
        if queue.is_empty() {
            glib::ControlFlow::Break
        } else {
            glib::ControlFlow::Continue
        }
    });
}

/// An app icon by theme name or file path. Theme icons start decoding on GTK's worker threads
/// right away, so a batch looked up together loads in parallel.
fn icon_paintable(name: &str, size: i32, scale: i32) -> Option<gdk::Paintable> {
    if name.starts_with('/') {
        let file = gtk4::gio::File::for_path(name);
        return Some(gtk4::IconPaintable::for_file(&file, size, scale.max(1)).upcast());
    }
    let display = gdk::Display::default()?;
    let paintable = gtk4::IconTheme::for_display(&display).lookup_icon(
        name,
        &[],
        size,
        scale.max(1),
        gtk4::TextDirection::None,
        gtk4::IconLookupFlags::PRELOAD,
    );
    Some(paintable.upcast())
}

/// Hides the overlay window and drops the input shields on the other monitors.
fn hide_overlay_window(window: &gtk4::ApplicationWindow, shields: &RefCell<Vec<gtk4::Window>>) {
    window.set_visible(false);
    for shield in shields.borrow_mut().drain(..) {
        shield.destroy();
    }
}

#[cfg(test)]
mod leader_tests {
    use super::balance_columns;

    #[test]
    fn sections_balance_across_columns() {
        // Find 4, Connections 4, System 4, Development 3, Look 2, Session 2 (+1 heading each)
        assert_eq!(balance_columns(vec![5, 5, 5, 4, 3, 3], 3), vec![2, 2, 2]);
        assert_eq!(balance_columns(vec![5, 5, 5, 4, 3, 3], 2), vec![3, 3]);
        assert_eq!(balance_columns(vec![5, 5, 5, 4, 3, 3], 1), vec![6]);
        // More columns than sections: one section each.
        assert_eq!(balance_columns(vec![5, 3], 4), vec![1, 1]);
        assert_eq!(balance_columns(vec![], 3), Vec::<usize>::new());
    }
}
