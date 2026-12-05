//! Bluetooth pairing (`design/system/components/BluetoothPairing`): the dialog
//! that confirms codes, asks for PINs and grants access when a device
//! connects — the app-side version, for ewe Settings → Bluetooth.
//!
//! ```ignore
//! use ewe::widget::{bluetooth_pairing, modal, BluetoothDevice, PairingRequest};
//! let device = BluetoothDevice::new("WH-1000XM5", "AC:80:0A:3F:12:9C").icon("headphones");
//! let ask = self.pairing.as_ref().map(|(req, dev)| {
//!     bluetooth_pairing(req.clone(), dev)
//!         .value(&self.pin)            // what is typed (PIN, passkey)
//!         .on_input(Msg::Pin)
//!         .on_accept(Msg::Pair)        // Pair / Allow, and Enter
//!         .on_reject(Msg::Cancel)      // Cancel / Deny, and Esc
//!         .into()
//! });
//! modal(view, ask)
//! ```
//!
//! **Dialog** (sm, 378px): a `bluetooth` icon on `accent-subtle` and a title
//! that names the device. **Device box:** `surface-sunken`, the device's icon,
//! its name in 600 and its address in Geist Mono. **Code box** (confirm and
//! display): 56px, `surface-sunken`, 1px `border-strong`, Geist Mono 28px 600
//! with wide spacing (each digit `space-xs` apart). **Input** (PIN or passkey):
//! a Text field in Geist Mono — passkeys take 6 digits, PINs up to 16
//! characters; a passkey that isn't 1–6 digits shows "Use up to 6 digits"
//! under the field and Pair waits. **Hint:** 12px `text-secondary`, centred.
//!
//! | request | title | content | buttons |
//! |---|---|---|---|
//! | Confirm | Pair with ‹device›? | the code, "Check that the same code shows on the device." | Cancel · Pair |
//! | PIN | Enter the PIN for ‹device› | PIN field, "Often 0000 or 1234." | Cancel · Pair |
//! | Passkey | Enter the code shown on ‹device› | 6-digit field | Cancel · Pair |
//! | Display | Type this code on ‹device› | typed digits in `accent-text`, the rest `text-disabled`; "4 of 6 typed…" | Cancel (full width) |
//! | Authorize | Allow ‹device› to connect? | the service it wants | Deny · Allow |
//!
//! Enter accepts; Esc rejects. Shown with [`crate::widget::modal`], it holds
//! the keyboard until answered.

use iced::widget::{Row, container, rich_text, row, span, text};
use iced::{Alignment, Length, Padding, Pixels};

use crate::icon::icon;
use crate::theme::{self, Container, Text as TextClass};
use crate::widget::button::button;
use crate::widget::dialog::{Dialog, DialogSize, dialog};
use crate::widget::text_field::text_field;
use crate::{Element, font};

/// The device asking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BluetoothDevice {
    pub name: String,
    /// "AC:80:0A:3F:12:9C".
    pub address: String,
    /// A Lucide name for its kind (`headphones`, `keyboard`, `car`,
    /// `smartphone`); `bluetooth` when unknown.
    pub icon: &'static str,
}

impl BluetoothDevice {
    pub fn new(name: impl Into<String>, address: impl Into<String>) -> BluetoothDevice {
        BluetoothDevice { name: name.into(), address: address.into(), icon: "bluetooth" }
    }
    pub fn icon(mut self, icon: &'static str) -> Self {
        self.icon = icon;
        self
    }
}

/// What the device asks for (BlueZ's agent requests).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PairingRequest {
    /// Compare a code shown on both sides (`RequestConfirmation`).
    Confirm { code: String },
    /// Type the device's PIN (`RequestPinCode`): up to 16 characters.
    Pin,
    /// Type the 6-digit code the device shows (`RequestPasskey`).
    Passkey,
    /// Type this code on the device (`DisplayPasskey`); `typed` digits so far.
    Display { code: String, typed: usize },
    /// Let the device use a service (`AuthorizeService`): "file transfer".
    Authorize { service: String },
}

/// Whether `value` is a passkey the agent can send: 1–6 digits.
pub fn passkey_ok(value: &str) -> bool {
    (1..=6).contains(&value.chars().count()) && value.chars().all(|c| c.is_ascii_digit())
}

/// The longest PIN BlueZ takes.
pub const PIN_MAX: usize = 16;

