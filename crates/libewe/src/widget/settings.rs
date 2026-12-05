//! Settings page (`design/system/components/SettingsPage`): related options
//! with their current values and controls, applied as soon as they change —
//! and the **revert countdown** for the few changes that can lock people out.
//!
//! ```ignore
//! use ewe::widget::{settings_page, settings_group, list_row, switch, RevertCountdown};
//! settings_page("Displays")
//!     .description("Arrange monitors and choose how they look.")
//!     .action(button("Identify").icon("scan").on_press(Msg::Identify))     // at most one
//!     .alert(inline_alert(Tone::Info, "Changes are kept for 15 seconds"))  // only when needed
//!     .group(settings_group("DP-1 · Dell U2723QE", [
//!         list_row("Variable refresh rate").description("Smoother games and video")
//!             .tile("gauge").trailing(switch(self.vrr).on_toggle(Msg::Vrr)).into(),
//!     ]))
//!     .advanced([list_row("Color profile").trailing_value("sRGB").into()])
//!     .advanced_open(self.advanced)
//!     .on_toggle(Msg::Advanced)
//!
//! // a risky change: apply it, then ask
//! self.revert = Some(RevertCountdown::start(now));
//! modal(view, self.revert.as_ref().map(|r| r.dialog(now, Msg::Keep, Msg::Revert).icon("monitor")))
//! // subscription: self.revert.as_ref().map(RevertCountdown::subscription) → Msg::Tick(now);
//! // Msg::Tick(now) if r.is_over(now) => put the old settings back
//! ```
//!
//! **Anatomy:** the page title (22px) with a one-line description and at most
//! one page action; an Inline alert only when something needs attention;
//! groups — an overline Section header over a list well of List rows (a 32px
//! icon tile, the name and the effect, the control on the right: a Switch, a
//! value with a chevron, a small Segmented control, a Slider with its value);
//! and Advanced options in an Accordion at the end. There is no Save button.
//!
//! **Revert countdown:** "Keep these settings? Reverting in 15 s." with Revert
//! (secondary) and Keep settings (primary). Doing nothing — Esc, the timer —
//! brings the previous settings back. One tick a second while it runs (the
//! number changes every second); nothing after.

use iced::widget::{Column, column, container};
use iced::{Length, Padding, Subscription};

use crate::Element;
use crate::motion::{Duration, Instant};
use crate::theme;
use crate::widget::accordion::{accordion, accordion_item};
use crate::widget::dialog::{Dialog, dialog};
use crate::widget::list::{list, section_header};
use crate::widget::shell::{header_bar, page};

/// One group of rows under an overline header. Build with [`settings_group`].
pub struct SettingsGroup<'a, Message> {
    title: String,
    rows: Vec<Element<'a, Message>>,
}

/// A group: the header (a noun, "Night light") and its rows.
pub fn settings_group<'a, Message>(
    title: impl Into<String>,
    rows: impl IntoIterator<Item = Element<'a, Message>>,
) -> SettingsGroup<'a, Message> {
    SettingsGroup { title: title.into(), rows: rows.into_iter().collect() }
}

/// A settings page. Build with [`settings_page`].
pub struct SettingsPage<'a, Message> {
    title: String,
    description: Option<String>,
    action: Option<Element<'a, Message>>,
    alert: Option<Element<'a, Message>>,
    groups: Vec<SettingsGroup<'a, Message>>,
    advanced: Vec<Element<'a, Message>>,
    advanced_open: bool,
    on_toggle: Option<Box<dyn Fn(bool) -> Message + 'a>>,
    embedded: bool,
    max_width: f32,
}

/// A settings page titled `title` (a noun: "Displays").
pub fn settings_page<'a, Message>(title: impl Into<String>) -> SettingsPage<'a, Message> {
    SettingsPage {
        title: title.into(),
        description: None,
        action: None,
        alert: None,
        groups: Vec::new(),
        advanced: Vec::new(),
        advanced_open: false,
        on_toggle: None,
        embedded: false,
        // the settings measure
        max_width: 720.0,
    }
}

