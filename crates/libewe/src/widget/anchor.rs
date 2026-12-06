//! Anchored overlays: the machinery under Menu buttons, Context menus,
//! Popovers and the Date picker (`Menu` and `Popover` cards, "Behavior").
//!
//! An `Anchored` widget draws its *target* in place (a button, a field, any
//! content) and, while open, an overlay next to it. Overlays are real iced
//! overlays: they are drawn above everything, escape scrollables and are not
//! clipped by them, and get events first.
//!
//! - **Placement:** `space-xs` from the anchor, below it by default, start
//!   aligned; it flips above (or to the other side) when it would leave the
//!   window, and is clamped `space-xs` inside the window edges ([`place`]).
//! - **Closing:** Esc, a click outside, or — for menus and pickers — any
//!   message the content publishes (choosing an item closes the whole menu).
//! - **Open state** is either the widget's own (a trigger that toggles it, a
//!   right-click) or the app's (`with_popover(anchor, Some(popover))`,
//!   `menu_at(base, Some((at, menu)))`).

use std::time::Instant;

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::operation::Focusable as FocusableState;
use iced::advanced::widget::{Id, Operation, Tree, tree};
use iced::advanced::{Clipboard, Overlay, Shell, Widget, mouse, overlay, renderer};
use iced::keyboard::{self, key};
use iced::{Background, Color, Event, Length, Point, Rectangle, Size, Vector};

use crate::theme::{self, Theme, outline};
use crate::widget::menu::{self, BuiltMenu, MenuOverlay};
use crate::{Element, Renderer};

/// Where an anchored overlay opens before it flips to stay inside the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Placement {
    /// Under the anchor, start-aligned (menus, popovers, pickers). The default.
    #[default]
    Below,
    /// Under the anchor, end-aligned: a row's ⋯ menu at the end of the row
    /// opens back over the row, not out past it (start-aligned when that
    /// would cross the window's start edge).
    BelowEnd,
    /// Above the anchor (a menu from a bottom bar).
    Above,
    /// To the right, top-aligned (submenus).
    Right,
    /// To the left, top-aligned.
    Left,
}

/// The top-left corner of an overlay of `size` next to `anchor` inside a
/// `window`, `gap` away from the anchor and at least `margin` from the edges.
/// Flips to the opposite side when the preferred one has no room and the other
/// has more.
pub fn place(anchor: Rectangle, size: Size, window: Size, placement: Placement, gap: f32, margin: f32) -> Point {
    let below = anchor.y + anchor.height + gap;
    let above = anchor.y - gap - size.height;
    let right = anchor.x + anchor.width + gap;
    let left = anchor.x - gap - size.width;
    let room_below = window.height - margin - below;
    let room_above = anchor.y - gap - margin;
    let room_right = window.width - margin - right;
    let room_left = anchor.x - gap - margin;

    let (x, y) = match placement {
        Placement::Below | Placement::BelowEnd | Placement::Above => {
            let fits_below = room_below >= size.height;
            let fits_above = room_above >= size.height;
            let down = matches!(placement, Placement::Below | Placement::BelowEnd);
            let y = if down {
                if fits_below || (!fits_above && room_below >= room_above) { below } else { above }
            } else if fits_above || (!fits_below && room_above > room_below) {
                above
            } else {
                below
            };
            let start = anchor.x;
            let end = anchor.x + anchor.width - size.width;
            let x = if placement == Placement::BelowEnd {
                // end-aligned; start-aligned when that would cross the left edge
                if end >= margin { end } else { start }
            } else if anchor.x + size.width <= window.width - margin {
                // start-aligned; end-aligned when that would cross the right edge
                start
            } else {
                end
            };
            (x, y)
        }
        Placement::Right | Placement::Left => {
            let fits_right = room_right >= size.width;
            let fits_left = room_left >= size.width;
            let x = match placement {
                Placement::Right if fits_right || (!fits_left && room_right >= room_left) => right,
                Placement::Right => left,
                _ if fits_left || (!fits_right && room_left > room_right) => left,
                _ => right,
            };
            let y = if anchor.y + size.height <= window.height - margin {
                anchor.y
            } else {
                anchor.y + anchor.height - size.height
            };
            (x, y)
        }
    };
    let max_x = (window.width - margin - size.width).max(margin);
    let max_y = (window.height - margin - size.height).max(margin);
    Point::new(x.clamp(margin, max_x), y.clamp(margin, max_y))
}

