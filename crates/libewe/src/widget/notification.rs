//! A desktop notification (`Notification` card): the banner in the corner and
//! the card in Quick settings' list.
//!
//! 360px wide (`11 × control-lg + space-s`), `surface-raised`, 1px
//! `border-subtle`, `rounded`, `shadow-float`; `space-s` padding on top and
//! `space-s + space-xs` on the sides and bottom, `space-s` between its parts:
//!
//! 1. Header (`control-sm` tall, `caption` in `text-muted`): the app icon in a
//!    16px `slight` tile, the app's name (weight 500, `text-secondary`), a dot
//!    and the time — and, from the phone, a phone chip (`smartphone` and the
//!    phone's name). The close button (a ghost sm Icon button) shows while
//!    the pointer is over the card.
//! 2. Title (13px weight 500 `text-primary`; critical: `danger` with
//!    `triangle-alert`) and body (13px `text-secondary`); a 48px picture on
//!    the right (`media`).
//! 3. A Progress bar with its value, or up to two sm buttons that share the
//!    width (secondary, then ghost), or the inline reply (a Text field and a
//!    send Icon button).
//!
//! Variants: critical (a `danger` edge), from your phone (an `accent` edge,
//! the phone chip, no picture), grouped ("N more from App" under it, two 4px
//! layers below). A click on the card sends `on_press` (open the app).

use iced::widget::{column, container, hover, mouse_area, row, text};
use iced::{Alignment, Length, Padding};

use crate::icon::{IconSize, icon};
use crate::theme::{self, Container, Text as TextClass, Tone};
use crate::widget::button::{button, icon_button};
use crate::widget::progress::progress;
use crate::widget::size::ControlSize;
use crate::widget::text_field::text_field;
use crate::{Element, font, tr};

/// How urgent a notification is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Urgency {
    /// Low.
    Low,
    /// Normal (the default).
    #[default]
    Normal,
    /// Critical: stays until dismissed; a `danger` edge and title.
    Critical,
}

/// The inline reply: what is typed, what typing sends, what Enter sends.
type Reply<'a, Message> = (String, Box<dyn Fn(String) -> Message + 'a>, Option<Message>);

/// A notification. Build with [`notification`].
pub struct Notification<'a, Message> {
    app: String,
    app_icon: Option<Element<'a, Message>>,
    title: String,
    body: Option<String>,
    time: Option<String>,
    media: Option<Element<'a, Message>>,
    progress: Option<f32>,
    actions: Vec<(String, Message)>,
    urgency: Urgency,
    phone: Option<String>,
    group: Option<u32>,
    reply: Option<Reply<'a, Message>>,
    on_close: Option<Message>,
    on_press: Option<Message>,
}

/// A notification from `app` (its name) with a title — the key fact
/// ("Download complete").
pub fn notification<'a, Message>(app: impl Into<String>, title: impl Into<String>) -> Notification<'a, Message> {
    Notification {
        app: app.into(),
        app_icon: None,
        title: title.into(),
        body: None,
        time: None,
        media: None,
        progress: None,
        actions: Vec::new(),
        urgency: Urgency::Normal,
        phone: None,
        group: None,
        reply: None,
        on_close: None,
        on_press: None,
    }
}

impl<'a, Message: Clone + 'a> Notification<'a, Message> {
    /// The app's icon (a glyph, or its picture: `app_icon(id).px(..)`), drawn
    /// in the 16px header tile.
    pub fn app_icon(mut self, icon: impl Into<Element<'a, Message>>) -> Self {
        self.app_icon = Some(icon.into());
        self
    }

    /// The details.
    pub fn body(mut self, body: impl Into<String>) -> Self {
        self.body = Some(body.into());
        self
    }

    /// When ("now", "2 min").
    pub fn time(mut self, time: impl Into<String>) -> Self {
        self.time = Some(time.into());
        self
    }

    /// A 48px picture on the right (album art, a photo).
    pub fn media(mut self, picture: impl Into<Element<'a, Message>>) -> Self {
        self.media = Some(picture.into());
        self
    }

    /// A Progress bar at this fraction (0–1), instead of actions.
    pub fn progress(mut self, fraction: f32) -> Self {
        self.progress = Some(fraction);
        self
    }

    /// An action button (two at most; the first is secondary, the second ghost).
    pub fn action(mut self, label: impl Into<String>, message: Message) -> Self {
        if self.actions.len() < 2 {
            self.actions.push((label.into(), message));
        }
        self
    }

    /// How urgent it is.
    pub fn urgency(mut self, urgency: Urgency) -> Self {
        self.urgency = urgency;
        self
    }

    /// From the paired phone of that name.
    pub fn phone(mut self, phone: impl Into<String>) -> Self {
        self.phone = Some(phone.into());
        self
    }

    /// This many more from the same app are behind it.
    pub fn group(mut self, more: u32) -> Self {
        self.group = (more > 0).then_some(more);
        self
    }

    /// The inline reply: what is typed, what typing sends (`on_input`), and
    /// Enter or the send button (`on_submit`).
    pub fn reply(
        mut self,
        value: impl Into<String>,
        on_input: impl Fn(String) -> Message + 'a,
        on_submit: Message,
    ) -> Self {
        self.reply = Some((value.into(), Box::new(on_input), Some(on_submit)));
        self
    }

    /// The close button.
    pub fn on_close(mut self, message: Message) -> Self {
        self.on_close = Some(message);
        self
    }

    /// A click on the card (open the app).
    pub fn on_press(mut self, message: Message) -> Self {
        self.on_press = Some(message);
        self
    }
}

