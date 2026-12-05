//! Accordion (`design/system/components/Accordion`): sections hidden until
//! opened — "Advanced" options, troubleshooting. Never for settings people
//! change often.
//!
//! ```ignore
//! use ewe::widget::{accordion, accordion_item};
//! accordion(
//!     [
//!         accordion_item("Advanced display options", advanced_view).icon("sliders-horizontal").open(self.open[0]),
//!         accordion_item("Troubleshooting", help_view).icon("life-buoy").open(self.open[1]),
//!     ],
//! )
//! .on_toggle(Msg::Section)                   // gets the item's index and whether it is now open
//! ```
//!
//! The app keeps the open state (several may be open — or close the others in
//! `update` for a one-at-a-time accordion) and remembers it per page. The
//! chevron turns with the motion table's `base` timing; Reduce motion makes it
//! a cut.

use std::f32::consts::PI;

use iced::widget::canvas::{LineCap, LineJoin, Path, Stroke};
use iced::widget::{Column, button as iced_button, container, row, rule, text};
use iced::{Alignment, Length, Padding, Point, Vector, border};

use crate::focus::{Ring, focusable};
use crate::icon::icon;
use crate::motion::{self, Speed};
use crate::theme::{self, Button as BtnClass, Container, Divider, Text as TextClass, Theme, bg, color};
use crate::typography::{Type, apply};
use crate::Element;

/// One section. Build with [`accordion_item`].
pub struct AccordionItem<'a, Message> {
    title: String,
    icon: Option<&'a str>,
    content: Element<'a, Message>,
    open: bool,
}

/// A section with a title and the content its panel shows when open.
pub fn accordion_item<'a, Message>(title: impl Into<String>, content: impl Into<Element<'a, Message>>) -> AccordionItem<'a, Message> {
    AccordionItem { title: title.into(), icon: None, content: content.into(), open: false }
}

impl<'a, Message> AccordionItem<'a, Message> {
    /// A 16px icon before the title.
    pub fn icon(mut self, name: &'a str) -> Self {
        self.icon = Some(name);
        self
    }
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }
}

/// An accordion. Build with [`accordion`].
pub struct Accordion<'a, Message> {
    items: Vec<AccordionItem<'a, Message>>,
    on_toggle: Option<Box<dyn Fn(usize, bool) -> Message + 'a>>,
}

/// The sections, in order. Without [`Accordion::on_toggle`] they stay as they are.
pub fn accordion<'a, Message>(items: impl IntoIterator<Item = AccordionItem<'a, Message>>) -> Accordion<'a, Message> {
    Accordion { items: items.into_iter().collect(), on_toggle: None }
}

impl<'a, Message> Accordion<'a, Message> {
    /// Section `i`'s trigger was pressed: `f(i, open)` with the state it asks for.
    pub fn on_toggle(mut self, f: impl Fn(usize, bool) -> Message + 'a) -> Self {
        self.on_toggle = Some(Box::new(f));
        self
    }
}

/// Lucide's `chevron-down` (`m6 9 6 6 6-6` on its 24 grid), turned by `turn`
/// (0 = down, 1 = up), so it can rotate smoothly.
fn chevron<'a, Message: 'a>(open: bool) -> Element<'a, Message> {
    let side = theme::tokens().size.icon_md;
    motion::tweened(if open { 1.0 } else { 0.0 }, Speed::Base, move |frame, th: &Theme, turn| {
        let k = side / 24.0;
        let c = frame.center();
        frame.translate(Vector::new(c.x, c.y));
        frame.rotate(turn * PI);
        frame.translate(Vector::new(-c.x, -c.y));
        let path = Path::new(|b| {
            b.move_to(Point::new(6.0 * k, 9.0 * k));
            b.line_to(Point::new(12.0 * k, 15.0 * k));
            b.line_to(Point::new(18.0 * k, 9.0 * k));
        });
        frame.stroke(
            &path,
            Stroke {
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Stroke::default().with_width(2.0 * k).with_color(color(th.colors().text_secondary))
            },
        );
    })
    .square(side)
    .into()
}

impl<'a, Message: Clone + 'a> From<Accordion<'a, Message>> for Element<'a, Message> {
    fn from(a: Accordion<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let bw = t.shape.border_1;
        let inner = t.shape.rounded - bw;
        let side = s.space_s + s.space_xs;
        let n = a.items.len();
        let mut col = Column::new().width(Length::Fill);
        for (i, item) in a.items.into_iter().enumerate() {
            if i > 0 {
                col = col.push(rule::horizontal(bw).class(Divider::Subtle));
            }
            let mut head = row![].spacing(s.space_s).align_y(Alignment::Center);
            if let Some(name) = item.icon {
                head = head.push(icon(name).class(TextClass::Secondary));
            }
            head = head.push(apply(text(item.title), Type::BodyStrong).class(TextClass::Primary).width(Length::Fill));
            head = head.push(chevron(item.open));
            // the trigger's hover follows the container's rounded corners
            let top = if i == 0 { inner } else { 0.0 };
            let bottom = if i + 1 == n && !item.open { inner } else { 0.0 };
            let radius = border::Radius { top_left: top, top_right: top, bottom_right: bottom, bottom_left: bottom };
            let toggle = a.on_toggle.as_ref().map(|f| f(i, !item.open));
            let trigger = iced_button(container(head).center_y(Length::Fill))
                    .padding(Padding::from([0.0, side]))
                    .height(s.control_xl)
                    .width(Length::Fill)
                    .on_press_maybe(toggle.clone())
                    .class(BtnClass::custom(move |th: &Theme, status| {
                        let c = th.colors();
                        let fill = match status {
                            iced_button::Status::Hovered => Some(c.surface_hover),
                            iced_button::Status::Pressed => Some(c.surface_pressed),
                            _ => None,
                        };
                        iced_button::Style {
                            background: fill.map(bg),
                            text_color: color(c.text_primary),
                            border: iced::Border { radius, ..iced::Border::default() },
                            ..iced_button::Style::default()
                        }
                    }));
            // the ring on the trigger's edge (`outline-offset: -1px`)
            col = col.push(focusable(trigger).on_activate_maybe(toggle).ring(Ring::Inside).radius(top.max(bottom)));
            if item.open {
                col = col.push(
                    container(item.content)
                        .padding(Padding { top: 0.0, right: side, bottom: side, left: side })
                        .width(Length::Fill)
                        .class(Container::custom(|th: &Theme| container::Style {
                            text_color: Some(color(th.colors().text_secondary)),
                            ..container::Style::default()
                        })),
                );
            }
        }
        container(col).padding(bw).width(Length::Fill).class(Container::Card).into()
    }
}
