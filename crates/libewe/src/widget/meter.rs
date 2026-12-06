//! Meter (`design/system/components/Meter`): how full something is — CPU,
//! memory, disk, battery, storage by category. Levels, not tasks (tasks are a
//! Progress bar).
//!
//! ```ignore
//! use ewe::widget::{meter, Thresholds};
//! meter("Memory", 71.0).icon("memory-stick").value_text("71%")          // warning above 70 %
//! meter("Battery", 8.0).thresholds(Thresholds::low(20.0, 10.0))           // critical *below* 10 %
//! meter("Battery", 72.0).segmented()                                      // ten segments (quick settings)
//! meter("Storage · 1 TB", 412.0).max(1000.0).value_text("412 GB used")
//!     .segment("Apps 220 GB", 220.0).segment("Documents 120 GB", 120.0)
//!     .segment("Pictures 72 GB", 72.0).free("Free 588 GB")               // a breakdown with a legend
//! ```

use iced::widget::{Column, Row, container, row, space, text};
use iced::{Alignment, Length, Pixels, border};

use crate::icon::icon;
use crate::theme::{self, Container, Text as TextClass};
use crate::typography::{Type, apply};
use crate::{Element, font};

/// Where a meter turns `warning` and `danger`, as values on its scale (0–max).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Thresholds {
    pub warning: f32,
    pub critical: f32,
    /// Low is bad (battery): warning *below* `warning`, critical below `critical`.
    pub low: bool,
}

impl Default for Thresholds {
    /// Warning above 70 %, critical above 90 % (of a 100 scale).
    fn default() -> Self {
        Thresholds { warning: 70.0, critical: 90.0, low: false }
    }
}

impl Thresholds {
    /// High is bad: warning above `warning`, critical above `critical`.
    pub fn high(warning: f32, critical: f32) -> Self {
        Thresholds { warning, critical, low: false }
    }
    /// Low is bad (battery): warning below `warning`, critical below `critical`.
    pub fn low(warning: f32, critical: f32) -> Self {
        Thresholds { warning, critical, low: true }
    }
    /// The level of `value`.
    pub fn level(&self, value: f32) -> Level {
        if self.low {
            if value < self.critical {
                Level::Critical
            } else if value < self.warning {
                Level::Warning
            } else {
                Level::Normal
            }
        } else if value > self.critical {
            Level::Critical
        } else if value > self.warning {
            Level::Warning
        } else {
            Level::Normal
        }
    }
}

/// How full is too full.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// `accent` fill, `text-primary` value.
    Normal,
    /// `warning` fill, `text-primary` value.
    Warning,
    /// `danger` fill and value.
    Critical,
}

/// A meter. Build with [`meter`].
#[derive(Debug, Clone, PartialEq)]
pub struct Meter<'a> {
    label: String,
    icon: Option<&'a str>,
    value: f32,
    max: f32,
    value_text: Option<String>,
    thresholds: Thresholds,
    segments: Vec<(String, f32)>,
    free: Option<String>,
    segmented: bool,
    bare: bool,
}

/// A meter for `label` at `value` (of 100 unless you set [`Meter::max`]).
pub fn meter<'a>(label: impl Into<String>, value: f32) -> Meter<'a> {
    Meter {
        label: label.into(),
        icon: None,
        value,
        max: 100.0,
        value_text: None,
        thresholds: Thresholds::default(),
        segments: Vec::new(),
        free: None,
        segmented: false,
        bare: false,
    }
}

impl<'a> Meter<'a> {
    /// A 14px icon before the label.
    pub fn icon(mut self, name: &'a str) -> Self {
        self.icon = Some(name);
        self
    }
    pub fn max(mut self, max: f32) -> Self {
        self.max = max;
        self
    }
    /// The value at the right, with its unit ("71%", "412 GB used"). Defaults
    /// to the percentage.
    pub fn value_text(mut self, v: impl Into<String>) -> Self {
        self.value_text = Some(v.into());
        self
    }
    pub fn thresholds(mut self, t: Thresholds) -> Self {
        self.thresholds = t;
        self
    }
    /// A breakdown segment (legend text, amount on the meter's scale): accent,
    /// info, success, warning, in that order.
    pub fn segment(mut self, legend: impl Into<String>, amount: f32) -> Self {
        self.segments.push((legend.into(), amount));
        self
    }
    /// The legend entry for the free space (`surface-hover` swatch).
    pub fn free(mut self, legend: impl Into<String>) -> Self {
        self.free = Some(legend.into());
        self
    }
    /// Ten equal segments: the battery in quick settings.
    pub fn segmented(mut self) -> Self {
        self.segmented = true;
        self
    }
    /// The track alone, no label or value line: a small meter inside a row
    /// whose own words say the amount (ewe Sync's "4.1 GB free of 5.4 GB").
    /// The label stays the meter's name for assistive technology.
    pub fn bare(mut self) -> Self {
        self.bare = true;
        self
    }

