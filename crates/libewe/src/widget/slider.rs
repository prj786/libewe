//! Slider (`Slider` card): a value from a continuous or stepped range.
//!
//! ```ignore
//! use ewe::widget::{slider, ControlSize};
//! slider(0.0..=100.0, self.volume)
//!     .on_change(Msg::Volume)
//!     .icons("volume-1", "volume-2")
//!     .value_label(format!("{:.0}%", self.volume))
//! slider(100.0..=200.0, self.scale)
//!     .on_change(Msg::Scale)
//!     .step(25.0)
//!     .tick_labels([(100.0, "100%"), (125.0, "125%"), (150.0, "150%"), (175.0, "175%"), (200.0, "200%")])
//! slider(0.0..=100.0, self.volume).on_change(Msg::Volume).size(ControlSize::Lg)   // the volume popup
//! ```
//!
//! A custom widget rather than iced's slider: the card wants a hover halo
//! around the thumb, a disabled look, the lg size, tick marks below the track
//! and focus. Clicking the track moves the thumb there; dragging applies live;
//! stepped sliders snap. With focus, Left/Right (or Down/Up) move one step,
//! Page Up/Page Down ten, Home/End to the ends.

use std::ops::RangeInclusive;

use iced::advanced::layout::{self, Layout};
use iced::advanced::text::{self as core_text, Renderer as _};
use iced::advanced::widget::operation::Focusable as _;
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell, mouse, renderer};
use iced::alignment::Vertical;
use iced::keyboard::{self, Key, key::Named};
use iced::widget::{container, row, text};
use iced::{Alignment, Event, Length, Padding, Pixels, Point, Rectangle, Size, touch, window};

use crate::focus::{self, Ring};
use crate::icon::icon;
use crate::theme::{self, Text as TextClass, Theme, bg, color, rounded};
use crate::typography::{Type, styled};
use crate::widget::size::ControlSize;
use crate::{Element, font};

type Renderer = iced::Renderer;

/// Track height, thumb, icon.
/// md (the default): a 4px track, 12px thumb, 16px icons — Settings, quick
/// settings. lg: 8px, 16px, 20px — volume and brightness popups. (sm → md;
/// xl, 2xl → lg.)
fn metrics(size: ControlSize) -> (f32, f32, f32) {
    let t = theme::tokens();
    let s = &t.size;
    match size.md_or_lg() {
        ControlSize::Lg => (s.space_s, s.icon_md, s.icon_lg),
        _ => (s.space_xs, s.icon_xs, s.icon_md),
    }
}

/// The value under `x` on a track from `left` of width `width`, snapped.
pub(crate) fn value_at(x: f32, left: f32, width: f32, min: f32, max: f32, step: Option<f32>) -> f32 {
    let k = if width > 0.0 { ((x - left) / width).clamp(0.0, 1.0) } else { 0.0 };
    snap(min + k * (max - min), min, max, step)
}

/// `v` on the step grid from `min`, inside the range.
pub(crate) fn snap(v: f32, min: f32, max: f32, step: Option<f32>) -> f32 {
    let (lo, hi) = if min <= max { (min, max) } else { (max, min) };
    let v = match step {
        Some(st) if st > 0.0 => min + ((v - min) / st).round() * st,
        _ => v,
    };
    v.clamp(lo, hi)
}

/// Where `v` sits on the track, 0–1.
fn fraction(v: f32, min: f32, max: f32) -> f32 {
    if (max - min).abs() < f32::EPSILON { 0.0 } else { ((v - min) / (max - min)).clamp(0.0, 1.0) }
}

#[derive(Debug, Default)]
struct State {
    focus: focus::State,
    dragging: bool,
}

/// The track, fill, ticks, labels and thumb.
struct Track<'a, Message> {
    min: f32,
    max: f32,
    value: f32,
    step: Option<f32>,
    size: ControlSize,
    ticks: Vec<(f32, Option<String>)>,
    on_change: Option<Box<dyn Fn(f32) -> Message + 'a>>,
    on_release: Option<Message>,
    last: Option<bool>,
}

impl<'a, Message: Clone> Track<'a, Message> {
    /// The band the thumb moves in: the thumb plus its hover halo.
    fn band(&self) -> f32 {
        let (_, thumb, _) = metrics(self.size);
        thumb + 2.0 * theme::tokens().size.space_xs
    }

