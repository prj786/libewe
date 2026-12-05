//! The screenshot runner behind `ewe-shot` (the gallery) and `cargo ewe shot`
//! (any app): named view states of an app, drawn headlessly in Ewe Dark and
//! Ewe Light, written as PNGs and checked against golden hashes.
//!
//! An app lists its states in `examples/shots.rs` (examples get the
//! `test-utils` feature from `[dev-dependencies]`):
//!
//! ```ignore
//! use ewe::test::shot::{Shots, State};
//!
//! fn main() {
//!     Shots::<MyApp>::new()
//!         .golden_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden"))
//!         .state("home", || MyApp::demo(Page::Home))
//!         .state("settings", || MyApp::demo(Page::Settings))
//!         // steps run before the shot: open a menu, focus a field
//!         .push(State::new("menu", || MyApp::demo(Page::Home)).click("Options"))
//!         .run()
//! }
//! ```
//!
//! ```text
//! cargo run --example shots -- [--out DIR] [--width W] [--height H]
//!     [--scheme dark|light|both] [--click TEXT]… [--key NAME]… [--point X,Y]…
//!     [--tag NAME] [--check DIR] [--update] [--list] [STATE…]
//! ```
//!
//! - Files are `<out>/<state>[-<tag>]-<scheme>-<renderer>.png` (`target/shots`
//!   by default), drawn at 2× by the software renderer with Reduce motion on.
//! - **Steps** run in order before the shot: `--click Options` clicks the
//!   widget showing that text, `--key ArrowDown` taps a key (`Tab`, `Enter`,
//!   `Escape`, `Space`, the arrows, `PageUp`/`PageDown`, `Home`/`End`,
//!   `Backspace`, or one character), `--point 400,300` moves the pointer. A
//!   step that sends messages is applied through [`App::update`] (its `Task`
//!   is dropped, never run) and the view rebuilt; steps that only change
//!   widget state (an open menu) are replayed on the rebuilt view.
//! - **Goldens**: `--check DIR` compares each frame's pixel hash with
//!   `DIR/<shot>-<renderer>.sha256`; `--update` rewrites them (in `--check
//!   DIR`, else the app's [`Shots::golden_dir`]) and, on a full run, removes
//!   the goldens of states that are gone.
//! - Prints one JSON object and exits 0, whatever happens (house rule 5):
//!   `{"ok", "written", "renderer", "steps", "errors", "golden"?}`. `ok` is
//!   false when a step failed, a golden is missing or a frame changed.
//!
//! [`Shots::run`] points `XDG_CONFIG_HOME`, `XDG_STATE_HOME`, `XDG_DATA_HOME`
//! and `XDG_CACHE_HOME` at a fresh folder in the system's temp dir first, so
//! an update that writes something synchronously cannot touch the person's
//! files.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use iced::keyboard::{self, key::Named};
use iced::{Point, Size};
use serde_json::{Value, json};

use super::{Golden, Picture, Scheme, Simulator};
use crate::app::{App, Core};
use crate::{Renderer, Theme};

/// A step taken before a shot.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    /// Click the widget showing this text.
    Click(String),
    /// Tap a key, by name ([`key`]).
    Key(String),
    /// Move the pointer to this logical position.
    Point(f32, f32),
}

/// The key a step names: `Tab`, `Enter`, `Escape`/`Esc`, `Space`,
/// `ArrowDown`/`Down` (and the other arrows), `PageUp`, `PageDown`, `Home`,
/// `End`, `Backspace`, `Delete`; anything else is typed as a character.
pub fn key(name: &str) -> keyboard::Key {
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
        "Delete" => Named::Delete,
        other => return keyboard::Key::Character(other.into()),
    };
    keyboard::Key::Named(named)
}

/// One named view state of an app.
pub struct State<A: App> {
    name: String,
    make: Box<dyn Fn() -> A>,
    steps: Vec<Step>,
    size: Option<Size>,
}

impl<A: App> std::fmt::Debug for State<A> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("State").field("name", &self.name).field("steps", &self.steps).field("size", &self.size).finish()
    }
}

impl<A: App> State<A> {
    /// A state called `name` (lowercase letters, digits and `-`; it names the
    /// files), built by `make` — a constructor with demo data, never
    /// [`App::init`], which reads the person's files.
    ///
    /// # Panics
    /// When `name` has other characters.
    pub fn new(name: impl Into<String>, make: impl Fn() -> A + 'static) -> Self {
        let name = name.into();
        assert!(
            !name.is_empty() && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
            "a shot name is lowercase letters, digits and '-': {name:?}"
        );
        State { name, make: Box::new(make), steps: Vec::new(), size: None }
    }

