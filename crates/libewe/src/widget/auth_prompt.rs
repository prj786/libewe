//! Authentication prompt (`design/system/components/AuthPrompt`): the
//! password dialog the shell's polkit agent shows when an app needs
//! administrator rights. It draws what ewe's `Auth.qml` draws, state for
//! state.
//!
//! ```ignore
//! use ewe::widget::{auth_prompt, modal, Requester};
//! let ask = self.request.as_ref().map(|r| {
//!     auth_prompt(&r.message, &r.action_id, &r.user)
//!         .requester(Requester::new("Komble", "komble"))
//!         .prompt_maybe(r.prompt.clone())   // PAM's question while it can be answered
//!         .value(&self.typed)
//!         .checking(r.checking)
//!         .failed(r.failures > 0)
//!         .note_maybe(r.info.clone())       // what PAM said (text, is an error)
//!         .on_input(Msg::Typed)
//!         .on_submit(Msg::Submit)           // Authenticate, and Enter
//!         .on_cancel(Msg::Cancel)           // Cancel, and Esc
//!         .into()
//! });
//! modal(space(), ask)                       // over `scrim`, the whole surface
//! ```
//!
//! **Dialog** (sm, 378px): a `lock` glyph on `accent-subtle` (the shield is
//! the VPN's), the h3 title "Authentication required" and a body line saying
//! why. **Requester box:** `surface-sunken`, `space-s` padding, `space-xxs`
//! between its lines: the app that asked (its icon and name in 600, when
//! known), polkit's message in 12px `text-secondary`, then the action id
//! (or pkexec's command line) in Geist Mono 12px `text-primary`, cut with
//! "…". **Field:** labelled "Password for ‹user›", a `lock` glyph, `control-lg`
//! high; PAM's own question is its placeholder ("Password" when there is
//! none). It shows the text only when PAM asks for a visible answer.
//!
//! | state | field | helper | Authenticate |
//! |---|---|---|---|
//! | Asking | focused | none | enabled |
//! | Checking | quiet, emptied, a Spinner at the end | "Checking…" | disabled |
//! | Wrong password | `danger` outline, emptied, focused again | `triangle-alert` "Wrong password. Try again." in `danger` | enabled |
//! | A message from the system | as asked | the message; `danger` with the glyph when it is an error | enabled |
//!
//! After a failure the outline stays `danger` for the rest of the request,
//! and the helper turns `danger` with it (Auth.qml's `wrong`, Quickshell's
//! `failed`). With no question to answer (locked out by `pam_faillock`) the
//! field stays quiet and Authenticate asks again.
//!
//! Enter submits, Esc cancels: shown with [`crate::widget::modal`], it holds
//! the keyboard until answered and a click on the scrim does nothing.

use iced::widget::{Id, column, row, text, text_input};
use iced::{Alignment, Length, Pixels};

use crate::icon::icon;
use crate::theme::{self, Container, Text as TextClass, TextField as InputClass, Tone};
use crate::typography::{Type, styled};
use crate::widget::app_icon::app_icon;
use crate::widget::button::ControlSize;
use crate::widget::dialog::{Dialog, DialogSize, dialog};
use crate::widget::ellipsis::ellipsis;
use crate::widget::input::{Look, frame};
use crate::widget::spinner::spinner;
use crate::{Element, font};

/// The app that asked: its name and its icon (a desktop entry's `Icon=`,
/// empty for none).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Requester {
    pub name: String,
    pub icon: String,
}

impl Requester {
    pub fn new(name: impl Into<String>, icon: impl Into<String>) -> Requester {
        Requester { name: name.into(), icon: icon.into() }
    }
}

type InputFn<'a, Message> = Box<dyn Fn(String) -> Message + 'a>;

/// An authentication prompt. Build with [`auth_prompt`]; show it with
/// `modal` (`.into()` makes it a [`Dialog`]).
pub struct AuthPrompt<'a, Message> {
    message: String,
    action_id: String,
    detail: Option<String>,
    user: String,
    requester: Option<Requester>,
    prompt: Option<String>,
    echo: bool,
    value: String,
    checking: bool,
    failed: bool,
    note: Option<(String, bool)>,
    on_input: Option<InputFn<'a, Message>>,
    on_submit: Option<Message>,
    on_cancel: Option<Message>,
    field_id: Option<Id>,
}

/// The prompt for polkit's `message` about `action_id`, asking for `user`'s
/// password.
pub fn auth_prompt<'a, Message>(
    message: impl Into<String>,
    action_id: impl Into<String>,
    user: impl Into<String>,
) -> AuthPrompt<'a, Message> {
    AuthPrompt {
        message: message.into(),
        action_id: action_id.into(),
        detail: None,
        user: user.into(),
        requester: None,
        prompt: None,
        echo: false,
        value: String::new(),
        checking: false,
        failed: false,
        note: None,
        on_input: None,
        on_submit: None,
        on_cancel: None,
        field_id: None,
    }
}

