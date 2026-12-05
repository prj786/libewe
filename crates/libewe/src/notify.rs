//! Notifications as `Task`s and their actions as a `Subscription`. The shell's
//! notification server draws them; the app's name and icon come from the
//! runtime (`desktop-entry` = the app id).
//!
//! ```ignore
//! use ewe::notify::{self, Notification, Event};
//! // in update():
//! notify::send(Notification::new("Export finished").body("photos.zip").action("show", "Show in folder"))
//!     .map(Message::Notified)
//! // in subscription():
//! notify::events().map(Message::Notification)
//! // Message::Notification(Event::Action { key, .. }) if key == "show" => …
//! ```

use iced::futures::{SinkExt, StreamExt};
use iced::{Subscription, Task};

pub use ewe_desktop::notify::{Closed, Event, Notification, NotifyError, Timeout, Urgency};

/// Show a notification; its id comes back (to replace or [`close`] it).
pub fn send(notification: Notification) -> Task<Result<u32, NotifyError>> {
    Task::future(ewe_desktop::notify::send(notification))
}

/// Take a notification away.
pub fn close(id: u32) -> Task<Result<(), NotifyError>> {
    Task::future(ewe_desktop::notify::close(id))
}

/// What happens to this app's notifications: actions, closes, activation
/// tokens. Silent when there is no session bus.
pub fn events() -> Subscription<Event> {
    Subscription::run(event_stream)
}

fn event_stream() -> impl iced::futures::Stream<Item = Event> {
    iced::stream::channel(16, async |mut out: iced::futures::channel::mpsc::Sender<Event>| {
        let Ok(mut events) = ewe_desktop::notify::events().await else {
            return std::future::pending().await;
        };
        while let Some(e) = events.next().await {
            if out.send(e).await.is_err() {
                break;
            }
        }
    })
}
