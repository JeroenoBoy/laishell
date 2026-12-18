//! `x` — Power & session: a status hero (battery or mains, power mode, uptime, session),
//! single-key chips for cycling power mode and safe actions (lock, sleep), power mode rows
//! (`power-profiles-daemon` or ACPI `platform_profile`), one row per session action, and the
//! power settings (adapt the shell to Power saver, keep running with the lid closed). Anything
//! that ends the session keeps its confirmation prompt.
//!
//! The power mode and settings rows are also the `o` Settings › Power page
//! ([`settings_page_items`], [`settings_activate`]). Settings changes are saved in the runtime
//! state file (they win over config.yaml) and apply at once.

use crate::config::{PowerSettings, SettingsGroup};
use crate::modules::{
    BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome,
};
use crate::system::monitor;
use crate::system::power::{
    self, execute_power_action, PowerAction, PowerProfile, PowerProfileState,
};
use crate::ui::components::{bit, chip_item, format_facts, format_keys, hero_item, switch_item};
use std::sync::Mutex;

pub struct PowerModule {
    header: Mutex<Vec<ModuleItem>>,
}

impl Default for PowerModule {
    fn default() -> Self {
        Self::new()
    }
}

impl PowerModule {
    pub fn new() -> Self {
        Self {
            header: Mutex::new(Vec::new()),
        }
    }
}

/// Id prefix of the quick-action chips (`chip:lock`); the rest is a [`PowerAction`] id.
const CHIP_PREFIX: &str = "chip:";
/// Id of the header chip that cycles the active system power profile.
const CHIP_CYCLE_PROFILE: &str = "chip:cycle-profile";
/// Id prefix of power profile rows (`profile:power-saver`).
const PROFILE_PREFIX: &str = "profile:";
/// Ids of the settings rows.
const ADAPT_SHELL: &str = "adapt-shell";
const IGNORE_LID: &str = "ignore-lid";
const RESET: &str = "reset";
/// Heading of the settings rows.
const SETTINGS_SECTION: &str = "Settings";

/// One plain sentence on what the action does (shown as tooltip and in confirmations).
fn explain(action: PowerAction) -> &'static str {
    match action {
        PowerAction::Lock => "Locks the screen; your apps keep running.",
        PowerAction::Suspend => "Sleeps with low power use; wakes up quickly.",
        PowerAction::Hibernate => "Saves your session to disk and powers off.",
        PowerAction::Logout => "Closes all apps and ends your session.",
        PowerAction::Reboot => "Closes all apps and restarts the computer.",
        PowerAction::Shutdown => "Closes all apps and turns the computer off.",
    }
}

/// Menu heading of an action: pausing the session, or leaving it.
fn section(action: PowerAction) -> &'static str {
    if action.is_destructive() {
        "End session"
    } else {
        "Pause"
    }
}

/// Visual weight of an action: shutting down is the loudest, ending the session a warning.
fn tone(action: PowerAction) -> Option<&'static str> {
    match action {
        PowerAction::Shutdown => Some("danger"),
        PowerAction::Reboot | PowerAction::Logout => Some("warning"),
        _ => None,
    }
}

/// What the machine is running on right now.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Supply {
    /// `0..=100`; `None` on machines without a battery.
    percent: Option<u8>,
    /// `Charging`, `Discharging`, `Full`… as the kernel reports it.
    status: String,
}

fn read_supply() -> Supply {
    let none = Supply {
        percent: None,
        status: String::new(),
    };
    let Ok(entries) = std::fs::read_dir("/sys/class/power_supply") else {
        return none;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let read = |name: &str| {
            std::fs::read_to_string(path.join(name))
                .map(|s| s.trim().to_string())
                .unwrap_or_default()
        };
        if read("type") != "Battery" || read("scope") == "Device" {
            continue;
        }
        if let Ok(percent) = read("capacity").parse::<u8>() {
            return Supply {
                percent: Some(percent.min(100)),
                status: read("status"),
            };
        }
    }
    none
}

fn read_uptime() -> Option<u64> {
    let raw = std::fs::read_to_string("/proc/uptime").ok()?;
    let secs: f64 = raw.split_whitespace().next()?.parse().ok()?;
    Some(secs as u64)
}

