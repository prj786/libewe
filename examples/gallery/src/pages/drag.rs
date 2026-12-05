//! Drag and drop inside an app: pinned places that reorder (drag a row, or
//! Alt+Up/Down on a focused one), and files dragged onto folders.

use ewe::app::Core;
use ewe::prelude::*;
use ewe::theme::{Container, Text as TextClass};
use ewe::widget::{
    Dropped, card, column, container, drag_area, drag_source, drop_target, list_row, move_item, page, reorderable, row,
    section_header,
};

use crate::{Gallery, Message};

const PINS: [(&str, &str); 5] = [
    ("Documents", "folder"),
    ("Projects", "folder-git-2"),
    ("Downloads", "download"),
    ("Pictures", "image"),
    ("Music", "music"),
];

fn cap<'a>(text: impl Into<String>) -> Element<'a, Message> {
    caption(text.into()).class(TextClass::Muted).into()
}

/// The pins' order lives in one pick: their indexes, "01234".
fn order(g: &Gallery) -> Vec<usize> {
    let picked = g.pick("pin-order").cloned().unwrap_or_else(|| "01234".to_string());
    picked.bytes().map(|b| (b - b'0') as usize).filter(|i| *i < PINS.len()).collect()
}

fn pins<'a>(g: &'a Gallery) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let now = order(g);
    let rows = now.iter().map(|&i| {
        let (name, glyph) = PINS[i];
        list_row(name).icon(glyph).trailing_value("Pinned").on_press(Message::Press(name)).into()
    });
    let current = now.clone();
    let list = reorderable(rows).on_reorder(move |from, to| {
        let mut v = current.clone();
        move_item(&mut v, from, to);
        Message::Pick("pin-order", v.iter().map(|i| char::from(b'0' + *i as u8)).collect())
    });
    container(list).padding(t.size.space_xs).width(360).class(Container::List).into()
}

const FILES: [(&str, &str); 3] = [("report.pdf", "file-text"), ("notes.md", "file-text"), ("Dawn.jpg", "image")];
const FOLDERS: [(&str, &str, bool); 3] =
    [("Projects", "folder", true), ("Archive", "archive", true), ("Shared with me", "folder-lock", false)];

fn files_and_folders<'a>(g: &'a Gallery) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let files = column(FILES.iter().map(|(name, glyph)| {
        drag_source(list_row(*name).icon(glyph).on_press(Message::Press(name)), *name).preview(*glyph, *name).into()
    }))
    .spacing(s.space_xxs);
    let folders = column(FOLDERS.iter().map(|(name, glyph, writable)| {
        let c = card().compact().icon(glyph).title(*name).description(if *writable {
            "Drop files to move them here"
        } else {
            "Read only"
        });
        drop_target(c, *name).accept(*writable).radius(t.shape.rounded).into()
    }))
    .spacing(s.space_s);
    let last = g.pick("dropped").cloned().unwrap_or_else(|| "Drag a file onto a folder. Hold Ctrl to copy.".into());
    drag_area(
        column![
            row![
                container(files).padding(s.space_xs).width(280).class(Container::List),
                container(folders).width(280),
            ]
            .spacing(s.space_lg)
            .align_y(Alignment::Start),
            cap(last),
        ]
        .spacing(s.space_s),
    )
    .on_drop(|d: Dropped<&'static str>| {
        let verb = if d.copy { "Copied" } else { "Moved" };
        Message::Pick("dropped", format!("{verb} {} to {}", d.source, d.target))
    })
    .into()
}

pub fn view<'a>(g: &'a Gallery, _core: &'a Core) -> Element<'a, Message> {
    page()
        .title("Drag and drop")
        .description("Inside an app: rows that reorder, files that move onto folders")
        .push(section_header("Reorderable list").overline())
        .push(cap("Drag a pin, or focus one and press Alt+Up or Alt+Down"))
        .push(pins(g))
        .push(section_header("Sources and targets").overline())
        .push(files_and_folders(g))
        .max_width(960.0)
        .into()
}
