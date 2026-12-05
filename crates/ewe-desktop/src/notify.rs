//! Notifications over `org.freedesktop.Notifications` — on ewe, the shell's
//! own notification server draws them — with actions.
//!
//! ```no_run
//! # async fn demo() -> Result<(), ewe_desktop::notify::NotifyError> {
//! use ewe_desktop::notify::{Notification, Urgency};
//! let id = Notification::new("Download finished")
//!     .body("ubuntu.iso is in Downloads")
//!     .icon("folder-download")
//!     .action("default", "Open")
//!     .action("show", "Show in folder")
//!     .send()
//!     .await?;
//! # let _ = id; Ok(()) }
//! ```
//!
//! [`events`] streams what happens to *this process's* notifications (an
//! action clicked, closed, an activation token) — `ewe::notify::events()` is
//! the iced `Subscription`. The app name and the `desktop-entry` hint come from
//! [`crate::init`], so the shell can show the app's icon and open the app when
//! a notification without actions is clicked.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use futures_lite::{Stream, StreamExt};
use zbus::zvariant::Value;
use zbus::{MatchRule, MessageStream};

const DESTINATION: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";
const INTERFACE: &str = "org.freedesktop.Notifications";

/// The ids this process sent, so [`events`] reports only ours.
static OURS: Mutex<Option<HashSet<u32>>> = Mutex::new(None);

fn remember(id: u32) {
    OURS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashSet::new).insert(id);
}

fn is_ours(id: u32) -> bool {
    OURS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|s| s.contains(&id))
}

fn forget(id: u32) {
    if let Some(s) = OURS.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        s.remove(&id);
    }
}

/// Why a notification was not sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotifyError {
    /// No session bus or no notification server.
    Unavailable(String),
    /// The server is there but the call failed.
    Failed(String),
}

impl std::fmt::Display for NotifyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NotifyError::Unavailable(m) => write!(f, "no notification server: {m}"),
            NotifyError::Failed(m) => write!(f, "the notification failed: {m}"),
        }
    }
}

impl std::error::Error for NotifyError {}

fn err(e: zbus::Error) -> NotifyError {
    if crate::bus::is_absent(&e) { NotifyError::Unavailable(e.to_string()) } else { NotifyError::Failed(e.to_string()) }
}

/// How urgent a notification is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Urgency {
    /// Can wait (a finished download).
    Low,
    /// The usual kind.
    #[default]
    Normal,
    /// Stays until dismissed.
    Critical,
}

/// How long it stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Timeout {
    /// The server decides.
    #[default]
    Default,
    /// Until the person dismisses it.
    Never,
    /// For this many milliseconds.
    Milliseconds(u32),
}

/// One notification.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Notification {
    /// The title line.
    pub summary: String,
    /// The text under the title; may be empty.
    pub body: String,
    /// A theme icon name or a `file://` URI / absolute path.
    pub icon: String,
    /// `(key, label)`; the key `"default"` is the click on the notification.
    pub actions: Vec<(String, String)>,
    /// How urgent it is.
    pub urgency: Urgency,
    /// How long it stays.
    pub timeout: Timeout,
    /// `"transfer.complete"`, `"email.arrived"` … (the spec's categories).
    pub category: Option<String>,
    /// Do not keep it in the notification history.
    pub transient: bool,
    /// Keep it after an action was invoked.
    pub resident: bool,
    /// An id to replace (update a progress notification in place).
    pub replaces: u32,
    /// The app name shown; default the product name from [`crate::init`].
    pub app_name: Option<String>,
    /// A picture to show (an absolute path).
    pub image_path: Option<String>,
}

