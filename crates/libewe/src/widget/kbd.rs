//! Kbd (`design/system/components/Kbd`): a keyboard key or a shortcut, so
//! people learn the fast way. Not interactive; real keys only (use the `mono`
//! text style for code and values).
//!
//! ```ignore
//! use ewe::widget::{kbd, ControlSize};
//! kbd(["Super", "Shift", "S"])                 // Super + Shift + S
//! kbd(["Esc"])
//! kbd(["Ctrl", "C"]).size(ControlSize::Lg)       // the shortcuts page, onboarding
//! ```
//!
//! Write keys as people see them (Super, Ctrl, Alt, Shift, Tab, Esc, Enter,
//! Space, A, ← →) and list modifiers in the order Super, Ctrl, Alt, Shift.
//! The named keys are printed in the person's language ([`keycap_label`]).

use iced::widget::{Row, column, container, space, text};
use iced::{Alignment, Padding, Pixels, Shadow, Vector};

use crate::theme::{self, Container, Text as TextClass, Theme};
use crate::widget::size::ControlSize;
use crate::{Element, font};

/// One key or a combination. Build with [`kbd`].
#[derive(Debug, Clone, PartialEq)]
pub struct Kbd {
    keys: Vec<String>,
    size: ControlSize,
    flat: bool,
}

/// Key caps for `keys`, joined by a muted "+".
pub fn kbd(keys: impl IntoIterator<Item = impl Into<String>>) -> Kbd {
    Kbd { keys: keys.into_iter().map(Into::into).collect(), size: ControlSize::Sm, flat: false }
}

impl Kbd {
    /// sm (11px mono on a 16px line — tooltips, menus, lists; the default)
    /// or lg (12px on 18px — the shortcuts page, onboarding).
    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = size;
        self
    }
    /// One 1px edge all round, no deeper bottom: the launcher's key hints
    /// (`Launcher.qml` draws its caps flat).
    pub fn flat(mut self, flat: bool) -> Self {
        self.flat = flat;
        self
    }
}

/// The cap a key name is printed as, in the person's language: the names
/// libewe writes (`"Super"`, `"Ctrl"`, `"Esc"`, `"Page Up"` …, what
/// [`crate::widget::Shortcut`] stores and parses) go through the catalogue
/// (`libewe-key-*`); letters, digits, F-keys and arrows stay as they are.
pub fn keycap_label(key: &str) -> String {
    let id = match key {
        "Super" => "libewe-key-super",
        "Ctrl" => "libewe-key-ctrl",
        "Alt" => "libewe-key-alt",
        "Shift" => "libewe-key-shift",
        "Space" => "libewe-key-space",
        "Esc" => "libewe-key-esc",
        "Enter" => "libewe-key-enter",
        "Tab" => "libewe-key-tab",
        "Backspace" => "libewe-key-backspace",
        "Delete" => "libewe-key-delete",
        "Insert" => "libewe-key-insert",
        "Home" => "libewe-key-home",
        "End" => "libewe-key-end",
        "Page Up" => "libewe-key-page-up",
        "Page Down" => "libewe-key-page-down",
        "Print" => "libewe-key-print",
        _ => return key.to_string(),
    };
    crate::tr!(id)
}

fn cap<'a, Message: 'a>(key: String, size: ControlSize, flat: bool) -> Element<'a, Message> {
    let key = keycap_label(&key);
    let t = theme::tokens();
    let s = &t.size;
    let sh = &t.shape;
    let (font_size, line, pad) = match size.sm_or_lg() {
        ControlSize::Lg => (s.font_s, s.line_md, s.space_s),
        _ => (s.font_xs, s.line_s, s.space_xs),
    };
    // min-width: line-height-s + 3 × border-width-1
    let min_inner = (s.line_s + 3.0 * sh.border_1 - 2.0 * pad).max(0.0);
    let label = text(key).size(font_size).font(font::mono(iced::font::Weight::Medium)).wrapping(text::Wrapping::None);
    if flat {
        // `Launcher.qml`'s caps: the text's own line (the font's spacing, as
        // Qt lays a Text out) with `border-width-2` above and below
        let face = container(column![space().width(min_inner), label].align_x(Alignment::Center)).padding(Padding {
            top: sh.border_2,
            bottom: sh.border_2,
            left: pad,
            right: pad,
        });
        return face.class(Container::Kbd).into();
    }
    let label = label.line_height(Pixels(line));
    // `Container::Kbd` paints the face, the text and the 1px `border-strong`
    // edge; iced borders are one width all round, so the deeper bottom edge is
    // a hard shadow of the remaining width in the same colour.
    let face = container(column![space().width(min_inner), label].align_x(Alignment::Center)).padding(Padding {
        top: sh.border_1,
        bottom: sh.border_1,
        left: pad,
        right: pad,
    });
    face.class(Container::custom(|th: &Theme| {
        let mut st = <Theme as container::Catalog>::style(th, &Container::Kbd);
        let tk = th.tokens();
        st.shadow = Shadow {
            color: theme::color(tk.color.border_strong),
            offset: Vector::new(0.0, tk.shape.border_2 - tk.shape.border_1),
            blur_radius: 0.0,
        };
        st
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
                    text("+").size(s.font_xs).line_height(Pixels(s.line_xs)).font(font::SANS).class(TextClass::Muted),
                );
            }
            r = r.push(cap(key, k.size, k.flat));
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
        assert_eq!(k.size, ControlSize::Sm);
        assert!(!k.flat && kbd(["Esc"]).flat(true).flat);
        assert_eq!(kbd(vec![String::from("Esc")]).size(ControlSize::Lg).size, ControlSize::Lg);
    }

    #[test]
    fn named_caps_go_through_the_catalogue_and_letters_do_not() {
        assert!(!keycap_label("Ctrl").starts_with("libewe-"));
        assert!(!keycap_label("Page Down").is_empty());
        assert_eq!(keycap_label("S"), "S");
        assert_eq!(keycap_label("F5"), "F5");
        assert_eq!(keycap_label("←"), "←");
    }
}
