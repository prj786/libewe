//! Number stepper (`NumberStepper` card): an exact whole number in small steps.
//!
//! ```ignore
//! use ewe::widget::number_stepper;
//! number_stepper(self.gaps, Msg::Gaps)
//!     .range(0..=32)
//!     .unit("px")
//!     .name("gaps")                    // "Decrease gaps", "Increase gaps"
//!     .label("Gaps between windows")
//!     .helper("0 to 32 px")
//! ```
//!
//! The value can be typed: a number in range applies as it is typed; anything
//! else is not applied (the field shows the current value again). Up and Down
//! change it by one step while the field is focused.

use std::ops::RangeInclusive;

use iced::keyboard::{Key, key::Named};
use iced::widget::{row, text, text_input};
use iced::{Alignment, Length, Padding, Pixels};

use super::button::{ControlSize, icon_button};
use super::field::field;
use super::input::{Look, filter_map, frame};
use crate::theme::{self, Text as TextClass, TextField as InputClass};
use crate::{Element, font};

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

/// A stepper showing `value`. Without a range it goes from 0 to `i64::MAX`.
pub fn number_stepper<'a, Message>(value: i64, on_change: impl Fn(i64) -> Message + 'a) -> NumberStepper<'a, Message> {
    let t = theme::tokens();
    NumberStepper {
        value,
        min: 0,
        max: i64::MAX,
        step: 1,
        unit: None,
        name: None,
        on_change: Some(Box::new(on_change)),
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
        let number: Element<'a, Message> = match (enabled, n.on_change) {
            (true, Some(on_change)) => filter_map(
                text_input("", &shown)
                    .on_input(|typed| typed)
                    .size(s.font_s)
                    .line_height(Pixels(s.line_md))
                    .font(face)
                    .padding(0)
                    .align_x(iced::alignment::Horizontal::Center)
                    .width(Length::Fill)
                    .class(InputClass::Bare),
                move |typed: String| parse_typed(&typed, min, max).map(&on_change),
            ),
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
