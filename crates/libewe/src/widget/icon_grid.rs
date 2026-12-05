//! Icon grid: tiles with an icon, an app icon or a thumbnail over a label of
//! up to two lines, wrapping to the width — a folder in Grid view, the
//! launcher's apps. No card of its own; it is the FilePicker's **Grid**
//! ("square cells of 2 × `control-2xl` + `space-md`. A picture shows its
//! thumbnail at `icon-4xl` … anything else shows its glyph at `icon-3xl`. Up to
//! two lines of `caption`") with its states ("hover `surface-hover`; selected
//! `accent-subtle`; the keyboard cursor gets a `focus-width` `focus-ring` on
//! its edge") and the launcher grid's tile (`.ewe-gridapp`: `primary` radius,
//! the name in `text-secondary`, `text-primary` when selected).
//!
//! ```ignore
//! use ewe::widget::{icon_grid, grid_tile};
//! icon_grid(self.entries.iter().map(|e| {
//!     let tile = grid_tile(&e.name).selected(self.selection.contains(e.index));
//!     match e.kind {
//!         Kind::Folder => tile.icon("folder").accent(true),
//!         Kind::Picture => tile.thumbnail(self.images.get(&e.thumb)),
//!         Kind::App => tile.app_icon(&e.desktop_id),
//!         _ => tile.icon(e.glyph),
//!     }
//! }))
//! .on_select(|index, modifiers| Msg::Select(index, modifiers))   // click, Space, arrows
//! .on_activate(Msg::Open)                                        // double click, Enter
//! ```
//!
//! - **Layout:** as many columns of at least [`IconGrid::cell`] as fit (at
//!   least one), stretched to share the width; `space-xs` between tiles;
//!   every tile is as tall as the tallest, so rows line up. Tiles outside the
//!   viewport are not drawn.
//! - **Selection is the app's.** The grid reports what was picked —
//!   `on_select(index, modifiers)` for a click, Space or an arrow key (Ctrl
//!   with an arrow only moves the cursor) — and draws `selected` as given.
//!   An app's selection model turns Ctrl into "toggle" and Shift into
//!   "extend" (feat/core's selection model consumes exactly this pair).
//! - **Keyboard:** the grid is one Tab stop (the cursor tile: the one last
//!   clicked or moved to, else the first selected, else the first). Arrows
//!   move the cursor (Up/Down by a row), Home/End to the ends, Enter
//!   activates, Space selects.
//! - **Hand-off to a virtual grid:** this grid builds every tile. The
//!   virtual grid (feat/core) can reuse it unchanged for the visible window
//!   only: give it the window's tiles, offset the indices it reports by the
//!   window's first index ([`IconGrid::first_index`]), and keep the cursor
//!   there ([`IconGrid::cursor`]); [`columns_for`] is the column count both
//!   must agree on.

use iced::advanced::layout::{self, Layout};
use iced::advanced::mouse::{self, click};
use iced::advanced::text::{self as core_text, Paragraph as _};
use iced::advanced::widget::text as text_widget;
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Shell, Widget, overlay, renderer};
use iced::keyboard::{self, Modifiers, key::Named};
use iced::widget::text::{Catalog as _, LineHeight, Shaping, Wrapping};
use iced::widget::{column, container};
use iced::{Alignment, Event, Length, Padding, Pixels, Point, Rectangle, Size, Vector};

use crate::focus::{self, Ring};
use crate::icon::{IconSize, icon};
use crate::theme::{self, Button as BtnClass, Text as TextClass, Theme};
use crate::typography::Type;
use crate::widget::app_icon::app_icon;
use crate::widget::ellipsis::fit;
use crate::widget::image::{Corner, Fit, ImageState, image};
use crate::{Element, Renderer};

// ---------------------------------------------------------------------------
// Tiles
// ---------------------------------------------------------------------------