    /// The filled fraction, 0–1.
    pub fn fraction(&self) -> f32 {
        fraction(self.value, self.max)
    }
    /// The level of the value under the thresholds (as a percentage of max).
    pub fn level(&self) -> Level {
        self.thresholds.level(self.fraction() * 100.0)
    }
}

/// `value` of `max` as a fraction clamped to 0–1 (a zero or negative max is empty).
pub fn fraction(value: f32, max: f32) -> f32 {
    if max <= 0.0 || value.is_nan() { 0.0 } else { (value / max).clamp(0.0, 1.0) }
}

/// Split a fraction into two fill portions that add up to 1000.
fn portions(f: f32) -> (u16, u16) {
    let a = (f.clamp(0.0, 1.0) * 1000.0).round() as u16;
    (a, 1000 - a)
}

/// A breakdown's fill portions out of 1000 — one per segment, in order (a
/// segment past the full bar gets 0) — and the free portion after them.
/// Rounded cumulatively, so the parts add up to exactly 1000 and float drift
/// (0.25 + 0.5 + 0.25 = 0.99999994) never leaves a sliver of free space.
fn breakdown_parts(fractions: &[f32]) -> (Vec<u16>, u16) {
    let mut used = 0.0f32;
    let mut done = 0u16;
    let parts = fractions
        .iter()
        .map(|f| {
            used = (used + f.max(0.0)).min(1.0);
            let end = (used * 1000.0).round() as u16;
            let part = end.saturating_sub(done);
            done = done.max(end);
            part
        })
        .collect();
    (parts, 1000 - done)
}

/// The breakdown colours in order.
fn segment_color(c: &ewe_tokens::Colors, i: usize) -> ewe_tokens::Rgba {
    [c.accent, c.info, c.success, c.warning][i % 4]
}

fn fill_box<'a, Message: 'a>(
    width: Length,
    h: f32,
    radius: border::Radius,
    color: ewe_tokens::Rgba,
) -> Element<'a, Message> {
    container(space().width(Length::Fill).height(h))
        .width(width)
        .height(h)
        .class(Container::fill_rounded(color, radius))
        .into()
}

impl<'a, Message: 'a> From<Meter<'a>> for Element<'a, Message> {
    fn from(m: Meter<'a>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let full = t.shape.full;
        let h = s.space_xs + t.shape.border_2;
        let f = m.fraction();
        let level = m.level();
        let breakdown = !m.segments.is_empty();
        let fill = move |c: &ewe_tokens::Colors| match level {
            Level::Normal => c.accent,
            Level::Warning => c.warning,
            Level::Critical => c.danger,
        };

        // head: icon, label, value
        let mut head = Row::new().spacing(s.space_xs).align_y(Alignment::Center);
        if let Some(name) = m.icon {
            head = head.push(icon(name).px(s.icon_sm).class(TextClass::Secondary));
        }
        head = head.push(
            apply(text(m.label), Type::Caption)
                .size(s.font_s)
                .line_height(Pixels(s.line_s))
                .class(TextClass::Secondary)
                .width(Length::Fill),
        );
        let value_text = m.value_text.unwrap_or_else(|| format!("{}%", (f * 100.0).round() as i32));
        let value_class = if level == Level::Critical && !breakdown {
            TextClass::Tone(theme::Tone::Danger)
        } else {
            TextClass::Primary
        };
        head = head.push(
            text(value_text)
                .size(s.font_s)
                .line_height(Pixels(s.line_s))
                .font(font::mono(iced::font::Weight::Medium))
                .wrapping(text::Wrapping::None)
                .class(value_class),
        );

        // track
        let round_left = border::Radius { top_left: full, bottom_left: full, top_right: 0.0, bottom_right: 0.0 };
        let round_right = border::Radius { top_left: 0.0, bottom_left: 0.0, top_right: full, bottom_right: full };
        let track: Element<'a, Message> = if breakdown {
            let mut r = Row::new().spacing(t.shape.border_2).height(h);
            let fractions: Vec<f32> = m.segments.iter().map(|(_, amount)| fraction(*amount, m.max)).collect();
            let (parts, free) = breakdown_parts(&fractions);
            for (i, part) in parts.into_iter().enumerate() {
                if part == 0 {
                    continue;
                }
                let radius = if i == 0 { round_left } else { border::Radius::default() };
                r = r.push(fill_box(Length::FillPortion(part), h, radius, segment_color(&t.color, i)));
            }
            if free > 0 {
                r = r.push(space().width(Length::FillPortion(free)).height(h));
            }
            container(r).width(Length::Fill).height(h).clip(true).class(Container::Track).into()
        } else if m.segmented {
            let mut r = Row::new().spacing(t.shape.border_2).height(h);
            for i in 0..10 {
                // how much of segment i is filled
                let part = (f * 10.0 - i as f32).clamp(0.0, 1.0);
                let radius = match i {
                    0 => round_left,
                    9 => round_right,
                    _ => border::Radius::default(),
                };
                let (a, b) = portions(part);
                let mut inner = Row::new().height(h);
                if a > 0 {
                    inner = inner.push(fill_box(Length::FillPortion(a), h, radius, fill(&t.color)));
                }
                if b > 0 {
                    inner = inner.push(space().width(Length::FillPortion(b)).height(h));
                }
                r = r.push(
                    container(inner)
                        .width(Length::FillPortion(1))
                        .height(h)
                        .class(Container::fill_rounded(t.color.surface_hover, radius)),
                );
            }
            r.width(Length::Fill).into()
        } else {
            let (a, b) = portions(f);
            let mut r = Row::new().height(h);
            if a > 0 {
                r = r.push(fill_box(Length::FillPortion(a), h, border::radius(full), fill(&t.color)));
            }
            if b > 0 {
                r = r.push(space().width(Length::FillPortion(b)).height(h));
            }
            container(r).width(Length::Fill).height(h).class(Container::Track).into()
        };

