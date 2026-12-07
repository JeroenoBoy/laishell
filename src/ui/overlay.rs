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
    ex_command_completions, CommandCompletion, ExCommand, KeyInput, VimEffect, VimMode, VimState,
};
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::time::Duration;

/// Columns used by the emoji board (`CompactGrid`).
const COMPACT_GRID_COLUMNS: usize = 12;
/// Columns used by wallpaper thumbnail grids.
const THUMBNAIL_GRID_COLUMNS: usize = 4;

/// Callback events emitted by the overlay up to the UI coordinator.
#[derive(Debug, Clone)]
pub enum OverlaySignal {
    ApplyTheme(String),
    ReloadConfig,
    VisibilityChanged(bool),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum BodyKind {
    Ex,
    Leader,
    Empty,
    Items,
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
    body: gtk4::Box,
    mode_badge: gtk4::Label,
    breadcrumb: gtk4::Box,
    /// Item ids selected on the way into nested module views, popped when stepping back.
    nav_stack: RefCell<Vec<String>>,
    /// Module last opened from the leader menu (highlighted when you come back).
    last_module: RefCell<Option<String>>,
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
    hints_label: gtk4::Label,
    status_label: gtk4::Label,

    /// One widget per selectable position (calc banner, tile, row, card, completion).
    item_widgets: RefCell<Vec<gtk4::Widget>>,
    body_key: RefCell<Option<BodyKey>>,
    body_dirty: Cell<bool>,
    rendered_sel: Cell<Option<usize>>,
    scroll_tick_active: Cell<bool>,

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
        registry: ModuleRegistry,
        signal_tx: async_channel::Sender<OverlaySignal>,
    ) -> Rc<RefCell<Self>> {
        let window = gtk4::ApplicationWindow::new(app);
        window.set_decorated(false);
        window.set_visible(false);

        // Full-screen overlay: covers every edge and ignores other surfaces' exclusive zones (the bar).
        window.init_layer_shell();
        window.set_namespace(Some("vim-shell-overlay"));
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

        let content_w = compute_content_width(&config);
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

        let mode_badge = gtk4::Label::new(Some("LEADER"));
        mode_badge.add_css_class("mode-badge");

        let breadcrumb = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
        breadcrumb.add_css_class("header-breadcrumb");

        let count_label = gtk4::Label::new(None);
        count_label.add_css_class("header-count");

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
        body.set_halign(gtk4::Align::Center);
        body.set_vexpand(true);
        body.set_size_request(content_w, -1);

        let calc_slot = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        calc_slot.set_halign(gtk4::Align::Center);
        calc_slot.set_size_request((content_w - 160).clamp(380, 620), -1);
        calc_slot.set_visible(false);

        // Scrollable main content
        let content_scroll = gtk4::ScrolledWindow::new();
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
        body.append(&content_scroll);

        // Now-playing cards, pinned to the bottom of the launcher view
        let media_bar = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
        media_bar.add_css_class("media-bar");
        media_bar.set_visible(false);
        body.append(&media_bar);

        // Bottom Vim statusline
        let footer = gtk4::Box::new(gtk4::Orientation::Horizontal, 14);
        footer.add_css_class("overlay-statusline");

        let hints_label = gtk4::Label::new(None);
        hints_label.add_css_class("status-hints");
        hints_label.set_hexpand(true);
        hints_label.set_xalign(0.0);
        hints_label.set_ellipsize(gtk4::pango::EllipsizeMode::End);

        let status_label = gtk4::Label::new(None);
        status_label.add_css_class("status-message");
        status_label.set_xalign(1.0);
        status_label.set_ellipsize(gtk4::pango::EllipsizeMode::End);

        footer.append(&hints_label);
        footer.append(&status_label);

        panel.append(&topbar);
        panel.append(&body);
        panel.append(&footer);
        backdrop.append(&panel);

        window.set_child(Some(&backdrop));

        let overlay = Rc::new(RefCell::new(Self {
            window: window.clone(),
            body,
            mode_badge,
            breadcrumb,
            nav_stack: RefCell::new(Vec::new()),
            last_module: RefCell::new(None),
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
            hints_label,
            status_label,
            item_widgets: RefCell::new(Vec::new()),
            body_key: RefCell::new(None),
            body_dirty: Cell::new(true),
            rendered_sel: Cell::new(None),
            scroll_tick_active: Cell::new(false),
            vim: VimState::default(),
            visible: false,
            config,
            state,
            registry,
            signal_tx,
        }));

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
                    let in_rows = y >= bounds.y() as f64
                        && y <= (bounds.y() + bounds.height()) as f64;
                    let in_cols = x >= bounds.x() as f64
                        && x <= (bounds.x() + bounds.width()) as f64;
                    if in_rows && !in_cols {
                        ov.borrow_mut().close();
                    }
                }
            });
        }
        backdrop.add_controller(click_ctrl);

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

    fn apply_content_width(&self) {
        let w = compute_content_width(&self.config);
        self.body.set_size_request(w, -1);
        let pill_w = (w - 160).clamp(380, 620);
        self.search_pill.set_size_request(pill_w, -1);
        self.calc_slot.set_size_request(pill_w, -1);
    }

    pub fn update_config(
        &mut self,
        config: Config,
        state: RuntimeState,
        registry: ModuleRegistry,
    ) {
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
        self.nav_stack.borrow_mut().clear();
        self.state = RuntimeState::load();
        self.vim.reset_to_leader();
        self.show();
        self.render(self_rc);
    }

    pub fn open_module(
        &mut self,
        id: &str,
        force_filter: bool,
        self_rc: &Rc<RefCell<Self>>,
    ) {
        if id.eq_ignore_ascii_case("leader") || id.eq_ignore_ascii_case("menu") {
            self.open_leader(self_rc);
            return;
        }
        self.state = RuntimeState::load();
        let Some(module_id) = self.registry.by_id(id).map(|m| {
            m.on_open();
            m.id().to_string()
        }) else {
            self.vim.reset_to_leader();
            self.vim
                .set_status(format!("Unknown module `{id}`"), true);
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
        self.show();
        self.render(self_rc);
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

    pub fn execute_ex_raw(&mut self, raw: &str, self_rc: &Rc<RefCell<Self>>) {
        let cmd = crate::vim::parse_ex_command(raw, &self.registry);
        self.run_ex_command(cmd, self_rc);
    }

    pub fn close(&mut self) {
        self.media_order.borrow_mut().clear();
        self.set_media_focus(None);
        self.visible = false;
        self.window.set_visible(false);
        self.vim.reset_to_leader();
        let _ = self
            .signal_tx
            .send_blocking(OverlaySignal::VisibilityChanged(false));
    }

    fn show(&mut self) {
        self.refresh_wallpaper_names();
        self.apply_content_width();
        self.body_dirty.set(true);
        self.visible = true;
        self.window.set_visible(true);
        self.window.present();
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
        if mod_id == "apps" && !self.config.vim.apps_grid {
            view_mode = ModuleViewMode::List;
        }
        self.vim.grid_columns = match view_mode {
            ModuleViewMode::IconGrid => self.config.vim.app_grid_columns.max(1) as usize,
            ModuleViewMode::CompactGrid => COMPACT_GRID_COLUMNS,
            ModuleViewMode::ThumbnailGrid => THUMBNAIL_GRID_COLUMNS,
            ModuleViewMode::List => 1,
        };
        self.vim.max_results = module.max_results();
        let ctx = ModuleContext {
            config: &self.config,
            state: &mut self.state,
        };
        let items = module.items(&ctx);
        self.vim.set_items(items, view_mode);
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
                    if let Some(id) = self.nav_stack.borrow_mut().pop() {
                        self.vim.select_by_id(&id);
                    }
                    self.render(self_rc);
                } else {
                    // `Esc` goes to the leader menu (Esc there closes the overlay)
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
                if let Some(mod_id) = self.vim.active_module_id.clone() {
                    if let Some(module) = self.registry.by_id(&mod_id) {
                        let mut ctx = ModuleContext {
                            config: &self.config,
                            state: &mut self.state,
                        };
                        let outcome = module.submit_prompt(&context_id, &input, &mut ctx);
                        self.handle_outcome(outcome, self_rc);
                    }
                }
            }
            VimEffect::ConfirmAction { action_id } => {
                if let Some(mod_id) = self.vim.active_module_id.clone() {
                    if let Some(module) = self.registry.by_id(&mod_id) {
                        let mut ctx = ModuleContext {
                            config: &self.config,
                            state: &mut self.state,
                        };
                        let outcome = module.confirm(&action_id, &mut ctx);
                        self.handle_outcome(outcome, self_rc);
                    }
                }
            }
            VimEffect::ExecuteExCommand(cmd) => {
                self.run_ex_command(cmd, self_rc);
            }
        }
    }

    fn trigger_module_action(&mut self, action: ItemAction, self_rc: &Rc<RefCell<Self>>) {
        let Some(mod_id) = self.vim.active_module_id.clone() else {
            return;
        };
        let depth_before = self.view_depth(&mod_id);
        let selected_item = self.vim.selected_item().cloned();
        let outcome = if let Some(module) = self.registry.by_id(&mod_id) {
            let mut ctx = ModuleContext {
                config: &self.config,
                state: &mut self.state,
            };
            module.activate(selected_item.as_ref(), action, &mut ctx)
        } else {
            return;
        };
        self.handle_outcome(outcome, self_rc);
        // Entering a nested view: remember which item we came from for the way back
        let depth_after = self.view_depth(&mod_id);
        if depth_after > depth_before {
            if let Some(item) = selected_item {
                self.nav_stack.borrow_mut().push(item.id);
            }
        } else if depth_after < depth_before {
            self.nav_stack.borrow_mut().pop();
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
            ModuleOutcome::ReloadConfig => {
                let _ = self.signal_tx.send_blocking(OverlaySignal::ReloadConfig);
                self.vim.set_status("Reloaded config.yaml", false);
                self.render(self_rc);
            }
        }
    }

    fn finish_ex_result(
        &mut self,
        res: Result<String, String>,
        refresh_module: Option<&str>,
        self_rc: &Rc<RefCell<Self>>,
    ) {
        match res {
            Ok(msg) => self.vim.set_status(msg, false),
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
            ExCommand::OpenLeader => self.open_leader(self_rc),
            ExCommand::OpenModule(id) => self.open_module(&id, false, self_rc),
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
            ExCommand::WallpaperToggleMode => {
                let curr =
                    wallpaper::effective_animation_mode(&self.config.wallpaper, &self.state);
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
                    monitors
                        .iter()
                        .find(|m| m.name.eq_ignore_ascii_case(name))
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
                    monitors
                        .iter()
                        .find(|m| m.name.eq_ignore_ascii_case(name))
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
            VimMode::Confirm { prompt, .. } => {
                self.search_pill.add_css_class("focused");
                self.search_icon.set_text("󰀦");
                self.search_text.set_text(prompt);
            }
            VimMode::Leader => {
                self.search_icon.set_text("󰍉");
                self.search_text.add_css_class("placeholder");
                self.search_text
                    .set_text("Press a key to open a module, Space to search apps, or : for commands");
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
            ex_command_completions(&self.vim.command_buffer, &self.registry, &self.theme_names())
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
        if is_ex_mode {
            let total = ex_completions.len();
            if total > 0 {
                count_parts.push(format!("{}/{}", self.vim.ex_selected.min(total - 1) + 1, total));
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
        if prev.as_ref() == Some(&key) && !self.body_dirty.get() {
            self.sync_selection(sel);
        } else {
            let context_changed = prev
                .as_ref()
                .map_or(true, |p| p.kind != key.kind || p.module != key.module || p.query != key.query);

            while let Some(child) = self.calc_slot.first_child() {
                self.calc_slot.remove(&child);
            }
            self.calc_slot.set_visible(false);
            while let Some(child) = self.tab_slot.first_child() {
                self.tab_slot.remove(&child);
            }
            self.tab_slot.set_visible(false);
            if key.kind == BodyKind::Items && self.vim.has_tabs() {
                self.render_tab_bar(self_rc);
            }
            while let Some(child) = self.content_box.first_child() {
                self.content_box.remove(&child);
            }
            self.item_widgets.borrow_mut().clear();

            match key.kind {
                BodyKind::Ex => self.render_ex_completions(&ex_completions, self_rc),
                BodyKind::Leader => self.render_leader_grid(self_rc),
                BodyKind::Empty => {
                    let empty = gtk4::Label::new(Some("No matching items"));
                    empty.add_css_class("empty-state");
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
        self.reveal_selection(sel, self_rc);

        // Media cards live at the bottom of the launcher only
        let apps_active = self.vim.active_module_id.as_deref() == Some("apps");
        self.media_bar
            .set_visible(apps_active && !self.media_players.borrow().is_empty());
        if apps_active {
            self.start_media_polling(self_rc);
        }

        // 5. Statusline hints & transient status/error
        let hints_text = match &self.vim.mode {
            VimMode::Leader => {
                "press key to open · Space / search apps · : command · q/Esc close".to_string()
            }
            VimMode::Filter => {
                if self.vim.view_mode.is_grid() {
                    "type to search / calc · ↑↓←→ / Tab move · : command · Enter open · Esc clear / back"
                        .to_string()
                } else {
                    "type to filter / calc · : command · Enter select · Esc clear / back"
                        .to_string()
                }
            }
            VimMode::ExCommand { .. } => {
                "Enter execute · Tab autocomplete · ↑/↓ / Ctrl-n/p pick · Esc cancel".to_string()
            }
            VimMode::PromptInput { .. } => "Enter submit · Ctrl-u clear · Esc cancel".to_string(),
            VimMode::Confirm { .. } => "y / Enter confirm · n / Esc cancel".to_string(),
            VimMode::ModuleNormal => {
                if let Some(m) = active_mod {
                    m.hints()
                        .into_iter()
                        .map(|(k, v)| format!("{k} {v}"))
                        .collect::<Vec<_>>()
                        .join(" · ")
                } else {
                    String::new()
                }
            }
        };
        let mut hints_text = hints_text;
        if self.media_focus.get().is_some() {
            hints_text = "players: ←/→ choose · Enter/Space play-pause · , prev · . next · [ ] seek · Esc back".to_string();
        } else if apps_active && !self.media_players.borrow().is_empty() {
            hints_text.push_str(" · Ctrl-t players");
        }
        self.hints_label.set_text(&hints_text);

        self.status_label.remove_css_class("status-message");
        self.status_label.remove_css_class("status-error");
        if let Some(msg) = &self.vim.status_message {
            self.status_label.set_text(msg);
            if self.vim.status_is_error {
                self.status_label.add_css_class("status-error");
            } else {
                self.status_label.add_css_class("status-message");
            }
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

    /// Clickable breadcrumb trail: `vim-shell › Module › Sub-view › …`.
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
            None => crumbs.push(("vim-shell".to_string(), None)),
            Some(m) => {
                crumbs.push(("vim-shell".to_string(), Some(Crumb::Root)));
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
                        crumbs.push((part, if back == 0 { None } else { Some(Crumb::Back(back)) }));
                    }
                }
            }
        }

        let last = crumbs.len().saturating_sub(1);
        for (i, (label, action)) in crumbs.into_iter().enumerate() {
            let lbl = gtk4::Label::new(Some(&label));
            lbl.add_css_class(if action.is_some() { "crumb-link" } else { "crumb-current" });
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
            if let Some(id) = self.nav_stack.borrow_mut().pop() {
                self.vim.select_by_id(&id);
            }
        }
        self.render(self_rc);
    }

    /// Category tabs (emoji board): icon chips, with the active category's name and count below.
    fn render_tab_bar(&self, self_rc: &Rc<RefCell<Self>>) {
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
            let title = gtk4::Label::new(Some(&format!(
                "{name} · {} · Tab / Shift-Tab to switch",
                self.vim.filtered_len()
            )));
            title.add_css_class("tab-title");
            self.tab_slot.append(&title);
        }
        self.tab_slot.set_visible(true);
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
            players.sort_by_key(|p| order.iter().position(|id| *id == p.id).unwrap_or(usize::MAX));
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
            KeyInput::Escape | KeyInput::Ctrl('[') | KeyInput::Ctrl('t') | KeyInput::Up | KeyInput::Char('k') => {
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
            KeyInput::Char(']') | KeyInput::Char('=') | KeyInput::Char('+') => cmd(MediaCommand::Seek(5)),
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
            // Snap to the very top when only padding would remain above the item.
            adj.set_value(if top < 24.0 { 0.0 } else { top });
        } else if bottom > adj.value() + adj.page_size() {
            adj.set_value(bottom - adj.page_size());
        }
        true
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
            let done = ov.rendered_sel.get().map_or(true, |s| ov.try_reveal(s)) || frames.get() > 60;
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
            let empty = gtk4::Label::new(Some("No matching commands — press Enter to run"));
            empty.add_css_class("empty-state");
            self.content_box.append(&empty);
            return;
        }

        let selected = self.vim.ex_selected.min(completions.len() - 1);

        for (pos, comp) in completions.iter().enumerate() {
            let is_selected = pos == selected;
            let badge_style = match comp.category.as_str() {
                "Module" => BadgeStyle::Active,
                "Setting" | "Audio" | "Display" | "Network" | "Bluetooth" | "Wallpaper" | "Calc" => {
                    BadgeStyle::Accent
                }
                "Power" => BadgeStyle::Danger,
                "Theme" => BadgeStyle::Warning,
                _ => BadgeStyle::Normal,
            };
            let item = ModuleItem::new(format!("ex:{pos}"), comp.label.clone())
                .with_subtitle(comp.description.clone())
                .with_icon(comp.icon.clone())
                .with_badge(comp.category.clone(), badge_style);

            let row = build_list_row(&item, is_selected);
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
            self.content_box.append(&row);
            self.item_widgets.borrow_mut().push(row.upcast());
        }
    }

    fn render_leader_grid(&self, self_rc: &Rc<RefCell<Self>>) {
        let grid = gtk4::Grid::new();
        grid.set_row_spacing(14);
        grid.set_column_spacing(14);
        grid.set_column_homogeneous(true);
        grid.set_margin_top(10);
        grid.set_margin_bottom(10);
        grid.set_margin_start(6);
        grid.set_margin_end(6);

        let cols = self.config.vim.leader_columns.max(1) as i32;

        for (idx, module) in self.registry.all().iter().enumerate() {
            let card = gtk4::Box::new(gtk4::Orientation::Horizontal, 14);
            card.add_css_class("leader-card");
            if self.last_module.borrow().as_deref() == Some(module.id()) {
                card.add_css_class("selected");
            }
            card.set_hexpand(true);

            let key_lbl = gtk4::Label::new(Some(&module.key().to_string()));
            key_lbl.add_css_class("leader-key");
            key_lbl.set_valign(gtk4::Align::Center);

            let text_col = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
            text_col.set_hexpand(true);
            text_col.set_valign(gtk4::Align::Center);
            let title_lbl =
                gtk4::Label::new(Some(&format!("{}  {}", module.icon(), module.name())));
            title_lbl.add_css_class("leader-title");
            title_lbl.set_xalign(0.0);

            let desc_lbl = gtk4::Label::new(Some(module.description()));
            desc_lbl.add_css_class("leader-desc");
            desc_lbl.set_xalign(0.0);
            desc_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);

            text_col.append(&title_lbl);
            text_col.append(&desc_lbl);

            card.append(&key_lbl);
            card.append(&text_col);

            let click = gtk4::GestureClick::new();
            let mod_id = module.id().to_string();
            let ov = Rc::clone(self_rc);
            click.connect_released(move |_, _, _, _| {
                ov.borrow_mut().open_module(&mod_id, false, &ov);
            });
            card.add_controller(click);

            let col = (idx as i32) % cols;
            let row = (idx as i32) / cols;
            grid.attach(&card, col, row, 1, 1);
        }

        self.content_box.append(&grid);
    }

    fn render_icon_grid(&self, self_rc: &Rc<RefCell<Self>>) {
        let cols = self.vim.grid_columns.max(1);
        let has_calc = self.vim.calc_item.is_some();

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
                let badge_lbl = build_badge(badge, calc.badge_style);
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

        // 2. GNOME-style large app icon grid (every tile is built; scrolling follows the selection)
        let app_offset = usize::from(has_calc);
        let app_total = self.vim.filtered_indices.len();
        if app_total == 0 {
            return;
        }

        let grid = gtk4::Grid::new();
        grid.set_row_spacing(14);
        grid.set_column_spacing(14);
        grid.set_column_homogeneous(true);
        grid.set_row_homogeneous(true);
        grid.set_margin_top(6);
        grid.set_margin_bottom(8);

        for app_idx in 0..app_total {
            let pos = app_idx + app_offset;
            let Some(item) = self.vim.visible_item(pos) else {
                continue;
            };
            let is_selected = pos == self.vim.selected;

            let tile = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
            tile.add_css_class("app-tile");
            if is_selected {
                tile.add_css_class("selected");
            }
            tile.set_hexpand(true);
            tile.set_halign(gtk4::Align::Fill);
            tile.set_valign(gtk4::Align::Fill);

            if !item.subtitle.is_empty() {
                tile.set_tooltip_text(Some(&item.subtitle));
            } else {
                tile.set_tooltip_text(Some(&item.title));
            }

            // Large 56px GTK icon or fallback Nerd Font glyph
            if let Some(icon_name) = &item.icon_name {
                let img = if icon_name.starts_with('/') {
                    gtk4::Image::from_file(icon_name)
                } else {
                    gtk4::Image::from_icon_name(icon_name)
                };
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
            click.connect_released(move |_, _, _, _| {
                let mut borrow = ov.borrow_mut();
                borrow.vim.selected = pos;
                borrow.trigger_module_action(ItemAction::Select, &ov);
            });
            tile.add_controller(click);

            grid.attach(&tile, (app_idx % cols) as i32, (app_idx / cols) as i32, 1, 1);
            self.item_widgets.borrow_mut().push(tile.upcast());
        }

        self.content_box.append(&grid);
    }

    fn render_compact_grid(&self, self_rc: &Rc<RefCell<Self>>) {
        let sectioned = self.vim.filter_query.trim().is_empty();

        for sec in self.vim.grid_sections() {
            let cols = sec.cols.max(1);

            if sectioned {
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

            let grid = gtk4::Grid::new();
            grid.set_row_spacing(6);
            grid.set_column_spacing(6);
            grid.set_column_homogeneous(true);
            grid.set_margin_bottom(8);

            for pos in sec.start..sec.end {
                let Some(item) = self.vim.visible_item(pos) else {
                    continue;
                };
                let tile = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
                tile.add_css_class("emoji-tile");
                if pos == self.vim.selected {
                    tile.add_css_class("selected");
                }
                tile.set_tooltip_text(Some(&item.title));

                let is_text = item.meta.contains_key("text");
                let glyph = gtk4::Label::new(Some(&item.icon));
                glyph.add_css_class(if is_text { "emoji-text" } else { "emoji-glyph" });
                glyph.set_halign(gtk4::Align::Center);
                glyph.set_valign(gtk4::Align::Center);
                if is_text {
                    glyph.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                }
                tile.append(&glyph);

                let click = gtk4::GestureClick::new();
                let ov = Rc::clone(self_rc);
                click.connect_released(move |_, _, _, _| {
                    let mut borrow = ov.borrow_mut();
                    borrow.vim.selected = pos;
                    borrow.trigger_module_action(ItemAction::Select, &ov);
                });
                tile.add_controller(click);

                let i = pos - sec.start;
                grid.attach(&tile, (i % cols) as i32, (i / cols) as i32, 1, 1);
                self.item_widgets.borrow_mut().push(tile.upcast());
            }

            self.content_box.append(&grid);
        }
    }

    fn render_list_view(&self, self_rc: &Rc<RefCell<Self>>) {
        for pos in 0..self.vim.filtered_len() {
            let Some(item) = self.vim.visible_item(pos) else {
                continue;
            };
            let is_selected = pos == self.vim.selected;

            let row = build_list_row(item, is_selected);
            let click = gtk4::GestureClick::new();
            let ov = Rc::clone(self_rc);
            click.connect_released(move |_, _, _, _| {
                let mut borrow = ov.borrow_mut();
                borrow.vim.selected = pos;
                borrow.trigger_module_action(ItemAction::Select, &ov);
            });
            row.add_controller(click);
            self.content_box.append(&row);
            self.item_widgets.borrow_mut().push(row.upcast());
        }
    }

    fn render_thumbnail_grid(&self, self_rc: &Rc<RefCell<Self>>) {
        let cols = self.vim.grid_columns.max(1);
        let header = self.vim.header_len();
        let total = self.vim.filtered_len();

        // Header row: action chips (e.g. wallpaper shuffle / playback mode) above all cards
        if header > 0 {
            let bar = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
            bar.add_css_class("action-bar");
            bar.set_halign(gtk4::Align::Center);
            for pos in 0..header {
                let Some(item) = self.vim.visible_item(pos) else {
                    continue;
                };
                let chip = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
                chip.add_css_class("action-chip");
                if pos == self.vim.selected {
                    chip.add_css_class("selected");
                }
                let icon = gtk4::Label::new(Some(&item.icon));
                icon.add_css_class("action-chip-icon");
                chip.append(&icon);

                let text = gtk4::Box::new(gtk4::Orientation::Vertical, 1);
                text.set_valign(gtk4::Align::Center);
                let title = gtk4::Label::new(Some(&item.title));
                title.add_css_class("item-title");
                title.set_xalign(0.0);
                text.append(&title);
                if !item.subtitle.is_empty() {
                    let sub = gtk4::Label::new(Some(&item.subtitle));
                    sub.add_css_class("item-subtitle");
                    sub.set_xalign(0.0);
                    sub.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                    sub.set_max_width_chars(34);
                    text.append(&sub);
                }
                chip.append(&text);
                if let Some(badge) = &item.badge {
                    let b = build_badge(badge, item.badge_style);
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

        // Decoding full-size wallpapers is slow, so cards appear immediately and
        // their pictures are filled in a few at a time while the main loop is idle.
        let mut pending: VecDeque<(glib::WeakRef<gtk4::Picture>, PathBuf)> = VecDeque::new();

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
                pic.set_size_request(240, 135);
                pic.set_content_fit(gtk4::ContentFit::Cover);
                pic.set_can_shrink(true);
                pending.push_back((pic.downgrade(), preview_path.clone()));
                card.append(&pic);
            } else {
                let placeholder = gtk4::Label::new(Some(&item.icon));
                placeholder.set_size_request(240, 135);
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
                meta_row.append(&build_badge(badge, item.badge_style));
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

        self.content_box.append(&grid);

        if !pending.is_empty() {
            let queue = RefCell::new(pending);
            glib::idle_add_local(move || {
                let mut q = queue.borrow_mut();
                for _ in 0..3 {
                    let Some((weak, path)) = q.pop_front() else {
                        return glib::ControlFlow::Break;
                    };
                    if let Some(pic) = weak.upgrade() {
                        pic.set_filename(Some(&path));
                    }
                }
                if q.is_empty() {
                    glib::ControlFlow::Break
                } else {
                    glib::ControlFlow::Continue
                }
            });
        }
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
            cr.arc(x + r, y + rh - r, r, std::f64::consts::FRAC_PI_2, std::f64::consts::PI);
            cr.arc(x + r, y + r, r, std::f64::consts::PI, 3.0 * std::f64::consts::FRAC_PI_2);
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
        let _ = cr.show_text("Aa  vim-shell");

        // Accent swatches
        let swatches = [4usize, 5, 6, 7, 8, 3, 2];
        let gap = 8.0;
        let size = ((w - 20.0 - gap * (swatches.len() as f64 - 1.0)) / swatches.len() as f64)
            .min(26.0);
        let total = size * swatches.len() as f64 + gap * (swatches.len() as f64 - 1.0);
        let mut x = (w - total) / 2.0;
        for idx in swatches {
            let (r, g, b) = c(idx);
            cr.set_source_rgb(r, g, b);
            cr.arc(x + size / 2.0, h - 26.0, size / 2.0, 0.0, 2.0 * std::f64::consts::PI);
            let _ = cr.fill();
            x += size + gap;
        }
    });
    area
}

/// Width of the centered content column inside the full-screen overlay,
/// clamped so it never overflows smaller monitors.
fn compute_content_width(config: &Config) -> i32 {
    let mut w = config.vim.overlay_width.max(480);

    if let Some(display) = gdk::Display::default() {
        let monitors = display.monitors();
        let mut best_area = 0i64;
        let mut mon_width: Option<i32> = None;
        for i in 0..monitors.n_items() {
            if let Some(obj) = monitors.item(i) {
                if let Ok(mon) = obj.downcast::<gdk::Monitor>() {
                    let geo = mon.geometry();
                    let area = geo.width() as i64 * geo.height() as i64;
                    if area > best_area {
                        best_area = area;
                        mon_width = Some(geo.width());
                    }
                }
            }
        }
        if let Some(mw) = mon_width {
            w = w.min((mw - 80).max(480));
        }
    }

    w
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
fn build_media_card(player: &MediaPlayer, self_rc: &Rc<RefCell<CommandOverlay>>) -> MediaCardWidgets {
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
    for (glyph, action) in [
        ("󰒮", "previous"),
        (play_glyph, "play-pause"),
        ("󰒭", "next"),
    ] {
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

fn build_list_row(item: &ModuleItem, selected: bool) -> gtk4::Box {
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
    row.add_css_class("item-row");
    if selected {
        row.add_css_class("selected");
    }

    // Left icon (GTK themed icon when available, otherwise Nerd Font glyph)
    if let Some(icon_name) = &item.icon_name {
        let img = if icon_name.starts_with('/') {
            gtk4::Image::from_file(icon_name)
        } else {
            gtk4::Image::from_icon_name(icon_name)
        };
        img.set_pixel_size(24);
        row.append(&img);
    } else if !item.icon.is_empty() {
        let icon_lbl = gtk4::Label::new(Some(&item.icon));
        icon_lbl.set_width_chars(2);
        row.append(&icon_lbl);
    }

    // Center title + subtitle + optional progress bar
    let center = gtk4::Box::new(gtk4::Orientation::Vertical, 3);
    center.set_hexpand(true);

    let title_lbl = gtk4::Label::new(Some(&item.title));
    title_lbl.add_css_class("item-title");
    title_lbl.set_xalign(0.0);
    title_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    center.append(&title_lbl);

    if !item.subtitle.is_empty() {
        let sub_lbl = gtk4::Label::new(Some(&item.subtitle));
        sub_lbl.add_css_class("item-subtitle");
        sub_lbl.set_xalign(0.0);
        sub_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        center.append(&sub_lbl);
    }

    if let Some(progress) = item.progress {
        let track = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
        track.add_css_class("item-bar-track");
        track.set_size_request(180, 6);
        track.set_halign(gtk4::Align::Start);

        let fill = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
        fill.add_css_class("item-bar-fill");
        fill.set_size_request((180.0 * progress.clamp(0.0, 1.0)).round() as i32, 6);
        track.append(&fill);
        center.append(&track);
    }

    row.append(&center);

    // Right status badge
    if let Some(badge) = &item.badge {
        let badge_lbl = build_badge(badge, item.badge_style);
        badge_lbl.set_valign(gtk4::Align::Center);
        row.append(&badge_lbl);
    }

    row
}

fn build_badge(text: &str, style: BadgeStyle) -> gtk4::Label {
    let lbl = gtk4::Label::new(Some(text));
    lbl.add_css_class("item-badge");
    match style {
        BadgeStyle::Normal => {}
        BadgeStyle::Active => lbl.add_css_class("active"),
        BadgeStyle::Accent => lbl.add_css_class("accent"),
        BadgeStyle::Warning => lbl.add_css_class("warning"),
        BadgeStyle::Danger => lbl.add_css_class("danger"),
    }
    lbl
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
