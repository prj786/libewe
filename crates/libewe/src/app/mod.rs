//! The libewe app runtime: what `ewe::app::run::<MyApp>()` does for every app.
//!
//! - **`--version`** prints `{"ok":true,"name","product","version","toolkit"}` and
//!   exits 0 (house rule 5; the same shape `ewe-app-core` prints).
//! - **One instance.** The first launch owns `org.ewe.<id>` on the session bus;
//!   a second launch hands it its arguments (`Activate(argv, cwd)`) and exits.
//!   The running app gets them in [`App::activate`].
//! - **The window**: app id = binary name = `StartupWMClass` (Hyprland rules,
//!   the dock and `.desktop` matching), no client decorations (Hyprland draws
//!   borders, apps draw their own header), the ewe fonts loaded, Geist as the
//!   default face.
//! - **The theme, live.** `theme-tokens.json` is watched; when the person
//!   changes scheme, accent, look preset or an accessibility mode, every libewe
//!   window repaints within ~200 ms, like the shell.
//! - **The window's width** is tracked so [`Core::compact`] can fold the rail.
//! - **Keyboard focus.** The view sits in a [`crate::focus::scope`]: Tab and
//!   Shift+Tab walk every control, Escape clears focus, Enter and Space
//!   activate — no app code needed.
//! - **Shortcuts.** [`App::shortcuts`] declares them once
//!   ([`crate::shortcuts`]); the runtime sends the matching message for key
//!   presses no widget consumed.
//! - **More windows.** [`Core::open_window`] opens another window of a
//!   [`WindowSpec`] (a Properties window, a second Files window); the app draws
//!   it in [`App::view_window`], told which [`Window`] it is. Every window gets
//!   the same frame: app id, no decorations, the live theme, a focus scope.
//!   Closing the last window quits (`Settings::exit_on_close`).
//! - **Windows remember their size** and whether they were maximized, per app
//!   and per window kind, in the app's state folder
//!   (`$XDG_STATE_HOME/<app-id>/window[-kind].json`); `Settings::remember_windows`
//!   turns it off.
//!
//! ```ignore
//! struct Hello;
//! impl ewe::app::App for Hello {
//!     type Message = ();
//!     const ID: &'static str = "ewe-hello";
//!     const NAME: &'static str = "ewe Hello";
//!     const VERSION: &'static str = env!("CARGO_PKG_VERSION");
//!     fn init(_: &Core) -> (Self, Task<()>) { (Hello, Task::none()) }
//!     fn update(&mut self, _: &Core, _: ()) -> Task<()> { Task::none() }
//!     fn view<'a>(&'a self, _: &'a Core) -> Element<'a, ()> { ewe::typography::body("Hello").into() }
//! }
//! fn main() -> iced::Result { ewe::app::run::<Hello>() }
//! ```

#![warn(missing_docs)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use ewe_desktop::state::{AppState, WindowState};
use iced::futures::SinkExt;
use iced::keyboard::{self, Key, Modifiers};
use iced::{Event, Size, Subscription, Task, window};
use tokio::sync::mpsc;

use crate::shortcuts::Shortcuts;
use crate::theme::{self, Theme};

use crate::{Element, font};

mod single;

/// The main window's kind (`WindowSpec::kind` of the first window).
pub const MAIN: &str = "main";

/// The libewe version, as `--version` reports it under `toolkit`.
pub const TOOLKIT_VERSION: &str = env!("CARGO_PKG_VERSION");

// ---------------------------------------------------------------------------
// Arguments
// ---------------------------------------------------------------------------

/// What the app was started with (or what a second launch handed over).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Args {
    /// Every argument after the program name, as given.
    pub raw: Vec<String>,
    /// Arguments that start with `-`.
    pub flags: Vec<String>,
    /// Everything else: paths and URIs, in order.
    pub positional: Vec<String>,
    /// The working directory of the launch that sent them.
    pub cwd: PathBuf,
}

impl Args {
    /// Split `raw` into flags and positionals. `--` ends the flags.
    pub fn parse(raw: Vec<String>, cwd: PathBuf) -> Args {
        let mut flags = Vec::new();
        let mut positional = Vec::new();
        let mut only_positional = false;
        for a in &raw {
            if only_positional {
                positional.push(a.clone());
            } else if a == "--" {
                only_positional = true;
            } else if a.starts_with('-') && a.len() > 1 {
                flags.push(a.clone());
            } else {
                positional.push(a.clone());
            }
        }
        Args { raw, flags, positional, cwd }
    }

    /// This process's own arguments.
    pub fn from_env() -> Args {
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"));
        Args::parse(std::env::args().skip(1).collect(), cwd)
    }

    /// Whether this exact flag was given (`--new-window`).
    pub fn has(&self, flag: &str) -> bool {
        self.flags.iter().any(|f| f == flag)
    }

    /// The value of `--name=value` or `--name value`.
    pub fn value(&self, flag: &str) -> Option<&str> {
        let prefix = format!("{flag}=");
        for (i, a) in self.raw.iter().enumerate() {
            if let Some(v) = a.strip_prefix(&prefix) {
                return Some(v);
            }
            if a == flag {
                return self.raw.get(i + 1).map(String::as_str);
            }
        }
        None
    }

