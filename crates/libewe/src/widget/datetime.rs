//! Date and time fields (`DateTimePicker` card): a date field that opens a
//! Calendar in a popover, and a time field with hour and minute segments.
//!
//! ```ignore
//! use ewe::widget::{date_picker, time_field, HourCycle};
//! date_picker(self.start).on_change(Msg::Start).label("Start date") // Fn(Date) -> Msg
//! time_field(self.from).on_change(Msg::From)                     // Fn(Time) -> Msg
//! time_field(self.to).on_change(Msg::To).hour_cycle(HourCycle::H12)
//! ewe::widget::calendar::ENGLISH.span(from, to)                  // "11 h · ends tomorrow"
//! ```
//!
//! **Date field:** a text-field look (`surface-sunken`, 1px `border-strong`,
//! `text-muted` on hover, `focus-ring` while open, `primary` radius, 28px) with
//! a `calendar` icon and the date as the locale writes it ("17 Sep 2026").
//! Clicking it, or Enter/Space on it, opens a Popover `space-xs` below with the
//! Calendar; choosing a day closes it; Esc and a click outside close it too.
//!
//! **Time field:** the same frame with a `clock` icon and Geist Mono hour and
//! minute segments (and AM/PM in 12-hour time). The focused segment is filled
//! with `accent`, its number `on-accent`. Up/Down change it, digits fill it and
//! move on, Left/Right (and Tab inside) move between segments.

use iced::advanced::layout::{self, Layout};
use iced::advanced::text::{self as core_text, Paragraph as _};
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Shell, Widget, mouse, renderer};
use iced::alignment::Vertical;
use iced::keyboard::{self, key};
use iced::widget::text::{LineHeight, Shaping, Wrapping};
use iced::widget::{button as iced_button, container, row, text};
use iced::{Alignment, Color, Event, Font, Length, Padding, Pixels, Point, Rectangle, Shadow, Size};

use crate::focus::{self, Ring, focusable};
use crate::icon::icon;
use crate::theme::{self, Button as BtnClass, Container, Text as TextClass, Theme, outline};
use crate::widget::anchor::{Anchored, Content, FocusOnOpen, Target};
use crate::widget::calendar::{Date, DateText, ENGLISH, Time, Weekday, calendar};
use crate::widget::field::field;
use crate::{Element, Renderer, font};

// ---------------------------------------------------------------------------
// The field look
// ---------------------------------------------------------------------------

/// The text-field frame (`.ewe-input`) as a button style.
fn field_style(error: bool) -> BtnClass<'static> {
    BtnClass::custom(move |theme: &Theme, status| {
        let t = theme.tokens();
        let c = &t.color;
        let line = match status {
            _ if error => c.danger,
            iced_button::Status::Hovered | iced_button::Status::Pressed => c.text_muted,
            iced_button::Status::Disabled => c.border_subtle,
            iced_button::Status::Active => c.border_strong,
        };
        iced_button::Style {
            background: Some(theme::bg(if status == iced_button::Status::Disabled {
                c.surface_raised
            } else {
                c.surface_sunken
            })),
            text_color: theme::color(c.text_primary),
            border: outline(line, t.shape.field_border_width, t.shape.primary),
            shadow: Shadow::default(),
            snap: true,
        }
    })
}

/// The first letter of a (localised) label, lower-cased — never a byte slice.
fn initial(s: &str) -> String {
    s.chars().next().map(|c| c.to_lowercase().collect()).unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Date picker
// ---------------------------------------------------------------------------

/// A date field with a calendar popover. Build with [`date_picker`].
pub struct DatePicker<'a, Message> {
    value: Option<Date>,
    on_change: Option<Box<dyn Fn(Date) -> Message + 'a>>,
    label: Option<String>,
    placeholder: Option<String>,
    helper: Option<String>,
    error: Option<String>,
    min: Option<Date>,
    max: Option<Date>,
    today: Option<Date>,
    events: Vec<Date>,
    first_day: Weekday,
    width: Length,
    text: &'static DateText,
}

