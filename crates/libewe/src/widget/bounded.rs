//! Bounded: CSS `min-width` / `max-width` (and `min-height` / `max-height`)
//! for anything. No card of its own; iced 0.14 has no minimum size, and its
//! containers' `max_width` cannot say "as wide as the content, but at least".
//!
//! ```ignore
//! use ewe::widget::{bounded, button, ellipsis, icon_button, row};
//! // a tab chip: as wide as its label, at least 96px, at most `panel-sm`
//! // (`.tab { flex: 0 1 auto; min-width: 96px; max-width: var(--panel-sm) }`)
//! let chip = button(
//!     row![icon("folder"), ellipsis(title).width(Length::Fill), close]
//!         .width(Length::Fill)          // Fill on the way down to the label
//!         .align_y(Alignment::Center),
//! )
//! .width(Length::Fill);
//! bounded(chip).min_width(2.0 * s.control_2xl).max_width(s.panel_sm)
//! ```
//!
//! How it lays out, per axis it bounds:
//!
//! 1. The content is measured as it would shrink: `Fill` parts at their own
//!    size (iced's compression), within `max` and the parent's room — on a
//!    widget tree of its own, so the content's own state (its texts' laid-out
//!    paragraphs) sees only the final layout and stays the same while
//!    nothing changes (the renderer then has nothing to draw again).
//! 2. The size is that, at least `min`, at most `max` — `min` wins over `max`
//!    and over the parent, as in CSS (a clipping parent then cuts the
//!    content, a scrolling one scrolls).
//! 3. The content is laid out again at exactly that size. Narrower than `min`,
//!    it stays shrunk: its parts packed at the start, the rest empty (a chip's
//!    close button stays beside its label). Otherwise its `Fill` parts share
//!    what the fixed parts leave, so at `max` an `ellipsis` label truncates
//!    while the close button after it keeps its room — which needs `Fill` on
//!    every level down to the label (the button, the row, the label).
//!
//! An axis with no bound keeps the parent's limits untouched. The content's
//! tree is the wrapper's: wrapping or unwrapping keeps its state.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Shell, Widget, mouse, overlay, renderer};
use iced::{Event, Length, Rectangle, Size, Vector};

use crate::{Element, Renderer, Theme};

/// Content between a minimum and a maximum size. Build with [`bounded`].
pub struct Bounded<'a, Message> {
    content: Element<'a, Message>,
    min: Size,
    max: Size,
}

/// `content` as large as it wants, within the bounds set with
/// [`Bounded::min_width`], [`Bounded::max_width`], [`Bounded::min_height`]
/// and [`Bounded::max_height`] (all in logical pixels, from tokens).
pub fn bounded<'a, Message>(content: impl Into<Element<'a, Message>>) -> Bounded<'a, Message> {
    Bounded { content: content.into(), min: Size::ZERO, max: Size::INFINITE }
}

impl<'a, Message> Bounded<'a, Message> {
    /// CSS `min-width`: never narrower than this.
    pub fn min_width(mut self, width: f32) -> Self {
        self.min.width = width.max(0.0);
        self
    }
    /// CSS `max-width`: never wider than this (unless `min_width` says so).
    pub fn max_width(mut self, width: f32) -> Self {
        self.max.width = width.max(0.0);
        self
    }
    /// CSS `min-height`: never shorter than this.
    pub fn min_height(mut self, height: f32) -> Self {
        self.min.height = height.max(0.0);
        self
    }
    /// CSS `max-height`: never taller than this (unless `min_height` says so).
    pub fn max_height(mut self, height: f32) -> Self {
        self.max.height = height.max(0.0);
        self
    }

    fn bounds_width(&self) -> bool {
        self.min.width > 0.0 || self.max.width.is_finite()
    }

    fn bounds_height(&self) -> bool {
        self.min.height > 0.0 || self.max.height.is_finite()
    }
}

/// One axis: the measuring limits, then the final size and limits.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Axis {
    min: f32,
    max: f32,
    compress: bool,
}

impl Axis {
    /// The limits to measure with: shrink-wrapped within `max` and the room.
    fn measure(bounded: bool, parent: Axis, max: f32) -> Axis {
        if bounded { Axis { min: 0.0, max: parent.max.min(max), compress: true } } else { parent }
    }

    /// The size this axis takes for a measured `natural` size, and the
    /// limits to lay the content out with at that size.
    fn settle(bounded: bool, parent: Axis, min: f32, max: f32, natural: f32) -> (Option<f32>, Axis) {
        if !bounded {
            return (None, parent);
        }
        // whole pixels: the content gets its own size back, and a rounding
        // hair less would make an ellipsis label truncate
        let size = natural.ceil().min(max).min(parent.max).max(min);
        // narrower than the minimum: stay shrunk, packed at the start
        (Some(size), Axis { min: size, max: size, compress: natural < min })
    }
}

