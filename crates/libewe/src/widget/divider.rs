//! Divider (`design/system/components/Divider`): a 1px line between groups —
//! not between every item; prefer spacing (16px and up) where there is room.
//!
//! ```ignore
//! use ewe::widget::{divider, vertical_divider};
//! divider()                          // subtle, full width
//! divider().inset().in_menu()        // inside a menu or list: 8px in, 4px above and below
//! divider().label("Earlier")         // a group title inside a list
//! divider().label("Quick settings").label_start()
//! vertical_divider()                 // between bar modules: 20px tall, centered
//! vertical_divider().full()          // the full height of its container
//! ```

use iced::widget::{container, row, rule};
use iced::{Alignment, Length, Padding};

use crate::Element;
use crate::theme::{self, Divider as DividerClass, Text as TextClass};
use crate::typography::overline;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Orientation {
    #[default]
    Horizontal,
    Vertical,
}

/// Where a labeled divider puts its label.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LabelAlign {
    #[default]
    Center,
    /// At the start, after an 8px lead-in line.
    Start,
}

/// A divider. Build with [`divider`] or [`vertical_divider`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Divider {
    orientation: Orientation,
    strong: bool,
    inset: bool,
    full: bool,
    label: Option<String>,
    align: LabelAlign,
    margin: f32,
}

/// A horizontal divider: 1px `border-subtle`, full width.
pub fn divider() -> Divider {
    Divider::default()
}

/// A vertical divider: 1px wide, `icon-lg` (20px) tall and centered — between
/// modules in the bar and between toolbar groups.
pub fn vertical_divider() -> Divider {
    Divider { orientation: Orientation::Vertical, ..Divider::default() }
}

impl Divider {
    /// `border-strong`: rare — only where a line must stay visible on busy ground.
    pub fn strong(mut self) -> Self {
        self.strong = true;
        self
    }
    /// 8px in from both sides (menus and lists), so it never touches the edge.
    pub fn inset(mut self) -> Self {
        self.inset = true;
        self
    }
    /// A vertical divider that stretches to its container's height.
    pub fn full(mut self) -> Self {
        self.full = true;
        self
    }
    /// An overline label between two lines (`text-muted`, upper case).
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
    /// Put the label at the start, after an 8px line.
    pub fn label_start(mut self) -> Self {
        self.align = LabelAlign::Start;
        self
    }
    /// The spacing a menu or a list gives it: `space-xs` above and below.
    pub fn in_menu(mut self) -> Self {
        self.margin = theme::tokens().size.space_xs;
        self
    }
    /// The spacing a panel gives it: `space-s` above and below.
    pub fn in_panel(mut self) -> Self {
        self.margin = theme::tokens().size.space_s;
        self
    }
}

impl<'a, Message: 'a> From<Divider> for Element<'a, Message> {
    fn from(d: Divider) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let bw = t.shape.border_1;
        let class = if d.strong { DividerClass::Strong } else { DividerClass::Subtle };
        let side = if d.inset { s.space_s } else { 0.0 };
        match d.orientation {
            Orientation::Vertical => {
                let line = rule::vertical(bw).class(class);
                let line: Element<'a, Message> = if d.full {
                    container(line).height(Length::Fill).into()
                } else {
                    container(line).height(s.icon_lg).into()
                };
                container(line).padding(Padding::from([side, d.margin])).into()
            }
            Orientation::Horizontal => {
                let body: Element<'a, Message> = match d.label {
                    None => rule::horizontal(bw).class(class).into(),
                    Some(label) => {
                        let lead: Element<'a, Message> = match d.align {
                            LabelAlign::Center => rule::horizontal(bw).class(class).into(),
                            LabelAlign::Start => container(rule::horizontal(bw).class(class)).width(s.space_s).into(),
                        };
                        row![lead, overline(label).class(TextClass::Muted), rule::horizontal(bw).class(class)]
                            .spacing(s.space_s)
                            .align_y(Alignment::Center)
                            .width(Length::Fill)
                            .into()
                    }
                };
                if d.margin == 0.0 && side == 0.0 {
                    body
                } else {
                    container(body).padding(Padding::from([d.margin, side])).width(Length::Fill).into()
                }
            }
        }
    }
}
