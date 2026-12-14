//! `k` — Clock, timers & stopwatch: the local time (and UTC / Unix time to copy), any number of
//! countdown timers and a stopwatch with laps.
//!
//! Timers and the stopwatch live in [`crate::system::clock`] for the whole daemon, so they keep
//! running (and ring) while the overlay is closed; the `timer` bar widget shows them too.

use crate::modules::{
    BadgeStyle, CommandModule, ItemAction, ModuleContext, ModuleItem, ModuleOutcome,
};
use crate::system::clock::{self, TimerState};
use crate::ui::components::{bit, chip_item, format_facts, format_keys, hero_item};
use chrono::{DateTime, Datelike, Local, Utc};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

const SEC_CLOCK: &str = "Clock";
const SEC_TIMERS: &str = "Timers";
const SEC_PRESETS: &str = "Quick timers";
const SEC_STOPWATCH: &str = "Stopwatch";

const ICON_CLOCK: &str = "󰥔";
const ICON_TIMER: &str = "󰐕";
const ICON_STOPWATCH: &str = "󱎫";
const ICON_RESET: &str = "󰃢";

/// The framed header built by [`items`](CommandModule::items) for the last opening, mirroring
/// the live clock (the module itself is a unit struct, so the header is kept here).
static HEADER: Mutex<Vec<ModuleItem>> = Mutex::new(Vec::new());

pub struct ClockModule;

fn copy(text: String, what: &str) -> ModuleOutcome {
    ModuleOutcome::CopyToClipboard {
        message: format!("Copied {what}: {text}"),
        text,
    }
}

fn timer_id(item: &ModuleItem) -> Option<u64> {
    item.id.strip_prefix("timer:")?.parse().ok()
}

fn start_timer(spec: &str) -> ModuleOutcome {
    match clock::parse_timer_spec(spec) {
        Some((d, label)) => {
            clock::add_timer(d, &label);
            let what = if label.is_empty() {
                String::new()
            } else {
                format!(" ({label})")
            };
            ModuleOutcome::Refresh(Some(format!(
                "Timer set for {}{what}",
                clock::format_duration_words(d)
            )))
        }
        None => ModuleOutcome::Error(format!(
            "Not a time: `{}` (try 5m, 1h30m, 90s or 10:00)",
            spec.trim()
        )),
    }
}

fn end_time(t: SystemTime) -> String {
    DateTime::<Local>::from(t).format("%H:%M").to_string()
}

impl ClockModule {
    fn clock_items(&self, ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        let now = Local::now();
        let utc = Utc::now();
        let fmt = if ctx.config.clock.time_format.trim().is_empty() {
            "%H:%M:%S"
        } else {
            ctx.config.clock.time_format.as_str()
        };
        vec![
            ModuleItem::new("now", now.format(fmt).to_string())
                .with_subtitle(format!(
                    "{} · week {} · day {}",
                    now.format("%A %-d %B %Y"),
                    now.iso_week().week(),
                    now.ordinal()
                ))
                .with_icon(ICON_CLOCK)
                .with_badge(now.format("%Z").to_string(), BadgeStyle::Normal)
                .with_search("clock time date today local now")
                .with_section(SEC_CLOCK)
                .with_meta("tone", "active")
                .with_meta("keys", format_keys(&[("↵", "copy")])),
            ModuleItem::new("utc", utc.format("%H:%M UTC").to_string())
                .with_subtitle(utc.format("%Y-%m-%dT%H:%M:%SZ").to_string())
                .with_icon("󰖟")
                .with_search("utc iso 8601 timestamp")
                .with_section(SEC_CLOCK)
                .with_meta("keys", format_keys(&[("↵", "copy")])),
            ModuleItem::new("unix", utc.timestamp().to_string())
                .with_subtitle("Unix time (seconds since 1970)")
                .with_icon("󰅩")
                .with_search("unix epoch timestamp seconds")
                .with_section(SEC_CLOCK)
                .with_meta("keys", format_keys(&[("↵", "copy")])),
        ]
    }

