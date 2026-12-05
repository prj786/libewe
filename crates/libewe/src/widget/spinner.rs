//! Spinner (`design/system/components/Spinner`): something is happening and
//! its length is unknown — waits from 300 ms to a few seconds. Longer or
//! measurable work is a Progress bar.
//!
//! ```ignore
//! use ewe::widget::{spinner, IconSize, SpinnerTone};
//! row![spinner(), body("Connecting to home network…")]     // a label whenever there is room
//! spinner().size(IconSize::Sm).tone(SpinnerTone::Neutral)  // in a secondary or ghost button
//! spinner().size(IconSize::Sm).tone(SpinnerTone::OnAccent) // in a primary button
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
use crate::icon::IconSize;
use crate::motion::{self, WhenReduced};
use crate::theme::{Theme, color};

/// The diameter: an icon size, `sm` (14) … `2xl` (32) as the Spinner card
/// lists them — `sm` inside sm and md buttons and next to captions, `md` (the
/// default) next to body text, `lg` in panels and cards, `xl` in the empty
/// states of small panels, `2xl` for full-panel loading. `xs` draws as `sm`;
/// `3xl` and `4xl` as `2xl`.
fn diameter(size: IconSize) -> f32 {
    match size {
        IconSize::Xs => IconSize::Sm,
        IconSize::Xxxl | IconSize::Huge => IconSize::Xxl,
        s => s,
    }
    .px()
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
    size: IconSize,
    tone: SpinnerTone,
}

/// An accent spinner at `icon-md`.
pub fn spinner() -> Spinner {
    Spinner::default()
}

impl Spinner {
    /// `sm` … `2xl` (see the Spinner card); `md` by default.
    pub fn size(mut self, size: IconSize) -> Self {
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
        let side = diameter(sp.size);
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
