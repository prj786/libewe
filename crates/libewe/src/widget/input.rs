//! The input box every form control shares (`.ewe-input` in `bundle.css`):
//! the Text field box that Search field, Select, Number stepper, Combobox and
//! Shortcut recorder are drawn in, plus the field size table.
//!
//! iced's `text_input` draws its own box, but a box with a leading icon, a
//! suffix, a clear button or a key hint needs those *inside* the outline, and
//! the outline must still turn `focus-ring` while the text inside is focused
//! (CSS `:focus-within`). [`Frame`] does that: it draws the box, lays its
//! content out inside the padding, and asks its content after every event
//! whether something in it holds keyboard focus.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::operation::Focusable;
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell, mouse, overlay, renderer};
use iced::{Background, Color, Event, Length, Padding, Point, Rectangle, Size, Vector, keyboard, window};

use crate::Element;
use crate::theme::{self, Theme, bg, outline};
use crate::widget::button::ControlSize;

type Renderer = iced::Renderer;

// ---------------------------------------------------------------------------
// Sizes
// ---------------------------------------------------------------------------

/// Every measurement of an input box at one size (TextField card, size table).
#[derive(Debug, Clone, Copy)]
pub struct FieldMetrics {
    pub height: f32,
    /// Side padding inside the box.
    pub padding_x: f32,
    pub font_size: f32,
    pub line_height: f32,
    pub icon: f32,
    /// Between the icon, the text and the trailing parts.
    pub gap: f32,
}

impl ControlSize {
    /// The Text field size table: sm 24, md 28, lg 32, xl 40, 2xl 48.
    pub fn field(self) -> FieldMetrics {
        let t = theme::tokens();
        let s = &t.size;
        let m = |height, padding_x, font_size, line_height, icon, gap| FieldMetrics {
            height,
            padding_x,
            font_size,
            line_height,
            icon,
            gap,
        };
        match self {
            ControlSize::Sm => m(s.control_sm, s.space_xs, s.font_s, s.line_s, s.icon_sm, s.space_xs),
            ControlSize::Md => m(s.control_md, s.space_s, s.font_md, s.line_md, s.icon_md, s.space_xs),
            ControlSize::Lg => m(s.control_lg, s.space_s, s.font_md, s.line_md, s.icon_md, s.space_xs),
            ControlSize::Xl => m(s.control_xl, s.space_s + s.space_xs, s.font_lg, s.line_lg, s.icon_lg, s.space_s),
            ControlSize::Xxl => m(s.control_2xl, s.space_md, s.font_lg, s.line_lg, s.icon_lg, s.space_s),
        }
    }
}

// ---------------------------------------------------------------------------
// The box
// ---------------------------------------------------------------------------

/// What the box says about its value, set by the control (not by the pointer).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Look {
    /// `danger` outline.
    pub error: bool,
    /// Transparent with a `border-subtle` outline.
    pub read_only: bool,
    /// `surface-raised` with a `border-subtle` outline.
    pub disabled: bool,
    /// Drawn focused whatever the keyboard does: an open select, a recording
    /// shortcut. `accent_fill` adds the `accent-subtle` wash of the recorder.
    pub active: bool,
    pub accent_fill: bool,
    /// A field opened inside a list row (the Wi-Fi picker's password row,
    /// `.ewe-net__join`): `surface-base`, always the `focus-ring` outline,
    /// the `secondary` radius.
    pub inline: bool,
    /// No outline unless focused (`focus-ring`) or in error (`danger`): a
    /// sunken well among others (Files' filter and path field). Not in the
    /// Text field card; `files.css` `.fm-filter`.
    pub borderless: bool,
    /// No fill and no outline in any state (`TextField::bare`: the
    /// launcher's search row).
    pub bare: bool,
    /// The well at 70 % over a picture (`.ewe-lock__login .ewe-input`:
    /// `color-mix(in oklab, surface-sunken 70%, transparent)`, the lock
    /// screen's password field over the wallpaper).
    pub over_wallpaper: bool,
}