/// A date field showing `value`. Without [`DatePicker::on_change`] it is
/// disabled.
pub fn date_picker<'a, Message>(value: Option<Date>) -> DatePicker<'a, Message> {
    let t = theme::tokens();
    DatePicker {
        value,
        on_change: None,
        label: None,
        placeholder: None,
        helper: None,
        error: None,
        min: None,
        max: None,
        today: None,
        events: Vec::new(),
        first_day: Weekday::Monday,
        // the card's field: 200px, about seven controls
        width: Length::Fixed(7.0 * t.size.control_md + t.size.space_xs),
        text: &ENGLISH,
    }
}

impl<'a, Message> DatePicker<'a, Message> {
    /// The day chosen in the calendar.
    pub fn on_change(mut self, f: impl Fn(Date) -> Message + 'a) -> Self {
        self.on_change = Some(Box::new(f));
        self
    }
    /// The label above the field (12px, 500).
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
    /// What an empty field says (default "Pick a date").
    pub fn placeholder(mut self, p: impl Into<String>) -> Self {
        self.placeholder = Some(p.into());
        self
    }
    /// A helper line under the field.
    pub fn helper(mut self, h: impl Into<String>) -> Self {
        self.helper = Some(h.into());
        self
    }
    /// An error: `danger` outline and this line under the field.
    pub fn error(mut self, e: impl Into<String>) -> Self {
        self.error = Some(e.into());
        self
    }
    pub fn min(mut self, d: Date) -> Self {
        self.min = Some(d);
        self
    }
    pub fn max(mut self, d: Date) -> Self {
        self.max = Some(d);
        self
    }
    /// Which day is today (tests, previews).
    pub fn today(mut self, d: Date) -> Self {
        self.today = Some(d);
        self
    }
    /// Days with events get a dot in the calendar.
    pub fn events(mut self, days: impl IntoIterator<Item = Date>) -> Self {
        self.events = days.into_iter().collect();
        self
    }
    pub fn first_day(mut self, w: Weekday) -> Self {
        self.first_day = w;
        self
    }
    pub fn width(mut self, w: impl Into<Length>) -> Self {
        self.width = w.into();
        self
    }
    /// The words and the date format.
    pub fn text(mut self, text: &'static DateText) -> Self {
        self.text = text;
        self
    }
}

impl<'a, Message: Clone + 'a> From<DatePicker<'a, Message>> for Element<'a, Message> {
    fn from(p: DatePicker<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let error = p.error.is_some();
        let (shown, class) = match p.value {
            Some(d) => (p.text.date(d), TextClass::Primary),
            None => (p.placeholder.clone().unwrap_or_else(|| p.text.pick_a_date.to_string()), TextClass::Muted),
        };
        // the field: a button so it takes the pointer; disabled without `on_change`
        fn boxed<'a, M: 'a>(shown: String, class: TextClass, width: Length, error: bool) -> iced_button::Button<'a, M, Theme> {
            let t = theme::tokens();
            let s = &t.size;
            let content = row![
                icon("calendar").px(s.icon_md).class(TextClass::Muted),
                text(shown)
                    .size(s.font_md)
                    .line_height(Pixels(s.line_md))
                    .font(font::SANS)
                    .wrapping(text::Wrapping::None)
                    .class(class),
            ]
            .spacing(s.space_xs)
            .align_y(Alignment::Center);
            iced_button(container(content).center_y(Length::Fill))
                .height(s.control_md)
                .padding(Padding::from([0.0, s.space_s]))
                .width(width)
                .class(field_style(error))
        }
        let Some(on_change) = p.on_change else {
            let at_rest: Element<'a, Message> = boxed(shown, class, p.width, error).into();
            return field(at_rest).label_maybe(p.label).helper_maybe(p.helper).error_maybe(p.error).width(p.width).into();
        };
        let boxed = boxed::<()>(shown, class, p.width, error).on_press(());
        let trigger: Element<'a, ()> =
            focusable(boxed).on_activate(()).ring(Ring::Inside).radius(t.shape.primary).into();