    fn height(&self) -> f32 {
        let t = theme::tokens();
        let s = &t.size;
        let (track, _, _) = metrics(self.size);
        let band = self.band();
        if self.ticks.is_empty() {
            return band;
        }
        // ticks: space-xs tall, space-xs below the track
        let ticks_end = band / 2.0 + track / 2.0 + 2.0 * s.space_xs;
        let labelled = self.ticks.iter().any(|(_, l)| l.is_some());
        ticks_end.max(band) + if labelled { s.space_xxs + s.line_xs } else { 0.0 }
    }

    fn publish(&self, v: f32, shell: &mut Shell<'_, Message>) {
        if (v - self.value).abs() > f32::EPSILON
            && let Some(f) = &self.on_change
        {
            shell.publish(f(v));
        }
    }

    fn key_step(&self, key: &Key) -> Option<f32> {
        let unit = self.step.unwrap_or((self.max - self.min) / 100.0);
        Some(match key {
            Key::Named(Named::ArrowRight | Named::ArrowUp) => self.value + unit,
            Key::Named(Named::ArrowLeft | Named::ArrowDown) => self.value - unit,
            Key::Named(Named::PageUp) => self.value + 10.0 * unit,
            Key::Named(Named::PageDown) => self.value - 10.0 * unit,
            Key::Named(Named::Home) => self.min,
            Key::Named(Named::End) => self.max,
            _ => return None,
        })
    }
}

