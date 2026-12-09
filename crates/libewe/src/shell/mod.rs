//! `ewe::shell` (feature `shell`): draw a desktop shell — the bar, the dock,
//! panels, overlays, the desktop layer, popups and the lock screen — on
//! Wayland's layer shell, with every comfort of [`crate::app`].
//!
//! A shell is a type that implements [`Shell`]: its state, its messages,
//! `update`, and two answers the runtime asks after every update —
//! **which surfaces it wants now** ([`Shell::surfaces`]) and **what each one
//! shows** ([`Shell::view`]). [`run`] does the rest:
//!
//! - **Surfaces are declared, not managed.** Return a bar per output and
//!   one comes up on a monitor plugged in, and goes with it; drop Quick
//!   settings from the list and it closes; move the bar to the bottom edge
//!   and drop the docks (the merged taskbar) and the runtime moves and closes
//!   them. Hidden is destroyed: no surface sits on screen with an empty
//!   buffer (a 1080p CPU buffer costs ~9 MB).
//! - **Sized to their content.** A [`Extent::Content`] axis is measured from
//!   the view before the surface opens, and followed when the content (or the
//!   text size, or the theme) changes. Popups are measured, then opened at
//!   their anchor ([`anchor`]), and moved when either changes.
//! - **Per output, fractional scale.** [`Core::outputs`] follows hotplug;
//!   surfaces render at the output's (fractional) scale through
//!   `wp_fractional_scale_v1` and `wp_viewporter`.
//! - **Input.** [`input_mask`] limits the input region to a box (QML's
//!   `mask: Region`); [`Surface::click_through`] takes none;
//!   [`Keyboard`] says who gets the keyboard; Esc sends a surface's
//!   `on_close`; [`Surface::close_on_outside_click`] closes a panel on a click
//!   anywhere else (`hyprland-focus-grab-v1`; losing the keyboard elsewhere).
//! - **The session lock** (`ext-session-lock-v1`): [`Shell::locked`] says
//!   whether the session should be locked; the runtime locks it and draws
//!   [`Shell::view_lock`] on every output (one plugged in while locked too).
//!   A locker that exits or crashes leaves the session locked.
//! - **Only what changed is redrawn.** After every update the runtime asks
//!   [`Shell::refresh`] which surfaces may show something else now, and
//!   re-measures, rebuilds and redraws only those; the rest keep their last
//!   frame (an animation on one surface costs the others nothing). The
//!   default answer is everything, which is always right; a shell that
//!   answers less records what its views read ([`viewing`]).
//! - **The app runtime's comforts:** the ewe fonts with Geist as the default,
//!   the live theme (`theme-tokens.json` watched; sizes re-measured), a focus
//!   scope per surface (Tab, Shift+Tab, Escape), motion, the catalogue, the
//!   `--version` JSON.
//!
//! ```ignore
//! use ewe::shell::{Core, Shell, Surface, SurfaceId};
//!
//! impl Shell for Desk {
//!     type Message = Msg;
//!     const ID: &'static str = "ewe-shell";
//!     const NAME: &'static str = "ewe";
//!     const VERSION: &'static str = env!("CARGO_PKG_VERSION");
//!     fn init(_: &Core) -> (Self, Task<Msg>) { (Desk::default(), Task::none()) }
//!     fn update(&mut self, _: &Core, msg: Msg) -> Task<Msg> { todo!() }
//!     fn surfaces(&self, core: &Core) -> Vec<Surface<Msg>> {
//!         let mut s: Vec<_> = core.outputs.iter().map(|o| Surface::bar(o.id)).collect();
//!         if self.quick_settings {
//!             s.push(Surface::panel("quick-settings").on_close(Msg::CloseQs).close_on_outside_click(true));
//!         }
//!         s
//!     }
//!     fn view<'a>(&'a self, core: &'a Core, surface: &'a SurfaceId) -> Element<'a, Msg> {
//!         match surface.name.as_str() { "bar" => self.bar(), _ => self.quick_settings() }
//!     }
//! }
//!
//! fn main() -> ewe::shell::Result { ewe::shell::run::<Desk>() }
//! ```