        let mut cal = calendar(p.value).on_change(on_change).first_day(p.first_day).events(p.events).text(p.text);
        if let Some(d) = p.min {
            cal = cal.min(d);
        }
        if let Some(d) = p.max {
            cal = cal.max(d);
        }
        if let Some(d) = p.today {
            cal = cal.today(d);
        }
        // `.ewe-popover` with the calendar: `space-s` padding, `space-xxs` round the grid
        let pop = container(container(cal).padding(s.space_xxs)).padding(s.space_s).class(Container::Popover);
        // its own focus scope: Tab stays in the picker instead of walking the page under it
        let mut a = Anchored::new(Target::Toggle(trigger), Some(Content::Plain(focus::scope(pop).into())));
        a.close_on_message = true;
        a.ring_when_open = Some(t.shape.primary);
        a.focus_on_open = FocusOnOpen::Keyboard;

        // the Field anatomy (label, helper, error) is shared with every form control
        field(Element::from(a)).label_maybe(p.label).helper_maybe(p.helper).error_maybe(p.error).width(p.width).into()
    }
}

// ---------------------------------------------------------------------------
// Time field
// ---------------------------------------------------------------------------

/// 24-hour or 12-hour time, as the person set it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HourCycle {
    #[default]
    H23,
    H12,
}

/// A time field's segments.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TimeSegment {
    #[default]
    Hours,
    Minutes,
    /// AM / PM (12-hour time only).
    Period,
}

/// A time field. Build with [`time_field`].
pub struct TimeField<'a, Message> {
    value: Time,
    on_change: Option<Box<dyn Fn(Time) -> Message + 'a>>,
    cycle: HourCycle,
    editing: Option<TimeSegment>,
    error: bool,
    width: Option<f32>,
    text: &'static DateText,
}

/// A time field showing `value` (hours and minutes).
pub fn time_field<'a, Message>(value: Time) -> TimeField<'a, Message> {
    TimeField { value, on_change: None, cycle: HourCycle::H23, editing: None, error: false, width: None, text: &ENGLISH }
}

impl<'a, Message> TimeField<'a, Message> {
    /// What a change sends. Without it the field only shows.
    pub fn on_change(mut self, f: impl Fn(Time) -> Message + 'a) -> Self {
        self.on_change = Some(Box::new(f));
        self
    }
    pub fn hour_cycle(mut self, cycle: HourCycle) -> Self {
        self.cycle = cycle;
        self
    }
    /// Start editing `segment` (previews: the accent fill on it).
    pub fn editing(mut self, segment: TimeSegment) -> Self {
        self.editing = Some(segment);
        self
    }
    /// The `danger` outline.
    pub fn error(mut self, error: bool) -> Self {
        self.error = error;
        self
    }
    /// A fixed width (the card's fields are 120px).
    pub fn width(mut self, w: f32) -> Self {
        self.width = Some(w);
        self
    }
    pub fn text(mut self, text: &'static DateText) -> Self {
        self.text = text;
        self
    }

    fn segments(&self) -> Vec<TimeSegment> {
        match self.cycle {
            HourCycle::H23 => vec![TimeSegment::Hours, TimeSegment::Minutes],
            HourCycle::H12 => vec![TimeSegment::Hours, TimeSegment::Minutes, TimeSegment::Period],
        }
    }

    fn label(&self, seg: TimeSegment, v: Time) -> String {
        match (seg, self.cycle) {
            (TimeSegment::Hours, HourCycle::H23) => format!("{:02}", v.hour()),
            (TimeSegment::Hours, HourCycle::H12) => format!("{:02}", (v.hour() + 11) % 12 + 1),
            (TimeSegment::Minutes, _) => format!("{:02}", v.minute()),
            (TimeSegment::Period, _) => (if v.hour() < 12 { self.text.am } else { self.text.pm }).to_string(),
        }
    }
}