enum Visual<'a, Message> {
    Icon { name: &'a str, accent: bool },
    AppIcon(String),
    Thumbnail(ImageState),
    Element(Element<'a, Message>),
}

/// One tile. Build with [`grid_tile`].
pub struct GridTile<'a, Message> {
    label: String,
    visual: Visual<'a, Message>,
    selected: bool,
    dimmed: bool,
    drop: bool,
}

/// A tile labelled `label` (two lines at most, then "…"), with a `file` glyph
/// until it gets a visual.
pub fn grid_tile<'a, Message>(label: impl Into<String>) -> GridTile<'a, Message> {
    GridTile {
        label: label.into(),
        visual: Visual::Icon { name: "file", accent: false },
        selected: false,
        dimmed: false,
        drop: false,
    }
}

impl<'a, Message> GridTile<'a, Message> {
    /// A Lucide glyph at `icon-3xl`, `text-secondary`.
    pub fn icon(mut self, name: &'a str) -> Self {
        let accent = matches!(self.visual, Visual::Icon { accent: true, .. });
        self.visual = Visual::Icon { name, accent };
        self
    }
    /// The glyph in `accent-text` (folders).
    pub fn accent(mut self, accent: bool) -> Self {
        if let Visual::Icon { name, .. } = self.visual {
            self.visual = Visual::Icon { name, accent };
        }
        self
    }
    /// An app's icon at `icon-3xl` (by desktop file id or icon name).
    pub fn app_icon(mut self, name: impl Into<String>) -> Self {
        self.visual = Visual::AppIcon(name.into());
        self
    }
    /// A picture at `icon-4xl` (an [`ImageState`] from `Images::get`, or a
    /// decoded handle): a skeleton while it loads.
    pub fn thumbnail(mut self, state: impl Into<ImageState>) -> Self {
        self.visual = Visual::Thumbnail(state.into());
        self
    }
    /// Anything else, centred in the `icon-4xl` visual box.
    pub fn element(mut self, e: impl Into<Element<'a, Message>>) -> Self {
        self.visual = Visual::Element(e.into());
        self
    }
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
    /// Cut or hidden: glyph and label in `text-muted`.
    pub fn dimmed(mut self, dimmed: bool) -> Self {
        self.dimmed = dimmed;
        self
    }
    /// Something is dragged over it and may drop: `accent-subtle` with an
    /// `accent` outline.
    pub fn drop_target(mut self, drop: bool) -> Self {
        self.drop = drop;
        self
    }
}

impl<'a, Message: 'a> GridTile<'a, Message> {
    fn content(self) -> Element<'a, Message> {
        let t = theme::tokens();
        let s = &t.size;
        let tone = |c: TextClass| if self.dimmed { TextClass::Muted } else { c };
        let visual: Element<'a, Message> = match self.visual {
            Visual::Icon { name, accent } => icon(name)
                .size(IconSize::Xxxl)
                .class(tone(if accent { TextClass::Accent } else { TextClass::Secondary }))
                .into(),
            Visual::AppIcon(name) => app_icon(name).size(IconSize::Xxxl).into(),
            Visual::Thumbnail(state) => {
                image(state).square(s.icon_4xl).fit(Fit::Contain).corner(Corner::Primary).into()
            }
            Visual::Element(e) => e,
        };
        let label_class = tone(if self.selected { TextClass::Primary } else { TextClass::Secondary });
        container(
            column![
                container(visual).center_x(Length::Fill).center_y(s.icon_4xl),
                Element::new(TileLabel { content: self.label, lines: 2, class: label_class }),
            ]
            .spacing(s.space_xs)
            .align_x(Alignment::Center),
        )
        .padding(Padding::from([s.space_s, s.space_xs]))
        .width(Length::Fill)
        .into()
    }
}

// ---------------------------------------------------------------------------
// A label of at most n lines, centred, "…" at the end of the last
// ---------------------------------------------------------------------------

struct TileLabel {
    content: String,
    lines: usize,
    class: TextClass,
}

struct LabelState<P: core_text::Paragraph> {
    paragraph: P,
    key: Option<(String, u32, u32)>,
}

