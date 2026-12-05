//! ewe Notes under `ewe::test`: clicks, keys and what the view shows after
//! an update. No task runs, so nothing is written anywhere.

use ewe::app::App;
use ewe::test::{self, Named};
use ewe_notes::app::TITLE_FIELD;
use ewe_notes::store::{Notebook, Prefs, ViewState};
use ewe_notes::{Message, Notes, Section};

/// The demo notebook with "Shopping" (note 1) open.
fn notes() -> Notes {
    ewe_notes::i18n();
    Notes::new(Notebook::demo(), Prefs::default(), ViewState { open: Some(1), ..ViewState::default() })
}

#[test]
fn a_click_on_a_note_opens_it() {
    let pin = test::dark();
    let (app, core) = (notes(), test::core::<Notes>());
    let mut ui = pin.app(&app, &core);
    ui.click_text("Ideas");
    assert!(matches!(ui.messages()[..], [Message::Open(2)]));
}

#[test]
fn search_narrows_the_list() {
    let pin = test::dark();
    let (app, core) = (notes().with_query("tbilisi"), test::core::<Notes>());
    let mut ui = pin.app(&app, &core);
    assert!(ui.has_text("Trip to Tbilisi"));
    assert!(!ui.has_text("Ideas"));
}

#[test]
fn typing_a_title_edits_the_open_note() {
    let pin = test::dark();
    let (app, core) = (notes(), test::core::<Notes>());
    let mut ui = pin.app(&app, &core);
    ui.click_id(TITLE_FIELD);
    ui.type_text("!");
    let messages = ui.messages();
    assert!(matches!(messages.last(), Some(Message::Title(t)) if t.contains('!')), "{messages:?}");
}

#[test]
fn the_delete_dialog_answers_esc_and_delete() {
    let pin = test::dark();
    let (app, core) = (notes().asking_to_delete(), test::core::<Notes>());
    let mut ui = pin.app(&app, &core);
    assert!(ui.has_text("Delete this note?"));
    ui.press(Named::Escape);
    ui.click_text("Delete");
    let messages = ui.messages();
    assert!(matches!(messages[..], [Message::CancelDelete, Message::Delete]), "{messages:?}");
}

#[test]
fn delete_then_undo_brings_the_note_back() {
    let (mut app, core) = (notes(), test::core::<Notes>());
    let _ = app.update(&core, Message::Delete);
    assert!(app.book().get(1).is_none());
    let removed = Notebook::demo().get(1).cloned().expect("note 1");
    let _ = app.update(&core, Message::Undo(removed.clone()));
    assert_eq!(app.book().get(1), Some(&removed));
}

#[test]
fn the_rail_reaches_settings() {
    let pin = test::dark();
    let (app, core) = (notes(), test::core::<Notes>());
    let mut ui = pin.app(&app, &core);
    ui.click_text("Settings");
    assert!(matches!(ui.messages()[..], [Message::Go(Section::Settings)]));
}

#[test]
fn georgian_reads_georgian() {
    let pin = test::dark();
    test::language("ka");
    let (app, core) = (notes(), test::core::<Notes>());
    let mut ui = pin.app(&app, &core);
    assert!(ui.has_text("ყველა ჩანაწერი"));
}
