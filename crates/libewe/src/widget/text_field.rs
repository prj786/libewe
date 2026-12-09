//! Text field and Search field (`TextField`, `SearchField` cards).
//!
//! ```ignore
//! use ewe::widget::{text_field, search_field, ControlSize};
//! text_field("ewe-laptop", &self.name)
//!     .label("Device name")
//!     .helper("Shown to other devices on your network.")
//!     .on_input(Msg::Name)
//! text_field("512", &self.cache).suffix("MB").on_input(Msg::Cache)
//! text_field("https://", &self.url).icon("link").on_clear(Msg::ClearUrl).on_input(Msg::Url)
//! search_field("Search settings", &self.query)
//!     .shortcut(["Ctrl", "K"])
//!     .on_input(Msg::Query)
//!     .on_clear(Msg::ClearQuery)            // the x button and Esc
//! // a sunken well in a toolbar: no outline until focused
//! search_field("Filter", &self.filter).size(ControlSize::Lg).borderless(true)
//! ```
//!
//! **Borderless** is not in the Text field or Search field card (their box
//! always has a 1px `border-strong` outline). It is ewe Files' filter and
//! path field (`files.css`, `.fm-filter`): `surface-sunken` with a
//! transparent outline at rest and on hover, the `focus-ring` outline while
//! focused and the `danger` one on an error, as the card's states have it —
//! for a field that sits among other sunken wells (a path bar, a view switch).

use iced::widget::{row, text, text_input};
use iced::{Alignment, Length, Padding, Pixels, keyboard};

use super::button::{ControlSize, icon_button};
use super::field::{FieldProps, field_props};
use super::input::{Look, filter_map, frame};
use super::shortcut::keycaps;
use crate::icon::icon;
use crate::theme::{self, Text as TextClass, TextField as InputClass};
use crate::{Element, font};

type InputFn<'a, Message> = Box<dyn Fn(String) -> Message + 'a>;
type KeyFn<'a, Message> = Box<dyn Fn(&keyboard::Key, keyboard::Modifiers) -> Option<Message> + 'a>;

/// A single-line text field. Build with [`text_field`].
pub struct TextField<'a, Message> {
    placeholder: String,
    value: String,
    on_input: Option<InputFn<'a, Message>>,
    on_submit: Option<Message>,
    on_paste: Option<InputFn<'a, Message>>,
    on_escape: Option<Message>,
    on_key: Option<KeyFn<'a, Message>>,
    size: ControlSize,
    icon: Option<&'a str>,
    suffix: Option<String>,
    trailing: Option<Element<'a, Message>>,
    clear: Option<Message>,
    shortcut: Option<(Vec<String>, bool)>,
    secure: bool,
    read_only: bool,
    disabled: bool,
    mono: bool,
    borderless: bool,
    padding_x: Option<f32>,
    bare: bool,
    active: bool,
    over_wallpaper: bool,
    typed_elsewhere: bool,
    id: Option<iced::widget::Id>,
    width: Length,
    props: FieldProps,
}

/// A text field showing `value`, with an example as the `placeholder` (never
/// the label again). Without [`TextField::on_input`] it is disabled.
pub fn text_field<'a, Message>(placeholder: impl Into<String>, value: impl Into<String>) -> TextField<'a, Message> {
    TextField {
        placeholder: placeholder.into(),
        value: value.into(),
        on_input: None,
        on_submit: None,
        on_paste: None,
        on_escape: None,
        on_key: None,
        size: ControlSize::Md,
        icon: None,
        suffix: None,
        trailing: None,
        clear: None,
        shortcut: None,
        secure: false,
        read_only: false,
        disabled: false,
        mono: false,
        borderless: false,
        padding_x: None,
        bare: false,
        active: false,
        over_wallpaper: false,
        typed_elsewhere: false,
        id: None,
        width: Length::Fill,
        props: FieldProps::default(),
    }
}

