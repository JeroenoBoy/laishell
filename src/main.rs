use clap::{Parser, Subcommand};
use laishell::config::{load_config, Config, RuntimeState};
use laishell::ipc::{self, IpcRequest};
use laishell::system::wallpaper;
use laishell::ui;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser, Debug)]
#[command(
    name = "laishell",
    version,
    about = "Extensible Vim-keybind desktop shell and configurable top bar for Hyprland"
)]
struct Cli {
    /// Path to portable YAML config file (defaults to ~/.config/laishell/config.yaml).
    #[arg(short, long, global = true)]
    config: Option<PathBuf>,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Run the GTK4 layer-shell daemon (top bar + command overlay + IPC server).
    Daemon,
    /// Toggle Vim Command Mode overlay (bind this to Super+Space in Hyprland).
    Toggle,
    /// Toggle the Leader (which-key) menu directly, instead of the default launcher view.
    Leader,
    /// Open a specific module directly (apps, wifi, bluetooth, audio, display, wallpaper, theme, power, containers, or custom id).
    Open { module: String },
    /// Open the app launcher with the search bar focused, optionally pre-filled
    /// (e.g. `laishell apps firefox`). Bind it to a key for an instant launcher.
    #[command(visible_alias = "launcher")]
    Apps {
        /// Search text to start with.
        query: Vec<String>,
    },
    /// Open the App Launcher with the `:` Ex-command line active, optionally pre-filled (e.g. `laishell command vol `).
    #[command(visible_alias = "cmd")]
    Command {
        /// Ex-command text to start with.
        initial: Vec<String>,
    },
    /// Take a screenshot: freeze every screen and pick a region, window or screen
    /// (`all` captures every screen at once, without the picker).
    #[command(visible_aliases = ["shot", "ss"])]
    Screenshot {
        /// Mode the picker starts in (default: `screenshot.default_mode`).
        #[arg(value_parser = ["region", "window", "screen", "all"])]
        mode: Option<String>,
    },
    /// Close the Vim Command Mode overlay.
    Close,
    /// Execute a Vim Ex-command (e.g. `:theme tokyo-night`, `:wall random`, `:vol 60`).
    Exec { command: String },
    /// Live-reload config.yaml, bar layout, custom modules, and active theme.
    Reload,
    /// Lock the session with the built-in lockscreen (runs on its own if the daemon is down).
    Lock {
        /// Only show the lockscreen (nothing is locked): Esc, your password or a fingerprint
        /// closes it. Handy for trying out `lock:` settings.
        #[arg(long)]
        preview: bool,
        /// Monitor connector for --preview (e.g. `eDP-1`). Default: every monitor.
        #[arg(long, requires = "preview")]
        monitor: Option<String>,
    },
    /// Wallpaper management shortcuts (works with or without running daemon).
    Wallpaper {
        #[command(subcommand)]
        action: WallpaperCmd,
    },
    /// Print the default portable config.yaml to stdout.
    PrintDefaultConfig,
}

#[derive(Subcommand, Debug)]
enum WallpaperCmd {
    /// Set wallpaper matching query name/id.
    Set { query: String },
    /// Apply a random wallpaper from configured directories.
    Random,
    /// Cycle playback mode (Auto AC -> Animated -> Static).
    ToggleMode,
    /// Rapid-fire through random wallpapers for 5 seconds (needs the running daemon).
    RapidFire,
    /// Control live weather wallpapers (`train`, `window`, `bridge`, `fjord`, `harbor`, `tarn`, `auto [on|off]`, `refresh`, `status`).
    Weather {
        /// Optional action (`train`, `window`, `bridge`, `fjord`, `harbor`, `tarn`, `auto`, `refresh`, `status`).
        args: Vec<String>,
    },
    /// List discovered wallpapers.
    List,
}

fn write_line_safe(line: &str) -> Result<bool, String> {
    match writeln!(io::stdout(), "{line}") {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(false),
        Err(e) => Err(e.to_string()),
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();

    let result = match cli.command.unwrap_or(Commands::Daemon) {
        Commands::Daemon => ui::run_daemon(cli.config, None),
        Commands::Toggle => dispatch_ipc(&IpcRequest::Toggle),
        Commands::Leader => dispatch_ipc(&IpcRequest::ToggleLeader),
        Commands::Open { module } => dispatch_ipc(&IpcRequest::Open { module }),
        Commands::Apps { query } => {
            let query = query.join(" ");
            if query.trim().is_empty() {
                dispatch_ipc(&IpcRequest::Open {
                    module: "apps".to_string(),
                })
            } else {
                dispatch_ipc(&IpcRequest::Exec {
                    command: format!("run {query}"),
                })
            }
        }
        Commands::Command { initial } => dispatch_ipc(&IpcRequest::OpenCommand {
            initial: initial.join(" "),
        }),
        Commands::Screenshot { mode } => dispatch_ipc(&IpcRequest::Exec {
            command: format!("screenshot {}", mode.unwrap_or_default())
                .trim_end()
                .to_string(),
        }),
        Commands::Close => dispatch_ipc(&IpcRequest::Close),
        Commands::Exec { command } => dispatch_ipc(&IpcRequest::Exec { command }),
        Commands::Reload => dispatch_ipc(&IpcRequest::Reload),
        // Prefer the daemon; if it isn't running, lock from this process and wait for unlock.
        Commands::Lock { preview, monitor } => {
            let request = if preview {
                IpcRequest::LockPreview {
                    monitor: monitor.clone(),
                }
            } else {
                IpcRequest::Lock
            };
            match ipc::send_request(&request) {
                Ok(resp) if resp.ok => Ok(()),
                _ => laishell::lock::run_standalone(
                    load_config(cli.config.as_deref()).0,
                    preview.then_some(monitor),
                ),
            }
        }
        Commands::Wallpaper { action } => handle_wallpaper_cli(action, cli.config),
        Commands::PrintDefaultConfig => serde_yaml::to_string(&Config::default())
            .map_err(|e| e.to_string())
            .and_then(|yaml| write_line_safe(&yaml).map(|_| ())),
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("laishell: {err}");
            ExitCode::FAILURE
        }
    }
}

