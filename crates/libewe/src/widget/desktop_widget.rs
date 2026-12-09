//! A desktop widget's frame (`Desktop widgets` card): the Glass card a
//! plugin's widget sits in on the wallpaper, its hover toolbar, and arrange
//! mode.
//!
//! - The card: `glass-raised`, 1px `glass-border`, `rounded`, `space-s +
//!   space-xs` × `space-md` padding. The widget draws its own content with
//!   the normal type and components. Its edge turns `border-strong` while it
//!   is pointed at and movable; it lifts (`shadow-float`) while dragged.
//! - Pointing at it shows a toolbar inside its top-right corner (`space-xxs`
//!   in): a `surface-overlay` pill with a `border-subtle` edge and two
//!   `control-sm` buttons — the grip (`grip-vertical`; `lock` while locked, a
//!   click unlocks) and the pin (`pin`, `accent-subtle` + `accent-text`
//!   while pinned; `pin-off` otherwise).
//! - Arrange mode: a dashed 1px `accent` outline `space-xs` outside the card
//!   (solid while it is dragged); `space-s` above the outline a row of chips
//!   — the name (solid `accent`), "Pinned", "Lock" (`accent-subtle` when on)
//!   and "Hide" — or below it where the bar would cover them
//!   ([`DesktopWidget::chips_below`]); and the `focus-ring` `space-xxs`
//!   outside the outline on the widget the arrow keys move
//!   ([`DesktopWidget::key_focused`]). [`arrange_hint`] is the mode's pill.
//!
//! **Where the card is.** Outside arrange mode the frame's box IS the card.
//! In it the outline, the ring and the chips sit outside the card, so the box
//! grows around it: [`DesktopWidget::inset`] says by how much on each side. A
//! host that keeps a widget at (x, y) puts the frame at (x − left, y − top),
//! and the card stays put when the mode starts.
//!
//! Moving it is the desktop surface's: the shell places the frame and saves
//! where a drag ends. The frame reports the person's choices: `on_pin`,
//! `on_lock` (each with the state asked for) and `on_hide`.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::Tree;
use iced::advanced::{Widget, mouse, renderer};
use iced::widget::canvas::{self, LineDash, Path, Stroke};
use iced::widget::{button as iced_button, column, container, hover, row, space, stack, text};
use iced::{Alignment, Border, Length, Padding, Point, Rectangle, Shadow, Size, Vector};

use crate::focus::{Ring, focusable};
use crate::icon::{IconSize, icon};
use crate::theme::{self, Button as BtnClass, Container, Text as TextClass, Theme, Tokens};
use crate::widget::button::icon_button;
use crate::widget::kbd::kbd;
use crate::widget::size::ControlSize;
use crate::{Element, Renderer, font, tr};

/// A desktop widget's frame. Build with [`desktop_widget`].
pub struct DesktopWidget<'a, Message> {
    content: Element<'a, Message>,
    name: String,
    pinned: bool,
    locked: bool,
    arranging: bool,
    dragging: bool,
    chips_below: bool,
    key_focused: bool,
    on_pin: Option<Box<dyn Fn(bool) -> Message + 'a>>,
    on_lock: Option<Box<dyn Fn(bool) -> Message + 'a>>,
    on_hide: Option<Message>,
}

/// The frame around a widget's content; `name` is the plugin's widget name.
pub fn desktop_widget<'a, Message>(
    content: impl Into<Element<'a, Message>>,
    name: impl Into<String>,
) -> DesktopWidget<'a, Message> {
    DesktopWidget {
        content: content.into(),
        name: name.into(),
        pinned: false,
        locked: false,
        arranging: false,
        dragging: false,
        chips_below: false,
        key_focused: false,
        on_pin: None,
        on_lock: None,
        on_hide: None,
    }
}

