//! KDE Connect: the phones this computer knows (`org.kde.kdeconnect` on the
//! session bus, kdeconnectd's daemon object and one object per device).
//!
//! Read only, and never the cause of a daemon: a method call on the
//! well-known name would ACTIVATE kdeconnectd, so the model reads the
//! devices only while the name already has an owner (followed through
//! `NameOwnerChanged`). No polling: kdeconnectd says when a device comes,
//! goes, pairs or answers (`deviceAdded`, `deviceRemoved`,
//! `deviceListChanged`, `deviceVisibilityChanged`, `pairStateChanged`,
//! `reachableChanged`, `nameChanged`) — the signals the phone plugin's
//! bridge follows, checked against kdeconnectd 26.08.

use serde::Serialize;

/// The phones kdeconnectd knows.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Model {
    /// kdeconnectd is running.
    pub available: bool,
    /// Every device it knows, paired or not, in its order.
    pub devices: Vec<Device>,
}

impl Model {
    /// A device is paired with this computer (the phone plugin's
    /// `anyPaired`: its dock button and bar glyph show).
    pub fn paired(&self) -> bool {
        self.devices.iter().any(|d| d.paired)
    }

    /// A paired device is in reach now.
    pub fn connected(&self) -> bool {
        self.devices.iter().any(|d| d.paired && d.reachable)
    }
}

/// One device.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Device {
    /// kdeconnectd's id (its object is `/modules/kdeconnect/devices/<id>`).
    pub id: String,
    /// Its name ("Pixel 8").
    pub name: String,
    /// `phone`, `tablet`, `desktop` … as it says.
    pub kind: String,
    /// Paired with this computer.
    pub paired: bool,
    /// In reach now.
    pub reachable: bool,
}

#[cfg(feature = "kdeconnect")]
mod backend;
#[cfg(feature = "kdeconnect")]
pub use backend::{watch, watch_on};