    /// Positional arguments as absolute paths: `file://` URIs decoded, relative
    /// paths resolved against the launch's working directory. Other URIs
    /// (`https://…`) are skipped — read [`Args::positional`] for those.
    pub fn paths(&self) -> Vec<PathBuf> {
        self.positional
            .iter()
            .filter_map(|p| {
                if let Some(rest) = p.strip_prefix("file://") {
                    Some(PathBuf::from(percent_decode(rest)))
                } else if p.contains("://") {
                    None
                } else {
                    let path = Path::new(p);
                    Some(if path.is_absolute() { path.to_path_buf() } else { self.cwd.join(path) })
                }
            })
            .collect()
    }
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16)
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

// ---------------------------------------------------------------------------
// Settings and Core
// ---------------------------------------------------------------------------

/// How the window opens. Defaults suit an app-shell app.
#[derive(Debug, Clone)]
pub struct Settings {
    /// The window's first size, in logical pixels.
    pub size: Size,
    /// The smallest the window may get; `None` = no limit.
    pub min_size: Option<Size>,
    /// Whether the person can resize the window.
    pub resizable: bool,
    /// One process per app: a second launch activates the first.
    pub single_instance: bool,
    /// Quit when the last window closes.
    pub exit_on_close: bool,
    /// Open windows at the size (and maximized state) they had last time, per
    /// window kind, from the app's state folder; save it as they change.
    pub remember_windows: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            size: Size::new(960.0, 640.0),
            min_size: Some(Size::new(360.0, 320.0)),
            resizable: true,
            single_instance: true,
            exit_on_close: true,
            remember_windows: true,
        }
    }
}

/// How another window opens ([`Core::open_window`]).
#[derive(Debug, Clone, PartialEq)]
pub struct WindowSpec {
    /// What the window is for: "properties", "viewer", or [`MAIN`] for another
    /// main window. The app reads it in [`App::view_window`]; the remembered
    /// size is kept per kind.
    pub kind: String,
    /// The size it opens at (a remembered size wins).
    pub size: Size,
    /// The smallest size it can be made.
    pub min_size: Option<Size>,
    /// Whether it can be resized.
    pub resizable: bool,
    /// Restore and remember the size (off for a fixed dialog window).
    pub remember: bool,
}

impl WindowSpec {
    /// A resizable window of this kind, 720 × 520 unless remembered otherwise.
    pub fn new(kind: impl Into<String>) -> WindowSpec {
        WindowSpec {
            kind: kind.into(),
            size: Size::new(720.0, 520.0),
            min_size: Some(Size::new(360.0, 320.0)),
            resizable: true,
            remember: true,
        }
    }
    /// The size it opens at.
    pub fn size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }
    /// The smallest size it can be made.
    pub fn min_size(mut self, size: Option<Size>) -> Self {
        self.min_size = size;
        self
    }
    /// Whether it can be resized.
    pub fn resizable(mut self, resizable: bool) -> Self {
        self.resizable = resizable;
        self
    }
    /// Remember its size and maximized state between runs (on by default).
    pub fn remember(mut self, remember: bool) -> Self {
        self.remember = remember;
        self
    }

    /// The main window, from the app's [`Settings`].
    fn main(settings: &Settings) -> WindowSpec {
        WindowSpec {
            kind: MAIN.into(),
            size: settings.size,
            min_size: settings.min_size,
            resizable: settings.resizable,
            remember: settings.remember_windows,
        }
    }

    /// iced's settings for this spec, the remembered size applied.
    fn window_settings(&self, app_id: &str, remembered: Option<WindowState>) -> window::Settings {
        let (size, maximized) = match remembered {
            Some(w) => (Size::new(w.width, w.height), w.maximized),
            None => (self.size, false),
        };
        let size = match self.min_size {
            Some(min) => Size::new(size.width.max(min.width), size.height.max(min.height)),
            None => size,
        };
        window::Settings {
            size,
            maximized,
            min_size: self.min_size,
            resizable: self.resizable,
            // Hyprland draws borders and no title bar whatever is asked; asking for
            // none keeps winit's fallback frame away on anything else.
            decorations: false,
            exit_on_close_request: true,
            platform_specific: window::settings::PlatformSpecific {
                application_id: app_id.to_string(),
                ..Default::default()
            },
            ..Default::default()
        }
    }
}

/// An open window of the app.
#[derive(Debug, Clone, PartialEq)]
pub struct Window {
    /// The window's id.
    pub id: window::Id,
    /// The spec's kind ([`MAIN`] for the first window).
    pub kind: String,
    /// Its size in logical pixels, as last reported.
    pub size: Size,
    /// Whether it is maximized.
    pub maximized: bool,
    /// The size to remember: the last one while not maximized.
    restore: Size,
    remember: bool,
}

impl Window {
    /// A window record outside the runtime (tests, previews): not remembered.
    pub fn new(id: window::Id, kind: impl Into<String>, size: Size) -> Window {
        Window { id, kind: kind.into(), size, maximized: false, restore: size, remember: false }
    }

    /// True below 720px of width: the rail shows icons only.
    pub fn compact(&self) -> bool {
        self.size.width < crate::widget::shell::RAIL_COMPACT_BELOW
    }
    /// Whether this is the app's main window.
    pub fn is_main(&self) -> bool {
        self.kind == MAIN
    }
    fn state(&self) -> WindowState {
        WindowState { width: self.restore.width, height: self.restore.height, maximized: self.maximized }
    }
}

