//! Testing ewe apps without a screen: `iced_test`'s simulator with the ewe
//! fonts, a pinned scheme and the runtime's focus scope, plus golden
//! screenshots.
//!
//! Turn it on for tests only, in `[dev-dependencies]` (examples and tests
//! get it, the app binary does not):
//!
//! ```toml
//! [dev-dependencies]
//! libewe = { git = "https://github.com/prj786/libewe", features = ["test-utils"] }
//! ```
//!
//! ```ignore
//! use ewe::test::{self, Named};
//!
//! #[test]
//! fn enter_on_the_first_rail_item_opens_home() {
//!     let app = MyApp::new(Prefs::default());
//!     let core = test::core::<MyApp>();
//!     // pin the scheme first, then build the view: sizes and some colours are
//!     // read while the view is built
//!     let mut ui = test::dark().app(&app, &core);
//!     ui.tab();
//!     ui.press(Named::Enter);
//!     assert_eq!(ui.messages(), vec![Message::Go(Page::Home)]);
//! }
//! ```
//!
//! - [`simulator`] / [`app`]: a [`Ui`] around a view, inside a
//!   [`focus::scope`](crate::focus::scope) like the runtime puts every view,
//!   with Geist and Lucide loaded and the software renderer (`tiny-skia`).
//! - [`dark`] / [`light`]: pin Ewe Dark or Ewe Light (Reduce motion on, so
//!   nothing is caught mid-fade) and English **before** the view is built,
//!   then call [`Pinned::simulator`] or [`Pinned::app`]. The pin also keeps
//!   tests running in parallel from switching the scheme under you until the
//!   [`Ui`] (or the [`Pinned`] guard) is dropped. [`language`] shows another
//!   language for the rest of the pin.
//! - [`Ui`]: [`click_text`](Ui::click_text), [`click_id`](Ui::click_id),
//!   [`type_text`](Ui::type_text), [`tab`](Ui::tab), [`press`](Ui::press),
//!   [`has_text`](Ui::has_text), [`messages`](Ui::messages),
//!   [`snapshot`](Ui::snapshot), [`assert_golden`](Ui::assert_golden).
//! - [`shot`]: the screenshot runner behind `ewe-shot` and `cargo ewe shot`:
//!   named view states of an app, rendered in both schemes, written as PNGs
//!   and checked against golden hashes.
//!
//! **Golden screenshots** are SHA-256 hashes of a frame's pixels, one file per
//! shot, scheme and renderer: `tests/golden/<shot>-<scheme>-tiny-skia.sha256`
//! (the format `iced_test`'s `matches_hash` reads). Hashes, not PNGs, are
//! committed: they are tiny and a change shows up as one line. When a look
//! changes on purpose, rewrite them (`cargo ewe shot --update`, or
//! `EWE_UPDATE_GOLDENS=1 cargo test`) and look at the PNGs before you commit.
//!
//! The simulator never runs `Task`s: an update that returns one is tested by
//! the message that asked for it. libewe's tasks (`set_conf`, `open`, the
//! dialogs) and `ewe::desktop::blocking` start nothing until they run, so a
//! test may call `update` freely; `ewe::desktop::unblock` starts at once —
//! keep it out of `update`. Nothing here reads or writes the person's
//! `~/.config`.

use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, Once};
use std::thread::ThreadId;

use iced::event::Status;
use iced::keyboard::{self, Modifiers};
use iced::{Event, Point, Size};

pub use iced::keyboard::Key;
pub use iced::keyboard::key::Named;
pub use iced_test::{Error, Simulator};

use crate::app::{App, Core};
use crate::theme::{self, Theme};
use crate::tokens::Tokens;
use crate::{Element, Renderer};

pub mod shot;

/// The size a test window has unless asked otherwise: an ewe app's default
/// window (960 × 640).
pub const SIZE: Size = Size::new(960.0, 640.0);

/// The renderers a snapshot can come from, as they tag file names.
pub const RENDERERS: [&str; 2] = ["tiny-skia", "wgpu"];

