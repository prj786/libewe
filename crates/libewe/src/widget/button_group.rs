//! Button group and split button (`ButtonGroup` card).
//!
//! ```ignore
//! use ewe::widget::{button_group, split_button, GroupItem, Variant};
//! // a toggle group: the selected one gets accent-subtle and an accent-text outline
//! button_group(["Day", "Week", "Month"].map(|p| GroupItem::new(p).selected(p == self.period).on_press(Msg::Period(p))))
//! // an icon group
//! button_group([
//!     GroupItem::icon_only("text-align-start", "Align left").selected(true).on_press(Msg::Align(0)),
//!     GroupItem::icon_only("text-align-center", "Center").on_press(Msg::Align(1)),
//! ])
//! // a split button: the main action and a chevron that opens its Menu
//! split_button("Install").on_press(Msg::Install).on_menu(Msg::InstallMenu).icon("download")
//! ```
//!
//! Buttons touch: only the outer corners keep the `primary` radius and
//! secondary buttons share their 1px borders (a selected one is drawn on top,
//! so its outline is whole). Arrow keys move between the buttons.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget};
use iced::advanced::{Clipboard, Shell, mouse, overlay, renderer};
use iced::border::Radius;
use iced::widget::{button as iced_button, container, row, space, text};
use iced::{Alignment, Border, Event, Length, Padding, Pixels, Rectangle, Shadow, Size, Vector};

use super::button::{ControlSize, Variant};
use super::tooltip::tooltip;
use crate::focus::{self, Axis, Ring, focusable};
use crate::icon::icon;
use crate::theme::{self, Button as BtnClass, Container, Theme, bg, color};
use crate::{Element, font};

type Renderer = iced::Renderer;

// ---------------------------------------------------------------------------
// Attached: a row whose children overlap by a border and whose raised child
// is drawn last.
// ---------------------------------------------------------------------------

struct Attached<'a, Message> {
    children: Vec<Element<'a, Message>>,
    overlap: f32,
    raised: Option<usize>,
}

impl<'a, Message: 'a> Widget<Message, Theme, Renderer> for Attached<'a, Message> {
    fn children(&self) -> Vec<Tree> {
        self.children.iter().map(Tree::new).collect()
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.children);
    }
    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }
    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::flex::resolve(
            layout::flex::Axis::Horizontal,
            renderer,
            limits,
            Length::Shrink,
            Length::Shrink,
            Padding::ZERO,
            -self.overlap,
            Alignment::Center,
            &mut self.children,
            &mut tree.children,
        )
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        operation.container(None, layout.bounds());
        operation.traverse(&mut |operation| {
            self.children
                .iter_mut()
                .zip(&mut tree.children)
                .zip(layout.children())
                .for_each(|((c, s), l)| c.as_widget_mut().operate(s, l, renderer, operation));
        });
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        for ((c, s), l) in self.children.iter_mut().zip(&mut tree.children).zip(layout.children()) {
            c.as_widget_mut().update(s, event, l, cursor, renderer, clipboard, shell, viewport);
        }
    }
    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let parts: Vec<_> = self.children.iter().zip(&tree.children).zip(layout.children()).enumerate().collect();
        let order = parts
            .iter()
            .filter(|(i, _)| Some(*i) != self.raised)
            .chain(parts.iter().filter(|(i, _)| Some(*i) == self.raised));
        for (_, ((c, s), l)) in order {
            c.as_widget().draw(s, renderer, theme, style, *l, cursor, viewport);
        }
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.children
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .map(|((c, s), l)| c.as_widget().mouse_interaction(s, l, cursor, viewport, renderer))
            .max()
            .unwrap_or_default()
    }
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        overlay::from_children(&mut self.children, tree, layout, renderer, viewport, translation)
    }
}

/// Where a button sits in its group: which corners stay rounded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Position {
    Only,
    First,
    Middle,
    Last,
}