impl Notification {
    /// A notification with this title and nothing else.
    pub fn new(summary: impl Into<String>) -> Notification {
        Notification { summary: summary.into(), ..Default::default() }
    }
    /// Set [`Notification::body`].
    pub fn body(mut self, body: impl Into<String>) -> Self {
        self.body = body.into();
        self
    }
    /// Set [`Notification::icon`].
    pub fn icon(mut self, icon: impl Into<String>) -> Self {
        self.icon = icon.into();
        self
    }
    /// Add a button; the key `"default"` is the click on the notification.
    pub fn action(mut self, key: impl Into<String>, label: impl Into<String>) -> Self {
        self.actions.push((key.into(), label.into()));
        self
    }
    /// Set [`Notification::urgency`].
    pub fn urgency(mut self, urgency: Urgency) -> Self {
        self.urgency = urgency;
        self
    }
    /// Set [`Notification::timeout`].
    pub fn timeout(mut self, timeout: Timeout) -> Self {
        self.timeout = timeout;
        self
    }
    /// Set [`Notification::category`].
    pub fn category(mut self, category: impl Into<String>) -> Self {
        self.category = Some(category.into());
        self
    }
    /// Set [`Notification::transient`].
    pub fn transient(mut self, on: bool) -> Self {
        self.transient = on;
        self
    }
    /// Set [`Notification::resident`].
    pub fn resident(mut self, on: bool) -> Self {
        self.resident = on;
        self
    }
    /// Set [`Notification::replaces`].
    pub fn replaces(mut self, id: u32) -> Self {
        self.replaces = id;
        self
    }
    /// Set [`Notification::image_path`].
    pub fn image(mut self, path: impl Into<String>) -> Self {
        self.image_path = Some(path.into());
        self
    }

    fn hints(&self) -> HashMap<&'static str, Value<'static>> {
        let mut h: HashMap<&'static str, Value<'static>> = HashMap::new();
        h.insert(
            "urgency",
            Value::U8(match self.urgency {
                Urgency::Low => 0,
                Urgency::Normal => 1,
                Urgency::Critical => 2,
            }),
        );
        h.insert("desktop-entry", Value::from(crate::app_id()));
        if let Some(c) = &self.category {
            h.insert("category", Value::from(c.clone()));
        }
        if self.transient {
            h.insert("transient", Value::from(true));
        }
        if self.resident {
            h.insert("resident", Value::from(true));
        }
        if let Some(p) = &self.image_path {
            h.insert("image-path", Value::from(p.clone()));
        }
        h
    }

    fn app(&self) -> String {
        self.app_name.clone().or_else(|| crate::identity().map(|i| i.name.to_string())).unwrap_or_else(crate::app_id)
    }

    fn expire(&self) -> i32 {
        match self.timeout {
            Timeout::Default => -1,
            Timeout::Never => 0,
            Timeout::Milliseconds(ms) => ms.min(i32::MAX as u32) as i32,
        }
    }

    /// Show it; the server's id comes back (keep it to [`close`] or replace).
    pub async fn send(self) -> Result<u32, NotifyError> {
        send(self).await
    }
}

/// Show a notification.
pub async fn send(n: Notification) -> Result<u32, NotifyError> {
    let conn = crate::bus::session().await.map_err(|e| NotifyError::Unavailable(e.to_string()))?;
    let actions: Vec<String> = n.actions.iter().flat_map(|(k, l)| [k.clone(), l.clone()]).collect();
    let body = (n.app(), n.replaces, n.icon.clone(), n.summary.clone(), n.body.clone(), actions, n.hints(), n.expire());
    let reply = conn.call_method(Some(DESTINATION), PATH, Some(INTERFACE), "Notify", &body).await.map_err(err)?;
    let id: u32 = reply.body().deserialize().map_err(err)?;
    remember(id);
    Ok(id)
}

/// Take a notification away.
pub async fn close(id: u32) -> Result<(), NotifyError> {
    let conn = crate::bus::session().await.map_err(|e| NotifyError::Unavailable(e.to_string()))?;
    conn.call_method(Some(DESTINATION), PATH, Some(INTERFACE), "CloseNotification", &(id,)).await.map_err(err)?;
    Ok(())
}

