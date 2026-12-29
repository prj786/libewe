//! Virtual list and virtual grid: the List row and Scrollbar cards at scale.
//! Only the rows (or cells) inside the viewport are built, laid out and drawn,
//! so a folder of 100 000 files costs what a screen of them costs.
//!
//! ```ignore
//! use ewe::widget::{virtual_list, virtual_grid, list_row, Density};
//! use ewe::selection::{Pick, Selection};
//!
//! // rows: one height for every row, from the row's density (Dense 28, Default
//! // 32, Tall 48; a row with a description needs Tall)
//! virtual_list(self.files.len(), |i| {
//!     let f = &self.files[i];
//!     list_row(&f.name).icon("file").selected(self.sel.is_selected(i)).into()
//! })
//! .density(Density::Default)
//! .selection(&self.sel)                // the keyboard cursor, drawn with the ring
//! .on_select(Msg::Pick)                // clicks and arrows, as a `Pick`
//! .on_activate(Msg::Open)              // Enter or a double click: the index
//! .id("files")                         // for `virtual_list::scroll_to("files", 5000)`
//!
//! // a grid: as many columns of at least `w` as fit, stretched to the width
//! virtual_grid(self.apps.len(), |i| app_card(&self.apps[i]).into()).cell(Size::new(w, h))
//! ```
//!
//! - The **row builder** gets an index and returns the row. Rows draw their own
//!   selected look (`list_row(..).selected(..)`); the list draws the hover, the
//!   focus ring and the scrollbar. Don't give rows an `on_press`: the list
//!   reports clicks itself, with the modifiers, so Ctrl and Shift selection
//!   work (a focusable inside a row would also become a Tab stop).
//! - **Keyboard**: the list is one Tab stop. With a [`Selection`], Up/Down
//!   (Left/Right and Up/Down in a grid), Page Up/Down, Home and End move the
//!   cursor and report [`Pick::Move`]; Space reports [`Pick::Toggle`], Ctrl+A
//!   [`Pick::All`], Enter activates. The cursor is kept in view. Without a
//!   selection the same keys scroll the viewport.
//! - **A grid's columns** follow CSS `repeat(auto-fill, minmax(<cell width>,
//!   1fr))`: as many columns of at least the cell's width as fit (one at
//!   least), stretched to share the width, the first at x 0 — every 1fr grid
//!   of the design system (the launcher's, the wallpapers', Files' tiles) and
//!   the Icon grid lay out this way. The cell's height stays as given, so
//!   rows line up. [`VirtualList::stretch`]`(false)` keeps cells at exactly
//!   the cell's size and centres the block of columns instead.
//! - **Hover** is the List row card's `surface-hover` (the FilePicker grid's
//!   too). On a glass surface the Glass card remaps that role for the whole
//!   subtree, so the list needs no glass variant.
//! - **Scrolling** is by pixel (the wheel, the thumb, keys). A wheel's notch
//!   eases to where it goes (`durFast`; more notches move the goal), a
//!   touchpad follows the fingers and glides to a stop when they lift; a
//!   press, a key or a new touch stops it. Under Reduce motion both land at
//!   once. The widget asks for its own frames: the app gets no message and
//!   builds no view for them. [`scroll_to`]
//!   brings an index into view with the least movement, and iced's
//!   `scrollable::scroll_to` / `snap_to` work on the list's id too.
//! - The **scrollbar** follows the Scrollbar card: a 4px thumb 2px from the
//!   edge (`border-strong` at 60 %), an 8px `surface-hover` track and a full
//!   thumb on hover, draggable; a click on the track jumps there.

use std::any::Any;

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::mouse::{Click, click};
use iced::advanced::renderer::{self, Quad, Renderer as _};
use iced::advanced::widget::operation::scrollable::{AbsoluteOffset, RelativeOffset};
use iced::advanced::widget::operation::{Focusable as FocusableState, Operation, Scrollable as ScrollableState};
use iced::advanced::widget::{self, Id, Tree, tree};
use iced::advanced::{Clipboard, Shell, Widget, overlay};
use iced::keyboard::{self, Key, Modifiers, key::Named};
use iced::widget::{button, scrollable};
use iced::{Background, Border, Event, Length, Point, Rectangle, Size, Task, Vector, border, mouse, touch, window};

use crate::focus::{self, Ring};
use crate::motion::{Duration, Easing, Instant};
use crate::selection::{Pick, Selection, Step};
use crate::theme::{self, Button as BtnClass, Theme, color};
pub use crate::widget::list::Density;
use crate::{Element, Renderer};

/// What one wheel "line" scrolls, in pixels — iced's own step, so the wheel
/// feels the same here as in every `scrollable`.
const WHEEL_LINE: f32 = 60.0;

// ---------------------------------------------------------------------------
// Geometry
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
enum Cells {
    /// Rows of one height, as wide as the list.
    Rows { height: f32 },
    /// Cells of one size, `gap` apart, as many per row as fit; `stretch`
    /// widens them to share the width (CSS `minmax(cell, 1fr)`).
    Grid { cell: Size, gap: f32, stretch: bool },
}

/// Where everything is, for the current width: computed in `layout`, kept in
/// the state so events and operations can map points to indices without it.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Geometry {
    len: usize,
    cols: usize,
    cell: Size,
    /// Row-to-row distance (cell height plus gap) and column-to-column.
    pitch: Size,
    /// Left inset that centres a grid's block of columns (0 when stretched).
    x0: f32,
    viewport: Size,
    content_height: f32,
}

impl Geometry {
    fn new(cells: Cells, len: usize, width: f32) -> Geometry {
        let (cols, cell, pitch, x0) = match cells {
            Cells::Rows { height } => (1, Size::new(width, height), Size::new(width, height), 0.0),
            Cells::Grid { cell, gap, stretch } => {
                let cols = grid_columns(width, cell.width, gap);
                if stretch {
                    // what is left over goes into the cells; narrower than one
                    // cell, the one column takes the width (nothing scrolls sideways)
                    let w = ((width - (cols - 1) as f32 * gap) / cols as f32).max(1.0);
                    (cols, Size::new(w, cell.height), Size::new(w + gap, cell.height + gap), 0.0)
                } else {
                    let block = cols as f32 * cell.width + (cols - 1) as f32 * gap;
                    let x0 = ((width - block) / 2.0).max(0.0);
                    (cols, cell, Size::new(cell.width + gap, cell.height + gap), x0)
                }
            }
        };
        let rows = len.div_ceil(cols);
        let content_height = if rows == 0 { 0.0 } else { rows as f32 * pitch.height - (pitch.height - cell.height) };
        Geometry { len, cols, cell, pitch, x0, viewport: Size::ZERO, content_height }
    }