impl<'a, Message: Clone + 'a> DesktopWidget<'a, Message> {
    /// Kept above the windows.
    pub fn pinned(mut self, pinned: bool) -> Self {
        self.pinned = pinned;
        self
    }

    /// Dragging is off.
    pub fn locked(mut self, locked: bool) -> Self {
        self.locked = locked;
        self
    }

    /// Arrange mode (Super+Shift+W): the outline and the chips.
    pub fn arranging(mut self, arranging: bool) -> Self {
        self.arranging = arranging;
        self
    }

    /// Being dragged: it lifts, and the outline is solid.
    pub fn dragging(mut self, dragging: bool) -> Self {
        self.dragging = dragging;
        self
    }

    /// Arrange mode's chips under the card instead of above it: a widget
    /// near the top of the screen, where the bar would cover them.
    pub fn chips_below(mut self, below: bool) -> Self {
        self.chips_below = below;
        self
    }

    /// The widget the arrow keys move (arrange mode): the focus ring.
    pub fn key_focused(mut self, focused: bool) -> Self {
        self.key_focused = focused;
        self
    }

    /// The pin (toolbar, or the "Pinned" chip): the state asked for.
    pub fn on_pin(mut self, f: impl Fn(bool) -> Message + 'a) -> Self {
        self.on_pin = Some(Box::new(f));
        self
    }

    /// The lock (a click on the grip while locked, or the "Lock" chip).
    pub fn on_lock(mut self, f: impl Fn(bool) -> Message + 'a) -> Self {
        self.on_lock = Some(Box::new(f));
        self
    }

    /// The "Hide" chip.
    pub fn on_hide(mut self, message: Message) -> Self {
        self.on_hide = Some(message);
        self
    }

    /// How far the card sits inside the frame's box on each side: nothing
    /// outside arrange mode; in it the outline (`space-xs`), the focus ring
    /// (`space-xxs` more, only while [`key_focused`](Self::key_focused)) and,
    /// above or below, the chip row with its gap (`control-sm + space-s`).
    /// Put the frame at the card's place less this, and the card does not
    /// move when the mode starts.
    pub fn inset(&self) -> Padding {
        if !self.arranging {
            return Padding::ZERO;
        }
        let t = theme::tokens();
        let s = &t.size;
        let side = s.space_xs + if self.key_focused { s.space_xxs } else { 0.0 };
        // the chips keep their distance to the CARD (space-s + space-xs,
        // the card's "12px above"): the ring, when drawn, eats into the gap
        let chips = s.control_sm + s.space_s + s.space_xs;
        let (top, bottom) = if self.chips_below { (side, chips) } else { (chips, side) };
        Padding { top, right: side, bottom, left: side }
    }
}

/// An arrange-mode chip.
fn chip<'a, Message: Clone + 'a>(
    label: String,
    glyph: Option<&'a str>,
    on: bool,
    name: bool,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    let s = theme::tokens().size;
    let mut r = row![].spacing(s.space_xs).align_y(Alignment::Center);
    if let Some(g) = glyph {
        r = r.push(icon(g).size(IconSize::Xs));
    }
    let weight = if name { 600 } else { 500 };
    r = r.push(text(label).size(s.font_xs).font(font::sans(font::weight(weight))));
    let btn = iced_button(container(r).center_y(Length::Fill))
        .padding([0.0, s.space_s])
        .height(s.control_sm)
        .on_press_maybe(if name { None } else { on_press.clone() })
        .class(BtnClass::Chip { on, name });
    if name {
        btn.into()
    } else {
        focusable(btn).on_activate_maybe(on_press).ring(Ring::Outside).radius(theme::tokens().shape.full).into()
    }
}

/// `shadow-float` as iced draws it (none when the tokens set none).
fn float_shadow(t: &Tokens) -> Shadow {
    match t.shadow.float {
        Some(sh) => Shadow { color: theme::color(sh.color), offset: Vector::new(sh.x, sh.y), blur_radius: sh.blur },
        None => Shadow::default(),
    }
}

/// The Glass card, lifted (`shadow-float`): while it is dragged.
fn lifted_glass<'a>() -> Container<'a> {
    Container::Custom(Box::new(|th: &Theme| {
        let t = th.tokens();
        container::Style {
            background: Some(theme::color(t.color.glass_raised).into()),
            border: Border {
                color: theme::color(t.color.glass_border),
                width: t.shape.border_1,
                radius: t.shape.rounded.into(),
            },
            shadow: float_shadow(t),
            ..container::Style::default()
        }
    }))
}