/// The state file of a window kind: `window` for the main window,
/// `window-<kind>` for the others.
fn state_name(kind: &str) -> String {
    if kind == MAIN { "window".to_string() } else { format!("window-{kind}") }
}

/// Windows asked for with [`Core::open_window`], until iced reports them open.
static PENDING: Mutex<Vec<(window::Id, WindowSpec)>> = Mutex::new(Vec::new());

/// Whether a window of the main kind is asked for and not open yet.
fn main_opening() -> bool {
    PENDING.lock().map(|p| p.iter().any(|(_, s)| s.kind == MAIN)).unwrap_or(false)
}

/// What the runtime knows that the app may need while it builds its view.
#[derive(Debug, Clone)]
pub struct Core {
    /// The app id: binary name, Wayland app_id, `StartupWMClass`.
    pub id: &'static str,
    /// The product name ("ewe Files").
    pub name: &'static str,
    /// The app's version.
    pub version: &'static str,
    /// The launch arguments.
    pub args: Args,
    /// The main window's size in logical pixels.
    pub window_size: Size,
    /// The main window, once it is open.
    pub window: Option<window::Id>,
    /// Every open window, the main one first.
    pub windows: Vec<Window>,
    remember_windows: bool,
    /// How the main window opens ([`Core::open_main_window`]).
    main_spec: WindowSpec,
}

impl Core {
    /// True below 720px of the main window's width: the rail shows icons only.
    pub fn compact(&self) -> bool {
        self.window_size.width < crate::widget::shell::RAIL_COMPACT_BELOW
    }

    /// True below 480px of the main window's width: pages take their narrow
    /// tier ([`Page::narrow`](crate::widget::Page::narrow)).
    pub fn narrow(&self) -> bool {
        self.window_size.width < crate::widget::shell::NARROW_BELOW
    }

    /// The active theme (process-wide; see [`crate::theme::current`]).
    pub fn theme(&self) -> Theme {
        theme::current()
    }

    /// The window with this id, if it is one of the app's.
    pub fn window(&self, id: window::Id) -> Option<&Window> {
        self.windows.iter().find(|w| w.id == id)
    }

    /// The open windows of a kind (every "viewer" window).
    pub fn windows_of(&self, kind: &str) -> impl Iterator<Item = &Window> {
        self.windows.iter().filter(move |w| w.kind == kind)
    }

    /// Open another window. The app gets [`App::window_opened`] when it is up
    /// and draws it in [`App::view_window`]; the task finishes when iced has
    /// opened it. Its remembered size applies when `spec.remember` is on.
    ///
    /// With no main window and one already opening — the runtime opens it for
    /// a second launch before [`App::activate`] — another of the main kind is
    /// that same window: nothing more opens (a second one drew the same view,
    /// a dialog and all, twice).
    pub fn open_window<M: Send + 'static>(&self, spec: WindowSpec) -> Task<M> {
        if spec.kind == MAIN && self.window.is_none() && main_opening() {
            return Task::none();
        }
        let remembered = (self.remember_windows && spec.remember).then(|| self.remembered(&spec.kind)).flatten();
        let (id, task) = window::open(spec.window_settings(self.id, remembered));
        if let Ok(mut pending) = PENDING.lock() {
            pending.push((id, spec));
        }
        task.discard()
    }

    /// Close one window. When it is the last one the app quits
    /// (`Settings::exit_on_close`).
    pub fn close_window<M>(&self, id: window::Id) -> Task<M> {
        window::close(id)
    }

    /// Bring the main window to the front, opening it first when there is none:
    /// an app that started with [`App::start_hidden`], or a resident one
    /// (`Settings::exit_on_close` off) whose main window was closed. The new
    /// window is the main one again ([`App::view`]), at its remembered size.
    /// A second launch does this by itself before [`App::activate`].
    pub fn open_main_window<M: Send + 'static>(&self) -> Task<M> {
        if let Some(id) = self.window {
            return window::gain_focus(id);
        }
        // one already opening is the one (`open_window` returns nothing then)
        self.open_window(self.main_spec.clone())
    }

    /// The remembered state of a window kind.
    fn remembered(&self, kind: &str) -> Option<WindowState> {
        AppState::new(self.id).load(&state_name(kind))
    }

    fn remember(&self, w: &Window) {
        if self.remember_windows && w.remember {
            let _ = AppState::new(self.id).save(&state_name(&w.kind), &w.state());
        }
    }

    /// A core for rendering outside the runtime: screenshots, tests, previews.
    pub fn headless(id: &'static str, name: &'static str, version: &'static str, window_size: Size) -> Core {
        let main = Window::new(window::Id::unique(), MAIN, window_size);
        Core {
            id,
            name,
            version,
            args: Args::default(),
            window_size,
            window: Some(main.id),
            windows: vec![main],
            remember_windows: false,
            main_spec: WindowSpec::main(&Settings { size: window_size, ..Settings::default() }),
        }
    }
}

/// Quit the app (what Ctrl+Q sends, by convention).
pub fn exit<M>() -> Task<M> {
    iced::exit()
}

// ---------------------------------------------------------------------------
// The App trait
// ---------------------------------------------------------------------------

