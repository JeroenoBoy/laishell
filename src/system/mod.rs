pub mod apps;
pub mod audio;
pub mod bluetooth;
pub mod clock;
pub mod display;
pub mod docker;
pub mod github;
pub mod hyprconf;
pub mod hyprland;
pub mod idle;
pub mod keybinds;
pub(crate) mod kingdom_art;
pub(crate) mod kingdom_scenes;
pub mod media;
pub mod monitor;
pub mod nix;
pub mod notifications;
pub mod pam;
mod pixel_train;
pub mod power;
pub mod screenshot;
pub mod stats;
pub mod wallcolors;
pub mod wallhaven;
pub mod wallpaper;
pub mod weather;
pub mod weather_scene;
pub mod wifi;

use std::ffi::{OsStr, OsString};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};

/// Session environment variables forwarded from `laishell` into transient `systemd --user` units
/// so apps launched from a manually-started daemon still connect to the active display/compositor
/// without leaking GTK/Nix wrapper variables (`GDK_PIXBUF_MODULE_FILE`, `GIO_EXTRA_MODULES`, …).
const FORWARDED_SESSION_ENV: &[&str] = &[
    "WAYLAND_DISPLAY",
    "DISPLAY",
    "HYPRLAND_INSTANCE_SIGNATURE",
    "XDG_CURRENT_DESKTOP",
    "XDG_SESSION_TYPE",
    "XDG_SESSION_DESKTOP",
    "PATH",
];

extern "C" {
    fn setsid() -> std::ffi::c_int;
}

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

