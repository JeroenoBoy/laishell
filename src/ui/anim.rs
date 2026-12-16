//! Overlay open / close and view-switch animations.
//!
//! The overlay's pieces (backdrop, top bar, content column, statusline, list) each sit in a
//! [`Motion`], which draws them moved / scaled / faded without restyling or relaying out
//! anything, so the animations stay smooth on a full-screen surface.

use super::motion::{Ease, Motion, Pose};
use crate::config::{AnimationSpeed, OpenAnimation, SwitchAnimation};

/// Base durations (ms) at [`AnimationSpeed::Normal`].
const OPEN_MS: f64 = 380.0;
const CLOSE_MS: f64 = 190.0;
const SWITCH_MS: f64 = 280.0;

/// Which way a view switch goes: deeper into a page / to a later tab, or back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Forward,
    Back,
}

/// The animated pieces of the overlay.
pub struct Stage {
    /// The dimmed backdrop colour behind everything.
    pub scrim: Motion,
    pub topbar: Motion,
    /// The centred content column (tabs, list, now-playing cards).
    pub body: Motion,
    pub footer: Motion,
    /// The list inside the column, for tab switches.
    pub content: Motion,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Scrim,
    Topbar,
    Body,
    Footer,
}

/// One piece's entrance: where it starts, and when / how long it moves (as fractions of the
/// total duration).
struct Step {
    part: Part,
    from: Pose,
    delay: f64,
    length: f64,
    ease: Ease,
}

fn step(part: Part, from: Pose) -> Step {
    Step {
        part,
        from,
        delay: 0.0,
        length: 1.0,
        ease: Ease::Out,
    }
}

impl Step {
    fn delay(mut self, delay: f64) -> Self {
        self.delay = delay;
        self
    }
    fn length(mut self, length: f64) -> Self {
        self.length = length;
        self
    }
    fn ease(mut self, ease: Ease) -> Self {
        self.ease = ease;
        self
    }
}

const H: Pose = Pose::HIDDEN;

fn open_steps(style: OpenAnimation) -> Vec<Step> {
    use Part::*;
    match style {
        OpenAnimation::None => Vec::new(),
        OpenAnimation::Fade => vec![
            step(Scrim, H).length(0.8),
            step(Topbar, H).length(0.8),
            step(Body, H).length(0.8),
            step(Footer, H).length(0.8),
        ],
        OpenAnimation::Rise => vec![
            step(Scrim, H).length(0.55),
            step(Topbar, H.dy(-18.0)).length(0.8),
            step(Body, H.dy(46.0).scale(0.985)).delay(0.1).length(0.9),
            step(Footer, H.dy(18.0)).delay(0.22).length(0.78),
        ],
        OpenAnimation::Zoom => vec![
            step(Scrim, H).length(0.5),
            step(Topbar, H.dy(-10.0)).delay(0.08).length(0.8),
            step(Body, H.scale(0.9)),
            step(Footer, H.dy(10.0)).delay(0.16).length(0.8),
        ],
        OpenAnimation::Drop => vec![
            step(Scrim, H).length(0.45),
            step(Topbar, H).length(0.6),
            step(Body, H.dy(-90.0).scale(0.97)).ease(Ease::Back),
            step(Footer, H).delay(0.25).length(0.6),
        ],
        OpenAnimation::Focus => vec![
            step(Scrim, H).length(0.6),
            step(Topbar, H.blur(6.0)).length(0.8),
            step(Body, H.blur(14.0).scale(1.07)),
            step(Footer, H.blur(6.0)).delay(0.12).length(0.8),
        ],
    }
}

fn switch_from(style: SwitchAnimation, dir: Direction) -> Option<Pose> {
    let fwd = dir == Direction::Forward;
    let sign = if fwd { 1.0 } else { -1.0 };
    Some(match style {
        SwitchAnimation::None => return None,
        SwitchAnimation::Fade => H,
        SwitchAnimation::Slide => H.dx(64.0 * sign),
        SwitchAnimation::Lift => H.dy(28.0 * sign).scale(0.985),
        SwitchAnimation::Zoom => H.scale(if fwd { 0.94 } else { 1.06 }),
        SwitchAnimation::Blur => H.blur(8.0),
    })
}

