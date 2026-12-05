//! Progress ring (`design/system/components/ProgressRing`): progress in a
//! small square — a download on an icon, a battery level, a timer.
//!
//! ```ignore
//! use ewe::theme::Tone;
//! use ewe::widget::{progress_ring, IconSize};
//! progress_ring(62.0)                                         // 48px, "62%"
//! progress_ring(62.0).size(IconSize::Huge).caption("downloaded") // 96px
//! progress_ring(62.0).size(IconSize::Xl).icon("download")    // 24px: icon only
//! progress_ring(100.0).tone(Tone::Success).icon("check")
//! progress_ring(0.0).indeterminate()
//! ```
//!
//! A `surface-hover` track and a round-ended fill from the top, clockwise; the
//! value in Geist Mono 500 in the middle, or an icon in `text-secondary`.

use std::f32::consts::{FRAC_PI_2, TAU};

use iced::widget::canvas::{LineCap, Path, Stroke, path::Arc};
use iced::widget::{column, container, stack, text};
use iced::{Alignment, Pixels, Radians};

use crate::icon::{IconSize, icon};
use crate::motion::{self, WhenReduced};
use crate::theme::{self, Text as TextClass, Theme, Tone, color};
use crate::widget::progress::clamp_percent;
use crate::widget::spinner::draw_spin;
use crate::{Element, font};

/// The four rings of the card, picked by an icon size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ring {
    /// 24px, 2px stroke — an icon only.
    Xs,
    /// 32px, 3px stroke — a number without unit.
    Sm,
    /// 48px, 4px stroke — a percentage. The default.
    Md,
    /// 96px, 6px stroke — a percentage and a caption word.
    Lg,
}

impl Ring {
    /// `xl` (24) and smaller → 24px, `2xl` → 32px, `3xl` → 48px, `4xl` → 96px.
    fn of(size: IconSize) -> Ring {
        match size {
            IconSize::Xs | IconSize::Sm | IconSize::Md | IconSize::Lg | IconSize::Xl => Ring::Xs,
            IconSize::Xxl => Ring::Sm,
            IconSize::Xxxl => Ring::Md,
            IconSize::Huge => Ring::Lg,
        }
    }

    /// (side, stroke) under the active tokens.
    fn metrics(self) -> (f32, f32) {
        let t = theme::tokens();
        let s = &t.size;
        let b2 = t.shape.border_2;
        match self {
            Ring::Xs => (s.control_sm, b2),
            Ring::Sm => (s.control_lg, b2 + t.shape.border_1),
            Ring::Md => (s.control_2xl, 2.0 * b2),
            Ring::Lg => (2.0 * s.control_2xl, 3.0 * b2),
        }
    }
}

/// A progress ring. Build with [`progress_ring`].
#[derive(Debug, Clone, PartialEq)]
pub struct ProgressRing<'a> {
    value: f32,
    size: IconSize,
    tone: Tone,
    label: Option<String>,
    caption: Option<String>,
    icon: Option<&'a str>,
    indeterminate: bool,
}

/// A ring at `value` percent (0–100), accent.
pub fn progress_ring<'a>(value: f32) -> ProgressRing<'a> {
    ProgressRing {
        value: clamp_percent(value),
        size: IconSize::Xxxl,
        tone: Tone::Accent,
        label: None,
        caption: None,
        icon: None,
        indeterminate: false,
    }
}

impl<'a> ProgressRing<'a> {
    /// The ring card's four sizes as icon sizes: `xl` 24px (an icon only),
    /// `2xl` 32px (a number), `3xl` 48px (a percentage; the default) and
    /// `4xl`, which the ring draws at 96px (a percentage and a caption).
    pub fn size(mut self, size: IconSize) -> Self {
        self.size = size;
        self
    }
    /// `success` when done (with a `check`), `warning` / `danger` for levels
    /// that need attention.
    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }
    /// The text in the middle instead of the percentage.
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.label = Some(l.into());
        self
    }
    /// A word under the value (96px ring).
    pub fn caption(mut self, c: impl Into<String>) -> Self {
        self.caption = Some(c.into());
        self
    }
    /// An icon in the middle instead of text.
    pub fn icon(mut self, name: &'a str) -> Self {
        self.icon = Some(name);
        self
    }
    /// Unknown length: a turning arc (Spinner timing).
    pub fn indeterminate(mut self) -> Self {
        self.indeterminate = true;
        self
    }

    /// The default text in the middle for this size: "62%", "62", or none.
    pub fn default_label(&self) -> Option<String> {
        let v = self.value.round() as i32;
        match Ring::of(self.size) {
            Ring::Xs => None,
            Ring::Sm => Some(v.to_string()),
            Ring::Md | Ring::Lg => Some(format!("{v}%")),
        }
    }
}

