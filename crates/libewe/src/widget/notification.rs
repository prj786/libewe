//! A desktop notification (`Notification` card): the banner in the corner and
//! the card in Quick settings' list — drawn as ewe's shell draws it
//! (`Notifications.qml`).
//!
//! `panel-sm` wide (360px), `surface-raised`, 1px `border-subtle`, `rounded`,
//! `shadow-float`; `space-s` padding on top and `space-s + space-xs` on the
//! sides and bottom, `space-s` between its parts:
//!
//! 1. Header (`control-sm` tall, `space-xs` apart): the app icon filling a
//!    16px `slight` tile on `surface-hover`, the app's name (`caption`,
//!    weight 500, `text-secondary`, truncated), "· time" (`caption`,
//!    `text-muted`) — from the phone, a phone chip (the `smartphone` glyph at
//!    `icon-sm` and the phone's name, `text-muted`) — and, for a group, the
//!    count in a solid accent Badge. The close button (`control-sm`,
//!    `primary`, an `x` at `icon-sm`) shows while the pointer is over the
//!    card, `space-xs` into the right padding.
//! 2. Title (13px weight 500 `text-primary`, one line; critical: `danger`
//!    behind a `triangle-alert` at `icon-md`), body (13px `text-secondary`,
//!    at most three lines, then "…"), `space-xxs` apart; a 48px picture on
//!    the right (`media`, `primary` radius, `space-s + space-xs` from the
//!    words). Text keeps the face's own line ([`font::natural_line`]), as
//!    the shell's `Text` does: 17px for 13px text.
//! 3. A Progress bar with its value, or up to two sm buttons that share the
//!    width (secondary, then ghost), and the inline reply (a Text field md
//!    and a send Icon button md, `accent-text` once there is something to
//!    send).
//!
//! Variants: critical (a `danger` edge), from your phone (an `accent` edge,
//! the phone chip, no picture), grouped: the newest card over two
//! `surface-raised` layers that peek out `space-xs` and `2 × space-xs` below
//! it (`space-md` tall, inset `space-s` and `space-md`), and "N more from
//! App" (`caption`, `text-muted`) centred `space-s + space-xs` under the card.
//! A click on the card sends `on_press` (open the app).

use iced::widget::{Stack, button as iced_button, column, container, hover, mouse_area, row, text};
use iced::{Alignment, Length, Padding, Pixels, Shadow};

use crate::icon::{IconSize, icon};
use crate::theme::{self, Button as BtnClass, Container, Text as TextClass, Theme, Tone};
use crate::widget::badge::badge_count;
use crate::widget::button::{button, icon_button};
use crate::widget::ellipsis::{Ellipsis, ellipsis};
use crate::widget::paint::clipped;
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
    reply_placeholder: Option<String>,
    on_close: Option<Message>,
    on_press: Option<Message>,
    flat: bool,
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
        reply_placeholder: None,
        on_close: None,
        on_press: None,
        flat: false,
    }
}

impl<'a, Message: Clone + 'a> Notification<'a, Message> {
    /// The app's icon, filling the 16px header tile (its picture:
    /// `app_icon(id).px(..)`, or a glyph). Without one the tile shows a bell —
    /// or, from the phone, the `smartphone` glyph.
    pub fn app_icon(mut self, icon: impl Into<Element<'a, Message>>) -> Self {
        self.app_icon = Some(icon.into());
        self
    }

    /// The details (at most three lines).
    pub fn body(mut self, body: impl Into<String>) -> Self {
        self.body = Some(body.into());
        self
    }

    /// When ("now", "2 min ago").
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

    /// This many more from the same app are behind it (the header's Badge
    /// counts them all).
    pub fn group(mut self, more: u32) -> Self {
        self.group = (more > 0).then_some(more);
        self
    }

    /// The inline reply: what is typed, what typing sends (`on_input`), and
    /// Enter or the send button (`on_submit`, once something is typed).
    pub fn reply(
        mut self,
        value: impl Into<String>,
        on_input: impl Fn(String) -> Message + 'a,
        on_submit: Message,
    ) -> Self {
        self.reply = Some((value.into(), Box::new(on_input), Some(on_submit)));
        self
    }

    /// The reply field's placeholder (the app's own, "Reply to Ana"; default
    /// "Reply").
    pub fn reply_placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.reply_placeholder = Some(placeholder.into()).filter(|p| !p.is_empty());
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

    /// The card in a list (`Notification center` card, Quick settings): a
    /// flat card — `surface-overlay`, no shadow, `surface-hover` under the
    /// pointer ([`theme::Button::NotificationFlat`]) — as wide as its list,
    /// `space-xs` between the header and the rest; a group's two layers
    /// peek out below it and "N more from App" sits under them.
    pub fn flat(mut self) -> Self {
        self.flat = true;
        self
    }
}

