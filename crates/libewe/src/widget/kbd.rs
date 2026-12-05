//! Kbd (`design/system/components/Kbd`): a keyboard key or a shortcut, so
//! people learn the fast way. Not interactive; real keys only (use the `mono`
//! text style for code and values).
//!
//! ```ignore
//! use ewe::widget::{kbd, KbdSize};
//! kbd(["Super", "Shift", "S"])                 // Super + Shift + S
//! kbd(["Esc"])
//! kbd(["Ctrl", "C"]).size(KbdSize::Lg)         // the shortcuts page, onboarding
//! ```
//!
//! Write keys as people see them (Super, Ctrl, Alt, Shift, Tab, Esc, Enter,
//! Space, A, ← →) and list modifiers in the order Super, Ctrl, Alt, Shift.

use iced::widget::{Row, column, container, space, text};
use iced::{Alignment, Padding, Pixels};

use crate::theme::{self, Container, Text as TextClass, bg, rounded};
use crate::{Element, font};

/// Key cap sizes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KbdSize {
    /// 11px mono on a 16px line, 4px sides — tooltips, menus, lists. The default.
    #[default]
    Sm,
    /// 12px mono on an 18px line, 8px sides — the shortcuts page, onboarding.
    Lg,
}

/// One key or a combination. Build with [`kbd`].
#[derive(Debug, Clone, PartialEq)]
pub struct Kbd {
    keys: Vec<String>,
    size: KbdSize,
}

/// Key caps for `keys`, joined by a muted "+".
pub fn kbd(keys: impl IntoIterator<Item = impl Into<String>>) -> Kbd {
    Kbd { keys: keys.into_iter().map(Into::into).collect(), size: KbdSize::Sm }
}

impl Kbd {
    pub fn size(mut self, size: KbdSize) -> Self {
        self.size = size;
        self
    }
}

fn cap<'a, Message: 'a>(key: String, size: KbdSize) -> Element<'a, Message> {
    let t = theme::tokens();
    let s = &t.size;
    let sh = &t.shape;
    let (font_size, line, pad) = match size {
        KbdSize::Sm => (s.font_xs, s.line_s, s.space_xs),
        KbdSize::Lg => (s.font_s, s.line_md, s.space_s),
    };
    // min-width: line-height-s + 3 borders, of which 2 are drawn by the frame
    let min_inner = (s.line_s + sh.border_1 - 2.0 * pad).max(0.0);
    let label = text(key)
        .size(font_size)
        .line_height(Pixels(line))
        .font(font::mono(iced::font::Weight::Medium))
        .wrapping(text::Wrapping::None)
        .class(TextClass::Secondary);
    let face = container(column![space().width(min_inner).height(0), label].align_x(Alignment::Center))
        .padding(Padding::from([0.0, pad]))
        .class(Container::custom(|th: &theme::Theme| {
            let tk = th.tokens();
            container::Style {
                background: Some(bg(tk.color.surface_raised)),
                border: rounded((tk.shape.slight - tk.shape.border_1).max(0.0)),
                ..container::Style::default()
            }
        }));
    // The keycap edge: 1px `border-strong` with a 2px bottom — a frame filled
    // with the edge colour around the face, so the bottom can be thicker.
    container(face)
        .padding(Padding { top: sh.border_1, right: sh.border_1, bottom: sh.border_2, left: sh.border_1 })
        .class(Container::custom(|th: &theme::Theme| {
            let tk = th.tokens();
            container::Style {
                background: Some(bg(tk.color.border_strong)),
                border: rounded(tk.shape.slight),
                ..container::Style::default()
            }
        }))
        .into()
}

impl<'a, Message: 'a> From<Kbd> for Element<'a, Message> {
    fn from(k: Kbd) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let mut r = Row::new().spacing(s.space_xs).align_y(Alignment::Center);
        for (i, key) in k.keys.into_iter().enumerate() {
            if i > 0 {
                r = r.push(
                    text("+")
                        .size(s.font_xs)
                        .line_height(Pixels(s.line_xs))
                        .font(font::SANS)
                        .class(TextClass::Muted),
                );
            }
            r = r.push(cap(key, k.size));
        }
        r.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_keep_their_order() {
        let k = kbd(["Super", "Shift", "S"]);
        assert_eq!(k.keys, vec!["Super", "Shift", "S"]);
        assert_eq!(k.size, KbdSize::Sm);
        assert_eq!(kbd(vec![String::from("Esc")]).size(KbdSize::Lg).size, KbdSize::Lg);
    }
}
