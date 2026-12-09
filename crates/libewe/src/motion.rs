//! Motion: the design system's motion table, a tween, loops, and the canvas
//! widget that animates itself.
//!
//! ewe's rule: motion confirms, it never decorates — nothing bounces or
//! overshoots. Transition durations come from the tokens (`durFast` 150,
//! `durBase` 200, `durSlow` 250 ms, divided by the animation speed, zero under
//! Reduce motion) through [`Speed`]; easing is [`Easing`] (OutCubic,
//! InOutCubic), never a curve with overshoot.
//!
//! There are two ways to animate, and a component picks the cheaper one:
//!
//! 1. **Self-driven canvas** ([`looping`], [`tweened`], [`timeline`],
//!    [`still`]): an
//!    [`Animated`] widget asks iced for the next frame itself, and only while
//!    it is moving and inside the visible viewport. The app needs no
//!    subscription and gets no message per frame — iced redraws the window
//!    without rebuilding the view. The Spinner, the indeterminate Progress
//!    bar, the Skeleton shimmer and the Accordion chevron work this way.
//!
//!    ```text
//!    // a loop: `phase` runs 0 → 1 once per period, then wraps
//!    motion::looping(motion::loop_period(motion::SPIN, motion::WhenReduced::Slower), |frame, theme, phase| {
//!        /* draw with canvas::Path + theme.colors() */
//!    })
//!    // a tween: `value` eases toward `target` whenever the view changes it
//!    motion::tweened(if open { 1.0 } else { 0.0 }, motion::Speed::Base, |frame, theme, value| { … })
//!    // a timeline: `value` runs 0 → 1 from `start` to `end` on the clock (a timer line)
//!    motion::timeline(start, start + Duration::from_secs(8), |frame, theme, value| { … })
//!    ```
//!
//! 2. **App state** ([`Tween`] + [`frames`]): when the *layout* must change
//!    over time (a panel sliding open), keep a `Tween` in the app state, call
//!    [`Tween::go`] when the target changes, read [`Tween::value`] in `view`,
//!    and subscribe to [`frames`] only while [`Tween::is_animating`]:
//!
//!    ```ignore
//!    fn subscription(&self) -> Subscription<Msg> {
//!        motion::frames(self.panel.is_animating(self.now)).map(Msg::Frame)
//!    }
//!    // update: Msg::Frame(now) => self.now = now,
//!    //         Msg::Open        => self.panel.go(1.0, self.now),
//!    ```
//!
//! Loops that show work is happening (a spinner) keep their pace when the
//! animation speed changes — they are not transitions — but slow down three
//! times under Reduce motion (or with animations off) instead of stopping, as
//! the Spinner and Progress bar cards ask. Decorative loops (the skeleton
//! shimmer) stop instead: see [`WhenReduced`].

#![warn(missing_docs)]

use iced::advanced::graphics::geometry::Renderer as _;
use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer::{self, Renderer as _};
use iced::advanced::widget::{Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell, mouse};
use iced::widget::canvas;
use iced::{Event, Length, Rectangle, Size, Subscription, Vector, window};

pub use ewe_tokens::Easing;
pub use iced::time::{Duration, Instant};

use crate::Element;
use crate::theme::{self, Theme};

// ---------------------------------------------------------------------------
// The motion table
// ---------------------------------------------------------------------------

/// The three transition speeds of the motion table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Speed {
    /// `durFast` (150 ms, OutCubic): hover, press, focus, colour changes, closing.
    Fast,
    /// `durBase` (200 ms, OutCubic): opening panels, moving things. The default.
    #[default]
    Base,
    /// `durSlow` (250 ms, InOutCubic): large surfaces, workspace switches.
    Slow,
    /// A movement at `durBase` (a chevron turning, a slide): zero under Reduce
    /// motion, where it becomes a cut.
    Move,
}

impl Speed {
    /// The duration under the active tokens, as `ewe-theme` wrote it (the
    /// animation speed is already in it; under Reduce motion `Base` and `Slow`
    /// equal `Fast`). For a movement use `t.motion.travel(..)`, which is zero
    /// under Reduce motion.
    pub fn duration(self) -> Duration {
        let t = theme::tokens();
        match self {
            Speed::Fast => t.motion.fast(),
            Speed::Base => t.motion.base(),
            Speed::Slow => t.motion.slow(),
            Speed::Move => t.motion.travel(t.motion.base()),
        }
    }