impl<'a, Message: Clone + 'a> Widget<Message, Theme, Renderer> for Track<'a, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }
    fn diff(&self, tree: &mut Tree) {
        if self.on_change.is_none() {
            tree.state.downcast_mut::<State>().focus.unfocus();
        }
    }
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fixed(self.height()))
    }
    fn layout(&mut self, _tree: &mut Tree, _renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let h = self.height();
        layout::Node::new(limits.resolve(Length::Fill, Length::Fixed(h), Size::new(0.0, h)))
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, _renderer: &Renderer, operation: &mut dyn Operation) {
        if self.on_change.is_some() {
            operation.focusable(None, layout.bounds(), &mut tree.state.downcast_mut::<State>().focus);
        }
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let b = layout.bounds();
        let band = Rectangle::new(b.position(), Size::new(b.width, self.band()));
        let enabled = self.on_change.is_some();
        let state = tree.state.downcast_mut::<State>();
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(_)) | Event::Touch(touch::Event::FingerPressed { .. }) => {
                let left =
                    matches!(event, Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) | Event::Touch(_));
                let was_visible = state.focus.visible;
                if enabled && let Some(p) = cursor.position_over(band) {
                    state.focus.focused = true;
                    state.focus.visible = false;
                    if left {
                        state.dragging = true;
                        let v = value_at(p.x, b.x, b.width, self.min, self.max, self.step);
                        self.publish(v, shell);
                        shell.capture_event();
                    }
                } else if state.focus.focused {
                    state.focus.unfocus();
                }
                if was_visible {
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) | Event::Touch(touch::Event::FingerMoved { .. })
                if state.dragging =>
            {
                if let Some(p) = cursor.position() {
                    let v = value_at(p.x, b.x, b.width, self.min, self.max, self.step);
                    self.publish(v, shell);
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerLifted { .. } | touch::Event::FingerLost { .. })
                if state.dragging =>
            {
                state.dragging = false;
                if let Some(m) = self.on_release.clone() {
                    shell.publish(m);
                }
                shell.capture_event();
            }
            Event::Keyboard(keyboard::Event::KeyPressed { key, .. })
                if enabled && state.focus.focused && !shell.is_event_captured() =>
            {
                if let Some(v) = self.key_step(key) {
                    let v = snap(v, self.min, self.max, self.step);
                    self.publish(v, shell);
                    if let Some(m) = self.on_release.clone() {
                        shell.publish(m);
                    }
                    shell.capture_event();
                }
            }
            Event::Window(window::Event::RedrawRequested(_)) => {
                self.last = Some(cursor.is_over(band) || state.dragging);
            }
            _ => {}
        }
        if self.last.is_some_and(|l| l != (cursor.is_over(band) || state.dragging)) {
            shell.request_redraw();
        }
    }
    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        let state = tree.state.downcast_ref::<State>();
        let t = theme.tokens();
        let c = &t.color;
        let s = &t.size;
        let b = layout.bounds();
        let (track_h, thumb, _) = metrics(self.size);
        let enabled = self.on_change.is_some();
        let cy = b.y + self.band() / 2.0;
        let quad = |bounds: Rectangle, radius: f32| renderer::Quad {
            bounds,
            border: rounded(radius),
            ..renderer::Quad::default()
        };

        let track = Rectangle::new(Point::new(b.x, cy - track_h / 2.0), Size::new(b.width, track_h));
        renderer.fill_quad(quad(track, t.shape.full), bg(c.surface_hover));
        let k = fraction(self.value, self.min, self.max);
        let x = b.x + k * b.width;
        let fill = if enabled { c.accent } else { c.text_disabled };
        if k > 0.0 {
            renderer
                .fill_quad(quad(Rectangle::new(track.position(), Size::new(x - b.x, track_h)), t.shape.full), bg(fill));
        }

        // ticks and their labels
        let tick_top = cy + track_h / 2.0 + s.space_xs;
        let last = self.ticks.len().saturating_sub(1);
        for (i, (v, label)) in self.ticks.iter().enumerate() {
            let tx = b.x + fraction(*v, self.min, self.max) * b.width;
            let w = t.shape.border_1;
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle::new(Point::new(tx - w / 2.0, tick_top), Size::new(w, s.space_xs)),
                    ..renderer::Quad::default()
                },
                bg(c.border_strong),
            );
            if let Some(label) = label {
                // `.ewe-slider__labels`: spread edge to edge, 8px past the track
                let (align, ax) = match i {
                    0 => (core_text::Alignment::Left, b.x - s.space_s),
                    i if i == last => (core_text::Alignment::Right, b.x + b.width + s.space_s),
                    _ => (core_text::Alignment::Center, tx),
                };
                renderer.fill_text(
                    core_text::Text {
                        content: label.clone(),
                        bounds: Size::new(f32::INFINITY, s.line_xs),
                        size: Pixels(s.font_xs),
                        line_height: core_text::LineHeight::Absolute(Pixels(s.line_xs)),
                        font: font::SANS,
                        align_x: align,
                        align_y: Vertical::Top,
                        shaping: core_text::Shaping::Advanced,
                        wrapping: core_text::Wrapping::None,
                    },
                    Point::new(ax, tick_top + s.space_xs + s.space_xxs),
                    color(c.text_muted),
                    *viewport,
                );
            }
        }

        let knob = Rectangle::new(Point::new(x - thumb / 2.0, cy - thumb / 2.0), Size::new(thumb, thumb));
        let band = Rectangle::new(b.position(), Size::new(b.width, self.band()));
        if enabled && (cursor.is_over(band) || state.dragging) {
            let halo = thumb + 2.0 * s.space_xs;
            renderer.fill_quad(
                quad(Rectangle::new(Point::new(x - halo / 2.0, cy - halo / 2.0), Size::new(halo, halo)), t.shape.full),
                bg(c.surface_hover),
            );
        }
        renderer.fill_quad(quad(knob, t.shape.full), bg(if enabled { c.text_primary } else { c.text_disabled }));
        if state.focus.focused && state.focus.visible && enabled {
            focus::draw_ring(renderer, theme, knob, Ring::Outside, t.shape.full);
        }
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        let b = layout.bounds();
        let band = Rectangle::new(b.position(), Size::new(b.width, self.band()));
        match (self.on_change.is_some(), tree.state.downcast_ref::<State>().dragging, cursor.is_over(band)) {
            (true, true, _) => mouse::Interaction::Grabbing,
            (true, false, true) => mouse::Interaction::Grab,
            (false, _, true) => mouse::Interaction::NotAllowed,
            _ => mouse::Interaction::None,
        }
    }
}

/// A slider. Build with [`slider`].
pub struct Slider<'a, Message> {
    track: Track<'a, Message>,
    disabled: bool,
    start_icon: Option<&'a str>,
    end_icon: Option<&'a str>,
    value_label: Option<String>,
    width: Length,
}

/// A slider over `range` showing `value`. Without [`Slider::on_change`] it is
/// disabled.
pub fn slider<'a, Message>(range: RangeInclusive<f32>, value: f32) -> Slider<'a, Message> {
    Slider {
        track: Track {
            min: *range.start(),
            max: *range.end(),
            value,
            step: None,
            size: ControlSize::Md,
            ticks: Vec::new(),
            on_change: None,
            on_release: None,
            last: None,
        },
        disabled: false,
        start_icon: None,
        end_icon: None,
        value_label: None,
        width: Length::Fill,
    }
}