impl<'a, Message: 'a> From<TimeField<'a, Message>> for Element<'a, Message> {
    fn from(f: TimeField<'a, Message>) -> Self {
        Element::new(f)
    }
}

#[derive(Debug, Default)]
struct TimeState {
    focus: focus::State,
    segment: TimeSegment,
    /// The first digit typed into the segment.
    typed: Option<i8>,
    /// The time as edited (the app's value until it changes).
    value: Option<Time>,
    seen: Option<Time>,
    /// TimeSegment boxes and the separator, relative to the field.
    boxes: Vec<(TimeSegment, Rectangle)>,
    separator: Rectangle,
    hovered: bool,
}

fn with(v: Time, hour: i8, minute: i8) -> Time {
    Time::new(hour.rem_euclid(24), minute.rem_euclid(60), 0, 0).unwrap_or(v)
}

impl<Message> TimeField<'_, Message> {
    fn metrics(&self) -> (f32, f32, f32, f32, f32) {
        let t = theme::tokens();
        let s = &t.size;
        // padding, icon, gap, segment height, segment minimum width
        (s.space_s, s.icon_md, s.space_xs, s.control_md - 3.0 * s.space_xs + t.shape.border_2, s.space_md + s.space_xs)
    }

    fn set(&self, state: &mut TimeState, shell: &mut Shell<'_, Message>, v: Time) {
        state.value = Some(v);
        if let Some(f) = &self.on_change {
            shell.publish(f(v));
        }
        shell.request_redraw();
    }

    fn step(&self, state: &mut TimeState, shell: &mut Shell<'_, Message>, by: i8) {
        let v = state.value.unwrap_or(self.value);
        let next = match state.segment {
            TimeSegment::Hours => with(v, v.hour() + by, v.minute()),
            TimeSegment::Minutes => with(v, v.hour(), v.minute() + by),
            TimeSegment::Period => with(v, v.hour() + 12, v.minute()),
        };
        state.typed = None;
        self.set(state, shell, next);
    }

    fn digit(&self, state: &mut TimeState, shell: &mut Shell<'_, Message>, d: i8) {
        let v = state.value.unwrap_or(self.value);
        let pm = v.hour() >= 12;
        match state.segment {
            TimeSegment::Hours => {
                let (max_first, to_hour): (i8, Box<dyn Fn(i8) -> i8>) = match self.cycle {
                    HourCycle::H23 => (2, Box::new(|h| h)),
                    // 12 → 0 or 12, 1…11 → AM or PM as now
                    HourCycle::H12 => (1, Box::new(move |h: i8| (h % 12) + if pm { 12 } else { 0 })),
                };
                let (h, done) = match state.typed {
                    None if d > max_first => (d, true),
                    None => (d, false),
                    Some(a) => {
                        let both = a * 10 + d;
                        let ok = match self.cycle {
                            HourCycle::H23 => both <= 23,
                            HourCycle::H12 => (1..=12).contains(&both),
                        };
                        (if ok { both } else { d }, true)
                    }
                };
                state.typed = if done { None } else { Some(d) };
                self.set(state, shell, with(v, to_hour(h), v.minute()));
                if done {
                    state.segment = TimeSegment::Minutes;
                }
            }
            TimeSegment::Minutes => {
                let (m, done) = match state.typed {
                    None if d > 5 => (d, true),
                    None => (d, false),
                    Some(a) => (a * 10 + d, true),
                };
                state.typed = if done { None } else { Some(d) };
                self.set(state, shell, with(v, v.hour(), m));
                if done && self.cycle == HourCycle::H12 {
                    state.segment = TimeSegment::Period;
                }
            }
            TimeSegment::Period => {}
        }
    }
}

