use crate::config::{Config, CustomBarWidgetConfig, RuntimeState, WeatherWallpaperConfig};
use crate::ipc::IpcRequest;
use crate::system::{audio, bluetooth, clock, display, hyprland, power, stats, weather, weather_scene, wifi};
use gtk4::glib;
use gtk4::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

/// Actions a bar widget can trigger back into the shell coordinator.
#[derive(Debug, Clone)]
pub enum BarAction {
    ToggleOverlay,
    OpenModule(String),
    ToggleWeatherPopover(String),
    ExecExCommand(String),
    RunShell(String),
}

pub struct BarWidgetContext {
    pub config: Config,
    /// Connector name of the monitor this bar is drawn on.
    pub connector: String,
    pub action_tx: async_channel::Sender<BarAction>,
}

/// Extensible trait for top/bottom bar widgets.
///
/// Implement this trait and register it in [`WidgetRegistry`] to add a custom Rust widget,
/// or declare a shell-powered widget in `config.yaml` under `bar.custom_widgets`.
pub trait BarWidget {
    fn id(&self) -> &str;
    fn build(&self, ctx: &BarWidgetContext) -> gtk4::Widget;
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct WorkspacePillState {
    id: i32,
    active: bool,
    occupied: bool,
}

fn compute_workspace_pills(
    workspaces: &[hyprland::HyprWorkspace],
    active_id: Option<i32>,
    fallback_active_id: Option<i32>,
) -> Vec<WorkspacePillState> {
    let mut ids: Vec<i32> = workspaces
        .iter()
        .filter(|w| w.id > 0)
        .map(|w| w.id)
        .collect();
    let mut effective_active = active_id.filter(|&id| id > 0);
    if let Some(active) = effective_active {
        if !ids.contains(&active) {
            ids.push(active);
        }
    } else if let Some(prev) = fallback_active_id.filter(|id| ids.contains(id)) {
        effective_active = Some(prev);
    }
    if ids.is_empty() {
        ids.push(1);
        effective_active = Some(1);
    }
    ids.sort_unstable();
    ids.dedup();

    ids.into_iter()
        .map(|id| {
            let active = Some(id) == effective_active;
            let occupied = !active && workspaces.iter().any(|w| w.id == id && w.windows > 0);
            WorkspacePillState {
                id,
                active,
                occupied,
            }
        })
        .collect()
}

/// Workspaces that live on `connector`. An empty connector means "unknown monitor": show all.
fn workspaces_on_monitor(
    workspaces: &[hyprland::HyprWorkspace],
    connector: &str,
) -> Vec<hyprland::HyprWorkspace> {
    if connector.is_empty() {
        return workspaces.to_vec();
    }
    workspaces
        .iter()
        .filter(|w| w.monitor == connector)
        .cloned()
        .collect()
}

fn set_css_class(widget: &impl IsA<gtk4::Widget>, class: &str, enabled: bool) {
    if enabled {
        if !widget.has_css_class(class) {
            widget.add_css_class(class);
        }
    } else if widget.has_css_class(class) {
        widget.remove_css_class(class);
    }
}

/// The workspace pills of one bar. Every bar only shows the workspaces that live on the monitor
/// it is drawn on.
struct WorkspaceBar {
    /// Connector name of the monitor this bar belongs to (empty when unknown).
    connector: String,
    container: gtk4::Box,
    last: RefCell<Option<Vec<WorkspacePillState>>>,
    generation: Rc<Cell<u64>>,
}

impl WorkspaceBar {
    fn new(connector: String) -> Rc<Self> {
        let container = gtk4::Box::new(gtk4::Orientation::Horizontal, 3);
        container.add_css_class("bar-workspaces");
        // Fixed-height row: every pill (active or not) shares the exact same vertical center.
        container.set_height_request(12);
        Rc::new(Self {
            connector,
            container,
            last: RefCell::new(None),
            generation: Rc::new(Cell::new(0)),
        })
    }

    fn update(&self, pills: Vec<WorkspacePillState>) {
        if self.last.borrow().as_ref() == Some(&pills) {
            return;
        }
        *self.last.borrow_mut() = Some(pills.clone());
        let gen = self.generation.get().wrapping_add(1);
        self.generation.set(gen);
        self.render(&pills, gen);
    }

