//! Link (`design/system/components/Link`): takes people to another page, app
//! or website. Actions that change something are Buttons.
//!
//! ```ignore
//! use ewe::widget::{link, link_span, rich_text};
//! link("Choose a provider").on_press(Msg::Providers)
//! link("Learn more").next().on_press(Msg::Docs)              // trailing arrow-right
//! link("Open in browser").external().on_press(Msg::Open(url)) // trailing external-link
//! link("Quiet link").quiet().on_press(Msg::Details)            // inside dense text
//! // inside running text: a span of a rich_text, underlined on hover
//! rich_text![span("Your data syncs through your own Nextcloud. "), link_span("Choose a provider", Msg::Providers)]
//!     .on_link_click(|m| m)
//! ```
//!
//! Write where it goes ("Choose a provider"), never "click here"; links that
//! open a browser say so.

use iced::widget::text::Span;
use iced::widget::{button as iced_button, row, span, text};
use iced::{Alignment, Pixels};

use crate::focus::{Ring, focusable};
use crate::icon::icon;
use crate::theme::{self, Button as BtnClass, Theme, color};
use crate::widget::paint::underline;
use crate::{Element, font};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Trail {
    #[default]
    None,
    Next,
    External,
}

/// A standalone link. Build with [`link`].
pub struct Link<'a, Message> {
    label: String,
    quiet: bool,
    trail: Trail,
    icon: Option<&'a str>,
    on_press: Option<Message>,
}

/// A link: `accent-text`, weight 500, no underline at rest; a 1px underline on hover.
pub fn link<'a, Message>(label: impl Into<String>) -> Link<'a, Message> {
    Link { label: label.into(), quiet: false, trail: Trail::None, icon: None, on_press: None }
}

impl<'a, Message: Clone + 'a> Link<'a, Message> {
    /// `text-secondary` with a `border-strong` underline, for links in dense text.
    pub fn quiet(mut self) -> Self {
        self.quiet = true;
        self
    }
    /// A trailing `arrow-right`: it goes to the next page.
    pub fn next(mut self) -> Self {
        self.trail = Trail::Next;
        self
    }
    /// A trailing `external-link`: it opens a website.
    pub fn external(mut self) -> Self {
        self.trail = Trail::External;
        self
    }
    /// Any other trailing Lucide icon.
    pub fn icon(mut self, name: &'a str) -> Self {
        self.icon = Some(name);
        self
    }
    pub fn on_press(mut self, m: Message) -> Self {
        self.on_press = Some(m);
        self
    }
    pub fn on_press_maybe(mut self, m: Option<Message>) -> Self {
        self.on_press = m;
        self
    }
}

impl<'a, Message: Clone + 'a> From<Link<'a, Message>> for Element<'a, Message> {
    fn from(l: Link<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let quiet = l.quiet;
        let weight = if quiet { iced::font::Weight::Normal } else { iced::font::Weight::Medium };
        let label = text(l.label)
            .size(s.font_md)
            .line_height(Pixels(s.line_md))
            .font(font::sans(weight))
            .wrapping(text::Wrapping::None);
        // `text-underline-offset: 3px`: the line sits 3px under the baseline,
        // which iced puts at the size's foot inside the centered line box
        let y = (s.line_md + s.font_md) / 2.0 + s.space_xxs;
        let enabled = l.on_press.is_some();
        let label = underline(label, y, t.shape.border_1, move |th: &Theme, hovered| {
            let c = th.colors();
            match (quiet, hovered && enabled) {
                (true, _) => Some(color(c.border_strong)),
                (false, true) => Some(color(c.accent_hover)),
                (false, false) => None,
            }
        });
        let trail = match l.trail {
            Trail::Next => Some("arrow-right"),
            Trail::External => Some("external-link"),
            Trail::None => l.icon,
        };
        let mut content = row![label].spacing(s.space_xxs).align_y(Alignment::Center);
        if let Some(name) = trail {
            // 0.95em of the label
            content = content.push(icon(name).px(s.font_md * 0.95));
        }
        let b = iced_button(content).padding(0).on_press_maybe(l.on_press.clone()).class(BtnClass::Link { quiet });
        focusable(b).on_activate_maybe(l.on_press).ring(Ring::Outside).radius(t.shape.border_2).into()
    }
}

/// A link inside running text: a span for `rich_text`, in `accent-text` and
/// weight 500 (quiet: `text-secondary`, always underlined). iced underlines a
/// hovered link span itself; handle the click with `.on_link_click`.
pub fn link_span<'a, L>(label: impl Into<String>, link: L) -> Span<'a, L> {
    let c = theme::current();
    let c = c.colors();
    span(label.into()).color(color(c.accent_text)).font(font::sans(iced::font::Weight::Medium)).link(link)
}

/// The quiet form of [`link_span`].
pub fn quiet_link_span<'a, L>(label: impl Into<String>, link: L) -> Span<'a, L> {
    let c = theme::current();
    let c = c.colors();
    span(label.into()).color(color(c.text_secondary)).underline(true).link(link)
}
