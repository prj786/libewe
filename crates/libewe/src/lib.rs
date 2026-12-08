//! # libewe — the ewe toolkit
//!
//! iced, with ewe's design system, app shell and desktop integration — what
//! libcosmic is to COSMIC, libewe is to ewe. Every ewe app built on it looks and
//! behaves like the shell around it, follows the person's scheme, accent, look
//! presets and accessibility modes live, and keeps the house rules (one writer
//! of `ewe.conf`, JSON on stdout, no secrets in the file).
//!
//! - [`theme`]: the [`Theme`] (tokens from `theme-tokens.json`) and the ewe
//!   classes every iced widget is drawn with.
//! - [`typography`], [`icon`], [`font`]: the type scale, Lucide, Geist.
//! - [`widget`]: the design system's components.
//! - [`motion`]: the motion table, tweens, loops and self-animating canvases.
//! - [`focus`]: keyboard focus for every control — Tab order, the focus ring,
//!   Enter/Space, arrow-key groups, scrolling the focused control into view.
//! - [`selection`]: which items are selected, the anchor and the cursor; how
//!   clicks and keys change them.
//! - [`shortcuts`]: the app's shortcut map, dispatched by the runtime, shown
//!   as key caps.
//! - [`app`]: the runtime — windows (more than one), remembered sizes, app id,
//!   single instance, `--version`, live theme, shortcuts, the app shell (rail,
//!   header, pane).
//! - [`desktop`]: `ewe.conf` (read, follow, write through `ewe-conf`), app
//!   state, XDG, desktop entries, icons, default apps, open, recent files.
//! - [`dialog`]: open / save through the portal — the shell's own picker.
//! - [`notify`]: notifications with actions.
//! - [`i18n`]: Fluent catalogues in the machine's language, [`tr!`].
//! - `test` (feature `test-utils`, for `[dev-dependencies]`): the simulator
//!   with the ewe fonts and a pinned scheme, golden screenshots, and the
//!   screenshot runner behind `cargo ewe shot`.
//!
//! ```ignore
//! use ewe::prelude::*;
//! ```
//!
//! ## A quick tour
//!
//! `cargo install --git https://github.com/prj786/libewe cargo-ewe`, then
//! `cargo ewe new ewe-foo` writes a complete app (shell, settings, catalogues,
//! tests, screenshots, PKGBUILD, CI). The guide, `docs/GUIDE.md` in the
//! repository, walks through all of it; this is the short version.
//!
//! An app is a type that implements [`app::App`]: its state, its messages,
//! `update` and `view`. [`app::run`] does the rest — `--version` JSON, one
//! instance, the window, the fonts, the live theme, Tab and Escape:
//!
//! ```ignore
//! use ewe::app::{App, Core};
//! use ewe::prelude::*;
//! use ewe::widget::{button, column, header_bar, window};
//!
//! struct Hello { waves: u32 }
//!
//! #[derive(Debug, Clone)]
//! enum Message { Wave }
//!
//! impl App for Hello {
//!     type Message = Message;
//!     const ID: &'static str = "ewe-hello"; // binary = Wayland app id = StartupWMClass
//!     const NAME: &'static str = "ewe Hello";
//!     const VERSION: &'static str = env!("CARGO_PKG_VERSION");
//!     fn init(_: &Core) -> (Self, Task<Message>) { (Hello { waves: 0 }, Task::none()) }
//!     fn update(&mut self, _: &Core, Message::Wave: Message) -> Task<Message> { self.waves += 1; Task::none() }
//!     fn view<'a>(&'a self, _: &'a Core) -> Element<'a, Message> {
//!         let s = ewe::theme::tokens().size;
//!         let body = column![heading(format!("{} waves", self.waves)), button("Wave").primary().on_press(Message::Wave)];
//!         window(header_bar(Self::NAME), body.spacing(s.space_md).padding(s.space_lg))
//!     }
//! }
//!
//! fn main() -> iced::Result { ewe::app::run::<Hello>() }
//! ```
//!
//! - **Look**: build views from [`widget`] (the design system's components,
//!   one card each; `crates/libewe/API.md` is the naming every builder
//!   follows) and the [`typography`] helpers. Sizes come from
//!   [`theme::tokens()`] or a component's own `size(ControlSize | IconSize)`,
//!   colours from theme classes — never a raw number or colour.
//! - **Layout**: [`widget::app_shell`] (rail + pane) or [`widget::window`]
//!   (header bar + content); [`widget::page`] for a reading column.
//! - **Keyboard**: every control is a Tab stop already ([`focus`]).
//! - **Words**: [`tr!`] with the app's catalogue ([`i18n`]).
//! - **Saving**: [`desktop::set_conf`] for what follows the person
//!   (`ewe.conf`, through `ewe-conf`), [`desktop::app_state`] for what this
//!   computer remembers. Side effects run in a `Task`.
//! - **Testing**: `ewe::test::dark().app(&app, &core)`, then `click_text`,
//!   `tab`, `press`, `messages`; `cargo ewe shot` for screenshots and goldens.

pub mod app;
pub mod desktop;
pub mod dialog;
pub mod focus;
pub mod font;
pub mod i18n;
pub mod icon;
mod ime;
pub mod motion;
pub mod notify;
pub mod selection;
#[cfg(feature = "shell")]
pub mod shell;
pub mod shortcuts;
#[cfg(feature = "system")]
pub mod system;
pub mod theme;
pub mod transfer;
pub mod typography;
pub mod widget;

#[cfg(feature = "test-utils")]
pub mod test;

pub use ewe_desktop;
pub use ewe_tokens as tokens;
pub use iced;
pub use theme::Theme;

/// The renderer every libewe widget draws with (iced's: wgpu, or tiny-skia).
pub type Renderer = iced::Renderer;

/// An element drawn with the ewe theme.
pub type Element<'a, Message> = iced::Element<'a, Message, Theme, Renderer>;

/// The things almost every ewe app file uses.
pub mod prelude {
    pub use crate::Element;
    pub use crate::icon::{Icon, IconSize, icon};
    pub use crate::theme::{self, Theme, Tone};
    pub use crate::typography::{Type, body, body_strong, caption, heading, label, mono, overline, styled};
    pub use crate::widget::size::ControlSize;
    pub use iced::{Alignment, Length, Padding, Size, Subscription, Task};
}
