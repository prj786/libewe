//! The form controls, driven with `iced_test`: Tab, the arrows, Space, Esc,
//! clicks and typing on single controls inside a `focus::scope`, and the
//! messages that come out.

use std::sync::Once;

use ewe::Element;
use ewe::iced::keyboard::key::Named;
use ewe::iced::keyboard::{self, Key, Modifiers};
use ewe::iced::{Event, Settings, Size};
use ewe::widget::{
    RadioOption, Segment, Shortcut, checkbox, column, number_stepper, radio, radio_group, search_field, segmented,
    shortcut_recorder, slider, switch, text_field,
};
use iced_test::Simulator;

#[derive(Debug, Clone, PartialEq)]
enum Msg {
    Toggle(bool),
    Pick(&'static str),
    Value(f32),
    Number(i64),
    Text(String),
    Clear,
    Record(String),
    Cancel,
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
    Simulator::with_size(settings(), Size::new(600.0, 400.0), ewe::focus::scope(e.into()))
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

fn messages(sim: Simulator<'_, Msg, ewe::Theme, ewe::Renderer>) -> Vec<Msg> {
    sim.into_messages().collect()
}

#[test]
fn a_switch_is_a_tab_stop_and_space_toggles_it() {
    let mut s = sim(switch(false).on_toggle(Msg::Toggle));
    s.tap_key(Key::Named(Named::Tab));
    s.tap_key(Key::Named(Named::Space));
    assert_eq!(messages(s), [Msg::Toggle(true)]);
}

#[test]
fn a_disabled_switch_is_skipped() {
    let mut s = sim(column![switch::<Msg>(true), switch(false).on_toggle(Msg::Toggle)]);
    s.tap_key(Key::Named(Named::Tab));
    s.tap_key(Key::Named(Named::Enter));
    assert_eq!(messages(s), [Msg::Toggle(true)], "Tab skips the disabled one");
}

#[test]
fn clicking_a_checkbox_label_toggles_it() {
    let mut s = sim(checkbox("Show battery percentage", false).on_toggle(Msg::Toggle));
    let _ = s.click("Show battery percentage");
    assert_eq!(messages(s), [Msg::Toggle(true)]);
}

#[test]
fn a_mixed_checkbox_checks_everything() {
    let mut s = sim(checkbox("All updates", false).indeterminate(true).on_toggle(Msg::Toggle));
    s.tap_key(Key::Named(Named::Tab));
    s.tap_key(Key::Named(Named::Space));
    assert_eq!(messages(s), [Msg::Toggle(true)]);
}

#[test]
fn arrows_move_the_radio_selection_and_skip_disabled_options() {
    let group = radio_group(
        [
            RadioOption::new("suspend", "Suspend"),
            RadioOption::new("shutdown", "Shut down").disabled(true),
            RadioOption::new("nothing", "Do nothing"),
        ],
        Some("suspend"),
    )
    .on_change(Msg::Pick);
    let mut s = sim(group);
    s.tap_key(Key::Named(Named::Tab));
    s.tap_key(Key::Named(Named::ArrowDown));
    assert_eq!(messages(s), [Msg::Pick("nothing")]);
}

#[test]
fn arrows_move_a_segmented_selection() {
    let seg = segmented([Segment::new("dark", "Dark"), Segment::new("light", "Light")], "dark").on_change(Msg::Pick);
    let mut s = sim(seg);
    s.tap_key(Key::Named(Named::Tab));
    s.tap_key(Key::Named(Named::ArrowRight));
    assert_eq!(messages(s), [Msg::Pick("light")]);
}

#[test]
fn slider_keys_step_and_stop_at_the_ends() {
    let mut s = sim(slider(100.0..=200.0, 150.0).on_change(Msg::Value).step(25.0));
    s.tap_key(Key::Named(Named::Tab));
    s.tap_key(Key::Named(Named::ArrowRight));
    s.tap_key(Key::Named(Named::End));
    assert_eq!(messages(s), [Msg::Value(175.0), Msg::Value(200.0)]);
}

#[test]
fn a_disabled_slider_ignores_keys() {
    let mut s = sim(slider(0.0..=1.0, 0.5).on_change(Msg::Value).disabled(true));
    s.tap_key(Key::Named(Named::Tab));
    s.tap_key(Key::Named(Named::ArrowRight));
    assert!(messages(s).is_empty());
}

#[test]
fn typing_reaches_a_text_field_inside_its_box() {
    let mut s = sim(text_field("Name", "").icon("user").on_input(Msg::Text));
    s.tap_key(Key::Named(Named::Tab));
    s.typewrite("a");
    assert_eq!(messages(s), [Msg::Text("a".into())]);
}

#[test]
fn a_read_only_field_drops_edits() {
    let mut s = sim(text_field("", "ewe-laptop").read_only(true).on_input(Msg::Text));
    s.tap_key(Key::Named(Named::Tab));
    s.typewrite("x");
    assert!(messages(s).is_empty());
}

#[test]
fn esc_clears_a_search_and_keeps_focus() {
    let mut s = sim(search_field("Search", "blue").on_input(Msg::Text).on_clear(Msg::Clear));
    s.tap_key(Key::Named(Named::Tab));
    s.tap_key(Key::Named(Named::Escape));
    // focus stayed: typing still reaches the field
    s.typewrite("x");
    let got = messages(s);
    assert_eq!(got.first(), Some(&Msg::Clear), "{got:?}");
    assert!(got.contains(&Msg::Text("bluex".into())), "{got:?}");
}

#[test]
fn up_and_down_step_a_focused_stepper() {
    let mut s = sim(number_stepper(4).on_change(Msg::Number).range(0..=32));
    // Tab order: minus, the number, plus
    s.tap_key(Key::Named(Named::Tab));
    s.tap_key(Key::Named(Named::Tab));
    s.tap_key(Key::Named(Named::ArrowUp));
    s.typewrite("9");
    let got = messages(s);
    assert_eq!(got.first(), Some(&Msg::Number(5)), "{got:?}");
    // typing appends to "4": 49 is out of range and is not applied
    assert!(!got.contains(&Msg::Number(49)), "{got:?}");
}

#[test]
fn a_recording_shortcut_takes_the_next_combination() {
    let rec = shortcut_recorder(None)
        .recording(true)
        .on_change(|s: Shortcut| Msg::Record(s.to_string()))
        .on_cancel(Msg::Cancel);
    let mut s = sim(rec);
    // a bare modifier waits; the reserved combination is refused; Super+Shift+S records
    s.simulate([
        press(Key::Named(Named::Super), Modifiers::LOGO),
        press(Key::Named(Named::Delete), Modifiers::CTRL | Modifiers::ALT),
        press(Key::Character("s".into()), Modifiers::LOGO | Modifiers::SHIFT),
        press(Key::Named(Named::Escape), Modifiers::empty()),
    ]);
    assert_eq!(messages(s), [Msg::Record("Super+Shift+S".into()), Msg::Cancel]);
}

#[test]
fn a_value_control_without_its_callback_is_disabled() {
    // one rule for every control: no `on_change` / `on_toggle`, no input
    let controls = column![
        slider(0.0..=1.0, 0.5),
        segmented([Segment::new("dark", "Dark"), Segment::new("light", "Light")], "dark"),
        radio_group([RadioOption::new("a", "A"), RadioOption::new("b", "B")], Some("a")),
        radio("C", "c", None::<&str>),
        number_stepper(4),
        switch(false),
        checkbox("Remember", false),
    ];
    let mut s = sim(controls);
    for _ in 0..8 {
        s.tap_key(Key::Named(Named::Tab));
        s.tap_key(Key::Named(Named::ArrowRight));
        s.tap_key(Key::Named(Named::Space));
    }
    let _ = s.click("Light");
    let _ = s.click("C");
    assert!(messages(s).is_empty());
}

#[test]
fn radio_buttons_send_their_own_value() {
    let mut s = sim(column![
        radio("Suspend", "suspend", Some("hibernate")).on_change(Msg::Pick),
        radio("Hibernate", "hibernate", Some("hibernate")).on_change(Msg::Pick),
    ]);
    s.click("Suspend").expect("the first radio");
    assert_eq!(messages(s), vec![Msg::Pick("suspend")]);
}

#[test]
fn every_field_control_shows_label_optional_helper_and_error_the_same_way() {
    use ewe::widget::{combo_box, date_picker, select, shortcut_recorder, text_editor, textarea, time_field};
    let zones = combo_box::State::new(vec!["Tbilisi".to_string()]);
    let notes = text_editor::Content::new();
    // one closure per control, each given the same props
    type Build<'a> = Box<dyn Fn(bool) -> Element<'a, Msg> + 'a>;
    macro_rules! props {
        ($control:expr, $err:expr) => {
            $control.label("Name").optional(true).helper("Help").error_maybe($err.then(|| "Fix it".to_string())).into()
        };
    }
    let controls: Vec<(&str, Build<'_>)> = vec![
        ("text field", Box::new(|err| props!(text_field("x", "").on_input(Msg::Text), err))),
        ("search field", Box::new(|err| props!(search_field("x", "").on_input(Msg::Text), err))),
        ("textarea", Box::new(|err| props!(textarea(&notes), err))),
        ("select", Box::new(|err| props!(select(&["a", "b"][..], None::<&str>).on_change(|_| Msg::Clear), err))),
        ("combobox", Box::new(|err| props!(ewe::widget::combobox(&zones, None).on_change(Msg::Text), err))),
        ("stepper", Box::new(|err| props!(number_stepper(4).on_change(Msg::Number), err))),
        ("date picker", Box::new(|err| props!(date_picker(None).on_change(|_| Msg::Clear), err))),
        ("time field", Box::new(|err| props!(time_field(ewe::widget::calendar::time(7, 30)), err))),
        (
            "radio group",
            Box::new(|err| props!(radio_group([RadioOption::new("a", "A")], Some("a")).on_change(Msg::Pick), err)),
        ),
        ("shortcut", Box::new(|err| props!(shortcut_recorder(None), err))),
    ];
    for (name, build) in &controls {
        let mut s = sim(build(false));
        assert!(s.find("Name").is_ok(), "{name}: the label");
        assert!(s.find("Optional").is_ok(), "{name}: optional");
        assert!(s.find("Help").is_ok(), "{name}: the helper");
        let mut s = sim(build(true));
        assert!(s.find("Fix it").is_ok(), "{name}: the error");
        assert!(s.find("Help").is_err(), "{name}: an error replaces the helper");
    }
}
