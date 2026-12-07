pub mod widgets;

use crate::bar::widgets::{build_widget_by_name, BarAction, BarWidgetContext, BuiltBarWidgets};
use crate::config::{BarPosition, Config};
use gtk4::gdk;
use gtk4::prelude::*;
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

#[derive(Default)]
pub struct BarManager {
    windows: Vec<gtk4::ApplicationWindow>,
    handles: BuiltBarWidgets,
}

impl BarManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn rebuild(
        &mut self,
        app: &gtk4::Application,
        config: &Config,
        action_tx: &async_channel::Sender<BarAction>,
    ) {
        self.clear();
        if !config.bar.enabled {
            return;
        }

        let Some(display) = gdk::Display::default() else {
            return;
        };
        let monitors = display.monitors();
        let count = monitors.n_items();

        // GDK briefly lists a re-configured output twice; build one bar per connector.
        let mut seen_connectors: Vec<String> = Vec::new();

        for i in 0..count {
            let Some(obj) = monitors.item(i) else {
                continue;
            };
            let Ok(monitor) = obj.downcast::<gdk::Monitor>() else {
                continue;
            };

            let conn = monitor
                .connector()
                .map(|s| s.to_string())
                .unwrap_or_default();
            if !conn.is_empty() {
                if seen_connectors.contains(&conn) {
                    continue;
                }
                seen_connectors.push(conn.clone());
            }

            if !config.bar.monitors.is_empty() {
                if !config.bar.monitors.iter().any(|m| m == &conn) {
                    continue;
                }
            }

            let win = self.create_bar_window(app, &monitor, config, action_tx);
            win.present();
            self.windows.push(win);
        }

        self.handles.refresh_workspaces();
    }

    pub fn clear(&mut self) {
        for win in self.windows.drain(..) {
            win.destroy();
        }
        self.handles = BuiltBarWidgets::new();
    }

    pub fn refresh_workspaces(&self) {
        self.handles.refresh_workspaces();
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
        win.set_namespace(Some("vim-shell-bar"));
        win.set_layer(Layer::Top);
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
