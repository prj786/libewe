//! Display: badges, tags, key caps, dividers, links, avatars, breadcrumbs.

use ewe::app::Core;
use ewe::prelude::*;
use ewe::theme::{Container, Text as TextClass};
use ewe::widget::{
    AvatarSize, ControlSize, Presence, avatar, avatar_stack, badge, badge_count, badge_dot, breadcrumb, column,
    container, divider, icon_button, kbd, link, link_span, page, quiet_link_span, rich_text, row, section_header, span,
    tag, vertical_divider, with_badge,
};

use crate::{Gallery, Message};

fn card<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    container(content).padding(t.size.space_md).width(Length::Fill).class(Container::Card).into()
}

fn cap<'a>(text: &'a str) -> Element<'a, Message> {
    caption(text).class(TextClass::Muted).into()
}

/// A labelled row: a muted caption column, then the items.
fn line<'a>(name: &'a str, items: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let mut r = row![container(cap(name)).width(s.control_2xl * 2.0)].spacing(s.space_s).align_y(Alignment::Center);
    for i in items {
        r = r.push(i);
    }
    r.into()
}

const TONES: [(Tone, &str); 6] = [
    (Tone::Neutral, "Draft"),
    (Tone::Accent, "New"),
    (Tone::Success, "Installed"),
    (Tone::Warning, "Update"),
    (Tone::Danger, "Failed"),
    (Tone::Info, "Beta"),
];

fn badges<'a>() -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let subtle = TONES.iter().map(|(tone, l)| badge(*l).tone(*tone).into()).collect();
    let solid = TONES[1..].iter().map(|(tone, l)| badge(*l).tone(*tone).solid().into()).collect();
    let icons = vec![
        badge("Installed").tone(Tone::Success).icon("circle-check").into(),
        badge("Failed").tone(Tone::Danger).icon("circle-x").into(),
        badge("Restart needed").tone(Tone::Warning).icon("triangle-alert").into(),
    ];
    let counts = vec![
        badge_count(3).tone(Tone::Danger).solid().into(),
        badge_count(12).tone(Tone::Danger).solid().into(),
        badge_count(250).tone(Tone::Danger).solid().into(),
        badge_count(5).tone(Tone::Accent).solid().into(),
        badge_count(24).into(),
        ewe::widget::space().width(s.space_md).into(),
        badge_dot(Tone::Accent).into(),
        badge_dot(Tone::Success).into(),
        badge_dot(Tone::Warning).into(),
        badge_dot(Tone::Danger).into(),
        badge_dot(Tone::Neutral).into(),
    ];
    let on_icons = vec![
        with_badge(
            icon_button("bell", "Notifications, 4 unread").size(ControlSize::Lg).on_press(Message::Press("bell")),
            badge_count(4).tone(Tone::Danger).solid(),
        ),
        with_badge(
            icon_button("download", "Updates available").size(ControlSize::Lg).on_press(Message::Press("updates")),
            badge_dot(Tone::Accent),
        ),
    ];
    card(
        column![
            line("Subtle", subtle),
            line("Solid", solid),
            line("With icon", icons),
            line("Counts · dots", counts),
            line("On an icon", on_icons),
        ]
        .spacing(s.space_md),
    )
}

