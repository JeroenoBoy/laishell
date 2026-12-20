use crate::config::PowerConfig;
use crate::system::{run_cmd, spawn_shell_detached};
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};

const PLATFORM_PROFILE_PATH: &str = "/sys/firmware/acpi/platform_profile";
const PLATFORM_PROFILE_CHOICES_PATH: &str = "/sys/firmware/acpi/platform_profile_choices";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerAction {
    Lock,
    Suspend,
    Hibernate,
    Logout,
    Reboot,
    Shutdown,
}

impl PowerAction {
    pub fn id(self) -> &'static str {
        match self {
            Self::Lock => "lock",
            Self::Suspend => "suspend",
            Self::Hibernate => "hibernate",
            Self::Logout => "logout",
            Self::Reboot => "reboot",
            Self::Shutdown => "shutdown",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Lock => "Lock Screen",
            Self::Suspend => "Sleep / Suspend",
            Self::Hibernate => "Hibernate",
            Self::Logout => "Logout Session",
            Self::Reboot => "Reboot System",
            Self::Shutdown => "Shutdown System",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Lock => "󰌾",
            Self::Suspend => "󰤄",
            Self::Hibernate => "󰋊",
            Self::Logout => "󰍃",
            Self::Reboot => "󰜉",
            Self::Shutdown => "󰐥",
        }
    }

    pub fn is_destructive(self) -> bool {
        matches!(self, Self::Logout | Self::Reboot | Self::Shutdown)
    }

    pub fn command(self, cfg: &PowerConfig) -> &str {
        match self {
            Self::Lock => &cfg.lock_cmd,
            Self::Suspend => &cfg.suspend_cmd,
            Self::Hibernate => &cfg.hibernate_cmd,
            Self::Logout => &cfg.logout_cmd,
            Self::Reboot => &cfg.reboot_cmd,
            Self::Shutdown => &cfg.shutdown_cmd,
        }
    }

    pub fn all() -> &'static [PowerAction] {
        &[
            Self::Lock,
            Self::Suspend,
            Self::Hibernate,
            Self::Logout,
            Self::Reboot,
            Self::Shutdown,
        ]
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "lock" => Some(Self::Lock),
            "suspend" | "sleep" => Some(Self::Suspend),
            "hibernate" => Some(Self::Hibernate),
            "logout" => Some(Self::Logout),
            "reboot" | "restart" => Some(Self::Reboot),
            "shutdown" | "poweroff" => Some(Self::Shutdown),
            _ => None,
        }
    }
}

pub fn execute_power_action(action: PowerAction, cfg: &PowerConfig) -> Result<(), String> {
    spawn_shell_detached(action.command(cfg))
}

/// System power profile (from `power-profiles-daemon` / `tuned-ppd`, or ACPI `platform_profile`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PowerProfile {
    PowerSaver,
    Balanced,
    Performance,
}

impl PowerProfile {
    /// Canonical order from lowest power draw to highest performance.
    pub const ALL: [Self; 3] = [Self::PowerSaver, Self::Balanced, Self::Performance];

