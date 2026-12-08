//! Power: the battery, the charger, the power profile.
//!
//! From UPower's display device and power-profiles-daemon (tuned-ppd speaks
//! the same D-Bus API), over the system bus.

use serde::Serialize;

/// Power on this computer.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Model {
    /// UPower answered.
    pub available: bool,
    /// The battery (UPower's display device), `None` on a desktop.
    pub battery: Option<Battery>,
    /// On a charger.
    pub on_ac: bool,
    /// The power profile, `None` when no profile daemon runs.
    pub profile: Option<Profile>,
    /// The profiles this machine offers (Performance needs a driver that
    /// has one); empty when no profile daemon runs.
    pub profiles: Vec<Profile>,
}

/// The battery.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Battery {
    /// 0–100.
    pub percent: f32,
    /// Charging or not.
    pub state: ChargeState,
    /// Seconds to empty (discharging) or to full (charging), when UPower knows.
    pub time_left: Option<u64>,
    /// UPower's warning level is low, critical or action.
    pub low: bool,
}

/// Charging or not.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ChargeState {
    /// Charging.
    Charging,
    /// Running on the battery.
    Discharging,
    /// Full.
    Full,
    /// On a charger, not charging (a charge limit).
    NotCharging,
    /// UPower doesn't say.
    Unknown,
}

/// The power profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Profile {
    /// Power saver.
    PowerSaver,
    /// Balanced.
    Balanced,
    /// Performance.
    Performance,
}

impl Profile {
    /// power-profiles-daemon's name for it.
    pub fn name(self) -> &'static str {
        match self {
            Profile::PowerSaver => "power-saver",
            Profile::Balanced => "balanced",
            Profile::Performance => "performance",
        }
    }

    /// From power-profiles-daemon's name.
    pub fn from_name(s: &str) -> Option<Profile> {
        match s {
            "power-saver" => Some(Profile::PowerSaver),
            "balanced" => Some(Profile::Balanced),
            "performance" => Some(Profile::Performance),
            _ => None,
        }
    }
}

#[cfg(feature = "power")]
mod backend;
#[cfg(feature = "power")]
pub use backend::{set_profile, watch, watch_on};
