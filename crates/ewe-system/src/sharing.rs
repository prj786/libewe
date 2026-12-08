//! ewe sharing (RFC-009): is this computer shared, and who is connected.
//!
//! A SECURITY indicator, not a preference: the bar shows it whenever sharing
//! is on, in the accent with a count while someone is connected. The sources
//! are `RemoteState.qml`'s: the sharing unit (`ewe-remote-sshd.service`, a
//! `systemd --user` unit, followed over the session bus — systemd's own
//! `PropertiesChanged`, no polling), and while it runs, that sshd's journal
//! (`journalctl --user -u … -f`, one child process): a login or logout line
//! is followed, 600 ms later, by `ewe-remote status --offline` (JSON) for who
//! is on now.
//!
//! The pairing code is NOT in the model (models get logged and printed;
//! the code is shown only on the page that asks for it): [`code`].

use serde::Serialize;

/// ewe sharing.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Model {
    /// `ewe-remote` is installed.
    pub available: bool,
    /// This computer is shared (the sharing unit runs).
    pub sharing: bool,
    /// The port it listens on, while sharing.
    pub port: Option<u16>,
    /// Who is connected now, one entry per session.
    pub connected: Vec<Person>,
    /// A computer is pairing with this one right now (typing the code).
    pub pairing: bool,
    /// How many computers may log in here.
    pub allowed: u32,
}

impl Model {
    /// Connected computers' names, each once (the bar's tooltip).
    pub fn names(&self) -> Vec<&str> {
        let mut out: Vec<&str> = Vec::new();
        for p in &self.connected {
            if !out.contains(&p.name.as_str()) {
                out.push(&p.name);
            }
        }
        out
    }
}

/// Someone connected to this computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Person {
    /// Their computer's id (what [`disconnect`] and [`revoke`] take).
    pub id: String,
    /// Their computer's name ("a computer" when it never said).
    pub name: String,
    /// The address they came from.
    pub from: Option<String>,
    /// Since when (Unix seconds), when known.
    pub since: Option<i64>,
}

/// The pairing code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Code {
    /// The digits.
    pub code: String,
    /// As shown: "7213 5109".
    pub display: String,
}

#[cfg(feature = "sharing")]
mod backend;
#[cfg(feature = "sharing")]
pub use backend::{code, disconnect, new_code, revoke, share, watch, watch_on};
