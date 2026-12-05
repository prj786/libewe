//! Layout: cards, key–value lists, accordions, tabs, tables, and `bounded`
//! (CSS min-width / max-width).

use ewe::app::Core;
use ewe::prelude::*;
use ewe::theme::{Container, Text as TextClass};
use ewe::widget::{
    ControlSize, Sort, accordion, accordion_item, badge, bounded, button, card, cell, column, container, ellipsis,
    key_value, kv, page, row, section_header, tab, table, table_column, table_row, tabs, toggler,
};

use crate::{Gallery, Message};

fn cap<'a>(text: &'a str) -> Element<'a, Message> {
    caption(text).class(TextClass::Muted).into()
}

fn switch<'a>(g: &'a Gallery, key: &'static str, default: bool) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let on = g.toggles.get(key).copied().unwrap_or(default);
    toggler(on).size(t.size.line_md).on_toggle(move |v| Message::Toggle(key, v)).into()
}

/// A media band: a soft wash from the accent into the sunken surface, with
/// the card's top radius (the gallery has no pictures).
fn media<'a>() -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let r = t.shape.rounded - t.shape.border_1;
    container(ewe::widget::space())
        .width(Length::Fill)
        .height(3.0 * t.size.control_2xl)
        .class(Container::custom(move |th: &ewe::Theme| {
            let c = th.colors();
            let g = ewe::iced::gradient::Linear::new(ewe::iced::Radians(2.8))
                .add_stop(0.0, ewe::theme::color(c.accent_subtle))
                .add_stop(1.0, ewe::theme::color(c.surface_sunken));
            ewe::widget::container::Style {
                background: Some(ewe::iced::Background::Gradient(g.into())),
                border: ewe::iced::Border {
                    radius: ewe::iced::border::Radius {
                        top_left: r,
                        top_right: r,
                        bottom_right: 0.0,
                        bottom_left: 0.0,
                    },
                    ..Default::default()
                },
                ..Default::default()
            }
        }))
        .into()
}

fn cards<'a>(g: &'a Gallery) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let types = row![
        card().icon("hard-drive").title("Storage").description("412 GB of 1 TB used").width(260),
        card()
            .accent_icon("moon")
            .title("Night light")
            .description("Warmer colors from 20:00 to 07:00")
            .trailing(switch(g, "card-night", true))
            .width(260),
        card()
            .accent_icon("download")
            .title("ewe 0.14 is ready")
            .description("Restart to finish updating 12 packages.")
            .action(button("Later").ghost().on_press(Message::Press("later")))
            .action(button("Restart").primary().on_press(Message::Press("restart")))
            .width(260),
    ]
    .spacing(s.space_md)
    .align_y(Alignment::Start);
    let picked = g.pick("card-display").map(String::as_str).unwrap_or("Display 2");
    let display = |name: &'static str| {
        card()
            .compact()
            .icon("monitor")
            .title(name)
            .description("2 monitors")
            .selected(picked == name)
            .on_press(Message::Pick("card-display", name.to_string()))
            .width(180)
    };
    let interactive = row![
        column![display("Display 1"), cap("Interactive")].spacing(s.space_xs),
        column![display("Display 2"), cap("Selected")].spacing(s.space_xs),
        column![
            card::<Message>()
                .compact()
                .icon("monitor")
                .title("Display 3")
                .description("Disconnected")
                .disabled(true)
                .on_press(Message::Press("x"))
                .width(180),
            cap("Disabled"),
        ]
        .spacing(s.space_xs),
    ]
    .spacing(s.space_md);
    let with_media = row![
        card()
            .media(media())
            .title("Flock")
            .description("Neutral grey · 2560 × 1600")
            .meta("Default wallpaper")
            .width(240),
        card()
            .media(media())
            .title("Dawn")
            .description("Warm glow · 2560 × 1600")
            .meta("In use")
            .selected(true)
            .width(240),
    ]
    .spacing(s.space_md);
    column![types, interactive, with_media].spacing(s.space_md).into()
}

fn details<'a>() -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    container(key_value([
        kv("Device name", "ewe-laptop"),
        kv("ewe version", "0.14.2").mono().badge(badge("Latest").tone(Tone::Success)),
        kv("Kernel", "6.10.3-zen1").mono(),
        kv("Processor", "Intel Core Ultra 7 155H"),
        kv("Memory", "32 GB").mono(),
        kv("Machine ID", "4f2ae0d1b7c3a8e29c1e").mono().shorten(4).on_copy(Message::Press("copy")),
    ]))
    .padding(t.size.space_md)
    .width(420)
    .class(Container::Card)
    .into()
}

