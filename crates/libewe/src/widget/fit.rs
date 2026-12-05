//! `FitColumn`: a column as wide as its widest child — between a minimum and a
//! maximum — whose children are then all laid out at that width.
//!
//! iced's flex layout cannot measure `Fill` children inside a `Shrink` parent
//! (a compressed column sizes fill children to the *other* children). Menus,
//! popovers and the like need exactly that: rows that fill the card, and a card
//! that fits its longest row (`min-width` … `max-width` in `bundle.css`). This
//! measures every child on its own, compressed, then lays them out again at the
//! winning width.
//!
//! It can also paint itself with a [`Container`] class (the menu surface) and
//! mark one child with a hover fill or a focus ring — the keyboard highlight a
//! menu overlay drives through the widget's tree state ([`Marks`]).

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Shell, Widget, mouse, overlay, renderer};
use iced::widget::container;
use iced::{Background, Color, Event, Length, Padding, Point, Rectangle, Size, Vector};

use crate::Element;
use crate::theme::{self, Container, Theme, outline, rounded};
use iced::Renderer;

/// Child marks a menu overlay sets: `ring` = the keyboard focus ring,
/// `open` = the item whose submenu is open (drawn hovered). Indices are child
/// indices.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Marks {
    pub ring: Option<usize>,
    pub open: Option<usize>,
}

pub(crate) struct FitColumn<'a, Message> {
    children: Vec<Element<'a, Message>>,
    padding: Padding,
    spacing: f32,
    min_width: f32,
    max_width: f32,
    surface: Option<Container<'a>>,
    marks: Marks,
    mark_radius: f32,
}

impl<'a, Message: 'a> FitColumn<'a, Message> {
    pub fn new(children: Vec<Element<'a, Message>>) -> Self {
        FitColumn {
            children,
            padding: Padding::ZERO,
            spacing: 0.0,
            min_width: 0.0,
            max_width: f32::INFINITY,
            surface: None,
            marks: Marks::default(),
            mark_radius: 0.0,
        }
    }
    pub fn padding(mut self, p: impl Into<Padding>) -> Self {
        self.padding = p.into();
        self
    }
    pub fn spacing(mut self, s: f32) -> Self {
        self.spacing = s;
        self
    }
    /// The card's width range (`min-width`, `max-width`).
    pub fn width_range(mut self, min: f32, max: f32) -> Self {
        self.min_width = min;
        self.max_width = max.max(min);
        self
    }
    /// Paint with a container class (background, border, shadow, text colour).
    pub fn surface(mut self, class: Container<'a>) -> Self {
        self.surface = Some(class);
        self
    }
    /// The initial marks (a static preview of a keyboard focus ring).
    pub fn marks(mut self, marks: Marks, radius: f32) -> Self {
        self.marks = marks;
        self.mark_radius = radius;
        self
    }
}

impl<'a, Message: 'a> From<FitColumn<'a, Message>> for Element<'a, Message> {
    fn from(c: FitColumn<'a, Message>) -> Self {
        Element::new(c)
    }
}

impl<Message> Widget<Message, Theme, Renderer> for FitColumn<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Marks>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(self.marks)
    }

    fn children(&self) -> Vec<Tree> {
        self.children.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.children);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let pad = self.padding;
        let max_w = limits.max().width.min(self.max_width);
        let max_h = (limits.max().height - pad.y()).max(0.0);
        let inner_max = (max_w - pad.x()).max(0.0);

        // 1. measure: every child on its own, `Fill` treated as intrinsic
        let measure = layout::Limits::new(Size::ZERO, Size::new(inner_max, max_h)).width(Length::Shrink);
        let widest = self
            .children
            .iter_mut()
            .zip(&mut tree.children)
            .map(|(child, t)| child.as_widget_mut().layout(t, renderer, &measure).size().width)
            .fold(0.0_f32, f32::max);
        // whole pixels: the widest child gets exactly its own width back, and a
        // rounding hair less would make an ellipsis label truncate
        let width = (widest + pad.x()).ceil().max(self.min_width).max(limits.min().width).min(max_w);
        let inner = (width - pad.x()).max(0.0);

        // 2. lay every child out at that width
        let fill = layout::Limits::new(Size::ZERO, Size::new(inner, max_h));
        let mut y = pad.top;
        let count = self.children.len();
        let mut nodes = Vec::with_capacity(count);
        for (i, (child, t)) in self.children.iter_mut().zip(&mut tree.children).enumerate() {
            let node = child.as_widget_mut().layout(t, renderer, &fill).move_to(Point::new(pad.left, y));
            y += node.size().height;
            if i + 1 < count {
                y += self.spacing;
            }
            nodes.push(node);
        }
        layout::Node::with_children(Size::new(width, y + pad.bottom), nodes)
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
        for ((child, state), layout) in self.children.iter_mut().zip(&mut tree.children).zip(layout.children()) {
            child.as_widget_mut().update(state, event, layout, cursor, renderer, clipboard, shell, viewport);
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
            .map(|((child, state), layout)| {
                child.as_widget().mouse_interaction(state, layout, cursor, viewport, renderer)
            })
            .max()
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
        use iced::advanced::Renderer as _;
        let marks = *tree.state.downcast_ref::<Marks>();
        let mut text_color = style.text_color;
        if let Some(class) = &self.surface {
            let st = <Theme as container::Catalog>::style(theme, class);
            container::draw_background(renderer, &st, layout.bounds());
            if let Some(c) = st.text_color {
                text_color = c;
            }
        }
        let style = renderer::Style { text_color };
        let t = theme.tokens();
        let c = &t.color;
        for (i, ((child, state), l)) in self.children.iter().zip(&tree.children).zip(layout.children()).enumerate() {
            if marks.open == Some(i) {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: l.bounds(),
                        border: rounded(self.mark_radius),
                        ..renderer::Quad::default()
                    },
                    Background::Color(theme::color(c.surface_hover)),
                );
            }
            child.as_widget().draw(state, renderer, theme, &style, l, cursor, viewport);
            if marks.ring == Some(i) {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: l.bounds(),
                        border: outline(c.focus_ring, t.shape.focus_width, self.mark_radius),
                        ..renderer::Quad::default()
                    },
                    Background::Color(Color::TRANSPARENT),
                );
            }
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
