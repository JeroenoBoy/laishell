use crate::calc;
use crate::modules::docker::{COMPOSE_ACTIONS, DOCKER_ACTIONS, DOCKER_OTHER};
use crate::modules::{
    BadgeStyle, CommandModule, ItemAction, ModuleItem, ModuleRegistry, ModuleViewMode,
};
use std::cell::RefCell;
use std::sync::Arc;

thread_local! {
    /// Wallpaper names offered by `:wallpaper <name>` / `:p <name>` completion (set by the overlay).
    static WALLPAPER_NAMES: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
}

/// Updates the `(name, pack)` list used to complete `:wallpaper` / `:p` arguments.
pub fn set_wallpaper_names(names: Vec<(String, String)>) {
    WALLPAPER_NAMES.with(|w| *w.borrow_mut() = names);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExReturnMode {
    Leader,
    ModuleNormal,
    Filter,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VimMode {
    /// Root which-key leader screen.
    Leader,
    /// Normal Vim navigation inside an active module.
    ModuleNormal,
    /// `/` fuzzy filtering (and calculator) inside an active module.
    Filter,
    /// `:` Ex-command prompt with live autocompletion.
    ExCommand { return_mode: ExReturnMode },
    /// Inline input prompt (e.g. Wi-Fi password).
    PromptInput {
        prompt: String,
        secret: bool,
        context_id: String,
        buffer: String,
    },
    /// Confirmation guard (e.g. Shutdown / Reboot / Logout).
    Confirm { prompt: String, action_id: String },
    /// EasyMotion-style jump (`m`): every visible item shows a label; typing it selects it.
    Jump {
        /// `(label, item position)`; items nearest the selection get the shortest labels.
        targets: Vec<(String, usize)>,
        /// Label keys typed so far.
        typed: String,
    },
    /// `?`: the overview of every key and `:` command the active module offers.
    Help { return_mode: ExReturnMode },
}

/// Label alphabet for jump mode, home row first.
const JUMP_KEYS: &str = "asdfghjklqwertyuiopzxcvbnm";

/// Normal-mode keys a module shortcut can never take: movement, modes and leaving.
const RESERVED_NORMAL_KEYS: &[char] = &[
    '?', 'j', 'k', 'h', 'l', 'g', 'G', 'm', 'z', 'q', '/', ':', '-', ' ', '0', '1', '2', '3', '4',
    '5', '6', '7', '8', '9',
];

/// EasyMotion-style labels for `n` targets: single keys while they fit, otherwise the last
/// keys of the alphabet become prefixes of two-key labels (no label is a prefix of another).
pub fn jump_labels(n: usize) -> Vec<String> {
    let keys: Vec<char> = JUMP_KEYS.chars().collect();
    let k = keys.len();
    let n = n.min(k * k);
    if n <= k {
        return keys[..n].iter().map(|c| c.to_string()).collect();
    }
    let prefixes = (n - k).div_ceil(k - 1);
    let singles = k - prefixes;
    let mut out: Vec<String> = keys[..singles].iter().map(|c| c.to_string()).collect();
    for p in &keys[singles..] {
        for c in &keys {
            if out.len() == n {
                return out;
            }
            out.push(format!("{p}{c}"));
        }
    }
    out
}

impl VimMode {
    pub fn badge_label(&self) -> &'static str {
        match self {
            Self::Leader => "Leader",
            Self::ModuleNormal => "Normal",
            Self::Filter => "Filter",
            Self::ExCommand { .. } => "Command",
            Self::PromptInput { .. } => "Input",
            Self::Confirm { .. } => "Confirm",
            Self::Jump { .. } => "Jump",
            Self::Help { .. } => "Help",
        }
    }

    pub fn css_class(&self) -> &'static str {
        match self {
            Self::Leader | Self::ModuleNormal | Self::Help { .. } => "mode-normal",
            Self::Filter | Self::Jump { .. } => "mode-filter",
            Self::ExCommand { .. } => "mode-command",
            Self::PromptInput { .. } => "mode-prompt",
            Self::Confirm { .. } => "mode-confirm",
        }
    }
}

/// Abstract key input decoupled from GTK4 so the modal FSM can be unit-tested cleanly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyInput {
    Char(char),
    Ctrl(char),
    Escape,
    Enter,
    Backspace,
    Tab,
    BackTab,
    Up,
    Down,
    Left,
    Right,
}

/// Viewport alignment for Vim `zz` / `zt` / `zb` and `gg` scroll commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollAlign {
    Center,
    Top,
    Bottom,
    /// Scroll all the way to the very top of the scroll area (revealing hero cards and chips
    /// above the first selectable row).
    ViewportTop,
}

#[derive(Debug, Clone, PartialEq)]
pub enum VimEffect {
    None,
    Redraw,
    CloseOverlay,
    OpenModule {
        id: String,
        start_filter: bool,
    },
    ReturnToLeader,
    TriggerAction(ItemAction),
    SubmitPrompt {
        context_id: String,
        input: String,
    },
    ConfirmAction {
        action_id: String,
    },
    ExecuteExCommand(ExCommand),
    /// A key the active module claims (see [`VimState::module_keys`]).
    ModuleKey(char),
    /// `m` in Normal mode: the overlay collects the on-screen items and calls
    /// [`VimState::start_jump`].
    StartJump,
    /// `zz` / `zt` / `zb` in Normal mode: align the selected item inside the scroll viewport.
    ScrollSelected(ScrollAlign),
    /// Scroll the command overview (`?`) by this many steps; `isize::MIN` / `MAX` = top / end.
    ScrollHelp(isize),
}

