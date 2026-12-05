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
//! Form controls take `.label()`, `.optional()`, `.helper()`, `.error()` and
//! `.invalid()` themselves ([`FieldProps`]) and wrap their box in a field; use
//! [`field`] for anything else.

use iced::widget::{column, row, space, text};
use iced::{Alignment, Length};

use crate::Element;
use crate::icon::icon;
use crate::theme::{self, Text as TextClass, Tone};
use crate::typography::{Type, styled};

/// The Field anatomy every form control shares: a label above the box,
/// "Optional" beside it, helper text below, an error that replaces the helper,
/// and the box's `danger` outline. Text field, Search field, Textarea, Select,
/// Combobox, Number stepper, Date picker, Time field, Radio group and Shortcut
/// recorder carry one, and their `.label()`, `.optional()`, `.helper()`,
/// `.error()` and `.invalid()` (and the `_maybe` forms) are the same methods,
/// generated from one place, with one meaning:
///
/// - `label`: the name above the box — 12px weight 500, sentence case, no colon.
/// - `optional`: "Optional" in italic `text-muted` at the right of the label.
/// - `helper`: `caption` `text-muted` below the box; an error replaces it.
/// - `error`: what to do, in `danger` with a `circle-alert` below the box, and
///   the `danger` outline.
/// - `invalid`: the `danger` outline alone (the message is elsewhere).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FieldProps {
    pub label: Option<String>,
    pub optional: bool,
    pub helper: Option<String>,
    pub error: Option<String>,
    pub invalid: bool,
}

impl FieldProps {
    /// Nothing to draw around the box.
    pub fn is_empty(&self) -> bool {
        self.label.is_none() && !self.optional && self.helper.is_none() && self.error.is_none()
    }

    /// The box draws its `danger` outline: an error, or `invalid`.
    pub fn shows_error(&self) -> bool {
        self.invalid || self.error.is_some()
    }

    /// `control` inside the field anatomy (a [`Field`], to add a count or a width).
    pub fn field<'a, Message>(self, control: impl Into<Element<'a, Message>>) -> Field<'a, Message> {
        Field { control: control.into(), props: self, count: None, width: Length::Fill }
    }

    /// `control` inside the field anatomy, `width` wide — or `control` as it
    /// is when there is nothing to draw around it.
    pub fn wrap<'a, Message: 'a>(
        self,
        control: impl Into<Element<'a, Message>>,
        width: Length,
    ) -> Element<'a, Message> {
        if self.is_empty() { control.into() } else { self.field(control).width(width).into() }
    }
}

/// The [`FieldProps`] setters, the same on every control that has them:
/// `field_props!(props, invalid)` inside an `impl` block, with the path to the
/// control's `FieldProps` (a bare [`Field`] draws no box, so it leaves
/// `invalid` out: `field_props!(props)`).
macro_rules! field_props {
    ($($path:ident).+, invalid) => {
        $crate::widget::field::field_props!($($path).+);
        /// The `danger` outline without a message (the message is elsewhere).
        pub fn invalid(mut self, invalid: bool) -> Self {
            self.$($path).+.invalid = invalid;
            self
        }
    };
    ($($path:ident).+) => {
        /// The label above the box: 12px weight 500, sentence case, no colon.
        pub fn label(mut self, label: impl Into<String>) -> Self {
            self.$($path).+.label = Some(label.into());
            self
        }
        pub fn label_maybe(mut self, label: Option<String>) -> Self {
            self.$($path).+.label = label;
            self
        }
        /// "Optional" in italic `text-muted`, at the right of the label.
        pub fn optional(mut self, optional: bool) -> Self {
            self.$($path).+.optional = optional;
            self
        }
        /// Helper text below the box (`caption`, `text-muted`). An error replaces it.
        pub fn helper(mut self, helper: impl Into<String>) -> Self {
            self.$($path).+.helper = Some(helper.into());
            self
        }
        pub fn helper_maybe(mut self, helper: Option<String>) -> Self {
            self.$($path).+.helper = helper;
            self
        }
        /// The error below the box, and its `danger` outline: say what to do.
        pub fn error(mut self, error: impl Into<String>) -> Self {
            self.$($path).+.error = Some(error.into());
            self
        }
        pub fn error_maybe(mut self, error: Option<String>) -> Self {
            self.$($path).+.error = error;
            self
        }
    };
}
pub(crate) use field_props;

/// A labelled control. Build with [`field`].
pub struct Field<'a, Message> {
    control: Element<'a, Message>,
    props: FieldProps,
    count: Option<(usize, Option<usize>)>,
    width: Length,
}

/// A field around `control`.
pub fn field<'a, Message>(control: impl Into<Element<'a, Message>>) -> Field<'a, Message> {
    FieldProps::default().field(control)
}

impl<'a, Message: 'a> Field<'a, Message> {
    field_props!(props);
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
        row![icon("circle-alert").px(s.line_xs).class(class), words]
            .spacing(s.space_xs)
            .align_y(Alignment::Start)
            .into()
    } else {
        words.into()
    }
}

impl<'a, Message: 'a> From<Field<'a, Message>> for Element<'a, Message> {
    fn from(f: Field<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let p = f.props;
        let mut col = column![].spacing(s.space_xs).width(f.width);
        if p.label.is_some() || p.optional {
            let mut head = row![styled(Type::Label, p.label.unwrap_or_default()).class(TextClass::Primary)]
                .spacing(s.space_s)
                .align_y(Alignment::End);
            if p.optional {
                head = head.push(space().width(Length::Fill));
                head = head.push(styled(Type::LabelItalic, crate::tr!("libewe-optional")).class(TextClass::Muted));
            }
            col = col.push(head);
        }
        col = col.push(f.control);
        let message: Option<Element<'a, Message>> = match (p.error, p.helper) {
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