    /// Standard `powerprofilesctl` / D-Bus profile name.
    pub fn id(self) -> &'static str {
        match self {
            Self::PowerSaver => "power-saver",
            Self::Balanced => "balanced",
            Self::Performance => "performance",
        }
    }

    /// Sentence-case label for menus, hero facts and status messages.
    pub fn label(self) -> &'static str {
        match self {
            Self::PowerSaver => "Power saver",
            Self::Balanced => "Balanced",
            Self::Performance => "Performance",
        }
    }

    /// Compact label for the top/bottom bar pill.
    pub fn short_label(self) -> &'static str {
        match self {
            Self::PowerSaver => "Saver",
            Self::Balanced => "Balanced",
            Self::Performance => "Perf",
        }
    }

    /// Nerd Font glyph for this power mode.
    pub fn icon(self) -> &'static str {
        match self {
            Self::PowerSaver => "󰌪",
            Self::Balanced => "󰾅",
            Self::Performance => "󰓅",
        }
    }

    /// Plain explanation of what this mode does (including how the shell adapts when `adapt_shell`
    /// is enabled).
    pub fn description(self, adapt_shell: bool) -> &'static str {
        match self {
            Self::PowerSaver if adapt_shell => {
                "Saves battery; pauses live wallpapers, skips shell animations and polls less often."
            }
            Self::PowerSaver => "Lowers CPU and platform power to extend battery life.",
            Self::Balanced => "Standard mix of responsiveness and battery life.",
            Self::Performance => "Full CPU and platform speed with all shell effects.",
        }
    }

    /// Parses user input, Ex-command arguments, or D-Bus profile names.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "power-saver" | "powersaver" | "power_saver" | "saver" | "eco" | "low"
            | "low-power" | "quiet" => Some(Self::PowerSaver),
            "balanced" | "balance" | "balanced-performance" | "normal" | "default" => {
                Some(Self::Balanced)
            }
            "performance" | "perf" | "high" | "turbo" | "max" => Some(Self::Performance),
            _ => None,
        }
    }

    /// Strict parser for `powerprofilesctl` / D-Bus profile names.
    pub fn from_ppd_name(raw: &str) -> Option<Self> {
        match raw.trim() {
            "power-saver" => Some(Self::PowerSaver),
            "balanced" => Some(Self::Balanced),
            "performance" => Some(Self::Performance),
            _ => None,
        }
    }

    /// Maps an ACPI `/sys/firmware/acpi/platform_profile` value to a [`PowerProfile`].
    fn from_acpi_name(raw: &str) -> Option<Self> {
        match raw.trim() {
            "low-power" | "quiet" => Some(Self::PowerSaver),
            "balanced" | "balanced-performance" => Some(Self::Balanced),
            "performance" => Some(Self::Performance),
            _ => None,
        }
    }

    /// Next profile in `available` (wrapping around).
    pub fn step_in(self, available: &[Self], forward: bool) -> Self {
        if available.is_empty() {
            return self;
        }
        let idx = available.iter().position(|&p| p == self).unwrap_or(0);
        let n = available.len();
        available[if forward {
            (idx + 1) % n
        } else {
            (idx + n - 1) % n
        }]
    }

    fn to_code(self) -> u8 {
        match self {
            Self::PowerSaver => 1,
            Self::Balanced => 2,
            Self::Performance => 3,
        }
    }

    fn from_code(code: u8) -> Option<Self> {
        match code {
            1 => Some(Self::PowerSaver),
            2 => Some(Self::Balanced),
            3 => Some(Self::Performance),
            _ => None,
        }
    }
}

/// Snapshot of the machine's power profile support and active mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PowerProfileState {
    pub active: PowerProfile,
    /// Available profiles in canonical order (`PowerSaver`, `Balanced`, `Performance`).
    pub available: Vec<PowerProfile>,
    /// Reason performance mode is degraded (e.g. `lap-detected`, `high-operating-temperature`).
    pub degraded: Option<String>,
    /// Backend driver reported by `power-profiles-daemon` or ACPI.
    pub driver: Option<String>,
}

/// Process-wide cache of the active power profile (`0` = unknown/unavailable, `1..=3` = profile).
static CACHED_PROFILE: AtomicU8 = AtomicU8::new(0);
/// Incremented whenever the cached profile changes or is refreshed after a set.
static PROFILE_GEN: AtomicU64 = AtomicU64::new(0);
/// Whether LaiShell trims animations, live wallpapers, and polling while in Power saver.
static ADAPT_SHELL: AtomicBool = AtomicBool::new(true);

/// Last known active power profile (lock-free; never spawns a subprocess).
pub fn cached_profile() -> Option<PowerProfile> {
    PowerProfile::from_code(CACHED_PROFILE.load(Ordering::Acquire))
}