    /// Click the widget showing `text` before the shot.
    pub fn click(mut self, text: impl Into<String>) -> Self {
        self.steps.push(Step::Click(text.into()));
        self
    }

    /// Tap a key before the shot ([`key`] lists the names).
    pub fn key(mut self, name: impl Into<String>) -> Self {
        self.steps.push(Step::Key(name.into()));
        self
    }

    /// Move the pointer before the shot (hover looks).
    pub fn point(mut self, x: f32, y: f32) -> Self {
        self.steps.push(Step::Point(x, y));
        self
    }

    /// Shoot this state in a window of `size` (a narrow window, a dialog).
    pub fn size(mut self, size: Size) -> Self {
        self.size = Some(size);
        self
    }

    /// The state's name.
    pub fn name(&self) -> &str {
        &self.name
    }
}

/// An app's shot list. Build it in `examples/shots.rs` and call [`Shots::run`].
pub struct Shots<A: App> {
    states: Vec<State<A>>,
    size: Size,
    golden_dir: Option<PathBuf>,
}

impl<A: App> Default for Shots<A> {
    fn default() -> Self {
        Self::new()
    }
}

impl<A: App> Shots<A> {
    /// No states yet, a [`super::SIZE`] window.
    pub fn new() -> Self {
        Shots { states: Vec::new(), size: super::SIZE, golden_dir: None }
    }

    /// The window size for every state (`--width`/`--height` override it).
    pub fn size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }

    /// Where `--update` writes goldens when no `--check DIR` is given:
    /// `concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden")`.
    pub fn golden_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.golden_dir = Some(dir.into());
        self
    }

    /// Add a state built by `make`.
    pub fn state(self, name: impl Into<String>, make: impl Fn() -> A + 'static) -> Self {
        self.push(State::new(name, make))
    }

    /// Add a state with steps or its own size.
    ///
    /// # Panics
    /// When a state of that name is already there.
    pub fn push(mut self, state: State<A>) -> Self {
        assert!(self.states.iter().all(|s| s.name != state.name), "two shots are called {:?}", state.name);
        self.states.push(state);
        self
    }

    /// The states' names, in order.
    pub fn names(&self) -> Vec<&str> {
        self.states.iter().map(|s| s.name.as_str()).collect()
    }

    /// Run with this process's arguments, print the JSON report and exit 0.
    pub fn run(self) -> ! {
        let sandbox = sandbox();
        let args: Vec<String> = std::env::args().skip(1).collect();
        let report = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.run_with(args))) {
            Ok(report) => report,
            Err(e) => {
                let why = e
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
                    .unwrap_or_else(|| "panic".to_string());
                json!({"ok": false, "error": why, "written": [], "steps": [], "errors": [why]})
            }
        };
        println!("{report}");
        let _ = std::fs::remove_dir_all(sandbox);
        std::process::exit(0)
    }

    /// Run with these arguments (no program name) and return the report.
    pub fn run_with(&self, args: impl IntoIterator<Item = String>) -> Value {
        let opts = match Options::parse(args, self) {
            Ok(o) => o,
            Err(report) => return report,
        };
        if opts.list {
            return json!({"ok": true, "states": self.names()});
        }
        let out = opts.out.clone().unwrap_or_else(|| PathBuf::from("target/shots"));
        let _ = std::fs::create_dir_all(&out);
        let golden_dir = opts.check.clone().or_else(|| if opts.update { self.golden_dir.clone() } else { None });
        if opts.update && golden_dir.is_none() {
            return json!({"ok": false, "error": "--update needs --check DIR (this program names no golden folder)"});
        }

        let chosen: Vec<&State<A>> = if opts.names.is_empty() {
            self.states.iter().collect()
        } else {
            self.states.iter().filter(|s| opts.names.contains(&s.name)).collect()
        };

        let mut written = Vec::new();
        let mut errors = Vec::new();
        let mut renderers = BTreeSet::new();
        let mut produced = BTreeSet::new();
        let mut gold = GoldenReport::default();
        for scheme in &opts.schemes {
            let _pin = super::pin(*scheme);
            for state in &chosen {
                let name = match &opts.tag {
                    Some(t) => format!("{}-{t}-{scheme}", state.name),
                    None => format!("{}-{scheme}", state.name),
                };
                let size = opts.size.or(state.size).unwrap_or(self.size);
                let steps: Vec<&Step> = state.steps.iter().chain(&opts.steps).collect();
                match shoot(state, size, &steps, &out.join(&name), &mut errors, &name) {
                    Ok(picture) => {
                        renderers.insert(picture.renderer.clone());
                        written.push(picture.png.display().to_string());
                        if let Some(dir) = &golden_dir {
                            let shot = format!("{name}-{}", picture.renderer);
                            produced.insert(shot.clone());
                            match super::golden(dir, &name, &picture, opts.update) {
                                Ok(outcome) => gold.add(shot, outcome, &picture),
                                Err(e) => errors.push(format!("{name}: {e}")),
                            }
                        }
                    }
                    Err(e) => errors.push(format!("{name}: {e}")),
                }
            }
        }
        // a full update also forgets the goldens of states that are gone
        let full = opts.names.is_empty() && opts.tag.is_none() && opts.steps.is_empty() && opts.schemes.len() == 2;
        if let (true, true, Some(dir)) = (opts.update, full, &golden_dir) {
            gold.removed = remove_stale(dir, &produced, &renderers);
        }

        let mut report = json!({
            "ok": errors.is_empty() && gold.ok(),
            "written": written,
            "renderer": renderers.iter().next().cloned().unwrap_or_default(),
            "steps": opts.steps.iter().map(|s| format!("{s:?}")).collect::<Vec<_>>(),
            "errors": errors,
        });
        if let Some(dir) = &golden_dir {
            report["golden"] = gold.json(dir, opts.update);
        }
        report
    }
}