/// A pairing dialog. Build with [`bluetooth_pairing`]; show it with `modal`
/// (`.into()` makes it a [`Dialog`]); as an element it is the card (previews).
pub struct BluetoothPairing<'a, Message> {
    request: PairingRequest,
    device: &'a BluetoothDevice,
    value: String,
    on_input: Option<Box<dyn Fn(String) -> Message + 'a>>,
    on_accept: Option<Message>,
    on_reject: Option<Message>,
}

/// The dialog for `request` from `device`.
pub fn bluetooth_pairing<'a, Message>(
    request: PairingRequest,
    device: &'a BluetoothDevice,
) -> BluetoothPairing<'a, Message> {
    BluetoothPairing { request, device, value: String::new(), on_input: None, on_accept: None, on_reject: None }
}

impl<'a, Message: Clone + 'a> BluetoothPairing<'a, Message> {
    /// What is typed in the PIN or passkey field.
    pub fn value(mut self, v: impl Into<String>) -> Self {
        self.value = v.into();
        self
    }
    /// The field's text (a PIN is cut at 16 characters).
    pub fn on_input(mut self, f: impl Fn(String) -> Message + 'a) -> Self {
        self.on_input = Some(Box::new(f));
        self
    }
    /// Pair or Allow (and Enter). For a PIN or passkey, sent only once what
    /// is typed can be sent.
    pub fn on_accept(mut self, m: Message) -> Self {
        self.on_accept = Some(m);
        self
    }
    /// Cancel or Deny (and Esc).
    pub fn on_reject(mut self, m: Message) -> Self {
        self.on_reject = Some(m);
        self
    }

    fn title(&self) -> String {
        let device = self.device.name.clone();
        match &self.request {
            PairingRequest::Confirm { .. } => crate::tr!("libewe-bt-confirm-title", device = device),
            PairingRequest::Pin => crate::tr!("libewe-bt-pin-title", device = device),
            PairingRequest::Passkey => crate::tr!("libewe-bt-passkey-title", device = device),
            PairingRequest::Display { .. } => crate::tr!("libewe-bt-display-title", device = device),
            PairingRequest::Authorize { .. } => crate::tr!("libewe-bt-authorize-title", device = device),
        }
    }

    fn into_dialog(self) -> Dialog<'a, Message> {
        let t = theme::tokens();
        let s = &t.size;
        let mut d = dialog(self.title()).icon("bluetooth").size(DialogSize::Sm).push(device_box(self.device));
        if let Some(m) = self.on_reject.clone() {
            d = d.on_close(m);
        }
        let hint = |words: String| -> Element<'a, Message> {
            text(words)
                .size(s.font_s)
                .line_height(Pixels(s.line_s))
                .font(font::SANS)
                .width(Length::Fill)
                .align_x(iced::alignment::Horizontal::Center)
                .class(TextClass::Secondary)
                .into()
        };
        let cancel = crate::tr!("libewe-cancel");
        let pair = crate::tr!("libewe-bt-pair");
        match self.request {
            PairingRequest::Confirm { code } => {
                d = d.push(code_box(&code, None)).push(hint(crate::tr!("libewe-bt-confirm-hint")));
                if let Some(m) = self.on_reject {
                    d = d.secondary_action(cancel, m);
                }
                d.primary_action_maybe(pair, self.on_accept)
            }
            PairingRequest::Pin | PairingRequest::Passkey => {
                let pin = self.request == PairingRequest::Pin;
                let ok = if pin {
                    !self.value.is_empty() && self.value.chars().count() <= PIN_MAX
                } else {
                    passkey_ok(&self.value)
                };
                let accept = self.on_accept.clone().filter(|_| ok);
                let mut field = text_field("", self.value.clone()).mono(true).label(crate::tr!(if pin {
                    "libewe-bt-pin-label"
                } else {
                    "libewe-bt-passkey-label"
                }));
                if let Some(m) = accept.clone() {
                    field = field.on_submit(m);
                }
                if let Some(f) = self.on_input {
                    field = if pin {
                        field.on_input(move |v: String| f(v.chars().take(PIN_MAX).collect()))
                    } else {
                        field.on_input(f)
                    };
                }
                field = if pin {
                    field.helper(crate::tr!("libewe-bt-pin-hint"))
                } else if !self.value.is_empty() && !ok {
                    // shown instead of ignoring what was typed
                    field.error(crate::tr!("libewe-bt-passkey-error"))
                } else {
                    field
                };
                d = d.push(field);
                if let Some(m) = self.on_reject {
                    d = d.secondary_action(cancel, m);
                }
                d.primary_action_maybe(pair, accept)
            }
            PairingRequest::Display { code, typed } => {
                let total = code.chars().filter(char::is_ascii_digit).count();
                let typed = typed.min(total);
                d.push(code_box(&code, Some(typed)))
                    .push(hint(crate::tr!("libewe-bt-display-progress", typed = typed as i64, total = total as i64)))
                    .push(button(cancel).block().on_press_maybe(self.on_reject))
            }
            PairingRequest::Authorize { service } => {
                // "Pixel 9 wants to use **file transfer**.": the service in 600
                const MARK: &str = "\u{E000}";
                let words = crate::tr!("libewe-bt-authorize-body", device = self.device.name.clone(), service = MARK);
                let (before, after) = words.split_once(MARK).unwrap_or((words.as_str(), ""));
                let body = rich_text::<(), Message, theme::Theme, crate::Renderer>([
                    span(before.to_string()),
                    span(service).font(font::sans(iced::font::Weight::Semibold)),
                    span(after.to_string()),
                ])
                .size(s.font_s)
                .line_height(Pixels(s.line_s))
                .font(font::SANS)
                .width(Length::Fill)
                .class(TextClass::Secondary);
                d = d.push(body);
                if let Some(m) = self.on_reject {
                    d = d.secondary_action(crate::tr!("libewe-bt-deny"), m);
                }
                d.primary_action_maybe(crate::tr!("libewe-bt-allow"), self.on_accept)
            }
        }
    }
}

