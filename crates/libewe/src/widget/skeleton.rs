//! Skeleton (`design/system/components/Skeleton`): placeholder shapes while
//! content loads (over 300 ms, when its shape is known), so the layout doesn't
//! jump. Match the real layout exactly, and replace them all at once.
//!
//! ```ignore
//! use ewe::widget::{skeleton, skeleton_lines, SkeletonShape};
//! skeleton(SkeletonShape::Title).fraction(0.7)
//! skeleton_lines(3)                                         // 100 %, 92 %, 60 %
//! skeleton(SkeletonShape::Block).width(32).height(32)       // a list row's tile
//! skeleton(SkeletonShape::Circle).width(48)                 // an avatar
//! ```
//!
//! Shapes are `surface-hover` with a soft `surface-pressed` band sweeping
//! across every 1.6 s; with Reduce motion they stand still. Each draws itself
//! ([`crate::motion`]) — no subscription.

use iced::widget::canvas::{Fill, Path, Style, gradient};
use iced::widget::{Column, container, row, space};
use iced::{Length, Padding, Point};

use crate::Element;
use crate::motion::{self, Easing, WhenReduced};
use crate::theme::{self, Theme, color};

/// What a skeleton stands in for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SkeletonShape {
    /// A text line: 8px tall, 4px above and below, `slight` corners. The default.
    #[default]
    Text,
    /// A title: 12px tall, 4px above and below.
    Title,
    /// A circle (an avatar): give it a width; the height follows.
    Circle,
    /// A block (an image, a tile): `primary` corners.
    Block,
}

/// A skeleton. Build with [`skeleton`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Skeleton {
    shape: SkeletonShape,
    width: Length,
    fraction: Option<f32>,
    height: Option<f32>,
    animated: bool,
    radius: Option<f32>,
    fill: bool,
}

/// A skeleton of a shape, full width, shimmering.
pub fn skeleton(shape: SkeletonShape) -> Skeleton {
    Skeleton { shape, width: Length::Fill, fraction: None, height: None, animated: true, radius: None, fill: false }
}

/// `n` text lines ending at different widths (100 %, 92 %, 60 %, repeating;
/// the last line is always the short one).
pub fn skeleton_lines<'a, Message: 'a>(n: usize) -> Element<'a, Message> {
    Column::with_children((0..n).map(|i| {
        let f = if i + 1 == n && n > 1 { 0.6 } else { [1.0, 0.92, 0.6][i % 3] };
        skeleton(SkeletonShape::Text).fraction(f).into()
    }))
    .width(Length::Fill)
    .into()
}

impl Skeleton {
    pub fn width(mut self, w: impl Into<Length>) -> Self {
        self.width = w.into();
        self
    }
    /// A share of the available width (0.6 = 60 %).
    pub fn fraction(mut self, f: f32) -> Self {
        self.fraction = Some(f.clamp(0.0, 1.0));
        self
    }
    /// The height of a block or a circle (text and titles have theirs).
    pub fn height(mut self, h: f32) -> Self {
        self.height = Some(h);
        self
    }
    /// Turn the shimmer off (it is also off under Reduce motion).
    pub fn animated(mut self, a: bool) -> Self {
        self.animated = a;
        self
    }
    /// The corner radius of a block, when it stands in for something with
    /// its own (an image with `rounded` corners). Blocks default to `primary`.
    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = Some(radius);
        self
    }
    /// A block as tall as the space it is given (an image placeholder whose
    /// height is `Fill`).
    pub fn fill(mut self) -> Self {
        self.fill = true;
        self
    }
}

/// Where the band's middle is at `phase`, as a fraction of the shape's width:
/// it sweeps from -50 % to 150 % (`ewe-shimmer`, a 200 % background moving
/// from 150 % to -50 %).
pub fn band_center(phase: f32) -> f32 {
    -0.5 + 2.0 * Easing::InOutCubic.apply(phase)
}

impl<'a, Message: 'a> From<Skeleton> for Element<'a, Message> {
    fn from(sk: Skeleton) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let sh = &t.shape;
        let (height, radius, margin) = match sk.shape {
            SkeletonShape::Text => (s.space_s, sh.slight, s.space_xs),
            SkeletonShape::Title => (s.space_s + s.space_xs, sh.slight, s.space_xs),
            SkeletonShape::Circle => {
                let d = match sk.width {
                    Length::Fixed(w) => w,
                    _ => sk.height.unwrap_or(s.control_lg),
                };
                (d, d / 2.0, 0.0)
            }
            SkeletonShape::Block => (sk.height.unwrap_or(s.control_lg), sk.radius.unwrap_or(sh.primary), 0.0),
        };
        let width = match sk.shape {
            SkeletonShape::Circle => Length::Fixed(height),
            _ => sk.width,
        };
        let period = if sk.animated { motion::loop_period(motion::SHIMMER, WhenReduced::Still) } else { None };
        let moving = period.is_some();
        let shape: Element<'a, Message> = motion::looping(period, move |frame, th: &Theme, phase| {
            let c = th.colors();
            let size = frame.size();
            let path = Path::rounded_rectangle(Point::ORIGIN, size, radius.min(size.height / 2.0).into());
            frame.fill(&path, Fill::from(color(c.surface_hover)));
            if moving {
                let w = size.width;
                let mid = band_center(phase) * w;
                // the band fades in over 20 % of the 200 % background each side
                let half = 0.2 * w;
                let band = gradient::Linear::new(Point::new(mid - half, 0.0), Point::new(mid + half, 0.0))
                    .add_stop(0.0, color(c.surface_hover))
                    .add_stop(0.5, color(c.surface_pressed))
                    .add_stop(1.0, color(c.surface_hover));
                frame.fill(&path, Fill { style: Style::Gradient(band.into()), ..Fill::default() });
            }
        })
        .start_phase(0.5)
        .width(width)
        .height(if sk.fill && sk.shape == SkeletonShape::Block { Length::Fill } else { Length::Fixed(height) })
        .into();
        let shape: Element<'a, Message> = match sk.fraction {
            Some(f) if f < 1.0 => {
                let a = (f * 1000.0).round() as u16;
                row![
                    container(shape).width(Length::FillPortion(a.max(1))),
                    space().width(Length::FillPortion((1000 - a).max(1)))
                ]
                .width(sk.width)
                .into()
            }
            _ => shape,
        };
        if margin > 0.0 { container(shape).padding(Padding::from([margin, 0.0])).width(sk.width).into() } else { shape }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_band_sweeps_left_to_right() {
        assert!((band_center(0.0) + 0.5).abs() < 1e-6);
        assert!((band_center(0.5) - 0.5).abs() < 1e-6);
        assert!((band_center(1.0) - 1.5).abs() < 1e-6);
        assert!(band_center(0.25) < band_center(0.75));
    }

    #[test]
    fn fractions_clamp() {
        assert_eq!(skeleton(SkeletonShape::Text).fraction(1.4).fraction, Some(1.0));
        assert_eq!(skeleton(SkeletonShape::Text).fraction(-1.0).fraction, Some(0.0));
    }
}
