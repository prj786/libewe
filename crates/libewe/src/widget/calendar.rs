//! Calendar (`Calendar` card), and the words every date widget uses.
//!
//! ```ignore
//! use ewe::widget::calendar::{calendar, Date};
//! calendar(self.day)                       // the selected day, if any
//!     .on_change(Msg::Day)                 // Fn(Date) -> Msg
//!     .events(self.busy_days.iter().copied())
//!     .min(today)                          // earlier days are unavailable
//! calendar(None).range(start, end)         // a range, ends selected
//! ```
//!
//! A month grid: a header with the month and year (13px, 600) and previous /
//! next ghost sm icon buttons; a weekday row (`caption`, `text-muted`); 28px
//! day cells (`control-md`) 2px apart, Geist Mono 12px, `secondary` radius.
//! Weekends are `text-secondary`, other months' days `text-disabled`, today has
//! a 1px `accent-text` ring and number, the selected day an `accent` fill with
//! an `on-accent` number, days in a range `accent-subtle` with square corners,
//! unavailable days are `text-disabled` and struck through, and a day with
//! events has a 4px `accent-text` dot 2px above its bottom edge.
//!
//! The month shown is the widget's own (it follows the arrows and the
//! keyboard) unless the app sets [`Calendar::month`]. Weeks start on Monday by
//! default ([`Calendar::first_day`]); the words come from a [`DateText`]
//! (the catalogue's in the person's language, [`DateText::localized`]).
//!
//! Keyboard (the focus layer): the calendar is one Tab stop; the arrows move
//! the focused day by a day or a week, Page Up / Page Down by a month, Home and
//! End to the week's edges, Enter or Space select. The ring is the focus ring
//! 1px outside the day.

use iced::advanced::layout::{self, Layout};
use iced::advanced::text::{self as core_text, Paragraph as _};
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Shell, Widget, mouse, renderer};
use iced::alignment::Vertical;
use iced::keyboard::{self, key};
use iced::widget::button as iced_button;
use iced::widget::text::{LineHeight, Shaping, Wrapping};
use iced::{Background, Color, Event, Font, Length, Pixels, Point, Rectangle, Size};
use jiff::Span;

pub use jiff::civil::{Date, Time, Weekday};

use crate::focus::{self, Ring};
use crate::theme::{self, Button as BtnClass, IconVariant, Theme, outline, rounded};
use crate::{Element, Renderer, font};

// ---------------------------------------------------------------------------
// Words
// ---------------------------------------------------------------------------

