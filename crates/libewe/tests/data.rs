//! Data at scale under `iced_test::Simulator`: the virtual list builds only
//! what shows, its keys move a selection cursor and keep it in view, clicks
//! carry their modifiers, the wheel and the thumb scroll; a focus that moves
//! into a scrollable scrolls it into view; and 100 000 rows stay cheap.

use std::borrow::Cow;
use std::sync::Once;
use std::time::{Duration, Instant};

use ewe::iced::keyboard::{self, Key, Modifiers, key::Named};
use ewe::iced::{Event, Length, Point, Settings, Size, mouse, window};
use ewe::selection::{Pick, Selection};
use ewe::widget::{button, column, list_row, scrollable, text, virtual_grid, virtual_list};
use ewe::{Element, Renderer, Theme};
use iced_test::Simulator;

#[derive(Debug, Clone, PartialEq)]
enum Msg {
    Pick(Pick),
    Open(usize),
    Press(usize),
}

type Sim<'a> = Simulator<'a, Msg, Theme, Renderer>;

const SIZE: Size = Size::new(600.0, 320.0);

fn sim<'a>(el: impl Into<Element<'a, Msg>>) -> Sim<'a> {
    static BACKEND: Once = Once::new();
    // SAFETY: set once, before any simulator (and so any renderer) exists.
    BACKEND.call_once(|| unsafe { std::env::set_var("ICED_TEST_BACKEND", "tiny-skia") });
    let settings = Settings {
        fonts: ewe::font::FILES.iter().map(|f| Cow::Borrowed(*f)).collect(),
        default_font: ewe::font::SANS,
        ..Settings::default()
    };
    Simulator::with_size(settings, SIZE, ewe::focus::scope(el.into()))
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

fn named(n: Named) -> Key {
    Key::Named(n)
}

/// 32px rows, "Row N" each; the selection draws the rows' selected state.
fn rows<'a>(len: usize, sel: &Selection) -> Element<'a, Msg> {
    let selected: Vec<usize> = sel.selected().collect();
    virtual_list(len, move |i| list_row(format!("Row {i}")).selected(selected.contains(&i)).into())
        .selection(sel)
        .on_select(Msg::Pick)
        .on_activate(Msg::Open)
        .into()
}

/// Plain text rows (`list_row` uses `ellipsis`, which the selector cannot read).
fn plain<'a>(len: usize, sel: &Selection) -> Element<'a, Msg> {
    virtual_list(len, |i| text(format!("Row {i}")).into())
        .selection(sel)
        .on_select(Msg::Pick)
        .on_activate(Msg::Open)
        .into()
}

fn picks(sim: Sim<'_>) -> Vec<Pick> {
    sim.into_messages().filter_map(|m| if let Msg::Pick(p) = m { Some(p) } else { None }).collect()
}

/// Tab into the list, press `keys` one at a time, applying what comes out to
/// `sel` between presses (as an app's update would), and say where it ends.
fn drive(len: usize, keys: &[(Named, Modifiers)]) -> Selection {
    let mut sel = Selection::multi();
    for (k, m) in keys {
        // every simulator starts unfocused: Tab into the list first
        let mut s = sim(plain(len, &sel));
        s.tap_key(named(Named::Tab));
        s.simulate([press(named(*k), *m)]);
        for p in picks(s) {
            sel.apply(p);
        }
    }
    sel
}

#[test]
fn only_the_visible_rows_exist() {
    let sel = Selection::multi();
    let mut s = sim(plain(100_000, &sel));
    assert!(s.find("Row 0").is_ok());
    assert!(s.find("Row 9").is_ok(), "320px of 32px rows");
    assert!(s.find("Row 10").is_ok(), "one row of overscan");
    assert!(s.find("Row 11").is_err(), "not built");
    assert!(s.find("Row 50000").is_err());
}

#[test]
fn end_jumps_to_the_last_row_and_keeps_it_in_view() {
    let sel = Selection::multi();
    let mut s = sim(plain(100_000, &sel));
    assert_eq!(s.tap_key(named(Named::Tab)), ewe::iced::event::Status::Captured, "the list is a Tab stop");
    s.simulate([press(named(Named::End), Modifiers::empty())]);
    let last = s.find("Row 99999").expect("the last row is built");
    assert!(last.visible_bounds().is_some(), "and on screen");
    assert!(s.find("Row 0").is_err(), "the first is gone");
    assert_eq!(picks(s), vec![Pick::Move(99_999, Modifiers::empty())]);
}

