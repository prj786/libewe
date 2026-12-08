//! # ewe-system — what the desktop is doing, and doing it
//!
//! The things a person cares about at a glance, as plain models: where the
//! sound goes and whether an app has the microphone, a camera or the screen;
//! which link carries traffic and whether there is internet behind it; Wi-Fi,
//! VPNs, Bluetooth and its batteries, the battery and the power profile; the
//! lid, sleep and the lock; whether this computer is shared (ewe sharing), SSH
//! connections out of it; whether ewe Sync has everything safe; game mode,
//! the input method, pending updates; Hyprland's monitors, workspaces and
//! windows. And the shell's servers: notifications, the tray, media players,
//! the polkit agent, the lock screen's password check.
//!
//! No UI toolkit: libewe turns these into status glyphs and iced
//! subscriptions (`ewe::system`), and a shell or a CLI can use them as they
//! are (`examples/system-watch` prints every model as JSON lines). The spec
//! for every model is what ewe's QML shell shows and does today
//! (`ewe/dotfiles/quickshell/{AudioState,NetState,BtAgent,RemoteState,GameMode,ImeState,Lid,Logind}.qml`,
//! `Bar.qml`, the Bar card in `design/system/components/Bar/`), and each
//! module says which file it follows.
//!
//! ## The contract every watcher keeps
//!
//! ```ignore
//! let w: Watch = ewe_system::network::watch(|m: network::Model| { /* from the watcher's thread */ });
//! drop(w); // stops it
//! ```
//!
//! - **The whole model, every time.** `watch` sends the full model once as
//!   soon as it knows it, then again on every change, and never the same
//!   model twice in a row ([`watch::dedup`]).
//! - **Event-driven.** D-Bus signals, PipeWire's own events, netlink, inotify,
//!   a child's output. Idle costs nothing: no periodic timer at all. The only
//!   timers are one-shot: a short settle after a burst of events (a daemon
//!   sends several signals per change), and a growing retry while a socket
//!   with no bus name to wait on is gone (Hyprland). A source that cannot tell
//!   us everything says so in its docs (updates: the network check).
//! - **Read-only.** A watcher never changes the system. Actions are separate
//!   functions in each module (`network::set_wifi_enabled`,
//!   `bluetooth::connect` …): blocking, `-> Result<T, Error>`, meant to run
//!   off the UI thread (`ewe::desktop::blocking`). Each D-Bus action takes the
//!   [`Bus`] it talks to.
//! - **Testable away from the person's session.** Every D-Bus watcher has a
//!   `watch_on(bus, emit)` twin; tests pass a private bus
//!   (`dbus-run-session`) with fake services on it, never the real buses.
//! - **Never panics, never blocks the caller.** Each watcher runs on its own
//!   thread; a missing service is `available: false`, not an error; a daemon
//!   that comes back later is picked up (`NameOwnerChanged`).
//! - **Dropping the [`Watch`] stops it**: the thread ends, a child process is
//!   killed, a connection is closed.
//!
//! ## Servers
//!
//! The shell answers some services itself: notifications
//! (`org.freedesktop.Notifications`), the tray's watcher and host
//! (`org.kde.StatusNotifierWatcher`), the polkit agent, the BlueZ pairing
//! agent. A server is `serve(..) -> Server`: it claims its name (never
//! queueing behind another owner — then the model says `available: false`),
//! sends its whole model through the same kind of callback, and its methods
//! are the answers (dismiss, invoke, reply, respond). Dropping the handle
//! gives the name back.
//!
//! ## Events
//!
//! A few things are requests, not states (logind's "lock the session now",
//! a notification's action): a WATCHER sends them through a second function,
//! `events(emit)` (`session::events`); a SERVER through its one callback, as
//! an `Event` enum beside the model (`notifications::Event`). A UI keeps one
//! subscription per source either way.

#![warn(missing_docs)]

pub mod watch;
pub use watch::{Emit, Watch};

mod error;
pub use error::Error;

mod rt;

#[cfg(feature = "dbus")]
mod bus;
#[cfg(feature = "dbus")]
pub use bus::Bus;

pub mod bluetooth;
pub mod game;
pub mod hyprland;
pub mod ime;
pub mod kdeconnect;
pub mod mpris;
pub mod network;
pub mod notifications;
pub mod pam;
pub mod polkit;
pub mod power;
pub mod privacy;
pub mod session;
pub mod sharing;
pub mod sound;
pub mod ssh;
pub mod sync;
pub mod tray;
pub mod updates;

#[cfg(feature = "fake")]
pub mod fake;

/// Runs a D-Bus model watcher: connect to `bus`, subscribe to `rules`, read
/// the model, then read it again after every burst of signals. A bus that
/// is not there, or that goes away, leaves `M::default()` (`available:
/// false`).
#[cfg(feature = "dbus")]
pub(crate) fn watch_dbus<M, R>(
    name: &str,
    bus: Bus,
    rules: Vec<String>,
    quiet: std::time::Duration,
    emit: Emit<M>,
    read: R,
) -> Watch
where
    M: Default + Send + 'static,
    R: AsyncFnMut(&zbus::Connection) -> M + Send + 'static,
{
    watch_dbus_filtered(name, bus, rules, quiet, emit, |_| true, read)
}

/// [`watch_dbus`], but a signal `worth` says is noise (a scan, a signal
/// strength, a media position) costs no read.
#[cfg(feature = "dbus")]
pub(crate) fn watch_dbus_filtered<M, R>(
    name: &str,
    bus: Bus,
    rules: Vec<String>,
    quiet: std::time::Duration,
    emit: Emit<M>,
    worth: fn(&zbus::Message) -> bool,
    mut read: R,
) -> Watch
where
    M: Default + Send + 'static,
    R: AsyncFnMut(&zbus::Connection) -> M + Send + 'static,
{
    use futures_lite::StreamExt;
    rt::spawn(name, move |stop| {
        let e = emit.clone();
        let done = rt::block_on(&stop, async move {
            let Ok(conn) = bus::connect(&bus).await else { return };
            bus::drive(&conn, async {
                let Ok(mut s) = bus::signals(&conn, &rules).await else { return };
                e(read(&conn).await);
                while let Some(m) = s.next().await {
                    if !worth(&m) {
                        continue;
                    }
                    if !bus::settle(&mut s, quiet).await {
                        break;
                    }
                    e(read(&conn).await);
                }
            })
            .await
        });
        if done.is_some() {
            emit(M::default());
        }
    })
}
