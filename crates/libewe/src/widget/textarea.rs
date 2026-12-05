//! Textarea (`Textarea` card): the text field for several lines, on iced's
//! `text_editor`.
//!
//! ```ignore
//! use ewe::widget::textarea;
//! textarea(&self.report)                 // a text_editor::Content the app owns
//!     .label("Description")
//!     .placeholder("Describe what went wrong…")
//!     .max_length(500)
//!     .on_action(Msg::Edit)               // the app calls content.perform(action)
//! ```
//!
//! The box is at least three lines tall (72px) and grows with its content up to
//! `max_rows` (ten), then scrolls. Tab leaves the box; it never inserts a tab.
//! With a `max_length`, a count sits in the helper row and typing stops at the
//! limit.

use iced::keyboard::{Key, key::Named};
use iced::widget::text_editor::{self, Action, Binding, Content, Edit};
use iced::{Length, Pixels};

use super::field::field;
use super::input::filter_map;
use crate::theme::{self, TextField as Class};
use crate::{Element, font};

type ActionFn<'a, Message> = Box<dyn Fn(Action) -> Message + 'a>;

/// A multi-line text field. Build with [`textarea`].
pub struct Textarea<'a, Message> {
    content: &'a Content,
    placeholder: String,
    on_action: Option<ActionFn<'a, Message>>,
    label: Option<String>,
    optional: bool,
    helper: Option<String>,
    error: Option<String>,
    max_length: Option<usize>,
    min_rows: u16,
    max_rows: u16,
    disabled: bool,
    read_only: bool,
    id: Option<iced::widget::Id>,
    width: Length,
}

/// A textarea editing `content`. Without [`Textarea::on_action`] it is disabled.
pub fn textarea<'a, Message>(content: &'a Content) -> Textarea<'a, Message> {
    Textarea {
        content,
        placeholder: String::new(),
        on_action: None,
        label: None,
        optional: false,
        helper: None,
        error: None,
        max_length: None,
        min_rows: 3,
        max_rows: 10,
        disabled: false,
        read_only: false,
        id: None,
        width: Length::Fill,
    }
}

impl<'a, Message: Clone + 'a> Textarea<'a, Message> {
    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = placeholder.into();
        self
    }
    /// Every edit, move and selection. The app applies it with `content.perform`.
    pub fn on_action(mut self, f: impl Fn(Action) -> Message + 'a) -> Self {
        self.on_action = Some(Box::new(f));
        self
    }
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
    pub fn optional(mut self, optional: bool) -> Self {
        self.optional = optional;
        self
    }
    pub fn helper(mut self, helper: impl Into<String>) -> Self {
        self.helper = Some(helper.into());
        self
    }
    pub fn error(mut self, error: impl Into<String>) -> Self {
        self.error = Some(error.into());
        self
    }
    pub fn error_maybe(mut self, error: Option<String>) -> Self {
        self.error = error;
        self
    }
    /// A limit: shows "n / max" and stops typing at it.
    pub fn max_length(mut self, max: usize) -> Self {
        self.max_length = Some(max);
        self
    }
    /// At least this many lines tall (3).
    pub fn min_rows(mut self, rows: u16) -> Self {
        self.min_rows = rows.max(1);
        self
    }
    /// Grow up to this many lines, then scroll (10).
    pub fn max_rows(mut self, rows: u16) -> Self {
        self.max_rows = rows.max(1);
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    /// Selectable, not editable.
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }
    pub fn id(mut self, id: impl Into<iced::widget::Id>) -> Self {
        self.id = Some(id.into());
        self
    }
    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }
}

/// The number of characters a count shows (the editor keeps a final newline).
pub(crate) fn char_count(text: &str) -> usize {
    text.strip_suffix('\n').unwrap_or(text).chars().count()
}

/// Whether an action may reach the app: read-only drops edits; at the limit,
/// only edits that add text are dropped (deleting still works).
pub(crate) fn allowed(action: &Action, read_only: bool, at_limit: bool) -> bool {
    match action {
        Action::Edit(_) if read_only => false,
        Action::Edit(Edit::Insert(_) | Edit::Paste(_) | Edit::Enter) => !at_limit,
        _ => true,
    }
}