/// `content` at `size` px and `weight` on one line of the face's own height,
/// truncated with "…".
fn line(content: String, size: f32, weight: u16, ink: TextClass) -> Ellipsis {
    ellipsis(content)
        .size(size)
        .line_height(Pixels(font::natural_line(size)))
        .font(font::sans(font::weight(weight)))
        .class(ink)
}

/// The send button: `accent-text` once there is something to send,
/// `text-disabled` before; `surface-hover` and `text-primary` under the
/// pointer (the shell's `QsIconButton` md).
fn send_button<'a, Message: Clone + 'a>(on_press: Option<Message>) -> Element<'a, Message> {
    let s = theme::tokens().size;
    let can = on_press.is_some();
    let glyph = container(icon("send").px(s.icon_md)).center(Length::Fill);
    iced_button(glyph)
        .padding(0)
        .width(s.control_md)
        .height(s.control_md)
        .class(BtnClass::custom(move |theme: &Theme, status| {
            let tk = theme.tokens();
            let c = &tk.color;
            let hovered = can && matches!(status, iced_button::Status::Hovered | iced_button::Status::Pressed);
            let ink = if hovered {
                c.text_primary
            } else if can {
                c.accent_text
            } else {
                c.text_disabled
            };
            iced_button::Style {
                background: hovered.then(|| theme::bg(c.surface_hover)),
                text_color: theme::color(ink),
                border: theme::rounded(tk.shape.primary),
                shadow: Shadow::default(),
                snap: true,
            }
        }))
        .on_press_maybe(on_press)
        .into()
}

impl<'a, Message: Clone + 'a> From<Notification<'a, Message>> for Element<'a, Message> {
    fn from(n: Notification<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let critical = n.urgency == Urgency::Critical;
        let width = s.panel_sm;
        let caption = s.font_xs;

        // 1. header: tile, app, "· time", phone chip, count
        let glyph: Element<'a, Message> = match (n.app_icon, &n.phone) {
            (Some(e), _) => e,
            (None, Some(_)) => icon("smartphone").px(s.icon_sm).into(),
            (None, None) => icon("bell").size(IconSize::Xs).into(),
        };
        // a picture that covers the tile is cut to it (an image ignores `clip`)
        let tile = container(clipped(glyph))
            .center(s.icon_md)
            .clip(true)
            .class(Container::fill_rounded(t.color.surface_hover, t.shape.slight));
        // the row stops at the close button; the name never takes its last
        // `icon-3xl`
        let head_width = width - 2.0 * (s.space_s + s.space_xs) - s.control_sm;
        let app = container(line(n.app.clone(), caption, 500, TextClass::Secondary)).max_width(head_width - s.icon_3xl);
        let mut head = row![tile, app].spacing(s.space_xs).align_y(Alignment::Center);
        if let Some(time) = n.time {
            head = head.push(line(format!("· {time}"), caption, 400, TextClass::Muted));
        }
        if let Some(phone) = &n.phone {
            let chip = head_width - s.icon_md - 2.0 * s.icon_3xl;
            head = head.push(
                row![
                    icon("smartphone").px(s.icon_sm).class(TextClass::Muted),
                    container(line(phone.clone(), caption, 400, TextClass::Muted))
                        .max_width((chip - s.icon_sm - s.space_xxs).max(0.0)),
                ]
                .spacing(s.space_xxs)
                .align_y(Alignment::Center),
            );
        }
        if let Some(more) = n.group {
            head = head.push(badge_count(more + 1).tone(Tone::Accent).solid());
        }
        let head = container(head).height(s.control_sm).center_y(s.control_sm).width(Length::Fill);

