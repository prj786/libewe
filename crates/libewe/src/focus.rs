//! Keyboard focus for every control: the focus ring, Tab order, Enter/Space
//! activation and arrow-key groups.
//!
//! Upstream iced 0.14 lets only `text_input` and `text_editor` take keyboard
//! focus. The design system wants every control reachable with Tab, activated
//! with Enter or Space, and framed by a 1px `focus-ring` outline — shown for
//! keyboard focus only ("focus-visible"). This module adds that as a layer
//! around any element:
//!
//! ```ignore
//! use ewe::focus::{self, Ring};
//! focus::focusable(iced_button).on_activate(Message::Install)          // Tab + Enter/Space
//! focus::focusable(row_button).ring(Ring::Inside).radius(t.shape.secondary)
//! focus::group(column_of_items).axis(focus::Axis::Vertical)          // Up/Down inside
//! focus::group(segments).axis(focus::Axis::Horizontal).on_move(Message::Segment)
//! focus::scope(view)              // Tab, Shift+Tab, Escape — the runtime adds it
//! focus::to(id)                   // a Task: focus the control with this id
//! ```
//!
//! - [`focusable`] wraps a control. It keeps `focused` and `visible` in its tree
//!   state, reports itself to iced's focus operations (`focus_next`,
//!   `focus(id)`, `unfocus` …) and draws the ring. Focus from an operation (Tab,
//!   `focus::to`) shows the ring; a mouse press focuses silently; a press
//!   elsewhere unfocuses.
//! - [`scope`] handles Tab / Shift+Tab (wrapping at the ends) and Escape for
//!   its subtree, in tree order, text fields included. [`crate::app::run`]
//!   wraps the app's view in one.
//! - [`group`] moves focus with the arrow keys (and Home/End) among the
//!   focusables inside it — a side navigation, a list picker, a radio group.
//! - **Focus stays in view.** When a key moves focus to a control inside a
//!   `scrollable` (or a virtual list), the innermost scrollable around it
//!   scrolls the least that shows the control whole — the scope does it after
//!   every key press that moved focus, [`to`], [`next`] and [`previous`] do it
//!   as tasks, and [`reveal`] does it alone.
//!
//! Ring geometry follows `bundle.css`: `outline: focus-width solid focus-ring`
//! with `outline-offset: border-width-1` ([`Ring::Outside`], buttons, switches)
//! or `-border-width-1` ([`Ring::Inside`], nav items, list rows, menu items).

#![warn(missing_docs)]

use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer::{self, Quad};
use iced::advanced::widget::operation::{self, Focusable as FocusableState, Operation};
use iced::advanced::widget::{self, Id, Tree, tree};
use iced::advanced::{Clipboard, Shell, Widget, overlay};
use iced::keyboard::key::Named;
use iced::keyboard::{self, Key};
use iced::{Background, Border, Color, Event, Length, Rectangle, Size, Task, Vector, border, mouse, touch};

use crate::theme::{self, Theme};
use crate::{Element, Renderer};

// ---------------------------------------------------------------------------
// Ring
// ---------------------------------------------------------------------------

/// Where the focus ring sits relative to the control's edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Ring {
    /// 1px outside the control (`outline-offset: 1px`): buttons, switches,
    /// checkboxes, cards, tabs.
    #[default]
    Outside,
    /// On the control's edge, inside it (`outline-offset: -1px`): nav items,
    /// list rows, menu items — things that sit flush in a well.
    Inside,
    /// No ring (the control draws its own focused look, like a text field).
    None,
}

