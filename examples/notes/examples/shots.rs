//! ewe Notes' view states for screenshots:
//! `cargo run -p example-notes --example shots -- --out target/shots/notes`.

use ewe::iced::Size;
use ewe::test::shot::{Shots, State};
use ewe_notes::store::{Notebook, Prefs, ViewState};
use ewe_notes::{Notes, Section};

fn notes() -> Notes {
    ewe_notes::i18n();
    Notes::new(Notebook::demo(), Prefs::default(), ViewState { open: Some(1), ..ViewState::default() })
}

fn main() {
    Shots::<Notes>::new()
        .size(Size::new(1100.0, 700.0))
        .golden_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden"))
        .state("notes", notes)
        .state("search", || notes().with_query("tbilisi"))
        .state("empty", || {
            ewe_notes::i18n();
            Notes::new(Notebook::default(), Prefs::default(), ViewState::default())
        })
        .state("delete", || notes().asking_to_delete())
        .state("settings", || notes().with_section(Section::Settings))
        .push(State::new("narrow", notes).size(Size::new(640.0, 700.0)))
        .run()
}
