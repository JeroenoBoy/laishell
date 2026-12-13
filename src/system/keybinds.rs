//! Global hotkeys for shortcuts (`keybinds.shortcuts[].global`), registered with Hyprland at
//! runtime: `hl.bind(...)` through `hyprctl eval` on a Lua config, `hyprctl keyword bindd` on a
//! classic one. Every bind runs `laishell exec "<command>"` and carries a `laishell:`
//! description, so our binds can be told apart from the user's own.

use crate::config::ShortcutConfig;
use crate::system::docker::shell_quote;
use crate::system::hyprland::{lua_str, lua_then_legacy};
use crate::system::run_cmd;
use std::sync::Mutex;

const DESCRIPTION_PREFIX: &str = "laishell: ";

/// Hotkeys bound by the last [`apply`], so changed or removed shortcuts can be unbound.
static APPLIED: Mutex<Vec<Applied>> = Mutex::new(Vec::new());

#[derive(Debug, Clone, PartialEq)]
struct Applied {
    combo: Combo,
    shortcut: ShortcutConfig,
}

/// A parsed hotkey: modifiers in canonical order plus the key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Combo {
    pub mods: Vec<&'static str>,
    pub key: String,
}

const MOD_ORDER: [&str; 4] = ["SUPER", "CTRL", "ALT", "SHIFT"];

impl Combo {
    /// Parses `"super+shift+v"`, `"SUPER SHIFT, V"`, `"Super + Return"`…
    pub fn parse(raw: &str) -> Result<Self, String> {
        let parts: Vec<&str> = raw
            .split(|c: char| c == '+' || c == ',' || c.is_whitespace())
            .filter(|p| !p.is_empty())
            .collect();
        let Some((key, mods)) = parts.split_last() else {
            return Err("Empty hotkey".to_string());
        };
        let mut out = Vec::new();
        for m in mods {
            let canonical = match m.to_uppercase().as_str() {
                "SUPER" | "WIN" | "META" | "MOD4" | "LOGO" | "CMD" | "$MAINMOD" | "MAINMOD" => {
                    "SUPER"
                }
                "CTRL" | "CONTROL" => "CTRL",
                "ALT" | "MOD1" => "ALT",
                "SHIFT" => "SHIFT",
                other => return Err(format!("Unknown modifier `{other}`")),
            };
            if !out.contains(&canonical) {
                out.push(canonical);
            }
        }
        out.sort_by_key(|m| MOD_ORDER.iter().position(|o| o == m));
        if MOD_ORDER.iter().any(|m| m.eq_ignore_ascii_case(key)) {
            return Err("The hotkey needs a key after the modifiers".to_string());
        }
        let key = if key.chars().count() == 1 {
            key.to_uppercase()
        } else {
            (*key).to_string()
        };
        Ok(Self { mods: out, key })
    }

    /// `SUPER + SHIFT + V` (the Lua config format, also used for display).
    pub fn display(&self) -> String {
        let mut parts: Vec<String> = self.mods.iter().map(|m| (*m).to_string()).collect();
        parts.push(self.key.clone());
        parts.join(" + ")
    }

    /// Hyprland's modifier bitmask (as `hyprctl binds -j` reports it).
    fn modmask(&self) -> u64 {
        self.mods
            .iter()
            .map(|m| match *m {
                "SHIFT" => 1,
                "CTRL" => 4,
                "ALT" => 8,
                "SUPER" => 64,
                _ => 0,
            })
            .sum()
    }

    fn legacy_mods(&self) -> String {
        self.mods.join(" ")
    }
}

/// A bind Hyprland reports.
#[derive(Debug, Clone, serde::Deserialize)]
struct BoundKey {
    #[serde(default)]
    modmask: u64,
    #[serde(default)]
    key: String,
    #[serde(default)]
    description: String,
}

fn current_binds() -> Vec<BoundKey> {
    run_cmd("hyprctl", &["binds", "-j"])
        .ok()
        .and_then(|out| serde_json::from_str(&out).ok())
        .unwrap_or_default()
}

fn same_combo(b: &BoundKey, c: &Combo) -> bool {
    b.modmask == c.modmask() && b.key.eq_ignore_ascii_case(&c.key)
}

/// Other binds (from hyprland.conf / .lua) already on this combo, by description or key.
pub fn conflicts(combo: &Combo) -> Vec<String> {
    current_binds()
        .into_iter()
        .filter(|b| same_combo(b, combo) && !b.description.starts_with(DESCRIPTION_PREFIX))
        .map(|b| {
            if b.description.is_empty() {
                combo.display()
            } else {
                b.description
            }
        })
        .collect()
}