/// What opens a menu or a popover: any element that publishes `()` when
/// pressed. [`Button`](crate::widget::button::Button) and
/// [`IconButton`](crate::widget::button::IconButton) convert directly (their
/// `on_press` is set for you); for anything else, build an `Element<'a, ()>`
/// that publishes `()`.
pub struct Trigger<'a>(pub(crate) Element<'a, ()>);

impl<'a> From<Element<'a, ()>> for Trigger<'a> {
    fn from(e: Element<'a, ()>) -> Self {
        Trigger(e)
    }
}

impl<'a> From<crate::widget::button::Button<'a, ()>> for Trigger<'a> {
    fn from(b: crate::widget::button::Button<'a, ()>) -> Self {
        Trigger(b.on_press(()).into())
    }
}

impl<'a> From<crate::widget::button::IconButton<'a, ()>> for Trigger<'a> {
    fn from(b: crate::widget::button::IconButton<'a, ()>) -> Self {
        Trigger(b.on_press(()).into())
    }
}

// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

/// One menu level's state (0 = the menu, 1 = its open submenu, …). Item
/// indices, not rows. Keyboard focus itself lives in the rows (the focus
/// layer's [`crate::focus::State`]).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Level {
    /// The item whose submenu is open.
    pub sub: Option<usize>,
    /// The pointer rests on a submenu item since…
    pub hover: Option<(usize, Instant)>,
    /// Just opened: clear stale focus at the next layout…
    pub fresh: bool,
    /// …and focus the first item (opened from the keyboard).
    pub focus_first: bool,
}

#[derive(Debug, Default)]
pub(crate) struct State {
    pub open: bool,
    /// Open at the last `overlay()` call (to notice an app-driven opening).
    pub was_open: bool,
    /// Opened from the keyboard (Enter or Space on the trigger).
    pub by_keyboard: bool,
    /// Where a context menu was asked for (content coordinates).
    pub at: Point,
    /// A layer (`menu_at`): where the last right press inside it landed…
    pub pressed: Option<Point>,
    /// …and what its menu is anchored to, fixed as it opens (content coordinates;
    /// a point has no size).
    pub anchor: Rectangle,
    pub levels: Vec<Level>,
}

impl State {
    fn reset_levels(&mut self, keyboard: bool) {
        self.levels.clear();
        self.levels.push(Level { fresh: true, focus_first: keyboard, ..Level::default() });
    }
}

/// How an overlay closes: the app's state (publish `on_close`) or the widget's.
pub(crate) struct Closer<'b, Message> {
    pub controlled: bool,
    pub on_close: Option<&'b Message>,
}

impl<Message> Clone for Closer<'_, Message> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<Message> Copy for Closer<'_, Message> {}

impl<Message: Clone> Closer<'_, Message> {
    pub fn close(&self, state: &mut State, shell: &mut Shell<'_, Message>) {
        if !self.controlled {
            state.open = false;
        }
        state.levels.clear();
        if let Some(m) = self.on_close {
            shell.publish(m.clone());
        }
        shell.invalidate_layout();
        shell.request_redraw();
    }
}

// ---------------------------------------------------------------------------
// The widget
// ---------------------------------------------------------------------------