/// Draw one state (after its steps) and write its PNG.
fn shoot<A: App>(
    state: &State<A>,
    size: Size,
    steps: &[&Step],
    stem: &Path,
    errors: &mut Vec<String>,
    name: &str,
) -> Result<Picture, String> {
    let mut app = (state.make)();
    let core = Core::headless(A::ID, A::NAME, A::VERSION, size);
    let mut pending: Vec<&Step> = Vec::new();
    for step in steps {
        let messages: Vec<A::Message> = {
            let mut sim = simulator(&app, &core);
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
                // the Task is dropped: shots never run side effects
                let _ = app.update(&core, m);
            }
            pending.clear();
        }
    }
    let mut sim = simulator(&app, &core);
    for p in &pending {
        let _ = apply(&mut sim, p);
    }
    super::capture(&mut sim, stem)
}

type Sim<'a, M> = Simulator<'a, M, Theme, Renderer>;

/// The app's view as the runtime shows it (inside a focus scope), simulated.
fn simulator<'a, A: App>(app: &'a A, core: &'a Core) -> Sim<'a, A::Message> {
    Simulator::with_size(super::settings(), core.window_size, crate::focus::scope(app.view(core)))
}

fn apply<M>(sim: &mut Sim<'_, M>, step: &Step) -> Result<(), String> {
    match step {
        Step::Click(text) => sim.click(text.as_str()).map(|_| ()).map_err(|e| format!("click {text:?}: {e}")),
        Step::Key(name) => {
            let _ = sim.tap_key(key(name));
            Ok(())
        }
        Step::Point(x, y) => {
            sim.point_at(Point::new(*x, *y));
            Ok(())
        }
    }
}

fn remove_stale(dir: &Path, produced: &BTreeSet<String>, renderers: &BTreeSet<String>) -> Vec<String> {
    let mut removed = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else { return removed };
    for entry in entries.flatten() {
        let file = entry.file_name().to_string_lossy().into_owned();
        let Some(shot) = file.strip_suffix(".sha256") else { continue };
        let ours = renderers.iter().any(|r| shot.ends_with(&format!("-{r}")));
        if ours && !produced.contains(shot) && std::fs::remove_file(entry.path()).is_ok() {
            removed.push(shot.to_string());
        }
    }
    removed.sort();
    removed
}

#[derive(Default)]
struct GoldenReport {
    matched: usize,
    updated: Vec<String>,
    missing: Vec<Value>,
    mismatched: Vec<Value>,
    removed: Vec<String>,
}

impl GoldenReport {
    fn add(&mut self, shot: String, outcome: Golden, picture: &Picture) {
        match outcome {
            Golden::Matched => self.matched += 1,
            Golden::Updated { .. } => self.updated.push(shot),
            Golden::Missing { .. } => self
                .missing
                .push(json!({"shot": shot, "actual": picture.hash, "png": picture.png.display().to_string()})),
            Golden::Mismatched { expected, .. } => self.mismatched.push(json!({
                "shot": shot,
                "expected": expected,
                "actual": picture.hash,
                "png": picture.png.display().to_string(),
            })),
        }
    }