/// Updates the cached power profile. Returns `true` when the value actually changed.
pub fn set_cached_profile(profile: Option<PowerProfile>) -> bool {
    let code = profile.map_or(0, PowerProfile::to_code);
    let prev = CACHED_PROFILE.swap(code, Ordering::AcqRel);
    if prev != code {
        PROFILE_GEN.fetch_add(1, Ordering::AcqRel);
        true
    } else {
        false
    }
}

/// Monotonic counter bumped whenever the active power profile changes.
pub fn profile_generation() -> u64 {
    PROFILE_GEN.load(Ordering::Acquire)
}

/// Configures whether LaiShell adapts its own animations, live wallpapers, and polling
/// intervals when Power saver mode is active.
pub fn set_adapt_shell(enabled: bool) {
    let prev = ADAPT_SHELL.swap(enabled, Ordering::AcqRel);
    if prev != enabled {
        PROFILE_GEN.fetch_add(1, Ordering::AcqRel);
    }
}

pub fn adapt_shell_enabled() -> bool {
    ADAPT_SHELL.load(Ordering::Acquire)
}

/// Pure policy helper: whether the shell should apply power-saving behaviour for `(profile, adapt)`.
pub fn is_power_saving_for(profile: Option<PowerProfile>, adapt_shell: bool) -> bool {
    adapt_shell && profile == Some(PowerProfile::PowerSaver)
}

/// True when the machine is in Power saver mode and `power.adapt_shell` is enabled.
pub fn is_power_saving() -> bool {
    is_power_saving_for(cached_profile(), adapt_shell_enabled())
}

/// Whether shell-driven animations (overlay motion, wallpaper/theme transitions, lock fade)
/// should run under the current power profile.
pub fn animations_enabled() -> bool {
    !is_power_saving()
}

/// Pure policy helper: bar polling interval multiplier.
pub fn poll_scale_for(profile: Option<PowerProfile>, adapt_shell: bool) -> u32 {
    if is_power_saving_for(profile, adapt_shell) {
        3
    } else {
        1
    }
}

/// Multiplier applied to background bar widget polling intervals (`3x` slower in Power saver).
pub fn poll_scale() -> u32 {
    poll_scale_for(cached_profile(), adapt_shell_enabled())
}

/// Pure policy helper: effective System Monitor sampling interval in milliseconds.
pub fn monitor_interval_ms_for(
    base_ms: u64,
    profile: Option<PowerProfile>,
    adapt_shell: bool,
) -> u64 {
    let clamped = base_ms.max(250);
    if is_power_saving_for(profile, adapt_shell) {
        clamped.saturating_mul(2).max(2000)
    } else {
        clamped
    }
}

/// Effective System Monitor sampling interval in milliseconds for the current power profile.
pub fn monitor_interval_ms(base_ms: u64) -> u64 {
    monitor_interval_ms_for(base_ms, cached_profile(), adapt_shell_enabled())
}