    /// The easing curve under the active tokens.
    pub fn easing(self) -> Easing {
        let t = theme::tokens();
        match self {
            Speed::Fast => t.motion.ease_fast,
            Speed::Base | Speed::Move => t.motion.ease_base,
            Speed::Slow => t.motion.ease_slow,
        }
    }
}

// ---------------------------------------------------------------------------
// Tween
// ---------------------------------------------------------------------------

/// A number easing from one value to another over a duration. Pure maths on
/// [`Instant`]s: it never ticks by itself.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tween {
    from: f32,
    to: f32,
    start: Option<Instant>,
    duration: Duration,
    easing: Easing,
}

impl Tween {
    /// A tween at rest on `value`, with the `Base` timing.
    pub fn new(value: f32) -> Tween {
        Tween::with_speed(value, Speed::Base)
    }

    /// A tween at rest on `value`, timed by one row of the motion table.
    pub fn with_speed(value: f32, speed: Speed) -> Tween {
        Tween { from: value, to: value, start: None, duration: speed.duration(), easing: speed.easing() }
    }

    /// Any timing (tests, or a component whose card states its own).
    pub fn timing(mut self, duration: Duration, easing: Easing) -> Tween {
        self.duration = duration;
        self.easing = easing;
        self
    }

    /// Re-read the timing from the tokens (Reduce motion may have changed).
    pub fn retime(&mut self, speed: Speed) {
        self.duration = speed.duration();
        self.easing = speed.easing();
    }

    /// Head for `to`, starting from wherever the tween is at `now` — a change
    /// of mind mid-way continues smoothly. Same target: nothing happens.
    pub fn go(&mut self, to: f32, now: Instant) {
        if to == self.to {
            return;
        }
        self.from = self.value(now);
        self.to = to;
        self.start = if self.duration.is_zero() { None } else { Some(now) };
    }

    /// Jump to `value` with no motion.
    pub fn snap(&mut self, value: f32) {
        self.from = value;
        self.to = value;
        self.start = None;
    }

    /// Where the tween is heading.
    pub fn target(&self) -> f32 {
        self.to
    }

    /// Linear progress through the current move, 0 → 1 (1 at rest).
    pub fn progress(&self, now: Instant) -> f32 {
        match self.start {
            None => 1.0,
            Some(_) if self.duration.is_zero() => 1.0,
            Some(start) => {
                let t = now.saturating_duration_since(start).as_secs_f32() / self.duration.as_secs_f32();
                t.clamp(0.0, 1.0)
            }
        }
    }

    /// The eased value at `now`.
    pub fn value(&self, now: Instant) -> f32 {
        let p = self.easing.apply(self.progress(now));
        self.from + (self.to - self.from) * p
    }

    /// Still moving at `now`.
    pub fn is_animating(&self, now: Instant) -> bool {
        self.start.is_some() && self.progress(now) < 1.0
    }
}

// ---------------------------------------------------------------------------
// Loops
// ---------------------------------------------------------------------------

/// One turn of the Spinner (`ewe-spin`, the Spinner card: 800 ms, linear).
pub const SPIN: Duration = Duration::from_millis(800);
/// One sweep of the indeterminate Progress bar (`ewe-indeterminate`: 1400 ms).
pub const INDETERMINATE: Duration = Duration::from_millis(1400);
/// One turn of a working glyph in the bar — updates installing, ewe Sync
/// syncing, the network connecting (the shell's `RotationAnimation`: 1400 ms).
pub const TURN: Duration = Duration::from_millis(1400);
/// One pass of the Skeleton shimmer (`ewe-shimmer`: 1.6 s).
pub const SHIMMER: Duration = Duration::from_millis(1600);
/// How much slower a working-loop runs under Reduce motion ("three times slower
/// instead of stopping": 2400 ms spin, 4200 ms indeterminate).
pub const REDUCED_SLOWDOWN: u32 = 3;

/// What a loop does under Reduce motion (or with animations off).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhenReduced {
    /// Keep moving, [`REDUCED_SLOWDOWN`] times slower — state that must stay visible.
    Slower,
    /// Stand still — decoration (the skeleton shimmer).
    Still,
}