pub(crate) enum Target<'a, Message> {
    /// Publishing `()` toggles the widget's own open state.
    Toggle(Element<'a, ()>),
    /// App content; the app says when the overlay is open.
    Plain(Element<'a, Message>),
    /// App content; a right-click inside opens the overlay at the pointer.
    Context(Element<'a, Message>),
    /// App content under a menu the app opens at a place (`menu_at`): the
    /// widget remembers where right presses land, the app says when it opens.
    Layer(Element<'a, Message>),
}

/// Where a layer's menu opens (`menu_at`).
#[derive(Debug, Clone, PartialEq)]
pub enum MenuAt {
    /// At the pointer: where the last right press inside the base landed —
    /// a row's own right-click handler asked for the menu. The middle of the
    /// base when there was none.
    Pointer,
    /// At a point of the base (the window's coordinates when the base is the
    /// window).
    Point(Point),
    /// Under the widget with this id (a `container(..).id(..)`, a field, any
    /// focusable), `space-xs` away like a menu button's menu: the Menu key at
    /// the selection. The middle of the base when it is not in view.
    Widget(Id),
}

pub(crate) enum Content<'a, Message> {
    Menu(BuiltMenu<'a, Message>),
    Plain(Element<'a, Message>),
}

pub(crate) struct Anchored<'a, Message> {
    pub target: Target<'a, Message>,
    pub content: Option<Content<'a, Message>>,
    /// `Some(open)`: the app decides.
    pub controlled: Option<bool>,
    pub on_open: Option<Message>,
    pub on_close: Option<Message>,
    pub placement: Placement,
    pub gap: f32,
    /// Menus and pickers: a message from inside closes the overlay.
    pub close_on_message: bool,
    /// A click outside closes (a popover with a form closes only with Esc).
    pub close_on_outside_click: bool,
    /// Draw a focus ring of this radius round the target while open (fields).
    pub ring_when_open: Option<f32>,
    /// When the content takes keyboard focus as it opens.
    pub focus_on_open: FocusOnOpen,
    /// Focusables to pass over when focus moves in (a popover's header close
    /// button): focus lands on the next one, or the first when there is none.
    pub focus_skip: usize,
    /// A layer's menu: where it opens.
    pub at: MenuAt,
}

/// When an opening overlay moves keyboard focus into its content (its first
/// focusable, ring shown). Menus: when opened from the keyboard. Popovers:
/// always ("focus moves into it when it opens").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum FocusOnOpen {
    #[default]
    Keyboard,
    Always,
}

impl<'a, Message> Anchored<'a, Message> {
    pub fn new(target: Target<'a, Message>, content: Option<Content<'a, Message>>) -> Self {
        Anchored {
            target,
            content,
            controlled: None,
            on_open: None,
            on_close: None,
            placement: Placement::Below,
            gap: theme::tokens().size.space_xs,
            close_on_message: false,
            close_on_outside_click: true,
            ring_when_open: None,
            focus_on_open: FocusOnOpen::Keyboard,
            focus_skip: 0,
            at: MenuAt::Pointer,
        }
    }

    fn is_open(&self, state: &State) -> bool {
        self.content.is_some() && self.controlled.unwrap_or(state.open)
    }
}

impl<'a, Message: Clone + 'a> From<Anchored<'a, Message>> for Element<'a, Message> {
    fn from(a: Anchored<'a, Message>) -> Self {
        Element::new(a)
    }
}

fn content_tree<Message>(c: &Content<'_, Message>) -> Tree {
    match c {
        Content::Menu(m) => menu::tree_of(m),
        Content::Plain(e) => Tree::new(e),
    }
}

/// Copy everything but the messages from a sub-shell into `to`.
pub(crate) fn forward<A, B>(from: &Shell<'_, A>, to: &mut Shell<'_, B>) {
    if from.is_event_captured() {
        to.capture_event();
    }
    to.request_redraw_at(from.redraw_request());
    if from.is_layout_invalid() {
        to.invalidate_layout();
    }
    if from.are_widgets_invalid() {
        to.invalidate_widgets();
    }
    to.request_input_method(from.input_method());
}

/// Update a `()` element; true when it published (was pressed).
#[allow(clippy::too_many_arguments)]
pub(crate) fn update_unit<Message>(
    el: &mut Element<'_, ()>,
    tree: &mut Tree,
    event: &Event,
    layout: Layout<'_>,
    cursor: mouse::Cursor,
    renderer: &Renderer,
    clipboard: &mut dyn Clipboard,
    shell: &mut Shell<'_, Message>,
    viewport: &Rectangle,
) -> bool {
    let mut units = Vec::new();
    {
        let mut local = Shell::new(&mut units);
        el.as_widget_mut().update(tree, event, layout, cursor, renderer, clipboard, &mut local, viewport);
        forward(&local, shell);
    }
    !units.is_empty()
}

fn is_key(event: &Event, named: key::Named) -> bool {
    matches!(event, Event::Keyboard(keyboard::Event::KeyPressed { key: keyboard::Key::Named(k), .. }) if *k == named)
}

impl<'a, Message: Clone + 'a> Widget<Message, Theme, Renderer> for Anchored<'a, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        let target = match &self.target {
            Target::Toggle(e) => Tree::new(e),
            Target::Plain(e) | Target::Context(e) | Target::Layer(e) => Tree::new(e),
        };
        let mut v = vec![target];
        if let Some(c) = &self.content {
            v.push(content_tree(c));
        }
        v
    }

    fn diff(&self, tree: &mut Tree) {
        if tree.children.is_empty() {
            tree.children = self.children();
            return;
        }
        match &self.target {
            Target::Toggle(e) => tree.children[0].diff(e),
            Target::Plain(e) | Target::Context(e) | Target::Layer(e) => tree.children[0].diff(e),
        }
        match &self.content {
            None => tree.children.truncate(1),
            Some(c) => {
                if tree.children.len() < 2 {
                    tree.children.push(content_tree(c));
                } else {
                    match c {
                        Content::Menu(m) => menu::diff_tree(&mut tree.children[1], m),
                        Content::Plain(e) => tree.children[1].diff(e),
                    }
                }
            }
        }
    }

    fn size(&self) -> Size<Length> {
        match &self.target {
            Target::Toggle(e) => e.as_widget().size(),
            Target::Plain(e) | Target::Context(e) | Target::Layer(e) => e.as_widget().size(),
        }
    }

    fn size_hint(&self) -> Size<Length> {
        match &self.target {
            Target::Toggle(e) => e.as_widget().size_hint(),
            Target::Plain(e) | Target::Context(e) | Target::Layer(e) => e.as_widget().size_hint(),
        }
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let t = &mut tree.children[0];
        match &mut self.target {
            Target::Toggle(e) => e.as_widget_mut().layout(t, renderer, limits),
            Target::Plain(e) | Target::Context(e) | Target::Layer(e) => e.as_widget_mut().layout(t, renderer, limits),
        }
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        let t = &mut tree.children[0];
        match &mut self.target {
            Target::Toggle(e) => e.as_widget_mut().operate(t, layout, renderer, operation),
            Target::Plain(e) | Target::Context(e) | Target::Layer(e) => {
                e.as_widget_mut().operate(t, layout, renderer, operation)
            }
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
        let Tree { state, children, .. } = tree;
        let state = state.downcast_mut::<State>();
        let has_content = self.content.is_some();
        match &mut self.target {
            Target::Toggle(e) => {
                let pressed =
                    update_unit(e, &mut children[0], event, layout, cursor, renderer, clipboard, shell, viewport);
                if pressed && has_content && self.controlled.is_none() {
                    state.open = !state.open;
                    if state.open {
                        state.by_keyboard = matches!(event, Event::Keyboard(_));
                        state.reset_levels(state.by_keyboard);
                        if let Some(m) = &self.on_open {
                            shell.publish(m.clone());
                        }
                    } else {
                        state.levels.clear();
                        if let Some(m) = &self.on_close {
                            shell.publish(m.clone());
                        }
                    }
                    shell.capture_event();
                    shell.invalidate_layout();
                    shell.request_redraw();
                }
            }
            Target::Plain(e) => {
                e.as_widget_mut().update(&mut children[0], event, layout, cursor, renderer, clipboard, shell, viewport);
            }
            Target::Layer(e) => {
                e.as_widget_mut().update(&mut children[0], event, layout, cursor, renderer, clipboard, shell, viewport);
                // remembered whoever took the press (a row asking for its menu)
                if let Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) = event
                    && let Some(p) = cursor.position_over(layout.bounds())
                {
                    state.pressed = Some(p);
                    // a right press beside an open menu closed it; when the app
                    // opens one again it starts over, here
                    state.was_open = false;
                }
            }
            Target::Context(e) => {
                e.as_widget_mut().update(&mut children[0], event, layout, cursor, renderer, clipboard, shell, viewport);
                let right = matches!(event, Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)));
                if right
                    && has_content
                    && !shell.is_event_captured()
                    && let Some(p) = cursor.position_over(layout.bounds())
                {
                    state.open = true;
                    state.at = p;
                    state.by_keyboard = false;
                    state.reset_levels(false);
                    if let Some(m) = &self.on_open {
                        shell.publish(m.clone());
                    }
                    shell.capture_event();
                    shell.invalidate_layout();
                    shell.request_redraw();
                }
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
        let t = &tree.children[0];
        match &self.target {
            Target::Toggle(e) => e.as_widget().mouse_interaction(t, layout, cursor, viewport, renderer),
            Target::Plain(e) | Target::Context(e) | Target::Layer(e) => {
                e.as_widget().mouse_interaction(t, layout, cursor, viewport, renderer)
            }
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
        let t = &tree.children[0];
        match &self.target {
            Target::Toggle(e) => e.as_widget().draw(t, renderer, theme, style, layout, cursor, viewport),
            Target::Plain(e) | Target::Context(e) | Target::Layer(e) => {
                e.as_widget().draw(t, renderer, theme, style, layout, cursor, viewport)
            }
        }
        if let Some(radius) = self.ring_when_open
            && self.is_open(tree.state.downcast_ref::<State>())
        {
            let tk = theme.tokens();
            renderer.fill_quad(
                renderer::Quad {
                    bounds: layout.bounds(),
                    border: outline(tk.color.focus_ring, tk.shape.field_border_width, radius),
                    ..renderer::Quad::default()
                },
                Background::Color(Color::TRANSPARENT),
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
        let open = self.is_open(tree.state.downcast_ref::<State>());
        let Tree { state, children, .. } = tree;
        let state = state.downcast_mut::<State>();
        let (target_tree, rest) = children.split_at_mut(1);
        let target_tree = &mut target_tree[0];

        if !open {
            state.was_open = false;
            return match &mut self.target {
                Target::Toggle(e) => e
                    .as_widget_mut()
                    .overlay(target_tree, layout, renderer, viewport, translation)
                    .map(|inner| overlay::Element::new(Box::new(UnitOverlay { inner }))),
                Target::Plain(e) | Target::Context(e) | Target::Layer(e) => {
                    e.as_widget_mut().overlay(target_tree, layout, renderer, viewport, translation)
                }
            };
        }

        if let Target::Layer(e) = &mut self.target
            && !state.was_open
        {
            // where the menu goes is settled once, as it opens
            let bounds = layout.bounds();
            state.anchor = match &self.at {
                MenuAt::Pointer => Rectangle::new(state.pressed.unwrap_or(bounds.center()), Size::ZERO),
                MenuAt::Point(p) => Rectangle::new(*p, Size::ZERO),
                MenuAt::Widget(id) => {
                    let mut find = FindBounds { id, offset: Vector::ZERO, pending: Vector::ZERO, found: None };
                    e.as_widget_mut().operate(target_tree, layout, renderer, &mut find);
                    find.found.unwrap_or(Rectangle::new(bounds.center(), Size::ZERO))
                }
            };
        }
        let anchor = match self.target {
            Target::Context(_) => Rectangle::new(state.at + translation, Size::ZERO),
            Target::Layer(_) => state.anchor + translation,
            _ => layout.bounds() + translation,
        };
        // a menu at a point touches it; one under a widget keeps the gap
        let gap = match self.target {
            Target::Context(_) => 0.0,
            Target::Layer(_) if anchor.width == 0.0 && anchor.height == 0.0 => 0.0,
            _ => self.gap,
        };
        let closer = Closer { controlled: self.controlled.is_some(), on_close: self.on_close.as_ref() };
        let content_tree = &mut rest[0];
        if !state.was_open {
            // opened since the last look (the app's state, or a toggle): start
            // clean, and take focus in when that is the content's way
            state.was_open = true;
            if state.levels.is_empty() || self.controlled.is_some() {
                let first = match self.focus_on_open {
                    FocusOnOpen::Always => true,
                    FocusOnOpen::Keyboard => state.by_keyboard,
                };
                state.levels.clear();
                state.levels.push(Level { fresh: true, focus_first: first, ..Level::default() });
            } else if let Some(l) = state.levels.first_mut() {
                l.focus_first |= self.focus_on_open == FocusOnOpen::Always;
            }
        }
        if state.levels.is_empty() {
            state.levels.push(Level::default());
        }
        // a layer keeps the overlays of what is under it (a tooltip, a dialog)
        let under = match &mut self.target {
            Target::Layer(e) => e.as_widget_mut().overlay(target_tree, layout, renderer, viewport, translation),
            _ => None,
        };
        match self.content.as_mut()? {
            Content::Menu(m) => {
                let menu = overlay::Element::new(Box::new(MenuOverlay::new(
                    m,
                    content_tree,
                    state,
                    closer,
                    0,
                    anchor,
                    self.placement,
                    gap,
                )));
                Some(match under {
                    Some(under) => overlay::Group::with_children(vec![under, menu]).overlay(),
                    None => menu,
                })
            }
            Content::Plain(e) => Some(overlay::Element::new(Box::new(PlainOverlay {
                content: e,
                tree: content_tree,
                state,
                closer,
                anchor,
                placement: self.placement,
                gap,
                close_on_message: self.close_on_message,
                close_on_outside_click: self.close_on_outside_click,
                focus_skip: self.focus_skip,
            }))),
        }
    }
}

// ---------------------------------------------------------------------------
// Overlays
// ---------------------------------------------------------------------------

/// Any content next to an anchor (popovers, the date picker's calendar).
struct PlainOverlay<'a, 'b, Message> {
    content: &'b mut Element<'a, Message>,
    tree: &'b mut Tree,
    state: &'b mut State,
    closer: Closer<'b, Message>,
    anchor: Rectangle,
    placement: Placement,
    gap: f32,
    close_on_message: bool,
    close_on_outside_click: bool,
    focus_skip: usize,
}

impl<Message: Clone> Overlay<Message, Theme, Renderer> for PlainOverlay<'_, '_, Message> {
    fn layout(&mut self, renderer: &Renderer, bounds: Size) -> layout::Node {
        let margin = theme::tokens().size.space_xs;
        let max = Size::new((bounds.width - 2.0 * margin).max(0.0), (bounds.height - 2.0 * margin).max(0.0));
        let node = self.content.as_widget_mut().layout(self.tree, renderer, &layout::Limits::new(Size::ZERO, max));
        let at = place(self.anchor, node.size(), bounds, self.placement, self.gap, margin);
        let node = node.move_to(at);
        if let Some(level) = self.state.levels.first_mut()
            && level.fresh
        {
            level.fresh = false;
            let target = level.focus_first.then(|| {
                // pass over the first `focus_skip` stops when there is one after them
                let mut count = Focused::default();
                self.content.as_widget_mut().operate(self.tree, Layout::new(&node), renderer, &mut count);
                if count.current > self.focus_skip { self.focus_skip } else { 0 }
            });
            level.focus_first = false;
            self.content.as_widget_mut().operate(
                self.tree,
                Layout::new(&node),
                renderer,
                &mut FocusNth { target, current: 0 },
            );
        }
        node
    }

    fn draw(
        &self,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        let bounds = layout.bounds();
        self.content.as_widget().draw(self.tree, renderer, theme, style, layout, cursor, &bounds);
    }

    fn operate(&mut self, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        self.content.as_widget_mut().operate(self.tree, layout, renderer, operation);
    }

    fn update(
        &mut self,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
    ) {
        let bounds = layout.bounds();
        if is_key(event, key::Named::Escape) {
            self.closer.close(self.state, shell);
            crate::shortcuts::spend();
            shell.capture_event();
            return;
        }
        if let Event::Mouse(mouse::Event::ButtonPressed(button)) = event
            && !cursor.is_over(bounds)
        {
            if self.close_on_outside_click {
                self.closer.close(self.state, shell);
                // a left click outside is spent closing; a right click goes
                // on, so a context menu elsewhere can open at once
                if *button != mouse::Button::Right {
                    shell.capture_event();
                }
            }
            return;
        }
        let mut messages = Vec::new();
        let published = {
            let mut local = Shell::new(&mut messages);
            self.content
                .as_widget_mut()
                .update(self.tree, event, layout, cursor, renderer, clipboard, &mut local, &bounds);
            forward(&local, shell);
            !local.is_empty()
        };
        for m in messages {
            shell.publish(m);
        }
        if published && self.close_on_message {
            // the content already spoke; close without a second message
            let quiet = Closer { controlled: self.closer.controlled, on_close: None };
            if !self.closer.controlled {
                quiet.close(self.state, shell);
            }
        }
        if matches!(event, Event::Mouse(mouse::Event::ButtonPressed(_))) && cursor.is_over(bounds) {
            shell.capture_event();
        }
    }

    fn mouse_interaction(&self, layout: Layout<'_>, cursor: mouse::Cursor, renderer: &Renderer) -> mouse::Interaction {
        let bounds = layout.bounds();
        let i = self.content.as_widget().mouse_interaction(self.tree, layout, cursor, &bounds, renderer);
        if i == mouse::Interaction::None && cursor.is_over(bounds) { mouse::Interaction::Idle } else { i }
    }

    fn overlay<'c>(
        &'c mut self,
        layout: Layout<'c>,
        renderer: &Renderer,
    ) -> Option<overlay::Element<'c, Message, Theme, Renderer>> {
        let bounds = layout.bounds();
        self.content.as_widget_mut().overlay(self.tree, layout, renderer, &bounds, Vector::ZERO)
    }
}