type Paragraph = <Renderer as core_text::Renderer>::Paragraph;

impl<Message> Widget<Message, Theme, Renderer> for TileLabel {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<LabelState<Paragraph>>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(LabelState::<Paragraph> { paragraph: Paragraph::default(), key: None })
    }
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(&mut self, tree: &mut Tree, _renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let ts = Type::Caption.style();
        let line = ts.line_height;
        let width = limits.max().width;
        let state = tree.state.downcast_mut::<LabelState<Paragraph>>();
        let make = |content: &str| {
            Paragraph::with_text(core_text::Text {
                content,
                bounds: Size::new(width, f32::INFINITY),
                size: Pixels(ts.size),
                line_height: LineHeight::Absolute(Pixels(line)),
                font: crate::font::for_style(&ts),
                align_x: core_text::Alignment::Center,
                align_y: iced::alignment::Vertical::Top,
                shaping: Shaping::Advanced,
                wrapping: Wrapping::WordOrGlyph,
            })
        };
        let key = (self.content.clone(), width.to_bits(), ts.size.to_bits());
        if state.key.as_ref() != Some(&key) {
            let room = self.lines as f32 * line + line / 2.0;
            // "fits" = no more than `lines` lines at this width
            let shown = fit(&self.content, 0.5, |s| if make(s).min_bounds().height <= room { 0.0 } else { 1.0 });
            state.paragraph = make(&shown);
            state.key = Some(key);
        }
        // every label reserves its lines, so tiles line up
        layout::Node::new(Size::new(width, self.lines as f32 * line))
    }

    fn operate(&mut self, _tree: &mut Tree, layout: Layout<'_>, _renderer: &Renderer, operation: &mut dyn Operation) {
        operation.text(None, layout.bounds(), &self.content);
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<LabelState<Paragraph>>();
        text_widget::draw(renderer, style, layout.bounds(), &state.paragraph, theme.style(&self.class), viewport);
    }
}

// ---------------------------------------------------------------------------
// The grid
// ---------------------------------------------------------------------------

/// The default cell width: 2 × `control-2xl` + `space-md` (the FilePicker grid).
pub fn default_cell() -> f32 {
    let s = &theme::tokens().size;
    2.0 * s.control_2xl + s.space_md
}

/// How many columns of at least `cell` fit in `width` with `gap` between
/// them (at least one).
pub fn columns_for(width: f32, cell: f32, gap: f32) -> usize {
    (((width + gap) / (cell + gap)).floor() as usize).max(1)
}

/// The cursor after `key` from `from`, in `count` tiles of `columns` per row.
pub fn move_cursor(key: Named, from: usize, count: usize, columns: usize) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let last = count - 1;
    let columns = columns.max(1);
    Some(match key {
        Named::ArrowLeft => from.saturating_sub(1),
        Named::ArrowRight => (from + 1).min(last),
        Named::ArrowUp => from.checked_sub(columns).unwrap_or(from),
        // a partial last row: Down lands on the last tile
        Named::ArrowDown if from / columns < last / columns => (from + columns).min(last),
        Named::ArrowDown => from,
        Named::Home => 0,
        Named::End => last,
        _ => return None,
    })
}

/// An icon grid. Build with [`icon_grid`].
pub struct IconGrid<'a, Message> {
    tiles: Vec<GridTile<'a, Message>>,
    cell: f32,
    first_index: usize,
    cursor: Option<usize>,
    on_select: Option<Box<dyn Fn(usize, Modifiers) -> Message + 'a>>,
    on_activate: Option<Box<dyn Fn(usize) -> Message + 'a>>,
}

/// A grid of `tiles`.
pub fn icon_grid<'a, Message>(tiles: impl IntoIterator<Item = GridTile<'a, Message>>) -> IconGrid<'a, Message> {
    IconGrid {
        tiles: tiles.into_iter().collect(),
        cell: default_cell(),
        first_index: 0,
        cursor: None,
        on_select: None,
        on_activate: None,
    }
}