/// The fill and outline of the box, in the order the CSS cascade applies them
/// (`.ewe-input`: hover, focus, error, disabled, read-only — later wins).
pub(crate) fn paint(
    c: &ewe_tokens::Colors,
    look: Look,
    hovered: bool,
    focused: bool,
) -> (Option<ewe_tokens::Rgba>, ewe_tokens::Rgba) {
    let mut fill = Some(c.surface_sunken);
    let mut line = c.border_strong;
    if hovered {
        line = c.text_muted;
    }
    if focused || look.active {
        line = c.focus_ring;
    }
    if look.active && look.accent_fill {
        fill = Some(c.accent_subtle);
    }
    if look.error {
        line = c.danger;
    }
    if look.disabled {
        fill = Some(c.surface_raised);
        line = c.border_subtle;
    }
    if look.read_only {
        fill = None;
        line = c.border_subtle;
    }
    if look.inline {
        fill = Some(c.surface_base);
        line = c.focus_ring;
    }
    // `.fm-filter`: a transparent 1px border, `focus-ring` while focused
    if look.borderless && !(focused || look.active || look.error || look.inline) {
        line = ewe_tokens::Rgba::TRANSPARENT;
    }
    if look.bare {
        return (None, ewe_tokens::Rgba::TRANSPARENT);
    }
    if look.over_wallpaper {
        fill = fill.map(|f| f.with_alpha(0.7 * f.a));
    }
    (fill, line)
}

type KeyFn<'a, Message> = Box<dyn Fn(&keyboard::Key, keyboard::Modifiers) -> Option<Message> + 'a>;

/// The input box around `content`. Build with [`frame`].
pub(crate) struct Frame<'a, Message> {
    /// `[content]` or `[content, hint]`.
    children: Vec<Element<'a, Message>>,
    hint_always: bool,
    width: Length,
    height: f32,
    grow: bool,
    padding: Padding,
    gap: f32,
    look: Look,
    interaction: mouse::Interaction,
    on_key: Option<KeyFn<'a, Message>>,
    on_press: Option<Message>,
    last: Option<(bool, bool)>,
}

/// An input box around `content`, sized like a Text field of `size`.
pub(crate) fn frame<'a, Message>(content: impl Into<Element<'a, Message>>, size: ControlSize) -> Frame<'a, Message> {
    let m = size.field();
    Frame {
        children: vec![content.into()],
        hint_always: false,
        width: Length::Fill,
        height: m.height,
        grow: false,
        padding: Padding::from([0.0, m.padding_x]),
        gap: m.gap,
        look: Look::default(),
        interaction: mouse::Interaction::Text,
        on_key: None,
        on_press: None,
        last: None,
    }
}

impl<'a, Message: Clone + 'a> Frame<'a, Message> {
    /// A part on the right that shows only while nothing inside is focused
    /// (the key hint of a Search field), or always.
    pub fn hint(mut self, hint: impl Into<Element<'a, Message>>, always: bool) -> Self {
        self.children.truncate(1);
        self.children.push(hint.into());
        self.hint_always = always;
        self
    }
    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }
    /// `height` becomes a minimum and the box grows with its content (tags).
    pub fn grow(mut self, grow: bool) -> Self {
        self.grow = grow;
        self
    }
    pub fn padding(mut self, padding: impl Into<Padding>) -> Self {
        self.padding = padding.into();
        self
    }
    pub fn gap(mut self, gap: f32) -> Self {
        self.gap = gap;
        self
    }
    pub fn look(mut self, look: Look) -> Self {
        self.look = look;
        self
    }
    /// The pointer over the bare box (the content decides over itself).
    pub fn interaction(mut self, interaction: mouse::Interaction) -> Self {
        self.interaction = interaction;
        self
    }
    /// Keys pressed while something inside is focused. Returning a message
    /// publishes it and keeps the key from the content (Esc that clears a
    /// search instead of unfocusing it; Up and Down in a stepper).
    pub fn on_key(mut self, f: impl Fn(&keyboard::Key, keyboard::Modifiers) -> Option<Message> + 'a) -> Self {
        self.on_key = Some(Box::new(f));
        self
    }
    /// A click on the box that nothing inside took. Without one, the click
    /// focuses the text input inside.
    pub fn on_press(mut self, message: Message) -> Self {
        self.on_press = Some(message);
        self
    }
}

