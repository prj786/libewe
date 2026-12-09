//! Toast and the Toaster (`Toast` card).
//!
//! ```ignore
//! use ewe::widget::{toast, toaster, Toasts, ToastEvent};
//! // state
//! toasts: Toasts<Msg>,
//! // update
//! Msg::Trashed(name) => { self.toasts.push(toast(format!("Moved **{name}** to Trash"))
//!     .icon("trash-2").action("Undo", Msg::Restore(name))); }
//! Msg::Toast(e) => if let Some(m) = self.toasts.update(e) { return self.update(m) },
//! // view: the toasts over the window, bottom centre
//! toaster(content, &self.toasts, Msg::Toast)
//! // subscription: one tick when a toast runs out, frames while one fades
//! self.toasts.subscription().map(Msg::Toast)
//! ```
//!
//! A toast is `surface-overlay`, 1px `border-subtle`, `rounded`, `shadow-float`,
//! at least 40px (`control-xl`) tall, at most `panel-lg` wide, 12px padding on
//! the left and 4px elsewhere: an optional 16px icon (`text-secondary`, or the
//! status colour), the message (13px, one line; `**name**` is weight 600), one
//! action (13px weight 600 `accent-text`, 32px tall) and a 1px divider
//! (`icon-lg` tall) after it, a close button (`control-md`, an `x` at
//! `icon-md`), and a 2px `accent` timer line along the bottom edge, inside
//! the border, that shrinks while it waits — as ewe's shell draws it
//! (`Toast.qml`).
//!
//! [`Toasts`] keeps them: one at a time by default (a new one replaces the
//! current one), 5 seconds or 8 with an action, the timer paused while the
//! pointer is over the toast. They rise `slideOffset` and fade in over `durBase`
//! and fade out over `durFast` (Reduce motion: no motion). The action runs from
//! its button only — [`Toasts::update`] hands its message back to the app.
//!
//! What it costs while it waits: nothing per frame. The timer line draws
//! itself on the clock ([`crate::motion::timeline`]); the app gets one tick when
//! a toast runs out, and frames only during the short fades.

use std::time::{Duration, Instant};

use iced::widget::{button as iced_button, column, container, mouse_area, row, space, span, stack, text};
use iced::{Alignment, Length, Padding, Pixels, Point, Shadow, Size, Subscription};

use crate::focus::{Ring, focusable};
use crate::icon::IconSize;
use crate::icon::icon;
use crate::motion;
use crate::theme::{self, Button as BtnClass, Container, Rgba, Text as TextClass, Theme, Tone};
use crate::widget::ellipsis::ellipsis;
use crate::widget::rich::rich_text;
use crate::widget::spinner::{SpinnerTone, spinner};
use crate::{Element, font};

/// How long a toast stays: 5 seconds (`Toast` card).
pub const TIMEOUT: Duration = Duration::from_secs(5);
/// How long a toast with an action stays: 8 seconds.
pub const TIMEOUT_WITH_ACTION: Duration = Duration::from_secs(8);
/// The shortest wait the expiry tick asks for (a clock can fire a hair early:
/// the next tick is never a zero interval) — a timer floor, not a design duration.
const MIN_WAIT: Duration = Duration::from_millis(1);

/// The 2px timer line: still at a fraction left (previews, a hovered or
/// leaving toast) or running out on the clock from `start` to `end`.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Line {
    Still(f32),
    Running { start: Instant, end: Instant },
}

// ---------------------------------------------------------------------------
// Toast
// ---------------------------------------------------------------------------

/// A toast. Build with [`toast`]; show it with [`Toasts::push`]. As an
/// element it is the card itself (previews).
#[derive(Debug, Clone)]
pub struct Toast<Message> {
    message: String,
    icon: Option<&'static str>,
    tone: Tone,
    action: Option<(String, Message)>,
    busy: bool,
    timeout: Option<Duration>,
    close_button: Option<bool>,
    on_close: Option<Message>,
    progress: Option<f32>,
}