/// Draw the focus ring around `bounds` with the theme's `focus-ring` colour and
/// `focus-width`, for a control with corner `radius`.
pub fn draw_ring(renderer: &mut Renderer, theme: &Theme, bounds: Rectangle, ring: Ring, radius: f32) {
    use iced::advanced::Renderer as _;
    let t = theme.tokens();
    let width = t.shape.focus_width;
    let offset = match ring {
        Ring::Outside => t.shape.border_1,
        Ring::Inside => -t.shape.border_1,
        Ring::None => return,
    };
    // The outline's outer edge is `offset + width` beyond the control's edge;
    // iced draws a quad's border inside the quad, so grow the quad by that much.
    let grow = offset + width;
    let quad = Rectangle {
        x: bounds.x - grow,
        y: bounds.y - grow,
        width: bounds.width + 2.0 * grow,
        height: bounds.height + 2.0 * grow,
    };
    renderer.fill_quad(
        Quad {
            bounds: quad,
            border: Border {
                color: theme::color(t.color.focus_ring),
                width,
                radius: border::radius((radius + grow).max(0.0)),
            },
            shadow: Default::default(),
            snap: true,
        },
        Background::Color(Color::TRANSPARENT),
    );
}

// ---------------------------------------------------------------------------
// Focusable
// ---------------------------------------------------------------------------

/// The focus state kept in the widget tree.
#[derive(Debug, Clone, Copy, Default)]
pub struct State {
    /// The control has keyboard focus: Enter and Space activate it.
    pub focused: bool,
    /// Focus came from the keyboard (or a focus task): the ring is drawn.
    pub visible: bool,
}

impl FocusableState for State {
    fn is_focused(&self) -> bool {
        self.focused
    }
    fn focus(&mut self) {
        self.focused = true;
        self.visible = true;
    }
    fn unfocus(&mut self) {
        self.focused = false;
        self.visible = false;
    }
}

/// A control that can take keyboard focus. Build with [`focusable`].
pub struct Focusable<'a, Message> {
    content: Element<'a, Message>,
    on_activate: Option<Message>,
    ring: Ring,
    radius: Option<f32>,
    id: Option<Id>,
    autofocus: bool,
}

/// Make `content` focusable. Without [`Focusable::on_activate`] it is disabled:
/// skipped by Tab and never drawn with a ring.
pub fn focusable<'a, Message>(content: impl Into<Element<'a, Message>>) -> Focusable<'a, Message> {
    Focusable {
        content: content.into(),
        on_activate: None,
        ring: Ring::Outside,
        radius: None,
        id: None,
        autofocus: false,
    }
}

impl<'a, Message: Clone + 'a> Focusable<'a, Message> {
    /// The message Enter and Space send. Usually the control's own `on_press`.
    pub fn on_activate(mut self, message: Message) -> Self {
        self.on_activate = Some(message);
        self
    }
    /// Like [`Focusable::on_activate`]; `None` = Enter and Space do nothing.
    pub fn on_activate_maybe(mut self, message: Option<Message>) -> Self {
        self.on_activate = message;
        self
    }
    /// Where the ring sits. Defaults to [`Ring::Outside`].
    pub fn ring(mut self, ring: Ring) -> Self {
        self.ring = ring;
        self
    }
    /// The control's corner radius, so the ring follows it. Defaults to `primary`.
    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = Some(radius);
        self
    }
    /// An id for [`to`] and iced's `operation::focus`.
    pub fn id(mut self, id: impl Into<Id>) -> Self {
        self.id = Some(id.into());
        self
    }
    /// Start focused, ring shown, the first time the control appears (a
    /// dialog's default action, a demo). At most one per view.
    pub fn autofocus(mut self, autofocus: bool) -> Self {
        self.autofocus = autofocus;
        self
    }
}

fn is_activation(key: &Key) -> bool {
    matches!(key, Key::Named(Named::Enter) | Key::Named(Named::Space)) || matches!(key, Key::Character(c) if c == " ")
}

