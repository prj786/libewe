//! Breadcrumb (`design/system/components/Breadcrumb`): where a page sits in
//! Settings or Komble, and a way back up. Only for pages three or more levels
//! deep; don't repeat the page title right under it.
//!
//! ```ignore
//! use ewe::widget::breadcrumb;
//! breadcrumb("DP-1 · Dell U2723QE")
//!     .item("Settings", Msg::Go(Page::Home))
//!     .item("Displays", Msg::Go(Page::Displays))
//! ```

use iced::widget::{Row, button as iced_button, container};
use iced::{Alignment, Padding, Pixels};

use crate::focus::{Ring, focusable};
use crate::icon::icon;
use crate::widget::ellipsis::ellipsis;
use crate::theme::{self, Button as BtnClass, Text as TextClass, Theme, bg, color, rounded};
use crate::{Element, font};

/// A breadcrumb. Build with [`breadcrumb`].
pub struct Breadcrumb<Message> {
    items: Vec<(String, Option<Message>)>,
    current: String,
}

/// A breadcrumb ending on the `current` page (`text-primary`, 500, not clickable).
pub fn breadcrumb<Message>(current: impl Into<String>) -> Breadcrumb<Message> {
    Breadcrumb { items: Vec::new(), current: current.into() }
}

impl<Message: Clone> Breadcrumb<Message> {
    /// A page above the current one, in order from the top.
    pub fn item(mut self, label: impl Into<String>, on_press: Message) -> Self {
        self.items.push((label.into(), Some(on_press)));
        self
    }
}

impl<'a, Message: Clone + 'a> From<Breadcrumb<Message>> for Element<'a, Message> {
    fn from(b: Breadcrumb<Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        // items truncate with "…" when the path runs out of room
        let label = |l: String, weight| ellipsis(l).size(s.font_s).line_height(Pixels(s.line_s)).font(font::sans(weight));
        let pad = Padding::from([s.space_xxs, s.space_xs]);
        let mut r = Row::new().spacing(s.space_xxs).align_y(Alignment::Center);
        for (l, m) in b.items {
            let item = iced_button(label(l, iced::font::Weight::Normal))
                    .padding(pad)
                    .on_press_maybe(m.clone())
                    .class(BtnClass::custom(|th: &Theme, status| {
                        let c = th.colors();
                        let (fill, fg) = match status {
                            iced_button::Status::Hovered | iced_button::Status::Pressed => {
                                (Some(c.surface_hover), c.text_primary)
                            }
                            _ => (None, c.text_secondary),
                        };
                        iced_button::Style {
                            background: fill.map(bg),
                            text_color: color(fg),
                            border: rounded(th.tokens().shape.slight),
                            ..iced_button::Style::default()
                        }
                    }));
            r = r.push(focusable(item).on_activate_maybe(m).ring(Ring::Outside).radius(t.shape.slight));
            r = r.push(icon("chevron-right").px(s.icon_sm).class(TextClass::Muted));
        }
        r = r.push(container(label(b.current, iced::font::Weight::Medium).class(TextClass::Primary)).padding(pad));
        r.into()
    }
}