    /// Framed hero card (live local time, date, timers / stopwatch facts) plus quick-action
    /// chips for the three things you do here: a new timer, the stopwatch, and its reset.
    fn header(&self, ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        let now = Local::now();
        let fmt = if ctx.config.clock.time_format.trim().is_empty() {
            "%H:%M:%S"
        } else {
            ctx.config.clock.time_format.as_str()
        };
        let timers = clock::timers();
        let running = timers
            .iter()
            .filter(|t| t.state() == TimerState::Running)
            .count();
        let done = timers.iter().filter(|t| t.done).count();
        let sw = clock::stopwatch();
        let elapsed = sw.elapsed();
        let sw_running = sw.running();

        let eyebrow = if done > 0 {
            format!("Clock · {done} finished")
        } else {
            "Clock · live".to_string()
        };
        let timers_fact = match (timers.len(), running) {
            (0, _) => "none".to_string(),
            (n, 0) => format!("{n}"),
            (n, r) => format!("{r}/{n} running"),
        };
        let stopwatch_fact = clock::format_stopwatch(elapsed, !sw_running);
        let zone = now.format("%Z").to_string();
        let status = if done > 0 {
            "Finished timer"
        } else if sw_running {
            "Stopwatch running"
        } else if running > 0 {
            "Counting down"
        } else {
            "Ready"
        };
        let hero = hero_item(
            "__hero",
            now.format(fmt).to_string(),
            format!(
                "{} · week {} · day {}",
                now.format("%A %-d %B %Y"),
                now.iso_week().week(),
                now.ordinal()
            ),
            ICON_CLOCK,
        )
        .with_meta("eyebrow", eyebrow)
        .with_meta("on", bit(done == 0))
        .with_meta(
            "facts",
            format_facts(&[
                ("Timers", &timers_fact),
                ("Stopwatch", &stopwatch_fact),
                ("Zone", &zone),
                ("Status", status),
            ]),
        )
        .with_badge(zone, BadgeStyle::Accent);

        let mut header = vec![
            hero,
            chip_item(
                "__chip:t",
                't',
                "New timer",
                "5m, 1h30m or 10:00",
                ICON_TIMER,
                false,
            ),
            chip_item(
                "__chip:s",
                's',
                if sw_running { "Pause" } else { "Start" },
                "Stopwatch",
                ICON_STOPWATCH,
                sw_running,
            ),
            chip_item(
                "__chip:R",
                'R',
                "Reset",
                "Stopwatch & laps",
                ICON_RESET,
                false,
            ),
        ];
        if done > 0 {
            header.push(chip_item(
                "__chip:c",
                'c',
                "Clear finished",
                format!("{done} timer{}", if done == 1 { "" } else { "s" }),
                "󰎟",
                false,
            ));
        }
        header
    }

    /// Single-key quick actions from the header chips (`header_items` with a `key` meta).
    fn trigger_shortcut(&self, key: char, _ctx: &mut ModuleContext<'_>) -> ModuleOutcome {
        match key {
            't' => ModuleOutcome::Prompt {
                prompt: "Timer (5m, 1h30m, 10:00 …) and an optional name".to_string(),
                secret: false,
                context_id: "new_timer".to_string(),
            },
            's' => self.stopwatch_toggle(),
            'R' => self.stopwatch_reset(),
            'c' => {
                let n = clock::clear_done();
                ModuleOutcome::Refresh(Some(format!("Cleared {n} finished timer(s)")))
            }
            _ => ModuleOutcome::Stay(None),
        }
    }