impl Position {
    pub(crate) fn of(i: usize, n: usize) -> Position {
        match (i, n) {
            (_, 0 | 1) => Position::Only,
            (0, _) => Position::First,
            (i, n) if i + 1 == n => Position::Last,
            _ => Position::Middle,
        }
    }
    pub(crate) fn radius(self, r: f32) -> Radius {
        match self {
            Position::Only => Radius::from(r),
            Position::First => Radius { top_left: r, bottom_left: r, top_right: 0.0, bottom_right: 0.0 },
            Position::Last => Radius { top_left: 0.0, bottom_left: 0.0, top_right: r, bottom_right: r },
            Position::Middle => Radius::from(0.0),
        }
    }
}

/// The paint of one attached button.
fn group_style(
    th: &Theme,
    status: iced_button::Status,
    variant: Variant,
    position: Position,
    selected: bool,
    icon_only: bool,
) -> iced_button::Style {
    use iced_button::Status::*;
    let t = th.tokens();
    let c = &t.color;
    let radius = position.radius(t.shape.primary);
    let (fill, line, ink) = match (variant, selected, status) {
        (_, _, Disabled) => (Some(c.surface_raised), Some(c.border_subtle), c.text_disabled),
        // `.ewe-iconbtn.is-selected` drops its outline; `.ewe-btn.is-selected` turns it accent-text
        (_, true, _) if icon_only => (Some(c.accent_subtle), None, c.accent_text),
        (_, true, _) => (Some(c.accent_subtle), Some(c.accent_text), c.accent_text),
        (Variant::Primary, _, Active) => (Some(c.accent), None, c.on_accent),
        (Variant::Primary, _, Hovered) => (Some(c.accent_hover), None, c.on_accent),
        (Variant::Primary, _, Pressed) => (Some(c.accent_pressed), None, c.on_accent),
        (Variant::Danger, _, Active) => (Some(c.danger), None, c.on_status),
        (Variant::Danger, _, Hovered) => (Some(c.danger.mix(c.text_primary, 0.12)), None, c.on_status),
        (Variant::Danger, _, Pressed) => (Some(c.danger.mix(c.text_primary, 0.24)), None, c.on_status),
        (Variant::Ghost, _, Active) => (None, None, c.text_primary),
        (Variant::Inverse, _, Active) => (Some(c.on_accent), None, c.accent),
        (Variant::Inverse, _, Hovered) => (Some(c.on_accent.mix(c.accent, 0.12)), None, c.accent),
        (Variant::Inverse, _, Pressed) => (Some(c.on_accent.mix(c.accent, 0.24)), None, c.accent),
        (_, _, Hovered) => (Some(c.surface_hover), Some(c.border_strong), c.text_primary),
        (_, _, Pressed) => (Some(c.surface_pressed), Some(c.border_strong), c.text_primary),
        (Variant::Secondary, _, Active) => (Some(c.surface_raised), Some(c.border_strong), c.text_primary),
    };
    // ghost groups have no outlines at all
    let line = if variant == Variant::Ghost && status != Disabled { None } else { line };
    iced_button::Style {
        background: fill.map(bg),
        text_color: color(ink),
        border: Border {
            color: line.map(color).unwrap_or(iced::Color::TRANSPARENT),
            width: if line.is_some() { t.shape.border_1 } else { 0.0 },
            radius,
        },
        shadow: Shadow::default(),
        snap: true,
    }
}

// ---------------------------------------------------------------------------
// Button group
// ---------------------------------------------------------------------------

/// One button of a group: a label, a label with an icon, or an icon alone.
pub struct GroupItem<'a, Message> {
    label: Option<String>,
    icon: Option<&'a str>,
    name: Option<String>,
    selected: bool,
    on_press: Option<Message>,
}

impl<'a, Message> GroupItem<'a, Message> {
    pub fn new(label: impl Into<String>) -> Self {
        GroupItem { label: Some(label.into()), icon: None, name: None, selected: false, on_press: None }
    }
    /// An icon button named by `name` (its tooltip).
    pub fn icon_only(icon: &'a str, name: impl Into<String>) -> Self {
        GroupItem { label: None, icon: Some(icon), name: Some(name.into()), selected: false, on_press: None }
    }
    /// An icon before the label.
    pub fn icon(mut self, name: &'a str) -> Self {
        self.icon = Some(name);
        self
    }
    /// The chosen option of a toggle group.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
    pub fn on_press(mut self, message: Message) -> Self {
        self.on_press = Some(message);
        self
    }
    pub fn on_press_maybe(mut self, message: Option<Message>) -> Self {
        self.on_press = message;
        self
    }
}