/// `Hyprland` from the environment; falls back to the session type, then to a dash.
fn session_name() -> String {
    [
        "XDG_CURRENT_DESKTOP",
        "XDG_SESSION_DESKTOP",
        "XDG_SESSION_TYPE",
    ]
    .iter()
    .filter_map(|k| std::env::var(k).ok())
    .map(|v| v.trim().to_string())
    .find(|v| !v.is_empty())
    .unwrap_or_else(|| "—".to_string())
}

/// The hero card: what the machine is running on, active power mode, uptime, and session.
fn status_hero(
    supply: &Supply,
    uptime: Option<u64>,
    session: &str,
    profile: Option<&PowerProfileState>,
    adapt_shell: bool,
) -> ModuleItem {
    let uptime_label = uptime.map_or_else(|| "—".to_string(), monitor::duration);
    let (icon, title, state, eyebrow, badge) = match (supply.percent, supply.status.as_str()) {
        (Some(_), "Charging") => (
            "󰂄",
            "Charging",
            "Charging",
            "Power · Battery",
            ("Charging", BadgeStyle::Active),
        ),
        (Some(_), "Full") => (
            "󰁹",
            "Fully charged",
            "Full",
            "Power · Battery",
            ("Full", BadgeStyle::Active),
        ),
        (Some(p), "Discharging") if p <= 20 => (
            "󰁺",
            "Battery is low",
            "Discharging",
            "Power · Battery",
            ("Low", BadgeStyle::Danger),
        ),
        (Some(_), "Discharging") => (
            "󰁹",
            "On battery",
            "Discharging",
            "Power · Battery",
            ("Battery", BadgeStyle::Normal),
        ),
        (Some(_), other) => (
            "󰂄",
            "Plugged in",
            if other.is_empty() { "Idle" } else { other },
            "Power · Battery",
            ("AC", BadgeStyle::Active),
        ),
        (None, _) => (
            "󰐥",
            "Power & session",
            "Running",
            "Power · Mains",
            ("Mains", BadgeStyle::Active),
        ),
    };

    let source_key = if supply.percent.is_some() {
        "Battery"
    } else {
        "Power"
    };
    let source_value = supply
        .percent
        .map_or_else(|| "Mains".to_string(), |p| format!("{p}%"));

    let (second_key, second_val) = match profile {
        Some(ps) => ("Mode", ps.active.label()),
        None => ("Status", state),
    };

    let mut subtitle = match uptime {
        Some(_) => format!("Up for {uptime_label} · {session}"),
        None => session.to_string(),
    };
    if power::is_power_saving_for(profile.map(|p| p.active), adapt_shell) {
        subtitle.push_str(" · shell saving power");
    }

    let mut hero = hero_item("__hero", title, subtitle, icon)
        .with_meta("eyebrow", eyebrow)
        .with_meta("on", "1")
        .with_meta(
            "facts",
            format_facts(&[
                (source_key, &source_value),
                (second_key, second_val),
                ("Uptime", &uptime_label),
                ("Session", session),
            ]),
        )
        .with_badge(badge.0, badge.1);
    if let Some(p) = supply.percent {
        hero = hero.with_meta("battery", p.to_string());
    }
    if badge.1 == BadgeStyle::Danger {
        hero = hero.with_meta("tone", "danger");
    }
    hero
}

/// The safe quick actions as single-key chips. Ending the session is never one keypress away.
fn quick_chips(profile: Option<&PowerProfileState>) -> Vec<ModuleItem> {
    let mut chips = Vec::new();
    if let Some(ps) = profile.filter(|p| p.available.len() > 1) {
        chips.push(chip_item(
            CHIP_CYCLE_PROFILE,
            'p',
            "Mode",
            ps.active.label(),
            ps.active.icon(),
            ps.active != PowerProfile::Balanced,
        ));
    }
    chips.push(chip_item(
        format!("{CHIP_PREFIX}{}", PowerAction::Lock.id()),
        'L',
        "Lock",
        "Lock the screen",
        PowerAction::Lock.icon(),
        false,
    ));
    chips.push(chip_item(
        format!("{CHIP_PREFIX}{}", PowerAction::Suspend.id()),
        's',
        "Sleep",
        "Suspend to RAM",
        PowerAction::Suspend.icon(),
        false,
    ));
    chips
}