/// The words and formats of the date and time widgets, in one place:
/// [`DateText::localized`] (the catalogue's, the default) or a table of the
/// app's own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DateText {
    pub months: [&'static str; 12],
    pub months_short: [&'static str; 12],
    /// Two-letter weekday names, Monday first.
    pub weekdays: [&'static str; 7],
    pub previous_month: &'static str,
    pub next_month: &'static str,
    /// The two halves of a 12-hour day.
    pub am: &'static str,
    pub pm: &'static str,
    /// Units in a duration helper ("11 h 30 min").
    pub hours: &'static str,
    pub minutes: &'static str,
    /// Appended when a time range crosses midnight.
    pub ends_tomorrow: &'static str,
    /// The placeholder of an empty date field.
    pub pick_a_date: &'static str,
}

/// US English (the catalogue's fallback, and fixed text for tests).
pub const ENGLISH: DateText = DateText {
    months: [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ],
    months_short: ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"],
    weekdays: ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"],
    previous_month: "Previous month",
    next_month: "Next month",
    am: "AM",
    pm: "PM",
    hours: "h",
    minutes: "min",
    ends_tomorrow: "ends tomorrow",
    pick_a_date: "Pick a date",
};

impl DateText {
    /// The words in the person's language, from libewe's catalogue
    /// (`libewe-month-1` …, `libewe-weekday-1` …); English where a word is
    /// missing. Built once per language and kept: the date widgets use it
    /// unless the app passes its own table.
    pub fn localized() -> &'static DateText {
        use std::sync::{Mutex, PoisonError};
        static BUILT: Mutex<Vec<(String, &'static DateText)>> = Mutex::new(Vec::new());
        let lang = crate::i18n::language();
        let mut built = BUILT.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, t)) = built.iter().find(|(l, _)| *l == lang) {
            return t;
        }
        // one leaked table per language the process ever shows (one or two)
        let word = |id: String, english: &'static str| -> &'static str {
            let s = crate::i18n::tr(&id);
            if s.is_empty() || s == id { english } else { Box::leak(s.into_boxed_str()) }
        };
        let e = &ENGLISH;
        let table: &'static DateText = Box::leak(Box::new(DateText {
            months: std::array::from_fn(|i| word(format!("libewe-month-{}", i + 1), e.months[i])),
            months_short: std::array::from_fn(|i| word(format!("libewe-month-short-{}", i + 1), e.months_short[i])),
            weekdays: std::array::from_fn(|i| word(format!("libewe-weekday-{}", i + 1), e.weekdays[i])),
            previous_month: word("libewe-previous-month".into(), e.previous_month),
            next_month: word("libewe-next-month".into(), e.next_month),
            am: word("libewe-am".into(), e.am),
            pm: word("libewe-pm".into(), e.pm),
            hours: word("libewe-unit-hours".into(), e.hours),
            minutes: word("libewe-unit-minutes".into(), e.minutes),
            ends_tomorrow: word("libewe-ends-tomorrow".into(), e.ends_tomorrow),
            pick_a_date: word("libewe-pick-a-date".into(), e.pick_a_date),
        }));
        built.push((lang, table));
        table
    }

    /// "September 2026".
    pub fn month_year(&self, year: i16, month: i8) -> String {
        format!("{} {year}", self.months[(month.clamp(1, 12) - 1) as usize])
    }
    /// "17 Sep 2026" (the date field's format).
    pub fn date(&self, d: Date) -> String {
        format!("{} {} {}", d.day(), self.months_short[(d.month() - 1) as usize], d.year())
    }
    /// The short name of a weekday ("Mo").
    pub fn weekday(&self, w: Weekday) -> &'static str {
        self.weekdays[w.to_monday_zero_offset() as usize]
    }
    /// "11 h · ends tomorrow", "45 min", "8 h 30 min" — the length of a time
    /// range for a helper line.
    pub fn span(&self, from: Time, to: Time) -> String {
        let a = i32::from(from.hour()) * 60 + i32::from(from.minute());
        let b = i32::from(to.hour()) * 60 + i32::from(to.minute());
        let tomorrow = b <= a;
        let total = if tomorrow { b + 24 * 60 - a } else { b - a };
        let (h, m) = (total / 60, total % 60);
        let mut s = match (h, m) {
            (0, m) => format!("{m} {}", self.minutes),
            (h, 0) => format!("{h} {}", self.hours),
            (h, m) => format!("{h} {} {m} {}", self.hours, self.minutes),
        };
        if tomorrow {
            s.push_str(" · ");
            s.push_str(self.ends_tomorrow);
        }
        s
    }
}

/// A date, in a `const` context too (`date(2026, 9, 17)`). Panics on an
/// impossible date, like `jiff::civil::date`.
pub const fn date(year: i16, month: i8, day: i8) -> Date {
    jiff::civil::date(year, month, day)
}

/// A time of day, hours and minutes (`time(20, 0)`).
pub const fn time(hour: i8, minute: i8) -> Time {
    jiff::civil::time(hour, minute, 0, 0)
}

/// Today in the system's time zone.
pub fn today() -> Date {
    jiff::ZonedDateTime::now().date()
}

fn add_days(d: Date, n: i64) -> Date {
    d.checked_add(Span::new().days(n)).unwrap_or(d)
}

