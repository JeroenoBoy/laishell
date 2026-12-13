//! `x` — Power & session: a status hero (battery or mains, uptime, session), single-key chips for
//! the safe actions (lock, sleep) and one row per action. Anything that ends the session keeps
//! its confirmation prompt.

use crate::modules::{
    BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome,
};
use crate::system::monitor;
use crate::system::power::{execute_power_action, PowerAction};
use crate::ui::components::{chip_item, format_facts, format_keys, hero_item};

pub struct PowerModule;

/// Id prefix of the quick-action chips (`chip:lock`); the rest is a [`PowerAction`] id.
const CHIP_PREFIX: &str = "chip:";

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

/// The hero card: what the machine is running on, for how long, and in which session.
fn status_hero(supply: &Supply, uptime: Option<u64>, session: &str) -> ModuleItem {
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

    let subtitle = match uptime {
        Some(_) => format!("Up for {uptime_label} · {session}"),
        None => session.to_string(),
    };
    let mut hero = hero_item("__hero", title, subtitle, icon)
        .with_meta("eyebrow", eyebrow)
        .with_meta("on", "1")
        .with_meta(
            "facts",
            format_facts(&[
                (source_key, &source_value),
                ("Status", state),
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
fn quick_chips() -> Vec<ModuleItem> {
    vec![
        chip_item(
            format!("{CHIP_PREFIX}{}", PowerAction::Lock.id()),
            'L',
            "Lock",
            "Lock the screen",
            PowerAction::Lock.icon(),
            false,
        ),
        chip_item(
            format!("{CHIP_PREFIX}{}", PowerAction::Suspend.id()),
            's',
            "Sleep",
            "Suspend to RAM",
            PowerAction::Suspend.icon(),
            false,
        ),
    ]
}

impl CommandModule for PowerModule {
    fn id(&self) -> &str {
        "power"
    }

    fn name(&self) -> &str {
        "Power & Lock"
    }

    fn description(&self) -> &str {
        "Lock, sleep, hibernate, logout, reboot & shutdown"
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
            ("L", "lock"),
            ("s", "sleep"),
            ("Esc", "back"),
        ]
    }

    /// A short vertical menu (icon, action, one-line explanation), kept narrow and centred.
    fn view_mode(&self) -> crate::modules::ModuleViewMode {
        crate::modules::ModuleViewMode::List
    }

    fn header_items(&self) -> Vec<ModuleItem> {
        let mut header = vec![status_hero(&read_supply(), read_uptime(), &session_name())];
        header.extend(quick_chips());
        header
    }

    fn items(&self, ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        PowerAction::all()
            .iter()
            .map(|&action| {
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
            })
            .collect()
    }

    fn activate(
        &self,
        item: Option<&ModuleItem>,
        action: ItemAction,
        ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        if action != ItemAction::Select {
            return ModuleOutcome::Stay(None);
        }
        let Some(item) = item else {
            return ModuleOutcome::Stay(None);
        };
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

    #[test]
    fn chips_use_free_keys_and_only_safe_actions() {
        for chip in quick_chips() {
            assert_eq!(item_role(&chip), "chip");
            let key = chip.meta["key"].chars().next().unwrap();
            assert!(
                !RESERVED.contains(key),
                "chip key `{key}` shadows navigation"
            );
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
        let items = PowerModule.items(&ModuleContext {
            config: &cfg,
            state: &mut RuntimeState::default(),
        });
        assert_eq!(items.len(), PowerAction::all().len());
        for item in &items {
            assert!(item.meta["keys"].contains("run"));
            let action = PowerAction::from_id(&item.id).unwrap();
            assert_eq!(item.meta.contains_key("tone"), action.is_destructive());
            if action.is_destructive() {
                assert!(matches!(
                    PowerModule.activate(Some(item), ItemAction::Select, &mut ctx),
                    ModuleOutcome::Confirm { .. }
                ));
            }
        }
        let shutdown = items.iter().find(|i| i.id == "shutdown").unwrap();
        assert_eq!(shutdown.meta["tone"], "danger");
    }

    #[test]
    fn hero_summarises_battery_and_mains() {
        let hero = status_hero(
            &on_battery(82, "Discharging"),
            Some(3 * 3600 + 120),
            "Hyprland",
        );
        assert_eq!(hero.title, "On battery");
        assert_eq!(hero.meta["battery"], "82");
        let facts = &hero.meta["facts"];
        assert!(facts.contains("Battery\t82%"));
        assert!(facts.contains("Uptime\t3h 2m"));
        assert!(facts.contains("Session\tHyprland"));

        let low = status_hero(&on_battery(9, "Discharging"), None, "—");
        assert_eq!(low.title, "Battery is low");
        assert_eq!(low.meta["tone"], "danger");

        let mains = status_hero(
            &Supply {
                percent: None,
                status: String::new(),
            },
            Some(90),
            "sway",
        );
        assert!(mains.meta["facts"].starts_with("Power\tMains"));
        assert!(!mains.meta.contains_key("battery"));
    }
}
