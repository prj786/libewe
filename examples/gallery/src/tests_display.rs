//! The display components from the keyboard and the pointer, proven with
//! `iced_test`: each view sits in a `focus::scope` (what the runtime adds) and
//! the messages that come out say what was activated.

use ewe::Element;
use ewe::iced::keyboard::Key;
use ewe::iced::keyboard::key::Named;
use ewe::iced::{Settings, Size};
use ewe::widget::{
    accordion, accordion_item, card, column, link, tab, table, table_column, table_row, tabs, tag, text,
};
use iced_test::Simulator;

#[derive(Debug, Clone, PartialEq)]
enum M {
    View(&'static str),
    Toggle(usize, bool),
    Sort(String),
    Row(usize),
    Press(&'static str),
    Remove,
}

fn settings() -> Settings {
    if std::env::var_os("ICED_TEST_BACKEND").is_none() {
        // SAFETY: tests that need a renderer set the same value; no reader races it.
        unsafe { std::env::set_var("ICED_TEST_BACKEND", "tiny-skia") };
    }
    Settings {
        fonts: ewe::font::FILES.iter().map(|f| std::borrow::Cow::Borrowed(*f)).collect(),
        default_font: ewe::font::SANS,
        ..Settings::default()
    }
}

fn sim<'a>(view: impl Into<Element<'a, M>>) -> Simulator<'a, M, ewe::Theme, ewe::Renderer> {
    Simulator::with_size(settings(), Size::new(800.0, 600.0), ewe::focus::scope(view))
}

fn messages(s: Simulator<'_, M, ewe::Theme, ewe::Renderer>) -> Vec<M> {
    s.into_messages().collect()
}

#[test]
fn arrows_move_between_tabs_and_selection_follows() {
    let view = tabs("discover")
        .on_change(M::View)
        .push(tab("discover", "Discover").icon("compass"))
        .push(tab("installed", "Installed").disabled(true))
        .push(tab("updates", "Updates").count(12));
    let mut s = sim(view);
    s.tap_key(Key::Named(Named::Tab));
    s.tap_key(Key::Named(Named::ArrowRight));
    s.tap_key(Key::Named(Named::ArrowRight));
    // the disabled tab is skipped; Right wraps back to the first
    assert_eq!(messages(s), vec![M::View("updates"), M::View("discover")]);
}

#[test]
fn accordion_triggers_toggle_with_enter_and_space() {
    let view = accordion([
        accordion_item("Advanced display options", text("…")).icon("sliders-horizontal").open(true),
        accordion_item("Troubleshooting", text("…")),
    ])
    .on_toggle(M::Toggle);
    let mut s = sim(view);
    s.tap_key(Key::Named(Named::Tab));
    s.tap_key(Key::Named(Named::Enter));
    s.tap_key(Key::Named(Named::Tab));
    s.tap_key(Key::Named(Named::Space));
    // the open one asks to close, the closed one to open
    assert_eq!(messages(s), vec![M::Toggle(0, false), M::Toggle(1, true)]);
}

#[test]
fn sortable_headers_and_rows_are_tab_stops() {
    let view = table(
        vec![table_column("name", "Name").sortable(), table_column("size", "Size").numeric()],
        [table_row(["Firefox".into(), "238 MB".into()]).on_press(M::Row(0))],
    )
    .sort("name", ewe::widget::Sort::Ascending)
    .on_sort(M::Sort);
    let mut s = sim(view);
    s.tap_key(Key::Named(Named::Tab));
    s.tap_key(Key::Named(Named::Enter));
    // "Size" is not sortable: the next stop is the row
    s.tap_key(Key::Named(Named::Tab));
    s.tap_key(Key::Named(Named::Enter));
    assert_eq!(messages(s), vec![M::Sort("name".into()), M::Row(0)]);
}

#[test]
fn a_removable_tag_has_two_stops() {
    let view = tag("linux-zen").on_press(M::Press("tag")).on_remove(M::Remove);
    let mut s = sim(view);
    s.tap_key(Key::Named(Named::Tab));
    s.tap_key(Key::Named(Named::Enter));
    s.tap_key(Key::Named(Named::Tab));
    s.tap_key(Key::Named(Named::Enter));
    assert_eq!(messages(s), vec![M::Press("tag"), M::Remove]);
}

#[test]
fn links_and_cards_answer_the_keyboard_and_the_pointer() {
    let view = column![
        link("Learn more").next().on_press(M::Press("link")),
        card().title("Display").description("2 monitors").on_press(M::Press("card")),
    ];
    let mut s = sim(view);
    s.tap_key(Key::Named(Named::Tab));
    s.tap_key(Key::Named(Named::Space));
    s.tap_key(Key::Named(Named::Tab));
    s.tap_key(Key::Named(Named::Enter));
    let _ = s.click("2 monitors");
    assert_eq!(messages(s), vec![M::Press("link"), M::Press("card"), M::Press("card")]);
}