/// A `()`-message overlay (a trigger's tooltip) shown as one of `Message`.
struct UnitOverlay<'b> {
    inner: overlay::Element<'b, (), Theme, Renderer>,
}

impl<Message> Overlay<Message, Theme, Renderer> for UnitOverlay<'_> {
    fn layout(&mut self, renderer: &Renderer, bounds: Size) -> layout::Node {
        self.inner.as_overlay_mut().layout(renderer, bounds)
    }

    fn draw(
        &self,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        self.inner.as_overlay().draw(renderer, theme, style, layout, cursor);
    }

    fn operate(&mut self, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        self.inner.as_overlay_mut().operate(layout, renderer, operation);
    }

    fn update(
        &mut self,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
    ) {
        let mut units = Vec::new();
        let mut local = Shell::new(&mut units);
        self.inner.as_overlay_mut().update(event, layout, cursor, renderer, clipboard, &mut local);
        forward(&local, shell);
    }

    fn mouse_interaction(&self, layout: Layout<'_>, cursor: mouse::Cursor, renderer: &Renderer) -> mouse::Interaction {
        self.inner.as_overlay().mouse_interaction(layout, cursor, renderer)
    }

    fn overlay<'c>(
        &'c mut self,
        layout: Layout<'c>,
        renderer: &Renderer,
    ) -> Option<overlay::Element<'c, Message, Theme, Renderer>> {
        self.inner
            .as_overlay_mut()
            .overlay(layout, renderer)
            .map(|inner| overlay::Element::new(Box::new(UnitOverlay { inner })))
    }

    fn index(&self) -> f32 {
        self.inner.as_overlay().index()
    }
}

