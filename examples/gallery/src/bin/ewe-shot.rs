//! `ewe-shot` — render gallery pages headlessly to PNG, in Ewe Dark and Ewe
//! Light, and check them against the golden hashes in
//! `examples/gallery/tests/golden`.
//!
//! ```text
//! ewe-shot [--out DIR] [--width W] [--height H] [--scheme dark|light|both]
//!          [--click TEXT]… [--key NAME]… [--point X,Y]… [--tag NAME]
//!          [--check DIR] [--update] [--list] [PAGE…]
//! ```
//!
//! No compositor needed: iced_test's simulator lays the page out and the
//! software renderer draws it at 2× scale. Prints one JSON object and exits 0
//! (`{"ok":true,"written":[…]}`), like every ewe tool. The runner is
//! `ewe::test::shot`, the same one `cargo ewe shot` uses for any app; its docs
//! explain the steps (`--click`, `--key`, `--point`) and the goldens:
//!
//! ```text
//! ewe-shot --check examples/gallery/tests/golden   # compare (CI does this)
//! ewe-shot --update                                 # rewrite after a look changed on purpose
//! ```

use ewe::iced::Size;
use ewe::test::shot::{Shots, State};
use libewe_gallery::{Gallery, Page};

fn main() {
    let mut shots = Shots::<Gallery>::new()
        .size(Size::new(1100.0, 760.0))
        .golden_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden"));
    for page in Page::ALL.iter().copied() {
        shots = match page {
            // the shell parts are one tall page: the bar, then two columns
            Page::Shell => {
                shots.push(State::new(page.slug(), move || Gallery::demo(page)).size(Size::new(1100.0, 1560.0)))
            }
            _ => shots.state(page.slug(), move || Gallery::demo(page)),
        };
    }
    shots.run()
}