/// The device box: its icon, name in 600 and address in Geist Mono.
fn device_box<'a, Message: 'a>(device: &BluetoothDevice) -> Element<'a, Message> {
    let t = theme::tokens();
    let s = &t.size;
    let small = |words: String| text(words).size(s.font_s).line_height(Pixels(s.line_s));
    container(
        row![
            icon(device.icon).px(s.icon_md),
            row![
                small(device.name.clone()).font(font::sans(iced::font::Weight::Semibold)).class(TextClass::Primary),
                small("·".into()).font(font::SANS),
                small(device.address.clone()).font(font::MONO),
            ]
            .spacing(s.space_xs)
            .align_y(Alignment::Center),
        ]
        .spacing(s.space_s)
        .align_y(Alignment::Center),
    )
    .padding(s.space_s)
    .width(Length::Fill)
    .class(Container::Inset)
    .into()
}

/// The code box: each character `space-xs` apart (the card's wide spacing);
/// with `typed`, that many digits in `accent-text` and the rest `text-disabled`.
fn code_box<'a, Message: 'a>(code: &str, typed: Option<usize>) -> Element<'a, Message> {
    let t = theme::tokens();
    let s = &t.size;
    let mut digits = Row::new().spacing(s.space_xs).align_y(Alignment::Center);
    let mut n = 0;
    for ch in code.chars() {
        let class = match typed {
            None => TextClass::Primary,
            Some(k) if ch.is_ascii_digit() => {
                n += 1;
                if n <= k { TextClass::Accent } else { TextClass::Disabled }
            }
            Some(_) => TextClass::Primary,
        };
        digits = digits.push(
            text(ch.to_string())
                .size(s.font_3xl)
                .line_height(Pixels(s.line_3xl))
                .font(font::mono(iced::font::Weight::Semibold))
                .class(class),
        );
    }
    container(digits)
        .center_x(Length::Fill)
        .center_y(s.control_2xl + s.space_s)
        .padding(Padding::from([0.0, s.space_s]))
        .class(Container::Code)
        .into()
}

impl<'a, Message: Clone + 'a> From<BluetoothPairing<'a, Message>> for Dialog<'a, Message> {
    fn from(p: BluetoothPairing<'a, Message>) -> Self {
        p.into_dialog()
    }
}

impl<'a, Message: Clone + 'a> From<BluetoothPairing<'a, Message>> for Element<'a, Message> {
    fn from(p: BluetoothPairing<'a, Message>) -> Self {
        p.into_dialog().into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passkeys_are_one_to_six_digits() {
        assert!(passkey_ok("482917"));
        assert!(passkey_ok("4"));
        assert!(!passkey_ok(""));
        assert!(!passkey_ok("4829170"));
        assert!(!passkey_ok("48a917"));
    }
}
