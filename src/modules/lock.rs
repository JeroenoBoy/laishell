//! `l` — Lock & Idle settings: auto lock, how long until lock / screen off / suspend,
//! lock before sleep, keep awake, and the lockscreen's background, blur, dim and grace period.
//! Changes are saved in the runtime state file (they win over config.yaml) and apply at once.

use crate::config::{IdleConfig, LockBackground, LockConfig, LockSettings, SettingsGroup};
use crate::modules::{
    BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome,
};
use crate::system::power::{execute_power_action, PowerAction};
use crate::system::spawn_detached;
use crate::ui::components::{
    back_item, bit, chip_item, format_facts, format_keys, hero_item, switch_item, value_item,
};

pub struct LockModule;

const LOCK_TIMES: &[u32] = &[30, 60, 120, 180, 300, 600, 900, 1800, 3600];
const OFF_TIMES: &[u32] = &[0, 30, 60, 120, 180, 300, 400, 600, 900, 1800, 3600, 7200];
const BLURS: &[u32] = &[0, 2, 4, 8, 12, 16, 24, 32];
const DIMS: &[u32] = &[0, 10, 20, 30, 40, 50, 60, 70, 80];
const GRACES: &[u32] = &[0, 3, 5, 10, 30, 60];
const TIME_FORMATS: &[(&str, &str)] = &[
    ("%H:%M", "24-hour"),
    ("%H:%M:%S", "24-hour with seconds"),
    ("%I:%M %p", "12-hour"),
];
const BACKGROUNDS: &[LockBackground] = &[
    LockBackground::Screenshot,
    LockBackground::Wallpaper,
    LockBackground::Color,
    LockBackground::Image,
];

/// `90` → `1 min 30 s`, `0` → `Never`.
pub(crate) fn duration(secs: u32) -> String {
    match secs {
        0 => "Never".to_string(),
        s if s < 60 => format!("{s} s"),
        s if s % 3600 == 0 => format!("{} h", s / 3600),
        s if s % 60 == 0 => format!("{} min", s / 60),
        s => format!("{} min {} s", s / 60, s % 60),
    }
}

fn background_label(b: LockBackground) -> &'static str {
    match b {
        LockBackground::Screenshot => "Blurred screenshot",
        LockBackground::Wallpaper => "Wallpaper",
        LockBackground::Color => "Theme colour",
        LockBackground::Image => "Image (lock.background_image)",
    }
}

/// Next / previous preset; wraps when `wrap` (Enter cycles, h/l stop at the ends).
fn step<T: PartialOrd + Copy>(list: &[T], current: T, forward: bool, wrap: bool) -> T {
    if forward {
        match list.iter().position(|v| *v > current) {
            Some(i) => list[i],
            None if wrap => list[0],
            None => *list.last().unwrap_or(&current),
        }
    } else {
        match list.iter().rposition(|v| *v < current) {
            Some(i) => list[i],
            None if wrap => *list.last().unwrap_or(&current),
            None => list[0],
        }
    }
}

fn cycle<T: PartialEq + Copy>(list: &[T], current: T, forward: bool) -> T {
    let i = list.iter().position(|v| *v == current).unwrap_or(0);
    let n = list.len();
    list[if forward {
        (i + 1) % n
    } else {
        (i + n - 1) % n
    }]
}

/// Id prefix of the quick-action chips (`chip:lock-now`); the rest is the matching row's id.
const CHIP_PREFIX: &str = "chip:";

