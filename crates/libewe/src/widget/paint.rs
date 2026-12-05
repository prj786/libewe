//! Two small custom widgets the display components share. Not components of
//! their own; the cards that need them say so.
//!
//! - [`anchored`]: one element pinned to a corner of another and allowed to
//!   overflow it, like CSS `position: absolute` — a badge on an icon
//!   (`.ewe-anchor`), an avatar's status dot. The base alone decides the size.
//! - [`underline`]: a child with a 1px line under its text, always or only
//!   while the pointer is over it — a link.

use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer::{self, Renderer as _};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell, mouse, overlay};
use iced::{Color, Event, Length, Point, Rectangle, Size, Vector};

use crate::Element;
use crate::theme::Theme;

type Renderer = iced::Renderer;

// ---------------------------------------------------------------------------
// Anchored
// ---------------------------------------------------------------------------

/// Which corner of the base the overlay is pinned to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Corner {
    TopRight,
    BottomRight,
}

/// See [`anchored`].
pub struct Anchored<'a, Message> {
    children: Vec<Element<'a, Message>>,
    corner: Corner,
    offset: Vector,
}

/// Pin `over` to `corner` of `base`: the corners coincide, then `over` moves by
/// `offset` (positive x = right, positive y = down). It draws on its own layer
/// above the base and may stick out of it; the base decides the size.
pub fn anchored<'a, Message: 'a>(
    base: impl Into<Element<'a, Message>>,
    over: impl Into<Element<'a, Message>>,
    corner: Corner,
    offset: Vector,
) -> Anchored<'a, Message> {
    Anchored { children: vec![base.into(), over.into()], corner, offset }
}

impl<'a, Message> Widget<Message, Theme, Renderer> for Anchored<'a, Message> {
    fn children(&self) -> Vec<Tree> {
        self.children.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.children);
    }

    fn size(&self) -> Size<Length> {
        self.children[0].as_widget().size()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let (base, over) = self.children.split_at_mut(1);
        let base = base[0].as_widget_mut().layout(&mut tree.children[0], renderer, limits);
        let size = base.size();
        let over = over[0].as_widget_mut().layout(
            &mut tree.children[1],
            renderer,
            &layout::Limits::new(Size::ZERO, limits.max()),
        );
        let o = over.size();
        let at = match self.corner {
            Corner::TopRight => Point::new(size.width - o.width, 0.0),
            Corner::BottomRight => Point::new(size.width - o.width, size.height - o.height),
        } + self.offset;
        layout::Node::with_children(size, vec![base, over.move_to(at)])
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        operation.container(None, layout.bounds());
        operation.traverse(&mut |operation| {
            for ((child, state), layout) in self.children.iter_mut().zip(&mut tree.children).zip(layout.children()) {
                child.as_widget_mut().operate(state, layout, renderer, operation);
            }
        });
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
        // the overlay is on top: it sees events first
        for ((child, state), layout) in self.children.iter_mut().zip(&mut tree.children).zip(layout.children()).rev() {
            child.as_widget_mut().update(state, event, layout, cursor, renderer, clipboard, shell, viewport);
            if shell.is_event_captured() {
                return;
            }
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
        self.children
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .rev()
            .map(|((child, state), layout)| {
                child.as_widget().mouse_interaction(state, layout, cursor, viewport, renderer)
            })
            .find(|i| *i != mouse::Interaction::None)
            .unwrap_or_default()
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
        let mut parts = self.children.iter().zip(&tree.children).zip(layout.children());
        if let Some(((base, state), l)) = parts.next() {
            base.as_widget().draw(state, renderer, theme, style, l, cursor, viewport);
        }
        if let Some(((over, state), l)) = parts.next() {
            // its own layer, so its fill covers the base's text (iced draws a
            // layer's quads before its text)
            renderer.with_layer(*viewport, |renderer| {
                over.as_widget().draw(state, renderer, theme, style, l, cursor, viewport);
            });
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        overlay::from_children(&mut self.children, tree, layout, renderer, viewport, translation)
    }
}

impl<'a, Message: 'a> From<Anchored<'a, Message>> for Element<'a, Message> {
    fn from(a: Anchored<'a, Message>) -> Self {
        Element::new(a)
    }
}

// ---------------------------------------------------------------------------
// Underline
// ---------------------------------------------------------------------------

type UnderlineColor<'a> = Box<dyn Fn(&Theme, bool) -> Option<Color> + 'a>;

/// See [`underline`].
pub struct Underline<'a, Message> {
    content: Element<'a, Message>,
    /// Distance from the top of the content to the top of the line.
    y: f32,
    thickness: f32,
    color: UnderlineColor<'a>,
}

