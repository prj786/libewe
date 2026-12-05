//! Feedback: inline alerts, empty states, spinners, progress bars and rings,
//! meters, skeletons and step indicators.

use ewe::app::Core;
use ewe::prelude::*;
use ewe::theme::{Container, Text as TextClass};
use ewe::widget::{
    ControlSize, ProgressTone, RingSize, SkeletonShape, SpinnerSize, SpinnerTone, StepState, Thresholds, button,
    column, container, empty_state, indeterminate, inline_alert, link, meter, page, progress, progress_ring,
    row, section_header, skeleton, skeleton_lines, spinner, step, step_indicator,
};
use ewe::widget::list::{Well, list_in};

use crate::{Gallery, Message};

fn card<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    container(content).padding(t.size.space_md).width(Length::Fill).class(Container::Card).into()
}

fn cap<'a>(text: &'a str) -> Element<'a, Message> {
    caption(text).class(TextClass::Muted).into()
}

fn stacked<'a>(e: impl Into<Element<'a, Message>>, c: &'a str) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    column![e.into(), cap(c)].spacing(t.size.space_xs).align_x(Alignment::Center).into()
}

fn alerts<'a>(g: &'a Gallery) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let mut col = column![].spacing(s.space_s + s.space_xs).max_width(460);
    col = col.push(
        inline_alert(Tone::Info, "Sync is paused").description("This machine is on a metered connection."),
    );
    if !g.toggle("alert-backup-dismissed") {
        col = col.push(
            inline_alert(Tone::Success, "Backup complete")
                .description("ewe.conf was saved to your Nextcloud 2 minutes ago.")
                .on_dismiss(Message::Toggle("alert-backup-dismissed", true)),
        );
    }
    col = col
        .push(
            inline_alert(Tone::Warning, "Restart required")
                .description("The new kernel is used after a restart.")
                .action(button("Restart now").on_press(Message::Press("restart")))
                .action(button("Later").ghost().on_press(Message::Press("later")))
                .on_dismiss(Message::Press("dismiss")),
        )
        .push(
            inline_alert(Tone::Danger, "Couldn't install linux-zen")
                .description("The download was interrupted. Check your connection and try again.")
                .action(button("Try again").on_press(Message::Press("retry")))
                .action(button("Show details").ghost().on_press(Message::Press("details")))
                .on_dismiss(Message::Press("dismiss")),
        )
        .push(
            inline_alert(Tone::Accent, "New in 0.14")
                .description("Color schemes: pick one or make your own in Appearance.")
                .action(link("See what’s new").on_press(Message::Press("news")))
                .on_dismiss(Message::Press("dismiss")),
        )
        .push(
            inline_alert(Tone::Neutral, "Keyring is locked")
                .icon("lock")
                .description("Some apps can’t read saved passwords until you unlock it.")
                .action(button("Unlock").on_press(Message::Press("unlock")))
                .on_dismiss(Message::Press("dismiss")),
        );
    column![
        col,
        cap("Banner, at the top of a window"),
        container(
            inline_alert(Tone::Warning, "You’re offline. Changes will sync when you reconnect.")
                .icon("wifi-off")
                .banner()
                .on_dismiss(Message::Press("dismiss")),
        )
        .max_width(600),
    ]
    .spacing(s.space_s + s.space_xs)
    .into()
}

fn empties<'a>() -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let boxed = |e: Element<'a, Message>, w: f32| container(e).width(w).class(Container::Card);
    row![
        boxed(
            empty_state("search-x", "No apps match “blendr”")
                .description("Check the spelling, or search the AUR for more apps.")
                .action(button("Search the AUR").on_press(Message::Press("aur")))
                .into(),
            300.0
        ),
        boxed(
            empty_state("circle-check", "Everything is up to date")
                .description("ewe checked for updates 5 minutes ago.")
                .action(button("Check again").ghost().icon("refresh-cw").on_press(Message::Press("check")))
                .into(),
            300.0
        ),
        boxed(
            empty_state("bell-off", "No notifications").description("New notifications appear here.").compact().into(),
            240.0
        ),
    ]
    .spacing(s.space_md)
    .align_y(Alignment::Start)
    .into()
}

