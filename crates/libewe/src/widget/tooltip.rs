//! Tooltip (`Tooltip` card): one tooltip for everything — a plain label, or a
//! title with a description, and a shortcut.
//!
//! ```ignore
//! use ewe::widget::{tooltip, tip};
//! tooltip(wifi_button, "Wi-Fi: home")                       // a label (a &str or String is a Tip)
//! tooltip(launcher, tip("Open launcher").shortcut(["Super", "Space"]))
//! tooltip(battery, tip("Battery · 72%").description("About 3 h 40 min left."))
//! ```
//!
//! `surface-overlay`, 1px `border-subtle`, `slight` radius, `shadow-sm`; 12/16
//! text with `space-xxs`/`space-s` padding (`space-xs`/`space-s` for the two-line
//! form); `space-xs` from its control, below it by default; after 500 ms of
//! hover. An Icon button carries one by itself: its label is its name.
//!
//! In a shell (`ewe::shell`, feature `shell`) the same call opens the tip as
//! a popup surface of its own against the hovered widget — under a top bar,
//! over a bottom one, never over the widget, with no grab — since a surface
//! is only as tall as its content (`ewe::shell::tooltip`); `position` is
//! the runtime's choice there.

use std::time::Duration;

use iced::widget::{column, container, row, text, tooltip as iced_tooltip};
use iced::{Alignment, Padding, Pixels};

use crate::theme::{self, Container, Text as TextClass};
use crate::widget::kbd;
use crate::{Element, font};

pub use iced::widget::tooltip::Position as TooltipPosition;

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
                let mut r =
                    row![line(t.label, iced::font::Weight::Normal)].spacing(s.space_s).align_y(Alignment::Center);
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
        #[cfg(feature = "shell")]
        if crate::shell::tooltips_active() {
            return crate::shell::ShellTip::new(t.content, t.tip, t.delay).into();
        }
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
