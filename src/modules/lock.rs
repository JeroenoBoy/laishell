//! `l` — Lock & Idle settings: auto lock, how long until lock / screen off / suspend,
//! lock before sleep, keep awake, and the lockscreen's background, blur, dim and grace period.
//! Changes are saved in the runtime state file (they win over config.yaml) and apply at once.

use crate::config::{IdleConfig, LockBackground, LockConfig, LockSettingsState};
use crate::modules::{
    BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome,
};
use crate::system::power::{execute_power_action, PowerAction};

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
fn duration(secs: u32) -> String {
    match secs {
        0 => "Never".to_string(),
        s if s < 60 => format!("{s} s"),
        s if s % 3600 == 0 => format!("{} h", s / 3600),
        s if s % 60 == 0 => format!("{} min", s / 60),
        s => format!("{} min {} s", s / 60, s % 60),
    }
}

fn on_off(v: bool) -> (&'static str, BadgeStyle) {
    if v {
        ("On", BadgeStyle::Active)
    } else {
        ("Off", BadgeStyle::Normal)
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

fn value_item(
    id: &str,
    title: &str,
    subtitle: &str,
    icon: &str,
    value: String,
    section: &str,
) -> ModuleItem {
    ModuleItem::new(id, title)
        .with_subtitle(subtitle)
        .with_icon(icon)
        .with_badge(value, BadgeStyle::Accent)
        .with_section(section)
}

fn toggle_item(
    id: &str,
    title: &str,
    subtitle: &str,
    icon: &str,
    value: bool,
    section: &str,
) -> ModuleItem {
    let (text, style) = on_off(value);
    ModuleItem::new(id, title)
        .with_subtitle(subtitle)
        .with_icon(icon)
        .with_badge(text, style)
        .with_section(section)
}

impl LockModule {
    fn current(ctx: &ModuleContext<'_>) -> (IdleConfig, LockConfig) {
        (
            ctx.config.effective_idle(ctx.state),
            ctx.config.effective_lock(ctx.state),
        )
    }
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

    fn max_content_width(&self) -> Option<i32> {
        Some(640)
    }

    fn hints(&self) -> Vec<(&'static str, &'static str)> {
        vec![
            ("j/k", "move"),
            ("Enter/Space", "toggle / next"),
            ("h/l", "less / more"),
            ("Esc", "back"),
        ]
    }

    fn items(&self, ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        let (idle, lock) = Self::current(ctx);
        let mut items = Vec::new();
        let auto = "Automatic";
        let look = "Lockscreen";

        items.push(
            ModuleItem::new("lock-now", "Lock now")
                .with_subtitle("Lock the screen right away")
                .with_icon("󰌾")
                .with_section(auto),
        );

        if !ctx.config.idle.enabled {
            items.push(
                ModuleItem::new("idle-disabled", "Idle timers are handled elsewhere")
                    .with_subtitle("Set idle.enabled: true in config.yaml to use the timers below")
                    .with_icon("󰋽")
                    .with_badge("Off", BadgeStyle::Warning)
                    .with_section(auto),
            );
        }

        let mut awake = toggle_item(
            "keep-awake",
            "Keep awake",
            "Pause auto lock, screen off and suspend until turned off",
            "󰅶",
            idle.keep_awake,
            auto,
        );
        if idle.keep_awake {
            awake = awake.with_badge("On", BadgeStyle::Warning);
        }
        items.push(awake);

        items.push(toggle_item(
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
        items.push(toggle_item(
            "lock-before-sleep",
            "Lock before sleep",
            "Lock when suspending, hibernating or closing the lid",
            "󰒲",
            idle.lock_before_sleep,
            auto,
        ));
        items.push(toggle_item(
            "respect-inhibitors",
            "Stay awake for video",
            "Don't count idle time while an app asks to stay awake",
            "󰕧",
            idle.respect_inhibitors,
            auto,
        ));

        items.push(value_item(
            "background",
            "Background",
            "What is shown behind the lockscreen",
            "󰸉",
            background_label(lock.background).to_string(),
            look,
        ));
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
        items.push(toggle_item(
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
        items.push(value_item(
            "time-format",
            "Clock",
            "Format of {time} on the lockscreen",
            "󰥔",
            fmt_label,
            look,
        ));

        if !ctx.state.lock_settings.is_empty() {
            items.push(
                ModuleItem::new("reset", "Reset to config.yaml")
                    .with_subtitle("Forget the changes made here")
                    .with_icon("󰑓")
                    .with_section(look),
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
        let forward = !matches!(action, ItemAction::Decrement);
        let wrap = matches!(action, ItemAction::Select | ItemAction::Toggle);
        if matches!(action, ItemAction::Delete | ItemAction::Refresh) {
            return ModuleOutcome::Refresh(None);
        }

        let (idle, lock) = Self::current(ctx);
        let s: &mut LockSettingsState = &mut ctx.state.lock_settings;

        let message = match item.id.as_str() {
            "lock-now" => {
                if action != ItemAction::Select {
                    return ModuleOutcome::Stay(None);
                }
                return match execute_power_action(PowerAction::Lock, &ctx.config.power) {
                    Ok(()) => ModuleOutcome::Close(None),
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
                *s = LockSettingsState::default();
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
}
