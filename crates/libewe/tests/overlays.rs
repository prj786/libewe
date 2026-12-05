//! Overlays under `iced_test::Simulator`: menus open, choose, close; keyboard
//! focus moves through them; modals block what is under them; popovers close on
//! Escape and outside clicks; pickers report what was picked.

use std::borrow::Cow;
use std::sync::Once;

use ewe::iced::{Event, Point, Settings, Size, keyboard, mouse};
use ewe::widget::{button, column, menu, menu_button, menu_item, context_menu, container, text, Menu};
use ewe::{Element, Renderer, Theme};
use iced_test::Simulator;

#[derive(Debug, Clone, PartialEq)]
enum Msg {
    Open,
    Copy,
    Compress,
    Trash,
    Editor,
    Behind,
}

fn sim<'a>(el: impl Into<Element<'a, Msg>>) -> Simulator<'a, Msg, Theme, Renderer> {
    static BACKEND: Once = Once::new();
    // SAFETY: set once, before any simulator (and so any renderer) exists.
    BACKEND.call_once(|| unsafe { std::env::set_var("ICED_TEST_BACKEND", "tiny-skia") });
    let settings = Settings {
        fonts: ewe::font::FILES.iter().map(|f| Cow::Borrowed(*f)).collect(),
        default_font: ewe::font::SANS,
        ..Settings::default()
    };
    // what the runtime wraps every view in: Tab, Shift+Tab, Escape
    Simulator::with_size(settings, Size::new(800.0, 600.0), ewe::focus::scope(el.into()))
}

fn file_menu() -> Menu<'static, Msg> {
    menu()
        .item(menu_item("Open").icon("folder-open").shortcut(["Enter"]).on_select(Msg::Open))
        .item(menu_item("Open with").icon("app-window").submenu(
            menu().item(menu_item("Text editor").on_select(Msg::Editor)),
        ))
        .item(menu_item("Copy path").icon("copy").shortcut(["Ctrl", "C"]).on_select(Msg::Copy))
        .divider()
        .item(menu_item("Compress").icon("archive").disabled(true).on_select(Msg::Compress))
        .divider()
        .item(menu_item("Move to trash").icon("trash-2").danger().on_select(Msg::Trash))
}

fn key(sim: &mut Simulator<'_, Msg, Theme, Renderer>, named: keyboard::key::Named) {
    let _ = sim.tap_key(keyboard::Key::Named(named));
}

fn dropdown() -> Element<'static, Msg> {
    column![
        menu_button(button("Options").trailing_icon("chevron-down"), file_menu()),
        button("Behind").on_press(Msg::Behind),
    ]
    .spacing(200)
    .into()
}

#[test]
fn a_menu_button_opens_chooses_and_closes() {
    let mut s = sim(dropdown());
    assert!(s.find("Copy path").is_err(), "closed at first");
    s.click("Options").expect("the trigger");
    assert!(s.find("Copy path").is_ok(), "open after a click");
    s.click("Copy path").expect("an item");
    assert!(s.find("Copy path").is_err(), "choosing closes the menu");
    assert_eq!(s.into_messages().collect::<Vec<_>>(), vec![Msg::Copy]);
}

#[test]
fn escape_and_outside_clicks_close_a_menu() {
    let mut s = sim(dropdown());
    s.click("Options").unwrap();
    key(&mut s, keyboard::key::Named::Escape);
    assert!(s.find("Open").is_err(), "Escape closes");

    s.click("Options").unwrap();
    s.point_at(Point::new(700.0, 500.0));
    let _ = s.simulate(iced_test::simulator::click());
    assert!(s.find("Open").is_err(), "a click outside closes");
    // the outside click is spent closing: nothing underneath ran
    assert!(s.into_messages().next().is_none());
}

#[test]
fn a_disabled_item_does_nothing() {
    let mut s = sim(dropdown());
    s.click("Options").unwrap();
    s.click("Compress").unwrap();
    assert!(s.find("Compress").is_ok(), "still open");
    assert!(s.into_messages().next().is_none());
}

#[test]
fn the_keyboard_walks_a_menu() {
    use keyboard::key::Named::*;
    let mut s = sim(dropdown());
    // Tab to the trigger, Enter opens with the first item focused
    key(&mut s, Tab);
    key(&mut s, Enter);
    assert!(s.find("Copy path").is_ok(), "Enter on the trigger opens");
    // Open → Open with → Copy path
    key(&mut s, ArrowDown);
    key(&mut s, ArrowDown);
    key(&mut s, Enter);
    assert!(s.find("Copy path").is_err(), "Enter chooses and closes");
    assert_eq!(s.into_messages().collect::<Vec<_>>(), vec![Msg::Copy]);
}

#[test]
fn submenus_open_with_right_and_close_with_left() {
    use keyboard::key::Named::*;
    let mut s = sim(dropdown());
    s.click("Options").unwrap();
    key(&mut s, ArrowDown); // nothing focused: Down enters at "Open"
    key(&mut s, ArrowDown); // "Open with"
    key(&mut s, ArrowRight);
    assert!(s.find("Text editor").is_ok(), "Right opens the submenu");
    key(&mut s, ArrowLeft);
    assert!(s.find("Text editor").is_err(), "Left closes it");
    assert!(s.find("Open with").is_ok(), "the menu stays");
    key(&mut s, ArrowRight);
    key(&mut s, Enter);
    assert_eq!(s.into_messages().collect::<Vec<_>>(), vec![Msg::Editor]);
}

#[test]
fn a_click_opens_a_submenu() {
    let mut s = sim(dropdown());
    s.click("Options").unwrap();
    s.click("Open with").unwrap();
    s.click("Text editor").expect("the submenu item");
    assert!(s.find("Open with").is_err(), "choosing in a submenu closes everything");
    assert_eq!(s.into_messages().collect::<Vec<_>>(), vec![Msg::Editor]);
}

#[test]
fn a_right_click_opens_a_context_menu_at_the_pointer() {
    let area = container(text("Right-click here")).width(400).height(300);
    let mut s = sim(context_menu(area, file_menu()));
    s.point_at(Point::new(120.0, 80.0));
    let _ = s.simulate([
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)),
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Right)),
    ]);
    let open = s.find("Open").expect("the menu opened");
    let b = open.bounds();
    assert!(b.y >= 80.0 && b.y < 120.0 && b.x >= 120.0, "opens at the pointer, got {b:?}");
    s.click("Move to trash").unwrap();
    assert_eq!(s.into_messages().collect::<Vec<_>>(), vec![Msg::Trash]);
}
