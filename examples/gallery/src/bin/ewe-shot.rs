//! `ewe-shot` — render gallery pages headlessly to PNG, in Ewe Dark and Ewe Light.
//!
//! ```text
//! ewe-shot [--out DIR] [--width W] [--height H] [--scheme dark|light|both] [PAGE…]
//! ```
//!
//! No compositor needed: iced_test's simulator lays the page out and the
//! software renderer draws it at 2× scale. Prints one JSON object and exits 0
//! (`{"ok":true,"written":[…]}`), like every ewe tool. Tooltips and menus are
//! overlays that need a pointer, so they are not in these shots.

use std::path::PathBuf;

use ewe::app::Core;
use ewe::iced::{Settings, Size};
use ewe::tokens::Tokens;
use iced_test::Simulator;
use libewe_gallery::{Gallery, Page};

fn main() {
    let mut args = std::env::args().skip(1);
    let mut out = PathBuf::from("target/shots");
    let mut size = Size::new(1100.0, 760.0);
    let mut schemes = vec!["dark", "light"];
    let mut pages: Vec<Page> = Vec::new();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--out" => out = args.next().map(PathBuf::from).unwrap_or(out),
            "--width" => size.width = args.next().and_then(|v| v.parse().ok()).unwrap_or(size.width),
            "--height" => size.height = args.next().and_then(|v| v.parse().ok()).unwrap_or(size.height),
            "--scheme" => {
                schemes = match args.next().as_deref() {
                    Some("dark") => vec!["dark"],
                    Some("light") => vec!["light"],
                    _ => vec!["dark", "light"],
                }
            }
            slug => match Page::from_slug(slug) {
                Some(p) => pages.push(p),
                None => {
                    println!("{}", serde_json::json!({"ok": false, "error": format!("unknown page {slug:?}"), "pages": Page::ALL.iter().map(|p| p.slug()).collect::<Vec<_>>()}));
                    return;
                }
            },
        }
    }
    if pages.is_empty() {
        pages = Page::ALL.to_vec();
    }
    let _ = std::fs::create_dir_all(&out);

    let settings = Settings {
        fonts: ewe::font::FILES.iter().map(|f| std::borrow::Cow::Borrowed(*f)).collect(),
        default_font: ewe::font::SANS,
        ..Settings::default()
    };

    let mut written = Vec::new();
    let mut errors = Vec::new();
    for scheme in &schemes {
        ewe::theme::set(match *scheme {
            "light" => Tokens::ewe_light().clone(),
            _ => Tokens::ewe_dark().clone(),
        });
        for page in &pages {
            let gallery = Gallery::demo(*page);
            let core = Core::headless("ewe-gallery", "ewe Gallery", env!("CARGO_PKG_VERSION"), size);
            let mut sim = Simulator::with_size(settings.clone(), size, gallery.view(&core));
            let stem = out.join(format!("{}-{scheme}", page.slug()));
            // the simulator compares against an existing file; start clean
            for r in ["tiny-skia", "wgpu"] {
                let _ = std::fs::remove_file(out.join(format!("{}-{scheme}-{r}.png", page.slug())));
            }
            match sim.snapshot(&ewe::theme::current()).and_then(|s| s.matches_image(&stem)) {
                Ok(_) => {
                    let found = ["tiny-skia", "wgpu"]
                        .iter()
                        .map(|r| out.join(format!("{}-{scheme}-{r}.png", page.slug())))
                        .find(|p| p.exists());
                    if let Some(p) = found {
                        written.push(p.display().to_string());
                    }
                }
                Err(e) => errors.push(format!("{}-{scheme}: {e}", page.slug())),
            }
        }
    }
    println!("{}", serde_json::json!({"ok": errors.is_empty(), "written": written, "errors": errors}));
}
