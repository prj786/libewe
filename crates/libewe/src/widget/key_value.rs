//! Key–value list (`design/system/components/KeyValue`): labeled details —
//! system information, the properties of a network. Read-only; editable
//! values are List rows with controls.
//!
//! ```ignore
//! use ewe::theme::Tone;
//! use ewe::widget::{badge, key_value, kv};
//! key_value([
//!     kv("Device name", "ewe-laptop"),
//!     kv("ewe version", "0.14.2").mono().badge(badge("Latest").tone(Tone::Success)),
//!     kv("Machine ID", machine_id).mono().shorten(4).on_copy(Msg::Copy(machine_id.clone())),
//! ])
//! ```

use iced::widget::{Column, Row, container, row, rule, space, text};
use iced::{Alignment, Length, Padding};

use crate::theme::{self, Divider, Text as TextClass};
use crate::typography::{Type, apply};
use crate::widget::badge::Badge;
use crate::widget::button::{ControlSize, icon_button};
use crate::widget::tooltip::tooltip;
use crate::Element;

/// Shorten a long value in the middle, keeping `keep` characters at each end:
/// `4f2a…9c1e`. Values that are short enough come back unchanged.
pub fn shorten_middle(value: &str, keep: usize) -> String {
    let chars: Vec<char> = value.chars().collect();
    if keep == 0 || chars.len() <= 2 * keep + 1 {
        return value.to_string();
    }
    let head: String = chars[..keep].iter().collect();
    let tail: String = chars[chars.len() - keep..].iter().collect();
    format!("{head}…{tail}")
}

/// One row. Build with [`kv`].
pub struct KeyValueItem<'a, Message> {
    label: String,
    value: String,
    mono: bool,
    shorten: Option<usize>,
    badge: Option<Badge<'a>>,
    on_copy: Option<Message>,
}

/// A label and its value.
pub fn kv<'a, Message>(label: impl Into<String>, value: impl Into<String>) -> KeyValueItem<'a, Message> {
    KeyValueItem { label: label.into(), value: value.into(), mono: false, shorten: None, badge: None, on_copy: None }
}

impl<'a, Message: Clone + 'a> KeyValueItem<'a, Message> {
    /// A technical value (version, ID, address): Geist Mono 12px.
    pub fn mono(mut self) -> Self {
        self.mono = true;
        self
    }
    /// Shorten in the middle, keeping `keep` characters at each end; the full
    /// value shows in a tooltip.
    pub fn shorten(mut self, keep: usize) -> Self {
        self.shorten = Some(keep);
        self
    }
    /// A badge after the value.
    pub fn badge(mut self, b: Badge<'a>) -> Self {
        self.badge = Some(b);
        self
    }
    /// A copy Icon button at the right, for values people paste elsewhere;
    /// pressing it sends this.
    pub fn on_copy(mut self, message: Message) -> Self {
        self.on_copy = Some(message);
        self
    }
}

/// The list: a label column as wide as its longest label, 16px, the values.
/// Rows sit 4px from 1px `border-subtle` dividers; the last row has none.
pub fn key_value<'a, Message: Clone + 'a>(items: impl IntoIterator<Item = KeyValueItem<'a, Message>>) -> Element<'a, Message> {
    let t = theme::tokens();
    let s = &t.size;
    let bw = t.shape.border_1;
    let items: Vec<_> = items.into_iter().collect();
    let n = items.len();
    let label_text = |l: String| apply(text(l), Type::Body).class(TextClass::Muted).wrapping(text::Wrapping::None);
    // The label column is as wide as its longest label (a grid's
    // `max-content`): the label cells shrink to their text, so the column
    // takes the widest, and the dividers between them fill that width.
    let mut labels = Column::new();
    let mut values = Column::new().width(Length::Fill);
    for (i, item) in items.into_iter().enumerate() {
        let last = i + 1 == n;
        // both cells of a row share one height, so the two columns line up
        let line = if item.on_copy.is_some() { s.control_sm } else { s.line_md };
        let cell = |content: Element<'a, Message>, width: Length| -> Element<'a, Message> {
            // a fixed height per row keeps the two columns in line
            container(content)
                .padding(Padding::from([s.space_xs, 0.0]))
                .height(line + 2.0 * s.space_xs)
                .center_y(line + 2.0 * s.space_xs)
                .width(width)
                .into()
        };
        labels = labels.push(cell(label_text(item.label).into(), Length::Shrink));

        let shown = match item.shorten {
            Some(keep) => shorten_middle(&item.value, keep),
            None => item.value.clone(),
        };
        let value_text = if item.mono {
            apply(text(shown.clone()), Type::Mono).class(TextClass::Primary)
        } else {
            apply(text(shown.clone()), Type::Body).class(TextClass::Primary)
        };
        let value: Element<'a, Message> = if shown != item.value {
            tooltip(value_text, item.value.clone()).into()
        } else {
            value_text.into()
        };
        let mut v = Row::new().spacing(s.space_xs).align_y(Alignment::Center).width(Length::Fill);
        v = v.push(value);
        if let Some(b) = item.badge {
            v = v.push(b);
        }
        if let Some(m) = item.on_copy {
            v = v.push(space().width(Length::Fill));
            v = v.push(icon_button("copy", crate::tr!("libewe-copy")).size(ControlSize::Sm).on_press(m));
        }
        values = values.push(cell(v.into(), Length::Fill));
        if !last {
            labels = labels.push(rule::horizontal(bw).class(Divider::Subtle));
            values = values.push(rule::horizontal(bw).class(Divider::Subtle));
        }
    }
    // set after the pushes: a column takes on its children's Fill otherwise
    row![labels.width(Length::Shrink), values].spacing(s.space_md).width(Length::Fill).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_ids_shorten_in_the_middle() {
        assert_eq!(shorten_middle("4f2ae0d1b7c39c1e", 4), "4f2a…9c1e");
        assert_eq!(shorten_middle("short", 4), "short");
        assert_eq!(shorten_middle("123456789", 4), "123456789");
        assert_eq!(shorten_middle("1234567890", 4), "1234…7890");
        assert_eq!(shorten_middle("ანბანიანბანი", 2), "ან…ნი");
        assert_eq!(shorten_middle("abc", 0), "abc");
    }
}
