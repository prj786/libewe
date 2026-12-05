//! The data page under `iced_test`: the virtual list is a click and key target
//! that reports picks, the shortcut map dispatches, the second window draws.

use ewe::app::{App, Core, Window};
use ewe::iced::advanced::widget::Id;
use ewe::iced::keyboard::{self, Key, Modifiers, key::Named};
use ewe::iced::{Event, Settings, Size, window};
use ewe::selection::Pick;
use iced_test::Simulator;

use crate::pages::data::{JUMP_TO, LIST_ID, ROWS};
use crate::{Gallery, Message, Page};

const SIZE: Size = Size::new(1100.0, 760.0);

fn settings() -> Settings {
    if std::env::var_os("ICED_TEST_BACKEND").is_none() {
        // SAFETY: before any renderer exists in this test binary's thread.
        unsafe { std::env::set_var("ICED_TEST_BACKEND", "tiny-skia") };
    }
    Settings {
        fonts: ewe::font::FILES.iter().map(|f| std::borrow::Cow::Borrowed(*f)).collect(),
        default_font: ewe::font::SANS,
        ..Settings::default()
    }
}

fn core() -> Core {
    Core::headless("ewe-gallery", "ewe Gallery", "test", SIZE)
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

#[test]
fn the_list_takes_clicks_and_keys_and_the_app_applies_them() {
    let (mut g, c) = (Gallery::demo(Page::Data), core());
    assert_eq!(g.rows.selected().collect::<Vec<_>>(), vec![2, 3, 4], "the demo selection");
    let messages: Vec<Message> = {
        let mut sim = Simulator::with_size(settings(), SIZE, ewe::focus::scope(g.view(&c)));
        // the list's centre is a row; the click focuses the list for the keys
        sim.click(Id::new(LIST_ID)).expect("the list has an id");
        sim.simulate([press(Key::Named(Named::End), Modifiers::empty())]);
        sim.into_messages().collect()
    };
    let picks: Vec<Pick> =
        messages.iter().filter_map(|m| if let Message::Select("rows", p) = m { Some(*p) } else { None }).collect();
    assert_eq!(picks.len(), 2, "{messages:?}");
    assert!(matches!(picks[0], Pick::Click(_, m) if m.is_empty()));
    assert_eq!(picks[1], Pick::Move(ROWS - 1, Modifiers::empty()));
    for m in messages {
        g.update(m);
    }
    assert_eq!(g.rows.focus(), Some(ROWS - 1));
    assert_eq!(g.rows.len(), 1, "a plain click then End select one row each");
}

#[test]
fn the_shortcut_map_dispatches_and_has_no_conflicts() {
    let map = crate::shortcuts();
    assert!(map.conflicts().is_empty());
    assert!(matches!(map.dispatch(&Key::Character("n".into()), Modifiers::CTRL, false), Some(Message::OpenWindow)));
    assert!(matches!(
        map.dispatch(&Key::Character("l".into()), Modifiers::CTRL, false),
        Some(Message::ScrollTo(JUMP_TO))
    ));
    assert!(map.dispatch(&Key::Character("n".into()), Modifiers::CTRL, true).is_none(), "a field keeps Ctrl+N");
    assert!(
        matches!(map.dispatch(&Key::Character("q".into()), Modifiers::CTRL, true), Some(Message::Quit)),
        "Ctrl+Q is global"
    );
    let open = map.iter().find(|s| matches!(s.message(), Message::OpenWindow)).expect("declared");
    assert_eq!(open.keys().map(|k| k.to_string()), Some("Ctrl+N".to_string()));
    assert_eq!(open.label_text(), Some("Open a second window"));
}

#[test]
fn the_second_window_draws_and_closes_itself() {
    let (g, c) = (Gallery::demo(Page::Data), core());
    let w = Window::new(window::Id::unique(), "second", Size::new(720.0, 520.0));
    let mut sim = Simulator::with_size(settings(), SIZE, ewe::focus::scope(g.view_window(&c, &w)));
    assert!(sim.find("Second window").is_ok());
    sim.click("Close").expect("a close button");
    let messages: Vec<Message> = sim.into_messages().collect();
    assert!(matches!(messages.as_slice(), [Message::CloseWindow(id)] if *id == w.id), "{messages:?}");
    assert_eq!(g.window_title(&c, &w), "ewe Gallery — second");
}
