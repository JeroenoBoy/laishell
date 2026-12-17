//! Animated theme switches.
//!
//! The new stylesheet is loaded once, with every rule's own `transition` replaced by one shared
//! colour transition, so GTK interpolates the old colours to the new ones itself, frame by frame,
//! without re-parsing anything. Once that has finished the plain stylesheet is loaded back so
//! hover/focus transitions return to normal (same values, so nothing visibly changes).

use crate::config::{Config, ThemePalette};
use crate::theme::{self, NamedTheme};
use gtk4::glib;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

const DURATION_MS: u64 = 450;

/// Appended while a switch animates; longhands only, as GTK ignores some shorthands here.
const SWITCH_TRANSITION: &str = "\n* {\n    transition-property: color, background-color, \
background-image, border-top-color, border-right-color, border-bottom-color, \
border-left-color, outline-color, box-shadow;\n    transition-duration: 450ms;\n    \
transition-timing-function: ease-in-out;\n}\n";

pub struct ThemeFader {
    css: gtk4::CssProvider,
    /// Palette last loaded.
    shown: RefCell<Option<ThemePalette>>,
    /// Plain stylesheet to restore once the running switch finishes; `Some` while animating.
    pending: RefCell<Option<String>>,
    /// Bumped per switch; a superseded switch skips its clean-up reload.
    generation: Cell<u64>,
}

impl ThemeFader {
    pub fn new(css: gtk4::CssProvider) -> Rc<Self> {
        Rc::new(Self {
            css,
            shown: RefCell::new(None),
            pending: RefCell::new(None),
            generation: Cell::new(0),
        })
    }

    /// Loads `theme` at once. Like [`fade_to`](Self::fade_to), this is where a theme becomes
    /// active, so its colours are also sent to Hyprland here.
    pub fn set(&self, config: &Config, theme: &NamedTheme) {
        crate::system::hyprconf::sync_theme(config, theme);
        self.generation.set(self.generation.get() + 1);
        *self.pending.borrow_mut() = None;
        self.css
            .load_from_string(&theme::generate_css(config, theme));
        *self.shown.borrow_mut() = Some(theme.palette.clone());
    }

    /// Transitions from the colours on screen to `theme`. Loads it at once when nothing is
    /// loaded yet or the colours are unchanged.
    pub fn fade_to(self: &Rc<Self>, config: &Config, theme: NamedTheme) {
        if !crate::system::power::animations_enabled() {
            self.set(config, &theme);
            return;
        }
        crate::system::hyprconf::sync_theme(config, &theme);
        let css = theme::generate_css(config, &theme);
        let changed = self
            .shown
            .borrow()
            .as_ref()
            .is_some_and(|p| *p != theme.palette);
        if !changed {
            if self.pending.borrow().is_some() {
                // Same colours mid-switch (the colour file fires several events per write):
                // reloading now would cut the transition short. Restore this at its end instead.
                *self.pending.borrow_mut() = Some(css);
            } else {
                self.set(config, &theme);
            }
            return;
        }

        self.generation.set(self.generation.get() + 1);
        let generation = self.generation.get();
        self.css.load_from_string(&with_switch_transition(&css));
        *self.shown.borrow_mut() = Some(theme.palette.clone());
        *self.pending.borrow_mut() = Some(css);

        let this = Rc::clone(self);
        glib::timeout_add_local_once(Duration::from_millis(DURATION_MS + 150), move || {
            if this.generation.get() != generation {
                return;
            }
            if let Some(css) = this.pending.borrow_mut().take() {
                this.css.load_from_string(&css);
            }
        });
    }
}

/// Drops every `transition` declaration (they would out-rank the universal rule) and adds the
/// shared switch transition.
fn with_switch_transition(css: &str) -> String {
    let mut out = String::with_capacity(css.len() + SWITCH_TRANSITION.len());
    for line in css.lines() {
        if !line.trim_start().starts_with("transition") {
            out.push_str(line);
            out.push('\n');
        }
    }
    out.push_str(SWITCH_TRANSITION);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swaps_rule_transitions_for_the_shared_one() {
        let css = ".a {\n    color: red;\n    transition: color 120ms ease;\n}\n";
        let out = with_switch_transition(css);
        assert!(out.contains("color: red;"));
        assert!(!out.contains("120ms"));
        assert!(out.contains("transition-duration: 450ms"));
    }
}