impl<'a, Message: Clone + 'a> From<Notification<'a, Message>> for Element<'a, Message> {
    fn from(n: Notification<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let critical = n.urgency == Urgency::Critical;
        let small = |content: String, ink: TextClass| {
            text(content)
                .size(s.font_xs)
                .line_height(iced::widget::text::LineHeight::Absolute(s.line_xs.into()))
                .class(ink)
        };

        // 1. header
        let glyph: Element<'a, Message> = n.app_icon.unwrap_or_else(|| icon("bell").size(IconSize::Xs).into());
        let tile =
            container(glyph).center(s.icon_md).class(Container::fill_rounded(t.color.surface_hover, t.shape.slight));
        let mut head = row![
            tile,
            text(n.app.clone()).size(s.font_xs).font(font::sans(font::weight(500))).class(TextClass::Secondary)
        ]
        .spacing(s.space_xs)
        .align_y(Alignment::Center);
        if let Some(time) = n.time {
            head = head.push(small("·".into(), TextClass::Muted)).push(small(time, TextClass::Muted));
        }
        if let Some(phone) = &n.phone {
            head = head.push(
                row![
                    icon("smartphone").size(IconSize::Xs).class(TextClass::Muted),
                    small(phone.clone(), TextClass::Muted)
                ]
                .spacing(s.space_xxs)
                .align_y(Alignment::Center),
            );
        }
        let head = container(head).height(s.control_sm).center_y(s.control_sm).width(Length::Fill);

        // 2. title, body, picture
        let title_ink = if critical { TextClass::Tone(Tone::Danger) } else { TextClass::Primary };
        let mut title = row![].spacing(s.space_xs).align_y(Alignment::Center);
        if critical {
            title = title.push(icon("triangle-alert").size(IconSize::Md).class(title_ink));
        }
        title = title.push(
            text(n.title)
                .size(s.font_md)
                .line_height(iced::widget::text::LineHeight::Absolute(s.line_md.into()))
                .font(font::sans(font::weight(500)))
                .class(title_ink),
        );
        let mut words = column![title].spacing(s.space_xxs).width(Length::Fill);
        if let Some(b) = n.body {
            words = words.push(
                text(b)
                    .size(s.font_md)
                    .line_height(iced::widget::text::LineHeight::Absolute(s.line_md.into()))
                    .class(TextClass::Secondary),
            );
        }
        let mut main = row![words].spacing(s.space_s + s.space_xs).align_y(Alignment::Start);
        if n.phone.is_none()
            && let Some(m) = n.media
        {
            main = main.push(container(m).width(s.icon_3xl).height(s.icon_3xl).clip(true));
        }

        let mut card = column![head, main].spacing(s.space_s);

        // 3. progress, actions or the reply
        if let Some(f) = n.progress {
            let pct = (f.clamp(0.0, 1.0) * 100.0).round();
            card = card.push(
                row![progress(pct).width(Length::Fill), small(format!("{pct}%"), TextClass::Secondary)]
                    .spacing(s.space_s)
                    .align_y(Alignment::Center),
            );
        } else if !n.actions.is_empty() {
            let buttons = n.actions.into_iter().enumerate().map(|(i, (label, m))| {
                let b = button(label).size(ControlSize::Sm).width(Length::Fill).on_press(m);
                if i == 0 { b.into() } else { b.ghost().into() }
            });
            card = card.push(row(buttons).spacing(s.space_s));
        }
        if let Some((value, on_input, on_submit)) = n.reply {
            let field = text_field(tr!("libewe-notification-reply"), value).on_input(on_input);
            let field = match on_submit.clone() {
                Some(m) => field.on_submit(m),
                None => field,
            };
            let send = icon_button("send", tr!("libewe-notification-send")).on_press_maybe(on_submit);
            card = card.push(row![field.width(Length::Fill), send].spacing(s.space_xs).align_y(Alignment::Center));
        }
        if let Some(more) = n.group {
            card =
                card.push(small(tr!("libewe-notification-more", count = more, app = n.app.as_str()), TextClass::Muted));
        }

        let boxed = container(card)
            .padding(Padding {
                top: s.space_s,
                right: s.space_s + s.space_xs,
                bottom: s.space_s + s.space_xs,
                left: s.space_s + s.space_xs,
            })
            .width(11.0 * s.control_lg + s.space_s)
            .class(Container::Notification { critical, phone: n.phone.is_some() });
        let pressable: Element<'a, Message> = match n.on_press {
            Some(m) => mouse_area(boxed).on_press(m).interaction(iced::mouse::Interaction::Pointer).into(),
            None => boxed.into(),
        };
        // the close button shows while the pointer is over the card, at the
        // end of the header row
        let card: Element<'a, Message> = match n.on_close {
            Some(m) => {
                let close = icon_button("x", tr!("libewe-close")).size(ControlSize::Sm).on_press(m);
                let at = container(close)
                    .padding(Padding { top: s.space_s, right: s.space_s, ..Padding::ZERO })
                    .align_right(Length::Fill);
                hover(pressable, at)
            }
            None => pressable,
        };
        match n.group {
            Some(_) => {
                // two layers behind it, each 4px deeper and narrower
                let layer = |inset: f32| {
                    let strip = container(crate::widget::space().width(Length::Fill).height(s.space_xs)).class(
                        Container::fill_rounded(
                            t.color.border_subtle,
                            iced::border::Radius {
                                top_left: 0.0,
                                top_right: 0.0,
                                bottom_right: t.shape.rounded,
                                bottom_left: t.shape.rounded,
                            },
                        ),
                    );
                    container(strip).padding([0.0, inset]).width(11.0 * s.control_lg + s.space_s)
                };
                column![card, layer(s.space_s), layer(s.space_md)].align_x(Alignment::Center).into()
            }
            None => card,
        }
    }
}