#[derive(Default)]
struct State {
    focused: bool,
}

/// Is anything in the visited subtree focused?
struct FocusWithin(bool);

impl Operation for FocusWithin {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }
    fn focusable(&mut self, _id: Option<&iced::advanced::widget::Id>, _bounds: Rectangle, state: &mut dyn Focusable) {
        self.0 |= state.is_focused();
    }
}

/// Focus the first text input in the visited subtree (not a button beside it).
/// A text input reports `text_input` and then `focusable` for itself.
#[derive(Default)]
struct FocusFirst {
    text_next: bool,
    done: bool,
}

impl Operation for FocusFirst {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }
    fn text_input(
        &mut self,
        _id: Option<&iced::advanced::widget::Id>,
        _bounds: Rectangle,
        _state: &mut dyn iced::advanced::widget::operation::TextInput,
    ) {
        self.text_next = true;
    }
    fn focusable(&mut self, _id: Option<&iced::advanced::widget::Id>, _bounds: Rectangle, state: &mut dyn Focusable) {
        if self.text_next && !self.done {
            state.focus();
            self.done = true;
        }
        self.text_next = false;
    }
}

impl<'a, Message: Clone + 'a> Frame<'a, Message> {
    fn hint_visible(&self, state: &State) -> bool {
        self.children.len() > 1 && (self.hint_always || !state.focused)
    }
}