/// The bounds of the widget with `id`, as drawn: what scrollables on the way
/// moved their content by is taken off (they report it unscrolled).
struct FindBounds<'i> {
    id: &'i Id,
    /// The scroll of the scrollables around the widget being visited.
    offset: Vector,
    /// A scrollable's scroll, for the children it is about to traverse.
    pending: Vector,
    found: Option<Rectangle>,
}

impl FindBounds<'_> {
    fn hit(&mut self, id: Option<&Id>, bounds: Rectangle) {
        if self.found.is_none() && id == Some(self.id) {
            self.found = Some(bounds - self.offset);
        }
    }
}

impl Operation for FindBounds<'_> {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        if self.found.is_some() {
            return;
        }
        let outer = self.offset;
        self.offset += self.pending;
        self.pending = Vector::ZERO;
        operate(self);
        self.offset = outer;
    }
    fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
        self.hit(id, bounds);
    }
    fn scrollable(
        &mut self,
        id: Option<&Id>,
        bounds: Rectangle,
        _content: Rectangle,
        translation: Vector,
        _state: &mut dyn iced::advanced::widget::operation::Scrollable,
    ) {
        self.hit(id, bounds);
        self.pending = translation;
    }
    fn focusable(&mut self, id: Option<&Id>, bounds: Rectangle, _state: &mut dyn FocusableState) {
        self.hit(id, bounds);
    }
    fn text_input(
        &mut self,
        id: Option<&Id>,
        bounds: Rectangle,
        _state: &mut dyn iced::advanced::widget::operation::TextInput,
    ) {
        self.hit(id, bounds);
    }
    fn text(&mut self, id: Option<&Id>, bounds: Rectangle, _text: &str) {
        self.hit(id, bounds);
    }
    fn custom(&mut self, id: Option<&Id>, bounds: Rectangle, _state: &mut dyn std::any::Any) {
        self.hit(id, bounds);
    }
}