fn ms(base: f64, speed: AnimationSpeed) -> f64 {
    (base * speed.factor()).round()
}

impl Stage {
    fn motion(&self, part: Part) -> &Motion {
        match part {
            Part::Scrim => &self.scrim,
            Part::Topbar => &self.topbar,
            Part::Body => &self.body,
            Part::Footer => &self.footer,
        }
    }

    /// Everything at rest, no animation running.
    pub fn rest(&self) {
        for m in [
            &self.scrim,
            &self.topbar,
            &self.body,
            &self.footer,
            &self.content,
        ] {
            m.set_pose(Pose::REST);
        }
    }

    /// Plays the opening. With `resume` (reopened while closing) every piece turns around
    /// from where it is instead of jumping back to its start.
    pub fn open(&self, style: OpenAnimation, speed: AnimationSpeed, resume: bool) {
        let steps = open_steps(style);
        if steps.is_empty() {
            self.rest();
            return;
        }
        self.content.set_pose(Pose::REST);
        let total = ms(OPEN_MS, speed);
        for part in [Part::Scrim, Part::Topbar, Part::Body, Part::Footer] {
            let m = self.motion(part);
            match steps.iter().find(|s| s.part == part) {
                Some(s) if resume => m.animate_to(Pose::REST, total * s.length, 0.0, Ease::Out),
                Some(s) => m.animate_in(s.from, total * s.length, total * s.delay, s.ease),
                None => m.set_pose(Pose::REST),
            }
        }
    }

    /// Plays the opening backwards, all at once and quicker.
    pub fn close(&self, style: OpenAnimation, speed: AnimationSpeed) {
        let total = ms(CLOSE_MS, speed);
        self.content.set_pose(Pose::REST);
        for s in open_steps(style) {
            let length = if s.part == Part::Scrim { 1.0 } else { 0.9 };
            self.motion(s.part)
                .animate_to(s.from, total * length, 0.0, Ease::In);
        }
    }

    /// Plays a view switch: on the whole column (`whole`) or only on the list (a tab change).
    pub fn switch(
        &self,
        style: SwitchAnimation,
        speed: AnimationSpeed,
        dir: Direction,
        whole: bool,
    ) {
        let Some(from) = switch_from(style, dir) else {
            return;
        };
        let (m, other) = if whole {
            (&self.body, &self.content)
        } else {
            (&self.content, &self.body)
        };
        // A switch overrides whatever the column was doing (e.g. the tail of the opening).
        other.set_pose(Pose::REST);
        m.animate_in(from, ms(SWITCH_MS, speed), 0.0, Ease::Out);
    }
}

/// How long the close animation runs (ms), so the window can be hidden right after it.
pub fn close_duration_ms(style: OpenAnimation, speed: AnimationSpeed) -> u32 {
    if open_steps(style).is_empty() {
        0
    } else {
        ms(CLOSE_MS, speed) as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_means_nothing_to_play() {
        assert!(open_steps(OpenAnimation::None).is_empty());
        assert_eq!(
            close_duration_ms(OpenAnimation::None, AnimationSpeed::Normal),
            0
        );
        assert!(switch_from(SwitchAnimation::None, Direction::Forward).is_none());
    }

    #[test]
    fn every_open_style_fades_the_backdrop() {
        for style in OpenAnimation::ALL {
            let steps = open_steps(style);
            if style != OpenAnimation::None {
                assert!(steps.iter().any(|s| s.part == Part::Scrim));
                assert!(steps.iter().all(|s| s.delay + s.length <= 1.0 + 1e-9));
            }
        }
    }

    #[test]
    fn going_back_mirrors_going_forward() {
        let f = switch_from(SwitchAnimation::Slide, Direction::Forward).unwrap();
        let b = switch_from(SwitchAnimation::Slide, Direction::Back).unwrap();
        assert_eq!(f.dx, -b.dx);
    }

    #[test]
    fn speed_scales_close_time() {
        let fast = close_duration_ms(OpenAnimation::Zoom, AnimationSpeed::Fast);
        let slow = close_duration_ms(OpenAnimation::Zoom, AnimationSpeed::Relaxed);
        assert!(fast > 0 && fast < slow);
    }
}
