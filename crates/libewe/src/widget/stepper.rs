//! Number stepper (`NumberStepper` card): an exact whole number in small steps.
//!
//! ```ignore
//! use ewe::widget::number_stepper;
//! number_stepper(self.gaps)
//!     .on_change(Msg::Gaps)
//!     .range(0..=32)
//!     .unit("px")
//!     .name("gaps")                    // "Decrease gaps", "Increase gaps"
//!     .label("Gaps between windows")
//!     .helper("0 to 32 px")
//! ```
//!
//! The value can be typed: what is typed stays in the field while it is being
//! typed ("4" on the way to "42"), a number in range applies as soon as it
//! parses, and anything else is dropped when the field loses focus (it shows
//! the current value again). Up and Down change it by one step while the
//! field is focused.

use std::ops::RangeInclusive;

use iced::keyboard::{Key, key::Named};
use iced::widget::{row, text, text_input};
use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::operation::{Focusable, Operation};
use iced::advanced::widget::{Id, Tree, tree};
use iced::advanced::{Clipboard, Shell, Widget, mouse, renderer};
use iced::{Alignment, Event, Length, Padding, Pixels, Rectangle, Size};

use super::button::{ControlSize, icon_button};
use super::field::field;
use super::input::{Look, frame};
use crate::theme::{self, Text as TextClass, TextField as InputClass};
use crate::theme::Theme;
use crate::widget::anchor::forward;
use crate::{Element, Renderer, font};

/// `value` moved by `delta` steps, kept inside `min..=max`.
pub fn step(value: i64, delta: i64, step: i64, min: i64, max: i64) -> i64 {
    let (lo, hi) = if min <= max { (min, max) } else { (max, min) };
    value.saturating_add(delta.saturating_mul(step.max(1))).clamp(lo, hi)
}

/// A typed value, if it is a whole number inside `min..=max`.
pub fn parse_typed(typed: &str, min: i64, max: i64) -> Option<i64> {
    typed.trim().parse::<i64>().ok().filter(|v| (min..=max).contains(v))
}

/// A number stepper. Build with [`number_stepper`].
pub struct NumberStepper<'a, Message> {
    value: i64,
    min: i64,
    max: i64,
    step: i64,
    unit: Option<String>,
    name: Option<String>,
    on_change: Option<Box<dyn Fn(i64) -> Message + 'a>>,
    disabled: bool,
    invalid: bool,
    width: Length,
    label: Option<String>,
    helper: Option<String>,
    error: Option<String>,
}

/// A stepper showing `value`. Without a range it goes from 0 to `i64::MAX`;
/// without [`NumberStepper::on_change`] it is disabled.
pub fn number_stepper<'a, Message>(value: i64) -> NumberStepper<'a, Message> {
    let t = theme::tokens();
    NumberStepper {
        value,
        min: 0,
        max: i64::MAX,
        step: 1,
        unit: None,
        name: None,
        on_change: None,
        disabled: false,
        invalid: false,
        // "usually 112 to 136px": four control heights
        width: Length::Fixed(4.0 * t.size.control_md),
        label: None,
        helper: None,
        error: None,
    }
}

impl<'a, Message: Clone + 'a> NumberStepper<'a, Message> {
    /// The new value: a button, Up/Down, or a typed number in range.
    pub fn on_change(mut self, f: impl Fn(i64) -> Message + 'a) -> Self {
        self.on_change = Some(Box::new(f));
        self
    }
    pub fn range(mut self, range: RangeInclusive<i64>) -> Self {
        self.min = *range.start();
        self.max = *range.end();
        self
    }
    pub fn step(mut self, step: i64) -> Self {
        self.step = step.max(1);
        self
    }
    /// A unit after the value, inside the field ("px", "min").
    pub fn unit(mut self, unit: impl Into<String>) -> Self {
        self.unit = Some(unit.into());
        self
    }
    /// What is counted, for the buttons' names ("Decrease gaps").
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    /// The `danger` outline without a message.
    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }
    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
    /// State the allowed range here ("0 to 32 px").
    pub fn helper(mut self, helper: impl Into<String>) -> Self {
        self.helper = Some(helper.into());
        self
    }
    pub fn error(mut self, error: impl Into<String>) -> Self {
        self.error = Some(error.into());
        self
    }
    pub fn error_maybe(mut self, error: Option<String>) -> Self {
        self.error = error;
        self
    }
}