/// Set this to `1` to rewrite golden hashes instead of comparing them
/// ([`Ui::assert_golden`]).
pub const UPDATE_ENV: &str = "EWE_UPDATE_GOLDENS";

// ---------------------------------------------------------------------------
// Schemes
// ---------------------------------------------------------------------------

/// A built-in scheme a test draws with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Scheme {
    /// Ewe Dark, the default.
    #[default]
    Dark,
    /// Ewe Light.
    Light,
}

impl Scheme {
    /// Both, dark first: what every look is checked in.
    pub const BOTH: [Scheme; 2] = [Scheme::Dark, Scheme::Light];

    /// `"dark"` or `"light"`, as file names use it.
    pub fn slug(self) -> &'static str {
        match self {
            Scheme::Dark => "dark",
            Scheme::Light => "light",
        }
    }

    /// `"dark"` / `"light"` (also `"ewe-dark"` / `"ewe-light"`).
    pub fn from_slug(s: &str) -> Option<Scheme> {
        match s {
            "dark" | "ewe-dark" => Some(Scheme::Dark),
            "light" | "ewe-light" => Some(Scheme::Light),
            _ => None,
        }
    }

    /// The scheme's tokens as tests use them: the built-in set with Reduce
    /// motion on, so a still shows things where they settle.
    pub fn tokens(self) -> Tokens {
        let mut tokens = match self {
            Scheme::Dark => Tokens::ewe_dark().clone(),
            Scheme::Light => Tokens::ewe_light().clone(),
        };
        tokens.motion = tokens.motion.still();
        tokens
    }
}

impl std::fmt::Display for Scheme {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.slug())
    }
}

// One test at a time may hold a scheme. The lock is per thread and re-entrant:
// a test may pin Dark, then Light, without dropping the first guard.
struct SchemeLock {
    owner: Mutex<(Option<ThreadId>, usize)>,
    free: Condvar,
}

static LOCK: SchemeLock = SchemeLock { owner: Mutex::new((None, 0)), free: Condvar::new() };

impl SchemeLock {
    fn acquire(&self) {
        let me = std::thread::current().id();
        let mut owner = self.owner.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            match owner.0 {
                None => {
                    *owner = (Some(me), 1);
                    return;
                }
                Some(o) if o == me => {
                    owner.1 += 1;
                    return;
                }
                Some(_) => owner = self.free.wait(owner).unwrap_or_else(|e| e.into_inner()),
            }
        }
    }

    /// Let go of one hold. `last` runs before the last one is let go, while
    /// no other test can pin yet (it puts the language back).
    fn release(&self, last: impl FnOnce()) {
        let mut owner = self.owner.lock().unwrap_or_else(|e| e.into_inner());
        if owner.1 == 1 {
            last();
        }
        owner.1 = owner.1.saturating_sub(1);
        if owner.1 == 0 {
            owner.0 = None;
            self.free.notify_all();
        }
    }

    fn held_here(&self) -> bool {
        let owner = self.owner.lock().unwrap_or_else(|e| e.into_inner());
        owner.0 == Some(std::thread::current().id())
    }
}

/// A scheme pinned for this test. While it lives, other tests that pin wait;
/// drop it (or the [`Ui`] it went into) to let them run.
#[must_use = "the scheme is only pinned while the guard lives"]
pub struct Pinned {
    scheme: Scheme,
    // released on the thread that took it
    _not_send: PhantomData<*const ()>,
}

impl std::fmt::Debug for Pinned {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pinned").field("scheme", &self.scheme).finish()
    }
}

impl Drop for Pinned {
    fn drop(&mut self) {
        LOCK.release(|| {
            if LANGUAGE_CHANGED.swap(false, Ordering::Relaxed) {
                english();
            }
        });
    }
}

/// Make `scheme` the active theme (Reduce motion on) and keep it until the
/// guard drops. Pin **before** building the view. Tests read English unless
/// they ask for another [`language`].
pub fn pin(scheme: Scheme) -> Pinned {
    LOCK.acquire();
    default_language();
    theme::set(scheme.tokens());
    Pinned { scheme, _not_send: PhantomData }
}