/// Parses `powerprofilesctl list` stdout into a [`PowerProfileState`].
pub fn parse_powerprofilesctl_list(raw: &str) -> Option<PowerProfileState> {
    let mut active: Option<PowerProfile> = None;
    let mut found: Vec<PowerProfile> = Vec::new();
    let mut current: Option<PowerProfile> = None;
    let mut degraded: Option<String> = None;
    let mut driver: Option<String> = None;
    let mut driver_from_active = false;

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let (is_active, rest) = match trimmed.strip_prefix('*') {
            Some(r) => (true, r.trim()),
            None => (false, trimmed),
        };
        if let Some(name) = rest.strip_suffix(':') {
            if let Some(profile) = PowerProfile::from_ppd_name(name) {
                if is_active {
                    active = Some(profile);
                }
                if !found.contains(&profile) {
                    found.push(profile);
                }
                current = Some(profile);
                continue;
            }
        }

        if let Some(val) = trimmed.strip_prefix("Degraded:") {
            let v = val.trim();
            if !v.is_empty() && !v.eq_ignore_ascii_case("no") {
                degraded = Some(v.to_string());
            }
        } else if let Some(val) = trimmed
            .strip_prefix("CpuDriver:")
            .or_else(|| trimmed.strip_prefix("PlatformDriver:"))
            .or_else(|| trimmed.strip_prefix("Driver:"))
        {
            let v = val.trim();
            let on_active = active.is_some() && current == active;
            if !v.is_empty() && (driver.is_none() || (on_active && !driver_from_active)) {
                driver = Some(v.to_string());
                driver_from_active = on_active;
            }
        }
    }

    let active = active?;
    let mut available: Vec<PowerProfile> = PowerProfile::ALL
        .into_iter()
        .filter(|p| found.contains(p))
        .collect();
    if !available.contains(&active) {
        available.push(active);
    }
    Some(PowerProfileState {
        active,
        available,
        degraded,
        driver,
    })
}

/// Parses `/sys/firmware/acpi/platform_profile` and `platform_profile_choices`.
pub fn parse_platform_profile(active_raw: &str, choices_raw: &str) -> Option<PowerProfileState> {
    let active = PowerProfile::from_acpi_name(active_raw)?;
    let mut found: Vec<PowerProfile> = choices_raw
        .split_whitespace()
        .filter_map(PowerProfile::from_acpi_name)
        .collect();
    if !found.contains(&active) {
        found.push(active);
    }
    let available: Vec<PowerProfile> = PowerProfile::ALL
        .into_iter()
        .filter(|p| found.contains(p))
        .collect();
    Some(PowerProfileState {
        active,
        available,
        degraded: None,
        driver: Some("platform_profile".to_string()),
    })
}

/// Reads the current power profile state from `powerprofilesctl` (falling back to ACPI
/// `platform_profile`), and updates the process-wide cache.
pub fn read_profile_state() -> Option<PowerProfileState> {
    let state = run_cmd("powerprofilesctl", &["list"])
        .ok()
        .and_then(|out| parse_powerprofilesctl_list(&out))
        .or_else(read_acpi_platform_profile);
    set_cached_profile(state.as_ref().map(|s| s.active));
    state
}

fn read_acpi_platform_profile() -> Option<PowerProfileState> {
    let active = fs::read_to_string(PLATFORM_PROFILE_PATH).ok()?;
    let choices = fs::read_to_string(PLATFORM_PROFILE_CHOICES_PATH).unwrap_or_default();
    parse_platform_profile(&active, &choices)
}

/// Seeds the cached power profile from ACPI `platform_profile` (a sysfs read) without touching
/// `powerprofilesctl`. That is a Python script, and at login it also D-Bus-activates
/// power-profiles-daemon, so calling it before the first frame held the bar back for seconds.
/// Call [`refresh_profile_cache`] off the main thread afterwards for the authoritative value.
pub fn seed_profile_cache() {
    if let Some(state) = read_acpi_platform_profile() {
        set_cached_profile(Some(state.active));
    }
}

/// Refreshes the cached power profile from the system and returns the full state if supported.
pub fn refresh_profile_cache() -> Option<PowerProfileState> {
    read_profile_state()
}

/// Switches the active system power profile via `powerprofilesctl` (or ACPI `platform_profile`
/// fallback) and updates the process-wide cache.
pub fn set_profile(profile: PowerProfile) -> Result<PowerProfile, String> {
    match run_cmd("powerprofilesctl", &["set", profile.id()]) {
        Ok(_) => {
            set_cached_profile(Some(profile));
            Ok(profile)
        }
        Err(ppd_err) => {
            if let Ok(()) = write_acpi_platform_profile(profile) {
                set_cached_profile(Some(profile));
                Ok(profile)
            } else {
                Err(format!(
                    "Could not switch power mode to {}: {ppd_err}",
                    profile.label()
                ))
            }
        }
    }
}

