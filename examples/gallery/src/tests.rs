//! Keyboard focus and truncation, proven with `iced_test`: the gallery's view
//! inside a `focus::scope` (what the runtime adds), driven with Tab, the
//! arrows, Enter, Space and Escape; the messages that come out say what was
//! activated.

use std::sync::Once;

use ewe::Element;
use ewe::app::Core;
use ewe::iced::keyboard::key::Named;
use ewe::iced::keyboard::{self, Key, Modifiers};
use ewe::iced::{Event, Settings, Size};
use ewe::widget::{column, ellipsis};
use iced_test::Simulator;

use crate::{Gallery, Message, Page};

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

const SIZE: Size = Size::new(1100.0, 760.0);

fn core() -> Core {
    Core::headless("ewe-gallery", "ewe Gallery", "test", SIZE)
}

fn sim<'a>(g: &'a Gallery, core: &'a Core) -> Simulator<'a, Message, ewe::Theme, ewe::Renderer> {
    Simulator::with_size(settings(), SIZE, ewe::focus::scope(g.view(core)))
}

fn press(key: Key, modifiers: Modifiers) -> Event {
    Event::Keyboard(keyboard::Event::KeyPressed {
        key: key.clone(),
        modified_key: key,
        physical_key: keyboard::key::Physical::Unidentified(keyboard::key::NativeCode::Unidentified),
        location: keyboard::Location::Standard,
        modifiers,
        text: None,
        repeat: false,
    })
}

/// The simulator's messages, as a list.
trait Take {
    fn take_messages(self) -> Vec<Message>;
    /// Only the `Press` keys, in order.
    fn presses(self) -> Vec<&'static str>;
}
impl Take for Simulator<'_, Message, ewe::Theme, ewe::Renderer> {
    fn take_messages(self) -> Vec<Message> {
        self.into_messages().collect()
    }
    fn presses(self) -> Vec<&'static str> {
        self.into_messages().filter_map(|m| if let Message::Press(k) = m { Some(k) } else { None }).collect()
    }
}

#[test]
fn tab_focuses_the_first_control_and_enter_activates_it() {
    let (g, c) = (Gallery::demo(Page::Lists), core());
    let mut sim = sim(&g, &c);
    // The rail comes first in tree order: its first item is Foundations.
    assert_eq!(sim.tap_key(Key::Named(Named::Tab)), ewe::iced::event::Status::Captured);
    sim.tap_key(Key::Named(Named::Enter));
    let messages = sim.take_messages();
    assert!(matches!(messages.as_slice(), [Message::Nav(Page::Foundations)]), "{messages:?}");
}

#[test]
fn arrows_move_inside_the_side_nav() {
    let (g, c) = (Gallery::demo(Page::Lists), core());
    let mut sim = sim(&g, &c);
    sim.tap_key(Key::Named(Named::Tab));
    sim.tap_key(Key::Named(Named::ArrowDown));
    sim.tap_key(Key::Named(Named::ArrowDown));
    sim.tap_key(Key::Named(Named::ArrowUp));
    // Up and Down cross the group heading: Foundations → Buttons → Inputs → Buttons
    sim.tap_key(Key::Named(Named::Space));
    let messages = sim.take_messages();
    assert!(matches!(messages.as_slice(), [Message::Nav(Page::Buttons)]), "{messages:?}");
}

#[test]
fn arrows_wrap_and_home_end_jump() {
    let (g, c) = (Gallery::demo(Page::Lists), core());
    let mut sim = sim(&g, &c);
    sim.tap_key(Key::Named(Named::Tab));
    sim.tap_key(Key::Named(Named::ArrowUp)); // from the first item to the last
    sim.tap_key(Key::Named(Named::Enter));
    sim.tap_key(Key::Named(Named::Home));
    sim.tap_key(Key::Named(Named::Enter));
    let messages = sim.take_messages();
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
    let mut sim = sim(&g, &c);
    let _ = sim.simulate([press(Key::Named(Named::Tab), Modifiers::SHIFT)]);
    sim.tap_key(Key::Named(Named::Enter));
    let _ = sim.simulate([press(Key::Named(Named::Tab), Modifiers::SHIFT)]);
    sim.tap_key(Key::Named(Named::Enter));
    assert_eq!(sim.presses(), vec!["open", "tall"]);
}

#[test]
fn escape_clears_focus() {
    let (g, c) = (Gallery::demo(Page::Lists), core());
    let mut sim = sim(&g, &c);
    sim.tap_key(Key::Named(Named::Tab));
    assert_eq!(sim.tap_key(Key::Named(Named::Escape)), ewe::iced::event::Status::Captured);
    sim.tap_key(Key::Named(Named::Enter));
    assert!(sim.take_messages().is_empty());
}

#[test]
fn autofocus_starts_with_focus() {
    let (g, c) = (Gallery::demo(Page::Focus), core());
    let mut sim = sim(&g, &c);
    sim.tap_key(Key::Named(Named::Enter));
    assert_eq!(sim.presses(), vec!["install"]);
}

#[test]
fn a_click_focuses_silently_and_space_activates_again() {
    let (g, c) = (Gallery::demo(Page::Focus), core());
    let mut sim = sim(&g, &c);
    sim.click("Cancel").expect("the Cancel button is on the page");
    sim.tap_key(Key::Named(Named::Space));
    assert_eq!(sim.presses(), vec!["cancel", "cancel"]);
}

#[test]
fn tab_walks_every_enabled_control_in_order() {
    let (g, c) = (Gallery::demo(Page::Focus), core());
    let mut sim = sim(&g, &c);
    // Tab + Enter on every stop: the rail, the scheme switcher, then the page.
    // The rail's items plus nineteen stops cover the whole page; the walk
    // wraps afterwards (the rail grows as pages are added).
    let stops = ewe::widget::nav_order(crate::pages::groups()).len() + 19;
    for _ in 0..stops {
        sim.tap_key(Key::Named(Named::Tab));
        sim.tap_key(Key::Named(Named::Enter));
    }
    let presses = sim.presses();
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
    let mut sim = sim(&g, &c);
    // Tab until the search field has focus, then type: the field takes the keys.
    let mut typed = false;
    for _ in 0..30 {
        sim.tap_key(Key::Named(Named::Tab));
        if sim.typewrite("a") == ewe::iced::event::Status::Captured {
            typed = true;
            break;
        }
    }
    assert!(typed, "Tab never reached the text field");
    let messages = sim.take_messages();
    assert!(messages.iter().any(|m| matches!(m, Message::Text("search", v) if v == "a")), "{messages:?}");
}

#[test]
fn ellipsis_fits_its_box_and_is_found_by_its_full_text() {
    let long = "A label far longer than the forty pixels it is given";
    let short = "Ok";
    let element: Element<'_, Message> = column![ellipsis(long).width(40.0), ellipsis(short)].spacing(4.0).into();
    let mut sim: Simulator<'_, Message, ewe::Theme, ewe::Renderer> = Simulator::with_settings(settings(), element);
    let bounds = sim.find(long).expect("full text is reported").bounds();
    assert!(bounds.width <= 40.0 + 0.5, "{bounds:?}");
    assert!(bounds.height > 0.0);
    let short_bounds = sim.find(short).expect("short text").bounds();
    assert!(short_bounds.width < 40.0, "a short label stays as wide as its text: {short_bounds:?}");
}