#[test]
fn arrows_select_shift_extends_and_page_keys_jump() {
    use Named::*;
    let none = Modifiers::empty();
    let sel = drive(
        1000,
        &[(ArrowDown, none), (ArrowDown, none), (ArrowDown, Modifiers::SHIFT), (ArrowDown, Modifiers::SHIFT)],
    );
    assert_eq!(sel.selected().collect::<Vec<_>>(), vec![1, 2, 3]);
    assert_eq!(sel.focus(), Some(3));
    assert_eq!(sel.anchor(), Some(1));

    let sel = drive(1000, &[(ArrowDown, none), (PageDown, none), (PageDown, none), (ArrowUp, none), (Home, none)]);
    assert_eq!(sel.focus(), Some(0));
    let sel = drive(1000, &[(ArrowDown, none), (PageDown, none)]);
    assert_eq!(sel.focus(), Some(10), "a page is the viewport: ten 32px rows in 320px");
    let sel = drive(1000, &[(End, none), (ArrowDown, none)]);
    assert_eq!(sel.focus(), Some(999), "the cursor stops at the end");
    let sel = drive(1000, &[(ArrowUp, none)]);
    assert_eq!(sel.focus(), Some(999), "Up from nowhere lands on the last row");
}

#[test]
fn ctrl_arrows_move_the_cursor_alone_and_space_toggles() {
    use Named::*;
    let none = Modifiers::empty();
    let sel =
        drive(100, &[(ArrowDown, none), (ArrowDown, Modifiers::CTRL), (ArrowDown, Modifiers::CTRL), (Space, none)]);
    assert_eq!(sel.selected().collect::<Vec<_>>(), vec![0, 2]);
    assert_eq!(sel.focus(), Some(2));
}

#[test]
fn ctrl_a_selects_all_and_enter_opens_the_cursor_row() {
    let mut sel = Selection::multi();
    sel.click(3, Modifiers::empty());
    let mut s = sim(plain(50, &sel));
    s.tap_key(named(Named::Tab));
    s.simulate([press(Key::Character("a".into()), Modifiers::CTRL)]);
    s.simulate([press(named(Named::Enter), Modifiers::empty())]);
    let messages: Vec<Msg> = s.into_messages().collect();
    assert_eq!(messages, vec![Msg::Pick(Pick::All(50)), Msg::Open(3)]);
    assert!(sel.apply(Pick::All(50)));
    assert_eq!(sel.len(), 50);
}

#[test]
fn clicks_carry_their_modifiers_and_a_double_click_opens() {
    let sel = Selection::multi();
    let mut s = sim(plain(50, &sel));
    s.click("Row 2").unwrap();
    s.simulate([Event::Keyboard(keyboard::Event::ModifiersChanged(Modifiers::CTRL))]);
    s.click("Row 4").unwrap();
    s.simulate([Event::Keyboard(keyboard::Event::ModifiersChanged(Modifiers::SHIFT))]);
    s.click("Row 6").unwrap();
    s.simulate([Event::Keyboard(keyboard::Event::ModifiersChanged(Modifiers::empty()))]);
    // two quick clicks on one row
    s.click("Row 1").unwrap();
    s.click("Row 1").unwrap();
    let messages: Vec<Msg> = s.into_messages().collect();
    assert_eq!(
        messages,
        vec![
            Msg::Pick(Pick::Click(2, Modifiers::empty())),
            Msg::Pick(Pick::Click(4, Modifiers::CTRL)),
            Msg::Pick(Pick::Click(6, Modifiers::SHIFT)),
            Msg::Pick(Pick::Click(1, Modifiers::empty())),
            Msg::Open(1),
        ]
    );
    // and what an app makes of it
    let mut sel = Selection::multi();
    for m in [Pick::Click(2, Modifiers::empty()), Pick::Click(4, Modifiers::CTRL), Pick::Click(6, Modifiers::SHIFT)] {
        sel.apply(m);
    }
    assert_eq!(sel.selected().collect::<Vec<_>>(), vec![4, 5, 6]);
}

#[test]
fn the_wheel_scrolls_by_pixels_and_lines() {
    let sel = Selection::multi();
    let mut s = sim(plain(1000, &sel));
    s.point_at(Point::new(300.0, 160.0));
    s.simulate([Event::Mouse(mouse::Event::WheelScrolled { delta: mouse::ScrollDelta::Lines { x: 0.0, y: -10.0 } })]);
    // a notch eases to its goal: let it arrive
    s.simulate([Event::Window(window::Event::RedrawRequested(Instant::now() + Duration::from_secs(1)))]);
    assert!(s.find("Row 0").is_err(), "600px down: row 0 is gone");
    assert!(s.find("Row 20").is_ok());
    s.simulate([Event::Mouse(mouse::Event::WheelScrolled { delta: mouse::ScrollDelta::Pixels { x: 0.0, y: 600.0 } })]);
    assert!(s.find("Row 0").is_ok(), "and back");
    assert!(picks(s).is_empty(), "scrolling picks nothing");
}

#[test]
fn without_a_selection_the_keys_scroll() {
    let mut s = sim(virtual_list(1000, |i| text(format!("Row {i}")).into()).on_select(Msg::Pick));
    s.tap_key(named(Named::Tab));
    s.tap_key(named(Named::End));
    assert!(s.find("Row 999").is_ok());
    s.tap_key(named(Named::PageUp));
    assert!(s.find("Row 999").is_err());
    s.tap_key(named(Named::Home));
    assert!(s.find("Row 0").is_ok());
    assert!(picks(s).is_empty());
}

