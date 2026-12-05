//! Table (`design/system/components/Table`): items with several comparable
//! values — installed packages with version, source and size.
//!
//! ```ignore
//! use ewe::widget::{table, table_column, table_row, cell, Sort};
//! table(
//!     vec![
//!         table_column("name", "Name").width(Length::FillPortion(3)).sortable(),
//!         table_column("version", "Version").mono().muted(),
//!         table_column("size", "Size").numeric().sortable(),
//!     ],
//!     packages.iter().enumerate().map(|(i, p)| {
//!         table_row([cell(app_name(p)), p.version.clone().into(), p.size.clone().into()])
//!             .selected(self.selected.contains(&i))
//!             .on_press(Msg::Open(i))
//!     }),
//! )
//! .sort("name", Sort::Ascending)
//! .on_sort(Msg::SortBy)                                  // clicking again reverses: the app decides
//! .on_select(Msg::Select)                                // a checkbox column: (row, checked)
//! .on_select_all(Msg::SelectAll)                         // and its header box
//! ```
//!
//! The header is 28px on `surface-base` (12px, 500, `text-muted`; the sorted
//! column `text-primary` with an arrow); rows are 32px with 12px sides and a
//! 1px `border-subtle` between them; numbers are right-aligned Geist Mono.
//! Columns are sized by `Length` (fixed or fill portions) so every row lines
//! up. Text never wraps. For very long lists, page or filter: this table lays
//! out every row.

use iced::alignment::Horizontal;
use iced::widget::{Column, Row, button as iced_button, checkbox, container, row, rule, space, text};
use iced::{Alignment, Length, Padding, Pixels, border};

use crate::focus::{Ring, focusable};
use crate::icon::{self, icon};
use crate::widget::ellipsis::ellipsis;
use crate::theme::{self, Button as BtnClass, Container, Divider, Text as TextClass, Theme, bg, color};
use crate::typography::Type;
use crate::{Element, font};

/// Sort order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sort {
    #[default]
    Ascending,
    Descending,
}

impl Sort {
    /// The other order — what a second click on the same header asks for.
    pub fn reversed(self) -> Sort {
        match self {
            Sort::Ascending => Sort::Descending,
            Sort::Descending => Sort::Ascending,
        }
    }
    /// The order after a click on column `clicked` when `current` is sorted:
    /// the same column flips, another starts ascending.
    pub fn next(current: Option<(&str, Sort)>, clicked: &str) -> Sort {
        match current {
            Some((key, order)) if key == clicked => order.reversed(),
            _ => Sort::Ascending,
        }
    }
}

/// One column. Build with [`table_column`].
#[derive(Debug, Clone, PartialEq)]
pub struct TableColumn {
    key: String,
    label: String,
    width: Length,
    align: Horizontal,
    sortable: bool,
    mono: bool,
    muted: bool,
}

/// A column with a key (what `on_sort` reports) and a header label.
pub fn table_column(key: impl Into<String>, label: impl Into<String>) -> TableColumn {
    TableColumn {
        key: key.into(),
        label: label.into(),
        width: Length::FillPortion(1),
        align: Horizontal::Left,
        sortable: false,
        mono: false,
        muted: false,
    }
}

impl TableColumn {
    /// Fixed pixels or a fill portion — not `Shrink`, so rows line up.
    pub fn width(mut self, w: impl Into<Length>) -> Self {
        self.width = w.into();
        self
    }
    /// Numbers: right-aligned Geist Mono 12px.
    pub fn numeric(mut self) -> Self {
        self.align = Horizontal::Right;
        self.mono = true;
        self
    }
    /// Geist Mono 12px (versions, IDs).
    pub fn mono(mut self) -> Self {
        self.mono = true;
        self
    }
    /// Secondary values in `text-muted`.
    pub fn muted(mut self) -> Self {
        self.muted = true;
        self
    }
    pub fn align(mut self, a: Horizontal) -> Self {
        self.align = a;
        self
    }
    /// Clicking the header sorts by this column.
    pub fn sortable(mut self) -> Self {
        self.sortable = true;
        self
    }
}

/// A cell: text styled by its column, or any element (an app name with its
/// icon, a badge).
pub enum Cell<'a, Message> {
    Text(String),
    Element(Element<'a, Message>),
}