    fn max_offset(&self) -> f32 {
        (self.content_height - self.viewport.height).max(0.0)
    }

    fn clamp(&self, offset: f32) -> f32 {
        offset.clamp(0.0, self.max_offset())
    }

    /// The cell of item `i`, relative to the list's origin, unscrolled.
    fn rect(&self, i: usize) -> Rectangle {
        let (row, col) = (i / self.cols, i % self.cols);
        Rectangle::new(Point::new(self.x0 + col as f32 * self.pitch.width, row as f32 * self.pitch.height), self.cell)
    }

    /// The item under a point relative to the list's origin, unscrolled.
    fn index_at(&self, p: Point) -> Option<usize> {
        if p.y < 0.0 || p.x < self.x0 {
            return None;
        }
        let row = (p.y / self.pitch.height) as usize;
        let col = ((p.x - self.x0) / self.pitch.width) as usize;
        if col >= self.cols {
            return None;
        }
        let r = self.rect(row * self.cols + col);
        let i = row * self.cols + col;
        (i < self.len && r.contains(p)).then_some(i)
    }

    /// The items that touch the viewport at `offset`, one row of overscan each way.
    fn visible(&self, offset: f32) -> std::ops::Range<usize> {
        if self.len == 0 || self.viewport.height <= 0.0 {
            return 0..0;
        }
        let first_row = ((offset / self.pitch.height).floor() as usize).saturating_sub(1);
        let last_row = ((offset + self.viewport.height) / self.pitch.height).ceil() as usize + 1;
        let first = (first_row * self.cols).min(self.len);
        let last = (last_row * self.cols).min(self.len);
        first..last
    }

    /// How many items one Page Up/Down moves.
    fn page(&self) -> usize {
        ((self.viewport.height / self.pitch.height).floor().max(1.0) as usize) * self.cols
    }

    /// The least offset change that shows item `i` whole.
    fn reveal(&self, offset: f32, i: usize) -> f32 {
        if self.len == 0 {
            return self.clamp(offset);
        }
        let r = self.rect(i.min(self.len - 1));
        let top = r.y;
        let bottom = r.y + r.height;
        let new = if top < offset {
            top
        } else if bottom > offset + self.viewport.height {
            bottom - self.viewport.height
        } else {
            offset
        };
        self.clamp(new)
    }
}

/// How many columns of at least `cell` fit in `width` with `gap` between them
/// (at least one). A thousandth of a column of slack, so a width an app
/// computed as exactly `n` cells never loses a column to rounding.
fn grid_columns(width: f32, cell: f32, gap: f32) -> usize {
    ((((width + gap) / (cell + gap)) + 1e-3).floor() as usize).max(1)
}

// ---------------------------------------------------------------------------
// Movement
// ---------------------------------------------------------------------------

/// Fingers that have sent nothing for this long have left the touchpad (it
/// reports every 7–16 ms while they move; Wayland's "axis stop" does not
/// reach a widget).
const LIFTED: Duration = Duration::from_millis(36);
/// How far back the fingers' speed is measured.
const SPEED_OVER: Duration = Duration::from_millis(60);
/// Slower than this (pixels a second) the fingers were stopping: no glide,
/// and a glide this slow has ended.
const STILL: f32 = 80.0;
/// The fastest glide, so one flick never crosses a long list in a blur.
const FASTEST: f32 = 6000.0;

/// What moves the list between two events.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Movement {
    /// A wheel's notch on its way.
    Step { from: f32, to: f32, start: Instant, lasts: Duration, easing: Easing },
    /// The touchpad was let go at `speed` (pixels a second), which falls to
    /// a third every `fades`.
    Glide { from: f32, speed: f32, start: Instant, fades: Duration },
}

impl Movement {
    /// Where it is at `now`, and whether it has arrived.
    fn at(&self, now: Instant) -> (f32, bool) {
        match *self {
            Movement::Step { from, to, start, lasts, easing } => {
                let t = now.saturating_duration_since(start).as_secs_f32() / lasts.as_secs_f32().max(f32::EPSILON);
                if t >= 1.0 { (to, true) } else { (from + (to - from) * easing.apply(t), false) }
            }
            Movement::Glide { from, speed, start, fades } => {
                let fades = fades.as_secs_f32().max(f32::EPSILON);
                let left = (-now.saturating_duration_since(start).as_secs_f32() / fades).exp();
                (from + speed * fades * (1.0 - left), (speed * left).abs() < STILL)
            }
        }
    }
}

/// The touchpad's last moves, for the speed it is let go at.
#[derive(Debug, Clone, Default)]
struct Fingers(Vec<(Instant, f32)>);

impl Fingers {
    fn moved(&mut self, now: Instant, by: f32) {
        self.0.retain(|(at, _)| now.saturating_duration_since(*at) <= SPEED_OVER);
        self.0.push((now, by));
    }

    /// When they count as lifted, if they are down.
    fn lifted_at(&self) -> Option<Instant> {
        self.0.last().map(|(at, _)| *at + LIFTED)
    }

    /// The speed over the last moves, in pixels a second: 0 for a tap, for
    /// fingers that were stopping, and for a change of direction.
    fn speed(&self) -> f32 {
        let (Some(first), Some(last)) = (self.0.first(), self.0.last()) else { return 0.0 };
        let took = last.0.saturating_duration_since(first.0).as_secs_f32();
        if self.0.len() < 3 || took <= 0.0 || self.0.iter().any(|(_, by)| by * last.1 < 0.0) {
            return 0.0;
        }
        // the first move's distance was made before the first time
        let speed = self.0.iter().skip(1).map(|(_, by)| by).sum::<f32>() / took;
        if speed.abs() < STILL { 0.0 } else { speed.clamp(-FASTEST, FASTEST) }
    }
}

// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

/// The list's tree state: scroll offset, geometry, focus, pointer.
#[derive(Debug, Clone, Default)]
pub struct State {
    offset: f32,
    /// The offset the rows were built for; a difference asks for a relayout.
    built_offset: f32,
    geometry: Geometry,
    /// The index of the first built row (so trees follow their rows).
    first: usize,
    focused: bool,
    visible: bool,
    modifiers: Modifiers,
    last_click: Option<Click>,
    /// Dragging the thumb: where inside it the pointer grabbed.
    drag: Option<f32>,
    hovered: Option<usize>,
    bar_hovered: bool,
    movement: Option<Movement>,
    fingers: Fingers,
}

impl State {
    /// Go to `offset` now; whatever was moving stops.
    fn set_offset(&mut self, offset: f32) -> bool {
        self.movement = None;
        self.fingers.0.clear();
        self.place(offset)
    }

    fn place(&mut self, offset: f32) -> bool {
        let new = self.geometry.clamp(offset);
        let changed = new != self.offset;
        self.offset = new;
        changed
    }

    /// The wheel turned by `dy`: ease there. More notches add to the goal,
    /// not to where the list happens to be. Whether anything moves.
    fn step(&mut self, dy: f32, now: Instant) -> bool {
        let goal = match self.movement {
            // turned back: from here, not from a goal further on
            Some(Movement::Step { to, .. }) if (to - self.offset) * dy >= 0.0 => to,
            _ => self.offset,
        };
        let to = self.geometry.clamp(goal + dy);
        let motion = &theme::tokens().motion;
        let lasts = motion.travel(motion.fast());
        if lasts.is_zero() {
            return self.set_offset(to);
        }
        self.fingers.0.clear();
        if to == self.offset {
            self.movement = None;
            return false;
        }
        self.movement = Some(Movement::Step { from: self.offset, to, start: now, lasts, easing: motion.ease_fast });
        true
    }

    /// The fingers moved by `dy`: the list with them.
    fn follow(&mut self, dy: f32, now: Instant) -> bool {
        self.movement = None;
        self.fingers.moved(now, dy);
        self.place(self.offset + dy)
    }

    /// A frame at `now`: the movement goes on, or the lifted fingers start a
    /// glide. When the next frame is needed, if one is.
    fn frame(&mut self, now: Instant) -> Option<window::RedrawRequest> {
        if let Some(lifted) = self.fingers.lifted_at() {
            if now < lifted {
                return Some(window::RedrawRequest::At(lifted));
            }
            let speed = self.fingers.speed();
            self.fingers.0.clear();
            let motion = &theme::tokens().motion;
            let fades = motion.travel(motion.slow());
            if speed != 0.0 && !fades.is_zero() {
                self.movement = Some(Movement::Glide { from: self.offset, speed, start: now, fades });
            }
        }
        let movement = self.movement?;
        let (at, arrived) = movement.at(now);
        self.place(at);
        // the end of the list stops it too
        if arrived || self.offset != at {
            self.movement = None;
            return None;
        }
        Some(window::RedrawRequest::NextFrame)
    }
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

impl ScrollableState for State {
    fn snap_to(&mut self, offset: RelativeOffset<Option<f32>>) {
        if let Some(y) = offset.y {
            self.set_offset(y * self.geometry.max_offset());
        }
    }
    fn scroll_to(&mut self, offset: AbsoluteOffset<Option<f32>>) {
        if let Some(y) = offset.y {
            self.set_offset(y);
        }
    }
    fn scroll_by(&mut self, offset: AbsoluteOffset, _bounds: Rectangle, _content_bounds: Rectangle) {
        self.set_offset(self.offset + offset.y);
    }
}

// ---------------------------------------------------------------------------
// The widget
// ---------------------------------------------------------------------------

type Build<'a, Message> = Box<dyn Fn(usize) -> Element<'a, Message> + 'a>;
type PickFn<'a, Message> = Box<dyn Fn(Pick) -> Message + 'a>;
type IndexFn<'a, Message> = Box<dyn Fn(usize) -> Message + 'a>;

/// A virtual list or grid. Build with [`virtual_list`] or [`virtual_grid`].
pub struct VirtualList<'a, Message> {
    len: usize,
    build: Build<'a, Message>,
    cells: Cells,
    /// The selection's cursor, when a selection was given.
    focus: Option<usize>,
    has_selection: bool,
    on_select: Option<PickFn<'a, Message>>,
    on_activate: Option<IndexFn<'a, Message>>,
    id: Option<Id>,
    width: Length,
    height: Length,
    radius: Option<f32>,
    // built for this layout
    rows: Vec<Element<'a, Message>>,
    first: usize,
}

/// A list of `len` rows, `row(i)` building row `i`. Rows are `Density::Default`
/// (32px) tall unless [`VirtualList::density`] or [`VirtualList::row_height`]
/// says otherwise.
pub fn virtual_list<'a, Message: Clone + 'a>(
    len: usize,
    row: impl Fn(usize) -> Element<'a, Message> + 'a,
) -> VirtualList<'a, Message> {
    let t = theme::tokens();
    VirtualList::new(len, row, Cells::Rows { height: t.size.control_lg })
}

/// A grid of `len` cells, `cell(i)` building cell `i`; as many columns as fit,
/// stretched to share the width. Cells are at least two `control-2xl` (96px)
/// wide and 96px tall, `space-s` apart, unless [`VirtualList::cell`] and
/// [`VirtualList::gap`] say otherwise.
pub fn virtual_grid<'a, Message: Clone + 'a>(
    len: usize,
    cell: impl Fn(usize) -> Element<'a, Message> + 'a,
) -> VirtualList<'a, Message> {
    let t = theme::tokens();
    let side = 2.0 * t.size.control_2xl;
    VirtualList::new(len, cell, Cells::Grid { cell: Size::new(side, side), gap: t.size.space_s, stretch: true })
}