    fn ok(&self) -> bool {
        self.missing.is_empty() && self.mismatched.is_empty()
    }

    fn json(&self, dir: &Path, update: bool) -> Value {
        json!({
            "dir": dir.display().to_string(),
            "mode": if update { "update" } else { "check" },
            "matched": self.matched,
            "updated": self.updated,
            "missing": self.missing,
            "mismatched": self.mismatched,
            "removed": self.removed,
        })
    }
}

/// The command line, parsed.
#[derive(Debug, Default)]
struct Options {
    out: Option<PathBuf>,
    size: Option<Size>,
    schemes: Vec<Scheme>,
    steps: Vec<Step>,
    tag: Option<String>,
    check: Option<PathBuf>,
    update: bool,
    list: bool,
    names: Vec<String>,
}

const USAGE: &str = "[--out DIR] [--width W] [--height H] [--scheme dark|light|both] [--click TEXT]… [--key NAME]… \
                     [--point X,Y]… [--tag NAME] [--check DIR] [--update] [--list] [STATE…]";

impl Options {
    fn parse<A: App>(args: impl IntoIterator<Item = String>, shots: &Shots<A>) -> Result<Options, Value> {
        let mut o = Options { schemes: Scheme::BOTH.to_vec(), ..Options::default() };
        let mut width = None;
        let mut height = None;
        let mut args = args.into_iter();
        let need = |flag: &str, v: Option<String>| {
            v.ok_or_else(|| json!({"ok": false, "error": format!("{flag} needs a value"), "usage": USAGE}))
        };
        while let Some(a) = args.next() {
            match a.as_str() {
                "--out" => o.out = Some(PathBuf::from(need("--out", args.next())?)),
                "--width" => width = need("--width", args.next())?.parse::<f32>().ok(),
                "--height" => height = need("--height", args.next())?.parse::<f32>().ok(),
                "--scheme" => {
                    o.schemes = match need("--scheme", args.next())?.as_str() {
                        "both" => Scheme::BOTH.to_vec(),
                        s => match Scheme::from_slug(s) {
                            Some(s) => vec![s],
                            None => {
                                return Err(
                                    json!({"ok": false, "error": format!("unknown scheme {s:?}: dark, light or both")}),
                                );
                            }
                        },
                    }
                }
                "--click" => o.steps.push(Step::Click(need("--click", args.next())?)),
                "--key" => o.steps.push(Step::Key(need("--key", args.next())?)),
                "--point" => {
                    let v = need("--point", args.next())?;
                    let point =
                        v.split_once(',').and_then(|(x, y)| Some((x.trim().parse().ok()?, y.trim().parse().ok()?)));
                    match point {
                        Some((x, y)) => o.steps.push(Step::Point(x, y)),
                        None => return Err(json!({"ok": false, "error": format!("--point takes X,Y, not {v:?}")})),
                    }
                }
                "--tag" => o.tag = Some(need("--tag", args.next())?),
                "--check" => o.check = Some(PathBuf::from(need("--check", args.next())?)),
                "--update" => o.update = true,
                "--list" => o.list = true,
                "--help" | "-h" => return Err(json!({"ok": true, "usage": USAGE, "states": shots.names()})),
                flag if flag.starts_with("--") => {
                    return Err(json!({"ok": false, "error": format!("unknown option {flag}"), "usage": USAGE}));
                }
                name => {
                    if !shots.states.iter().any(|s| s.name == name) {
                        return Err(
                            json!({"ok": false, "error": format!("unknown state {name:?}"), "states": shots.names()}),
                        );
                    }
                    o.names.push(name.to_string());
                }
            }
        }
        if width.is_some() || height.is_some() {
            let base = shots.size;
            o.size = Some(Size::new(width.unwrap_or(base.width), height.unwrap_or(base.height)));
        }
        Ok(o)
    }
}