fn add_months(d: Date, n: i64) -> Date {
    d.checked_add(Span::new().months(n)).unwrap_or(d)
}

fn first_of(year: i16, month: i8) -> Date {
    Date::new(year, month, 1).unwrap_or_else(|_| today().first_of_month())
}

// ---------------------------------------------------------------------------
// The widget
// ---------------------------------------------------------------------------

/// A month calendar. Build with [`calendar`].
pub struct Calendar<'a, Message> {
    value: Option<Date>,
    range: Option<(Date, Date)>,
    today: Date,
    events: Vec<Date>,
    min: Option<Date>,
    max: Option<Date>,
    first_day: Weekday,
    month: Option<(i16, i8)>,
    on_change: Option<Box<dyn Fn(Date) -> Message + 'a>>,
    on_month_change: Option<Box<dyn Fn(i16, i8) -> Message + 'a>>,
    text: &'static DateText,
    focused: Option<Date>,
}

/// A calendar with `value` selected, showing its month (or today's).
pub fn calendar<'a, Message>(value: Option<Date>) -> Calendar<'a, Message> {
    Calendar {
        value,
        range: None,
        today: today(),
        events: Vec::new(),
        min: None,
        max: None,
        first_day: Weekday::Monday,
        month: None,
        on_change: None,
        on_month_change: None,
        text: DateText::localized(),
        focused: None,
    }
}

impl<'a, Message> Calendar<'a, Message> {
    /// What choosing a day sends. Without it the calendar only shows.
    pub fn on_change(mut self, f: impl Fn(Date) -> Message + 'a) -> Self {
        self.on_change = Some(Box::new(f));
        self
    }
    /// A range: the ends are selected, the days between `accent-subtle`.
    pub fn range(mut self, start: Date, end: Date) -> Self {
        self.range = Some(if start <= end { (start, end) } else { (end, start) });
        self
    }
    /// Days with events get a dot.
    pub fn events(mut self, days: impl IntoIterator<Item = Date>) -> Self {
        self.events = days.into_iter().collect();
        self
    }
    /// Days before this are unavailable.
    pub fn min(mut self, d: Date) -> Self {
        self.min = Some(d);
        self
    }
    /// Days after this are unavailable.
    pub fn max(mut self, d: Date) -> Self {
        self.max = Some(d);
        self
    }
    /// The first day of the week (Monday unless the locale says otherwise).
    pub fn first_day(mut self, w: Weekday) -> Self {
        self.first_day = w;
        self
    }
    /// Show this month, decided by the app; the arrows then send
    /// [`Calendar::on_month_change`].
    pub fn month(mut self, year: i16, month: i8) -> Self {
        self.month = Some((year, month.clamp(1, 12)));
        self
    }
    pub fn on_month_change(mut self, f: impl Fn(i16, i8) -> Message + 'a) -> Self {
        self.on_month_change = Some(Box::new(f));
        self
    }
    /// Which day is today (tests, previews; the system's date otherwise).
    pub fn today(mut self, d: Date) -> Self {
        self.today = d;
        self
    }
    /// The words (month and weekday names).
    pub fn text(mut self, text: &'static DateText) -> Self {
        self.text = text;
        self
    }
    /// Start with keyboard focus on `day`, ring shown (previews).
    pub fn focused(mut self, day: Date) -> Self {
        self.focused = Some(day);
        self
    }
}