#![warn(missing_docs)]

mod clock;
mod grab;
mod measure;
mod output;
mod plan;
mod runtime;
mod surface;
pub mod viewing;
mod widgets;

use iced::{Size, Subscription, Task, window};

pub use clock::minutes;
pub use output::{Output, OutputId};
pub use runtime::run;
pub use surface::{Edges, Extent, Keyboard, Kind, Layer, Placement, Surface, SurfaceId, Zone};
pub use widgets::{Anchor, InputMask, anchor, floating, input_mask, shadow_room};

use crate::Element;
use crate::app::Args;
use crate::shortcuts::Shortcuts;

/// What [`run`] returns.
pub type Result = std::result::Result<(), iced_exwlshell::Error>;

/// Which surfaces an update may have changed ([`Shell::refresh`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refresh {
    /// Every surface (the right answer whenever the shell cannot tell).
    All,
    /// These surfaces, and no other (empty: nothing on screen changed). A
    /// surface the runtime does not have is ignored; one it is about to
    /// open is built anyway.
    Only(Vec<SurfaceId>),
}

impl Refresh {
    /// Nothing changed.
    pub fn none() -> Refresh {
        Refresh::Only(Vec::new())
    }

    /// Whether `id` is in it.
    pub fn includes(&self, id: &SurfaceId) -> bool {
        match self {
            Refresh::All => true,
            Refresh::Only(ids) => ids.contains(id),
        }
    }

    /// Whether it is everything.
    pub fn is_all(&self) -> bool {
        matches!(self, Refresh::All)
    }

    /// Both together.
    pub fn merge(&mut self, other: Refresh) {
        match (&mut *self, other) {
            (Refresh::All, _) => {}
            (_, Refresh::All) => *self = Refresh::All,
            (Refresh::Only(mine), Refresh::Only(theirs)) => {
                for id in theirs {
                    if !mine.contains(&id) {
                        mine.push(id);
                    }
                }
            }
        }
    }
}

/// Where the session lock stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LockState {
    /// Not locked.
    #[default]
    Unlocked,
    /// Asked for; the compositor has not confirmed it yet (the lock surfaces
    /// are being drawn).
    Locking,
    /// Locked: only the lock surfaces show and take input.
    Locked,
}

/// What the compositor said about the lock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockEvent {
    /// The session is locked.
    Locked,
    /// The compositor refused (another locker holds it, or it has none).
    Denied,
    /// The compositor ended the lock itself.
    Finished,
}

/// One of the shell's surfaces as it is on screen.
#[derive(Debug, Clone, PartialEq)]
pub struct Mapped {
    /// Which surface.
    pub id: SurfaceId,
    /// Its iced window.
    pub window: window::Id,
    /// Its size in logical pixels, once the compositor has configured it.
    pub size: Option<Size>,
    /// The output it is on, once the compositor has said.
    pub output: Option<OutputId>,
}

/// What the runtime knows that the shell reads: its identity, the outputs,
/// the lock, the surfaces on screen.
#[derive(Debug, Clone)]
pub struct Core {
    /// The shell's id ([`Shell::ID`]).
    pub id: &'static str,
    /// Its name ([`Shell::NAME`]).
    pub name: &'static str,
    /// Its version ([`Shell::VERSION`]).
    pub version: &'static str,
    /// What it was started with.
    pub args: Args,
    /// The connected outputs, in the order they appeared.
    pub outputs: Vec<Output>,
    /// Where the session lock stands.
    pub lock: LockState,
    /// The surfaces on screen (popups and panels included, lock surfaces not).
    pub mapped: Vec<Mapped>,
}