/// Point the XDG folders at a fresh temp folder for the rest of this process;
/// the folder, to remove at the end.
fn sandbox() -> PathBuf {
    let root = std::env::temp_dir().join(format!("ewe-shot-{}", std::process::id()));
    for (var, sub) in [
        ("XDG_CONFIG_HOME", "config"),
        ("XDG_STATE_HOME", "state"),
        ("XDG_DATA_HOME", "data"),
        ("XDG_CACHE_HOME", "cache"),
    ] {
        let dir = root.join(sub);
        let _ = std::fs::create_dir_all(&dir);
        // SAFETY: called first thing in `Shots::run`, from `main`, before this
        // process starts a thread or a renderer.
        unsafe { std::env::set_var(var, &dir) };
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widget::{button, column, text};
    use iced::Task;

    /// A tiny app with a counter: enough to shoot.
    struct Counter {
        count: u32,
    }

    #[derive(Debug, Clone)]
    enum Msg {
        Add,
    }

    impl App for Counter {
        type Message = Msg;
        const ID: &'static str = "ewe-counter-test";
        const NAME: &'static str = "Counter";
        const VERSION: &'static str = "0";
        fn init(_: &Core) -> (Self, Task<Msg>) {
            (Counter { count: 0 }, Task::none())
        }
        fn update(&mut self, _: &Core, Msg::Add: Msg) -> Task<Msg> {
            self.count += 1;
            Task::none()
        }
        fn view<'a>(&'a self, _: &'a Core) -> crate::Element<'a, Msg> {
            column![text(format!("Count {}", self.count)), button("Add").on_press(Msg::Add)].into()
        }
    }

    fn shots() -> Shots<Counter> {
        Shots::new()
            .size(Size::new(320.0, 200.0))
            .state("zero", || Counter { count: 0 })
            .push(State::new("one", || Counter { count: 0 }).click("Add"))
    }

    fn args(dir: &Path, extra: &[&str]) -> Vec<String> {
        let mut a = vec!["--out".to_string(), dir.join("shots").display().to_string()];
        a.extend(extra.iter().map(|s| s.to_string()));
        a
    }

    #[test]
    fn writes_both_schemes_and_checks_goldens() {
        let dir = std::env::temp_dir().join(format!("ewe-shot-test-{}", std::process::id()));
        let golden = dir.join("golden").display().to_string();
        let r = shots().run_with(args(&dir, &[]));
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(r["written"].as_array().map(Vec::len), Some(4), "{r}");
        assert!(dir.join("shots/one-light-tiny-skia.png").exists());

        // no goldens yet: the check fails and says which are missing
        let r = shots().run_with(args(&dir, &["--check", &golden]));
        assert_eq!(r["ok"], false, "{r}");
        assert_eq!(r["golden"]["missing"].as_array().map(Vec::len), Some(4), "{r}");

        let r = shots().run_with(args(&dir, &["--check", &golden, "--update"]));
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(r["golden"]["updated"].as_array().map(Vec::len), Some(4), "{r}");
        let r = shots().run_with(args(&dir, &["--check", &golden]));
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(r["golden"]["matched"], 4, "{r}");

        // the click step went through `update`: "one" is not "zero"
        let zero = std::fs::read_to_string(dir.join("golden/zero-dark-tiny-skia.sha256")).unwrap();
        let one = std::fs::read_to_string(dir.join("golden/one-dark-tiny-skia.sha256")).unwrap();
        assert_ne!(zero, one);

        // a changed look is a mismatch; a state that is gone loses its golden
        std::fs::write(dir.join("golden/zero-dark-tiny-skia.sha256"), "0".repeat(64)).unwrap();
        std::fs::write(dir.join("golden/gone-dark-tiny-skia.sha256"), "0".repeat(64)).unwrap();
        let r = shots().run_with(args(&dir, &["--check", &golden]));
        assert_eq!(r["golden"]["mismatched"][0]["shot"], "zero-dark-tiny-skia", "{r}");
        let r = shots().run_with(args(&dir, &["--check", &golden, "--update"]));
        assert_eq!(r["golden"]["removed"], json!(["gone-dark-tiny-skia"]), "{r}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bad_arguments_are_reported_not_panicked() {
        let r = shots().run_with(["nope".to_string()]);
        assert_eq!(r["ok"], false);
        assert_eq!(r["states"], json!(["zero", "one"]));
        let r = shots().run_with(["--scheme".to_string(), "sepia".to_string()]);
        assert_eq!(r["ok"], false);
        let r = shots().run_with(["--update".to_string()]);
        assert_eq!(r["ok"], false, "no golden folder known: {r}");
        assert_eq!(shots().run_with(["--list".to_string()])["states"], json!(["zero", "one"]));
    }

    #[test]
    #[should_panic(expected = "lowercase")]
    fn shot_names_are_slugs() {
        let _ = State::new("Home Page", || Counter { count: 0 });
    }
}