/// The card's edge while it is pointed at and movable: `border-strong`.
fn strong_edge<'a>() -> Container<'a> {
    Container::Custom(Box::new(|th: &Theme| {
        let t = th.tokens();
        container::Style {
            border: Border {
                color: theme::color(t.color.border_strong),
                width: t.shape.border_1,
                radius: t.shape.rounded.into(),
            },
            ..container::Style::default()
        }
    }))
}

/// The focus ring around the outline: `focus-ring`, `focus-width`.
fn focus_ring<'a>() -> Container<'a> {
    Container::Custom(Box::new(|th: &Theme| {
        let t = th.tokens();
        let radius = t.shape.rounded + t.size.space_xs + t.size.space_xxs;
        container::Style {
            border: Border {
                color: theme::color(t.color.focus_ring),
                width: t.shape.focus_width,
                radius: radius.into(),
            },
            ..container::Style::default()
        }
    }))
}

/// The hint pill: Glass, fully rounded, `shadow-float`.
fn glass_pill<'a>() -> Container<'a> {
    Container::Custom(Box::new(|th: &Theme| {
        let t = th.tokens();
        container::Style {
            background: Some(theme::color(t.color.glass_raised).into()),
            border: Border {
                color: theme::color(t.color.glass_border),
                width: t.shape.border_1,
                radius: t.shape.full.into(),
            },
            shadow: float_shadow(t),
            ..container::Style::default()
        }
    }))
}

/// Arrange mode's outline, drawn over the box it fills: 1px `accent` at the
/// box's edge, corners `rounded + space-xs` (the card's, `space-xs` out),
/// dashed `space-xs` on and off — solid while the widget is dragged.
struct Outline {
    solid: bool,
}

impl<Message> Widget<Message, Theme, Renderer> for Outline {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(&mut self, _tree: &mut Tree, _renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.max())
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        use iced::advanced::graphics::geometry::Renderer as _;
        let b = layout.bounds();
        if b.width < 1.0 || b.height < 1.0 {
            return;
        }
        let t = theme.tokens();
        let width = t.shape.border_1;
        if width <= 0.0 {
            return;
        }
        let h = width / 2.0;
        let path = Path::rounded_rectangle(
            Point::new(h, h),
            Size::new(b.width - width, b.height - width),
            (t.shape.rounded + t.size.space_xs).into(),
        );
        let dash = [t.size.space_xs, t.size.space_xs];
        let line_dash = if self.solid { LineDash::default() } else { LineDash { segments: &dash, offset: 0 } };
        let mut frame = canvas::Frame::new(renderer, b.size());
        frame.stroke(
            &path,
            Stroke { style: canvas::Style::Solid(theme::color(t.color.accent)), width, line_dash, ..Stroke::default() },
        );
        renderer.with_translation(Vector::new(b.x, b.y), |r| r.draw_geometry(frame.into_geometry()));
    }
}

impl<'a, Message: 'a> From<Outline> for Element<'a, Message> {
    fn from(o: Outline) -> Self {
        Element::new(o)
    }
}

/// Arrange mode's hint, once per screen at the bottom of the desktop: a Glass
/// pill — "Drag to move · Pinned stays above windows · Lock stops dragging ·
/// Esc Done" (`control-xl` tall, `space-md` in from its ends).
pub fn arrange_hint<'a, Message: 'a>() -> Element<'a, Message> {
    let t = theme::tokens();
    let s = &t.size;
    let words = |x: String| crate::typography::label(x).class(TextClass::Secondary);
    let r = row![words(tr!("libewe-widget-arrange-hint")), kbd(["Esc"]), words(tr!("libewe-widget-done"))]
        .spacing(s.space_s)
        .align_y(Alignment::Center);
    container(r).center_y(s.control_xl).padding([0.0, s.space_md]).class(glass_pill()).into()
}

