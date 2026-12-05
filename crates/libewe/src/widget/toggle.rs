//! Switch, Checkbox and Radio, reachable from the keyboard (`Switch`,
//! `Checkbox`, `Radio` cards — the focus and keyboard parts).
//!
//! Thin wrappers over iced's `toggler`, `checkbox` and `radio` that add a Tab
//! stop, Space/Enter toggling and the 1px `focus-ring` 1px outside the control
//! — the ring frames the track, box or circle only, not the label, as the cards
//! draw it. Richer form controls (labels with descriptions, mixed state, error
//! text) belong to the form-controls module; these stay minimal so it can wrap
//! them with [`crate::focus::focusable`] the same way.
//!
//! ```ignore
//! use ewe::widget::{switch, check, radio_button};
//! switch(on).on_toggle(Message::NightLight)
//! check(done).label("Also remove its settings").on_toggle(Message::Purge)
//! radio_button("Comfortable", Density::Comfortable, Some(current), Message::Density)
//! ```

use iced::widget::{checkbox as iced_checkbox, mouse_area, radio as iced_radio, row, text, toggler as iced_toggler};
use iced::{Alignment, Pixels};

use crate::focus::{Ring, focusable};
use crate::theme::{self, Text as TextClass};
use crate::typography::{Type, apply};
use crate::{Element, font};

fn label_text<'a, Message: Clone + 'a>(label: String, on_press: Option<Message>) -> Element<'a, Message> {
    let t = apply(text(label), Type::Body).class(TextClass::Primary).font(font::SANS);
    match on_press {
        Some(m) => mouse_area(t).on_press(m).into(),
        None => t.into(),
    }
}

// ---------------------------------------------------------------------------
// Switch
// ---------------------------------------------------------------------------

/// A switch. Build with [`switch`].
pub struct Switch<'a, Message> {
    on: bool,
    on_toggle: Option<Box<dyn Fn(bool) -> Message + 'a>>,
    label: Option<String>,
}

/// A switch: on or off, takes effect at once. Without `on_toggle` it is disabled.
pub fn switch<'a, Message>(on: bool) -> Switch<'a, Message> {
    Switch { on, on_toggle: None, label: None }
}

impl<'a, Message: Clone + 'a> Switch<'a, Message> {
    pub fn on_toggle(mut self, f: impl Fn(bool) -> Message + 'a) -> Self {
        self.on_toggle = Some(Box::new(f));
        self
    }
    /// A label after the switch (list rows carry their own title instead).
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
}

impl<'a, Message: Clone + 'a> From<Switch<'a, Message>> for Element<'a, Message> {
    fn from(sw: Switch<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let flipped = sw.on_toggle.as_ref().map(|f| f(!sw.on));
        let on_toggle = sw.on_toggle;
        let control = iced_toggler(sw.on).size(Pixels(s.line_md)).on_toggle_maybe(on_toggle.map(|f| move |v| f(v)));
        let control = focusable(control).on_activate_maybe(flipped.clone()).ring(Ring::Outside).radius(t.shape.full);
        match sw.label {
            None => control.into(),
            Some(l) => row![control, label_text(l, flipped)].spacing(s.space_s).align_y(Alignment::Center).into(),
        }
    }
}

// ---------------------------------------------------------------------------
// Checkbox
// ---------------------------------------------------------------------------

/// A checkbox. Build with [`check`].
pub struct Check<'a, Message> {
    checked: bool,
    on_toggle: Option<Box<dyn Fn(bool) -> Message + 'a>>,
    label: Option<String>,
    error: bool,
}

/// A checkbox: one of several independent choices, applied later with a
/// button. Without `on_toggle` it is disabled.
pub fn check<'a, Message>(checked: bool) -> Check<'a, Message> {
    Check { checked, on_toggle: None, label: None, error: false }
}

impl<'a, Message: Clone + 'a> Check<'a, Message> {
    pub fn on_toggle(mut self, f: impl Fn(bool) -> Message + 'a) -> Self {
        self.on_toggle = Some(Box::new(f));
        self
    }
    /// The label after the box. Clicking it toggles the box.
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
    /// Validation failed: a `danger` outline.
    pub fn error(mut self, error: bool) -> Self {
        self.error = error;
        self
    }
}

impl<'a, Message: Clone + 'a> From<Check<'a, Message>> for Element<'a, Message> {
    fn from(c: Check<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let flipped = c.on_toggle.as_ref().map(|f| f(!c.checked));
        let on_toggle = c.on_toggle;
        let control = iced_checkbox(c.checked)
            .size(Pixels(s.icon_md))
            .spacing(0)
            .class(if c.error { theme::Checkbox::Error } else { theme::Checkbox::Default })
            .on_toggle_maybe(on_toggle.map(|f| move |v| f(v)));
        let control = focusable(control).on_activate_maybe(flipped.clone()).ring(Ring::Outside).radius(t.shape.slight);
        match c.label {
            None => control.into(),
            Some(l) => row![control, label_text(l, flipped)].spacing(s.space_s).align_y(Alignment::Center).into(),
        }
    }
}

// ---------------------------------------------------------------------------
// Radio
// ---------------------------------------------------------------------------

/// One option of a radio group: `label`, its `value`, the group's `selected`
/// value and the message that selects it. Put the options in a
/// `focus::group(..).axis(Axis::Vertical)` so arrows move between them.
pub fn radio_button<'a, Message, V>(
    label: impl Into<String>,
    value: V,
    selected: Option<V>,
    on_select: impl Fn(V) -> Message + 'a,
) -> Element<'a, Message>
where
    Message: Clone + 'a,
    V: Copy + Eq + 'a,
{
    let t = theme::tokens();
    let s = &t.size;
    let select = on_select(value);
    let control = iced_radio(String::new(), value, selected, &on_select).size(Pixels(s.icon_md)).spacing(0);
    let control = focusable(control).on_activate(select.clone()).ring(Ring::Outside).radius(t.shape.full);
    row![control, label_text(label.into(), Some(select))].spacing(s.space_s).align_y(Alignment::Center).into()
}