#[test]
fn a_grid_moves_by_rows_and_columns() {
    let none = Modifiers::empty();
    let mut sel = Selection::multi();
    let cells = |sel: &Selection| -> Element<'static, Msg> {
        virtual_grid(100, |i| text(format!("Cell {i}")).into())
            .cell(Size::new(96.0, 96.0))
            .gap(8.0)
            .selection(sel)
            .on_select(Msg::Pick)
            .into()
    };
    // 600px wide: 5 columns (5 × 96 + 4 × 8 = 512)
    for (k, m) in
        [(Named::ArrowRight, none), (Named::ArrowRight, none), (Named::ArrowDown, none), (Named::ArrowLeft, none)]
    {
        let mut s = sim(cells(&sel));
        s.tap_key(named(Named::Tab));
        s.simulate([press(named(k), m)]);
        for p in picks(s) {
            sel.apply(p);
        }
    }
    assert_eq!(sel.focus(), Some(5), "right lands on 0, right 1, down a row 6, left 5");
    let mut s = sim(cells(&sel));
    assert!(s.find("Cell 14").is_ok(), "three rows of five fit in 320px with overscan");
    assert!(s.find("Cell 30").is_err());
    s.tap_key(named(Named::Tab));
    s.simulate([press(named(Named::End), none)]);
    assert!(s.find("Cell 99").is_ok(), "End reveals the last cell");
}

#[test]
fn a_grid_stretches_its_columns_to_the_width_unless_told_not_to() {
    let cells = |stretch: bool| -> Element<'static, Msg> {
        virtual_grid(100, |i| text(format!("Cell {i}")).into())
            .cell(Size::new(96.0, 96.0))
            .gap(8.0)
            .stretch(stretch)
            .on_select(Msg::Pick)
            .into()
    };
    let centre = |s: &mut Sim<'_>, label: &str| s.find(label).expect("on screen").bounds().center().x;
    // 600px: five columns (5 × 96 + 4 × 8 = 512); stretched, each is 113.6 wide
    let mut s = sim(cells(true));
    let (first, fifth) = (centre(&mut s, "Cell 0"), centre(&mut s, "Cell 4"));
    assert!((first - 56.8).abs() < 1.0, "the first column starts at x 0: {first}");
    assert!((fifth - (600.0 - 56.8)).abs() < 1.0, "the last ends at the right edge: {fifth}");
    assert!(s.find("Cell 5").is_ok(), "the sixth cell starts the second row");
    // exact cells: the 512px block is centred, 44px in
    let mut s = sim(cells(false));
    let first = centre(&mut s, "Cell 0");
    assert!((first - (44.0 + 48.0)).abs() < 1.0, "{first}");
}

#[test]
fn tab_into_a_scrollable_scrolls_the_focused_button_into_view() {
    let buttons = column((0..40).map(|i| button(format!("Button {i}")).on_press(Msg::Press(i)).into())).spacing(8);
    let mut s = sim(scrollable(buttons).height(Length::Fill));
    let frame = ewe::iced::Rectangle::with_size(SIZE);
    // 28px buttons + 8px gaps: ~9 fit; Tab 20 times
    for _ in 0..20 {
        s.tap_key(named(Named::Tab));
    }
    let b = s.find("Button 19").expect("exists");
    let visible = b.visible_bounds().expect("the focused button is on screen");
    assert!(visible.y + visible.height <= frame.height + 1.0, "{visible:?}");
    assert!(visible.height >= 10.0, "mostly, not a sliver: {visible:?}");
    assert!(s.find("Button 0").unwrap().visible_bounds().is_none(), "the top scrolled away");
    s.tap_key(named(Named::Enter));
    assert_eq!(s.into_messages().collect::<Vec<_>>(), vec![Msg::Press(19)]);
}

#[test]
fn a_hundred_thousand_rows_lay_out_and_draw_within_budget() {
    let sel = Selection::multi();
    let start = Instant::now();
    let mut s = sim(rows(100_000, &sel));
    let built = start.elapsed();
    let start = Instant::now();
    s.snapshot(&ewe::theme::current()).expect("drawn");
    let drawn = start.elapsed();
    let start = Instant::now();
    s.tap_key(named(Named::Tab));
    s.tap_key(named(Named::End));
    let scrolled = start.elapsed();
    eprintln!("100 000 rows: build+layout {built:?}, draw {drawn:?}, End key (relayout) {scrolled:?}");
    // A debug build on a loaded machine: generous, so the test says something
    // only when virtualisation is broken (every row built would take seconds).
    let budget = Duration::from_millis(1500);
    assert!(built < budget, "build + layout took {built:?}");
    assert!(drawn < budget, "draw took {drawn:?}");
    assert!(scrolled < budget, "scrolling took {scrolled:?}");
}