/// A toast saying what just happened, in sentence case. Put the thing's name
/// between `**` to set it in weight 600: `"Moved **report.pdf** to Trash"`.
pub fn toast<Message>(message: impl Into<String>) -> Toast<Message> {
    Toast {
        message: message.into(),
        icon: None,
        tone: Tone::Neutral,
        action: None,
        busy: false,
        timeout: None,
        close_button: None,
        on_close: None,
        progress: None,
    }
}

impl<Message: Clone> Toast<Message> {
    /// A 16px Lucide icon before the message.
    pub fn icon(mut self, name: &'static str) -> Self {
        self.icon = Some(name);
        self
    }
    /// The icon's colour: `Success`, `Warning` and `Danger` tint it.
    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }
    /// Shorthand for a `circle-check` in `success`.
    pub fn success(self) -> Self {
        self.icon("circle-check").tone(Tone::Success)
    }
    /// Shorthand for a `circle-x` in `danger`.
    pub fn danger(self) -> Self {
        self.icon("circle-x").tone(Tone::Danger)
    }
    /// The one action ("Undo", "Show", "Retry"). Stays 8 seconds.
    pub fn action(mut self, label: impl Into<String>, message: Message) -> Self {
        self.action = Some((label.into(), message));
        self
    }
    /// Something is in progress ("Moving 3 files…"): a spinner glyph replaces
    /// the icon and it waits until replaced or dismissed.
    pub fn busy(mut self) -> Self {
        self.busy = true;
        self
    }
    /// Stay this long instead of 5 (or 8) seconds.
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }
    /// Show the close button (default: yes); the divider before it shows
    /// with an action.
    /// Toasts never close on a click outside: they time out.
    pub fn close_button(mut self, show: bool) -> Self {
        self.close_button = Some(show);
        self
    }
    /// The close button's message, for a toast shown on its own (previews).
    pub fn on_close(mut self, message: Message) -> Self {
        self.on_close = Some(message);
        self
    }
    /// Draw the timer line at this fraction (previews; [`Toasts`] runs it).
    pub fn progress(mut self, fraction: f32) -> Self {
        self.progress = Some(fraction.clamp(0.0, 1.0));
        self
    }

    fn duration(&self) -> Duration {
        self.timeout.unwrap_or(if self.action.is_some() { TIMEOUT_WITH_ACTION } else { TIMEOUT })
    }

    fn shows_close_button(&self) -> bool {
        self.close_button.unwrap_or(true)
    }

    /// The card, faded to `alpha`, with the timer line.
    fn card<'a>(
        &self,
        alpha: f32,
        line: Option<Line>,
        on_action: Option<Message>,
        on_close: Option<Message>,
    ) -> Element<'a, Message>
    where
        Message: 'a,
    {
        let t = theme::tokens();
        let s = &t.size;
        let sh = &t.shape;
        let fade = move |c: Rgba| c.with_alpha(c.a * alpha);
        let c = &t.color;

        let mut r = row![].spacing(s.space_s).align_y(Alignment::Center);
        if self.busy {
            // the Spinner component: it turns on its own, no subscription needed
            r = r.push(spinner().size(IconSize::Md).tone(SpinnerTone::Neutral));
        } else if let Some(name) = self.icon {
            let tint = match self.tone {
                Tone::Success | Tone::Warning | Tone::Danger => self.tone.strong(c),
                _ => c.text_secondary,
            };
            r = r.push(icon(name).px(s.icon_md).class(TextClass::Role(fade(tint))));
        }
        r = r.push(container(message(&self.message, fade(c.text_primary))).padding(Padding::from([s.space_xs, 0.0])));
        if let (Some((label, _)), Some(m)) = (&self.action, on_action) {
            let label = text(label.clone())
                .size(s.font_md)
                .line_height(Pixels(s.line_md))
                .font(font::sans(iced::font::Weight::Semibold))
                .wrapping(text::Wrapping::None);
            let b = iced_button(container(label).center_y(Length::Fill))
                .height(s.control_lg)
                .padding(Padding::from([0.0, s.space_s]))
                .class(BtnClass::custom(move |theme: &Theme, status| {
                    let tk = theme.tokens();
                    let cc = &tk.color;
                    let fill = match status {
                        iced_button::Status::Hovered => Some(cc.surface_hover),
                        iced_button::Status::Pressed => Some(cc.surface_pressed),
                        _ => None,
                    };
                    iced_button::Style {
                        background: fill.map(|f| theme::bg(f.with_alpha(f.a * alpha))),
                        text_color: theme::color(cc.accent_text.with_alpha(cc.accent_text.a * alpha)),
                        border: theme::rounded(tk.shape.primary),
                        shadow: Shadow::default(),
                        snap: true,
                    }
                }))
                .on_press(m.clone());
            r = r.push(focusable(b).on_activate(m).ring(Ring::Inside).radius(sh.primary));
        }
        if self.action.is_some() && on_close.is_some() && self.shows_close_button() {
            r = r.push(
                container(space().width(sh.border_1).height(s.icon_lg)).class(Container::fill(fade(c.border_subtle))),
            );
        }
        if let Some(m) = on_close.filter(|_| self.shows_close_button()) {
            let x = iced_button(container(icon("x").px(s.icon_md)).center(Length::Fill))
                .padding(0)
                .width(s.control_md)
                .height(s.control_md)
                .class(BtnClass::custom(move |theme: &Theme, status| {
                    let mut st = <Theme as iced_button::Catalog>::style(
                        theme,
                        &BtnClass::Icon { variant: theme::IconVariant::Ghost, round: false, selected: false },
                        status,
                    );
                    st.background = st.background.map(|b| match b {
                        iced::Background::Color(col) => iced::Background::Color(col.scale_alpha(alpha)),
                        other => other,
                    });
                    st.text_color = st.text_color.scale_alpha(alpha);
                    st
                }))
                .on_press(m.clone());
            r = r.push(focusable(x).on_activate(m).ring(Ring::Outside).radius(sh.primary));
        }

        // at least `control-xl` tall: a strut beside the row, outside its spacing
        let r = row![space().height(s.control_xl - 2.0 * s.space_xs), r].align_y(Alignment::Center);
        let card = container(r)
            .padding(Padding { top: s.space_xs, right: s.space_xs, bottom: s.space_xs, left: s.space_s + s.space_xs })
            .max_width(s.panel_lg)
            .class(Container::custom(move |theme: &Theme| {
                let mut st = <Theme as container::Catalog>::style(theme, &Container::Toast);
                st.background = st.background.map(|b| match b {
                    iced::Background::Color(col) => iced::Background::Color(col.scale_alpha(alpha)),
                    other => other,
                });
                st.border.color = st.border.color.scale_alpha(alpha);
                st.shadow.color = st.shadow.color.scale_alpha(alpha);
                st
            }));

        let line = match line {
            Some(Line::Still(p)) if p <= 0.0 => None,
            other => other,
        };
        let Some(line) = line else {
            return card.into();
        };
        // the 2px timer line runs along the bottom edge inside the border,
        // from the left border to the right one (`Toast.qml`'s line)
        let h = sh.border_2;
        let inset = sh.border_1;
        // what is left of the time, drawn from the left: no message per frame
        let draw = move |frame: &mut iced::widget::canvas::Frame, theme: &Theme, left: f32| {
            let a = theme.colors().accent;
            let w = frame.width() * left.clamp(0.0, 1.0);
            frame.fill_rectangle(Point::ORIGIN, Size::new(w, frame.height()), theme::color(a.with_alpha(a.a * alpha)));
        };
        let canvas = match line {
            Line::Still(p) => motion::still_at(p, draw),
            Line::Running { start, end } => motion::timeline(start, end, move |f, th, v| draw(f, th, 1.0 - v)),
        };
        let timer = container(column![space().height(Length::Fill), canvas.width(Length::Fill).height(h)])
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(Padding { top: 0.0, right: inset, bottom: sh.border_1, left: inset });
        stack![card, timer].into()
    }
}