#[derive(Debug, Clone, PartialEq)]
pub enum ExCommand {
    Quit,
    Reload,
    OpenLeader,
    OpenModule(String),
    SetTheme(String),
    WallpaperQuery(String),
    WallpaperRandom,
    WallpaperToggleMode,
    /// Rapid-fire through random wallpapers for a few seconds.
    WallpaperRapidFire,
    SetVolume(String),
    ToggleMute,
    SetMicVolume(String),
    ToggleMicMute,
    SetAudioSink(String),
    SetAudioSource(String),
    SetBrightness(String),
    SetScale {
        scale: f64,
        monitor: Option<String>,
    },
    SetRotate {
        transform: u8,
        monitor: Option<String>,
    },
    SetVrr(String),
    /// `:mirror off` / `:unmirror`: every mirroring screen gets its own picture again.
    StopMirroring,
    /// `:identify` / `:display identify`: flash display numbers and names on every screen.
    IdentifyDisplays,
    SetDpms {
        state: String,
        monitor: Option<String>,
    },
    SetWifi(bool),
    SetBluetooth(bool),
    Calc(String),
    /// `:run <query>` (or any text that is not a command) opens the app launcher searching.
    RunApp(String),
    /// `:find <query>` opens the file finder with the query prefilled.
    Find(String),
    /// `:fw <query>` opens the window finder with the query prefilled.
    FindWindow(String),
    Power(String),
    /// `:power <power-saver|balanced|performance|cycle>` switches the system power mode.
    SetPowerProfile(String),
    /// A command a module handles itself (`:docker stop web` → `containers`, `"docker stop web"`).
    ModuleCommand {
        module: String,
        args: String,
    },
    Unknown(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandCompletion {
    /// Text inserted into `command_buffer` when selected via Tab (trailing space means expects an argument).
    pub insert_text: String,
    /// Display command syntax shown in the completion list (e.g. `:vol <0-150|+N|-N|mute>`).
    pub label: String,
    /// Human-readable description.
    pub description: String,
    /// Nerd Font glyph.
    pub icon: String,
    /// Category badge (`Module`, `Setting`, `Power`, `Theme`, `Shell`).
    pub category: String,
}

/// A run of grid items laid out with the same column count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridSection {
    pub start: usize,
    pub end: usize,
    pub cols: usize,
}

/// Search data derived from the current item list; rebuilt only when the list itself changes.
#[derive(Debug, Clone, Default)]
struct SearchCache {
    /// Identity of the list this cache was built for (`Arc` pointer).
    source: Option<Arc<Vec<ModuleItem>>>,
    lower: Arc<Vec<String>>,
    rank: Arc<Vec<i32>>,
}

/// Lists at least this long are searched on all CPU cores.
const PARALLEL_MIN: usize = 4_000;

/// Maps `f` over `0..len` in contiguous chunks on scoped threads, preserving order.
fn par_chunks<T: Send>(len: usize, f: impl Fn(std::ops::Range<usize>) -> Vec<T> + Sync) -> Vec<T> {
    let threads = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(8);
    if len < PARALLEL_MIN || threads < 2 {
        return f(0..len);
    }
    let chunk = len.div_ceil(threads);
    std::thread::scope(|s| {
        let handles: Vec<_> = (0..len)
            .step_by(chunk)
            .map(|start| {
                let f = &f;
                s.spawn(move || f(start..(start + chunk).min(len)))
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap_or_default())
            .collect()
    })
}

impl SearchCache {
    fn ensure(&mut self, items: &Arc<Vec<ModuleItem>>) {
        if self.source.as_ref().is_some_and(|s| Arc::ptr_eq(s, items)) {
            return;
        }
        self.lower = Arc::new(par_chunks(items.len(), |r| {
            items[r]
                .iter()
                .map(|it| it.search_text.to_lowercase())
                .collect()
        }));
        self.rank = Arc::new(
            items
                .iter()
                .map(|it| {
                    it.meta
                        .get("rank")
                        .and_then(|r| r.parse::<i32>().ok())
                        .unwrap_or(0)
                })
                .collect(),
        );
        self.source = Some(Arc::clone(items));
    }
}

#[derive(Debug, Clone)]
pub struct VimState {
    pub mode: VimMode,
    pub active_module_id: Option<String>,
    pub view_mode: ModuleViewMode,
    pub grid_columns: usize,
    /// Module opened with the search bar focused: `Esc` leaves it instead of dropping to Normal mode.
    pub auto_filter: bool,
    /// Cap on the number of filtered results kept (large sources such as the file finder).
    pub max_results: Option<usize>,
    /// Extra cap applied only while a search query is active (keeps huge boards responsive).
    pub max_search_results: Option<usize>,
    /// Category tabs `(name, icon)` derived from items' `tab` / `tab_icon` meta (emoji board).
    pub categories: Vec<(String, String)>,
    pub category_idx: usize,
    /// Shared so large sources (file index) can hand over a prebuilt list without copying it.
    pub all_items: Arc<Vec<ModuleItem>>,
    /// Per-item lowercase search text and rank bias, computed once per item list.
    search_cache: SearchCache,
    pub filtered_indices: Vec<usize>,
    /// Live calculator result shown at index 0 in the App Launcher when `filter_query` is math.
    pub calc_item: Option<ModuleItem>,
    pub selected: usize,
    pub filter_query: String,
    pub command_buffer: String,
    pub ex_selected: usize,
    pub count_prefix: Option<usize>,
    pub pending_g: bool,
    pub pending_z: bool,
    pub status_message: Option<String>,
    pub status_is_error: bool,
    /// Single keys the active module claims in Normal mode (its header shortcuts); they win
    /// over the built-in item actions (`t`, `d`, `s`, `r`…) but never over navigation.
    pub module_keys: Vec<char>,
    /// The active list-view module lays its items out in rows (`section` + `cols` meta, see
    /// `CommandModule::shelf_navigation`): `j/k` move by row and `h/l` by item, as in grids.
    pub shelf_nav: bool,
}

impl Default for VimState {
    fn default() -> Self {
        Self {
            mode: VimMode::Leader,
            active_module_id: None,
            view_mode: ModuleViewMode::List,
            grid_columns: 3,
            auto_filter: false,
            max_results: None,
            max_search_results: None,
            categories: Vec::new(),
            category_idx: 0,
            all_items: Arc::new(Vec::new()),
            search_cache: SearchCache::default(),
            filtered_indices: Vec::new(),
            calc_item: None,
            selected: 0,
            filter_query: String::new(),
            command_buffer: String::new(),
            ex_selected: 0,
            count_prefix: None,
            pending_g: false,
            pending_z: false,
            status_message: None,
            status_is_error: false,
            module_keys: Vec::new(),
            shelf_nav: false,
        }
    }
}

impl VimState {
    /// Switches into Ex-command (`:`) mode, returning to `return_mode` on Esc.
    /// `initial` pre-fills the command line (one leading `:` is stripped).
    pub fn enter_ex_mode(&mut self, return_mode: ExReturnMode, initial: &str) {
        self.command_buffer.clear();
        self.command_buffer
            .push_str(initial.strip_prefix(':').unwrap_or(initial));
        self.ex_selected = 0;
        self.mode = VimMode::ExCommand { return_mode };
    }

    pub fn reset_to_leader(&mut self) {
        self.mode = VimMode::Leader;
        self.auto_filter = false;
        self.categories.clear();
        self.category_idx = 0;
        self.active_module_id = None;
        self.shelf_nav = false;
        self.all_items = Arc::new(Vec::new());
        self.search_cache = SearchCache::default();
        self.filtered_indices.clear();
        self.calc_item = None;
        self.selected = 0;
        self.filter_query.clear();
        self.command_buffer.clear();
        self.ex_selected = 0;
        self.count_prefix = None;
        self.pending_g = false;
        self.pending_z = false;
        self.status_message = None;
        self.status_is_error = false;
    }

    pub fn set_items(&mut self, items: Vec<ModuleItem>, view_mode: ModuleViewMode) {
        self.set_shared_items(Arc::new(items), view_mode);
    }

    /// Like [`set_items`](Self::set_items), but reuses a list the module keeps around; search
    /// caches survive as long as the same `Arc` is handed back.
    pub fn set_shared_items(&mut self, items: Arc<Vec<ModuleItem>>, view_mode: ModuleViewMode) {
        let prev_selected_id = self.selected_item().map(|it| it.id.clone());
        self.all_items = items;
        self.search_cache.ensure(&self.all_items);
        self.view_mode = view_mode;
        self.categories.clear();
        for it in self.all_items.iter() {
            if let Some(tab) = it.meta.get("tab") {
                if !self.categories.iter().any(|(n, _)| n == tab) {
                    self.categories.push((
                        tab.clone(),
                        it.meta.get("tab_icon").cloned().unwrap_or_default(),
                    ));
                }
            }
        }
        if self.category_idx >= self.categories.len() {
            self.category_idx = 0;
        }
        self.recompute_filter();

        if let Some(prev_id) = prev_selected_id {
            let total = self.filtered_len();
            for pos in 0..total {
                if let Some(it) = self.visible_item(pos) {
                    if it.id == prev_id {
                        self.selected = pos;
                        return;
                    }
                }
            }
        }
        let total = self.filtered_len();
        if total > 0 {
            self.selected = self.selected.min(total - 1);
        } else {
            self.selected = 0;
        }
    }

    pub fn recompute_filter(&mut self) {
        self.calc_item = if self.active_module_id.as_deref() == Some("apps") {
            calc::evaluate_launcher_expr(&self.filter_query).map(|res| {
                let mut sub = format!("{} · Enter to copy result", res.expression);
                if let Some(hex) = &res.alt_hint {
                    sub = format!("{} ({hex}) · Enter to copy result", res.expression);
                }
                ModuleItem::new("__calc", format!("= {}", res.value_str))
                    .with_subtitle(sub)
                    .with_icon("󰃬")
                    .with_badge("Calc", BadgeStyle::Accent)
                    .with_meta("calc_result", res.value_str)
            })
        } else {
            None
        };

        if self.filter_query.trim().is_empty() {
            // Tabbed modules show one category at a time; searching spans all of them
            self.filtered_indices = match self.categories.get(self.category_idx) {
                Some((tab, _)) => self
                    .all_items
                    .iter()
                    .enumerate()
                    .filter(|(_, it)| it.meta.get("tab") == Some(tab))
                    .map(|(i, _)| i)
                    .collect(),
                None => (0..self.all_items.len()).collect(),
            };
        } else {
            self.search_cache.ensure(&self.all_items);
            let q = self.filter_query.trim().to_lowercase();
            let q_chars: Vec<char> = q.chars().collect();
            let lower = Arc::clone(&self.search_cache.lower);
            let rank = Arc::clone(&self.search_cache.rank);
            let mut scored: Vec<(usize, i32)> = par_chunks(lower.len(), |r| {
                r.filter_map(|idx| {
                    score_lower(&q, &q_chars, &lower[idx]).map(|score| (idx, score + rank[idx]))
                })
                .collect()
            });
            // Boards: when real substring matches exist, drop loose subsequence matches (noise)
            if self.view_mode == ModuleViewMode::CompactGrid {
                let exact: Vec<(usize, i32)> = scored
                    .iter()
                    .copied()
                    .filter(|(idx, _)| lower[*idx].contains(&q))
                    .collect();
                if !exact.is_empty() {
                    scored = exact;
                }
            }
            scored.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            // Mixed boards (emoji / symbols / emoticons): keep each kind together, best matches first
            if self.view_mode == ModuleViewMode::CompactGrid {
                let kind =
                    |idx: usize| match self.all_items[idx].meta.get("cols").map(String::as_str) {
                        Some("12") => 0,
                        Some("14") => 1,
                        _ => 2,
                    };
                scored.sort_by_key(|(idx, _)| kind(*idx));
            }
            self.filtered_indices = scored.into_iter().map(|(i, _)| i).collect();
        }
        if let Some(max) = self.max_results {
            self.filtered_indices.truncate(max);
        }
        if let Some(max) = self.max_search_results {
            if !self.filter_query.trim().is_empty() {
                self.filtered_indices.truncate(max);
            }
        }

        let total = self.filtered_len();
        if total == 0 {
            self.selected = 0;
        } else {
            self.selected = self.selected.min(total - 1);
        }
    }

    pub fn visible_item(&self, pos: usize) -> Option<&ModuleItem> {
        if let Some(calc) = &self.calc_item {
            if pos == 0 {
                return Some(calc);
            }
            let idx = *self.filtered_indices.get(pos - 1)?;
            self.all_items.get(idx)
        } else {
            let idx = *self.filtered_indices.get(pos)?;
            self.all_items.get(idx)
        }
    }

    pub fn selected_item(&self) -> Option<&ModuleItem> {
        self.visible_item(self.selected)
    }

    pub fn filtered_len(&self) -> usize {
        self.filtered_indices.len() + usize::from(self.calc_item.is_some())
    }

    pub fn set_status(&mut self, msg: impl Into<String>, is_error: bool) {
        self.status_message = Some(msg.into());
        self.status_is_error = is_error;
    }

    pub fn clear_status(&mut self) {
        self.status_message = None;
        self.status_is_error = false;
    }

    pub fn handle_key(
        &mut self,
        key: KeyInput,
        registry: &ModuleRegistry,
        theme_names: &[String],
    ) -> VimEffect {
        // Clear transient error/status on next keypress
        self.status_message = None;
        self.status_is_error = false;

        match self.mode.clone() {
            VimMode::Leader => self.handle_leader_key(key, registry),
            VimMode::ModuleNormal => self.handle_module_normal_key(key),
            VimMode::Filter => self.handle_filter_key(key),
            VimMode::ExCommand { return_mode } => {
                self.handle_ex_command_key(key, return_mode, registry, theme_names)
            }
            VimMode::PromptInput {
                prompt,
                secret,
                context_id,
                mut buffer,
            } => match key {
                KeyInput::Escape | KeyInput::Ctrl('[') => {
                    self.mode = VimMode::ModuleNormal;
                    VimEffect::Redraw
                }
                KeyInput::Enter => {
                    self.mode = VimMode::ModuleNormal;
                    VimEffect::SubmitPrompt {
                        context_id,
                        input: buffer,
                    }
                }
                KeyInput::Backspace => {
                    buffer.pop();
                    self.mode = VimMode::PromptInput {
                        prompt,
                        secret,
                        context_id,
                        buffer,
                    };
                    VimEffect::Redraw
                }
                KeyInput::Ctrl('u') => {
                    buffer.clear();
                    self.mode = VimMode::PromptInput {
                        prompt,
                        secret,
                        context_id,
                        buffer,
                    };
                    VimEffect::Redraw
                }
                KeyInput::Char(c) => {
                    buffer.push(c);
                    self.mode = VimMode::PromptInput {
                        prompt,
                        secret,
                        context_id,
                        buffer,
                    };
                    VimEffect::Redraw
                }
                _ => VimEffect::None,
            },
            // y/N: only an explicit `y` confirms; Enter takes the default answer, No.
            VimMode::Confirm { action_id, .. } => match key {
                KeyInput::Char('y') | KeyInput::Char('Y') => {
                    self.mode = VimMode::ModuleNormal;
                    VimEffect::ConfirmAction { action_id }
                }
                KeyInput::Enter
                | KeyInput::Escape
                | KeyInput::Ctrl('[')
                | KeyInput::Char('n')
                | KeyInput::Char('N')
                | KeyInput::Char('q') => {
                    self.mode = VimMode::ModuleNormal;
                    self.set_status("Cancelled", false);
                    VimEffect::Redraw
                }
                _ => VimEffect::None,
            },
            VimMode::Help { return_mode } => self.handle_help_key(key, return_mode),
            VimMode::Jump { targets, mut typed } => match key {
                KeyInput::Backspace if !typed.is_empty() => {
                    typed.pop();
                    self.mode = VimMode::Jump { targets, typed };
                    VimEffect::Redraw
                }
                KeyInput::Char(c) => {
                    typed.push(c);
                    if let Some((_, pos)) = targets.iter().find(|(l, _)| *l == typed) {
                        self.selected = *pos;
                        self.mode = VimMode::ModuleNormal;
                    } else if targets.iter().any(|(l, _)| l.starts_with(&typed)) {
                        self.mode = VimMode::Jump { targets, typed };
                    } else {
                        self.mode = VimMode::ModuleNormal;
                        self.set_status(format!("No jump label `{typed}`"), true);
                    }
                    VimEffect::Redraw
                }
                // Esc, Backspace with nothing typed, or any other key cancels
                _ => {
                    self.mode = VimMode::ModuleNormal;
                    VimEffect::Redraw
                }
            },
        }
    }

    /// Enters jump mode over the item positions currently on screen. Items closest to the
    /// selection get the shortest labels; a single target is selected right away.
    pub fn start_jump(&mut self, mut visible: Vec<usize>) {
        let len = self.filtered_len();
        visible.retain(|&p| p < len);
        visible.sort_unstable();
        visible.dedup();
        let sel = self.selected;
        visible.sort_by_key(|&p| (p.abs_diff(sel), p));
        match visible.len() {
            0 => self.set_status("Nothing to jump to", true),
            1 => self.selected = visible[0],
            n => {
                let targets = jump_labels(n).into_iter().zip(visible).collect();
                self.mode = VimMode::Jump {
                    targets,
                    typed: String::new(),
                };
            }
        }
    }

    fn handle_leader_key(&mut self, key: KeyInput, registry: &ModuleRegistry) -> VimEffect {
        match key {
            KeyInput::Escape | KeyInput::Ctrl('[') | KeyInput::Char('q') => VimEffect::CloseOverlay,
            KeyInput::Char(':') => {
                self.enter_ex_mode(ExReturnMode::Leader, "");
                VimEffect::Redraw
            }
            KeyInput::Char('/') | KeyInput::Char(' ') => VimEffect::OpenModule {
                id: "apps".to_string(),
                start_filter: true,
            },
            KeyInput::Char(ch) => {
                if let Some(shortcut) = registry.shortcut_by_key(ch) {
                    return VimEffect::ExecuteExCommand(parse_ex_command(
                        &shortcut.command,
                        registry,
                    ));
                }
                if let Some(module) = registry.by_key(ch) {
                    VimEffect::OpenModule {
                        id: module.id().to_string(),
                        start_filter: false,
                    }
                } else {
                    self.set_status(format!("No module bound to `{ch}`"), true);
                    VimEffect::Redraw
                }
            }
            _ => VimEffect::None,
        }
    }

    fn handle_module_normal_key(&mut self, key: KeyInput) -> VimEffect {
        // Handle `gg` motion
        if self.pending_g {
            self.pending_g = false;
            if key == KeyInput::Char('g') {
                self.selected = 0;
                self.count_prefix = None;
                return VimEffect::ScrollSelected(ScrollAlign::ViewportTop);
            }
        }

        // Handle `zz` (center), `zt` (top), `zb` (bottom) scroll commands
        if self.pending_z {
            self.pending_z = false;
            match key {
                KeyInput::Char('z') => {
                    self.count_prefix = None;
                    return VimEffect::ScrollSelected(ScrollAlign::Center);
                }
                KeyInput::Char('t') => {
                    self.count_prefix = None;
                    return VimEffect::ScrollSelected(ScrollAlign::Top);
                }
                KeyInput::Char('b') => {
                    self.count_prefix = None;
                    return VimEffect::ScrollSelected(ScrollAlign::Bottom);
                }
                _ => {}
            }
        }

        // Numeric Vim count prefix (`5j`, `12G`)
        if let KeyInput::Char(d @ '0'..='9') = key {
            let digit = (d as u8 - b'0') as usize;
            if digit > 0 || self.count_prefix.is_some() {
                let next = self
                    .count_prefix
                    .unwrap_or(0)
                    .saturating_mul(10)
                    .saturating_add(digit)
                    .min(999);
                self.count_prefix = Some(next);
                return VimEffect::Redraw;
            }
        }

        let count = self.count_prefix.take().unwrap_or(1);

        if let KeyInput::Char(c) = key {
            if self.module_keys.contains(&c) && !RESERVED_NORMAL_KEYS.contains(&c) {
                return VimEffect::ModuleKey(c);
            }
        }

        match key {
            KeyInput::Char('j') | KeyInput::Down | KeyInput::Ctrl('n') => {
                self.move_vertical(count as isize);
                VimEffect::Redraw
            }
            KeyInput::Char('k') | KeyInput::Up | KeyInput::Ctrl('p') => {
                self.move_vertical(-(count as isize));
                VimEffect::Redraw
            }
            KeyInput::Ctrl('d') => {
                let step = if self.grid_nav() { 2 } else { 6 };
                self.move_vertical(step);
                VimEffect::Redraw
            }
            KeyInput::Ctrl('u') => {
                let step = if self.grid_nav() { -2 } else { -6 };
                self.move_vertical(step);
                VimEffect::Redraw
            }
            KeyInput::Char('g') => {
                self.pending_g = true;
                VimEffect::Redraw
            }
            KeyInput::Char('z') => {
                self.pending_z = true;
                VimEffect::Redraw
            }
            KeyInput::Char('G') => {
                let total = self.filtered_len();
                if total > 0 {
                    self.selected = if count > 1 {
                        (count - 1).min(total - 1)
                    } else {
                        total - 1
                    };
                }
                VimEffect::Redraw
            }
            KeyInput::Char('h') | KeyInput::Left => {
                if self.grid_nav() {
                    self.move_selection(-(count as isize));
                    VimEffect::Redraw
                } else {
                    VimEffect::TriggerAction(ItemAction::Decrement)
                }
            }
            KeyInput::Char('l') | KeyInput::Right => {
                if self.grid_nav() {
                    self.move_selection(count as isize);
                    VimEffect::Redraw
                } else {
                    VimEffect::TriggerAction(ItemAction::Increment)
                }
            }
            KeyInput::Tab | KeyInput::BackTab if self.has_tabs() => {
                self.switch_category(key == KeyInput::Tab);
                VimEffect::Redraw
            }
            KeyInput::Enter => VimEffect::TriggerAction(ItemAction::Select),
            KeyInput::Char(' ') | KeyInput::Char('t') => {
                VimEffect::TriggerAction(ItemAction::Toggle)
            }
            KeyInput::Char('m') => VimEffect::StartJump,
            KeyInput::Char('d') => VimEffect::TriggerAction(ItemAction::Delete),
            KeyInput::Char('y') => VimEffect::TriggerAction(ItemAction::Copy),
            KeyInput::Char('s') => VimEffect::TriggerAction(ItemAction::Shell),
            KeyInput::Char('r') => VimEffect::TriggerAction(ItemAction::Refresh),
            KeyInput::Char('K') => VimEffect::TriggerAction(ItemAction::MoveUp),
            KeyInput::Char('J') => VimEffect::TriggerAction(ItemAction::MoveDown),
            KeyInput::Char('/') => {
                self.mode = VimMode::Filter;
                VimEffect::Redraw
            }
            KeyInput::Char(':') => {
                self.enter_ex_mode(ExReturnMode::ModuleNormal, "");
                VimEffect::Redraw
            }
            KeyInput::Char('?') => {
                self.mode = VimMode::Help {
                    return_mode: ExReturnMode::ModuleNormal,
                };
                VimEffect::Redraw
            }
            KeyInput::Backspace | KeyInput::Char('-') => VimEffect::ReturnToLeader,
            KeyInput::Char('q') => VimEffect::CloseOverlay,
            KeyInput::Escape | KeyInput::Ctrl('[') => {
                if !self.filter_query.is_empty() {
                    self.filter_query.clear();
                    self.recompute_filter();
                    VimEffect::Redraw
                } else {
                    VimEffect::ReturnToLeader
                }
            }
            _ => VimEffect::None,
        }
    }

    fn handle_filter_key(&mut self, key: KeyInput) -> VimEffect {
        match key {
            KeyInput::Escape | KeyInput::Ctrl('[') => {
                if self.auto_filter {
                    // Search-first modules (apps, emoji): a single Esc goes to the leader menu
                    VimEffect::ReturnToLeader
                } else if !self.filter_query.is_empty() {
                    self.filter_query.clear();
                    self.recompute_filter();
                    self.selected = 0;
                    VimEffect::Redraw
                } else {
                    self.mode = VimMode::ModuleNormal;
                    VimEffect::Redraw
                }
            }
            // Typing `:` at the start of the filter bar seamlessly enters Ex-command mode (`:b`, `:w`, `:vol 50`, etc.)
            KeyInput::Char(':') if self.filter_query.is_empty() => {
                self.enter_ex_mode(ExReturnMode::Filter, "");
                VimEffect::Redraw
            }
            // `?` on an empty search bar shows the command overview, like `?` in Normal mode
            KeyInput::Char('?') if self.filter_query.is_empty() => {
                self.mode = VimMode::Help {
                    return_mode: ExReturnMode::Filter,
                };
                VimEffect::Redraw
            }
            // Secondary actions without leaving the search bar (file finder: open folder / copy path)
            KeyInput::Ctrl('o') => VimEffect::TriggerAction(ItemAction::Toggle),
            KeyInput::Ctrl('y') => VimEffect::TriggerAction(ItemAction::Increment),
            KeyInput::Ctrl('s') => VimEffect::TriggerAction(ItemAction::Shell),
            KeyInput::Enter => VimEffect::TriggerAction(ItemAction::Select),
            KeyInput::Down => {
                self.move_vertical(1);
                VimEffect::Redraw
            }
            KeyInput::Up => {
                self.move_vertical(-1);
                VimEffect::Redraw
            }
            KeyInput::Tab | KeyInput::BackTab if self.has_tabs() => {
                self.switch_category(key == KeyInput::Tab);
                VimEffect::Redraw
            }
            KeyInput::Right | KeyInput::Ctrl('n') | KeyInput::Tab => {
                self.move_selection(1);
                VimEffect::Redraw
            }
            KeyInput::Left | KeyInput::Ctrl('p') | KeyInput::BackTab => {
                self.move_selection(-1);
                VimEffect::Redraw
            }
            KeyInput::Backspace => {
                self.filter_query.pop();
                self.recompute_filter();
                self.selected = 0;
                VimEffect::Redraw
            }
            KeyInput::Ctrl('u') => {
                self.filter_query.clear();
                self.recompute_filter();
                self.selected = 0;
                VimEffect::Redraw
            }
            KeyInput::Ctrl('w') => {
                let trimmed = self.filter_query.trim_end();
                let new_len = trimmed
                    .rfind(char::is_whitespace)
                    .map(|i| i + 1)
                    .unwrap_or(0);
                self.filter_query.truncate(new_len);
                self.recompute_filter();
                self.selected = 0;
                VimEffect::Redraw
            }
            // Header chip shortcuts without leaving Filter mode (e.g. File Finder Ctrl-a / Ctrl-r)
            KeyInput::Ctrl(c)
                if self.module_keys.contains(&c) && !RESERVED_NORMAL_KEYS.contains(&c) =>
            {
                VimEffect::ModuleKey(c)
            }
            KeyInput::Char(c) => {
                self.filter_query.push(c);
                self.recompute_filter();
                self.selected = 0;
                VimEffect::Redraw
            }
            _ => VimEffect::None,
        }
    }

    /// Keys in the command overview: scroll it, or close it with `Esc` / `q` / `?` / `Enter`.
    fn handle_help_key(&mut self, key: KeyInput, return_mode: ExReturnMode) -> VimEffect {
        match key {
            KeyInput::Char('j') | KeyInput::Down | KeyInput::Ctrl('n') => VimEffect::ScrollHelp(1),
            KeyInput::Char('k') | KeyInput::Up | KeyInput::Ctrl('p') => VimEffect::ScrollHelp(-1),
            KeyInput::Ctrl('d') => VimEffect::ScrollHelp(6),
            KeyInput::Ctrl('u') => VimEffect::ScrollHelp(-6),
            KeyInput::Char('g') => VimEffect::ScrollHelp(isize::MIN),
            KeyInput::Char('G') => VimEffect::ScrollHelp(isize::MAX),
            KeyInput::Escape
            | KeyInput::Ctrl('[')
            | KeyInput::Enter
            | KeyInput::Backspace
            | KeyInput::Char('q')
            | KeyInput::Char('?') => {
                self.restore_ex_return_mode(return_mode);
                VimEffect::Redraw
            }
            _ => VimEffect::None,
        }
    }

    fn restore_ex_return_mode(&mut self, return_mode: ExReturnMode) {
        self.mode = match return_mode {
            ExReturnMode::Leader => VimMode::Leader,
            ExReturnMode::ModuleNormal => VimMode::ModuleNormal,
            ExReturnMode::Filter => VimMode::Filter,
        };
    }

    fn handle_ex_command_key(
        &mut self,
        key: KeyInput,
        return_mode: ExReturnMode,
        registry: &ModuleRegistry,
        theme_names: &[String],
    ) -> VimEffect {
        let completions = ex_command_completions(&self.command_buffer, registry, theme_names);
        if !completions.is_empty() {
            self.ex_selected = self.ex_selected.min(completions.len() - 1);
        } else {
            self.ex_selected = 0;
        }

        match key {
            KeyInput::Escape | KeyInput::Ctrl('[') => {
                self.command_buffer.clear();
                self.ex_selected = 0;
                self.restore_ex_return_mode(return_mode);
                VimEffect::Redraw
            }
            KeyInput::Down | KeyInput::Ctrl('n') => {
                if !completions.is_empty() {
                    self.ex_selected = (self.ex_selected + 1) % completions.len();
                }
                VimEffect::Redraw
            }
            KeyInput::Up | KeyInput::Ctrl('p') => {
                if !completions.is_empty() {
                    self.ex_selected = if self.ex_selected == 0 {
                        completions.len() - 1
                    } else {
                        self.ex_selected - 1
                    };
                }
                VimEffect::Redraw
            }
            KeyInput::Tab => {
                if let Some(comp) = completions.get(self.ex_selected) {
                    if self.command_buffer == comp.insert_text && completions.len() > 1 {
                        self.ex_selected = (self.ex_selected + 1) % completions.len();
                        self.command_buffer = completions[self.ex_selected].insert_text.clone();
                    } else {
                        self.command_buffer = comp.insert_text.clone();
                        self.ex_selected = 0;
                    }
                }
                VimEffect::Redraw
            }
            KeyInput::BackTab => {
                if !completions.is_empty() {
                    self.ex_selected = if self.ex_selected == 0 {
                        completions.len() - 1
                    } else {
                        self.ex_selected - 1
                    };
                    self.command_buffer = completions[self.ex_selected].insert_text.clone();
                }
                VimEffect::Redraw
            }
            KeyInput::Enter => {
                let mut cmd = parse_ex_command(&self.command_buffer, registry);
                // A highlight the user moved to (Down/Up) wins over the typed prefix
                if self.ex_selected > 0 {
                    if let Some(comp) = completions.get(self.ex_selected) {
                        if !comp.insert_text.ends_with(' ') {
                            cmd = parse_ex_command(&comp.insert_text, registry);
                        }
                    }
                }
                // If user typed a partial prefix (e.g. `:blu` or empty + arrow-selected a completion),
                // fill or execute the highlighted completion!
                if matches!(cmd, ExCommand::Unknown(_)) {
                    if let Some(comp) = completions.get(self.ex_selected) {
                        if comp.insert_text.ends_with(' ') {
                            // Needs an argument (e.g. `:vol `) — complete into buffer and let user type value
                            self.command_buffer = comp.insert_text.clone();
                            self.ex_selected = 0;
                            return VimEffect::Redraw;
                        } else {
                            cmd = parse_ex_command(&comp.insert_text, registry);
                        }
                    }
                }
                self.command_buffer.clear();
                self.ex_selected = 0;
                self.restore_ex_return_mode(return_mode);
                VimEffect::ExecuteExCommand(cmd)
            }
            KeyInput::Backspace => {
                if self.command_buffer.pop().is_none() {
                    self.ex_selected = 0;
                    self.restore_ex_return_mode(return_mode);
                } else {
                    self.ex_selected = 0;
                }
                VimEffect::Redraw
            }
            KeyInput::Ctrl('u') => {
                self.command_buffer.clear();
                self.ex_selected = 0;
                VimEffect::Redraw
            }
            KeyInput::Char(c) => {
                self.command_buffer.push(c);
                self.ex_selected = 0;
                VimEffect::Redraw
            }
            _ => VimEffect::None,
        }
    }

    /// Moves the selection to the item with this id (no-op when it is not visible).
    pub fn select_by_id(&mut self, id: &str) -> bool {
        for pos in 0..self.filtered_len() {
            if self.visible_item(pos).is_some_and(|it| it.id == id) {
                self.selected = pos;
                return true;
            }
        }
        // In a tabbed list the item may sit in another tab (coming back from a detail page
        // resets the tabs): switch to its tab and look again.
        let tab = self
            .all_items
            .iter()
            .find(|it| it.id == id)
            .and_then(|it| it.meta.get("tab").cloned());
        if let Some(idx) = tab.and_then(|t| self.categories.iter().position(|(n, _)| *n == t)) {
            if idx != self.category_idx {
                self.category_idx = idx;
                self.recompute_filter();
                return self.select_by_id(id);
            }
        }
        false
    }

    /// True when category tabs are active (tabbed module and no search query).
    pub fn has_tabs(&self) -> bool {
        !self.categories.is_empty() && self.filter_query.trim().is_empty()
    }

    /// Switches to the next/previous category tab (wrapping) and resets the selection.
    pub fn switch_category(&mut self, forward: bool) {
        let n = self.categories.len();
        if n == 0 {
            return;
        }
        self.category_idx = if forward {
            (self.category_idx + 1) % n
        } else {
            (self.category_idx + n - 1) % n
        };
        self.selected = 0;
        self.recompute_filter();
    }

    /// Number of leading selectable items rendered as a header row above the grid
    /// (the calculator banner, or wallpaper action chips flagged with `bar` meta).
    pub fn header_len(&self) -> usize {
        if self.calc_item.is_some() {
            return 1;
        }
        let mut n = 0;
        while self
            .visible_item(n)
            .is_some_and(|it| it.meta.contains_key("bar"))
        {
            n += 1;
        }
        n
    }

    /// Contiguous blocks of the grid body (after the header), each with its own column count.
    /// Emoji sections come from `section` / `cols` item meta while no search query is active.
    pub fn grid_sections(&self) -> Vec<GridSection> {
        let header = self.header_len();
        let len = self.filtered_len();
        let default_cols = self.grid_columns.max(1);
        if header >= len {
            return Vec::new();
        }
        let sectioned = self.view_mode == ModuleViewMode::CompactGrid || self.shelf_nav;
        let named = self.filter_query.trim().is_empty();
        if !sectioned {
            return vec![GridSection {
                start: header,
                end: len,
                cols: default_cols,
            }];
        }
        let mut out: Vec<GridSection> = Vec::new();
        let mut current: Option<(String, usize, usize)> = None;
        for pos in header..len {
            let (name, cols) = self
                .visible_item(pos)
                .map(|it| {
                    (
                        if named {
                            it.meta.get("section").cloned().unwrap_or_default()
                        } else {
                            String::new()
                        },
                        it.meta
                            .get("cols")
                            .and_then(|c| c.parse::<usize>().ok())
                            .unwrap_or(default_cols),
                    )
                })
                .unwrap_or_default();
            match &current {
                Some((n, _, c)) if *n == name && *c == cols.max(1) => {}
                _ => {
                    if let Some((_, start, cols)) = current.take() {
                        out.push(GridSection {
                            start,
                            end: pos,
                            cols,
                        });
                    }
                    current = Some((name, pos, cols.max(1)));
                }
            }
        }
        if let Some((_, start, cols)) = current {
            out.push(GridSection {
                start,
                end: len,
                cols,
            });
        }
        out
    }

    /// Moves one grid row up or down, hopping across header and section boundaries.
    fn step_vertical(&mut self, down: bool) {
        let header = self.header_len();
        let sections = self.grid_sections();
        let len = self.filtered_len();
        if len == 0 {
            self.selected = 0;
            return;
        }
        let sel = self.selected.min(len - 1);

        if sel < header {
            if down {
                if let Some(first) = sections.first() {
                    let col = sel.min(first.cols - 1);
                    self.selected = (first.start + col).min(first.end - 1);
                }
            }
            return;
        }

        let Some(idx) = sections.iter().position(|s| sel >= s.start && sel < s.end) else {
            return;
        };
        let sec = sections[idx];
        let rel = sel - sec.start;
        let (row, col) = (rel / sec.cols, rel % sec.cols);
        let sec_len = sec.end - sec.start;

        if down {
            if (row + 1) * sec.cols < sec_len {
                self.selected = sec.start + ((row + 1) * sec.cols + col).min(sec_len - 1);
            } else if let Some(next) = sections.get(idx + 1) {
                self.selected = next.start + col.min(next.cols - 1).min(next.end - next.start - 1);
            }
        } else if row > 0 {
            self.selected = sec.start + (row - 1) * sec.cols + col;
        } else if idx > 0 {
            let prev = sections[idx - 1];
            let prev_len = prev.end - prev.start;
            let last_row = (prev_len - 1) / prev.cols;
            self.selected = prev.start + (last_row * prev.cols + col).min(prev_len - 1);
        } else if header > 0 {
            self.selected = col.min(header - 1);
        }
    }

    /// Rows and columns: a grid view, or a list view laid out as tile rows (`shelf_nav`).
    fn grid_nav(&self) -> bool {
        self.view_mode.is_grid() || self.shelf_nav
    }

    fn move_vertical(&mut self, rows: isize) {
        if !self.grid_nav() {
            self.move_selection(rows);
            return;
        }
        for _ in 0..rows.unsigned_abs() {
            self.step_vertical(rows > 0);
        }
    }

    fn move_selection(&mut self, delta: isize) {
        let len = self.filtered_len();
        if len == 0 {
            self.selected = 0;
            return;
        }
        let current = self.selected as isize;
        let next = (current + delta).clamp(0, (len - 1) as isize);
        self.selected = next as usize;
    }
}

fn parse_bool_toggle(arg: &str) -> Option<bool> {
    match arg.trim().to_lowercase().as_str() {
        "on" | "1" | "true" | "enable" | "up" => Some(true),
        "off" | "0" | "false" | "disable" | "down" => Some(false),
        _ => None,
    }
}

pub fn parse_ex_command(raw: &str, registry: &ModuleRegistry) -> ExCommand {
    let trimmed = raw.trim().trim_start_matches(':').trim();
    if trimmed.is_empty() {
        return ExCommand::Unknown(String::new());
    }

    // `:= 2 + 2` shorthand for calculator
    if let Some(expr) = trimmed.strip_prefix('=') {
        return ExCommand::Calc(expr.trim().to_string());
    }

    let mut parts = trimmed.splitn(2, char::is_whitespace);
    let verb = parts.next().unwrap_or("").to_lowercase();
    let arg = parts.next().map(str::trim).unwrap_or("");

    match verb.as_str() {
        "q" | "quit" | "close" => ExCommand::Quit,
        "reload" => ExCommand::Reload,
        "source" if arg.is_empty() => ExCommand::Reload,
        "leader" | "menu" | "hub" => ExCommand::OpenLeader,
        "open" | "o" if !arg.is_empty() => match registry.by_id(arg) {
            Some(module) => ExCommand::OpenModule(module.id().to_string()),
            None if matches!(arg, "leader" | "menu" | "hub") => ExCommand::OpenLeader,
            None => ExCommand::Unknown(trimmed.to_string()),
        },
        "dnd" => ExCommand::ModuleCommand {
            module: "notifications".to_string(),
            args: format!("dnd {arg}").trim().to_string(),
        },
        "notify" | "notifications" | "notif" if !arg.is_empty() => ExCommand::ModuleCommand {
            module: "notifications".to_string(),
            args: arg.to_string(),
        },
        "gh" | "github" if !arg.is_empty() => ExCommand::ModuleCommand {
            module: "github".to_string(),
            args: arg.to_string(),
        },
        "kill" | "pkill" | "ps" if !arg.is_empty() => ExCommand::ModuleCommand {
            module: "processes".to_string(),
            args: format!("{verb} {arg}"),
        },
        "lock" | "sleep" | "suspend" | "hibernate" | "logout" | "reboot" | "restart"
        | "shutdown" | "poweroff" => ExCommand::Power(verb),
        "power" | "power-mode" | "powermode" if !arg.is_empty() => {
            ExCommand::SetPowerProfile(arg.to_string())
        }
        "mute" => ExCommand::ToggleMute,
        "mic-mute" | "micmute" => ExCommand::ToggleMicMute,
        "vol" | "volume" if !arg.is_empty() => ExCommand::SetVolume(arg.to_string()),
        "mic" if !arg.is_empty() => {
            if arg.eq_ignore_ascii_case("mute") || arg.eq_ignore_ascii_case("toggle") {
                ExCommand::ToggleMicMute
            } else {
                ExCommand::SetMicVolume(arg.to_string())
            }
        }
        "sink" | "output" if !arg.is_empty() => ExCommand::SetAudioSink(arg.to_string()),
        "source" | "input" if !arg.is_empty() => ExCommand::SetAudioSource(arg.to_string()),
        "bright" | "brightness" | "bl" if !arg.is_empty() => {
            ExCommand::SetBrightness(arg.to_string())
        }
        "scale" if !arg.is_empty() => {
            let mut sp = arg.split_whitespace();
            let val = sp.next().unwrap_or("").trim_end_matches('x').parse::<f64>();
            let monitor = sp.next().map(String::from);
            match val {
                Ok(scale) => ExCommand::SetScale { scale, monitor },
                Err(_) => ExCommand::Unknown(trimmed.to_string()),
            }
        }
        "rotate" | "rot" | "transform" if !arg.is_empty() => {
            let mut sp = arg.split_whitespace();
            let deg = sp.next().unwrap_or("").trim_end_matches('°');
            let transform = match deg {
                "0" => Some(0),
                "90" => Some(1),
                "180" => Some(2),
                "270" => Some(3),
                _ => deg.parse::<u8>().ok().filter(|&v| v < 8),
            };
            let monitor = sp.next().map(String::from);
            match transform {
                Some(t) => ExCommand::SetRotate {
                    transform: t,
                    monitor,
                },
                None => ExCommand::Unknown(trimmed.to_string()),
            }
        }
        "vrr" if !arg.is_empty() => ExCommand::SetVrr(arg.to_string()),
        "unmirror" | "nomirror" => ExCommand::StopMirroring,
        "mirror"
            if matches!(
                arg.to_lowercase().as_str(),
                "off" | "stop" | "none" | "no" | "0"
            ) =>
        {
            ExCommand::StopMirroring
        }
        "identify" | "identify-displays" | "identify-screens" => ExCommand::IdentifyDisplays,
        "display" | "disp" | "monitors" | "screen" if arg.eq_ignore_ascii_case("identify") => {
            ExCommand::IdentifyDisplays
        }
        "dpms" if !arg.is_empty() => {
            let mut sp = arg.split_whitespace();
            let state = sp.next().unwrap_or("").to_string();
            let monitor = sp.next().map(String::from);
            ExCommand::SetDpms { state, monitor }
        }
        "wifi" | "w" if !arg.is_empty() => match parse_bool_toggle(arg) {
            Some(on) => ExCommand::SetWifi(on),
            None => ExCommand::Unknown(trimmed.to_string()),
        },
        "bt" | "bluetooth" | "b" if !arg.is_empty() => match parse_bool_toggle(arg) {
            Some(on) => ExCommand::SetBluetooth(on),
            None => ExCommand::ModuleCommand {
                module: "bluetooth".to_string(),
                args: arg.to_string(),
            },
        },
        "theme" if !arg.is_empty() => ExCommand::SetTheme(arg.to_string()),
        "wh" | "wallhaven" => ExCommand::ModuleCommand {
            module: "wallpaper".to_string(),
            args: format!("search {arg}"),
        },
        "weather" => ExCommand::ModuleCommand {
            module: "wallpaper".to_string(),
            args: format!("weather {arg}").trim().to_string(),
        },
        "wall" | "wallpaper" | "wp" | "p"
            if arg.to_lowercase().starts_with("search")
                || arg.to_lowercase() == "weather"
                || arg.to_lowercase().starts_with("weather ") =>
        {
            ExCommand::ModuleCommand {
                module: "wallpaper".to_string(),
                args: arg.to_string(),
            }
        }
        "wall" | "wallpaper" | "wp" | "p" if !arg.is_empty() => match arg.to_lowercase().as_str() {
            "random" | "shuffle" => ExCommand::WallpaperRandom,
            "toggle" | "animate" | "mode" => ExCommand::WallpaperToggleMode,
            "rapid" | "rapidfire" | "rapid-fire" | "fire" => ExCommand::WallpaperRapidFire,
            _ => ExCommand::WallpaperQuery(arg.to_string()),
        },
        "calc" | "eval" if !arg.is_empty() => ExCommand::Calc(arg.to_string()),
        "find" | "files" | "locate" if !arg.is_empty() => ExCommand::Find(arg.to_string()),
        v if docker_tool(v).is_some() && !arg.is_empty() => ExCommand::ModuleCommand {
            module: "containers".to_string(),
            args: format!("{} {arg}", docker_tool(v).unwrap_or("docker")),
        },
        "timer" | "countdown" if !arg.is_empty() => ExCommand::ModuleCommand {
            module: "clock".to_string(),
            args: format!("timer {arg}"),
        },
        "sw" | "stopwatch" if !arg.is_empty() => ExCommand::ModuleCommand {
            module: "clock".to_string(),
            args: format!("stopwatch {arg}"),
        },
        "nix" | "ns" | "nixpkgs" | "nixos" if !arg.is_empty() => ExCommand::ModuleCommand {
            module: "nix".to_string(),
            args: arg.to_string(),
        },
        "screenshot" | "shot" | "snip" | "ss" | "print" if !arg.is_empty() => {
            ExCommand::ModuleCommand {
                module: "screenshot".to_string(),
                args: arg.to_string(),
            }
        }
        "hyprland" | "hypr" | "profile" if !arg.is_empty() => ExCommand::ModuleCommand {
            module: "hyprland".to_string(),
            args: arg.to_string(),
        },
        "movews" | "wsmove" | "mvws" => ExCommand::ModuleCommand {
            module: "windows".to_string(),
            args: format!("move {arg}").trim().to_string(),
        },
        "fw" | "windows" | "window" | "win" if !arg.is_empty() => {
            ExCommand::FindWindow(arg.to_string())
        }
        "run" | "launch" | "app" | "apps" | "a" if !arg.is_empty() => {
            ExCommand::RunApp(arg.to_string())
        }
        _ => {
            if let Some(module) = registry.by_id(&verb) {
                ExCommand::OpenModule(module.id().to_string())
            } else if verb.chars().count() == 1 && arg.is_empty() {
                // Single-letter module key shortcuts (`:b`, `:w`, `:d`, `:p`, `:s`, `:t`, `:x`, `:a`, custom keys)
                let ch = verb.chars().next().unwrap();
                if let Some(module) = registry.by_key(ch) {
                    ExCommand::OpenModule(module.id().to_string())
                } else {
                    ExCommand::Unknown(trimmed.to_string())
                }
            } else {
                ExCommand::Unknown(trimmed.to_string())
            }
        }
    }
}

/// `:` commands that set a value or act on a module: `(insert, label, description, icon)`.
/// The insert text ends in a space when the command takes an argument.
const SETTING_COMMANDS: &[(&str, &str, &str, &str)] = &[
    (
        "run ",
        ":run <app name>",
        "Open the app launcher already searching (or just type the app name)",
        "󰀻",
    ),
    (
        "calc ",
        ":calc <expression>",
        "Evaluate math, show the result live and copy it",
        "󰃬",
    ),
    (
        "vol ",
        ":vol <0-150 | +N | -N | mute>",
        "Set output volume or adjust by ±N%",
        "󰕾",
    ),
    ("mute", ":mute", "Toggle default audio output mute", "󰖁"),
    (
        "mic ",
        ":mic <0-150 | +N | -N | mute>",
        "Set microphone input level or mute",
        "󰍬",
    ),
    (
        "sink ",
        ":sink <id | name>",
        "Switch default audio output device or port",
        "󰋋",
    ),
    (
        "source ",
        ":source <id | name>",
        "Switch default audio input device or mic port",
        "󰍬",
    ),
    (
        "bright ",
        ":bright <1-100 | +N | -N>",
        "Set screen brightness or adjust by ±N%",
        "󰃠",
    ),
    (
        "scale ",
        ":scale <factor> [monitor]",
        "Set Hyprland monitor HiDPI scale (e.g. 1.5)",
        "󰍉",
    ),
    (
        "rotate ",
        ":rotate <0|90|180|270> [mon]",
        "Rotate focused or named display",
        "󰑵",
    ),
    (
        "vrr ",
        ":vrr <off | on | fullscreen>",
        "Set Hyprland Adaptive Sync (VRR) mode",
        "󰾪",
    ),
    (
        "mirror off",
        ":mirror off  (:unmirror)",
        "Stop mirroring: every screen shows its own picture again",
        "󰍹",
    ),
    (
        "identify",
        ":identify  (:display identify)",
        "Flash display numbers and connector names on every screen",
        "󰋼",
    ),
    (
        "dpms ",
        ":dpms <on | off> [monitor]",
        "Turn display panel power on or off",
        "󰐥",
    ),
    (
        "wifi ",
        ":wifi <on | off>",
        "Enable or disable Wi-Fi radio",
        "󰖩",
    ),
    (
        "bt ",
        ":bt <on | off>",
        "Power Bluetooth adapter on or off",
        "󰂯",
    ),
    (
        "theme ",
        ":theme <name>",
        "Switch live color theme immediately",
        "󰏘",
    ),
    (
        "wall ",
        ":wall <random | toggle | name>",
        "Set wallpaper, randomize, or toggle animation mode",
        "󰸉",
    ),
    (
        "timer ",
        ":timer <5m | 1h30m | 10:00> [name]",
        "Start a countdown timer (rings with a notification)",
        "󰔛",
    ),
    (
        "sw ",
        ":sw <start | stop | lap | reset>  (:stopwatch)",
        "Control the stopwatch",
        "󱎫",
    ),
    (
        "nix ",
        ":nix <query>  (:ns)",
        "Search nixpkgs packages, NixOS options and flakes",
        "󱄅",
    ),
    (
        "wh ",
        ":wh <query>  (:wall search)",
        "Search wallhaven.cc for new wallpapers",
        "󰍉",
    ),
    (
        "open ",
        ":open <module>",
        "Open a module (handy for shortcuts and hotkeys)",
        "󰏌",
    ),
    (
        "movews ",
        ":movews <monitor|next|prev> [workspace]",
        "Move a workspace (the focused one by default) to another monitor",
        "󰍺",
    ),
    (
        "dnd",
        ":dnd [on|off]",
        "Toggle do not disturb (notification pop-ups)",
        "󰂛",
    ),
    (
        "notify ",
        ":notify <clear|dnd>",
        "Clear the notification center or toggle do not disturb",
        "󰂚",
    ),
    (
        "kill ",
        ":kill <name|pid>  (:pkill)",
        "Terminate processes by name or PID (asks first)",
        "󰅙",
    ),
    (
        "gh ",
        ":gh <refresh|repo owner/name|#123>",
        "GitHub pull requests and issues",
        "󰊤",
    ),
    (
        "docker ",
        ":docker <start|stop|restart|logs|rm|…> <container>  (:c)",
        "Quick container actions, with container names completed",
        "󰆧",
    ),
    (
        "compose ",
        ":compose <up|down|stop|restart|logs|…> <project>",
        "Quick docker compose project actions",
        "󰡨",
    ),
];

/// Power and shell `:` commands: `(insert, label, description, icon, category)`.
const SHELL_COMMANDS: &[(&str, &str, &str, &str, &str)] = &[
    (
        "power ",
        ":power <power-saver | balanced | performance | cycle>",
        "Switch system power mode",
        "󰾅",
        "Power",
    ),
    ("lock", ":lock", "Lock the screen now", "󰌾", "Power"),
    ("sleep", ":sleep", "Suspend system to RAM", "󰤄", "Power"),
    (
        "hibernate",
        ":hibernate",
        "Hibernate system to disk",
        "󰒲",
        "Power",
    ),
    ("logout", ":logout", "Exit Hyprland session", "󰍃", "Power"),
    ("reboot", ":reboot", "Restart the computer", "󰜉", "Power"),
    (
        "shutdown",
        ":shutdown",
        "Power off the computer",
        "󰐥",
        "Power",
    ),
    (
        "reload",
        ":reload",
        "Reload config.yaml, bar & theme",
        "󰑓",
        "Shell",
    ),
    ("quit", ":quit  (:q)", "Close the overlay", "󰅖", "Shell"),
];

/// The module a [`SETTING_COMMANDS`] / [`SHELL_COMMANDS`] entry belongs to, by its insert text
/// (`None` = shell-wide, like `:calc` or `:quit`).
fn command_module(insert: &str) -> Option<&'static str> {
    Some(match insert.trim_end() {
        "run" => "apps",
        "vol" | "mute" | "mic" | "sink" | "source" => "audio",
        "bright" | "scale" | "rotate" | "vrr" | "mirror off" | "identify" | "dpms" => "display",
        "wifi" => "wifi",
        "bt" => "bluetooth",
        "theme" => "theme",
        "wall" | "wh" => "wallpaper",
        "timer" | "sw" => "clock",
        "nix" => "nix",
        "dnd" | "notify" => "notifications",
        "movews" => "windows",
        "kill" => "processes",
        "gh" => "github",
        "docker" | "compose" => "containers",
        "power" | "lock" | "sleep" | "hibernate" | "logout" | "reboot" | "shutdown" => "power",
        _ => return None,
    })
}

/// A `:` command as listed in a module's command overview (`?`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandDoc {
    /// Syntax, e.g. `:vol <0-150 | +N | -N | mute>`.
    pub label: String,
    pub description: String,
}

