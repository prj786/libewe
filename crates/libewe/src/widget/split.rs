//! Split view: a side pane and a main pane with a draggable divider. No card
//! of its own: the divider is the FilePicker's "1px `border-subtle` rule
//! \[that\] separates the column from the folder pane", the side pane's sizes
//! follow the App shell rail and the Places column.
//!
//! ```ignore
//! use ewe::widget::split;
//! split(places, folder)                           // side pane first, main pane fills
//!     .size(self.sidebar)                         // the side pane's width: app state
//!     .min(160.0).max(320.0).default_size(180.0)  // double-click (and Enter) resets
//!     .collapse_below(560.0)                      // narrower than this: the side pane hides
//!     .on_change(Msg::Sidebar)                    // f32, while dragging or with the keys
//! split(folder, preview).end()                    // the sized pane on the right
//! split(top, bottom).vertical()                   // stacked
//! split(places, split(folder, preview).end())     // three panes: nest them
//! ```
//!
//! - **The divider** is 1px `border-subtle` in the layout; the grab area is
//!   `space-xs` wider on each side. Hovered or dragged it turns
//!   `border-strong` at `border-width-2`, and the pointer is a column (row)
//!   resize cursor.
//! - **State the app owns:** the size comes in through [`Split::size`] and
//!   goes out through [`Split::on_change`]; nothing is stored in the widget
//!   but the drag. Without `on_change` the divider is fixed (no drag, no
//!   Tab stop).
//! - **Keyboard:** the divider is a Tab stop between the panes, with the ring
//!   on its grab area. Left/Right (Up/Down when vertical) move it by
//!   `space-s`, with Shift by `control-2xl`; Home/End go to the ends; Enter
//!   resets to the default; Esc during a drag puts it back.
//! - **Collapse:** below [`Split::collapse_below`] — or with
//!   [`Split::collapsed`] — the side pane is not laid out, drawn or focusable
//!   (its state is kept), and the main pane takes the whole space.

use iced::advanced::layout::{self, Layout};
use iced::advanced::mouse::{self, click};
use iced::advanced::renderer;
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Shell, Widget, overlay};
use iced::keyboard::{self, key::Named};
use iced::{Event, Length, Point, Rectangle, Size, Vector};

use crate::focus::{self, Ring};
use crate::theme::{self, Container, Theme};
use crate::{Element, Renderer};

/// Which side the sized pane is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PaneSide {
    /// Left (top when vertical): a sidebar. The default.
    #[default]
    Start,
    /// Right (bottom when vertical): a preview or inspector.
    End,
}

/// A split view. Build with [`split`].
pub struct Split<'a, Message> {
    /// `[side, main]`
    panes: Vec<Element<'a, Message>>,
    size: Option<f32>,
    min: f32,
    max: f32,
    default: f32,
    main_min: f32,
    collapse_below: Option<f32>,
    collapsed: bool,
    side: PaneSide,
    vertical: bool,
    on_change: Option<Box<dyn Fn(f32) -> Message + 'a>>,
    width: Length,
    height: Length,
}

/// A sized `side` pane next to a `main` pane that fills the rest.
pub fn split<'a, Message>(
    side: impl Into<Element<'a, Message>>,
    main: impl Into<Element<'a, Message>>,
) -> Split<'a, Message> {
    let t = theme::tokens();
    let s = &t.size;
    Split {
        panes: vec![side.into(), main.into()],
        size: None,
        // a Places column (panel-sm ÷ 2), between a third of panel-sm and panel-md
        min: s.panel_sm / 3.0,
        max: s.panel_md,
        default: s.panel_sm / 2.0,
        main_min: s.panel_sm / 2.0,
        collapse_below: None,
        collapsed: false,
        side: PaneSide::Start,
        vertical: false,
        on_change: None,
        width: Length::Fill,
        height: Length::Fill,
    }
}