        // 2. title, body, picture
        let title_ink = if critical { TextClass::Tone(Tone::Danger) } else { TextClass::Primary };
        let mut title = row![].spacing(s.space_xs).align_y(Alignment::Center);
        if critical {
            title = title.push(icon("triangle-alert").size(IconSize::Md).class(title_ink));
        }
        title = title.push(line(n.title, s.font_md, 500, title_ink).width(Length::Fill));
        let mut words = column![title].spacing(s.space_xxs).width(Length::Fill);
        if let Some(b) = n.body.filter(|b| !b.is_empty()) {
            words = words.push(line(b, s.font_md, 400, TextClass::Secondary).lines(3).width(Length::Fill));
        }
        let mut main = row![words].spacing(s.space_s + s.space_xs).align_y(Alignment::Start);
        if n.phone.is_none()
            && let Some(m) = n.media
        {
            main = main.push(
                container(clipped(m))
                    .width(s.icon_3xl)
                    .height(s.icon_3xl)
                    .clip(true)
                    .class(Container::fill_rounded(t.color.surface_hover, t.shape.primary)),
            );
        }

        let mut card = column![head, main].spacing(if n.flat { s.space_xs } else { s.space_s });

        // 3. progress, actions, the reply
        if let Some(f) = n.progress {
            let pct = (f.clamp(0.0, 1.0) * 100.0).round();
            card = card.push(
                row![
                    progress(pct).width(Length::Fill),
                    text(format!("{pct}%"))
                        .size(caption)
                        .line_height(Pixels(font::natural_line(caption)))
                        .class(TextClass::Secondary)
                ]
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
            let can_send = !value.trim().is_empty();
            let placeholder = n.reply_placeholder.unwrap_or_else(|| tr!("libewe-notification-reply"));
            let send = on_submit.filter(|_| can_send);
            let field = text_field(placeholder, value).padding_x(s.space_s + s.space_xs).on_input(on_input);
            let field = match send.clone() {
                Some(m) => field.on_submit(m),
                None => field,
            };
            card = card.push(
                row![field.width(Length::Fill), send_button(send)].spacing(s.space_xs).align_y(Alignment::Center),
            );
        }
        if n.flat {
            return flat_card(
                n.app,
                card,
                n.urgency == Urgency::Critical,
                n.phone.is_some(),
                n.group,
                n.on_press,
                n.on_close,
            );
        }

        let boxed = container(card)
            .padding(Padding {
                top: s.space_s,
                right: s.space_s + s.space_xs,
                bottom: s.space_s + s.space_xs,
                left: s.space_s + s.space_xs,
            })
            .width(width)
            .class(Container::Notification { critical, phone: n.phone.is_some() });
        let pressable: Element<'a, Message> = match n.on_press {
            Some(m) => mouse_area(boxed).on_press(m).interaction(iced::mouse::Interaction::Pointer).into(),
            None => boxed.into(),
        };
        // the close button shows while the pointer is over the card, at the
        // end of the header row, `space-xs` into the padding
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
        let Some(more) = n.group else { return card };

