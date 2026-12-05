//! Lists and settings: list wells, rows in every density, section headers — a
//! settings page as ewe Settings would draw it.

use ewe::app::Core;
use ewe::prelude::*;
use ewe::theme::Text as TextClass;
use ewe::widget::list::Density;
use ewe::widget::{ControlSize, button, list, list_row, page, section_header, toggler};

use crate::{Gallery, Message};

fn switch<'a>(g: &'a Gallery, key: &'static str) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    toggler(g.toggle(key)).size(t.size.line_md).on_toggle(move |v| Message::Toggle(key, v)).into()
}

pub fn view<'a>(g: &'a Gallery, _core: &'a Core) -> Element<'a, Message> {
    page()
        .title("Displays")
        .description("Resolution, scale and arrangement")
        .action(button("Identify").size(ControlSize::Md).on_press(Message::Press("identify")))
        .push(section_header("Night light").overline())
        .push(list([
            list_row("Night light")
                .description("Warmer colors in the evening")
                .tile("moon")
                .trailing(switch(g, "night-light"))
                .into(),
            list_row("Schedule")
                .description("When night light turns on")
                .tile("clock")
                .trailing_value("Sunset to sunrise")
                .chevron()
                .on_press(Message::Press("schedule"))
                .into(),
            list_row("Strength")
                .tile("sun-dim")
                .trailing_value("Medium")
                .disabled(!g.toggle("night-light"))
                .into(),
        ]))
        .push(
            section_header("Networks")
                .description("Known networks connect on their own")
                .action(button("Add network").icon("plus").size(ControlSize::Sm).on_press(Message::Press("add"))),
        )
        .push(list([
            list_row("786")
                .description("Connected, secured")
                .icon("wifi")
                .active(true)
                .selected(true)
                .trailing(icon("check").class(TextClass::Accent))
                .on_press(Message::Press("786"))
                .into(),
            list_row("Cafe guest")
                .description("Open")
                .icon("wifi-low")
                .on_press(Message::Press("cafe"))
                .into(),
            list_row("Office")
                .description("Out of range")
                .icon("wifi-off")
                .disabled(true)
                .into(),
        ]))
        .push(section_header("Densities").overline())
        .push(list([
            list_row("Dense row — files, menus in panels").icon("file").density(Density::Dense).on_press(Message::Press("dense")).into(),
            list_row("Default row — settings, devices").icon("laptop").on_press(Message::Press("default")).into(),
            list_row("Tall row — app icons, launcher results")
                .description("ewe Files · Files and folders")
                .tile("folder")
                .density(Density::Tall)
                .trailing(button("Open").size(ControlSize::Sm).on_press(Message::Press("open")))
                .on_press(Message::Press("tall"))
                .into(),
        ]))
        .into()
}