impl<'a, Message> IconGrid<'a, Message> {
    /// The smallest a column gets (default [`default_cell`]); columns stretch
    /// to share the width.
    pub fn cell(mut self, px: f32) -> Self {
        self.cell = px;
        self
    }
    /// A tile was picked: its index and the modifiers held (click, Space, an
    /// arrow key without Ctrl). Without it (and `on_activate`) the grid is
    /// not interactive.
    pub fn on_select(mut self, f: impl Fn(usize, Modifiers) -> Message + 'a) -> Self {
        self.on_select = Some(Box::new(f));
        self
    }
    /// A tile was opened: double click, Enter.
    pub fn on_activate(mut self, f: impl Fn(usize) -> Message + 'a) -> Self {
        self.on_activate = Some(Box::new(f));
        self
    }
    /// Where the keyboard cursor starts (a selection model's cursor), as a
    /// reported index. Defaults to the first selected tile.
    pub fn cursor(mut self, index: Option<usize>) -> Self {
        self.cursor = index;
        self
    }
    /// The index of the first tile, for a window of a longer list (a virtual
    /// grid): reported indices are offset by it.
    pub fn first_index(mut self, index: usize) -> Self {
        self.first_index = index;
        self
    }
}

impl<'a, Message: 'a> From<IconGrid<'a, Message>> for Element<'a, Message> {
    fn from(g: IconGrid<'a, Message>) -> Self {
        let looks: Vec<(bool, bool)> = g.tiles.iter().map(|t| (t.selected, t.drop)).collect();
        let start = g
            .cursor
            .map(|c| c.saturating_sub(g.first_index))
            .or_else(|| looks.iter().position(|(s, _)| *s))
            .unwrap_or(0);
        Element::new(Grid {
            contents: g.tiles.into_iter().map(GridTile::content).collect(),
            looks,
            cell: g.cell,
            first_index: g.first_index,
            start,
            on_select: g.on_select,
            on_activate: g.on_activate,
        })
    }
}

struct Grid<'a, Message> {
    contents: Vec<Element<'a, Message>>,
    /// (selected, drop) per tile
    looks: Vec<(bool, bool)>,
    cell: f32,
    first_index: usize,
    start: usize,
    on_select: Option<Box<dyn Fn(usize, Modifiers) -> Message + 'a>>,
    on_activate: Option<Box<dyn Fn(usize) -> Message + 'a>>,
}

#[derive(Debug, Default)]
struct GridState {
    cursor: Option<usize>,
    focus: focus::State,
    hovered: Option<usize>,
    pressed: Option<usize>,
    last_click: Option<click::Click>,
    modifiers: Modifiers,
    columns: usize,
}

impl<'a, Message> Grid<'a, Message> {
    fn gap() -> f32 {
        theme::tokens().size.space_xs
    }
    fn interactive(&self) -> bool {
        !self.contents.is_empty() && (self.on_select.is_some() || self.on_activate.is_some())
    }
    fn cursor(&self, state: &GridState) -> usize {
        state.cursor.unwrap_or(self.start).min(self.contents.len().saturating_sub(1))
    }
    fn tile_at(layout: Layout<'_>, p: Point) -> Option<usize> {
        layout.children().position(|l| l.bounds().contains(p))
    }
    fn select(&self, index: usize, modifiers: Modifiers, shell: &mut Shell<'_, Message>) {
        if let Some(f) = &self.on_select {
            shell.publish(f(self.first_index + index, modifiers));
        }
    }
    fn activate(&self, index: usize, shell: &mut Shell<'_, Message>) {
        if let Some(f) = &self.on_activate {
            shell.publish(f(self.first_index + index));
        }
    }
}

