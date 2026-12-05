//! Checkbox, Radio and radio groups (`Checkbox`, `Radio` cards).
//!
//! ```ignore
//! use ewe::widget::{checkbox, radio_group, RadioOption};
//! checkbox("Send anonymous usage data", self.telemetry)
//!     .description("Helps improve ewe. Nothing personal is collected.")
//!     .on_toggle(Msg::Telemetry)
//! radio_group(
//!     [
//!         RadioOption::new(Lid::Suspend, "Suspend").description("Uses a little power and resumes instantly."),
//!         RadioOption::new(Lid::Hibernate, "Hibernate"),
//!     ],
//!     Some(self.lid),
//! )
//! .on_change(Msg::Lid)
//! .label("When the lid is closed")
//! ```
//!
//! One widget draws both: the 16px box or circle sits 1px below the top of
//! the label so it centres on the first line, and the whole row — box, label
//! and description — is the click target and shows the hover. Each is a Tab
//! stop (Space or Enter toggles); the focus ring frames the box or circle only,
//! as the cards draw it. Radio groups move the selection with the arrow keys.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::operation::Focusable as _;
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell, mouse, renderer};
use iced::keyboard::{self, Key, key::Named};
use iced::widget::{column, text};
use iced::{Event, Length, Point, Rectangle, Size, touch, window};

use super::field::{FieldProps, field_props};
use super::marks::{Mark, draw_mark};
use crate::Element;
use crate::focus::{self, Axis, Ring};
use crate::theme::{self, Text as TextClass, Theme, bg, color, outline, rounded};
use crate::typography::{Type, styled};

type Renderer = iced::Renderer;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Check { mixed: bool },
    Radio,
}

/// Box fill, box outline, mark — after the CSS cascade (hover, checked,
/// error, disabled; later wins).
pub(crate) fn paint(
    c: &ewe_tokens::Colors,
    on: bool,
    hovered: bool,
    error: bool,
    disabled: bool,
) -> (ewe_tokens::Rgba, ewe_tokens::Rgba, ewe_tokens::Rgba) {
    let (mut fill, mut line) = (c.surface_sunken, c.border_strong);
    if hovered {
        line = c.text_secondary;
    }
    if on {
        (fill, line) = if hovered { (c.accent_hover, c.accent_hover) } else { (c.accent, c.accent) };
    }
    if error {
        line = c.danger;
    }
    let mut mark = c.on_accent;
    if disabled {
        (fill, line, mark) = (c.surface_raised, c.border_subtle, c.text_disabled);
    }
    (fill, line, mark)
}

/// The indicator plus its label column.
struct Choice<'a, Message> {
    kind: Kind,
    on: bool,
    error: bool,
    on_press: Option<Message>,
    content: Element<'a, Message>,
    last: Option<bool>,
}

impl<'a, Message: Clone + 'a> Choice<'a, Message> {
    fn indicator(&self, b: Rectangle, t: &ewe_tokens::Tokens) -> Rectangle {
        Rectangle::new(Point::new(b.x, b.y + t.shape.border_1), Size::new(t.size.icon_md, t.size.icon_md))
    }
    fn radius(&self, t: &ewe_tokens::Tokens) -> f32 {
        match self.kind {
            Kind::Check { .. } => t.shape.slight,
            Kind::Radio => t.shape.full,
        }
    }
}