/// The action with a paste cut to `room` characters (a paste is all or nothing
/// upstream; the count must still hold).
pub(crate) fn limited(action: Action, room: Option<usize>) -> Action {
    match (action, room) {
        (Action::Edit(Edit::Paste(text)), Some(room)) if text.chars().count() > room => {
            Action::Edit(Edit::Paste(std::sync::Arc::new(text.chars().take(room).collect())))
        }
        (action, _) => action,
    }
}

impl<'a, Message: Clone + 'a> From<Textarea<'a, Message>> for Element<'a, Message> {
    fn from(a: Textarea<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let pad = s.space_s;
        let rim = 2.0 * t.shape.field_border_width;
        let rows = |n: u16| f32::from(n) * s.line_md + 2.0 * pad + rim;
        let count = a.max_length.map(|_| char_count(&a.content.text()));
        let at_limit = matches!((count, a.max_length), (Some(n), Some(m)) if n >= m);
        let class = if a.error.is_some() {
            Class::Error
        } else if a.read_only {
            Class::ReadOnly
        } else {
            Class::Default
        };
        let mut editor = text_editor::TextEditor::new(a.content)
            .placeholder(a.placeholder)
            .size(s.font_md)
            .line_height(Pixels(s.line_md))
            .font(font::SANS)
            .padding(pad)
            .height(Length::Shrink)
            .min_height(rows(a.min_rows))
            .max_height(rows(a.max_rows.max(a.min_rows)))
            .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
            .key_binding(|press| {
                if matches!(press.key, Key::Named(Named::Tab)) { None } else { Binding::from_key_press(press) }
            })
            .class(class);
        if let Length::Fixed(w) = a.width {
            editor = editor.width(w);
        }
        if let Some(id) = a.id {
            editor = editor.id(id);
        }
        let room = match (count, a.max_length) {
            (Some(n), Some(m)) => Some(m.saturating_sub(n)),
            _ => None,
        };
        let boxed: Element<'a, Message> = match (a.disabled, a.on_action) {
            (false, Some(f)) => {
                let read_only = a.read_only;
                filter_map(editor.on_action(|action| action), move |action: Action| {
                    allowed(&action, read_only, at_limit).then(|| f(limited(action, room)))
                })
            }
            // read-only with nothing to tell: still drawn as read-only, not disabled
            (false, None) if a.read_only => filter_map(editor.on_action(|action| action), |_: Action| None::<Message>),
            // no on_action: the editor shows itself disabled
            _ => filter_map(editor, |_: Action| None::<Message>),
        };
        let mut wrapped = field(boxed)
            .width(a.width)
            .optional(a.optional)
            .helper_maybe(a.helper)
            .error_maybe(a.error);
        if let Some(l) = a.label {
            wrapped = wrapped.label(l);
        }
        if let Some(n) = count {
            wrapped = wrapped.count(n, a.max_length);
        }
        wrapped.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn counts_ignore_the_final_newline() {
        assert_eq!(char_count("Too short\n"), 9);
        assert_eq!(char_count("Ünïcode"), 7);
        assert_eq!(char_count(""), 0);
    }

    #[test]
    fn limits_and_read_only_filter_edits() {
        let insert = Action::Edit(Edit::Insert('a'));
        let paste = Action::Edit(Edit::Paste(Arc::new("x".into())));
        let delete = Action::Edit(Edit::Backspace);
        let select = Action::SelectAll;
        assert!(allowed(&insert, false, false));
        assert!(!allowed(&insert, false, true));
        assert!(!allowed(&paste, false, true));
        assert!(allowed(&delete, false, true), "deleting works at the limit");
        assert!(!allowed(&delete, true, false), "read-only drops every edit");
        assert!(allowed(&select, true, true), "selection always works");
        let long = Action::Edit(Edit::Paste(Arc::new("héllo wörld".into())));
        match limited(long, Some(5)) {
            Action::Edit(Edit::Paste(t)) => assert_eq!(t.as_str(), "héllo"),
            _ => panic!("a paste stays a paste"),
        }
        match limited(Action::Edit(Edit::Paste(Arc::new("ok".into()))), None) {
            Action::Edit(Edit::Paste(t)) => assert_eq!(t.as_str(), "ok"),
            _ => panic!("no limit, no cut"),
        }
    }
}