impl Core {
    /// An output by id.
    pub fn output(&self, id: OutputId) -> Option<&Output> {
        self.outputs.iter().find(|o| o.id == id)
    }

    /// One of the shell's surfaces, if it is on screen.
    pub fn surface(&self, id: &SurfaceId) -> Option<&Mapped> {
        self.mapped.iter().find(|m| &m.id == id)
    }

    /// A core for tests and screenshots: no outputs but `outputs`, nothing
    /// mapped, unlocked.
    pub fn headless(id: &'static str, name: &'static str, version: &'static str, outputs: Vec<Output>) -> Core {
        Core { id, name, version, args: Args::default(), outputs, lock: LockState::Unlocked, mapped: Vec::new() }
    }
}

/// A desktop shell. See the [module docs](self).
pub trait Shell: Sized + 'static {
    /// What its views and subscriptions send.
    type Message: Clone + std::fmt::Debug + Send + 'static;

    /// The process name, the app id `--version` prints (`ewe-shell`).
    const ID: &'static str;
    /// Its name for people (`ewe`).
    const NAME: &'static str;
    /// Its version.
    const VERSION: &'static str;

    /// The first state, before any output is known.
    fn init(core: &Core) -> (Self, Task<Self::Message>);

    /// Handle a message.
    fn update(&mut self, core: &Core, message: Self::Message) -> Task<Self::Message>;

    /// Every surface it wants on screen now (asked after every update and
    /// every output change). Lock surfaces are not in it: see [`Shell::locked`].
    fn surfaces(&self, core: &Core) -> Vec<Surface<Self::Message>>;

    /// Which surfaces may show something else after the update that just
    /// ran (asked once per update, after [`Shell::surfaces`]). The runtime
    /// re-measures, rebuilds and redraws only these; every other surface
    /// keeps its last frame and its widget state until something reaches it.
    /// Lock surfaces are always redrawn.
    ///
    /// The default is [`Refresh::All`] — always right, and what every update
    /// cost before. A shell that answers less must be sure: a surface left
    /// out that did change stays stale on screen. ewe-shell's host records
    /// what each view read (every read of its context goes through a
    /// recorder keyed by [`viewing::surface`]) and which parts an update
    /// touched, and answers from that; theme and output changes are
    /// everything regardless.
    fn refresh(&mut self, _core: &Core) -> Refresh {
        Refresh::All
    }

    /// What a surface shows. A content-sized surface's root must be `Shrink`
    /// on that axis.
    fn view<'a>(&'a self, core: &'a Core, surface: &'a SurfaceId) -> Element<'a, Self::Message>;

    /// Whether the session should be locked now. The runtime locks it (and
    /// unlocks it) to match; [`Core::lock`] says where it stands.
    fn locked(&self) -> bool {
        false
    }

    /// The lock surface of one output (`output` is `None` for the moment
    /// before the compositor says which).
    fn view_lock<'a>(&'a self, _core: &'a Core, _output: Option<&'a Output>) -> Element<'a, Self::Message> {
        crate::widget::space().into()
    }

    /// The compositor locked, refused, or ended the lock.
    fn lock_changed(&mut self, _core: &Core, _event: LockEvent) -> Task<Self::Message> {
        Task::none()
    }

    /// An output came, changed or went ([`Core::outputs`] has the new set).
    fn outputs_changed(&mut self, _core: &Core) -> Task<Self::Message> {
        Task::none()
    }

    /// Its subscriptions (clocks, system watchers).
    fn subscription(&self) -> Subscription<Self::Message> {
        Subscription::none()
    }

    /// The theme changed (already applied).
    fn theme_changed(&mut self, _core: &Core) -> Task<Self::Message> {
        Task::none()
    }

    /// Its shortcuts, for keys pressed in a surface that has the keyboard.
    fn shortcuts(&self) -> Shortcuts<Self::Message> {
        Shortcuts::default()
    }
}
