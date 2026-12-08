//! Foundations: colour roles, the type scale, icons (glyphs, and the file
//! kinds as vector paths).

use ewe::app::Core;
use ewe::prelude::*;
use ewe::theme::{Container, Text as TextClass};
use ewe::tokens::Rgba;
use ewe::typography::styled;
use ewe::widget::{column, container, page, row, section_header};

use crate::{Gallery, Message};

fn swatch<'a>(name: &'static str, c: Rgba) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    column![
        container(ewe::widget::space()).width(s.control_2xl * 2.0).height(s.control_xl).class(Container::custom(
            move |th| {
                let tk = th.tokens();
                ewe::iced::widget::container::Style {
                    background: Some(ewe::theme::bg(c)),
                    border: ewe::theme::outline(tk.color.border_subtle, tk.shape.border_1, tk.shape.primary),
                    ..Default::default()
                }
            }
        )),
        caption(name).class(TextClass::Secondary),
        ewe::typography::mono(c.to_hex()).size(s.font_xs).class(TextClass::Muted),
    ]
    .spacing(s.space_xxs)
    .into()
}

/// The file kinds as paths: the Icon card's 48px (2px lines, where the font's
/// glyph has 4px ones), and ewe Files' tile (36px, stroke 1.5, folders filled
/// with 22 % accent).
fn vector_icons<'a>() -> Element<'a, Message> {
    use ewe::icon::{vector_icon, vector_names};
    let t = ewe::theme::tokens();
    let s = &t.size;
    let labelled = |e: Element<'a, Message>, text: &'a str| -> Element<'a, Message> {
        column![e, caption(text).class(TextClass::Muted)].spacing(s.space_xs).align_x(Alignment::Center).into()
    };
    let tile = 2.0 * s.control_2xl * 0.375; // Files: 0.375 × the 96px tile
    let kinds = ewe::iced::widget::row(
        vector_names().map(|n| vector_icon(n).size(IconSize::Xxxl).class(TextClass::Secondary).into()),
    )
    .spacing(s.space_md)
    .wrap()
    .vertical_spacing(s.space_md);
    let compare = row![
        labelled(icon("folder").size(IconSize::Xxxl).class(TextClass::Accent).into(), "Font, 48px"),
        labelled(vector_icon("folder").size(IconSize::Xxxl).class(TextClass::Accent).into(), "Paths, 48px"),
        labelled(
            vector_icon("folder").px(tile).stroke_width(1.5).fill(Tone::Accent, 0.22).class(TextClass::Accent).into(),
            "Files tile",
        ),
        labelled(vector_icon("film").px(tile).stroke_width(1.5).class(TextClass::Tone(Tone::Info)).into(), "film"),
        labelled(
            vector_icon("archive").px(tile).stroke_width(1.5).class(TextClass::Tone(Tone::Warning)).into(),
            "archive"
        ),
        labelled(vector_icon("file-text").px(tile).stroke_width(1.5).class(TextClass::Secondary).into(), "file-text"),
    ]
    .spacing(s.space_lg)
    .align_y(Alignment::End);
    container(column![kinds, compare].spacing(s.space_lg))
        .padding(s.space_md)
        .width(Length::Fill)
        .class(Container::Card)
        .into()
}

fn swatches<'a>(title: &'static str, roles: &[(&'static str, Rgba)]) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    column![
        section_header(title).overline(),
        ewe::iced::widget::row(roles.iter().map(|(n, c)| swatch(n, *c))).spacing(t.size.space_s).wrap(),
    ]
    .spacing(t.size.space_s)
    .into()
}

pub fn view<'a>(_g: &'a Gallery, _core: &'a Core) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let c = t.color;
    let s = &t.size;
    let type_rows = Type::ALL.iter().map(|ty| {
        row![
            caption(ty.name()).class(TextClass::Muted).width(s.control_2xl * 3.0),
            styled(*ty, "The quick ewe jumps over the lazy dog"),
        ]
        .spacing(s.space_s)
        .align_y(Alignment::Center)
        .into()
    });
    let icons = [
        "search",
        "settings",
        "wifi",
        "bluetooth",
        "volume-2",
        "battery-full",
        "folder",
        "download",
        "package",
        "lock",
        "user",
        "bell",
        "moon",
        "sun",
        "monitor",
        "terminal",
        "circle-check",
        "triangle-alert",
        "info",
        "trash-2",
        "pencil",
        "share-2",
        "plus",
        "x",
    ];
    page()
        .title("Foundations")
        .description(format!("{} · {} · tokens v3", t.scheme.name, if t.mode.is_dark() { "dark" } else { "light" }))
        .push(swatches(
            "Surfaces",
            &[
                ("surface-base", c.surface_base),
                ("surface-raised", c.surface_raised),
                ("surface-overlay", c.surface_overlay),
                ("surface-sunken", c.surface_sunken),
                ("surface-hover", c.surface_hover),
                ("surface-pressed", c.surface_pressed),
                ("surface-selected", c.surface_selected),
            ],
        ))
        .push(swatches(
            "Text and borders",
            &[
                ("text-primary", c.text_primary),
                ("text-secondary", c.text_secondary),
                ("text-muted", c.text_muted),
                ("text-disabled", c.text_disabled),
                ("border-subtle", c.border_subtle),
                ("border-strong", c.border_strong),
            ],
        ))
        .push(swatches(
            "Accent",
            &[
                ("accent", c.accent),
                ("accent-hover", c.accent_hover),
                ("accent-pressed", c.accent_pressed),
                ("accent-subtle", c.accent_subtle),
                ("accent-text", c.accent_text),
                ("focus-ring", c.focus_ring),
            ],
        ))
        .push(swatches(
            "Status",
            &[
                ("success", c.success),
                ("warning", c.warning),
                ("danger", c.danger),
                ("info", c.info),
                ("success-subtle", c.success_subtle),
                ("danger-subtle", c.danger_subtle),
            ],
        ))
        .push(section_header("Type scale").overline())
        .push(
            container(column(type_rows).spacing(s.space_s))
                .padding(s.space_md)
                .width(Length::Fill)
                .class(Container::Card),
        )
        .push(section_header("Tracked, tabular figures").overline())
        .push(
            container(
                row![
                    caption("display-xl").class(TextClass::Muted).width(s.control_2xl * 3.0),
                    ewe::widget::tracked(Type::DisplayXl, "16:08").tabular(),
                    ewe::widget::tracked(Type::DisplayXl, "11:11").tabular().class(TextClass::Secondary),
                    ewe::widget::tracked(Type::Overline, "Tracked wide").class(TextClass::Muted),
                ]
                .spacing(s.space_md)
                .align_y(Alignment::Center),
            )
            .padding(s.space_md)
            .width(Length::Fill)
            .class(Container::Card),
        )
        .push(section_header("Icons — Lucide").overline())
        .push(
            container(
                ewe::iced::widget::row(
                    icons.iter().map(|n| icon(n).size(IconSize::Lg).class(TextClass::Secondary).into()),
                )
                .spacing(s.space_md)
                .wrap(),
            )
            .padding(s.space_md)
            .width(Length::Fill)
            .class(Container::Card),
        )
        .push(section_header("File kinds as paths").overline())
        .push(vector_icons())
        .max_width(960.0)
        .into()
}