/// Attempts to launch `program` inside its own transient `systemd --user` service under
/// `app.slice` with `ExitType=cgroup`.
///
/// Running launched apps in their own transient unit moves them out of `laishell.service`'s
/// cgroup so stopping or restarting `laishell` never kills them, while `ExitType=cgroup` keeps
/// forking/daemonizing commands (`xdg-open`, `mpvpaper -f`, wrapper scripts, `cmd &`) alive
/// until all of their processes exit.
fn try_spawn_systemd(program: &str, args: &[OsString]) -> bool {
    let mut cmd = Command::new("systemd-run");
    cmd.args([
        "--user",
        "--quiet",
        "--collect",
        "--no-block",
        "--slice=app.slice",
        "-p",
        "ExitType=cgroup",
    ]);

    if std::env::current_dir().ok().is_some_and(|d| d.is_dir()) {
        cmd.arg("--same-dir");
    }

    for var in FORWARDED_SESSION_ENV {
        if std::env::var_os(var).is_some_and(|v| !v.is_empty()) {
            cmd.arg("-E").arg(var);
        }
    }

    cmd.arg("--")
        .arg(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    cmd.status().is_ok_and(|s| s.success())
}

/// Fallback detached launcher for systems without a running `systemd --user` instance.
/// Places the child in a new session (`setsid`), detaches stdio, and reaps it in a background
/// thread so it survives `laishell` exiting and never lingers as a zombie.
fn spawn_detached_direct(program: &str, args: &[OsString]) -> Result<(), String> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    // SAFETY: `setsid(2)` is async-signal-safe per POSIX, and the freshly forked child is not a
    // process group leader (we intentionally do not also call `process_group(0)`).
    unsafe {
        cmd.pre_exec(|| {
            if setsid() == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to start {program}: {e}"))?;

    std::thread::spawn(move || {
        let _ = child.wait();
    });

    Ok(())
}

/// Spawns `program` detached from `laishell`'s cgroup, session, and stdio so launched apps and
/// daemons keep running if `laishell` closes or restarts.
pub fn spawn_detached<I, S>(program: &str, args: I) -> Result<(), String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let args: Vec<OsString> = args
        .into_iter()
        .map(|s| s.as_ref().to_os_string())
        .collect();

    if try_spawn_systemd(program, &args) {
        return Ok(());
    }

    spawn_detached_direct(program, &args)
}

/// Spawns a shell command detached from `laishell` so launched apps/services neither block nor
/// close when `laishell` exits or restarts.
pub fn spawn_shell_detached(cmd: &str) -> Result<(), String> {
    spawn_detached("sh", ["-c", cmd])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::Path;
    use std::time::{Duration, Instant};

    fn wait_for_file(path: &Path, timeout: Duration) -> Option<String> {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if let Ok(contents) = fs::read_to_string(path) {
                if !contents.trim().is_empty() {
                    return Some(contents);
                }
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        None
    }

    fn unique_tmp(name: &str) -> std::path::PathBuf {
        let pid = std::process::id();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        std::env::temp_dir().join(format!("laishell-{name}-{pid}-{nanos}"))
    }

    fn parse_proc_sid(stat: &str) -> i32 {
        let after_comm = stat
            .rsplit_once(')')
            .expect("comm terminator in /proc/stat")
            .1;
        let fields: Vec<&str> = after_comm.split_whitespace().collect();
        // Fields after `)`: 0=state, 1=ppid, 2=pgrp, 3=session
        fields[3].parse::<i32>().expect("numeric session id")
    }

    #[test]
    fn direct_fallback_creates_new_session() {
        let out = unique_tmp("direct-sid");
        let done = std::path::PathBuf::from(format!("{}.done", out.display()));
        let script = format!(
            "cat /proc/self/stat > '{}' && mv '{}' '{}'",
            out.display(),
            out.display(),
            done.display()
        );

        spawn_detached_direct("sh", &[OsString::from("-c"), OsString::from(script)])
            .expect("direct spawn should succeed");

        let child_stat = wait_for_file(&done, Duration::from_secs(3))
            .expect("detached child should write /proc/self/stat");

        let _ = fs::remove_file(&done);
        let _ = fs::remove_file(&out);

        let child_sid = parse_proc_sid(&child_stat);
        let self_stat = fs::read_to_string("/proc/self/stat").expect("read /proc/self/stat");
        let self_sid = parse_proc_sid(&self_stat);

        assert_ne!(
            child_sid, self_sid,
            "fallback detached process must run in its own session"
        );
    }

    #[test]
    fn spawn_detached_reports_missing_binary() {
        let err = spawn_detached(
            "laishell-nonexistent-binary-xyz-987654",
            std::iter::empty::<&str>(),
        )
        .unwrap_err();
        assert!(
            err.contains("laishell-nonexistent-binary-xyz-987654"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn spawn_shell_detached_keeps_forked_grandchild_and_escapes_cgroup_under_systemd() {
        let out = unique_tmp("shell-cgroup");
        let done = std::path::PathBuf::from(format!("{}.done", out.display()));

        // Spawn a backgrounded process and let the initial `sh` exit immediately to verify
        // `ExitType=cgroup` (and direct fallback) never kills forked grandchildren.
        let script = format!(
            "(sleep 0.2; cat /proc/self/cgroup > '{}' && mv '{}' '{}') &",
            out.display(),
            out.display(),
            done.display()
        );

        spawn_shell_detached(&script).expect("spawn_shell_detached should succeed");

        let child_cgroup = wait_for_file(&done, Duration::from_secs(4))
            .expect("forked grandchild should survive initial shell exit")
            .trim()
            .to_string();

        let _ = fs::remove_file(&done);
        let _ = fs::remove_file(&out);

        // When `systemd-run --user` is active, the launched process must live in a different
        // cgroup under `app.slice` rather than the caller's unit.
        let systemd_available = Command::new("systemd-run")
            .args([
                "--user",
                "--quiet",
                "--collect",
                "--no-block",
                "-p",
                "ExitType=cgroup",
                "--",
                "true",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());

        if systemd_available {
            let self_cgroup = fs::read_to_string("/proc/self/cgroup")
                .unwrap_or_default()
                .trim()
                .to_string();
            assert_ne!(
                child_cgroup, self_cgroup,
                "launched app should escape caller's cgroup (both were {child_cgroup})"
            );
            assert!(
                child_cgroup.contains("app.slice"),
                "launched app should run under app.slice, got {child_cgroup}"
            );
        }
    }
}
