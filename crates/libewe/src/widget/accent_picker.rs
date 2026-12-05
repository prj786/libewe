//! Accent picker (`AccentPicker` card): the colour buttons, switches, the focus
//! ring and window borders follow.
//!
//! ```ignore
//! use ewe::widget::accent_picker;
//! let t = ewe::theme::tokens();
//! accent_picker(&t.accent_presets, self.accent)
//!     .on_change(|p| Msg::Accent(p.color))
//!     .on_custom(Msg::OpenCustomAccent)     // the dashed `+` swatch
//! ```
//!
//! The presets come from the token file (`accent_presets`: name, colour and the
//! ink that reads on it) or from the caller. A radio group: Tab enters, the
//! arrow keys move the selection. The custom-colour popover (saturation field,
//! hue slider, hex field) is the app's: `on_custom` asks for it.

use iced::widget::canvas::{Canvas, Frame, Geometry, Path, Program};
use iced::widget::{button as iced_button, container, row};
use iced::{Border, Length, Point, Rectangle, Shadow, mouse};

use super::marks::dashed_circle;
use super::tooltip::tooltip;
use crate::Element;
use crate::focus::{self, Axis, Ring, focusable};
use crate::icon::icon;
use crate::theme::{self, Button as BtnClass, Container, Text as TextClass, Theme, bg, color, outline};
use crate::widget::size::ControlSize;
use ewe_tokens::{AccentPreset, Rgba};

type Renderer = iced::Renderer;

/// An accent picker. Build with [`accent_picker`].
pub struct AccentPicker<'a, Message> {
    presets: &'a [AccentPreset],
    value: Rgba,
    on_change: Option<Box<dyn Fn(AccentPreset) -> Message + 'a>>,
    on_custom: Option<Message>,
    size: ControlSize,
}

/// Swatches for `presets`, with the one matching `value` selected. Without
/// [`AccentPicker::on_change`] the swatches are disabled.
pub fn accent_picker<'a, Message>(presets: &'a [AccentPreset], value: Rgba) -> AccentPicker<'a, Message> {
    AccentPicker { presets, value, on_change: None, on_custom: None, size: ControlSize::Md }
}

impl<'a, Message: Clone + 'a> AccentPicker<'a, Message> {
    /// The preset pressed (or reached with the arrow keys).
    pub fn on_change(mut self, f: impl Fn(AccentPreset) -> Message + 'a) -> Self {
        self.on_change = Some(Box::new(f));
        self
    }
    /// Show the custom swatch (dashed, `plus`); pressing it sends this. When
    /// `value` is not a preset, the custom swatch shows it, selected.
    pub fn on_custom(mut self, message: Message) -> Self {
        self.on_custom = Some(message);
        self
    }
    /// md: 28px swatches (the default). lg: 32px (`.ewe-swatch--lg`).
    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = size;
        self
    }
}

/// Whether two colours are the same accent (hex equality).
pub(crate) fn same(a: Rgba, b: Rgba) -> bool {
    a.to_hex() == b.to_hex()
}

/// The swatch's outer ring: 2px of the surface, then 2px in the ring colour.
fn ring_style(selected: bool) -> impl Fn(&Theme, iced_button::Status) -> iced_button::Style {
    move |th: &Theme, status| {
        let t = th.tokens();
        let c = &t.color;
        let ring = match (selected, status) {
            (true, _) => Some(c.text_primary),
            (false, iced_button::Status::Hovered | iced_button::Status::Pressed) => Some(c.border_strong),
            _ => None,
        };
        iced_button::Style {
            background: None,
            text_color: color(c.text_primary),
            border: match ring {
                Some(r) => outline(r, t.shape.border_2, t.shape.full),
                None => Border { radius: t.shape.full.into(), ..Border::default() },
            },
            shadow: Shadow::default(),
            snap: true,
        }
    }
}

/// The dashed custom swatch.
struct Custom;