/// Hero card: what the idle timers are doing right now, and the three timers as facts.
fn idle_hero(idle: &IdleConfig, timers_handled_here: bool) -> ModuleItem {
    let (icon, title, subtitle, badge, on) = if !timers_handled_here {
        (
            "󰋽",
            "Idle timers are handled elsewhere".to_string(),
            "Set idle.enabled: true in config.yaml to use the timers below".to_string(),
            ("Disabled", BadgeStyle::Warning),
            false,
        )
    } else if idle.keep_awake {
        (
            "󰅶",
            "Awake".to_string(),
            "Auto lock, screen off and suspend are paused until you turn this off".to_string(),
            ("Keeping awake", BadgeStyle::Warning),
            false,
        )
    } else if idle.auto_lock {
        (
            "󰌾",
            format!("Auto-lock {}", duration(idle.lock_after)),
            format!(
                "Locks after {} without input{}",
                duration(idle.lock_after),
                if idle.suspend_after > 0 {
                    format!(" · sleeps after {}", duration(idle.suspend_after))
                } else {
                    String::new()
                }
            ),
            ("Armed", BadgeStyle::Active),
            true,
        )
    } else {
        (
            "󰌿",
            "Auto-lock off".to_string(),
            "The screen only locks when you lock it".to_string(),
            ("Manual", BadgeStyle::Normal),
            false,
        )
    };

    let lock_fact = if idle.auto_lock {
        duration(idle.lock_after)
    } else {
        "Off".to_string()
    };
    let lid_fact = if idle.ignore_lid {
        "Stays on"
    } else {
        "Suspends"
    };

    let mut hero = hero_item("__hero", title, subtitle, icon)
        .with_meta("eyebrow", "Lock & idle")
        .with_meta("on", bit(on))
        .with_meta(
            "facts",
            format_facts(&[
                ("Lock", &lock_fact),
                ("Screen off", &duration(idle.screen_off_after)),
                ("Suspend", &duration(idle.suspend_after)),
                ("Lid", lid_fact),
            ]),
        )
        .with_badge(badge.0, badge.1);
    if idle.keep_awake || !timers_handled_here {
        hero = hero.with_meta("tone", "warning");
    }
    hero
}

/// `L` lock now, `a` keep awake, `p` preview the lockscreen.
fn lock_chips(idle: &IdleConfig) -> Vec<ModuleItem> {
    let mut awake = chip_item(
        format!("{CHIP_PREFIX}keep-awake"),
        'a',
        "Keep awake",
        if idle.keep_awake { "On" } else { "Off" },
        "󰅶",
        idle.keep_awake,
    );
    if idle.keep_awake {
        awake = awake.with_meta("tone", "warning");
    }
    vec![
        chip_item(
            format!("{CHIP_PREFIX}lock-now"),
            'L',
            "Lock now",
            "Lock the screen",
            "󰌾",
            false,
        ),
        awake,
        chip_item(
            format!("{CHIP_PREFIX}preview"),
            'p',
            "Preview",
            "Show the lockscreen",
            "󰈈",
            false,
        ),
    ]
}

impl LockModule {
    fn current(ctx: &ModuleContext<'_>) -> (IdleConfig, LockConfig) {
        (
            ctx.config.effective_idle(ctx.state),
            ctx.config.effective_lock(ctx.state),
        )
    }

    /// Hero and chips of the page; `back` adds a pill back to the page this one is shown under
    /// (the Settings hub). The module is shown inside Settings, so the hub passes its own title.
    pub(crate) fn header(ctx: &ModuleContext<'_>, back: Option<&str>) -> Vec<ModuleItem> {
        let (idle, _) = Self::current(ctx);
        let mut header: Vec<ModuleItem> = back.map(back_item).into_iter().collect();
        header.push(idle_hero(&idle, ctx.config.idle.enabled));
        header.extend(lock_chips(&idle));
        header
    }
}

/// Opens the lockscreen without locking: asks the running daemon (through the CLI, so the
/// overlay's own thread never waits on the daemon's socket).
fn preview_lockscreen() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("Could not find laishell: {e}"))?;
    spawn_detached(&exe.to_string_lossy(), ["lock", "--preview"])
}

impl CommandModule for LockModule {
    fn id(&self) -> &str {
        "lock"
    }

    fn name(&self) -> &str {
        "Lock & Idle"
    }

    fn description(&self) -> &str {
        "Auto lock, screen off, suspend timers & lockscreen look"
    }

    fn icon(&self) -> &str {
        "󰌾"
    }

    fn key(&self) -> char {
        'l'
    }

    fn aliases(&self) -> Vec<&str> {
        vec!["lockscreen", "idle", "autolock", "caffeine"]
    }

    fn hints(&self) -> Vec<(&'static str, &'static str)> {
        vec![
            ("j/k", "move"),
            ("Enter/Space", "toggle / next"),
            ("h/l", "less / more"),
            ("L", "lock now"),
            ("a", "keep awake"),
            ("p", "preview"),
            ("Esc", "back"),
        ]
    }