impl<Message> Widget<Message, Theme, Renderer> for TimeField<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<TimeState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(TimeState {
            focus: focus::State { focused: self.editing.is_some(), visible: self.editing.is_some() },
            segment: self.editing.unwrap_or_default(),
            seen: Some(self.value),
            ..TimeState::default()
        })
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<TimeState>();
        if state.seen != Some(self.value) {
            // the app moved on: its value is the truth again
            state.seen = Some(self.value);
            state.value = None;
        }
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(&mut self, tree: &mut Tree, _renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let t = theme::tokens();
        let s = &t.size;
        let (pad, icon_w, gap, seg_h, seg_min) = self.metrics();
        let measure = |content: &str| {
            <Renderer as core_text::Renderer>::Paragraph::with_text(core_text::Text {
                content,
                bounds: Size::INFINITE,
                size: Pixels(s.font_md),
                line_height: LineHeight::Absolute(Pixels(seg_h)),
                font: font::MONO,
                align_x: core_text::Alignment::Left,
                align_y: Vertical::Top,
                shaping: Shaping::Basic,
                wrapping: Wrapping::None,
            })
            .min_width()
        };
        let state = tree.state.downcast_mut::<TimeState>();
        let v = state.value.unwrap_or(self.value);
        let h = s.control_md;
        let y = (h - seg_h) / 2.0;
        let mut x = pad + icon_w + gap;
        state.boxes.clear();
        for (i, seg) in self.segments().into_iter().enumerate() {
            if i == 1 {
                let w = measure(":");
                state.separator = Rectangle::new(Point::new(x + s.space_xxs, y), Size::new(w, seg_h));
                x += w + 2.0 * s.space_xxs;
            } else if i == 2 {
                x += s.space_xs;
            }
            let w = (measure(&self.label(seg, v)) + 2.0 * s.space_xxs).max(seg_min);
            state.boxes.push((seg, Rectangle::new(Point::new(x, y), Size::new(w, seg_h))));
            x += w;
        }
        let width = self.width.unwrap_or(x + pad);
        layout::Node::new(limits.resolve(Length::Shrink, Length::Shrink, Size::new(width, h)))
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, _renderer: &Renderer, operation: &mut dyn Operation) {
        let state = tree.state.downcast_mut::<TimeState>();
        let v = state.value.unwrap_or(self.value);
        operation.focusable(None, layout.bounds(), &mut state.focus);
        let o = layout.bounds().position();
        for (seg, r) in state.boxes.clone() {
            operation.text(None, Rectangle::new(o + iced::Vector::new(r.x, r.y), r.size()), &self.label(seg, v));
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
        let state = tree.state.downcast_mut::<TimeState>();
        let bounds = layout.bounds();
        let segs = self.segments();
        let index = |s: TimeSegment| segs.iter().position(|x| *x == s).unwrap_or(0);
        match event {
            Event::Mouse(mouse::Event::CursorMoved { .. } | mouse::Event::CursorLeft) => {
                let over = cursor.is_over(bounds);
                if over != state.hovered {
                    state.hovered = over;
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if let Some(p) = cursor.position_over(bounds) {
                    let local = Point::new(p.x - bounds.x, p.y - bounds.y);
                    state.segment = state
                        .boxes
                        .iter()
                        .find(|(_, r)| local.x >= r.x && local.x <= r.x + r.width)
                        .map_or(TimeSegment::Hours, |(s, _)| *s);
                    state.focus = focus::State { focused: true, visible: false };
                    state.typed = None;
                    shell.capture_event();
                    shell.request_redraw();
                } else if state.focus.focused {
                    state.focus = focus::State::default();
                    state.typed = None;
                    shell.request_redraw();
                }
            }
            Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. })
                if state.focus.focused && !shell.is_event_captured() =>
            {
                use key::Named;
                let i = index(state.segment);
                match key.as_ref() {
                    keyboard::Key::Named(Named::ArrowUp) => self.step(state, shell, 1),
                    keyboard::Key::Named(Named::ArrowDown) => self.step(state, shell, -1),
                    keyboard::Key::Named(Named::ArrowLeft) if i > 0 => {
                        state.segment = segs[i - 1];
                        state.typed = None;
                    }
                    keyboard::Key::Named(Named::ArrowRight) if i + 1 < segs.len() => {
                        state.segment = segs[i + 1];
                        state.typed = None;
                    }
                    // Tab walks the segments, then leaves the field
                    keyboard::Key::Named(Named::Tab) if !modifiers.shift() && i + 1 < segs.len() => {
                        state.segment = segs[i + 1];
                        state.typed = None;
                    }
                    keyboard::Key::Named(Named::Tab) if modifiers.shift() && i > 0 => {
                        state.segment = segs[i - 1];
                        state.typed = None;
                    }
                    keyboard::Key::Named(Named::Backspace) => state.typed = None,
                    keyboard::Key::Character(c) => {
                        let c = c.to_lowercase();
                        if let Some(d) = c.chars().next().and_then(|ch| ch.to_digit(10)) {
                            self.digit(state, shell, d as i8);
                        } else if state.segment == TimeSegment::Period
                            && (c.starts_with(&initial(self.text.am)) || c.starts_with(&initial(self.text.pm)))
                        {
                            let v = state.value.unwrap_or(self.value);
                            let want_pm = c.starts_with(&initial(self.text.pm));
                            if want_pm != (v.hour() >= 12) {
                                self.step(state, shell, 12);
                            }
                        } else {
                            return;
                        }
                    }
                    _ => return,
                }
                shell.capture_event();
                shell.invalidate_layout();
                shell.request_redraw();
            }
            _ => {}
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
        if cursor.is_over(layout.bounds()) { mouse::Interaction::Text } else { mouse::Interaction::None }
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
        let state = tree.state.downcast_ref::<TimeState>();
        let tk = theme.tokens();
        let c = &tk.color;
        let s = &tk.size;
        let bounds = layout.bounds();
        let o = bounds.position();
        let (pad, icon_w, _, _, _) = self.metrics();
        let focused = state.focus.focused;
        let line = if focused {
            c.focus_ring
        } else if self.error {
            c.danger
        } else if cursor.is_over(bounds) {
            c.text_muted
        } else {
            c.border_strong
        };
        renderer.fill_quad(
            renderer::Quad {
                bounds,
                border: outline(line, tk.shape.field_border_width, tk.shape.primary),
                ..renderer::Quad::default()
            },
            theme::bg(c.surface_sunken),
        );
        let put = |r: &mut Renderer, content: String, at: Rectangle, size: f32, font: Font, color: Color| {
            r.fill_text(
                core_text::Text {
                    content,
                    bounds: at.size(),
                    size: Pixels(size),
                    line_height: LineHeight::Absolute(Pixels(at.height)),
                    font,
                    align_x: core_text::Alignment::Center,
                    align_y: Vertical::Center,
                    shaping: Shaping::Basic,
                    wrapping: Wrapping::None,
                },
                at.center(),
                color,
                bounds,
            );
        };
        if let Some(ch) = crate::icon::codepoint("clock") {
            let at = Rectangle::new(Point::new(o.x + pad, o.y), Size::new(icon_w, bounds.height));
            put(renderer, ch.to_string(), at, s.icon_md, font::ICONS, theme::color(c.text_muted));
        }
        let v = state.value.unwrap_or(self.value);
        let shift = |r: Rectangle| Rectangle::new(Point::new(o.x + r.x, o.y + r.y), r.size());
        if !state.boxes.is_empty() && self.segments().len() > 1 {
            put(renderer, ":".into(), shift(state.separator), s.font_md, font::MONO, theme::color(c.text_muted));
        }
        for (seg, r) in &state.boxes {
            let r = shift(*r);
            let on = focused && state.segment == *seg;
            if on {
                renderer.fill_quad(
                    renderer::Quad { bounds: r, border: theme::rounded(tk.shape.slight), ..renderer::Quad::default() },
                    theme::bg(c.accent),
                );
            }
            put(
                renderer,
                self.label(*seg, v),
                r,
                s.font_md,
                font::MONO,
                theme::color(if on { c.on_accent } else { c.text_primary }),
            );
        }
    }
}