impl<'a, Message: Clone + 'a> Widget<Message, Theme, Renderer> for Frame<'a, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        self.children.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.children);
    }

    fn size(&self) -> Size<Length> {
        Size::new(self.width, if self.grow { Length::Shrink } else { Length::Fixed(self.height) })
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let limits = limits.width(self.width);
        let pad = self.padding;
        let inner_w = (limits.max().width - pad.x()).max(0.0);
        let inner_h = (self.height - pad.y()).max(0.0);

        let mut hint_node = None;
        let mut hint_w = 0.0;
        if self.children.len() > 1 {
            let node = self.children[1].as_widget_mut().layout(
                &mut tree.children[1],
                renderer,
                &layout::Limits::new(Size::ZERO, Size::new(inner_w, inner_h)),
            );
            hint_w = node.size().width + self.gap;
            hint_node = Some(node);
        }

        let content_max_h = if self.grow { f32::INFINITY } else { inner_h };
        let content = self.children[0].as_widget_mut().layout(
            &mut tree.children[0],
            renderer,
            &layout::Limits::new(Size::ZERO, Size::new((inner_w - hint_w).max(0.0), content_max_h)),
        );
        let cs = content.size();
        let height = if self.grow { (cs.height + pad.y()).max(self.height) } else { self.height };
        let intrinsic = Size::new(cs.width + hint_w + pad.x(), height);
        let width = limits.resolve(self.width, Length::Fixed(height), intrinsic).width;

        let content_y = if self.grow { pad.top } else { (height - cs.height) / 2.0 };
        let mut nodes = vec![content.move_to(Point::new(pad.left, content_y))];
        if let Some(h) = hint_node {
            let hs = h.size();
            nodes.push(h.move_to(Point::new(width - pad.right - hs.width, (height - hs.height) / 2.0)));
        }
        layout::Node::with_children(Size::new(width, height), nodes)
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
        let bounds = layout.bounds();
        let focused = tree.state.downcast_ref::<State>().focused;

        // keys the control handles itself while focused
        if let (true, Some(on_key), Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. })) =
            (focused, &self.on_key, event)
            && let Some(message) = on_key(key, *modifiers)
        {
            shell.publish(message);
            shell.capture_event();
            return;
        }

        let visible = self.hint_visible(tree.state.downcast_ref::<State>());
        for (i, ((child, state), l)) in
            self.children.iter_mut().zip(&mut tree.children).zip(layout.children()).enumerate()
        {
            if i == 1 && !visible {
                continue;
            }
            child.as_widget_mut().update(state, event, l, cursor, renderer, clipboard, shell, viewport);
        }

        if !self.look.disabled
            && !shell.is_event_captured()
            && matches!(event, Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)))
            && cursor.is_over(bounds)
        {
            match &self.on_press {
                Some(m) => shell.publish(m.clone()),
                None => {
                    let content_layout = layout.children().next().expect("content layout");
                    let mut op = FocusFirst::default();
                    self.children[0].as_widget_mut().operate(&mut tree.children[0], content_layout, renderer, &mut op);
                }
            }
            shell.capture_event();
        }

        // :focus-within
        let content_layout = layout.children().next().expect("content layout");
        let mut op = FocusWithin(false);
        self.children[0].as_widget_mut().operate(&mut tree.children[0], content_layout, renderer, &mut op);
        let state = tree.state.downcast_mut::<State>();
        if state.focused != op.0 {
            state.focused = op.0;
            shell.request_redraw();
        }

        let status = (cursor.is_over(bounds), state.focused);
        if let Event::Window(window::Event::RedrawRequested(_)) = event {
            self.last = Some(status);
        } else if self.last.is_some_and(|s| s != status) {
            shell.request_redraw();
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
        use iced::advanced::Renderer as _;
        let state = tree.state.downcast_ref::<State>();
        let bounds = layout.bounds();
        let t = theme.tokens();
        let hovered = cursor.is_over(bounds) && !self.look.disabled;
        let (fill, line) = paint(&t.color, self.look, hovered, state.focused);
        renderer.fill_quad(
            renderer::Quad {
                bounds,
                border: outline(
                    line,
                    t.shape.field_border_width,
                    if self.look.inline { t.shape.secondary } else { t.shape.primary },
                ),
                ..renderer::Quad::default()
            },
            fill.map(bg).unwrap_or(Background::Color(Color::TRANSPARENT)),
        );
        let visible = self.hint_visible(state);
        for (i, ((child, state), l)) in self.children.iter().zip(&tree.children).zip(layout.children()).enumerate() {
            if i == 1 && !visible {
                continue;
            }
            child.as_widget().draw(state, renderer, theme, style, l, cursor, viewport);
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
        let visible = self.hint_visible(tree.state.downcast_ref::<State>());
        for (i, ((child, state), l)) in self.children.iter().zip(&tree.children).zip(layout.children()).enumerate() {
            if i == 1 && !visible {
                continue;
            }
            let it = child.as_widget().mouse_interaction(state, l, cursor, viewport, renderer);
            if it != mouse::Interaction::None {
                return it;
            }
        }
        if cursor.is_over(layout.bounds()) && !self.look.disabled { self.interaction } else { mouse::Interaction::None }
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        operation.container(None, layout.bounds());
        operation.traverse(&mut |operation| {
            self.children
                .iter_mut()
                .zip(&mut tree.children)
                .zip(layout.children())
                .for_each(|((child, state), l)| child.as_widget_mut().operate(state, l, renderer, operation));
        });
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

impl<'a, Message: Clone + 'a> From<Frame<'a, Message>> for Element<'a, Message> {
    fn from(f: Frame<'a, Message>) -> Self {
        Element::new(f)
    }
}

// ---------------------------------------------------------------------------
// Dropping messages
// ---------------------------------------------------------------------------

/// `Element::map` that may drop a message: a read-only text input still
/// selects and copies but its edits go nowhere; a stepper passes on a typed
/// number only when it parses and is in range. For leaf widgets (no overlay).
pub(crate) struct FilterMap<'a, A, B> {
    content: Element<'a, A>,
    f: Box<dyn Fn(A) -> Option<B> + 'a>,
}

pub(crate) fn filter_map<'a, A: 'a, B: 'a>(
    content: impl Into<Element<'a, A>>,
    f: impl Fn(A) -> Option<B> + 'a,
) -> Element<'a, B> {
    Element::new(FilterMap { content: content.into(), f: Box::new(f) })
}

