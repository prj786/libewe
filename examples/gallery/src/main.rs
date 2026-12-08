//! `ewe-gallery` — run it to see every libewe component in your scheme.
//! `ewe-gallery --page=buttons` opens a page; `--page=system` shows what the
//! desktop is doing, live and read-only; `--version` prints JSON.

fn main() -> ewe::iced::Result {
    libewe_gallery::LIVE.store(true, std::sync::atomic::Ordering::SeqCst);
    ewe::app::run::<libewe_gallery::Gallery>()
}