    fn timer_items(&self, ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        let mut items: Vec<ModuleItem> = clock::timers()
            .into_iter()
            .map(|t| {
                let left = t.remaining();
                let total = t.total.as_secs_f64().max(1.0);
                let (icon, badge, style, when) = match t.state() {
                    TimerState::Running => (
                        "󰔛",
                        "Running",
                        BadgeStyle::Active,
                        t.ends_at().map(|e| format!("ends {}", end_time(e))),
                    ),
                    TimerState::Paused => ("󰏤", "Paused", BadgeStyle::Normal, None),
                    TimerState::Done => ("󰀠", "Done", BadgeStyle::Warning, None),
                };
                let mut sub = vec![t.name()];
                if !t.label.is_empty() {
                    sub.push(clock::format_duration_words(t.total));
                }
                sub.extend(when);
                ModuleItem::new(format!("timer:{}", t.id), clock::format_hms(left))
                    .with_subtitle(sub.join(" · "))
                    .with_icon(icon)
                    .with_badge(badge, style)
                    .with_progress(1.0 - left.as_secs_f64() / total)
                    .with_search(format!("timer countdown {}", t.name()))
                    .with_section(SEC_TIMERS)
                    .with_meta("tone", if t.done { "warning" } else { "active" })
                    .with_meta(
                        "keys",
                        format_keys(&[("Space", "pause"), ("l/h", "±1 min"), ("d", "remove")]),
                    )
            })
            .collect();

        items.push(
            ModuleItem::new("new_timer", "New timer…")
                .with_subtitle("A time like 5m, 1h30m, 90s or 10:00, optionally with a name")
                .with_icon(ICON_TIMER)
                .with_search("new timer add countdown start")
                .with_section(SEC_TIMERS)
                .with_meta("keys", format_keys(&[("↵", "new timer")])),
        );
        if clock::timers().iter().any(|t| t.done) {
            items.push(
                ModuleItem::new("clear_done", "Clear finished timers")
                    .with_icon("󰎟")
                    .with_search("clear finished done timers")
                    .with_section(SEC_TIMERS)
                    .with_meta("keys", format_keys(&[("↵", "clear"), ("d", "clear")])),
            );
        }
        for preset in &ctx.config.clock.timer_presets {
            let Some((d, label)) = clock::parse_timer_spec(preset) else {
                continue;
            };
            let title = if label.is_empty() {
                clock::format_duration_words(d)
            } else {
                format!("{} · {label}", clock::format_duration_words(d))
            };
            items.push(
                ModuleItem::new(format!("preset:{preset}"), title)
                    .with_subtitle("Start this timer")
                    .with_icon("󰔟")
                    .with_search(format!("preset timer {preset}"))
                    .with_section(SEC_PRESETS)
                    .with_meta("keys", format_keys(&[("↵", "start")])),
            );
        }
        items
    }

    fn stopwatch_items(&self) -> Vec<ModuleItem> {
        let sw = clock::stopwatch();
        let elapsed = sw.elapsed();
        let running = sw.running();
        let (badge, style, sub) = if running {
            (
                "Running",
                BadgeStyle::Active,
                "Space pause · l lap · d reset",
            )
        } else if elapsed.is_zero() {
            ("Stopped", BadgeStyle::Normal, "Space start")
        } else {
            ("Paused", BadgeStyle::Normal, "Space resume · d reset")
        };
        // Whole seconds while running: the view redraws once a second.
        let mut items =
            vec![
                ModuleItem::new("stopwatch", clock::format_stopwatch(elapsed, !running))
                    .with_subtitle(sub)
                    .with_icon(ICON_STOPWATCH)
                    .with_badge(badge, style)
                    .with_search("stopwatch chrono elapsed")
                    .with_section(SEC_STOPWATCH)
                    .with_meta("tone", if running { "active" } else { "muted" })
                    .with_meta(
                        "keys",
                        format_keys(&[("Space", "start/pause"), ("l", "lap"), ("d", "reset")]),
                    ),
            ];

        let splits = sw.lap_splits();
        let fastest = splits.iter().min().copied();
        let slowest = splits.iter().max().copied();
        // Newest lap first
        for (i, split) in splits.iter().enumerate().rev() {
            let n = i + 1;
            let mut item =
                ModuleItem::new(format!("lap:{n}"), clock::format_stopwatch(*split, true))
                    .with_subtitle(format!(
                        "Lap {n} · total {}",
                        clock::format_stopwatch(sw.laps[i], true)
                    ))
                    .with_icon("󰈻")
                    .with_search(format!("lap {n}"))
                    .with_section(SEC_STOPWATCH)
                    .with_meta("keys", format_keys(&[("↵", "copy"), ("Space", "pause")]));
            if splits.len() > 1 {
                if Some(*split) == fastest {
                    item = item.with_badge("Fastest", BadgeStyle::Accent);
                } else if Some(*split) == slowest {
                    item = item.with_badge("Slowest", BadgeStyle::Normal);
                }
            }
            items.push(item);
        }
        items
    }

    fn timer_action(&self, id: u64, action: ItemAction) -> ModuleOutcome {
        let name = clock::timers()
            .into_iter()
            .find(|t| t.id == id)
            .map(|t| t.name())
            .unwrap_or_else(|| "Timer".to_string());
        match action {
            ItemAction::Select | ItemAction::Toggle => match clock::toggle_timer(id) {
                Some(TimerState::Running) => {
                    ModuleOutcome::Refresh(Some(format!("{name} running")))
                }
                Some(TimerState::Paused) => ModuleOutcome::Refresh(Some(format!("{name} paused"))),
                Some(TimerState::Done) | None => ModuleOutcome::Refresh(None),
            },
            ItemAction::Increment => {
                clock::adjust_timer(id, 60);
                ModuleOutcome::Refresh(Some(format!("{name}: +1 min")))
            }
            ItemAction::Decrement => {
                if clock::adjust_timer(id, -60) {
                    ModuleOutcome::Refresh(Some(format!("{name}: −1 min")))
                } else {
                    ModuleOutcome::Stay(None)
                }
            }
            ItemAction::Delete => {
                clock::remove_timer(id);
                ModuleOutcome::Refresh(Some(format!("Removed {name}")))
            }
            _ => ModuleOutcome::Refresh(None),
        }
    }

