//! Tabs (`design/system/components/Tabs`): two to six views of the same
//! subject in one place — Discover, Installed, Updates in Komble. A value or a
//! filter is a Segmented control; an app's sections are Side navigation.
//!
//! ```ignore
//! use ewe::widget::{tab, tabs, TabsSize};
//! tabs(self.view)
//!     .on_change(Msg::View)
//!     .push(tab(View::Discover, "Discover").icon("compass"))
//!     .push(tab(View::Installed, "Installed").icon("package"))
//!     .push(tab(View::Updates, "Updates").icon("download").count(12))
//! ```
//!
//! A row of 32px tabs 16px apart on a 1px `border-subtle` line; the selected
//! tab is `text-primary` with a 2px `accent` bar sitting on the line.

use iced::widget::{Row, button as iced_button, column, container, row, rule, space, stack, text};
use iced::{Alignment, Length, Padding, Pixels};

use crate::focus::{self, Axis, Ring, focusable};
use crate::icon::icon;
use crate::theme::{self, Button as BtnClass, Container, Divider, Theme, Tone, bg, rounded};
use crate::widget::badge::badge_count;
use crate::{Element, font};

/// Tab sizes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TabsSize {
    /// 32px, 13px, 16px icons. The default.
    #[default]
    Md,
    /// 28px, 12px, 14px icons — inside a panel.
    Sm,
}

/// One tab. Build with [`tab`].
#[derive(Debug, Clone, PartialEq)]
pub struct Tab<'a, Id> {
    id: Id,
    label: String,
    icon: Option<&'a str>,
    count: Option<u32>,
    disabled: bool,
}

/// A tab for the view `id`.
pub fn tab<'a, Id>(id: Id, label: impl Into<String>) -> Tab<'a, Id> {
    Tab { id, label: label.into(), icon: None, count: None, disabled: false }
}

impl<'a, Id> Tab<'a, Id> {
    pub fn icon(mut self, name: &'a str) -> Self {
        self.icon = Some(name);
        self
    }
    /// A solid accent count badge after the label ("12", "99+").
    pub fn count(mut self, n: u32) -> Self {
        self.count = Some(n);
        self
    }
    pub fn disabled(mut self, d: bool) -> Self {
        self.disabled = d;
        self
    }
}

/// A tab list. Build with [`tabs`].
pub struct Tabs<'a, Id, Message> {
    tabs: Vec<Tab<'a, Id>>,
    value: Id,
    on_change: Option<Box<dyn Fn(Id) -> Message + 'a>>,
    size: TabsSize,
}

/// A tab list with `value` selected. Without [`Tabs::on_change`] every tab is
/// disabled.
pub fn tabs<'a, Id, Message>(value: Id) -> Tabs<'a, Id, Message> {
    Tabs { tabs: Vec::new(), value, on_change: None, size: TabsSize::Md }
}

impl<'a, Id: Clone + PartialEq + 'a, Message: Clone + 'a> Tabs<'a, Id, Message> {
    /// The id of the tab pressed (or reached with the arrow keys).
    pub fn on_change(mut self, f: impl Fn(Id) -> Message + 'a) -> Self {
        self.on_change = Some(Box::new(f));
        self
    }
    pub fn push(mut self, t: Tab<'a, Id>) -> Self {
        self.tabs.push(t);
        self
    }
    pub fn size(mut self, size: TabsSize) -> Self {
        self.size = size;
        self
    }
}

impl<'a, Id: Clone + PartialEq + 'a, Message: Clone + 'a> From<Tabs<'a, Id, Message>> for Element<'a, Message> {
    fn from(tb: Tabs<'a, Id, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let bw = t.shape.border_1;
        let bar = t.shape.border_2;
        let (h, font_size, line, glyph) = match tb.size {
            TabsSize::Md => (s.control_lg, s.font_md, s.line_md, s.icon_md),
            TabsSize::Sm => (s.control_md, s.font_s, s.line_s, s.icon_sm),
        };
        let mut list = Row::new().spacing(s.space_md);
        // arrows move focus among the enabled tabs, and selection follows
        let enabled: Vec<Id> = tb.tabs.iter().filter(|t| !t.disabled).map(|t| t.id.clone()).collect();
        for tab in tb.tabs {
            let selected = tab.id == tb.value;
            let mut content = row![].spacing(s.space_xs).align_y(Alignment::Center);
            if let Some(name) = tab.icon {
                content = content.push(icon(name).px(glyph));
            }
            content = content.push(
                text(tab.label)
                    .size(font_size)
                    .line_height(Pixels(line))
                    .font(font::sans(iced::font::Weight::Medium))
                    .wrapping(text::Wrapping::None),
            );
            if let Some(n) = tab.count {
                content = content.push(badge_count(n).tone(Tone::Accent).solid());
            }
            let msg = tb.on_change.as_ref().filter(|_| !tab.disabled).map(|f| f(tab.id.clone()));
            // the bar is 2px and sits on the 1px line: the tab ends 1px above it
            let button = iced_button(container(content).center_y(Length::Fill))
                .padding(Padding::from([0.0, s.space_xxs]))
                .height(h - bw)
                .on_press_maybe(msg.clone())
                .class(BtnClass::Tab { selected });
            let button = focusable(button).on_activate_maybe(msg).ring(Ring::Outside).radius(t.shape.slight);
            let indicator = container(space().width(Length::Fill).height(bar)).width(Length::Fill).height(bar).class(
                Container::custom(move |th: &Theme| container::Style {
                    background: selected.then(|| bg(th.colors().accent)),
                    border: rounded(th.tokens().shape.border_2),
                    ..container::Style::default()
                }),
            );
            list = list.push(column![button, indicator].width(Length::Shrink));
        }
        let line = column![space().height(h), rule::horizontal(bw).class(Divider::Subtle)].width(Length::Fill);
        let on_change = tb.on_change;
        let list = focus::group(list).axis(Axis::Horizontal).on_move_maybe(move |i| {
            let id = enabled.get(i.min(enabled.len().saturating_sub(1)))?;
            on_change.as_ref().map(|f| f(id.clone()))
        });
        stack![line, list].width(Length::Fill).into()
    }
}
