//! Wi-Fi picker (`design/system/components/WifiPicker`): nearby networks, and
//! joining one with the password typed right in the list — the network step
//! of Welcome, Settings → Network, the Wi-Fi details in Quick settings.
//!
//! ```ignore
//! use ewe::widget::{wifi_picker, Network, WifiState};
//! wifi_picker(self.wifi_on, &self.networks)          // the app scans (nmcli); no ewe.conf here
//!     .state(self.wifi.clone())                      // Idle, Scanning, Joining(ssid), Password { … }
//!     .error(self.wifi_error.clone())                // "Couldn’t join office: the password was rejected."
//!     .on_join(Msg::Join)                            // Fn(ssid, Option<password>)
//!     .on_input(Msg::Password)                       // the password row's text
//!     .on_reveal(Msg::ShowPassword)                  // its eye: Fn(bool)
//!     .on_close(Msg::ClosePassword)                  // Esc in the password row
//!     .on_enable(Msg::WifiOn)                        // "Turn on Wi-Fi"
//! ```
//!
//! **Status line:** a 16px icon and 13px 600 text — "Connected to home-5G" in
//! `success` with `circle-check`, or "Not connected. Pick a network." / "Wi-Fi
//! is off" in `text-secondary` with `wifi-off`, then the "Turn on Wi-Fi" link
//! while it is off. **List box:** `surface-sunken`, 1px `border-subtle`,
//! `primary` radius, 4px padding; it scrolls after 8 rows. **Rows** are 28px
//! with the `secondary` radius: the signal glyph (`wifi`, `wifi-high`,
//! `wifi-low`, `wifi-zero`), the name, a `lock` when secured, and a `check`
//! (connected, the row in `accent-text` 600) or a Spinner (joining).
//! **Password row:** it replaces the row being joined — a borderless field,
//! a show/hide `eye` and a small primary Join, in a `focus-ring` outline. Enter
//! joins; Esc closes it. **Error line:** `danger`, 12px, `circle-alert`.
//! Scanning with nothing found yet: "Looking for networks…" with a Spinner;
//! nothing at all: "No networks found."
//!
//! Picking a row sends `on_join(ssid, None)`: the app joins an open or saved
//! network, and answers a secured new one with [`WifiState::Password`]. Focus
//! the password field with `focus::to(wifi_password_id())`.

use iced::widget::{Column, button as iced_button, container, row, scrollable, text, text_input};
use iced::{Alignment, Length, Padding, Pixels, keyboard};

use crate::focus::{self, Ring, focusable};
use crate::icon::icon;
use crate::theme::{self, Button as BtnClass, Container, Text as TextClass, TextField as InputClass, Tone};
use crate::widget::button::{button, icon_button};
use crate::widget::ellipsis::ellipsis;
use crate::widget::input::{Look, filter_map, frame};
use crate::widget::link::link;
use crate::widget::size::{ControlSize, IconSize};
use crate::widget::spinner::spinner;
use crate::{Element, font};

/// One network the scan found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Network {
    pub ssid: String,
    /// Signal strength, 0–100.
    pub signal: u8,
    pub secured: bool,
    /// The network this computer is connected to.
    pub active: bool,
}

impl Network {
    pub fn new(ssid: impl Into<String>, signal: u8, secured: bool) -> Network {
        Network { ssid: ssid.into(), signal, secured, active: false }
    }
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }
    /// The signal glyph: `wifi` (75+), `wifi-high` (50+), `wifi-low` (25+), `wifi-zero`.
    pub fn glyph(&self) -> &'static str {
        match self.signal {
            75.. => "wifi",
            50..=74 => "wifi-high",
            25..=49 => "wifi-low",
            _ => "wifi-zero",
        }
    }
}

/// What the picker is doing.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum WifiState {
    #[default]
    Idle,
    /// Looking for networks (with none listed: "Looking for networks…").
    Scanning,
    /// Joining this network: a Spinner on its row.
    Joining(String),
    /// Asking for this network's password: the password row replaces its row.
    Password { ssid: String, password: String, shown: bool },
}

/// The id of the password row's field (focus it when the row opens).
pub fn wifi_password_id() -> iced::widget::Id {
    iced::widget::Id::new("ewe-wifi-password")
}

type JoinFn<'a, Message> = Box<dyn Fn(String, Option<String>) -> Message + 'a>;

/// A Wi-Fi picker. Build with [`wifi_picker`].
pub struct WifiPicker<'a, Message> {
    enabled: bool,
    networks: &'a [Network],
    state: WifiState,
    error: Option<String>,
    on_join: Option<JoinFn<'a, Message>>,
    on_input: Option<std::rc::Rc<dyn Fn(String) -> Message + 'a>>,
    on_reveal: Option<Box<dyn Fn(bool) -> Message + 'a>>,
    on_close: Option<Message>,
    on_enable: Option<Message>,
    width: Length,
}

