//! Interactive top-bar Weather Preview Popover (`gtk4-layer-shell` overlay).
//!
//! Shows a live 12 FPS pixel-art weather canvas (`320 × 180` scaled with nearest-neighbor),
//! scene selector (`Fjord`, `Harbor`, `Tarn`) with one-click desktop wallpaper apply, a clickable
//! hourly forecast strip that previews any hour live without re-fetching, quick mood presets,
//! and collection auto-switch toggle.
//!
//! Uses 0% CPU when closed: the canvas tick timer runs only while visible.

use crate::config::{BarPosition, Config, RuntimeState};
use crate::ipc::IpcRequest;
use crate::system::wallpaper;
use crate::system::weather::{self, WeatherPreset, WeatherPreview};
use crate::system::weather_scene::WeatherSceneId;
use crate::ui::wallcanvas::{Fit, WallCanvas};
use crate::ui::wallfade;
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

#[derive(Clone)]
pub struct WeatherPopover {
    inner: Rc<RefCell<PopoverState>>,
}

struct PopoverState {
    open: bool,
    generation: u64,
    selected_scene: WeatherSceneId,
    backdrop: Option<gtk4::Window>,
    window: Option<gtk4::Window>,
    ipc_tx: async_channel::Sender<IpcRequest>,
    on_state_change: Rc<dyn Fn()>,
}

impl WeatherPopover {
    pub fn new(
        ipc_tx: async_channel::Sender<IpcRequest>,
        on_state_change: Rc<dyn Fn()>,
    ) -> Self {
        let initial_scene = wallfade::active_live_scene()
            .or_else(|| {
                RuntimeState::load()
                    .active_wallpaper
                    .as_deref()
                    .and_then(WeatherSceneId::parse)
            })
            .unwrap_or(WeatherSceneId::Train);
        Self {
            inner: Rc::new(RefCell::new(PopoverState {
                open: false,
                generation: 0,
                selected_scene: initial_scene,
                backdrop: None,
                window: None,
                ipc_tx,
                on_state_change,
            })),
        }
    }

    pub fn is_open(&self) -> bool {
        self.inner.borrow().open
    }

    pub fn close(&self) {
        let mut st = self.inner.borrow_mut();
        st.open = false;
        st.generation = st.generation.wrapping_add(1);
        if let Some(w) = st.window.take() {
            w.close();
        }
        if let Some(b) = st.backdrop.take() {
            b.close();
        }
    }

    pub fn toggle(&self, config: &Config, monitor_connector: Option<&str>) {
        if self.is_open() {
            self.close();
        } else {
            self.open(config, monitor_connector);
        }
    }

    pub fn open(&self, config: &Config, monitor_connector: Option<&str>) {
        self.close();

        // Sync initial scene with currently active live scene if any.
        if let Some(active) = wallfade::active_live_scene().or_else(|| {
            RuntimeState::load()
                .active_wallpaper
                .as_deref()
                .and_then(WeatherSceneId::parse)
        }) {
            self.inner.borrow_mut().selected_scene = active;
        }

        if weather::current_snapshot().is_none() && config.wallpaper.weather.enabled {
            weather::refresh_async(config.wallpaper.weather.clone());
        }

        let monitor = pick_monitor(monitor_connector);

        // Full-screen transparent click-catcher beneath the popover so clicking outside closes it.
        let backdrop = gtk4::Window::builder().decorated(false).build();
        backdrop.add_css_class("weather-pop-backdrop");
        backdrop.init_layer_shell();
        backdrop.set_namespace(Some("laishell-weather-backdrop"));
        backdrop.set_layer(Layer::Overlay);
        if let Some(m) = monitor.as_ref() {
            backdrop.set_monitor(Some(m));
        }
        backdrop.set_keyboard_mode(KeyboardMode::None);
        backdrop.set_exclusive_zone(-1);
        for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
            backdrop.set_anchor(edge, true);
        }
        let click_outside = gtk4::GestureClick::new();
        {
            let this = self.clone();
            click_outside.connect_pressed(move |_, _, _, _| {
                this.close();
            });
        }
        backdrop.add_controller(click_outside);
        backdrop.present();