fn limits(width: Axis, height: Axis) -> layout::Limits {
    layout::Limits::with_compression(
        Size::new(width.min, height.min),
        Size::new(width.max, height.max),
        Size::new(width.compress, height.compress),
    )
}

impl<'a, Message> Widget<Message, Theme, Renderer> for Bounded<'a, Message> {
    fn tag(&self) -> tree::Tag {
        self.content.as_widget().tag()
    }

    fn state(&self) -> tree::State {
        self.content.as_widget().state()
    }

    fn children(&self) -> Vec<Tree> {
        self.content.as_widget().children()
    }

    fn diff(&self, tree: &mut Tree) {
        self.content.as_widget().diff(tree);
    }

    fn size(&self) -> Size<Length> {
        let inner = self.content.as_widget().size();
        Size::new(
            if self.bounds_width() { Length::Shrink } else { inner.width },
            if self.bounds_height() { Length::Shrink } else { inner.height },
        )
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits_in: &layout::Limits) -> layout::Node {
        let (bw, bh) = (self.bounds_width(), self.bounds_height());
        let compression = limits_in.compression();
        let parent_w = Axis { min: limits_in.min().width, max: limits_in.max().width, compress: compression.width };
        let parent_h = Axis { min: limits_in.min().height, max: limits_in.max().height, compress: compression.height };

        // 1. measure — on a tree of its own: laid out twice on the same tree,
        // every text inside was resized to the measuring room and back on
        // each layout, and a resized paragraph is a new one to the renderer's
        // damage: the content was drawn again (a shell's bar committed again)
        // on every update though nothing in it had changed
        let measure = limits(Axis::measure(bw, parent_w, self.max.width), Axis::measure(bh, parent_h, self.max.height));
        let mut scratch = Tree::new(self.content.as_widget());
        let natural = self.content.as_widget_mut().layout(&mut scratch, renderer, &measure).size();

        // 2. settle each axis, 3. lay out at that size
        let (w, final_w) = Axis::settle(bw, parent_w, self.min.width, self.max.width, natural.width);
        let (h, final_h) = Axis::settle(bh, parent_h, self.min.height, self.max.height, natural.height);
        let node = self.content.as_widget_mut().layout(tree, renderer, &limits(final_w, final_h));
        let size = Size::new(w.unwrap_or(node.size().width), h.unwrap_or(node.size().height));
        layout::Node::with_children(size, vec![node])
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        if let Some(content) = layout.children().next() {
            self.content.as_widget_mut().operate(tree, content, renderer, operation);
        }
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        if let Some(content) = layout.children().next() {
            self.content.as_widget_mut().update(tree, event, content, cursor, renderer, clipboard, shell, viewport);
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        if let Some(content) = layout.children().next() {
            self.content.as_widget().draw(tree, renderer, theme, style, content, cursor, viewport);
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        layout.children().next().map_or(mouse::Interaction::None, |content| {
            self.content.as_widget().mouse_interaction(tree, content, cursor, viewport, renderer)
        })
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        let content = layout.children().next()?;
        self.content.as_widget_mut().overlay(tree, content, renderer, viewport, translation)
    }
}

impl<'a, Message: 'a> From<Bounded<'a, Message>> for Element<'a, Message> {
    fn from(b: Bounded<'a, Message>) -> Self {
        Element::new(b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: Axis = Axis { min: 0.0, max: 800.0, compress: false };

    #[test]
    fn a_bounded_axis_measures_shrunk_within_its_maximum() {
        assert_eq!(Axis::measure(true, ROOM, 360.0), Axis { min: 0.0, max: 360.0, compress: true });
        assert_eq!(Axis::measure(true, ROOM, f32::INFINITY).max, 800.0, "the parent's room");
        assert_eq!(Axis::measure(false, ROOM, 360.0), ROOM, "an unbounded axis is left alone");
    }

    #[test]
    fn the_size_is_the_content_clamped_and_min_wins() {
        let settle = |natural| Axis::settle(true, ROOM, 96.0, 360.0, natural);
        // short: the minimum, laid out shrunk (packed at the start)
        assert_eq!(settle(70.0), (Some(96.0), Axis { min: 96.0, max: 96.0, compress: true }));
        // in between: its own width, in whole pixels
        assert_eq!(settle(149.3), (Some(150.0), Axis { min: 150.0, max: 150.0, compress: false }));
        // long: the maximum, Fill parts share what is left
        assert_eq!(settle(900.0), (Some(360.0), Axis { min: 360.0, max: 360.0, compress: false }));
        // a parent narrower than the minimum: the minimum still wins, as in CSS
        let tight = Axis { min: 0.0, max: 50.0, compress: false };
        assert_eq!(Axis::settle(true, tight, 96.0, 360.0, 70.0).0, Some(96.0));
        assert_eq!(Axis::settle(true, tight, 0.0, 360.0, 70.0).0, Some(50.0), "else the room caps it");
        assert_eq!(Axis::settle(false, ROOM, 96.0, 360.0, 70.0), (None, ROOM));
    }
}