static LANGUAGE_CHANGED: AtomicBool = AtomicBool::new(false);

fn english() {
    crate::i18n::set_languages(Some(crate::desktop::locale::Locale::parse("en").into_iter().collect()));
}

fn default_language() {
    static ENGLISH: Once = Once::new();
    ENGLISH.call_once(english);
}

/// Show the app in another language (`"ka"`) for the rest of this pin, then
/// English again. Hold a pin while you do: the language is process-wide, like
/// the scheme.
pub fn language(tag: &str) {
    default_language();
    LANGUAGE_CHANGED.store(true, Ordering::Relaxed);
    crate::i18n::set_languages(Some(crate::desktop::locale::Locale::parse(tag).into_iter().collect()));
}

/// Pin Ewe Dark: `ewe::test::dark().app(&app, &core)`.
pub fn dark() -> Pinned {
    pin(Scheme::Dark)
}

/// Pin Ewe Light: `ewe::test::light().app(&app, &core)`.
pub fn light() -> Pinned {
    pin(Scheme::Light)
}

impl Pinned {
    /// Which scheme is pinned.
    pub fn scheme(&self) -> Scheme {
        self.scheme
    }

    /// A [`Ui`] for `element` in a [`SIZE`] window, drawn in this scheme. The
    /// guard moves into the `Ui`.
    pub fn simulator<'a, Message: 'a>(self, element: impl Into<Element<'a, Message>>) -> Ui<'a, Message> {
        Ui::build(SIZE, element.into(), Some(self))
    }

    /// [`Pinned::simulator`] in a window of `size`.
    pub fn simulator_sized<'a, Message: 'a>(
        self,
        size: Size,
        element: impl Into<Element<'a, Message>>,
    ) -> Ui<'a, Message> {
        Ui::build(size, element.into(), Some(self))
    }

    /// A [`Ui`] for an app's view.
    pub fn app<'a, A: App>(self, app: &'a A, core: &'a Core) -> Ui<'a, A::Message> {
        Ui::build(core.window_size, app.view(core), Some(self))
    }
}

// ---------------------------------------------------------------------------
// Building a Ui
// ---------------------------------------------------------------------------

/// The settings every ewe simulator uses: the embedded faces (Geist, Geist
/// Mono, Lucide), Geist as the default font. The first call also picks the
/// software renderer (`ICED_TEST_BACKEND=tiny-skia`) unless the environment
/// already chose one, so screenshots look the same on every machine, and
/// English, whatever the machine's language.
pub fn settings() -> iced::Settings {
    default_language();
    static BACKEND: Once = Once::new();
    BACKEND.call_once(|| {
        if std::env::var_os("ICED_TEST_BACKEND").is_none() {
            // SAFETY: set once, before this process creates any renderer
            // through this module; tests that make their own renderer set the
            // same value the same way.
            unsafe { std::env::set_var("ICED_TEST_BACKEND", "tiny-skia") };
        }
    });
    iced::Settings {
        fonts: crate::font::FILES.iter().map(|f| std::borrow::Cow::Borrowed(*f)).collect(),
        default_font: crate::font::SANS,
        ..iced::Settings::default()
    }
}

/// A core for tests and screenshots: the app's id, name and version, a
/// [`SIZE`] window, no arguments.
pub fn core<A: App>() -> Core {
    core_sized::<A>(SIZE)
}

/// [`core()`] with a window of `size` (below 720px wide the rail folds).
pub fn core_sized<A: App>(size: Size) -> Core {
    Core::headless(A::ID, A::NAME, A::VERSION, size)
}