impl<'a, Message: Clone + 'a> From<NumberStepper<'a, Message>> for Element<'a, Message> {
    fn from(n: NumberStepper<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let enabled = !n.disabled && n.on_change.is_some();
        let (min, max, value) = (n.min, n.max, n.value);
        let moved = |delta: i64| step(value, delta, n.step, min, max);
        let dec = (enabled && moved(-1) != value).then(|| n.on_change.as_ref().map(|f| f(moved(-1)))).flatten();
        let inc = (enabled && moved(1) != value).then(|| n.on_change.as_ref().map(|f| f(moved(1)))).flatten();
        let what = n.name.as_deref().map(|w| format!(" {w}")).unwrap_or_default();

        let shown = value.to_string();
        let face = font::mono(iced::font::Weight::Medium);
        let (font_s, line_md) = (s.font_s, s.line_md);
        let number: Element<'a, Message> = match (enabled, n.on_change) {
            (true, Some(on_change)) => Element::new(Draft {
                value,
                min,
                max,
                build: Box::new(move |shown: &str| {
                    text_input("", shown)
                        .on_input(|typed| typed)
                        .size(font_s)
                        .line_height(Pixels(line_md))
                        .font(face)
                        .padding(0)
                        .align_x(iced::alignment::Horizontal::Center)
                        .width(Length::Fill)
                        .class(InputClass::Bare)
                        .into()
                }),
                child: None,
                shown: None,
                on_change,
            }),
            _ => text(shown)
                .size(s.font_s)
                .line_height(Pixels(s.line_md))
                .font(face)
                .align_x(iced::alignment::Horizontal::Center)
                .width(Length::Fill)
                .class(TextClass::Disabled)
                .into(),
        };
        let mut content = row![icon_button("minus", format!("Decrease{what}")).size(ControlSize::Sm).on_press_maybe(dec.clone()), number]
            .spacing(s.space_xxs)
            .align_y(Alignment::Center);
        if let Some(unit) = n.unit {
            content = content.push(
                text(unit)
                    .size(s.font_md)
                    .line_height(Pixels(s.line_md))
                    .font(font::SANS)
                    .wrapping(text::Wrapping::None)
                    .class(if enabled { TextClass::Muted } else { TextClass::Disabled }),
            );
        }
        content = content.push(icon_button("plus", format!("Increase{what}")).size(ControlSize::Sm).on_press_maybe(inc.clone()));

        let invalid = n.invalid || n.error.is_some();
        let boxed = frame(content, ControlSize::Md)
            .width(n.width)
            .padding(Padding::from([0.0, s.space_xxs]))
            .gap(s.space_xxs)
            .look(Look { error: invalid, disabled: !enabled, ..Look::default() })
            .on_key(move |key, mods| match key {
                Key::Named(Named::ArrowUp) if mods.is_empty() => inc.clone(),
                Key::Named(Named::ArrowDown) if mods.is_empty() => dec.clone(),
                _ => None,
            });
        if n.label.is_none() && n.helper.is_none() && n.error.is_none() {
            return boxed.into();
        }
        let mut f = field(boxed).width(Length::Shrink).helper_maybe(n.helper).error_maybe(n.error);
        if let Some(l) = n.label {
            f = f.label(l);
        }
        f.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stepping_clamps_to_the_range() {
        assert_eq!(step(4, 1, 1, 0, 32), 5);
        assert_eq!(step(4, -1, 1, 0, 32), 3);
        assert_eq!(step(0, -1, 1, 0, 32), 0, "the minimum holds");
        assert_eq!(step(32, 1, 1, 0, 32), 32, "the maximum holds");
        assert_eq!(step(30, 1, 4, 0, 32), 32, "a big step stops at the edge");
        assert_eq!(step(5, 1, 0, 0, 32), 6, "a zero step counts as one");
        assert_eq!(step(i64::MAX - 1, 1, 10, 0, i64::MAX), i64::MAX, "no overflow");
        assert_eq!(step(5, 1, 1, 10, 1), 6, "a reversed range still clamps");
    }

    #[test]
    fn typed_values_apply_only_in_range() {
        assert_eq!(parse_typed("12", 0, 32), Some(12));
        assert_eq!(parse_typed(" 8 ", 0, 32), Some(8));
        assert_eq!(parse_typed("99", 0, 32), None);
        assert_eq!(parse_typed("-1", 0, 32), None);
        assert_eq!(parse_typed("", 0, 32), None);
        assert_eq!(parse_typed("4px", 0, 32), None);
    }
}