/// A run of the message in one style ([`markup`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Run {
    /// The words.
    pub text: String,
    /// Weight 600.
    pub bold: bool,
    /// Italic.
    pub italic: bool,
    /// Underlined.
    pub underline: bool,
    /// Struck through.
    pub strike: bool,
}

/// The toast's inline markup, the one the shell's `StyledText` messages
/// come down to: `**bold**` (the thing's name, weight 600), `*italic*`,
/// `__underline__`, `~~strike~~`. A marker without its pair is plain text
/// ("3 * 4", "my__file").
pub fn markup(m: &str) -> Vec<Run> {
    let pairs = |marker: &str| -> bool {
        let n = if marker == "*" {
            m.matches('*').count() - 2 * m.matches("**").count()
        } else {
            m.matches(marker).count()
        };
        n > 0 && n % 2 == 0
    };
    let (bold, italic, underline, strike) = (pairs("**"), pairs("*"), pairs("__"), pairs("~~"));
    let mut runs: Vec<Run> = Vec::new();
    let mut run = Run::default();
    let mut rest = m;
    let flush = |runs: &mut Vec<Run>, run: &mut Run| {
        if !run.text.is_empty() {
            runs.push(Run { text: std::mem::take(&mut run.text), ..*run });
        }
    };
    while !rest.is_empty() {
        let toggled = if bold && rest.starts_with("**") {
            Some((2, 0))
        } else if underline && rest.starts_with("__") {
            Some((2, 2))
        } else if strike && rest.starts_with("~~") {
            Some((2, 3))
        } else if italic && rest.starts_with('*') {
            Some((1, 1))
        } else {
            None
        };
        match toggled {
            Some((len, which)) => {
                flush(&mut runs, &mut run);
                match which {
                    0 => run.bold = !run.bold,
                    1 => run.italic = !run.italic,
                    2 => run.underline = !run.underline,
                    _ => run.strike = !run.strike,
                }
                rest = &rest[len..];
            }
            None => {
                let ch = rest.chars().next().expect("not empty");
                run.text.push(ch);
                rest = &rest[ch.len_utf8()..];
            }
        }
    }
    flush(&mut runs, &mut run);
    runs
}