impl<'a, Message: Clone + 'a> Widget<Message, Theme, Renderer> for Focusable<'a, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State { focused: self.autofocus, visible: self.autofocus })
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        // A focused control that just went inert (a stepper's "+" at its
        // maximum, a button turned `loading`) keeps focus: it is still a Tab stop
        // until focus moves on, so the next Tab continues from here instead of
        // starting over at the first control. It only cannot be activated.
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let child = self.content.as_widget_mut().layout(&mut tree.children[0], renderer, limits);
        layout::Node::with_children(child.size(), vec![child])
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        let state = tree.state.downcast_mut::<State>();
        if self.on_activate.is_some() || state.focused {
            operation.focusable(self.id.as_ref(), layout.bounds(), state);
        }
        operation.traverse(&mut |operation| {
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                layout.children().next().unwrap(),
                renderer,
                operation,
            );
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
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout.children().next().unwrap(),
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );

        let state = tree.state.downcast_mut::<State>();
        let enabled = self.on_activate.is_some();
        match event {
            // A pointer press focuses silently (no ring); a press elsewhere unfocuses.
            Event::Mouse(mouse::Event::ButtonPressed(_)) | Event::Touch(touch::Event::FingerPressed { .. }) => {
                let was_visible = state.visible;
                if enabled && cursor.is_over(layout.bounds()) {
                    state.focused = true;
                    state.visible = false;
                } else if state.focused {
                    state.unfocus();
                }
                if was_visible {
                    shell.request_redraw();
                }
            }
            Event::Keyboard(keyboard::Event::KeyPressed { key, .. })
                if enabled && state.focused && !shell.is_event_captured() && is_activation(key) =>
            {
                if let Some(message) = &self.on_activate {
                    shell.publish(message.clone());
                }
                shell.capture_event();
            }
            _ => {}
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
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout.children().next().unwrap(),
            cursor,
            viewport,
        );
        let state = tree.state.downcast_ref::<State>();
        if state.focused && state.visible {
            let radius = self.radius.unwrap_or_else(|| theme.tokens().shape.primary);
            draw_ring(renderer, theme, layout.bounds(), self.ring, radius);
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
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout.children().next().unwrap(),
            cursor,
            viewport,
            renderer,
        )
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout.children().next().unwrap(),
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: Clone + 'a> From<Focusable<'a, Message>> for Element<'a, Message> {
    fn from(f: Focusable<'a, Message>) -> Self {
        Element::new(f)
    }
}

// ---------------------------------------------------------------------------
// Operations on a subtree
// ---------------------------------------------------------------------------

/// Counts the focusables under a widget and finds the focused one.
#[derive(Default)]
struct Survey {
    total: usize,
    focused: Option<usize>,
}

impl Operation for Survey {
    fn focusable(&mut self, _id: Option<&Id>, _bounds: Rectangle, state: &mut dyn FocusableState) {
        if state.is_focused() {
            self.focused = Some(self.total);
        }
        self.total += 1;
    }
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }
}

/// Focuses the `target`th focusable and unfocuses every other one.
struct FocusIndex {
    target: usize,
    current: usize,
}

impl Operation for FocusIndex {
    fn focusable(&mut self, _id: Option<&Id>, _bounds: Rectangle, state: &mut dyn FocusableState) {
        if self.current == self.target {
            state.focus();
        } else if state.is_focused() {
            state.unfocus();
        }
        self.current += 1;
    }
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }
}

/// Unfocuses every focusable.
struct Unfocus;

impl Operation for Unfocus {
    fn focusable(&mut self, _id: Option<&Id>, _bounds: Rectangle, state: &mut dyn FocusableState) {
        state.unfocus();
    }
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }
}

/// Which way a key moves focus in a sequence of `total` items.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Move {
    Next,
    Previous,
    First,
    Last,
}

impl Move {
    fn target(self, focused: Option<usize>, total: usize) -> Option<usize> {
        if total == 0 {
            return None;
        }
        Some(match (self, focused) {
            (Move::First, _) | (Move::Next, None) => 0,
            (Move::Last, _) | (Move::Previous, None) => total - 1,
            (Move::Next, Some(i)) => (i + 1) % total,
            (Move::Previous, Some(i)) => (i + total - 1) % total,
        })
    }
}

fn operate_child<Message>(
    content: &mut Element<'_, Message>,
    tree: &mut Tree,
    layout: Layout<'_>,
    renderer: &Renderer,
    operation: &mut dyn Operation,
) {
    content.as_widget_mut().operate(&mut tree.children[0], layout.children().next().unwrap(), renderer, operation);
}