    fn stopwatch_toggle(&self) -> ModuleOutcome {
        let msg = if clock::stopwatch_toggle() {
            "Stopwatch running"
        } else {
            "Stopwatch paused"
        };
        ModuleOutcome::Refresh(Some(msg.to_string()))
    }

    fn stopwatch_lap(&self) -> ModuleOutcome {
        match clock::stopwatch_lap() {
            Some(n) => ModuleOutcome::Refresh(Some(format!("Lap {n}"))),
            None => ModuleOutcome::Stay(Some("Start the stopwatch first".to_string())),
        }
    }

    fn stopwatch_reset(&self) -> ModuleOutcome {
        clock::stopwatch_reset();
        ModuleOutcome::Refresh(Some("Stopwatch reset".to_string()))
    }
}

impl CommandModule for ClockModule {
    fn id(&self) -> &str {
        "clock"
    }

    fn name(&self) -> &str {
        "Clock & Timers"
    }

    fn description(&self) -> &str {
        "Time, countdown timers & stopwatch"
    }

    fn icon(&self) -> &str {
        "󰥔"
    }

    fn key(&self) -> char {
        'k'
    }

    fn aliases(&self) -> Vec<&str> {
        vec!["timer", "timers", "stopwatch", "sw", "time"]
    }

    fn hints(&self) -> Vec<(&'static str, &'static str)> {
        vec![
            ("t", "new timer"),
            ("s", "stopwatch"),
            ("Space", "start/pause"),
            ("l/h", "+/− 1 min · lap"),
            ("d", "remove · reset"),
            ("Enter", "select · copy"),
            ("Esc", "back"),
        ]
    }

    fn on_open(&self) {
        // Rings from while the overlay was closed were already announced by a notification.
        clock::take_notices();
    }

    /// Redraws every second (the clock ticks) and whenever a timer changes or rings.
    fn live_generation(&self) -> Option<u64> {
        let secs = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or(Duration::ZERO)
            .as_secs();
        Some(secs.wrapping_mul(1 << 20).wrapping_add(clock::generation()))
    }

    fn take_notice(&self) -> Option<(String, bool)> {
        clock::take_notices().pop().map(|m| (m, false))
    }

    fn items(&self, ctx: &ModuleContext<'_>) -> Vec<ModuleItem> {
        clock::set_config(&ctx.config.clock);
        let mut items = self.clock_items(ctx);
        items.extend(self.timer_items(ctx));
        items.extend(self.stopwatch_items());
        *HEADER.lock().unwrap_or_else(|e| e.into_inner()) = self.header(ctx);
        items
    }

    fn header_items(&self) -> Vec<ModuleItem> {
        HEADER
            .lock()
            .map(|h| h.clone())
            .unwrap_or_else(|e| e.into_inner().clone())
    }