impl<'a, A: 'a, B: 'a> Widget<B, Theme, Renderer> for FilterMap<'a, A, B> {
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
        self.content.as_widget().size()
    }
    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }
    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        self.content.as_widget_mut().layout(tree, renderer, limits)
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
        self.content.as_widget().draw(tree, renderer, theme, style, layout, cursor, viewport);
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, B>,
        viewport: &Rectangle,
    ) {
        let mut local = Vec::new();
        {
            let mut sub = Shell::new(&mut local);
            self.content.as_widget_mut().update(tree, event, layout, cursor, renderer, clipboard, &mut sub, viewport);
            if sub.is_event_captured() {
                shell.capture_event();
            }
            shell.request_redraw_at(sub.redraw_request());
            if sub.is_layout_invalid() {
                shell.invalidate_layout();
            }
            if sub.are_widgets_invalid() {
                shell.invalidate_widgets();
            }
            shell.input_method_mut().merge(sub.input_method());
        }
        for m in local {
            if let Some(b) = (self.f)(m) {
                shell.publish(b);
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
        self.content.as_widget().mouse_interaction(tree, layout, cursor, viewport, renderer)
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        self.content.as_widget_mut().operate(tree, layout, renderer, operation);
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_bare_box_draws_nothing_in_any_state() {
        let c = crate::theme::tokens().color;
        let look = Look { bare: true, ..Look::default() };
        for (hovered, focused) in [(false, false), (true, false), (false, true), (true, true)] {
            assert_eq!(paint(&c, look, hovered, focused), (None, ewe_tokens::Rgba::TRANSPARENT));
        }
    }
    use super::*;

    fn colors() -> ewe_tokens::Colors {
        ewe_tokens::Tokens::ewe_dark().color
    }

    #[test]
    fn the_box_follows_the_css_cascade() {
        let c = colors();
        let l = Look::default();
        assert_eq!(paint(&c, l, false, false), (Some(c.surface_sunken), c.border_strong));
        assert_eq!(paint(&c, l, true, false).1, c.text_muted);
        assert_eq!(paint(&c, l, true, true).1, c.focus_ring);
        // error beats focus, disabled beats error, read-only beats everything
        assert_eq!(paint(&c, Look { error: true, ..l }, false, true).1, c.danger);
        assert_eq!(
            paint(&c, Look { error: true, disabled: true, ..l }, true, false),
            (Some(c.surface_raised), c.border_subtle)
        );
        assert_eq!(paint(&c, Look { read_only: true, ..l }, true, true), (None, c.border_subtle));
        // the recording shortcut: focus ring on the accent wash
        assert_eq!(
            paint(&c, Look { active: true, accent_fill: true, ..l }, false, false),
            (Some(c.accent_subtle), c.focus_ring)
        );
    }

    #[test]
    fn a_borderless_field_outlines_only_focus_and_errors() {
        let c = colors();
        let b = Look { borderless: true, ..Look::default() };
        let none = ewe_tokens::Rgba::TRANSPARENT;
        assert_eq!(paint(&c, b, false, false), (Some(c.surface_sunken), none), "sunken, no outline");
        assert_eq!(paint(&c, b, true, false), (Some(c.surface_sunken), none), "no hover outline either");
        assert_eq!(paint(&c, b, true, true).1, c.focus_ring, "the focus ring stays");
        assert_eq!(paint(&c, Look { error: true, ..b }, false, false).1, c.danger, "so does an error");
        assert_eq!(paint(&c, Look { disabled: true, ..b }, false, false), (Some(c.surface_raised), none));
    }

    #[test]
    fn field_sizes_match_the_card() {
        crate::theme::set(ewe_tokens::Tokens::ewe_dark().clone());
        let heights: Vec<f32> = [ControlSize::Sm, ControlSize::Md, ControlSize::Lg, ControlSize::Xl, ControlSize::Xxl]
            .iter()
            .map(|s| s.field().height)
            .collect();
        assert_eq!(heights, [24.0, 28.0, 32.0, 40.0, 48.0]);
        assert_eq!(ControlSize::Sm.field().padding_x, 4.0);
        assert_eq!(ControlSize::Xl.field().padding_x, 12.0);
        assert_eq!(ControlSize::Xxl.field().icon, 20.0);
    }
}
