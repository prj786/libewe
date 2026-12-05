//! Progress bar (`design/system/components/ProgressBar`): how far a task has
//! gone when its length is known — a download, an install — and levels that
//! change (battery, disk). The indeterminate form covers "started, length not
//! known yet"; switch to a value as soon as there is one.
//!
//! ```ignore
//! use ewe::widget::{progress, ProgressTone};
//! progress(62.0).label("Downloading linux-zen").value_text("62%").hint("84.2 MB of 136 MB · 12 s left")
//! progress(100.0).tone(ProgressTone::Success).label("Update complete").value_text("100%")
//! progress(48.0).tone(ProgressTone::Danger).label("Installation failed").hint("Disk is full. Free up 2.1 GB and try again.")
//! progress(72.0).size(ControlSize::Lg).label("Battery").value_text("72%")
//! progress::indeterminate().label("Preparing…")          // no percentage
//! ```
//!
//! Progress never moves backwards: if a task restarts, reset the bar and say so
//! in the hint. Values are 0–100.

use iced::widget::canvas::{Fill, Path};
use iced::widget::{Column, progress_bar, row, space, text};
use iced::{Alignment, Length, Pixels, Point, Size};

use crate::motion::{self, Easing, WhenReduced};
use crate::theme::{self, Progress as ProgressClass, Text as TextClass, Theme, color};
use crate::typography::{Type, apply};
use crate::widget::size::ControlSize;
use crate::{Element, font};

/// Clamp a percentage to 0–100 (NaN reads as 0).
pub fn clamp_percent(value: f32) -> f32 {
    if value.is_nan() { 0.0 } else { value.clamp(0.0, 100.0) }
}

/// The fill colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ProgressTone {
    /// `accent`: tasks in progress. The default.
    #[default]
    Accent,
    /// `success`: a finished task (keep it briefly, then remove the bar).
    Success,
    /// `danger`: a failed task — always with a hint that says what to do.
    Danger,
    /// `text-secondary`: levels that are not a task (disk, memory).
    Neutral,
}

impl ProgressTone {
    fn class(self) -> ProgressClass {
        match self {
            ProgressTone::Accent => ProgressClass::Accent,
            ProgressTone::Success => ProgressClass::Success,
            ProgressTone::Danger => ProgressClass::Danger,
            ProgressTone::Neutral => ProgressClass::Neutral,
        }
    }
}

/// A progress bar. Build with [`progress`] or [`indeterminate`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ProgressBar {
    value: Option<f32>,
    label: Option<String>,
    value_text: Option<String>,
    hint: Option<String>,
    tone: ProgressTone,
    size: ControlSize,
    width: Option<Length>,
}

/// A determinate bar at `value` percent (clamped to 0–100).
pub fn progress(value: f32) -> ProgressBar {
    ProgressBar { value: Some(clamp_percent(value)), ..ProgressBar::default() }
}

/// An indeterminate bar: a 40 % fill sweeping across every 1.4 s (4.2 s under
/// Reduce motion).
pub fn indeterminate() -> ProgressBar {
    ProgressBar::default()
}

impl ProgressBar {
    /// What is happening (12px, 500, `text-primary`) — also its accessible name.
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.label = Some(l.into());
        self
    }
    /// The value at the right ("62%", "12.4 GB"), Geist Mono so it doesn't jitter.
    pub fn value_text(mut self, v: impl Into<String>) -> Self {
        self.value_text = Some(v.into());
        self
    }
    /// Remaining time, size, or what went wrong (caption, `text-muted`).
    pub fn hint(mut self, h: impl Into<String>) -> Self {
        self.hint = Some(h.into());
        self
    }
    pub fn tone(mut self, tone: ProgressTone) -> Self {
        self.tone = tone;
        self
    }
    /// md: the 4px track (downloads, installs, list rows; the default). lg:
    /// the 8px track (levels — battery, disk — and the installer).
    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = size;
        self
    }
    pub fn width(mut self, w: impl Into<Length>) -> Self {
        self.width = Some(w.into());
        self
    }
}

