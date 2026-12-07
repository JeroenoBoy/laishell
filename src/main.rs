use clap::{Parser, Subcommand};
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use vim_shell::config::{load_config, Config, RuntimeState};
use vim_shell::ipc::{self, IpcRequest};
use vim_shell::system::wallpaper;
use vim_shell::ui;

#[derive(Parser, Debug)]
#[command(
    name = "vim-shell",
    version,
    about = "Extensible Vim-keybind desktop shell and configurable top bar for Hyprland"
)]
struct Cli {
    /// Path to portable YAML config file (defaults to ~/.config/vim-shell/config.yaml).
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
    /// Open a specific module directly (apps, wifi, bluetooth, audio, display, wallpaper, theme, power, or custom id).
    Open { module: String },
    /// Close the Vim Command Mode overlay.
    Close,
    /// Execute a Vim Ex-command (e.g. `:theme tokyo-night`, `:wall random`, `:vol 60`).
    Exec { command: String },
    /// Live-reload config.yaml, bar layout, custom modules, and active theme.
    Reload,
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
        Commands::Close => dispatch_ipc(&IpcRequest::Close),
        Commands::Exec { command } => dispatch_ipc(&IpcRequest::Exec { command }),
        Commands::Reload => dispatch_ipc(&IpcRequest::Reload),
        Commands::Wallpaper { action } => handle_wallpaper_cli(action, cli.config),
        Commands::PrintDefaultConfig => serde_yaml::to_string(&Config::default())
            .map_err(|e| e.to_string())
            .and_then(|yaml| write_line_safe(&yaml).map(|_| ())),
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("vim-shell: {err}");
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
                let kind = match (wp.static_path.is_some(), wp.video_path.is_some()) {
                    (true, true) => "static+animated",
                    (true, false) => "static",
                    (false, true) => "animated",
                    (false, false) => "none",
                };
                if !write_line_safe(&format!("{}\t[{}]", wp.id, kind))? {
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