/// Every `:` command a module offers: opening it (with its key and aliases), the commands
/// routed to it (`:vol`, `:mute`… for `audio`) and, for Containers, each `:docker` action.
pub fn module_commands(module: &dyn CommandModule, registry: &ModuleRegistry) -> Vec<CommandDoc> {
    let id = module.id();
    let mut names: Vec<String> = Vec::new();
    if let Some(k) = registry.key_of(module) {
        names.push(format!(":{k}"));
    }
    names.extend(module.aliases().iter().map(|a| format!(":{a}")));
    let mut label = format!(":{id}");
    if !names.is_empty() {
        label.push_str(&format!("  ({})", names.join(" ")));
    }
    let mut out = vec![CommandDoc {
        label,
        description: format!("Open {}", module.name()),
    }];

    let routed = SETTING_COMMANDS
        .iter()
        .map(|&(insert, label, desc, _)| (insert, label, desc))
        .chain(
            SHELL_COMMANDS
                .iter()
                .map(|&(insert, label, desc, _, _)| (insert, label, desc)),
        )
        .filter(|(insert, _, _)| command_module(insert) == Some(id));
    out.extend(routed.map(|(_, label, desc)| CommandDoc {
        label: label.to_string(),
        description: desc.to_string(),
    }));
    match id {
        "files" => out.push(CommandDoc {
            label: ":find <query>".to_string(),
            description: "Open the file finder already searching".to_string(),
        }),
        "windows" => out.push(CommandDoc {
            label: ":fw <query>".to_string(),
            description: "Open the window finder already searching".to_string(),
        }),
        "containers" => {
            for (tool, actions) in [
                ("docker", DOCKER_ACTIONS),
                ("docker", DOCKER_OTHER),
                ("compose", COMPOSE_ACTIONS),
            ] {
                out.extend(actions.iter().map(|(action, desc)| CommandDoc {
                    label: format!(":{tool} {action}"),
                    description: desc.to_string(),
                }));
            }
        }
        _ => {}
    }
    out
}

