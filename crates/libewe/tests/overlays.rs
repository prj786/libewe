//! Overlays under `iced_test::Simulator`: menus open, choose, close; keyboard
//! focus moves through them; modals block what is under them; popovers close on
//! Escape and outside clicks; pickers report what was picked.

use std::borrow::Cow;
use std::sync::Once;

use ewe::iced::{Event, Point, Settings, Size, keyboard, mouse};
use ewe::widget::{Menu, button, column, container, context_menu, menu, menu_button, menu_item, text};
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
        .item(menu_item("Open").icon("folder-open").shortcut(["Enter"]).on_press(Msg::Open))
        .item(
            menu_item("Open with")
                .icon("app-window")
                .submenu(menu().item(menu_item("Text editor").on_press(Msg::Editor))),
        )
        .item(menu_item("Copy path").icon("copy").shortcut(["Ctrl", "C"]).on_press(Msg::Copy))
        .divider()
        .item(menu_item("Compress").icon("archive").disabled(true).on_press(Msg::Compress))
        .divider()
        .item(menu_item("Move to trash").icon("trash-2").danger().on_press(Msg::Trash))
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
fn enter_on_a_disabled_item_keeps_the_menu_open() {
    use keyboard::key::Named::*;
    let mut s = sim(dropdown());
    key(&mut s, Tab);
    key(&mut s, Enter);
    // Open → Open with → Copy path → Compress (disabled)
    for _ in 0..3 {
        key(&mut s, ArrowDown);
    }
    key(&mut s, Enter);
    assert!(s.find("Compress").is_ok(), "the key is spent on the item, not on the trigger");
    key(&mut s, Space);
    assert!(s.find("Compress").is_ok(), "Space too");
    assert!(s.into_messages().next().is_none());
}

#[test]
fn an_inert_control_is_skipped_unless_it_holds_focus() {
    use keyboard::key::Named::*;
    // "Copy" is pressed and becomes inert (on_press None) in the next view;
    // while it still holds focus Tab goes on to "Behind" from there, and once
    // unfocused it is no Tab stop at all
    fn view(copied: bool) -> Element<'static, Msg> {
        column![
            button("Open").on_press(Msg::Open),
            button("Copy").on_press_maybe((!copied).then_some(Msg::Copy)),
            button("Behind").on_press(Msg::Behind),
        ]
        .into()
    }
    let mut s = sim(view(false));
    key(&mut s, Tab);
    key(&mut s, Tab);
    key(&mut s, Enter);
    assert_eq!(s.into_messages().collect::<Vec<_>>(), vec![Msg::Copy]);
    // (the simulator cannot rebuild a view over the same tree, so the
    // keep-focus half is by construction; this checks the other half)
    let mut s = sim(view(true));
    key(&mut s, Tab);
    key(&mut s, Tab);
    key(&mut s, Enter);
    assert_eq!(s.into_messages().collect::<Vec<_>>(), vec![Msg::Behind], "an unfocused inert button is no Tab stop");
}

#[test]
fn a_stepper_keeps_what_is_typed_until_it_is_a_number() {
    use ewe::widget::number_stepper;
    #[derive(Debug, Clone, PartialEq)]
    enum N {
        Set(i64),
    }
    let settings = Settings {
        fonts: ewe::font::FILES.iter().map(|f| Cow::Borrowed(*f)).collect(),
        default_font: ewe::font::SANS,
        ..Settings::default()
    };
    let view = || ewe::focus::scope(Element::<N>::from(number_stepper(12).on_change(N::Set).range(10..=99)));
    let mut s = Simulator::with_size(settings.clone(), Size::new(400.0, 200.0), view());
    s.click("12").expect("the number field");
    // clear it and type "4": not in range yet, so nothing is sent and the
    // draft "4" shows (it used to vanish, leaving "12")
    let _ = s.tap_key(keyboard::Key::Named(keyboard::key::Named::End));
    let _ = s.tap_key(keyboard::Key::Named(keyboard::key::Named::Backspace));
    let _ = s.tap_key(keyboard::Key::Named(keyboard::key::Named::Backspace));
    s.typewrite("4");
    assert!(s.find("4").is_ok(), "the draft shows");
    assert!(s.find("12").is_err());
    s.typewrite("2");
    assert!(s.find("42").is_ok());
    assert_eq!(s.into_messages().collect::<Vec<_>>(), vec![N::Set(42)], "sent once it is a number in range");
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

// ---------------------------------------------------------------------------
// menu_at: a menu the app holds
// ---------------------------------------------------------------------------

/// What `menu_at` lays over in these tests: a big area that asks for its menu
/// on a right press (as a row of a list does), and a button.
fn layer_base() -> Element<'static, Msg> {
    let area = ewe::widget::mouse_area(container(text("Rows")).width(800).height(560)).on_right_press(Msg::Open);
    column![area, button("Behind").on_press(Msg::Behind)].into()
}