        if m.bare {
            return track;
        }
        let mut col = Column::new().spacing(s.space_xs).width(Length::Fill).push(head).push(track);
        if breakdown {
            let swatch = |i: Option<usize>| -> Element<'a, Message> {
                let c = &t.color;
                let color = match i {
                    Some(i) => segment_color(c, i),
                    None => c.surface_hover,
                };
                container(space().width(s.space_s).height(s.space_s))
                    .class(Container::fill_rounded(color, t.shape.border_2))
                    .into()
            };
            let entry = |sw: Element<'a, Message>, label: String| -> Element<'a, Message> {
                row![sw, apply(text(label), Type::Caption).class(TextClass::Muted).wrapping(text::Wrapping::None)]
                    .spacing(s.space_xs)
                    .align_y(Alignment::Center)
                    .into()
            };
            let mut legend = Row::new().spacing(s.space_s + s.space_xs).align_y(Alignment::Center);
            for (i, (label, _)) in m.segments.into_iter().enumerate() {
                legend = legend.push(entry(swatch(Some(i)), label));
            }
            if let Some(free) = m.free {
                legend = legend.push(entry(swatch(None), free));
            }
            col = col.push(legend.wrap().vertical_spacing(s.space_xs));
        }
        col.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_follow_thresholds() {
        let t = Thresholds::default();
        assert_eq!(t.level(18.0), Level::Normal);
        assert_eq!(t.level(70.0), Level::Normal);
        assert_eq!(t.level(71.0), Level::Warning);
        assert_eq!(t.level(94.0), Level::Critical);
        let battery = Thresholds::low(20.0, 10.0);
        assert_eq!(battery.level(72.0), Level::Normal);
        assert_eq!(battery.level(15.0), Level::Warning);
        assert_eq!(battery.level(8.0), Level::Critical);
        assert_eq!(meter("Disk", 940.0).max(1000.0).level(), Level::Critical);
    }

    #[test]
    fn fractions_clamp() {
        assert_eq!(fraction(50.0, 100.0), 0.5);
        assert_eq!(fraction(150.0, 100.0), 1.0);
        assert_eq!(fraction(-1.0, 100.0), 0.0);
        assert_eq!(fraction(5.0, 0.0), 0.0);
        assert_eq!(fraction(f32::NAN, 10.0), 0.0);
        assert_eq!(portions(0.72), (720, 280));
        assert_eq!(portions(1.5), (1000, 0));
    }

    #[test]
    fn a_full_breakdown_leaves_no_free_sliver() {
        // float drift: 0.1 + 0.2 + 0.7 is not exactly 1
        let (parts, free) = breakdown_parts(&[0.1, 0.2, 0.7]);
        assert_eq!(parts, vec![100, 200, 700]);
        assert_eq!(free, 0, "a full bar has no free part");
        // rounding each part alone gives 1001 here; cumulatively it is 1000
        let (parts, free) = breakdown_parts(&[0.3335, 0.3335, 0.333]);
        assert_eq!(parts.iter().sum::<u16>() + free, 1000);
        assert_eq!(free, 0);
        // more than full: later segments get nothing
        let (parts, free) = breakdown_parts(&[0.8, 0.5, 0.2]);
        assert_eq!((parts, free), (vec![800, 200, 0], 0));
        // a partial breakdown keeps its free part
        let (parts, free) = breakdown_parts(&[0.25, 0.5]);
        assert_eq!((parts, free), (vec![250, 500], 250));
    }
}