impl<'a, Message: Clone + 'a> TextField<'a, Message> {
    /// The box's side padding when the card that holds the field gives
    /// another than its size's (the Notification card's reply field:
    /// `space-s + space-xs`).
    pub fn padding_x(mut self, padding: f32) -> Self {
        self.padding_x = Some(padding);
        self
    }

    field_props!(props, invalid);
    pub fn on_input(mut self, f: impl Fn(String) -> Message + 'a) -> Self {
        self.on_input = Some(Box::new(f));
        self
    }
    pub fn on_input_maybe(mut self, f: Option<impl Fn(String) -> Message + 'a>) -> Self {
        self.on_input = f.map(|f| Box::new(f) as InputFn<'a, Message>);
        self
    }
    /// Enter.
    pub fn on_submit(mut self, message: Message) -> Self {
        self.on_submit = Some(message);
        self
    }
    pub fn on_paste(mut self, f: impl Fn(String) -> Message + 'a) -> Self {
        self.on_paste = Some(Box::new(f));
        self
    }
    /// Esc while the field is focused. The field keeps focus.
    pub fn on_escape(mut self, message: Message) -> Self {
        self.on_escape = Some(message);
        self
    }
    /// A key pressed while the field is focused, before the field sees it:
    /// `Some(message)` takes the key (the launcher's Up, Down, Enter and Esc
    /// move its list while the caret stays in the field). Asked before
    /// [`TextField::on_escape`].
    pub fn on_key(mut self, f: impl Fn(&keyboard::Key, keyboard::Modifiers) -> Option<Message> + 'a) -> Self {
        self.on_key = Some(Box::new(f));
        self
    }
    /// sm 24 · md 28 (default) · lg 32 · xl 40 (the launcher) · 2xl 48 (the installer).
    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = size;
        self
    }
    /// A leading Lucide icon in `text-muted`.
    pub fn icon(mut self, name: &'a str) -> Self {
        self.icon = Some(name);
        self
    }
    /// A unit after the value, in `text-muted` ("MB", "px").
    pub fn suffix(mut self, suffix: impl Into<String>) -> Self {
        self.suffix = Some(suffix.into());
        self
    }
    /// A trailing ghost sm Icon button (show password, open a picker).
    pub fn trailing_action(mut self, icon: &'a str, label: impl Into<String>, message: Message) -> Self {
        self.trailing = Some(icon_button(icon, label).size(ControlSize::Sm).on_press(message).into());
        self
    }
    /// Anything else at the end of the box.
    pub fn trailing(mut self, e: impl Into<Element<'a, Message>>) -> Self {
        self.trailing = Some(e.into());
        self
    }
    /// An `x` button that appears once there is text; pressing it sends this.
    pub fn on_clear(mut self, message: Message) -> Self {
        self.clear = Some(message);
        self
    }
    /// A key hint at the end while the field is empty and not focused
    /// (`always`: also while focused — the launcher's Esc).
    pub fn shortcut<S: Into<String>>(mut self, keys: impl IntoIterator<Item = S>, always: bool) -> Self {
        self.shortcut = Some((keys.into_iter().map(Into::into).collect(), always));
        self
    }
    /// Dots instead of the value (passwords).
    pub fn secure(mut self, secure: bool) -> Self {
        self.secure = secure;
        self
    }
    /// Shown and selectable, not editable: transparent with a subtle outline.
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }
    /// Explain why in the helper text.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    /// The value in Geist Mono (paths, hex, numbers).
    pub fn mono(mut self, mono: bool) -> Self {
        self.mono = mono;
        self
    }
    /// A sunken well with no outline until it is focused (`focus-ring`) or
    /// in error (`danger`); no hover outline. Not in the Text field card:
    /// ewe Files' filter and path field (see the [module](self) docs).
    pub fn borderless(mut self, borderless: bool) -> Self {
        self.borderless = borderless;
        self
    }
    /// No box at all — no fill, no outline, in any state: the field is the
    /// row it sits in (Launcher card #2: the search "borderless inside the
    /// panel", which draws no well; `Launcher.qml`'s search row).
    pub fn bare(mut self, bare: bool) -> Self {
        self.bare = bare;
        self
    }
    /// Drawn focused (`focus-ring`) whatever the keyboard does: a field whose
    /// keys come from elsewhere — the lock screen's password, typed on any
    /// output and shown on every one.
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }
    /// The well at 70 % so the picture behind shows through
    /// (`.ewe-lock__login .ewe-input`: the lock screen, over the wallpaper).
    pub fn over_wallpaper(mut self, over: bool) -> Self {
        self.over_wallpaper = over;
        self
    }
    /// Its keys come from elsewhere — the lock screen's one key subscription
    /// for every output: no click or key ever reaches it, so it is never
    /// focused and never asks for the input method — yet it is drawn as a
    /// live field: at rest, [`TextField::active`] (focused) or in error,
    /// never the read-only look.
    pub fn typed_elsewhere(mut self, elsewhere: bool) -> Self {
        self.typed_elsewhere = elsewhere;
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

impl<'a, Message: Clone + 'a> From<TextField<'a, Message>> for Element<'a, Message> {
    fn from(f: TextField<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let m = f.size.field();
        let display_only = f.read_only || f.typed_elsewhere;
        let disabled = f.disabled || (f.on_input.is_none() && !display_only);
        let face = if f.mono { font::MONO } else { font::SANS };
        let muted = if disabled { TextClass::Disabled } else { TextClass::Muted };

        let mut content = row![].spacing(m.gap).align_y(Alignment::Center);
        if let Some(name) = f.icon {
            content = content.push(icon(name).px(m.icon).class(muted));
        }
        if disabled {
            // nothing to type into: the value (or placeholder) as plain text —
            // a password still as the input draws it, a dot a character
            let shown = if f.value.is_empty() {
                f.placeholder.clone()
            } else if f.secure {
                "\u{2022}".repeat(f.value.chars().count())
            } else {
                f.value.clone()
            };
            let words = text(shown)
                .size(m.font_size)
                .line_height(Pixels(m.line_height))
                .font(face)
                .wrapping(text::Wrapping::None)
                .width(Length::Fill)
                .class(TextClass::Disabled);
            content = content.push(words);
        } else {
            let look = InputLook { m, face, secure: f.secure, id: f.id.clone() };
            let input: Element<'a, Message> = if f.typed_elsewhere {
                // nothing reaches it — not a click, not a key — so it is never
                // focused and never asks for the input method (an engine would
                // take the keys the lock's one subscription is waiting for)
                Element::new(super::look_presets::Inert {
                    content: look.apply(text_input(&f.placeholder, &f.value)).on_input(|_| ()).into(),
                })
            } else if display_only {
                filter_map(look.apply(text_input(&f.placeholder, &f.value)).on_input(|_| ()), |()| None::<Message>)
            } else {
                let mut input = look.apply(text_input(&f.placeholder, &f.value)).on_submit_maybe(f.on_submit.clone());
                if let Some(on_input) = f.on_input {
                    input = input.on_input(on_input);
                }
                if let Some(on_paste) = f.on_paste {
                    input = input.on_paste(on_paste);
                }
                // the text around the caret, for an input method (never a password's)
                if f.secure { input.into() } else { crate::ime::report_surrounding(input.into(), f.value.clone()) }
            };
            content = content.push(input);
        }
        if let Some(sfx) = f.suffix {
            content = content.push(
                text(sfx)
                    .size(m.font_size)
                    .line_height(Pixels(m.line_height))
                    .font(face)
                    .wrapping(text::Wrapping::None)
                    .class(muted),
            );
        }
        let mut button_at_end = false;
        // a hint shown always (the launcher's Esc) stands in for the clear button
        let always_hint = matches!(f.shortcut, Some((_, true)));
        if let (Some(clear), false, false, false) = (f.clear, f.value.is_empty(), disabled || display_only, always_hint)
        {
            content = content.push(icon_button("x", crate::tr!("libewe-clear")).size(ControlSize::Sm).on_press(clear));
            button_at_end = true;
        }
        if let Some(tr) = f.trailing {
            content = content.push(tr);
            button_at_end = true;
        }

        let invalid = f.props.shows_error();
        let mut boxed = frame(content, f.size).look(Look {
            error: invalid,
            read_only: f.read_only,
            disabled,
            borderless: f.borderless,
            bare: f.bare,
            active: f.active,
            over_wallpaper: f.over_wallpaper,
            ..Look::default()
        });
        let side = f.padding_x.unwrap_or(m.padding_x);
        if button_at_end || f.padding_x.is_some() {
            // `.ewe-input .ewe-iconbtn { margin-right: -space-xs }`
            let end = if button_at_end { (side - s.space_xs).max(0.0) } else { side };
            boxed = boxed.padding(Padding { top: 0.0, bottom: 0.0, left: side, right: end });
        }
        if let (Some((keys, always)), false) = (f.shortcut, disabled)
            && (always || f.value.is_empty())
        {
            // a bare field's hint is a flat cap (the launcher's Esc)
            let hint: Element<'a, Message> =
                if f.bare { super::kbd::kbd(keys.iter().cloned()).flat(true).into() } else { keycaps(&keys) };
            boxed = boxed.hint(hint, always);
        }
        let (esc, keys) = (f.on_escape, f.on_key);
        if esc.is_some() || keys.is_some() {
            boxed = boxed.on_key(move |key, mods| {
                if let Some(m) = keys.as_ref().and_then(|k| k(key, mods)) {
                    return Some(m);
                }
                esc.as_ref()
                    .filter(|_| matches!(key, keyboard::Key::Named(keyboard::key::Named::Escape)) && mods.is_empty())
                    .cloned()
            });
        }

        if f.props.is_empty() {
            return boxed.width(f.width).into();
        }
        f.props.wrap(boxed, f.width)
    }
}

