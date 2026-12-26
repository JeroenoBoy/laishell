mod anim;
pub mod bluetooth_view;
pub mod components;
mod display_stage;
mod glyph_cache;
mod icon_sheet;
mod motion;
pub mod overlay;
mod screenshot;
pub mod theme_fade;
mod thumbs;
pub mod wallcanvas;
pub mod wallfade;
pub mod weather_popover;
pub mod wifi_view;

use crate::bar::widgets::{bar_action_to_ipc, BarAction};
use crate::bar::BarManager;
use crate::config::{load_config, RuntimeState};
use crate::ipc::{self, IpcRequest};
use crate::modules::ModuleRegistry;
use crate::system::{hyprland, power, wallcolors, wallpaper, weather, weather_scene};
use crate::theme;
use crate::ui::overlay::{CommandOverlay, OverlaySignal};
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

pub type ModuleRegisterHook = Box<dyn Fn(&mut ModuleRegistry) + 'static>;

/// Starts the GTK4 + gtk4-layer-shell daemon with top/bottom bar, Vim command overlay,
/// IPC socket, Hyprland live event listener, and wallpaper manager.
pub fn run_daemon(
    config_path: Option<PathBuf>,
    custom_register: Option<ModuleRegisterHook>,
) -> Result<(), String> {
    let app = gtk4::Application::builder()
        .application_id("dev.laios.laishell")
        .build();

    let custom_register = Rc::new(custom_register);
    let activated = Cell::new(false);

    app.connect_activate(move |app| {
        if activated.replace(true) {
            return;
        }
        if !gtk4_layer_shell::is_supported() {
            eprintln!(
                "laishell: gtk4-layer-shell is not supported on this Wayland compositor (or display is not Wayland)."
            );
        }

        let (config, resolved_cfg_path) = load_config(config_path.as_deref());
        let mut state = RuntimeState::load();

        // Populate power-mode policy before restoring wallpaper so `animation_mode: auto`
        // starts static right away when booted into Power saver.
        // Seeded from sysfs here; `powerprofilesctl` is queried in the background further down.
        power::set_adapt_shell(config.effective_power(&state).adapt_shell);
        power::seed_profile_cache();

        // Seed cached weather snapshot before restoring wallpaper so `weather:*` live scenes
        // render immediately with real conditions and astronomical lighting.
        weather::load_cached();

        // Restore last active wallpaper if enabled
        wallpaper::restore_last_wallpaper(&config.wallpaper, &mut state);
        // First run (or wallpaper not restored): give the `pywal` theme colours to show.
        wallcolors::ensure(&config.wallpaper);
        if config.wallpaper.weather.enabled {
            weather::refresh_async(config.wallpaper.weather.clone());
        }

        // Build extensible module registry
        let mut registry = ModuleRegistry::from_config(&config);
        if let Some(hook) = custom_register.as_ref() {
            hook(&mut registry);
        }

        // Load initial theme CSS
        let css_provider = gtk4::CssProvider::new();
        let active_theme_name = state
            .active_theme
            .as_deref()
            .unwrap_or(&config.theme)
            .to_string();
        let initial_theme = theme::resolve_theme(&config, &active_theme_name);
        let theme_fader = theme_fade::ThemeFader::new(css_provider.clone());
        theme_fader.set(&config, &initial_theme);

        if let Some(display) = gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &display,
                &css_provider,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }

        // Channels connecting background threads & UI components
        let (ipc_tx, ipc_rx) = async_channel::unbounded::<IpcRequest>();
        let (bar_action_tx, bar_action_rx) = async_channel::unbounded::<BarAction>();
        let (overlay_sig_tx, overlay_sig_rx) = async_channel::unbounded::<OverlaySignal>();
        let (hypr_tx, hypr_rx) = async_channel::unbounded::<hyprland::HyprEvent>();

        if let Err(err) = ipc::spawn_server(ipc_tx.clone()) {
            eprintln!("laishell: {err}");
        }
        hyprland::spawn_event_listener(hypr_tx);

        let bar_manager = Rc::new(RefCell::new(BarManager::new()));
        bar_manager
            .borrow_mut()
            .rebuild(app, &config, &bar_action_tx);

        let overlay = CommandOverlay::new(
            app,
            config.clone(),
            state.clone(),
            registry,
            overlay_sig_tx,
        );

        let current_config = Rc::new(RefCell::new(config.clone()));
        watch_pywal_colors(&theme_fader, &current_config);

        // Shortcut hotkeys (`keybinds.shortcuts[].global`) are registered with Hyprland.
        apply_global_hotkeys(&config);

        // Built-in lockscreen (`laishell lock`), weather popover, and polkit password pop-up.
        let weather_popover = {
            let bar_mgr = Rc::clone(&bar_manager);
            weather_popover::WeatherPopover::new(
                ipc_tx.clone(),
                Rc::new(move || {
                    bar_mgr.borrow().refresh_weather();
                }),
            )
        };
        let lock_screen = crate::lock::LockScreen::new();
        {
            let ov_ref = Rc::clone(&overlay);
            let wp_ref = weather_popover.clone();
            lock_screen.connect_started(move || {
                ov_ref.borrow_mut().close();
                wp_ref.close();
            });
        }
        let polkit_agent = crate::polkit::PolkitAgent::start(&config.polkit);
        // Notification pop-ups and history (`org.freedesktop.Notifications`).
        let notify_daemon = crate::notify::NotificationDaemon::start(&config.notifications);
        // Auto lock / screen off / suspend timers, lock before sleep, `loginctl lock-session`.
        let idle_ctl = crate::lock::idle::IdleController::start(lock_screen.clone(), &config);

        // Keeps bar power pills, auto live-wallpaper state, and user profile hooks in sync
        // whenever the system power profile, AC power state, or `power.adapt_shell` changes.
        let last_profile = Rc::new(Cell::new(power::cached_profile()));
        let last_want_animated = Rc::new(Cell::new(wallpaper::should_use_animation(
            &config.wallpaper,
            &state,
        )));
        let sync_power_state: Rc<dyn Fn()> = {
            let cfg_ref = Rc::clone(&current_config);
            let bar_mgr = Rc::clone(&bar_manager);
            let last_profile = Rc::clone(&last_profile);
            let last_want_animated = Rc::clone(&last_want_animated);
            Rc::new(move || {
                bar_mgr.borrow().refresh_power_profile();
                let cfg = cfg_ref.borrow().clone();
                let mut st = RuntimeState::load();
                let want_animated = wallpaper::should_use_animation(&cfg.wallpaper, &st);
                if want_animated != last_want_animated.replace(want_animated)
                    && wallpaper::effective_animation_mode(&cfg.wallpaper, &st)
                        == crate::config::AnimationMode::Auto
                {
                    wallpaper::restore_last_wallpaper(&cfg.wallpaper, &mut st);
                }
                let active = power::cached_profile();
                if active != last_profile.replace(active) {
                    if let Some(profile) = active {
                        power::run_profile_hook(&cfg.effective_power(&st), profile);
                    }
                }
            })
        };

        watch_power_profiles(Rc::clone(&sync_power_state));

        // Authoritative profile from power-profiles-daemon, read off the main thread. When it
        // differs from the sysfs seed, refresh the pill and wallpaper mode, but don't treat
        // the correction as a profile switch (no profile hook).
        {
            let sync_power = Rc::clone(&sync_power_state);
            let last_profile = Rc::clone(&last_profile);
            glib::MainContext::default().spawn_local(async move {
                let seeded = power::cached_profile();
                let _ = gtk4::gio::spawn_blocking(power::refresh_profile_cache).await;
                let active = power::cached_profile();
                if active != seeded {
                    last_profile.set(active);
                    sync_power();
                }
            });
        }

        // Monitor AC power transitions so `animation_mode: auto` automatically switches between
        // mpvpaper (plugged in, not in Power saver) and hyprpaper (on battery or Power saver).
        {
            let sync_power = Rc::clone(&sync_power_state);
            glib::timeout_add_seconds_local(5, move || {
                sync_power();
                glib::ControlFlow::Continue
            });
        }

        // Sync bar weather pills, live weather wallpaper canvas, thumbnail previews, and
        // collection auto-switch whenever weather data or preview state changes.
        {
            let cfg_ref = Rc::clone(&current_config);
            let bar_mgr = Rc::clone(&bar_manager);
            let last_gen = Cell::new(weather::generation());
            let last_fetched = Cell::new(
                weather::current_snapshot()
                    .map(|s| s.fetched_at)
                    .unwrap_or(0),
            );
            glib::timeout_add_seconds_local(2, move || {
                let cur_gen = weather::generation();
                if cur_gen != last_gen.get() {
                    last_gen.set(cur_gen);
                    bar_mgr.borrow().refresh_weather();
                    let cfg = cfg_ref.borrow().clone();
                    wallfade::refresh_live_weather_now(Some(&cfg.wallpaper.weather));
                    if cfg.wallpaper.weather.enabled {
                        let mut st = RuntimeState::load();
                        let _ = wallpaper::apply_weather_auto_switch(&cfg.wallpaper, &mut st);
                    }
                    if let Some(snap) = weather::current_snapshot() {
                        if snap.fetched_at != last_fetched.get() {
                            last_fetched.set(snap.fetched_at);
                            let eff = weather::effective_weather(&cfg.wallpaper.weather);
                            std::thread::spawn(move || {
                                weather_scene::refresh_all_previews(&eff);
                            });
                        }
                    }
                }
                glib::ControlFlow::Continue
            });
        }

        // Periodic forecast refresh + astronomical day/night auto-switch check.
        {
            let cfg_ref = Rc::clone(&current_config);
            glib::timeout_add_seconds_local(60, move || {
                let cfg = cfg_ref.borrow().clone();
                if !cfg.wallpaper.weather.enabled {
                    return glib::ControlFlow::Continue;
                }
                let refresh_secs = (cfg.wallpaper.weather.refresh_minutes.max(5) as i64) * 60;
                let now = chrono::Utc::now().timestamp();
                let stale = weather::current_snapshot()
                    .map(|s| now - s.fetched_at >= refresh_secs)
                    .unwrap_or(true);
                if stale {
                    weather::refresh_async(cfg.wallpaper.weather.clone());
                } else {
                    let mut st = RuntimeState::load();
                    let _ = wallpaper::apply_weather_auto_switch(&cfg.wallpaper, &mut st);
                }
                glib::ControlFlow::Continue
            });
        }

        // Forward bar widget clicks into IPC request channel
        {
            let ipc_tx = ipc_tx.clone();
            glib::MainContext::default().spawn_local(async move {
                while let Ok(action) = bar_action_rx.recv().await {
                    if let Some(req) = bar_action_to_ipc(action) {
                        let _ = ipc_tx.send(req).await;
                    }
                }
            });
        }

        // Refits the bars once the monitor layout has settled. Hyprland emits several events per
        // change and GDK lags behind, so requests within 700ms collapse into one. `force` = full
        // rebuild (hotplug replaces GDK's monitor objects); otherwise only rebuild when the set of
        // monitors that should have a bar changed (e.g. an output started mirroring).
        let schedule_bar_rebuild: Rc<dyn Fn(bool)> = {
            let bar_mgr = Rc::clone(&bar_manager);
            let cfg_ref = Rc::clone(&current_config);
            let app_ref = app.clone();
            let bar_tx = bar_action_tx.clone();
            let pending = Rc::new(std::cell::Cell::new(false));
            let force_pending = Rc::new(std::cell::Cell::new(false));
            Rc::new(move |force: bool| {
                if force {
                    force_pending.set(true);
                }
                if pending.replace(true) {
                    return;
                }
                let bar_mgr = Rc::clone(&bar_mgr);
                let cfg_ref = Rc::clone(&cfg_ref);
                let app_ref = app_ref.clone();
                let bar_tx = bar_tx.clone();
                let pending = Rc::clone(&pending);
                let force_pending = Rc::clone(&force_pending);
                glib::timeout_add_local_once(std::time::Duration::from_millis(700), move || {
                    pending.set(false);
                    let cfg = cfg_ref.borrow().clone();
                    if force_pending.replace(false) {
                        bar_mgr.borrow_mut().rebuild(&app_ref, &cfg, &bar_tx);
                    } else {
                        bar_mgr.borrow_mut().refit(&app_ref, &cfg, &bar_tx);
                    }
                });
            })
        };

        // Coalesce Hyprland's multi-event workspace bursts (createworkspace + createworkspacev2 +
        // workspace + workspacev2 + destroyworkspace) into a single refresh once settled.
        let schedule_workspaces_refresh: Rc<dyn Fn()> = {
            let bar_mgr = Rc::clone(&bar_manager);
            let pending = Rc::new(std::cell::Cell::new(false));
            Rc::new(move || {
                if pending.replace(true) {
                    return;
                }
                let bar_mgr = Rc::clone(&bar_mgr);
                let pending = Rc::clone(&pending);
                glib::timeout_add_local_once(Duration::from_millis(16), move || {
                    pending.set(false);
                    bar_mgr.borrow().refresh_workspaces();
                });
            })
        };

        // Handle Hyprland live events (workspaces, active window, monitor hotplug)
        {
            let bar_mgr = Rc::clone(&bar_manager);
            let schedule_bar_rebuild = Rc::clone(&schedule_bar_rebuild);
            let cfg_for_hotkeys = Rc::clone(&current_config);
            let schedule_workspaces_refresh = Rc::clone(&schedule_workspaces_refresh);
            glib::MainContext::default().spawn_local(async move {
                while let Ok(ev) = hypr_rx.recv().await {
                    match ev {
                        hyprland::HyprEvent::WorkspacesChanged => schedule_workspaces_refresh(),
                        hyprland::HyprEvent::ActiveWindowChanged(title) => {
                            bar_mgr.borrow().set_active_window(&title);
                        }
                        hyprland::HyprEvent::MonitorsChanged => schedule_bar_rebuild(true),
                        hyprland::HyprEvent::ConfigReloaded => {
                            schedule_bar_rebuild(false);
                            // A Hyprland config reload drops binds added at runtime.
                            apply_global_hotkeys(&cfg_for_hotkeys.borrow());
                            // Without the include line, a reload also drops the theme colours.
                            crate::system::hyprconf::after_hyprland_reload(
                                &cfg_for_hotkeys.borrow(),
                            );
                        }
                    }
                }
            });
        }

        // Handle overlay signals (live theme switching, config reload, mode badge sync)
        {
            let fader = Rc::clone(&theme_fader);
            let cfg_ref = Rc::clone(&current_config);
            let bar_mgr = Rc::clone(&bar_manager);
            let ov_ref = Rc::clone(&overlay);
            let wp_ref = weather_popover.clone();
            let app_ref = app.clone();
            let bar_tx = bar_action_tx.clone();
            let cfg_path_reload = resolved_cfg_path.clone();
            let custom_reg_ref = Rc::clone(&custom_register);
            let schedule_bar_rebuild = Rc::clone(&schedule_bar_rebuild);
            let idle_ctl = idle_ctl.clone();
            let sync_power = Rc::clone(&sync_power_state);

            glib::MainContext::default().spawn_local(async move {
                while let Ok(sig) = overlay_sig_rx.recv().await {
                    match sig {
                        OverlaySignal::ApplyTheme(name) => {
                            let cfg = cfg_ref.borrow().clone();
                            let resolved = theme::resolve_theme(&cfg, &name);
                            theme::run_theme_hook(&cfg, &resolved);
                            fader.fade_to(&cfg, resolved);
                        }
                        OverlaySignal::ReloadConfig => {
                            let (new_cfg, _) = load_config(Some(&cfg_path_reload));
                            let new_state = RuntimeState::load();
                            power::set_adapt_shell(new_cfg.effective_power(&new_state).adapt_shell);
                            let mut new_reg = ModuleRegistry::from_config(&new_cfg);
                            if let Some(hook) = custom_reg_ref.as_ref() {
                                hook(&mut new_reg);
                            }

                            let theme_name = new_state
                                .active_theme
                                .as_deref()
                                .unwrap_or(&new_cfg.theme)
                                .to_string();
                            let resolved = theme::resolve_theme(&new_cfg, &theme_name);
                            fader.fade_to(&new_cfg, resolved);

                            bar_mgr.borrow_mut().rebuild(&app_ref, &new_cfg, &bar_tx);
                            ov_ref
                                .borrow_mut()
                                .update_config(new_cfg.clone(), new_state, new_reg);
                            apply_global_hotkeys(&new_cfg);
                            idle_ctl.reload(&new_cfg);
                            if new_cfg.wallpaper.weather.enabled {
                                weather::refresh_async(new_cfg.wallpaper.weather.clone());
                            }
                            wallfade::refresh_live_weather_now(Some(&new_cfg.wallpaper.weather));
                            *cfg_ref.borrow_mut() = new_cfg;
                            sync_power();
                        }
                        // Mirroring, enabling or disabling an output may not emit a hotplug
                        // event, so the overlay reports its own display changes.
                        OverlaySignal::DisplayChanged => schedule_bar_rebuild(false),
                        OverlaySignal::LockSettingsChanged => {
                            idle_ctl.reload(&cfg_ref.borrow());
                        }
                        OverlaySignal::SettingsChanged => {
                            let cfg = cfg_ref.borrow().clone();
                            let st = RuntimeState::load();
                            power::set_adapt_shell(cfg.effective_power(&st).adapt_shell);
                            apply_global_hotkeys(&cfg);
                            bar_mgr.borrow_mut().rebuild(&app_ref, &cfg, &bar_tx);
                            idle_ctl.reload(&cfg);
                            sync_power();
                        }
                        OverlaySignal::PowerProfileChanged => {
                            sync_power();
                        }
                        OverlaySignal::VisibilityChanged(open) => {
                            if open {
                                wp_ref.close();
                            }
                            idle_ctl.set_overlay_open(open);
                            bar_mgr
                                .borrow()
                                .set_mode_label(if open { " CMD" } else { " VIM" });
                        }
                    }
                }
            });
        }

        // Handle incoming IPC requests (`laishell toggle`, `laishell open wifi`, etc.)
        {
            let ov_ref = Rc::clone(&overlay);
            let wp_ref = weather_popover.clone();
            let cfg_ref = Rc::clone(&current_config);
            let bar_mgr = Rc::clone(&bar_manager);
            let fader = Rc::clone(&theme_fader);
            let app_ref = app.clone();
            let bar_tx = bar_action_tx.clone();
            let cfg_path_reload = resolved_cfg_path.clone();
            let custom_reg_ref = Rc::clone(&custom_register);
            let lock_screen = lock_screen.clone();
            let polkit_agent = polkit_agent.clone();
            let notify_daemon = notify_daemon.clone();
            let idle_ctl = idle_ctl.clone();
            let sync_power = Rc::clone(&sync_power_state);
            let last_want_animated = Rc::clone(&last_want_animated);

            glib::MainContext::default().spawn_local(async move {
                while let Ok(req) = ipc_rx.recv().await {
                    match req {
                        IpcRequest::Toggle => {
                            wp_ref.close();
                            ov_ref.borrow_mut().toggle(&ov_ref);
                        }
                        IpcRequest::ToggleLeader => {
                            wp_ref.close();
                            ov_ref.borrow_mut().toggle_leader(&ov_ref);
                        }
                        IpcRequest::Open { module } => {
                            wp_ref.close();
                            ov_ref.borrow_mut().open_module_direct(&module, &ov_ref);
                        }
                        IpcRequest::Close => {
                            wp_ref.close();
                            ov_ref.borrow_mut().close();
                        }
                        IpcRequest::Exec { command } => {
                            ov_ref.borrow_mut().execute_ex_raw(&command, &ov_ref);
                        }
                        IpcRequest::OpenCommand { initial } => {
                            wp_ref.close();
                            ov_ref.borrow_mut().open_command(&initial, &ov_ref);
                        }
                        IpcRequest::Reload => {
                            let (new_cfg, _) = load_config(Some(&cfg_path_reload));
                            let new_state = RuntimeState::load();
                            power::set_adapt_shell(new_cfg.effective_power(&new_state).adapt_shell);
                            let mut new_reg = ModuleRegistry::from_config(&new_cfg);
                            if let Some(hook) = custom_reg_ref.as_ref() {
                                hook(&mut new_reg);
                            }
                            let theme_name = new_state
                                .active_theme
                                .as_deref()
                                .unwrap_or(&new_cfg.theme)
                                .to_string();
                            let resolved = theme::resolve_theme(&new_cfg, &theme_name);
                            fader.fade_to(&new_cfg, resolved);
                            bar_mgr.borrow_mut().rebuild(&app_ref, &new_cfg, &bar_tx);
                            ov_ref
                                .borrow_mut()
                                .update_config(new_cfg.clone(), new_state, new_reg);
                            if let Some(agent) = polkit_agent.as_ref() {
                                agent.update_config(&new_cfg.polkit);
                            }
                            if let Some(d) = notify_daemon.as_ref() {
                                d.update_config(&new_cfg.notifications);
                            }
                            apply_global_hotkeys(&new_cfg);
                            idle_ctl.reload(&new_cfg);
                            if new_cfg.wallpaper.weather.enabled {
                                weather::refresh_async(new_cfg.wallpaper.weather.clone());
                            }
                            wallfade::refresh_live_weather_now(Some(&new_cfg.wallpaper.weather));
                            *cfg_ref.borrow_mut() = new_cfg;
                            sync_power();
                        }
                        IpcRequest::WallpaperSet { query } => {
                            let cfg = cfg_ref.borrow().clone();
                            let mut st = RuntimeState::load();
                            let _ = wallpaper::apply_by_query(&query, &cfg.wallpaper, &mut st);
                        }
                        IpcRequest::WallpaperRandom => {
                            let cfg = cfg_ref.borrow().clone();
                            let mut st = RuntimeState::load();
                            let _ = wallpaper::apply_random(&cfg.wallpaper, &mut st);
                        }
                        IpcRequest::WallpaperRapidFire => {
                            let cfg = cfg_ref.borrow().clone();
                            if let Err(e) = wallpaper::rapid_fire(&cfg.wallpaper) {
                                eprintln!("laishell: {e}");
                            }
                        }
                        IpcRequest::WallpaperToggleAnimated => {
                            let cfg = cfg_ref.borrow().clone();
                            let mut st = RuntimeState::load();
                            let next =
                                wallpaper::effective_animation_mode(&cfg.wallpaper, &st).next();
                            st.animation_mode = Some(next);
                            let _ = st.save();
                            last_want_animated
                                .set(wallpaper::should_use_animation(&cfg.wallpaper, &st));
                            wallpaper::restore_last_wallpaper(&cfg.wallpaper, &mut st);
                        }
                        IpcRequest::WeatherPopover { monitor } => {
                            ov_ref.borrow_mut().close();
                            wp_ref.toggle(&cfg_ref.borrow(), monitor.as_deref());
                        }
                        IpcRequest::Lock => {
                            wp_ref.close();
                            ov_ref.borrow_mut().close();
                            lock_screen.lock(&cfg_ref.borrow());
                        }
                        IpcRequest::LockPreview { monitor } => {
                            wp_ref.close();
                            ov_ref.borrow_mut().close();
                            lock_screen.preview(&cfg_ref.borrow(), monitor.as_deref());
                        }
                        IpcRequest::Ping => {}
                    }
                }
            });
        }

        // Keep process alive even if bar is disabled in config
        let hold = app.hold();
        glib::timeout_add_local(Duration::from_secs(3600), move || {
            let _ = &hold;
            glib::ControlFlow::Continue
        });
    });

    // Pass empty argv to GTK so our `clap` flags don't confuse gtk4::Application
    let empty_args: Vec<String> = Vec::new();
    app.run_with_args(&empty_args);
    Ok(())
}

