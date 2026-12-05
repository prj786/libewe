//! Switch and switch row (`Switch` card).
//!
//! ```ignore
//! use ewe::widget::{switch, switch_row, ControlSize};
//! switch(self.night).on_toggle(Msg::Night)
//! switch_row("Night light", self.night)
//!     .description("Warmer colors after sunset")
//!     .on_toggle(Msg::Night)               // the whole row toggles
//! ```
//!
//! A custom widget rather than iced's toggler: the card's thumb carries an `x`
//! or a `check` (state not by colour alone), its track has a 1px outline and
//! 2px padding, and the thumb slides with the `fast` motion token (instantly
//! under Reduce motion).

use std::time::Instant;

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell, mouse, renderer};
use iced::widget::{button as iced_button, column, mouse_area, row, text};
use iced::{Alignment, Event, Length, Point, Rectangle, Size, touch, window};

use super::marks::{Mark, draw_mark};
use crate::focus::{Ring, focusable};
use crate::icon::icon;
use crate::motion::Tween;
use crate::theme::{self, Button as BtnClass, Text as TextClass, Theme, bg, color, outline, rounded};
use crate::typography::{Type, styled};
use crate::Element;
use crate::widget::size::ControlSize;

type Renderer = iced::Renderer;

/// Track width, track height, thumb, thumb glyph.
/// md (the default): 32 × 18, a 12px thumb — Settings and quick settings.
/// lg: 40 × 24, an 18px thumb — the installer, touch screens. (sm → md;
/// xl, 2xl → lg.)
fn metrics(size: ControlSize) -> (f32, f32, f32, f32) {
    let t = theme::tokens();
    let s = &t.size;
    match size.md_or_lg() {
        ControlSize::Lg => (s.control_xl, s.control_sm, s.line_md, s.icon_xs),
        _ => (s.control_lg, s.line_md, s.icon_xs, s.space_s),
    }
}

/// The paint of a switch: track fill, track outline, thumb, thumb glyph.
pub(crate) fn paint(c: &ewe_tokens::Colors, on: bool, hovered: bool, disabled: bool) -> [ewe_tokens::Rgba; 4] {
    match (disabled, on, hovered) {
        (true, _, _) => [c.surface_raised, c.border_subtle, c.text_disabled, c.surface_raised],
        (false, true, false) => [c.accent, c.accent, c.on_accent, c.accent],
        (false, true, true) => [c.accent_hover, c.accent_hover, c.on_accent, c.accent],
        (false, false, false) => [c.surface_sunken, c.border_strong, c.text_secondary, c.surface_sunken],
        (false, false, true) => [c.surface_sunken, c.text_secondary, c.text_secondary, c.surface_sunken],
    }
}

/// A switch. Build with [`switch`].
pub struct Switch<'a, Message> {
    on: bool,
    on_toggle: Option<Box<dyn Fn(bool) -> Message + 'a>>,
    size: ControlSize,
    label: Option<String>,
}

/// A switch, on or off: takes effect at once. A Tab stop; Space or Enter
/// toggles. Without [`Switch::on_toggle`] it is disabled.
pub fn switch<'a, Message>(on: bool) -> Switch<'a, Message> {
    Switch { on, on_toggle: None, size: ControlSize::Md, label: None }
}

/// The track and thumb.
struct Track<'a, Message> {
    on: bool,
    on_toggle: Option<Box<dyn Fn(bool) -> Message + 'a>>,
    size: ControlSize,
    last: Option<bool>,
}

impl<'a, Message> Switch<'a, Message> {
    pub fn on_toggle(mut self, f: impl Fn(bool) -> Message + 'a) -> Self {
        self.on_toggle = Some(Box::new(f));
        self
    }
    pub fn on_toggle_maybe(mut self, f: Option<impl Fn(bool) -> Message + 'a>) -> Self {
        self.on_toggle = f.map(|f| Box::new(f) as Box<dyn Fn(bool) -> Message + 'a>);
        self
    }
    /// md (default) or lg — see the Switch card.
    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = size;
        self
    }
    /// A label after the switch; clicking it toggles too. (Settings rows use
    /// [`switch_row`], label first.)
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
}

/// Where the thumb is (0 = off, 1 = on) and where it is going: a
/// [`motion::Tween`] at `durFast`, sampled at each redraw.
#[derive(Debug, Default)]
struct State {
    pos: f32,
    target: Option<bool>,
    tween: Option<Tween>,
}

