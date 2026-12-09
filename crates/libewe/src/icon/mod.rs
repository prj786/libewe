//! Lucide icons, by name — the same face and names the shell uses.
//!
//! ```ignore
//! use ewe::icon::{icon, IconSize};
//! icon("search")                    // 16px, inherits the text colour
//! icon("trash-2").size(IconSize::Lg)
//! ```
//!
//! Icons are glyphs of the bundled `Lucide.ttf`, so size and tint go through the
//! text pipeline: an icon inside a primary button is `on-accent` with no extra
//! code. Names are Lucide's (`chevron-down`, `circle-check`); the table is
//! generated from the font (`tools/gen-lucide.py`), never typed in.
//!
//! The font has one stroke, which grows with the glyph: at 48px its lines are
//! 4px, where the Icon card keeps 2px. [`vector_icon`] draws the file-kind
//! icons as paths instead, with the card's stroke, or a `stroke_width` and an
//! optional `fill` (ewe Files' grid).

mod lucide;
mod paths;
mod turning;
mod vector;

pub use turning::{Turning, turning};
pub use vector::{VectorIcon, has_vector, vector_icon, vector_names};

use iced::alignment;
use iced::widget::{Text, text};

use crate::theme::{self, Text as TextClass, Theme};

/// Icon sizes: the design system's `icon-*` tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IconSize {
    /// `icon-xs` (12)
    Xs,
    /// `icon-sm` (14)
    Sm,
    /// `icon-md` (16) — the default.
    #[default]
    Md,
    /// `icon-lg` (20)
    Lg,
    /// `icon-xl` (24)
    Xl,
    /// `icon-2xl` (32)
    Xxl,
    /// `icon-3xl` (48)
    Xxxl,
    /// `icon-4xl` (64)
    Huge,
}

impl IconSize {
    /// The size in pixels under the active tokens.
    pub fn px(self) -> f32 {
        let t = theme::tokens();
        let s = &t.size;
        match self {
            IconSize::Xs => s.icon_xs,
            IconSize::Sm => s.icon_sm,
            IconSize::Md => s.icon_md,
            IconSize::Lg => s.icon_lg,
            IconSize::Xl => s.icon_xl,
            IconSize::Xxl => s.icon_2xl,
            IconSize::Xxxl => s.icon_3xl,
            IconSize::Huge => s.icon_4xl,
        }
    }
}

/// Every icon name in the bundled font, sorted.
pub fn names() -> impl Iterator<Item = &'static str> {
    lucide::TABLE.iter().map(|(n, _)| *n)
}

/// The codepoint of a Lucide icon, if the font has it. Current names resolve
/// even where the bundled font still uses the old one (`circle-check` →
/// `check-circle`).
pub fn codepoint(name: &str) -> Option<char> {
    let find = |name: &str| lucide::TABLE.binary_search_by(|(n, _)| (*n).cmp(name)).ok().map(|i| lucide::TABLE[i].1);
    find(name).or_else(|| {
        let i = lucide::ALIASES.binary_search_by(|(n, _)| (*n).cmp(name)).ok()?;
        find(lucide::ALIASES[i].1)
    })
}

/// Whether the bundled font has an icon of this name.
pub fn exists(name: &str) -> bool {
    codepoint(name).is_some()
}

/// What an unknown name draws: Lucide's `circle-help`, so a typo is visible
/// instead of an empty box (and a debug build says which name).
const MISSING: &str = "circle-help";

/// An icon builder. Converts into an iced `Text` (and so into an `Element`).
#[derive(Debug, Clone, Copy)]
pub struct Icon {
    glyph: char,
    size: f32,
    class: TextClass,
}

/// A Lucide icon at `icon-md`, in the surrounding text colour.
pub fn icon(name: &str) -> Icon {
    let glyph = codepoint(name).unwrap_or_else(|| {
        #[cfg(debug_assertions)]
        eprintln!("libewe: no Lucide icon named {name:?}");
        codepoint(MISSING).unwrap_or('?')
    });
    Icon { glyph, size: IconSize::Md.px(), class: TextClass::Inherit }
}