impl<'a, Message: 'a> From<Calendar<'a, Message>> for Element<'a, Message> {
    fn from(c: Calendar<'a, Message>) -> Self {
        Element::new(c)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Hit {
    Previous,
    Next,
    Day(Date),
}

#[derive(Debug, Default)]
struct CalState {
    month: Option<(i16, i8)>,
    focus: focus::State,
    day: Option<Date>,
    hover: Option<Hit>,
    pressed: Option<Hit>,
}

/// Every measurement, from the tokens.
struct Metrics {
    cell: f32,
    gap: f32,
    head: f32,
    head_gap: f32,
    dow: f32,
    button: f32,
    button_gap: f32,
    width: f32,
}

impl Metrics {
    fn get() -> Metrics {
        let t = theme::tokens();
        let s = &t.size;
        Metrics {
            cell: s.control_md,
            gap: s.space_xxs,
            head: s.control_sm,
            head_gap: s.space_s,
            dow: s.control_sm,
            button: s.control_sm,
            button_gap: s.space_xs,
            width: 7.0 * s.control_md + 6.0 * s.space_xxs,
        }
    }
    fn height(&self, weeks: usize) -> f32 {
        self.head + self.head_gap + self.dow + self.gap + weeks as f32 * (self.cell + self.gap) - self.gap
    }
    fn previous(&self, o: Point) -> Rectangle {
        Rectangle::new(
            Point::new(o.x + self.width - 2.0 * self.button - self.button_gap, o.y + (self.head - self.button) / 2.0),
            Size::new(self.button, self.button),
        )
    }
    fn next(&self, o: Point) -> Rectangle {
        Rectangle::new(
            Point::new(o.x + self.width - self.button, o.y + (self.head - self.button) / 2.0),
            Size::new(self.button, self.button),
        )
    }
    fn dow_cell(&self, o: Point, col: usize) -> Rectangle {
        Rectangle::new(
            Point::new(o.x + col as f32 * (self.cell + self.gap), o.y + self.head + self.head_gap),
            Size::new(self.cell, self.dow),
        )
    }
    fn day(&self, o: Point, week: usize, col: usize) -> Rectangle {
        let y0 = o.y + self.head + self.head_gap + self.dow + self.gap;
        Rectangle::new(
            Point::new(o.x + col as f32 * (self.cell + self.gap), y0 + week as f32 * (self.cell + self.gap)),
            Size::new(self.cell, self.cell),
        )
    }
}

impl<Message> Calendar<'_, Message> {
    fn shown(&self, state: &CalState) -> (i16, i8) {
        self.month
            .or(state.month)
            .or(self.value.map(|d| (d.year(), d.month())))
            .or(self.range.map(|(a, _)| (a.year(), a.month())))
            .unwrap_or((self.today.year(), self.today.month()))
    }

    /// The first day in the grid and the number of weeks.
    fn grid(&self, (year, month): (i16, i8)) -> (Date, usize) {
        let first = first_of(year, month);
        let offset =
            i64::from((first.weekday().to_monday_zero_offset() - self.first_day.to_monday_zero_offset()).rem_euclid(7));
        let start = add_days(first, -offset);
        let weeks = (offset as usize + first.days_in_month() as usize).div_ceil(7);
        (start, weeks)
    }

    fn enabled(&self, d: Date) -> bool {
        self.min.is_none_or(|m| d >= m) && self.max.is_none_or(|m| d <= m)
    }

    fn hit(&self, state: &CalState, bounds: Rectangle, p: Point) -> Option<Hit> {
        let m = Metrics::get();
        let o = bounds.position();
        if m.previous(o).contains(p) {
            return Some(Hit::Previous);
        }
        if m.next(o).contains(p) {
            return Some(Hit::Next);
        }
        let (start, weeks) = self.grid(self.shown(state));
        for w in 0..weeks {
            for c in 0..7 {
                if m.day(o, w, c).contains(p) {
                    return Some(Hit::Day(add_days(start, (w * 7 + c) as i64)));
                }
            }
        }
        None
    }

    /// The day the keyboard starts from in the shown month.
    fn anchor_day(&self, state: &CalState) -> Date {
        let (y, m) = self.shown(state);
        let in_month = |d: &Date| d.year() == y && d.month() == m;
        state
            .day
            .filter(in_month)
            .or(self.value.filter(in_month))
            .or(Some(self.today).filter(in_month))
            .unwrap_or_else(|| first_of(y, m))
    }

    fn show_month(&self, state: &mut CalState, shell: &mut Shell<'_, Message>, year: i16, month: i8) {
        if self.month.is_some() {
            if let Some(f) = &self.on_month_change {
                shell.publish(f(year, month));
            }
        } else {
            state.month = Some((year, month));
        }
        shell.invalidate_layout();
        shell.request_redraw();
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Calendar<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<CalState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(CalState {
            day: self.focused,
            focus: focus::State { focused: self.focused.is_some(), visible: self.focused.is_some() },
            ..CalState::default()
        })
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(&mut self, tree: &mut Tree, _renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let state = tree.state.downcast_ref::<CalState>();
        let m = Metrics::get();
        let (_, weeks) = self.grid(self.shown(state));
        layout::Node::new(limits.resolve(Length::Shrink, Length::Shrink, Size::new(m.width, m.height(weeks))))
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, _renderer: &Renderer, operation: &mut dyn Operation) {
        let state = tree.state.downcast_mut::<CalState>();
        let bounds = layout.bounds();
        operation.focusable(None, bounds, &mut state.focus);
        // what is written, for selectors and assistive tools
        let m = Metrics::get();
        let o = bounds.position();
        let (y, mo) = self.shown(state);
        operation.text(
            None,
            Rectangle::new(o, Size::new(m.width - 2.0 * m.button, m.head)),
            &self.text.month_year(y, mo),
        );
        operation.text(None, m.previous(o), self.text.previous_month);
        operation.text(None, m.next(o), self.text.next_month);
        let (start, weeks) = self.grid((y, mo));
        for w in 0..weeks {
            for c in 0..7 {
                let d = add_days(start, (w * 7 + c) as i64);
                if d.month() == mo {
                    operation.text(None, m.day(o, w, c), &d.day().to_string());
                }
            }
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
        let state = tree.state.downcast_mut::<CalState>();
        let bounds = layout.bounds();
        match event {
            Event::Mouse(mouse::Event::CursorMoved { .. } | mouse::Event::CursorLeft) => {
                let h = cursor.position().and_then(|p| self.hit(state, bounds, p));
                if h != state.hover {
                    state.hover = h;
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let Some(p) = cursor.position_over(bounds) else {
                    if state.focus.focused {
                        state.focus = focus::State::default();
                        shell.request_redraw();
                    }
                    return;
                };
                // a pointer press focuses silently
                state.focus = focus::State { focused: true, visible: false };
                state.pressed = self.hit(state, bounds, p);
                let (y, m) = self.shown(state);
                match state.pressed {
                    Some(Hit::Previous) => {
                        let d = add_months(first_of(y, m), -1);
                        self.show_month(state, shell, d.year(), d.month());
                    }
                    Some(Hit::Next) => {
                        let d = add_months(first_of(y, m), 1);
                        self.show_month(state, shell, d.year(), d.month());
                    }
                    Some(Hit::Day(d)) if self.enabled(d) => {
                        state.day = Some(d);
                        if (d.year(), d.month()) != (y, m) {
                            self.show_month(state, shell, d.year(), d.month());
                        }
                        if let Some(f) = &self.on_change {
                            shell.publish(f(d));
                        }
                    }
                    _ => {}
                }
                shell.capture_event();
                shell.request_redraw();
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if state.pressed.is_some() => {
                state.pressed = None;
                shell.request_redraw();
            }
            Event::Keyboard(keyboard::Event::KeyPressed { key, .. })
                if state.focus.focused && !shell.is_event_captured() =>
            {
                use key::Named;
                let from = self.anchor_day(state);
                let week_start = add_days(
                    from,
                    -i64::from(
                        (from.weekday().to_monday_zero_offset() - self.first_day.to_monday_zero_offset()).rem_euclid(7),
                    ),
                );
                let to = match key.as_ref() {
                    keyboard::Key::Named(Named::ArrowLeft) => add_days(from, -1),
                    keyboard::Key::Named(Named::ArrowRight) => add_days(from, 1),
                    keyboard::Key::Named(Named::ArrowUp) => add_days(from, -7),
                    keyboard::Key::Named(Named::ArrowDown) => add_days(from, 7),
                    keyboard::Key::Named(Named::PageUp) => add_months(from, -1),
                    keyboard::Key::Named(Named::PageDown) => add_months(from, 1),
                    keyboard::Key::Named(Named::Home) => week_start,
                    keyboard::Key::Named(Named::End) => add_days(week_start, 6),
                    keyboard::Key::Named(Named::Enter | Named::Space) | keyboard::Key::Character(" ") => {
                        if self.enabled(from)
                            && let Some(f) = &self.on_change
                        {
                            shell.publish(f(from));
                        }
                        state.day = Some(from);
                        state.focus.visible = true;
                        shell.capture_event();
                        shell.request_redraw();
                        return;
                    }
                    _ => return,
                };
                state.day = Some(to);
                state.focus.visible = true;
                if (to.year(), to.month()) != self.shown(state) {
                    self.show_month(state, shell, to.year(), to.month());
                }
                shell.capture_event();
                shell.request_redraw();
            }
            _ => {}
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
        let state = tree.state.downcast_ref::<CalState>();
        match cursor.position_over(layout.bounds()).and_then(|p| self.hit(state, layout.bounds(), p)) {
            Some(Hit::Day(d)) if !self.enabled(d) => mouse::Interaction::NotAllowed,
            Some(_) => mouse::Interaction::Pointer,
            None => mouse::Interaction::None,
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
        use iced::advanced::text::Renderer as _;
        let state = tree.state.downcast_ref::<CalState>();
        let tk = theme.tokens();
        let c = &tk.color;
        let s = &tk.size;
        let m = Metrics::get();
        let bounds = layout.bounds();
        let o = bounds.position();
        let hover = cursor.position_over(bounds).and_then(|p| self.hit(state, bounds, p));
        let (y, mo) = self.shown(state);

        let put =
            |r: &mut Renderer, content: String, at: Rectangle, size: f32, font: Font, color: Color, left: bool| {
                r.fill_text(
                    core_text::Text {
                        content,
                        bounds: at.size(),
                        size: Pixels(size),
                        line_height: LineHeight::Absolute(Pixels(at.height)),
                        font,
                        align_x: if left { core_text::Alignment::Left } else { core_text::Alignment::Center },
                        align_y: Vertical::Center,
                        shaping: Shaping::Advanced,
                        wrapping: Wrapping::None,
                    },
                    if left { Point::new(at.x, at.center_y()) } else { at.center() },
                    color,
                    bounds,
                );
            };

        // header: month and year, previous and next
        let title_at = Rectangle::new(
            Point::new(o.x + s.space_xs, o.y),
            Size::new(m.previous(o).x - o.x - 2.0 * s.space_xs, m.head),
        );
        put(
            renderer,
            self.text.month_year(y, mo),
            title_at,
            s.font_md,
            font::sans(iced::font::Weight::Semibold),
            theme::color(c.text_primary),
            true,
        );
        for (hit, rect, glyph) in
            [(Hit::Previous, m.previous(o), "chevron-left"), (Hit::Next, m.next(o), "chevron-right")]
        {
            let status = match (state.pressed == Some(hit), hover == Some(hit)) {
                (true, true) => iced_button::Status::Pressed,
                (_, true) => iced_button::Status::Hovered,
                _ => iced_button::Status::Active,
            };
            let st = <Theme as iced_button::Catalog>::style(
                theme,
                &BtnClass::Icon { variant: IconVariant::Ghost, round: false, selected: false },
                status,
            );
            if let Some(bg) = st.background {
                renderer.fill_quad(renderer::Quad { bounds: rect, border: st.border, ..renderer::Quad::default() }, bg);
            }
            if let Some(ch) = crate::icon::codepoint(glyph) {
                put(renderer, ch.to_string(), rect, s.icon_sm, font::ICONS, st.text_color, false);
            }
        }

        // weekday row
        for col in 0..7 {
            let w = self.first_day.wrapping_add(col as i64);
            put(
                renderer,
                self.text.weekday(w).to_string(),
                m.dow_cell(o, col),
                s.font_xs,
                font::SANS,
                theme::color(c.text_muted),
                false,
            );
        }

        // days
        let (start, weeks) = self.grid((y, mo));
        for w in 0..weeks {
            for col in 0..7 {
                let d = add_days(start, (w * 7 + col) as i64);
                let cell = m.day(o, w, col);
                let outside = d.month() != mo;
                let weekend = matches!(d.weekday(), Weekday::Saturday | Weekday::Sunday);
                let enabled = self.enabled(d);
                let is_end = self.range.is_some_and(|(a, b)| d == a || d == b);
                let selected = self.value == Some(d) || is_end;
                let between = self.range.is_some_and(|(a, b)| d > a && d < b);
                let today = d == self.today;
                let hovered = hover == Some(Hit::Day(d)) && enabled && !selected;

                let fill = if selected {
                    Some(c.accent)
                } else if between {
                    Some(c.accent_subtle)
                } else if hovered {
                    Some(c.surface_hover)
                } else {
                    None
                };
                let radius = if between && !selected { 0.0 } else { tk.shape.secondary };
                let ring = today && !selected;
                if fill.is_some() || ring {
                    renderer.fill_quad(
                        renderer::Quad {
                            bounds: cell,
                            border: if ring {
                                outline(c.accent_text, tk.shape.border_1, radius)
                            } else {
                                rounded(radius)
                            },
                            ..renderer::Quad::default()
                        },
                        fill.map_or(Background::Color(Color::TRANSPARENT), theme::bg),
                    );
                }
                let ink = if selected {
                    c.on_accent
                } else if !enabled || outside {
                    c.text_disabled
                } else if today {
                    c.accent_text
                } else if weekend {
                    c.text_secondary
                } else {
                    c.text_primary
                };
                let weight = if today || selected { iced::font::Weight::Semibold } else { iced::font::Weight::Normal };
                let number = d.day().to_string();
                put(renderer, number.clone(), cell, s.font_s, font::mono(weight), theme::color(ink), false);
                if !enabled {
                    // struck through: a line as wide as the number
                    let p = <Renderer as core_text::Renderer>::Paragraph::with_text(core_text::Text {
                        content: number.as_str(),
                        bounds: cell.size(),
                        size: Pixels(s.font_s),
                        line_height: LineHeight::Absolute(Pixels(s.line_s)),
                        font: font::mono(weight),
                        align_x: core_text::Alignment::Center,
                        align_y: Vertical::Center,
                        shaping: Shaping::Basic,
                        wrapping: Wrapping::None,
                    });
                    let w = p.min_width();
                    renderer.fill_quad(
                        renderer::Quad {
                            bounds: Rectangle::new(
                                Point::new(cell.center_x() - w / 2.0, cell.center_y()),
                                Size::new(w, tk.shape.border_1),
                            ),
                            ..renderer::Quad::default()
                        },
                        theme::bg(c.text_disabled),
                    );
                }
                if self.events.contains(&d) {
                    let dot = s.space_xs;
                    renderer.fill_quad(
                        renderer::Quad {
                            bounds: Rectangle::new(
                                Point::new(cell.center_x() - dot / 2.0, cell.y + cell.height - s.space_xxs - dot),
                                Size::new(dot, dot),
                            ),
                            border: rounded(tk.shape.full),
                            ..renderer::Quad::default()
                        },
                        theme::bg(if selected { c.on_accent } else { c.accent_text }),
                    );
                }
                if state.focus.focused && state.focus.visible && self.anchor_day(state) == d {
                    focus::draw_ring(renderer, theme, cell, Ring::Outside, tk.shape.secondary);
                }
            }
        }
    }
}