fn right_press_at(s: &mut Simulator<'_, Msg, Theme, Renderer>, p: Point) {
    s.point_at(p);
    let _ = s.simulate([
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)),
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Right)),
    ]);
}

#[test]
fn menu_at_opens_where_the_app_says() {
    use ewe::widget::{MenuAt, menu_at};
    // nothing open: the base works as before
    let mut s = sim(menu_at(layer_base(), None).on_close(Msg::Trash));
    assert!(s.find("Copy path").is_err(), "closed");
    s.click("Behind").unwrap();
    assert_eq!(s.into_messages().collect::<Vec<_>>(), vec![Msg::Behind]);

    // at a point
    let at = Point::new(420.0, 230.0);
    let mut s = sim(menu_at(layer_base(), Some((MenuAt::Point(at), file_menu()))));
    let b = s.find("Open").expect("open").bounds();
    assert!(b.x >= at.x && b.x < at.x + 60.0 && b.y >= at.y && b.y < at.y + 30.0, "at the point, got {b:?}");

    // inside the window near its corner
    let mut s = sim(menu_at(layer_base(), Some((MenuAt::Point(Point::new(790.0, 590.0)), file_menu()))));
    let b = s.find("Move to trash").expect("open").bounds();
    assert!(b.x + b.width <= 800.0 && b.y + b.height <= 600.0, "clamped inside, got {b:?}");

    // under a widget, like a menu button's menu
    let target = ewe::iced::widget::Id::new("target");
    let base = column![
        container(text("Top")).height(200),
        container(text("Selected row")).id(target.clone()).width(300).height(32),
    ];
    let mut s = sim(menu_at(base, Some((MenuAt::Widget(target), file_menu()))));
    let b = s.find("Open").expect("open").bounds();
    assert!(b.y > 232.0 && b.y < 232.0 + 30.0 && b.x < 60.0, "under the widget, got {b:?}");
}

#[test]
fn menu_at_the_pointer_follows_the_last_right_press() {
    use ewe::widget::{MenuAt, menu_at};
    // open with no press yet: the middle of the base
    let mut s = sim(menu_at(layer_base(), Some((MenuAt::Pointer, file_menu()))).on_close(Msg::Trash));
    let b = s.find("Open").expect("open").bounds();
    assert!(b.x > 300.0 && b.y > 200.0, "in the middle at first, got {b:?}");
    // a right press elsewhere: the menu says it closed, the row asks again and
    // the menu opens where the press landed
    right_press_at(&mut s, Point::new(120.0, 80.0));
    let b = s.find("Open").expect("open again").bounds();
    assert!(b.x >= 120.0 && b.x < 180.0 && b.y >= 80.0 && b.y < 110.0, "at the press, got {b:?}");
    assert_eq!(s.into_messages().collect::<Vec<_>>(), vec![Msg::Trash, Msg::Open]);
}

#[test]
fn menu_at_closes_every_way_with_on_close() {
    use ewe::widget::{MenuAt, menu_at};
    let open = || Some((MenuAt::Point(Point::new(100.0, 100.0)), file_menu()));
    // Esc
    let mut s = sim(menu_at(layer_base(), open()).on_close(Msg::Trash));
    key(&mut s, keyboard::key::Named::Escape);
    assert_eq!(s.into_messages().collect::<Vec<_>>(), vec![Msg::Trash]);
    // a press outside (spent closing: the button under it is not pressed)
    let mut s = sim(menu_at(layer_base(), open()).on_close(Msg::Trash));
    s.click("Behind").unwrap();
    assert_eq!(s.into_messages().collect::<Vec<_>>(), vec![Msg::Trash]);
    // an item: its message, then the close
    let mut s = sim(menu_at(layer_base(), open()).on_close(Msg::Trash));
    s.click("Copy path").unwrap();
    assert_eq!(s.into_messages().collect::<Vec<_>>(), vec![Msg::Copy, Msg::Trash]);
    // an item of a submenu
    let mut s = sim(menu_at(layer_base(), open()).on_close(Msg::Trash));
    s.click("Open with").unwrap();
    s.click("Text editor").expect("the submenu opened");
    assert_eq!(s.into_messages().collect::<Vec<_>>(), vec![Msg::Editor, Msg::Trash]);
}

