//! Translations for libewe apps: Fluent catalogues, the machine's language,
//! [`tr!`](crate::tr).
//!
//! The mechanism lives in `ewe_desktop::i18n` (no UI toolkit); this module adds
//! libewe's own catalogue (`libewe-cancel`, `libewe-open-file` … in
//! `crates/libewe/i18n/<lang>/libewe.ftl`, English and Georgian) and registers
//! it the first time anything is translated.
//!
//! An app embeds its catalogue and installs it before [`crate::app::run`]:
//!
//! ```ignore
//! fn main() -> iced::Result {
//!     ewe::i18n::set_app(ewe::i18n::Catalogue::new("ewe-files-app")
//!         .embed("en", include_str!("../i18n/en/ewe-files-app.ftl"))
//!         .embed("ka", include_str!("../i18n/ka/ewe-files-app.ftl")));
//!     ewe::app::run::<Files>()
//! }
//! // in a view:
//! // button(ewe::tr!("files-new-folder"))
//! // caption(ewe::tr!("files-selected", count = self.selected.len()))
//! ```
//!
//! The display language is the machine's locale (Settings → Language,
//! `localectl`), never `ewe.conf`. Georgian text draws in Noto Sans Georgian
//! (Geist has no Georgian; the system fallback picks it up), and is never
//! uppercased — the `overline` style spaces letters instead.

use std::sync::Once;

pub use ewe_desktop::i18n::{
    Arg, Args, Catalogue, FALLBACK, Localizer, check, is_registered, language, localizer, message_ids, register,
    set_app, set_languages,
};

/// libewe's English catalogue (the source of every other language).
pub const EN: &str = include_str!("../i18n/en/libewe.ftl");
/// libewe's Georgian catalogue.
pub const KA: &str = include_str!("../i18n/ka/libewe.ftl");

/// libewe's own catalogue (domain `libewe`).
pub fn catalogue() -> Catalogue {
    Catalogue::new("libewe").embed("en", EN).embed("ka", KA)
}

/// Register libewe's catalogue (once; [`tr`] does it on first use, the
/// runtime at start).
pub fn init() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| register(catalogue()));
}

/// A message from the app's catalogue, then libewe's; the id when missing.
pub fn tr(id: &str) -> String {
    init();
    ewe_desktop::i18n::tr(id)
}

/// [`tr`] with arguments.
pub fn tr_args(id: &str, args: &Args) -> String {
    init();
    ewe_desktop::i18n::tr_args(id, args)
}

/// `ewe::tr!("id")` · `ewe::tr!("id", count = n, name = "Ana")`: a translated
/// string from the app's catalogue, then libewe's, English as the fallback.
#[macro_export]
macro_rules! tr {
    ($id:expr $(,)?) => {
        $crate::i18n::tr($id)
    };
    ($id:expr, $($name:ident = $value:expr),+ $(,)?) => {{
        let mut args = $crate::i18n::Args::new();
        $( args.set(stringify!($name), $value); )+
        $crate::i18n::tr_args($id, &args)
    }};
}

/// The words libewe's widgets and dialogs still say in English in code, and
/// the catalogue ids that replace them. A widget that shows one of these
/// texts by default should take it from [`tr`] (`widget/*` is owned by the
/// component work; this list is the hand-over).
pub const TO_MOVE: &[(&str, &str)] = &[
    // in the code today
    ("widget/shell.rs header_bar: the back button's label/tooltip \"Back\"", "libewe-back"),
    // components still being built: take these ids from the start
    ("search fields: the placeholder \"Search\"", "libewe-search"),
    ("dialogs and sheets: \"Cancel\" / \"Close\" / \"OK\" / \"Done\"", "libewe-cancel / -close / -ok / -done"),
    ("password fields: the reveal button", "libewe-show-password / libewe-hide-password"),
    ("text fields and editors: the context menu", "libewe-copy / -cut / -paste / -select-all / -undo / -redo"),
    ("empty, loading and error states: \"Loading…\", \"Try again\"", "libewe-loading / libewe-retry"),
    ("overflow menus: \"More\"", "libewe-more"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogues_parse_and_match() {
        assert!(check(EN).is_ok(), "{:?}", check(EN));
        assert!(check(KA).is_ok(), "{:?}", check(KA));
        let en = message_ids(EN);
        let ka = message_ids(KA);
        assert!(en.iter().all(|id| id.starts_with("libewe-")));
        let missing: Vec<&String> = en.iter().filter(|id| !ka.contains(id)).collect();
        assert!(missing.is_empty(), "Georgian lacks {missing:?}");
        let extra: Vec<&String> = ka.iter().filter(|id| !en.contains(id)).collect();
        assert!(extra.is_empty(), "Georgian has ids English does not: {extra:?}");
    }

    #[test]
    fn georgian_and_english_resolve() {
        let ka = ewe_desktop::locale::Locale::parse("ka_GE.UTF-8").unwrap();
        let l = Localizer::with_dirs(&catalogue().files(false), &[ka], &[]);
        assert_eq!(l.get("libewe-cancel").as_deref(), Some("გაუქმება"));
        assert_eq!(l.get_args("libewe-items", &Args::new().with("count", 3)).as_deref(), Some("3 ელემენტი"));
        let en = Localizer::with_dirs(&catalogue().files(false), &[], &[]);
        assert_eq!(en.get("libewe-open-file").as_deref(), Some("Open file"));
        assert_eq!(en.get_args("libewe-items", &Args::new().with("count", 1)).as_deref(), Some("One item"));
        // through the registry: libewe registers itself on first use
        assert!(!crate::tr!("libewe-close").is_empty());
        assert!(is_registered("libewe"));
    }
}