impl<'a, Message: Clone + 'a> From<DesktopWidget<'a, Message>> for Element<'a, Message> {
    fn from(w: DesktopWidget<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let card = container(w.content).padding([s.space_s + s.space_xs, s.space_md]).class(if w.dragging {
            lifted_glass()
        } else {
            Container::Glass
        });

        let pin = w.on_pin.as_ref().map(|f| f(!w.pinned));
        let lock = w.on_lock.as_ref().map(|f| f(!w.locked));
        if w.arranging {
            let chips = row![
                chip(w.name, None, false, true, None),
                chip(tr!("libewe-widget-pinned"), Some("pin"), w.pinned, false, pin),
                chip(tr!("libewe-widget-lock"), Some("lock"), w.locked, false, lock),
                chip(tr!("libewe-widget-hide"), Some("eye-off"), false, false, w.on_hide),
            ]
            .spacing(s.space_xs);
            // the outline `space-xs` outside the card, drawn over the box
            let boxed = container(card).padding(s.space_xs);
            let outlined: Element<'a, Message> = stack![boxed, Outline { solid: w.dragging }].into();
            // the ring `space-xxs` outside the outline, eating into the chips' gap
            let (framed, gap): (Element<'a, Message>, f32) = if w.key_focused {
                (container(outlined).padding(s.space_xxs).class(focus_ring()).into(), s.space_s - s.space_xxs)
            } else {
                (outlined, s.space_s)
            };
            let col = if w.chips_below { column![framed, chips] } else { column![chips, framed] };
            return col.spacing(gap).into();
        }

        // the hover toolbar: grip (or the lock that unlocks) and the pin
        let grip: Element<'a, Message> = if w.locked {
            icon_button("lock", tr!("libewe-widget-unlock")).size(ControlSize::Sm).on_press_maybe(lock).into()
        } else {
            icon_button("grip-vertical", tr!("libewe-widget-move")).size(ControlSize::Sm).into()
        };
        let pin_label = if w.pinned { tr!("libewe-widget-unpin") } else { tr!("libewe-widget-pin") };
        let pin_button = icon_button(if w.pinned { "pin" } else { "pin-off" }, pin_label)
            .size(ControlSize::Sm)
            .selected(w.pinned)
            .on_press_maybe(pin);
        let toolbar = container(row![grip, pin_button].spacing(s.space_xxs))
            .padding(s.space_xxs)
            .class(Container::Pill { float: false });
        let at = container(toolbar)
            .padding(Padding { top: s.space_xxs, right: s.space_xxs, ..Padding::ZERO })
            .align_right(Length::Fill);
        // pointed at and movable: the card's edge turns border-strong
        let top: Element<'a, Message> = if w.locked {
            at.into()
        } else {
            let edge = container(space()).width(Length::Fill).height(Length::Fill).class(strong_edge());
            stack![edge, at].into()
        };
        hover(card, top)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame<'a>() -> DesktopWidget<'a, ()> {
        desktop_widget(crate::typography::body("12:00"), "Clock")
    }

    #[test]
    fn outside_arrange_mode_the_frame_is_the_card() {
        assert_eq!(frame().inset(), Padding::ZERO);
        assert_eq!(frame().dragging(true).locked(true).inset(), Padding::ZERO);
    }

    #[test]
    fn in_arrange_mode_the_card_sits_under_the_chips_and_inside_the_outline() {
        let s = theme::tokens().size;
        let chips = s.control_sm + s.space_s + s.space_xs;
        let i = frame().arranging(true).inset();
        assert_eq!((i.left, i.right), (s.space_xs, s.space_xs));
        assert_eq!((i.top, i.bottom), (chips, s.space_xs));
        // the chips below: the same room, under the card
        let i = frame().arranging(true).chips_below(true).inset();
        assert_eq!((i.top, i.bottom), (s.space_xs, chips));
        // the ring is outside the outline, inside the chips' gap
        let i = frame().arranging(true).key_focused(true).inset();
        assert_eq!((i.left, i.top), (s.space_xs + s.space_xxs, chips));
    }

    #[cfg(feature = "shell")]
    #[test]
    fn the_card_measures_the_same_in_both_modes_once_the_inset_is_taken_off() {
        #[cfg(feature = "test-utils")]
        let _pin = crate::test::dark();
        let max = Size::new(1000.0, 1000.0);
        let card = crate::shell::measure(frame().into(), max);
        for f in [frame().arranging(true), frame().arranging(true).key_focused(true).chips_below(true)] {
            let i = f.inset();
            let whole = crate::shell::measure(f.into(), max);
            // the chips row is wider than a small card: the box is as wide
            // as the wider of the two, the card at its left
            assert_eq!(whole.height - i.top - i.bottom, card.height);
            assert!(whole.width >= card.width + i.left + i.right, "{whole:?} vs {card:?} + {i:?}");
        }
    }
}