impl<Message> Program<Message, Theme, Renderer> for Custom {
    type State = ();
    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let t = theme.tokens();
        let c = &t.color;
        let mut frame = Frame::new(renderer, bounds.size());
        let side = bounds.width.min(bounds.height);
        frame.fill(&Path::circle(Point::new(side / 2.0, side / 2.0), side / 2.0), color(c.surface_sunken));
        dashed_circle(&mut frame, side, t.shape.border_1, 3.0 * t.shape.border_1, color(c.border_strong));
        vec![frame.into_geometry()]
    }
}

impl<'a, Message: Clone + 'a> From<AccentPicker<'a, Message>> for Element<'a, Message> {
    fn from(p: AccentPicker<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let d = if p.size.md_or_lg() == ControlSize::Lg { s.control_lg } else { s.control_md };
        // the rings sit in the 8px gap: each slot is the swatch plus 2 × (2 + 2)
        let rim = 2.0 * t.shape.border_2;
        let slot = d + 2.0 * rim;
        let gap = (s.space_s - 2.0 * rim).max(0.0);
        let mut stops = Vec::new();
        let mut items = row![].spacing(gap);
        let mut matched = false;
        for preset in p.presets {
            let selected = same(preset.color, p.value);
            matched |= selected;
            let press = p.on_change.as_ref().map(|f| f(preset.clone()));
            stops.push(press.clone());
            let (fill, ink) = (preset.color, preset.ink);
            let mut disc = container(if selected {
                Element::from(icon("check").px(s.icon_sm).class(TextClass::Role(ink)))
            } else {
                Element::from(iced::widget::space())
            })
            .center(d)
            .class(Container::custom(move |th: &Theme| iced::widget::container::Style {
                background: Some(bg(fill)),
                border: outline(th.colors().border_subtle, th.tokens().shape.border_1, th.tokens().shape.full),
                ..iced::widget::container::Style::default()
            }));
            disc = disc.width(d).height(d);
            let b = iced_button(container(disc).center(Length::Fill))
                .padding(0)
                .width(slot)
                .height(slot)
                .on_press_maybe(press.clone())
                .class(BtnClass::custom(ring_style(selected)));
            let f = focusable(b).on_activate_maybe(press).ring(Ring::Outside).radius(t.shape.full);
            items = items.push(tooltip(f, preset.name.clone()));
        }
        if let Some(custom) = p.on_custom {
            let selected = !matched;
            let inner: Element<'a, Message> = if selected {
                // a custom accent in use: shown like a preset, with a readable check
                let value = p.value;
                let ink = if value.contrast(c_black()) >= value.contrast(c_white()) { c_black() } else { c_white() };
                container(icon("check").px(s.icon_sm).class(TextClass::Role(ink)))
                    .center(d)
                    .class(Container::custom(move |th: &Theme| iced::widget::container::Style {
                        background: Some(bg(value)),
                        border: outline(th.colors().border_subtle, th.tokens().shape.border_1, th.tokens().shape.full),
                        ..iced::widget::container::Style::default()
                    }))
                    .into()
            } else {
                iced::widget::stack![
                    Canvas::new(Custom).width(d).height(d),
                    container(icon("plus").px(s.icon_sm).class(TextClass::Secondary)).center(d),
                ]
                .into()
            };
            // not a stop for `on_move`: arrowing onto it only focuses it (Enter opens the popover)
            let b = iced_button(container(inner).center(Length::Fill))
                .padding(0)
                .width(slot)
                .height(slot)
                .on_press(custom.clone())
                .class(BtnClass::custom(ring_style(selected)));
            let f = focusable(b).on_activate(custom).ring(Ring::Outside).radius(t.shape.full);
            items = items.push(tooltip(f, if selected { p.value.to_hex() } else { crate::tr!("libewe-custom-color") }));
        }
        focus::group(items.wrap()).axis(Axis::Horizontal).on_move_maybe(move |i| stops.get(i).cloned().flatten()).into()
    }
}

fn c_black() -> Rgba {
    theme::tokens().color.black
}

fn c_white() -> Rgba {
    theme::tokens().color.neutral_0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_match_by_colour() {
        let p = &ewe_tokens::Tokens::ewe_dark().accent_presets;
        let sky = p.iter().find(|p| p.name == "Sky").unwrap();
        assert!(same(sky.color, Rgba::parse("#62A8F5").unwrap()));
        assert!(!same(sky.color, p[0].color));
    }
}
