//! The shell parts (`ewe::widget::{bar, quick_tile, dock, workspace_chip,
//! desktop_widget}`), driven with `iced_test`: each is a Tab stop, Enter or
//! Space does what a click does, and a part with no callback is skipped.

use std::sync::Once;

use ewe::Element;
use ewe::iced::keyboard::Key;
use ewe::iced::keyboard::key::Named;
use ewe::iced::{Settings, Size};
use ewe::widget::{
    Indicator, bar_icon_module, column, desktop_widget, dock_item, quick_page_head, quick_settings_button, quick_tile,
    quick_tile_small, row, status_glyph, workspace_chip,
};
use iced_test::Simulator;

#[derive(Debug, Clone, PartialEq)]
enum Msg {
    Toggle(bool),
    Details,
    Press(&'static str),
    Pin(bool),
}

static BACKEND: Once = Once::new();

fn settings() -> Settings {
    BACKEND.call_once(|| {
        if std::env::var_os("ICED_TEST_BACKEND").is_none() {
            // SAFETY: set once, before any renderer is created; tests block on this Once.
            unsafe { std::env::set_var("ICED_TEST_BACKEND", "tiny-skia") };
        }
    });
    Settings {
        fonts: ewe::font::FILES.iter().map(|f| std::borrow::Cow::Borrowed(*f)).collect(),
        default_font: ewe::font::SANS,
        ..Settings::default()
    }
}

fn sim<'a>(e: impl Into<Element<'a, Msg>>) -> Simulator<'a, Msg, ewe::Theme, ewe::Renderer> {
    Simulator::with_size(settings(), Size::new(800.0, 400.0), ewe::focus::scope(e.into()))
}

fn messages(sim: Simulator<'_, Msg, ewe::Theme, ewe::Renderer>) -> Vec<Msg> {
    sim.into_messages().collect()
}

#[test]
fn a_tile_toggles_with_enter_and_its_details_button_is_the_next_stop() {
    let tile = quick_tile("wifi", "Wi-Fi").status("home-5G").on(true).on_toggle(Msg::Toggle).on_details(Msg::Details);
    let mut s = sim(tile);
    s.tap_key(Key::Named(Named::Tab));
    s.tap_key(Key::Named(Named::Enter));
    s.tap_key(Key::Named(Named::Tab));
    s.tap_key(Key::Named(Named::Enter));
    // on → asks for off; then the chevron
    assert_eq!(messages(s), [Msg::Toggle(false), Msg::Details]);
}

#[test]
fn a_disabled_tile_is_skipped() {
    let tiles = row![
        quick_tile("bell-off", "Do not disturb").status("No adapter").disabled(true).on_toggle(Msg::Toggle),
        quick_tile_small("calendar", "Calendar").on_press(Msg::Press("calendar")),
    ];
    let mut s = sim(tiles);
    s.tap_key(Key::Named(Named::Tab));
    s.tap_key(Key::Named(Named::Space));
    assert_eq!(messages(s), [Msg::Press("calendar")]);
}

#[test]
fn bar_parts_are_tab_stops_in_order() {
    let bar = row![
        workspace_chip(3).on_press(Msg::Press("overview")),
        bar_icon_module("download", "Updates, 12 available").on_press(Msg::Press("updates")),
        quick_settings_button([status_glyph(Indicator::Notifications { unread: 2 })], "Thu 17 Sep  16:18")
            .on_press(Msg::Press("quick-settings")),
    ];
    let mut s = sim(bar);
    for _ in 0..3 {
        s.tap_key(Key::Named(Named::Tab));
        s.tap_key(Key::Named(Named::Enter));
    }
    assert_eq!(messages(s), [Msg::Press("overview"), Msg::Press("updates"), Msg::Press("quick-settings")]);
}

#[test]
fn the_clock_is_inside_the_quick_settings_button() {
    // the date and the time, two fields (`Bar.qml`: `space-s` apart)
    let mut s = sim(quick_settings_button([], "Thu 17 Sep  16:18").on_press(Msg::Press("quick-settings")));
    assert!(s.find("Thu 17 Sep").is_ok() && s.find("16:18").is_ok());
    let _ = s.click("16:18");
    assert_eq!(messages(s), [Msg::Press("quick-settings")]);
}

#[test]
fn a_page_head_goes_back_and_flips_its_switch() {
    let head =
        quick_page_head("Wi-Fi").status("Connected").switch(true).on_toggle(Msg::Toggle).on_back(Msg::Press("back"));
    let mut s = sim(head);
    s.tap_key(Key::Named(Named::Tab));
    s.tap_key(Key::Named(Named::Enter));
    s.tap_key(Key::Named(Named::Tab));
    s.tap_key(Key::Named(Named::Space));
    assert_eq!(messages(s), [Msg::Press("back"), Msg::Toggle(false)]);
}

#[test]
fn a_dock_launcher_and_a_widget_chip_answer_the_keyboard() {
    let parts = column![
        dock_item("store", "Komble").on_press(Msg::Press("komble")),
        desktop_widget(ewe::typography::body("16:18"), "Clock").arranging(true).on_pin(Msg::Pin),
    ];
    let mut s = sim(parts);
    s.tap_key(Key::Named(Named::Tab));
    s.tap_key(Key::Named(Named::Enter));
    // the name chip is not a control: the next stop is "Pinned"
    s.tap_key(Key::Named(Named::Tab));
    s.tap_key(Key::Named(Named::Enter));
    assert_eq!(messages(s), [Msg::Press("komble"), Msg::Pin(true)]);
}