/// How the inner text input is set up (it draws no box: the frame does).
struct InputLook {
    m: super::input::FieldMetrics,
    face: iced::Font,
    secure: bool,
    id: Option<iced::widget::Id>,
}

impl InputLook {
    fn apply<'a, M: Clone + 'a>(
        &self,
        input: text_input::TextInput<'a, M, crate::Theme>,
    ) -> text_input::TextInput<'a, M, crate::Theme> {
        let mut input = input
            .size(self.m.font_size)
            .line_height(Pixels(self.m.line_height))
            .padding(0)
            .font(self.face)
            .secure(self.secure)
            .width(Length::Fill)
            .class(InputClass::Bare);
        if let Some(id) = self.id.clone() {
            input = input.id(id);
        }
        input
    }
}

/// A search field. Build with [`search_field`].
pub struct SearchField<'a, Message> {
    inner: TextField<'a, Message>,
    on_clear: Option<Message>,
}

/// A search field: the `search` icon first; a key hint while empty, a clear
/// button once there is text; Esc clears. Results update as people type — no
/// Search button.
pub fn search_field<'a, Message>(placeholder: impl Into<String>, value: impl Into<String>) -> SearchField<'a, Message> {
    let mut inner = text_field(placeholder, value);
    inner.icon = Some("search");
    SearchField { inner, on_clear: None }
}