impl<'a, Message: Clone + 'a> VirtualList<'a, Message> {
    fn new(len: usize, build: impl Fn(usize) -> Element<'a, Message> + 'a, cells: Cells) -> Self {
        VirtualList {
            len,
            build: Box::new(build),
            cells,
            focus: None,
            has_selection: false,
            on_select: None,
            on_activate: None,
            id: None,
            width: Length::Fill,
            height: Length::Fill,
            radius: None,
            rows: Vec::new(),
            first: 0,
        }
    }

    /// Row height from the List row card: Dense 28, Default 32, Tall 48. A row
    /// with a description needs `Tall`.
    pub fn density(mut self, d: Density) -> Self {
        let s = &theme::tokens().size;
        let height = match d {
            Density::Dense => s.control_md,
            Density::Default => s.control_lg,
            Density::Tall => s.control_2xl,
        };
        self.cells = Cells::Rows { height };
        self
    }
    /// An exact row height (built from tokens), for rows the densities don't fit.
    pub fn row_height(mut self, height: f32) -> Self {
        self.cells = Cells::Rows { height: height.max(1.0) };
        self
    }
    /// The grid's cell size: its height, and the least width a column takes
    /// (the exact width with [`VirtualList::stretch`]`(false)`).
    pub fn cell(mut self, size: Size) -> Self {
        let (gap, stretch) = match self.cells {
            Cells::Grid { gap, stretch, .. } => (gap, stretch),
            Cells::Rows { .. } => (theme::tokens().size.space_s, true),
        };
        self.cells = Cells::Grid { cell: Size::new(size.width.max(1.0), size.height.max(1.0)), gap, stretch };
        self
    }
    /// The grid's gap between cells (both ways).
    pub fn gap(mut self, gap: f32) -> Self {
        if let Cells::Grid { cell, stretch, .. } = self.cells {
            self.cells = Cells::Grid { cell, gap: gap.max(0.0), stretch };
        }
        self
    }
    /// A grid's cells stretch to share the width, the first column at x 0
    /// (`true`, the default: CSS `repeat(auto-fill, minmax(<cell width>,
    /// 1fr))`), or keep exactly the cell's size with the block of columns
    /// centred (`false`). No effect on a list.
    pub fn stretch(mut self, stretch: bool) -> Self {
        if let Cells::Grid { cell, gap, .. } = self.cells {
            self.cells = Cells::Grid { cell, gap, stretch };
        }
        self
    }
    /// The selection whose cursor the list moves and rings. Without one the
    /// keys scroll instead of moving a cursor.
    pub fn selection(mut self, selection: &Selection) -> Self {
        self.focus = selection.focus();
        self.has_selection = true;
        self
    }
    /// Clicks and keys that pick an item, as a [`Pick`] for
    /// [`Selection::apply`]. Without it the list is not interactive.
    pub fn on_select(mut self, f: impl Fn(Pick) -> Message + 'a) -> Self {
        self.on_select = Some(Box::new(f));
        self
    }
    /// Enter on the cursor's item or a double click: open it.
    pub fn on_activate(mut self, f: impl Fn(usize) -> Message + 'a) -> Self {
        self.on_activate = Some(Box::new(f));
        self
    }
    /// An id for [`scroll_to`] and iced's scrollable operations.
    pub fn id(mut self, id: impl Into<Id>) -> Self {
        self.id = Some(id.into());
        self
    }
    pub fn width(mut self, w: impl Into<Length>) -> Self {
        self.width = w.into();
        self
    }
    pub fn height(mut self, h: impl Into<Length>) -> Self {
        self.height = h.into();
        self
    }
    /// The corner radius of the hover and the ring: `secondary` (rows) or
    /// `primary` (cells) unless told otherwise.
    pub fn radius(mut self, r: f32) -> Self {
        self.radius = Some(r);
        self
    }

    fn enabled(&self) -> bool {
        self.on_select.is_some() || self.on_activate.is_some()
    }

    fn radius_value(&self) -> f32 {
        self.radius.unwrap_or_else(|| {
            let sh = &theme::tokens().shape;
            match self.cells {
                Cells::Rows { .. } => sh.secondary,
                Cells::Grid { .. } => sh.primary,
            }
        })
    }

    fn step_for(&self, key: &Key, cols: usize) -> Option<Step> {
        let grid = matches!(self.cells, Cells::Grid { .. });
        Some(match key {
            Key::Named(Named::ArrowDown) => {
                if grid {
                    Step::Down(cols)
                } else {
                    Step::Next
                }
            }
            Key::Named(Named::ArrowUp) => {
                if grid {
                    Step::Up(cols)
                } else {
                    Step::Previous
                }
            }
            Key::Named(Named::ArrowRight) if grid => Step::Next,
            Key::Named(Named::ArrowLeft) if grid => Step::Previous,
            Key::Named(Named::PageDown) => Step::PageDown,
            Key::Named(Named::PageUp) => Step::PageUp,
            Key::Named(Named::Home) => Step::First,
            Key::Named(Named::End) => Step::Last,
            _ => return None,
        })
    }

    /// The scrollbar's thumb and track, when the content overflows.
    fn bar(&self, state: &State, bounds: Rectangle) -> Option<(Rectangle, Rectangle)> {
        let g = &state.geometry;
        if g.max_offset() <= 0.0 {
            return None;
        }
        let s = &theme::tokens().size;
        let (thumb_w, margin, track_w, min_thumb) = (s.space_xs, s.space_xxs, s.space_s, s.control_lg);
        let track =
            Rectangle { x: bounds.x + bounds.width - track_w, y: bounds.y, width: track_w, height: bounds.height };
        let run = (bounds.height - 2.0 * margin).max(0.0);
        let thumb_h = (run * g.viewport.height / g.content_height).max(min_thumb).min(run);
        let travel = run - thumb_h;
        let y = bounds.y + margin + travel * (state.offset / g.max_offset());
        let thumb = Rectangle { x: bounds.x + bounds.width - margin - thumb_w, y, width: thumb_w, height: thumb_h };
        Some((thumb, track))
    }

    /// The offset that puts the thumb's top at `thumb_y`.
    fn offset_for_thumb(&self, state: &State, bounds: Rectangle, thumb_y: f32) -> f32 {
        let Some((thumb, _)) = self.bar(state, bounds) else { return state.offset };
        let margin = theme::tokens().size.space_xxs;
        let travel = (bounds.height - 2.0 * margin - thumb.height).max(1.0);
        (thumb_y - bounds.y - margin) / travel * state.geometry.max_offset()
    }
}