fn spinners<'a>() -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let sizes = row![
        stacked(spinner().size(SpinnerSize::Sm), "sm · 14"),
        stacked(spinner(), "md · 16"),
        stacked(spinner().size(SpinnerSize::Lg), "lg · 20"),
        stacked(spinner().size(SpinnerSize::Xl), "xl · 24"),
        stacked(spinner().size(SpinnerSize::Xxl), "2xl · 32"),
    ]
    .spacing(s.space_lg)
    .align_y(Alignment::End);
    let on_accent = container(spinner().size(SpinnerSize::Lg).tone(SpinnerTone::OnAccent))
        .padding(s.space_xs + s.space_xxs)
        .class(Container::custom(|th: &ewe::Theme| ewe::widget::container::Style {
            background: Some(ewe::theme::bg(th.colors().accent)),
            border: ewe::theme::rounded(th.tokens().shape.primary),
            ..Default::default()
        }));
    let tones = row![
        stacked(spinner().size(SpinnerSize::Lg), "Accent"),
        stacked(spinner().size(SpinnerSize::Lg).tone(SpinnerTone::Neutral), "Neutral"),
        stacked(on_accent, "On accent"),
    ]
    .spacing(s.space_lg)
    .align_y(Alignment::End);
    let context = row![
        container(
            row![spinner().size(SpinnerSize::Sm).tone(SpinnerTone::Neutral), label("Refreshing")]
                .spacing(s.space_xs)
                .align_y(Alignment::Center)
        )
        .padding([0.0, s.space_s + s.space_xs])
        .height(s.control_md)
        .center_y(s.control_md)
        .class(Container::custom(|th: &ewe::Theme| {
            let tk = th.tokens();
            ewe::widget::container::Style {
                background: Some(ewe::theme::bg(tk.color.surface_raised)),
                border: ewe::theme::outline(tk.color.border_strong, tk.shape.border_1, tk.shape.primary),
                text_color: Some(ewe::theme::color(tk.color.text_primary)),
                ..Default::default()
            }
        })),
        container(row![spinner(), body("Connecting to home network…")].spacing(s.space_s).align_y(Alignment::Center))
            .padding(s.space_s + s.space_xs)
            .class(Container::ListRaised),
    ]
    .spacing(s.space_md)
    .align_y(Alignment::Center);
    card(column![sizes, tones, context].spacing(s.space_md))
}

fn bars<'a>() -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let w = 320;
    let left = column![
        progress(0.0).width(w),
        progress(35.0).width(w),
        progress(100.0).width(w),
        progress(62.0).label("Downloading linux-zen").value_text("62%").hint("84.2 MB of 136 MB · 12 s left").width(w),
        progress(100.0).tone(ProgressTone::Success).label("Update complete").value_text("100%").width(w),
        progress(48.0)
            .tone(ProgressTone::Danger)
            .label("Installation failed")
            .value_text("48%")
            .hint("Disk is full. Free up 2.1 GB and try again.")
            .width(w),
    ]
    .spacing(s.space_md);
    let panel = container(
        column![
            progress(41.0).tone(ProgressTone::Neutral).label("Disk · /").value_text("41%"),
            progress(78.0).tone(ProgressTone::Neutral).label("Memory").value_text("12.4 GB"),
        ]
        .spacing(s.space_s + s.space_xs),
    )
    .padding(s.space_s)
    .width(w)
    .class(Container::ListRaised);
    let right = column![
        cap("Large · 8px"),
        progress(72.0).large().label("Battery").value_text("72%").width(w),
        cap("Indeterminate"),
        indeterminate().label("Preparing…").width(w),
        cap("Neutral, in a panel"),
        panel,
    ]
    .spacing(s.space_s);
    card(row![left, right].spacing(s.space_lg))
}

fn rings<'a>() -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let sizes = row![
        stacked(progress_ring(62.0).size(RingSize::Xs).icon("download"), "24 · 2px"),
        stacked(progress_ring(62.0).size(RingSize::Sm), "32 · 3px"),
        stacked(progress_ring(62.0), "48 · 4px"),
        stacked(progress_ring(62.0).size(RingSize::Lg).caption("downloaded"), "96 · 6px"),
    ]
    .spacing(s.space_md)
    .align_y(Alignment::End);
    let tones = row![
        stacked(progress_ring(100.0).tone(Tone::Success).icon("check"), "Done"),
        stacked(progress_ring(12.0).tone(Tone::Danger), "Battery low"),
        stacked(progress_ring(38.0).tone(Tone::Warning), "Warning"),
        stacked(progress_ring(80.0).icon("battery-charging"), "Charging"),
        stacked(progress_ring(0.0).indeterminate(), "Indeterminate"),
    ]
    .spacing(s.space_md)
    .align_y(Alignment::End);
    card(row![sizes, tones].spacing(s.space_lg).align_y(Alignment::End))
}

fn meters<'a>() -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let thresholds = column![
        meter("CPU", 18.0).icon("cpu"),
        meter("Memory", 71.0).icon("memory-stick"),
        meter("Disk", 94.0).icon("hard-drive"),
        meter("Battery", 8.0).icon("battery-low").thresholds(Thresholds::low(20.0, 10.0)),
    ]
    .spacing(s.space_s + s.space_xs)
    .width(280);
    let breakdown = column![
        meter("Storage · 1 TB", 412.0)
            .icon("hard-drive")
            .max(1000.0)
            .value_text("412 GB used")
            .segment("Apps 220 GB", 220.0)
            .segment("Documents 120 GB", 120.0)
            .segment("Pictures 72 GB", 72.0)
            .free("Free 588 GB"),
        container(meter("Battery", 72.0).icon("battery").thresholds(Thresholds::low(20.0, 10.0)).segmented())
            .padding(s.space_s + s.space_xs)
            .class(Container::ListRaised),
    ]
    .spacing(s.space_md)
    .width(380);
    card(row![thresholds, breakdown].spacing(s.space_lg))
}