const SECTIONS: [&str; 4] = ["acc-0", "acc-1", "acc-2", "acc-3"];

fn accordions<'a>(g: &'a Gallery) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let open = |i: usize| g.toggles.get(SECTIONS[i]).copied().unwrap_or(i == 0);
    let setting = |title: &'a str, desc: Option<&'a str>, key: &'static str, on: bool| -> Element<'a, Message> {
        let mut text = column![body(title).class(TextClass::Primary)];
        if let Some(d) = desc {
            text = text.push(caption(d).class(TextClass::Muted));
        }
        row![text.width(Length::Fill), switch(g, key, on)].spacing(s.space_md).align_y(Alignment::Center).into()
    };
    let advanced = column![
        setting("Allow tearing", Some("Lower latency in games; may flicker"), "acc-tearing", false),
        setting("Variable refresh rate", None, "acc-vrr", true),
    ]
    .spacing(s.space_s);
    container(
        accordion([
            accordion_item("Advanced display options", advanced).icon("sliders-horizontal").open(open(0)),
            accordion_item("Color profile", body("sRGB, from the display’s EDID.")).icon("palette").open(open(1)),
            accordion_item("Night light schedule", body("Sunset to sunrise, from your time zone."))
                .icon("moon")
                .open(open(2)),
            accordion_item("Troubleshooting", body("Reset the display layout if a monitor stays dark."))
                .icon("life-buoy")
                .open(open(3)),
        ])
        .on_toggle(|i, open| Message::Toggle(SECTIONS[i], open)),
    )
    .width(420)
    .into()
}

fn tab_lists<'a>(g: &'a Gallery) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let view = g.pick("tabs-view").cloned().unwrap_or_else(|| "discover".to_string());
    let states = tabs("selected")
        .on_change(|_| Message::Press("tab"))
        .push(tab("selected", "Selected"))
        .push(tab("hover", "Hover"))
        .push(tab("default", "Default"))
        .push(tab("disabled", "Disabled").disabled(true));
    let store = tabs(view.clone())
        .on_change(|v: String| Message::Pick("tabs-view", v))
        .push(tab("discover".to_string(), "Discover").icon("compass"))
        .push(tab("installed".to_string(), "Installed").icon("package"))
        .push(tab("updates".to_string(), "Updates").icon("download").count(12));
    let panel_view = g.pick("tabs-panel").cloned().unwrap_or_else(|| "output".to_string());
    let panel = container(
        column![
            tabs(panel_view.clone())
                .on_change(|v: String| Message::Pick("tabs-panel", v))
                .size(ControlSize::Sm)
                .push(tab("output".to_string(), "Output"))
                .push(tab("input".to_string(), "Input"))
                .push(tab("apps".to_string(), "Apps")),
            cap(match panel_view.as_str() {
                "input" => "Input devices",
                "apps" => "Per-app volume",
                _ => "Output devices",
            }),
        ]
        .spacing(s.space_s + s.space_xs),
    )
    .padding(ewe::iced::Padding {
        top: 0.0,
        right: s.space_s + s.space_xs,
        bottom: s.space_s + s.space_xs,
        left: s.space_s + s.space_xs,
    })
    .width(340)
    .class(Container::ListRaised);
    column![
        cap("States"),
        container(states).width(480),
        cap("With icons and counts"),
        container(store).width(480),
        cap("Small, inside a panel"),
        panel,
    ]
    .spacing(s.space_s)
    .into()
}

/// Chips as a file manager's tabs draw them: at least 2 × `control-2xl`, as
/// wide as the label, at most `panel-sm` — where the label truncates and the
/// close glyph keeps its room.
fn bounded_chips<'a>() -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let chip = |label: &'a str| -> Element<'a, Message> {
        let inner = row![
            icon("folder").class(TextClass::Secondary),
            ellipsis(label).style(Type::Body).width(Length::Fill),
            icon("x").size(IconSize::Sm).class(TextClass::Muted),
        ]
        .spacing(s.space_xs)
        .align_y(Alignment::Center)
        .width(Length::Fill);
        let boxed = container(inner)
            .padding(Padding { top: 0.0, right: s.space_xs, bottom: 0.0, left: s.space_s })
            .height(s.control_md)
            .center_y(s.control_md)
            .width(Length::Fill)
            .class(Container::Card);
        bounded(boxed).min_width(2.0 * s.control_2xl).max_width(s.panel_sm).into()
    };
    column![
        row![
            chip("home"),
            chip("Documents and drafts"),
            chip("A folder whose name is much too long for one tab, so it truncates")
        ]
        .spacing(s.space_xxs),
        cap("bounded(..).min_width(2 × control-2xl).max_width(panel-sm): short, as wide as the label, truncated"),
    ]
    .spacing(s.space_s)
    .into()
}

