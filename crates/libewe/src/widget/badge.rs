//! Badge (`design/system/components/Badge`): a small, non-interactive label —
//! a status, a count or a dot — and [`with_badge`] to pin one to an icon.
//!
//! ```ignore
//! use ewe::theme::Tone;
//! use ewe::widget::{badge, badge_count, badge_dot, icon_button, with_badge};
//! badge("Installed").tone(Tone::Success).icon("circle-check")
//! badge("New").tone(Tone::Accent).solid()
//! badge_count(unread).tone(Tone::Danger).solid()              // "3", "12", "99+"
//! with_badge(icon_button("bell", "Notifications, 4 unread"), badge_count(4).tone(Tone::Danger).solid())
//! with_badge(icon_button("download", "Updates available"), badge_dot(Tone::Accent))
//! ```

use iced::widget::{column, container, row, space, text};
use iced::{Alignment, Padding, Pixels, Vector};

use crate::icon::icon;
use crate::theme::{self, Container, Tone, bg, rounded};
use crate::widget::paint::{Corner, anchored};
use crate::{Element, font};

/// Counts above this show as "99+" (the card's default `max`).
pub const DEFAULT_MAX: u32 = 99;

/// A count as a badge shows it: the number, or `max+` above `max`.
pub fn format_count(n: u32, max: u32) -> String {
    if n > max { format!("{max}+") } else { n.to_string() }
}

#[derive(Debug, Clone, PartialEq)]
enum Content {
    Label(String),
    Count(u32),
    Dot,
}

/// A badge. Build with [`badge`], [`badge_count`] or [`badge_dot`].
#[derive(Debug, Clone, PartialEq)]
pub struct Badge<'a> {
    content: Content,
    tone: Tone,
    solid: bool,
    icon: Option<&'a str>,
    max: u32,
    ring: bool,
}

/// A status badge: one or two words ("Installed", "Update"), neutral and subtle
/// until you set a tone.
pub fn badge<'a>(label: impl Into<String>) -> Badge<'a> {
    Badge { content: Content::Label(label.into()), tone: Tone::Neutral, solid: false, icon: None, max: DEFAULT_MAX, ring: false }
}

/// A count badge: at least as wide as tall, so one digit is a circle; above
/// `max` (99) it reads "99+". Danger for unread, accent for updates.
pub fn badge_count<'a>(n: u32) -> Badge<'a> {
    Badge { content: Content::Count(n), ..badge("") }
}

/// An 8px dot: presence only ("there are updates"). Always solid; neutral is
/// `text-muted`.
pub fn badge_dot<'a>(tone: Tone) -> Badge<'a> {
    Badge { content: Content::Dot, tone, solid: true, ..badge("") }
}

impl<'a> Badge<'a> {
    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }
    /// The solid fill: statuses that must stand out, and counts on icons.
    pub fn solid(mut self) -> Self {
        self.solid = true;
        self
    }
    /// A leading Lucide icon (12px).
    pub fn icon(mut self, name: &'a str) -> Self {
        self.icon = Some(name);
        self
    }
    /// The largest count shown as a number (a count badge only).
    pub fn max(mut self, max: u32) -> Self {
        self.max = max;
        self
    }
    /// A 2px ring in `surface-base`, so the badge separates from what is under
    /// it. [`with_badge`] adds it.
    pub fn ring(mut self) -> Self {
        self.ring = true;
        self
    }

    /// The text the badge shows ("" for a dot).
    pub fn text(&self) -> String {
        match &self.content {
            Content::Label(l) => l.clone(),
            Content::Count(n) => format_count(*n, self.max),
            Content::Dot => String::new(),
        }
    }

    fn is_dot(&self) -> bool {
        self.content == Content::Dot
    }
}

impl<'a, Message: 'a> From<Badge<'a>> for Element<'a, Message> {
    fn from(b: Badge<'a>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let sh = &t.shape;
        let label = b.text();
        let inner: Element<'a, Message> = if b.is_dot() {
            let tone = b.tone;
            container(space())
                .width(s.space_s)
                .height(s.space_s)
                .class(Container::custom(move |th: &theme::Theme| {
                    let c = th.colors();
                    let fill = if tone == Tone::Neutral { c.text_muted } else { tone.solid(c).0 };
                    container::Style { background: Some(bg(fill)), border: rounded(th.tokens().shape.full), ..container::Style::default() }
                }))
                .into()
        } else {
            // 16px tall (line-height-xs + two 1px borders), at least as wide
            let h = s.line_xs + 2.0 * sh.border_1;
            let mut content = row![].spacing(s.space_xxs).align_y(Alignment::Center);
            if let Some(name) = b.icon {
                content = content.push(icon(name).px(s.icon_xs));
            }
            content = content.push(
                text(label)
                    .size(s.font_xs)
                    .line_height(Pixels(s.line_xs))
                    .font(font::sans(iced::font::Weight::Medium))
                    .wrapping(text::Wrapping::None),
            );
            // the icon sits 2px from the edge: its -2px margin in the CSS
            let left = if b.icon.is_some() { s.space_xs - s.space_xxs } else { s.space_xs };
            let min_inner = (h - left - s.space_xs).max(0.0);
            container(column![space().width(min_inner).height(0), content].align_x(Alignment::Center))
                .padding(Padding { top: 0.0, right: s.space_xs, bottom: 0.0, left })
                .height(h)
                .center_y(h)
                .class(Container::Badge { tone: b.tone, solid: b.solid })
                .into()
        };
        if b.ring {
            container(inner)
                .padding(sh.border_2)
                .class(Container::custom(|th: &theme::Theme| container::Style {
                    background: Some(bg(th.colors().surface_base)),
                    border: rounded(th.tokens().shape.full),
                    ..container::Style::default()
                }))
                .into()
        } else {
            inner
        }
    }
}

/// Pin a badge to the top-right corner of `content` (an icon button), with
/// the 2px surface ring: a count sits `space-xs` outside the corner, a dot
/// `space-xxs` inside it. Include the count in the control's accessible name.
pub fn with_badge<'a, Message: 'a>(content: impl Into<Element<'a, Message>>, badge: Badge<'a>) -> Element<'a, Message> {
    let t = theme::tokens();
    let s = &t.size;
    let ring = t.shape.border_2;
    // offsets of the ring box, which is the badge grown by `ring` on every side
    let offset = if badge.is_dot() {
        Vector::new(ring - s.space_xxs, s.space_xxs - ring)
    } else {
        Vector::new(s.space_xs + ring, -(s.space_xs + ring))
    };
    anchored(content, badge.ring(), Corner::TopRight, offset).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_cap_at_max() {
        assert_eq!(format_count(0, DEFAULT_MAX), "0");
        assert_eq!(format_count(9, DEFAULT_MAX), "9");
        assert_eq!(format_count(99, DEFAULT_MAX), "99");
        assert_eq!(format_count(100, DEFAULT_MAX), "99+");
        assert_eq!(format_count(12, 9), "9+");
        assert_eq!(badge_count(250).text(), "99+");
        assert_eq!(badge_count(250).max(999).text(), "250");
        assert_eq!(badge_count(10).max(9).text(), "9+");
    }

    #[test]
    fn dots_are_solid_and_empty() {
        let d = badge_dot(Tone::Accent);
        assert!(d.is_dot() && d.solid);
        assert_eq!(d.text(), "");
        assert_eq!(badge("Beta").tone(Tone::Info).text(), "Beta");
    }
}