/// The message: plain text truncates with an ellipsis; marked-up parts
/// ([`markup`]) are rich text on one line.
fn message<'a, Message: 'a>(m: &str, color: Rgba) -> Element<'a, Message> {
    let t = theme::tokens();
    let s = &t.size;
    let runs = markup(m);
    if runs.iter().all(|r| !r.bold && !r.italic && !r.underline && !r.strike) {
        return ellipsis(m.to_string())
            .size(s.font_md)
            .line_height(Pixels(s.line_md))
            .font(font::SANS)
            .class(TextClass::Role(color))
            .into();
    }
    let spans: Vec<iced::widget::text::Span<'a, (), iced::Font>> = runs
        .into_iter()
        .map(|r| {
            let weight = if r.bold { iced::font::Weight::Semibold } else { iced::font::Weight::Normal };
            let mut f = font::sans(weight);
            if r.italic {
                f.style = iced::font::Style::Italic;
            }
            span(r.text).font(f).underline(r.underline).strikethrough(r.strike).color(theme::color(color))
        })
        .collect();
    rich_text(spans).size(s.font_md).line_height(Pixels(s.line_md)).wrapping(text::Wrapping::None).into()
}

impl<'a, Message: Clone + 'a> From<Toast<Message>> for Element<'a, Message> {
    fn from(t: Toast<Message>) -> Self {
        let action = t.action.as_ref().map(|(_, m)| m.clone());
        let close = t.on_close.clone();
        t.card(1.0, t.progress.map(Line::Still), action, close)
    }
}

// ---------------------------------------------------------------------------
// Toasts
// ---------------------------------------------------------------------------

/// When the toaster needs the clock next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wake {
    /// Nothing is timed: no toasts, or they wait on a hover or the app.
    Never,
    /// A toast fades in or out.
    Frames,
    /// The next toast runs out after this.
    After(Duration),
}

/// A toast's handle in [`Toasts`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ToastId(u64);

/// What the toaster reports; hand it to [`Toasts::update`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ToastEvent {
    /// Time passed (from [`Toasts::subscription`]).
    Tick(Instant),
    /// The pointer entered or left a toast (pauses its timer).
    Hover(ToastId, bool),
    /// The action button was pressed.
    Action(ToastId),
    /// The close button was pressed.
    Close(ToastId),
}