/// Returns live autocompletion suggestions for `:` Ex-command mode (both commands and arguments).
pub fn ex_command_completions(
    buffer: &str,
    registry: &ModuleRegistry,
    theme_names: &[String],
) -> Vec<CommandCompletion> {
    let trimmed = buffer.trim_start();
    let lower = trimmed.to_lowercase();

    // `:= 2+2` shorthand and `:calc <expr>` show the live result as the only completion
    if let Some(query) = lower.strip_prefix("find ") {
        return vec![find_completion(query.trim())];
    }
    if let Some(query) = lower.strip_prefix("fw ") {
        return vec![find_window_completion(query.trim())];
    }
    if let Some(expr) = lower.strip_prefix('=') {
        return vec![calc_completion(expr.trim())];
    }
    // Argument completions when a space has been typed after the verb
    if let Some((verb_raw, rest_raw)) = lower.split_once(char::is_whitespace) {
        let arg_prefix = rest_raw.trim_start();
        if matches!(verb_raw, "run" | "launch" | "app" | "apps" | "a") {
            return vec![run_completion(
                trimmed
                    .split_once(char::is_whitespace)
                    .map_or("", |(_, q)| q.trim()),
            )];
        }
        if matches!(verb_raw, "calc" | "eval") {
            return vec![calc_completion(arg_prefix.trim())];
        }
        if let Some(tool) = docker_tool(verb_raw) {
            return docker_completions(verb_raw, tool, arg_prefix);
        }
        return complete_arguments(verb_raw, arg_prefix, theme_names);
    }

    let mut all: Vec<CommandCompletion> = Vec::new();

    // 1. All registered modules (built-in + user custom_modules) with single-key shortcut hint
    for m in registry.all() {
        all.push(CommandCompletion {
            insert_text: m.id().to_string(),
            label: match registry.key_of(m.as_ref()) {
                Some(k) => format!(":{}  (:{k})", m.id()),
                None => format!(":{}", m.id()),
            },
            description: m.description().to_string(),
            icon: m.icon().to_string(),
            category: "Module".to_string(),
        });
    }

    all.push(CommandCompletion {
        insert_text: "leader".to_string(),
        label: ":leader  (:menu)".to_string(),
        description: "Open the Vim Leader command hub".to_string(),
        icon: "".to_string(),
        category: "Module".to_string(),
    });

    // 2. Direct value-setting commands

    for &(insert, label, desc, icon) in SETTING_COMMANDS {
        all.push(CommandCompletion {
            insert_text: insert.to_string(),
            label: label.to_string(),
            description: desc.to_string(),
            icon: icon.to_string(),
            category: "Setting".to_string(),
        });
    }

    // 3. Power & Shell commands

    for &(insert, label, desc, icon, cat) in SHELL_COMMANDS {
        all.push(CommandCompletion {
            insert_text: insert.to_string(),
            label: label.to_string(),
            description: desc.to_string(),
            icon: icon.to_string(),
            category: cat.to_string(),
        });
    }

    if lower.is_empty() {
        return all;
    }

    // Rank: exact single-letter module key match > prefix match > fuzzy match
    let mut scored: Vec<(i32, usize, CommandCompletion)> = all
        .into_iter()
        .enumerate()
        .filter_map(|(idx, c)| {
            let cmd_name = c.insert_text.trim().to_lowercase();
            // Check exact single-letter key shortcut for modules (e.g. `:b` -> bluetooth, `:n` -> wifi)
            if lower.chars().count() == 1 {
                let ch = lower.chars().next().unwrap();
                if c.category == "Module"
                    && registry
                        .by_key(ch)
                        .map(|m| m.id() == cmd_name)
                        .unwrap_or(false)
                {
                    return Some((500, idx, c));
                }
                if ch == 'q' && cmd_name == "quit" {
                    return Some((500, idx, c));
                }
            }
            if cmd_name == lower {
                return Some((400, idx, c));
            }
            if cmd_name.starts_with(&lower) {
                return Some((300 - (cmd_name.len() as i32), idx, c));
            }
            let hay = format!("{} {} {}", c.label, c.description, c.category);
            fuzzy_score(&lower, &hay).map(|s| (s, idx, c))
        })
        .collect();

    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    // Anything that isn't clearly a command can be an app name: offer to search the launcher.
    // It goes first when no command name matches the typed text, so `:firefox` + Enter just works.
    let strong_match = scored.first().is_some_and(|(s, _, _)| *s >= 250);
    let mut out: Vec<CommandCompletion> = scored.into_iter().map(|(_, _, c)| c).collect();
    if !lower.is_empty() {
        let app = run_completion(trimmed.trim());
        if strong_match {
            out.push(app);
        } else {
            out.insert(0, app);
        }
    }
    out
}