#[derive(Default)]
struct UnderlineState {
    hovered: bool,
}

/// Draw a line of `thickness` under `content`, `y` pixels below its top, in
/// the colour `color(theme, hovered)` returns (`None` = no line).
pub fn underline<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    y: f32,
    thickness: f32,
    color: impl Fn(&Theme, bool) -> Option<Color> + 'a,
) -> Underline<'a, Message> {
    Underline { content: content.into(), y, thickness, color: Box::new(color) }
}

impl<'a, Message> Widget<Message, Theme, Renderer> for Underline<'a, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<UnderlineState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(UnderlineState::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let node = self.content.as_widget_mut().layout(&mut tree.children[0], renderer, limits);
        layout::Node::with_children(node.size(), vec![node])
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        if let Some(l) = layout.children().next() {
            self.content.as_widget_mut().operate(&mut tree.children[0], l, renderer, operation);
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
        if let Some(l) = layout.children().next() {
            self.content.as_widget_mut().update(
                &mut tree.children[0],
                event,
                l,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
        }
        let hovered = cursor.is_over(layout.bounds());
        let state = tree.state.downcast_mut::<UnderlineState>();
        if state.hovered != hovered {
            state.hovered = hovered;
            shell.request_redraw();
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
        layout.children().next().map_or(mouse::Interaction::None, |l| {
            self.content.as_widget().mouse_interaction(&tree.children[0], l, cursor, viewport, renderer)
        })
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
        let Some(l) = layout.children().next() else { return };
        self.content.as_widget().draw(&tree.children[0], renderer, theme, style, l, cursor, viewport);
        let b = layout.bounds();
        if let Some(c) = (self.color)(theme, cursor.is_over(b)) {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle::new(Point::new(b.x, b.y + self.y), Size::new(b.width, self.thickness)),
                    snap: true,
                    ..renderer::Quad::default()
                },
                c,
            );
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        let l = layout.children().next()?;
        self.content.as_widget_mut().overlay(&mut tree.children[0], l, renderer, viewport, translation)
    }
}

impl<'a, Message: 'a> From<Underline<'a, Message>> for Element<'a, Message> {
    fn from(u: Underline<'a, Message>) -> Self {
        Element::new(u)
    }
}

// ---------------------------------------------------------------------------
// Clipped
// ---------------------------------------------------------------------------

/// `content` drawn in its own layer cut to its bounds — a picture that covers
/// its box (`ContentFit::Cover`) and would otherwise spill over it: a
/// container's `clip` narrows the viewport, which an image ignores.
pub(crate) fn clipped<'a, Message: 'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    Element::new(Clipped { content: content.into() })
}

struct Clipped<'a, Message> {
    content: Element<'a, Message>,
}

impl<'a, Message> Widget<Message, Theme, Renderer> for Clipped<'a, Message> {
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }
    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        self.content.as_widget_mut().layout(&mut tree.children[0], renderer, limits)
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        self.content.as_widget_mut().operate(&mut tree.children[0], layout, renderer, operation);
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
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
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
        let Some(bounds) = layout.bounds().intersection(viewport) else { return };
        renderer.with_layer(bounds, |renderer| {
            self.content.as_widget().draw(&tree.children[0], renderer, theme, style, layout, cursor, &bounds);
        });
    }
}
