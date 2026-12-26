pub mod widgets;

use crate::bar::widgets::{build_widget_by_name, BarAction, BarWidgetContext, BuiltBarWidgets};
use crate::config::{BarLayer, BarPosition, Config, RuntimeState};
use gtk4::gdk;
use gtk4::prelude::*;
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

#[derive(Default)]
pub struct BarManager {
    windows: Vec<gtk4::ApplicationWindow>,
    handles: BuiltBarWidgets,
    /// Connectors that currently have a bar, in build order (see [`BarManager::refit`]).
    connectors: Vec<String>,
}

impl BarManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Monitors that should get a bar: one per connector, skipping outputs that mirror another
    /// monitor and, when `bar.monitors` is set, outputs not listed there.
    fn target_monitors(config: &Config) -> Vec<(String, gdk::Monitor)> {
        let Some(display) = gdk::Display::default() else {
            return Vec::new();
        };
        let monitors = display.monitors();
        // A mirroring output only shows its source's picture, layer surfaces included: a bar of
        // its own would be drawn on the source too and stack under the source's bar.
        let mirrors = crate::system::hyprland::mirroring_outputs();
        // GDK briefly lists a re-configured output twice; build one bar per connector.
        let mut seen: Vec<String> = Vec::new();
        let mut out = Vec::new();

        for i in 0..monitors.n_items() {
            let Some(monitor) = monitors
                .item(i)
                .and_then(|o| o.downcast::<gdk::Monitor>().ok())
            else {
                continue;
            };
            let conn = monitor
                .connector()
                .map(|s| s.to_string())
                .unwrap_or_default();
            if !conn.is_empty() {
                if seen.contains(&conn) {
                    continue;
                }
                seen.push(conn.clone());
                if mirrors.contains(&conn) {
                    continue;
                }
            }
            if !config.bar.monitors.is_empty() && !config.bar.monitors.iter().any(|m| m == &conn) {
                continue;
            }
            out.push((conn, monitor));
        }
        out
    }

    /// Destroys and recreates every bar (config reload, monitor hotplug).
    pub fn rebuild(
        &mut self,
        app: &gtk4::Application,
        config: &Config,
        action_tx: &async_channel::Sender<BarAction>,
    ) {
        // Layout changes made in the overlay (`o`) win over config.yaml.
        let config = &config.with_effective_bar(&RuntimeState::load());
        self.clear();
        if !config.bar.enabled {
            return;
        }

        for (conn, monitor) in Self::target_monitors(config) {
            let win = self.create_bar_window(app, &monitor, config, action_tx);
            win.present();
            self.windows.push(win);
            self.connectors.push(conn);
        }

        self.handles.refresh_workspaces();
        self.handles.refresh_display_info();
        self.handles.refresh_power_profile();
    }

    /// Rebuilds only if the set of monitors that should have a bar changed (e.g. an output
    /// started or stopped mirroring), so routine display tweaks don't make the bars flicker.
    pub fn refit(
        &mut self,
        app: &gtk4::Application,
        config: &Config,
        action_tx: &async_channel::Sender<BarAction>,
    ) {
        let config = &config.with_effective_bar(&RuntimeState::load());
        let wanted: Vec<String> = if config.bar.enabled {
            Self::target_monitors(config)
                .into_iter()
                .map(|(conn, _)| conn)
                .collect()
        } else {
            Vec::new()
        };
        if wanted != self.connectors {
            self.rebuild(app, config, action_tx);
        } else {
            self.handles.refresh_display_info();
        }
    }

    pub fn clear(&mut self) {
        self.connectors.clear();
        for win in self.windows.drain(..) {
            win.destroy();
        }
        self.handles = BuiltBarWidgets::new();
    }

    pub fn refresh_workspaces(&self) {
        self.handles.refresh_workspaces();
    }

    pub fn refresh_power_profile(&self) {
        self.handles.refresh_power_profile();
    }

    pub fn refresh_weather(&self) {
        self.handles.refresh_weather();
    }

    pub fn set_active_window(&self, title: &str) {
        self.handles.set_active_window(title);
    }

    pub fn set_mode_label(&self, text: &str) {
        self.handles.set_mode_label(text);
    }

    fn create_bar_window(
        &mut self,
        app: &gtk4::Application,
        monitor: &gdk::Monitor,
        config: &Config,
        action_tx: &async_channel::Sender<BarAction>,
    ) -> gtk4::ApplicationWindow {
        let win = gtk4::ApplicationWindow::new(app);
        win.set_decorated(false);
        win.set_default_height(config.bar.height);

        win.init_layer_shell();
        win.set_namespace(Some("laishell-bar"));
        win.set_layer(match config.bar.layer {
            BarLayer::Bottom => Layer::Bottom,
            BarLayer::Top => Layer::Top,
        });
        win.set_monitor(Some(monitor));
        win.set_keyboard_mode(KeyboardMode::None);

        let anchor_edge = match config.bar.position {
            BarPosition::Top => Edge::Top,
            BarPosition::Bottom => Edge::Bottom,
        };
        win.set_anchor(anchor_edge, true);
        win.set_anchor(Edge::Left, true);
        win.set_anchor(Edge::Right, true);

        win.set_margin(Edge::Top, config.bar.margin_top);
        win.set_margin(Edge::Bottom, config.bar.margin_bottom);
        win.set_margin(Edge::Left, config.bar.margin_left);
        win.set_margin(Edge::Right, config.bar.margin_right);

        if config.bar.exclusive_zone {
            win.auto_exclusive_zone_enable();
        }

        let center_box = gtk4::CenterBox::new();
        if config.bar.floating_islands {
            center_box.add_css_class("bar-root-islands");
        } else {
            center_box.add_css_class("bar-container");
        }
        center_box.set_height_request(config.bar.height);

        let left_box = gtk4::Box::new(gtk4::Orientation::Horizontal, config.bar.spacing);
        let mid_box = gtk4::Box::new(gtk4::Orientation::Horizontal, config.bar.spacing);
        let right_box = gtk4::Box::new(gtk4::Orientation::Horizontal, config.bar.spacing);

        if config.bar.floating_islands {
            left_box.add_css_class("bar-island");
            mid_box.add_css_class("bar-island");
            right_box.add_css_class("bar-island");
            left_box.set_height_request(config.bar.height);
            mid_box.set_height_request(config.bar.height);
            right_box.set_height_request(config.bar.height);
        }
        // Islands hug their content and sit exactly in the middle of the bar, both axes.
        center_box.set_valign(gtk4::Align::Fill);
        for (b, h) in [
            (&left_box, gtk4::Align::Start),
            (&mid_box, gtk4::Align::Center),
            (&right_box, gtk4::Align::End),
        ] {
            b.set_valign(gtk4::Align::Center);
            b.set_halign(h);
        }

        let ctx = BarWidgetContext {
            config: config.clone(),
            connector: monitor
                .connector()
                .map(|s| s.to_string())
                .unwrap_or_default(),
            action_tx: action_tx.clone(),
        };

        let mut left_count = 0;
        for name in &config.bar.left {
            if let Some(w) = build_widget_by_name(name, &ctx, &mut self.handles) {
                w.set_valign(gtk4::Align::Center);
                left_box.append(&w);
                left_count += 1;
            }
        }
        let mut mid_count = 0;
        for name in &config.bar.center {
            if let Some(w) = build_widget_by_name(name, &ctx, &mut self.handles) {
                w.set_valign(gtk4::Align::Center);
                mid_box.append(&w);
                mid_count += 1;
            }
        }
        let mut right_count = 0;
        for name in &config.bar.right {
            if let Some(w) = build_widget_by_name(name, &ctx, &mut self.handles) {
                w.set_valign(gtk4::Align::Center);
                right_box.append(&w);
                right_count += 1;
            }
        }

        if left_count > 0 {
            center_box.set_start_widget(Some(&left_box));
        }
        if mid_count > 0 {
            center_box.set_center_widget(Some(&mid_box));
        }
        if right_count > 0 {
            center_box.set_end_widget(Some(&right_box));
        }
        win.set_child(Some(&center_box));

        win
    }
}