/// An ewe app. Implement it and call [`run`].
pub trait App: Sized + 'static {
    /// The app's own message type.
    type Message: Clone + std::fmt::Debug + Send + 'static;

    /// Binary name = Wayland app_id = `StartupWMClass` (`"ewe-files"`).
    const ID: &'static str;
    /// The product name (`"ewe Files"`).
    const NAME: &'static str;
    /// The app's version (`env!("CARGO_PKG_VERSION")`).
    const VERSION: &'static str;

    /// How the window opens.
    fn settings() -> Settings {
        Settings::default()
    }

    /// Start with no window: a resident app started at login (`--hidden`)
    /// runs its subscriptions and tasks with nothing on screen, and opens its
    /// main window when a later launch asks ([`Core::open_main_window`]).
    /// Pair it with `Settings::exit_on_close` off. `core.window` is `None`
    /// until the window is open.
    fn start_hidden(_args: &Args) -> bool {
        false
    }

    /// Build the state. `core.args` holds the launch arguments.
    fn init(core: &Core) -> (Self, Task<Self::Message>);

    /// Handle a message; the task runs next.
    fn update(&mut self, core: &Core, message: Self::Message) -> Task<Self::Message>;

    /// Build the window's content.
    fn view<'a>(&'a self, core: &'a Core) -> Element<'a, Self::Message>;

    /// What the app listens to (timers, events); none by default.
    fn subscription(&self) -> Subscription<Self::Message> {
        Subscription::none()
    }

    /// The window title (the bar and the window switcher show it).
    fn title(&self) -> String {
        Self::NAME.to_string()
    }

    /// A second launch handed over its arguments (open these files, show this
    /// page). The window is already raised — or, with no main window (a
    /// resident app, [`App::start_hidden`]), already opening.
    fn activate(&mut self, _core: &Core, _args: Args) -> Task<Self::Message> {
        Task::none()
    }

    /// The theme changed (scheme, accent, Text size…). Most apps need nothing
    /// here: views are rebuilt with the new tokens anyway.
    fn theme_changed(&mut self, _core: &Core) -> Task<Self::Message> {
        Task::none()
    }

    /// The icon theme changed (a new scheme or accent paints a new one, a moment
    /// after [`App::theme_changed`]). Most apps need nothing here: libewe's
    /// `app_icon` looks its files up again. Drop pictures made from icon files.
    fn icons_changed(&mut self, _core: &Core) -> Task<Self::Message> {
        Task::none()
    }

    /// The app's keyboard shortcuts (see [`crate::shortcuts`]). The runtime
    /// sends the matching message for key presses no widget consumed.
    fn shortcuts(&self) -> Shortcuts<Self::Message> {
        Shortcuts::default()
    }

    /// The view of one window. The main window (and any app that never opens
    /// another) is [`App::view`]; every other window — a second one of the
    /// main kind too — is this, and an app with more kinds matches on
    /// `window.kind`. Every window's view sits in its own focus scope.
    ///
    /// What is over one window — a dialog, a menu, toasts — belongs to that
    /// window: an app with more than one draws it in that window's view only,
    /// or every window shows it.
    fn view_window<'a>(&'a self, core: &'a Core, _window: &'a Window) -> Element<'a, Self::Message> {
        self.view(core)
    }

    /// The title of one window; the main window's is [`App::title`].
    fn window_title(&self, _core: &Core, _window: &Window) -> String {
        self.title()
    }

    /// A window asked for with [`Core::open_window`] is open (it is in
    /// `core.windows`); the main window too, at start.
    fn window_opened(&mut self, _core: &Core, _window: &Window) -> Task<Self::Message> {
        Task::none()
    }

    /// A window closed (it is no longer in `core.windows`). When it was the
    /// last one the app quits after this, unless `Settings::exit_on_close` is
    /// off.
    fn window_closed(&mut self, _core: &Core, _window: Window) -> Task<Self::Message> {
        Task::none()
    }
}

// ---------------------------------------------------------------------------
// The runtime
// ---------------------------------------------------------------------------

/// The runtime's own messages around the app's.
#[derive(Debug, Clone)]
pub enum Message<M> {
    /// A message for the app.
    App(M),
    /// `theme-tokens.json` changed.
    Theme(Arc<ewe_tokens::Tokens>),
    /// The icon theme changed.
    Icons,
    /// A second launch handed over its arguments.
    Activate(Args),
    /// A window opened, with its size.
    Opened(window::Id, Size),
    /// A window closed.
    Closed(window::Id),
    /// A window got a new size, in logical pixels.
    Resized(window::Id, Size),
    /// A window was maximized or restored.
    Maximized(window::Id, bool),
    /// A window's scale factor changed (for drag icons).
    Rescaled(window::Id, f32),
    /// The transfer worker reported something: widgets read the shared state
    /// on the redraw this message causes.
    Transfer(crate::transfer::Event),
    /// A key press: the key, its modifiers, whether a widget consumed it.
    Key(Key, Modifiers, bool),
    /// Write the changed window states (one tick after the last change).
    SaveWindows,
}

struct Runtime<A: App> {
    app: A,
    core: Core,
    settings: Settings,
    /// Window states changed since they were last saved.
    dirty: bool,
    /// Windows asked for that iced has not reported open: it asks for their
    /// first view and title as it makes them, before `Opened` gives them a
    /// record in `core.windows`.
    opening: Vec<Window>,
}