/// A cell holding any element.
pub fn cell<'a, Message>(e: impl Into<Element<'a, Message>>) -> Cell<'a, Message> {
    Cell::Element(e.into())
}

impl<'a, Message> From<&str> for Cell<'a, Message> {
    fn from(s: &str) -> Self {
        Cell::Text(s.to_string())
    }
}

impl<'a, Message> From<String> for Cell<'a, Message> {
    fn from(s: String) -> Self {
        Cell::Text(s)
    }
}

/// One row. Build with [`table_row`].
pub struct TableRow<'a, Message> {
    cells: Vec<Cell<'a, Message>>,
    selected: bool,
    on_press: Option<Message>,
}

/// A row of cells, one per column.
pub fn table_row<'a, Message>(cells: impl IntoIterator<Item = Cell<'a, Message>>) -> TableRow<'a, Message> {
    TableRow { cells: cells.into_iter().collect(), selected: false, on_press: None }
}

impl<'a, Message> TableRow<'a, Message> {
    /// `accent-subtle`; with a checkbox column, its box is checked.
    pub fn selected(mut self, s: bool) -> Self {
        self.selected = s;
        self
    }
    /// Make the row a click target (it then shows `surface-hover` on hover).
    pub fn on_press(mut self, m: Message) -> Self {
        self.on_press = Some(m);
        self
    }
    pub fn on_press_maybe(mut self, m: Option<Message>) -> Self {
        self.on_press = m;
        self
    }
}

type SelectFn<'a, Message> = Box<dyn Fn(usize, bool) -> Message + 'a>;
type SelectAllFn<'a, Message> = Box<dyn Fn(bool) -> Message + 'a>;

/// A table. Build with [`table`].
pub struct Table<'a, Message> {
    columns: Vec<TableColumn>,
    rows: Vec<TableRow<'a, Message>>,
    sort: Option<(String, Sort)>,
    on_sort: Option<Box<dyn Fn(String) -> Message + 'a>>,
    on_select: Option<SelectFn<'a, Message>>,
    on_select_all: Option<SelectAllFn<'a, Message>>,
    dense: bool,
    width: Length,
}

/// A table of `rows` under `columns`.
pub fn table<'a, Message>(columns: Vec<TableColumn>, rows: impl IntoIterator<Item = TableRow<'a, Message>>) -> Table<'a, Message> {
    Table { columns, rows: rows.into_iter().collect(), sort: None, on_sort: None, on_select: None, on_select_all: None, dense: false, width: Length::Fill }
}

impl<'a, Message: Clone + 'a> Table<'a, Message> {
    /// The sorted column and its order (the header shows it).
    pub fn sort(mut self, key: impl Into<String>, order: Sort) -> Self {
        self.sort = Some((key.into(), order));
        self
    }
    /// A sortable header was clicked: gets its column key. Use [`Sort::next`].
    pub fn on_sort(mut self, f: impl Fn(String) -> Message + 'a) -> Self {
        self.on_sort = Some(Box::new(f));
        self
    }
    /// A checkbox column: `f(i, checked)` when row `i`'s box is clicked.
    pub fn on_select(mut self, f: impl Fn(usize, bool) -> Message + 'a) -> Self {
        self.on_select = Some(Box::new(f));
        self
    }
    /// The header box of the checkbox column (mixed when some rows are
    /// selected): `f(checked)` selects or clears every row. Needs
    /// [`Table::on_select`].
    pub fn on_select_all(mut self, f: impl Fn(bool) -> Message + 'a) -> Self {
        self.on_select_all = Some(Box::new(f));
        self
    }
    /// 28px rows, for long technical lists.
    pub fn dense(mut self) -> Self {
        self.dense = true;
        self
    }
    pub fn width(mut self, w: impl Into<Length>) -> Self {
        self.width = w.into();
        self
    }
}

/// The header box: unchecked, checked, or mixed (some selected).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mixed {
    None,
    Some,
    All,
}

/// How many of `selected` are on.
pub fn mixed(selected: impl IntoIterator<Item = bool>) -> Mixed {
    let (mut on, mut n) = (0, 0);
    for s in selected {
        n += 1;
        if s {
            on += 1;
        }
    }
    match on {
        0 => Mixed::None,
        _ if on == n => Mixed::All,
        _ => Mixed::Some,
    }
}