fn dispatch_ipc(req: &IpcRequest) -> Result<(), String> {
    let resp = ipc::send_request(req)?;
    if resp.ok {
        Ok(())
    } else {
        Err(resp.message)
    }
}

fn handle_wallpaper_cli(action: WallpaperCmd, config_path: Option<PathBuf>) -> Result<(), String> {
    let (cfg, _) = load_config(config_path.as_deref());
    let mut state = RuntimeState::load();

    match action {
        WallpaperCmd::List => {
            for wp in wallpaper::discover_wallpapers(&cfg.wallpaper) {
                let kind = if wp.is_weather_scene() {
                    "live-weather"
                } else {
                    match (wp.static_path.is_some(), wp.video_path.is_some()) {
                        (true, true) => "static+animated",
                        (true, false) => "static",
                        (false, true) => "animated",
                        (false, false) => "none",
                    }
                };
                if !write_line_safe(&format!("{}\t[{kind}]", wp.id))? {
                    break;
                }
            }
            Ok(())
        }
        WallpaperCmd::Set { query } => {
            let msg = wallpaper::apply_by_query(&query, &cfg.wallpaper, &mut state)?;
            let _ = write_line_safe(&msg)?;
            Ok(())
        }
        WallpaperCmd::Random => {
            let msg = wallpaper::apply_random(&cfg.wallpaper, &mut state)?;
            let _ = write_line_safe(&msg)?;
            Ok(())
        }
        WallpaperCmd::RapidFire => dispatch_ipc(&IpcRequest::WallpaperRapidFire)
            .map_err(|e| format!("rapid fire needs the laishell daemon ({e})")),
        WallpaperCmd::Weather { args } => {
            let joined = args.join(" ");
            let trimmed = joined.trim();
            if trimmed.eq_ignore_ascii_case("status") {
                let _ = laishell::system::weather::load_cached();
                let eff = laishell::system::weather::effective_weather(&cfg.wallpaper.weather);
                let temp = cfg.wallpaper.weather.temp_unit.format(eff.temp_c);
                let auto =
                    laishell::system::weather::effective_auto_switch(&cfg.wallpaper.weather, &state);
                let _ = write_line_safe(&format!(
                    "{}\t{}\t{}\tauto={}",
                    eff.location_name,
                    eff.condition.label(),
                    temp,
                    if auto { "on" } else { "off" }
                ))?;
                return Ok(());
            }
            // Prefer routing to the running daemon so live animation and transitions run inside it.
            let cmd = if trimmed.is_empty() {
                "weather".to_string()
            } else {
                format!("weather {trimmed}")
            };
            if dispatch_ipc(&IpcRequest::Exec { command: cmd }).is_ok() {
                return Ok(());
            }
            // Fallback when daemon is not running: handle scenes, auto-switch, and refresh locally.
            if let Some(scene) = laishell::system::weather_scene::WeatherSceneId::parse(trimmed) {
                let _ = laishell::system::weather::load_cached();
                let msg = wallpaper::apply_weather_scene(scene, &cfg.wallpaper, &mut state)?;
                let _ = write_line_safe(&msg)?;
                return Ok(());
            }
            if trimmed.eq_ignore_ascii_case("refresh") {
                let snap = laishell::system::weather::refresh_blocking(&cfg.wallpaper.weather)?;
                let _ = wallpaper::apply_weather_auto_switch(&cfg.wallpaper, &mut state);
                let _ = write_line_safe(&format!(
                    "{}: {} ({})",
                    snap.location_name,
                    snap.current.condition.label(),
                    cfg.wallpaper.weather.temp_unit.format(snap.current.temp_c)
                ))?;
                return Ok(());
            }
            if trimmed.to_ascii_lowercase().starts_with("auto") {
                let rest = trimmed[4..].trim().to_ascii_lowercase();
                let curr =
                    laishell::system::weather::effective_auto_switch(&cfg.wallpaper.weather, &state);
                let next = match rest.as_str() {
                    "on" | "true" | "1" => true,
                    "off" | "false" | "0" => false,
                    _ => !curr,
                };
                let _ = laishell::system::weather::load_cached();
                let msg = wallpaper::set_weather_auto_switch(next, &cfg.wallpaper, &mut state)?;
                let _ = write_line_safe(&msg)?;
                return Ok(());
            }
            Err("Start `laishell daemon` or pass one of: train, window, bridge, fjord, harbor, tarn, auto [on|off], refresh, status".to_string())
        }
        WallpaperCmd::ToggleMode => {
            let next = wallpaper::effective_animation_mode(&cfg.wallpaper, &state).next();
            state.animation_mode = Some(next);
            let _ = state.save();
            wallpaper::restore_last_wallpaper(&cfg.wallpaper, &mut state);
            let _ = write_line_safe(&format!("Wallpaper mode -> {}", next.label()))?;
            Ok(())
        }
    }
}