/// Where the indeterminate fill is at `phase`: (left, right) as fractions of
/// the track, before clipping. It runs from -40 % to 100 % (`ewe-indeterminate`).
pub fn sweep(phase: f32, easing: Easing) -> (f32, f32) {
    let left = -0.4 + 1.4 * easing.apply(phase);
    (left, left + 0.4)
}

fn track<'a, Message: 'a>(value: Option<f32>, tone: ProgressTone, girth: f32) -> Element<'a, Message> {
    match value {
        Some(v) => progress_bar(0.0..=100.0, v).length(Length::Fill).girth(girth).class(tone.class()).into(),
        None => motion::looping(
            motion::loop_period(motion::INDETERMINATE, WhenReduced::Slower),
            move |frame, th: &Theme, phase| {
                let c = th.colors();
                let (w, h) = (frame.width(), frame.height());
                let full = Path::rounded_rectangle(Point::ORIGIN, Size::new(w, h), (h / 2.0).into());
                frame.fill(&full, Fill::from(color(c.surface_hover)));
                // the CSS animates with ease-in-out; InOutCubic is the motion table's
                let (l, r) = sweep(phase, Easing::InOutCubic);
                let (x0, x1) = ((l * w).max(0.0), (r * w).min(w));
                if x1 - x0 >= 0.5 {
                    let fill = match tone {
                        ProgressTone::Accent => c.accent,
                        ProgressTone::Success => c.success,
                        ProgressTone::Danger => c.danger,
                        ProgressTone::Neutral => c.text_secondary,
                    };
                    let r = (h / 2.0).min((x1 - x0) / 2.0);
                    frame.fill(
                        &Path::rounded_rectangle(Point::new(x0, 0.0), Size::new(x1 - x0, h), r.into()),
                        Fill::from(color(fill)),
                    );
                }
            },
        )
        // the first frame (and a headless shot) shows the fill mid-track
        .start_phase(0.5)
        .width(Length::Fill)
        .height(girth)
        .into(),
    }
}

impl<'a, Message: 'a> From<ProgressBar> for Element<'a, Message> {
    fn from(p: ProgressBar) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let girth = if p.size.md_or_lg() == ControlSize::Lg { s.space_s } else { s.space_xs };
        let mut col = Column::new().spacing(s.space_xs).width(p.width.unwrap_or(Length::Fill));
        if p.label.is_some() || p.value_text.is_some() {
            let mut head = row![].spacing(s.space_s).align_y(Alignment::End);
            head = head.push(match p.label {
                Some(l) => Element::from(apply(text(l), Type::Label).class(TextClass::Primary).width(Length::Fill)),
                None => space().width(Length::Fill).into(),
            });
            // no percentage on an indeterminate bar
            if let (Some(v), Some(_)) = (p.value_text, p.value) {
                head = head.push(
                    text(v)
                        .size(s.font_s)
                        .line_height(Pixels(s.line_s))
                        .font(font::mono(iced::font::Weight::Medium))
                        .wrapping(text::Wrapping::None)
                        .class(TextClass::Secondary),
                );
            }
            col = col.push(head);
        }
        col = col.push(track(p.value, p.tone, girth));
        if let Some(h) = p.hint {
            col = col.push(apply(text(h), Type::Caption).class(TextClass::Muted));
        }
        col.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_clamp_to_percent() {
        assert_eq!(clamp_percent(-5.0), 0.0);
        assert_eq!(clamp_percent(42.5), 42.5);
        assert_eq!(clamp_percent(140.0), 100.0);
        assert_eq!(clamp_percent(f32::NAN), 0.0);
        assert_eq!(progress(250.0).value, Some(100.0));
        assert_eq!(indeterminate().value, None);
    }

    #[test]
    fn the_sweep_crosses_the_track() {
        let (l, r) = sweep(0.0, Easing::Linear);
        assert!((l + 0.4).abs() < 1e-6 && r.abs() < 1e-6, "starts just off the left edge");
        let (l, r) = sweep(1.0, Easing::Linear);
        assert!((l - 1.0).abs() < 1e-6 && (r - 1.4).abs() < 1e-6, "ends just off the right edge");
        let (l, r) = sweep(0.5, Easing::InOutCubic);
        assert!((l - 0.3).abs() < 1e-6 && (r - 0.7).abs() < 1e-6, "mid-way it is centred");
    }
}