impl<'a, Message> Widget<Message, Theme, Renderer> for Grid<'a, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<GridState>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(GridState::default())
    }
    fn children(&self) -> Vec<Tree> {
        self.contents.iter().map(Tree::new).collect()
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.contents);
    }
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let gap = Self::gap();
        let width = limits.width(Length::Fill).max().width;
        let cols = columns_for(width, self.cell, gap);
        let cell_w = ((width - gap * (cols - 1) as f32) / cols as f32).max(0.0);
        let cell_limits = layout::Limits::new(Size::new(cell_w, 0.0), Size::new(cell_w, f32::INFINITY));
        let mut nodes: Vec<layout::Node> = self
            .contents
            .iter_mut()
            .zip(&mut tree.children)
            .map(|(c, t)| c.as_widget_mut().layout(t, renderer, &cell_limits))
            .collect();
        let row_h = nodes.iter().map(|n| n.size().height).fold(0.0, f32::max);
        // every tile as tall as the tallest: re-lay the shorter ones
        for ((n, c), t) in nodes.iter_mut().zip(self.contents.iter_mut()).zip(&mut tree.children) {
            if n.size().height < row_h {
                let fixed = layout::Limits::new(Size::new(cell_w, row_h), Size::new(cell_w, row_h));
                *n = c.as_widget_mut().layout(t, renderer, &fixed);
            }
        }
        let rows = self.contents.len().div_ceil(cols);
        let placed: Vec<layout::Node> = nodes
            .into_iter()
            .enumerate()
            .map(|(i, n)| {
                let (r, c) = (i / cols, i % cols);
                n.move_to(Point::new(c as f32 * (cell_w + gap), r as f32 * (row_h + gap)))
            })
            .collect();
        tree.state.downcast_mut::<GridState>().columns = cols;
        let height = if rows == 0 { 0.0 } else { rows as f32 * row_h + (rows - 1) as f32 * gap };
        layout::Node::with_children(Size::new(width, height), placed)
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        if self.interactive() {
            let state = tree.state.downcast_mut::<GridState>();
            let c = self.cursor(state);
            if let Some(bounds) = layout.children().nth(c).map(|l| l.bounds()) {
                operation.focusable(None, bounds, &mut state.focus);
                if state.focus.focused && state.cursor.is_none() {
                    state.cursor = Some(c);
                }
            }
        }
        operation.container(None, layout.bounds());
        operation.traverse(&mut |op| {
            for ((c, t), l) in self.contents.iter_mut().zip(&mut tree.children).zip(layout.children()) {
                c.as_widget_mut().operate(t, l, renderer, op);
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
        for ((c, t), l) in self.contents.iter_mut().zip(&mut tree.children).zip(layout.children()) {
            c.as_widget_mut().update(t, event, l, cursor, renderer, clipboard, shell, viewport);
        }
        let interactive = self.interactive();
        let n = self.contents.len();
        let state = tree.state.downcast_mut::<GridState>();
        if let Event::Keyboard(keyboard::Event::ModifiersChanged(m)) = event {
            state.modifiers = *m;
        }
        let hovered = cursor.position().filter(|p| viewport.contains(*p)).and_then(|p| Self::tile_at(layout, p));
        if hovered != state.hovered {
            state.hovered = hovered;
            shell.request_redraw();
        }
        if !interactive || shell.is_event_captured() {
            return;
        }
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let over = cursor.position().filter(|p| viewport.contains(*p));
                match over.and_then(|p| Self::tile_at(layout, p).map(|i| (p, i))) {
                    Some((p, i)) => {
                        let click = click::Click::new(p, mouse::Button::Left, state.last_click);
                        state.last_click = Some(click);
                        let same = state.cursor == Some(i);
                        state.cursor = Some(i);
                        state.pressed = Some(i);
                        state.focus = focus::State { focused: true, visible: false };
                        let modifiers = state.modifiers;
                        if click.kind() == click::Kind::Double && same {
                            self.activate(i, shell);
                        } else {
                            self.select(i, modifiers, shell);
                        }
                        shell.request_redraw();
                        shell.capture_event();
                    }
                    None if state.focus.focused => {
                        state.focus = focus::State::default();
                        shell.request_redraw();
                    }
                    None => {}
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if state.pressed.is_some() => {
                state.pressed = None;
                shell.request_redraw();
            }
            Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) if state.focus.focused => {
                let from = self.cursor(state);
                match key.as_ref() {
                    keyboard::Key::Named(Named::Enter) => {
                        self.activate(from, shell);
                        shell.capture_event();
                    }
                    keyboard::Key::Named(Named::Space) | keyboard::Key::Character(" ") => {
                        self.select(from, *modifiers, shell);
                        shell.capture_event();
                    }
                    keyboard::Key::Named(k) => {
                        if let Some(to) = move_cursor(k, from, n, state.columns) {
                            state.cursor = Some(to);
                            state.focus.visible = true;
                            // Ctrl moves the cursor only: the selection stays
                            if !modifiers.control() {
                                self.select(to, *modifiers, shell);
                            }
                            shell.request_redraw();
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
        viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        use iced::widget::button::{Catalog, Status};
        let state = tree.state.downcast_ref::<GridState>();
        let ring = (state.focus.focused && state.focus.visible).then(|| self.cursor(state));
        let radius = theme.tokens().shape.primary;
        for (i, ((c, t), l)) in self.contents.iter().zip(&tree.children).zip(layout.children()).enumerate() {
            let bounds = l.bounds();
            if !bounds.intersects(viewport) {
                continue;
            }
            let (selected, drop) = self.looks[i];
            let hovered = state.hovered == Some(i) && self.interactive();
            let status = match (state.pressed == Some(i) && hovered, hovered) {
                (true, _) => Status::Pressed,
                (false, true) => Status::Hovered,
                _ => Status::Active,
            };
            let paint = <Theme as Catalog>::style(theme, &BtnClass::GridItem { selected, drop }, status);
            if let Some(bg) = paint.background {
                renderer.fill_quad(renderer::Quad { bounds, border: paint.border, ..renderer::Quad::default() }, bg);
            }
            c.as_widget().draw(t, renderer, theme, style, l, cursor, viewport);
            if ring == Some(i) {
                focus::draw_ring(renderer, theme, bounds, Ring::Inside, radius);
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
        let inner = self
            .contents
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .map(|((c, t), l)| c.as_widget().mouse_interaction(t, l, cursor, viewport, renderer))
            .max()
            .unwrap_or_default();
        if inner == mouse::Interaction::None
            && self.interactive()
            && cursor.position().and_then(|p| Self::tile_at(layout, p)).is_some()
        {
            mouse::Interaction::Pointer
        } else {
            inner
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
        overlay::from_children(&mut self.contents, tree, layout, renderer, viewport, translation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_fit_the_width() {
        assert_eq!(columns_for(1000.0, 112.0, 4.0), 8);
        assert_eq!(columns_for(50.0, 112.0, 4.0), 1, "always one");
        assert_eq!(columns_for(228.0, 112.0, 4.0), 2);
    }

    #[test]
    fn the_cursor_moves_by_rows_and_stays_inside() {
        // 10 tiles, 4 per row: 0..4, 4..8, 8..10
        assert_eq!(move_cursor(Named::ArrowRight, 3, 10, 4), Some(4));
        assert_eq!(move_cursor(Named::ArrowLeft, 0, 10, 4), Some(0));
        assert_eq!(move_cursor(Named::ArrowDown, 1, 10, 4), Some(5));
        assert_eq!(move_cursor(Named::ArrowDown, 7, 10, 4), Some(9), "onto the short last row");
        assert_eq!(move_cursor(Named::ArrowDown, 9, 10, 4), Some(9), "already on the last row");
        assert_eq!(move_cursor(Named::ArrowUp, 2, 10, 4), Some(2), "already on the first row");
        assert_eq!(move_cursor(Named::ArrowUp, 9, 10, 4), Some(5));
        assert_eq!(move_cursor(Named::End, 0, 10, 4), Some(9));
        assert_eq!(move_cursor(Named::Tab, 0, 10, 4), None);
        assert_eq!(move_cursor(Named::Home, 0, 0, 4), None);
    }
}
