//! Status pages: what a whole pane shows when it has no content to show yet
//! — loading, empty, an error with a way to try again, offline. Built on the
//! Empty state card (a 48px `surface-hover` disc, a 15px title, a 13px
//! `text-secondary` description, one secondary button) and the Spinner card
//! ("`icon-2xl` (32) — full-panel loading states", with a label "whenever
//! there is room"), centred in the space they are given. Words follow the
//! writing guide: "What happened. What to do."; offline says what still works.
//!
//! ```ignore
//! use ewe::widget::{status_loading, status_empty, status_error, status_offline};
//! match &self.folder {
//!     Load::Pending => status_loading().into(),                       // "Loading…"
//!     Load::Empty => status_empty("folder-open", "This folder is empty").into(),
//!     Load::Failed(e) => status_error("Couldn't open “Projects”")
//!         .description("You don't have permission to read it.")
//!         .on_retry(Msg::Reload)
//!         .into(),
//!     Load::Offline => status_offline().description("Showing files from the last sync.").on_retry(Msg::Reload).into(),
//!     Load::Ready(items) => list(items),
//! }
//! ```
//!
//! [`StatusPage::compact`] is the Empty state's compact form (a 32px disc, a
//! 13px title, an `icon-xl` spinner) for panels and popups.

use iced::widget::{Column, container};
use iced::{Alignment, Length};

use crate::Element;
use crate::icon::IconSize;
use crate::theme::{self, Text as TextClass};
use crate::typography::{Type, apply};
use crate::widget::button::button;
use crate::widget::empty_state::empty_state;
use crate::widget::spinner::spinner;

/// What a status page says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusKind {
    Loading,
    Empty,
    Error,
    Offline,
}

/// A status page. Build with [`status_loading`], [`status_empty`],
/// [`status_error`] or [`status_offline`].
pub struct StatusPage<'a, Message> {
    kind: StatusKind,
    icon: &'a str,
    title: String,
    description: Option<String>,
    actions: Vec<Element<'a, Message>>,
    on_retry: Option<Message>,
    compact: bool,
}

fn page<'a, Message>(kind: StatusKind, icon: &'a str, title: String) -> StatusPage<'a, Message> {
    StatusPage { kind, icon, title, description: None, actions: Vec::new(), on_retry: None, compact: false }
}

/// A large spinner and "Loading…" (change it with [`StatusPage::title`] to
/// the ongoing action: "Checking for updates…").
pub fn status_loading<'a, Message>() -> StatusPage<'a, Message> {
    page(StatusKind::Loading, "loader-circle", crate::tr!("libewe-loading"))
}

/// Nothing to show: what is missing (`title`) and, in the description, what to do.
pub fn status_empty<'a, Message>(icon: &'a str, title: impl Into<String>) -> StatusPage<'a, Message> {
    page(StatusKind::Empty, icon, title.into())
}

/// Something failed: what happened (`title`); the description says what to
/// do, [`StatusPage::on_retry`] adds "Try again".
pub fn status_error<'a, Message>(title: impl Into<String>) -> StatusPage<'a, Message> {
    page(StatusKind::Error, "circle-alert", title.into())
}

/// No connection: "Offline", and by default "Check your connection, then try
/// again." — replace it with what still works ("Showing files from the last sync.").
pub fn status_offline<'a, Message>() -> StatusPage<'a, Message> {
    let mut p = page(StatusKind::Offline, "wifi-off", crate::tr!("libewe-offline"));
    p.description = Some(crate::tr!("libewe-offline-description"));
    p
}

impl<'a, Message: Clone + 'a> StatusPage<'a, Message> {
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }
    pub fn description(mut self, d: impl Into<String>) -> Self {
        self.description = Some(d.into());
        self
    }
    /// The Lucide icon in the disc.
    pub fn icon(mut self, name: &'a str) -> Self {
        self.icon = name;
        self
    }
    /// A secondary or ghost button ("Open settings").
    pub fn action(mut self, e: impl Into<Element<'a, Message>>) -> Self {
        self.actions.push(e.into());
        self
    }
    /// "Try again" (a secondary button with `rotate-cw`), before any other action.
    pub fn on_retry(mut self, message: Message) -> Self {
        self.on_retry = Some(message);
        self
    }
    /// For panels and popups: the Empty state's compact form.
    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }
    pub fn kind(&self) -> StatusKind {
        self.kind
    }
}

impl<'a, Message: Clone + 'a> From<StatusPage<'a, Message>> for Element<'a, Message> {
    fn from(p: StatusPage<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let body: Element<'a, Message> = if p.kind == StatusKind::Loading {
            let mut col = Column::new()
                .spacing(s.space_s)
                .align_x(Alignment::Center)
                .push(spinner().size(if p.compact { IconSize::Xl } else { IconSize::Xxl }))
                .push(apply(iced::widget::text(p.title), Type::Body).class(TextClass::Secondary));
            if let Some(d) = p.description {
                col = col.push(apply(iced::widget::text(d), Type::Caption).class(TextClass::Muted));
            }
            col.into()
        } else {
            let mut e = empty_state(p.icon, p.title);
            if let Some(d) = p.description {
                e = e.description(d);
            }
            if let Some(m) = p.on_retry {
                e = e.action(button(crate::tr!("libewe-retry")).icon("rotate-cw").on_press(m));
            }
            for a in p.actions {
                e = e.action(a);
            }
            if p.compact {
                e = e.compact();
            }
            e.into()
        };
        container(body).center(Length::Fill).into()
    }
}
