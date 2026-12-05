//! Keyboard focus and truncation, proven with `ewe::test`: the gallery's view
//! inside the runtime's focus scope, Ewe Dark pinned, driven with Tab, the
//! arrows, Enter, Space and Escape; the messages that come out say what was
//! activated.

use ewe::Element;
use ewe::app::Core;
use ewe::iced::Size;
use ewe::iced::event::Status;
use ewe::test::{self, Named, Ui};
use ewe::widget::{column, ellipsis};

use crate::{Gallery, Message, Page};

const SIZE: Size = Size::new(1100.0, 760.0);

fn core() -> Core {
    test::core_sized::<Gallery>(SIZE)
}

/// The gallery's view under test, Ewe Dark pinned before it is built.
fn ui<'a>(g: &'a Gallery, core: &'a Core) -> Ui<'a, Message> {
    test::dark().app(g, core)
}

/// Only the `Press` keys, in order.
fn presses(ui: Ui<'_, Message>) -> Vec<&'static str> {
    ui.messages().into_iter().filter_map(|m| if let Message::Press(k) = m { Some(k) } else { None }).collect()
}

#[test]
fn tab_focuses_the_first_control_and_enter_activates_it() {
    let (g, c) = (Gallery::demo(Page::Lists), core());
    let mut ui = ui(&g, &c);
    // The rail comes first in tree order: its first item is Foundations.
    assert_eq!(ui.tab(), Status::Captured);
    ui.press(Named::Enter);
    let messages = ui.messages();
    assert!(matches!(messages.as_slice(), [Message::Nav(Page::Foundations)]), "{messages:?}");
}

#[test]
fn arrows_move_inside_the_side_nav() {
    let (g, c) = (Gallery::demo(Page::Lists), core());
    let mut ui = ui(&g, &c);
    ui.tab();
    ui.press(Named::ArrowDown);
    ui.press(Named::ArrowDown);
    ui.press(Named::ArrowUp);
    // Up and Down cross the group heading: Foundations → Buttons → Inputs → Buttons
    ui.press(Named::Space);
    let messages = ui.messages();
    assert!(matches!(messages.as_slice(), [Message::Nav(Page::Buttons)]), "{messages:?}");
}

#[test]
fn arrows_wrap_and_home_end_jump() {
    let (g, c) = (Gallery::demo(Page::Lists), core());
    let mut ui = ui(&g, &c);
    ui.tab();
    ui.press(Named::ArrowUp); // from the first item to the last
    ui.press(Named::Enter);
    ui.press(Named::Home);
    ui.press(Named::Enter);
    let messages = ui.messages();
    // the rail's last page (whichever group was added last), then its first
    let last = *ewe::widget::nav_order(crate::pages::groups()).last().unwrap();
    assert!(
        matches!(messages.as_slice(), [Message::Nav(a), Message::Nav(Page::Foundations)] if *a == last),
        "{messages:?}"
    );
}

#[test]
fn shift_tab_wraps_to_the_last_control() {
    // Nothing is focused on the Lists page; Shift+Tab starts from the end:
    // the Open button inside the last row (rows come before their controls).
    let (g, c) = (Gallery::demo(Page::Lists), core());
    let mut ui = ui(&g, &c);
    ui.shift_tab();
    ui.press(Named::Enter);
    ui.shift_tab();
    ui.press(Named::Enter);
    assert_eq!(presses(ui), vec!["open", "tall"]);
}

#[test]
fn escape_clears_focus() {
    let (g, c) = (Gallery::demo(Page::Lists), core());
    let mut ui = ui(&g, &c);
    ui.tab();
    assert_eq!(ui.press(Named::Escape), Status::Captured);
    ui.press(Named::Enter);
    assert!(ui.messages().is_empty());
}

#[test]
fn autofocus_starts_with_focus() {
    let (g, c) = (Gallery::demo(Page::Focus), core());
    let mut ui = ui(&g, &c);
    ui.press(Named::Enter);
    assert_eq!(presses(ui), vec!["install"]);
}

#[test]
fn a_click_focuses_silently_and_space_activates_again() {
    let (g, c) = (Gallery::demo(Page::Focus), core());
    let mut ui = ui(&g, &c);
    ui.click_text("Cancel");
    ui.press(Named::Space);
    assert_eq!(presses(ui), vec!["cancel", "cancel"]);
}

#[test]
fn tab_walks_every_enabled_control_in_order() {
    let (g, c) = (Gallery::demo(Page::Focus), core());
    let mut ui = ui(&g, &c);
    // Tab + Enter on every stop: the rail, the scheme switcher, then the page.
    // The rail's items plus nineteen stops cover the whole page; the walk
    // wraps afterwards (the rail grows as pages are added).
    let stops = ewe::widget::nav_order(crate::pages::groups()).len() + 19;
    for _ in 0..stops {
        ui.tab();
        ui.press(Named::Enter);
    }
    let presses = presses(ui);
    assert!(!presses.contains(&"disabled"), "a disabled button is not a Tab stop: {presses:?}");
    // Install starts focused (autofocus), so the walk begins after it and
    // comes back to it after Done: the order wraps.
    let order = ["options", "cancel", "remove", "search", "play"];
    let found: Vec<&str> = presses.iter().copied().filter(|p| order.contains(p)).collect();
    assert_eq!(&found[..order.len()], &order, "buttons in tree order: {presses:?}");
    let wifi = presses.iter().position(|p| *p == "wifi").expect("rows are Tab stops");
    assert_eq!(presses[wifi + 1], "bluetooth", "Tab continues row by row: {presses:?}");
    let done = presses.iter().position(|p| *p == "done").expect("the last button");
    assert_eq!(presses[done + 1], "install", "Tab wraps to the first control: {presses:?}");
}

#[test]
fn text_input_takes_its_turn_in_the_tab_order() {
    let (g, c) = (Gallery::demo(Page::Focus), core());
    let mut ui = ui(&g, &c);
    // Tab until the search field has focus, then type: the field takes the keys.
    let mut typed = false;
    for _ in 0..30 {
        ui.tab();
        if ui.type_text("a") == Status::Captured {
            typed = true;
            break;
        }
    }
    assert!(typed, "Tab never reached the text field");
    let messages = ui.messages();
    assert!(messages.iter().any(|m| matches!(m, Message::Text("search", v) if v == "a")), "{messages:?}");
}

#[test]
fn ellipsis_fits_its_box_and_is_found_by_its_full_text() {
    let long = "A label far longer than the forty pixels it is given";
    let short = "Ok";
    let element: Element<'_, Message> = column![ellipsis(long).width(40.0), ellipsis(short)].spacing(4.0).into();
    let mut ui = test::simulator(element);
    let bounds = ui.raw().find(long).expect("full text is reported").bounds();
    assert!(bounds.width <= 40.0 + 0.5, "{bounds:?}");
    assert!(bounds.height > 0.0);
    let short_bounds = ui.raw().find(short).expect("short text").bounds();
    assert!(short_bounds.width < 40.0, "a short label stays as wide as its text: {short_bounds:?}");
}
