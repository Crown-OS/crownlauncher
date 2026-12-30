//! Opening and closing as two springs, stepped on the UI thread so the compositor's blur follows
//! the glass. `presence` fades the glass and its blur in quickly without overshooting, and
//! `settle` drops the contents into place with a little bounce. Retargeting keeps each
//! spring's velocity, so reversing mid-way swings back instead of jumping. The user's motion
//! policy decides how long both take; without motion they land with the next frame.
//!
//! The glass itself never moves: the compositor redraws the blur behind any glass whose shape
//! changes, which it cannot do at the display's rate. Its contents drop in instead, a paint-only
//! move inside it.

use std::time::Duration;

use crownui::prelude::{Cx, MotionPolicy, Runtime, Spring};
use motion::{Animation, Curve};

use super::state::Launcher;

/// How far above their place the window's contents start.
const ENTRY_DROP: f32 = 12.0;

/// Past this much revealed the window is at full strength, so the fade does not linger on the
/// spring's long tail.
const OPAQUE: f32 = 0.98;

/// How strongly the window is drawn at `reveal`.
pub fn opacity(reveal: f32) -> f32 {
    if reveal > OPAQUE {
        1.0
    } else {
        reveal.clamp(0.0, 1.0)
    }
}

/// The contents' offset from their place: negative above it, a touch below while bouncing.
pub fn drop_offset(runtime: &mut Runtime, launcher: Launcher) -> f32 {
    -ENTRY_DROP * (1.0 - launcher.settle.get(runtime))
}

#[derive(Debug, Clone, Copy)]
struct Springs {
    opening: Spring,
    closing: Spring,
}

impl Springs {
    fn presence() -> Self {
        Self {
            opening: Spring::new(0.14, 1.0),
            // Slower than the opening so the close no longer pops off the screen in a few
            // frames; still critically damped, so it never overshoots below zero.
            closing: Spring::new(0.22, 1.0),
        }
    }

    fn settle() -> Self {
        Self {
            opening: Spring::new(0.5, 0.66),
            closing: Spring::new(0.24, 1.0),
        }
    }

    fn toward(self, target: f32) -> Curve {
        Curve::Spring(if target > 0.0 {
            self.opening
        } else {
            self.closing
        })
    }
}

#[derive(Debug, Clone, Copy)]
struct Channel {
    animation: Animation<f32>,
    aim: Option<f32>,
    springs: Springs,
}

impl Channel {
    fn new(springs: Springs) -> Self {
        Self {
            animation: Animation::new(0.0, 0.0, 0.0, Duration::ZERO, springs.toward(0.0)),
            aim: None,
            springs,
        }
    }

    fn target(&self) -> f32 {
        self.aim.unwrap_or_else(|| self.animation.target())
    }

    fn aim(&mut self, target: f32) {
        if self.target() != target {
            self.aim = Some(target);
        }
    }