impl<'a, Message: Clone + 'a> Widget<Message, Theme, Renderer> for VirtualList<'a, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        Vec::new()
    }

    fn diff(&self, _tree: &mut Tree) {
        // rows are built in `layout`, where their trees are diffed one by one
    }

    fn size(&self) -> Size<Length> {
        Size::new(self.width, self.height)
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let limits = limits.width(self.width).height(self.height);
        let width = limits.max().width;
        let mut geometry = Geometry::new(self.cells, self.len, width);
        let size = limits.resolve(self.width, self.height, Size::new(width, geometry.content_height));
        geometry.viewport = size;

        let state = tree.state.downcast_mut::<State>();
        state.geometry = geometry;
        state.offset = geometry.clamp(state.offset);
        let offset = state.offset;
        let range = geometry.visible(offset);

        // keep the tree of a row that stays visible; new rows get new trees
        let old_first = state.first;
        let mut old: Vec<Option<Tree>> = std::mem::take(&mut tree.children).into_iter().map(Some).collect();
        let mut children = Vec::with_capacity(range.len());
        let mut nodes = Vec::with_capacity(range.len());
        self.rows.clear();
        for i in range.clone() {
            let mut el = (self.build)(i);
            let mut child = (i >= old_first)
                .then(|| old.get_mut(i - old_first).and_then(Option::take))
                .flatten()
                .unwrap_or_else(|| Tree::new(&el));
            child.diff(&el);
            let cell = geometry.rect(i);
            let node = el.as_widget_mut().layout(&mut child, renderer, &Limits::new(Size::ZERO, cell.size()));
            let inner = node.size();
            let node = node.move_to(Point::new(
                cell.x + ((cell.width - inner.width) / 2.0).max(0.0),
                cell.y - offset + ((cell.height - inner.height) / 2.0).max(0.0),
            ));
            self.rows.push(el);
            children.push(child);
            nodes.push(node);
        }
        tree.children = children;
        state.first = range.start;
        state.built_offset = offset;
        self.first = range.start;
        Node::with_children(size, nodes)
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        let bounds = layout.bounds();
        let Tree { state, children, .. } = tree;
        let state = state.downcast_mut::<State>();
        if self.enabled() || state.focused {
            operation.focusable(self.id.as_ref(), bounds, state);
        }
        // Rows are laid out where they are drawn, so unlike iced's scrollable
        // the list reports no translation: what operations see is on screen.
        operation.scrollable(self.id.as_ref(), bounds, bounds, Vector::ZERO, state);
        operation.custom(self.id.as_ref(), bounds, state);
        operation.traverse(&mut |operation| {
            for ((row, tree), layout) in self.rows.iter_mut().zip(children.iter_mut()).zip(layout.children()) {
                row.as_widget_mut().operate(tree, layout, renderer, operation);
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
        _viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        for ((row, child), layout) in self.rows.iter_mut().zip(tree.children.iter_mut()).zip(layout.children()) {
            if layout.bounds().intersects(&bounds) {
                row.as_widget_mut().update(child, event, layout, cursor, renderer, clipboard, shell, &bounds);
            }
        }

        let state = tree.state.downcast_mut::<State>();
        let bar = self.bar(state, bounds);
        match event {
            Event::Window(window::Event::RedrawRequested(now)) => {
                match state.frame(*now) {
                    Some(window::RedrawRequest::NextFrame) => shell.request_redraw(),
                    Some(window::RedrawRequest::At(at)) => shell.request_redraw_at(at),
                    _ => {}
                }
                if state.offset != state.built_offset {
                    shell.invalidate_layout();
                }
            }
            Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => state.modifiers = *m,
            Event::Mouse(mouse::Event::CursorMoved { .. }) | Event::Touch(touch::Event::FingerMoved { .. }) => {
                if let (Some(grab), Some(p)) = (state.drag, cursor.position()) {
                    let target = self.offset_for_thumb(state, bounds, p.y - grab);
                    if state.set_offset(target) {
                        shell.invalidate_layout();
                    }
                    shell.request_redraw();
                    shell.capture_event();
                    return;
                }
                let over_bar = bar.is_some_and(|(_, track)| cursor.is_over(track));
                let hovered = if over_bar || !self.enabled() {
                    None
                } else {
                    cursor
                        .position_in(bounds)
                        .and_then(|p| state.geometry.index_at(Point::new(p.x, p.y + state.offset)))
                };
                if hovered != state.hovered || over_bar != state.bar_hovered {
                    state.hovered = hovered;
                    state.bar_hovered = over_bar;
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta })
                if cursor.is_over(bounds) && !shell.is_event_captured() =>
            {
                let now = Instant::now();
                let moves = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => state.step(-y * WHEEL_LINE, now),
                    mouse::ScrollDelta::Pixels { y, .. } => state.follow(-y, now),
                };
                if moves {
                    if state.offset != state.built_offset {
                        shell.invalidate_layout();
                    }
                    shell.request_redraw();
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerPressed { .. }) => {
                if shell.is_event_captured() {
                    return;
                }
                let Some(p) = cursor.position() else { return };
                if bounds.contains(p) {
                    // a press stops the list where it is
                    state.set_offset(state.offset);
                }
                if let Some((thumb, track)) = bar
                    && track.contains(p)
                {
                    if thumb.contains(p) {
                        state.drag = Some(p.y - thumb.y);
                    } else {
                        // a click on the track centres the thumb there
                        let target = self.offset_for_thumb(state, bounds, p.y - thumb.height / 2.0);
                        if state.set_offset(target) {
                            shell.invalidate_layout();
                        }
                        state.drag = Some(thumb.height / 2.0);
                    }
                    shell.request_redraw();
                    shell.capture_event();
                    return;
                }
                let was_visible = state.visible;
                if self.enabled() && bounds.contains(p) {
                    state.focused = true;
                    state.visible = false;
                    let local = Point::new(p.x - bounds.x, p.y - bounds.y + state.offset);
                    if let Some(i) = state.geometry.index_at(local) {
                        let click = Click::new(p, mouse::Button::Left, state.last_click);
                        state.last_click = Some(click);
                        let double = click.kind() == click::Kind::Double;
                        match (&self.on_activate, &self.on_select) {
                            (Some(open), _) if double => shell.publish(open(i)),
                            (_, Some(pick)) => shell.publish(pick(Pick::Click(i, state.modifiers))),
                            _ => {}
                        }
                        shell.capture_event();
                    }
                } else if state.focused {
                    state.unfocus();
                }
                if was_visible {
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(_))
            | Event::Touch(touch::Event::FingerLifted { .. })
            | Event::Touch(touch::Event::FingerLost { .. }) => {
                if state.drag.take().is_some() {
                    shell.request_redraw();
                }
            }
            Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. })
                if state.focused && !shell.is_event_captured() =>
            {
                let g = state.geometry;
                if let Some(step) = self.step_for(key, g.cols) {
                    if self.has_selection
                        && let Some(pick) = &self.on_select
                    {
                        if let Some(target) = step.target(self.focus, self.len, g.page()) {
                            let reveal = g.reveal(state.offset, target);
                            if state.set_offset(reveal) {
                                shell.invalidate_layout();
                            }
                            state.visible = true;
                            shell.publish(pick(Pick::Move(target, *modifiers)));
                        }
                    } else {
                        let max = g.max_offset();
                        let target = match step {
                            Step::Next | Step::Down(_) => state.offset + g.pitch.height,
                            Step::Previous | Step::Up(_) => state.offset - g.pitch.height,
                            Step::PageDown => state.offset + g.viewport.height,
                            Step::PageUp => state.offset - g.viewport.height,
                            Step::First => 0.0,
                            Step::Last => max,
                        };
                        if state.set_offset(target) {
                            shell.invalidate_layout();
                        }
                        state.visible = true;
                    }
                    shell.request_redraw();
                    shell.capture_event();
                    return;
                }
                match key {
                    Key::Named(Named::Enter) => {
                        if let (Some(open), Some(i)) = (&self.on_activate, self.focus) {
                            shell.publish(open(i));
                            shell.capture_event();
                        }
                    }
                    Key::Named(Named::Space) => {
                        if let (Some(pick), Some(_)) = (&self.on_select, self.focus) {
                            shell.publish(pick(Pick::Toggle));
                            shell.capture_event();
                        }
                    }
                    Key::Character(c) if c.as_str() == "a" && modifiers.control() => {
                        if let Some(pick) = &self.on_select {
                            shell.publish(pick(Pick::All(self.len)));
                            shell.capture_event();
                        }
                    }
                    _ => {}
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
        _viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let state = tree.state.downcast_ref::<State>();
        let g = &state.geometry;
        let radius = self.radius_value();
        let shift = Vector::new(bounds.x, bounds.y - state.offset);
        let bar = self.bar(state, bounds);

        renderer.with_layer(bounds, |renderer| {
            // hover, from the List row card (`surface-hover`)
            if self.on_select.is_some()
                && state.drag.is_none()
                && !state.bar_hovered
                && let Some(i) =
                    cursor.position_in(bounds).and_then(|p| g.index_at(Point::new(p.x, p.y + state.offset)))
                && let Some(bg) =
                    button::Catalog::style(theme, &BtnClass::Row { selected: false }, button::Status::Hovered)
                        .background
            {
                renderer.fill_quad(
                    Quad {
                        bounds: g.rect(i) + shift,
                        border: border::rounded(radius),
                        shadow: Default::default(),
                        snap: true,
                    },
                    bg,
                );
            }
            for ((row, child), layout) in self.rows.iter().zip(&tree.children).zip(layout.children()) {
                if layout.bounds().intersects(&bounds) {
                    row.as_widget().draw(child, renderer, theme, style, layout, cursor, &bounds);
                }
            }
            if state.focused && state.visible {
                match (self.has_selection, self.focus) {
                    (true, Some(i)) if i < self.len => {
                        focus::draw_ring(renderer, theme, g.rect(i) + shift, Ring::Inside, radius);
                    }
                    _ => focus::draw_ring(renderer, theme, bounds, Ring::Inside, theme.tokens().shape.rounded),
                }
            }
            if let Some((thumb, track)) = bar {
                let active = state.drag.is_some() || state.bar_hovered;
                let status = if state.drag.is_some() {
                    scrollable::Status::Dragged {
                        is_horizontal_scrollbar_dragged: false,
                        is_vertical_scrollbar_dragged: true,
                        is_horizontal_scrollbar_disabled: true,
                        is_vertical_scrollbar_disabled: false,
                    }
                } else if state.bar_hovered {
                    scrollable::Status::Hovered {
                        is_horizontal_scrollbar_hovered: false,
                        is_vertical_scrollbar_hovered: true,
                        is_horizontal_scrollbar_disabled: true,
                        is_vertical_scrollbar_disabled: false,
                    }
                } else {
                    scrollable::Status::Active {
                        is_horizontal_scrollbar_disabled: true,
                        is_vertical_scrollbar_disabled: false,
                    }
                };
                let rail =
                    scrollable::Catalog::style(theme, &<Theme as scrollable::Catalog>::default(), status).vertical_rail;
                if active {
                    // the track shows on hover: 8px `surface-hover`
                    renderer.fill_quad(
                        Quad { bounds: track, border: Border::default(), shadow: Default::default(), snap: true },
                        Background::Color(color(theme.tokens().color.surface_hover)),
                    );
                }
                renderer.fill_quad(
                    Quad { bounds: thumb, border: rail.scroller.border, shadow: Default::default(), snap: true },
                    rail.scroller.background,
                );
            }
        });
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let bounds = layout.bounds();
        let state = tree.state.downcast_ref::<State>();
        if state.drag.is_some() || self.bar(state, bounds).is_some_and(|(_, track)| cursor.is_over(track)) {
            return mouse::Interaction::Idle;
        }
        let inner = self
            .rows
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .filter(|((_, _), l)| cursor.is_over(l.bounds()))
            .map(|((row, child), l)| row.as_widget().mouse_interaction(child, l, cursor, &bounds, renderer))
            .find(|i| *i != mouse::Interaction::None);
        match inner {
            Some(i) => i,
            None if self.enabled()
                && cursor
                    .position_in(bounds)
                    .and_then(|p| state.geometry.index_at(Point::new(p.x, p.y + state.offset)))
                    .is_some() =>
            {
                mouse::Interaction::Pointer
            }
            None => mouse::Interaction::None,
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
        overlay::from_children(&mut self.rows, tree, layout, renderer, viewport, translation)
    }
}

impl<'a, Message: Clone + 'a> From<VirtualList<'a, Message>> for Element<'a, Message> {
    fn from(v: VirtualList<'a, Message>) -> Self {
        Element::new(v)
    }
}

// ---------------------------------------------------------------------------
// Tasks
// ---------------------------------------------------------------------------

struct ScrollToIndex {
    target: Id,
    index: usize,
}

impl<T> Operation<T> for ScrollToIndex {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<T>)) {
        operate(self);
    }
    fn custom(&mut self, id: Option<&Id>, _bounds: Rectangle, state: &mut dyn Any) {
        if id == Some(&self.target)
            && let Some(s) = state.downcast_mut::<State>()
        {
            let offset = s.geometry.reveal(s.offset, self.index);
            s.set_offset(offset);
        }
    }
}

/// Scroll the list with `id` the least that shows item `index` whole (a search
/// hit, the file just created). Nothing moves when it is already in view.
pub fn scroll_to<Message: Send + 'static>(id: impl Into<Id>, index: usize) -> Task<Message> {
    widget::operate(ScrollToIndex { target: id.into(), index })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(len: usize, viewport: f32) -> Geometry {
        let mut g = Geometry::new(Cells::Rows { height: 32.0 }, len, 400.0);
        g.viewport = Size::new(400.0, viewport);
        g
    }

    #[test]
    fn rows_fill_the_width_and_stack() {
        let g = rows(1000, 320.0);
        assert_eq!(g.cols, 1);
        assert_eq!(g.content_height, 32_000.0);
        assert_eq!(g.max_offset(), 32_000.0 - 320.0);
        assert_eq!(g.rect(3), Rectangle::new(Point::new(0.0, 96.0), Size::new(400.0, 32.0)));
        assert_eq!(g.index_at(Point::new(10.0, 100.0)), Some(3));
        assert_eq!(g.index_at(Point::new(10.0, 32_001.0)), None, "below the last row");
        assert_eq!(g.page(), 10);
    }

    #[test]
    fn only_the_viewport_plus_overscan_is_built() {
        let g = rows(100_000, 320.0);
        assert_eq!(g.visible(0.0), 0..11);
        assert_eq!(g.visible(3_200.0), 99..111);
        assert_eq!(g.visible(3_210.0), 99..112, "a part row at the top and the bottom");
        assert_eq!(g.visible(g.max_offset()), 99_989..100_000);
        assert_eq!(rows(0, 320.0).visible(0.0), 0..0);
    }

    #[test]
    fn reveal_moves_the_least() {
        let g = rows(1000, 320.0);
        assert_eq!(g.reveal(0.0, 5), 0.0, "already visible");
        assert_eq!(g.reveal(0.0, 10), 32.0, "one row past the bottom");
        assert_eq!(g.reveal(320.0, 9), 288.0, "one row above the top");
        assert_eq!(g.reveal(0.0, 999), g.max_offset());
        assert_eq!(g.reveal(0.0, 5_000), g.max_offset(), "past the end clamps");
        assert_eq!(rows(0, 320.0).reveal(0.0, 3), 0.0);
    }

    fn grid(cell: f32, gap: f32, stretch: bool, len: usize, width: f32) -> Geometry {
        Geometry::new(Cells::Grid { cell: Size::new(cell, cell), gap, stretch }, len, width)
    }

    #[test]
    fn a_fixed_grid_takes_as_many_columns_as_fit_and_centres_them() {
        let mut g = grid(96.0, 8.0, false, 10, 400.0);
        g.viewport = Size::new(400.0, 300.0);
        // 3 × 96 + 2 × 8 = 304 fits; 4 × 96 + 3 × 8 = 408 doesn't
        assert_eq!(g.cols, 3);
        assert_eq!(g.x0, 48.0);
        assert_eq!(g.content_height, 4.0 * 104.0 - 8.0);
        assert_eq!(g.rect(4), Rectangle::new(Point::new(48.0 + 104.0, 104.0), Size::new(96.0, 96.0)));
        assert_eq!(g.index_at(Point::new(48.0 + 104.0 + 10.0, 110.0)), Some(4));
        assert_eq!(g.index_at(Point::new(48.0 + 98.0, 110.0)), None, "in the gap");
        assert_eq!(g.index_at(Point::new(10.0, 110.0)), None, "left of the block");
        assert_eq!(g.index_at(Point::new(48.0 + 10.0, 3.0 * 104.0 + 10.0)), Some(9));
        assert_eq!(g.index_at(Point::new(48.0 + 104.0 + 10.0, 3.0 * 104.0 + 10.0)), None, "the last row is short");
        assert_eq!(g.page(), 6);
        assert_eq!(grid(96.0, 8.0, false, 10, 50.0).cols, 1);
    }

    #[test]
    fn a_grid_stretches_its_cells_like_css_auto_fill_minmax() {
        // `repeat(auto-fill, minmax(112px, 1fr))`, 4px gaps, 1036px: 8 columns of 126px
        let mut g = grid(112.0, 4.0, true, 20, 1036.0);
        g.viewport = Size::new(1036.0, 400.0);
        assert_eq!(g.cols, 8);
        assert_eq!(g.x0, 0.0, "the first column at the left edge");
        assert_eq!(g.cell, Size::new(126.0, 112.0), "wider, not taller");
        assert_eq!(g.rect(7).x + g.rect(7).width, 1036.0, "the last column ends at the right edge");
        assert_eq!(g.rect(9), Rectangle::new(Point::new(130.0, 116.0), Size::new(126.0, 112.0)));
        assert_eq!(g.index_at(Point::new(2.0, 2.0)), Some(0));
        assert_eq!(g.index_at(Point::new(127.0, 2.0)), None, "in the gap");
        assert_eq!(g.index_at(Point::new(1035.0, 117.0)), Some(15));
        // narrower than one cell: the one column takes the width
        let narrow = grid(112.0, 4.0, true, 3, 80.0);
        assert_eq!((narrow.cols, narrow.cell.width), (1, 80.0));
    }

    #[test]
    fn a_width_computed_as_whole_cells_keeps_its_columns() {
        // an app that computed the cell for a width (n cells and the gaps
        // between) gets n columns back, whatever the rounding
        for width in [517.0_f32, 803.3, 1036.0, 1279.7, 2047.9] {
            for n in 1..=12 {
                let cell = (width - (n - 1) as f32 * 4.0) / n as f32;
                assert_eq!(grid_columns(width, cell, 4.0), n, "{n} columns of {cell} in {width}");
            }
        }
    }

    #[test]
    fn rows_hover_with_the_list_row_cards_surface_hover() {
        // the List row card and the FilePicker grid both say `surface-hover`
        // (ewe Files 0.7's stylesheet used `glass-hover`; the card wins, and on
        // a glass surface the Glass card remaps the role for the whole subtree)
        for theme in [Theme::ewe_dark(), Theme::ewe_light()] {
            let hover = button::Catalog::style(&theme, &BtnClass::Row { selected: false }, button::Status::Hovered);
            assert_eq!(hover.background, Some(Background::Color(color(theme.colors().surface_hover))));
        }
    }

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn a_notch_eases_to_its_goal_and_more_notches_move_it() {
        let start = Instant::now();
        let step = Movement::Step { from: 0.0, to: 60.0, start, lasts: ms(150), easing: Easing::OutCubic };
        assert_eq!(step.at(start), (0.0, false));
        let (half, arrived) = step.at(start + ms(75));
        assert!(half > 30.0 && half < 60.0 && !arrived, "{half}");
        assert_eq!(step.at(start + ms(150)), (60.0, true));

        let mut s = State { geometry: rows(1000, 320.0), ..State::default() };
        s.movement = Some(step);
        assert_eq!(s.frame(start + ms(75)), Some(window::RedrawRequest::NextFrame));
        assert_eq!(s.offset, half);
        assert_eq!(s.frame(start + ms(400)), None, "arrived: no more frames");
        assert_eq!((s.offset, s.movement), (60.0, None));
        // the end of the list ends the movement
        s.movement = Some(Movement::Step { from: 60.0, to: -400.0, start, lasts: ms(150), easing: Easing::OutCubic });
        assert_eq!(s.frame(start + ms(100)), None);
        assert_eq!((s.offset, s.movement), (0.0, None));
    }

    #[test]
    fn lifted_fingers_glide_and_stopping_ones_do_not() {
        let start = Instant::now();
        let mut f = Fingers::default();
        for i in 0..6 {
            f.moved(start + ms(10 * i), 12.0);
        }
        assert!((f.speed() - 1200.0).abs() < 1.0, "{}", f.speed());
        assert_eq!(f.lifted_at(), Some(start + ms(50) + LIFTED));

        // it covers speed × fade and slows all the way
        let glide = Movement::Glide { from: 100.0, speed: f.speed(), start, fades: ms(250) };
        let (a, b, c) = (glide.at(start + ms(100)).0, glide.at(start + ms(200)).0, glide.at(start + ms(300)).0);
        assert!(100.0 < a && a < b && b < c && b - a > c - b, "{a} {b} {c}");
        assert!(glide.at(start + ms(3000)).1 && glide.at(start + ms(3000)).0 <= 400.0);

        // a tap, fingers coming to rest, a turn: nothing glides
        let mut tap = Fingers::default();
        tap.moved(start, 9.0);
        assert_eq!(tap.speed(), 0.0);
        let mut rest = Fingers::default();
        for i in 0..6 {
            rest.moved(start + ms(10 * i), 0.5);
        }
        assert_eq!(rest.speed(), 0.0);
        let mut turn = Fingers::default();
        for (i, by) in [14.0, 9.0, -6.0].into_iter().enumerate() {
            turn.moved(start + ms(10 * i as u64), by);
        }
        assert_eq!(turn.speed(), 0.0);
    }

    #[test]
    fn an_operation_stops_what_was_moving() {
        let start = Instant::now();
        let mut s = State { geometry: rows(1000, 320.0), ..State::default() };
        s.movement = Some(Movement::Glide { from: 0.0, speed: 2000.0, start, fades: ms(250) });
        s.fingers.moved(start, 4.0);
        ScrollableState::scroll_to(&mut s, AbsoluteOffset { x: None, y: Some(640.0) });
        assert_eq!(s.frame(start + ms(100)), None);
        assert_eq!(s.offset, 640.0);
    }

    #[test]
    fn the_state_clamps_and_answers_iced_scroll_operations() {
        let mut s = State { geometry: rows(100, 320.0), ..State::default() };
        assert!(s.set_offset(100.0));
        assert!(!s.set_offset(100.0));
        s.set_offset(-5.0);
        assert_eq!(s.offset, 0.0);
        s.set_offset(1e9);
        assert_eq!(s.offset, s.geometry.max_offset());
        ScrollableState::snap_to(&mut s, RelativeOffset { x: None, y: Some(0.5) });
        assert_eq!(s.offset, s.geometry.max_offset() / 2.0);
        ScrollableState::scroll_to(&mut s, AbsoluteOffset { x: None, y: Some(64.0) });
        assert_eq!(s.offset, 64.0);
        ScrollableState::scroll_by(
            &mut s,
            AbsoluteOffset { x: 0.0, y: 32.0 },
            Rectangle::default(),
            Rectangle::default(),
        );
        assert_eq!(s.offset, 96.0);
    }
}