fn tags<'a>(g: &'a Gallery) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let states = |name: &'a str, make: &dyn Fn() -> ewe::widget::Tag<'a, Message>| {
        line(
            name,
            vec![
                make().on_press(Message::Press("tag")).into(),
                make().selected(true).on_press(Message::Press("tag")).into(),
                make().disabled(true).into(),
            ],
        )
    };
    let filter = g.pick("tag-filter").map(String::as_str).unwrap_or("All");
    let filters = ["All", "Development", "Graphics", "Internet", "Multimedia"];
    let filter_row = row(filters
        .iter()
        .map(|f| tag(*f).selected(filter == *f).on_press(Message::Pick("tag-filter", f.to_string())).into()))
    .spacing(s.space_s);
    card(
        column![
            line("", vec![cap("Default"), cap("Selected"), cap("Disabled")]),
            states("Plain", &|| tag("Games")),
            states("Icon", &|| tag("Terminal").icon("terminal")),
            states("Removable", &|| tag("linux-zen").on_remove(Message::Press("remove"))),
            line(
                "Sizes",
                vec![
                    tag("Audio").icon("volume-2").on_press(Message::Press("sm")).into(),
                    tag("Audio").icon("volume-2").size(ControlSize::Md).on_press(Message::Press("md")).into(),
                    tag("linux-lts").size(ControlSize::Md).on_remove(Message::Press("remove")).into(),
                ]
            ),
            line("Filter row", vec![filter_row.into()]),
        ]
        .spacing(s.space_md),
    )
}

fn keys<'a>() -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let single = ["Super", "Ctrl", "Alt", "Shift", "Tab", "Esc", "Enter", "Space", "A", "1", "←", "→"];
    let shortcut_row = container(
        row![body("Take screenshot").class(TextClass::Primary).width(Length::Fill), kbd(["Super", "Shift", "S"]),]
            .align_y(Alignment::Center),
    )
    .padding([s.space_xs, s.space_s])
    .width(320)
    .class(Container::ListRaised);
    card(
        column![
            line("Keys", single.iter().map(|k| kbd([*k]).into()).collect()),
            line(
                "Combinations",
                vec![kbd(["Super", "Space"]).into(), kbd(["Super", "Shift", "Q"]).into(), kbd(["Super", "1"]).into()]
            ),
            line("Sizes", vec![kbd(["Ctrl", "C"]).into(), kbd(["Ctrl", "C"]).size(ControlSize::Lg).into()]),
            line("In a list", vec![shortcut_row.into()]),
        ]
        .spacing(s.space_md),
    )
}

fn dividers<'a>() -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let menu = container(
        column![
            container(body("Wi-Fi")).padding([s.space_xs, s.space_s]),
            container(body("Bluetooth")).padding([s.space_xs, s.space_s]),
            divider().inset().in_menu(),
            container(body("Settings")).padding([s.space_xs, s.space_s]),
            container(body("Log out").class(TextClass::Tone(Tone::Danger))).padding([s.space_xs, s.space_s]),
        ]
        .width(280),
    )
    .padding([s.space_xs, 0.0])
    .class(Container::Menu);
    let bar = container(
        row![
            label("14:32").class(TextClass::Secondary),
            vertical_divider(),
            icon("wifi").size(IconSize::Sm).class(TextClass::Secondary),
            vertical_divider(),
            label("72%").class(TextClass::Secondary),
        ]
        .spacing(s.space_s)
        .align_y(Alignment::Center),
    )
    .padding([0.0, s.space_md])
    .height(t.size.bar_height)
    .center_y(t.size.bar_height)
    .class(Container::ListRaised);
    card(
        column![
            line("Subtle", vec![container(divider()).width(320).into()]),
            line("Strong", vec![container(divider().strong()).width(320).into()]),
            line("With label", vec![container(divider().label("Earlier")).width(320).into()]),
            line("Label at start", vec![container(divider().label("Quick settings").label_start()).width(320).into()]),
            line("Inset, in a menu", vec![menu.into()]),
            line("Vertical, in the bar", vec![bar.into()]),
        ]
        .spacing(s.space_md),
    )
}