/// Completion entry for `:run <query>` (open the app launcher already searching).
fn run_completion(query: &str) -> CommandCompletion {
    CommandCompletion {
        insert_text: if query.is_empty() {
            "run ".to_string()
        } else {
            format!("run {query}")
        },
        label: if query.is_empty() {
            ":run <app name>".to_string()
        } else {
            format!("Search apps for “{query}”")
        },
        description: "Open the app launcher with this search".to_string(),
        icon: "󰀻".to_string(),
        category: "Apps".to_string(),
    }
}

/// Completion entry for `:find <query>`.
fn find_completion(query: &str) -> CommandCompletion {
    CommandCompletion {
        insert_text: if query.is_empty() {
            "find ".to_string()
        } else {
            format!("find {query}")
        },
        label: if query.is_empty() {
            ":find <query>".to_string()
        } else {
            format!(":find {query}")
        },
        description: "Search files and folders".to_string(),
        icon: "󰍉".to_string(),
        category: "Files".to_string(),
    }
}

/// Completion entry for `:fw <query>`.
fn find_window_completion(query: &str) -> CommandCompletion {
    CommandCompletion {
        insert_text: format!("fw {query}"),
        label: if query.is_empty() {
            ":fw <query>".to_string()
        } else {
            format!(":fw {query}")
        },
        description: "Jump to an open window".to_string(),
        icon: "󱂬".to_string(),
        category: "Windows".to_string(),
    }
}

/// Single live-evaluating completion for `:calc`.
fn calc_completion(expr: &str) -> CommandCompletion {
    if expr.is_empty() {
        return CommandCompletion {
            insert_text: "calc ".to_string(),
            label: ":calc <expression>".to_string(),
            description: "Type a math expression, e.g. sqrt(144) or 0xff + 1".to_string(),
            icon: "󰃬".to_string(),
            category: "Calc".to_string(),
        };
    }
    match calc::evaluate_explicit(expr) {
        Ok(r) => CommandCompletion {
            insert_text: format!("calc {expr}"),
            label: format!("= {}", r.value_str),
            description: format!("{} · Enter to copy", r.expression),
            icon: "󰃬".to_string(),
            category: "Calc".to_string(),
        },
        Err(e) => CommandCompletion {
            insert_text: format!("calc {expr}"),
            label: format!(":calc {expr}"),
            description: e,
            icon: "󰃬".to_string(),
            category: "Calc".to_string(),
        },
    }
}

/// `docker`/`dk`/`c` → `docker`, `compose`/`dc` → `compose`. (`:c` alone opens the Containers
/// module: commands only take this path when an argument follows.)
fn docker_tool(verb: &str) -> Option<&'static str> {
    match verb {
        "docker" | "dk" | "c" => Some("docker"),
        "compose" | "dc" => Some("compose"),
        _ => None,
    }
}

/// Completions for `:docker <action> <container>` and `:compose <action> <project>`: first the
/// actions, then the names that fit the action (stopped containers first for `start`, …).
fn docker_completions(typed: &str, tool: &str, arg_prefix: &str) -> Vec<CommandCompletion> {
    use crate::system::docker::{name_snapshot, PruneKind};

    let (icon, category) = if tool == "docker" {
        ("󰆧", "Docker")
    } else {
        ("󰡨", "Compose")
    };
    let comp = |insert: String, label: String, description: String| CommandCompletion {
        insert_text: insert,
        label,
        description,
        icon: icon.to_string(),
        category: category.to_string(),
    };

    let Some((action, name_prefix)) = arg_prefix.split_once(char::is_whitespace) else {
        let actions: Vec<&(&str, &str)> = if tool == "docker" {
            DOCKER_ACTIONS.iter().chain(DOCKER_OTHER).collect()
        } else {
            COMPOSE_ACTIONS.iter().collect()
        };
        let target = if tool == "docker" {
            "<container>"
        } else {
            "<project>"
        };
        return actions
            .into_iter()
            .filter(|(v, _)| v.starts_with(arg_prefix))
            .map(|(v, d)| {
                let arg = match *v {
                    "run" => "<options> <image>",
                    "pull" => "<image>",
                    "prune" => "[what]",
                    _ => target,
                };
                comp(
                    format!("{typed} {v} "),
                    format!(":{tool} {v} {arg}"),
                    d.to_string(),
                )
            })
            .collect();
    };
    let action = action.to_lowercase();
    let q = name_prefix.trim().to_lowercase();
    let matches = |name: &str| q.is_empty() || name.to_lowercase().contains(&q);

    if tool == "docker" && action == "prune" {
        return PruneKind::ALL
            .into_iter()
            .filter(|k| matches(k.id()))
            .map(|k| {
                comp(
                    format!("{typed} prune {}", k.id()),
                    format!(":docker prune {}", k.id()),
                    k.description().to_string(),
                )
            })
            .collect();
    }

    let snap = name_snapshot();
    let mut out: Vec<(u8, CommandCompletion)> = Vec::new();
    if tool == "compose" {
        if !COMPOSE_ACTIONS.iter().any(|(v, _)| *v == action) {
            return Vec::new();
        }
        for (name, running, total) in &snap.projects {
            if !matches(name) {
                continue;
            }
            // Projects the action makes sense for come first
            let wants_running = !matches!(action.as_str(), "up" | "start");
            let rank = u8::from((*running > 0) != wants_running);
            out.push((
                rank,
                comp(
                    format!("{typed} {action} {name}"),
                    format!(":compose {action} {name}"),
                    format!("{running}/{total} running"),
                ),
            ));
        }
    } else {
        if !DOCKER_ACTIONS.iter().any(|(v, _)| *v == action) {
            return Vec::new();
        }
        for (name, state, project) in &snap.containers {
            if !matches(name) {
                continue;
            }
            let running = matches!(state.as_str(), "running" | "restarting" | "paused");
            let wants_running = match action.as_str() {
                "start" => Some(false),
                "unpause" => Some(true),
                "stop" | "restart" | "pause" | "kill" | "shell" => Some(true),
                _ => None,
            };
            let rank = wants_running.map_or(0, |w| u8::from(running != w));
            let mut desc = state.clone();
            if let Some(p) = project {
                desc.push_str(&format!(" · {p}"));
            }
            out.push((
                rank,
                comp(
                    format!("{typed} {action} {name}"),
                    format!(":docker {action} {name}"),
                    desc,
                ),
            ));
        }
    }
    // Stable sort keeps Docker's order (running first, then by name) within each rank
    out.sort_by_key(|(r, _)| *r);
    out.into_iter().map(|(_, c)| c).collect()
}

