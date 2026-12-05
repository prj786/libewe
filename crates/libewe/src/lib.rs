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
//!
//! ```ignore
//! use ewe::prelude::*;
//! ```

pub mod app;
pub mod desktop;
pub mod dialog;
pub mod focus;
pub mod font;
pub mod i18n;
pub mod icon;
pub mod motion;
pub mod notify;
pub mod selection;
pub mod shortcuts;
pub mod theme;
pub mod typography;
pub mod widget;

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