impl<'a, Message: Clone + 'a> AuthPrompt<'a, Message> {
    /// The app that asked; its line opens the requester box.
    pub fn requester(mut self, requester: Requester) -> Self {
        self.requester = Some(requester);
        self
    }
    pub fn requester_maybe(mut self, requester: Option<Requester>) -> Self {
        self.requester = requester;
        self
    }
    /// What will run (pkexec's command line): shown in place of the action id.
    pub fn detail_maybe(mut self, detail: Option<String>) -> Self {
        self.detail = detail.filter(|d| !d.is_empty());
        self
    }
    /// PAM's question while it can be answered ("Password: "); none: the
    /// field is quiet (checking, or nothing to answer).
    pub fn prompt(mut self, prompt: impl Into<String>) -> Self {
        self.prompt = Some(prompt.into());
        self
    }
    pub fn prompt_maybe(mut self, prompt: Option<String>) -> Self {
        self.prompt = prompt;
        self
    }
    /// Show what is typed (PAM asked for a visible answer: a code).
    pub fn echo(mut self, echo: bool) -> Self {
        self.echo = echo;
        self
    }
    /// What is typed.
    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.value = value.into();
        self
    }
    /// The answer is with PAM: the field goes quiet with a spinner, the helper
    /// reads "Checking…", Authenticate waits.
    pub fn checking(mut self, checking: bool) -> Self {
        self.checking = checking;
        self
    }
    /// An attempt failed (a wrong password): the `danger` outline, and
    /// "Wrong password. Try again." while the system says nothing else.
    pub fn failed(mut self, failed: bool) -> Self {
        self.failed = failed;
        self
    }
    /// What the system said that is not a question, and whether it is an error.
    pub fn note_maybe(mut self, note: Option<(String, bool)>) -> Self {
        self.note = note.filter(|(t, _)| !t.is_empty());
        self
    }
    /// The field's text.
    pub fn on_input(mut self, f: impl Fn(String) -> Message + 'a) -> Self {
        self.on_input = Some(Box::new(f));
        self
    }
    /// Authenticate and Enter (not while checking).
    pub fn on_submit(mut self, message: Message) -> Self {
        self.on_submit = Some(message);
        self
    }
    /// Cancel and Esc.
    pub fn on_cancel(mut self, message: Message) -> Self {
        self.on_cancel = Some(message);
        self
    }
    /// The password field's id (to focus it again: [`crate::focus::to`]).
    pub fn field_id(mut self, id: impl Into<Id>) -> Self {
        self.field_id = Some(id.into());
        self
    }

    /// The field takes typing: a question is asked and nothing is checking.
    pub fn editable(&self) -> bool {
        self.prompt.is_some() && !self.checking && self.on_input.is_some()
    }

    /// The helper line: "Checking…", the system's words, or the error.
    fn helper(&self) -> Option<(String, bool)> {
        let error = self.failed || self.note.as_ref().is_some_and(|(_, e)| *e);
        let words = if self.checking {
            crate::tr!("libewe-auth-checking")
        } else if let Some((t, _)) = &self.note {
            t.clone()
        } else if self.failed {
            crate::tr!("libewe-auth-wrong")
        } else {
            return None;
        };
        Some((words, error))
    }

    fn requester_box(&self) -> Element<'a, Message> {
        let t = theme::tokens();
        let s = &t.size;
        let small = |words: String| text(words).size(s.font_s).line_height(Pixels(s.line_s)).width(Length::Fill);
        let mut lines = column![].spacing(s.space_xxs).width(Length::Fill);
        if let Some(app) = &self.requester {
            let mut who = row![].spacing(s.space_s).align_y(Alignment::Center);
            if !app.icon.is_empty() {
                who = who.push(app_icon(app.icon.clone()).px(s.icon_md).fallback("app-window"));
            }
            who = who
                .push(small(app.name.clone()).font(font::sans(iced::font::Weight::Semibold)).class(TextClass::Primary));
            lines = lines.push(who);
        }
        if !self.message.is_empty() {
            lines = lines.push(small(self.message.clone()).font(font::SANS).class(TextClass::Secondary));
        }
        let what = self.detail.clone().unwrap_or_else(|| self.action_id.clone());
        if !what.is_empty() {
            lines = lines.push(
                ellipsis(what)
                    .size(s.font_s)
                    .line_height(Pixels(s.line_s))
                    .font(font::MONO)
                    .width(Length::Fill)
                    .class(TextClass::Primary),
            );
        }
        iced::widget::container(lines).padding(s.space_s).width(Length::Fill).class(Container::Inset).into()
    }

    fn password_field(&mut self) -> Element<'a, Message> {
        let t = theme::tokens();
        let s = &t.size;
        let m = ControlSize::Lg.field();
        let editable = self.editable();
        let placeholder = self
            .prompt
            .clone()
            .filter(|p| editable && !p.is_empty())
            .unwrap_or_else(|| crate::tr!("libewe-auth-password"));

        let mut content =
            row![icon("lock").px(m.icon).class(TextClass::Muted)].spacing(m.gap).align_y(Alignment::Center);
        if editable {
            let mut input = text_input(&placeholder, &self.value)
                .size(m.font_size)
                .line_height(Pixels(m.line_height))
                .padding(0)
                .font(font::SANS)
                .secure(!self.echo)
                .width(Length::Fill)
                .class(InputClass::Bare);
            if let Some(id) = self.field_id.clone() {
                input = input.id(id);
            }
            if let Some(f) = self.on_input.take() {
                input = input.on_input(f);
            }
            input = input.on_submit_maybe(self.on_submit.clone());
            content = content.push(input);
        } else {
            // nothing to type into: the field is emptied, its placeholder stays
            content = content.push(
                text(placeholder)
                    .size(m.font_size)
                    .line_height(Pixels(m.line_height))
                    .font(font::SANS)
                    .wrapping(text::Wrapping::None)
                    .width(Length::Fill)
                    .class(TextClass::Muted),
            );
        }
        if self.checking {
            content = content.push(spinner());
        }
        let boxed = frame(content, ControlSize::Lg).look(Look { error: self.failed, ..Look::default() });

        let mut col = column![
            styled(Type::Label, crate::tr!("libewe-auth-password-for", user = self.user.clone()))
                .class(TextClass::Primary),
            boxed,
        ]
        .spacing(s.space_xs)
        .width(Length::Fill);
        if let Some((words, error)) = self.helper() {
            let class = if error { TextClass::Tone(Tone::Danger) } else { TextClass::Muted };
            let mut line = row![].spacing(s.space_xs).align_y(Alignment::Start);
            if error {
                line = line.push(icon("triangle-alert").px(s.line_xs).class(class));
            }
            col = col.push(line.push(styled(Type::Caption, words).class(class).width(Length::Fill)));
        }
        col.into()
    }

    /// The dialog: show it with `modal`.
    pub fn into_dialog(mut self) -> Dialog<'a, Message> {
        let t = theme::tokens();
        let s = &t.size;
        let body = column![self.requester_box(), self.password_field()].spacing(s.space_md).width(Length::Fill);
        let mut d = dialog(crate::tr!("libewe-auth-title"))
            .description(crate::tr!("libewe-auth-reason"))
            .icon("lock")
            .size(DialogSize::Sm)
            .push(body);
        if let Some(m) = self.on_cancel.clone() {
            d = d.on_close(m.clone()).secondary_action(crate::tr!("libewe-cancel"), m);
        }
        let submit = self.on_submit.clone().filter(|_| !self.checking);
        d.primary_action_maybe(crate::tr!("libewe-auth-authenticate"), submit)
    }
}