        // Popover window anchored right under (or above) the bar on the same monitor.
        let win = gtk4::Window::builder().decorated(false).build();
        win.add_css_class("weather-pop-window");
        win.init_layer_shell();
        win.set_namespace(Some("laishell-weather-popover"));
        win.set_layer(Layer::Overlay);
        if let Some(m) = monitor.as_ref() {
            win.set_monitor(Some(m));
        }
        win.set_keyboard_mode(KeyboardMode::OnDemand);
        win.set_exclusive_zone(-1);

        let bar_offset = config.bar.height + config.bar.margin_top + config.bar.margin_bottom + 8;
        match config.bar.position {
            BarPosition::Top => {
                win.set_anchor(Edge::Top, true);
                win.set_margin(Edge::Top, bar_offset);
            }
            BarPosition::Bottom => {
                win.set_anchor(Edge::Bottom, true);
                win.set_margin(Edge::Bottom, bar_offset);
            }
        }
        win.set_anchor(Edge::Right, true);
        win.set_margin(Edge::Right, config.bar.margin_right.max(10));

        // Esc closes the popover cleanly.
        let keys = gtk4::EventControllerKey::new();
        {
            let this = self.clone();
            keys.connect_key_pressed(move |_, key, _, _| {
                if key == gdk::Key::Escape {
                    this.close();
                    glib::Propagation::Stop
                } else {
                    glib::Propagation::Proceed
                }
            });
        }
        win.add_controller(keys);

        let gen = {
            let mut st = self.inner.borrow_mut();
            st.open = true;
            st.generation = st.generation.wrapping_add(1);
            st.backdrop = Some(backdrop);
            st.window = Some(win.clone());
            st.generation
        };

        let root = build_popover_body(self, config.clone(), gen);
        win.set_child(Some(&root));
        win.present();
    }
}

fn pick_monitor(connector: Option<&str>) -> Option<gdk::Monitor> {
    let display = gdk::Display::default()?;
    let monitors: Vec<gdk::Monitor> = display.monitors().iter::<gdk::Monitor>().flatten().collect();
    if let Some(conn) = connector {
        if let Some(m) = monitors
            .iter()
            .find(|m| m.connector().as_deref() == Some(conn))
        {
            return Some(m.clone());
        }
    }
    monitors.into_iter().next()
}