// ---------------------------------------------------------------------------
// The typed number
// ---------------------------------------------------------------------------

/// The field around the number. `text_input` is controlled, so the text the
/// person is in the middle of typing lives here, in the tree: the field shows
/// the draft while it has focus, the app gets `on_change` whenever the draft
/// is a number in range, and the draft is dropped on blur or when the app's
/// value changes from elsewhere (the buttons, the arrows).
type BuildFn<'a> = Box<dyn Fn(&str) -> Element<'a, String> + 'a>;

struct Draft<'a, Message> {
    value: i64,
    min: i64,
    max: i64,
    build: BuildFn<'a>,
    child: Option<Element<'a, String>>,
    /// What `child` shows.
    shown: Option<String>,
    on_change: Box<dyn Fn(i64) -> Message + 'a>,
}

#[derive(Debug, Default)]
struct DraftState {
    draft: Option<String>,
    /// The value the draft was typed over.
    value: i64,
    focused: bool,
}

/// Is anything in the visited subtree focused?
struct FocusWithin(bool);

impl Operation for FocusWithin {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }
    fn focusable(&mut self, _id: Option<&Id>, _bounds: Rectangle, state: &mut dyn Focusable) {
        self.0 |= state.is_focused();
    }
}

impl<'a, Message> Draft<'a, Message> {
    fn text(&self, state: &DraftState) -> String {
        state.draft.clone().unwrap_or_else(|| self.value.to_string())
    }

    /// The child showing the current text (rebuilt only when the text changed).
    fn child(&mut self, tree: &mut Tree) -> &mut Element<'a, String> {
        let text = self.text(tree.state.downcast_ref::<DraftState>());
        if self.child.is_none() || self.shown.as_deref() != Some(text.as_str()) {
            let el = (self.build)(&text);
            if tree.children.is_empty() {
                tree.children.push(Tree::new(&el));
            } else {
                tree.children[0].diff(&el);
            }
            self.child = Some(el);
            self.shown = Some(text);
        }
        self.child.as_mut().expect("just built")
    }
}

impl<'a, Message: 'a> Widget<Message, Theme, Renderer> for Draft<'a, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<DraftState>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(DraftState { value: self.value, ..DraftState::default() })
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new((self.build)(&self.value.to_string()))]
    }
    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<DraftState>();
        if state.value != self.value {
            // changed from elsewhere (a button, an arrow, the app): the draft is stale
            state.value = self.value;
            state.draft = None;
        } else if state.draft.as_deref().is_some_and(|d| d.trim() == self.value.to_string()) {
            // the app caught up with what was typed
            state.draft = None;
        }
        let text = self.text(state);
        tree.diff_children(std::slice::from_ref(&(self.build)(&text)));
    }
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }
    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let child = self.child(tree);
        child.as_widget_mut().layout(&mut tree.children[0], renderer, limits)
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        let child = self.child(tree);
        child.as_widget_mut().operate(&mut tree.children[0], layout, renderer, operation);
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
        let (min, max) = (self.min, self.max);
        let child = self.child(tree);
        let mut typed = Vec::new();
        {
            let mut local = Shell::new(&mut typed);
            child.as_widget_mut().update(&mut tree.children[0], event, layout, cursor, renderer, clipboard, &mut local, viewport);
            forward(&local, shell);
        }
        let mut within = FocusWithin(false);
        child.as_widget_mut().operate(&mut tree.children[0], layout, renderer, &mut within);
        let state = tree.state.downcast_mut::<DraftState>();
        let mut changed = false;
        for text in typed {
            if let Some(v) = parse_typed(&text, min, max)
                && v != state.value
            {
                state.value = v;
                shell.publish((self.on_change)(v));
            }
            // shown as typed until the app's value catches up (`diff`) or the field is left
            state.draft = Some(text);
            changed = true;
        }
        if state.focused && !within.0 && state.draft.is_some() {
            // left the field: an unfinished or out-of-range draft shows the value again
            state.draft = None;
            changed = true;
        }
        state.focused = within.0;
        if changed {
            shell.invalidate_layout();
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
        if let (Some(child), Some(t)) = (&self.child, tree.children.first()) {
            child.as_widget().draw(t, renderer, theme, style, layout, cursor, viewport);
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
        match (&self.child, tree.children.first()) {
            (Some(child), Some(t)) => child.as_widget().mouse_interaction(t, layout, cursor, viewport, renderer),
            _ => mouse::Interaction::None,
        }
    }
}