#[test]
fn menu_at_from_the_keyboard_focuses_its_first_item() {
    use ewe::widget::{MenuAt, menu_at};
    let open = || Some((MenuAt::Point(Point::new(100.0, 100.0)), file_menu()));
    let mut s = sim(menu_at(layer_base(), open()).on_close(Msg::Trash).from_keyboard(true));
    key(&mut s, keyboard::key::Named::Enter);
    assert_eq!(s.into_messages().collect::<Vec<_>>(), vec![Msg::Open, Msg::Trash], "Enter takes the first item");
    // opened by the pointer: nothing is focused until an arrow comes
    let mut s = sim(menu_at(layer_base(), open()).on_close(Msg::Trash));
    key(&mut s, keyboard::key::Named::ArrowDown);
    key(&mut s, keyboard::key::Named::ArrowDown);
    key(&mut s, keyboard::key::Named::ArrowRight);
    key(&mut s, keyboard::key::Named::Enter);
    assert_eq!(s.into_messages().collect::<Vec<_>>(), vec![Msg::Editor, Msg::Trash], "arrows walk it, Right opens");
}

// ---------------------------------------------------------------------------
// Dialogs, sheets, popovers
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum D {
    Behind,
    Restart,
    Later,
    Delete,
    Keep,
    Close,
    Toggle,
    Field(String),
}

fn dsim<'a>(el: impl Into<Element<'a, D>>) -> Simulator<'a, D, Theme, Renderer> {
    let _ = sim(text("warm up"));
    let settings = Settings {
        fonts: ewe::font::FILES.iter().map(|f| Cow::Borrowed(*f)).collect(),
        default_font: ewe::font::SANS,
        ..Settings::default()
    };
    Simulator::with_size(settings, Size::new(800.0, 600.0), ewe::focus::scope(el.into()))
}

fn dkey(s: &mut Simulator<'_, D, Theme, Renderer>, named: keyboard::key::Named) {
    let _ = s.tap_key(keyboard::Key::Named(named));
}

fn restart_dialog() -> ewe::widget::Dialog<'static, D> {
    ewe::widget::dialog("Restart to finish updating?")
        .description("12 packages were updated.")
        .icon("rotate-cw")
        .secondary_action("Later", D::Later)
        .primary_action("Restart now", D::Restart)
}

fn behind() -> Element<'static, D> {
    container(button("Behind").on_press(D::Behind)).padding(20).into()
}

#[test]
fn a_modal_blocks_the_pointer_and_the_keyboard_underneath() {
    let mut s = dsim(ewe::widget::modal(behind(), Some(restart_dialog())));
    // the base button is still laid out (and found), but under the scrim
    s.click("Behind").expect("the base is there");
    key_tab_enter(&mut s);
    let got: Vec<_> = s.into_messages().collect();
    assert!(!got.contains(&D::Behind), "nothing under a modal runs: {got:?}");
}

fn key_tab_enter(s: &mut Simulator<'_, D, Theme, Renderer>) {
    // Tab stays inside the dialog: Later ↔ Restart now
    dkey(s, keyboard::key::Named::Tab);
    dkey(s, keyboard::key::Named::Tab);
    dkey(s, keyboard::key::Named::Enter);
}

#[test]
fn a_modal_focuses_its_primary_and_answers_enter_and_escape() {
    let mut s = dsim(ewe::widget::modal(behind(), Some(restart_dialog())));
    dkey(&mut s, keyboard::key::Named::Enter);
    dkey(&mut s, keyboard::key::Named::Escape);
    s.click("Later").unwrap();
    assert_eq!(s.into_messages().collect::<Vec<_>>(), vec![D::Restart, D::Later, D::Later]);
}

#[test]
fn an_alert_dialog_focuses_cancel_and_enter_does_not_delete() {
    let alert = ewe::widget::alert_dialog("Delete 3 files?")
        .description("You can't undo this.")
        .icon("trash-2")
        .secondary_action("Cancel", D::Keep)
        .primary_action("Delete", D::Delete);
    let mut s = dsim(ewe::widget::modal(behind(), Some(alert)));
    dkey(&mut s, keyboard::key::Named::Enter);
    assert_eq!(s.into_messages().collect::<Vec<_>>(), vec![D::Keep]);
}

