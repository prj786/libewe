//! Popover and the rich Tooltip (`Popover`, `Tooltip` cards).
//!
//! ```ignore
//! use ewe::widget::{button, popover, with_popover, popover_button, tooltip, tip};
//! // the app decides when it is open
//! with_popover(
//!     button("Network").icon("wifi").on_press(Msg::ToggleDetails),
//!     self.details.then(|| popover().title("home-5G").push(kv).action(button("Settings")…)
//!         .on_close(Msg::CloseDetails)),
//! )
//! // or the trigger toggles it by itself
//! popover_button(icon_button("info", "About colors"), popover().text("Semantic colors …"))
//! // a tooltip with a title, a description and a shortcut
//! tooltip(battery, tip("Battery · 72%").description("About 3 h 40 min left."))
//! ```
//!
//! A popover is `surface-raised`, 1px `border-subtle`, `rounded`, `shadow-float`,
//! 12px padding and 12px between sections, 176–400px wide; it opens `space-xs`
//! below its anchor (above when there is no room), with no arrow. Esc, a click
//! outside and the header's close button send `on_close`; a popover with a
//! form sets `close_on_outside_click(false)` and closes only with its buttons
//! or Esc. Focus moves into it when it opens (to the first control after the
//! header), and Tab stays inside it (a `focus::scope`).

use std::time::Duration;

use iced::widget::{column, container, row, space, text, tooltip as iced_tooltip};
use iced::{Alignment, Length, Padding, Pixels};

use crate::focus;
use crate::theme::{self, Container, Text as TextClass, Theme};
use crate::widget::anchor::{Anchored, Content, FocusOnOpen, Placement, Target, Trigger};
use crate::widget::button::{ControlSize, icon_button};
use crate::widget::ellipsis::ellipsis;
use crate::widget::fit::FitColumn;
use crate::widget::kbd;
use crate::{Element, font};

pub use iced::widget::tooltip::Position as TooltipPosition;

// ---------------------------------------------------------------------------
// Popover
// ---------------------------------------------------------------------------

/// A popover card. Build with [`popover`]; show it with [`with_popover`] or
/// [`popover_button`]. As an element it is the card itself.
pub struct Popover<'a, Message> {
    title: Option<String>,
    body: Vec<Element<'a, Message>>,
    actions: Vec<Element<'a, Message>>,
    on_close: Option<Message>,
    close_button: bool,
    close_on_outside_click: bool,
    width: Option<f32>,
    placement: Placement,
}

/// An empty popover.
pub fn popover<'a, Message>() -> Popover<'a, Message> {
    Popover {
        title: None,
        body: Vec::new(),
        actions: Vec::new(),
        on_close: None,
        close_button: true,
        close_on_outside_click: true,
        width: None,
        placement: Placement::Below,
    }
}