/// Move focus within `content`. Returns the new index, if focus moved.
fn move_focus<Message>(
    content: &mut Element<'_, Message>,
    tree: &mut Tree,
    layout: Layout<'_>,
    renderer: &Renderer,
    direction: Move,
    only_when_inside: bool,
) -> Option<usize> {
    let mut survey = Survey::default();
    operate_child(content, tree, layout, renderer, &mut survey);
    if only_when_inside && survey.focused.is_none() {
        return None;
    }
    let target = direction.target(survey.focused, survey.total)?;
    operate_child(content, tree, layout, renderer, &mut FocusIndex { target, current: 0 });
    Some(target)
}

/// Which focusable (in tree order) has focus.
fn focused_index<Message>(
    content: &mut Element<'_, Message>,
    tree: &mut Tree,
    layout: Layout<'_>,
    renderer: &Renderer,
) -> Option<usize> {
    let mut survey = Survey::default();
    operate_child(content, tree, layout, renderer, &mut survey);
    survey.focused
}

// ---------------------------------------------------------------------------
// Reveal: scroll the focused control into view
// ---------------------------------------------------------------------------

/// A scrollable met on the way to the focused control, as iced reports it:
/// `content` is its content laid out unscrolled at the scrollable's origin and
/// `translation` the current scroll — the focusables inside report their bounds
/// in those unscrolled coordinates.
#[derive(Debug, Clone, Copy)]
struct Seen {
    bounds: Rectangle,
    content: Rectangle,
    translation: Vector,
}

impl Seen {
    /// How much further to scroll so `target` (unscrolled) is whole in view, if
    /// `target` lies in this scrollable's content at all.
    fn delta_to_show(&self, target: Rectangle) -> Option<Vector> {
        if !self.content.contains(target.position()) {
            return None;
        }
        let axis = |t0: f32, t1: f32, view: f32, scroll: f32| -> f32 {
            let (start, end) = (t0 - scroll, t1 - scroll);
            if start < 0.0 {
                start
            } else if end > view {
                (end - view).min(start)
            } else {
                0.0
            }
        };
        let rel = Rectangle { x: target.x - self.content.x, y: target.y - self.content.y, ..target };
        Some(Vector::new(
            axis(rel.x, rel.x + rel.width, self.bounds.width, self.translation.x),
            axis(rel.y, rel.y + rel.height, self.bounds.height, self.translation.y),
        ))
    }
}

/// Pass one: find the focused control and the scrollables before it.
#[derive(Default)]
struct FindFocused {
    seen: Vec<Seen>,
    focused: Option<(Rectangle, usize)>,
}

impl FindFocused {
    /// The innermost scrollable holding the focused control, and the scroll
    /// that shows it: `(which scrollable in traversal order, delta)`.
    fn plan(&self) -> Option<(usize, Vector)> {
        let (target, before) = self.focused?;
        self.seen[..before].iter().enumerate().rev().find_map(|(n, s)| {
            let d = s.delta_to_show(target)?;
            (d != Vector::ZERO).then_some((n, d))
        })
    }
}

impl<T> Operation<T> for FindFocused {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<T>)) {
        operate(self);
    }
    fn scrollable(
        &mut self,
        _id: Option<&Id>,
        bounds: Rectangle,
        content: Rectangle,
        translation: Vector,
        _state: &mut dyn operation::Scrollable,
    ) {
        self.seen.push(Seen { bounds, content, translation });
    }
    fn focusable(&mut self, _id: Option<&Id>, bounds: Rectangle, state: &mut dyn FocusableState) {
        if state.is_focused() && self.focused.is_none() {
            self.focused = Some((bounds, self.seen.len()));
        }
    }
    fn finish(&self) -> operation::Outcome<T> {
        match self.plan() {
            Some((nth, delta)) => operation::Outcome::Chain(Box::new(ScrollNth { nth, delta, seen: 0 })),
            None => operation::Outcome::None,
        }
    }
}