struct Live<Message> {
    id: ToastId,
    toast: Toast<Message>,
    born: Instant,
    /// Time shown so far, not counting hovers.
    shown: Duration,
    hovered: bool,
    leaving: Option<Instant>,
}

/// The app's toasts. Keep one in the app state, [`push`](Toasts::push) to
/// them, route [`ToastEvent`]s to [`update`](Toasts::update), show them with
/// [`toaster`] and subscribe to [`subscription`](Toasts::subscription).
pub struct Toasts<Message> {
    live: Vec<Live<Message>>,
    next: u64,
    limit: usize,
    now: Instant,
}

impl<Message> Default for Toasts<Message> {
    fn default() -> Self {
        Toasts { live: Vec::new(), next: 0, limit: 1, now: Instant::now() }
    }
}

impl<Message> std::fmt::Debug for Toasts<Message> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Toasts").field("live", &self.live.len()).field("limit", &self.limit).finish()
    }
}

impl<Message: Clone> Toasts<Message> {
    /// One toast at a time, as the card says.
    pub fn new() -> Self {
        Self::default()
    }

    /// Allow up to `n` toasts at once, stacked (the oldest leaves first).
    pub fn with_limit(mut self, n: usize) -> Self {
        self.limit = n.max(1);
        self
    }

    /// Show a toast; the oldest one beyond the limit leaves (its action is no
    /// longer available).
    pub fn push(&mut self, toast: Toast<Message>) -> ToastId {
        self.push_at(toast, Instant::now())
    }

    fn push_at(&mut self, toast: Toast<Message>, now: Instant) -> ToastId {
        self.advance(now);
        let staying = self.live.iter().filter(|l| l.leaving.is_none()).count();
        let excess = (staying + 1).saturating_sub(self.limit);
        for l in self.live.iter_mut().filter(|l| l.leaving.is_none()).take(excess) {
            l.leaving = Some(now);
        }
        let id = ToastId(self.next);
        self.next += 1;
        self.live.push(Live { id, toast, born: self.now, shown: Duration::ZERO, hovered: false, leaving: None });
        self.settle();
        id
    }

    /// Start a toast's exit (the app replaced or finished what it reported).
    pub fn dismiss(&mut self, id: ToastId) {
        self.advance(Instant::now());
        self.leave(id);
        self.settle();
    }

    fn leave(&mut self, id: ToastId) {
        let now = self.now;
        if let Some(l) = self.live.iter_mut().find(|l| l.id == id && l.leaving.is_none()) {
            l.leaving = Some(now);
        }
    }

    /// No toast is showing.
    pub fn is_empty(&self) -> bool {
        self.live.is_empty()
    }