    fn render(&self, pills: &[WorkspacePillState], gen: u64) {
        let container = &self.container;
        // Update pills in place (never rebuild them) so the CSS transitions animate
        // the active pill growing/shrinking and the colour changes.
        let mut existing: Vec<(i32, gtk4::Button)> = Vec::new();
        let mut child = container.first_child();
        while let Some(w) = child {
            child = w.next_sibling();
            let id = w
                .widget_name()
                .strip_prefix("ws-")
                .and_then(|n| n.parse::<i32>().ok());
            match (id, w.downcast::<gtk4::Button>()) {
                (Some(id), Ok(btn)) if pills.iter().any(|p| p.id == id) => existing.push((id, btn)),
                (_, Ok(btn)) => container.remove(&btn),
                (_, Err(w)) => container.remove(&w),
            }
        }

        // When a brand-new workspace becomes active while the previous active pill stays in
        // the bar, giving the new pill `.active` (40px) immediately causes the bar island to
        // jump +20px wider than its final width and then shrink back as the old pill collapses
        // 40->20px. Instead, insert the new pill at 20px (exact final island width) and swap
        // `.active` off the old pill and onto the new pill together on the next frame so both
        // animate in lockstep with constant island width.
        let old_active = existing
            .iter()
            .find(|(_, b)| b.has_css_class("active"))
            .cloned();
        let active_is_new = pills
            .iter()
            .find(|p| p.active)
            .is_some_and(|p| !existing.iter().any(|(id, _)| *id == p.id));
        let defer_active_swap = container.is_mapped() && active_is_new && old_active.is_some();

        let mut new_active_btn: Option<gtk4::Button> = None;
        let mut old_active_target_occupied = false;
        let mut prev: Option<gtk4::Button> = None;

        for pill in pills {
            let btn = match existing.iter().find(|(i, _)| *i == pill.id) {
                Some((_, b)) => {
                    let expected_prev = prev.as_ref().map(|p| p.upcast_ref::<gtk4::Widget>());
                    if b.prev_sibling().as_ref() != expected_prev {
                        container.reorder_child_after(b, prev.as_ref());
                    }
                    b.clone()
                }
                None => {
                    let btn = gtk4::Button::with_label(&pill.id.to_string());
                    btn.set_widget_name(&format!("ws-{}", pill.id));
                    btn.set_has_frame(false);
                    btn.set_focusable(false);
                    btn.add_css_class("ws-btn");
                    btn.set_valign(gtk4::Align::Center);
                    if let Some(lbl) = btn.child().and_then(|c| c.downcast::<gtk4::Label>().ok()) {
                        lbl.set_valign(gtk4::Align::Center);
                        lbl.set_vexpand(false);
                    }
                    let ws_id = pill.id;
                    btn.connect_clicked(move |_| {
                        let _ = hyprland::switch_workspace(ws_id);
                    });
                    container.insert_child_after(&btn, prev.as_ref());
                    btn
                }
            };

            if defer_active_swap {
                if pill.active {
                    set_css_class(&btn, "active", false);
                    set_css_class(&btn, "occupied", false);
                    new_active_btn = Some(btn.clone());
                } else if old_active.as_ref().is_some_and(|(id, _)| *id == pill.id) {
                    old_active_target_occupied = pill.occupied;
                } else {
                    set_css_class(&btn, "active", false);
                    set_css_class(&btn, "occupied", pill.occupied);
                }
            } else {
                set_css_class(&btn, "occupied", pill.occupied);
                set_css_class(&btn, "active", pill.active);
            }
            prev = Some(btn);
        }

        if defer_active_swap {
            if let (Some((_, old_btn)), Some(new_btn)) = (old_active, new_active_btn) {
                let old_weak = old_btn.downgrade();
                let new_weak = new_btn.downgrade();
                let ws_gen = Rc::clone(&self.generation);
                let laid_out = Cell::new(false);
                container.add_tick_callback(move |_, _| {
                    if ws_gen.get() != gen {
                        return glib::ControlFlow::Break;
                    }
                    if !laid_out.replace(true) {
                        // Let the current frame run LAYOUT so `new_btn` commits its initial
                        // 20px CSS style before starting the 20->40px transition.
                        return glib::ControlFlow::Continue;
                    }
                    if let Some(old_b) = old_weak.upgrade() {
                        set_css_class(&old_b, "active", false);
                        set_css_class(&old_b, "occupied", old_active_target_occupied);
                    }
                    if let Some(new_b) = new_weak.upgrade() {
                        set_css_class(&new_b, "occupied", false);
                        set_css_class(&new_b, "active", true);
                    }
                    glib::ControlFlow::Break
                });
            }
        }
    }
}

#[derive(Default)]
pub struct BuiltBarWidgets {
    workspaces_bars: Vec<Rc<WorkspaceBar>>,
    pub active_window_labels: Vec<gtk4::Label>,
    pub mode_labels: Vec<gtk4::Label>,
    refresh_rate_labels: Vec<(String, gtk4::Label)>,
    power_mode_pills: Vec<(gtk4::Button, gtk4::Label)>,
    battery_pills: Vec<(gtk4::Button, gtk4::Label)>,
    weather_pills: Vec<(gtk4::Button, gtk4::Label, WeatherWallpaperConfig)>,
}

impl BuiltBarWidgets {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn refresh_workspaces(&self) {
        if self.workspaces_bars.is_empty() {
            return;
        }
        let snapshot = hyprland::workspace_snapshot();
        let (workspaces, focused_active, active_by_monitor) = match snapshot {
            Some(snap) => (snap.workspaces, snap.active_id, snap.active_by_monitor),
            None => {
                // Keep existing pills on transient IPC hiccups; only fall back to `[1]` on init.
                if self
                    .workspaces_bars
                    .iter()
                    .all(|b| b.last.borrow().is_some())
                {
                    return;
                }
                (Vec::new(), Some(1), Vec::new())
            }
        };

        for bar in &self.workspaces_bars {
            let monitor_workspaces = workspaces_on_monitor(&workspaces, &bar.connector);
            let active_id = active_by_monitor
                .iter()
                .find(|(name, _)| name == &bar.connector)
                .map(|(_, id)| *id)
                .or_else(|| {
                    // Per-monitor data is unavailable entirely (older Hyprland, IPC hiccup) or the
                    // bar has no connector: fall back to the focused monitor's workspace. With
                    // partial data, a monitor showing a special workspace simply has no active
                    // pill; never borrow another monitor's workspace.
                    (active_by_monitor.is_empty() || bar.connector.is_empty())
                        .then_some(focused_active)
                        .flatten()
                });
            let prev_active_id = bar
                .last
                .borrow()
                .as_ref()
                .and_then(|v| v.iter().find(|p| p.active).map(|p| p.id));
            let pills = compute_workspace_pills(&monitor_workspaces, active_id, prev_active_id);
            bar.update(pills);
        }
    }

    pub fn refresh_display_info(&self) {
        if self.refresh_rate_labels.is_empty() {
            return;
        }
        let monitors = display::list_monitors();
        for (connector, label) in &self.refresh_rate_labels {
            let (text, tooltip) = refresh_rate_summary(&monitors, connector);
            label.set_text(&text);
            label.set_tooltip_text(Some(&tooltip));
        }
    }

    pub fn refresh_power_profile(&self) {
        for (btn, label) in &self.power_mode_pills {
            apply_power_mode_pill(btn, label);
        }
        for (btn, label) in &self.battery_pills {
            update_battery_pill(btn, label);
        }
    }

    pub fn refresh_weather(&self) {
        for (btn, label, cfg) in &self.weather_pills {
            update_weather_pill(btn, label, cfg);
        }
    }

