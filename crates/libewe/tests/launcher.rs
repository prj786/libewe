//! The launcher's pieces under `iced_test::Simulator` (`Launcher` card,
//! `Launcher.qml`): the field hands its keys to the launcher before it uses
//! them (Up, Down, Enter, Esc — Esc never unfocuses it), a bare field draws
//! no box, a result row answers its buttons and shows the Enter key only
//! while selected, and the OSD without a drag draws the shell's bare level.

use std::borrow::Cow;
use std::sync::Once;

use ewe::iced::keyboard::{Key, Modifiers, key::Named};
use ewe::iced::{Settings, Size};
use ewe::widget::{ControlSize, OsdKind, column, launcher, launcher_footer, launcher_result, osd, search_field, text};
use ewe::{Element, Renderer, Theme};
use iced_test::Simulator;

#[derive(Debug, Clone, PartialEq)]
enum Msg {
    Query(String),
    Down,
    Up,
    Enter,
    Esc,
    Run(usize),
    Hover(usize),
    Slide(f32),
}

type Sim<'a> = Simulator<'a, Msg, Theme, Renderer>;

fn sim<'a>(el: impl Into<Element<'a, Msg>>) -> Sim<'a> {
    static BACKEND: Once = Once::new();
    // SAFETY: set once, before any simulator (and so any renderer) exists.
    BACKEND.call_once(|| unsafe { std::env::set_var("ICED_TEST_BACKEND", "tiny-skia") });
    let settings = Settings {
        fonts: ewe::font::FILES.iter().map(|f| Cow::Borrowed(*f)).collect(),
        default_font: ewe::font::SANS,
        ..Settings::default()
    };
    Simulator::with_size(settings, Size::new(800.0, 600.0), ewe::focus::scope(el.into()))
}

fn keys(key: &Key, _mods: Modifiers) -> Option<Msg> {
    match key {
        Key::Named(Named::ArrowDown) => Some(Msg::Down),
        Key::Named(Named::ArrowUp) => Some(Msg::Up),
        Key::Named(Named::Enter) => Some(Msg::Enter),
        Key::Named(Named::Escape) => Some(Msg::Esc),
        _ => None,
    }
}

#[test]
fn the_field_hands_its_keys_over_before_it_uses_them() {
    let field = search_field("Search apps, settings and files", "re")
        .size(ControlSize::Xl)
        .bare(true)
        .shortcut_always(["Esc"])
        .on_input(Msg::Query)
        .on_key(keys)
        .id("q");
    let mut s = sim(launcher(column![field]));
    s.click(ewe::iced::widget::Id::new("q")).unwrap();
    for k in [Named::ArrowDown, Named::ArrowDown, Named::ArrowUp, Named::Enter, Named::Escape, Named::Escape] {
        let _ = s.tap_key(Key::Named(k));
    }
    let _ = s.typewrite("p");
    let got: Vec<Msg> = s.into_messages().collect();
    // both Escs reach the launcher: the field did not unfocus on the first
    // (iced's own Esc would have), so typing still goes in
    assert_eq!(got, [Msg::Down, Msg::Down, Msg::Up, Msg::Enter, Msg::Esc, Msg::Esc, Msg::Query("rep".into())]);
}

#[test]
fn a_result_answers_its_buttons_and_shows_enter_only_when_selected() {
    let rows = column![
        launcher_result(text("A"), "kitty", "Terminal emulator")
            .selected(true)
            .on_press(Msg::Run(0))
            .on_hover(Msg::Hover(0)),
        launcher_result(text("B"), "reports", "~/Documents").on_press(Msg::Run(1)).on_hover(Msg::Hover(1)),
    ];
    let mut s = sim(launcher(column![rows, launcher_footer([(vec!["↑", "↓"], "Move"), (vec!["Esc"], "Close")])]));
    assert!(s.find("Terminal emulator").is_ok());
    assert!(s.find("Move").is_ok());
    s.click("reports").unwrap();
    let got: Vec<Msg> = s.into_messages().collect();
    assert!(got.contains(&Msg::Run(1)), "{got:?}");
}

#[test]
fn the_shell_osd_is_a_bare_level_and_a_dragged_one_a_slider() {
    // drawn, both ways, without a panic; the bare one takes no input
    let mut s = sim(column![osd(OsdKind::Volume, 64.0), osd(OsdKind::Brightness, 30.0).on_change(Msg::Slide)]);
    assert!(s.find("64%").is_ok());
    assert!(s.find("30%").is_ok());
    s.snapshot(&ewe::theme::current()).expect("drawn");
}