fn links<'a>() -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let inline = rich_text![
        span("Your data syncs through your own Nextcloud. "),
        link_span("Choose a provider", Message::Press("provider")),
        span(" or "),
        quiet_link_span("use your own server", Message::Press("own server")),
        span("."),
    ]
    .size(s.font_md)
    .line_height(ewe::iced::Pixels(s.line_md))
    .class(TextClass::Secondary)
    .on_link_click(|m| m)
    .width(420);
    card(
        column![
            line("Inline", vec![inline.into()]),
            line(
                "Standalone",
                vec![
                    link("Learn more").next().on_press(Message::Press("learn")).into(),
                    link("Open in browser").external().on_press(Message::Press("browser")).into(),
                    link("Quiet link").quiet().on_press(Message::Press("quiet")).into(),
                    link("Unavailable").into(),
                ]
            ),
        ]
        .spacing(s.space_md),
    )
}

fn avatars<'a>() -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let sizes = [
        (AvatarSize::Xs, "24"),
        (AvatarSize::Sm, "28"),
        (AvatarSize::Md, "32"),
        (AvatarSize::Lg, "48"),
        (AvatarSize::Xl, "64"),
        (AvatarSize::Xxl, "96"),
    ];
    let stacked = |a: Element<'a, Message>, c: &'a str| -> Element<'a, Message> {
        column![a, cap(c)].spacing(s.space_xs).align_x(Alignment::Center).into()
    };
    let size_row = row(sizes.iter().map(|(z, c)| stacked(avatar("Sam Carter").size(*z).into(), c)))
        .spacing(s.space_md)
        .align_y(Alignment::End);
    let content = row![
        stacked(avatar("Sam Carter").size(AvatarSize::Lg).into(), "Initials"),
        stacked(avatar("ნინო ბერიძე").size(AvatarSize::Lg).into(), "Georgian"),
        stacked(avatar("").size(AvatarSize::Lg).into(), "No picture"),
        stacked(avatar("Nextcloud").square().size(AvatarSize::Lg).into(), "App or service"),
    ]
    .spacing(s.space_md);
    let status = row![
        stacked(avatar("Sam Carter").size(AvatarSize::Lg).status(Presence::Online).into(), "Online"),
        stacked(avatar("Sam Carter").size(AvatarSize::Lg).status(Presence::Away).into(), "Away"),
        stacked(avatar("Sam Carter").size(AvatarSize::Lg).status(Presence::Busy).into(), "Busy"),
        stacked(avatar("Sam Carter").size(AvatarSize::Lg).status(Presence::Offline).into(), "Offline"),
    ]
    .spacing(s.space_md);
    let group = avatar_stack([
        avatar("Sam Carter"),
        avatar("Nia Kim").neutral(),
        avatar("Ola Berg"),
        avatar("Ana Diaz"),
        avatar("Tom Lee"),
        avatar("Eve Moss"),
    ]);
    card(
        column![
            line("Sizes", vec![size_row.into()]),
            line("Content", vec![content.into()]),
            line("Status", vec![status.into()]),
            line("Group", vec![group]),
        ]
        .spacing(s.space_md),
    )
}

fn breadcrumbs<'a>() -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    card(
        column![
            line(
                "Path",
                vec![
                    breadcrumb("DP-1 · Dell U2723QE")
                        .item("Settings", Message::Press("settings"))
                        .item("Displays", Message::Press("displays"))
                        .into()
                ]
            ),
            line("Short", vec![breadcrumb("Development").item("Discover", Message::Press("discover")).into()]),
        ]
        .spacing(t.size.space_md),
    )
}

pub fn view<'a>(g: &'a Gallery, _core: &'a Core) -> Element<'a, Message> {
    page()
        .title("Display")
        .description("Badges, tags, keys, dividers, links, avatars and breadcrumbs")
        .push(section_header("Badge").overline())
        .push(badges())
        .push(section_header("Tag").overline())
        .push(tags(g))
        .push(section_header("Kbd").overline())
        .push(keys())
        .push(section_header("Divider").overline())
        .push(dividers())
        .push(section_header("Link").overline())
        .push(links())
        .push(section_header("Avatar").overline())
        .push(avatars())
        .push(section_header("Breadcrumb").overline())
        .push(breadcrumbs())
        .max_width(960.0)
        .into()
}
