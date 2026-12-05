//! Buttons and icon buttons: every variant and size.

use ewe::app::Core;
use ewe::prelude::*;
use ewe::theme::{Container, IconVariant, Text as TextClass};
use ewe::widget::{ControlSize, Variant, button, column, container, icon_button, page, row, section_header};

use crate::{Gallery, Message};

const SIZES: [(ControlSize, &str); 5] = [
    (ControlSize::Sm, "sm"),
    (ControlSize::Md, "md"),
    (ControlSize::Lg, "lg"),
    (ControlSize::Xl, "xl"),
    (ControlSize::Xxl, "2xl"),
];

fn card<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    container(content).padding(t.size.space_md).width(Length::Fill).class(Container::Card).into()
}

pub fn view<'a>(g: &'a Gallery, _core: &'a Core) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let variants = [
        (Variant::Primary, "Primary", "Install"),
        (Variant::Secondary, "Secondary", "Options"),
        (Variant::Ghost, "Ghost", "Cancel"),
        (Variant::Danger, "Danger", "Uninstall"),
    ];
    let variant_rows = variants.iter().map(|(v, name, label)| {
        row![
            caption(*name).class(TextClass::Muted).width(s.control_2xl * 2.0),
            button(*label).variant(*v).on_press(Message::Press(name)),
            button(*label).variant(*v).icon("download").on_press(Message::Press(name)),
            button(*label).variant(*v).trailing_icon("chevron-down").on_press(Message::Press(name)),
            button(*label).variant(*v),
        ]
        .spacing(s.space_s)
        .align_y(Alignment::Center)
        .wrap()
        .into()
    });
    let size_row = row(SIZES.iter().map(|(size, n)| {
        button(format!("Size {n}")).primary().size(*size).icon("plus").on_press(Message::Press(n)).into()
    }))
    .spacing(s.space_s)
    .align_y(Alignment::Center)
    .wrap();
    let icon_rows =
        [(IconVariant::Ghost, "Ghost"), (IconVariant::Secondary, "Secondary"), (IconVariant::Primary, "Primary")]
            .iter()
            .map(|(v, name)| {
                let mut r = row![caption(*name).class(TextClass::Muted).width(s.control_2xl * 2.0)]
                    .spacing(s.space_s)
                    .align_y(Alignment::Center);
                for (size, _) in SIZES {
                    r = r.push(
                        icon_button("settings", "Settings").variant(*v).size(size).on_press(Message::Press("icon")),
                    );
                }
                r = r.push(
                    icon_button("play", "Play")
                        .variant(*v)
                        .round(true)
                        .size(ControlSize::Xl)
                        .on_press(Message::Press("play")),
                );
                r = r.push(icon_button("trash-2", "Delete").variant(*v));
                r.into()
            });
    let toggles = row![
        caption("Toggles").class(TextClass::Muted).width(s.control_2xl * 2.0),
        icon_button("wifi", "Wi-Fi").selected(g.toggle("wifi")).on_press(Message::Toggle("wifi", !g.toggle("wifi"))),
        icon_button("bluetooth", "Bluetooth").selected(true).on_press(Message::Press("bt")),
        icon_button("moon", "Do not disturb").selected(false).on_press(Message::Press("dnd")),
        icon_button("volume-x", "Mute").selected(true),
    ]
    .spacing(s.space_s)
    .align_y(Alignment::Center);
    let states = row![
        button("Installing…").primary().loading(true),
        button("Disabled").primary(),
        button("Block").primary().block().on_press(Message::Press("block")),
    ]
    .spacing(s.space_s)
    .align_y(Alignment::Center);
    let pressed = caption(match g.last_press {
        Some(k) => format!("Last pressed: {k}"),
        None => "Press something".to_string(),
    })
    .class(TextClass::Muted);

    page()
        .title("Buttons")
        .description("Button and Icon button — four variants, five sizes")
        .action(button("Primary action").primary().on_press(Message::Press("page action")))
        .push(section_header("Variants").overline())
        .push(card(column(variant_rows).spacing(s.space_s)))
        .push(section_header("Sizes").overline())
        .push(card(size_row))
        .push(section_header("Icon buttons").overline())
        .push(card(column(icon_rows).spacing(s.space_s).push(toggles)))
        .push(section_header("States").overline())
        .push(card(column![states, pressed].spacing(s.space_s)))
        .max_width(960.0)
        .into()
}
