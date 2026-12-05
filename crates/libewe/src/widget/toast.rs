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
//! // subscription: timers and motion
//! self.toasts.subscription().map(Msg::Toast)
//! ```
//!
//! A toast is `surface-overlay`, 1px `border-subtle`, `rounded`, `shadow-float`,
//! at least 40px (`control-xl`) tall, at most `panel-lg` wide, 12px padding on
//! the left and 4px elsewhere: an optional 16px icon (`text-secondary`, or the
//! status colour), the message (13px, one line; `**name**` is weight 600), one
//! action (13px weight 600 `accent-text`, 32px tall), a divider and a small
//! close button, and a 2px `accent` timer line that shrinks while it waits.
//!
//! [`Toasts`] keeps them: one at a time by default (a new one replaces the
//! current one), 5 seconds or 8 with an action, the timer paused while the
//! pointer is over the toast. They rise `slideOffset` and fade in over `durBase`
//! and fade out over `durFast` (Reduce motion: no motion). The action runs from
//! its button only — [`Toasts::update`] hands its message back to the app.

use std::time::{Duration, Instant};

use iced::widget::{button as iced_button, column, container, mouse_area, rich_text, row, space, span, stack, text};
use iced::{Alignment, Length, Padding, Pixels, Shadow, Subscription};

use crate::focus::{Ring, focusable};
use crate::icon::icon;
use crate::theme::{self, Button as BtnClass, Container, Rgba, Text as TextClass, Theme, Tone};
use crate::widget::ellipsis::ellipsis;
use crate::icon::IconSize;
use crate::widget::spinner::{SpinnerTone, spinner};
use crate::{Element, font};

/// How long a toast stays: 5 seconds (`Toast` card).
pub const TIMEOUT: Duration = Duration::from_secs(5);
/// How long a toast with an action stays: 8 seconds.
pub const TIMEOUT_WITH_ACTION: Duration = Duration::from_secs(8);
/// The tick while something moves (about one frame at 60 Hz) — a refresh
/// rate, not a design duration.
const FRAME: Duration = Duration::from_millis(16);
/// The tick while nothing moves (a busy toast waiting to be replaced).
const IDLE: Duration = Duration::from_millis(250);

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
    /// Show the divider and close button (default: with an action, not busy).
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
        self.close_button.unwrap_or(self.action.is_some() && !self.busy)
    }

    /// The card, faded to `alpha`, with the timer at `progress`.
    fn card<'a>(
        &self,
        alpha: f32,
        progress: Option<f32>,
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

        let mut r = row![space().width(0).height(s.control_xl - 2.0 * s.space_xs)]
            .spacing(s.space_s)
            .align_y(Alignment::Center);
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
        if let Some(m) = on_close.filter(|_| self.shows_close_button()) {
            r = r.push(
                container(space().width(sh.border_1).height(s.icon_md))
                    .class(Container::custom(move |theme: &Theme| {
                        let b = theme.colors().border_subtle;
                        container::Style { background: Some(theme::bg(b.with_alpha(b.a * alpha))), ..Default::default() }
                    })),
            );
            let x = iced_button(container(icon("x").px(s.icon_sm)).center(Length::Fill))
                .padding(0)
                .width(s.control_sm)
                .height(s.control_sm)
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

        let Some(p) = progress.filter(|p| *p > 0.0) else {
            return card.into();
        };
        // the 2px timer line sits on the bottom edge inside the border; it
        // starts where the inner corner's curve reaches its height
        let inner = (sh.rounded - sh.border_1).max(0.0);
        let h = sh.border_2;
        let inset = sh.border_1 + inner - (inner * inner - (inner - h).max(0.0).powi(2)).max(0.0).sqrt();
        let part = (p * 1000.0).round().clamp(1.0, 1000.0) as u16;
        let line = row![
            container(space().height(h)).width(Length::FillPortion(part)).class(Container::custom(move |theme: &Theme| {
                let a = theme.colors().accent;
                container::Style { background: Some(theme::bg(a.with_alpha(a.a * alpha))), ..Default::default() }
            })),
            space().width(Length::FillPortion(1000 - part + u16::from(part == 1000))),
        ];
        let timer = container(column![space().height(Length::Fill), line])
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(Padding { top: 0.0, right: inset, bottom: sh.border_1, left: inset });
        stack![card, timer].into()
    }
}

