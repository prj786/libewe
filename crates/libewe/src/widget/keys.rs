//! A small private key-combination look for menus and tooltips (`Kbd` card,
//! sm size). The public Kbd component lives with the display components; this
//! keeps the overlays independent of it until the two are unified.

use iced::widget::{column, container, row, space, text};
use iced::{Alignment, Padding, Pixels, Shadow, Vector};

use crate::theme::{self, Container, Text as TextClass, Theme};
use crate::{Element, font};

/// `Super + L`: keycaps joined by a muted "+", `space-xs` apart.
pub(crate) fn combo<'a, Message: 'a>(keys: &[String]) -> Element<'a, Message> {
    let t = theme::tokens();
    let s = &t.size;
    let mut r = row![].spacing(s.space_xs).align_y(Alignment::Center);
    for (i, k) in keys.iter().enumerate() {
        if i > 0 {
            r = r.push(
                text("+")
                    .size(s.font_xs)
                    .line_height(Pixels(s.line_xs))
                    .font(font::SANS)
                    .class(TextClass::Muted),
            );
        }
        r = r.push(cap(k.clone()));
    }
    r.into()
}

/// One keycap: Geist Mono 11/16 weight 500 in `text-secondary`, `surface-raised`,
/// 1px `border-strong` with a 2px bottom edge, `slight` radius, at least
/// `line-height-s + 3 × border-width-1` wide.
fn cap<'a, Message: 'a>(key: String) -> Element<'a, Message> {
    let t = theme::tokens();
    let s = &t.size;
    let sh = &t.shape;
    let min = s.line_s + 3.0 * sh.border_1;
    let label = text(key)
        .size(s.font_xs)
        .line_height(Pixels(s.line_s))
        .font(font::mono(iced::font::Weight::Medium))
        .wrapping(text::Wrapping::None);
    // iced borders are one width all round: the deeper bottom edge is a hard
    // shadow of the remaining width in the same colour.
    container(column![space().width(min - 2.0 * s.space_xs).height(0), label].align_x(Alignment::Center))
        .padding(Padding { top: sh.border_1, bottom: sh.border_1, left: s.space_xs, right: s.space_xs })
        .class(Container::custom(|theme: &Theme| {
            let mut st = <Theme as container::Catalog>::style(theme, &Container::Kbd);
            let tk = theme.tokens();
            st.shadow = Shadow {
                color: theme::color(tk.color.border_strong),
                offset: Vector::new(0.0, tk.shape.border_2 - tk.shape.border_1),
                blur_radius: 0.0,
            };
            st
        }))
        .into()
}