/// A [`Ui`] for `element` in a [`SIZE`] window. Draws in Ewe Dark unless this
/// test already pinned a scheme. The element was built before this call, so
/// for pixel work pin first: `ewe::test::dark().simulator(view)`.
pub fn simulator<'a, Message: 'a>(element: impl Into<Element<'a, Message>>) -> Ui<'a, Message> {
    simulator_sized(SIZE, element)
}

/// [`simulator`] in a window of `size`.
pub fn simulator_sized<'a, Message: 'a>(size: Size, element: impl Into<Element<'a, Message>>) -> Ui<'a, Message> {
    let pin = if LOCK.held_here() { None } else { Some(pin(Scheme::Dark)) };
    Ui::build(size, element.into(), pin)
}

/// A [`Ui`] for an app's view, in its core's window size. See [`simulator`]
/// about pinning.
pub fn app<'a, A: App>(app: &'a A, core: &'a Core) -> Ui<'a, A::Message> {
    simulator_sized(core.window_size, app.view(core))
}

// ---------------------------------------------------------------------------
// The Ui
// ---------------------------------------------------------------------------

/// A view under test: find text, click, type, press keys, read the messages
/// it sent, take screenshots.
pub struct Ui<'a, Message> {
    sim: Simulator<'a, Message, Theme, Renderer>,
    // after `sim`: the scheme stays pinned until the simulator is gone
    _pin: Option<Pinned>,
}

impl<'a, Message: 'a> Ui<'a, Message> {
    fn build(size: Size, element: Element<'a, Message>, pin: Option<Pinned>) -> Self {
        let sim = Simulator::with_size(settings(), size, crate::focus::scope(element));
        Ui { sim, _pin: pin }
    }

    /// Is there a widget showing `text`? A `text`, a field's value, or rich
    /// text ([`crate::widget::rich_text()`]: its whole line or any one span —
    /// "Sam" in "**Sam** · 4 min ago", a toast's bold part). The words must
    /// match exactly.
    pub fn has_text(&mut self, text: &str) -> bool {
        self.sim.find(text).is_ok()
    }

    /// Click the widget showing `text` (a button's label, a row's title).
    ///
    /// # Panics
    /// When nothing shows that text, or it is scrolled out of sight: a test
    /// that clicks what isn't there has already failed.
    pub fn click_text(&mut self, text: &str) {
        if let Err(e) = self.try_click_text(text) {
            panic!("click_text({text:?}): {e}");
        }
    }

    /// [`Ui::click_text`] without the panic.
    pub fn try_click_text(&mut self, text: &str) -> Result<(), Error> {
        self.sim.click(text).map(|_| ())
    }

    /// Click the widget with this id (`text_field(..).id("name")`): the way to
    /// focus an empty field, which shows no text to click.
    ///
    /// # Panics
    /// When no widget has the id.
    pub fn click_id(&mut self, id: impl Into<iced::widget::Id>) {
        let id = id.into();
        if let Err(e) = self.sim.click(id.clone()) {
            panic!("click_id({id:?}): {e}");
        }
    }

    /// Type `text` into whatever has keyboard focus (click a field or [`Ui::tab`]
    /// to it first).
    pub fn type_text(&mut self, text: &str) -> Status {
        self.sim.typewrite(text)
    }

    /// Tab: focus the next control.
    pub fn tab(&mut self) -> Status {
        self.sim.tap_key(Key::Named(Named::Tab))
    }

    /// Shift+Tab: focus the previous control.
    pub fn shift_tab(&mut self) -> Status {
        self.press_with(Named::Tab, Modifiers::SHIFT)
    }

    /// Tap a key: `ui.press(Named::Enter)`, `ui.press(Key::Character("a".into()))`.
    pub fn press(&mut self, key: impl Into<Key>) -> Status {
        self.sim.tap_key(key)
    }

    /// Tap a key with modifiers held: `ui.press_with(Key::Character("s".into()), Modifiers::CTRL)`.
    pub fn press_with(&mut self, key: impl Into<Key>, modifiers: Modifiers) -> Status {
        let key = key.into();
        let text = match &key {
            Key::Character(c) if !modifiers.control() && !modifiers.alt() && !modifiers.logo() => Some(c.clone()),
            _ => None,
        };
        let pressed = Event::Keyboard(keyboard::Event::KeyPressed {
            key: key.clone(),
            modified_key: key.clone(),
            physical_key: keyboard::key::Physical::Unidentified(keyboard::key::NativeCode::Unidentified),
            location: keyboard::Location::Standard,
            modifiers,
            text,
            repeat: false,
        });
        let released = Event::Keyboard(keyboard::Event::KeyReleased {
            key: key.clone(),
            modified_key: key,
            physical_key: keyboard::key::Physical::Unidentified(keyboard::key::NativeCode::Unidentified),
            location: keyboard::Location::Standard,
            modifiers,
        });
        self.sim.simulate([pressed, released]).first().copied().unwrap_or(Status::Ignored)
    }

    /// Move the pointer (hover looks). No movement events are sent.
    pub fn point_at(&mut self, x: f32, y: f32) {
        self.sim.point_at(Point::new(x, y));
    }

    /// Send raw events.
    pub fn simulate(&mut self, events: impl IntoIterator<Item = Event>) -> Vec<Status> {
        self.sim.simulate(events)
    }

    /// The `iced_test` simulator underneath, for anything not wrapped here.
    pub fn raw(&mut self) -> &mut Simulator<'a, Message, Theme, Renderer> {
        &mut self.sim
    }

    /// Every message the view sent, in order. Ends the test's use of the `Ui`.
    pub fn messages(self) -> Vec<Message> {
        let Ui { sim, _pin } = self;
        sim.into_messages().collect()
    }

    /// Draw the view in the pinned scheme and write it as a PNG at
    /// `<stem>-<renderer>.png` (`target/shots/home-dark` →
    /// `target/shots/home-dark-tiny-skia.png`), replacing an older one.
    pub fn snapshot(&mut self, stem: impl AsRef<Path>) -> Result<Picture, String> {
        capture(&mut self.sim, stem.as_ref())
    }

    /// Compare the view with the golden hash `<dir>/<name>-<renderer>.sha256`.
    /// With `EWE_UPDATE_GOLDENS=1` the hash is rewritten instead. The PNG of
    /// the frame is left in the system's temp folder (`ewe-test/`) to look at.
    pub fn golden(&mut self, dir: impl AsRef<Path>, name: &str) -> Result<Golden, String> {
        let stem = std::env::temp_dir().join("ewe-test").join(name);
        let picture = capture(&mut self.sim, &stem)?;
        let update = std::env::var(UPDATE_ENV).is_ok_and(|v| !v.is_empty() && v != "0");
        golden(dir.as_ref(), name, &picture, update)
    }

    /// [`Ui::golden`], panicking when the frame does not match (or has no
    /// golden yet) with what to do about it.
    pub fn assert_golden(&mut self, dir: impl AsRef<Path>, name: &str) {
        match self.golden(dir, name) {
            Ok(Golden::Matched | Golden::Updated { .. }) => {}
            Ok(Golden::Missing { picture }) => panic!(
                "no golden for {name}: run with {UPDATE_ENV}=1 to write it, look at {}, commit it",
                picture.png.display()
            ),
            Ok(Golden::Mismatched { expected, picture }) => panic!(
                "{name} changed: golden {expected}, now {} — look at {}; if the change is meant, rerun with {UPDATE_ENV}=1",
                picture.hash,
                picture.png.display()
            ),
            Err(e) => panic!("golden {name}: {e}"),
        }
    }
}

