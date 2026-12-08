//! Shell: what the desktop shell and its plugins draw (RFC-016 §4.3) — the
//! bar (strip, modules, divider, tray, workspace chip, the Quick settings
//! button with its status glyphs and the clock), Quick settings tiles and a
//! page head, notifications, a toast, the OSD, the dock, a desktop widget's
//! frame and the launcher. On a real desktop they sit on layer-shell surfaces
//! (`ewe::shell`); here they are drawn in a window, as the cards show them.

use ewe::app::Core;
use ewe::prelude::*;
use ewe::theme::{Container, Text as TextClass};
use ewe::widget::{
    BarSize, ControlSize, DockSize, Indicator, OsdKind, PowerProfile, SoundOutput, SyncState, Urgency, app_icon,
    bar_icon_module, bar_module, bar_separator, bar_strip, column, container, desktop_widget, dock, dock_app,
    dock_item, dock_separator, dock_window, launcher, launcher_footer, launcher_result, launcher_search, notification,
    osd, page, quick_page_head, quick_settings_button, quick_tile, quick_tile_small, quick_tiles, row, search_field,
    section_header, status_glyph, toast, tray, tray_item, workspace_chip,
};

use crate::{Gallery, Message};

/// The gallery's clock: the design system's views are dated 17 September.
const CLOCK: &str = "Thu 17 Sep  16:18";

fn card<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    container(content).padding(t.size.space_md).width(Length::Fill).class(Container::Card).into()
}

fn cap<'a>(text: impl Into<String>) -> Element<'a, Message> {
    caption(text.into()).class(TextClass::Muted).into()
}

fn indicators(g: &Gallery) -> Vec<Indicator> {
    vec![
        Indicator::Notifications { unread: 4 },
        Indicator::Wifi { network: Some("home-5G".into()) },
        Indicator::Sound { output: SoundOutput::Headphones, level: 64, muted: g.toggle("qs-muted") },
        Indicator::MicInUse { app: Some("Firefox".into()) },
        Indicator::Bluetooth { device: Some("Buds".into()) },
        Indicator::Battery { percent: 72, charging: true },
    ]
}

/// One bar: chip and app on the left; tray, modules and the Quick settings
/// button on the right.
fn one_bar<'a>(g: &'a Gallery, size: BarSize, bottom: bool, open: bool) -> Element<'a, Message> {
    let s = ewe::theme::tokens().size;
    let start = row![
        workspace_chip(3)
            .size(size)
            .overview_open(g.toggle("overview"))
            .on_press(Message::Toggle("overview", !g.toggle("overview"))),
        bar_module(
            row![icon("terminal").size(size.glyph()).class(TextClass::Accent), label("kitty").class(TextClass::Accent)]
                .spacing(s.space_s)
                .align_y(Alignment::Center)
        )
        .size(size)
        .label("kitty"),
    ]
    .spacing(s.space_s)
    .align_y(Alignment::Center);
    let end = row![
        tray([
            tray_item("message-circle", "Slack")
                .size(size)
                .on_press(Message::Press("tray-slack"))
                .on_menu(Message::Press("tray-menu"))
                .into(),
            tray_item("key-round", "1Password").size(size).on_press(Message::Press("tray-1p")).into(),
        ]),
        bar_separator().size(size),
        bar_icon_module("download", "Updates, 12 available").size(size).on_press(Message::Press("updates")),
        bar_module(label("US")).size(size).label("Keyboard layout, English (US)").on_press(Message::Press("layout")),
        quick_settings_button(indicators(g).into_iter().map(status_glyph), CLOCK)
            .size(size)
            .open(open)
            .on_press(Message::Toggle("qs-open", !g.toggle("qs-open"))),
    ]
    .spacing(s.space_xs)
    .align_y(Alignment::Center);
    bar_strip(start, end).size(size).bottom(bottom).into()
}

fn bars<'a>(g: &'a Gallery) -> Element<'a, Message> {
    let s = ewe::theme::tokens().size;
    column![
        one_bar(g, BarSize::Normal, false, g.toggle("qs-open")),
        cap("Normal (40px): the chip, the focused app, the tray, a divider, updates, the layout, Quick settings with the clock"),
        one_bar(g, BarSize::Small, false, true),
        cap("Small (36px), Quick settings open"),
        one_bar(g, BarSize::Large, true, false),
        cap("Large (48px), merged at the bottom: the line on top"),
    ]
    .spacing(s.space_s)
    .into()
}