impl<'a, Message: Clone + 'a> Widget<Message, Theme, Renderer> for Choice<'a, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<focus::State>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(focus::State::default())
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }
    fn diff(&self, tree: &mut Tree) {
        if self.on_press.is_none() {
            tree.state.downcast_mut::<focus::State>().unfocus();
        }
        tree.diff_children(std::slice::from_ref(&self.content));
    }
    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }
    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let t = theme::tokens();
        let lead = t.size.icon_md + t.size.space_s;
        let inner =
            layout::Limits::new(Size::ZERO, Size::new((limits.max().width - lead).max(0.0), limits.max().height));
        let content = self.content.as_widget_mut().layout(&mut tree.children[0], renderer, &inner);
        let cs = content.size();
        let size = limits.resolve(
            Length::Shrink,
            Length::Shrink,
            Size::new(lead + cs.width, cs.height.max(t.size.icon_md + t.shape.border_1)),
        );
        layout::Node::with_children(size, vec![content.move_to(Point::new(lead, 0.0))])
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
        let state = tree.state.downcast_mut::<focus::State>();
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(_)) | Event::Touch(touch::Event::FingerPressed { .. }) => {
                // a pointer press focuses silently; a press elsewhere unfocuses
                let was_visible = state.visible;
                match (&self.on_press, over) {
                    (Some(m), true) => {
                        state.focused = true;
                        state.visible = false;
                        if matches!(
                            event,
                            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) | Event::Touch(_)
                        ) {
                            shell.publish(m.clone());
                            shell.capture_event();
                        }
                    }
                    _ if state.focused => state.unfocus(),
                    _ => {}
                }
                if was_visible {
                    shell.request_redraw();
                }
            }
            Event::Keyboard(keyboard::Event::KeyPressed { key, .. })
                if state.focused
                    && !shell.is_event_captured()
                    && (matches!(key, Key::Named(Named::Enter | Named::Space))
                        || matches!(key, Key::Character(c) if c == " ")) =>
            {
                if let Some(m) = &self.on_press {
                    shell.publish(m.clone());
                }
                shell.capture_event();
            }
            Event::Window(window::Event::RedrawRequested(_)) => self.last = Some(over),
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
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        let t = theme.tokens();
        let b = layout.bounds();
        let disabled = self.on_press.is_none();
        let hovered = cursor.is_over(b) && !disabled;
        let (fill, line, mark) = paint(&t.color, self.on, hovered, self.error, disabled);
        let indicator = self.indicator(b, t);
        let radius = self.radius(t);
        renderer.fill_quad(
            renderer::Quad {
                bounds: indicator,
                border: outline(line, t.shape.border_1, radius),
                ..renderer::Quad::default()
            },
            bg(fill),
        );
        if self.on {
            match self.kind {
                Kind::Check { mixed } => {
                    let g = t.size.icon_xs;
                    let at = Rectangle::new(
                        Point::new(indicator.center_x() - g / 2.0, indicator.center_y() - g / 2.0),
                        Size::new(g, g),
                    );
                    // the card's fixed 2px stroke
                    draw_mark(
                        renderer,
                        if mixed { Mark::Minus } else { Mark::Check },
                        at,
                        t.shape.border_2,
                        color(mark),
                    );
                }
                Kind::Radio => {
                    let d = t.size.space_xs + t.size.space_xxs;
                    let dot = Rectangle::new(
                        Point::new(indicator.center_x() - d / 2.0, indicator.center_y() - d / 2.0),
                        Size::new(d, d),
                    );
                    renderer.fill_quad(
                        renderer::Quad { bounds: dot, border: rounded(t.shape.full), ..renderer::Quad::default() },
                        bg(mark),
                    );
                }
            }
        }
        let focus = tree.state.downcast_ref::<focus::State>();
        if focus.focused && focus.visible && !disabled {
            focus::draw_ring(renderer, theme, indicator, Ring::Outside, radius);
        }
        if let Some(l) = layout.children().next() {
            self.content.as_widget().draw(&tree.children[0], renderer, theme, style, l, cursor, viewport);
        }
    }
    fn mouse_interaction(
        &self,
        _tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        match (cursor.is_over(layout.bounds()), self.on_press.is_some()) {
            (true, true) => mouse::Interaction::Pointer,
            (true, false) => mouse::Interaction::NotAllowed,
            _ => mouse::Interaction::None,
        }
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        if self.on_press.is_some() {
            operation.focusable(None, layout.bounds(), tree.state.downcast_mut::<focus::State>());
        }
        if let Some(l) = layout.children().next() {
            self.content.as_widget_mut().operate(&mut tree.children[0], l, renderer, operation);
        }
    }
}