impl<'a, Message> Split<'a, Message> {
    /// The side pane's size (width, or height when vertical), from app state.
    /// Defaults to [`Split::default_size`].
    pub fn size(mut self, px: f32) -> Self {
        self.size = Some(px);
        self
    }
    /// The smallest the side pane gets (default: a third of `panel-sm`).
    pub fn min(mut self, px: f32) -> Self {
        self.min = px;
        self
    }
    /// The largest the side pane gets (default: `panel-md`).
    pub fn max(mut self, px: f32) -> Self {
        self.max = px;
        self
    }
    /// The size a double-click on the divider (or Enter) goes back to
    /// (default: half of `panel-sm`, the Places column).
    pub fn default_size(mut self, px: f32) -> Self {
        self.default = px;
        self
    }
    /// The smallest the main pane gets before the side pane gives way
    /// (default: half of `panel-sm`).
    pub fn main_min(mut self, px: f32) -> Self {
        self.main_min = px;
        self
    }
    /// Hide the side pane while the split is narrower (shorter) than `px`.
    pub fn collapse_below(mut self, px: f32) -> Self {
        self.collapse_below = Some(px);
        self
    }
    /// Hide the side pane (a "Show sidebar" toggle).
    pub fn collapsed(mut self, collapsed: bool) -> Self {
        self.collapsed = collapsed;
        self
    }
    /// The sized pane is the second one (right, or bottom).
    pub fn end(mut self) -> Self {
        self.side = PaneSide::End;
        self
    }
    pub fn side(mut self, side: PaneSide) -> Self {
        self.side = side;
        self
    }
    /// Stack the panes; the side pane's size is its height.
    pub fn vertical(mut self) -> Self {
        self.vertical = true;
        self
    }
    /// The new size, while the divider is dragged or moved with the keys.
    /// Without it the divider stays where it is.
    pub fn on_change(mut self, f: impl Fn(f32) -> Message + 'a) -> Self {
        self.on_change = Some(Box::new(f));
        self
    }
    pub fn on_change_maybe(mut self, f: Option<impl Fn(f32) -> Message + 'a>) -> Self {
        self.on_change = f.map(|f| Box::new(f) as Box<dyn Fn(f32) -> Message + 'a>);
        self
    }
    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }
    pub fn height(mut self, height: impl Into<Length>) -> Self {
        self.height = height.into();
        self
    }

    /// `want` kept inside the limits, given `total` pixels along the axis.
    pub fn clamp(&self, want: f32, total: f32) -> f32 {
        clamp_size(want, total, self.min, self.max, self.main_min)
    }
}

/// The side pane's size for `want`: between `min` and `max`, leaving the main
/// pane `main_min` while it can, never more than there is.
pub fn clamp_size(want: f32, total: f32, min: f32, max: f32, main_min: f32) -> f32 {
    let line = theme::tokens().shape.border_1;
    let room = (total - line).max(0.0);
    let hi = max.min(room - main_min).max(min).min(room);
    let lo = min.min(hi);
    want.clamp(lo, hi)
}

#[derive(Debug, Clone, Copy)]
struct Drag {
    /// The pointer's coordinate along the axis when the drag began.
    origin: f32,
    /// The side pane's size when the drag began.
    start: f32,
    /// The last size sent.
    sent: f32,
}

#[derive(Debug, Default)]
struct State {
    drag: Option<Drag>,
    hovered: bool,
    focus: focus::State,
    last_click: Option<click::Click>,
    modifiers: keyboard::Modifiers,
    /// From the last layout.
    collapsed: bool,
    side_px: f32,
    total: f32,
}

impl<'a, Message> Split<'a, Message> {
    fn along(&self, p: Point) -> f32 {
        if self.vertical { p.y } else { p.x }
    }

    /// +1 when growing the pointer's coordinate grows the side pane.
    fn sign(&self) -> f32 {
        match self.side {
            PaneSide::Start => 1.0,
            PaneSide::End => -1.0,
        }
    }

    /// The divider's 1px line and its grab area.
    fn divider(&self, layout: Layout<'_>, state: &State) -> (Rectangle, Rectangle) {
        let t = theme::tokens();
        let line = t.shape.border_1;
        let grab = t.size.space_xs;
        let b = layout.bounds();
        let at = match self.side {
            PaneSide::Start => state.side_px,
            PaneSide::End => state.total - state.side_px - line,
        };
        if self.vertical {
            let r = Rectangle { x: b.x, y: b.y + at, width: b.width, height: line };
            (r, Rectangle { y: r.y - grab, height: line + 2.0 * grab, ..r })
        } else {
            let r = Rectangle { x: b.x + at, y: b.y, width: line, height: b.height };
            (r, Rectangle { x: r.x - grab, width: line + 2.0 * grab, ..r })
        }
    }

    fn movable(&self, state: &State) -> bool {
        self.on_change.is_some() && !state.collapsed
    }

    fn send(&self, state: &mut State, size: f32, shell: &mut Shell<'_, Message>) {
        let size = self.clamp(size, state.total);
        if let Some(f) = &self.on_change {
            shell.publish(f(size));
        }
        if let Some(d) = state.drag.as_mut() {
            d.sent = size;
        }
        shell.request_redraw();
    }

    /// Child indices in visual order (`[side, main]` is the storage order).
    fn visual(&self) -> [usize; 2] {
        match self.side {
            PaneSide::Start => [0, 1],
            PaneSide::End => [1, 0],
        }
    }
}