// ---------------------------------------------------------------------------
// Pictures and goldens
// ---------------------------------------------------------------------------

/// A frame written to disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    /// The PNG.
    pub png: PathBuf,
    /// Which renderer drew it (`"tiny-skia"` or `"wgpu"`).
    pub renderer: String,
    /// SHA-256 of the frame's RGBA pixels, lowercase hex.
    pub hash: String,
    /// Width in physical pixels (2× the logical size).
    pub width: u32,
    /// Height in physical pixels.
    pub height: u32,
}

/// How a frame compared with its golden hash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Golden {
    /// The pixels are the same.
    Matched,
    /// The golden was (re)written.
    Updated {
        /// The hash that was there before, if any.
        was: Option<String>,
    },
    /// There is no golden for this frame yet.
    Missing {
        /// The frame.
        picture: Picture,
    },
    /// The pixels changed.
    Mismatched {
        /// The committed hash.
        expected: String,
        /// The frame as it looks now.
        picture: Picture,
    },
}

/// Where the golden of shot `name` drawn by `renderer` lives in `dir`.
pub fn golden_file(dir: &Path, name: &str, renderer: &str) -> PathBuf {
    dir.join(format!("{name}-{renderer}.sha256"))
}

/// Compare `picture` with its golden in `dir` (or rewrite it when `update`).
pub fn golden(dir: &Path, name: &str, picture: &Picture, update: bool) -> Result<Golden, String> {
    let file = golden_file(dir, name, &picture.renderer);
    let committed = std::fs::read_to_string(&file).ok().map(|s| s.trim().to_string());
    if update {
        if committed.as_deref() == Some(picture.hash.as_str()) {
            return Ok(Golden::Matched);
        }
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        std::fs::write(&file, &picture.hash).map_err(|e| format!("{}: {e}", file.display()))?;
        return Ok(Golden::Updated { was: committed });
    }
    Ok(match committed {
        None => Golden::Missing { picture: picture.clone() },
        Some(h) if h == picture.hash => Golden::Matched,
        Some(expected) => Golden::Mismatched { expected, picture: picture.clone() },
    })
}