fn laishell_exe() -> String {
    std::env::current_exe()
        .ok()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| "laishell".to_string())
}

fn bind(combo: &Combo, shortcut: &ShortcutConfig) -> Result<(), String> {
    let cmd = format!(
        "{} exec {}",
        shell_quote(&laishell_exe()),
        shell_quote(shortcut.command.trim())
    );
    let description = format!("{DESCRIPTION_PREFIX}{}", shortcut.label());
    let lua = format!(
        "hl.bind({}, hl.dsp.exec_cmd({}), {{ description = {}, dont_inhibit = true }})",
        lua_str(&combo.display()),
        lua_str(&cmd),
        lua_str(&description)
    );
    let legacy = format!(
        "{},{},{},exec,{}",
        combo.legacy_mods(),
        combo.key,
        description.replace(',', " "),
        cmd
    );
    lua_then_legacy(&["eval", &lua], &["keyword", "binddp", &legacy])
}

fn unbind(combo: &Combo) -> Result<(), String> {
    let lua = format!("hl.unbind({})", lua_str(&combo.display()));
    let legacy = format!("{},{}", combo.legacy_mods(), combo.key);
    lua_then_legacy(&["eval", &lua], &["keyword", "unbind", &legacy])
}

/// Makes Hyprland's laishell binds match `shortcuts`: removed or changed hotkeys are unbound,
/// missing ones bound. Safe to call again after a Hyprland config reload. Returns the problems
/// (unparsable hotkeys, failed binds) for logging.
pub fn apply(shortcuts: &[ShortcutConfig]) -> Vec<String> {
    let mut errors = Vec::new();
    let wanted: Vec<Applied> = shortcuts
        .iter()
        .filter(|s| !s.global.trim().is_empty() && !s.command.trim().is_empty())
        .filter_map(|s| match Combo::parse(&s.global) {
            Ok(combo) => Some(Applied {
                combo,
                shortcut: s.clone(),
            }),
            Err(e) => {
                errors.push(format!("hotkey `{}`: {e}", s.global));
                None
            }
        })
        .collect();
    // Held throughout, so two applies (startup and a reload) never interleave.
    let Ok(mut applied) = APPLIED.lock() else {
        return errors;
    };
    let previous = applied.clone();
    if wanted.is_empty() && previous.is_empty() {
        return errors;
    }

    let bound = current_binds();
    let ours = |c: &Combo| {
        bound
            .iter()
            .any(|b| same_combo(b, c) && b.description.starts_with(DESCRIPTION_PREFIX))
    };
    let foreign = |c: &Combo| {
        bound
            .iter()
            .any(|b| same_combo(b, c) && !b.description.starts_with(DESCRIPTION_PREFIX))
    };

    // `hl.unbind` drops every bind on a combo, so a combo the user also bound themselves is
    // never unbound (our old bind there goes away at their next config reload).
    for old in &previous {
        let kept = wanted.iter().any(|w| w == old);
        if !kept && ours(&old.combo) && !foreign(&old.combo) {
            if let Err(e) = unbind(&old.combo) {
                errors.push(format!("unbind {}: {e}", old.combo.display()));
            }
        }
    }
    for w in &wanted {
        // Unchanged and still bound (Hyprland keeps runtime binds until its config reloads).
        if previous.contains(w) && ours(&w.combo) {
            continue;
        }
        if let Err(e) = bind(&w.combo, &w.shortcut) {
            errors.push(format!("bind {}: {e}", w.combo.display()));
        }
    }
    *applied = wanted;
    errors
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hotkeys_in_any_spelling() {
        let c = Combo::parse("shift+super+v").unwrap();
        assert_eq!(c.display(), "SUPER + SHIFT + V");
        assert_eq!(c.modmask(), 65);
        assert_eq!(c.legacy_mods(), "SUPER SHIFT");
        assert_eq!(
            Combo::parse("SUPER, Return").unwrap().display(),
            "SUPER + Return"
        );
        assert_eq!(Combo::parse("F12").unwrap().display(), "F12");
        assert!(Combo::parse("SUPER + HYPER + X").is_err());
        assert!(Combo::parse("SUPER + SHIFT").is_err());
        assert!(Combo::parse("  ").is_err());
    }
}
