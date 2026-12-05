//! `ewe-gallery` — run it to see every libewe component in your scheme.
//! `ewe-gallery --page=buttons` opens a page; `--version` prints JSON.

fn main() -> ewe::iced::Result {
    ewe::app::run::<libewe_gallery::Gallery>()
}
