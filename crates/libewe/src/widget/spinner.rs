//! Spinner (`design/system/components/Spinner`): something is happening and
//! its length is unknown — waits from 300 ms to a few seconds. Longer or
//! measurable work is a Progress bar.
//!
//! ```ignore
//! use ewe::widget::{spinner, SpinnerSize, SpinnerTone};
//! row![spinner(), body("Connecting to home network…")]      // a label whenever there is room
//! spinner().size(SpinnerSize::Sm).tone(SpinnerTone::Neutral)  // in a secondary or ghost button
//! spinner().size(SpinnerSize::Sm).tone(SpinnerTone::OnAccent) // in a primary button
//! ```
//!
//! A 2px circle in `border-subtle` with a quarter arc in the tone colour,
//! turning once every 800 ms at a steady speed — three times slower under
//! Reduce motion, never stopped, so the state stays visible. It draws itself
//! on a canvas and asks for frames only while it is on screen
//! ([`crate::motion`]); the app needs no subscription.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use iced::widget::canvas::{LineCap, Path, Stroke, path::Arc};
use iced::Radians;

use crate::Element;
use crate::motion::{self, WhenReduced};
use crate::theme::{self, Theme, color};

/// Spinner diameters: the icon sizes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SpinnerSize {
    /// `icon-sm` (14) — inside sm and md buttons, next to captions.
    Sm,
    /// `icon-md` (16) — next to body text, in list rows. The default.
    #[default]
    Md,
    /// `icon-lg` (20) — panels and cards.
    Lg,
    /// `icon-xl` (24) — empty states of small panels.
    Xl,
    /// `icon-2xl` (32) — full-panel loading.
    Xxl,
}

impl SpinnerSize {
    pub fn px(self) -> f32 {
        let t = theme::tokens();
        let s = &t.size;
        match self {
            SpinnerSize::Sm => s.icon_sm,
            SpinnerSize::Md => s.icon_md,
            SpinnerSize::Lg => s.icon_lg,
            SpinnerSize::Xl => s.icon_xl,
            SpinnerSize::Xxl => s.icon_2xl,
        }
    }
}

/// The arc's colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SpinnerTone {
    /// `accent`. The default.
    #[default]
    Accent,
    /// `text-secondary`: inside secondary and ghost buttons.
    Neutral,
    /// `on-accent` on a faint `on-accent` track: inside primary buttons.
    OnAccent,
}

/// A spinner. Build with [`spinner`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Spinner {
    size: SpinnerSize,
    tone: SpinnerTone,
}

/// An accent spinner at `icon-md`.
pub fn spinner() -> Spinner {
    Spinner::default()
}

impl Spinner {
    pub fn size(mut self, size: SpinnerSize) -> Self {
        self.size = size;
        self
    }
    pub fn tone(mut self, tone: SpinnerTone) -> Self {
        self.tone = tone;
        self
    }
}

/// Draw a quarter arc turned by `phase` (0 → 1 = one turn) over its track, in
/// a square frame. Shared with the indeterminate Progress ring.
pub(crate) fn draw_spin(
    frame: &mut iced::widget::canvas::Frame,
    stroke_width: f32,
    track: iced::Color,
    arc: iced::Color,
    cap: LineCap,
    phase: f32,
) {
    let center = frame.center();
    let radius = (frame.width().min(frame.height()) - stroke_width) / 2.0;
    frame.stroke(&Path::circle(center, radius), Stroke::default().with_width(stroke_width).with_color(track));
    // at rest the arc is the top quarter (the CSS `border-top`), -135° … -45°
    let start = -PI * 0.75 + phase * TAU;
    let arc_path = Path::new(|b| {
        b.arc(Arc { center, radius, start_angle: Radians(start), end_angle: Radians(start + FRAC_PI_2) });
    });
    frame.stroke(&arc_path, Stroke { line_cap: cap, ..Stroke::default().with_width(stroke_width).with_color(arc) });
}

impl<'a, Message: 'a> From<Spinner> for Element<'a, Message> {
    fn from(sp: Spinner) -> Self {
        let side = sp.size.px();
        let tone = sp.tone;
        motion::looping(motion::loop_period(motion::SPIN, WhenReduced::Slower), move |frame, th: &Theme, phase| {
            let c = th.colors();
            let (track, arc) = match tone {
                SpinnerTone::Accent => (c.border_subtle, c.accent),
                SpinnerTone::Neutral => (c.border_subtle, c.text_secondary),
                // on-accent at 20 % for the track (`color-mix … 20%, transparent`)
                SpinnerTone::OnAccent => (c.on_accent.with_alpha(c.on_accent.a * 0.2), c.on_accent),
            };
            draw_spin(frame, th.tokens().shape.border_2, color(track), color(arc), LineCap::Butt, phase);
        })
        .square(side)
        .into()
    }
}
