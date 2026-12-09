//! Countdown timers and a stopwatch, shared by the Clock module and the `timer` bar widget.
//!
//! The state lives for the whole daemon, so timers keep running while the overlay is closed.
//! A watcher thread runs while any timer is counting down; when one reaches zero it sends a
//! desktop notification, plays the configured sound and runs the optional hook.

use crate::config::ClockConfig;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant, SystemTime};

#[derive(Debug, Clone)]
pub struct Timer {
    pub id: u64,
    pub label: String,
    /// The length the timer was set to (grows/shrinks with `+1 min` / `−1 min`).
    pub total: Duration,
    /// Wall-clock end time while running, so a timer that ends during suspend rings on resume.
    deadline: Option<SystemTime>,
    /// Time left while paused (or zero once done).
    left: Duration,
    pub done: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerState {
    Running,
    Paused,
    Done,
}

impl Timer {
    pub fn remaining(&self) -> Duration {
        match self.deadline {
            Some(d) => d
                .duration_since(SystemTime::now())
                .unwrap_or(Duration::ZERO),
            None => self.left,
        }
    }

    pub fn state(&self) -> TimerState {
        if self.done {
            TimerState::Done
        } else if self.deadline.is_some() {
            TimerState::Running
        } else {
            TimerState::Paused
        }
    }

    /// When the timer will ring (only while running).
    pub fn ends_at(&self) -> Option<SystemTime> {
        self.deadline
    }