fn align(a: Horizontal) -> Alignment {
    match a {
        Horizontal::Left => Alignment::Start,
        Horizontal::Center => Alignment::Center,
        Horizontal::Right => Alignment::End,
    }
}

impl<'a, Message: Clone + 'a> From<Table<'a, Message>> for Element<'a, Message> {
    fn from(tb: Table<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let bw = t.shape.border_1;
        let inner = t.shape.rounded - bw;
        let side = s.space_s + s.space_xs;
        let row_h = if tb.dense { s.control_md } else { s.control_lg };
        let check_w = s.icon_md + side;
        let state = mixed(tb.rows.iter().map(|r| r.selected));

        let cell_box = |content: Element<'a, Message>, width: Length, a: Horizontal| -> Element<'a, Message> {
            container(content)
                .padding(Padding::from([0.0, side]))
                .width(width)
                .height(Length::Fill)
                .align_x(align(a))
                .center_y(Length::Fill)
                .into()
        };
        let check_box = |content: Element<'a, Message>| -> Element<'a, Message> {
            container(content)
                .padding(Padding { left: side, ..Padding::ZERO })
                .width(check_w)
                .height(Length::Fill)
                .center_y(Length::Fill)
                .into()
        };

        // header
        let mut head = Row::new().height(s.control_md).width(Length::Fill);
        if tb.on_select.is_some() && tb.on_select_all.is_none() {
            // a checkbox column without a header box: keep the column's width
            head = head.push(check_box(space().into()));
        }
        if let (Some(_), Some(all)) = (&tb.on_select, &tb.on_select_all) {
            let msg = all(state != Mixed::All);
            let activate = msg.clone();
            let mut b = checkbox(state != Mixed::None).on_toggle(move |_| msg.clone()).size(s.icon_md);
            if state == Mixed::Some {
                b = b.icon(checkbox::Icon {
                    font: font::ICONS,
                    code_point: icon::codepoint("minus").unwrap_or('-'),
                    size: Some(Pixels(s.icon_xs)),
                    line_height: text::LineHeight::Relative(1.0),
                    shaping: text::Shaping::Basic,
                });
            }
            head = head.push(check_box(focusable(b).on_activate(activate).ring(Ring::Outside).radius(t.shape.slight).into()));
        }
        for col in &tb.columns {
            let sorted = tb.sort.as_ref().filter(|(k, _)| *k == col.key).map(|(_, o)| *o);
            let mut label = row![
                text(col.label.clone())
                    .size(s.font_s)
                    .line_height(Pixels(s.line_s))
                    .font(font::sans(iced::font::Weight::Medium))
                    .wrapping(text::Wrapping::None)
            ]
            .spacing(s.space_xxs)
            .align_y(Alignment::Center);
            if let Some(order) = sorted {
                label = label.push(icon(if order == Sort::Ascending { "arrow-down" } else { "arrow-up" }).px(s.icon_sm));
            }
            let class = if sorted.is_some() { TextClass::Primary } else { TextClass::Muted };
            let content: Element<'a, Message> = match (&tb.on_sort, col.sortable) {
                (Some(f), true) => {
                    let m = f(col.key.clone());
                    let b = iced_button(label)
                    .padding(0)
                    .on_press(m.clone())
                    .class(BtnClass::custom(move |th: &Theme, status| {
                        let c = th.colors();
                        let fg = match (class, status) {
                            (_, iced_button::Status::Hovered | iced_button::Status::Pressed) => c.text_primary,
                            (TextClass::Primary, _) => c.text_primary,
                            _ => c.text_muted,
                        };
                        iced_button::Style { text_color: color(fg), ..iced_button::Style::default() }
                    }));
                    focusable(b).on_activate(m).ring(Ring::Outside).radius(t.shape.slight).into()
                }
                _ => container(label)
                    .class(Container::custom(move |th: &Theme| container::Style {
                        text_color: Some(color(if class == TextClass::Primary { th.colors().text_primary } else { th.colors().text_muted })),
                        ..container::Style::default()
                    }))
                    .into(),
            };
            head = head.push(cell_box(content, col.width, col.align));
        }
        let head = container(head).width(Length::Fill).class(Container::custom(move |th: &Theme| container::Style {
            background: Some(bg(th.colors().surface_base)),
            border: iced::Border {
                radius: border::Radius { top_left: inner, top_right: inner, bottom_right: 0.0, bottom_left: 0.0 },
                ..iced::Border::default()
            },
            ..container::Style::default()
        }));

