//! Field: a control with its label, helper text and error (`.ewe-field` in
//! `bundle.css`, the anatomy every form card shares — TextField, Select,
//! Textarea, NumberStepper, Radio group…).
//!
//! ```ignore
//! use ewe::widget::{field, text_field};
//! field(text_field("ewe-laptop", &self.name).on_input(Msg::Name))
//!     .label("Device name")
//!     .helper("Shown to other devices on your network.")
//!     .error_maybe(self.name_error.clone())
//! ```
//! Most controls take `.label()`, `.helper()` and `.error()` themselves and wrap
//! their box in a field; use [`field`] for anything else.

use iced::widget::{column, row, space, text};
use iced::{Alignment, Length};

use crate::Element;
use crate::icon::icon;
use crate::theme::{self, Text as TextClass, Tone};
use crate::typography::{Type, styled};

/// A labelled control. Build with [`field`].
pub struct Field<'a, Message> {
    control: Element<'a, Message>,
    label: Option<String>,
    optional: bool,
    helper: Option<String>,
    error: Option<String>,
    count: Option<(usize, Option<usize>)>,
    width: Length,
}

/// A field around `control`.
pub fn field<'a, Message>(control: impl Into<Element<'a, Message>>) -> Field<'a, Message> {
    Field {
        control: control.into(),
        label: None,
        optional: false,
        helper: None,
        error: None,
        count: None,
        width: Length::Fill,
    }
}

impl<'a, Message: 'a> Field<'a, Message> {
    /// The label above the box: 12px weight 500, sentence case, no colon.
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
    pub fn label_maybe(mut self, label: Option<String>) -> Self {
        self.label = label;
        self
    }
    /// "Optional" in italic `text-muted`, at the right of the label.
    pub fn optional(mut self, optional: bool) -> Self {
        self.optional = optional;
        self
    }
    /// Helper text below the box (`caption`, `text-muted`). An error replaces it.
    pub fn helper(mut self, helper: impl Into<String>) -> Self {
        self.helper = Some(helper.into());
        self
    }
    pub fn helper_maybe(mut self, helper: Option<String>) -> Self {
        self.helper = helper;
        self
    }
    /// The error: what to do, in `danger` with a `circle-alert` icon.
    pub fn error(mut self, error: impl Into<String>) -> Self {
        self.error = Some(error.into());
        self
    }
    pub fn error_maybe(mut self, error: Option<String>) -> Self {
        self.error = error;
        self
    }
    /// A character count on the right of the helper row ("104 / 500"); it
    /// turns `danger` when the limit is reached.
    pub fn count(mut self, count: usize, max: Option<usize>) -> Self {
        self.count = Some((count, max));
        self
    }
    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }
}

/// The message line below a control: helper text, or an error with its icon.
pub fn helper_line<'a, Message: 'a>(message: impl Into<String>, error: bool) -> Element<'a, Message> {
    let t = theme::tokens();
    let s = &t.size;
    let class = if error { TextClass::Tone(Tone::Danger) } else { TextClass::Muted };
    let words = styled(Type::Caption, message.into()).class(class).width(Length::Fill);
    if error {
        row![icon("circle-alert").px(s.line_xs).class(class), words].spacing(s.space_xs).align_y(Alignment::Start).into()
    } else {
        words.into()
    }
}

impl<'a, Message: 'a> From<Field<'a, Message>> for Element<'a, Message> {
    fn from(f: Field<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let mut col = column![].spacing(s.space_xs).width(f.width);
        if f.label.is_some() || f.optional {
            let mut head = row![styled(Type::Label, f.label.unwrap_or_default()).class(TextClass::Primary)]
                .spacing(s.space_s)
                .align_y(Alignment::End);
            if f.optional {
                head = head.push(space().width(Length::Fill));
                head = head.push(styled(Type::LabelItalic, "Optional").class(TextClass::Muted));
            }
            col = col.push(head);
        }
        col = col.push(f.control);
        let message: Option<Element<'a, Message>> = match (f.error, f.helper) {
            (Some(e), _) => Some(helper_line(e, true)),
            (None, Some(h)) => Some(helper_line(h, false)),
            (None, None) => None,
        };
        if message.is_some() || f.count.is_some() {
            let mut foot = row![].spacing(s.space_s).align_y(Alignment::Start);
            foot = foot.push(message.unwrap_or_else(|| space().width(Length::Fill).into()));
            if let Some((n, max)) = f.count {
                let full = max.is_some_and(|m| n >= m);
                let label = match max {
                    Some(m) => format!("{n} / {m}"),
                    None => n.to_string(),
                };
                foot = foot.push(
                    styled(Type::Caption, label)
                        .class(if full { TextClass::Tone(Tone::Danger) } else { TextClass::Muted })
                        .wrapping(text::Wrapping::None),
                );
            }
            col = col.push(foot);
        }
        col.into()
    }
}