    pub fn set_active_window(&self, title: &str) {
        for label in &self.active_window_labels {
            label.set_text(title);
        }
    }

    pub fn set_mode_label(&self, text: &str) {
        for label in &self.mode_labels {
            label.set_text(text);
        }
    }
}

/// Builds any built-in or `custom:<id>` bar widget by name.
pub fn build_widget_by_name(
    name: &str,
    ctx: &BarWidgetContext,
    handles: &mut BuiltBarWidgets,
) -> Option<gtk4::Widget> {
    if let Some(custom_id) = name.strip_prefix("custom:") {
        let custom_cfg = ctx
            .config
            .bar
            .custom_widgets
            .iter()
            .find(|w| w.id == custom_id)?;
        return Some(build_custom_widget(
            custom_cfg.clone(),
            ctx.action_tx.clone(),
        ));
    }

    match name {
        "mode_indicator" => Some(build_mode_indicator(ctx.action_tx.clone(), handles)),
        "workspaces" => Some(build_workspaces(handles, &ctx.connector)),
        "active_window" => Some(build_active_window(handles)),
        "clock" => Some(build_clock(ctx.config.bar.clock_format.clone())),
        "cpu" => Some(opens_monitor(build_cpu(), &ctx.action_tx)),
        "memory" | "ram" => Some(opens_monitor(build_memory(), &ctx.action_tx)),
        "storage" | "disk" => Some(opens_monitor(build_storage(), &ctx.action_tx)),
        "temp" | "temperature" => Some(opens_monitor(build_temp(), &ctx.action_tx)),
        "battery" => Some(build_battery(ctx.action_tx.clone(), handles)),
        "power_mode" | "power_profile" | "power" => {
            Some(build_power_mode(ctx.action_tx.clone(), handles))
        }
        "brightness" | "display" => Some(build_brightness(ctx.action_tx.clone())),
        "refresh_rate" | "refresh" | "hz" => Some(build_refresh_rate(ctx, handles)),
        "network" | "wifi" => Some(build_network(ctx.action_tx.clone())),
        "bluetooth" | "bt" => Some(build_bluetooth(ctx.action_tx.clone())),
        "audio" | "volume" => Some(build_audio(ctx.action_tx.clone())),
        "wallpaper" => Some(build_wallpaper(ctx.action_tx.clone())),
        "weather" => Some(build_weather(ctx, handles)),
        "timer" | "stopwatch" | "timers" => Some(build_timer(ctx)),
        "notifications" | "notification" | "notif" => Some(build_notifications(ctx)),
        "separator" | "sep" => {
            let lbl = gtk4::Label::new(Some("│"));
            lbl.add_css_class("bar-separator");
            Some(lbl.upcast())
        }
        _ => {
            // Check if user put the bare custom widget id without `custom:` prefix
            if let Some(custom_cfg) = ctx.config.bar.custom_widgets.iter().find(|w| w.id == name) {
                return Some(build_custom_widget(
                    custom_cfg.clone(),
                    ctx.action_tx.clone(),
                ));
            }
            None
        }
    }
}

fn make_clickable_pill(
    label: &gtk4::Label,
    action_tx: async_channel::Sender<BarAction>,
    action: BarAction,
) -> gtk4::Button {
    let btn = gtk4::Button::new();
    btn.add_css_class("bar-button");
    btn.set_has_frame(false);
    btn.set_focusable(false);
    btn.set_valign(gtk4::Align::Center);
    label.set_valign(gtk4::Align::Center);
    label.set_vexpand(false);
    btn.set_child(Some(label));
    btn.connect_clicked(move |_| {
        let _ = action_tx.send_blocking(action.clone());
    });
    btn
}

/// Makes a stats pill (CPU, memory, disk, temperature) open the system monitor when clicked.
fn opens_monitor(
    widget: gtk4::Widget,
    action_tx: &async_channel::Sender<BarAction>,
) -> gtk4::Widget {
    match widget.downcast::<gtk4::Label>() {
        Ok(label) => make_clickable_pill(
            &label,
            action_tx.clone(),
            BarAction::OpenModule("monitor".to_string()),
        )
        .upcast(),
        Err(widget) => widget,
    }
}

fn build_mode_indicator(
    action_tx: async_channel::Sender<BarAction>,
    handles: &mut BuiltBarWidgets,
) -> gtk4::Widget {
    let label = gtk4::Label::new(Some(" VIM"));
    label.add_css_class("bar-mode-pill");
    handles.mode_labels.push(label.clone());
    make_clickable_pill(&label, action_tx, BarAction::ToggleOverlay).upcast()
}

fn build_workspaces(handles: &mut BuiltBarWidgets, connector: &str) -> gtk4::Widget {
    let bar = WorkspaceBar::new(connector.to_string());
    let widget = bar.container.clone().upcast();
    handles.workspaces_bars.push(bar);
    widget
}

fn build_active_window(handles: &mut BuiltBarWidgets) -> gtk4::Widget {
    let title = hyprland::active_window_title();
    let label = gtk4::Label::new(Some(&title));
    label.add_css_class("bar-active-window");
    label.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    label.set_max_width_chars(38);
    handles.active_window_labels.push(label.clone());
    label.upcast()
}

fn build_clock(format: String) -> gtk4::Widget {
    let label = gtk4::Label::new(None);
    label.add_css_class("bar-clock");

    let update = {
        let label = label.clone();
        let format = format.clone();
        move || {
            let now = chrono::Local::now();
            label.set_text(&now.format(&format).to_string());
        }
    };
    update();

    let label_weak = label.downgrade();
    glib::timeout_add_seconds_local(1, move || {
        let Some(lbl) = label_weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        let now = chrono::Local::now();
        lbl.set_text(&now.format(&format).to_string());
        glib::ControlFlow::Continue
    });

    label.upcast()
}

/// Running timers and the stopwatch; hidden while neither is in use. Click opens the module.
fn build_timer(ctx: &BarWidgetContext) -> gtk4::Widget {
    clock::set_config(&ctx.config.clock);
    let label = gtk4::Label::new(None);
    label.add_css_class("bar-pill");
    let btn = make_clickable_pill(
        &label,
        ctx.action_tx.clone(),
        BarAction::OpenModule("clock".to_string()),
    );

    let update = {
        let btn = btn.downgrade();
        let label = label.downgrade();
        move || {
            let (Some(btn), Some(label)) = (btn.upgrade(), label.upgrade()) else {
                return glib::ControlFlow::Break;
            };
            let (text, tooltip, alert) = timer_widget_text();
            btn.set_visible(!text.is_empty());
            label.set_text(&text);
            label.set_tooltip_text(tooltip.as_deref());
            set_css_class(&label, "timer-done", alert);
            glib::ControlFlow::Continue
        }
    };
    update();
    glib::timeout_add_local(Duration::from_millis(500), update);
    btn.upcast()
}

/// Bell with the number of unread notifications (a crossed-out bell in do not disturb).
/// Click opens the notification center.
fn build_notifications(ctx: &BarWidgetContext) -> gtk4::Widget {
    use crate::system::notifications as store;
    let label = gtk4::Label::new(None);
    label.add_css_class("bar-pill");
    let btn = make_clickable_pill(
        &label,
        ctx.action_tx.clone(),
        BarAction::OpenModule("notifications".to_string()),
    );
    let last = std::cell::Cell::new(u64::MAX);
    let update = {
        let label = label.downgrade();
        move || {
            let Some(label) = label.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let generation = store::generation();
            if last.replace(generation) == generation {
                return glib::ControlFlow::Continue;
            }
            let unread = store::unread();
            let dnd = store::dnd();
            let text = match (dnd, unread) {
                (true, 0) => "󰂛".to_string(),
                (true, n) => format!("󰂛 {n}"),
                (false, 0) => "󰂚".to_string(),
                (false, n) => format!("󰂞 {n}"),
            };
            label.set_text(&text);
            label.set_tooltip_text(Some(&match (dnd, unread) {
                (true, _) => format!("Do not disturb · {unread} unread"),
                (false, 0) => "No new notifications".to_string(),
                (false, n) => format!("{n} new notification{}", if n == 1 { "" } else { "s" }),
            }));
            set_css_class(&label, "notif-unread", unread > 0 && !dnd);
            glib::ControlFlow::Continue
        }
    };
    update();
    glib::timeout_add_local(Duration::from_millis(500), update);
    btn.upcast()
}

/// The soonest running timer (`+N` more), a rung timer, and/or the running stopwatch.
fn timer_widget_text() -> (String, Option<String>, bool) {
    let timers = clock::timers();
    let mut parts = Vec::new();
    let mut tips = Vec::new();
    let mut alert = false;

    let mut running: Vec<_> = timers
        .iter()
        .filter(|t| t.state() == clock::TimerState::Running)
        .collect();
    running.sort_by_key(|t| t.remaining());
    if let Some(first) = running.first() {
        let more = if running.len() > 1 {
            format!(" +{}", running.len() - 1)
        } else {
            String::new()
        };
        parts.push(format!("󰔛 {}{more}", clock::format_hms(first.remaining())));
    } else if let Some(done) = timers.iter().find(|t| t.done) {
        parts.push(format!("󰀠 {}", done.name()));
        alert = true;
    } else if let Some(paused) = timers
        .iter()
        .find(|t| t.state() == clock::TimerState::Paused)
    {
        parts.push(format!("󰏤 {}", clock::format_hms(paused.remaining())));
    }
    for t in &timers {
        let state = match t.state() {
            clock::TimerState::Running => clock::format_hms(t.remaining()),
            clock::TimerState::Paused => format!("{} (paused)", clock::format_hms(t.remaining())),
            clock::TimerState::Done => "done".to_string(),
        };
        tips.push(format!("{}: {state}", t.name()));
    }

    let sw = clock::stopwatch();
    if sw.running() {
        parts.push(format!(
            "󱎫 {}",
            clock::format_stopwatch(sw.elapsed(), false)
        ));
    }
    if !sw.elapsed().is_zero() {
        tips.push(format!(
            "Stopwatch: {}{}",
            clock::format_stopwatch(sw.elapsed(), true),
            if sw.running() { "" } else { " (paused)" }
        ));
    }
    let tooltip = (!tips.is_empty()).then(|| tips.join("\n"));
    (parts.join("  "), tooltip, alert)
}
/// Schedules `tick` on the GTK main loop every `base_secs * power::poll_scale()`, re-reading the
/// active power-mode scale after each firing. Stops when `tick()` returns `false`.
fn schedule_power_aware_seconds<F>(base_secs: u32, tick: F)
where
    F: FnMut() -> bool + 'static,
{
    fn arm(base_secs: u32, tick: Rc<RefCell<dyn FnMut() -> bool>>) {
        let delay = base_secs.saturating_mul(power::poll_scale()).max(1);
        glib::timeout_add_seconds_local_once(delay, move || {
            let keep_going = (tick.borrow_mut())();
            if keep_going {
                arm(base_secs, tick);
            }
        });
    }
    arm(base_secs, Rc::new(RefCell::new(tick)));
}

fn build_cpu() -> gtk4::Widget {
    let label = gtk4::Label::new(Some("  --%"));
    label.add_css_class("bar-pill");
    let prev = Rc::new(RefCell::new(stats::read_cpu_snapshot()));

    let label_weak = label.downgrade();
    schedule_power_aware_seconds(2, move || {
        let Some(lbl) = label_weak.upgrade() else {
            return false;
        };
        if let Some(curr) = stats::read_cpu_snapshot() {
            if let Some(old) = prev.borrow().as_ref() {
                let pct = stats::cpu_usage_percent(old, &curr);
                lbl.set_text(&format!("  {pct}%"));
                lbl.remove_css_class("bar-warn");
                lbl.remove_css_class("bar-danger");
                if pct >= 90 {
                    lbl.add_css_class("bar-danger");
                } else if pct >= 75 {
                    lbl.add_css_class("bar-warn");
                }
            }
            *prev.borrow_mut() = Some(curr);
        }
        true
    });

    label.upcast()
}

fn build_memory() -> gtk4::Widget {
    let label = gtk4::Label::new(Some("  --%"));
    label.add_css_class("bar-pill");

    let update_once = |lbl: &gtk4::Label| {
        if let Some(mem) = stats::read_memory_stats() {
            lbl.set_text(&format!("  {}%", mem.percent));
            lbl.set_tooltip_text(Some(&format!(
                "{:.1} / {:.1} GiB",
                mem.used_gib, mem.total_gib
            )));
            lbl.remove_css_class("bar-warn");
            lbl.remove_css_class("bar-danger");
            if mem.percent >= 90 {
                lbl.add_css_class("bar-danger");
            } else if mem.percent >= 80 {
                lbl.add_css_class("bar-warn");
            }
        }
    };
    update_once(&label);

    let label_weak = label.downgrade();
    schedule_power_aware_seconds(3, move || {
        let Some(lbl) = label_weak.upgrade() else {
            return false;
        };
        update_once(&lbl);
        true
    });

    label.upcast()
}

fn build_storage() -> gtk4::Widget {
    let label = gtk4::Label::new(Some("  --%"));
    label.add_css_class("bar-pill");
    spawn_polled_label(&label, Duration::from_secs(15), || {
        if let Some(st) = stats::read_storage_stats() {
            let cls = if st.percent >= 92 {
                Some("bar-danger".to_string())
            } else if st.percent >= 85 {
                Some("bar-warn".to_string())
            } else {
                None
            };
            (
                format!("  {}%", st.percent),
                Some(format!("{:.1} / {:.1} GiB", st.used_gib, st.total_gib)),
                cls,
            )
        } else {
            ("  --%".to_string(), None, None)
        }
    });
    label.upcast()
}

fn build_temp() -> gtk4::Widget {
    let label = gtk4::Label::new(Some(" --°C"));
    label.add_css_class("bar-pill");

    let update_once = |lbl: &gtk4::Label| {
        if let Some(temp) = stats::read_cpu_temp_celsius() {
            let rounded = temp.round() as i32;
            lbl.set_text(&format!(" {rounded}°C"));
            lbl.remove_css_class("bar-warn");
            lbl.remove_css_class("bar-danger");
            if rounded >= 90 {
                lbl.add_css_class("bar-danger");
            } else if rounded >= 78 {
                lbl.add_css_class("bar-warn");
            }
        }
    };
    update_once(&label);

    let label_weak = label.downgrade();
    schedule_power_aware_seconds(3, move || {
        let Some(lbl) = label_weak.upgrade() else {
            return false;
        };
        update_once(&lbl);
        true
    });

    label.upcast()
}

fn update_battery_pill(btn: &gtk4::Button, lbl: &gtk4::Label) {
    const ICONS_CHARGING: &[&str] = &["󰢟", "󰢜", "󰂆", "󰂇", "󰂈", "󰢝", "󰂉", "󰢞", "󰂊", "󰂋", "󰂅"];
    const ICONS_DISCHARGING: &[&str] = &["󰂎", "󱊡", "󰁻", "󰁼", "󰁽", "󰁾", "󰁿", "󰂀", "󰂁", "󰂂", "󰁹"];

    if let Some(bat) = stats::read_battery_stats() {
        let idx = ((bat.percent as usize).saturating_add(9) / 10).min(10);
        let icon = if bat.charging {
            ICONS_CHARGING[idx]
        } else {
            ICONS_DISCHARGING[idx]
        };
        btn.set_visible(true);
        lbl.set_text(&format!("{icon} {}%", bat.percent));
        let mut tip = format!("{} ({}%)", bat.status, bat.percent);
        if let Some(profile) = power::cached_profile() {
            tip.push_str(&format!("\nPower mode: {}", profile.label()));
        }
        tip.push_str("\nClick to open Power");
        btn.set_tooltip_text(Some(&tip));
        lbl.remove_css_class("bar-warn");
        lbl.remove_css_class("bar-danger");
        lbl.remove_css_class("bar-crit");
        if !bat.charging && bat.percent < 10 {
            lbl.add_css_class("bar-crit");
        } else if !bat.charging && bat.percent < 15 {
            lbl.add_css_class("bar-danger");
        } else if !bat.charging && bat.percent < 30 {
            lbl.add_css_class("bar-warn");
        }
    } else {
        btn.set_visible(false);
    }
}

fn build_battery(
    action_tx: async_channel::Sender<BarAction>,
    handles: &mut BuiltBarWidgets,
) -> gtk4::Widget {
    let label = gtk4::Label::new(None);
    label.add_css_class("bar-pill");
    let btn = make_clickable_pill(
        &label,
        action_tx,
        BarAction::OpenModule("power".to_string()),
    );
    update_battery_pill(&btn, &label);
    handles.battery_pills.push((btn.clone(), label.clone()));

    let btn_weak = btn.downgrade();
    let label_weak = label.downgrade();
    schedule_power_aware_seconds(10, move || {
        let (Some(b), Some(lbl)) = (btn_weak.upgrade(), label_weak.upgrade()) else {
            return false;
        };
        update_battery_pill(&b, &lbl);
        true
    });

    btn.upcast()
}

fn apply_power_mode_pill(btn: &gtk4::Button, lbl: &gtk4::Label) {
    let Some(profile) = power::cached_profile() else {
        btn.set_visible(false);
        return;
    };
    btn.set_visible(true);
    lbl.set_text(&format!("{} {}", profile.icon(), profile.short_label()));
    lbl.remove_css_class("bar-power-saver");
    lbl.remove_css_class("bar-power-perf");
    match profile {
        power::PowerProfile::PowerSaver => lbl.add_css_class("bar-power-saver"),
        power::PowerProfile::Balanced => {}
        power::PowerProfile::Performance => lbl.add_css_class("bar-power-perf"),
    }
    let note = if power::is_power_saving() {
        "\nShell saving power (live wallpaper paused, animations off)"
    } else {
        ""
    };
    btn.set_tooltip_text(Some(&format!(
        "Power mode: {}{note}\nLeft-click to cycle · Right-click to open Power",
        profile.label()
    )));
}

fn build_power_mode(
    action_tx: async_channel::Sender<BarAction>,
    handles: &mut BuiltBarWidgets,
) -> gtk4::Widget {
    let label = gtk4::Label::new(None);
    label.add_css_class("bar-pill");
    let btn = make_clickable_pill(
        &label,
        action_tx.clone(),
        BarAction::ExecExCommand("power cycle".to_string()),
    );
    let rclick = gtk4::GestureClick::new();
    rclick.set_button(3);
    rclick.connect_released(move |_, _, _, _| {
        let _ = action_tx.try_send(BarAction::OpenModule("power".to_string()));
    });
    btn.add_controller(rclick);

    apply_power_mode_pill(&btn, &label);
    handles.power_mode_pills.push((btn.clone(), label));
    btn.upcast()
}

fn build_network(action_tx: async_channel::Sender<BarAction>) -> gtk4::Widget {
    let label = gtk4::Label::new(Some("󰤨 ..."));
    label.add_css_class("bar-pill");
    let (wake_tx, wake_rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || wifi::watch_changes(wake_tx));
    spawn_polled_label_with_wake(&label, Duration::from_secs(5), Some(wake_rx), || {
        let (icon, name) = wifi::active_network_summary();
        let vpns = wifi::active_vpn_names();
        if vpns.is_empty() {
            (format!("{icon} {name}"), None, None)
        } else {
            // Swap the link icon for a VPN variant: locked wifi, or the VPN glyph otherwise.
            let icon = if icon == "󰤨" { "󰤪" } else { "󰖂" };
            (
                format!("{icon} {name}"),
                Some(format!("VPN: {}", vpns.join(", "))),
                None,
            )
        }
    });
    make_clickable_pill(&label, action_tx, BarAction::OpenModule("wifi".to_string())).upcast()
}

fn build_bluetooth(action_tx: async_channel::Sender<BarAction>) -> gtk4::Widget {
    let label = gtk4::Label::new(Some("󰂯 ..."));
    label.add_css_class("bar-pill");
    spawn_polled_label(&label, Duration::from_secs(6), || {
        let (icon, status) = bluetooth::summary();
        (format!("{icon} {status}"), None, None)
    });
    make_clickable_pill(
        &label,
        action_tx,
        BarAction::OpenModule("bluetooth".to_string()),
    )
    .upcast()
}

fn build_brightness(action_tx: async_channel::Sender<BarAction>) -> gtk4::Widget {
    let label = gtk4::Label::new(Some("󰃠 --%"));
    label.add_css_class("bar-pill");
    spawn_polled_label(&label, Duration::from_secs(3), || {
        if let Some(pct) = display::get_brightness_pct() {
            (
                format!("󰃠 {pct}%"),
                Some("Open Display Settings".to_string()),
                None,
            )
        } else {
            (
                "󰍹".to_string(),
                Some("Open Display Settings".to_string()),
                None,
            )
        }
    });
    make_clickable_pill(
        &label,
        action_tx,
        BarAction::OpenModule("display".to_string()),
    )
    .upcast()
}

fn refresh_rate_summary(monitors: &[hyprland::HyprMonitor], connector: &str) -> (String, String) {
    let target = if !connector.is_empty() {
        monitors.iter().find(|m| m.name == connector)
    } else {
        None
    }
    .or_else(|| monitors.iter().find(|m| m.focused && !m.disabled))
    .or_else(|| monitors.iter().find(|m| !m.disabled))
    .or_else(|| monitors.first());

    if let Some(mon) = target {
        let hz = mon.refresh_rate.round() as u32;
        let vrr = if mon.vrr { " · VRR active" } else { "" };
        (
            format!("󰓅 {hz} Hz"),
            format!(
                "{} · {}×{} @ {:.2} Hz{vrr}\nClick to open Display Settings",
                mon.name, mon.width, mon.height, mon.refresh_rate
            ),
        )
    } else {
        (
            "󰓅 -- Hz".to_string(),
            "Refresh rate unavailable\nClick to open Display Settings".to_string(),
        )
    }
}

fn build_refresh_rate(ctx: &BarWidgetContext, handles: &mut BuiltBarWidgets) -> gtk4::Widget {
    let label = gtk4::Label::new(Some("󰓅 -- Hz"));
    label.add_css_class("bar-pill");
    let connector = ctx.connector.clone();
    handles
        .refresh_rate_labels
        .push((connector.clone(), label.clone()));

    spawn_polled_label(&label, Duration::from_secs(4), move || {
        let monitors = display::list_monitors();
        let (text, tooltip) = refresh_rate_summary(&monitors, &connector);
        (text, Some(tooltip), None)
    });

    make_clickable_pill(
        &label,
        ctx.action_tx.clone(),
        BarAction::OpenModule("display".to_string()),
    )
    .upcast()
}

fn build_audio(action_tx: async_channel::Sender<BarAction>) -> gtk4::Widget {
    let label = gtk4::Label::new(Some("󰕾 --"));
    label.add_css_class("bar-pill");
    spawn_polled_label(&label, Duration::from_secs(2), || {
        let (icon, text, muted) = audio::default_sink_summary();
        let cls = if muted {
            Some("bar-muted".to_string())
        } else {
            None
        };
        (format!("{icon} {text}"), None, cls)
    });
    make_clickable_pill(
        &label,
        action_tx,
        BarAction::OpenModule("audio".to_string()),
    )
    .upcast()
}

fn build_wallpaper(action_tx: async_channel::Sender<BarAction>) -> gtk4::Widget {
    let label = gtk4::Label::new(Some("󰸉"));
    label.add_css_class("bar-pill");
    spawn_polled_label(&label, Duration::from_secs(5), || {
        let state = RuntimeState::load();
        let name = state
            .active_wallpaper
            .as_deref()
            .map(|id| {
                if let Some(scene) = weather_scene::WeatherSceneId::parse(id) {
                    scene.name()
                } else {
                    id.rsplit('/').next().unwrap_or("Wallpaper")
                }
            })
            .unwrap_or("Wallpaper");
        (format!("󰸉 {name}"), None, None)
    });
    make_clickable_pill(
        &label,
        action_tx,
        BarAction::OpenModule("wallpaper".to_string()),
    )
    .upcast()
}

fn update_weather_pill(
    btn: &gtk4::Button,
    lbl: &gtk4::Label,
    cfg: &WeatherWallpaperConfig,
) {
    if !cfg.enabled {
        btn.set_visible(false);
        return;
    }
    btn.set_visible(true);
    let eff = weather::effective_weather(cfg);
    let temp = cfg.temp_unit.format(eff.temp_c);
    let text = if eff.has_live_data || eff.is_preview {
        format!("{} {temp}", eff.icon())
    } else {
        format!("{} --°", eff.icon())
    };
    lbl.set_text(&text);

    if eff.is_preview {
        lbl.add_css_class("bar-weather-preview");
    } else {
        lbl.remove_css_class("bar-weather-preview");
    }

    let mut tip = format!(
        "{}\n{} · {}\nFeels like {} · Wind {} km/h · Humidity {}%",
        eff.location_name,
        eff.condition.label(),
        temp,
        cfg.temp_unit.format(eff.apparent_temp_c),
        eff.wind_kmh.round() as i32,
        eff.humidity
    );
    if let Some(preview_lbl) = eff.preview_label {
        tip.push_str(&format!("\nPreviewing: {preview_lbl}"));
    }
    tip.push_str("\nLeft-click: live weather preview\nRight-click: Wallpapers → Weather");
    btn.set_tooltip_text(Some(&tip));
}

fn build_weather(ctx: &BarWidgetContext, handles: &mut BuiltBarWidgets) -> gtk4::Widget {
    let label = gtk4::Label::new(Some("󰖕 --°"));
    label.add_css_class("bar-pill");
    label.add_css_class("bar-weather");

    let wcfg = ctx.config.wallpaper.weather.clone();
    let btn = make_clickable_pill(
        &label,
        ctx.action_tx.clone(),
        BarAction::ToggleWeatherPopover(ctx.connector.clone()),
    );

    // Right-click opens Wallpapers -> Weather directly in the command overlay.
    let rclick = gtk4::GestureClick::builder().button(3).build();
    let tx_r = ctx.action_tx.clone();
    rclick.connect_released(move |_, _, _, _| {
        let _ = tx_r.send_blocking(BarAction::ExecExCommand("weather".to_string()));
    });
    btn.add_controller(rclick);

    update_weather_pill(&btn, &label, &wcfg);
    handles
        .weather_pills
        .push((btn.clone(), label.clone(), wcfg.clone()));

    let btn_weak = btn.downgrade();
    let lbl_weak = label.downgrade();
    let last_gen = Cell::new(weather::generation());
    glib::timeout_add_seconds_local(2, move || {
        let (Some(b), Some(l)) = (btn_weak.upgrade(), lbl_weak.upgrade()) else {
            return glib::ControlFlow::Break;
        };
        let gen = weather::generation();
        if last_gen.replace(gen) != gen {
            update_weather_pill(&b, &l, &wcfg);
        }
        glib::ControlFlow::Continue
    });

    btn.upcast()
}

fn build_custom_widget(
    cfg: CustomBarWidgetConfig,
    action_tx: async_channel::Sender<BarAction>,
) -> gtk4::Widget {
    let label = gtk4::Label::new(Some(if cfg.icon.is_empty() {
        "..."
    } else {
        &cfg.icon
    }));
    label.add_css_class("bar-pill");

    let interval = Duration::from_millis(cfg.interval_ms.max(500));
    let exec = cfg.exec.clone();
    let icon = cfg.icon.clone();
    let is_json = cfg.json;

    spawn_polled_label(&label, interval, move || {
        let out = crate::system::run_cmd("sh", &["-c", &exec]).unwrap_or_default();
        let trimmed = out.trim();
        if is_json {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
                let text = val
                    .get("text")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let tooltip = val
                    .get("tooltip")
                    .and_then(|v| v.as_str())
                    .map(String::from);
                let class = val.get("class").and_then(|v| v.as_str()).map(String::from);
                let display = if icon.is_empty() {
                    text
                } else {
                    format!("{icon} {text}")
                };
                return (display, tooltip, class);
            }
        }
        let display = if icon.is_empty() {
            trimmed.to_string()
        } else {
            format!("{icon} {trimmed}")
        };
        (display, None, None)
    });