/// Pass two: scroll the `nth` scrollable by `delta`.
struct ScrollNth {
    nth: usize,
    delta: Vector,
    seen: usize,
}

impl<T> Operation<T> for ScrollNth {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<T>)) {
        operate(self);
    }
    fn scrollable(
        &mut self,
        _id: Option<&Id>,
        bounds: Rectangle,
        content: Rectangle,
        _translation: Vector,
        state: &mut dyn operation::Scrollable,
    ) {
        if self.seen == self.nth {
            state.scroll_by(
                operation::scrollable::AbsoluteOffset { x: self.delta.x, y: self.delta.y },
                bounds,
                content,
            );
        }
        self.seen += 1;
    }
}

/// Scroll the focused control into view inside `content`, now. Returns whether
/// anything scrolled.
fn reveal_in<Message>(
    content: &mut Element<'_, Message>,
    tree: &mut Tree,
    layout: Layout<'_>,
    renderer: &Renderer,
) -> bool {
    let mut find = FindFocused::default();
    operate_child(content, tree, layout, renderer, &mut find);
    let Some((nth, delta)) = find.plan() else { return false };
    operate_child(content, tree, layout, renderer, &mut ScrollNth { nth, delta, seen: 0 });
    true
}

// ---------------------------------------------------------------------------
// Scope: Tab, Shift+Tab, Escape
// ---------------------------------------------------------------------------

/// A focus scope. Build with [`scope`].
pub struct Scope<'a, Message> {
    content: Element<'a, Message>,
}

/// Tab and Shift+Tab move focus through every focusable in `content` (text
/// fields included), wrapping at the ends; Escape clears focus. The runtime
/// wraps the app's view in one — nest another only for a modal that must trap
/// Tab (its keys are handled first and captured, so the outer scope stays out).
pub fn scope<'a, Message>(content: impl Into<Element<'a, Message>>) -> Scope<'a, Message> {
    Scope { content: content.into() }
}

impl<'a, Message: 'a> Widget<Message, Theme, Renderer> for Scope<'a, Message> {
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }
    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }
    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let child = self.content.as_widget_mut().layout(&mut tree.children[0], renderer, limits);
        layout::Node::with_children(child.size(), vec![child])
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        operation.traverse(&mut |operation| operate_child(&mut self.content, tree, layout, renderer, operation));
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
        let is_key = matches!(event, Event::Keyboard(keyboard::Event::KeyPressed { .. }));
        let before = is_key.then(|| focused_index(&mut self.content, tree, layout, renderer));
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout.children().next().unwrap(),
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        if let Some(before) = before {
            // a key inside moved focus (a group's arrow, a menu): keep it in view
            if focused_index(&mut self.content, tree, layout, renderer) != before
                && reveal_in(&mut self.content, tree, layout, renderer)
            {
                shell.request_redraw();
            }
        }
        if shell.is_event_captured() {
            return;
        }
        let Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) = event else {
            return;
        };
        match key {
            Key::Named(Named::Tab) => {
                let direction = if modifiers.shift() { Move::Previous } else { Move::Next };
                if move_focus(&mut self.content, tree, layout, renderer, direction, false).is_some() {
                    reveal_in(&mut self.content, tree, layout, renderer);
                    shell.request_redraw();
                }
                shell.capture_event();
            }
            Key::Named(Named::Escape) => {
                let mut survey = Survey::default();
                operate_child(&mut self.content, tree, layout, renderer, &mut survey);
                if survey.focused.is_some() {
                    operate_child(&mut self.content, tree, layout, renderer, &mut Unfocus);
                    shell.request_redraw();
                    shell.capture_event();
                }
            }
            _ => {}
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
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout.children().next().unwrap(),
            cursor,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout.children().next().unwrap(),
            cursor,
            viewport,
            renderer,
        )
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout.children().next().unwrap(),
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: 'a> From<Scope<'a, Message>> for Element<'a, Message> {
    fn from(s: Scope<'a, Message>) -> Self {
        Element::new(s)
    }
}

