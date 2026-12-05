//! The ewe theme for iced.
//!
//! [`Theme`] wraps the resolved [`Tokens`] and implements every iced widget
//! `Catalog` with **ewe classes** ([`Button`], [`Container`], [`Text`] …): a
//! component asks for a role (`Button::Secondary`, `Container::Pane`), the theme
//! decides the value from the tokens. Nothing in an app names a colour.
//!
//! The theme is process-global, like the desktop's: [`current`] is what every
//! widget constructor reads for sizes (a text style's size moves with Text
//! size, a control's height with Density), and the runtime swaps it when
//! `theme-tokens.json` changes. Colours are read at draw time from the `Theme`
//! iced hands to each widget, so a scheme switch repaints without rebuilding.

#![warn(missing_docs)]

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, RwLock};

pub use ewe_tokens::{Mode, Rgba, Tokens};
use iced::{Background, Border, Color, Shadow, Vector, border};

mod catalog;

pub use catalog::*;

static CURRENT: LazyLock<RwLock<Theme>> = LazyLock::new(|| RwLock::new(Theme::new(Tokens::load())));
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// The active theme. Cheap: two `Arc` clones.
pub fn current() -> Theme {
    CURRENT.read().map(|t| t.clone()).unwrap_or_else(|e| e.into_inner().clone())
}

thread_local! {
    /// Tokens a subtree is being built with ([`scoped`]); `None` outside one.
    static SCOPED: std::cell::RefCell<Option<Arc<Tokens>>> = const { std::cell::RefCell::new(None) };
}

/// The active tokens (sizes, type styles, motion) — what widget constructors read.
/// Inside [`scoped`] they are the scope's.
pub fn tokens() -> Arc<Tokens> {
    if let Some(t) = SCOPED.with(|s| s.borrow().clone()) {
        return t;
    }
    CURRENT.read().map(|t| t.tokens.clone()).unwrap_or_else(|e| e.into_inner().tokens.clone())
}

/// Build part of a view under other tokens — a preview of a look preset or a
/// scheme drawn with that look's own sizes, radii and outlines. Constructors
/// called inside `build` read `tokens` (layout); wrap the result in
/// [`with_theme`] so it is painted with them too. Scopes nest; the previous
/// tokens come back when `build` returns (or panics).
pub fn scoped<R>(tokens: Arc<Tokens>, build: impl FnOnce() -> R) -> R {
    struct Restore(Option<Arc<Tokens>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            let previous = self.0.take();
            SCOPED.with(|s| *s.borrow_mut() = previous);
        }
    }
    let _restore = Restore(SCOPED.with(|s| s.borrow_mut().replace(tokens)));
    build()
}

/// `content` painted with `theme` instead of the window's (what [`scoped`]
/// builds, drawn with the same tokens).
pub fn with_theme<'a, Message: 'a>(
    theme: Theme,
    content: impl Into<crate::Element<'a, Message>>,
) -> crate::Element<'a, Message> {
    iced::widget::themer(Some(theme), content).into()
}

/// Make `tokens` the active theme. The app runtime calls this when
/// `theme-tokens.json` changes; tests and the gallery call it to switch schemes.
pub fn set(tokens: Tokens) -> Theme {
    let theme = Theme::new(tokens);
    match CURRENT.write() {
        Ok(mut t) => *t = theme.clone(),
        Err(e) => *e.into_inner() = theme.clone(),
    }
    theme
}

/// The ewe theme: tokens plus a name that changes whenever they do (iced uses
/// the name to notice a theme change cheaply).
#[derive(Clone)]
pub struct Theme {
    tokens: Arc<Tokens>,
    name: Arc<str>,
}

impl std::fmt::Debug for Theme {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Theme").field("name", &self.name).finish()
    }
}

impl PartialEq for Theme {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
    }
}

impl Default for Theme {
    fn default() -> Self {
        current()
    }
}

impl Theme {
    /// A theme for this token set.
    pub fn new(tokens: Tokens) -> Theme {
        let generation = GENERATION.fetch_add(1, Ordering::Relaxed);
        let name: Arc<str> = format!("ewe:{}:{generation}", tokens.scheme.slug).into();
        Theme { tokens: Arc::new(tokens), name }
    }

    /// Ewe Dark, regardless of the person's scheme (lock screen, power menu and
    /// screensaver always use it; so may a fullscreen player).
    pub fn ewe_dark() -> Theme {
        Theme::new(Tokens::ewe_dark().clone())
    }

    /// Ewe Light, regardless of the person's scheme.
    pub fn ewe_light() -> Theme {
        Theme::new(Tokens::ewe_light().clone())
    }

    /// The resolved tokens.
    pub fn tokens(&self) -> &Tokens {
        &self.tokens
    }

    /// Dark or light.
    pub fn mode(&self) -> Mode {
        self.tokens.mode
    }

    /// The colour roles.
    pub fn colors(&self) -> &ewe_tokens::Colors {
        &self.tokens.color
    }
}

/// A token colour as an iced colour.
pub fn color(c: Rgba) -> Color {
    Color { r: c.r, g: c.g, b: c.b, a: c.a }
}

/// A token colour as an iced background.
pub fn bg(c: Rgba) -> Background {
    Background::Color(color(c))
}

/// A border of `width` in `c`, rounded by `radius`.
pub fn outline(c: Rgba, width: f32, radius: f32) -> Border {
    Border { color: color(c), width, radius: border::radius(radius) }
}

/// No border, rounded by `radius` (fills need the radius too).
pub fn rounded(radius: f32) -> Border {
    Border { color: Color::TRANSPARENT, width: 0.0, radius: border::radius(radius) }
}

/// A token shadow as an iced shadow (none → no shadow).
pub fn shadow(s: Option<ewe_tokens::Shadow>) -> Shadow {
    match s {
        Some(s) => Shadow { color: color(s.color), offset: Vector::new(s.x, s.y), blur_radius: s.blur },
        None => Shadow::default(),
    }
}

impl iced::theme::Base for Theme {
    fn default(_preference: iced::theme::Mode) -> Self {
        // ewe decides dark or light in ewe.conf, not the toolkit's guess.
        current()
    }

    fn mode(&self) -> iced::theme::Mode {
        match self.tokens.mode {
            Mode::Dark => iced::theme::Mode::Dark,
            Mode::Light => iced::theme::Mode::Light,
        }
    }

    fn base(&self) -> iced::theme::Style {
        let c = &self.tokens.color;
        iced::theme::Style { background_color: color(c.surface_base), text_color: color(c.text_primary) }
    }

    fn palette(&self) -> Option<iced::theme::Palette> {
        let c = &self.tokens.color;
        Some(iced::theme::Palette {
            background: color(c.surface_base),
            text: color(c.text_primary),
            primary: color(c.accent),
            success: color(c.success),
            warning: color(c.warning),
            danger: color(c.danger),
        })
    }

    fn name(&self) -> &str {
        &self.name
    }
}
