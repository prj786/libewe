//! Inputs: iced's own controls drawn with the ewe classes — text fields, select,
//! checkbox, radio, switch, slider, progress, divider.

use ewe::app::Core;
use ewe::iced::widget::{checkbox, radio, slider};
use ewe::prelude::*;
use ewe::theme::{Container, Progress, TextField};
use ewe::widget::{column, container, page, pick_list, progress_bar, row, rule, section_header, text_input, toggler};

use crate::{Gallery, Message};

const DENSITIES: [&str; 3] = ["Compact", "Comfortable", "Roomy"];

fn card<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    container(content).padding(t.size.space_md).width(Length::Fill).class(Container::Card).into()
}

fn field<'a>(
    g: &'a Gallery,
    key: &'static str,
    placeholder: &'a str,
    class: TextField,
    enabled: bool,
) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let mut input = text_input(placeholder, g.text(key))
        .size(s.font_md)
        .line_height(ewe::iced::Pixels(s.line_md))
        .padding(Padding::from([(s.control_md - s.line_md) / 2.0 - t.shape.field_border_width, s.space_s]))
        .class(class);
    if enabled {
        input = input.on_input(move |v| Message::Text(key, v));
    }
    input.into()
}

pub fn view<'a>(g: &'a Gallery, _core: &'a Core) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let fields = column![
        row![
            column![label("Computer name"), field(g, "name", "Name", TextField::Default, true)].spacing(s.space_xs),
            column![label("With an error"), field(g, "err", "Required", TextField::Error, true)].spacing(s.space_xs),
        ]
        .spacing(s.space_md),
        row![
            column![label("Read-only"), field(g, "ro", "/home/me", TextField::ReadOnly, false)].spacing(s.space_xs),
            column![label("Disabled"), field(g, "dis", "Unavailable", TextField::Default, false)].spacing(s.space_xs),
        ]
        .spacing(s.space_md),
    ]
    .spacing(s.space_md);

    let selected = g.pick("select").and_then(|p| DENSITIES.iter().copied().find(|d| *d == p.as_str()));
    let select = pick_list(DENSITIES, selected, |v: &str| Message::Pick("select", v.to_string()))
        .text_size(s.font_md)
        .padding(Padding::from([(s.control_md - s.line_md) / 2.0 - t.shape.field_border_width, s.space_s]))
        .width(s.control_2xl * 4.0);

    let choices = column![
        checkbox(g.toggle("check-a"))
            .label("Show hidden files")
            .size(s.icon_md)
            .text_size(s.font_md)
            .on_toggle(|v| Message::Toggle("check-a", v)),
        checkbox(g.toggle("check-b"))
            .label("Sort folders first")
            .size(s.icon_md)
            .text_size(s.font_md)
            .on_toggle(|v| Message::Toggle("check-b", v)),
        checkbox(false).label("Disabled option").size(s.icon_md).text_size(s.font_md),
        rule::horizontal(t.shape.border_1),
        radio("Light", 0u8, Some(if g.toggle("radio") { 1 } else { 0 }), |v| Message::Toggle("radio", v == 1))
            .size(s.icon_md)
            .text_size(s.font_md),
        radio("Dark", 1u8, Some(if g.toggle("radio") { 1 } else { 0 }), |v| Message::Toggle("radio", v == 1))
            .size(s.icon_md)
            .text_size(s.font_md),
        rule::horizontal(t.shape.border_1),
        row![
            toggler(g.toggle("switch-a")).size(s.line_md).on_toggle(|v| Message::Toggle("switch-a", v)),
            body("Switch on")
        ]
        .spacing(s.space_s)
        .align_y(Alignment::Center),
        row![
            toggler(g.toggle("switch-b")).size(s.line_md).on_toggle(|v| Message::Toggle("switch-b", v)),
            body("Switch off")
        ]
        .spacing(s.space_s)
        .align_y(Alignment::Center),
        row![toggler(true).size(s.line_md), body("Disabled")].spacing(s.space_s).align_y(Alignment::Center),
    ]
    .spacing(s.space_s);

    let volume = g.slide("volume", 50.0);
    let sliders = column![
        row![
            icon("volume-2"),
            slider(0.0..=100.0, volume, |v| Message::Slide("volume", v)).width(Length::Fill),
            ewe::typography::mono_numeric(format!("{volume:.0} %")),
        ]
        .spacing(s.space_s)
        .align_y(Alignment::Center),
        progress_bar(0.0..=100.0, volume).girth(s.space_xs),
        progress_bar(0.0..=100.0, 100.0).girth(s.space_xs).class(Progress::Success),
        progress_bar(0.0..=100.0, 30.0).girth(s.space_s).class(Progress::Danger),
        progress_bar(0.0..=100.0, 50.0).girth(s.space_xs).class(Progress::Neutral),
    ]
    .spacing(s.space_md);

    page()
        .title("Inputs")
        .description("Text fields, select, checkbox, radio, switch, slider, progress")
        .push(section_header("Text fields").overline())
        .push(card(fields))
        .push(section_header("Select").overline())
        .push(card(row![label("Density"), select].spacing(s.space_md).align_y(Alignment::Center)))
        .push(section_header("Choices").overline())
        .push(card(choices))
        .push(section_header("Slider and progress").overline())
        .push(card(sliders))
        .into()
}
