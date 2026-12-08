//! # ewe-desktop — an ewe app's place on the desktop
//!
//! What libewe apps (and ewe's daemons, CLIs and Tauri back ends) need from the
//! desktop around them, with no UI toolkit in it — libewe wraps it in `Task`s and
//! `Subscription`s (`ewe::desktop`, `ewe::dialog`, `ewe::notify`, `ewe::i18n`).
//!
//! | module | what |
//! |---|---|
//! | [`conf`] | `ewe.conf`: typed reads by dotted key, a watcher, writes **through the `ewe-conf` library** (in process) |
//! | [`state`] | an app's own state (window size, last page) — JSON under `$XDG_STATE_HOME/<app-id>/` |
//! | [`xdg`] | base directories, user directories, `file://` URIs |
//! | [`locale`] | the messages locale and language list (`LANGUAGE`, `LC_ALL`, `LC_MESSAGES`, `LANG`) |
//! | [`entry`] | desktop entries: find, parse, localized names, `Exec` expansion |
//! | [`icon`] | the icon theme (name → file), without walking a theme |
//! | [`mime`] | content types (shared-mime-info globs) and default apps (`mimeapps.list`, read only) |
//! | [`open`] | open a path or URI with its default app, launch an entry |
//! | [`recent`] | `recently-used.xbel`, read and written the way GTK does |
//! | [`portal`] | file open / save and Open URI through the XDG portal (→ `ewe-portal`, the shell's picker) |
//! | [`notify`] | `org.freedesktop.Notifications` with actions |
//! | [`i18n`] | Fluent catalogues, language negotiation, `tr!` |
//! | [`crash`] | a panic's message in the journal |
//!
//! ## ewe.conf or app state?
//!
//! The house rule is that `ewe.conf` is **the machine as one file**: it syncs to
//! the person's cloud and restores a computer. So:
//!
//! - **ewe.conf** holds what the *person* chose and expects on every computer:
//!   preferences someone would set again by hand after a reinstall (the scheme,
//!   an app's "open links in", a mail signature). Written only by `ewe-conf`
//!   — the library, linked here ([`conf::set`]); never a secret (keyring only —
//!   [`conf::set`] refuses keys that name one); an app's own keys go under
//!   `apps.<app id>.*`, which `ewe-conf` stores without regenerating anything
//!   (a new top-level table needs a domain in `ewe_conf::schema`, or every
//!   write re-themes the desktop).
//! - **App state** ([`state::AppState`]) holds what the *app* remembers on this
//!   computer: window size, last page, sort order, a view mode, recent searches.
//!   It never syncs, nobody else reads it, and losing it costs nothing.
//!
//! Rule of thumb: if restoring a machine from the cloud should bring it back,
//! it is `ewe.conf`; if it describes this window on this screen, it is state.
//!
//! ## Features
//!
//! `watch` (notify), `dbus` (zbus: portals, notifications), `i18n` (Fluent) —
//! all on by default; a CLI that only reads `ewe.conf` can turn them off.

#![warn(missing_docs)]

pub mod conf;
pub mod crash;
pub mod entry;
pub mod icon;
pub mod locale;
pub mod mime;
pub mod open;
pub mod recent;
pub mod state;
pub mod xdg;

#[cfg(feature = "i18n")]
pub mod i18n;
#[cfg(feature = "dbus")]
pub mod notify;
#[cfg(feature = "dbus")]
pub mod portal;

mod blocking;
#[cfg(feature = "dbus")]
mod bus;
#[cfg(feature = "watch")]
mod watch;

pub use blocking::unblock;

use std::sync::OnceLock;

/// Who this process is: set once by the runtime (`ewe::app::run`) or by a
/// daemon's `main`, read by [`notify`] (app name, `desktop-entry` hint),
/// [`recent`] (the application record), [`state`] and [`crash`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Identity {
    /// Binary name = Wayland app_id = desktop file name (`"ewe-files-app"`).
    pub id: &'static str,
    /// The product name (`"ewe Files"`).
    pub name: &'static str,
    /// The app's version (`"0.1.0-beta"`).
    pub version: &'static str,
}

static IDENTITY: OnceLock<Identity> = OnceLock::new();

/// Name this process and log its panics to the journal ([`crash::log_panics`]).
/// The first call wins; later ones are ignored.
pub fn init(identity: Identity) {
    if IDENTITY.set(identity).is_ok() {
        crash::log_panics(identity.id, identity.version);
    }
}

/// What [`init`] was given; `None` before it ran.
pub fn identity() -> Option<Identity> {
    IDENTITY.get().copied()
}

/// The app id from [`init`], else the binary's file name.
pub fn app_id() -> String {
    if let Some(i) = identity() {
        return i.id.to_string();
    }
    std::env::args_os()
        .next()
        .and_then(|a| std::path::Path::new(&a).file_name().map(|f| f.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "ewe-app".into())
}