        // grouped: two layers peek out under the card, "N more from App" below
        let more_line = font::natural_line(caption);
        let below = s.space_s + s.space_xs + more_line + s.space_xs;
        let words = text(tr!("libewe-notification-more", count = more, app = n.app.as_str()))
            .size(caption)
            .line_height(Pixels(more_line))
            .class(TextClass::Muted);
        let base = column![card, words].spacing(s.space_s + s.space_xs).align_x(Alignment::Center).width(width);
        let base = container(base).padding(Padding { bottom: s.space_xs, ..Padding::ZERO });
        // a layer `space-md` tall, inset `inset` each side, its bottom `peek`
        // under the card's
        let layer = |inset: f32, peek: f32| -> Element<'a, Message> {
            let strip = container(crate::widget::space().width(Length::Fill).height(s.space_md)).class(Container::Card);
            container(container(strip).width(width - 2.0 * inset))
                .width(Length::Fill)
                .height(Length::Fill)
                .align_bottom(Length::Fill)
                .center_x(Length::Fill)
                .padding(Padding { bottom: below - peek, ..Padding::ZERO })
                .into()
        };
        let mut stack = Stack::new().push(base).push_under(layer(s.space_s, s.space_xs));
        if more > 1 {
            stack = stack.push_under(layer(s.space_md, 2.0 * s.space_xs));
        }
        stack.into()
    }
}

/// The flat card ([`Notification::flat`]): the pressable box, the close
/// button over its header while the pointer is on it, a group's layers and
/// its "N more from App".
fn flat_card<'a, Message: Clone + 'a>(
    app: String,
    card: iced::widget::Column<'a, Message, crate::Theme>,
    critical: bool,
    phone: bool,
    group: Option<u32>,
    on_press: Option<Message>,
    on_close: Option<Message>,
) -> Element<'a, Message> {
    let t = theme::tokens();
    let s = &t.size;
    let boxed = iced::widget::button(card.width(Length::Fill))
        .padding(Padding {
            top: s.space_s,
            right: s.space_s + s.space_xs,
            bottom: s.space_s + s.space_xs,
            left: s.space_s + s.space_xs,
        })
        .width(Length::Fill)
        .on_press_maybe(on_press)
        .class(theme::Button::NotificationFlat { critical, phone });
    let card: Element<'a, Message> = match on_close {
        Some(m) => {
            let close = icon_button("x", tr!("libewe-close")).size(ControlSize::Sm).on_press(m);
            let at = container(close)
                .padding(Padding { top: s.space_s, right: s.space_s, ..Padding::ZERO })
                .align_right(Length::Fill);
            hover(boxed, at)
        }
        None => boxed.into(),
    };
    let Some(more) = group else { return card };
    // the stack: one layer (two when three or more) peeking `space-xs` out
    // below the card, each `space-s` narrower on both sides
    let band = s.space_xs;
    let layer = |inset: f32| -> Element<'a, Message> {
        let strip = container(crate::widget::space().width(Length::Fill).height(band)).class(Container::custom(
            move |th: &crate::Theme| {
                let c = th.colors();
                let r = th.tokens().shape.rounded.min(band);
                iced::widget::container::Style {
                    background: Some(theme::bg(c.surface_overlay)),
                    border: iced::Border {
                        color: theme::color(c.border_subtle),
                        width: th.tokens().shape.border_1,
                        radius: iced::border::Radius { top_left: 0.0, top_right: 0.0, bottom_right: r, bottom_left: r },
                    },
                    ..iced::widget::container::Style::default()
                }
            },
        ));
        container(strip).padding([0.0, inset]).width(Length::Fill).into()
    };
    let layers = if more >= 2 { 2.0 } else { 1.0 };
    let mut col = column![card, layer(s.space_s)].width(Length::Fill);
    if more >= 2 {
        col = col.push(layer(s.space_md));
    }
    let words = text(tr!("libewe-notification-more", count = more, app = app.as_str()))
        .size(s.font_xs)
        .line_height(iced::widget::text::LineHeight::Absolute(s.line_xs.into()))
        .class(TextClass::Muted);
    col.push(container(words).padding(Padding {
        top: 2.0 * s.space_xs + s.space_s - layers * s.space_xs,
        left: s.space_s,
        ..Padding::ZERO
    }))
    .into()
}