    fn items(&self, ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        let (idle, lock) = Self::current(ctx);
        let mut items = Vec::new();
        let auto = "Automatic";
        let look = "Lockscreen";

        let mut awake = switch_item(
            "keep-awake",
            "Keep awake",
            "Pause auto lock, screen off and suspend until turned off",
            "󰅶",
            idle.keep_awake,
            auto,
        );
        if idle.keep_awake {
            awake = awake.with_meta("tone", "warning");
        }
        items.push(awake);

        items.push(switch_item(
            "auto-lock",
            "Auto lock",
            "Lock the screen when you're away",
            "󰷛",
            idle.auto_lock,
            auto,
        ));
        items.push(value_item(
            "lock-after",
            "Lock after",
            "Time without input before the screen locks",
            "󱎫",
            duration(idle.lock_after),
            auto,
        ));
        items.push(value_item(
            "screen-off-after",
            "Screen off after",
            "Turn the screens off; any input turns them back on",
            "󰶐",
            duration(idle.screen_off_after),
            auto,
        ));
        items.push(value_item(
            "suspend-after",
            "Suspend after",
            "Put the computer to sleep",
            "󰤄",
            duration(idle.suspend_after),
            auto,
        ));
        items.push(switch_item(
            "lock-before-sleep",
            "Lock before sleep",
            "Lock when suspending, hibernating or closing the lid",
            "󰒲",
            idle.lock_before_sleep,
            auto,
        ));
        items.push(switch_item(
            "respect-inhibitors",
            "Stay awake for video",
            "Don't count idle time while an app asks to stay awake",
            "󰕧",
            idle.respect_inhibitors,
            auto,
        ));

        items.push(
            value_item(
                "background",
                "Background",
                "What is shown behind the lockscreen",
                "󰸉",
                background_label(lock.background).to_string(),
                look,
            )
            .with_meta("keys", format_keys(&[("h/l", "prev/next"), ("↵", "next")])),
        );
        items.push(
            value_item(
                "blur",
                "Background blur",
                "Blur radius of the background image",
                "󰂵",
                if lock.blur == 0 {
                    "None".to_string()
                } else {
                    format!("{} px", lock.blur)
                },
                look,
            )
            .with_progress(f64::from(lock.blur) / 32.0),
        );
        let dim_pct = (lock.dim * 100.0).round() as u32;
        items.push(
            value_item(
                "dim",
                "Background dim",
                "Darken the background so text stays readable",
                "󰃞",
                format!("{dim_pct}%"),
                look,
            )
            .with_progress(lock.dim),
        );
        items.push(switch_item(
            "fingerprint",
            "Fingerprint unlock",
            "Scan a finger instead of typing the password — either one unlocks",
            "󰈷",
            lock.fingerprint.enabled,
            look,
        ));
        items.push(value_item(
            "grace",
            "Grace period",
            "Right after locking, any key or click unlocks without a password",
            "󱫠",
            if lock.grace == 0 {
                "Off".to_string()
            } else {
                duration(lock.grace)
            },
            look,
        ));
        let fmt_label = TIME_FORMATS
            .iter()
            .find(|(f, _)| *f == lock.time_format)
            .map(|(_, l)| (*l).to_string())
            .unwrap_or_else(|| lock.time_format.clone());
        items.push(
            value_item(
                "time-format",
                "Clock",
                "Format of {time} on the lockscreen",
                "󰥔",
                fmt_label,
                look,
            )
            .with_meta("keys", format_keys(&[("h/l", "prev/next"), ("↵", "next")])),
        );

        if !ctx.state.settings.group_is_empty(SettingsGroup::Lock) {
            items.push(
                ModuleItem::new("reset", "Reset to config.yaml")
                    .with_subtitle("Forget the changes made here")
                    .with_icon("󰑓")
                    .with_section("Reset")
                    .with_meta("tone", "warning")
                    .with_meta("keys", format_keys(&[("↵", "reset")])),
            );
        }

        items
    }

