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

use iced::futures::SinkExt;
use iced::{Size, Subscription, Task, window};
use tokio::sync::mpsc;

use crate::theme::{self, Theme};

use crate::{Element, font};

mod single;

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
    /// Close the app when its window closes.
    pub exit_on_close: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            size: Size::new(960.0, 640.0),
            min_size: Some(Size::new(360.0, 320.0)),
            resizable: true,
            single_instance: true,
            exit_on_close: true,
        }
    }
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
    /// The window's size in logical pixels.
    pub window_size: Size,
    /// The main window, once it is open.
    pub window: Option<window::Id>,
}

impl Core {
    /// True below 720px of window width: the rail shows icons only.
    pub fn compact(&self) -> bool {
        self.window_size.width < crate::widget::shell::RAIL_COMPACT_BELOW
    }

    /// The active theme (process-wide; see [`crate::theme::current`]).
    pub fn theme(&self) -> Theme {
        theme::current()
    }

    /// A core for rendering outside the runtime: screenshots, tests, previews.
    pub fn headless(id: &'static str, name: &'static str, version: &'static str, window_size: Size) -> Core {
        Core { id, name, version, args: Args::default(), window_size, window: None }
    }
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
    /// page). The window is already raised.
    fn activate(&mut self, _core: &Core, _args: Args) -> Task<Self::Message> {
        Task::none()
    }

    /// The theme changed (scheme, accent, Text size…). Most apps need nothing
    /// here: views are rebuilt with the new tokens anyway.
    fn theme_changed(&mut self, _core: &Core) -> Task<Self::Message> {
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
    /// A second launch handed over its arguments.
    Activate(Args),
    /// The main window opened.
    Opened(window::Id),
    /// A window got a new size, in logical pixels.
    Resized(window::Id, Size),
}

struct Runtime<A: App> {
    app: A,
    core: Core,
}

static ACTIVATIONS: OnceLock<Mutex<Option<mpsc::UnboundedReceiver<Args>>>> = OnceLock::new();

/// Run an ewe app. Handles `--version`, single instance, the window, the fonts
/// and the live theme, then hands over to `A`.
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

    let window = window::Settings {
        size: settings.size,
        min_size: settings.min_size,
        resizable: settings.resizable,
        // Hyprland draws borders and no title bar whatever is asked; asking for
        // none keeps winit's fallback frame away on anything else.
        decorations: false,
        exit_on_close_request: settings.exit_on_close,
        platform_specific: window::settings::PlatformSpecific {
            application_id: A::ID.to_string(),
            ..Default::default()
        },
        ..Default::default()
    };

    let mut application = iced::application(move || boot::<A>(args.clone(), settings.size), update::<A>, view::<A>)
        .title(|r: &Runtime<A>| r.app.title())
        .theme(|_: &Runtime<A>| theme::current())
        .subscription(subscription::<A>)
        .window(window)
        .default_font(font::SANS);
    for face in font::FILES {
        application = application.font(*face);
    }
    application.run()
}

fn boot<A: App>(args: Args, size: Size) -> (Runtime<A>, Task<Message<A::Message>>) {
    let core = Core { id: A::ID, name: A::NAME, version: A::VERSION, args, window_size: size, window: None };
    let (app, task) = A::init(&core);
    let opened = window::oldest().and_then(|id| Task::done(Message::Opened(id)));
    (Runtime { app, core }, Task::batch([task.map(Message::App), opened]))
}

fn update<A: App>(r: &mut Runtime<A>, message: Message<A::Message>) -> Task<Message<A::Message>> {
    match message {
        Message::App(m) => r.app.update(&r.core, m).map(Message::App),
        Message::Theme(tokens) => {
            theme::set((*tokens).clone());
            r.app.theme_changed(&r.core).map(Message::App)
        }
        Message::Activate(args) => {
            let raise = match r.core.window {
                Some(id) => window::gain_focus(id),
                None => Task::none(),
            };
            let task = r.app.activate(&r.core, args).map(Message::App);
            Task::batch([raise, task])
        }
        Message::Opened(id) => {
            r.core.window = Some(id);
            Task::none()
        }
        Message::Resized(id, size) => {
            if r.core.window.is_none_or(|w| w == id) {
                r.core.window_size = size;
            }
            Task::none()
        }
    }
}

fn view<A: App>(r: &Runtime<A>) -> Element<'_, Message<A::Message>> {
    // The focus scope gives every app Tab / Shift+Tab / Escape (see `crate::focus`).
    crate::focus::scope(r.app.view(&r.core).map(Message::App)).into()
}

fn subscription<A: App>(r: &Runtime<A>) -> Subscription<Message<A::Message>> {
    Subscription::batch([
        r.app.subscription().map(Message::App),
        Subscription::run(theme_stream).map(Message::Theme),
        Subscription::run(activation_stream).map(Message::Activate),
        window::resize_events().map(|(id, size)| Message::Resized(id, size)),
    ])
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
    fn percent_decoding_is_bytewise() {
        assert_eq!(percent_decode("a%20b"), "a b");
        assert_eq!(percent_decode("%E1%83%A1"), "ს");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz"), "%zz");
    }
}
