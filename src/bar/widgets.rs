use crate::config::{Config, CustomBarWidgetConfig, RuntimeState};
use crate::ipc::IpcRequest;
use crate::system::{audio, bluetooth, display, hyprland, stats, wifi};
use gtk4::glib;
use gtk4::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

/// Actions a bar widget can trigger back into the shell coordinator.
#[derive(Debug, Clone)]
pub enum BarAction {
    ToggleOverlay,
    OpenModule(String),
    ExecExCommand(String),
    RunShell(String),
}

pub struct BarWidgetContext {
    pub config: Config,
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

#[derive(Default)]
pub struct BuiltBarWidgets {
    pub workspaces_boxes: Vec<gtk4::Box>,
    pub active_window_labels: Vec<gtk4::Label>,
    pub mode_labels: Vec<gtk4::Label>,
}

impl BuiltBarWidgets {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn refresh_workspaces(&self) {
        let workspaces = hyprland::list_workspaces();
        let active_id = hyprland::active_workspace_id();
        for container in &self.workspaces_boxes {
            // Show active & existing Hyprland workspaces (matching Quickshell Workspaces.qml)
            let mut ids: Vec<i32> = workspaces.iter().map(|w| w.id).collect();
            if !ids.contains(&active_id) && active_id > 0 {
                ids.push(active_id);
            }
            if ids.is_empty() {
                ids.push(1);
            }
            ids.sort_unstable();
            ids.dedup();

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
                    (Some(id), Ok(btn)) if ids.contains(&id) => existing.push((id, btn)),
                    (_, Ok(btn)) => container.remove(&btn),
                    (_, Err(w)) => container.remove(&w),
                }
            }

            let mut prev: Option<gtk4::Button> = None;
            for id in ids {
                let occupied = workspaces.iter().any(|w| w.id == id && w.windows > 0);
                let is_active = id == active_id;
                let btn = match existing.iter().find(|(i, _)| *i == id) {
                    Some((_, b)) => b.clone(),
                    None => {
                        let btn = gtk4::Button::with_label(&id.to_string());
                        btn.set_widget_name(&format!("ws-{id}"));
                        btn.add_css_class("ws-btn");
                        btn.set_valign(gtk4::Align::Fill);
                        btn.connect_clicked(move |_| {
                            let _ = hyprland::switch_workspace(id);
                        });
                        container.append(&btn);
                        btn
                    }
                };
                if is_active {
                    btn.remove_css_class("occupied");
                    btn.add_css_class("active");
                } else {
                    btn.remove_css_class("active");
                    if occupied {
                        btn.add_css_class("occupied");
                    } else {
                        btn.remove_css_class("occupied");
                    }
                }
                container.reorder_child_after(&btn, prev.as_ref());
                prev = Some(btn);
            }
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
        "workspaces" => Some(build_workspaces(handles)),
        "active_window" => Some(build_active_window(handles)),
        "clock" => Some(build_clock(ctx.config.bar.clock_format.clone())),
        "cpu" => Some(build_cpu()),
        "memory" | "ram" => Some(build_memory()),
        "storage" | "disk" => Some(build_storage()),
        "temp" | "temperature" => Some(build_temp()),
        "battery" => Some(build_battery()),
        "brightness" | "display" => Some(build_brightness(ctx.action_tx.clone())),
        "network" | "wifi" => Some(build_network(ctx.action_tx.clone())),
        "bluetooth" | "bt" => Some(build_bluetooth(ctx.action_tx.clone())),
        "audio" | "volume" => Some(build_audio(ctx.action_tx.clone())),
        "wallpaper" => Some(build_wallpaper(ctx.action_tx.clone())),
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

fn build_mode_indicator(
    action_tx: async_channel::Sender<BarAction>,
    handles: &mut BuiltBarWidgets,
) -> gtk4::Widget {
    let label = gtk4::Label::new(Some(" VIM"));
    label.add_css_class("bar-mode-pill");
    handles.mode_labels.push(label.clone());
    make_clickable_pill(&label, action_tx, BarAction::ToggleOverlay).upcast()
}

fn build_workspaces(handles: &mut BuiltBarWidgets) -> gtk4::Widget {
    let container = gtk4::Box::new(gtk4::Orientation::Horizontal, 3);
    container.add_css_class("bar-workspaces");
    // Fixed-height row: every pill (active or not) shares the exact same vertical center.
    container.set_height_request(12);
    handles.workspaces_boxes.push(container.clone());
    container.upcast()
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

fn build_cpu() -> gtk4::Widget {
    let label = gtk4::Label::new(Some("  --%"));
    label.add_css_class("bar-pill");
    let prev = Rc::new(RefCell::new(stats::read_cpu_snapshot()));

    let label_weak = label.downgrade();
    glib::timeout_add_seconds_local(2, move || {
        let Some(lbl) = label_weak.upgrade() else {
            return glib::ControlFlow::Break;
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
        glib::ControlFlow::Continue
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
    glib::timeout_add_seconds_local(3, move || {
        let Some(lbl) = label_weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        update_once(&lbl);
        glib::ControlFlow::Continue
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
    glib::timeout_add_seconds_local(3, move || {
        let Some(lbl) = label_weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        update_once(&lbl);
        glib::ControlFlow::Continue
    });

    label.upcast()
}

fn build_battery() -> gtk4::Widget {
    const ICONS_CHARGING: &[&str] = &["󰢟", "󰢜", "󰂆", "󰂇", "󰂈", "󰢝", "󰂉", "󰢞", "󰂊", "󰂋", "󰂅"];
    const ICONS_DISCHARGING: &[&str] = &["󰂎", "󱊡", "󰁻", "󰁼", "󰁽", "󰁾", "󰁿", "󰂀", "󰂁", "󰂂", "󰁹"];

    let label = gtk4::Label::new(None);
    label.add_css_class("bar-pill");

    let update_once = |lbl: &gtk4::Label| {
        if let Some(bat) = stats::read_battery_stats() {
            let idx = ((bat.percent as usize).saturating_add(9) / 10).min(10);
            let icon = if bat.charging {
                ICONS_CHARGING[idx]
            } else {
                ICONS_DISCHARGING[idx]
            };
            lbl.set_visible(true);
            lbl.set_text(&format!("{icon} {}%", bat.percent));
            lbl.set_tooltip_text(Some(&format!("{} ({}%)", bat.status, bat.percent)));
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
            lbl.set_visible(false);
        }
    };
    update_once(&label);

    let label_weak = label.downgrade();
    glib::timeout_add_seconds_local(10, move || {
        let Some(lbl) = label_weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        update_once(&lbl);
        glib::ControlFlow::Continue
    });

    label.upcast()
}

fn build_network(action_tx: async_channel::Sender<BarAction>) -> gtk4::Widget {
    let label = gtk4::Label::new(Some("󰤨 ..."));
    label.add_css_class("bar-pill");
    spawn_polled_label(&label, Duration::from_secs(5), || {
        let (icon, name) = wifi::active_network_summary();
        (format!("{icon} {name}"), None, None)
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
            .and_then(|id| id.rsplit('/').next())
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
    let (tx, rx) = async_channel::bounded::<(String, Option<String>, Option<String>)>(4);
    let label_weak = label.downgrade();

    std::thread::spawn(move || loop {
        let value = producer();
        if tx.send_blocking(value).is_err() {
            break;
        }
        std::thread::sleep(interval);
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
        BarAction::ExecExCommand(command) => Some(IpcRequest::Exec { command }),
        BarAction::RunShell(cmd) => {
            let _ = crate::system::spawn_shell_detached(&cmd);
            None
        }
    }
}