/// The message: plain text truncates with an ellipsis; `**bold**` parts are
/// weight 600 (rich text, one line).
fn message<'a, Message: 'a>(m: &str, color: Rgba) -> Element<'a, Message> {
    let t = theme::tokens();
    let s = &t.size;
    if !m.contains("**") {
        return ellipsis(m.to_string())
            .size(s.font_md)
            .line_height(Pixels(s.line_md))
            .font(font::SANS)
            .class(TextClass::Role(color))
            .into();
    }
    let spans: Vec<iced::widget::text::Span<'a, (), iced::Font>> = m
        .split("**")
        .enumerate()
        .filter(|(_, part)| !part.is_empty())
        .map(|(i, part)| {
            let weight = if i % 2 == 1 { iced::font::Weight::Semibold } else { iced::font::Weight::Normal };
            span(part.to_string()).font(font::sans(weight)).color(theme::color(color))
        })
        .collect();
    rich_text(spans)
        .size(s.font_md)
        .line_height(Pixels(s.line_md))
        .wrapping(text::Wrapping::None)
        .into()
}

impl<'a, Message: Clone + 'a> From<Toast<Message>> for Element<'a, Message> {
    fn from(t: Toast<Message>) -> Self {
        let action = t.action.as_ref().map(|(_, m)| m.clone());
        let close = t.on_close.clone();
        t.card(1.0, t.progress, action, close)
    }
}