const APPS: [(&str, &str, &str, &str, u32, bool); 4] = [
    ("Firefox", "globe", "130.0-1", "extra", 238, false),
    ("kitty", "terminal", "0.36.4-1", "extra", 31, true),
    ("Zed", "code", "0.152.3", "AUR", 412, true),
    ("Obsidian", "gem", "1.6.7", "AppImage", 301, true),
];

fn packages<'a>(g: &'a Gallery) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    // the sort lives in one pick: "name:asc"
    let sort = g.pick("table-sort").cloned().unwrap_or_else(|| "name:asc".to_string());
    let (key, order) = sort
        .split_once(':')
        .map(|(k, o)| (k.to_string(), if o == "desc" { Sort::Descending } else { Sort::Ascending }))
        .unwrap_or(("name".into(), Sort::Ascending));
    let mut rows: Vec<usize> = (0..APPS.len()).collect();
    rows.sort_by(|&a, &b| {
        let (x, y) = (APPS[a], APPS[b]);
        let o = match key.as_str() {
            "size" => x.4.cmp(&y.4),
            _ => x.0.to_lowercase().cmp(&y.0.to_lowercase()),
        };
        if order == Sort::Descending { o.reverse() } else { o }
    });
    // the selection lives in one pick too: the selected rows' indexes ("2")
    let picked: String = g.pick("table-selected").cloned().unwrap_or_else(|| "2".to_string());
    let selected = |i: usize| picked.contains(char::from(b'0' + i as u8));
    let with = move |picked: &str, i: usize, on: bool| -> String {
        (0..APPS.len())
            .filter(|&j| if j == i { on } else { picked.contains(char::from(b'0' + j as u8)) })
            .map(|j| char::from(b'0' + j as u8))
            .collect()
    };
    let all_on = (0..APPS.len()).all(selected);
    let app_cell = |name: &'a str, glyph: &'a str| -> Element<'a, Message> {
        row![
            container(icon(glyph).size(IconSize::Sm)).center(s.control_sm).class(Container::custom(
                |th: &ewe::Theme| {
                    ewe::widget::container::Style {
                        background: Some(ewe::theme::bg(th.colors().surface_hover)),
                        border: ewe::theme::rounded(th.tokens().shape.secondary),
                        ..Default::default()
                    }
                }
            )),
            body(name),
        ]
        .spacing(s.space_s)
        .align_y(Alignment::Center)
        .into()
    };
    let key_now = key.clone();
    let order_now = order;
    table(
        vec![
            table_column("name", "Name").width(Length::FillPortion(3)).sortable(),
            table_column("version", "Version").width(Length::FillPortion(2)).mono().muted(),
            table_column("source", "Source").width(Length::FillPortion(2)).muted(),
            table_column("size", "Size").width(Length::FillPortion(2)).numeric().sortable(),
            table_column("status", "Status").width(Length::FillPortion(2)),
        ],
        rows.clone().into_iter().map(|i| {
            let (name, glyph, version, source, size, installed) = APPS[i];
            let status =
                if installed { badge("Installed").tone(Tone::Success) } else { badge("Update").tone(Tone::Warning) };
            table_row([
                cell(app_cell(name, glyph)),
                version.into(),
                source.into(),
                format!("{size} MB").into(),
                cell(status),
            ])
            .selected(selected(i))
            .on_press(Message::Press(name))
        }),
    )
    .sort(key, order)
    .on_sort(move |k| {
        let o = Sort::next(Some((key_now.as_str(), order_now)), &k);
        Message::Pick("table-sort", format!("{k}:{}", if o == Sort::Descending { "desc" } else { "asc" }))
    })
    // the table reports positions in the sorted order
    .on_select(move |pos, on| Message::Pick("table-selected", with(&picked, rows[pos], on)))
    .on_select_all(move |_| Message::Pick("table-selected", if all_on { String::new() } else { "0123".to_string() }))
    .width(640)
    .into()
}

pub fn view<'a>(g: &'a Gallery, _core: &'a Core) -> Element<'a, Message> {
    page()
        .title("Layout")
        .description("Cards, key–value lists, accordions, tabs and tables")
        .push(section_header("Card").overline())
        .push(cards(g))
        .push(section_header("Key–value list").overline())
        .push(details())
        .push(section_header("Accordion").overline())
        .push(accordions(g))
        .push(section_header("Tabs").overline())
        .push(tab_lists(g))
        .push(section_header("Table").overline())
        .push(packages(g))
        .push(section_header("Bounded").overline())
        .push(bounded_chips())
        .max_width(960.0)
        .into()
}