fn tone_color(c: &ewe_tokens::Colors, tone: Tone) -> ewe_tokens::Rgba {
    match tone {
        Tone::Accent => c.accent,
        Tone::Neutral => c.text_secondary,
        t => t.strong(c),
    }
}

impl<'a, Message: 'a> From<ProgressRing<'a>> for Element<'a, Message> {
    fn from(r: ProgressRing<'a>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let (side, stroke) = Ring::of(r.size).metrics();
        let tone = r.tone;
        let value = r.value / 100.0;
        let ring: Element<'a, Message> = if r.indeterminate {
            motion::looping(motion::loop_period(motion::SPIN, WhenReduced::Slower), move |frame, th: &Theme, phase| {
                let c = th.colors();
                draw_spin(frame, stroke, color(c.surface_hover), color(tone_color(c, tone)), LineCap::Round, phase);
            })
            .square(side)
            .into()
        } else {
            motion::still(move |frame, th: &Theme, _| {
                let c = th.colors();
                let center = frame.center();
                let radius = (side - stroke) / 2.0;
                frame.stroke(
                    &Path::circle(center, radius),
                    Stroke::default().with_width(stroke).with_color(color(c.surface_hover)),
                );
                if value > 0.0 {
                    let fill = color(tone_color(c, tone));
                    let path = if value >= 1.0 {
                        Path::circle(center, radius)
                    } else {
                        Path::new(|b| {
                            b.arc(Arc {
                                center,
                                radius,
                                start_angle: Radians(-FRAC_PI_2),
                                end_angle: Radians(-FRAC_PI_2 + value * TAU),
                            })
                        })
                    };
                    frame.stroke(
                        &path,
                        Stroke { line_cap: LineCap::Round, ..Stroke::default().with_width(stroke).with_color(fill) },
                    );
                }
            })
            .square(side)
            .into()
        };
        let middle: Option<Element<'a, Message>> = if let Some(name) = r.icon {
            let class = if tone == Tone::Success { TextClass::Tone(Tone::Success) } else { TextClass::Secondary };
            // 40 % of the ring
            Some(icon(name).px(side * 0.4).class(class).into())
        } else if let Some(l) = r.label.clone().or_else(|| if r.indeterminate { None } else { r.default_label() }) {
            let value = text(l)
                .size(s.font_s)
                .line_height(Pixels(s.line_s))
                .font(font::mono(iced::font::Weight::Medium))
                .wrapping(text::Wrapping::None)
                .class(TextClass::Primary);
            match r.caption {
                Some(c) => Some(
                    column![
                        value,
                        text(c)
                            .size(s.font_xs)
                            .line_height(Pixels(s.line_xs))
                            .font(font::SANS)
                            .wrapping(text::Wrapping::None)
                            .class(TextClass::Muted)
                    ]
                    .align_x(Alignment::Center)
                    .into(),
                ),
                None => Some(value.into()),
            }
        } else {
            None
        };
        match middle {
            Some(m) => stack![ring, container(m).center(side)].into(),
            None => ring,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rings_clamp_and_label_by_size() {
        assert_eq!(progress_ring(140.0).value, 100.0);
        assert_eq!(progress_ring(-3.0).value, 0.0);
        assert_eq!(progress_ring(61.6).default_label().as_deref(), Some("62%"));
        assert_eq!(progress_ring(61.6).size(IconSize::Xxl).default_label().as_deref(), Some("62"));
        assert_eq!(progress_ring(61.6).size(IconSize::Xl).default_label(), None);
    }
}
