//! Date and time picker (`design/system/components/DateTimePicker`): one
//! field for a date, a time, or both — built on the [`date_picker`] and
//! [`time_field`] it combines.
//!
//! ```ignore
//! use ewe::widget::{date_time_picker, Granularity, HourCycle};
//! use ewe::widget::calendar::{date, time};
//! date_time_picker(self.reminder)                       // Option<DateTime>
//!     .label("Remind me")
//!     .min(date(2026, 9, 17).at(9, 0, 0, 0))             // nothing earlier
//!     .hour_cycle(self.hour_cycle)                      // the person's 24- or 12-hour setting
//!     .helper("A notification at this time")
//!     .on_change(Msg::Reminder)                         // Fn(DateTime)
//! date_time_picker(self.day).granularity(Granularity::Date)  // the date field alone
//! ```
//!
//! **Both** (the default): the date field (`calendar` icon, the Calendar in a
//! popover `space-xs` below) and the time field (`clock` icon, hour and minute
//! segments in Geist Mono) side by side, `space-s` apart, under one label with
//! one helper or error line (the Field anatomy). **Date** or **Time**: that
//! field alone.
//!
//! `min` and `max` bound the whole value: days outside them are unavailable
//! in the calendar, and a time that would cross a bound on its first or last
//! day is held at the bound. With no value yet, the first pick fills the rest
//! from `min` (or today at 00:00). Dates are written the way the person's
//! language writes them ([`crate::widget::DateText::localized`]); times
//! follow the hour cycle.

use std::rc::Rc;

use iced::Length;
use iced::widget::row;

pub use jiff::civil::DateTime;

use crate::Element;
use crate::theme;
use crate::widget::calendar::{Date, DateText, Time, today};
use crate::widget::datetime::{HourCycle, date_picker, time_field};
use crate::widget::field::{FieldProps, field_props};

/// What the picker asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Granularity {
    /// A day.
    Date,
    /// A time of day.
    Time,
    /// A day and a time.
    #[default]
    Both,
}

/// A date and time field. Build with [`date_time_picker`].
pub struct DateTimePicker<'a, Message> {
    value: Option<DateTime>,
    granularity: Granularity,
    hour_cycle: HourCycle,
    min: Option<DateTime>,
    max: Option<DateTime>,
    today: Option<Date>,
    props: FieldProps,
    on_change: Option<Rc<dyn Fn(DateTime) -> Message + 'a>>,
    text: &'static DateText,
}

/// A field showing `value` (`None`: nothing picked yet).
pub fn date_time_picker<'a, Message>(value: Option<DateTime>) -> DateTimePicker<'a, Message> {
    DateTimePicker {
        value,
        granularity: Granularity::Both,
        hour_cycle: HourCycle::H23,
        min: None,
        max: None,
        today: None,
        props: FieldProps::default(),
        on_change: None,
        text: DateText::localized(),
    }
}

/// `v` held inside `min` … `max`.
pub fn clamp(v: DateTime, min: Option<DateTime>, max: Option<DateTime>) -> DateTime {
    let v = match min {
        Some(m) if v < m => m,
        _ => v,
    };
    match max {
        Some(m) if v > m => m,
        _ => v,
    }
}

impl<'a, Message: Clone + 'a> DateTimePicker<'a, Message> {
    field_props!(props, invalid);
    /// The new value. Without it the field only shows.
    pub fn on_change(mut self, f: impl Fn(DateTime) -> Message + 'a) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }
    /// Date, time, or both (the default).
    pub fn granularity(mut self, g: Granularity) -> Self {
        self.granularity = g;
        self
    }
    /// 24-hour (the default) or 12-hour, as the person set it.
    pub fn hour_cycle(mut self, c: HourCycle) -> Self {
        self.hour_cycle = c;
        self
    }
    /// The earliest value allowed.
    pub fn min(mut self, m: DateTime) -> Self {
        self.min = Some(m);
        self
    }
    /// The latest value allowed.
    pub fn max(mut self, m: DateTime) -> Self {
        self.max = Some(m);
        self
    }
    /// Which day is today (tests, previews).
    pub fn today(mut self, d: Date) -> Self {
        self.today = Some(d);
        self
    }
    /// The words and the date format (default: the person's language).
    pub fn text(mut self, text: &'static DateText) -> Self {
        self.text = text;
        self
    }
}

impl<'a, Message: Clone + 'a> From<DateTimePicker<'a, Message>> for Element<'a, Message> {
    fn from(p: DateTimePicker<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let (min, max) = (p.min, p.max);
        // what an empty field fills the other half from
        let fallback = min.unwrap_or_else(|| p.today.unwrap_or_else(today).to_datetime(Time::midnight()));
        let current = p.value.unwrap_or(fallback);
        let error = p.props.shows_error();

        let date_part = || {
            let mut d = date_picker(p.value.map(|v| v.date())).text(p.text).invalid(error);
            if let Some(m) = min {
                d = d.min(m.date());
            }
            if let Some(m) = max {
                d = d.max(m.date());
            }
            if let Some(day) = p.today {
                d = d.today(day);
            }
            if let Some(f) = p.on_change.clone() {
                let time = current.time();
                d = d.on_change(move |day: Date| f(clamp(day.to_datetime(time), min, max)));
            }
            d
        };
        let time_part = || {
            let mut tf = time_field(current.time()).hour_cycle(p.hour_cycle).text(p.text).invalid(error);
            if let Some(f) = p.on_change.clone() {
                let day = current.date();
                tf = tf.on_change(move |at: Time| f(clamp(day.to_datetime(at), min, max)));
            }
            tf
        };
        let control: Element<'a, Message> = match p.granularity {
            Granularity::Date => date_part().into(),
            Granularity::Time => time_part().into(),
            Granularity::Both => row![date_part(), time_part()].spacing(s.space_s).into(),
        };
        p.props.wrap(control, Length::Shrink)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widget::calendar::date;

    #[test]
    fn values_are_held_inside_the_bounds() {
        let min = date(2026, 9, 17).at(9, 0, 0, 0);
        let max = date(2026, 9, 30).at(18, 0, 0, 0);
        assert_eq!(clamp(date(2026, 9, 17).at(8, 0, 0, 0), Some(min), Some(max)), min);
        assert_eq!(clamp(date(2026, 10, 1).at(8, 0, 0, 0), Some(min), Some(max)), max);
        let inside = date(2026, 9, 20).at(7, 30, 0, 0);
        assert_eq!(clamp(inside, Some(min), Some(max)), inside);
        assert_eq!(clamp(inside, None, None), inside);
    }
}