impl<'a, Message: Clone + 'a> SettingsPage<'a, Message> {
    /// One line under the title: what the page is for.
    pub fn description(mut self, d: impl Into<String>) -> Self {
        self.description = Some(d.into());
        self
    }
    /// The one page action ("Identify"); a second call replaces the first.
    pub fn action(mut self, e: impl Into<Element<'a, Message>>) -> Self {
        self.action = Some(e.into());
        self
    }
    /// An Inline alert under the title, only when something needs attention.
    pub fn alert(mut self, e: impl Into<Element<'a, Message>>) -> Self {
        self.alert = Some(e.into());
        self
    }
    pub fn alert_maybe(mut self, e: Option<impl Into<Element<'a, Message>>>) -> Self {
        self.alert = e.map(Into::into);
        self
    }
    /// A group of rows.
    pub fn group(mut self, g: SettingsGroup<'a, Message>) -> Self {
        self.groups.push(g);
        self
    }
    /// Rows for the Advanced accordion at the end.
    pub fn advanced(mut self, rows: impl IntoIterator<Item = Element<'a, Message>>) -> Self {
        self.advanced = rows.into_iter().collect();
        self
    }
    /// Whether Advanced is open (the app keeps it, per page).
    pub fn advanced_open(mut self, open: bool) -> Self {
        self.advanced_open = open;
        self
    }
    /// Advanced opened or closed: the state asked for.
    pub fn on_toggle(mut self, f: impl Fn(bool) -> Message + 'a) -> Self {
        self.on_toggle = Some(Box::new(f));
        self
    }
    /// Draw it inside another page (a preview): no scrolling, no fill.
    pub fn embedded(mut self, embedded: bool) -> Self {
        self.embedded = embedded;
        self
    }
    /// The measure (default 720px).
    pub fn max_width(mut self, w: f32) -> Self {
        self.max_width = w;
        self
    }
}

impl<'a, Message: Clone + 'a> From<SettingsPage<'a, Message>> for Element<'a, Message> {
    fn from(p: SettingsPage<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let mut blocks: Vec<Element<'a, Message>> = Vec::new();
        if let Some(a) = p.alert {
            blocks.push(a);
        }
        for g in p.groups {
            blocks.push(section_header(g.title).overline().into());
            blocks.push(list(g.rows));
        }
        if !p.advanced.is_empty() {
            let rows = Column::with_children(p.advanced).spacing(s.space_xxs).width(Length::Fill);
            let acc = accordion([accordion_item(crate::tr!("libewe-advanced"), rows)
                .icon("sliders-horizontal")
                .open(p.advanced_open)]);
            let acc = match p.on_toggle {
                Some(f) => acc.on_toggle(move |_, open| f(open)),
                None => acc,
            };
            // a little air before it: it closes the page
            blocks.push(container(acc).padding(Padding { top: s.space_s, ..Padding::ZERO }).into());
        }

        if p.embedded {
            let mut head = header_bar(p.title).page();
            if let Some(d) = p.description {
                head = head.subtitle(d);
            }
            if let Some(a) = p.action {
                head = head.action(a);
            }
            let mut col = column![head].spacing(s.space_s).max_width(p.max_width).width(Length::Fill);
            for b in blocks {
                col = col.push(b);
            }
            return col.into();
        }
        let mut pg = page().title(p.title).max_width(p.max_width);
        if let Some(d) = p.description {
            pg = pg.description(d);
        }
        if let Some(a) = p.action {
            pg = pg.action(a);
        }
        for b in blocks {
            pg = pg.push(b);
        }
        pg.into()
    }
}

// ---------------------------------------------------------------------------
// A value with a chevron
// ---------------------------------------------------------------------------

/// A row's current value with a chevron that opens the choices — the
/// Settings page's "value with a chevron". Build with [`value_menu`].
pub struct ValueMenu<'a, T, Message> {
    options: Vec<(T, String)>,
    selected: T,
    on_change: Option<Box<dyn Fn(T) -> Message + 'a>>,
}

/// The value of `selected` among `options` (each a value and its label).
pub fn value_menu<'a, T, Message, L: Into<String>>(
    options: impl IntoIterator<Item = (T, L)>,
    selected: T,
) -> ValueMenu<'a, T, Message> {
    ValueMenu { options: options.into_iter().map(|(v, l)| (v, l.into())).collect(), selected, on_change: None }
}

impl<'a, T: Clone + PartialEq + 'a, Message: Clone + 'a> ValueMenu<'a, T, Message> {
    /// The value picked. Without it the value only shows.
    pub fn on_change(mut self, f: impl Fn(T) -> Message + 'a) -> Self {
        self.on_change = Some(Box::new(f));
        self
    }
}

