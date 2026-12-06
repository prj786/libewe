//! Inline alert (`design/system/components/InlineAlert`): a lasting message
//! that belongs to a page or a section — a paused sync, a needed restart, a
//! failed install. Use a Toast for passing confirmations.
//!
//! ```ignore
//! use ewe::theme::Tone;
//! use ewe::widget::{button, inline_alert};
//! inline_alert(Tone::Warning, "Restart required")
//!     .description("The new kernel is used after a restart.")
//!     .action(button("Restart now").on_press(Msg::Restart))
//!     .action(button("Later").ghost().on_press(Msg::Later))
//!     .on_close(Msg::Dismiss)
//! inline_alert(Tone::Warning, "You're offline. Changes will sync when you reconnect.")
//!     .icon("wifi-off").banner()          // across the top of a window
//! ```
//!
//! Say what happened and what to do next, with an action that does it. One
//! alert per section; danger only for what people can't ignore.

use iced::widget::{Column, Row, column, container, row, rule, space, text};
use iced::{Alignment, Length, Padding};

use crate::Element;
use crate::icon::icon;
use crate::theme::{self, Container, Divider, Text as TextClass, Tone, bg};
use crate::typography::{Type, apply};
use crate::widget::button::{ControlSize, icon_button};

/// The icon an alert shows when none is set.
pub fn default_icon(tone: Tone) -> &'static str {
    match tone {
        Tone::Neutral | Tone::Info => "info",
        Tone::Success => "circle-check",
        Tone::Warning => "triangle-alert",
        Tone::Danger => "circle-x",
        Tone::Accent => "sparkles",
    }
}

/// An inline alert. Build with [`inline_alert`].
pub struct InlineAlert<'a, Message> {
    tone: Tone,
    title: String,
    description: Option<String>,
    icon: Option<&'a str>,
    actions: Vec<Element<'a, Message>>,
    on_close: Option<Message>,
    banner: bool,
}

/// An alert in a tone (neutral: `surface-raised` with an outline; the others:
/// their subtle wash, icon and title in the tone colour).
pub fn inline_alert<'a, Message>(tone: Tone, title: impl Into<String>) -> InlineAlert<'a, Message> {
    InlineAlert {
        tone,
        title: title.into(),
        description: None,
        icon: None,
        actions: Vec::new(),
        on_close: None,
        banner: false,
    }
}

impl<'a, Message: Clone + 'a> InlineAlert<'a, Message> {
    pub fn description(mut self, d: impl Into<String>) -> Self {
        self.description = Some(d.into());
        self
    }
    /// Another Lucide icon than the tone's default.
    pub fn icon(mut self, name: &'a str) -> Self {
        self.icon = Some(name);
        self
    }
    /// An action under the text: a secondary button first, then ghost ones (or
    /// a Link). Actions that don't fit on one line wrap onto the next.
    pub fn action(mut self, e: impl Into<Element<'a, Message>>) -> Self {
        self.actions.push(e.into());
        self
    }
    /// Dismissible: a ghost `x` icon button at the end.
    pub fn on_close(mut self, m: Message) -> Self {
        self.on_close = Some(m);
        self
    }
    /// The banner form, across the top of a window: no radius, a 1px bottom
    /// edge, centered, one line.
    pub fn banner(mut self) -> Self {
        self.banner = true;
        self
    }
}

impl<'a, Message: Clone + 'a> From<InlineAlert<'a, Message>> for Element<'a, Message> {
    fn from(a: InlineAlert<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let bw = t.shape.border_1;
        let tone = a.tone;
        let title_class = if tone == Tone::Neutral { TextClass::Primary } else { TextClass::Tone(tone) };
        let dismissible = a.on_close.is_some();
        // the close button sits 2px higher and 4px further right than the text
        // (its negative margin in the CSS), so the padding makes room for it
        let lift = if dismissible { s.space_xxs } else { 0.0 };

        let mut body = Column::new().spacing(s.space_xxs).width(Length::Fill);
        body = body.push(apply(text(a.title), Type::BodyStrong).class(title_class));
        if let Some(d) = a.description {
            body = body.push(apply(text(d), Type::Body).class(TextClass::Primary));
        }
        if !a.actions.is_empty() {
            // the actions run on to another line rather than out of the alert
            // when they don't fit (ewe's settings pages, `.ewe-alert__actions
            // { flex-wrap: wrap }` under 480px)
            body = body.push(
                container(Row::with_children(a.actions).spacing(s.space_s).align_y(Alignment::Center).wrap())
                    .padding(Padding { top: s.space_xs, ..Padding::ZERO }),
            );
        }
        let glyph = container(icon(a.icon.unwrap_or(default_icon(tone))).class(TextClass::Tone(tone)))
            .padding(Padding { top: if a.banner { 0.0 } else { bw + lift }, ..Padding::ZERO });
        let body = container(body).padding(Padding { top: if a.banner { 0.0 } else { lift }, ..Padding::ZERO });
        let mut line =
            row![glyph, body].spacing(s.space_s).align_y(if a.banner { Alignment::Center } else { Alignment::Start });
        if let Some(m) = a.on_close {
            line = line.push(icon_button("x", crate::tr!("libewe-dismiss")).size(ControlSize::Sm).on_press(m));
        }
        let side = s.space_s + s.space_xs;
        let pad = Padding {
            top: s.space_s - lift,
            right: if dismissible { side - s.space_xs } else { side },
            bottom: s.space_s,
            left: side,
        };
        if a.banner {
            let fill =
                container(line).padding(pad).width(Length::Fill).class(Container::custom(move |th: &theme::Theme| {
                    let c = th.colors();
                    container::Style {
                        text_color: Some(theme::color(c.text_primary)),
                        background: Some(bg(if tone == Tone::Neutral { c.surface_raised } else { tone.subtle(c) })),
                        ..container::Style::default()
                    }
                }));
            // the bottom edge: `border-subtle` on the neutral banner; the tones
            // keep the 1px but draw it transparent, as the CSS does
            let edge: Element<'a, Message> = if tone == Tone::Neutral {
                rule::horizontal(bw).class(Divider::Subtle).into()
            } else {
                space().height(bw).into()
            };
            column![fill, edge].width(Length::Fill).into()
        } else {
            container(line).padding(pad).width(Length::Fill).class(Container::Alert(tone)).into()
        }
    }
}