/// The period a loop runs at under the active tokens; `None` = stand still.
pub fn loop_period(normal: Duration, reduced: WhenReduced) -> Option<Duration> {
    let t = theme::tokens();
    period_for(normal, reduced, t.motion.reduce_motion || t.motion.speed <= 0.0)
}

fn period_for(normal: Duration, reduced: WhenReduced, reduce: bool) -> Option<Duration> {
    match (reduce, reduced) {
        (false, _) => Some(normal),
        (true, WhenReduced::Slower) => Some(normal * REDUCED_SLOWDOWN),
        (true, WhenReduced::Still) => None,
    }
}

/// Where a loop of `period` is after `elapsed`, 0 → 1, wrapping.
pub fn phase(elapsed: Duration, period: Duration) -> f32 {
    if period.is_zero() {
        return 0.0;
    }
    (elapsed.as_secs_f64() / period.as_secs_f64()).fract() as f32
}

// ---------------------------------------------------------------------------
// The app-state clock
// ---------------------------------------------------------------------------

/// The window's frame clock while `animating`, nothing otherwise — so an idle
/// app wakes for no one. Map it to a message that stores the `Instant`.
pub fn frames(animating: bool) -> Subscription<Instant> {
    if animating { window::frames() } else { Subscription::none() }
}

// ---------------------------------------------------------------------------
// The self-driven canvas
// ---------------------------------------------------------------------------

type DrawFn<'a> = Box<dyn Fn(&mut canvas::Frame, &Theme, f32) + 'a>;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Drive {
    /// `phase` 0 → 1 per period (None = a still drawing at `start_phase`).
    Loop { period: Option<Duration>, start_phase: f32 },
    /// `value` eases toward `target` whenever the view changes it.
    Tween { target: f32, speed: Speed },
    /// `value` runs linearly 0 → 1 from `start` to `end` on the wall clock.
    Timeline { start: Instant, end: Instant },
}

/// A canvas that animates itself. Build with [`looping`], [`tweened`] or [`still`].
///
/// The draw closure gets a frame the size of the widget, the theme (read
/// colours from it, so a scheme switch repaints) and one number: the loop's
/// phase or the tween's value.
pub struct Animated<'a> {
    width: Length,
    height: Length,
    drive: Drive,
    draw: DrawFn<'a>,
}

/// A loop: `draw` gets the phase (0 → 1) once per `period`. `None` draws a
/// still frame at the start phase (pass [`loop_period`] so Reduce motion is honoured).
pub fn looping<'a>(period: Option<Duration>, draw: impl Fn(&mut canvas::Frame, &Theme, f32) + 'a) -> Animated<'a> {
    Animated {
        width: Length::Shrink,
        height: Length::Shrink,
        drive: Drive::Loop { period, start_phase: 0.0 },
        draw: Box::new(draw),
    }
}

/// A tween: `draw` gets a value that eases toward `target` (at `speed`) each
/// time the view hands the widget a new target. The first frame starts on it.
pub fn tweened<'a>(target: f32, speed: Speed, draw: impl Fn(&mut canvas::Frame, &Theme, f32) + 'a) -> Animated<'a> {
    Animated {
        width: Length::Shrink,
        height: Length::Shrink,
        drive: Drive::Tween { target, speed },
        draw: Box::new(draw),
    }
}

/// A timeline: `draw` gets a value that runs linearly from 0 at `start` to 1
/// at `end` on the clock — a countdown or a timer line that needs no message
/// per frame. It asks for frames only while visible and before `end`. Not a
/// transition: Reduce motion does not change it (the timer runs regardless).
pub fn timeline<'a>(start: Instant, end: Instant, draw: impl Fn(&mut canvas::Frame, &Theme, f32) + 'a) -> Animated<'a> {
    Animated {
        width: Length::Shrink,
        height: Length::Shrink,
        drive: Drive::Timeline { start, end },
        draw: Box::new(draw),
    }
}

/// Where a timeline from `start` to `end` is at `now`, 0 → 1.
pub fn timeline_value(start: Instant, end: Instant, now: Instant) -> f32 {
    let total = end.saturating_duration_since(start);
    if total.is_zero() {
        return if now >= end { 1.0 } else { 0.0 };
    }
    (now.saturating_duration_since(start).as_secs_f32() / total.as_secs_f32()).clamp(0.0, 1.0)
}