    fn activate(
        &self,
        item: Option<&ModuleItem>,
        action: ItemAction,
        ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        let Some(item) = item else {
            return ModuleOutcome::Stay(None);
        };
        // A chip does what its key says: same as Enter on the row it is named after.
        let chip = item.id.strip_prefix(CHIP_PREFIX);
        let id = chip.unwrap_or(&item.id);
        let forward = !matches!(action, ItemAction::Decrement);
        let wrap = matches!(action, ItemAction::Select | ItemAction::Toggle);
        if matches!(action, ItemAction::Delete | ItemAction::Refresh) {
            return ModuleOutcome::Refresh(None);
        }

        let (idle, lock) = Self::current(ctx);
        let s: &mut LockSettings = &mut ctx.state.settings.lock;

        let message = match id {
            "lock-now" => {
                if action != ItemAction::Select {
                    return ModuleOutcome::Stay(None);
                }
                return match execute_power_action(PowerAction::Lock, &ctx.config.power) {
                    Ok(()) => ModuleOutcome::Close(None),
                    Err(e) => ModuleOutcome::Error(e),
                };
            }
            "preview" => {
                if action != ItemAction::Select {
                    return ModuleOutcome::Stay(None);
                }
                return match preview_lockscreen() {
                    Ok(()) => ModuleOutcome::Close(Some("Previewing the lockscreen".to_string())),
                    Err(e) => ModuleOutcome::Error(e),
                };
            }
            "keep-awake" => {
                let v = !idle.keep_awake;
                s.keep_awake = Some(v);
                if v {
                    "Keep awake on: no auto lock, screen off or suspend"
                } else {
                    "Keep awake off"
                }
                .to_string()
            }
            "auto-lock" => {
                let v = !idle.auto_lock;
                s.auto_lock = Some(v);
                format!("Auto lock {}", if v { "on" } else { "off" })
            }
            "lock-before-sleep" => {
                let v = !idle.lock_before_sleep;
                s.lock_before_sleep = Some(v);
                format!("Lock before sleep {}", if v { "on" } else { "off" })
            }
            "respect-inhibitors" => {
                let v = !idle.respect_inhibitors;
                s.respect_inhibitors = Some(v);
                format!("Stay awake for video {}", if v { "on" } else { "off" })
            }
            "lock-after" => {
                let v = step(LOCK_TIMES, idle.lock_after, forward, wrap);
                s.lock_after = Some(v);
                format!("Lock after {}", duration(v))
            }
            "screen-off-after" => {
                let v = step(OFF_TIMES, idle.screen_off_after, forward, wrap);
                s.screen_off_after = Some(v);
                format!("Screen off after: {}", duration(v))
            }
            "suspend-after" => {
                let v = step(OFF_TIMES, idle.suspend_after, forward, wrap);
                s.suspend_after = Some(v);
                format!("Suspend after: {}", duration(v))
            }
            "background" => {
                let v = cycle(BACKGROUNDS, lock.background, forward);
                s.background = Some(v);
                format!("Background → {}", background_label(v))
            }
            "blur" => {
                let v = step(BLURS, lock.blur, forward, wrap);
                s.blur = Some(v);
                format!("Blur → {v} px")
            }
            "dim" => {
                let pct = (lock.dim * 100.0).round() as u32;
                let v = step(DIMS, pct, forward, wrap);
                s.dim = Some(f64::from(v) / 100.0);
                format!("Dim → {v}%")
            }
            "fingerprint" => {
                let v = !lock.fingerprint.enabled;
                s.fingerprint = Some(v);
                format!("Fingerprint unlock {}", if v { "on" } else { "off" })
            }
            "grace" => {
                let v = step(GRACES, lock.grace, forward, wrap);
                s.grace = Some(v);
                if v == 0 {
                    "Grace period off".to_string()
                } else {
                    format!("Grace period → {}", duration(v))
                }
            }
            "time-format" => {
                let formats: Vec<&str> = TIME_FORMATS.iter().map(|(f, _)| *f).collect();
                let current = formats
                    .iter()
                    .copied()
                    .find(|f| *f == lock.time_format)
                    .unwrap_or(formats[0]);
                let v = cycle(&formats, current, forward);
                s.time_format = Some(v.to_string());
                format!("Clock → {v}")
            }
            "reset" => {
                if action != ItemAction::Select {
                    return ModuleOutcome::Stay(None);
                }
                *s = LockSettings::default();
                "Lock & idle settings reset to config.yaml".to_string()
            }
            _ => return ModuleOutcome::Stay(None),
        };

        if let Err(e) = ctx.state.save() {
            return ModuleOutcome::Error(format!("Could not save settings: {e}"));
        }
        ModuleOutcome::LockSettingsChanged(Some(message))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_through_presets() {
        assert_eq!(step(LOCK_TIMES, 120, true, false), 180);
        assert_eq!(step(LOCK_TIMES, 120, false, false), 60);
        assert_eq!(step(LOCK_TIMES, 3600, true, false), 3600);
        assert_eq!(step(LOCK_TIMES, 3600, true, true), 30);
        // A value from config.yaml that isn't a preset snaps to its neighbours.
        assert_eq!(step(OFF_TIMES, 450, true, false), 600);
        assert_eq!(step(OFF_TIMES, 450, false, false), 400);
        assert_eq!(step(OFF_TIMES, 0, false, false), 0);
    }

    #[test]
    fn formats_durations() {
        assert_eq!(duration(0), "Never");
        assert_eq!(duration(45), "45 s");
        assert_eq!(duration(120), "2 min");
        assert_eq!(duration(400), "6 min 40 s");
        assert_eq!(duration(3600), "1 h");
    }

    fn with_ctx<R>(f: impl FnOnce(&mut ModuleContext<'_>) -> R) -> R {
        let cfg = crate::config::Config::default();
        let mut state = crate::config::RuntimeState::default();
        let mut ctx = ModuleContext {
            config: &cfg,
            state: &mut state,
        };
        f(&mut ctx)
    }

    /// Keys the overlay never hands to a module (movement, modes, counts).
    const RESERVED: &str = "jklhgGmq/:- 0123456789";

    #[test]
    fn header_has_hero_and_chips_on_free_keys() {
        with_ctx(|ctx| {
            let header = LockModule::header(ctx, Some("Settings"));
            assert_eq!(header[0].meta["role"], "back");
            assert_eq!(header[0].title, "Settings");
            let hero = header.iter().find(|i| i.meta["role"] == "hero").unwrap();
            assert_eq!(hero.meta["facts"].lines().count(), 4);
            for key in ["Lock\t", "Screen off\t", "Suspend\t", "Lid\t"] {
                assert!(hero.meta["facts"].contains(key), "missing fact {key}");
            }
            let chips: Vec<_> = header.iter().filter(|i| i.meta["role"] == "chip").collect();
            let keys: Vec<char> = chips
                .iter()
                .map(|c| c.meta["key"].chars().next().unwrap())
                .collect();
            assert_eq!(keys, vec!['L', 'a', 'p']);
            assert!(keys.iter().all(|k| !RESERVED.contains(*k)));
            // No back pill on the top level.
            assert!(LockModule::header(ctx, None)
                .iter()
                .all(|i| i.meta["role"] != "back"));
        });
    }

    #[test]
    fn hero_title_follows_the_idle_state() {
        let mut idle = IdleConfig::default();
        assert_eq!(idle_hero(&idle, true).title, "Auto-lock 2 min");
        idle.auto_lock = false;
        assert_eq!(idle_hero(&idle, true).title, "Auto-lock off");
        idle.keep_awake = true;
        let awake = idle_hero(&idle, true);
        assert_eq!(awake.title, "Awake");
        assert_eq!(awake.meta["tone"], "warning");
        assert_eq!(idle_hero(&idle, false).badge.as_deref(), Some("Disabled"));
    }

    #[test]
    fn toggles_are_switches_and_numbers_are_value_pills() {
        with_ctx(|ctx| {
            let items = LockModule.items(ctx);
            let kind = |id: &str| {
                items
                    .iter()
                    .find(|i| i.id == id)
                    .unwrap_or_else(|| panic!("no row {id}"))
                    .meta["control_kind"]
                    .clone()
            };
            for id in [
                "keep-awake",
                "auto-lock",
                "lock-before-sleep",
                "respect-inhibitors",
                "fingerprint",
            ] {
                assert_eq!(kind(id), "switch", "{id}");
            }
            for id in [
                "lock-after",
                "screen-off-after",
                "suspend-after",
                "background",
                "blur",
                "dim",
                "grace",
                "time-format",
            ] {
                assert_eq!(kind(id), "value", "{id}");
            }
            assert!(items.iter().all(|i| i.meta.contains_key("keys")));
        });
    }

    #[test]
    fn keep_awake_chip_toggles_like_its_row() {
        // Saving state writes to disk, so only the in-memory decision is checked: the chip maps
        // to the same row id as Enter on "Keep awake".
        let chip = lock_chips(&IdleConfig::default())
            .into_iter()
            .find(|c| c.meta["key"] == "a")
            .unwrap();
        assert_eq!(chip.id.strip_prefix(CHIP_PREFIX), Some("keep-awake"));
        assert_eq!(chip.meta["on"], "0");
        let on = IdleConfig {
            keep_awake: true,
            ..IdleConfig::default()
        };
        let chip = lock_chips(&on)
            .into_iter()
            .find(|c| c.meta["key"] == "a")
            .unwrap();
        assert_eq!(chip.meta["on"], "1");
    }
}