        let mut body = Column::new().width(Length::Fill).push(head).push(rule::horizontal(bw).class(Divider::Subtle));
        let n = tb.rows.len();
        let mut rows = tb.rows.into_iter().enumerate().peekable();
        while let Some((i, r)) = rows.next() {
            let mut line = Row::new().height(row_h).width(Length::Fill);
            if let Some(one) = &tb.on_select {
                let (on, off) = (one(i, true), one(i, false));
                let activate = if r.selected { off.clone() } else { on.clone() };
                let b = checkbox(r.selected).on_toggle(move |v| if v { on.clone() } else { off.clone() }).size(s.icon_md);
                line = line.push(check_box(focusable(b).on_activate(activate).ring(Ring::Outside).radius(t.shape.slight).into()));
            }
            debug_assert_eq!(r.cells.len(), tb.columns.len(), "a table row has one cell per column");
            let mut cells = r.cells.into_iter();
            for col in &tb.columns {
                let c = cells.next().unwrap_or(Cell::Text(String::new()));
                let content: Element<'a, Message> = match c {
                    Cell::Element(e) => e,
                    // never wrapped: truncated with "…"
                    Cell::Text(v) => ellipsis(v)
                        .style(if col.mono { Type::Mono } else { Type::Body })
                        .class(if col.muted { TextClass::Muted } else { TextClass::Inherit })
                        .width(Length::Fill)
                        .align_x(col.align)
                        .into(),
                };
                line = line.push(cell_box(content, col.width, col.align));
            }
            let last = i + 1 == n;
            let bottom = if last { inner } else { 0.0 };
            let selected = r.selected;
            let clickable = r.on_press.is_some();
            let row_button = iced_button(line)
                    .padding(0)
                    .width(Length::Fill)
                    .on_press_maybe(r.on_press.clone())
                    .class(BtnClass::custom(move |th: &Theme, status| {
                        let c = th.colors();
                        let fill = match status {
                            _ if selected => Some(c.accent_subtle),
                            iced_button::Status::Hovered if clickable => Some(c.surface_hover),
                            iced_button::Status::Pressed if clickable => Some(c.surface_pressed),
                            _ => None,
                        };
                        iced_button::Style {
                            background: fill.map(bg),
                            text_color: color(c.text_primary),
                            border: iced::Border {
                                radius: border::Radius { top_left: 0.0, top_right: 0.0, bottom_right: bottom, bottom_left: bottom },
                                ..iced::Border::default()
                            },
                            ..iced_button::Style::default()
                        }
                    }));
            // a clickable row is a Tab stop, ringed on its edge like a list row
            body = body.push(focusable(row_button).on_activate_maybe(r.on_press).ring(Ring::Inside).radius(bottom));
            if rows.peek().is_some() {
                body = body.push(rule::horizontal(bw).class(Divider::Subtle));
            }
        }
        if n == 0 {
            body = body.push(space().height(row_h));
        }
        container(body).padding(bw).width(tb.width).class(Container::Card).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorting_flips_on_the_same_column() {
        assert_eq!(Sort::next(None, "name"), Sort::Ascending);
        assert_eq!(Sort::next(Some(("name", Sort::Ascending)), "name"), Sort::Descending);
        assert_eq!(Sort::next(Some(("name", Sort::Descending)), "name"), Sort::Ascending);
        assert_eq!(Sort::next(Some(("name", Sort::Descending)), "size"), Sort::Ascending);
    }

    #[test]
    fn the_header_box_is_mixed_when_some_are_selected() {
        assert_eq!(mixed([false, false]), Mixed::None);
        assert_eq!(mixed([true, false]), Mixed::Some);
        assert_eq!(mixed([true, true]), Mixed::All);
        assert_eq!(mixed(std::iter::empty()), Mixed::None);
    }
}