impl<A: App> Runtime<A> {
    /// The record of window `id`: an open one, or one still opening.
    fn window(&self, id: window::Id) -> Option<&Window> {
        self.core.window(id).or_else(|| self.opening.iter().find(|w| w.id == id))
    }

    /// Note the windows asked for since the last look ([`Core::open_window`]
    /// puts them in `PENDING` until `Opened`).
    fn note_opening(&mut self) {
        let Ok(pending) = PENDING.lock() else { return };
        self.opening.retain(|w| pending.iter().any(|(id, _)| *id == w.id));
        for (id, spec) in pending.iter() {
            if !self.opening.iter().any(|w| w.id == *id) {
                let mut w = Window::new(*id, spec.kind.clone(), spec.size);
                w.remember = spec.remember;
                self.opening.push(w);
            }
        }
    }
}

static ACTIVATIONS: OnceLock<Mutex<Option<mpsc::UnboundedReceiver<Args>>>> = OnceLock::new();

/// Run an ewe app. Handles `--version`, single instance, the windows, the
/// fonts and the live theme, then hands over to `A`.
pub fn run<A: App>() -> iced::Result {
    let args = Args::from_env();
    if args.has("--version") {
        println!(
            "{}",
            serde_json::json!({
                "ok": true,
                "name": A::ID,
                "product": A::NAME,
                "version": A::VERSION,
                "toolkit": format!("libewe {TOOLKIT_VERSION}"),
            })
        );
        std::process::exit(0);
    }
    // name the process for the desktop (notifications, recent files, state),
    // panics to the journal, libewe's catalogue registered
    crate::desktop::init(A::ID, A::NAME, A::VERSION);

    let settings = A::settings();
    if settings.single_instance {
        match single::claim(A::ID, &args) {
            single::Claim::Primary(rx) => {
                let _ = ACTIVATIONS.set(Mutex::new(Some(rx)));
            }
            single::Claim::Forwarded => std::process::exit(0),
            single::Claim::NoBus => {}
        }
    }

    // iced's text clipboard from the transfer worker, before the first window
    // connects one: the app's one data device (drops reach it on Hyprland)
    crate::transfer::serve_text_clipboard();

    let mut daemon = iced::daemon(move || boot::<A>(args.clone(), settings.clone()), update::<A>, view::<A>)
        .title(title::<A>)
        .theme(|_: &Runtime<A>, _: window::Id| theme::current())
        .subscription(subscription::<A>)
        .default_font(font::SANS);
    for face in font::FILES {
        daemon = daemon.font(*face);
    }
    daemon.run()
}

fn boot<A: App>(args: Args, settings: Settings) -> (Runtime<A>, Task<Message<A::Message>>) {
    let hidden = A::start_hidden(&args);
    let mut core = Core {
        id: A::ID,
        name: A::NAME,
        version: A::VERSION,
        args,
        window_size: settings.size,
        window: None,
        windows: Vec::new(),
        remember_windows: settings.remember_windows,
        main_spec: WindowSpec::main(&settings),
    };
    // the main window opens first, at its remembered size (a resident app
    // started hidden opens it later: `Core::open_main_window`)
    let spec = core.main_spec.clone();
    let remembered = spec.remember.then(|| core.remembered(MAIN)).flatten();
    core.window_size = remembered.map(|w| Size::new(w.width, w.height)).unwrap_or(settings.size);
    let open = if hidden {
        Task::none()
    } else {
        let (id, open) = window::open(spec.window_settings(A::ID, remembered));
        if let Ok(mut pending) = PENDING.lock() {
            pending.push((id, spec));
        }
        core.window = Some(id);
        open.discard()
    };
    let (app, task) = A::init(&core);
    let mut r = Runtime { app, core, settings, dirty: false, opening: Vec::new() };
    r.note_opening();
    (r, Task::batch([task.map(Message::App), open]))
}

fn update<A: App>(r: &mut Runtime<A>, message: Message<A::Message>) -> Task<Message<A::Message>> {
    let task = handle(r, message);
    // a window the app asked for in this update gets its first view as
    // iced makes it, before its `Opened` comes back
    r.note_opening();
    task
}

