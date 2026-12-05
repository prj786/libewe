//! Segmented control (`SegmentedControl` card): two to five exclusive options
//! that apply at once.
//!
//! ```ignore
//! use ewe::widget::{segmented, Segment, ControlSize};
//! segmented([Segment::new(Mode::Dark, "Dark"), Segment::new(Mode::Light, "Light")], self.mode)
//!     .on_change(Msg::Mode)
//! segmented(
//!     [Segment::icon_only(View::List, "list", "List"), Segment::icon_only(View::Grid, "layout-grid", "Grid")],
//!     self.view,
//! )
//! .on_change(Msg::View)
//! segmented(filters, self.filter).on_change(Msg::Filter).accent(true)   // the one primary filter
//! segmented(tabs, self.tab).on_change(Msg::Tab).block(true)              // full width
//! ```
//!
//! The control is a radio group: Tab enters it, the arrow keys move the
//! selection.

use iced::widget::{button as iced_button, container, row};
use iced::{Alignment, Length, Padding, Pixels};

use super::button::ControlSize;
use super::tooltip::tooltip;
use crate::focus::{self, Axis, Ring, focusable};
use crate::icon::icon;
use crate::theme::{self, Button as BtnClass, Container, Theme, bg, outline};
use crate::{Element, font};

/// One segment: a label, an icon, or an icon followed by a label (one style
/// per control).
#[derive(Debug, Clone)]
pub struct Segment<'a, V> {
    pub value: V,
    pub label: Option<String>,
    pub icon: Option<&'a str>,
    /// The accessible name of an icon-only segment, shown as its tooltip.
    pub name: Option<String>,
    pub disabled: bool,
}

impl<'a, V> Segment<'a, V> {
    pub fn new(value: V, label: impl Into<String>) -> Self {
        Segment { value, label: Some(label.into()), icon: None, name: None, disabled: false }
    }
    /// A square, icon-only segment named by `name`.
    pub fn icon_only(value: V, icon: &'a str, name: impl Into<String>) -> Self {
        Segment { value, label: None, icon: Some(icon), name: Some(name.into()), disabled: false }
    }
    /// An icon before the label.
    pub fn icon(mut self, name: &'a str) -> Self {
        self.icon = Some(name);
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

/// A segmented control. Build with [`segmented`].
pub struct SegmentedControl<'a, V, Message> {
    segments: Vec<Segment<'a, V>>,
    selected: V,
    on_change: Option<Box<dyn Fn(V) -> Message + 'a>>,
    size: ControlSize,
    accent: bool,
    block: bool,
}

/// A segmented control with `selected` chosen (always exactly one). Without
/// [`SegmentedControl::on_change`] it is disabled.
pub fn segmented<'a, V, Message>(
    segments: impl IntoIterator<Item = Segment<'a, V>>,
    selected: V,
) -> SegmentedControl<'a, V, Message> {
    SegmentedControl {
        segments: segments.into_iter().collect(),
        selected,
        on_change: None,
        size: ControlSize::Md,
        accent: false,
        block: false,
    }
}

impl<'a, V: PartialEq + Clone + 'a, Message: Clone + 'a> SegmentedControl<'a, V, Message> {
    /// The value of the segment pressed (or reached with the arrow keys).
    pub fn on_change(mut self, f: impl Fn(V) -> Message + 'a) -> Self {
        self.on_change = Some(Box::new(f));
        self
    }
    /// sm 24, md 28 (default), lg 32.
    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = size;
        self
    }
    /// The selected segment in `accent` — for the one primary filter of a view.
    pub fn accent(mut self, accent: bool) -> Self {
        self.accent = accent;
        self
    }
    /// Full width, split equally.
    pub fn block(mut self, block: bool) -> Self {
        self.block = block;
        self
    }
}

/// Height, segment padding, font size, line height, icon size.
fn metrics(size: ControlSize) -> (f32, f32, f32, f32, f32) {
    let t = theme::tokens();
    let s = &t.size;
    match size {
        ControlSize::Sm => (s.control_sm, s.space_xs, s.font_s, s.line_s, s.icon_sm),
        ControlSize::Md => (s.control_md, s.space_s, s.font_s, s.line_s, s.icon_sm),
        _ => (s.control_lg, s.space_s + s.space_xs, s.font_md, s.line_md, s.icon_md),
    }
}

impl<'a, V: PartialEq + Clone + 'a, Message: Clone + 'a> From<SegmentedControl<'a, V, Message>>
    for Element<'a, Message>
{
    fn from(sc: SegmentedControl<'a, V, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let (height, pad, font_size, line, icon_px) = metrics(sc.size);
        // the well's 2px padding sits inside its 1px outline
        let inset = s.space_xxs + t.shape.border_1;
        let inner = height - 2.0 * inset;
        let mut stops = Vec::new();
        let mut items = row![].spacing(s.space_xxs).height(Length::Fill);
        for seg in sc.segments {
            let selected = seg.value == sc.selected;
            let press = sc.on_change.as_ref().filter(|_| !seg.disabled).map(|f| f(seg.value.clone()));
            if let Some(m) = &press {
                stops.push(m.clone());
            }
            let icon_only = seg.label.is_none();
            let mut content = row![].spacing(s.space_xs).align_y(Alignment::Center);
            if let Some(name) = seg.icon {
                content = content.push(icon(name).px(icon_px));
            }
            if let Some(l) = seg.label {
                content = content.push(
                    iced::widget::text(l)
                        .size(font_size)
                        .line_height(Pixels(line))
                        .font(font::sans(iced::font::Weight::Medium))
                        .wrapping(iced::widget::text::Wrapping::None),
                );
            }
            let width = if sc.block {
                Length::Fill
            } else if icon_only {
                Length::Fixed(inner)
            } else {
                Length::Shrink
            };
            let b = iced_button(container(content).center_y(Length::Fill).center_x(width))
                .padding(if icon_only { Padding::ZERO } else { Padding::from([0.0, pad]) })
                .height(inner)
                .width(width)
                .on_press_maybe(press.clone())
                .class(BtnClass::Segment { selected, accent: sc.accent });
            let f = focusable(b).on_activate_maybe(press).ring(Ring::Inside).radius(t.shape.secondary);
            let item: Element<'a, Message> = match (icon_only, seg.name) {
                (true, Some(name)) => tooltip(f, name).into(),
                _ => f.into(),
            };
            items = items.push(item);
        }
        let well = container(items)
            .padding(inset)
            .height(height)
            .width(if sc.block { Length::Fill } else { Length::Shrink })
            .class(Container::custom(|th: &Theme| {
                let t = th.tokens();
                iced::widget::container::Style {
                    background: Some(bg(t.color.surface_sunken)),
                    border: outline(t.color.border_subtle, t.shape.border_1, t.shape.primary),
                    ..iced::widget::container::Style::default()
                }
            }));
        focus::group(well)
            .axis(Axis::Horizontal)
            .on_move_maybe(move |i| stops.get(i.min(stops.len().saturating_sub(1))).cloned())
            .into()
    }
}
