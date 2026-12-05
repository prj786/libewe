//! Tag (`design/system/components/Tag`): a pill people select, filter by or
//! remove.
//!
//! ```ignore
//! use ewe::widget::{tag, TagSize};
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
use crate::theme::{self, Button as BtnClass, Theme, bg, color, rounded};
use crate::{Element, font};

/// Tag sizes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TagSize {
    /// `control-sm` (24), 12px label, 14px icon. The default.
    #[default]
    Sm,
    /// `control-md` (28), 13px label, 16px icon.
    Md,
}

/// A tag. Build with [`tag`].
pub struct Tag<'a, Message> {
    label: String,
    icon: Option<&'a str>,
    size: TagSize,
    selected: bool,
    disabled: bool,
    on_press: Option<Message>,
    on_remove: Option<Message>,
}

/// A tag with a sentence-case label. Never truncated: shorten the words.
pub fn tag<'a, Message>(label: impl Into<String>) -> Tag<'a, Message> {
    Tag { label: label.into(), icon: None, size: TagSize::Sm, selected: false, disabled: false, on_press: None, on_remove: None }
}

impl<'a, Message: Clone + 'a> Tag<'a, Message> {
    /// One leading Lucide icon.
    pub fn icon(mut self, name: &'a str) -> Self {
        self.icon = Some(name);
        self
    }
    pub fn size(mut self, size: TagSize) -> Self {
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
        let (h, pad, font_size, line, glyph) = match tg.size {
            TagSize::Sm => (s.control_sm, s.space_s, s.font_s, s.line_s, s.icon_sm),
            TagSize::Md => (s.control_md, s.space_s + s.space_xs, s.font_md, s.line_md, s.icon_md),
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
            let (selected, disabled) = (tg.selected, tg.disabled);
            let on_remove = (!disabled).then_some(m);
            let remove = iced_button(icon("x").px(glyph))
                .padding(0)
                .width(s.line_md)
                .height(s.line_md)
                .on_press_maybe(on_remove.clone())
                .class(BtnClass::custom(move |th: &Theme, status| {
                    let c = th.colors();
                    let full = th.tokens().shape.full;
                    let rest = if disabled {
                        c.text_disabled
                    } else if selected {
                        c.accent_text
                    } else {
                        c.text_secondary
                    };
                    let (fill, fg) = match status {
                        iced_button::Status::Hovered | iced_button::Status::Pressed => (Some(c.surface_pressed), c.text_primary),
                        _ => (None, rest),
                    };
                    iced_button::Style {
                        background: fill.map(bg),
                        text_color: color(fg),
                        border: rounded(full),
                        ..iced_button::Style::default()
                    }
                }));
            // its own Tab stop: "Remove linux-zen"
            content = content.push(focusable(remove).on_activate_maybe(on_remove).ring(Ring::Outside).radius(t.shape.full));
        }
        let right = if removable { s.space_xxs } else { pad };
        // A tag with nothing to press (a chosen value) must still look at rest,
        // not disabled — iced calls a button without a message disabled.
        let (selected, disabled, idle) = (tg.selected, tg.disabled, tg.on_press.is_none());
        let on_press = if disabled { None } else { tg.on_press };
        let pill = iced_button(container(content).center_y(Length::Fill))
            .padding(Padding { top: 0.0, right, bottom: 0.0, left: pad })
            .height(h)
            .width(Length::Shrink)
            .on_press_maybe(on_press.clone())
            .class(BtnClass::custom(move |th: &Theme, status| {
                let status = match status {
                    iced_button::Status::Disabled if idle && !disabled => iced_button::Status::Active,
                    s => s,
                };
                <Theme as iced_button::Catalog>::style(th, &BtnClass::Tag { selected }, status)
            }));
        focusable(pill).on_activate_maybe(on_press).ring(Ring::Outside).radius(t.shape.full).into()
    }
}