// ---------------------------------------------------------------------------
// Group: arrow keys
// ---------------------------------------------------------------------------

/// Which arrow keys a [`Group`] answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Axis {
    /// Up and Down: side navigation, lists, menus.
    #[default]
    Vertical,
    /// Left and Right: segmented controls, radio groups, tabs.
    Horizontal,
    /// Both pairs: grids.
    Both,
}

/// A roving focus group. Build with [`group`].
pub struct Group<'a, Message> {
    content: Element<'a, Message>,
    axis: Axis,
    on_move: Option<Box<dyn Fn(usize) -> Option<Message> + 'a>>,
}

/// Arrow keys (and Home/End) move focus among the focusables inside `content`,
/// wrapping at the ends, when one of them is focused. Tab still enters and
/// leaves the group as usual.
pub fn group<'a, Message>(content: impl Into<Element<'a, Message>>) -> Group<'a, Message> {
    Group { content: content.into(), axis: Axis::Vertical, on_move: None }
}

impl<'a, Message: 'a> Group<'a, Message> {
    /// Which arrow keys move focus. Defaults to [`Axis::Vertical`].
    pub fn axis(mut self, axis: Axis) -> Self {
        self.axis = axis;
        self
    }
    /// Sent with the index (in tree order) of the item focus moved to — for
    /// radio groups, segmented controls and tabs, where selection follows focus.
    pub fn on_move(mut self, f: impl Fn(usize) -> Message + 'a) -> Self {
        self.on_move = Some(Box::new(move |i| Some(f(i))));
        self
    }
    /// Like [`Group::on_move`], for groups where some stops only take focus
    /// (`None`: focus moves, nothing is sent).
    pub fn on_move_maybe(mut self, f: impl Fn(usize) -> Option<Message> + 'a) -> Self {
        self.on_move = Some(Box::new(f));
        self
    }

    fn direction(&self, key: &Key) -> Option<Move> {
        let vertical = matches!(self.axis, Axis::Vertical | Axis::Both);
        let horizontal = matches!(self.axis, Axis::Horizontal | Axis::Both);
        match key {
            Key::Named(Named::ArrowDown) if vertical => Some(Move::Next),
            Key::Named(Named::ArrowUp) if vertical => Some(Move::Previous),
            Key::Named(Named::ArrowRight) if horizontal => Some(Move::Next),
            Key::Named(Named::ArrowLeft) if horizontal => Some(Move::Previous),
            Key::Named(Named::Home) => Some(Move::First),
            Key::Named(Named::End) => Some(Move::Last),
            _ => None,
        }
    }
}

impl<'a, Message: 'a> Widget<Message, Theme, Renderer> for Group<'a, Message> {
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }
    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }
    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let child = self.content.as_widget_mut().layout(&mut tree.children[0], renderer, limits);
        layout::Node::with_children(child.size(), vec![child])
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        operation.traverse(&mut |operation| operate_child(&mut self.content, tree, layout, renderer, operation));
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
            layout.children().next().unwrap(),
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        if shell.is_event_captured() {
            return;
        }
        let Event::Keyboard(keyboard::Event::KeyPressed { key, .. }) = event else {
            return;
        };
        let Some(direction) = self.direction(key) else {
            return;
        };
        if let Some(index) = move_focus(&mut self.content, tree, layout, renderer, direction, true) {
            if let Some(m) = self.on_move.as_ref().and_then(|f| f(index)) {
                shell.publish(m);
            }
            reveal_in(&mut self.content, tree, layout, renderer);
            shell.request_redraw();
            shell.capture_event();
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
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout.children().next().unwrap(),
            cursor,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout.children().next().unwrap(),
            cursor,
            viewport,
            renderer,
        )
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout.children().next().unwrap(),
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: 'a> From<Group<'a, Message>> for Element<'a, Message> {
    fn from(g: Group<'a, Message>) -> Self {
        Element::new(g)
    }
}

// ---------------------------------------------------------------------------
// Tasks
// ---------------------------------------------------------------------------