// ---------------------------------------------------------------------------
// Toasts
// ---------------------------------------------------------------------------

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
        self.now = self.now.max(now);
        let staying = self.live.iter().filter(|l| l.leaving.is_none()).count();
        let excess = (staying + 1).saturating_sub(self.limit);
        for l in self.live.iter_mut().filter(|l| l.leaving.is_none()).take(excess) {
            l.leaving = Some(now);
        }
        let id = ToastId(self.next);
        self.next += 1;
        self.live.push(Live { id, toast, born: now, shown: Duration::ZERO, hovered: false, leaving: None });
        id
    }

    /// Start a toast's exit (the app replaced or finished what it reported).
    pub fn dismiss(&mut self, id: ToastId) {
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
        match event {
            ToastEvent::Tick(now) => {
                let dt = now.saturating_duration_since(self.now);
                self.now = self.now.max(now);
                let leave = theme::tokens().motion.fast();
                for l in &mut self.live {
                    if l.leaving.is_none() && !l.hovered {
                        l.shown += dt;
                        if !l.toast.busy && l.shown >= l.toast.duration() {
                            l.leaving = Some(self.now);
                        }
                    }
                }
                let now = self.now;
                self.live.retain(|l| l.leaving.is_none_or(|at| now.saturating_duration_since(at) < leave));
                None
            }
            ToastEvent::Hover(id, on) => {
                if let Some(l) = self.live.iter_mut().find(|l| l.id == id) {
                    l.hovered = on;
                }
                None
            }
            ToastEvent::Action(id) => {
                let m = self.live.iter().find(|l| l.id == id && l.leaving.is_none())?.toast.action.as_ref()?.1.clone();
                self.dismiss(id);
                Some(m)
            }
            ToastEvent::Close(id) => {
                self.dismiss(id);
                None
            }
        }
    }

    /// Ticks while toasts are showing: every frame while one moves or its timer
    /// line runs, slower otherwise, none when there are none.
    pub fn subscription(&self) -> Subscription<ToastEvent> {
        if self.live.is_empty() {
            return Subscription::none();
        }
        let base = theme::tokens().motion.base();
        let entering = |l: &Live<Message>| self.now.saturating_duration_since(l.born) < base;
        let moving = self.live.iter().any(|l| {
            l.leaving.is_some() || entering(l) || (l.toast.action.is_some() && !l.toast.busy && !l.hovered)
        });
        // a settled busy toast waits for the app, not for a clock: no ticks at all
        let waiting = self.live.iter().any(|l| !l.toast.busy || l.leaving.is_some() || entering(l));
        if !moving && !waiting {
            return Subscription::none();
        }
        iced::time::every(if moving { FRAME } else { IDLE }).map(ToastEvent::Tick)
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
            let progress = (l.toast.action.is_some() && !l.toast.busy).then(|| {
                let d = l.toast.duration().as_secs_f32().max(f32::EPSILON);
                (1.0 - l.shown.as_secs_f32() / d).clamp(0.0, 1.0)
            });
            let action = l.toast.action.as_ref().map(|_| on_event(ToastEvent::Action(l.id)));
            let close = Some(on_event(ToastEvent::Close(l.id)));
            let card = l.toast.card(alpha, progress, action, close);
            let slot = container(card).padding(Padding { top: dy, bottom: offset - dy, left: 0.0, right: 0.0 });
            col = col.push(
                mouse_area(slot).on_enter(on_event(ToastEvent::Hover(l.id, true))).on_exit(on_event(ToastEvent::Hover(l.id, false))),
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

    #[test]
    fn one_at_a_time_and_the_new_one_replaces() {
        let t0 = Instant::now();
        let mut ts = Toasts::<M>::new();
        let a = ts.push_at(toast("Copied"), t0);
        let b = ts.push_at(toast("Copied again"), t0);
        assert_eq!(ts.ids().collect::<Vec<_>>(), vec![b]);
        assert_ne!(a, b);
    }

    #[test]
    fn a_toast_times_out_and_hover_pauses_it() {
        let t0 = Instant::now();
        let mut ts = Toasts::<M>::new();
        ts.now = t0;
        let id = ts.push_at(toast("Copied"), t0);
        ts.update(ToastEvent::Hover(id, true));
        ts.update(ToastEvent::Tick(t0 + Duration::from_secs(10)));
        assert_eq!(ts.ids().count(), 1, "paused while hovered");
        ts.update(ToastEvent::Hover(id, false));
        ts.update(ToastEvent::Tick(t0 + Duration::from_secs(12)));
        assert_eq!(ts.ids().count(), 1, "2 of 5 seconds shown");
        ts.update(ToastEvent::Tick(t0 + Duration::from_secs(16)));
        assert_eq!(ts.ids().count(), 0, "gone after 5 seconds shown");
        ts.update(ToastEvent::Tick(t0 + Duration::from_secs(20)));
        assert!(ts.is_empty(), "and removed after its exit");
    }

    #[test]
    fn an_action_waits_eight_seconds_and_hands_its_message_back() {
        let t0 = Instant::now();
        let mut ts = Toasts::<M>::new();
        ts.now = t0;
        let id = ts.push_at(toast("Moved **a.pdf** to Trash").action("Undo", M::Undo), t0);
        ts.update(ToastEvent::Tick(t0 + Duration::from_secs(6)));
        assert_eq!(ts.ids().count(), 1);
        assert_eq!(ts.update(ToastEvent::Action(id)), Some(M::Undo));
        assert_eq!(ts.ids().count(), 0, "the action closes it");
        assert_eq!(ts.update(ToastEvent::Action(id)), None, "and runs once");
    }

    #[test]
    fn busy_toasts_wait() {
        let t0 = Instant::now();
        let mut ts = Toasts::<M>::new();
        ts.now = t0;
        ts.push_at(toast("Moving 3 files…").busy(), t0);
        ts.update(ToastEvent::Tick(t0 + Duration::from_secs(60)));
        assert_eq!(ts.ids().count(), 1);
        // settled and busy: nothing to time, so no clock runs
        assert!(ts.subscription().units() == 0, "a waiting busy toast asks for no ticks");
        assert!(Toasts::<M>::new().subscription().units() == 0, "no toasts, no ticks");
        let mut ts = Toasts::<M>::new();
        ts.now = t0;
        ts.push_at(toast("Copied"), t0);
        ts.update(ToastEvent::Tick(t0 + Duration::from_secs(1)));
        assert!(ts.subscription().units() > 0, "a timed toast keeps its clock");
    }
}