/// Label (13/18) and description (`caption`, `text-muted`) for a check row.
fn texts<'a, Message: 'a>(label: String, description: Option<String>, disabled: bool) -> Element<'a, Message> {
    let mut col = column![];
    if !label.is_empty() {
        col =
            col.push(styled(Type::Body, label).class(if disabled { TextClass::Disabled } else { TextClass::Primary }));
    }
    if let Some(d) = description {
        col = col.push(styled(Type::Caption, d).class(TextClass::Muted).wrapping(text::Wrapping::WordOrGlyph));
    }
    col.into()
}

// ---------------------------------------------------------------------------
// Checkbox
// ---------------------------------------------------------------------------

/// A checkbox. Build with [`checkbox`].
pub struct Checkbox<'a, Message> {
    label: String,
    description: Option<String>,
    checked: bool,
    mixed: bool,
    invalid: bool,
    disabled: bool,
    on_toggle: Option<Box<dyn Fn(bool) -> Message + 'a>>,
}

/// A checkbox with a positive label ("Show battery percentage"). Without
/// [`Checkbox::on_toggle`] it is disabled.
pub fn checkbox<'a, Message>(label: impl Into<String>, checked: bool) -> Checkbox<'a, Message> {
    Checkbox {
        label: label.into(),
        description: None,
        checked,
        mixed: false,
        invalid: false,
        disabled: false,
        on_toggle: None,
    }
}

/// A checkbox whose label is set with [`Checkbox::label`] (or none).
pub fn check<'a, Message>(checked: bool) -> Checkbox<'a, Message> {
    checkbox(String::new(), checked)
}

impl<'a, Message: Clone + 'a> Checkbox<'a, Message> {
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }
    /// A line under the label (`caption`, `text-muted`) — also where a disabled
    /// option says why.
    pub fn description(mut self, d: impl Into<String>) -> Self {
        self.description = Some(d.into());
        self
    }
    /// Mixed: some, not all, of its children are checked. A click checks all.
    pub fn indeterminate(mut self, mixed: bool) -> Self {
        self.mixed = mixed;
        self
    }
    /// A `danger` box; put the message below the group.
    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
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
}

impl<'a, Message: Clone + 'a> From<Checkbox<'a, Message>> for Element<'a, Message> {
    fn from(c: Checkbox<'a, Message>) -> Self {
        let disabled = c.disabled || c.on_toggle.is_none();
        let next = if c.mixed { true } else { !c.checked };
        let on_press = if disabled { None } else { c.on_toggle.as_ref().map(|f| f(next)) };
        Element::new(Choice {
            kind: Kind::Check { mixed: c.mixed },
            on: c.checked || c.mixed,
            error: c.invalid,
            on_press,
            content: texts(c.label, c.description, disabled),
            last: None,
        })
    }
}

// ---------------------------------------------------------------------------
// Radio
// ---------------------------------------------------------------------------

/// A radio button. Build with [`radio`], or a whole group with [`radio_group`].
pub struct Radio<V, Message> {
    label: String,
    description: Option<String>,
    value: V,
    selected: bool,
    invalid: bool,
    disabled: bool,
    on_change: Option<Message>,
}

/// One radio button for `value`: selected when `value == selected`. Without
/// [`Radio::on_change`] it is disabled. As an element it is one button (put
/// several in a `focus::group`, or use [`radio_group`], which does).
pub fn radio<V: PartialEq, Message>(label: impl Into<String>, value: V, selected: Option<V>) -> Radio<V, Message> {
    let is = selected.as_ref() == Some(&value);
    Radio {
        label: label.into(),
        description: None,
        value,
        selected: is,
        invalid: false,
        disabled: false,
        on_change: None,
    }
}

impl<V: Clone, Message: Clone> Radio<V, Message> {
    /// What choosing it sends: `f(value)`.
    pub fn on_change(mut self, f: impl FnOnce(V) -> Message) -> Self {
        self.on_change = Some(f(self.value.clone()));
        self
    }
    pub fn description(mut self, d: impl Into<String>) -> Self {
        self.description = Some(d.into());
        self
    }
    /// A `danger` circle; the message goes below the group.
    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl<'a, V, Message: Clone + 'a> From<Radio<V, Message>> for Element<'a, Message> {
    fn from(r: Radio<V, Message>) -> Self {
        let on_press = if r.disabled { None } else { r.on_change };
        let disabled = on_press.is_none();
        Element::new(Choice {
            kind: Kind::Radio,
            on: r.selected,
            error: r.invalid,
            on_press,
            content: texts(r.label, r.description, disabled),
            last: None,
        })
    }
}

