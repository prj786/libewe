//! System drags through a `drag_area` without a compositor: the shared hover
//! state is set by hand (`ewe::transfer::simulate_*`), a redraw runs the
//! area's sync, and the drop reaches the app with the target under it.

use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::{Mutex, Once};
use std::time::Instant;

use ewe::iced::{Event, Point, Settings, window};
use ewe::transfer::{self, Action, Payload};
use ewe::widget::{FilesDropped, card, column, container, drag_area, drop_target, list_row, scrollable};
use ewe::{Element, Renderer, Theme};
use iced_test::Simulator;

/// The hover state is process-wide: these tests take turns.
static LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, PartialEq)]
enum Msg {
    Files(FilesDropped<&'static str>),
    Press(&'static str),
}

fn sim<'a>(el: impl Into<Element<'a, Msg>>) -> Simulator<'a, Msg, Theme, Renderer> {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        ewe::theme::set(ewe::tokens::Tokens::ewe_dark().clone());
    });
    let settings = Settings {
        fonts: ewe::font::FILES.iter().map(|f| Cow::Borrowed(*f)).collect(),
        default_font: ewe::font::SANS,
        ..Settings::default()
    };
    Simulator::with_settings(settings, el)
}

/// Three folders in a scrolled list; the third is read-only.
fn view(id: window::Id) -> Element<'static, Msg> {
    let folders = column![
        drop_target(list_row("Projects").on_press(Msg::Press("Projects")), "Projects"),
        drop_target(list_row("Archive").on_press(Msg::Press("Archive")), "Archive"),
        drop_target(list_row("Shared with me").on_press(Msg::Press("Shared")), "Shared").accept(false),
        card().title("Nothing here"),
    ]
    .spacing(0.0);
    drag_area(container(scrollable(folders)).padding(0.0).width(400).height(400))
        .window(Some(id))
        .on_drop_files(Msg::Files)
        .into()
}

fn redraw(sim: &mut Simulator<'_, Msg, Theme, Renderer>) {
    let _ = sim.simulate([Event::Window(window::Event::RedrawRequested(Instant::now()))]);
}

fn row_middle(sim: &mut Simulator<'_, Msg, Theme, Renderer>, text: &str) -> Point {
    let b = sim.find(text).expect("the row").bounds();
    Point::new(b.center_x(), b.center_y())
}

#[test]
fn a_system_drop_reaches_the_app_with_the_target_under_it() {
    let _guard = LOCK.lock().unwrap();
    let id = window::Id::unique();
    let mut sim = sim(view(id));
    let at = row_middle(&mut sim, "Archive");
    let payload = Payload { paths: vec![PathBuf::from("/tmp/a.txt"), PathBuf::from("/tmp/b.txt")], text: None };
    transfer::simulate_hover(id, at, vec![transfer::URI_LIST.into()]);
    redraw(&mut sim);
    transfer::simulate_drop(id, at, payload.clone(), Action::Move);
    redraw(&mut sim);
    let messages: Vec<Msg> = sim.into_messages().collect();
    assert_eq!(
        messages,
        vec![Msg::Files(FilesDropped {
            target: Some("Archive"),
            paths: payload.paths,
            text: None,
            position: at,
            copy: false
        })]
    );
    assert!(transfer::take_drop(None).is_none(), "the area took the drop");
}

#[test]
fn a_drop_on_a_read_only_target_or_empty_space_has_no_target() {
    let _guard = LOCK.lock().unwrap();
    let id = window::Id::unique();
    let mut sim = sim(view(id));
    let at = row_middle(&mut sim, "Shared with me");
    let payload = Payload { paths: vec![PathBuf::from("/tmp/a.txt")], text: None };
    transfer::simulate_drop(id, at, payload.clone(), Action::Copy);
    redraw(&mut sim);
    let empty = Point::new(200.0, 380.0);
    transfer::simulate_drop(id, empty, payload.clone(), Action::Copy);
    redraw(&mut sim);
    let messages: Vec<Msg> = sim.into_messages().collect();
    assert_eq!(messages.len(), 2);
    assert_eq!(
        messages[0],
        Msg::Files(FilesDropped { target: None, paths: payload.paths.clone(), text: None, position: at, copy: true })
    );
    assert_eq!(
        messages[1],
        Msg::Files(FilesDropped { target: None, paths: payload.paths, text: None, position: empty, copy: true })
    );
}

#[test]
fn another_windows_drag_is_not_this_areas_business() {
    let _guard = LOCK.lock().unwrap();
    let id = window::Id::unique();
    let other = window::Id::unique();
    let mut sim = sim(view(id));
    let at = row_middle(&mut sim, "Projects");
    transfer::simulate_drop(other, at, Payload { paths: vec![PathBuf::from("/x")], text: None }, Action::Copy);
    redraw(&mut sim);
    assert!(sim.into_messages().next().is_none());
    assert!(transfer::take_drop(Some(other)).is_some(), "left for the other window");
}

#[test]
fn an_area_without_on_drop_files_ignores_system_drags() {
    let _guard = LOCK.lock().unwrap();
    let id = window::Id::unique();
    let plain: Element<'static, Msg> =
        drag_area::<&'static str, Msg>(column![drop_target(list_row("Projects"), "Projects")]).into();
    let mut sim = sim(plain);
    let at = row_middle(&mut sim, "Projects");
    transfer::simulate_drop(id, at, Payload { paths: vec![PathBuf::from("/x")], text: None }, Action::Copy);
    redraw(&mut sim);
    assert!(sim.into_messages().next().is_none());
    assert!(transfer::take_drop(None).is_some(), "left in place");
    let _ = transfer::take_drop(None);
    transfer::simulate_leave();
}