fn skeletons<'a>() -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let text = column![skeleton(SkeletonShape::Title).fraction(0.7), skeleton_lines(3)].width(320);
    let row_skel = || -> Element<'a, Message> {
        container(
            row![
                skeleton(SkeletonShape::Block).width(s.control_lg).height(s.control_lg),
                column![skeleton(SkeletonShape::Text).fraction(0.55), skeleton(SkeletonShape::Text).fraction(0.35)]
                    .width(Length::Fill),
                skeleton(SkeletonShape::Block).width(s.control_2xl).height(s.icon_lg),
            ]
            .spacing(s.space_s + s.space_xs)
            .align_y(Alignment::Center),
        )
        .padding([s.space_xs, s.space_s])
        .into()
    };
    let rows = container(list_in(Well::OnWindow, false, [row_skel(), row_skel(), row_skel()])).width(360);
    let tile = || -> Element<'a, Message> {
        container(
            column![
                skeleton(SkeletonShape::Block).height(80.0),
                skeleton(SkeletonShape::Title).fraction(0.7),
                skeleton(SkeletonShape::Text).fraction(0.45),
            ]
            .spacing(s.space_s),
        )
        .padding(s.space_s + s.space_xs)
        .width(168)
        .class(Container::Card)
        .into()
    };
    let person = row![
        skeleton(SkeletonShape::Circle).width(s.control_2xl),
        column![skeleton(SkeletonShape::Title).fraction(0.6), skeleton(SkeletonShape::Text).fraction(0.4)].width(Length::Fill),
    ]
    .spacing(s.space_s + s.space_xs)
    .align_y(Alignment::Center)
    .width(280);
    card(
        column![
            row![text, rows].spacing(s.space_lg),
            row![tile(), tile(), tile(), person].spacing(s.space_md).align_y(Alignment::Center),
        ]
        .spacing(s.space_md),
    )
}

fn steps<'a>(g: &'a Gallery) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let s = &t.size;
    let current = g.pick("installer-step").and_then(|v| v.parse::<usize>().ok()).unwrap_or(2);
    let names = ["Language", "Keyboard", "Disk", "Account", "Install"];
    let horizontal = step_indicator(names.iter().enumerate().map(|(i, n)| {
        let state = match i.cmp(&current) {
            std::cmp::Ordering::Less => StepState::Done,
            std::cmp::Ordering::Equal => StepState::Current,
            std::cmp::Ordering::Greater => StepState::Upcoming,
        };
        step(*n, state)
    }))
    .on_step(|i| Message::Pick("installer-step", i.to_string()));
    let vertical = step_indicator([
        step("Choose a disk", StepState::Done).description("Samsung 990 Pro · 1 TB"),
        step("Encryption", StepState::Current).description("Protect the disk with a password"),
        step("Create account", StepState::Upcoming).description("Name and password"),
        step("Install", StepState::Upcoming).description("About 6 minutes"),
    ])
    .vertical();
    let error = step_indicator([
        step("Download", StepState::Done),
        step("Verify", StepState::Error),
        step("Install", StepState::Upcoming),
    ]);
    card(
        column![
            cap("Horizontal · installer (click a done step)"),
            container(horizontal).width(680),
            row![
                column![cap("Vertical, with details"), vertical].spacing(s.space_s),
                column![cap("Error"), container(error).width(420)].spacing(s.space_s),
            ]
            .spacing(s.space_lg),
            row![
                button("Back").size(ControlSize::Sm).on_press_maybe(
                    (current > 0).then(|| Message::Pick("installer-step", (current - 1).to_string()))
                ),
                button("Next").primary().size(ControlSize::Sm).on_press_maybe(
                    (current < names.len() - 1).then(|| Message::Pick("installer-step", (current + 1).to_string()))
                ),
            ]
            .spacing(s.space_s),
        ]
        .spacing(s.space_md),
    )
}

pub fn view<'a>(g: &'a Gallery, _core: &'a Core) -> Element<'a, Message> {
    page()
        .title("Feedback")
        .description("Alerts, empty states, spinners, progress, meters, skeletons and steps")
        .push(section_header("Inline alert").overline())
        .push(card(alerts(g)))
        .push(section_header("Empty state").overline())
        .push(card(empties()))
        .push(section_header("Spinner").overline())
        .push(spinners())
        .push(section_header("Progress bar").overline())
        .push(bars())
        .push(section_header("Progress ring").overline())
        .push(rings())
        .push(section_header("Meter").overline())
        .push(meters())
        .push(section_header("Skeleton").overline())
        .push(skeletons())
        .push(section_header("Step indicator").overline())
        .push(steps(g))
        .max_width(960.0)
        .into()
}