impl Icon {
    /// One of the `icon-*` sizes.
    pub fn size(mut self, size: IconSize) -> Self {
        self.size = size.px();
        self
    }

    /// An exact pixel size, for components whose spec ties the icon to another
    /// token (a key cap's icon is `line-height-xs`).
    pub fn px(mut self, px: f32) -> Self {
        self.size = px;
        self
    }

    /// Tint with a text role (`Text::Secondary`, `Text::Tone(Tone::Danger)` …).
    pub fn class(mut self, class: TextClass) -> Self {
        self.class = class;
        self
    }

    /// The icon set as text the way the shell sets its glyphs
    /// ([`crate::widget::typeset()`]): unhinted, its box the glyph's advance
    /// as FreeType gives it (20px: 19 63/64) and the font's own height.
    pub fn typeset(self) -> crate::widget::Typeset<'static> {
        crate::widget::typeset(self.glyph.to_string()).font(crate::font::ICONS).size(self.size).class(self.class)
    }

    /// The glyph as a `char` (for drawing on a canvas).
    pub fn glyph(&self) -> char {
        self.glyph
    }

    pub fn into_text<'a>(self) -> Text<'a, Theme> {
        text(self.glyph.to_string())
            .font(crate::font::ICONS)
            .size(self.size)
            .line_height(iced::Pixels(self.size))
            .width(self.size)
            .height(self.size)
            .align_x(alignment::Horizontal::Center)
            .align_y(alignment::Vertical::Center)
            .shaping(text::Shaping::Basic)
            .class(self.class)
    }
}

impl<'a> From<Icon> for Text<'a, Theme> {
    fn from(icon: Icon) -> Self {
        icon.into_text()
    }
}

impl<'a, Message: 'a> From<Icon> for crate::Element<'a, Message> {
    fn from(icon: Icon) -> Self {
        icon.into_text().into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_sorted_and_unique() {
        let t = &lucide::TABLE;
        assert!(t.len() > 1500);
        assert!(t.windows(2).all(|w| w[0].0 < w[1].0), "TABLE must be strictly sorted by name");
        let a = &lucide::ALIASES;
        assert!(a.windows(2).all(|w| w[0].0 < w[1].0), "ALIASES must be strictly sorted by name");
        for (new, old) in a.iter() {
            assert!(codepoint(new).is_some(), "alias {new} -> {old} resolves");
        }
    }

    #[test]
    fn the_shells_glyphs_resolve() {
        // the codepoints Theme.qml uses for the same names
        assert_eq!(codepoint("search"), Some('\u{e151}'));
        assert_eq!(codepoint("x"), Some('\u{e1b2}'));
        assert_eq!(codepoint("chevron-down"), Some('\u{e06d}'));
        assert!(exists(MISSING));
        assert!(!exists("not-an-icon"));
        // the Dock card's Overview glyph: the font calls it `layers-3`
        assert_eq!(codepoint("layers"), codepoint("layers-3"));
        assert_eq!(codepoint("layers"), Some('\u{e529}'));
    }

    #[test]
    fn the_design_system_icons_exist() {
        // design/system/assets/Icons/*.svg — every one is in the font
        for n in [
            "battery-charging",
            "battery-full",
            "bell",
            "bluetooth",
            "calendar",
            "check",
            "chevron-down",
            "chevron-right",
            "circle-check",
            "circle-x",
            "download",
            "folder",
            "info",
            "lock",
            "mic",
            "minus",
            "monitor",
            "moon",
            "package",
            "pause",
            "play",
            "plus",
            "power",
            "search",
            "settings",
            "sun",
            "terminal",
            "triangle-alert",
            "user",
            "volume-2",
            "volume-x",
            "wifi-off",
            "wifi",
            "x",
        ] {
            assert!(exists(n), "{n}");
        }
    }
}
