//! Calendar and pickers: Calendar, the date and time fields, the combined
//! date and time picker, the file drop zone. Today is pinned to 17 September 2026 so the screenshots match the
//! design system's views.

use ewe::app::Core;
use ewe::prelude::*;
use ewe::theme::{Container, Text as TextClass};
use ewe::widget::calendar::{Date, DateText};
use ewe::widget::{
    DropState, Granularity, HourCycle, TimeSegment, calendar, column, container, date_picker, date_time_picker,
    file_drop_zone, file_row, page, row, section_header, time_field,
};

use crate::{Gallery, Message};

fn card<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    container(content).padding(t.size.space_md).width(Length::Fill).class(Container::Card).into()
}

fn shown<'a>(e: impl Into<Element<'a, Message>>, caption_text: &'a str) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    column![e.into(), caption(caption_text).class(TextClass::Muted)].spacing(t.size.space_s).into()
}

/// A raised panel like the shell's clock popup.
fn panel<'a>(e: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    container(e).padding(t.size.space_s + t.size.space_xs).class(Container::Popover).into()
}

pub fn view<'a>(g: &'a Gallery, _core: &'a Core) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let today = crate::TODAY;
    let day = |d: i8| Date::new(2026, 9, d).unwrap_or(today);
    let events = [day(3), day(12), day(17), day(24)];

    let calendars = row![
        shown(
            panel(
                calendar(g.date("cal").or(Some(today)))
                    .today(today)
                    .events(events)
                    .on_change(|d| Message::Date("cal", d)),
            ),
            "Month · today, selected, events",
        ),
        shown(panel(calendar(None).today(today).range(day(14), day(20))), "A range"),
        shown(
            panel(calendar(Some(day(18))).today(today).min(day(8)).max(day(26)).focused(day(19))),
            "Unavailable days · keyboard focus",
        ),
    ]
    .spacing(s.space_lg)
    .align_y(Alignment::Start);

    let start = g.date("start");
    // the date field's popover, drawn in place (the real one opens on click)
    let inline_popover = container(container(calendar(start).today(today).events(events)).padding(s.space_xxs))
        .padding(s.space_s)
        .class(Container::Popover);
    let date = column![
        date_picker(start).on_change(|d| Message::Date("start", d)).label("Start date").today(today).events(events),
        inline_popover,
    ]
    .spacing(s.space_xs);

    let time = |k: &'static str| g.time(k);
    let times = row![
        shown(time_field(time("from")).on_change(|v| Message::Time("from", v)).width(120.0), "Default"),
        shown(time_field(time("alarm")).editing(TimeSegment::Hours).width(120.0), "Editing hours"),
        shown(time_field(time("alarm")).editing(TimeSegment::Minutes).width(120.0), "Editing minutes"),
        shown(time_field(time("from")).hour_cycle(HourCycle::H12).on_change(|v| Message::Time("from", v)), "12-hour",),
    ]
    .spacing(s.space_md)
    .align_y(Alignment::Start);
    let range = row![
        column![label("From"), time_field(time("from")).on_change(|v| Message::Time("from", v)).width(120.0)]
            .spacing(s.space_xs),
        column![label("To"), time_field(time("to")).on_change(|v| Message::Time("to", v)).width(120.0)]
            .spacing(s.space_xs),
        caption(DateText::localized().span(time("from"), time("to"))).class(TextClass::Muted),
    ]
    .spacing(s.space_md)
    .align_y(Alignment::End);

    // the combined field: one label, one helper or error, date and time side by side
    let remind = g.settings.datetimes.get("remind").copied();
    let set_remind = |v| Message::Settings(crate::pages::settings::Msg::DateTime("remind", v));
    let morning = today.to_datetime(ewe::widget::calendar::time(9, 0));
    let combined = row![
        shown(
            date_time_picker(remind)
                .label("Remind me")
                .helper("From 09:00 today")
                .min(morning)
                .today(today)
                .on_change(set_remind),
            "Date and time · 24-hour",
        ),
        shown(
            date_time_picker(remind).granularity(Granularity::Date).label("Day").today(today).on_change(set_remind),
            "Date only",
        ),
        shown(
            date_time_picker(remind)
                .granularity(Granularity::Time)
                .hour_cycle(HourCycle::H12)
                .label("Alarm")
                .on_change(set_remind),
            "Time only · 12-hour",
        ),
        shown(
            date_time_picker(remind)
                .label("Ends")
                .error("Pick a time after the start")
                .today(today)
                .on_change(set_remind),
            "Error",
        ),
    ]
    .spacing(s.space_lg)
    .align_y(Alignment::Start)
    .wrap()
    .vertical_spacing(s.space_lg);

    let zone = |state: DropState, title: &'a str, hint: &'a str| {
        file_drop_zone(title)
            .hint(hint)
            .state(state)
            .on_choose(Message::Press("choose file"))
            .width(Length::Fixed(280.0))
    };
    let zones = row![
        shown(zone(DropState::Idle, "Drop a scheme file", "Base16, Base24, Catppuccin or Gogh · up to 1 MB"), "Idle"),
        shown(
            file_drop_zone("Drop a scheme file")
                .dragging_title("Release to import")
                .dragging_hint("kanagawa.yaml")
                .state(DropState::Dragging)
                .width(Length::Fixed(280.0)),
            "Dragging over",
        ),
        shown(
            zone(DropState::Error, "Can’t read this file", "It isn’t a Base16 or Base24 scheme. Try another file."),
            "Error",
        ),
    ]
    .spacing(s.space_md)
    .align_y(Alignment::Start);
    let dropping: Vec<String> =
        g.drop.hovering().iter().filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).collect();
    let live = file_drop_zone("Drop files on this window")
        .hint("Any file · it is listed below")
        .dragging_title("Release to add")
        .dragging_hint(dropping.join(", "))
        .state(g.drop.state())
        .on_choose(Message::Press("choose file"));
    let mut files = column![
        file_row("kanagawa.yaml").icon("file-code").progress(0.64).on_remove(Message::Press("cancel import")),
        file_row("catppuccin-mocha.json")
            .icon("file-code")
            .meta("Imported · 4 KB")
            .remove_icon("trash-2")
            .on_remove(Message::Press("remove")),
    ]
    .spacing(s.space_s)
    .width(Length::Fixed(340.0));
    for p in &g.dropped {
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        files = files.push(file_row(name).meta(p.display().to_string()).remove_icon("trash-2"));
    }

    page()
        .title("Calendar and pickers")
        .description("Calendar, date and time fields, file drop zone")
        .push(section_header("Calendar").overline())
        .push(card(calendars))
        .push(section_header("Date and time").overline())
        .push(card(column![shown(date, "Date with calendar"), times, range].spacing(s.space_lg)))
        .push(section_header("Date and time picker").overline())
        .push(card(combined))
        .push(section_header("File drop zone").overline())
        .push(card(column![zones, live, files].spacing(s.space_md)))
        .max_width(1100.0)
        .into()
}