fn write_acpi_platform_profile(profile: PowerProfile) -> Result<(), String> {
    let path = Path::new(PLATFORM_PROFILE_PATH);
    if !path.exists() {
        return Err("ACPI platform_profile is not available".to_string());
    }
    let choices = fs::read_to_string(PLATFORM_PROFILE_CHOICES_PATH).unwrap_or_default();
    let target = choices
        .split_whitespace()
        .find(|tok| PowerProfile::from_acpi_name(tok) == Some(profile))
        .unwrap_or(match profile {
            PowerProfile::PowerSaver => "low-power",
            PowerProfile::Balanced => "balanced",
            PowerProfile::Performance => "performance",
        });
    fs::write(path, format!("{target}\n")).map_err(|e| e.to_string())
}

/// Steps to the next (or previous) available power profile and applies it.
pub fn step_profile(forward: bool) -> Result<PowerProfile, String> {
    let state = read_profile_state().ok_or_else(|| {
        "Power profiles unavailable (install power-profiles-daemon or tuned-ppd)".to_string()
    })?;
    if state.available.len() < 2 {
        return Err(format!(
            "Only {} mode is available on this system",
            state.active.label()
        ));
    }
    let next = state.active.step_in(&state.available, forward);
    set_profile(next)
}

/// Cycles to the next available power profile (`Power saver -> Balanced -> Performance -> …`).
pub fn cycle_profile() -> Result<PowerProfile, String> {
    step_profile(true)
}

/// Applies an Ex-command / CLI power mode argument (`power-saver`, `balanced`, `performance`,
/// `saver`, `perf`, `cycle`, `next`, `prev`).
pub fn set_profile_arg(arg: &str) -> Result<PowerProfile, String> {
    let trimmed = arg.trim().to_ascii_lowercase();
    match trimmed.as_str() {
        "" | "cycle" | "next" | "toggle" => cycle_profile(),
        "prev" | "previous" => step_profile(false),
        _ => {
            let target = PowerProfile::parse(&trimmed).ok_or_else(|| {
                format!(
                    "Unknown power mode `{}` (expected power-saver, balanced, performance, or cycle)",
                    arg.trim()
                )
            })?;
            if let Some(state) = read_profile_state() {
                if !state.available.contains(&target) {
                    return Err(format!(
                        "{} mode is not available on this system",
                        target.label()
                    ));
                }
            }
            set_profile(target)
        }
    }
}