/// Builds the selectable rows for the `"Power mode"` section.
fn profile_items(state: &PowerProfileState, adapt_shell: bool) -> Vec<ModuleItem> {
    state
        .available
        .iter()
        .map(|&p| {
            let active = p == state.active;
            let mut sub = p.description(adapt_shell).to_string();
            if p == PowerProfile::Performance {
                if let Some(reason) = &state.degraded {
                    sub = format!("Degraded ({reason}). {sub}");
                }
            }
            let search = match p {
                PowerProfile::PowerSaver => "power-saver power saver eco battery low quiet mode",
                PowerProfile::Balanced => "balanced normal default mode profile",
                PowerProfile::Performance => "performance perf fast turbo high max mode profile",
            };
            let mut item = ModuleItem::new(format!("{PROFILE_PREFIX}{}", p.id()), p.label())
                .with_subtitle(sub)
                .with_icon(p.icon())
                .with_section("Power mode")
                .with_search(search)
                .with_meta("on", bit(active));
            if active {
                let style = if p == PowerProfile::Performance && state.degraded.is_some() {
                    BadgeStyle::Warning
                } else {
                    BadgeStyle::Active
                };
                item = item
                    .with_badge("Active", style)
                    .with_meta("keys", format_keys(&[("h/l", "prev/next")]));
            } else {
                item = item.with_meta(
                    "keys",
                    format_keys(&[("↵", "switch"), ("h/l", "prev/next")]),
                );
            }
            item
        })
        .collect()
}

/// The settings rows: adapt the shell to Power saver, keep running with the lid closed, and a
/// reset row once something differs from config.yaml.
fn settings_items(ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
    let adapt_shell = ctx.config.effective_power(ctx.state).adapt_shell;
    let ignore_lid = ctx.config.effective_idle(ctx.state).ignore_lid;
    let mut items = vec![
        switch_item(
            ADAPT_SHELL,
            "Adapt shell to power saver",
            "Pause live wallpapers, skip shell animations and poll less often in Power saver",
            "󰌪",
            adapt_shell,
            SETTINGS_SECTION,
        ),
        switch_item(
            IGNORE_LID,
            "Keep running with the lid closed",
            "Closing the lid leaves the laptop on instead of suspending",
            "󰌢",
            ignore_lid,
            SETTINGS_SECTION,
        ),
    ];
    if !ctx.state.settings.group_is_empty(SettingsGroup::Power) {
        items.push(
            ModuleItem::new(RESET, "Reset to config.yaml")
                .with_subtitle("Forget the power settings changed here")
                .with_icon("󰑓")
                .with_section("Reset")
                .with_meta("tone", "warning")
                .with_meta("keys", format_keys(&[("↵", "reset")])),
        );
    }
    items
}

/// The `o` Settings › Power page: power mode rows, then the settings rows.
pub(crate) fn settings_page_items(ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
    let mut items = Vec::new();
    if let Some(ps) = power::refresh_profile_cache() {
        let adapt_shell = ctx.config.effective_power(ctx.state).adapt_shell;
        items.extend(profile_items(&ps, adapt_shell));
    }
    items.extend(settings_items(ctx));
    items
}

fn profile_changed(result: Result<PowerProfile, String>) -> ModuleOutcome {
    match result {
        Ok(p) => ModuleOutcome::PowerProfileChanged(Some(format!("Power mode → {}", p.label()))),
        Err(e) => ModuleOutcome::Error(e),
    }
}

