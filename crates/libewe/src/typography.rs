//! The type scale: text in a design-system style.
//!
//! ```ignore
//! use ewe::typography::{body, caption, heading, Type, styled};
//! heading("Displays")                 // h2: 22/28, 600
//! body("Changes apply right away.")    // 13/18, 400
//! caption("2 minutes ago").class(Text::Muted)
//! styled(Type::MonoNumeric, "42 %")
//! ```
//!
//! Sizes and line heights come from the active tokens, so Text size (115 %,
//! 130 %) applies to every label without the app doing anything. Tracking
//! (letter spacing) is in the tokens but iced 0.14's `text` cannot draw it
//! (the difference is ±0.3px at body sizes); a line that needs it, or
//! tabular figures, is [`crate::widget::typeset()`] (`.style(Type::Overline)`).

use iced::Pixels;
use iced::widget::text as iced_text;
use iced::widget::text::{IntoFragment, Text};

use crate::theme::{self, Theme};

/// Every type style of the design system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Type {
    DisplayXl,
    DisplayLg,
    Display,
    H1,
    H2,
    H3,
    H4,
    H4Italic,
    BodyLg,
    Body,
    BodyStrong,
    BodyItalic,
    BodyStrongItalic,
    Label,
    LabelItalic,
    Caption,
    CaptionItalic,
    Overline,
    Mono,
    MonoStrong,
    MonoItalic,
    MonoNumeric,
}

impl Type {
    /// The resolved style under the active tokens.
    pub fn style(self) -> ewe_tokens::TypeStyle {
        let t = theme::tokens();
        let s = &t.typography.styles;
        match self {
            Type::DisplayXl => s.display_xl,
            Type::DisplayLg => s.display_lg,
            Type::Display => s.display,
            Type::H1 => s.h1,
            Type::H2 => s.h2,
            Type::H3 => s.h3,
            Type::H4 => s.h4,
            Type::H4Italic => s.h4_italic,
            Type::BodyLg => s.body_lg,
            Type::Body => s.body,
            Type::BodyStrong => s.body_strong,
            Type::BodyItalic => s.body_italic,
            Type::BodyStrongItalic => s.body_strong_italic,
            Type::Label => s.label,
            Type::LabelItalic => s.label_italic,
            Type::Caption => s.caption,
            Type::CaptionItalic => s.caption_italic,
            Type::Overline => s.overline,
            Type::Mono => s.mono,
            Type::MonoStrong => s.mono_strong,
            Type::MonoItalic => s.mono_italic,
            Type::MonoNumeric => s.mono_numeric,
        }
    }

    /// The design-system name (`"body-strong"`).
    pub fn name(self) -> &'static str {
        match self {
            Type::DisplayXl => "display-xl",
            Type::DisplayLg => "display-lg",
            Type::Display => "display",
            Type::H1 => "h1",
            Type::H2 => "h2",
            Type::H3 => "h3",
            Type::H4 => "h4",
            Type::H4Italic => "h4-italic",
            Type::BodyLg => "body-lg",
            Type::Body => "body",
            Type::BodyStrong => "body-strong",
            Type::BodyItalic => "body-italic",
            Type::BodyStrongItalic => "body-strong-italic",
            Type::Label => "label",
            Type::LabelItalic => "label-italic",
            Type::Caption => "caption",
            Type::CaptionItalic => "caption-italic",
            Type::Overline => "overline",
            Type::Mono => "mono",
            Type::MonoStrong => "mono-strong",
            Type::MonoItalic => "mono-italic",
            Type::MonoNumeric => "mono-numeric",
        }
    }

    /// Every style, largest first.
    pub const ALL: [Type; 22] = [
        Type::DisplayXl,
        Type::DisplayLg,
        Type::Display,
        Type::H1,
        Type::H2,
        Type::H3,
        Type::H4,
        Type::H4Italic,
        Type::BodyLg,
        Type::Body,
        Type::BodyStrong,
        Type::BodyItalic,
        Type::BodyStrongItalic,
        Type::Label,
        Type::LabelItalic,
        Type::Caption,
        Type::CaptionItalic,
        Type::Overline,
        Type::Mono,
        Type::MonoStrong,
        Type::MonoItalic,
        Type::MonoNumeric,
    ];
}

/// Apply a type style to an existing text widget.
pub fn apply<'a>(t: Text<'a, Theme>, ty: Type) -> Text<'a, Theme> {
    let s = ty.style();
    t.size(s.size).line_height(Pixels(s.line_height)).font(crate::font::for_style(&s))
}

/// Text in a type style. Colour is inherited unless you set a class.
pub fn styled<'a>(ty: Type, content: impl IntoFragment<'a>) -> Text<'a, Theme> {
    apply(iced_text(content), ty)
}

/// `display`: 36/44, 500 — welcome screens, big numbers.
pub fn display<'a>(content: impl IntoFragment<'a>) -> Text<'a, Theme> {
    styled(Type::Display, content)
}

/// `h1`: 28/34, 600.
pub fn title<'a>(content: impl IntoFragment<'a>) -> Text<'a, Theme> {
    styled(Type::H1, content)
}

/// `h2`: 22/28, 600 — page titles.
pub fn heading<'a>(content: impl IntoFragment<'a>) -> Text<'a, Theme> {
    styled(Type::H2, content)
}

/// `h3`: 18/24, 600 — dialog titles.
pub fn subheading<'a>(content: impl IntoFragment<'a>) -> Text<'a, Theme> {
    styled(Type::H3, content)
}

/// `h4`: 15/20, 600 — card and section titles.
pub fn h4<'a>(content: impl IntoFragment<'a>) -> Text<'a, Theme> {
    styled(Type::H4, content)
}

/// `body`: 13/18, 400 — almost everything.
pub fn body<'a>(content: impl IntoFragment<'a>) -> Text<'a, Theme> {
    styled(Type::Body, content)
}

/// `body-strong`: 13/18, 500.
pub fn body_strong<'a>(content: impl IntoFragment<'a>) -> Text<'a, Theme> {
    styled(Type::BodyStrong, content)
}

/// `label`: 12/16, 500 — control labels.
pub fn label<'a>(content: impl IntoFragment<'a>) -> Text<'a, Theme> {
    styled(Type::Label, content)
}

/// `caption`: 11/14, 400 — descriptions, timestamps.
pub fn caption<'a>(content: impl IntoFragment<'a>) -> Text<'a, Theme> {
    styled(Type::Caption, content)
}

/// `overline`: 11/14, 600, upper case — group headings.
pub fn overline<'a>(content: impl AsRef<str>) -> Text<'a, Theme> {
    styled(Type::Overline, content.as_ref().to_uppercase())
}

/// `mono`: Geist Mono 12/16.
pub fn mono<'a>(content: impl IntoFragment<'a>) -> Text<'a, Theme> {
    styled(Type::Mono, content)
}

/// `mono-numeric`: Geist Mono 12/16, 500 — values that update in place.
pub fn mono_numeric<'a>(content: impl IntoFragment<'a>) -> Text<'a, Theme> {
    styled(Type::MonoNumeric, content)
}