    /// The toasts that are showing (not leaving), oldest first.
    pub fn ids(&self) -> impl Iterator<Item = ToastId> + '_ {
        self.live.iter().filter(|l| l.leaving.is_none()).map(|l| l.id)
    }

    /// Handle a toaster event. Returns the action's message when its button
    /// was pressed — run it as if it came from the app.
    pub fn update(&mut self, event: ToastEvent) -> Option<Message> {
        self.update_at(event, Instant::now())
    }

    /// [`Toasts::update`] at a known time (a `Tick` carries its own).
    fn update_at(&mut self, event: ToastEvent, now: Instant) -> Option<Message> {
        let now = match event {
            ToastEvent::Tick(at) => at,
            _ => now,
        };
        // the clock first: time shown counts up to this event, at the state
        // before it (a hover pauses from now on, not from the last tick)
        self.advance(now);
        let out = match event {
            ToastEvent::Tick(_) => None,
            ToastEvent::Hover(id, on) => {
                if let Some(l) = self.live.iter_mut().find(|l| l.id == id) {
                    l.hovered = on;
                }
                None
            }
            ToastEvent::Action(id) => {
                let m = self
                    .live
                    .iter()
                    .find(|l| l.id == id && l.leaving.is_none())
                    .and_then(|l| l.toast.action.as_ref())
                    .map(|(_, m)| m.clone());
                if m.is_some() {
                    self.leave(id);
                }
                m
            }
            ToastEvent::Close(id) => {
                self.leave(id);
                None
            }
        };
        self.settle();
        out
    }

    /// Count the time shown up to `now` for every toast that is waiting.
    fn advance(&mut self, now: Instant) {
        let dt = now.saturating_duration_since(self.now);
        self.now = self.now.max(now);
        for l in &mut self.live {
            if l.leaving.is_none() && !l.hovered {
                l.shown += dt;
            }
        }
    }

    /// Start the exit of the toasts whose time is up, and drop the ones whose
    /// exit is over.
    fn settle(&mut self) {
        let now = self.now;
        for l in &mut self.live {
            if l.leaving.is_none() && !l.toast.busy && l.shown >= l.toast.duration() {
                l.leaving = Some(now);
            }
        }
        let leave = theme::tokens().motion.fast();
        self.live.retain(|l| l.leaving.is_none_or(|at| now.saturating_duration_since(at) < leave));
    }

    /// When the toaster needs the clock next.
    fn wake(&self) -> Wake {
        if self.live.is_empty() {
            return Wake::Never;
        }
        let m = theme::tokens().motion;
        let moving = self.live.iter().any(|l| match l.leaving {
            Some(at) => self.now.saturating_duration_since(at) < m.fast(),
            None => self.now.saturating_duration_since(l.born) < m.base(),
        });
        if moving {
            return Wake::Frames;
        }
        // the first waiting toast to run out; hovered and busy ones don't
        self.live
            .iter()
            .filter(|l| l.leaving.is_none() && !l.hovered && !l.toast.busy)
            .map(|l| l.toast.duration().saturating_sub(l.shown).max(MIN_WAIT))
            .min()
            .map_or(Wake::Never, Wake::After)
    }

    /// The clock the toaster needs: the window's frames while a toast fades in
    /// or out (`durBase`, `durFast`; none under Reduce motion), one tick when
    /// the next toast runs out, nothing while they wait on a hover or the app.
    /// The timer line runs by itself in between.
    pub fn subscription(&self) -> Subscription<ToastEvent> {
        match self.wake() {
            Wake::Never => Subscription::none(),
            Wake::Frames => motion::frames(true).map(ToastEvent::Tick),
            Wake::After(wait) => iced::time::every(wait).map(ToastEvent::Tick),
        }
    }

    /// The timer line of toast `l`: running on the clock while it waits,
    /// still while hovered or leaving; none while busy.
    fn line(&self, l: &Live<Message>) -> Option<Line> {
        if l.toast.busy {
            return None;
        }
        let d = l.toast.duration();
        let left = 1.0 - l.shown.as_secs_f32() / d.as_secs_f32().max(f32::EPSILON);
        if l.hovered || l.leaving.is_some() {
            return Some(Line::Still(left.clamp(0.0, 1.0)));
        }
        let start = self.now.checked_sub(l.shown).unwrap_or(self.now);
        Some(Line::Running { start, end: start + d })
    }

    /// The toasts alone, stacked (use [`toaster`] to put them over a view).
    pub fn view<'a>(&'a self, on_event: impl Fn(ToastEvent) -> Message + 'a) -> Element<'a, Message> {
        let t = theme::tokens();
        let m = &t.motion;
        let offset = m.slide_offset;
        let ratio = |since: Instant, d: Duration| {
            if d.is_zero() { 1.0 } else { self.now.saturating_duration_since(since).as_secs_f32() / d.as_secs_f32() }
        };
        let mut col = column![].spacing(t.size.space_s).align_x(Alignment::Center);
        for l in &self.live {
            let (alpha, dy) = match l.leaving {
                Some(at) => {
                    let q = m.ease_fast.apply(ratio(at, m.fast()));
                    (1.0 - q, offset * q)
                }
                None => {
                    let p = m.ease_base.apply(ratio(l.born, m.base()));
                    (p, offset * (1.0 - p))
                }
            };
            let line = self.line(l);
            let action = l.toast.action.as_ref().map(|_| on_event(ToastEvent::Action(l.id)));
            let close = Some(on_event(ToastEvent::Close(l.id)));
            let card = l.toast.card(alpha, line, action, close);
            let slot = container(card).padding(Padding { top: dy, bottom: offset - dy, left: 0.0, right: 0.0 });
            col = col.push(
                mouse_area(slot)
                    .on_enter(on_event(ToastEvent::Hover(l.id, true)))
                    .on_exit(on_event(ToastEvent::Hover(l.id, false))),
            );
        }
        col.into()
    }
}

