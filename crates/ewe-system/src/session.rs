//! The login session: the lid, sleep and shutdown, the lock, who holds the
//! machine awake.
//!
//! From systemd-logind over the system bus (signals; no polling). The spec is
//! ewe's `Logind.qml` + `scripts/logind-bridge.py` and `Lid.qml`:
//!
//! - **Our session** is the graphical one: `XDG_SESSION_ID`, else the user's
//!   `Display` session, else the one our process is in — the first of those
//!   with a SEAT (`systemd --user` runs in a seatless "manager" session where
//!   SetLockedHint and SetBrightness do nothing useful).
//! - **Lock before sleep.** [`Model::preparing_for_sleep`] turns true on
//!   `PrepareForSleep(true)`; a shell that must lock first holds a delay
//!   inhibitor ([`inhibit`] with `sleep:shutdown`, mode `delay`) and drops it
//!   when locked — logind waits up to `InhibitDelayMaxUSec`
//!   ([`Model::delay_max_ms`]) for that, on every suspend, so it is never
//!   left to chance: the shell arms a timer of its own as a backstop.
//! - **The lid is the shell's.** While the shell runs it holds a
//!   `handle-lid-switch` block inhibitor, so logind's own lid action (suspend)
//!   only fires where the shell is not running (the greeter, a crash).
//! - **"Lock now"** (`loginctl lock-session`) and "unlock" are requests, not
//!   states: they come through [`events`] as [`Event::Lock`] / [`Event::Unlock`].

use serde::Serialize;

/// The session and the machine's power state, as logind sees them.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Model {
    /// logind answered.
    pub available: bool,
    /// Our graphical session's id (`3`), `None` when none was found.
    pub session: Option<String>,
    /// The session is the active one on its seat (not switched away).
    pub active: bool,
    /// logind's view of "the screen is locked" (`LockedHint`): ONE truth
    /// the rest of the system sees too; the lock screen sets it.
    pub locked: bool,
    /// The session is idle (`IdleHint`, set by the idle daemon).
    pub idle: bool,
    /// This machine has a lid (an ACPI lid switch).
    pub has_lid: bool,
    /// The lid is closed.
    pub lid_closed: bool,
    /// An external display or a dock is attached (logind's `Docked`).
    pub docked: bool,
    /// On a charger, or a desktop (logind's `OnExternalPower`).
    pub on_external_power: bool,
    /// Between `PrepareForSleep(true)` and the wake.
    pub preparing_for_sleep: bool,
    /// Shutting down or rebooting.
    pub preparing_for_shutdown: bool,
    /// How long logind waits for a delay inhibitor before it suspends anyway.
    pub delay_max_ms: u64,
    /// Who holds the machine awake (or delays sleep), everyone's.
    pub inhibitors: Vec<Inhibitor>,
}

impl Model {
    /// The inhibitors that block idle or sleep (not the many housekeeping
    /// delay inhibitors nobody wants to read) — what "Why won't it sleep?"
    /// lists.
    pub fn blocking(&self) -> impl Iterator<Item = &Inhibitor> {
        self.inhibitors.iter().filter(|i| i.mode == "block" && (i.what.contains("idle") || i.what.contains("sleep")))
    }
}

/// One inhibitor lock (`loginctl list-inhibitors`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Inhibitor {
    /// What it holds off: `sleep`, `idle`, `shutdown`, `handle-lid-switch` … (colon-separated).
    pub what: String,
    /// Who (an app's name).
    pub who: String,
    /// Why, in its words.
    pub why: String,
    /// `block`, `delay` or `block-weak`.
    pub mode: String,
    /// The owner's user id.
    pub uid: u32,
    /// The owner's process.
    pub pid: u32,
}

/// A request from logind (not a state).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case", tag = "event")]
pub enum Event {
    /// `loginctl lock-session`: lock the screen now.
    Lock,
    /// `loginctl unlock-session`: unlock now.
    Unlock,
    /// `PrepareForSleep(true)` (about to sleep) / `(false)` (woke up: anything
    /// cached about the hardware is suspect).
    Sleep {
        /// True before the sleep, false after the wake.
        starting: bool,
    },
    /// `PrepareForShutdown`.
    Shutdown {
        /// True when it starts (false if it was cancelled).
        starting: bool,
    },
}

/// A power action for [`power`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PowerAction {
    /// Suspend to RAM.
    Suspend,
    /// Suspend, then hibernate after `HibernateDelaySec`.
    SuspendThenHibernate,
    /// Hibernate.
    Hibernate,
    /// Power off.
    PowerOff,
    /// Restart.
    Reboot,
}

#[cfg(feature = "session")]
mod backend;
#[cfg(feature = "session")]
pub use backend::{
    Inhibit, events, events_on, inhibit, lock, power, set_brightness, set_idle_hint, set_locked_hint, watch, watch_on,
};