impl State {
    /// Advance the slide to `now`; true while it is still moving.
    fn step(&mut self, on: bool, now: Instant, motion: &ewe_tokens::Motion) -> bool {
        let goal = if on { 1.0 } else { 0.0 };
        let tween = match (self.target, &mut self.tween) {
            (Some(t), Some(tween)) => {
                if t != on {
                    // retimed each move: Reduce motion may have changed since
                    *tween = Tween::new(tween.value(now)).timing(motion.fast(), motion.ease_fast);
                    tween.go(goal, now);
                    self.target = Some(on);
                }
                tween
            }
            _ => {
                // the first frame places the thumb, no slide
                self.target = Some(on);
                self.tween.insert(Tween::new(goal).timing(motion.fast(), motion.ease_fast))
            }
        };
        self.pos = tween.value(now);
        tween.is_animating(now)
    }
}

impl<'a, Message> Widget<Message, Theme, Renderer> for Track<'a, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }
    fn size(&self) -> Size<Length> {
        let (w, h, _, _) = metrics(self.size);
        Size::new(Length::Fixed(w), Length::Fixed(h))
    }
    fn layout(&mut self, _tree: &mut Tree, _renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let (w, h, _, _) = metrics(self.size);
        layout::Node::new(limits.resolve(Length::Fixed(w), Length::Fixed(h), Size::new(w, h)))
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
        let over = cursor.is_over(layout.bounds());
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) | Event::Touch(touch::Event::FingerPressed { .. })
                if over =>
            {
                if let Some(f) = &self.on_toggle {
                    shell.publish(f(!self.on));
                    shell.capture_event();
                }
            }
            Event::Window(window::Event::RedrawRequested(now)) => {
                let motion = theme::tokens().motion;
                if tree.state.downcast_mut::<State>().step(self.on, *now, &motion) {
                    shell.request_redraw();
                }
                self.last = Some(over);
            }
            _ => {}
        }
        if self.last.is_some_and(|l| l != over) {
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
        _viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        let state = tree.state.downcast_ref::<State>();
        let t = theme.tokens();
        let b = layout.bounds();
        let (_, _, thumb, glyph) = metrics(self.size);
        let disabled = self.on_toggle.is_none();
        let hovered = cursor.is_over(b) && !disabled;
        let [track, line, knob, mark] = paint(&t.color, self.on, hovered, disabled);
        renderer.fill_quad(
            renderer::Quad { bounds: b, border: outline(line, t.shape.border_1, t.shape.full), ..renderer::Quad::default() },
            bg(track),
        );
        let inset = t.shape.border_1 + t.size.space_xxs;
        let pos = if state.target.is_some() { state.pos } else if self.on { 1.0 } else { 0.0 };
        let x = b.x + inset + pos * (b.width - 2.0 * inset - thumb);
        let knob_bounds = Rectangle::new(Point::new(x, b.center_y() - thumb / 2.0), Size::new(thumb, thumb));
        renderer.fill_quad(
            renderer::Quad { bounds: knob_bounds, border: rounded(t.shape.full), ..renderer::Quad::default() },
            bg(knob),
        );
        let g = Rectangle::new(
            Point::new(knob_bounds.center_x() - glyph / 2.0, knob_bounds.center_y() - glyph / 2.0),
            Size::new(glyph, glyph),
        );
        // the card's fixed 1.5px stroke: halfway between the 1px and 2px widths
        let stroke = (t.shape.border_1 + t.shape.border_2) / 2.0;
        draw_mark(renderer, if self.on { Mark::Check } else { Mark::X }, g, stroke, color(mark));
    }
    fn mouse_interaction(
        &self,
        _tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        match (cursor.is_over(layout.bounds()), self.on_toggle.is_some()) {
            (true, true) => mouse::Interaction::Pointer,
            (true, false) => mouse::Interaction::NotAllowed,
            _ => mouse::Interaction::None,
        }
    }
}