fn handle<A: App>(r: &mut Runtime<A>, message: Message<A::Message>) -> Task<Message<A::Message>> {
    match message {
        Message::App(m) => r.app.update(&r.core, m).map(Message::App),
        Message::Theme(tokens) => {
            theme::set((*tokens).clone());
            r.app.theme_changed(&r.core).map(Message::App)
        }
        Message::Icons => {
            crate::widget::app_icon::clear_cache();
            r.app.icons_changed(&r.core).map(Message::App)
        }
        Message::Activate(args) => {
            // raise the main window, or open it when there is none (a resident
            // app started hidden, or whose window was closed)
            let raise = r.core.open_main_window();
            let task = r.app.activate(&r.core, args).map(Message::App);
            Task::batch([raise, task])
        }
        Message::Opened(id, size) => {
            let spec = PENDING.lock().ok().and_then(|mut p| {
                let i = p.iter().position(|(pid, _)| *pid == id)?;
                Some(p.remove(i).1)
            });
            // a window iced opened that the runtime did not ask for (an app
            // calling `window::open` itself) is tracked as its own kind
            let spec = spec.unwrap_or_else(|| WindowSpec::new("window").remember(false));
            // the first window, or the main kind opened again by a resident app
            // whose main window had closed (`core.window` is None then)
            let is_main = r.core.window.is_none_or(|main| main == id);
            if is_main {
                r.core.window = Some(id);
                r.core.window_size = size;
            }
            let remembered =
                (r.settings.remember_windows && spec.remember).then(|| r.core.remembered(&spec.kind)).flatten();
            let w = Window {
                id,
                kind: spec.kind,
                size,
                maximized: remembered.is_some_and(|w| w.maximized),
                restore: remembered.map(|w| Size::new(w.width, w.height)).unwrap_or(size),
                remember: spec.remember,
            };
            r.core.windows.retain(|w| w.id != id);
            r.core.windows.push(w);
            let w = r.core.windows.last().cloned().expect("just pushed");
            // the window's Wayland surface, for drops in and drags out, and
            // its scale (a `Rescaled` only comes when it changes later)
            let attach = crate::transfer::attach(id).discard();
            let scale = window::scale_factor(id).map(move |s| Message::Rescaled(id, s));
            Task::batch([attach, scale, r.app.window_opened(&r.core, &w).map(Message::App)])
        }
        Message::Closed(id) => {
            crate::transfer::detach(id);
            let Some(i) = r.core.windows.iter().position(|w| w.id == id) else { return Task::none() };
            let w = r.core.windows.remove(i);
            r.core.remember(&w);
            if r.core.windows.is_empty() {
                if r.settings.exit_on_close {
                    let task = r.app.window_closed(&r.core, w).map(Message::App);
                    return Task::batch([task, iced::exit()]);
                }
                // a resident app lives on with no window: the next main window
                // it opens (`Core::open_main_window`) is the main one again
                r.core.window = None;
            }
            let task = r.app.window_closed(&r.core, w).map(Message::App);
            Task::none().chain(task)
        }
        Message::Resized(id, size) => {
            if r.core.window.is_none_or(|w| w == id) {
                r.core.window_size = size;
            }
            if let Some(w) = r.core.windows.iter_mut().find(|w| w.id == id) {
                w.size = size;
                if w.remember && r.settings.remember_windows {
                    // the size to remember is the unmaximized one: ask
                    return window::is_maximized(id).map(move |m| Message::Maximized(id, m));
                }
            }
            Task::none()
        }
        Message::Maximized(id, maximized) => {
            if let Some(w) = r.core.windows.iter_mut().find(|w| w.id == id) {
                w.maximized = maximized;
                if !maximized {
                    w.restore = w.size;
                }
                r.dirty = true;
            }
            Task::none()
        }
        Message::Rescaled(id, scale) => {
            crate::transfer::set_scale(id, scale);
            Task::none()
        }
        Message::Transfer(_) => Task::none(),
        Message::Key(key, modifiers, captured) => {
            let map = r.app.shortcuts();
            match map.dispatch(&key, modifiers, captured).cloned() {
                Some(m) => r.app.update(&r.core, m).map(Message::App),
                None => Task::none(),
            }
        }
        Message::SaveWindows => {
            if r.dirty {
                for w in &r.core.windows {
                    r.core.remember(w);
                }
                r.dirty = false;
            }
            Task::none()
        }
    }
}

thread_local! {
    /// The window whose view is being built, for widgets that must know it
    /// (a `drag_area` answers system drags for its window only).
    static CURRENT_WINDOW: std::cell::Cell<Option<window::Id>> = const { std::cell::Cell::new(None) };
}

/// The window whose view the runtime is building right now (`None` outside a
/// view, or outside the runtime).
pub(crate) fn current_window() -> Option<window::Id> {
    CURRENT_WINDOW.with(|w| w.get())
}

/// Build with `id` as the current window (what the runtime does around a view).
pub(crate) fn with_current_window<T>(id: Option<window::Id>, f: impl FnOnce() -> T) -> T {
    let before = CURRENT_WINDOW.with(|w| w.replace(id));
    let out = f();
    CURRENT_WINDOW.with(|w| w.set(before));
    out
}

fn view<A: App>(r: &Runtime<A>, id: window::Id) -> Element<'_, Message<A::Message>> {
    // Every window's view sits in a focus scope: Tab / Shift+Tab / Escape (see `crate::focus`).
    // the main window is `view()`; every other one — a second window of the
    // main kind too (Ctrl+N in a file manager) — is `view_window()`. Routing
    // by kind drew the main window's view in every window of its kind. A
    // window still opening (iced asks for a first view as it makes it, before
    // `Opened`) is routed by the record `note_opening` made for it.
    let inner = with_current_window(Some(id), || match r.window(id) {
        Some(w) if Some(w.id) != r.core.window => r.app.view_window(&r.core, w),
        _ => r.app.view(&r.core),
    });
    crate::focus::scope(inner.map(Message::App)).into()
}

/// The main window is `title()`; every other one — a second window of the
/// main kind too, and one still opening — names itself.
fn title<A: App>(r: &Runtime<A>, id: window::Id) -> String {
    match r.window(id) {
        Some(w) if Some(w.id) != r.core.window => r.app.window_title(&r.core, w),
        _ => r.app.title(),
    }
}

