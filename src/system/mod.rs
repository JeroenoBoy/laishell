pub mod apps;
pub mod audio;
pub mod bluetooth;
pub mod display;
pub mod hyprland;
pub mod idle;
pub mod media;
pub mod pam;
pub mod power;
pub mod stats;
pub mod wallpaper;
pub mod wifi;

use std::process::{Command, Stdio};

/// Helper to run a command and return stdout on success, or stderr/status error.
pub fn run_cmd(program: &str, args: &[&str]) -> Result<String, String> {
    let output = Command::new(program)
        .args(args)
        .output()
        .map_err(|e| format!("Failed to run `{program}`: {e}"))?;

    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let detail = if !stderr.is_empty() { stderr } else { stdout };
        Err(if detail.is_empty() {
            format!("`{program}` exited with {}", output.status)
        } else {
            detail
        })
    }
}

/// Spawns a shell command detached from laishell stdio so launched apps/services don't block.
pub fn spawn_shell_detached(cmd: &str) -> Result<(), String> {
    Command::new("sh")
        .arg("-c")
        .arg(cmd)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Failed to spawn command: {e}"))
}