    /// Display name: the label, or the length it was set to.
    pub fn name(&self) -> String {
        if self.label.is_empty() {
            format!("{} timer", format_duration_words(self.total))
        } else {
            self.label.clone()
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Stopwatch {
    accumulated: Duration,
    started: Option<Instant>,
    /// Total elapsed time at each lap press.
    pub laps: Vec<Duration>,
}

impl Stopwatch {
    pub fn elapsed(&self) -> Duration {
        self.accumulated + self.started.map_or(Duration::ZERO, |s| s.elapsed())
    }

    pub fn running(&self) -> bool {
        self.started.is_some()
    }

    /// Length of each lap (difference between consecutive lap totals).
    pub fn lap_splits(&self) -> Vec<Duration> {
        let mut prev = Duration::ZERO;
        self.laps
            .iter()
            .map(|&t| {
                let split = t.saturating_sub(prev);
                prev = t;
                split
            })
            .collect()
    }
}

#[derive(Default)]
struct State {
    timers: Vec<Timer>,
    next_id: u64,
    stopwatch: Stopwatch,
    config: ClockConfig,
    notices: Vec<String>,
    watcher_running: bool,
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();
/// Bumped on every change, so views showing timers know to redraw.
static GENERATION: AtomicU64 = AtomicU64::new(0);

fn state() -> MutexGuard<'static, State> {
    STATE
        .get_or_init(|| Mutex::new(State::default()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

fn bump() {
    GENERATION.fetch_add(1, Ordering::SeqCst);
}

pub fn generation() -> u64 {
    GENERATION.load(Ordering::SeqCst)
}

/// Keeps the alert settings (sound, notification, hook) in line with `config.yaml`.
pub fn set_config(cfg: &ClockConfig) {
    state().config = cfg.clone();
}

pub fn timers() -> Vec<Timer> {
    state().timers.clone()
}

pub fn stopwatch() -> Stopwatch {
    state().stopwatch.clone()
}

/// Messages about timers that rang, for the statusline.
pub fn take_notices() -> Vec<String> {
    std::mem::take(&mut state().notices)
}

/// Starts a new countdown and returns its id.
pub fn add_timer(duration: Duration, label: &str) -> u64 {
    let id = {
        let mut s = state();
        s.next_id += 1;
        let id = s.next_id;
        s.timers.push(Timer {
            id,
            label: label.trim().to_string(),
            total: duration,
            deadline: Some(SystemTime::now() + duration),
            left: duration,
            done: false,
        });
        id
    };
    bump();
    ensure_watcher();
    id
}

/// Pauses a running timer, resumes a paused one and restarts one that has rung.
pub fn toggle_timer(id: u64) -> Option<TimerState> {
    let new_state = {
        let mut s = state();
        let t = s.timers.iter_mut().find(|t| t.id == id)?;
        match t.state() {
            TimerState::Running => {
                t.left = t.remaining();
                t.deadline = None;
            }
            TimerState::Paused => t.deadline = Some(SystemTime::now() + t.left),
            TimerState::Done => {
                t.done = false;
                t.left = t.total;
                t.deadline = Some(SystemTime::now() + t.total);
            }
        }
        t.state()
    };
    bump();
    ensure_watcher();
    Some(new_state)
}

/// Adds (or with a negative `secs`, takes off) time. Never goes below one second left.
pub fn adjust_timer(id: u64, secs: i64) -> bool {
    {
        let mut s = state();
        let Some(t) = s.timers.iter_mut().find(|t| t.id == id) else {
            return false;
        };
        let delta = Duration::from_secs(secs.unsigned_abs());
        let min = Duration::from_secs(1);
        if t.done {
            if secs <= 0 {
                return false;
            }
            // Snooze: a rung timer starts again with the added time.
            t.done = false;
            t.total = delta;
            t.left = delta;
            t.deadline = Some(SystemTime::now() + delta);
        } else {
            let left = t.remaining();
            let new_left = if secs >= 0 {
                left + delta
            } else {
                left.saturating_sub(delta).max(min)
            };
            t.total = if secs >= 0 {
                t.total + delta
            } else {
                t.total.saturating_sub(left - new_left).max(new_left)
            };
            match t.deadline {
                Some(_) => t.deadline = Some(SystemTime::now() + new_left),
                None => t.left = new_left,
            }
        }
    }
    bump();
    ensure_watcher();
    true
}

pub fn remove_timer(id: u64) -> Option<Timer> {
    let removed = {
        let mut s = state();
        let pos = s.timers.iter().position(|t| t.id == id)?;
        s.timers.remove(pos)
    };
    bump();
    Some(removed)
}

/// Removes every timer that has rung; returns how many.
pub fn clear_done() -> usize {
    let n = {
        let mut s = state();
        let before = s.timers.len();
        s.timers.retain(|t| !t.done);
        before - s.timers.len()
    };
    bump();
    n
}

/// Starts or pauses the stopwatch; returns whether it is now running.
pub fn stopwatch_toggle() -> bool {
    let running = {
        let mut s = state();
        let sw = &mut s.stopwatch;
        match sw.started.take() {
            Some(start) => {
                sw.accumulated += start.elapsed();
                false
            }
            None => {
                sw.started = Some(Instant::now());
                true
            }
        }
    };
    bump();
    running
}

pub fn stopwatch_set_running(run: bool) -> bool {
    if stopwatch().running() != run {
        stopwatch_toggle();
    }
    run
}

/// Records a lap; returns its number, or `None` when the stopwatch isn't running.
pub fn stopwatch_lap() -> Option<usize> {
    let n = {
        let mut s = state();
        if !s.stopwatch.running() {
            return None;
        }
        let t = s.stopwatch.elapsed();
        s.stopwatch.laps.push(t);
        s.stopwatch.laps.len()
    };
    bump();
    Some(n)
}

pub fn stopwatch_reset() {
    state().stopwatch = Stopwatch::default();
    bump();
}

/// Runs a watcher thread while any timer counts down.
fn ensure_watcher() {
    {
        let mut s = state();
        if s.watcher_running || !s.timers.iter().any(|t| t.state() == TimerState::Running) {
            return;
        }
        s.watcher_running = true;
    }
    std::thread::spawn(|| loop {
        std::thread::sleep(Duration::from_millis(200));
        let (rung, cfg) = {
            let mut s = state();
            let mut rung = Vec::new();
            for t in s.timers.iter_mut() {
                if t.state() == TimerState::Running && t.remaining().is_zero() {
                    t.done = true;
                    t.deadline = None;
                    t.left = Duration::ZERO;
                    rung.push(t.clone());
                }
            }
            for t in &rung {
                s.notices.push(format!("󰀠 {} is done", t.name()));
            }
            if !s.timers.iter().any(|t| t.state() == TimerState::Running) {
                s.watcher_running = false;
            }
            (rung, s.config.clone())
        };
        if !rung.is_empty() {
            bump();
        }
        for t in &rung {
            alert(t, &cfg);
        }
        if !state().watcher_running {
            break;
        }
    });
}

fn alert(timer: &Timer, cfg: &ClockConfig) {
    let name = timer.name();
    if cfg.notify {
        let body = format!("Set for {}", format_duration_words(timer.total));
        let _ = std::process::Command::new("notify-send")
            .args([
                "--app-name=laishell",
                "--urgency=critical",
                "--icon=alarm-symbolic",
                &format!("{name} is done"),
                &body,
            ])
            .spawn()
            .map(|mut c| std::thread::spawn(move || c.wait()));
    }
    if let Some(sound) = sound_file(cfg) {
        std::thread::spawn(move || {
            let played = std::process::Command::new("pw-play")
                .arg(&sound)
                .status()
                .is_ok_and(|s| s.success());
            if !played {
                let _ = std::process::Command::new("paplay").arg(&sound).status();
            }
        });
    }
    if let Some(hook) = cfg
        .on_timer_done
        .as_deref()
        .filter(|h| !h.trim().is_empty())
    {
        let cmd = hook.replace("{label}", &shell_quote(&name));
        let _ = crate::system::spawn_shell_detached(&cmd);
    }
}

fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// The configured sound, or the freedesktop alarm sound from the icon/sound theme dirs.
fn sound_file(cfg: &ClockConfig) -> Option<String> {
    match cfg.sound.as_deref() {
        Some("") => None,
        Some(path) => Some(
            crate::config::expand_tilde(path)
                .to_string_lossy()
                .into_owned(),
        ),
        None => {
            let dirs = std::env::var("XDG_DATA_DIRS")
                .unwrap_or_else(|_| "/usr/local/share:/usr/share".to_string());
            let found = dirs
                .split(':')
                .chain(["/run/current-system/sw/share"])
                .map(|d| format!("{d}/sounds/freedesktop/stereo/alarm-clock-elapsed.oga"))
                .find(|p| std::path::Path::new(p).exists());
            found
        }
    }
}

/// Parses a timer like `5m`, `1h30m`, `90s`, `1:30` (m:s), `1:00:00`, `2.5m`, `5 min` or a bare
/// number of minutes, with any other words as the label: `25m focus`, `tea 4m`.
pub fn parse_timer_spec(input: &str) -> Option<(Duration, String)> {
    let tokens: Vec<&str> = input.split_whitespace().collect();
    // A duration at `i`: how many tokens it spans and its length (`5 min` spans two).
    let duration_at = |i: usize| -> Option<(usize, Duration)> {
        let tok = tokens.get(i)?;
        if let (Ok(n), Some(mult)) = (
            tok.parse::<f64>(),
            tokens.get(i + 1).and_then(|u| unit_seconds(u)),
        ) {
            return seconds(n * mult).map(|d| (2, d));
        }
        parse_duration(tok).map(|d| (1, d))
    };
    let start = (0..tokens.len()).find(|&i| duration_at(i).is_some())?;
    // Consecutive parts add up: `1h 30m`, `1 hour 15 min`.
    let mut end = start;
    let mut total = Duration::ZERO;
    while let Some((span, d)) = duration_at(end) {
        total += d;
        end += span;
    }
    let label = tokens[..start]
        .iter()
        .chain(&tokens[end..])
        .copied()
        .collect::<Vec<_>>()
        .join(" ");
    Some((total, label))
}

fn seconds(secs: f64) -> Option<Duration> {
    (1.0..100.0 * 86_400.0)
        .contains(&secs)
        .then(|| Duration::from_secs(secs.round() as u64))
}

fn unit_seconds(unit: &str) -> Option<f64> {
    match unit.to_lowercase().as_str() {
        "s" | "sec" | "secs" | "second" | "seconds" => Some(1.0),
        "m" | "min" | "mins" | "minute" | "minutes" => Some(60.0),
        "h" | "hr" | "hrs" | "hour" | "hours" => Some(3600.0),
        _ => None,
    }
}

/// One token: `90`, `90s`, `1h30m`, `2.5m`, `1:30`, `1:00:00`.
pub fn parse_duration(token: &str) -> Option<Duration> {
    let t = token.trim().to_lowercase();
    if t.is_empty() {
        return None;
    }
    if t.contains(':') {
        let parts: Vec<u64> = t
            .split(':')
            .map(|p| p.parse::<u64>().ok())
            .collect::<Option<_>>()?;
        let secs = match parts.as_slice() {
            [m, s] if *s < 60 => m * 60 + s,
            [h, m, s] if *m < 60 && *s < 60 => h * 3600 + m * 60 + s,
            _ => return None,
        };
        return seconds(secs as f64);
    }
    if let Ok(n) = t.parse::<f64>() {
        return seconds(n * 60.0);
    }
    // Sequence of <number><unit> pairs
    let mut total = 0.0;
    let mut num = String::new();
    let mut unit = String::new();
    let mut any = false;
    let flush = |num: &mut String, unit: &mut String, total: &mut f64| -> Option<()> {
        let n: f64 = num.parse().ok()?;
        *total += n * unit_seconds(unit)?;
        num.clear();
        unit.clear();
        Some(())
    };
    for ch in t.chars() {
        if ch.is_ascii_digit() || ch == '.' {
            if !unit.is_empty() {
                flush(&mut num, &mut unit, &mut total)?;
            }
            num.push(ch);
        } else if ch.is_ascii_alphabetic() {
            if num.is_empty() {
                return None;
            }
            unit.push(ch);
            any = true;
        } else {
            return None;
        }
    }
    if !any || unit.is_empty() {
        return None;
    }
    flush(&mut num, &mut unit, &mut total)?;
    seconds(total)
}

/// `04:59`, `1:04:59` — for a countdown.
pub fn format_hms(d: Duration) -> String {
    // Round up so a timer shows 00:01 until it actually rings.
    let secs = d.as_secs() + u64::from(d.subsec_nanos() > 0);
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

/// `00:01:23` or, with `tenths`, `00:01:23.4` — for the stopwatch.
pub fn format_stopwatch(d: Duration, tenths: bool) -> String {
    let secs = d.as_secs();
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    if tenths {
        format!("{h:02}:{m:02}:{s:02}.{}", d.subsec_millis() / 100)
    } else {
        format!("{h:02}:{m:02}:{s:02}")
    }
}

/// `5 min`, `1 h 30 min`, `90 s` → `1 min 30 s`.
pub fn format_duration_words(d: Duration) -> String {
    let secs = d.as_secs();
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    let mut parts = Vec::new();
    if h > 0 {
        parts.push(format!("{h} h"));
    }
    if m > 0 {
        parts.push(format!("{m} min"));
    }
    if s > 0 || parts.is_empty() {
        parts.push(format!("{s} s"));
    }
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(s: &str) -> Option<u64> {
        parse_timer_spec(s).map(|(d, _)| d.as_secs())
    }

    #[test]
    fn parses_timer_specs() {
        assert_eq!(secs("5m"), Some(300));
        assert_eq!(secs("5"), Some(300));
        assert_eq!(secs("90s"), Some(90));
        assert_eq!(secs("1h30m"), Some(5400));
        assert_eq!(secs("1h 30m"), Some(5400));
        assert_eq!(secs("1 hour 15 min"), Some(4500));
        assert_eq!(secs("2.5m"), Some(150));
        assert_eq!(secs("1:30"), Some(90));
        assert_eq!(secs("1:00:00"), Some(3600));
        assert_eq!(secs("5 min"), Some(300));
        assert_eq!(secs("tea"), None);
        assert_eq!(secs("0"), None);
        assert_eq!(secs("1:75"), None);
        assert_eq!(secs("5x"), None);
    }

    #[test]
    fn splits_off_the_label() {
        assert_eq!(
            parse_timer_spec("25m deep work"),
            Some((Duration::from_secs(1500), "deep work".to_string()))
        );
        assert_eq!(
            parse_timer_spec("tea 4 min"),
            Some((Duration::from_secs(240), "tea".to_string()))
        );
    }

    #[test]
    fn formats_durations() {
        assert_eq!(format_hms(Duration::from_millis(299_400)), "05:00");
        assert_eq!(format_hms(Duration::from_secs(3725)), "1:02:05");
        assert_eq!(
            format_stopwatch(Duration::from_millis(83_450), true),
            "00:01:23.4"
        );
        assert_eq!(format_duration_words(Duration::from_secs(90)), "1 min 30 s");
        assert_eq!(format_duration_words(Duration::from_secs(3600)), "1 h");
    }
}