/// Handles the power mode and settings rows (here and on the Settings › Power page); `None`
/// for any other row.
pub(crate) fn settings_activate(
    item: &ModuleItem,
    action: ItemAction,
    ctx: &mut ModuleContext<'_>,
) -> Option<ModuleOutcome> {
    if let Some(profile_id) = item.id.strip_prefix(PROFILE_PREFIX) {
        return Some(match action {
            ItemAction::Increment | ItemAction::Decrement => {
                profile_changed(power::step_profile(action == ItemAction::Increment))
            }
            ItemAction::Select => match PowerProfile::parse(profile_id) {
                Some(profile) => profile_changed(power::set_profile(profile)),
                None => ModuleOutcome::Error(format!("Unknown power mode `{profile_id}`")),
            },
            _ => ModuleOutcome::Stay(None),
        });
    }
    if !matches!(item.id.as_str(), ADAPT_SHELL | IGNORE_LID | RESET) {
        return None;
    }
    // Switches flip on Enter / Space / h / l; the reset row only on Enter.
    let adjusts = matches!(
        action,
        ItemAction::Select | ItemAction::Toggle | ItemAction::Increment | ItemAction::Decrement
    );
    if !adjusts || (item.id == RESET && action != ItemAction::Select) {
        return Some(ModuleOutcome::Stay(None));
    }

    let adapt_shell = ctx.config.effective_power(ctx.state).adapt_shell;
    let ignore_lid = ctx.config.effective_idle(ctx.state).ignore_lid;
    let s: &mut PowerSettings = &mut ctx.state.settings.power;
    let message = match item.id.as_str() {
        ADAPT_SHELL => {
            let v = !adapt_shell;
            s.adapt_shell = Some(v);
            if v {
                "Shell adapts to Power saver"
            } else {
                "Shell keeps full effects in Power saver"
            }
        }
        IGNORE_LID => {
            let v = !ignore_lid;
            s.ignore_lid = Some(v);
            if v {
                "Closing the lid keeps the laptop on"
            } else {
                "Closing the lid does the system default again"
            }
        }
        _ => {
            *s = PowerSettings::default();
            "Power settings reset to config.yaml"
        }
    };
    power::set_adapt_shell(ctx.config.effective_power(ctx.state).adapt_shell);

    if let Err(e) = ctx.state.save() {
        return Some(ModuleOutcome::Error(format!(
            "Could not save settings: {e}"
        )));
    }
    Some(ModuleOutcome::SettingsChanged(Some(message.to_string())))
}

fn build_items_for(
    profile: Option<&PowerProfileState>,
    ctx: &ModuleContext<'_>,
) -> Vec<ModuleItem> {
    let effective_power = ctx.config.effective_power(ctx.state);
    let mut items = Vec::new();
    if let Some(ps) = profile {
        items.extend(profile_items(ps, effective_power.adapt_shell));
    }
    items.extend(PowerAction::all().iter().map(|&action| {
        let asks = action.is_destructive() && ctx.config.vim.confirm_destructive;
        let mut item = ModuleItem::new(action.id(), action.label())
            .with_subtitle(explain(action))
            .with_icon(action.icon())
            .with_section(section(action))
            .with_search(format!(
                "{} {} {}",
                action.id(),
                action.label(),
                action.command(&ctx.config.power)
            ))
            .with_meta("keys", format_keys(&[("↵", "run")]));
        if let Some(tone) = tone(action) {
            item = item.with_meta("tone", tone);
        }
        if asks {
            item = item.with_badge("Asks first", BadgeStyle::Warning);
        }
        item
    }));
    items.extend(settings_items(ctx));
    items
}

impl CommandModule for PowerModule {
    fn id(&self) -> &str {
        "power"
    }

    fn name(&self) -> &str {
        "Power & Lock"
    }

    fn description(&self) -> &str {
        "Power mode, lock, sleep, hibernate, logout, reboot & shutdown"
    }

    fn icon(&self) -> &str {
        "󰐥"
    }

    fn key(&self) -> char {
        'x'
    }

    fn aliases(&self) -> Vec<&str> {
        vec!["session", "sys", "exit"]
    }

    fn hints(&self) -> Vec<(&'static str, &'static str)> {
        vec![
            ("j/k", "move"),
            ("Enter", "run"),
            ("p", "mode"),
            ("L", "lock"),
            ("s", "sleep"),
            ("Esc", "back"),
        ]
    }

    /// A short vertical menu (icon, action, one-line explanation), kept narrow and centred.
    fn view_mode(&self) -> crate::modules::ModuleViewMode {
        crate::modules::ModuleViewMode::List
    }

    fn live_generation(&self) -> Option<u64> {
        Some(power::profile_generation())
    }