fn subscription<A: App>(r: &Runtime<A>) -> Subscription<Message<A::Message>> {
    let mut subs = vec![
        r.app.subscription().map(Message::App),
        Subscription::run(theme_stream).map(Message::Theme),
        Subscription::run(icons_stream).map(|()| Message::Icons),
        Subscription::run(activation_stream).map(Message::Activate),
        window::events().filter_map(|(id, e)| match e {
            window::Event::Opened { size, .. } => Some(Message::Opened(id, size)),
            window::Event::Closed => Some(Message::Closed(id)),
            window::Event::Resized(size) => Some(Message::Resized(id, size)),
            window::Event::Rescaled(scale) => Some(Message::Rescaled(id, scale)),
            _ => None,
        }),
    ];
    if crate::transfer::in_use() {
        subs.push(crate::transfer::events().map(Message::Transfer));
    }
    // every key press, shortcuts or not: a press an overlay spent is cleared
    // on the press itself, never banked for a shortcut map that comes later
    subs.push(iced::event::listen_with(key_presses::<A::Message>));
    if r.dirty {
        // one tick after the last change, not a clock
        subs.push(iced::time::every(Duration::from_millis(500)).map(|_| Message::SaveWindows));
    }
    Subscription::batch(subs)
}

/// Key presses for the shortcut map, consumed or not.
fn key_presses<M>(event: Event, status: iced::event::Status, _window: window::Id) -> Option<Message<M>> {
    match event {
        Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
            // a press that closed a menu, a dialog or a popover (or cancelled a
            // drag) is spent: not even a global shortcut sees it
            if crate::shortcuts::take_spent() {
                return None;
            }
            Some(Message::Key(key, modifiers, status == iced::event::Status::Captured))
        }
        _ => None,
    }
}

/// `theme-tokens.json`, watched. Silent when `LIBEWE_SCHEME` pins a built-in.
fn theme_stream() -> impl iced::futures::Stream<Item = Arc<ewe_tokens::Tokens>> {
    iced::stream::channel(4, async |mut out: iced::futures::channel::mpsc::Sender<Arc<ewe_tokens::Tokens>>| {
        if std::env::var_os("LIBEWE_SCHEME").is_some() {
            return std::future::pending().await;
        }
        let (tx, mut rx) = mpsc::unbounded_channel();
        let _watch = ewe_tokens::watch(ewe_tokens::tokens_path(), move |t| {
            let _ = tx.send(t.unwrap_or_else(|| ewe_tokens::Tokens::ewe_dark().clone()));
        });
        if _watch.is_none() {
            return std::future::pending().await;
        }
        while let Some(t) = rx.recv().await {
            if out.send(Arc::new(t)).await.is_err() {
                break;
            }
        }
    })
}

/// The icon theme, watched. Silent when `LIBEWE_SCHEME` pins a built-in.
pub(crate) fn icons_stream() -> impl iced::futures::Stream<Item = ()> {
    iced::stream::channel(4, async |mut out: iced::futures::channel::mpsc::Sender<()>| {
        if std::env::var_os("LIBEWE_SCHEME").is_some() {
            return std::future::pending().await;
        }
        let (tx, mut rx) = mpsc::unbounded_channel();
        let _watch = ewe_desktop::icon::watch(move || {
            let _ = tx.send(());
        });
        if _watch.is_none() {
            return std::future::pending().await;
        }
        while rx.recv().await.is_some() {
            if out.send(()).await.is_err() {
                break;
            }
        }
    })
}