type PowerProfileWatchHandle = (
    gtk4::gio::DBusConnection,
    Vec<gtk4::gio::SignalSubscription>,
);

thread_local! {
    /// Keeps the colour-file monitors alive for the daemon's lifetime.
    static PYWAL_MONITORS: RefCell<Vec<gtk4::gio::FileMonitor>> = const { RefCell::new(Vec::new()) };
    /// Keeps system D-Bus power-profile signal subscriptions alive for the daemon's lifetime.
    static POWER_PROFILE_WATCH: RefCell<Option<PowerProfileWatchHandle>> = const { RefCell::new(None) };
}

/// Watches `power-profiles-daemon` / `tuned-ppd` on the system D-Bus so external profile changes
/// immediately update LaiShell's bar pill, Power module, live wallpapers, and hooks.
fn watch_power_profiles(on_change: Rc<dyn Fn()>) {
    use gtk4::gio;

    glib::MainContext::default().spawn_local(async move {
        let Ok(bus) = gio::bus_get_future(gio::BusType::System).await else {
            return;
        };

        let targets = [
            (
                "org.freedesktop.UPower.PowerProfiles",
                "/org/freedesktop/UPower/PowerProfiles",
            ),
            ("net.hadess.PowerProfiles", "/net/hadess/PowerProfiles"),
        ];

        let mut subs = Vec::new();
        for (bus_name, obj_path) in targets {
            let on_change = Rc::clone(&on_change);
            let sub = bus.subscribe_to_signal(
                Some(bus_name),
                Some("org.freedesktop.DBus.Properties"),
                Some("PropertiesChanged"),
                Some(obj_path),
                None,
                gio::DBusSignalFlags::NONE,
                move |signal| {
                    let Some((_, props, _)) = signal.parameters.get::<(
                        String,
                        std::collections::HashMap<String, glib::Variant>,
                        Vec<String>,
                    )>() else {
                        return;
                    };
                    let active_name = props.get("ActiveProfile").and_then(|v| {
                        v.get::<String>()
                            .or_else(|| v.as_variant().and_then(|inner| inner.get::<String>()))
                    });
                    if let Some(profile) = active_name
                        .as_deref()
                        .and_then(power::PowerProfile::from_ppd_name)
                    {
                        power::set_cached_profile(Some(profile));
                        on_change();
                    }
                },
            );
            subs.push(sub);
        }

        POWER_PROFILE_WATCH.with(|w| *w.borrow_mut() = Some((bus, subs)));
    });
}