impl<'a, Message: Clone + 'a> From<AuthPrompt<'a, Message>> for Dialog<'a, Message> {
    fn from(p: AuthPrompt<'a, Message>) -> Self {
        p.into_dialog()
    }
}

impl<'a, Message: Clone + 'a> From<AuthPrompt<'a, Message>> for Element<'a, Message> {
    fn from(p: AuthPrompt<'a, Message>) -> Self {
        p.into_dialog().into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p() -> AuthPrompt<'static, ()> {
        auth_prompt("Authentication is required to test", "org.ewe.test", "ewe").on_input(|_| ()).on_submit(())
    }

    #[test]
    fn the_helper_follows_auth_qml() {
        // the words are the catalogue's: hold the pin (English, and no other
        // test switching the process to Georgian meanwhile)
        #[cfg(feature = "test-utils")]
        let _pin = crate::test::dark();
        assert_eq!(p().prompt("Password: ").helper(), None);
        assert_eq!(p().checking(true).helper(), Some(("Checking…".into(), false)));
        assert_eq!(p().failed(true).helper(), Some(("Wrong password. Try again.".into(), true)));
        // after a failure everything the helper says is danger, "Checking…" too
        assert_eq!(p().failed(true).checking(true).helper(), Some(("Checking…".into(), true)));
        let info = Some(("A code was sent to your phone.".to_string(), false));
        assert_eq!(p().note_maybe(info).helper(), Some(("A code was sent to your phone.".into(), false)));
        let locked = Some(("(10 minutes left to unlock)".to_string(), true));
        assert_eq!(p().failed(true).note_maybe(locked).helper(), Some(("(10 minutes left to unlock)".into(), true)));
    }

    #[test]
    fn the_field_takes_typing_only_while_a_question_waits() {
        assert!(p().prompt("Password: ").editable());
        assert!(!p().editable(), "no question: quiet");
        assert!(!p().prompt("Password: ").checking(true).editable());
        assert!(!auth_prompt::<()>("m", "a", "u").prompt("Password: ").editable(), "no on_input");
    }
}
