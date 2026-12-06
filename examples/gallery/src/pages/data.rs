//! Data at scale: a virtual list of 100 000 rows with a selection, a virtual
//! grid of 10 000 cells, the app's shortcut map as key caps, and a second
//! window.
//!
//! Click, Ctrl+click and Shift+click select; Tab into the list and use the
//! arrows, Page Up/Down, Home, End, Space and Ctrl+A; Enter or a double click
//! opens a row. The list keeps its cursor in view and "Jump to row 50 000"
//! scrolls there.

use ewe::app::Core;
use ewe::prelude::*;
use ewe::selection::Selection;
use ewe::theme::{Container, Text as TextClass};
use ewe::widget::{
    ControlSize, button, column, container, list, list_row, page, row, section_header, virtual_grid, virtual_list,
};

use crate::{Gallery, Message};

/// The demo's sizes.
pub const ROWS: usize = 100_000;
pub const CELLS: usize = 10_000;

/// The list's id, for `virtual_list::scroll_to`.
pub const LIST_ID: &str = "data-rows";

/// Where a "Jump to row" lands.
pub const JUMP_TO: usize = 50_000;

const KINDS: [&str; 6] = ["file-text", "image", "music", "video", "archive", "folder"];

fn kind(i: usize) -> &'static str {
    KINDS[i % KINDS.len()]
}

fn summary(sel: &Selection, what: &str) -> String {
    let cursor = sel.focus().map(|i| format!(", cursor on {i}")).unwrap_or_default();
    match sel.len() {
        0 => format!("No {what} selected{cursor}"),
        1 => format!("1 {what} selected{cursor}"),
        n => format!("{n} {what}s selected{cursor}"),
    }
}

pub fn view<'a>(g: &'a Gallery, core: &'a Core) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let well_h = 9.0 * s.control_lg;
    let rows = &g.rows;
    let cells = &g.cells;

    let list_rows = virtual_list(ROWS, move |i| {
        list_row(format!("Row {i}"))
            .icon(kind(i))
            .trailing_value(format!("{} KB", (i * 37) % 4096))
            .selected(rows.is_selected(i))
            .into()
    })
    .selection(rows)
    .on_select(|p| Message::Select("rows", p))
    .on_activate(|i| Message::Activate("rows", i))
    .id(LIST_ID);

    let gap = s.space_xs;
    let grid = virtual_grid(CELLS, move |i| {
        let selected = cells.is_selected(i);
        container(
            column![
                icon(kind(i)).size(IconSize::Xl).class(if selected { TextClass::Accent } else { TextClass::Secondary }),
                caption(format!("Item {i}")).class(TextClass::Secondary),
            ]
            .spacing(gap)
            .align_x(Alignment::Center),
        )
        .center(Length::Fill)
        .class(Container::CardState { selected, disabled: false, pane: false })
        .into()
    })
    // the FilePicker grid's cell (2 × control-2xl + space-md) is the least
    // width; the columns stretch to share the rest
    .cell(Size::new(2.0 * s.control_2xl + s.space_md, 2.0 * s.control_2xl))
    .gap(s.space_xs)
    .selection(cells)
    .on_select(|p| Message::Select("cells", p));

    let opened = g.opened.map(|(what, i)| format!(" · opened {what} {i}")).unwrap_or_default();
    let shortcuts = crate::shortcuts();

    page()
        .title("Data at scale")
        .description("Virtual lists and grids, a selection model, shortcuts and windows")
        .push(
            section_header("Virtual list")
                .description("100 000 rows; only the visible ones exist. Click, Ctrl, Shift, the arrows, Ctrl+A, Enter")
                .action(button("Jump to row 50 000").size(ControlSize::Sm).on_press(Message::ScrollTo(JUMP_TO))),
        )
        .push(
            container(container(list_rows).padding(s.space_xs).class(Container::List))
                .height(well_h)
                .width(Length::Fill),
        )
        .push(caption(format!("{}{opened}", summary(rows, "row"))).class(TextClass::Muted))
        .push(
            section_header("Virtual grid").description(
                "10 000 cells, as many columns as fit, stretched to the width; the arrows move the cursor",
            ),
        )
        .push(container(grid).height(well_h).width(Length::Fill))
        .push(caption(summary(cells, "cell")).class(TextClass::Muted))
        .push(section_header("Shortcuts").description("Declared once in App::shortcuts; the runtime dispatches them"))
        .push(list(shortcuts.iter().map(|sc| {
            list_row(sc.label_text().unwrap_or_default())
                .description(if sc.is_global() { "Also while typing in a field" } else { "When no field has the key" })
                .trailing(sc.kbd())
                .into()
        })))
        .push(
            section_header("Windows")
                .description(format!(
                    "{} open. A second window gets the same frame, theme and focus scope",
                    core.windows.len().max(1)
                ))
                .action(
                    button("Open a second window")
                        .icon("app-window")
                        .size(ControlSize::Sm)
                        .on_press(Message::OpenWindow),
                ),
        )
        .into()
}

/// The second window's view: what is selected, and a way to close it.
pub fn window_view<'a>(g: &'a Gallery, core: &'a Core, w: &'a ewe::app::Window) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let content = column![
        heading("Second window"),
        body(format!(
            "Kind \"{}\", {} × {} px, {} windows open.",
            w.kind,
            w.size.width as u32,
            w.size.height as u32,
            core.windows.len()
        ))
        .class(TextClass::Secondary),
        body(summary(&g.rows, "row")).class(TextClass::Secondary),
        row![
            button("Open another").on_press(Message::OpenWindow),
            button("Close").ghost().on_press(Message::CloseWindow(w.id)),
        ]
        .spacing(s.space_s),
    ]
    .spacing(s.space_md)
    .padding(s.space_lg);
    ewe::widget::window(ewe::widget::header_bar("ewe Gallery").subtitle("Second window"), content)
}
