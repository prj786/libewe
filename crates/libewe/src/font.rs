//! ewe's faces: Geist (sans), Geist Mono and Lucide (icons), embedded.
//!
//! The design system ships Geist as variable WOFF2, which iced's font database
//! (fontdb, via cosmic-text) cannot read, so libewe embeds static TTF instances
//! cut from those exact files (`tools/font-instance.py`): sans 300–700 with
//! italic 400/600, mono 400–600 with italic 400. Georgian, Arabic, Hebrew and CJK
//! fall back to the system's Noto faces through cosmic-text's fallback.
//!
//! cosmic-text maps the generic "sans-serif" to Open Sans whatever fontconfig
//! says, so the runtime sets [`SANS`] as the default font explicitly.

use iced::Font;
use iced::font::{Family, Style, Weight};

/// Geist, regular. The default font of every libewe app.
pub const SANS: Font = Font::with_name("Geist");
/// Geist Mono, regular: numbers that must not shift, paths, code.
pub const MONO: Font = Font::with_name("Geist Mono");
/// Lucide, the icon face (glyph names are icon names, see [`crate::icon`]).
pub const ICONS: Font = Font::with_name("lucide");

/// Every embedded face, for the runtime to load at start.
pub const FILES: &[&[u8]] = &[
    include_bytes!("../../../assets/fonts/Geist-300.ttf"),
    include_bytes!("../../../assets/fonts/Geist-400.ttf"),
    include_bytes!("../../../assets/fonts/Geist-500.ttf"),
    include_bytes!("../../../assets/fonts/Geist-600.ttf"),
    include_bytes!("../../../assets/fonts/Geist-700.ttf"),
    include_bytes!("../../../assets/fonts/Geist-Italic-400.ttf"),
    include_bytes!("../../../assets/fonts/Geist-Italic-600.ttf"),
    include_bytes!("../../../assets/fonts/GeistMono-400.ttf"),
    include_bytes!("../../../assets/fonts/GeistMono-500.ttf"),
    include_bytes!("../../../assets/fonts/GeistMono-600.ttf"),
    include_bytes!("../../../assets/fonts/GeistMono-Italic-400.ttf"),
    include_bytes!("../../../assets/fonts/Lucide.ttf"),
];

/// A CSS-style numeric weight (100–900) as an iced weight.
pub fn weight(w: u16) -> Weight {
    match w {
        0..=149 => Weight::Thin,
        150..=249 => Weight::ExtraLight,
        250..=349 => Weight::Light,
        350..=449 => Weight::Normal,
        450..=549 => Weight::Medium,
        550..=649 => Weight::Semibold,
        650..=749 => Weight::Bold,
        750..=849 => Weight::ExtraBold,
        _ => Weight::Black,
    }
}

/// The font for a type style: family, weight and italic.
pub fn for_style(style: &ewe_tokens::TypeStyle) -> Font {
    let family = match style.family {
        ewe_tokens::Family::Sans => Family::Name("Geist"),
        ewe_tokens::Family::Mono => Family::Name("Geist Mono"),
    };
    Font {
        family,
        weight: weight(style.weight),
        style: if style.italic { Style::Italic } else { Style::Normal },
        ..Font::DEFAULT
    }
}

/// Geist at a weight.
pub const fn sans(weight: Weight) -> Font {
    Font { family: Family::Name("Geist"), weight, ..Font::DEFAULT }
}

/// Geist Mono at a weight.
pub const fn mono(weight: Weight) -> Font {
    Font { family: Family::Name("Geist Mono"), weight, ..Font::DEFAULT }
}