impl<'a, Message> Widget<Message, Theme, Renderer> for Split<'a, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }
    fn children(&self) -> Vec<Tree> {
        self.panes.iter().map(Tree::new).collect()
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.panes);
    }
    fn size(&self) -> Size<Length> {
        Size::new(self.width, self.height)
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let limits = limits.width(self.width).height(self.height);
        let max = limits.max();
        let line = theme::tokens().shape.border_1;
        let total = if self.vertical { max.height } else { max.width };
        let cross = if self.vertical { max.width } else { max.height };
        let collapsed = self.collapsed || self.collapse_below.is_some_and(|below| total < below);
        let want = self.size.unwrap_or(self.default);
        let side_px = if collapsed { 0.0 } else { self.clamp(want, total) };
        let main_px = if collapsed { total } else { (total - side_px - line).max(0.0) };

        let state = tree.state.downcast_mut::<State>();
        state.collapsed = collapsed;
        state.side_px = side_px;
        state.total = total;

        let fixed = |along: f32| {
            let size = if self.vertical { Size::new(cross, along) } else { Size::new(along, cross) };
            layout::Limits::new(size, size)
        };
        let mut side = self.panes[0].as_widget_mut().layout(&mut tree.children[0], renderer, &fixed(side_px));
        let mut main = self.panes[1].as_widget_mut().layout(&mut tree.children[1], renderer, &fixed(main_px));
        let (side_at, main_at) = match (self.side, collapsed) {
            (_, true) => (0.0, 0.0),
            (PaneSide::Start, false) => (0.0, side_px + line),
            (PaneSide::End, false) => (main_px + line, 0.0),
        };
        let place = |along: f32| if self.vertical { Point::new(0.0, along) } else { Point::new(along, 0.0) };
        side = side.move_to(place(side_at));
        main = main.move_to(place(main_at));
        let size = if self.vertical { Size::new(cross, total) } else { Size::new(total, cross) };
        layout::Node::with_children(limits.resolve(self.width, self.height, size), vec![side, main])
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        let movable = self.movable(tree.state.downcast_ref::<State>());
        let (_, grab) = self.divider(layout, tree.state.downcast_ref::<State>());
        let collapsed = tree.state.downcast_ref::<State>().collapsed;
        let order = self.visual();
        let layouts: Vec<Layout<'_>> = layout.children().collect();
        operation.container(None, layout.bounds());
        operation.traverse(&mut |operation| {
            for (n, &i) in order.iter().enumerate() {
                if i == 0 && collapsed {
                    continue;
                }
                self.panes[i].as_widget_mut().operate(&mut tree.children[i], layouts[i], renderer, operation);
                // the divider sits between the two panes in Tab order
                if n == 0 && movable {
                    let state = tree.state.downcast_mut::<State>();
                    operation.focusable(None, grab, &mut state.focus);
                }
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
        let t = theme::tokens();
        let s = &t.size;
        let (_, grab) = self.divider(layout, tree.state.downcast_ref::<State>());
        let movable = self.movable(tree.state.downcast_ref::<State>());
        {
            let state = tree.state.downcast_mut::<State>();
            if let Event::Keyboard(keyboard::Event::ModifiersChanged(m)) = event {
                state.modifiers = *m;
            }
            let over = movable && cursor.is_over(grab);
            if over != state.hovered {
                state.hovered = over;
                shell.request_redraw();
            }
            // the divider comes first: its grab area overlaps the panes' edges
            match event {
                Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                    if let Some(p) = cursor.position_over(grab).filter(|_| movable) {
                        let click = click::Click::new(p, mouse::Button::Left, state.last_click);
                        state.last_click = Some(click);
                        state.focus = focus::State { focused: true, visible: false };
                        if click.kind() == click::Kind::Double {
                            state.drag = None;
                            let default = self.default;
                            self.send(state, default, shell);
                        } else {
                            let start = state.side_px;
                            state.drag = Some(Drag { origin: self.along(p), start, sent: start });
                        }
                        shell.capture_event();
                        return;
                    } else if state.focus.focused {
                        state.focus = focus::State::default();
                        shell.request_redraw();
                    }
                }
                Event::Mouse(mouse::Event::CursorMoved { .. }) if state.drag.is_some() => {
                    if let (Some(d), Some(p)) = (state.drag, cursor.position()) {
                        let size = self.clamp(d.start + (self.along(p) - d.origin) * self.sign(), state.total);
                        if size != d.sent {
                            self.send(state, size, shell);
                        }
                    }
                    shell.capture_event();
                    return;
                }
                Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if state.drag.is_some() => {
                    // a drag that moved is not half of a double-click
                    if state.drag.is_some_and(|d| d.sent != d.start) {
                        state.last_click = None;
                    }
                    state.drag = None;
                    shell.request_redraw();
                    shell.capture_event();
                    return;
                }
                Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. })
                    if movable && (state.focus.focused || state.drag.is_some()) =>
                {
                    let step = if modifiers.shift() { s.control_2xl } else { s.space_s };
                    let (back, forth) = if self.vertical {
                        (Named::ArrowUp, Named::ArrowDown)
                    } else {
                        (Named::ArrowLeft, Named::ArrowRight)
                    };
                    let now = state.side_px;
                    let target = match key.as_ref() {
                        keyboard::Key::Named(Named::Escape) if state.drag.is_some() => {
                            let start = state.drag.map_or(now, |d| d.start);
                            state.drag = None;
                            Some(start)
                        }
                        _ if !state.focus.focused => None,
                        keyboard::Key::Named(k) if k == back => Some(now - step * self.sign()),
                        keyboard::Key::Named(k) if k == forth => Some(now + step * self.sign()),
                        // Home and End put the divider at the start or the end of the split
                        keyboard::Key::Named(Named::Home) => {
                            Some(if self.side == PaneSide::Start { self.min } else { self.max })
                        }
                        keyboard::Key::Named(Named::End) => {
                            Some(if self.side == PaneSide::Start { self.max } else { self.min })
                        }
                        keyboard::Key::Named(Named::Enter) => Some(self.default),
                        _ => None,
                    };
                    if let Some(size) = target {
                        self.send(state, size, shell);
                        shell.capture_event();
                        return;
                    }
                }
                _ => {}
            }
        }
        let collapsed = tree.state.downcast_ref::<State>().collapsed;
        for ((i, pane), (child, l)) in
            self.panes.iter_mut().enumerate().zip(tree.children.iter_mut().zip(layout.children()))
        {
            if i == 0 && collapsed {
                continue;
            }
            pane.as_widget_mut().update(child, event, l, cursor, renderer, clipboard, shell, viewport);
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
        for ((i, pane), (child, l)) in self.panes.iter().enumerate().zip(tree.children.iter().zip(layout.children())) {
            if i == 0 && state.collapsed {
                continue;
            }
            pane.as_widget().draw(child, renderer, theme, style, l, cursor, viewport);
        }
        if state.collapsed {
            return;
        }
        let (mut line, grab) = self.divider(layout, state);
        let active = state.hovered || state.drag.is_some();
        if active {
            // `border-width-2`, centred on the 1px line
            let t = theme.tokens();
            let grow = (t.shape.border_2 - t.shape.border_1) / 2.0;
            line = if self.vertical {
                Rectangle { y: line.y - grow, height: t.shape.border_2, ..line }
            } else {
                Rectangle { x: line.x - grow, width: t.shape.border_2, ..line }
            };
        }
        let paint = <Theme as iced::widget::container::Catalog>::style(theme, &Container::SplitDivider { active });
        if let Some(bg) = paint.background {
            renderer.fill_quad(renderer::Quad { bounds: line, ..renderer::Quad::default() }, bg);
        }
        if state.focus.focused && state.focus.visible {
            focus::draw_ring(renderer, theme, grab, Ring::Inside, theme.tokens().shape.slight);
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
        let state = tree.state.downcast_ref::<State>();
        let (_, grab) = self.divider(layout, state);
        if self.movable(state) && (state.drag.is_some() || cursor.is_over(grab)) {
            return if self.vertical { mouse::Interaction::ResizingRow } else { mouse::Interaction::ResizingColumn };
        }
        self.panes
            .iter()
            .enumerate()
            .zip(tree.children.iter().zip(layout.children()))
            .filter(|((i, _), _)| !(*i == 0 && state.collapsed))
            .map(|((_, pane), (child, l))| pane.as_widget().mouse_interaction(child, l, cursor, viewport, renderer))
            .max()
            .unwrap_or_default()
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        overlay::from_children(&mut self.panes, tree, layout, renderer, viewport, translation)
    }
}

impl<'a, Message: 'a> From<Split<'a, Message>> for Element<'a, Message> {
    fn from(s: Split<'a, Message>) -> Self {
        Element::new(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_stay_inside_their_limits() {
        // plenty of room: min and max rule
        assert_eq!(clamp_size(100.0, 1000.0, 120.0, 400.0, 180.0), 120.0);
        assert_eq!(clamp_size(500.0, 1000.0, 120.0, 400.0, 180.0), 400.0);
        assert_eq!(clamp_size(250.0, 1000.0, 120.0, 400.0, 180.0), 250.0);
        // tight: the main pane keeps its minimum until the side reaches its own
        let line = theme::tokens().shape.border_1;
        assert_eq!(clamp_size(400.0, 500.0, 120.0, 400.0, 180.0), 500.0 - line - 180.0);
        assert_eq!(clamp_size(400.0, 250.0, 120.0, 400.0, 180.0), 120.0);
        // tighter than the side's minimum: never more than there is
        assert_eq!(clamp_size(400.0, 60.0, 120.0, 400.0, 180.0), 60.0 - line);
    }
}