    /// The value at `now`, and whether it is still moving.
    fn step(&mut self, now: Duration, policy: MotionPolicy) -> (f32, bool) {
        let target = self.target();
        let written = self.springs.toward(target);
        let aimed = self.aim.take().is_some();
        match policy.resolve(written) {
            Some(curve) if aimed => {
                self.animation = self.animation.retarget(now, target, curve);
            }
            Some(_) => {}
            None => self.animation = Animation::new(target, target, 0.0, now, written),
        }
        let sample = self.animation.sample(now);
        (sample.value, !sample.finished)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Motion {
    presence: Channel,
    settle: Channel,
    scheduled: bool,
}

impl Default for Motion {
    fn default() -> Self {
        Self {
            presence: Channel::new(Springs::presence()),
            settle: Channel::new(Springs::settle()),
            scheduled: false,
        }
    }
}

/// Springs the launcher towards shown or hidden.
pub fn reveal(cx: &mut Cx, launcher: Launcher, shown: bool) {
    let target = if shown { 1.0 } else { 0.0 };
    let schedule = launcher.motion.update(cx, |motion| {
        motion.presence.aim(target);
        motion.settle.aim(target);
        !std::mem::replace(&mut motion.scheduled, true)
    });
    if schedule {
        cx.request_animation_frame(move |cx, now| frame(cx, launcher, now));
    }
}

fn frame(cx: &mut Cx, launcher: Launcher, now: Duration) {
    let policy = cx.motion_policy().get(cx);
    let ((presence, fading), (settle, settling)) = launcher.motion.update(cx, |motion| {
        motion.scheduled = false;
        (
            motion.presence.step(now, policy),
            motion.settle.step(now, policy),
        )
    });
    launcher.reveal.set(cx, presence);
    launcher.settle.set(cx, settle);
    if fading || settling {
        launcher.motion.update(cx, |motion| motion.scheduled = true);
        cx.request_animation_frame(move |cx, now| frame(cx, launcher, now));
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use crowntest::TestApp;
    use crownui::{
        kit::{Theme, provide_theme},
        prelude::component,
    };

    use super::*;
    use crate::ui::{Observers, overlay};

    const FRAME: Duration = Duration::from_millis(8);

    /// Every value `channel` passes through opening, and when it came to rest.
    fn open(springs: Springs) -> (Vec<f32>, Duration) {
        open_under(springs, MotionPolicy::Standard)
    }

    fn open_under(springs: Springs, policy: MotionPolicy) -> (Vec<f32>, Duration) {
        let mut channel = Channel::new(springs);
        channel.aim(1.0);
        let mut now = Duration::ZERO;
        let mut values = Vec::new();
        loop {
            let (value, moving) = channel.step(now, policy);
            values.push(value);
            if !moving {
                return (values, now);
            }
            now += FRAME;
        }
    }

    #[test]
    fn the_glass_fades_in_without_overshooting() {
        let (values, rest) = open(Springs::presence());
        assert!(values.iter().all(|value| (0.0..=1.0).contains(value)));
        assert!(rest < Duration::from_millis(500), "{rest:?}");
    }

    #[test]
    fn the_bar_bounces_a_little_past_its_place_and_settles() {
        let (values, rest) = open(Springs::settle());
        let peak = values.iter().copied().fold(0.0, f32::max);
        assert!((1.02..1.1).contains(&peak), "{peak}");
        assert!(rest < Duration::from_millis(1400), "{rest:?}");
    }

    /// Every value `channel` passes through closing from fully shown, and when.
    fn close(springs: Springs) -> Vec<(Duration, f32)> {
        let mut channel = Channel::new(springs);
        channel.aim(1.0);
        let mut now = Duration::ZERO;
        loop {
            let (_, moving) = channel.step(now, MotionPolicy::Standard);
            if !moving {
                break;
            }
            now += FRAME;
        }
        channel.aim(0.0);
        let start = now;
        let mut samples = Vec::new();
        loop {
            let (value, moving) = channel.step(now, MotionPolicy::Standard);
            samples.push((now - start, value));
            if !moving {
                return samples;
            }
            now += FRAME;
        }
    }

    #[test]
    fn the_glass_fades_out_smoothly_over_at_least_a_few_frames() {
        let samples = close(Springs::presence());
        let below_half = samples
            .iter()
            .find(|(_, value)| *value < 0.5)
            .map(|(at, _)| *at);
        assert!(
            below_half > Some(Duration::from_millis(60)),
            "reveal fell below 0.5 after {below_half:?}"
        );
        assert!(
            samples.iter().all(|(_, value)| *value >= 0.0),
            "the closing spring must not overshoot"
        );
    }

    #[test]
    fn reversing_mid_way_keeps_moving_smoothly() {
        let mut channel = Channel::new(Springs::settle());
        channel.aim(1.0);
        let (before, _) = channel.step(Duration::ZERO, MotionPolicy::Standard);
        let (opened, _) = channel.step(Duration::from_millis(120), MotionPolicy::Standard);
        channel.aim(0.0);
        let (reversed, _) = channel.step(Duration::from_millis(120), MotionPolicy::Standard);
        let (after, _) = channel.step(Duration::from_millis(128), MotionPolicy::Standard);
        assert!(before < opened);
        assert_eq!(opened, reversed);
        assert!((after - reversed).abs() < 0.1, "{reversed} -> {after}");
    }

    #[test]
    fn the_policy_decides_how_long_the_opening_takes() {
        let rest = |policy| open_under(Springs::presence(), policy).1;
        assert!(rest(MotionPolicy::Snappy) < rest(MotionPolicy::Standard));
        assert!(rest(MotionPolicy::Standard) < rest(MotionPolicy::Smooth));
        assert_eq!(
            open_under(Springs::settle(), MotionPolicy::None),
            (vec![1.0], Duration::ZERO)
        );
    }

    /// A launcher that follows nothing, and the handles to it.
    fn mounted() -> (TestApp, Launcher) {
        let handles = Rc::new(Cell::new(None));
        let mounted = Rc::clone(&handles);
        let view = component(move |cx| {
            let theme = provide_theme(cx, Theme::dark());
            let launcher = Launcher::new(cx, theme, Observers::default());
            mounted.set(Some(launcher));
            overlay(launcher)
        });
        let app = TestApp::new(view);
        match handles.get() {
            Some(launcher) => (app, launcher),
            None => panic!("the launcher was not mounted"),
        }
    }

    fn revealed(app: &mut TestApp, launcher: Launcher) -> (f32, f32) {
        let cx = app.ui().cx();
        (launcher.reveal.get(cx), launcher.settle.get(cx))
    }

    #[test]
    fn turning_motion_off_while_opening_lands_the_launcher_and_ends_the_frames() {
        let (mut app, launcher) = mounted();
        reveal(app.ui().cx(), launcher, true);
        app.advance_ms(40);
        let (presence, _) = revealed(&mut app, launcher);
        assert!(presence > 0.0 && presence < 1.0, "{presence}");

        app.set_motion_policy(MotionPolicy::None);
        app.advance_ms(16);
        assert_eq!(revealed(&mut app, launcher), (1.0, 1.0));
        assert!(!app.ui().wants_animation_frame());

        reveal(app.ui().cx(), launcher, false);
        app.advance_ms(16);
        assert_eq!(revealed(&mut app, launcher), (0.0, 0.0));
        assert!(!app.ui().wants_animation_frame());

        app.set_motion_policy(MotionPolicy::Standard);
        reveal(app.ui().cx(), launcher, true);
        app.advance_ms(16);
        assert!(
            revealed(&mut app, launcher).0 < 1.0,
            "motion did not come back"
        );
        app.settle();
        assert_eq!(revealed(&mut app, launcher), (1.0, 1.0));
    }
}