/// The picker: Wi-Fi on or off, and the networks found.
pub fn wifi_picker<'a, Message>(enabled: bool, networks: &'a [Network]) -> WifiPicker<'a, Message> {
    WifiPicker {
        enabled,
        networks,
        state: WifiState::Idle,
        error: None,
        on_join: None,
        on_input: None,
        on_reveal: None,
        on_close: None,
        on_enable: None,
        width: Length::Fill,
    }
}

impl<'a, Message: Clone + 'a> WifiPicker<'a, Message> {
    pub fn state(mut self, state: WifiState) -> Self {
        self.state = state;
        self
    }
    /// Why joining failed, under the list.
    pub fn error(mut self, e: Option<String>) -> Self {
        self.error = e;
        self
    }
    /// Join a network: a row picked (`None`), or the password row's Join or
    /// Enter (`Some(password)`). Without it the rows are disabled.
    pub fn on_join(mut self, f: impl Fn(String, Option<String>) -> Message + 'a) -> Self {
        self.on_join = Some(Box::new(f));
        self
    }
    /// The password typed.
    pub fn on_input(mut self, f: impl Fn(String) -> Message + 'a) -> Self {
        self.on_input = Some(std::rc::Rc::new(f));
        self
    }
    /// The eye: show (`true`) or hide the password.
    pub fn on_reveal(mut self, f: impl Fn(bool) -> Message + 'a) -> Self {
        self.on_reveal = Some(Box::new(f));
        self
    }
    /// Esc in the password row: close it.
    pub fn on_close(mut self, m: Message) -> Self {
        self.on_close = Some(m);
        self
    }
    /// "Turn on Wi-Fi", while it is off.
    pub fn on_enable(mut self, m: Message) -> Self {
        self.on_enable = Some(m);
        self
    }
    pub fn width(mut self, w: impl Into<Length>) -> Self {
        self.width = w.into();
        self
    }
}

/// 13px weight 600, the status line's.
fn status_text<'a>(words: String) -> iced::widget::Text<'a, theme::Theme> {
    let t = theme::tokens();
    text(words).size(t.size.font_md).line_height(Pixels(t.size.line_md)).font(font::sans(iced::font::Weight::Semibold))
}

impl<'a, Message: Clone + 'a> WifiPicker<'a, Message> {
    fn network_row(&self, n: &'a Network) -> Element<'a, Message> {
        let t = theme::tokens();
        let s = &t.size;
        // the connected row in `accent-text`, 600
        let (tone, weight) = if n.active {
            (TextClass::Accent, iced::font::Weight::Semibold)
        } else {
            (TextClass::Primary, iced::font::Weight::Normal)
        };
        let mut line = row![
            icon(n.glyph()).px(s.icon_md).class(if n.active { TextClass::Accent } else { TextClass::Secondary }),
            ellipsis(n.ssid.clone())
                .size(s.font_md)
                .line_height(Pixels(s.line_md))
                .font(font::sans(weight))
                .class(tone)
                .width(Length::Fill),
        ]
        .spacing(s.space_s)
        .align_y(Alignment::Center);
        if n.secured {
            line = line.push(icon("lock").px(s.icon_sm).class(TextClass::Muted));
        }
        if n.active {
            line = line.push(icon("check").px(s.icon_md).class(TextClass::Accent));
        }
        if self.state == WifiState::Joining(n.ssid.clone()) {
            line = line.push(spinner().size(IconSize::Sm));
        }
        let pick = self.on_join.as_ref().map(|f| f(n.ssid.clone(), None));
        let b = iced_button(container(line).center_y(s.control_md))
            .padding(Padding::from([0.0, s.space_s]))
            .width(Length::Fill)
            .on_press_maybe(pick.clone())
            .class(BtnClass::Row { selected: false });
        focusable(b).on_activate_maybe(pick).ring(Ring::Inside).radius(t.shape.secondary).into()
    }

    fn password_row(&self, ssid: &str, password: &str, shown: bool) -> Element<'a, Message> {
        let t = theme::tokens();
        let s = &t.size;
        let join = self
            .on_join
            .as_ref()
            .filter(|_| !password.is_empty())
            .map(|f| f(ssid.to_string(), Some(password.to_string())));
        let placeholder = crate::tr!("libewe-wifi-password", network = ssid.to_string());
        let look = |i: text_input::TextInput<'a, (), theme::Theme>| {
            i.id(wifi_password_id())
                .size(s.font_md)
                .line_height(Pixels(s.line_md))
                .padding(0)
                .font(font::SANS)
                .secure(!shown)
                .width(Length::Fill)
                .class(InputClass::Bare)
        };
        let input: Element<'a, Message> = match self.on_input.clone() {
            Some(f) => {
                let mut i = text_input(&placeholder, password)
                    .id(wifi_password_id())
                    .size(s.font_md)
                    .line_height(Pixels(s.line_md))
                    .padding(0)
                    .font(font::SANS)
                    .secure(!shown)
                    .width(Length::Fill)
                    .class(InputClass::Bare)
                    .on_input(move |v| f(v));
                if let Some(m) = join.clone() {
                    i = i.on_submit(m);
                }
                i.into()
            }
            // nothing listens: the field keeps its look and drops what is typed
            None => filter_map(look(text_input(&placeholder, password)).on_input(|_| ()), |()| None::<Message>),
        };
        let (eye, eye_label) = if shown {
            ("eye-off", crate::tr!("libewe-hide-password"))
        } else {
            ("eye", crate::tr!("libewe-show-password"))
        };
        let reveal = self.on_reveal.as_ref().map(|f| f(!shown));
        let content = row![
            input,
            icon_button(eye, eye_label).size(ControlSize::Sm).on_press_maybe(reveal),
            button(crate::tr!("libewe-wifi-join")).primary().size(ControlSize::Sm).on_press_maybe(join),
        ]
        .spacing(s.space_xs)
        .align_y(Alignment::Center);
        let mut f = frame(content, ControlSize::Md).look(Look { inline: true, ..Look::default() }).padding(Padding {
            top: s.space_xxs,
            right: s.space_xxs,
            bottom: s.space_xxs,
            left: s.space_s,
        });
        if let Some(close) = self.on_close.clone() {
            f = f.on_key(move |key, mods| {
                (matches!(key, keyboard::Key::Named(keyboard::key::Named::Escape)) && mods.is_empty())
                    .then(|| close.clone())
            });
        }
        f.into()
    }
}