impl<'a, Message: Clone + 'a> From<Switch<'a, Message>> for Element<'a, Message> {
    fn from(s: Switch<'a, Message>) -> Self {
        let t = theme::tokens();
        let flipped = s.on_toggle.as_ref().map(|f| f(!s.on));
        let track = Element::new(Track { on: s.on, on_toggle: s.on_toggle, size: s.size, last: None });
        let control = focusable(track).on_activate_maybe(flipped.clone()).ring(Ring::Outside).radius(t.shape.full);
        match s.label {
            None => control.into(),
            Some(l) => {
                let words = styled(Type::Body, l).class(if flipped.is_some() { TextClass::Primary } else { TextClass::Disabled });
                let words: Element<'a, Message> = match flipped {
                    Some(m) => mouse_area(words).on_press(m).into(),
                    None => words.into(),
                };
                row![control, words].spacing(t.size.space_s).align_y(Alignment::Center).into()
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Switch row
// ---------------------------------------------------------------------------

/// A label and description on the left, the switch on the right; clicking
/// anywhere on the row toggles. Build with [`switch_row`].
pub struct SwitchRow<'a, Message> {
    label: String,
    description: Option<String>,
    on: bool,
    on_toggle: Option<Box<dyn Fn(bool) -> Message + 'a>>,
    size: ControlSize,
    busy: bool,
}

/// A settings row with a switch. Label the setting, not the action
/// ("Bluetooth", not "Turn on Bluetooth").
pub fn switch_row<'a, Message>(label: impl Into<String>, on: bool) -> SwitchRow<'a, Message> {
    SwitchRow { label: label.into(), description: None, on, on_toggle: None, size: ControlSize::Md, busy: false }
}

impl<'a, Message: Clone + 'a> SwitchRow<'a, Message> {
    pub fn description(mut self, d: impl Into<String>) -> Self {
        self.description = Some(d.into());
        self
    }
    pub fn on_toggle(mut self, f: impl Fn(bool) -> Message + 'a) -> Self {
        self.on_toggle = Some(Box::new(f));
        self
    }
    pub fn on_toggle_maybe(mut self, f: Option<impl Fn(bool) -> Message + 'a>) -> Self {
        self.on_toggle = f.map(|f| Box::new(f) as Box<dyn Fn(bool) -> Message + 'a>);
        self
    }
    /// md (default) or lg — see the Switch card.
    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = size;
        self
    }
    /// The change is still happening (Bluetooth turning on): a busy glyph
    /// before the description. Keep the new position meanwhile.
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }
}

impl<'a, Message: Clone + 'a> From<SwitchRow<'a, Message>> for Element<'a, Message> {
    fn from(r: SwitchRow<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let press = r.on_toggle.as_ref().map(|f| f(!r.on));
        let mut texts = column![styled(Type::Body, r.label).class(TextClass::Primary)].width(Length::Fill);
        if r.description.is_some() || r.busy {
            let desc = styled(Type::Caption, r.description.unwrap_or_default()).class(TextClass::Muted);
            texts = texts.push(if r.busy {
                // TODO(spinner): the animated Spinner once it lands
                Element::from(
                    row![icon("loader-circle").px(s.line_xs).class(TextClass::Muted), desc]
                        .spacing(s.space_xs)
                        .align_y(Alignment::Center),
                )
            } else {
                desc.wrapping(text::Wrapping::WordOrGlyph).into()
            });
        }
        let mut sw = switch(r.on).size(r.size);
        sw.on_toggle = r.on_toggle;
        iced_button(row![texts, Element::from(sw)].spacing(s.space_md).align_y(Alignment::Center))
            .padding(0)
            .width(Length::Fill)
            .on_press_maybe(press)
            .class(BtnClass::custom(|th: &Theme, _| iced_button::Style {
                text_color: color(th.colors().text_primary),
                background: None,
                border: iced::Border::default(),
                shadow: iced::Shadow::default(),
                snap: true,
            }))
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn the_thumb_slides_and_settles() {
        let motion = ewe_tokens::Tokens::ewe_dark().motion;
        let t0 = Instant::now();
        let mut s = State::default();
        assert!(!s.step(false, t0, &motion), "the first frame places the thumb");
        assert_eq!(s.pos, 0.0);
        assert!(s.step(true, t0, &motion), "turning on starts a slide");
        let mid = t0 + motion.fast() / 2;
        assert!(s.step(true, mid, &motion));
        assert!(s.pos > 0.5 && s.pos < 1.0, "ease-out: past halfway at half time, no overshoot ({})", s.pos);
        assert!(!s.step(true, t0 + motion.fast() + Duration::from_millis(1), &motion));
        assert_eq!(s.pos, 1.0);
    }

    #[test]
    fn reduce_motion_jumps() {
        let mut motion = ewe_tokens::Tokens::ewe_dark().motion;
        motion.reduce_motion = true;
        let t0 = Instant::now();
        let mut s = State::default();
        s.step(false, t0, &motion);
        assert!(!s.step(true, t0, &motion));
        assert_eq!(s.pos, 1.0);
    }

    #[test]
    fn paint_follows_the_state_table() {
        let c = ewe_tokens::Tokens::ewe_light().color;
        assert_eq!(paint(&c, false, false, false), [c.surface_sunken, c.border_strong, c.text_secondary, c.surface_sunken]);
        assert_eq!(paint(&c, false, true, false)[1], c.text_secondary);
        assert_eq!(paint(&c, true, false, false), [c.accent, c.accent, c.on_accent, c.accent]);
        assert_eq!(paint(&c, true, true, false)[0], c.accent_hover);
        assert_eq!(paint(&c, true, true, true), [c.surface_raised, c.border_subtle, c.text_disabled, c.surface_raised]);
    }
}