#[test]
fn a_dialog_with_a_field_focuses_it() {
    let form = ewe::widget::dialog("Rename")
        .push(ewe::widget::text_input("Name", "").on_input(D::Field))
        .secondary_action("Cancel", D::Keep)
        .primary_action("Rename", D::Restart);
    let mut s = dsim(ewe::widget::modal(behind(), Some(form)));
    let _ = s.typewrite("x");
    let got: Vec<_> = s.into_messages().collect();
    assert_eq!(got, vec![D::Field("x".into())], "typing goes to the first field");
}

#[test]
fn a_sheet_closes_on_escape_and_outside_and_leaves_the_window_usable() {
    let sh = ewe::widget::sheet("Import scheme").push(text("Body")).on_close(D::Close);
    let mut s = dsim(ewe::widget::with_sheet(behind(), Some(sh)));
    assert!(s.find("Import scheme").is_ok());
    dkey(&mut s, keyboard::key::Named::Escape);
    s.click("Behind").unwrap();
    assert_eq!(s.into_messages().collect::<Vec<_>>(), vec![D::Close, D::Close, D::Behind]);
}

#[test]
fn a_popover_opens_by_the_app_and_closes_on_escape_or_outside() {
    use ewe::widget::{popover, with_popover};
    let pop = popover().title("home-5G").text("IP address 192.168.1.24").on_close(D::Close);
    let anchor = button("Network").on_press(D::Toggle);
    let mut s = dsim(column![with_popover(anchor, Some(pop)), text("Elsewhere")].spacing(300));
    let title = s.find("home-5G").expect("open");
    let net = s.find("Network").unwrap();
    assert!(title.bounds().y > net.bounds().y + net.bounds().height, "below its anchor");
    dkey(&mut s, keyboard::key::Named::Escape);
    s.click("Elsewhere").unwrap();
    assert_eq!(s.into_messages().collect::<Vec<_>>(), vec![D::Close, D::Close]);
}

/// The close button's glyph (an icon button shows Lucide's `x`, its name is a tooltip).
fn close_glyph() -> String {
    ewe::icon::codepoint("x").expect("lucide x").to_string()
}

fn click_at(s: &mut Simulator<'_, D, Theme, Renderer>, x: f32, y: f32) {
    s.point_at(Point::new(x, y));
    let _ = s.simulate([
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
    ]);
}

#[test]
fn a_dialog_takes_more_answers_between_cancel_and_the_primary() {
    let d = ewe::widget::dialog("“tool” is a program")
        .secondary_action("Cancel", D::Close)
        .action("Run in a terminal", D::Later)
        .action_maybe("Show the text", None)
        .primary_action("Run", D::Restart);
    let mut s = dsim(ewe::widget::modal(behind(), Some(d)));
    let cancel = s.find("Cancel").unwrap().bounds();
    let other = s.find("Run in a terminal").unwrap().bounds();
    let run = s.find("Run").unwrap().bounds();
    assert!(cancel.x < other.x && other.x < run.x, "Cancel, the other answers, then the primary");
    dkey(&mut s, keyboard::key::Named::Enter);
    s.click("Show the text").unwrap();
    s.click("Run in a terminal").unwrap();
    assert_eq!(
        s.into_messages().collect::<Vec<_>>(),
        vec![D::Restart, D::Later],
        "Enter runs the primary; a None action is disabled"
    );
}

#[test]
fn every_overlay_names_its_closing_the_same_way() {
    // a dialog: no close button and no scrim click by default
    let mut s = dsim(ewe::widget::modal(behind(), Some(restart_dialog().on_close(D::Close))));
    assert!(s.find(close_glyph().as_str()).is_err(), "a dialog shows no close button by default");
    click_at(&mut s, 4.0, 4.0);
    assert!(s.into_messages().next().is_none(), "a click on the scrim does nothing by default");
    // … both when asked for
    let d = restart_dialog().on_close(D::Close).close_button(true).close_on_outside_click(true);
    let mut s = dsim(ewe::widget::modal(behind(), Some(d)));
    click_at(&mut s, 4.0, 4.0);
    assert_eq!(s.into_messages().collect::<Vec<_>>(), vec![D::Close], "the scrim closes it");
    let d = restart_dialog().on_close(D::Close).close_button(true);
    let mut s = dsim(ewe::widget::modal(behind(), Some(d)));
    s.click(close_glyph().as_str()).expect("the close button");
    assert_eq!(s.into_messages().collect::<Vec<_>>(), vec![D::Close]);

    // a sheet: both by default, either can be turned off
    let sh = ewe::widget::sheet("Import scheme").on_close(D::Close).close_button(false).close_on_outside_click(false);
    let mut s = dsim(ewe::widget::with_sheet(behind(), Some(sh)));
    assert!(s.find(close_glyph().as_str()).is_err(), "no close button");
    s.click("Behind").unwrap();
    assert_eq!(s.into_messages().collect::<Vec<_>>(), vec![D::Behind], "an outside click only reaches the window");

    // a popover: the header's close button and outside clicks, by default
    use ewe::widget::{popover, with_popover};
    let pop = popover().title("home-5G").on_close(D::Close);
    let mut s = dsim(with_popover(button("Network").on_press(D::Toggle), Some(pop)));
    assert!(s.find(close_glyph().as_str()).is_ok(), "a popover with on_close has a close button");
    let pop = popover().title("home-5G").on_close(D::Close).close_button(false).close_on_outside_click(false);
    let anchor = button("Network").on_press(D::Toggle);
    let mut s = dsim(column![with_popover(anchor, Some(pop)), text("Elsewhere")].spacing(300));
    assert!(s.find(close_glyph().as_str()).is_err(), "no close button");
    s.click("Elsewhere").unwrap();
    assert!(s.into_messages().next().is_none(), "an outside click does not close it");
}