fn glyphs<'a>() -> Element<'a, Message> {
    let s = ewe::theme::tokens().size;
    let all = [
        Indicator::NetworkBusy,
        Indicator::Sync(SyncState::Syncing),
        Indicator::Sync(SyncState::Problem),
        Indicator::Sync(SyncState::Offline),
        Indicator::Notifications { unread: 12 },
        Indicator::Calendar,
        Indicator::Wired,
        Indicator::Sound { output: SoundOutput::Speakers, level: 30, muted: false },
        Indicator::Sound { output: SoundOutput::Headset, level: 80, muted: false },
        Indicator::Sound { output: SoundOutput::Speakers, level: 30, muted: true },
        Indicator::MicInUse { app: Some("Firefox".into()) },
        Indicator::Bluetooth { device: None },
        Indicator::PowerProfile(PowerProfile::Saver),
        Indicator::PowerProfile(PowerProfile::Performance),
        Indicator::Battery { percent: 18, charging: false },
        Indicator::Battery { percent: 8, charging: false },
    ];
    let cells: Vec<Element<'a, Message>> = all
        .into_iter()
        .map(|i| {
            let words = i.words();
            column![container(status_glyph(i)).height(s.control_lg).center_y(s.control_lg), cap(words)]
                .spacing(s.space_xxs)
                .width(Length::Fill)
                .into()
        })
        .collect();
    let mut grid = column![].spacing(s.space_s);
    let mut it = cells.into_iter().peekable();
    while it.peek().is_some() {
        grid = grid.push(row(it.by_ref().take(4)).spacing(s.space_s));
    }
    card(grid)
}

fn quick_settings<'a>(g: &'a Gallery) -> Element<'a, Message> {
    let s = ewe::theme::tokens().size;
    let tiles = quick_tiles(vec![
        quick_tile("wifi", "Wi-Fi")
            .status(if g.toggle("qs-wifi") { "home-5G" } else { "Off" })
            .on(g.toggle("qs-wifi"))
            .details_open(g.toggle("qs-wifi-page"))
            .on_toggle(|on| Message::Toggle("qs-wifi", on))
            .on_details(Message::Toggle("qs-wifi-page", true)),
        quick_tile("bluetooth", "Bluetooth")
            .status("Off")
            .on(g.toggle("qs-bt"))
            .on_toggle(|on| Message::Toggle("qs-bt", on))
            .on_details(Message::Press("bt-page")),
        quick_tile("moon", "Night light").status("Until 07:00").busy(true).on_toggle(|on| Message::Toggle("night", on)),
        quick_tile("bell-off", "Do not disturb").status("No adapter").disabled(true),
        quick_tile("share-2", "Sharing")
            .status("2 people connected")
            .on(true)
            .span(true)
            .on_toggle(|on| Message::Toggle("share", on)),
    ]);
    let small = row![
        quick_tile_small("calendar", "Calendar").on_press(Message::Press("cal")),
        quick_tile_small("smartphone", "Mobile").on(true).on_press(Message::Press("mobile")),
        quick_tile_small("shield", "VPN").on_press(Message::Press("vpn")),
    ]
    .spacing(s.space_s);
    let head = quick_page_head("Wi-Fi")
        .status("Connected to home-5G")
        .switch(g.toggle("qs-wifi"))
        .on_toggle(|on| Message::Toggle("qs-wifi", on))
        .on_back(Message::Toggle("qs-wifi-page", false));
    let panel = column![tiles, small, ewe::widget::divider(), head].spacing(s.space_s + s.space_xs);
    container(panel).padding(s.space_s + s.space_xs).width(s.panel_sm).class(Container::Popover).into()
}

fn notifications<'a>(g: &'a Gallery) -> Element<'a, Message> {
    let s = ewe::theme::tokens().size;
    column![
        notification("Komble", "12 updates are ready")
            .app_icon(icon("store").size(IconSize::Xs))
            .time("now")
            .body("136 MB to download. Your apps keep running while they install.")
            .action("Update", Message::Press("update"))
            .action("Later", Message::Press("later"))
            .on_close(Message::Press("close"))
            .on_press(Message::Press("open")),
        notification("Power", "Battery low")
            .app_icon(icon("battery-warning").size(IconSize::Xs))
            .time("2 min")
            .body("8% left. Plug in your computer.")
            .urgency(Urgency::Critical),
        notification("ewe Web", "Downloading ubuntu.iso")
            .app_icon(icon("download").size(IconSize::Xs))
            .time("now")
            .progress(g.slide("download", 0.62)),
        notification("Messages", "Nino")
            .app_icon(icon("message-circle").size(IconSize::Xs))
            .time("now")
            .phone("Pixel 9")
            .body("Are we still on for 7?")
            .reply(g.text("reply"), |t| Message::Text("reply", t), Message::Press("send")),
        notification("Slack", "#design: 3 new messages")
            .app_icon(icon("message-square").size(IconSize::Xs))
            .time("5 min")
            .group(2),
    ]
    .spacing(s.space_s)
    .into()
}

fn toasts<'a>() -> Element<'a, Message> {
    let s = ewe::theme::tokens().size;
    column![
        toast::<Message>("Moved **report.pdf** to Trash").icon("trash-2").action("Undo", Message::Press("undo")),
        toast::<Message>("Copied to clipboard").success(),
    ]
    .spacing(s.space_s)
    .into()
}

fn osds<'a>(g: &'a Gallery) -> Element<'a, Message> {
    let s = ewe::theme::tokens().size;
    column![
        osd(OsdKind::Volume, g.slide("osd-volume", 64.0)).on_change(|v| Message::Slide("osd-volume", v)),
        osd(OsdKind::Volume, 64.0).muted(true),
        osd(OsdKind::Volume, 40.0),
        osd(OsdKind::Brightness, 30.0).on_change(|v| Message::Slide("osd-bright", v)),
        osd(OsdKind::Layout, 0.0).label("Georgian").code("KA"),
        osd(OsdKind::CapsLock, 0.0).label("Caps Lock on"),
    ]
    .spacing(s.space_s)
    .into()
}

