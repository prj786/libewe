//! Empty state (`design/system/components/EmptyState`): why there is nothing
//! to show and what to do next. No illustrations, no emoji.
//!
//! ```ignore
//! use ewe::widget::{button, empty_state};
//! empty_state("search-x", "No apps match “blendr”")
//!     .description("Check the spelling, or search the AUR for more apps.")
//!     .action(button("Search the AUR").on_press(Msg::Aur))
//! empty_state("bell-off", "No notifications").description("New notifications appear here.").compact()
//! ```
//!
//! Good news is an empty state too: "Everything is up to date." Keep the
//! surface around it the same size, so the page doesn't jump when content
//! arrives.

use iced::widget::{Column, Row, container, text};
use iced::{Alignment, Length, Padding};

use crate::Element;
use crate::icon::icon;
use crate::theme::{self, Container, Text as TextClass, Tone};
use crate::typography::{Type, apply};

/// An empty state. Build with [`empty_state`].
pub struct EmptyState<'a, Message> {
    icon: &'a str,
    title: String,
    description: Option<String>,
    actions: Vec<Element<'a, Message>>,
    compact: bool,
    padding_y: Option<(f32, f32)>,
    measure: Option<f32>,
}

/// An empty state with a Lucide icon in a round `surface-hover` disc and a title.
pub fn empty_state<'a, Message>(icon: &'a str, title: impl Into<String>) -> EmptyState<'a, Message> {
    EmptyState {
        icon,
        title: title.into(),
        description: None,
        actions: Vec::new(),
        compact: false,
        padding_y: None,
        measure: None,
    }
}

impl<'a, Message: 'a> EmptyState<'a, Message> {
    /// What happened and what to do (13px, `text-secondary`, at most ~250px wide).
    pub fn description(mut self, d: impl Into<String>) -> Self {
        self.description = Some(d.into());
        self
    }
    /// One secondary or ghost Button.
    pub fn action(mut self, e: impl Into<Element<'a, Message>>) -> Self {
        self.actions.push(e.into());
        self
    }
    /// For panels and popups: a 32px disc, a 13px title, tighter padding.
    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }

    /// The room above and below (the compact form's `space-md` by default;
    /// Quick settings' pages keep `space-s` above, some below too).
    pub fn padding_y(mut self, top: f32, bottom: f32) -> Self {
        self.padding_y = Some((top, bottom));
        self
    }

    /// How wide the description may be (`9 × control-md` by default;
    /// Quick settings: its panel less `space-xl + space-md`).
    pub fn measure(mut self, width: f32) -> Self {
        self.measure = Some(width);
        self
    }
}

impl<'a, Message: 'a> From<EmptyState<'a, Message>> for Element<'a, Message> {
    fn from(e: EmptyState<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let (disc, glyph, mut pad, gap) = if e.compact {
            (s.control_lg, s.icon_md, Padding::from([s.space_md, s.space_s]), s.space_xs)
        } else {
            (s.control_2xl, s.icon_xl, Padding::from([s.space_lg, s.space_md]), s.space_s)
        };
        if let Some((top, bottom)) = e.padding_y {
            pad.top = top;
            pad.bottom = bottom;
        }
        let mut col = Column::new().spacing(gap).align_x(Alignment::Center).width(Length::Fill);
        let disc = container(icon(e.icon).px(glyph)).center(disc).class(Container::Disc(Tone::Neutral));
        // the page form keeps 4px more under the disc
        col = col.push(
            container(disc).padding(Padding { bottom: if e.compact { 0.0 } else { s.space_xs }, ..Padding::ZERO }),
        );
        let title_style = if e.compact { Type::BodyStrong } else { Type::H4 };
        let mut title = apply(text(e.title), title_style).class(TextClass::Primary).align_x(Alignment::Center);
        if e.compact {
            // the compact title keeps the page form's 600 weight at 13px
            title = title.font(crate::font::sans(iced::font::Weight::Semibold));
        }
        col = col.push(title);
        if let Some(d) = e.description {
            col = col.push(
                container(
                    apply(text(d), Type::Body)
                        .class(TextClass::Secondary)
                        .align_x(Alignment::Center)
                        .width(Length::Fill),
                )
                .max_width(e.measure.unwrap_or(9.0 * s.control_md)),
            );
        }
        if !e.actions.is_empty() {
            col = col.push(
                container(Row::with_children(e.actions).spacing(s.space_s).align_y(Alignment::Center))
                    .padding(Padding { top: s.space_xs, ..Padding::ZERO }),
            );
        }
        container(col).padding(pad).width(Length::Fill).into()
    }
}