/// Arguments from later launches (see `single`).
fn activation_stream() -> impl iced::futures::Stream<Item = Args> {
    iced::stream::channel(4, async |mut out: iced::futures::channel::mpsc::Sender<Args>| {
        let rx = ACTIVATIONS.get().and_then(|m| m.lock().ok().and_then(|mut g| g.take()));
        let Some(mut rx) = rx else {
            return std::future::pending().await;
        };
        while let Some(args) = rx.recv().await {
            if out.send(args).await.is_err() {
                break;
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_split_and_resolve() {
        let a = Args::parse(
            vec![
                "--page=displays".into(),
                "a.txt".into(),
                "file:///tmp/b%20c.png".into(),
                "https://x.y".into(),
                "--".into(),
                "-weird".into(),
            ],
            PathBuf::from("/home/me"),
        );
        assert_eq!(a.flags, vec!["--page=displays"]);
        assert_eq!(a.value("--page"), Some("displays"));
        assert_eq!(
            a.paths(),
            vec![PathBuf::from("/home/me/a.txt"), PathBuf::from("/tmp/b c.png"), PathBuf::from("/home/me/-weird")]
        );
        assert!(!a.has("--version"));
    }

    #[test]
    fn window_specs_restore_a_remembered_size_within_the_minimum() {
        let spec = WindowSpec::new("viewer").min_size(Some(Size::new(400.0, 300.0)));
        let w = spec.window_settings("ewe-files", Some(WindowState { width: 100.0, height: 1000.0, maximized: true }));
        assert_eq!(w.size, Size::new(400.0, 1000.0));
        assert!(w.maximized);
        assert!(!w.decorations);
        assert_eq!(w.platform_specific.application_id, "ewe-files");
        let fresh = spec.window_settings("ewe-files", None);
        assert_eq!(fresh.size, Size::new(720.0, 520.0));
        assert!(!fresh.maximized);
        assert_eq!(state_name(MAIN), "window");
        assert_eq!(state_name("viewer"), "window-viewer");
        let main = WindowSpec::main(&Settings::default());
        assert_eq!((main.kind.as_str(), main.size, main.remember), (MAIN, Size::new(960.0, 640.0), true));
    }

    #[test]
    fn a_window_remembers_its_unmaximized_size() {
        let w = Window {
            id: window::Id::unique(),
            kind: MAIN.into(),
            size: Size::new(1920.0, 1080.0),
            maximized: true,
            restore: Size::new(960.0, 640.0),
            remember: true,
        };
        assert_eq!(w.state(), WindowState { width: 960.0, height: 640.0, maximized: true });
        assert!(w.is_main());
        assert!(!w.compact());
    }

    /// The windows asked for are one list per process ([`PENDING`]), so the
    /// tests that read it take turns.
    static PENDING_TURN: Mutex<()> = Mutex::new(());

    /// An app whose other windows are named by their kind.
    struct Kinds;

    impl App for Kinds {
        type Message = ();
        const ID: &'static str = "ewe-test-kinds";
        const NAME: &'static str = "Kinds";
        const VERSION: &'static str = "0";
        fn init(_: &Core) -> (Self, Task<()>) {
            (Kinds, Task::none())
        }
        fn update(&mut self, _: &Core, _: ()) -> Task<()> {
            Task::none()
        }
        fn view<'a>(&'a self, _: &'a Core) -> Element<'a, ()> {
            iced::widget::text("main").into()
        }
        fn window_title(&self, _: &Core, w: &Window) -> String {
            w.kind.clone()
        }
    }

    #[test]
    fn a_window_still_opening_is_routed_by_its_kind() {
        let _turn = PENDING_TURN.lock().unwrap_or_else(|e| e.into_inner());
        let main = window::Id::unique();
        let core = Core {
            id: Kinds::ID,
            name: Kinds::NAME,
            version: Kinds::VERSION,
            args: Args::parse(Vec::new(), PathBuf::from("/")),
            window_size: Size::new(960.0, 640.0),
            window: Some(main),
            windows: Vec::new(),
            remember_windows: false,
            main_spec: WindowSpec::main(&Settings::default()),
        };
        let mut r = Runtime { app: Kinds, core, settings: Settings::default(), dirty: false, opening: Vec::new() };
        let before: Vec<window::Id> = PENDING.lock().unwrap().iter().map(|(id, _)| *id).collect();
        let _: Task<()> = r.core.open_window(WindowSpec::new("viewer").remember(false));
        let id = PENDING.lock().unwrap().iter().map(|(id, _)| *id).find(|id| !before.contains(id)).expect("asked for");
        // iced asks for the first title (and view) before `Opened` comes back
        r.note_opening();
        assert_eq!(title(&r, id), "viewer", "routed by its kind, not drawn as the main window");
        assert_eq!(title(&r, main), "Kinds");
        // once open, the runtime's own record takes over
        let _ = update(&mut r, Message::Opened(id, Size::new(720.0, 520.0)));
        assert!(r.opening.iter().all(|w| w.id != id), "no longer opening");
        assert_eq!(r.core.window(id).map(|w| w.kind.as_str()), Some("viewer"));
        assert_eq!(title(&r, id), "viewer");
    }

    #[test]
    fn a_second_launch_opens_one_main_window_when_the_app_opens_one_too() {
        let _turn = PENDING_TURN.lock().unwrap_or_else(|e| e.into_inner());
        // a resident app with no window: the runtime opens the main window for
        // a second launch, and the app's `activate` asks for one as well
        let core = Core {
            id: Kinds::ID,
            name: Kinds::NAME,
            version: Kinds::VERSION,
            args: Args::parse(Vec::new(), PathBuf::from("/")),
            window_size: Size::new(960.0, 640.0),
            window: None,
            windows: Vec::new(),
            remember_windows: false,
            main_spec: WindowSpec::main(&Settings { remember_windows: false, ..Settings::default() }),
        };
        let before: Vec<window::Id> = PENDING.lock().unwrap().iter().map(|(id, _)| *id).collect();
        let fresh = || -> Vec<(window::Id, String)> {
            PENDING
                .lock()
                .unwrap()
                .iter()
                .filter(|(id, _)| !before.contains(id))
                .map(|(id, s)| (*id, s.kind.clone()))
                .collect()
        };
        let _: Task<()> = core.open_main_window();
        let _: Task<()> = core.open_window(WindowSpec::new(MAIN).remember(false));
        let _: Task<()> = core.open_main_window();
        let asked = fresh();
        assert_eq!(asked.len(), 1, "one main window, not two drawing the same view: {asked:?}");
        assert_eq!(asked[0].1, MAIN);
        // another kind still opens beside it
        let _: Task<()> = core.open_window(WindowSpec::new("viewer").remember(false));
        assert_eq!(fresh().len(), 2);
        PENDING.lock().unwrap().retain(|(id, _)| before.contains(id));
    }

    #[test]
    fn percent_decoding_is_bytewise() {
        assert_eq!(percent_decode("a%20b"), "a b");
        assert_eq!(percent_decode("%E1%83%A1"), "ს");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz"), "%zz");
    }
}
