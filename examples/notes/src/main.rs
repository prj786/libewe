//! ewe Notes, a small real libewe app. `cargo run -p example-notes`;
//! `ewe-notes --version` prints JSON.

fn main() -> ewe::iced::Result {
    ewe_notes::i18n();
    ewe::app::run::<ewe_notes::Notes>()
}