impl<'a, Message: Clone + 'a> Popover<'a, Message> {
    /// The header title (13px, weight 600). With [`Popover::on_close`] the
    /// header also gets a close button (see [`Popover::close_button`]).
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }
    /// Body content, `space-s` apart; plain text in it is `text-secondary`.
    pub fn push(mut self, e: impl Into<Element<'a, Message>>) -> Self {
        self.body.push(e.into());
        self
    }
    /// A paragraph of body text (13/18, `text-secondary`).
    pub fn text(self, s: impl Into<String>) -> Self {
        let t = theme::tokens();
        let p = text(s.into()).size(t.size.font_md).line_height(Pixels(t.size.line_md)).font(font::SANS);
        self.push(p)
    }
    /// A footer button, aligned right, `space-s` apart (the primary one last).
    pub fn action(mut self, e: impl Into<Element<'a, Message>>) -> Self {
        self.actions.push(e.into());
        self
    }
    /// What Esc, a click outside and the close button send.
    pub fn on_close(mut self, message: Message) -> Self {
        self.on_close = Some(message);
        self
    }
    /// Show the ghost `x` in the header (default true; needs
    /// [`Popover::on_close`]).
    pub fn close_button(mut self, show: bool) -> Self {
        self.close_button = show;
        self
    }
    /// Whether a click outside closes it (default true). Popovers with a form
    /// set false: only their buttons and Esc close them.
    pub fn close_on_outside_click(mut self, close: bool) -> Self {
        self.close_on_outside_click = close;
        self
    }
    /// A fixed width (176–400px). Without one it fits its content.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }
    /// Open above or to a side instead of below.
    pub fn placement(mut self, placement: Placement) -> Self {
        self.placement = placement;
        self
    }

    fn card(self) -> Element<'a, Message> {
        let t = theme::tokens();
        let s = &t.size;
        let gap = s.space_s + s.space_xs;
        let mut children: Vec<Element<'a, Message>> = Vec::new();
        let close = self.on_close.clone().filter(|_| self.close_button);
        if self.title.is_some() || close.is_some() {
            let mut head = row![
                ellipsis(self.title.unwrap_or_default())
                    .size(s.font_md)
                    .line_height(Pixels(s.line_md))
                    .font(font::sans(iced::font::Weight::Semibold))
                    .width(Length::Fill)
                    .class(TextClass::Primary)
            ]
            .spacing(s.space_s)
            .align_y(Alignment::Center);
            if let Some(m) = close {
                head = head.push(icon_button("x", "Close").size(ControlSize::Sm).on_press(m));
            }
            children.push(head.into());
        }
        if !self.body.is_empty() {
            children.push(
                container(column(self.body).spacing(s.space_s).width(Length::Fill))
                    .width(Length::Fill)
                    .class(Container::custom(|theme: &Theme| container::Style {
                        text_color: Some(theme::color(theme.colors().text_secondary)),
                        ..container::Style::default()
                    }))
                    .into(),
            );
        }
        if !self.actions.is_empty() {
            let mut foot = row![space().width(Length::Fill)].spacing(s.space_s).align_y(Alignment::Center);
            for a in self.actions {
                foot = foot.push(a);
            }
            children.push(foot.into());
        }
        let (min, max) = match self.width {
            Some(w) => (w, w),
            None => (6.0 * s.control_md + s.space_s, s.panel_md),
        };
        let card = FitColumn::new(children).padding(gap).spacing(gap).width_range(min, max).surface(Container::Popover);
        // Tab and Shift+Tab stay inside an open popover
        focus::scope(Element::from(card)).into()
    }
}

impl<'a, Message: Clone + 'a> From<Popover<'a, Message>> for Element<'a, Message> {
    fn from(p: Popover<'a, Message>) -> Self {
        p.card()
    }
}

/// `anchor` with a popover the app opens and closes: `Some(popover)` shows it
/// next to the anchor, `None` hides it. Esc and (unless
/// `close_on_outside_click(false)`) a click outside send the popover's `on_close`.
pub fn with_popover<'a, Message: Clone + 'a>(
    anchor: impl Into<Element<'a, Message>>,
    popover: Option<Popover<'a, Message>>,
) -> Element<'a, Message> {
    let (placement, outside, on_close) = match &popover {
        Some(p) => (p.placement, p.close_on_outside_click, p.on_close.clone()),
        None => (Placement::Below, true, None),
    };
    let open = popover.is_some();
    let mut a = Anchored::new(Target::Plain(anchor.into()), popover.map(|p| Content::Plain(p.card())));
    a.controlled = Some(open);
    a.on_close = on_close;
    a.placement = placement;
    a.close_on_outside_click = outside;
    a.focus_on_open = FocusOnOpen::Always;
    a.into()
}

/// A trigger that opens and closes `popover` by itself (an info button, a
/// details button). Esc, a click outside and any message from inside the
/// popover close it.
pub fn popover_button<'a, Message: Clone + 'a>(
    trigger: impl Into<Trigger<'a>>,
    popover: Popover<'a, Message>,
) -> Element<'a, Message> {
    let placement = popover.placement;
    let outside = popover.close_on_outside_click;
    let on_close = popover.on_close.clone();
    let mut a = Anchored::new(Target::Toggle(trigger.into().0), Some(Content::Plain(popover.card())));
    a.on_close = on_close;
    a.placement = placement;
    a.close_on_outside_click = outside;
    a.close_on_message = true;
    a.focus_on_open = FocusOnOpen::Always;
    a.into()
}