    fn activate(
        &self,
        item: Option<&ModuleItem>,
        action: ItemAction,
        ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        clock::set_config(&ctx.config.clock);
        if action == ItemAction::Refresh {
            return ModuleOutcome::Refresh(None);
        }
        let Some(item) = item else {
            return ModuleOutcome::Stay(None);
        };
        if let Some(key) = item
            .id
            .strip_prefix("__chip:")
            .and_then(|k| k.chars().next())
        {
            return self.trigger_shortcut(key, ctx);
        }
        if let Some(id) = timer_id(item) {
            return self.timer_action(id, action);
        }
        if let Some(spec) = item.id.strip_prefix("preset:") {
            return match action {
                ItemAction::Select | ItemAction::Toggle => start_timer(spec),
                _ => ModuleOutcome::Stay(None),
            };
        }
        let is_lap = item.id.starts_with("lap:");
        match (item.id.as_str(), action) {
            ("now", ItemAction::Select) => {
                copy(Local::now().format("%Y-%m-%d %H:%M:%S").to_string(), "time")
            }
            ("utc", ItemAction::Select) => copy(
                Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string(),
                "UTC time",
            ),
            ("unix", ItemAction::Select) => copy(Utc::now().timestamp().to_string(), "Unix time"),
            ("new_timer", ItemAction::Select | ItemAction::Toggle) => ModuleOutcome::Prompt {
                prompt: "Timer (5m, 1h30m, 10:00 …) and an optional name".to_string(),
                secret: false,
                context_id: "new_timer".to_string(),
            },
            ("clear_done", ItemAction::Select | ItemAction::Delete) => {
                let n = clock::clear_done();
                ModuleOutcome::Refresh(Some(format!("Cleared {n} finished timer(s)")))
            }
            ("stopwatch", ItemAction::Select | ItemAction::Toggle) => self.stopwatch_toggle(),
            ("stopwatch", ItemAction::Increment) => self.stopwatch_lap(),
            (_, ItemAction::Delete) if is_lap || item.id == "stopwatch" => self.stopwatch_reset(),
            (_, ItemAction::Select) if is_lap => copy(item.title.clone(), "lap"),
            (_, ItemAction::Toggle) if is_lap => self.stopwatch_toggle(),
            (_, ItemAction::Increment) if is_lap => self.stopwatch_lap(),
            _ => ModuleOutcome::Stay(None),
        }
    }

    fn submit_prompt(
        &self,
        context_id: &str,
        input: &str,
        ctx: &mut ModuleContext<'_>,
    ) -> ModuleOutcome {
        clock::set_config(&ctx.config.clock);
        match context_id {
            "new_timer" if input.trim().is_empty() => {
                ModuleOutcome::Stay(Some("Cancelled".to_string()))
            }
            "new_timer" => start_timer(input),
            _ => ModuleOutcome::Stay(None),
        }
    }

    /// `:timer 25m focus`, `:timer clear`, `:sw [start|stop|toggle|lap|reset]`.
    fn run_command(&self, args: &str, ctx: &mut ModuleContext<'_>) -> ModuleOutcome {
        clock::set_config(&ctx.config.clock);
        let (verb, rest) = args.trim().split_once(' ').unwrap_or((args.trim(), ""));
        let rest = rest.trim();
        match verb {
            "timer" => match rest.to_lowercase().as_str() {
                "clear" => {
                    let n = clock::clear_done();
                    ModuleOutcome::Refresh(Some(format!("Cleared {n} finished timer(s)")))
                }
                _ => start_timer(rest),
            },
            "stopwatch" => match rest.to_lowercase().as_str() {
                "" | "toggle" => self.stopwatch_toggle(),
                "start" | "resume" | "go" => {
                    clock::stopwatch_set_running(true);
                    ModuleOutcome::Refresh(Some("Stopwatch running".to_string()))
                }
                "stop" | "pause" => {
                    clock::stopwatch_set_running(false);
                    ModuleOutcome::Refresh(Some("Stopwatch paused".to_string()))
                }
                "lap" | "split" => self.stopwatch_lap(),
                "reset" | "clear" => self.stopwatch_reset(),
                other => ModuleOutcome::Error(format!(
                    "Unknown stopwatch action `{other}` (start, stop, toggle, lap, reset)"
                )),
            },
            _ => ModuleOutcome::Error(format!("Unknown command: {args}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, RuntimeState};

    #[test]
    fn header_shows_the_live_clock_and_quick_action_chips() {
        let config = Config::default();
        let mut state = RuntimeState::default();
        let ctx = ModuleContext {
            config: &config,
            state: &mut state,
        };
        let header = ClockModule.header(&ctx);

        let hero = &header[0];
        assert_eq!(hero.meta.get("role").map(String::as_str), Some("hero"));
        let facts = hero.meta.get("facts").cloned().unwrap_or_default();
        assert!(facts.contains("Timers\t"), "{facts}");
        assert!(facts.contains("Stopwatch\t"), "{facts}");
        assert!(facts.contains("Zone\t"), "{facts}");
        assert!(facts.contains("Status\t"), "{facts}");

        let keys: Vec<&str> = header
            .iter()
            .filter_map(|i| i.meta.get("key"))
            .map(String::as_str)
            .collect();
        for key in ["t", "s", "R"] {
            assert!(keys.contains(&key), "missing chip {key}: {keys:?}");
        }
        // No chip may shadow a Vim navigation key.
        for key in &keys {
            assert!(
                !["j", "k", "h", "l", "g", "G", "m", "q", "/", ":"].contains(key),
                "chip {key} shadows a Vim key"
            );
        }
    }
}