fn complete_arguments(
    verb: &str,
    arg_prefix: &str,
    theme_names: &[String],
) -> Vec<CommandCompletion> {
    let mut options: Vec<CommandCompletion> = Vec::new();
    match verb {
        "screenshot" | "shot" | "snip" | "ss" | "print" => {
            for (val, desc) in [
                ("region", "Drag an area"),
                ("window", "Click a window"),
                ("screen", "Click a screen"),
                ("all", "Capture every screen now"),
            ] {
                options.push(CommandCompletion {
                    insert_text: format!("{verb} {val}"),
                    label: format!(":{verb} {val}"),
                    description: desc.to_string(),
                    icon: "󰹑".to_string(),
                    category: "Screenshot".to_string(),
                });
            }
        }
        "wall" | "wallpaper" | "wp" | "p" | "bg" => {
            for (val, desc) in [
                ("random", "Pick a random wallpaper"),
                ("toggle", "Cycle static / animated playback"),
                ("rapid", "Rapid-fire through wallpapers for 5 seconds"),
                ("weather", "Open live weather wallpapers & auto-switch"),
                ("weather train", "Live Pixel Train · Journey (5 biomes & tunnels)"),
                ("weather window", "Live Pixel Train · Window Seat (cozy cabin POV)"),
                ("weather bridge", "Live Pixel Train · Viaduct & Mt. Fuji station"),
                ("weather fjord", "Live Nordic Fjord weather wallpaper"),
                ("weather harbor", "Live Harbor Wharves weather wallpaper"),
                ("weather tarn", "Live Forest Tarn weather wallpaper"),
                ("weather auto", "Toggle weather-driven collection auto-switch"),
                ("weather refresh", "Refresh live weather forecast now"),
                ("weather preview sunset", "Preview Golden Sunset on wallpaper"),
                ("weather preview rain", "Preview Rainy Day on wallpaper"),
                ("weather preview snow", "Preview Snowy Night on wallpaper"),
                ("weather preview storm", "Preview Thunderstorm on wallpaper"),
                ("weather preview freeze", "Preview Frozen Winter (-8 °C)"),
                ("weather preview live", "Return from preview to live weather"),
            ] {
                options.push(CommandCompletion {
                    insert_text: format!("{verb} {val}"),
                    label: format!(":{verb} {val}"),
                    description: desc.to_string(),
                    icon: if val.starts_with("weather") {
                        "󰖕".to_string()
                    } else {
                        "󰑝".to_string()
                    },
                    category: "Wallpaper".to_string(),
                });
            }
            WALLPAPER_NAMES.with(|names| {
                for (name, pack) in names.borrow().iter() {
                    options.push(CommandCompletion {
                        insert_text: format!("{verb} {name}"),
                        label: format!(":{verb} {name}"),
                        description: format!("Set wallpaper · {pack}"),
                        icon: "󰸉".to_string(),
                        category: "Wallpaper".to_string(),
                    });
                }
            });
        }
        "weather" => {
            for (val, desc) in [
                ("train", "Apply live Pixel Train · Journey wallpaper"),
                ("window", "Apply live Pixel Train · Window Seat wallpaper"),
                ("bridge", "Apply live Pixel Train · Viaduct wallpaper"),
                ("fjord", "Apply live Nordic Fjord weather wallpaper"),
                ("harbor", "Apply live Harbor Wharves weather wallpaper"),
                ("tarn", "Apply live Forest Tarn weather wallpaper"),
                ("auto", "Toggle weather-driven collection auto-switch"),
                ("refresh", "Fetch latest weather forecast"),
                ("preview sunset", "Preview Golden Sunset"),
                ("preview rain", "Preview Rainy Day"),
                ("preview snow", "Preview Snowy Night"),
                ("preview storm", "Preview Thunderstorm"),
                ("preview freeze", "Preview Frozen Winter (-8 °C)"),
                ("preview live", "Return to live forecast"),
            ] {
                options.push(CommandCompletion {
                    insert_text: format!("{verb} {val}"),
                    label: format!(":{verb} {val}"),
                    description: desc.to_string(),
                    icon: "󰖕".to_string(),
                    category: "Weather".to_string(),
                });
            }
        }
        "movews" | "wsmove" | "mvws" => {
            let mut push = |val: &str, desc: String| {
                options.push(CommandCompletion {
                    insert_text: format!("{verb} {val}"),
                    label: format!(":{verb} {val}"),
                    description: desc,
                    icon: "󰍺".to_string(),
                    category: "Windows".to_string(),
                });
            };
            push(
                "next",
                "Move the focused workspace one monitor right".into(),
            );
            push("prev", "Move the focused workspace one monitor left".into());
            for m in crate::system::hyprland::workspace_monitors() {
                push(&m, format!("Move the focused workspace to {m}"));
            }
        }
        "hyprland" | "hypr" | "profile" => {
            let mut push = |val: &str, desc: String, icon: &str| {
                options.push(CommandCompletion {
                    insert_text: format!("{verb} {val}"),
                    label: format!(":{verb} {val}"),
                    description: desc,
                    icon: icon.to_string(),
                    category: "Hyprland".to_string(),
                });
            };
            push("default", "Only the main Hyprland config".into(), "󰋜");
            push("reload", "Reload Hyprland's config".into(), "󰑓");
            for p in crate::system::hyprconf::completion_profiles() {
                let desc = if p.description.is_empty() {
                    "Switch Hyprland profile".to_string()
                } else {
                    p.description
                };
                push(&p.name, desc, "󰒓");
            }
        }
        "theme" => {
            for t in theme_names {
                options.push(CommandCompletion {
                    insert_text: format!("theme {t}"),
                    label: format!(":theme {t}"),
                    description: "Apply color theme immediately".to_string(),
                    icon: "󰏘".to_string(),
                    category: "Theme".to_string(),
                });
            }
        }
        "timer" | "countdown" => {
            for (val, desc) in [
                ("5m", "Start a 5 minute timer"),
                ("10m", "Start a 10 minute timer"),
                ("25m focus", "Start a 25 minute timer named “focus”"),
                ("1h", "Start a one hour timer"),
                ("clear", "Remove finished timers"),
            ] {
                options.push(CommandCompletion {
                    insert_text: format!("{verb} {val}"),
                    label: format!(":{verb} {val}"),
                    description: desc.to_string(),
                    icon: "󰔛".to_string(),
                    category: "Timer".to_string(),
                });
            }
        }
        "sw" | "stopwatch" => {
            for (val, desc) in [
                ("start", "Start or resume the stopwatch"),
                ("stop", "Pause the stopwatch"),
                ("lap", "Record a lap"),
                ("reset", "Reset the stopwatch and its laps"),
            ] {
                options.push(CommandCompletion {
                    insert_text: format!("{verb} {val}"),
                    label: format!(":{verb} {val}"),
                    description: desc.to_string(),
                    icon: "󱎫".to_string(),
                    category: "Stopwatch".to_string(),
                });
            }
        }
        "vol" | "volume" => {
            for (val, desc) in [
                ("+5", "Increase output volume by 5%"),
                ("-5", "Decrease output volume by 5%"),
                ("25", "Set output volume to 25%"),
                ("50", "Set output volume to 50%"),
                ("75", "Set output volume to 75%"),
                ("100", "Set output volume to 100%"),
                ("mute", "Toggle output mute"),
            ] {
                options.push(CommandCompletion {
                    insert_text: format!("{verb} {val}"),
                    label: format!(":{verb} {val}"),
                    description: desc.to_string(),
                    icon: "󰕾".to_string(),
                    category: "Audio".to_string(),
                });
            }
        }
        "mic" => {
            for (val, desc) in [
                ("mute", "Toggle microphone mute"),
                ("+5", "Increase mic level by 5%"),
                ("-5", "Decrease mic level by 5%"),
                ("50", "Set mic level to 50%"),
                ("80", "Set mic level to 80%"),
                ("100", "Set mic level to 100%"),
            ] {
                options.push(CommandCompletion {
                    insert_text: format!("mic {val}"),
                    label: format!(":mic {val}"),
                    description: desc.to_string(),
                    icon: "󰍬".to_string(),
                    category: "Audio".to_string(),
                });
            }
        }
        "bright" | "brightness" | "bl" => {
            for (val, desc) in [
                ("+10", "Increase screen brightness by 10%"),
                ("-10", "Decrease screen brightness by 10%"),
                ("10", "Set brightness to 10%"),
                ("25", "Set brightness to 25%"),
                ("50", "Set brightness to 50%"),
                ("75", "Set brightness to 75%"),
                ("100", "Set brightness to 100%"),
            ] {
                options.push(CommandCompletion {
                    insert_text: format!("{verb} {val}"),
                    label: format!(":{verb} {val}"),
                    description: desc.to_string(),
                    icon: "󰃠".to_string(),
                    category: "Display".to_string(),
                });
            }
        }
        "scale" => {
            for val in ["1.0", "1.25", "1.33", "1.5", "1.67", "1.75", "2.0"] {
                options.push(CommandCompletion {
                    insert_text: format!("scale {val}"),
                    label: format!(":scale {val}"),
                    description: format!("Set focused monitor scale to {val}x"),
                    icon: "󰍉".to_string(),
                    category: "Display".to_string(),
                });
            }
        }
        "rotate" | "rot" | "transform" => {
            for (val, desc) in [
                ("0", "Normal landscape (0°)"),
                ("90", "Rotate 90° clockwise"),
                ("180", "Invert 180°"),
                ("270", "Rotate 270° clockwise"),
            ] {
                options.push(CommandCompletion {
                    insert_text: format!("{verb} {val}"),
                    label: format!(":{verb} {val}"),
                    description: desc.to_string(),
                    icon: "󰑵".to_string(),
                    category: "Display".to_string(),
                });
            }
        }
        "vrr" => {
            for (val, desc) in [
                ("off", "Disable Adaptive Sync (0)"),
                ("on", "Enable Adaptive Sync always (1)"),
                ("fullscreen", "Enable Adaptive Sync for fullscreen apps (2)"),
            ] {
                options.push(CommandCompletion {
                    insert_text: format!("vrr {val}"),
                    label: format!(":vrr {val}"),
                    description: desc.to_string(),
                    icon: "󰾪".to_string(),
                    category: "Display".to_string(),
                });
            }
        }
        "dpms" => {
            for (val, desc) in [
                ("on", "Wake displays"),
                ("off", "Turn off display panels"),
                ("toggle", "Toggle display power"),
            ] {
                options.push(CommandCompletion {
                    insert_text: format!("dpms {val}"),
                    label: format!(":dpms {val}"),
                    description: desc.to_string(),
                    icon: "󰐥".to_string(),
                    category: "Display".to_string(),
                });
            }
        }
        "wifi" | "w" => {
            for (val, desc) in [("on", "Enable Wi-Fi radio"), ("off", "Disable Wi-Fi radio")] {
                options.push(CommandCompletion {
                    insert_text: format!("{verb} {val}"),
                    label: format!(":{verb} {val}"),
                    description: desc.to_string(),
                    icon: "󰖩".to_string(),
                    category: "Network".to_string(),
                });
            }
        }
        "bt" | "bluetooth" | "b" => {
            for (val, desc) in [
                ("on", "Power Bluetooth adapter on"),
                ("off", "Power Bluetooth adapter off"),
                ("scan", "Search for nearby Bluetooth devices"),
                ("discoverable", "Toggle adapter discoverability"),
                ("adapter", "Open Bluetooth adapter settings"),
            ] {
                options.push(CommandCompletion {
                    insert_text: format!("{verb} {val}"),
                    label: format!(":{verb} {val}"),
                    description: desc.to_string(),
                    icon: "󰂯".to_string(),
                    category: "Bluetooth".to_string(),
                });
            }
        }
        "sink" | "output" => {
            for (val, desc) in [
                ("speakers", "Switch output port to Speakers"),
                ("headphones", "Switch output port to Headphones"),
            ] {
                options.push(CommandCompletion {
                    insert_text: format!("{verb} {val}"),
                    label: format!(":{verb} {val}"),
                    description: desc.to_string(),
                    icon: "󰋋".to_string(),
                    category: "Audio".to_string(),
                });
            }
        }
        "source" | "input" => {
            for (val, desc) in [
                ("internal", "Switch input to Internal Microphone"),
                ("headset", "Switch input to Headset Microphone"),
            ] {
                options.push(CommandCompletion {
                    insert_text: format!("{verb} {val}"),
                    label: format!(":{verb} {val}"),
                    description: desc.to_string(),
                    icon: "󰍬".to_string(),
                    category: "Audio".to_string(),
                });
            }
        }
        "power" | "power-mode" | "powermode" => {
            for (val, desc, icon) in [
                (
                    "power-saver",
                    "Save battery (pauses live wallpapers & shell animations)",
                    "󰌪",
                ),
                ("balanced", "Default mix of speed and battery life", "󰾅"),
                ("performance", "Maximum CPU & platform performance", "󰓅"),
                ("cycle", "Cycle to the next available power mode", "󰑓"),
            ] {
                options.push(CommandCompletion {
                    insert_text: format!("{verb} {val}"),
                    label: format!(":{verb} {val}"),
                    description: desc.to_string(),
                    icon: icon.to_string(),
                    category: "Power".to_string(),
                });
            }
        }
        _ => {}
    }

    if arg_prefix.is_empty() {
        return options;
    }

    options
        .into_iter()
        .filter(|o| {
            let arg_part = o
                .insert_text
                .split_once(' ')
                .map(|(_, a)| a)
                .unwrap_or(&o.insert_text)
                .to_lowercase();
            arg_part.starts_with(arg_prefix) || fuzzy_score(arg_prefix, &arg_part).is_some()
        })
        .collect()
}

pub fn complete_ex_command(
    buffer: &str,
    registry: &ModuleRegistry,
    theme_names: &[String],
) -> Option<String> {
    ex_command_completions(buffer, registry, theme_names)
        .into_iter()
        .map(|c| c.insert_text)
        .find(|s| s != buffer)
}

/// Fast subsequence fuzzy scorer (favors prefix matches, word-boundary matches, and tight spans).
pub fn fuzzy_score(query: &str, haystack: &str) -> Option<i32> {
    let q = query.trim().to_lowercase();
    let q_chars: Vec<char> = q.chars().collect();
    score_lower(&q, &q_chars, &haystack.to_lowercase())
}

