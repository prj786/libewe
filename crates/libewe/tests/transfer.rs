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

// ---------------------------------------------------------------------------
// Handing a files drag to the system
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum DragMsg {
    Drag(Option<&'static str>),
    Drop(ewe::widget::Dropped<&'static str>),
    Files(FilesDropped<&'static str>),
}

/// A row carrying a file and a folder, in an area that takes system drops:
/// a drag out is handed to the system the moment it begins.
fn files_view(id: window::Id) -> Element<'static, DragMsg> {
    use ewe::widget::drag_source;
    let rows = column![
        drag_source(list_row("report.pdf"), "report").preview("file-text", "report.pdf").files([PathBuf::from("/r")]),
        container(list_row("Projects")).padding(40.0),
        drop_target(list_row("Archive"), "Archive"),
    ]
    .spacing(0.0);
    drag_area(container(rows).padding(0.0).width(400).height(400))
        .window(Some(id))
        .on_drag(DragMsg::Drag)
        .on_drop(DragMsg::Drop)
        .on_drop_files(DragMsg::Files)
        .into()
}

fn drag_sim<'a>(el: impl Into<Element<'a, DragMsg>>) -> Simulator<'a, DragMsg, Theme, Renderer> {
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

fn redraw_d(sim: &mut Simulator<'_, DragMsg, Theme, Renderer>) {
    let _ = sim.simulate([Event::Window(window::Event::RedrawRequested(Instant::now()))]);
}

fn middle(sim: &mut Simulator<'_, DragMsg, Theme, Renderer>, text: &str) -> Point {
    let b = sim.find(text).expect("the row").bounds();
    Point::new(b.center_x(), b.center_y())
}

/// Press the file row and move far enough for a drag.
fn begin(sim: &mut Simulator<'_, DragMsg, Theme, Renderer>) -> Point {
    use ewe::iced::mouse;
    let file = middle(sim, "report.pdf");
    let away = Point::new(file.x, file.y + 60.0);
    sim.point_at(file);
    let _ = sim.simulate([Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))]);
    sim.point_at(away);
    let _ = sim.simulate([Event::Mouse(mouse::Event::CursorMoved { position: away })]);
    away
}

#[test]
fn a_handover_the_system_refuses_leaves_the_drag_in_app() {
    use ewe::iced::mouse;
    let _guard = LOCK.lock().unwrap();
    transfer::simulate_worker(true);
    let id = window::Id::unique();
    let mut sim = drag_sim(files_view(id));
    begin(&mut sim);
    assert_eq!(transfer::handover(), Some(transfer::Handover::Pending), "asked for");
    // while the compositor has not answered the drag is announced to no one
    redraw_d(&mut sim);
    // it could not start (the button was already up, say): the drag goes on
    // in-app and is announced now
    transfer::simulate_handover(transfer::Handover::Ended(transfer::DragOutcome::Unavailable));
    redraw_d(&mut sim);
    let archive = middle(&mut sim, "Archive");
    sim.point_at(archive);
    let _ = sim.simulate([Event::Mouse(mouse::Event::CursorMoved { position: archive })]);
    let _ = sim.simulate([Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))]);
    transfer::simulate_worker(false);
    let messages: Vec<DragMsg> = sim.into_messages().collect();
    assert_eq!(
        messages,
        vec![
            DragMsg::Drag(Some("report")),
            DragMsg::Drop(ewe::widget::Dropped { source: "report", target: "Archive", copy: false }),
            DragMsg::Drag(None),
        ]
    );
}

#[test]
fn a_handover_the_system_took_ends_the_in_app_drag_quietly() {
    use ewe::iced::mouse;
    let _guard = LOCK.lock().unwrap();
    transfer::simulate_worker(true);
    let id = window::Id::unique();
    let mut sim = drag_sim(files_view(id));
    begin(&mut sim);
    redraw_d(&mut sim);
    transfer::simulate_handover(transfer::Handover::Started);
    redraw_d(&mut sim);
    // the pointer is the system's now; a late release here is nobody's drop
    let archive = middle(&mut sim, "Archive");
    sim.point_at(archive);
    let _ = sim.simulate([Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))]);
    transfer::simulate_worker(false);
    let messages: Vec<DragMsg> = sim.into_messages().collect();
    assert!(messages.is_empty(), "never announced, never dropped in-app: {messages:?}");
}

#[test]
fn a_release_while_the_handover_is_pending_is_an_in_app_drop() {
    use ewe::iced::mouse;
    let _guard = LOCK.lock().unwrap();
    transfer::simulate_worker(true);
    let id = window::Id::unique();
    let mut sim = drag_sim(files_view(id));
    begin(&mut sim);
    // the compositor has not taken the pointer (it still reaches us): the
    // drop is ours
    let archive = middle(&mut sim, "Archive");
    sim.point_at(archive);
    let _ = sim.simulate([Event::Mouse(mouse::Event::CursorMoved { position: archive })]);
    let _ = sim.simulate([Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))]);
    transfer::simulate_worker(false);
    let messages: Vec<DragMsg> = sim.into_messages().collect();
    assert_eq!(
        messages,
        vec![DragMsg::Drop(ewe::widget::Dropped { source: "report", target: "Archive", copy: false })],
        "no on_drag pair: the drag was never announced"
    );
}