    if let Some(on_click) = cfg.on_click {
        let action = if let Some(module) = on_click.strip_prefix("open:") {
            BarAction::OpenModule(module.trim().to_string())
        } else if let Some(cmd) = on_click.strip_prefix("cmd:") {
            BarAction::ExecExCommand(cmd.trim().to_string())
        } else {
            BarAction::RunShell(on_click)
        };
        make_clickable_pill(&label, action_tx, action).upcast()
    } else {
        label.upcast()
    }
}

/// Runs a blocking producer on a background thread on a timer and safely updates the GTK label.
fn spawn_polled_label<F>(label: &gtk4::Label, interval: Duration, producer: F)
where
    F: Fn() -> (String, Option<String>, Option<String>) + Send + Sync + 'static,
{
    spawn_polled_label_with_wake(label, interval, None, producer);
}

/// Like [`spawn_polled_label`], but `wake` can trigger an immediate refresh between polls.
fn spawn_polled_label_with_wake<F>(
    label: &gtk4::Label,
    interval: Duration,
    wake: Option<std::sync::mpsc::Receiver<()>>,
    producer: F,
) where
    F: Fn() -> (String, Option<String>, Option<String>) + Send + Sync + 'static,
{
    let (tx, rx) = async_channel::bounded::<(String, Option<String>, Option<String>)>(4);
    let label_weak = label.downgrade();

    std::thread::spawn(move || loop {
        let value = producer();
        if tx.send_blocking(value).is_err() {
            break;
        }
        let wait = interval.saturating_mul(power::poll_scale());
        match &wake {
            Some(wake) => {
                if let Ok(()) = wake.recv_timeout(wait) {
                    // Events come in bursts during a transition; settle, then coalesce.
                    std::thread::sleep(Duration::from_millis(150));
                    while wake.try_recv().is_ok() {}
                }
            }
            None => std::thread::sleep(wait),
        }
    });

    glib::MainContext::default().spawn_local(async move {
        let mut last_class: Option<String> = None;
        while let Ok((text, tooltip, class)) = rx.recv().await {
            let Some(lbl) = label_weak.upgrade() else {
                break;
            };
            lbl.set_text(&text);
            lbl.set_tooltip_text(tooltip.as_deref());
            if let Some(old) = last_class.take() {
                lbl.remove_css_class(&old);
            }
            if let Some(cls) = class {
                lbl.add_css_class(&cls);
                last_class = Some(cls);
            }
        }
    });
}