impl<'a, Message: Clone + 'a> Slider<'a, Message> {
    /// The new value, live while dragging (and on every key press).
    pub fn on_change(mut self, f: impl Fn(f32) -> Message + 'a) -> Self {
        self.track.on_change = Some(Box::new(f));
        self
    }
    /// Snap to multiples of `step` from the start of the range.
    pub fn step(mut self, step: f32) -> Self {
        self.track.step = (step > 0.0).then_some(step);
        self
    }
    /// md (default) or lg — see the Slider card.
    pub fn size(mut self, size: ControlSize) -> Self {
        self.track.size = size;
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    /// Low and high icons at either end (`volume-1`, `volume-2`).
    pub fn icons(mut self, start: &'a str, end: &'a str) -> Self {
        self.start_icon = Some(start);
        self.end_icon = Some(end);
        self
    }
    /// One icon before the track (the volume popup).
    pub fn start_icon(mut self, name: &'a str) -> Self {
        self.start_icon = Some(name);
        self
    }
    /// The value at the end, in Geist Mono 12 weight 500, right-aligned in a
    /// 36px column so it doesn't shift ("64%").
    pub fn value_label(mut self, label: impl Into<String>) -> Self {
        self.value_label = Some(label.into());
        self
    }
    /// Tick marks at these values (no labels).
    pub fn ticks(mut self, values: impl IntoIterator<Item = f32>) -> Self {
        self.track.ticks = values.into_iter().map(|v| (v, None)).collect();
        self
    }
    /// Tick marks with `caption` labels under them.
    pub fn tick_labels<S: Into<String>>(mut self, ticks: impl IntoIterator<Item = (f32, S)>) -> Self {
        self.track.ticks = ticks.into_iter().map(|(v, l)| (v, Some(l.into()))).collect();
        self
    }
    /// When a drag (or a key press) ends — to write the setting once.
    pub fn on_release(mut self, message: Message) -> Self {
        self.track.on_release = Some(message);
        self
    }
    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }
}

impl<'a, Message: Clone + 'a> From<Slider<'a, Message>> for Element<'a, Message> {
    fn from(mut sl: Slider<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let (_, _, icon_px) = metrics(sl.track.size);
        if sl.disabled {
            sl.track.on_change = None;
        }
        let enabled = sl.track.on_change.is_some();
        let tone = if enabled { TextClass::Secondary } else { TextClass::Disabled };
        let band = sl.track.band();
        let stepped = !sl.track.ticks.is_empty();
        // with ticks below, the icons line up with the band, not the whole widget
        let side = |e: Element<'a, Message>| -> Element<'a, Message> {
            if stepped {
                container(e).padding(Padding { top: ((band - icon_px) / 2.0).max(0.0), ..Padding::ZERO }).into()
            } else {
                e
            }
        };
        let mut r = row![]
            .spacing(s.space_s)
            .align_y(if stepped { Alignment::Start } else { Alignment::Center })
            .width(sl.width);
        if let Some(name) = sl.start_icon {
            r = r.push(side(icon(name).px(icon_px).class(tone).into()));
        }
        r = r.push(Element::new(sl.track));
        if let Some(name) = sl.end_icon {
            r = r.push(side(icon(name).px(icon_px).class(tone).into()));
        }
        if let Some(v) = sl.value_label {
            r = r.push(side(
                styled(Type::MonoNumeric, v)
                    .class(tone)
                    .wrapping(text::Wrapping::None)
                    .width(s.space_lg + s.space_xs)
                    .align_x(iced::alignment::Horizontal::Right)
                    .into(),
            ));
        }
        r.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_map_to_values_and_snap() {
        assert_eq!(value_at(50.0, 0.0, 100.0, 0.0, 100.0, None), 50.0);
        assert_eq!(value_at(-20.0, 0.0, 100.0, 0.0, 100.0, None), 0.0, "clamped at the start");
        assert_eq!(value_at(500.0, 0.0, 100.0, 0.0, 100.0, None), 100.0, "clamped at the end");
        // Scale: 100–200 % in steps of 25
        assert_eq!(value_at(40.0, 0.0, 100.0, 100.0, 200.0, Some(25.0)), 150.0);
        assert_eq!(value_at(10.0, 0.0, 100.0, 100.0, 200.0, Some(25.0)), 100.0);
        assert_eq!(value_at(0.0, 0.0, 0.0, 10.0, 20.0, None), 10.0, "a zero-width track is safe");
    }

    #[test]
    fn snapping_stays_in_range() {
        assert_eq!(snap(203.0, 100.0, 200.0, Some(25.0)), 200.0);
        assert!((snap(0.33, 0.0, 1.0, Some(0.1)) - 0.3).abs() < 1e-6);
        assert_eq!(snap(7.0, 0.0, 10.0, None), 7.0);
    }
}