// ---------------------------------------------------------------------------
// Tooltip
// ---------------------------------------------------------------------------

/// What a tooltip says: a label, or a title and a description, and a
/// shortcut. Build with [`tip`]; as an element it is the tooltip card.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tip {
    label: String,
    description: Option<String>,
    shortcut: Vec<String>,
}

/// A tooltip's text: a few words, sentence case, no period.
pub fn tip(label: impl Into<String>) -> Tip {
    Tip { label: label.into(), description: None, shortcut: Vec::new() }
}

impl Tip {
    /// The two-line form: the label becomes a weight-500 title over this
    /// description in `text-secondary` (bar modules that summarize a state).
    pub fn description(mut self, d: impl Into<String>) -> Self {
        self.description = Some(d.into());
        self
    }
    /// The shortcut, `space-s` after the text ("Super", "N").
    pub fn shortcut<S: Into<String>>(mut self, keys: impl IntoIterator<Item = S>) -> Self {
        self.shortcut = keys.into_iter().map(Into::into).collect();
        self
    }
}

impl From<&str> for Tip {
    fn from(s: &str) -> Self {
        tip(s)
    }
}

impl From<String> for Tip {
    fn from(s: String) -> Self {
        tip(s)
    }
}

impl<'a, Message: 'a> From<Tip> for Element<'a, Message> {
    fn from(t: Tip) -> Self {
        let tk = theme::tokens();
        let s = &tk.size;
        let line = |content: String, weight: iced::font::Weight| {
            text(content).size(s.font_s).line_height(Pixels(s.line_s)).font(font::sans(weight))
        };
        let max = 8.0 * s.control_md + s.space_md;
        let (content, padding): (Element<'a, Message>, Padding) = match t.description {
            Some(d) => (
                column![
                    line(t.label, iced::font::Weight::Medium),
                    line(d, iced::font::Weight::Normal).class(TextClass::Secondary),
                ]
                .spacing(s.space_xxs)
                .into(),
                Padding::from([s.space_xs, s.space_s]),
            ),
            None => {
                let mut r = row![line(t.label, iced::font::Weight::Normal)].spacing(s.space_s).align_y(Alignment::Center);
                if !t.shortcut.is_empty() {
                    r = r.push(kbd::kbd(t.shortcut.iter().cloned()));
                }
                (r.into(), Padding::from([s.space_xxs, s.space_s]))
            }
        };
        container(content).padding(padding).max_width(max).class(Container::Tooltip).into()
    }
}

/// Content with a rich tooltip. Build with [`tooltip`].
pub struct Tooltip<'a, Message> {
    content: Element<'a, Message>,
    tip: Tip,
    position: TooltipPosition,
    delay: Duration,
}

/// Show `tip` `space-xs` from `content`, centred on it, after 500ms of hover
/// (the card's delay). For a plain label on an icon button, `icon_button`
/// already has one.
pub fn tooltip<'a, Message>(content: impl Into<Element<'a, Message>>, tip: impl Into<Tip>) -> Tooltip<'a, Message> {
    Tooltip {
        content: content.into(),
        tip: tip.into(),
        position: TooltipPosition::Bottom,
        delay: Duration::from_millis(500),
    }
}

impl<'a, Message> Tooltip<'a, Message> {
    /// Below (the default), above (bottom bars), or to a side.
    pub fn position(mut self, position: TooltipPosition) -> Self {
        self.position = position;
        self
    }
    /// The hover delay (`Duration::ZERO` shows it at once).
    pub fn delay(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }
}

impl<'a, Message: 'a> From<Tooltip<'a, Message>> for Element<'a, Message> {
    fn from(t: Tooltip<'a, Message>) -> Self {
        let tk = theme::tokens();
        // iced adds `padding` both to the gap and inside the window edges: one
        // `space-xs` gives both distances of the card
        iced_tooltip(t.content, Element::from(t.tip), t.position)
            .gap(0)
            .padding(tk.size.space_xs)
            .delay(t.delay)
            .snap_within_viewport(true)
            .into()
    }
}