/// `content` with `toasts` over it, centred at the bottom, `window-gap` above
/// the edge.
pub fn toaster<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
    toasts: &'a Toasts<Message>,
    on_event: impl Fn(ToastEvent) -> Message + 'a,
) -> Element<'a, Message> {
    let t = theme::tokens();
    if toasts.is_empty() {
        return content.into();
    }
    let bottom = (t.size.window_gap - t.motion.slide_offset).max(0.0);
    let layer = container(toasts.view(on_event))
        .width(Length::Fill)
        .height(Length::Fill)
        .align_bottom(Length::Fill)
        .center_x(Length::Fill)
        .padding(Padding { bottom, ..Padding::ZERO });
    stack![content.into(), layer].into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Clone, PartialEq)]
    enum M {
        Undo,
    }

    fn at(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    /// Toasts whose clock starts at `t0`.
    fn toasts(t0: Instant) -> Toasts<M> {
        let mut ts = Toasts::<M>::new();
        ts.now = t0;
        ts
    }

    #[test]
    fn one_at_a_time_and_the_new_one_replaces() {
        let t0 = Instant::now();
        let mut ts = toasts(t0);
        let a = ts.push_at(toast("Copied"), t0);
        let b = ts.push_at(toast("Copied again"), t0);
        assert_eq!(ts.ids().collect::<Vec<_>>(), vec![b]);
        assert_ne!(a, b);
    }

    #[test]
    fn a_toast_times_out_and_hover_pauses_it() {
        let t0 = Instant::now();
        let mut ts = toasts(t0);
        let id = ts.push_at(toast("Copied"), t0);
        ts.update_at(ToastEvent::Hover(id, true), t0);
        ts.update_at(ToastEvent::Tick(t0 + at(10_000)), t0);
        assert_eq!(ts.ids().count(), 1, "paused while hovered");
        ts.update_at(ToastEvent::Hover(id, false), t0 + at(10_000));
        ts.update_at(ToastEvent::Tick(t0 + at(12_000)), t0);
        assert_eq!(ts.ids().count(), 1, "2 of 5 seconds shown");
        ts.update_at(ToastEvent::Tick(t0 + at(15_000)), t0);
        assert_eq!(ts.ids().count(), 0, "gone after 5 seconds shown");
        ts.update_at(ToastEvent::Tick(t0 + at(20_000)), t0);
        assert!(ts.is_empty(), "and removed after its exit");
    }

    #[test]
    fn a_hover_pauses_from_the_moment_it_starts() {
        // no ticks in between: the pause must not lose or add time
        let t0 = Instant::now();
        let mut ts = toasts(t0);
        let id = ts.push_at(toast("Copied"), t0);
        ts.update_at(ToastEvent::Hover(id, true), t0 + at(3_000));
        ts.update_at(ToastEvent::Hover(id, false), t0 + at(60_000));
        assert_eq!(ts.wake(), Wake::After(at(2_000)), "3 of 5 seconds were shown");
    }

    #[test]
    fn an_action_waits_eight_seconds_and_hands_its_message_back() {
        let t0 = Instant::now();
        let mut ts = toasts(t0);
        let id = ts.push_at(toast("Moved **a.pdf** to Trash").action("Undo", M::Undo), t0);
        ts.update_at(ToastEvent::Tick(t0 + at(6_000)), t0);
        assert_eq!(ts.ids().count(), 1);
        assert_eq!(ts.update_at(ToastEvent::Action(id), t0 + at(6_000)), Some(M::Undo));
        assert_eq!(ts.ids().count(), 0, "the action closes it");
        assert_eq!(ts.update_at(ToastEvent::Action(id), t0 + at(6_000)), None, "and runs once");
    }

    #[test]
    fn a_waiting_toast_wakes_once_when_it_runs_out_not_every_frame() {
        let motion = theme::tokens().motion;
        let t0 = Instant::now();
        let mut ts = toasts(t0);
        let id = ts.push_at(toast("Moved **a.pdf** to Trash").action("Undo", M::Undo), t0);
        if !motion.base().is_zero() {
            assert_eq!(ts.wake(), Wake::Frames, "frames only while it fades in");
        }
        let settled = t0 + motion.base();
        ts.update_at(ToastEvent::Tick(settled), settled);
        assert_eq!(ts.wake(), Wake::After(TIMEOUT_WITH_ACTION - motion.base()), "then one tick, at its end");
        // the line runs on the clock in between: from when it was shown to when it ends
        let line = ts.line(&ts.live[0]);
        assert_eq!(line, Some(Line::Running { start: t0, end: t0 + TIMEOUT_WITH_ACTION }));
        // hovered: no clock at all, the line stands still
        ts.update_at(ToastEvent::Hover(id, true), t0 + at(4_000));
        assert_eq!(ts.wake(), Wake::Never);
        assert_eq!(ts.line(&ts.live[0]), Some(Line::Still(0.5)));
        // it runs out: frames for the fade, then nothing
        ts.update_at(ToastEvent::Hover(id, false), t0 + at(4_000));
        ts.update_at(ToastEvent::Tick(t0 + at(8_000)), t0);
        assert!(ts.ids().next().is_none(), "out of time");
        ts.update_at(ToastEvent::Tick(t0 + at(8_000) + motion.fast()), t0);
        assert_eq!(ts.wake(), Wake::Never);
        assert!(ts.is_empty());
    }

    #[test]
    fn every_timed_toast_shows_its_line_and_a_close_button() {
        // `Toast.qml`: the line runs under every toast, the close button is
        // always there; a busy toast waits, so it has no line
        let t0 = Instant::now();
        let mut ts = toasts(t0);
        ts.push_at(toast("Copied"), t0);
        assert_eq!(ts.line(&ts.live[0]), Some(Line::Running { start: t0, end: t0 + TIMEOUT }));
        assert!(toast::<M>("Copied").shows_close_button());
        assert!(!toast::<M>("Copied").close_button(false).shows_close_button());
        let mut busy = toasts(t0);
        busy.push_at(toast("Moving 3 files…").busy(), t0);
        assert_eq!(busy.line(&busy.live[0]), None);
    }

    #[test]
    fn busy_toasts_wait() {
        let t0 = Instant::now();
        let mut ts = toasts(t0);
        ts.push_at(toast("Moving 3 files…").busy(), t0);
        ts.update_at(ToastEvent::Tick(t0 + at(60_000)), t0);
        assert_eq!(ts.ids().count(), 1);
        // settled and busy: nothing to time, so no clock runs
        assert!(ts.subscription().units() == 0, "a waiting busy toast asks for no ticks");
        assert!(Toasts::<M>::new().subscription().units() == 0, "no toasts, no ticks");
        let mut ts = toasts(t0);
        ts.push_at(toast("Copied"), t0);
        ts.update_at(ToastEvent::Tick(t0 + at(1_000)), t0);
        assert!(ts.subscription().units() > 0, "a timed toast keeps its clock");
    }
}

#[cfg(test)]
mod markup_tests {
    use super::*;

    fn r(text: &str, bold: bool, italic: bool, underline: bool, strike: bool) -> Run {
        Run { text: text.into(), bold, italic, underline, strike }
    }

    #[test]
    fn the_markup_is_bold_italic_underline_and_strike_with_pairs_only() {
        assert_eq!(
            markup("Moved **report.pdf** to Trash"),
            [
                r("Moved ", false, false, false, false),
                r("report.pdf", true, false, false, false),
                r(" to Trash", false, false, false, false)
            ]
        );
        assert_eq!(
            markup("*3* windows __kept__ ~~gone~~"),
            [
                r("3", false, true, false, false),
                r(" windows ", false, false, false, false),
                r("kept", false, false, true, false),
                r(" ", false, false, false, false),
                r("gone", false, false, false, true),
            ]
        );
        // unpaired markers are words
        assert_eq!(markup("3 * 4 = my__file"), [r("3 * 4 = my__file", false, false, false, false)]);
        assert_eq!(markup("**loud"), [r("**loud", false, false, false, false)]);
        assert!(markup("").is_empty());
    }
}