impl<'a, T: Clone + PartialEq + 'a, Message: Clone + 'a> From<ValueMenu<'a, T, Message>> for Element<'a, Message> {
    fn from(v: ValueMenu<'a, T, Message>) -> Self {
        use crate::widget::button::button;
        use crate::widget::menu::{menu, menu_button, menu_item};
        use crate::widget::size::ControlSize;
        let label = v.options.iter().find(|(o, _)| *o == v.selected).map(|(_, l)| l.clone()).unwrap_or_default();
        let Some(f) = v.on_change else {
            return button::<Message>(label).ghost().size(ControlSize::Sm).trailing_icon("chevron-down").into();
        };
        let trigger = button::<()>(label).ghost().size(ControlSize::Sm).trailing_icon("chevron-down");
        let mut m = menu();
        for (o, l) in v.options {
            let checked = o == v.selected;
            m = m.item(menu_item(l).checked(checked).on_press(f(o)));
        }
        menu_button(trigger, m).into()
    }
}

// ---------------------------------------------------------------------------
// Revert countdown
// ---------------------------------------------------------------------------

/// A risky change waiting to be kept (display resolution, scale): it reverts
/// on its own unless confirmed in time. Keep it in app state while it runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RevertCountdown {
    started: Instant,
    length: Duration,
}

impl RevertCountdown {
    /// The card's 15 seconds.
    pub const LENGTH: Duration = Duration::from_secs(15);

    /// Start counting at `now`, for [`RevertCountdown::LENGTH`].
    pub fn start(now: Instant) -> RevertCountdown {
        RevertCountdown { started: now, length: Self::LENGTH }
    }

    /// Start counting at `now` for `length`.
    pub fn with_length(now: Instant, length: Duration) -> RevertCountdown {
        RevertCountdown { started: now, length }
    }

    /// Time left at `now` (zero once over).
    pub fn remaining(&self, now: Instant) -> Duration {
        self.length.saturating_sub(now.saturating_duration_since(self.started))
    }

    /// Whole seconds left, rounded up — what the dialog says ("15", … "1").
    pub fn seconds_left(&self, now: Instant) -> u64 {
        let r = self.remaining(now);
        r.as_secs() + u64::from(r.subsec_nanos() > 0)
    }

    /// Whether time is up: put the previous settings back.
    pub fn is_over(&self, now: Instant) -> bool {
        self.remaining(now).is_zero()
    }

    /// A tick each second while it runs (the number on screen changes); map
    /// it to the app's message and check [`RevertCountdown::is_over`].
    pub fn subscription(&self) -> Subscription<Instant> {
        iced::time::every(Duration::from_secs(1))
    }

    /// The question, at `now`: "Keep these settings?" — "Reverting in 12 s."
    /// with Revert and Keep settings. Esc reverts; a click outside does nothing.
    /// Show it with [`crate::widget::modal`]; add `.icon(..)` for the setting.
    pub fn dialog<'a, Message: Clone + 'a>(
        &self,
        now: Instant,
        on_keep: Message,
        on_revert: Message,
    ) -> Dialog<'a, Message> {
        dialog(crate::tr!("libewe-revert-title"))
            .description(crate::tr!("libewe-revert-countdown", seconds = self.seconds_left(now) as i64))
            .secondary_action(crate::tr!("libewe-revert"), on_revert.clone())
            .primary_action(crate::tr!("libewe-revert-keep"), on_keep)
            .on_close(on_revert)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_countdown_reads_whole_seconds_and_ends_on_time() {
        let t0 = Instant::now();
        let r = RevertCountdown::start(t0);
        assert_eq!(r.seconds_left(t0), 15);
        assert_eq!(r.seconds_left(t0 + Duration::from_millis(200)), 15);
        assert_eq!(r.seconds_left(t0 + Duration::from_millis(14_200)), 1);
        assert!(!r.is_over(t0 + Duration::from_millis(14_999)));
        assert!(r.is_over(t0 + Duration::from_secs(15)));
        assert_eq!(r.seconds_left(t0 + Duration::from_secs(40)), 0);
        let short = RevertCountdown::with_length(t0, Duration::from_secs(5));
        assert_eq!(short.seconds_left(t0), 5);
    }
}