/// Converts a `BarAction` to an `IpcRequest` when applicable.
pub fn bar_action_to_ipc(action: BarAction) -> Option<IpcRequest> {
    match action {
        BarAction::ToggleOverlay => Some(IpcRequest::Toggle),
        BarAction::OpenModule(module) => Some(IpcRequest::Open { module }),
        BarAction::ToggleWeatherPopover(monitor) => Some(IpcRequest::WeatherPopover {
            monitor: (!monitor.is_empty()).then_some(monitor),
        }),
        BarAction::ExecExCommand(command) => Some(IpcRequest::Exec { command }),
        BarAction::RunShell(cmd) => {
            let _ = crate::system::spawn_shell_detached(&cmd);
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::hyprland::HyprWorkspace;

    fn ws(id: i32, windows: u32) -> HyprWorkspace {
        HyprWorkspace {
            id,
            name: id.to_string(),
            windows,
            monitor: "eDP-1".to_string(),
        }
    }

    #[test]
    fn computes_sorted_pills_with_new_active_workspace() {
        let workspaces = vec![ws(10, 1), ws(1, 2), ws(4, 1)];
        let pills = compute_workspace_pills(&workspaces, Some(3), Some(10));
        assert_eq!(
            pills,
            vec![
                WorkspacePillState {
                    id: 1,
                    active: false,
                    occupied: true,
                },
                WorkspacePillState {
                    id: 3,
                    active: true,
                    occupied: false,
                },
                WorkspacePillState {
                    id: 4,
                    active: false,
                    occupied: true,
                },
                WorkspacePillState {
                    id: 10,
                    active: false,
                    occupied: true,
                },
            ]
        );
    }

    #[test]
    fn preserves_previous_active_when_active_id_is_none() {
        let workspaces = vec![ws(1, 2), ws(10, 1)];
        let pills = compute_workspace_pills(&workspaces, None, Some(10));
        assert_eq!(
            pills,
            vec![
                WorkspacePillState {
                    id: 1,
                    active: false,
                    occupied: true,
                },
                WorkspacePillState {
                    id: 10,
                    active: true,
                    occupied: false,
                },
            ]
        );
    }

    #[test]
    fn opening_window_on_active_workspace_does_not_change_pill_state() {
        let before = compute_workspace_pills(&[ws(1, 2), ws(3, 0)], Some(3), Some(1));
        let after = compute_workspace_pills(&[ws(1, 2), ws(3, 1)], Some(3), Some(3));
        assert_eq!(before, after);
    }

    #[test]
    fn falls_back_to_workspace_one_when_empty() {
        let pills = compute_workspace_pills(&[], None, None);
        assert_eq!(
            pills,
            vec![WorkspacePillState {
                id: 1,
                active: true,
                occupied: false,
            }]
        );
    }

    #[test]
    fn filters_workspaces_to_the_bars_own_monitor() {
        let mut other = ws(5, 1);
        other.monitor = "HDMI-A-1".to_string();
        let workspaces = vec![ws(1, 2), ws(2, 0), other];

        let ids = |monitor: &str| -> Vec<i32> {
            let own = workspaces_on_monitor(&workspaces, monitor);
            compute_workspace_pills(&own, None, None)
                .into_iter()
                .map(|p| p.id)
                .collect()
        };

        assert_eq!(ids("eDP-1"), vec![1, 2]);
        assert_eq!(ids("HDMI-A-1"), vec![5]);
        // An unknown connector keeps the old behaviour and shows every workspace.
        assert_eq!(ids(""), vec![1, 2, 5]);
    }

    #[test]
    fn refresh_rate_summary_matches_bar_monitor_and_falls_back() {
        let mk =
            |id: i32, name: &str, hz: f64, focused: bool, vrr: bool| -> hyprland::HyprMonitor {
                serde_json::from_value(serde_json::json!({
                    "id": id,
                    "name": name,
                    "width": 1920,
                    "height": 1080,
                    "refreshRate": hz,
                    "x": 0,
                    "y": 0,
                    "scale": 1.0,
                    "focused": focused,
                    "vrr": vrr,
                    "disabled": false
                }))
                .unwrap()
            };
        let mons = vec![
            mk(0, "eDP-1", 120.0, true, false),
            mk(1, "DP-4", 143.98, false, true),
        ];

        let (text, tip) = refresh_rate_summary(&mons, "DP-4");
        assert_eq!(text, "󰓅 144 Hz");
        assert!(tip.contains("DP-4") && tip.contains("VRR active"));

        let (fallback_text, _) = refresh_rate_summary(&mons, "");
        assert_eq!(fallback_text, "󰓅 120 Hz");

        let (empty_text, _) = refresh_rate_summary(&[], "eDP-1");
        assert_eq!(empty_text, "󰓅 -- Hz");
    }
}