    fn header_items(&self) -> Vec<ModuleItem> {
        if let Ok(cached) = self.header.lock() {
            if !cached.is_empty() {
                return cached.clone();
            }
        }
        let profile = power::refresh_profile_cache();
        let mut header = vec![status_hero(
            &read_supply(),
            read_uptime(),
            &session_name(),
            profile.as_ref(),
            power::adapt_shell_enabled(),
        )];
        header.extend(quick_chips(profile.as_ref()));
        header
    }

    fn items(&self, ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        let profile = power::refresh_profile_cache();
        let effective_power = ctx.config.effective_power(ctx.state);
        let mut header = vec![status_hero(
            &read_supply(),
            read_uptime(),
            &session_name(),
            profile.as_ref(),
            effective_power.adapt_shell,
        )];
        header.extend(quick_chips(profile.as_ref()));
        if let Ok(mut cached) = self.header.lock() {
            *cached = header;
        }
        build_items_for(profile.as_ref(), ctx)
    }

    fn activate(
        &self,
        item: Option<&ModuleItem>,
        action: ItemAction,
        ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        if action == ItemAction::Refresh {
            let _ = power::refresh_profile_cache();
            return ModuleOutcome::Refresh(None);
        }
        let Some(item) = item else {
            return ModuleOutcome::Stay(None);
        };

        if let Some(outcome) = settings_activate(item, action, ctx) {
            return outcome;
        }

        if action != ItemAction::Select {
            return ModuleOutcome::Stay(None);
        }

        if item.id == CHIP_CYCLE_PROFILE {
            return profile_changed(power::cycle_profile());
        }

        // Chips answer to their key; their id is `chip:<action>`.
        let id = item.id.strip_prefix(CHIP_PREFIX).unwrap_or(&item.id);
        let Some(power_action) = PowerAction::from_id(id) else {
            return ModuleOutcome::Error(format!("Unknown power action `{}`", item.id));
        };

        if power_action.is_destructive() && ctx.config.vim.confirm_destructive {
            return ModuleOutcome::Confirm {
                prompt: format!("{}? {}", power_action.label(), explain(power_action)),
                action_id: power_action.id().to_string(),
            };
        }

        match execute_power_action(power_action, &ctx.config.power) {
            Ok(()) => ModuleOutcome::Close(Some(format!("Running {}", power_action.label()))),
            Err(e) => ModuleOutcome::Error(e),
        }
    }