/// The launcher's panel (`Launcher` card, the shell's): the xl bare search
/// field, results — the selected one with its Enter key —, the key hints.
fn launchers<'a>(g: &'a Gallery) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let field = search_field("Search apps, settings and files", g.text("launcher"))
        .size(ControlSize::Xl)
        .bare(true)
        .shortcut_always(["Esc"])
        .on_input(|v| Message::Text("launcher", v));
    let line = container(ewe::widget::space().width(Length::Fill).height(t.shape.border_1))
        .class(Container::fill(t.color.border_subtle));
    let results = column![
        launcher_result(app_icon("org.example.Terminal"), "kitty", "Terminal emulator")
            .selected(true)
            .on_press(Message::Press("kitty")),
        launcher_result(app_icon("org.example.Folder"), "reports", "~/Documents").on_press(Message::Press("folder")),
    ]
    .padding(Padding::from([t.size.space_xs, 0.0]));
    launcher(column![
        launcher_search(field),
        line,
        results,
        launcher_footer([(vec!["↑", "↓"], "Move"), (vec!["Enter"], "Open"), (vec!["Esc"], "Close")]),
    ])
}

fn docks<'a>(g: &'a Gallery) -> Element<'a, Message> {
    let s = ewe::theme::tokens().size;
    let normal = dock([
        dock_item("layout-grid", "Apps").on_press(Message::Press("apps")).into(),
        dock_item("layers-2", "Overview").open(g.toggle("overview")).on_press(Message::Press("overview")).into(),
        dock_item("store", "Komble").on_press(Message::Press("komble")).into(),
        dock_item("folder", "Places").open(true).on_press(Message::Press("places")).into(),
        dock_separator(DockSize::Normal),
        dock_app("org.example.NotInstalled", "ewe Files").on_press(Message::Press("files")).into(),
        dock_window("org.example.Terminal", "kitty: ~/Projects").focused(true).on_press(Message::Press("w1")).into(),
        dock_window("org.example.Browser", "ewe Web: Design system").on_press(Message::Press("w2")).into(),
    ]);
    let small = dock([
        dock_item("layout-grid", "Apps").size(DockSize::Small).on_press(Message::Press("apps")).into(),
        dock_item("store", "Komble").size(DockSize::Small).on_press(Message::Press("komble")).into(),
        dock_separator(DockSize::Small),
        dock_window("org.example.Terminal", "kitty")
            .size(DockSize::Small)
            .focused(true)
            .on_press(Message::Press("w1"))
            .into(),
    ]);
    column![
        normal,
        cap("Normal (48px items): launchers, a panel open, a pinned app, window tiles (focused)"),
        small,
        cap("Small (40px)")
    ]
    .spacing(s.space_s)
    .into()
}

fn widgets<'a>(g: &'a Gallery) -> Element<'a, Message> {
    let s = ewe::theme::tokens().size;
    let clock = || {
        column![
            ewe::typography::styled(ewe::typography::Type::DisplayLg, "16:18"),
            caption("Thursday, 17 September").class(TextClass::Secondary),
        ]
        .spacing(s.space_xxs)
    };
    row![
        desktop_widget(clock(), "Clock")
            .pinned(g.toggle("w-pinned"))
            .on_pin(|on| Message::Toggle("w-pinned", on))
            .on_lock(|on| Message::Toggle("w-locked", on)),
        desktop_widget(clock(), "Clock")
            .arranging(true)
            .pinned(true)
            .on_pin(|on| Message::Toggle("w-pinned", on))
            .on_lock(|on| Message::Toggle("w-locked", on))
            .on_hide(Message::Press("w-hide")),
    ]
    .spacing(s.space_lg)
    .align_y(Alignment::End)
    .into()
}

pub fn view<'a>(g: &'a Gallery, _core: &'a Core) -> Element<'a, Message> {
    let s = ewe::theme::tokens().size;
    let left = column![
        section_header("Quick settings").overline(),
        quick_settings(g),
        section_header("Notifications").overline(),
        notifications(g),
    ]
    .spacing(s.space_s)
    .width(s.panel_sm + s.space_md);
    let right = column![
        section_header("Status glyphs").overline(),
        glyphs(),
        section_header("Toast").overline(),
        toasts(),
        section_header("On-screen display").overline(),
        osds(g),
        section_header("Dock").overline(),
        docks(g),
        section_header("Desktop widget").overline(),
        widgets(g),
    ]
    .spacing(s.space_s)
    .width(Length::Fill);
    page()
        .title("Shell")
        .description("The bar, Quick settings, notifications, the OSD, the dock and desktop widgets")
        .push(section_header("Bar").overline())
        .push(bars(g))
        .push(row![left, right].spacing(s.space_lg))
        .push(section_header("Launcher").overline())
        .push(launchers(g))
        .max_width(1040.0)
        .into()
}
