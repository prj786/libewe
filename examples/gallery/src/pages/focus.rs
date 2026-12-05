//! Keyboard focus: the focus ring on every control, Tab order, Enter/Space,
//! arrow-key groups — and one-line text that truncates with an ellipsis.
//!
//! The first button starts focused (`autofocus`) so a static screenshot shows
//! the ring; in the running gallery press Tab, the arrows and Esc.

use ewe::app::Core;
use ewe::focus::{self, Axis};
use ewe::prelude::*;
use ewe::theme::{IconVariant, Text as TextClass};
use ewe::widget::list::Density;
use ewe::widget::{
    ControlSize, button, check, column, container, ellipsis, header_bar, icon_button, list, list_row, page, radio, row,
    section_header, switch, text_input,
};

use crate::{Gallery, Message};

/// The radio group's options, in tree order (for `on_move`).
pub const DENSITIES: [&str; 3] = ["Compact", "Comfortable", "Spacious"];

pub fn view<'a>(g: &'a Gallery, _core: &'a Core) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let picked = g.pick("density").map(String::as_str);
    let density: &'static str = DENSITIES.iter().copied().find(|d| Some(*d) == picked).unwrap_or("Comfortable");
    // The measure a long label is squeezed into: four 2xl controls wide.
    let narrow = 4.0 * s.control_2xl;

    page()
        .title("Keyboard focus")
        .description("Tab moves focus, Enter or Space activates, arrows move inside a group, Esc clears")
        .push(
            section_header("Buttons").description("A 1px focus-ring 1px outside the control, for keyboard focus only"),
        )
        .push(
            row![
                button("Install").primary().autofocus(true).on_press(Message::Press("install")),
                button("Options").trailing_icon("chevron-down").on_press(Message::Press("options")),
                button("Cancel").ghost().on_press(Message::Press("cancel")),
                button("Remove").danger().on_press(Message::Press("remove")),
                button("Disabled"),
                icon_button("search", "Search").on_press(Message::Press("search")),
                icon_button("play", "Play").variant(IconVariant::Primary).round(true).on_press(Message::Press("play")),
            ]
            .spacing(s.space_s)
            .align_y(Alignment::Center),
        )
        .push(
            section_header("Switch, checkbox and radio")
                .description("Space toggles; the ring frames the control, not the label"),
        )
        .push(
            row![
                switch(g.toggle("switch-a")).label("Night light").on_toggle(|v| Message::Toggle("switch-a", v)),
                check(g.toggle("check-a"))
                    .label("Also remove its settings")
                    .on_toggle(|v| Message::Toggle("check-a", v)),
            ]
            .spacing(s.space_lg)
            .align_y(Alignment::Center),
        )
        .push(
            focus::group(
                column(DENSITIES.iter().map(|d| {
                    radio(*d, *d, Some(density))
                        .on_change(|v: &'static str| Message::Pick("density", v.to_string()))
                        .into()
                }))
                .spacing(s.space_s),
            )
            .axis(Axis::Vertical)
            .on_move(|i| Message::Pick("density", DENSITIES[i].to_string())),
        )
        .push(
            section_header("Rows and fields")
                .description("Rows draw the ring on their edge; Up and Down move between rows"),
        )
        .push(text_input("Search settings", g.text("search")).on_input(|v| Message::Text("search", v)).width(narrow))
        .push(list([
            list_row("Wi-Fi")
                .description("Home 5G · connected")
                .icon("wifi")
                .chevron()
                .on_press(Message::Press("wifi"))
                .into(),
            list_row("Bluetooth")
                .description("Off")
                .icon("bluetooth")
                .chevron()
                .on_press(Message::Press("bluetooth"))
                .into(),
            list_row(
                "A very long row title that keeps going well past the width of the well, and then keeps going some \
                 more, until the only honest thing left to do is to truncate it with an ellipsis",
            )
            .description(
                "Descriptions truncate too — ეს არის ქართული ტექსტი, რომელიც ძალიან გრძელია, \
                 日本語のテキストも同じように省略されます、そしてさらに長く続きます",
            )
            .icon("letter-text")
            .density(Density::Tall)
            .trailing_value("Value")
            .chevron()
            .on_press(Message::Press("long"))
            .into(),
        ]))
        .push(section_header("Truncation").description("One line, cut on a grapheme boundary, in any script"))
        .push(
            container(
                column![
                    ellipsis("Resolution, scale and arrangement of every connected display").style(Type::Body),
                    ellipsis("საქართველოს დედაქალაქი თბილისია და იქ ბევრი ხალხი ცხოვრობს").style(Type::Body),
                    ellipsis("東京都は日本の首都であり、世界で最も人口の多い都市圏の一つです").style(Type::Body),
                    ellipsis("~/Pictures/Screenshots/2026-12-05 14.32.11 ewe Gallery keyboard focus.png")
                        .style(Type::Mono)
                        .class(TextClass::Muted),
                ]
                .spacing(s.space_xs),
            )
            .width(narrow),
        )
        .push(
            container(header_bar("ewe Gallery — a window title long enough to be cut short").subtitle("Header bar"))
                .width(narrow + s.control_2xl),
        )
        .push(row![button("Done").size(ControlSize::Sm).on_press(Message::Press("done"))])
        .into()
}
