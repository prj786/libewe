//! `ewe-shot` — render gallery pages headlessly to PNG, in Ewe Dark and Ewe Light.
//!
//! ```text
//! ewe-shot [--out DIR] [--width W] [--height H] [--scheme dark|light|both]
//!          [--click TEXT]… [--key NAME]… [--point X,Y]… [--tag NAME] [PAGE…]
//! ```
//!
//! No compositor needed: iced_test's simulator lays the page out and the
//! software renderer draws it at 2× scale. Prints one JSON object and exits 0
//! (`{"ok":true,"written":[…]}`), like every ewe tool.
//!
//! **Steps** run before the shot, in order, so overlays can be shot open:
//! `--click Options` clicks the widget showing that text (a menu opens),
//! `--key ArrowDown` taps a key (`Tab`, `Enter`, `Escape`, `Space`, arrows,
//! `PageUp`/`PageDown`, `Home`/`End`, or one character), `--point 400,300`
//! moves the pointer (hover looks; tooltips need a delay and don't show).
//! A step that sends gallery messages (opening a dialog, pushing a toast) is
//! applied to the gallery and the view rebuilt; steps that only change widget
//! state (an open menu) are replayed on the rebuilt view. `--tag menu` names
//! the files `PAGE-menu-SCHEME-….png`.

use std::path::PathBuf;

use ewe::app::Core;
use ewe::iced::keyboard::{self, key::Named};
use ewe::iced::{Point, Settings, Size};
use ewe::tokens::Tokens;
use iced_test::Simulator;
use libewe_gallery::{Gallery, Message, Page};

#[derive(Debug, Clone)]
enum Step {
    Click(String),
    Key(String),
    Point(Point),
}

fn key(name: &str) -> keyboard::Key {
    let named = match name {
        "Tab" => Named::Tab,
        "Enter" => Named::Enter,
        "Escape" | "Esc" => Named::Escape,
        "Space" => Named::Space,
        "ArrowDown" | "Down" => Named::ArrowDown,
        "ArrowUp" | "Up" => Named::ArrowUp,
        "ArrowLeft" | "Left" => Named::ArrowLeft,
        "ArrowRight" | "Right" => Named::ArrowRight,
        "PageUp" => Named::PageUp,
        "PageDown" => Named::PageDown,
        "Home" => Named::Home,
        "End" => Named::End,
        "Backspace" => Named::Backspace,
        other => return keyboard::Key::Character(other.into()),
    };
    keyboard::Key::Named(named)
}

/// The gallery's view as the runtime shows it: inside a focus scope (Tab, Escape).
fn build<'a>(g: &'a Gallery, core: &'a Core) -> ewe::Element<'a, Message> {
    ewe::focus::scope(g.view(core)).into()
}

type Sim<'a> = Simulator<'a, Message, ewe::Theme, ewe::Renderer>;

fn apply(sim: &mut Sim<'_>, step: &Step) -> Result<(), String> {
    match step {
        Step::Click(text) => sim.click(text.as_str()).map(|_| ()).map_err(|e| format!("click {text:?}: {e}")),
        Step::Key(name) => {
            let _ = sim.tap_key(key(name));
            Ok(())
        }
        Step::Point(p) => {
            sim.point_at(*p);
            Ok(())
        }
    }
}

fn main() {
    // one JSON object and exit 0, whatever happens — a panic in a page's
    // layout must not turn into exit 101 with nothing on stdout
    let report = match std::panic::catch_unwind(run) {
        Ok(report) => report,
        Err(e) => {
            let why = e
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_else(|| "panic".to_string());
            serde_json::json!({"ok": false, "error": why, "written": [], "steps": [], "errors": [why]})
        }
    };
    println!("{report}");
}

fn run() -> serde_json::Value {
    let mut args = std::env::args().skip(1);
    let mut out = PathBuf::from("target/shots");
    let mut size = Size::new(1100.0, 760.0);
    let mut schemes = vec!["dark", "light"];
    let mut pages: Vec<Page> = Vec::new();
    let mut steps: Vec<Step> = Vec::new();
    let mut tag: Option<String> = None;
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
            "--click" => steps.extend(args.next().map(Step::Click)),
            "--key" => steps.extend(args.next().map(Step::Key)),
            "--point" => steps.extend(args.next().and_then(|v| {
                let (x, y) = v.split_once(',')?;
                Some(Step::Point(Point::new(x.trim().parse().ok()?, y.trim().parse().ok()?)))
            })),
            "--tag" => tag = args.next(),
            slug => match Page::from_slug(slug) {
                Some(p) => pages.push(p),
                None => {
                    return serde_json::json!({"ok": false, "error": format!("unknown page {slug:?}"), "pages": Page::ALL.iter().map(|p| p.slug()).collect::<Vec<_>>()});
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
        let mut tokens = match *scheme {
            "light" => Tokens::ewe_light().clone(),
            _ => Tokens::ewe_dark().clone(),
        };
        // a still shows things where they settle: no half-faded toast, no
        // sheet mid-slide
        tokens.motion.reduce_motion = true;
        ewe::theme::set(tokens);
        for page in &pages {
            let name = match &tag {
                Some(t) => format!("{}-{t}-{scheme}", page.slug()),
                None => format!("{}-{scheme}", page.slug()),
            };
            let mut gallery = Gallery::demo(*page);
            let core = Core::headless("ewe-gallery", "ewe Gallery", env!("CARGO_PKG_VERSION"), size);

            let mut pending: Vec<&Step> = Vec::new();
            for step in &steps {
                let messages: Vec<Message> = {
                    let mut sim = Simulator::with_size(settings.clone(), size, build(&gallery, &core));
                    for p in &pending {
                        let _ = apply(&mut sim, p);
                    }
                    if let Err(e) = apply(&mut sim, step) {
                        errors.push(format!("{name}: {e}"));
                    }
                    sim.into_messages().collect()
                };
                if messages.is_empty() {
                    pending.push(step);
                } else {
                    for m in messages {
                        gallery.update(m);
                    }
                    pending.clear();
                }
            }

            let mut sim = Simulator::with_size(settings.clone(), size, build(&gallery, &core));
            for p in &pending {
                let _ = apply(&mut sim, p);
            }
            let stem = out.join(&name);
            // the simulator compares against an existing file; start clean
            for r in ["tiny-skia", "wgpu"] {
                let _ = std::fs::remove_file(out.join(format!("{name}-{r}.png")));
            }
            match sim.snapshot(&ewe::theme::current()).and_then(|s| s.matches_image(&stem)) {
                Ok(_) => {
                    let found = ["tiny-skia", "wgpu"]
                        .iter()
                        .map(|r| out.join(format!("{name}-{r}.png")))
                        .find(|p| p.exists());
                    if let Some(p) = found {
                        written.push(p.display().to_string());
                    }
                }
                Err(e) => errors.push(format!("{name}: {e}")),
            }
        }
    }
    let steps: Vec<String> = steps.iter().map(|s| format!("{s:?}")).collect();
    serde_json::json!({"ok": errors.is_empty(), "written": written, "steps": steps, "errors": errors})
}
