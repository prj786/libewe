//! ewe Notes: notes in a list, an editor beside it, search, pinning, delete
//! with a confirmation and an undo, settings kept the ewe way. It is the
//! example a new app grows into after `cargo ewe new`:
//!
//! - [`app`]: the rail, the list, the editor, the dialog, the toasts.
//! - [`store`]: the notebook (the person's documents, in `$XDG_DATA_HOME`),
//!   a choice that follows the person (`ewe.conf`) and what this computer
//!   remembers (app state).
//! - `i18n/{en,ka}/ewe-notes.ftl`: every word on screen.

pub mod app;
pub mod store;

pub use app::{Message, Notes, Section};

/// The app's catalogues, English and Georgian.
pub fn catalogue() -> ewe::i18n::Catalogue {
    ewe::i18n::Catalogue::new("ewe-notes")
        .embed("en", include_str!("../i18n/en/ewe-notes.ftl"))
        .embed("ka", include_str!("../i18n/ka/ewe-notes.ftl"))
}

/// Install the catalogues (`main`, tests and shots call it).
pub fn i18n() {
    ewe::i18n::set_app(catalogue());
}

#[cfg(test)]
mod tests {
    #[test]
    fn georgian_has_every_message() {
        let en = ewe::i18n::message_ids(include_str!("../i18n/en/ewe-notes.ftl"));
        let ka = ewe::i18n::message_ids(include_str!("../i18n/ka/ewe-notes.ftl"));
        let missing: Vec<&String> = en.iter().filter(|id| !ka.contains(id)).collect();
        assert!(missing.is_empty(), "Georgian lacks {missing:?}");
        assert!(ewe::i18n::check(include_str!("../i18n/ka/ewe-notes.ftl")).is_ok());
    }
}