/// Focus the next focusable in the window (what Tab does), scrolled into view.
pub fn next<Message: Send + 'static>() -> Task<Message> {
    widget::operate(operation::focusable::focus_next()).chain(reveal())
}

/// Focus the previous focusable in the window (what Shift+Tab does), scrolled
/// into view.
pub fn previous<Message: Send + 'static>() -> Task<Message> {
    widget::operate(operation::focusable::focus_previous()).chain(reveal())
}

/// Focus the control with `id` (a search field when a view opens, a dialog's
/// default button), ring shown, scrolled into view.
pub fn to<Message: Send + 'static>(id: impl Into<Id>) -> Task<Message> {
    widget::operate(operation::focusable::focus(id.into())).chain(reveal())
}

/// Scroll the focused control into view: the innermost scrollable around it
/// moves the least that shows it whole. The scope does this after every key
/// that moves focus; call it after focus moved some other way.
pub fn reveal<Message: Send + 'static>() -> Task<Message> {
    widget::operate(FindFocused::default())
}

/// Clear keyboard focus everywhere (what Escape does).
pub fn clear<Message: Send + 'static>() -> Task<Message> {
    widget::operate(operation::focusable::unfocus())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_wrap_and_enter_from_either_end() {
        assert_eq!(Move::Next.target(None, 3), Some(0));
        assert_eq!(Move::Previous.target(None, 3), Some(2));
        assert_eq!(Move::Next.target(Some(2), 3), Some(0));
        assert_eq!(Move::Previous.target(Some(0), 3), Some(2));
        assert_eq!(Move::First.target(Some(1), 3), Some(0));
        assert_eq!(Move::Last.target(Some(1), 3), Some(2));
        assert_eq!(Move::Next.target(None, 0), None);
    }

    #[test]
    fn a_scrollable_scrolls_the_least_that_shows_the_focused_control() {
        // a 300px tall scrollable at y=100 showing 1000px of content, scrolled 200px
        let seen = Seen {
            bounds: Rectangle::new(iced::Point::new(0.0, 100.0), Size::new(400.0, 300.0)),
            content: Rectangle::new(iced::Point::new(0.0, 100.0), Size::new(400.0, 1000.0)),
            translation: Vector::new(0.0, 200.0),
        };
        let at = |y: f32, h: f32| Rectangle::new(iced::Point::new(10.0, 100.0 + y), Size::new(100.0, h));
        assert_eq!(seen.delta_to_show(at(250.0, 32.0)), Some(Vector::ZERO), "in view: nothing to do");
        assert_eq!(seen.delta_to_show(at(150.0, 32.0)), Some(Vector::new(0.0, -50.0)), "above: scroll up to its top");
        assert_eq!(seen.delta_to_show(at(600.0, 32.0)), Some(Vector::new(0.0, 132.0)), "below: its bottom to the edge");
        assert_eq!(
            seen.delta_to_show(at(300.0, 500.0)),
            Some(Vector::new(0.0, 100.0)),
            "taller than the view: show its top"
        );
        assert_eq!(
            seen.delta_to_show(Rectangle::new(iced::Point::new(10.0, 50.0), Size::new(10.0, 10.0))),
            None,
            "not inside"
        );

        let mut find = FindFocused { seen: vec![seen, seen], focused: Some((at(600.0, 32.0), 2)) };
        assert_eq!(find.plan(), Some((1, Vector::new(0.0, 132.0))), "the innermost scrollable before it");
        find.focused = Some((at(250.0, 32.0), 2));
        assert_eq!(find.plan(), None, "already visible: no second pass");
        find.focused = Some((at(600.0, 32.0), 0));
        assert_eq!(find.plan(), None, "a control before any scrollable is not inside one");
    }

    #[test]
    fn space_and_enter_activate() {
        assert!(is_activation(&Key::Named(Named::Enter)));
        assert!(is_activation(&Key::Named(Named::Space)));
        assert!(is_activation(&Key::Character(" ".into())));
        assert!(!is_activation(&Key::Named(Named::Tab)));
    }
}