/// Focus the `target`th focusable (ring shown) and unfocus the others; `None`
/// unfocuses them all.
pub(crate) struct FocusNth {
    pub target: Option<usize>,
    pub current: usize,
}

impl Operation for FocusNth {
    fn focusable(&mut self, _id: Option<&Id>, _bounds: Rectangle, state: &mut dyn FocusableState) {
        if Some(self.current) == self.target {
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

/// Which focusable is focused, counting in tree order.
#[derive(Default)]
pub(crate) struct Focused {
    pub current: usize,
    pub found: Option<usize>,
}

impl Operation for Focused {
    fn focusable(&mut self, _id: Option<&Id>, _bounds: Rectangle, state: &mut dyn FocusableState) {
        if state.is_focused() {
            self.found = Some(self.current);
        }
        self.current += 1;
    }
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }
}

pub(crate) fn key_pressed(event: &Event) -> Option<&keyboard::Key> {
    match event {
        Event::Keyboard(keyboard::Event::KeyPressed { key, .. }) => Some(key),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIN: Size = Size::new(800.0, 600.0);

    #[test]
    fn opens_below_start_aligned() {
        let a = Rectangle::new(Point::new(100.0, 100.0), Size::new(80.0, 28.0));
        let p = place(a, Size::new(200.0, 150.0), WIN, Placement::Below, 4.0, 4.0);
        assert_eq!(p, Point::new(100.0, 132.0));
    }

    #[test]
    fn flips_above_near_the_bottom() {
        let a = Rectangle::new(Point::new(100.0, 520.0), Size::new(80.0, 28.0));
        let p = place(a, Size::new(200.0, 150.0), WIN, Placement::Below, 4.0, 4.0);
        assert_eq!(p.y, 520.0 - 4.0 - 150.0);
    }

    #[test]
    fn end_aligns_at_the_right_edge() {
        let a = Rectangle::new(Point::new(700.0, 100.0), Size::new(80.0, 28.0));
        let p = place(a, Size::new(200.0, 150.0), WIN, Placement::Below, 4.0, 4.0);
        assert_eq!(p.x, 780.0 - 200.0);
    }

    #[test]
    fn below_end_lines_up_with_the_anchor_s_end() {
        let a = Rectangle::new(Point::new(500.0, 100.0), Size::new(24.0, 24.0));
        let p = place(a, Size::new(180.0, 150.0), WIN, Placement::BelowEnd, 4.0, 4.0);
        assert_eq!(p, Point::new(524.0 - 180.0, 128.0));
        // no room before it: start-aligned
        let a = Rectangle::new(Point::new(40.0, 100.0), Size::new(24.0, 24.0));
        assert_eq!(place(a, Size::new(180.0, 150.0), WIN, Placement::BelowEnd, 4.0, 4.0).x, 40.0);
        // flips above near the bottom like Below
        let a = Rectangle::new(Point::new(500.0, 520.0), Size::new(24.0, 24.0));
        assert_eq!(place(a, Size::new(180.0, 150.0), WIN, Placement::BelowEnd, 4.0, 4.0).y, 520.0 - 4.0 - 150.0);
    }

    #[test]
    fn submenus_flip_left_and_stay_inside() {
        let a = Rectangle::new(Point::new(600.0, 500.0), Size::new(180.0, 28.0));
        let p = place(a, Size::new(180.0, 200.0), WIN, Placement::Right, 4.0, 4.0);
        assert_eq!(p.x, 600.0 - 4.0 - 180.0);
        assert!(p.y + 200.0 <= 596.0);
    }

    #[test]
    fn a_point_anchor_works_for_context_menus() {
        let a = Rectangle::new(Point::new(790.0, 590.0), Size::ZERO);
        let p = place(a, Size::new(180.0, 100.0), WIN, Placement::Below, 0.0, 4.0);
        assert_eq!(p, Point::new(790.0 - 180.0, 590.0 - 100.0));
    }
}
