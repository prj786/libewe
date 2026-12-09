//! A glyph that turns while something works ([`turning`]): the bar's
//! `refresh-cw` while updates install or ewe Sync syncs, `loader-circle`
//! while the network connects — the QML shell's `RotationAnimation`, one turn
//! per [`crate::motion::TURN`] (1400 ms), three times slower under Reduce
//! motion, never stopped while it applies.
//!
//! The software renderer cannot rotate a font glyph, so the glyph is drawn
//! as its Lucide paths ([`super::vector_icon`]'s table) on a self-driven
//! canvas ([`crate::motion::looping`]): it asks for frames only while on
//! screen and turning, no message per frame, and each frame damages only
//! its own square. A name the table lacks draws the font's glyph, still.
//!
//! ```ignore
//! use ewe::icon::{turning, IconSize};
//! turning("refresh-cw").size(IconSize::Lg).class(Text::Accent)      // turns
//! turning("refresh-cw").turning(false)                               // the glyph at rest
//! ```

use std::f32::consts::TAU;

use iced::widget::canvas::{self, LineCap, LineJoin, Stroke};
use iced::widget::text;
use iced::{Point, Vector};

use super::vector::{self, GRID, STROKE};
use super::{Icon, IconSize, icon};
use crate::motion::{self, WhenReduced};
use crate::theme::{self, Text as TextClass, Theme};

/// A turning glyph. Build with [`turning`].
#[derive(Debug, Clone, Copy)]
pub struct Turning {
    index: Option<usize>,
    glyph: Icon,
    size: f32,
    class: TextClass,
    turning: bool,
}

/// The Lucide icon `name`, turning once per [`motion::TURN`], at `icon-md`,
/// in `text-primary` unless a class says otherwise (a canvas has no
/// surrounding text colour to inherit).
pub fn turning(name: &str) -> Turning {
    Turning {
        index: vector::vector_index(name),
        glyph: icon(name),
        size: IconSize::Md.px(),
        class: TextClass::Inherit,
        turning: true,
    }
}

impl Turning {
    /// One of the `icon-*` sizes.
    pub fn size(mut self, size: IconSize) -> Self {
        self.size = size.px();
        self
    }
    /// Any size in pixels.
    pub fn px(mut self, px: f32) -> Self {
        self.size = px;
        self
    }
    /// The stroke's text role.
    pub fn class(mut self, class: TextClass) -> Self {
        self.class = class;
        self
    }
    /// Whether it turns (at rest it is the plain glyph).
    pub fn turning(mut self, turning: bool) -> Self {
        self.turning = turning;
        self
    }
}

impl<'a, Message: 'a> From<Turning> for crate::Element<'a, Message> {
    fn from(t: Turning) -> Self {
        let Some(index) = t.index.filter(|_| t.turning) else {
            return t.glyph.px(t.size).class(t.class).into();
        };
        let (size, class) = (t.size, t.class);
        let stroke_px = STROKE * size / GRID;
        motion::looping(motion::loop_period(motion::TURN, WhenReduced::Slower), move |frame, th: &Theme, phase| {
            let color = <Theme as text::Catalog>::style(th, &class)
                .color
                .unwrap_or_else(|| theme::color(th.colors().text_primary));
            let line = Stroke {
                style: canvas::Style::Solid(color),
                width: stroke_px,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Stroke::default()
            };
            // turn about the centre, then draw on Lucide's grid
            let c = frame.center();
            frame.translate(Vector::new(c.x, c.y));
            frame.rotate(phase * TAU);
            frame.translate(Vector::new(-c.x, -c.y));
            let scale = size / GRID;
            frame.scale(scale);
            let _ = Point::ORIGIN;
            for path in vector::unit_paths(index) {
                frame.stroke(path, line);
            }
        })
        .square(size)
        .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bars_working_glyphs_turn_and_others_fall_back_to_the_font() {
        assert!(turning("refresh-cw").index.is_some());
        assert!(turning("loader-circle").index.is_some());
        assert!(turning("bell").index.is_none(), "drawn as the font's glyph");
        let t = turning("refresh-cw").size(IconSize::Lg).class(TextClass::Accent);
        assert_eq!(t.size, IconSize::Lg.px());
        assert!(t.turning);
        assert!(!t.turning(false).turning);
    }
}