/// One option of a [`radio_group`].
#[derive(Debug, Clone)]
pub struct RadioOption<V> {
    pub value: V,
    pub label: String,
    pub description: Option<String>,
    pub disabled: bool,
}

impl<V> RadioOption<V> {
    pub fn new(value: V, label: impl Into<String>) -> Self {
        RadioOption { value, label: label.into(), description: None, disabled: false }
    }
    pub fn description(mut self, d: impl Into<String>) -> Self {
        self.description = Some(d.into());
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

/// A radio group. Build with [`radio_group`].
pub struct RadioGroup<'a, V, Message> {
    options: Vec<RadioOption<V>>,
    selected: Option<V>,
    on_change: Option<Box<dyn Fn(V) -> Message + 'a>>,
    props: FieldProps,
}

/// Two to six options, stacked 8px apart; always have one selected. Without
/// [`RadioGroup::on_change`] every option is disabled.
pub fn radio_group<'a, V, Message>(
    options: impl IntoIterator<Item = RadioOption<V>>,
    selected: Option<V>,
) -> RadioGroup<'a, V, Message> {
    RadioGroup { options: options.into_iter().collect(), selected, on_change: None, props: FieldProps::default() }
}

impl<'a, V: PartialEq + Clone, Message: Clone + 'a> RadioGroup<'a, V, Message> {
    // the label is the group label above the options; an error or `invalid`
    // turns every circle `danger`
    field_props!(props, invalid);
    /// The value of the option chosen (a click, or the arrow keys).
    pub fn on_change(mut self, f: impl Fn(V) -> Message + 'a) -> Self {
        self.on_change = Some(Box::new(f));
        self
    }
}

impl<'a, V: PartialEq + Clone, Message: Clone + 'a> From<RadioGroup<'a, V, Message>> for Element<'a, Message> {
    fn from(g: RadioGroup<'a, V, Message>) -> Self {
        let t = theme::tokens();
        let invalid = g.props.shows_error();
        let mut col = column![].spacing(t.size.space_s);
        // arrows move the selection: the n-th Tab stop is the n-th enabled option
        let stops: Vec<Message> = match &g.on_change {
            Some(f) => g.options.iter().filter(|o| !o.disabled).map(|o| f(o.value.clone())).collect(),
            None => Vec::new(),
        };
        for o in g.options {
            let mut r = radio(o.label, o.value, g.selected.clone()).invalid(invalid).disabled(o.disabled);
            if let Some(f) = &g.on_change {
                r = r.on_change(f);
            }
            if let Some(d) = o.description {
                r = r.description(d);
            }
            col = col.push(r);
        }
        let grouped = focus::group(col)
            .axis(Axis::Both)
            .on_move_maybe(move |i| stops.get(i.min(stops.len().saturating_sub(1))).cloned());
        g.props.field(grouped).width(Length::Shrink).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paint_follows_the_cascade() {
        let c = ewe_tokens::Tokens::ewe_dark().color;
        assert_eq!(paint(&c, false, false, false, false), (c.surface_sunken, c.border_strong, c.on_accent));
        assert_eq!(paint(&c, false, true, false, false).1, c.text_secondary);
        assert_eq!(paint(&c, true, false, false, false), (c.accent, c.accent, c.on_accent));
        assert_eq!(paint(&c, true, true, false, false).0, c.accent_hover);
        // the error outline shows on a checked box too
        assert_eq!(paint(&c, true, false, true, false), (c.accent, c.danger, c.on_accent));
        assert_eq!(paint(&c, true, true, true, true), (c.surface_raised, c.border_subtle, c.text_disabled));
    }
}