impl<'a, Message: Clone + 'a> From<WifiPicker<'a, Message>> for Element<'a, Message> {
    fn from(p: WifiPicker<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let mut col = Column::new().spacing(s.space_s).width(p.width);

        let connected = p.networks.iter().find(|n| n.active);
        let status = match (p.enabled, connected) {
            (true, Some(n)) => row![
                icon("circle-check").px(s.icon_md).class(TextClass::Tone(Tone::Success)),
                status_text(crate::tr!("libewe-wifi-connected", network = n.ssid.clone()))
                    .class(TextClass::Tone(Tone::Success)),
            ],
            (true, None) => row![
                icon("wifi-off").px(s.icon_md).class(TextClass::Secondary),
                status_text(crate::tr!("libewe-wifi-not-connected")).class(TextClass::Secondary),
            ],
            (false, _) => row![
                icon("wifi-off").px(s.icon_md).class(TextClass::Secondary),
                status_text(crate::tr!("libewe-wifi-off")).class(TextClass::Secondary),
            ],
        };
        col = col.push(status.spacing(s.space_s).align_y(Alignment::Center));

        if !p.enabled {
            if let Some(m) = p.on_enable.clone() {
                col = col.push(link(crate::tr!("libewe-wifi-turn-on")).on_press(m));
            }
            return col.into();
        }

        let mut rows = Column::new().spacing(s.space_xxs).width(Length::Fill);
        if p.networks.is_empty() {
            let scanning = p.state == WifiState::Scanning;
            let mut line = row![].spacing(s.space_s).align_y(Alignment::Center);
            if scanning {
                line = line.push(spinner().size(IconSize::Sm));
            }
            line = line.push(
                text(crate::tr!(if scanning { "libewe-wifi-scanning" } else { "libewe-wifi-none" }))
                    .size(s.font_s)
                    .line_height(Pixels(s.line_s))
                    .font(font::SANS)
                    .class(TextClass::Secondary),
            );
            rows = rows.push(container(line).center_x(Length::Fill).center_y(s.control_lg));
        }
        for n in p.networks {
            match &p.state {
                WifiState::Password { ssid, password, shown } if *ssid == n.ssid => {
                    rows = rows.push(p.password_row(ssid, password, *shown));
                }
                _ => rows = rows.push(p.network_row(n)),
            }
        }
        // eight rows, then it scrolls
        let eight = 8.0 * s.control_md + 7.0 * s.space_xxs;
        let list =
            scrollable(focus::group(rows).axis(focus::Axis::Vertical)).direction(scrollable::Direction::Vertical(
                scrollable::Scrollbar::new().width(s.space_xs).scroller_width(s.space_xs).margin(s.space_xxs),
            ));
        col = col.push(
            container(container(list).max_height(eight))
                .padding(s.space_xs)
                .width(Length::Fill)
                .class(Container::Sunken),
        );

        if let Some(e) = p.error {
            col = col.push(
                row![
                    container(icon("circle-alert").px(s.icon_sm).class(TextClass::Tone(Tone::Danger)))
                        .padding(Padding { top: t.shape.border_1, ..Padding::ZERO }),
                    text(e)
                        .size(s.font_s)
                        .line_height(Pixels(s.line_s))
                        .font(font::SANS)
                        .class(TextClass::Tone(Tone::Danger)),
                ]
                .spacing(s.space_xs)
                .align_y(Alignment::Start),
            );
        }
        col.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signal_picks_its_glyph() {
        assert_eq!(Network::new("a", 90, false).glyph(), "wifi");
        assert_eq!(Network::new("a", 60, false).glyph(), "wifi-high");
        assert_eq!(Network::new("a", 30, false).glyph(), "wifi-low");
        assert_eq!(Network::new("a", 5, false).glyph(), "wifi-zero");
    }
}