/// Runs the user's optional `power.on_profile_change` hook with `{profile}` substituted.
pub fn run_profile_hook(cfg: &PowerConfig, profile: PowerProfile) {
    let Some(cmd) = cfg.on_profile_change.as_deref() else {
        return;
    };
    let trimmed = cmd.trim();
    if trimmed.is_empty() {
        return;
    }
    let expanded = trimmed.replace("{profile}", profile.id());
    if let Err(err) = spawn_shell_detached(&expanded) {
        eprintln!("laishell: power profile hook failed: {err}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_PPD_THREE: &str = "\
  performance:
    CpuDriver:\tamd_pstate
    PlatformDriver:\tplatform_profile
    Degraded:   no

  balanced:
    CpuDriver:\tamd_pstate
    PlatformDriver:\tplatform_profile

* power-saver:
    CpuDriver:\tamd_pstate
    PlatformDriver:\tplatform_profile
";

    const SAMPLE_PPD_DEGRADED: &str = "\
* performance:
    Driver:     platform_profile
    Degraded:   lap-detected

  balanced:
    Driver:     platform_profile

  power-saver:
    Driver:     platform_profile
";

    const SAMPLE_PPD_TWO: &str = "\
* balanced:
    Driver:     placeholder

  power-saver:
    Driver:     placeholder
";

    #[test]
    fn parses_powerprofilesctl_list_in_canonical_order() {
        let state = parse_powerprofilesctl_list(SAMPLE_PPD_THREE).expect("should parse");
        assert_eq!(state.active, PowerProfile::PowerSaver);
        assert_eq!(
            state.available,
            vec![
                PowerProfile::PowerSaver,
                PowerProfile::Balanced,
                PowerProfile::Performance,
            ]
        );
        assert_eq!(state.degraded, None);
        assert_eq!(state.driver.as_deref(), Some("amd_pstate"));
    }

    #[test]
    fn parses_degraded_performance_and_two_profile_systems() {
        let degraded = parse_powerprofilesctl_list(SAMPLE_PPD_DEGRADED).expect("should parse");
        assert_eq!(degraded.active, PowerProfile::Performance);
        assert_eq!(degraded.degraded.as_deref(), Some("lap-detected"));

        let two = parse_powerprofilesctl_list(SAMPLE_PPD_TWO).expect("should parse");
        assert_eq!(two.active, PowerProfile::Balanced);
        assert_eq!(
            two.available,
            vec![PowerProfile::PowerSaver, PowerProfile::Balanced]
        );
    }

    #[test]
    fn parses_acpi_platform_profile_fallback() {
        let state =
            parse_platform_profile("low-power\n", "low-power balanced performance\n").unwrap();
        assert_eq!(state.active, PowerProfile::PowerSaver);
        assert_eq!(state.available.len(), 3);

        let quiet = parse_platform_profile("quiet", "quiet balanced").unwrap();
        assert_eq!(quiet.active, PowerProfile::PowerSaver);
        assert_eq!(
            quiet.available,
            vec![PowerProfile::PowerSaver, PowerProfile::Balanced]
        );
    }

    #[test]
    fn parses_profile_aliases_and_cycles() {
        assert_eq!(PowerProfile::parse("saver"), Some(PowerProfile::PowerSaver));
        assert_eq!(
            PowerProfile::parse("POWER-SAVER"),
            Some(PowerProfile::PowerSaver)
        );
        assert_eq!(PowerProfile::parse("eco"), Some(PowerProfile::PowerSaver));
        assert_eq!(
            PowerProfile::parse("balanced"),
            Some(PowerProfile::Balanced)
        );
        assert_eq!(PowerProfile::parse("perf"), Some(PowerProfile::Performance));
        assert_eq!(PowerProfile::parse("unknown"), None);

        let all = PowerProfile::ALL;
        assert_eq!(
            PowerProfile::PowerSaver.step_in(&all, true),
            PowerProfile::Balanced
        );
        assert_eq!(
            PowerProfile::Performance.step_in(&all, true),
            PowerProfile::PowerSaver
        );
        assert_eq!(
            PowerProfile::PowerSaver.step_in(&all, false),
            PowerProfile::Performance
        );
    }

    #[test]
    fn shell_adaptation_policy_only_triggers_in_power_saver_when_enabled() {
        assert!(is_power_saving_for(Some(PowerProfile::PowerSaver), true));
        assert!(!is_power_saving_for(Some(PowerProfile::PowerSaver), false));
        assert!(!is_power_saving_for(Some(PowerProfile::Balanced), true));
        assert!(!is_power_saving_for(Some(PowerProfile::Performance), true));
        assert!(!is_power_saving_for(None, true));

        assert_eq!(poll_scale_for(Some(PowerProfile::PowerSaver), true), 3);
        assert_eq!(poll_scale_for(Some(PowerProfile::PowerSaver), false), 1);
        assert_eq!(poll_scale_for(Some(PowerProfile::Balanced), true), 1);

        assert_eq!(
            monitor_interval_ms_for(1000, Some(PowerProfile::PowerSaver), true),
            2000
        );
        assert_eq!(
            monitor_interval_ms_for(1000, Some(PowerProfile::Balanced), true),
            1000
        );
        assert_eq!(
            monitor_interval_ms_for(500, Some(PowerProfile::PowerSaver), true),
            2000
        );
    }
}