/// A canvas drawing that never moves (`draw` gets 0).
pub fn still<'a>(draw: impl Fn(&mut canvas::Frame, &Theme, f32) + 'a) -> Animated<'a> {
    looping(None, draw)
}

/// A canvas drawing that never moves, at `value` (a paused timer line).
pub fn still_at<'a>(value: f32, draw: impl Fn(&mut canvas::Frame, &Theme, f32) + 'a) -> Animated<'a> {
    Animated {
        width: Length::Shrink,
        height: Length::Shrink,
        drive: Drive::Loop { period: None, start_phase: 0.0 },
        draw: Box::new(move |frame, theme, _| draw(frame, theme, value)),
    }
}

impl<'a> Animated<'a> {
    /// The canvas width. Defaults to `Shrink`.
    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }
    /// The canvas height. Defaults to `Shrink`.
    pub fn height(mut self, height: impl Into<Length>) -> Self {
        self.height = height.into();
        self
    }
    /// A square of `side` pixels.
    pub fn square(self, side: f32) -> Self {
        self.width(side).height(side)
    }
    /// Where a loop starts (and what a still loop shows), 0 → 1.
    pub fn start_phase(mut self, p: f32) -> Self {
        if let Drive::Loop { start_phase, .. } = &mut self.drive {
            *start_phase = p.rem_euclid(1.0);
        }
        self
    }

    fn value(&self, state: &State) -> f32 {
        match self.drive {
            Drive::Loop { period, start_phase } => match (period, state.start, state.now) {
                (Some(period), Some(start), Some(now)) => {
                    (phase(now.saturating_duration_since(start), period) + start_phase).fract()
                }
                _ => start_phase,
            },
            Drive::Tween { target, .. } => match (state.tween, state.now) {
                (Some(tween), Some(now)) => tween.value(now),
                _ => target,
            },
            // before the first frame, the clock itself
            Drive::Timeline { start, end } => timeline_value(start, end, state.now.unwrap_or_else(Instant::now)),
        }
    }
}

#[derive(Default)]
struct State {
    start: Option<Instant>,
    now: Option<Instant>,
    tween: Option<Tween>,
}

impl<'a, Message> Widget<Message, Theme, iced::Renderer> for Animated<'a> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn size(&self) -> Size<Length> {
        Size { width: self.width, height: self.height }
    }

    fn layout(&mut self, _tree: &mut Tree, _renderer: &iced::Renderer, limits: &layout::Limits) -> layout::Node {
        layout::atomic(limits, self.width, self.height)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &iced::Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let Event::Window(window::Event::RedrawRequested(now)) = event else {
            return;
        };
        let now = *now;
        let state = tree.state.downcast_mut::<State>();
        state.now = Some(now);
        let visible = layout.bounds().intersects(viewport);
        match self.drive {
            Drive::Loop { period: Some(_), .. } => {
                state.start.get_or_insert(now);
                if visible {
                    shell.request_redraw();
                }
            }
            Drive::Loop { period: None, .. } => {}
            Drive::Tween { target, speed } => {
                let tween = state.tween.get_or_insert_with(|| Tween::with_speed(target, speed));
                if tween.target() != target {
                    tween.retime(speed);
                    tween.go(target, now);
                }
                if tween.is_animating(now) && visible {
                    shell.request_redraw();
                }
            }
            Drive::Timeline { end, .. } => {
                if now < end && visible {
                    shell.request_redraw();
                }
            }
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        if bounds.width < 1.0 || bounds.height < 1.0 {
            return;
        }
        let value = self.value(tree.state.downcast_ref::<State>());
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        (self.draw)(&mut frame, theme, value);
        let geometry = frame.into_geometry();
        renderer.with_translation(Vector::new(bounds.x, bounds.y), |renderer| {
            renderer.draw_geometry(geometry);
        });
    }
}