/// Restyles the shell when the `pywal` theme is active and its colours change: laishell writes
/// new ones on every wallpaper change (from any process, e.g. `laishell wallpaper random`), and
/// pywal writes its own when run by hand.
fn watch_pywal_colors(
    fader: &Rc<theme_fade::ThemeFader>,
    cfg: &Rc<RefCell<crate::config::Config>>,
) {
    use gtk4::gio::{self, FileMonitorEvent, FileMonitorFlags};

    for path in theme::pywal_sources() {
        let Ok(monitor) =
            gio::File::for_path(&path).monitor_file(FileMonitorFlags::NONE, gio::Cancellable::NONE)
        else {
            continue;
        };
        let fader = Rc::clone(fader);
        let cfg = Rc::clone(cfg);
        monitor.connect_changed(move |_, _, _, event| {
            // Writes land as a create (laishell renames into place) or a finished change (pywal).
            if !matches!(
                event,
                FileMonitorEvent::Created | FileMonitorEvent::ChangesDoneHint
            ) {
                return;
            }
            let cfg = cfg.borrow();
            let state = RuntimeState::load();
            let active = state.active_theme.as_deref().unwrap_or(&cfg.theme);
            if active.eq_ignore_ascii_case("pywal") {
                let resolved = theme::resolve_theme(&cfg, active);
                fader.fade_to(&cfg, resolved);
            }
        });
        PYWAL_MONITORS.with(|m| m.borrow_mut().push(monitor));
    }
}

/// Registers the shortcut hotkeys with Hyprland on a worker thread (`hyprctl` round trips).
fn apply_global_hotkeys(config: &crate::config::Config) {
    let shortcuts = config.effective_keybinds(&RuntimeState::load()).shortcuts;
    std::thread::spawn(move || {
        for err in crate::system::keybinds::apply(&shortcuts) {
            eprintln!("laishell: shortcut hotkeys: {err}");
        }
    });
}