#[test]
fn one_tooltip_takes_a_plain_label_or_a_rich_tip() {
    // iced draws a tooltip in an overlay that `find` cannot see: compare the
    // hovered frame with the same view without tooltips instead
    use ewe::widget::{tip, tooltip};
    use std::time::Duration;
    let dir = std::env::temp_dir().join(format!("libewe-tooltip-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let theme = Theme::ewe_dark();
    let view = |tips: bool| -> Element<'static, D> {
        let wifi = button("Wi-Fi").on_press(D::Toggle);
        let battery = button("Battery").on_press(D::Toggle);
        if !tips {
            return column![wifi, battery].spacing(80).into();
        }
        column![
            tooltip(wifi, "Wi-Fi: home").delay(Duration::ZERO),
            tooltip(battery, tip("Battery · 72%").description("About 3 h left.")).delay(Duration::ZERO),
        ]
        .spacing(80)
        .into()
    };
    for (n, target) in ["Wi-Fi", "Battery"].into_iter().enumerate() {
        let hash = dir.join(format!("frame-{n}"));
        let hovered = |tips: bool| {
            let mut s = dsim(view(tips));
            let at = s.find(target).unwrap().bounds().center();
            s.point_at(at);
            let _ = s.simulate([Event::Mouse(mouse::Event::CursorMoved { position: at })]);
            s.snapshot(&theme).unwrap().matches_hash(&hash).unwrap()
        };
        assert!(hovered(false), "records the frame without tooltips");
        assert!(!hovered(true), "{target}: hovering shows its tooltip");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_popover_focuses_past_its_close_button() {
    use ewe::widget::{popover, with_popover};
    // header (title + close button), then an action: focus lands on the action
    let pop = popover().title("home-5G").on_close(D::Close).action(button("Settings").on_press(D::Restart));
    let mut s = dsim(with_popover(button("Network").on_press(D::Toggle), Some(pop)));
    dkey(&mut s, keyboard::key::Named::Enter);
    assert_eq!(s.into_messages().collect::<Vec<_>>(), vec![D::Restart], "Enter runs the action, not Close");
    // a field in the body takes the typing
    let pop = popover().title("Rename").on_close(D::Close).push(ewe::widget::text_input("Name", "").on_input(D::Field));
    let mut s = dsim(with_popover(button("Network").on_press(D::Toggle), Some(pop)));
    let _ = s.typewrite("x");
    assert_eq!(s.into_messages().collect::<Vec<_>>(), vec![D::Field("x".into())]);
    // nothing after the header: the close button is the first stop after all
    let pop = popover().title("About").on_close(D::Close).text("Just words.");
    let mut s = dsim(with_popover(button("Network").on_press(D::Toggle), Some(pop)));
    dkey(&mut s, keyboard::key::Named::Enter);
    assert_eq!(s.into_messages().collect::<Vec<_>>(), vec![D::Close]);
}

#[test]
fn a_popover_button_toggles_by_itself() {
    use ewe::widget::{popover, popover_button};
    let pop = popover().title("About colors").text("Semantic colors take success from the scheme.");
    let mut s = dsim(popover_button(button("Info"), pop));
    assert!(s.find("About colors").is_err());
    s.click("Info").unwrap();
    assert!(s.find("About colors").is_ok());
    dkey(&mut s, keyboard::key::Named::Escape);
    assert!(s.find("About colors").is_err());
}

// ---------------------------------------------------------------------------
// Calendar, date and time
// ---------------------------------------------------------------------------

use ewe::widget::calendar::{Date, Time};

#[derive(Debug, Clone, PartialEq)]
enum C {
    Day(Date),
    Time(Time),
}

fn csim<'a>(el: impl Into<Element<'a, C>>) -> Simulator<'a, C, Theme, Renderer> {
    let _ = sim(text("warm up"));
    let settings = Settings {
        fonts: ewe::font::FILES.iter().map(|f| Cow::Borrowed(*f)).collect(),
        default_font: ewe::font::SANS,
        ..Settings::default()
    };
    Simulator::with_size(settings, Size::new(800.0, 600.0), ewe::focus::scope(el.into()))
}

fn ckey(s: &mut Simulator<'_, C, Theme, Renderer>, named: keyboard::key::Named) {
    let _ = s.tap_key(keyboard::Key::Named(named));
}

const SEP17: Date = jiff::civil::date(2026, 9, 17);

#[test]
fn a_calendar_selects_a_day_and_pages_months() {
    let cal = ewe::widget::calendar(Some(SEP17)).today(SEP17).on_change(C::Day);
    let mut s = csim(cal);
    assert!(s.find("September 2026").is_ok());
    s.click("24").unwrap();
    s.click("Next month").unwrap();
    assert!(s.find("October 2026").is_ok(), "the arrow pages the month");
    s.click("Previous month").unwrap();
    s.click("Previous month").unwrap();
    assert!(s.find("August 2026").is_ok());
    assert_eq!(s.into_messages().collect::<Vec<_>>(), vec![C::Day(jiff::civil::date(2026, 9, 24))]);
}

#[test]
fn a_calendar_is_a_tab_stop_with_arrow_keys() {
    use keyboard::key::Named::*;
    let cal = ewe::widget::calendar(Some(SEP17)).today(SEP17).on_change(C::Day);
    let mut s = csim(cal);
    ckey(&mut s, Tab); // focus on the selected day
    ckey(&mut s, ArrowDown); // a week later
    ckey(&mut s, ArrowRight); // and a day
    ckey(&mut s, Enter);
    ckey(&mut s, PageDown); // into October
    assert!(s.find("October 2026").is_ok(), "Page Down shows the next month");
    ckey(&mut s, Enter);
    assert_eq!(
        s.into_messages().collect::<Vec<_>>(),
        vec![C::Day(jiff::civil::date(2026, 9, 25)), C::Day(jiff::civil::date(2026, 10, 25))]
    );
}

#[test]
fn unavailable_days_cannot_be_chosen() {
    let cal = ewe::widget::calendar(None).today(SEP17).min(SEP17).on_change(C::Day);
    let mut s = csim(cal);
    s.click("10").unwrap();
    s.click("18").unwrap();
    assert_eq!(s.into_messages().collect::<Vec<_>>(), vec![C::Day(jiff::civil::date(2026, 9, 18))]);
}

#[test]
fn a_date_picker_opens_a_calendar_and_closes_on_a_choice() {
    let picker = ewe::widget::date_picker(Some(SEP17)).on_change(C::Day).label("Start date").today(SEP17);
    let mut s = csim(picker);
    assert!(s.find("September 2026").is_err(), "closed");
    s.click("17 Sep 2026").expect("the field");
    let month = s.find("September 2026").expect("the calendar opened");
    let field = s.find("17 Sep 2026").unwrap();
    assert!(month.bounds().y > field.bounds().y, "below the field");
    s.click("21").unwrap();
    assert!(s.find("September 2026").is_err(), "choosing closes it");
    assert_eq!(s.into_messages().collect::<Vec<_>>(), vec![C::Day(jiff::civil::date(2026, 9, 21))]);
}

#[test]
fn a_time_field_takes_digits_and_arrows() {
    let field = ewe::widget::time_field(jiff::civil::time(20, 0, 0, 0)).on_change(C::Time);
    let mut s = csim(field);
    s.click("20").unwrap(); // the hours segment
    let _ = s.typewrite("0730");
    let _ = s.tap_key(keyboard::Key::Named(keyboard::key::Named::ArrowUp)); // minutes 30 → 31
    let got: Vec<_> = s.into_messages().collect();
    assert_eq!(got.last(), Some(&C::Time(jiff::civil::time(7, 31, 0, 0))), "{got:?}");
}