/// What the server can do (`actions`, `body-markup`, `inline-reply` …).
pub async fn capabilities() -> Result<Vec<String>, NotifyError> {
    let conn = crate::bus::session().await.map_err(|e| NotifyError::Unavailable(e.to_string()))?;
    let reply =
        conn.call_method(Some(DESTINATION), PATH, Some(INTERFACE), "GetCapabilities", &()).await.map_err(err)?;
    reply.body().deserialize().map_err(err)
}

/// Why a notification went away (the spec's reasons).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Closed {
    /// Its time ran out.
    Expired,
    /// The person dismissed it.
    Dismissed,
    /// [`close`] was called.
    Closed,
    /// Another reason, or one the server did not say.
    Other,
}

/// Something that happened to one of this process's notifications.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Event {
    /// The person chose an action (`"default"` = the notification itself).
    Action {
        /// The notification's id.
        id: u32,
        /// The action's key.
        key: String,
    },
    /// It is gone.
    Closed {
        /// The notification's id.
        id: u32,
        /// Why it went away.
        reason: Closed,
    },
    /// An xdg-activation token that comes with the action that follows, so
    /// the window it raises may take focus.
    ActivationToken {
        /// The notification's id.
        id: u32,
        /// The token to pass on to the window.
        token: String,
    },
}

fn rule() -> zbus::Result<MatchRule<'static>> {
    Ok(MatchRule::builder().msg_type(zbus::message::Type::Signal).interface(INTERFACE)?.path(PATH)?.build())
}

fn event_of(msg: &zbus::Message) -> Option<Event> {
    let header = msg.header();
    let ev = match header.member()?.as_str() {
        "ActionInvoked" => {
            let (id, key): (u32, String) = msg.body().deserialize().ok()?;
            Event::Action { id, key }
        }
        "NotificationClosed" => {
            let (id, reason): (u32, u32) = msg.body().deserialize().ok()?;
            Event::Closed {
                id,
                reason: match reason {
                    1 => Closed::Expired,
                    2 => Closed::Dismissed,
                    3 => Closed::Closed,
                    _ => Closed::Other,
                },
            }
        }
        "ActivationToken" => {
            let (id, token): (u32, String) = msg.body().deserialize().ok()?;
            Event::ActivationToken { id, token }
        }
        _ => return None,
    };
    let id = match &ev {
        Event::Action { id, .. } | Event::Closed { id, .. } | Event::ActivationToken { id, .. } => *id,
    };
    if !is_ours(id) {
        return None;
    }
    if matches!(ev, Event::Closed { .. }) {
        forget(id);
    }
    Some(ev)
}

/// The events of this process's notifications, for as long as the stream is
/// polled. Opened on the connection that sends them (some servers answer
/// only the sender).
pub async fn events() -> Result<impl Stream<Item = Event> + Send + Unpin, NotifyError> {
    let conn = crate::bus::session().await.map_err(|e| NotifyError::Unavailable(e.to_string()))?;
    // one rule for every signal of the interface keeps their order: the
    // activation token arrives before the action it belongs to
    let stream = MessageStream::for_match_rule(rule().map_err(err)?, &conn, Some(64)).await.map_err(err)?;
    Ok(stream.filter_map(|m| m.ok().and_then(|m| event_of(&m))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hints_and_timeouts() {
        let n = Notification::new("Done")
            .urgency(Urgency::Critical)
            .category("transfer.complete")
            .transient(true)
            .timeout(Timeout::Milliseconds(5000));
        let h = n.hints();
        assert_eq!(h["urgency"], Value::U8(2));
        assert_eq!(h["category"], Value::from("transfer.complete"));
        assert_eq!(h["transient"], Value::from(true));
        assert!(h.contains_key("desktop-entry"));
        assert!(!h.contains_key("resident"));
        assert_eq!(n.expire(), 5000);
        assert_eq!(Notification::new("x").expire(), -1);
        assert_eq!(Notification::new("x").timeout(Timeout::Never).expire(), 0);
    }

    #[test]
    fn only_our_ids_count() {
        remember(424242);
        assert!(is_ours(424242));
        assert!(!is_ours(424243));
        forget(424242);
        assert!(!is_ours(424242));
    }
}