/// Draw `sim` with the active theme and write `<stem>-<renderer>.png`.
pub(crate) fn capture<Message>(
    sim: &mut Simulator<'_, Message, Theme, Renderer>,
    stem: &Path,
) -> Result<Picture, String> {
    // the simulator compares against an existing file instead of writing one
    let tagged = |r: &str| {
        let name = stem.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        stem.with_file_name(format!("{name}-{r}.png"))
    };
    for r in RENDERERS {
        let _ = std::fs::remove_file(tagged(r));
    }
    // `matches_image` tags the file stem of the path it is given
    let name = stem.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let plain = stem.with_file_name(format!("{name}.png"));
    let snapshot = sim.snapshot(&theme::current()).map_err(|e| e.to_string())?;
    snapshot.matches_image(&plain).map_err(|e| e.to_string())?;
    let (renderer, png) = RENDERERS
        .iter()
        .map(|r| (*r, tagged(r)))
        .find(|(_, p)| p.exists())
        .ok_or_else(|| format!("the simulator wrote no PNG next to {}", stem.display()))?;
    let (rgba, width, height) = decode(&png)?;
    Ok(Picture { png, renderer: renderer.to_string(), hash: sha256_hex(&rgba), width, height })
}

fn decode(path: &Path) -> Result<(Vec<u8>, u32, u32), String> {
    let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let decoder = png::Decoder::new(std::io::BufReader::new(file));
    let mut reader = decoder.read_info().map_err(|e| format!("{}: {e}", path.display()))?;
    let size = reader.output_buffer_size().ok_or_else(|| format!("{}: too large", path.display()))?;
    let mut bytes = vec![0; size];
    let info = reader.next_frame(&mut bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    bytes.truncate(info.buffer_size());
    Ok((bytes, info.width, info.height))
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widget::{button, column, switch, text_field};

    #[derive(Debug, Clone, PartialEq)]
    enum Msg {
        Save,
        Night(bool),
        Name(String),
    }

    fn view<'a>(name: &str) -> Element<'a, Msg> {
        column![
            switch(false).on_toggle(Msg::Night),
            text_field("Name", name.to_string()).on_input(Msg::Name),
            button("Save").primary().on_press(Msg::Save),
        ]
        .into()
    }

    #[test]
    fn clicks_keys_and_typing_come_out_as_messages() {
        let mut ui = dark().simulator(view(""));
        assert!(ui.has_text("Save"));
        assert!(!ui.has_text("Delete"));
        ui.click_text("Save");
        assert_eq!(ui.tab(), Status::Captured);
        ui.press(Named::Space);
        ui.tab();
        ui.type_text("Ana");
        let messages = ui.messages();
        assert_eq!(messages[0], Msg::Save);
        assert!(messages.contains(&Msg::Night(true)), "{messages:?}");
        assert!(messages.contains(&Msg::Name("A".into())), "{messages:?}");
    }

    #[test]
    fn has_text_reads_rich_text_whole_and_by_span() {
        use crate::widget::{rich_text, span, toast};
        let line: Element<'_, Msg> = column![
            rich_text::<(), Msg>([
                span("Sam").font(crate::font::sans(iced::font::Weight::Medium)),
                span(" · 4 min ago")
            ]),
            toast::<Msg>("Turned off **Settings & apps**"),
        ]
        .into();
        let mut ui = dark().simulator(line);
        for words in ["Sam · 4 min ago", "Sam", "· 4 min ago", "Turned off Settings & apps", "Settings & apps"] {
            assert!(ui.has_text(words), "missing: {words}");
        }
        assert!(!ui.has_text("Sam ·"), "a span or the whole line, not any part");
    }

    #[test]
    fn shift_tab_starts_from_the_end() {
        let mut ui = simulator(view(""));
        ui.shift_tab();
        ui.press(Named::Enter);
        assert_eq!(ui.messages(), vec![Msg::Save]);
    }

    #[test]
    #[should_panic(expected = "click_text(\"Delete\")")]
    fn clicking_what_is_not_there_fails_the_test() {
        simulator(view("")).click_text("Delete");
    }

    #[test]
    fn pins_nest_on_one_thread_and_set_the_theme() {
        let outer = dark();
        assert!(theme::current().mode().is_dark());
        {
            let inner = light();
            assert_eq!(inner.scheme(), Scheme::Light);
            assert!(!theme::current().mode().is_dark());
            assert!(theme::tokens().motion.reduce_motion);
        }
        assert!(LOCK.held_here());
        drop(outer);
        assert!(!LOCK.held_here());
    }

    #[test]
    fn a_pin_reads_english_and_language_lasts_until_it_drops() {
        {
            let _pin = dark();
            assert_eq!(crate::tr!("libewe-cancel"), "Cancel");
            language("ka");
            assert_eq!(crate::tr!("libewe-cancel"), "გაუქმება");
        }
        let _pin = dark();
        assert_eq!(crate::tr!("libewe-cancel"), "Cancel", "English again after the pin");
    }

    #[test]
    fn snapshots_hash_pixels_and_goldens_compare() {
        let dir = std::env::temp_dir().join(format!("ewe-test-golden-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let stem = dir.join("form-dark");
        let first = dark().simulator(view("Ana")).snapshot(&stem).expect("a PNG");
        assert!(first.png.exists());
        assert_eq!(first.renderer, "tiny-skia");
        assert_eq!((first.width, first.height), (SIZE.width as u32 * 2, SIZE.height as u32 * 2));
        assert_eq!(first.hash.len(), 64);

        let goldens = dir.join("golden");
        assert!(matches!(golden(&goldens, "form-dark", &first, false), Ok(Golden::Missing { .. })));
        assert_eq!(golden(&goldens, "form-dark", &first, true), Ok(Golden::Updated { was: None }));
        assert_eq!(golden(&goldens, "form-dark", &first, false), Ok(Golden::Matched));

        // the same view draws the same pixels; another one does not
        let again = dark().simulator(view("Ana")).snapshot(&stem).expect("a PNG");
        assert_eq!(again.hash, first.hash);
        let other = dark().simulator(view("Nino")).snapshot(dir.join("other")).expect("a PNG");
        assert_ne!(other.hash, first.hash);
        assert!(matches!(
            golden(&goldens, "form-dark", &other, false),
            Ok(Golden::Mismatched { expected, .. }) if expected == first.hash
        ));
        let light = light().simulator(view("Ana")).snapshot(dir.join("form-light")).expect("a PNG");
        assert_ne!(light.hash, first.hash, "Ewe Light paints differently");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
