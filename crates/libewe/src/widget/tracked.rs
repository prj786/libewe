//! Tracked text: one line in a type style **with its tracking** (letter
//! spacing) and, when asked, **tabular figures** — the two things iced's
//! `text` cannot draw. A thin name over [`typeset`](super::typeset()), the
//! crate's one path for shaped single lines (kerning, OpenType features,
//! tracking, widths summed as Qt sums them, drawn unhinted): `typeset(text)
//! .style(ty)` in the style's own line height. No card of its own: it is the
//! Type scale's `tracking` and the cards' "tabular numbers" (Lock screen:
//! "The clock uses tabular numbers so it doesn't shift").
//!
//! ```ignore
//! use ewe::widget::tracked;
//! use ewe::typography::Type;
//! tracked(Type::DisplayXl, "16:08").tabular()                  // the lock's clock
//! tracked(Type::Overline, "Wi-Fi").class(TextClass::Secondary)  // a spaced-out header
//! tracked(Type::H4, "Name").line_height(20.0)                   // a line as high as another toolkit's
//! ```

use std::borrow::Cow;

use super::typeset::{Typeset, typeset};
use crate::typography::Type;

/// A line of tracked text: a [`Typeset`] in a type style. Build with
/// [`tracked`]; `.tabular()`, `.weight()`, `.line_height()` and `.class()`
/// are `Typeset`'s.
pub type Tracked<'a> = Typeset<'a>;

/// `content` in the type style `ty`, tracked as the token says, in the
/// style's line height.
pub fn tracked<'a>(ty: Type, content: impl Into<Cow<'a, str>>) -> Tracked<'a> {
    typeset(content).style(ty).line_height(ty.style().line_height)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracked_is_typeset_in_the_styles_box() {
        // the builders the lock's clock and the gallery use still chain
        let _clock: Tracked<'static> = tracked(Type::DisplayXl, String::from("16:08")).tabular().weight(300);
        let _header: Tracked<'_> = tracked(Type::Overline, "Wi-Fi").line_height(20.0);
    }
}