/// [`fuzzy_score`] on an already-lowercased query (`q`, `q_chars`) and haystack (`h`), so hot
/// loops over thousands of items allocate nothing per item.
fn score_lower(q: &str, q_chars: &[char], h: &str) -> Option<i32> {
    if q.is_empty() {
        return Some(0);
    }

    // Substring matches: prefer whole words and word starts over mid-word hits, and shorter
    // haystacks over longer ones, so the closest match ranks first.
    let mut best: Option<i32> = None;
    for (pos, _) in h.match_indices(&q) {
        let prev = h[..pos].chars().next_back();
        let next = h[pos + q.len()..].chars().next();
        let word_start = prev.is_none_or(|c| !c.is_alphanumeric());
        let word_end = next.is_none_or(|c| !c.is_alphanumeric());
        let mut s = if pos == 0 {
            120
        } else if word_start {
            100 - (pos / 4).min(25) as i32
        } else {
            60 - pos.min(50) as i32
        };
        if word_start && word_end {
            s += 60;
        }
        if pos == 0 && next.is_none() {
            s += 100;
        }
        best = Some(best.map_or(s, |b| b.max(s)));
    }
    if let Some(s) = best {
        return Some(s - (h.len() as i32) / 12);
    }

    let mut qi = 0usize;
    let mut score: i32 = 0;
    let mut prev_match_idx: Option<usize> = None;
    let mut prev_char = ' ';

    for (hi, hc) in h.chars().enumerate() {
        if qi < q_chars.len() && hc == q_chars[qi] {
            score += 10;
            if hi == 0 || matches!(prev_char, ' ' | '-' | '_' | '/' | '.') {
                score += 12;
            }
            if let Some(prev) = prev_match_idx {
                if hi == prev + 1 {
                    score += 8;
                } else {
                    score -= ((hi - prev) as i32).min(5);
                }
            }
            prev_match_idx = Some(hi);
            qi += 1;
        }
        prev_char = hc;
    }

    if qi == q_chars.len() {
        Some(score)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn command_line_opens_app_search() {
        let reg = ModuleRegistry::from_config(&Config::default());
        assert_eq!(
            parse_ex_command(":run fire fox", &reg),
            ExCommand::RunApp("fire fox".to_string())
        );
        assert_eq!(
            parse_ex_command("a code", &reg),
            ExCommand::RunApp("code".to_string())
        );
        // Bare `:apps` / `:a` still just open the launcher.
        assert_eq!(
            parse_ex_command("a", &reg),
            ExCommand::OpenModule("apps".to_string())
        );

        // Text that is not a command: app search is the first (Enter) choice.
        let comps = ex_command_completions("firefox", &reg, &[]);
        assert_eq!(comps[0].insert_text, "run firefox");
        // A real command prefix keeps priority; app search is still offered last.
        let comps = ex_command_completions("blu", &reg, &[]);
        assert_eq!(comps[0].insert_text, "bluetooth");
        assert_eq!(comps.last().unwrap().insert_text, "run blu");
    }

    #[test]
    fn command_line_stops_mirroring() {
        let reg = ModuleRegistry::from_config(&Config::default());
        for cmd in [":mirror off", ":mirror stop", ":unmirror"] {
            assert_eq!(
                parse_ex_command(cmd, &reg),
                ExCommand::StopMirroring,
                "{cmd}"
            );
        }
        // Anything else after `:mirror` is not a stop request.
        assert_ne!(
            parse_ex_command(":mirror DP-1", &reg),
            ExCommand::StopMirroring
        );
    }

    #[test]
    fn command_line_identifies_displays() {
        let reg = ModuleRegistry::from_config(&Config::default());
        for cmd in [
            ":identify",
            ":identify-screens",
            ":identify-displays",
            ":display identify",
            ":monitors identify",
        ] {
            assert_eq!(
                parse_ex_command(cmd, &reg),
                ExCommand::IdentifyDisplays,
                "{cmd}"
            );
        }
    }

    #[test]
    fn command_line_takes_screenshots() {
        let reg = ModuleRegistry::from_config(&Config::default());
        assert_eq!(
            parse_ex_command(":screenshot window", &reg),
            ExCommand::ModuleCommand {
                module: "screenshot".to_string(),
                args: "window".to_string(),
            }
        );
        assert_eq!(
            parse_ex_command(":ss all", &reg),
            ExCommand::ModuleCommand {
                module: "screenshot".to_string(),
                args: "all".to_string(),
            }
        );
    }

    #[test]
    fn command_line_opens_window_finder() {
        let reg = ModuleRegistry::from_config(&Config::default());
        assert_eq!(
            parse_ex_command(":fw fire fox", &reg),
            ExCommand::FindWindow("fire fox".to_string())
        );
        for bare in [":fw", ":windows", ":w"] {
            assert_eq!(
                parse_ex_command(bare, &reg),
                ExCommand::OpenModule("windows".to_string()),
                "{bare}"
            );
        }
        let comps = ex_command_completions("fw kitty", &reg, &[]);
        assert_eq!(comps.len(), 1);
        assert_eq!(comps[0].insert_text, "fw kitty");
    }

    #[test]
    fn movews_routes_to_the_window_finder() {
        let reg = ModuleRegistry::from_config(&Config::default());
        assert_eq!(
            parse_ex_command(":movews DP-2", &reg),
            ExCommand::ModuleCommand {
                module: "windows".to_string(),
                args: "move DP-2".to_string(),
            }
        );
        assert_eq!(
            parse_ex_command(":movews next 3", &reg),
            ExCommand::ModuleCommand {
                module: "windows".to_string(),
                args: "move next 3".to_string(),
            }
        );
        let comps = ex_command_completions("movews ", &reg, &[]);
        assert!(comps.iter().any(|c| c.insert_text == "movews next"));
    }

    #[test]
    fn search_cap_only_applies_while_searching() {
        let mut st = VimState {
            max_search_results: Some(2),
            ..VimState::default()
        };
        let items = (0..5)
            .map(|i| ModuleItem::new(format!("{i}"), format!("item {i}")))
            .collect();
        st.set_items(items, ModuleViewMode::List);
        assert_eq!(st.filtered_len(), 5);
        st.filter_query = "item".to_string();
        st.recompute_filter();
        assert_eq!(st.filtered_len(), 2);
    }

    #[test]
    fn leader_keys_open_registered_modules() {
        let reg = ModuleRegistry::from_config(&Config::default());
        let mut state = VimState::default();

        assert_eq!(
            state.handle_key(KeyInput::Char('n'), &reg, &[]),
            VimEffect::OpenModule {
                id: "wifi".to_string(),
                start_filter: false,
            }
        );
        assert_eq!(
            state.handle_key(KeyInput::Char('w'), &reg, &[]),
            VimEffect::OpenModule {
                id: "windows".to_string(),
                start_filter: false,
            }
        );
        assert_eq!(
            state.handle_key(KeyInput::Char(' '), &reg, &[]),
            VimEffect::OpenModule {
                id: "apps".to_string(),
                start_filter: true,
            }
        );
        assert_eq!(
            state.handle_key(KeyInput::Escape, &reg, &[]),
            VimEffect::CloseOverlay
        );
    }

    #[test]
    fn enter_ex_mode_prefills_buffer_and_strips_leading_colon() {
        let mut state = VimState {
            mode: VimMode::Filter,
            active_module_id: Some("apps".to_string()),
            ex_selected: 3,
            ..Default::default()
        };
        state.enter_ex_mode(ExReturnMode::Filter, ":vol 50");
        assert_eq!(
            state.mode,
            VimMode::ExCommand {
                return_mode: ExReturnMode::Filter
            }
        );
        assert_eq!(state.command_buffer, "vol 50");
        assert_eq!(state.ex_selected, 0);

        state.enter_ex_mode(ExReturnMode::Filter, "theme ");
        assert_eq!(state.command_buffer, "theme ");

        state.enter_ex_mode(ExReturnMode::Filter, "");
        assert!(state.command_buffer.is_empty());

        // Esc goes back to the filter bar, just like typing `:` by hand
        let reg = ModuleRegistry::from_config(&Config::default());
        state.handle_key(KeyInput::Escape, &reg, &[]);
        assert_eq!(state.mode, VimMode::Filter);
    }

    #[test]
    fn filter_mode_enters_ex_command_on_colon_and_runs_short_keys() {
        let reg = ModuleRegistry::from_config(&Config::default());
        let mut state = VimState {
            mode: VimMode::Filter,
            active_module_id: Some("apps".to_string()),
            ..Default::default()
        };

        // Typing `:` from empty filter prompt enters COMMAND mode
        state.handle_key(KeyInput::Char(':'), &reg, &[]);
        assert!(matches!(
            state.mode,
            VimMode::ExCommand {
                return_mode: ExReturnMode::Filter
            }
        ));

        // Typing `b` + Enter opens Bluetooth
        state.handle_key(KeyInput::Char('b'), &reg, &[]);
        let effect = state.handle_key(KeyInput::Enter, &reg, &[]);
        assert_eq!(
            effect,
            VimEffect::ExecuteExCommand(ExCommand::OpenModule("bluetooth".to_string()))
        );
    }

    #[test]
    fn vim_counts_and_gg_g_navigation_work() {
        let reg = ModuleRegistry::from_config(&Config::default());
        let mut state = VimState {
            mode: VimMode::ModuleNormal,
            ..Default::default()
        };
        let items: Vec<ModuleItem> = (0..10)
            .map(|i| ModuleItem::new(format!("id-{i}"), format!("Item {i}")))
            .collect();
        state.set_items(items, ModuleViewMode::List);

        // 4j moves from 0 -> 4
        state.handle_key(KeyInput::Char('4'), &reg, &[]);
        state.handle_key(KeyInput::Char('j'), &reg, &[]);
        assert_eq!(state.selected, 4);

        // G jumps to last item (9)
        state.handle_key(KeyInput::Char('G'), &reg, &[]);
        assert_eq!(state.selected, 9);

        // gg jumps back to 0
        state.handle_key(KeyInput::Char('g'), &reg, &[]);
        state.handle_key(KeyInput::Char('g'), &reg, &[]);
        assert_eq!(state.selected, 0);
    }

    #[test]
    fn question_mark_opens_and_closes_the_command_overview() {
        let reg = ModuleRegistry::from_config(&Config::default());
        let mut state = VimState {
            mode: VimMode::ModuleNormal,
            // A module can never claim `?` for itself
            module_keys: vec!['?'],
            ..Default::default()
        };
        state.handle_key(KeyInput::Char('?'), &reg, &[]);
        assert_eq!(
            state.mode,
            VimMode::Help {
                return_mode: ExReturnMode::ModuleNormal
            }
        );
        assert_eq!(
            state.handle_key(KeyInput::Char('j'), &reg, &[]),
            VimEffect::ScrollHelp(1)
        );
        assert_eq!(
            state.handle_key(KeyInput::Char('G'), &reg, &[]),
            VimEffect::ScrollHelp(isize::MAX)
        );
        state.handle_key(KeyInput::Escape, &reg, &[]);
        assert_eq!(state.mode, VimMode::ModuleNormal);

        // From an empty search bar `?` opens it too and goes back to searching; once
        // something is typed it is just a character.
        state.mode = VimMode::Filter;
        state.handle_key(KeyInput::Char('?'), &reg, &[]);
        state.handle_key(KeyInput::Char('?'), &reg, &[]);
        assert_eq!(state.mode, VimMode::Filter);
        state.handle_key(KeyInput::Char('a'), &reg, &[]);
        state.handle_key(KeyInput::Char('?'), &reg, &[]);
        assert_eq!(state.filter_query, "a?");
    }

    #[test]
    fn module_commands_list_what_routes_to_each_module() {
        let reg = ModuleRegistry::from_config(&Config::default());
        let labels = |id: &str| -> Vec<String> {
            module_commands(reg.by_id(id).unwrap(), &reg)
                .into_iter()
                .map(|c| c.label)
                .collect()
        };
        let audio = labels("audio");
        assert!(audio[0].starts_with(":audio  (:"));
        assert!(audio.iter().any(|l| l.starts_with(":vol ")));
        assert!(audio.iter().any(|l| l == ":mute"));
        assert!(!audio.iter().any(|l| l.starts_with(":bright")));
        assert!(labels("power").iter().any(|l| l == ":shutdown"));
        assert!(labels("containers").iter().any(|l| l == ":docker logs"));
        assert!(labels("files").iter().any(|l| l.starts_with(":find")));
        // Shell-wide commands belong to no module
        for m in reg.all() {
            assert!(!labels(m.id()).iter().any(|l| l.starts_with(":quit")));
        }
    }

    #[test]
    fn module_shortcut_keys_win_over_item_actions_but_not_navigation() {
        let reg = ModuleRegistry::from_config(&Config::default());
        let mut state = VimState {
            mode: VimMode::ModuleNormal,
            module_keys: vec!['v', 't', 'j'],
            ..Default::default()
        };
        let items: Vec<ModuleItem> = (0..3)
            .map(|i| ModuleItem::new(format!("id-{i}"), format!("Item {i}")))
            .collect();
        state.set_items(items, ModuleViewMode::List);

        assert_eq!(
            state.handle_key(KeyInput::Char('v'), &reg, &[]),
            VimEffect::ModuleKey('v')
        );
        // `t` is normally Toggle; the module claimed it.
        assert_eq!(
            state.handle_key(KeyInput::Char('t'), &reg, &[]),
            VimEffect::ModuleKey('t')
        );
        // `j` stays movement even when claimed.
        state.handle_key(KeyInput::Char('j'), &reg, &[]);
        assert_eq!(state.selected, 1);
        // Unclaimed keys keep their built-in meaning.
        assert_eq!(
            state.handle_key(KeyInput::Char('d'), &reg, &[]),
            VimEffect::TriggerAction(ItemAction::Delete)
        );
    }

    #[test]
    fn ex_command_parsing_and_completion() {
        let reg = ModuleRegistry::from_config(&Config::default());
        assert_eq!(
            parse_ex_command(":theme tokyo-night", &reg),
            ExCommand::SetTheme("tokyo-night".to_string())
        );
        assert_eq!(
            parse_ex_command("bt", &reg),
            ExCommand::OpenModule("bluetooth".to_string())
        );
        assert_eq!(
            parse_ex_command(":n", &reg),
            ExCommand::OpenModule("wifi".to_string())
        );
        assert_eq!(
            parse_ex_command(":d", &reg),
            ExCommand::OpenModule("display".to_string())
        );
        assert_eq!(
            parse_ex_command(":bright +10", &reg),
            ExCommand::SetBrightness("+10".to_string())
        );
        assert_eq!(
            parse_ex_command(":vol 50", &reg),
            ExCommand::SetVolume("50".to_string())
        );
        assert_eq!(
            parse_ex_command(":mic mute", &reg),
            ExCommand::ToggleMicMute
        );
        assert_eq!(
            parse_ex_command(":wifi off", &reg),
            ExCommand::SetWifi(false)
        );
        assert_eq!(
            parse_ex_command(":scale 1.5", &reg),
            ExCommand::SetScale {
                scale: 1.5,
                monitor: None
            }
        );
        assert_eq!(
            parse_ex_command("wall random", &reg),
            ExCommand::WallpaperRandom
        );
        assert_eq!(
            parse_ex_command("wall rapid", &reg),
            ExCommand::WallpaperRapidFire
        );

        let themes = vec!["laios".to_string(), "tokyo-night".to_string()];
        assert_eq!(
            complete_ex_command("theme tok", &reg, &themes),
            Some("theme tokyo-night".to_string())
        );
        let comps = ex_command_completions("b", &reg, &themes);
        assert_eq!(comps[0].insert_text, "bluetooth");
    }

    #[test]
    fn launcher_injects_calculator_result_at_top() {
        let mut state = VimState {
            mode: VimMode::Filter,
            active_module_id: Some("apps".to_string()),
            ..Default::default()
        };
        state.set_items(
            vec![ModuleItem::new("kitty", "Kitty")],
            ModuleViewMode::List,
        );
        state.filter_query = "6 * 7".to_string();
        state.recompute_filter();
        assert_eq!(state.filtered_len(), 1);
        let top = state.selected_item().unwrap();
        assert_eq!(top.id, "__calc");
        assert_eq!(top.title, "= 42");
    }

    #[test]
    fn shelf_list_moves_by_row_across_sections() {
        let reg = ModuleRegistry::from_config(&Config::default());
        let mut state = VimState {
            mode: VimMode::ModuleNormal,
            active_module_id: Some("bluetooth".to_string()),
            grid_columns: 1,
            shelf_nav: true,
            ..Default::default()
        };
        let item = |id: &str, section: &str, cols: &str| {
            ModuleItem::new(id, id)
                .with_section(section)
                .with_meta("cols", cols)
        };
        // One full-width card, then a two-column shelf of three tiles.
        state.set_items(
            vec![
                item("spot", "Connected", "1"),
                item("a", "My devices", "2"),
                item("b", "My devices", "2"),
                item("c", "My devices", "2"),
            ],
            ModuleViewMode::List,
        );

        let press = |c: char, state: &mut VimState| {
            state.handle_key(KeyInput::Char(c), &reg, &[]);
            state.selected
        };
        assert_eq!(press('j', &mut state), 1); // card -> first tile
        assert_eq!(press('l', &mut state), 2); // across the row
        assert_eq!(press('j', &mut state), 3); // down: only `c` is below
        assert_eq!(press('k', &mut state), 1); // up keeps column 0
        assert_eq!(press('k', &mut state), 0); // back to the card
    }

    #[test]
    fn filter_mode_dispatches_ctrl_module_shortcuts() {
        let reg = ModuleRegistry::from_config(&Config::default());
        let mut state = VimState {
            mode: VimMode::Filter,
            auto_filter: true,
            active_module_id: Some("files".to_string()),
            module_keys: vec!['a', 'r'],
            ..Default::default()
        };

        // Plain characters still type into the filter query.
        assert_eq!(
            state.handle_key(KeyInput::Char('a'), &reg, &[]),
            VimEffect::Redraw
        );
        assert_eq!(state.filter_query, "a");

        // Ctrl+<chip key> invokes the chip shortcut without leaving Filter mode.
        assert_eq!(
            state.handle_key(KeyInput::Ctrl('a'), &reg, &[]),
            VimEffect::ModuleKey('a')
        );
        assert_eq!(
            state.handle_key(KeyInput::Ctrl('r'), &reg, &[]),
            VimEffect::ModuleKey('r')
        );
        assert_eq!(state.mode, VimMode::Filter);
    }

    #[test]
    fn zz_zt_zb_scroll_commands_work() {
        let reg = ModuleRegistry::from_config(&Config::default());
        let mut state = VimState {
            mode: VimMode::ModuleNormal,
            active_module_id: Some("files".to_string()),
            module_keys: vec!['z'], // reserved — must never hijack z prefix
            ..Default::default()
        };

        assert_eq!(
            state.handle_key(KeyInput::Char('z'), &reg, &[]),
            VimEffect::Redraw
        );
        assert!(state.pending_z);
        assert_eq!(
            state.handle_key(KeyInput::Char('z'), &reg, &[]),
            VimEffect::ScrollSelected(ScrollAlign::Center)
        );
        assert!(!state.pending_z);

        assert_eq!(
            state.handle_key(KeyInput::Char('z'), &reg, &[]),
            VimEffect::Redraw
        );
        assert_eq!(
            state.handle_key(KeyInput::Char('t'), &reg, &[]),
            VimEffect::ScrollSelected(ScrollAlign::Top)
        );

        assert_eq!(
            state.handle_key(KeyInput::Char('z'), &reg, &[]),
            VimEffect::Redraw
        );
        assert_eq!(
            state.handle_key(KeyInput::Char('b'), &reg, &[]),
            VimEffect::ScrollSelected(ScrollAlign::Bottom)
        );

        state.selected = 5;
        assert_eq!(
            state.handle_key(KeyInput::Char('g'), &reg, &[]),
            VimEffect::Redraw
        );
        assert!(state.pending_g);
        assert_eq!(
            state.handle_key(KeyInput::Char('g'), &reg, &[]),
            VimEffect::ScrollSelected(ScrollAlign::ViewportTop)
        );
        assert!(!state.pending_g);
        assert_eq!(state.selected, 0);
    }

    #[test]
    fn icon_grid_2d_navigation_and_calc_banner_transition() {
        let reg = ModuleRegistry::from_config(&Config::default());
        let mut state = VimState {
            mode: VimMode::ModuleNormal,
            active_module_id: Some("apps".to_string()),
            grid_columns: 6,
            ..Default::default()
        };
        let items: Vec<ModuleItem> = (0..14)
            .map(|i| ModuleItem::new(format!("app-{i}"), format!("App {i}")))
            .collect();
        state.set_items(items, ModuleViewMode::IconGrid);

        // l moves right (0 -> 1), j moves down one row (1 -> 7), h moves left (7 -> 6)
        state.handle_key(KeyInput::Char('l'), &reg, &[]);
        assert_eq!(state.selected, 1);
        state.handle_key(KeyInput::Char('j'), &reg, &[]);
        assert_eq!(state.selected, 7);
        state.handle_key(KeyInput::Char('h'), &reg, &[]);
        assert_eq!(state.selected, 6);
        state.handle_key(KeyInput::Char('k'), &reg, &[]);
        assert_eq!(state.selected, 0);

        // With calculator hero at pos 0 and matching apps starting at pos 1
        let items_with_num: Vec<ModuleItem> = (0..10)
            .map(|i| ModuleItem::new(format!("a-{i}"), format!("2App {i}")))
            .collect();
        state.set_items(items_with_num, ModuleViewMode::IconGrid);
        state.mode = VimMode::Filter;
        state.filter_query = "2+2".to_string();
        state.recompute_filter();
        // Force an app list alongside calc_item to test banner <-> grid transitions
        state.filtered_indices = (0..10).collect();
        state.selected = 0;

        // Down from calc banner lands on first grid tile (pos 1)
        state.handle_key(KeyInput::Down, &reg, &[]);
        assert_eq!(state.selected, 1);
        // Right moves to col 1 of first row (pos 2)
        state.handle_key(KeyInput::Right, &reg, &[]);
        assert_eq!(state.selected, 2);
        // Down moves to col 1 of second row (pos 8)
        state.handle_key(KeyInput::Down, &reg, &[]);
        assert_eq!(state.selected, 8);
        // Up returns to pos 2, and Up again returns to calc banner (pos 0)
        state.handle_key(KeyInput::Up, &reg, &[]);
        assert_eq!(state.selected, 2);
        state.handle_key(KeyInput::Up, &reg, &[]);
        assert_eq!(state.selected, 0);
    }

    #[test]
    fn fuzzy_matcher_ranks_prefix_higher() {
        let s1 = fuzzy_score("kit", "Kitty Terminal").unwrap();
        let s2 = fuzzy_score("kit", "Toolkit Inspector").unwrap();
        assert!(s1 > s2);
        assert!(fuzzy_score("zzz", "Kitty").is_none());
    }

    #[test]
    fn timer_and_stopwatch_commands_go_to_the_clock_module() {
        let reg = ModuleRegistry::from_config(&Config::default());
        assert_eq!(
            parse_ex_command(":timer 25m focus", &reg),
            ExCommand::ModuleCommand {
                module: "clock".into(),
                args: "timer 25m focus".into()
            }
        );
        assert_eq!(
            parse_ex_command("sw lap", &reg),
            ExCommand::ModuleCommand {
                module: "clock".into(),
                args: "stopwatch lap".into()
            }
        );
        assert_eq!(
            parse_ex_command("timer", &reg),
            ExCommand::OpenModule("clock".into())
        );
        assert_eq!(
            parse_ex_command("k", &reg),
            ExCommand::OpenModule("clock".into())
        );
    }

    #[test]
    fn hyprland_commands_switch_profiles() {
        let reg = ModuleRegistry::from_config(&Config::default());
        assert_eq!(
            parse_ex_command(":hyprland gaming", &reg),
            ExCommand::ModuleCommand {
                module: "hyprland".into(),
                args: "gaming".into()
            }
        );
        assert_eq!(
            parse_ex_command("hypr default", &reg),
            ExCommand::ModuleCommand {
                module: "hyprland".into(),
                args: "default".into()
            }
        );
        assert_eq!(
            parse_ex_command("hyprland", &reg),
            ExCommand::OpenModule("hyprland".into())
        );
        assert_eq!(
            parse_ex_command("h", &reg),
            ExCommand::OpenModule("hyprland".into())
        );
    }

    #[test]
    fn docker_and_compose_commands_go_to_the_containers_module() {
        let reg = ModuleRegistry::from_config(&Config::default());
        assert_eq!(
            parse_ex_command(":docker stop web", &reg),
            ExCommand::ModuleCommand {
                module: "containers".into(),
                args: "docker stop web".into()
            }
        );
        assert_eq!(
            parse_ex_command("dc up shop", &reg),
            ExCommand::ModuleCommand {
                module: "containers".into(),
                args: "compose up shop".into()
            }
        );
        // `:c` is the short form (the module's key)…
        assert_eq!(
            parse_ex_command("c restart web", &reg),
            ExCommand::ModuleCommand {
                module: "containers".into(),
                args: "docker restart web".into()
            }
        );
        // …and on its own still just opens the module
        assert_eq!(
            parse_ex_command("c", &reg),
            ExCommand::OpenModule("containers".into())
        );
        // Tab keeps the short form the user typed
        assert!(docker_completions("c", "docker", "re")
            .iter()
            .any(|c| c.insert_text == "c restart "));
        // Without arguments they just open the module
        assert_eq!(
            parse_ex_command("docker", &reg),
            ExCommand::OpenModule("containers".into())
        );
        // Action completion works without asking Docker
        let comps = docker_completions("compose", "compose", "do");
        assert!(comps.iter().any(|c| c.insert_text == "compose down "));
        assert!(comps
            .iter()
            .all(|c| c.insert_text.starts_with("compose do")));
    }

    #[test]
    fn jump_labels_are_prefix_free() {
        assert_eq!(jump_labels(3), vec!["a", "s", "d"]);
        assert_eq!(jump_labels(26).len(), 26);
        for n in [27, 60, 200, 676, 1000] {
            let labels = jump_labels(n);
            assert_eq!(labels.len(), n.min(676));
            for a in &labels {
                let prefixed = labels.iter().filter(|b| b.starts_with(a.as_str())).count();
                assert_eq!(prefixed, 1, "{a} prefixes another label (n = {n})");
            }
        }
    }

    #[test]
    fn m_jumps_to_labelled_item() {
        let reg = ModuleRegistry::from_config(&Config::default());
        let mut vim = VimState {
            mode: VimMode::ModuleNormal,
            ..VimState::default()
        };
        vim.set_items(
            (0..40)
                .map(|i| ModuleItem::new(format!("i{i}"), format!("Item {i}")))
                .collect(),
            ModuleViewMode::List,
        );
        vim.selected = 10;
        assert_eq!(
            vim.handle_key(KeyInput::Char('m'), &reg, &[]),
            VimEffect::StartJump
        );
        vim.start_jump((0..30).collect());
        let VimMode::Jump { targets, .. } = vim.mode.clone() else {
            panic!("not in jump mode");
        };
        // The selection itself gets the first label, its neighbours the next ones
        assert_eq!(targets[0], ("a".to_string(), 10));
        let (label, pos) = targets.iter().find(|(l, _)| l.len() == 2).unwrap().clone();
        for c in label.chars() {
            vim.handle_key(KeyInput::Char(c), &reg, &[]);
        }
        assert_eq!(vim.mode, VimMode::ModuleNormal);
        assert_eq!(vim.selected, pos);

        // Esc cancels without moving
        vim.start_jump((0..30).collect());
        vim.handle_key(KeyInput::Escape, &reg, &[]);
        assert_eq!(vim.mode, VimMode::ModuleNormal);
        assert_eq!(vim.selected, pos);
    }

    #[test]
    fn confirm_is_y_slash_capital_n() {
        let reg = ModuleRegistry::from_config(&Config::default());
        let mut vim = VimState::default();
        let ask = |vim: &mut VimState| {
            vim.mode = VimMode::Confirm {
                prompt: "Remove web?".into(),
                action_id: "rm:web".into(),
            };
        };
        ask(&mut vim);
        // Enter takes the default answer: No
        assert_eq!(
            vim.handle_key(KeyInput::Enter, &reg, &[]),
            VimEffect::Redraw
        );
        assert_eq!(vim.mode, VimMode::ModuleNormal);
        ask(&mut vim);
        assert_eq!(
            vim.handle_key(KeyInput::Char('y'), &reg, &[]),
            VimEffect::ConfirmAction {
                action_id: "rm:web".into()
            }
        );
    }

    #[test]
    fn power_ex_command_parses_and_completes() {
        let reg = ModuleRegistry::from_config(&Config::default());
        assert_eq!(
            parse_ex_command("power", &reg),
            ExCommand::OpenModule("power".into())
        );
        assert_eq!(
            parse_ex_command("power saver", &reg),
            ExCommand::SetPowerProfile("saver".into())
        );
        assert_eq!(
            parse_ex_command("power-mode performance", &reg),
            ExCommand::SetPowerProfile("performance".into())
        );
        assert_eq!(
            parse_ex_command("power cycle", &reg),
            ExCommand::SetPowerProfile("cycle".into())
        );

        let comps = ex_command_completions("power ", &reg, &[]);
        assert!(comps.iter().any(|c| c.insert_text == "power power-saver"));
        assert!(comps.iter().any(|c| c.insert_text == "power balanced"));
        assert!(comps.iter().any(|c| c.insert_text == "power performance"));
        assert!(comps.iter().any(|c| c.insert_text == "power cycle"));
    }
}