/// A button group. Build with [`button_group`].
pub struct ButtonGroup<'a, Message> {
    items: Vec<GroupItem<'a, Message>>,
    size: ControlSize,
}

/// Related secondary buttons joined into one control (at most five): a toggle
/// group (items `.selected`), an icon group, or an action group.
pub fn button_group<'a, Message>(items: impl IntoIterator<Item = GroupItem<'a, Message>>) -> ButtonGroup<'a, Message> {
    ButtonGroup { items: items.into_iter().collect(), size: ControlSize::Md }
}

impl<'a, Message: Clone + 'a> ButtonGroup<'a, Message> {
    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = size;
        self
    }
}

fn label_row<'a, Message: 'a>(
    label: Option<String>,
    icon_name: Option<&'a str>,
    size: ControlSize,
) -> Element<'a, Message> {
    let m = size.button();
    let mut r = row![].spacing(m.gap).align_y(Alignment::Center);
    if let Some(name) = icon_name {
        r = r.push(icon(name).px(if label.is_some() { m.icon } else { size.icon_button().1 }));
    }
    if let Some(l) = label {
        r = r.push(
            text(l)
                .size(m.font_size)
                .line_height(Pixels(m.line_height))
                .font(font::sans(iced::font::Weight::Medium))
                .wrapping(text::Wrapping::None),
        );
    }
    r.into()
}

impl<'a, Message: Clone + 'a> From<ButtonGroup<'a, Message>> for Element<'a, Message> {
    fn from(g: ButtonGroup<'a, Message>) -> Self {
        let t = theme::tokens();
        let m = g.size.button();
        let n = g.items.len();
        let raised = g.items.iter().position(|i| i.selected);
        let children = g
            .items
            .into_iter()
            .enumerate()
            .map(|(i, item)| {
                let position = Position::of(i, n);
                let icon_only = item.label.is_none();
                let selected = item.selected;
                let content = container(label_row(item.label, item.icon, g.size)).center(Length::Fill);
                let b = iced_button(content)
                    .padding(if icon_only { Padding::ZERO } else { Padding::from([0.0, m.padding_x]) })
                    .height(m.height)
                    .width(if icon_only { Length::Fixed(m.height) } else { Length::Shrink })
                    .on_press_maybe(item.on_press.clone())
                    .class(BtnClass::custom(move |th: &Theme, status| {
                        group_style(th, status, Variant::Secondary, position, selected, icon_only)
                    }));
                let f = focusable(b).on_activate_maybe(item.on_press).ring(Ring::Outside).radius(t.shape.primary);
                match (icon_only, item.name) {
                    (true, Some(name)) => tooltip(f, name).into(),
                    _ => f.into(),
                }
            })
            .collect();
        focus::group(Element::new(Attached { children, overlap: t.shape.border_1, raised }))
            .axis(Axis::Horizontal)
            .into()
    }
}

// ---------------------------------------------------------------------------
// Split button
// ---------------------------------------------------------------------------

/// A split button. Build with [`split_button`].
pub struct SplitButton<'a, Message> {
    label: String,
    icon: Option<&'a str>,
    variant: Variant,
    size: ControlSize,
    on_press: Option<Message>,
    on_menu: Option<Message>,
    menu_label: String,
}

/// The most common action, and a `chevron-down` that opens a Menu of its
/// variants ([`SplitButton::on_menu`]: the app opens the menu). Without
/// messages both parts are disabled.
pub fn split_button<'a, Message>(label: impl Into<String>) -> SplitButton<'a, Message> {
    let label = label.into();
    SplitButton {
        menu_label: crate::tr!("libewe-more-options", action = label.to_lowercase()),
        label,
        icon: None,
        variant: Variant::Primary,
        size: ControlSize::Md,
        on_press: None,
        on_menu: None,
    }
}

