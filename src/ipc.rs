use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum IpcRequest {
    Toggle,
    ToggleLeader,
    Open {
        module: String,
    },
    Close,
    Exec {
        command: String,
    },
    /// Open the App Launcher with the `:` Ex-command line active, optionally pre-filled.
    OpenCommand {
        #[serde(default)]
        initial: String,
    },
    Reload,
    WallpaperSet {
        query: String,
    },
    WallpaperRandom,
    WallpaperToggleAnimated,
    /// Rapid-fire through random wallpapers (`laishell wallpaper rapid-fire`).
    WallpaperRapidFire,
    /// Toggle the top-bar weather preview popover (optionally anchored to one monitor).
    WeatherPopover {
        #[serde(default)]
        monitor: Option<String>,
    },
    /// Lock the session with the built-in lockscreen.
    Lock,
    /// Show the lockscreen without locking (on one monitor, or all).
    LockPreview {
        #[serde(default)]
        monitor: Option<String>,
    },
    Ping,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IpcResponse {
    pub ok: bool,
    pub message: String,
}

impl IpcResponse {
    pub fn ok(message: impl Into<String>) -> Self {
        Self {
            ok: true,
            message: message.into(),
        }
    }

    pub fn err(message: impl Into<String>) -> Self {
        Self {
            ok: false,
            message: message.into(),
        }
    }
}

pub fn socket_path() -> PathBuf {
    if let Ok(runtime_dir) = std::env::var("XDG_RUNTIME_DIR") {
        if !runtime_dir.is_empty() {
            return PathBuf::from(runtime_dir).join("laishell.sock");
        }
    }
    let user = std::env::var("USER").unwrap_or_else(|_| "user".to_string());
    PathBuf::from(format!("/tmp/laishell-{user}.sock"))
}

pub fn send_request(req: &IpcRequest) -> Result<IpcResponse, String> {
    let path = socket_path();
    let mut stream = UnixStream::connect(&path).map_err(|e| {
        format!(
            "Could not connect to laishell daemon at {}: {e}\nStart it with: laishell daemon",
            path.display()
        )
    })?;
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .map_err(|e| e.to_string())?;
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .map_err(|e| e.to_string())?;

    let mut payload = serde_json::to_string(req).map_err(|e| e.to_string())?;
    payload.push('\n');
    stream
        .write_all(payload.as_bytes())
        .map_err(|e| e.to_string())?;
    stream.flush().map_err(|e| e.to_string())?;

    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).map_err(|e| e.to_string())?;
    if line.trim().is_empty() {
        return Ok(IpcResponse::ok("ok"));
    }
    serde_json::from_str(&line).map_err(|e| format!("Invalid daemon response: {e}"))
}

/// Starts the Unix domain socket IPC server on a background thread and forwards requests
/// to the GTK4 main loop via `async_channel`.
pub fn spawn_server(tx: async_channel::Sender<IpcRequest>) -> Result<(), String> {
    let path = socket_path();
    if path.exists() {
        // Check if another daemon is actually listening before removing stale socket
        if UnixStream::connect(&path).is_ok() {
            return Err(format!(
                "laishell daemon is already running (socket active at {})",
                path.display()
            ));
        }
        let _ = fs::remove_file(&path);
    }

    let listener = UnixListener::bind(&path)
        .map_err(|e| format!("Failed to bind IPC socket {}: {e}", path.display()))?;

    std::thread::Builder::new()
        .name("laishell-ipc".to_string())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                let tx = tx.clone();
                handle_client(stream, tx);
            }
        })
        .map_err(|e| format!("Failed to spawn IPC thread: {e}"))?;

    Ok(())
}

fn handle_client(mut stream: UnixStream, tx: async_channel::Sender<IpcRequest>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));

    let mut line = String::new();
    let read_res = {
        let mut reader = BufReader::new(&stream);
        reader.read_line(&mut line)
    };

    let response = match read_res {
        Ok(0) => return,
        Ok(_) => match serde_json::from_str::<IpcRequest>(line.trim()) {
            Ok(IpcRequest::Ping) => IpcResponse::ok("pong"),
            Ok(req) => match tx.send_blocking(req) {
                Ok(()) => IpcResponse::ok("dispatched"),
                Err(e) => IpcResponse::err(format!("daemon channel closed: {e}")),
            },
            Err(e) => IpcResponse::err(format!("invalid request: {e}")),
        },
        Err(e) => IpcResponse::err(format!("read error: {e}")),
    };

    if let Ok(mut raw) = serde_json::to_string(&response) {
        raw.push('\n');
        let _ = stream.write_all(raw.as_bytes());
        let _ = stream.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_command_round_trips() {
        let req = IpcRequest::OpenCommand {
            initial: "vol 50".to_string(),
        };
        let json = serde_json::to_string(&req).unwrap();
        assert_eq!(json, r#"{"type":"open_command","initial":"vol 50"}"#);
        match serde_json::from_str::<IpcRequest>(&json).unwrap() {
            IpcRequest::OpenCommand { initial } => assert_eq!(initial, "vol 50"),
            other => panic!("unexpected request: {other:?}"),
        }
    }

    #[test]
    fn open_command_initial_defaults_to_empty() {
        match serde_json::from_str::<IpcRequest>(r#"{"type":"open_command"}"#).unwrap() {
            IpcRequest::OpenCommand { initial } => assert!(initial.is_empty()),
            other => panic!("unexpected request: {other:?}"),
        }
    }
}
