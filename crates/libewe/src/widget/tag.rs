//! Tag (`design/system/components/Tag`): a pill people select, filter by or
//! remove.
//!
//! ```ignore
//! use ewe::widget::{tag, ControlSize};
//! // a filter row: "All" first, selected by default; wrap, don't scroll
//! row![
//!     tag("All").selected(filter == All).on_press(Msg::Filter(All)),
//!     tag("Development").icon("terminal").selected(filter == Dev).on_press(Msg::Filter(Dev)),
//! ].spacing(t.size.space_s)
//! // a chosen value in a field
//! tag("linux-zen").on_remove(Msg::Remove("linux-zen"))
//! ```

use iced::widget::{button as iced_button, container, row, text};
use iced::{Alignment, Length, Padding, Pixels};

use crate::focus::{Ring, focusable};
use crate::icon::icon;
use crate::theme::{self, Button as BtnClass};
use crate::widget::size::ControlSize;
use crate::{Element, font};

/// A tag. Build with [`tag`].
pub struct Tag<'a, Message> {
    label: String,
    icon: Option<&'a str>,
    size: ControlSize,
    selected: bool,
    disabled: bool,
    on_press: Option<Message>,
    on_remove: Option<Message>,
}

/// A tag with a sentence-case label. Never truncated: shorten the words.
pub fn tag<'a, Message>(label: impl Into<String>) -> Tag<'a, Message> {
    Tag {
        label: label.into(),
        icon: None,
        size: ControlSize::Sm,
        selected: false,
        disabled: false,
        on_press: None,
        on_remove: None,
    }
}

impl<'a, Message: Clone + 'a> Tag<'a, Message> {
    /// One leading Lucide icon.
    pub fn icon(mut self, name: &'a str) -> Self {
        self.icon = Some(name);
        self
    }
    /// sm (24px, the default) or md (28px) — see the Tag card.
    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = size;
        self
    }
    /// On: `accent-subtle` fill, `accent-text` outline and label.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    /// Make the tag a toggle (a filter): the message to send when pressed.
    pub fn on_press(mut self, m: Message) -> Self {
        self.on_press = Some(m);
        self
    }
    pub fn on_press_maybe(mut self, m: Option<Message>) -> Self {
        self.on_press = m;
        self
    }
    /// Removable: an `x` in an 18px circle at the end ("Remove …").
    pub fn on_remove(mut self, m: Message) -> Self {
        self.on_remove = Some(m);
        self
    }
}

impl<'a, Message: Clone + 'a> From<Tag<'a, Message>> for Element<'a, Message> {
    fn from(tg: Tag<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let (h, pad, font_size, line, glyph) = match tg.size.sm_or_md() {
            ControlSize::Sm => (s.control_sm, s.space_s, s.font_s, s.line_s, s.icon_sm),
            _ => (s.control_md, s.space_s + s.space_xs, s.font_md, s.line_md, s.icon_md),
        };
        let mut content = row![].spacing(s.space_xs).align_y(Alignment::Center);
        if let Some(name) = tg.icon {
            content = content.push(icon(name).px(glyph));
        }
        content = content.push(
            text(tg.label)
                .size(font_size)
                .line_height(Pixels(line))
                .font(font::sans(iced::font::Weight::Medium))
                .wrapping(text::Wrapping::None),
        );
        let removable = tg.on_remove.is_some();
        if let Some(m) = tg.on_remove {
            let on_remove = (!tg.disabled).then_some(m);
            let remove = iced_button(icon("x").px(glyph))
                .padding(0)
                .width(s.line_md)
                .height(s.line_md)
                .on_press_maybe(on_remove.clone())
                .class(BtnClass::TagRemove { selected: tg.selected });
            // its own Tab stop: "Remove linux-zen"
            content =
                content.push(focusable(remove).on_activate_maybe(on_remove).ring(Ring::Outside).radius(t.shape.full));
        }
        let right = if removable { s.space_xxs } else { pad };
        // a tag with nothing to press (a chosen value) still looks at rest
        let on_press = if tg.disabled { None } else { tg.on_press };
        let pill = iced_button(container(content).center_y(Length::Fill))
            .padding(Padding { top: 0.0, right, bottom: 0.0, left: pad })
            .height(h)
            .width(Length::Shrink)
            .on_press_maybe(on_press.clone())
            .class(BtnClass::Tag { selected: tg.selected, disabled: tg.disabled });
        focusable(pill).on_activate_maybe(on_press).ring(Ring::Outside).radius(t.shape.full).into()
    }
}