impl<'a, Message: 'a> From<Animated<'a>> for Element<'a, Message> {
    fn from(a: Animated<'a>) -> Self {
        Element::new(a)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tween(from: f32, ms: u64, easing: Easing) -> Tween {
        Tween::new(from).timing(Duration::from_millis(ms), easing)
    }

    #[test]
    fn a_tween_runs_from_its_value_to_its_target() {
        let t0 = Instant::now();
        let mut t = tween(0.0, 200, Easing::Linear);
        assert!(!t.is_animating(t0));
        t.go(10.0, t0);
        assert_eq!(t.value(t0), 0.0);
        assert!((t.value(t0 + Duration::from_millis(100)) - 5.0).abs() < 1e-4);
        assert_eq!(t.value(t0 + Duration::from_millis(200)), 10.0);
        assert_eq!(t.value(t0 + Duration::from_secs(5)), 10.0);
        assert!(t.is_animating(t0 + Duration::from_millis(199)));
        assert!(!t.is_animating(t0 + Duration::from_millis(200)));
        assert_eq!(t.target(), 10.0);
    }

    #[test]
    fn easing_shapes_the_middle_but_never_overshoots() {
        let t0 = Instant::now();
        let mut t = tween(0.0, 100, Easing::OutCubic);
        t.go(1.0, t0);
        // OutCubic at half time: 1 - 0.5^3
        assert!((t.value(t0 + Duration::from_millis(50)) - 0.875).abs() < 1e-4);
        for ms in 0..=120 {
            let v = t.value(t0 + Duration::from_millis(ms));
            assert!((0.0..=1.0).contains(&v), "{v} at {ms} ms");
        }
        let mut t = tween(0.0, 100, Easing::InOutCubic);
        t.go(1.0, t0);
        assert!((t.value(t0 + Duration::from_millis(50)) - 0.5).abs() < 1e-4);
    }

    #[test]
    fn changing_course_mid_way_continues_from_where_it_is() {
        let t0 = Instant::now();
        let mut t = tween(0.0, 100, Easing::Linear);
        t.go(1.0, t0);
        let mid = t0 + Duration::from_millis(50);
        t.go(0.0, mid);
        assert!((t.value(mid) - 0.5).abs() < 1e-4, "no jump when the target changes");
        assert!((t.value(mid + Duration::from_millis(50)) - 0.25).abs() < 1e-4);
        assert_eq!(t.value(mid + Duration::from_millis(100)), 0.0);
    }

    #[test]
    fn zero_duration_means_no_motion() {
        // what Reduce motion hands out
        let t0 = Instant::now();
        let mut t = tween(3.0, 0, Easing::OutCubic);
        t.go(7.0, t0);
        assert_eq!(t.value(t0), 7.0);
        assert!(!t.is_animating(t0));
        t.snap(1.0);
        assert_eq!(t.value(t0), 1.0);
    }

    #[test]
    fn loops_wrap_and_slow_down_under_reduce_motion() {
        assert_eq!(phase(Duration::ZERO, SPIN), 0.0);
        assert!((phase(Duration::from_millis(200), SPIN) - 0.25).abs() < 1e-6);
        assert!((phase(Duration::from_millis(1000), SPIN) - 0.25).abs() < 1e-6);
        assert_eq!(phase(Duration::from_millis(5), Duration::ZERO), 0.0);
        assert_eq!(period_for(SPIN, WhenReduced::Slower, false), Some(SPIN));
        assert_eq!(period_for(SPIN, WhenReduced::Slower, true), Some(Duration::from_millis(2400)));
        assert_eq!(period_for(INDETERMINATE, WhenReduced::Slower, true), Some(Duration::from_millis(4200)));
        assert_eq!(period_for(SHIMMER, WhenReduced::Still, true), None);
    }

    #[test]
    fn a_timeline_runs_on_the_clock() {
        let t0 = Instant::now();
        let end = t0 + Duration::from_secs(8);
        assert_eq!(timeline_value(t0, end, t0), 0.0);
        assert!((timeline_value(t0, end, t0 + Duration::from_secs(2)) - 0.25).abs() < 1e-6);
        assert_eq!(timeline_value(t0, end, t0 + Duration::from_secs(9)), 1.0);
        assert_eq!(timeline_value(t0, t0, t0), 1.0, "an empty timeline has ended");
        // a start in the past (a timer resumed after a pause) is fine
        assert!((timeline_value(t0, end, t0 + Duration::from_secs(4)) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn the_motion_table_comes_from_the_tokens() {
        let dark = ewe_tokens::Tokens::ewe_dark();
        assert_eq!(dark.motion.fast(), Duration::from_millis(150));
        assert_eq!(dark.motion.base(), Duration::from_millis(200));
        assert_eq!(dark.motion.slow(), Duration::from_millis(250));
        assert_eq!(dark.motion.ease_slow, Easing::InOutCubic);
    }
}