    fn confirm(&self, action_id: &str, ctx: &mut ModuleContext<'_>) -> ModuleOutcome {
        let Some(power_action) = PowerAction::from_id(action_id) else {
            return ModuleOutcome::Error(format!("Unknown power action `{action_id}`"));
        };
        match execute_power_action(power_action, &ctx.config.power) {
            Ok(()) => ModuleOutcome::Close(Some(format!("Running {}", power_action.label()))),
            Err(e) => ModuleOutcome::Error(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, RuntimeState};
    use crate::ui::components::item_role;

    /// Keys the overlay never hands to a module (movement, modes, counts).
    const RESERVED: &str = "jklhgGmzq/:- 0123456789";

    fn on_battery(percent: u8, status: &str) -> Supply {
        Supply {
            percent: Some(percent),
            status: status.to_string(),
        }
    }

    fn sample_profiles(active: PowerProfile) -> PowerProfileState {
        PowerProfileState {
            active,
            available: PowerProfile::ALL.to_vec(),
            degraded: None,
            driver: Some("amd_pstate".to_string()),
        }
    }

    #[test]
    fn chips_use_free_keys_and_only_safe_actions() {
        let state = sample_profiles(PowerProfile::PowerSaver);
        let chips = quick_chips(Some(&state));
        assert_eq!(chips.len(), 3);
        for chip in chips {
            assert_eq!(item_role(&chip), "chip");
            let key = chip.meta["key"].chars().next().unwrap();
            assert!(
                !RESERVED.contains(key),
                "chip key `{key}` shadows navigation"
            );
            if chip.id == CHIP_CYCLE_PROFILE {
                continue;
            }
            let action = PowerAction::from_id(chip.id.strip_prefix(CHIP_PREFIX).unwrap())
                .expect("chip maps to an action");
            assert!(
                !action.is_destructive(),
                "{} must keep its prompt",
                action.id()
            );
        }
    }

    #[test]
    fn destructive_rows_are_toned_and_still_ask() {
        let cfg = Config::default();
        let mut state = RuntimeState::default();
        let mut ctx = ModuleContext {
            config: &cfg,
            state: &mut state,
        };
        let module = PowerModule::new();
        let items = build_items_for(
            None,
            &ModuleContext {
                config: &cfg,
                state: &mut RuntimeState::default(),
            },
        );
        let session: Vec<_> = items
            .iter()
            .filter(|i| i.meta["section"] != SETTINGS_SECTION)
            .collect();
        assert_eq!(session.len(), PowerAction::all().len());
        for item in session {
            assert!(item.meta["keys"].contains("run"));
            let action = PowerAction::from_id(&item.id).unwrap();
            assert_eq!(item.meta.contains_key("tone"), action.is_destructive());
            if action.is_destructive() {
                assert!(matches!(
                    module.activate(Some(item), ItemAction::Select, &mut ctx),
                    ModuleOutcome::Confirm { .. }
                ));
            }
        }
        let shutdown = items.iter().find(|i| i.id == "shutdown").unwrap();
        assert_eq!(shutdown.meta["tone"], "danger");
    }

    #[test]
    fn power_mode_rows_appear_first_with_active_badge() {
        let cfg = Config::default();
        let mut state = RuntimeState::default();
        let ctx = ModuleContext {
            config: &cfg,
            state: &mut state,
        };
        let ps = sample_profiles(PowerProfile::PowerSaver);
        let items = build_items_for(Some(&ps), &ctx);
        assert_eq!(
            items.len(),
            PowerProfile::ALL.len() + PowerAction::all().len() + 2
        );
        assert_eq!(items[0].id, "profile:power-saver");
        assert_eq!(items[0].meta["section"], "Power mode");
        assert_eq!(items[0].badge.as_deref(), Some("Active"));
        assert_eq!(items[0].meta["on"], "1");
        assert_eq!(items[1].id, "profile:balanced");
        assert_eq!(items[1].badge, None);
        assert!(items[1].meta["keys"].contains("switch"));
    }

    #[test]
    fn settings_rows_follow_the_session_actions() {
        let cfg = Config::default();
        let mut state = RuntimeState::default();
        let ctx = ModuleContext {
            config: &cfg,
            state: &mut state,
        };
        let items = build_items_for(None, &ctx);
        let tail: Vec<_> = items.iter().rev().take(2).rev().collect();
        assert_eq!(tail[0].id, ADAPT_SHELL);
        assert_eq!(tail[0].meta["control_kind"], "switch");
        assert_eq!(tail[0].meta["on"], "1");
        assert_eq!(tail[1].id, IGNORE_LID);
        assert!(tail.iter().all(|i| i.meta["section"] == SETTINGS_SECTION));
        // Nothing changed yet, so there is nothing to reset.
        assert!(!items.iter().any(|i| i.id == RESET));
    }

    #[test]
    fn hero_summarises_battery_mode_and_mains() {
        let ps = sample_profiles(PowerProfile::PowerSaver);
        let hero = status_hero(
            &on_battery(82, "Discharging"),
            Some(3 * 3600 + 120),
            "Hyprland",
            Some(&ps),
            true,
        );
        assert_eq!(hero.title, "On battery");
        assert_eq!(hero.meta["battery"], "82");
        assert!(hero.subtitle.contains("shell saving power"));
        let facts = &hero.meta["facts"];
        assert!(facts.contains("Battery\t82%"));
        assert!(facts.contains("Mode\tPower saver"));
        assert!(facts.contains("Uptime\t3h 2m"));
        assert!(facts.contains("Session\tHyprland"));

        let low = status_hero(&on_battery(9, "Discharging"), None, "—", None, true);
        assert_eq!(low.title, "Battery is low");
        assert_eq!(low.meta["tone"], "danger");

        let mains = status_hero(
            &Supply {
                percent: None,
                status: String::new(),
            },
            Some(90),
            "sway",
            None,
            true,
        );
        assert!(mains.meta["facts"].starts_with("Power\tMains"));
        assert!(!mains.meta.contains_key("battery"));
    }
}