impl<'a, Message: Clone + 'a> SplitButton<'a, Message> {
    /// The main action.
    pub fn on_press(mut self, message: Message) -> Self {
        self.on_press = Some(message);
        self
    }
    pub fn on_press_maybe(mut self, message: Option<Message>) -> Self {
        self.on_press = message;
        self
    }
    /// The chevron: the app opens the menu of variants.
    pub fn on_menu(mut self, message: Message) -> Self {
        self.on_menu = Some(message);
        self
    }
    /// Primary (default) or Secondary.
    pub fn variant(mut self, variant: Variant) -> Self {
        self.variant = variant;
        self
    }
    pub fn icon(mut self, name: &'a str) -> Self {
        self.icon = Some(name);
        self
    }
    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = size;
        self
    }
    /// The arrow's name ("More install options" by default).
    pub fn menu_label(mut self, label: impl Into<String>) -> Self {
        self.menu_label = label.into();
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        if disabled {
            self.on_press = None;
            self.on_menu = None;
        }
        self
    }
}

impl<'a, Message: Clone + 'a> From<SplitButton<'a, Message>> for Element<'a, Message> {
    fn from(sb: SplitButton<'a, Message>) -> Self {
        let t = theme::tokens();
        let m = sb.size.button();
        let variant = sb.variant;
        let main = iced_button(container(label_row(Some(sb.label), sb.icon, sb.size)).center_y(Length::Fill))
            .padding(Padding::from([0.0, m.padding_x]))
            .height(m.height)
            .on_press_maybe(sb.on_press.clone())
            .class(BtnClass::custom(move |th: &Theme, st| group_style(th, st, variant, Position::First, false, false)));
        let chevron = container(icon("chevron-down").px(m.icon)).center(Length::Fill);
        // a primary split button: a 1px on-accent line at 30 % between the parts
        let enabled = sb.on_press.is_some() || sb.on_menu.is_some();
        let arrow_content: Element<'a, Message> = if variant == Variant::Primary && enabled {
            row![
                container(space().width(t.shape.border_1).height(Length::Fill))
                    .class(Container::fill(t.color.on_accent.with_alpha(0.3))),
                chevron
            ]
            .into()
        } else {
            chevron.into()
        };
        let arrow = iced_button(arrow_content)
            .padding(0)
            .height(m.height)
            .width(m.height)
            .on_press_maybe(sb.on_menu.clone())
            .class(BtnClass::custom(move |th: &Theme, st| group_style(th, st, variant, Position::Last, false, false)));
        // outlined parts share their border; filled primary parts just touch
        let overlap = if variant == Variant::Primary && enabled { 0.0 } else { t.shape.border_1 };
        let children = vec![
            focusable(main).on_activate_maybe(sb.on_press).ring(Ring::Outside).radius(t.shape.primary).into(),
            tooltip(
                focusable(arrow).on_activate_maybe(sb.on_menu).ring(Ring::Outside).radius(t.shape.primary),
                sb.menu_label,
            )
            .into(),
        ];
        focus::group(Element::new(Attached { children, overlap, raised: None })).axis(Axis::Horizontal).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_outer_corners_are_rounded() {
        assert_eq!(Position::of(0, 1), Position::Only);
        assert_eq!(Position::of(0, 3), Position::First);
        assert_eq!(Position::of(1, 3), Position::Middle);
        assert_eq!(Position::of(2, 3), Position::Last);
        let r = Position::First.radius(8.0);
        assert_eq!((r.top_left, r.top_right, r.bottom_right, r.bottom_left), (8.0, 0.0, 0.0, 8.0));
        let r = Position::Last.radius(8.0);
        assert_eq!((r.top_left, r.top_right, r.bottom_right, r.bottom_left), (0.0, 8.0, 8.0, 0.0));
    }

    #[test]
    fn a_selected_toggle_is_outlined_in_accent_text() {
        let th = Theme::ewe_dark();
        let c = th.colors();
        let s = group_style(&th, iced_button::Status::Active, Variant::Secondary, Position::Middle, true, false);
        assert_eq!(s.border.color, color(c.accent_text));
        assert_eq!(s.background, Some(bg(c.accent_subtle)));
        let s = group_style(&th, iced_button::Status::Active, Variant::Secondary, Position::Middle, false, false);
        assert_eq!(s.border.color, color(c.border_strong));
    }
}