fn build_popover_body(
    popover: &WeatherPopover,
    config: Config,
    gen: u64,
) -> gtk4::Box {
    let wcfg = config.wallpaper.weather.clone();
    let card = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    card.add_css_class("weather-pop-card");
    card.set_width_request(412);

    // 1. Live pixel-art scene canvas with translucent HUD pills overlaid in top corners
    let overlay = gtk4::Overlay::new();
    overlay.add_css_class("weather-pop-stage");
    overlay.set_overflow(gtk4::Overflow::Hidden);

    let canvas = WallCanvas::new();
    canvas.set_size_request(388, 218);
    overlay.set_child(Some(&canvas));

    let hud_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    hud_row.add_css_class("weather-pop-hud");
    hud_row.set_valign(gtk4::Align::Start);
    hud_row.set_halign(gtk4::Align::Fill);
    hud_row.set_margin_top(10);
    hud_row.set_margin_start(10);
    hud_row.set_margin_end(10);

    let loc_box = gtk4::Box::new(gtk4::Orientation::Vertical, 1);
    loc_box.add_css_class("weather-pop-hud-pill");
    loc_box.set_hexpand(false);
    let loc_label = gtk4::Label::new(None);
    loc_label.add_css_class("weather-pop-loc");
    loc_label.set_xalign(0.0);
    let meta_label = gtk4::Label::new(None);
    meta_label.add_css_class("weather-pop-meta");
    meta_label.set_xalign(0.0);
    loc_box.append(&loc_label);
    loc_box.append(&meta_label);

    let spacer = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);

    let temp_box = gtk4::Box::new(gtk4::Orientation::Vertical, 1);
    temp_box.add_css_class("weather-pop-hud-pill");
    let temp_label = gtk4::Label::new(None);
    temp_label.add_css_class("weather-pop-temp");
    temp_label.set_xalign(1.0);
    let cond_label = gtk4::Label::new(None);
    cond_label.add_css_class("weather-pop-cond");
    cond_label.set_xalign(1.0);
    temp_box.append(&temp_label);
    temp_box.append(&cond_label);

    hud_row.append(&loc_box);
    hud_row.append(&spacer);
    hud_row.append(&temp_box);
    overlay.add_overlay(&hud_row);
    card.append(&overlay);

    // 2. Scene selector (2-row horizontal scrollable grid for all live scenes) & Apply Wallpaper
    let scene_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    scene_row.add_css_class("weather-pop-row");

    let scene_scroll = gtk4::ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Automatic)
        .vscrollbar_policy(gtk4::PolicyType::Never)
        .hexpand(true)
        .build();
    scene_scroll.add_css_class("weather-pop-hourly-scroll");

    let scene_grid = gtk4::Grid::new();
    scene_grid.set_column_spacing(5);
    scene_grid.set_row_spacing(5);
    scene_grid.set_column_homogeneous(true);

    let mut scene_btns: Vec<(WeatherSceneId, gtk4::Button)> = Vec::new();
    for (idx, &scene) in WeatherSceneId::ALL.iter().enumerate() {
        let short = match scene {
            WeatherSceneId::Train => "Train",
            WeatherSceneId::TrainWindow => "Window",
            WeatherSceneId::TrainBridge => "Viaduct",
            WeatherSceneId::Citadel => "Citadel",
            WeatherSceneId::Shogun => "Shogun",
            WeatherSceneId::Deadlands => "Crypt",
            WeatherSceneId::Norse => "Norse",
            WeatherSceneId::Olympus => "Olympus",
            WeatherSceneId::Camp => "Camp",
            WeatherSceneId::Windmill => "Mill",
            WeatherSceneId::Lighthouse => "Beacon",
            WeatherSceneId::Portal => "Portal",
            WeatherSceneId::Dockyard => "Wharf",
            WeatherSceneId::Fjord => "Fjord",
            WeatherSceneId::Harbor => "Harbor",
            WeatherSceneId::Tarn => "Tarn",
        };
        let btn = gtk4::Button::with_label(short);
        btn.add_css_class("weather-pop-pill");
        btn.set_has_frame(false);
        btn.set_tooltip_text(Some(scene.subtitle()));
        let col = (idx / 2) as i32;
        let row = (idx % 2) as i32;
        scene_grid.attach(&btn, col, row, 1, 1);
        scene_btns.push((scene, btn));
    }
    scene_scroll.set_child(Some(&scene_grid));
    scene_row.append(&scene_scroll);

    let apply_btn = gtk4::Button::with_label("Set Wallpaper");
    apply_btn.add_css_class("weather-pop-primary");
    apply_btn.set_has_frame(false);
    apply_btn.set_valign(gtk4::Align::Fill);
    scene_row.append(&apply_btn);
    card.append(&scene_row);

    // 3. Interactive clickable hourly forecast strip (scrolls smoothly, previews any hour live!)
    let hourly_scroll = gtk4::ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Automatic)
        .vscrollbar_policy(gtk4::PolicyType::Never)
        .build();
    hourly_scroll.add_css_class("weather-pop-hourly-scroll");
    let hourly_box = gtk4::Box::new(gtk4::Orientation::Horizontal, 4);
    hourly_box.add_css_class("weather-pop-hourly");
    hourly_scroll.set_child(Some(&hourly_box));
    card.append(&hourly_scroll);

    // 4. Quick mood preview chips (Live, Sunset, Rain, Snow, Storm, Freeze)
    let mood_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 4);
    mood_row.add_css_class("weather-pop-row");
    let moods: &[(Option<WeatherPreset>, &str)] = &[
        (None, "Live"),
        (Some(WeatherPreset::GoldenSunset), "Sunset"),
        (Some(WeatherPreset::RainyDay), "Rain"),
        (Some(WeatherPreset::SnowyNight), "Snow"),
        (Some(WeatherPreset::Thunderstorm), "Storm"),
        (Some(WeatherPreset::FrozenWinter), "Freeze"),
    ];
    let mut mood_btns: Vec<(Option<WeatherPreset>, gtk4::Button)> = Vec::new();
    for &(preset, label) in moods {
        let btn = gtk4::Button::with_label(label);
        btn.add_css_class("weather-pop-chip");
        btn.set_has_frame(false);
        btn.set_hexpand(true);
        mood_row.append(&btn);
        mood_btns.push((preset, btn));
    }
    card.append(&mood_row);

    // 5. Footer controls: Auto-Switch toggle, Refresh, Open Wallpapers
    let footer = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    footer.add_css_class("weather-pop-footer");

    let auto_btn = gtk4::Button::new();
    auto_btn.add_css_class("weather-pop-pill");
    auto_btn.set_has_frame(false);
    auto_btn.set_hexpand(true);

    let refresh_btn = gtk4::Button::with_label("󰑐");
    refresh_btn.add_css_class("weather-pop-pill");
    refresh_btn.set_has_frame(false);
    refresh_btn.set_tooltip_text(Some("Refresh weather forecast"));

    let open_wall_btn = gtk4::Button::with_label("󰸉 Wallpapers");
    open_wall_btn.add_css_class("weather-pop-pill");
    open_wall_btn.set_has_frame(false);

    footer.append(&auto_btn);
    footer.append(&refresh_btn);
    footer.append(&open_wall_btn);
    card.append(&footer);

    // Shared UI refresh closure (updates HUD, scene buttons, hourly strip, mood chips, auto button)
    let scene_btns_rc = Rc::new(scene_btns);
    let mood_btns_rc = Rc::new(mood_btns);
    let last_weather_gen = Rc::new(Cell::new(u64::MAX));

    let refresh_ui: Rc<dyn Fn(bool)> = {
        let popover = popover.clone();
        let config = config.clone();
        let loc_label = loc_label.clone();
        let meta_label = meta_label.clone();
        let temp_label = temp_label.clone();
        let cond_label = cond_label.clone();
        let apply_btn = apply_btn.clone();
        let auto_btn = auto_btn.clone();
        let hourly_box = hourly_box.clone();
        let scene_btns = Rc::clone(&scene_btns_rc);
        let mood_btns = Rc::clone(&mood_btns_rc);
        let last_weather_gen = Rc::clone(&last_weather_gen);

        Rc::new(move |rebuild_hourly: bool| {
            let eff = weather::effective_weather(&config.wallpaper.weather);
            let st_runtime = RuntimeState::load();
            let auto_on =
                weather::effective_auto_switch(&config.wallpaper.weather, &st_runtime);
            let selected = popover.inner.borrow().selected_scene;
            let active_wall = st_runtime.active_wallpaper.as_deref();
            let cur_preview = weather::current_preview();

            loc_label.set_text(&eff.location_name);
            let meta_text = if let Some(lbl) = &eff.preview_label {
                format!("Preview · {lbl}")
            } else {
                format!(
                    "Wind {} km/h · Humidity {}%",
                    eff.wind_kmh.round() as i32,
                    eff.humidity
                )
            };
            meta_label.set_text(&meta_text);
            temp_label.set_text(&format!(
                "{} {}",
                eff.icon(),
                config.wallpaper.weather.temp_unit.format(eff.temp_c)
            ));
            cond_label.set_text(eff.condition.label());

            for (scene, btn) in scene_btns.iter() {
                if *scene == selected {
                    btn.add_css_class("active");
                } else {
                    btn.remove_css_class("active");
                }
            }

            if active_wall == Some(selected.id()) {
                apply_btn.set_label("Active Wallpaper");
                apply_btn.add_css_class("is-active");
            } else {
                apply_btn.set_label("Set Wallpaper");
                apply_btn.remove_css_class("is-active");
            }

            for (preset, btn) in mood_btns.iter() {
                let is_on = match preset {
                    None => cur_preview.is_none(),
                    Some(p) => cur_preview == Some(WeatherPreview::Preset(*p)),
                };
                if is_on {
                    btn.add_css_class("active");
                } else {
                    btn.remove_css_class("active");
                }
            }

            auto_btn.set_label(if auto_on {
                "󰁪 Auto-Switch: On"
            } else {
                "󰁪 Auto-Switch: Off"
            });
            if auto_on {
                auto_btn.add_css_class("active");
            } else {
                auto_btn.remove_css_class("active");
            }

            let cur_gen = weather::generation();
            if rebuild_hourly || last_weather_gen.get() != cur_gen {
                last_weather_gen.set(cur_gen);
                while let Some(child) = hourly_box.first_child() {
                    hourly_box.remove(&child);
                }
                if let Some(snap) = weather::current_snapshot() {
                    for (idx, pt) in snap.hourly.iter().enumerate().step_by(2).take(12) {
                        let col = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
                        col.set_halign(gtk4::Align::Center);

                        let hr = gtk4::Label::new(Some(&pt.hour_label[..2.min(pt.hour_label.len())]));
                        hr.add_css_class("weather-pop-hr-time");
                        let ic = gtk4::Label::new(Some(pt.condition.icon(pt.is_day)));
                        ic.add_css_class("weather-pop-hr-icon");
                        let tp = gtk4::Label::new(Some(
                            &config.wallpaper.weather.temp_unit.format_short(pt.temp_c),
                        ));
                        tp.add_css_class("weather-pop-hr-temp");

                        col.append(&hr);
                        col.append(&ic);
                        col.append(&tp);

                        let btn = gtk4::Button::new();
                        btn.add_css_class("weather-pop-hr-btn");
                        btn.set_has_frame(false);
                        btn.set_child(Some(&col));
                        btn.set_tooltip_text(Some(&format!(
                            "{} · {} · {}",
                            pt.hour_label,
                            pt.condition.label(),
                            config.wallpaper.weather.temp_unit.format(pt.temp_c)
                        )));
                        if cur_preview == Some(WeatherPreview::Hour(idx)) {
                            btn.add_css_class("active");
                        }

                        let pop_c = popover.clone();
                        let cfg_c = config.clone();
                        btn.connect_clicked(move |_| {
                            let next = if weather::current_preview() == Some(WeatherPreview::Hour(idx)) {
                                None
                            } else {
                                Some(WeatherPreview::Hour(idx))
                            };
                            weather::set_preview(next);
                            wallfade::refresh_live_weather_now(Some(&cfg_c.wallpaper.weather));
                            let mut st = RuntimeState::load();
                            let _ = wallpaper::apply_weather_auto_switch(&cfg_c.wallpaper, &mut st);
                            (pop_c.inner.borrow().on_state_change)();
                        });
                        hourly_box.append(&btn);
                    }
                } else {
                    let lbl = gtk4::Label::new(Some("Fetching hourly forecast…"));
                    lbl.add_css_class("weather-pop-empty");
                    hourly_box.append(&lbl);
                }
            }
        })
    };

    // Wire scene selector clicks
    for (scene, btn) in scene_btns_rc.iter() {
        let scene = *scene;
        let pop = popover.clone();
        let refresh = Rc::clone(&refresh_ui);
        let canvas = canvas.clone();
        let wcfg = wcfg.clone();
        btn.connect_clicked(move |_| {
            pop.inner.borrow_mut().selected_scene = scene;
            let eff = weather::effective_weather(&wcfg);
            let frame = wallfade::render_weather_texture(scene, &eff, 0.0);
            canvas.update_live_frame(&frame, Fit::Cover, true);
            refresh(false);
        });
    }

    // Wire "Set Wallpaper" button
    {
        let pop = popover.clone();
        let cfg = config.clone();
        let refresh = Rc::clone(&refresh_ui);
        apply_btn.connect_clicked(move |_| {
            let scene = pop.inner.borrow().selected_scene;
            let mut st = RuntimeState::load();
            let _ = wallpaper::apply_weather_scene(scene, &cfg.wallpaper, &mut st);
            (pop.inner.borrow().on_state_change)();
            refresh(false);
        });
    }

    // Wire mood preset chips
    for (preset, btn) in mood_btns_rc.iter() {
        let preset = *preset;
        let pop = popover.clone();
        let cfg = config.clone();
        let refresh = Rc::clone(&refresh_ui);
        btn.connect_clicked(move |_| {
            let target = preset.map(WeatherPreview::Preset);
            let next = if target.is_some() && weather::current_preview() == target {
                None
            } else {
                target
            };
            weather::set_preview(next);
            wallfade::refresh_live_weather_now(Some(&cfg.wallpaper.weather));
            let mut st = RuntimeState::load();
            let _ = wallpaper::apply_weather_auto_switch(&cfg.wallpaper, &mut st);
            (pop.inner.borrow().on_state_change)();
            refresh(true);
        });
    }

    // Wire Auto-Switch button
    {
        let pop = popover.clone();
        let cfg = config.clone();
        let refresh = Rc::clone(&refresh_ui);
        auto_btn.connect_clicked(move |_| {
            let mut st = RuntimeState::load();
            let next = !weather::effective_auto_switch(&cfg.wallpaper.weather, &st);
            let _ = wallpaper::set_weather_auto_switch(next, &cfg.wallpaper, &mut st);
            (pop.inner.borrow().on_state_change)();
            refresh(false);
        });
    }

    // Wire Refresh button
    {
        let wcfg = wcfg.clone();
        refresh_btn.connect_clicked(move |_| {
            weather::refresh_async(wcfg.clone());
        });
    }

    // Wire Open Wallpapers button
    {
        let pop = popover.clone();
        open_wall_btn.connect_clicked(move |_| {
            let tx = pop.inner.borrow().ipc_tx.clone();
            pop.close();
            let _ = tx.send_blocking(IpcRequest::Exec {
                command: "weather".to_string(),
            });
        });
    }

    // Render first frame & populate HUD immediately
    {
        let scene = popover.inner.borrow().selected_scene;
        let eff = weather::effective_weather(&wcfg);
        let frame = wallfade::render_weather_texture(scene, &eff, 0.0);
        canvas.set_picture_filtered(&frame, Fit::Cover, true, None);
        refresh_ui(true);
    }

    // ~30 FPS live animation loop that auto-terminates as soon as the popover closes
    let started = Instant::now();
    let pop_tick = popover.clone();
    let wcfg_tick = wcfg.clone();
    let refresh_tick = Rc::clone(&refresh_ui);
    let mut cached_eff = weather::effective_weather(&wcfg_tick);
    let mut cached_gen = weather::generation();
    let mut cached_at = started;
    glib::timeout_add_local(Duration::from_millis(33), move || {
        let (is_open, cur_gen, scene) = {
            let st = pop_tick.inner.borrow();
            (st.open, st.generation, st.selected_scene)
        };
        if !is_open || cur_gen != gen {
            return glib::ControlFlow::Break;
        }
        let now = Instant::now();
        let cur_w_gen = weather::generation();
        if cur_w_gen != cached_gen || now.duration_since(cached_at) >= Duration::from_secs(10) {
            cached_eff = weather::effective_weather(&wcfg_tick);
            cached_gen = cur_w_gen;
            cached_at = now;
        }
        let frame = wallfade::render_weather_texture(
            scene,
            &cached_eff,
            now.duration_since(started).as_secs_f32(),
        );
        canvas.update_live_frame(&frame, Fit::Cover, true);
        if last_weather_gen.get() != cur_w_gen {
            refresh_tick(true);
        }
        glib::ControlFlow::Continue
    });

    card
}