impl<'a, Message: Clone + 'a> SearchField<'a, Message> {
    field_props!(inner.props, invalid);
    pub fn on_input(mut self, f: impl Fn(String) -> Message + 'a) -> Self {
        self.inner = self.inner.on_input(f);
        self
    }
    pub fn on_submit(mut self, message: Message) -> Self {
        self.inner = self.inner.on_submit(message);
        self
    }
    /// The clear button and the first Esc. (A second Esc, on an empty field,
    /// is left to the surface — the launcher closes.)
    pub fn on_clear(mut self, message: Message) -> Self {
        self.on_clear = Some(message);
        self
    }
    /// The shortcut that focuses the field, shown while it is empty and not
    /// focused.
    pub fn shortcut<S: Into<String>>(mut self, keys: impl IntoIterator<Item = S>) -> Self {
        self.inner = self.inner.shortcut(keys, false);
        self
    }
    /// A hint shown even while focused (the launcher's Esc).
    pub fn shortcut_always<S: Into<String>>(mut self, keys: impl IntoIterator<Item = S>) -> Self {
        self.inner = self.inner.shortcut(keys, true);
        self
    }
    /// sm in toolbars, md in pages, xl in the launcher, 2xl in the installer.
    pub fn size(mut self, size: ControlSize) -> Self {
        self.inner = self.inner.size(size);
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.inner = self.inner.disabled(disabled);
        self
    }
    /// A sunken well with no outline until focused: see
    /// [`TextField::borderless`].
    pub fn borderless(mut self, borderless: bool) -> Self {
        self.inner = self.inner.borderless(borderless);
        self
    }
    /// No box at all: see [`TextField::bare`] (the launcher).
    pub fn bare(mut self, bare: bool) -> Self {
        self.inner = self.inner.bare(bare);
        self
    }
    /// A key before the field sees it: see [`TextField::on_key`].
    pub fn on_key(mut self, f: impl Fn(&keyboard::Key, keyboard::Modifiers) -> Option<Message> + 'a) -> Self {
        self.inner = self.inner.on_key(f);
        self
    }
    pub fn id(mut self, id: impl Into<iced::widget::Id>) -> Self {
        self.inner = self.inner.id(id);
        self
    }
    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.inner = self.inner.width(width);
        self
    }
}

impl<'a, Message: Clone + 'a> From<SearchField<'a, Message>> for Element<'a, Message> {
    fn from(s: SearchField<'a, Message>) -> Self {
        let mut inner = s.inner;
        if let Some(clear) = s.on_clear {
            if !inner.value.is_empty() {
                inner = inner.on_escape(clear.clone());
            }
            inner = inner.on_clear(clear);
        }
        inner.into()
    }
}

#[cfg(test)]
mod tests {
    use crate::test;
    use crate::widget::text_field;

    /// A password field turned off while the form is sent (Signing in…)
    /// keeps its dots: the words never show.
    #[test]
    fn a_disabled_password_still_shows_dots() {
        let field = text_field::<()>("Password", "hunter2").secure(true).disabled(true);
        let mut ui = test::dark().simulator(field);
        assert!(!ui.has_text("hunter2"), "the password in clear");
        assert!(ui.has_text("\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}"));
        // not secure, a turned-off field shows its value
        let mut ui = test::dark().simulator(text_field::<()>("Name", "Sam").disabled(true));
        assert!(ui.has_text("Sam"));
    }
}
