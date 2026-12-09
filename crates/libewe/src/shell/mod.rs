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
//! - **Tooltips are surfaces too.** [`crate::widget::tooltip`] on anything a
//!   shell draws opens, after the card's delay, a popup of its own against
//!   the hovered widget — centred on it, under a top strip and over a bottom
//!   one, never over the widget, with no grab — so a bar's tooltip is not
//!   clipped by the bar ([`tooltip`]). Nothing to declare: the runtime adds it.
//! - **Input.** [`input_mask`] limits the input region to a box (QML's
//!   `mask: Region`); [`Surface::click_through`] takes none;
//!   [`Keyboard`] says who gets the keyboard; Esc sends a surface's
//!   `on_close`; [`Surface::close_on_outside_click`] closes a panel on a click
//!   anywhere else (`hyprland-focus-grab-v1`; losing the keyboard elsewhere).
//! - **The session lock** (`ext-session-lock-v1`): [`Shell::locked`] says
//!   whether the session should be locked; the runtime locks it and draws
//!   [`Shell::view_lock`] on every output (one plugged in while locked too).
//!   A locker that exits or crashes leaves the session locked.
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
pub mod tooltip;
mod widgets;

use std::time::Duration;

use iced::{Size, Subscription, Task, window};

pub use clock::minutes;
pub use output::{Output, OutputId};
pub use runtime::run;
pub use surface::{Edges, Extent, Keyboard, Kind, Layer, Placement, Surface, SurfaceId, Zone};
pub use tooltip::{ShellTip, active as tooltips_active};
pub use widgets::{Anchor, InputMask, anchor, floating, input_mask, shadow_room};

use crate::Element;
use crate::app::Args;
use crate::shortcuts::Shortcuts;

/// What [`run`] returns.
pub type Result = std::result::Result<(), iced_exwlshell::Error>;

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

/// Whether a drawn frame went out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameOutcome {
    /// Committed to the compositor; a frame callback follows.
    Presented,
    /// The renderer found it the same as the frame on screen: no buffer,
    /// no commit.
    Unchanged,
    /// The compositor refused the present; the runtime draws again.
    Failed,
}

/// A frame the runtime drew and what it cost the UI thread —
/// [`Shell::slow_frame`] and the frame trace (`EWE_SHELL_TRACE=frames`)
/// read it.
#[derive(Debug, Clone)]
pub struct FrameReport {
    /// The surface, once it is mapped: `None` for a draw before its first
    /// map, or after it closed.
    pub surface: Option<SurfaceId>,
    /// Its iced window.
    pub window: window::Id,
    /// Its size in physical pixels.
    pub size: Size<u32>,
    /// How many events the draw handled with its redraw request.
    pub events: usize,
    /// iced's `UserInterface::update`: the draw's events and the relayout
    /// they ask for.
    pub update: Duration,
    /// `UserInterface::draw`: the widget tree into the renderer's
    /// primitives, and the input method's preedit.
    pub draw: Duration,
    /// `Compositor::present`: on the software renderer the damage diff, the
    /// raster and the commit; on wgpu the command encoding, the submit and
    /// the swapchain present — never the GPU's own time.
    pub present: Duration,
    /// Whether the frame went out.
    pub outcome: FrameOutcome,
    /// How long before the draw the surface's earliest unanswered input
    /// arrived, when there was one.
    pub input_age: Option<Duration>,
}

impl FrameReport {
    /// What the frame cost the UI thread: update + draw + present.
    pub fn cost(&self) -> Duration {
        self.update + self.draw + self.present
    }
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

    /// A frame that costs this long or more on the UI thread (its update,
    /// draw and present — [`FrameReport::cost`]) goes to
    /// [`Shell::slow_frame`], whether it was presented or not. `None` (the
    /// default) times no frame at all, unless `EWE_SHELL_TRACE=frames` asks
    /// for the frame trace.
    const SLOW_FRAME: Option<Duration> = None;

    /// A frame at or over [`Shell::SLOW_FRAME`]. Runs on the UI thread right
    /// after that frame: keep it to a log line.
    fn slow_frame(_report: &FrameReport) {}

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
