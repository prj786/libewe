//! Bluetooth: the adapter, the devices and their batteries, and pairing.
//!
//! From BlueZ over the system bus (ObjectManager + PropertiesChanged; the
//! battery from `org.bluez.Battery1`). The bar shows the glyph only while the
//! adapter is on, filled while a device is connected. The spec is ewe's
//! `BtAgent.qml` + `scripts/bt-agent.py`:
//!
//! - **One pairing agent for the whole desktop** ([`agent`]): the default
//!   `org.bluez.Agent1`, capability KeyboardDisplay, so a pairing started by
//!   anything (this shell, ewe Settings, a GTK app) asks its question here:
//!   does 123456 match, type this PIN, may this phone pair. A device we paired
//!   or trust may use any profile without a question.
//! - **Pair = pair, trust, connect** ([`pair`]): BlueZ accepts ONE connection
//!   from an untrusted device and refuses the reconnect that follows — trust is
//!   what makes a pairing stick; and the tap that started the pairing meant
//!   "connect". Failures come back in words a person can act on ([`Error`]'s
//!   message), not `org.bluez.Error.Failed`.
//! - **Looking for devices** ([`discover`]) lasts as long as the guard: BlueZ
//!   stops a client's discovery when the client goes.
//!
//! [`Error`]: crate::Error

use serde::Serialize;

/// Bluetooth on this computer.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Model {
    /// bluetoothd answered.
    pub available: bool,
    /// The default adapter; `None` when there is none.
    pub adapter: Option<Adapter>,
    /// Paired or connected devices: connected first, then by name.
    pub devices: Vec<Device>,
    /// Devices found nearby that are not paired (filled while looking).
    pub nearby: Vec<Device>,
}

impl Model {
    /// The devices connected now.
    pub fn connected(&self) -> impl Iterator<Item = &Device> {
        self.devices.iter().filter(|d| d.connected)
    }

    /// The bar shows the glyph (the adapter is on) …
    pub fn bar_shown(&self) -> bool {
        self.adapter.as_ref().is_some_and(|a| a.powered)
    }

    /// … filled while a device is connected.
    pub fn bar_filled(&self) -> bool {
        self.bar_shown() && self.connected().next().is_some()
    }
}

/// The adapter.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Adapter {
    /// Its alias (what other devices see).
    pub name: String,
    /// On.
    pub powered: bool,
    /// Looking for devices.
    pub discovering: bool,
    /// Turned off by rfkill (a key, airplane mode).
    pub blocked: bool,
    /// Other devices can find it.
    pub discoverable: bool,
}

/// A device.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Device {
    /// The device's address.
    pub address: String,
    /// Its alias, else its name, else the address.
    pub name: String,
    /// What it is (from BlueZ's `Icon`, else the class of device).
    pub kind: DeviceKind,
    /// BlueZ's icon name (`audio-headset`), for a glyph.
    pub icon: String,
    /// Paired.
    pub paired: bool,
    /// Trusted (may reconnect by itself).
    pub trusted: bool,
    /// Connected now.
    pub connected: bool,
    /// Battery, 0–100, when the device reports one (`Battery1`).
    pub battery: Option<u8>,
}

/// What a Bluetooth device is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum DeviceKind {
    /// Worn, with a microphone.
    Headset,
    /// Worn.
    Headphones,
    /// A speaker.
    Speaker,
    /// A phone.
    Phone,
    /// A computer or tablet.
    Computer,
    /// A keyboard.
    Keyboard,
    /// A mouse or trackpad.
    Mouse,
    /// A game controller.
    Gamepad,
    /// A watch or band.
    Watch,
    /// Anything else.
    Other,
}

impl DeviceKind {
    /// From BlueZ's `Icon`, else the class of device (`Class`).
    pub fn from_bluez(icon: &str, class: Option<u32>) -> DeviceKind {
        match icon {
            "audio-headset" => return DeviceKind::Headset,
            "audio-headphones" => return DeviceKind::Headphones,
            "audio-card" | "audio-speakers" => return DeviceKind::Speaker,
            "phone" => return DeviceKind::Phone,
            "computer" => return DeviceKind::Computer,
            "input-keyboard" => return DeviceKind::Keyboard,
            "input-mouse" | "input-tablet" => return DeviceKind::Mouse,
            "input-gaming" => return DeviceKind::Gamepad,
            _ => {}
        }
        let Some(c) = class else { return DeviceKind::Other };
        let (major, minor) = ((c >> 8) & 0x1f, (c >> 2) & 0x3f);
        match major {
            1 => DeviceKind::Computer,
            2 => DeviceKind::Phone,
            4 => match minor {
                1 | 2 => DeviceKind::Headset,
                6 => DeviceKind::Headphones,
                5 | 7 | 8 | 10 => DeviceKind::Speaker,
                _ => DeviceKind::Other,
            },
            5 => match (c >> 6) & 0x3 {
                1 => DeviceKind::Keyboard,
                2 => DeviceKind::Mouse,
                _ if minor & 0xf == 1 || minor & 0xf == 2 => DeviceKind::Gamepad,
                _ => DeviceKind::Other,
            },
            7 => DeviceKind::Watch,
            _ => DeviceKind::Other,
        }
    }
}

/// The pairing agent's state: registered or not, and the question on screen.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct AgentModel {
    /// BlueZ accepted us as the (default) agent.
    pub registered: bool,
    /// Why not, in words (empty while registered).
    pub reason: String,
    /// The question to show now; `None`: nothing to ask.
    pub request: Option<Request>,
}

/// One question from BlueZ.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Request {
    /// What [`Agent::reply`] names.
    pub id: u64,
    /// What is asked.
    pub kind: RequestKind,
    /// The device asking (read when it asked; a device that vanished
    /// mid-question still shows, by address).
    pub device: AgentDevice,
    /// The passkey or PIN to compare or to type on the device (six digits,
    /// zero-padded); confirm and display only.
    pub passkey: Option<String>,
    /// Keys typed on the device so far (display of a passkey).
    pub entered: u16,
    /// The profile asked for (service), and its name in words.
    pub service: Option<(String, String)>,
}

/// What a question asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum RequestKind {
    /// Does this passkey match the device's? (reply ok / reject)
    Confirm,
    /// A device wants to pair with us (Just Works). (ok / reject)
    Authorize,
    /// An untrusted device wants a profile. (ok / reject)
    Service,
    /// Type the PIN the device shows (1–16 characters).
    Pin,
    /// Type the 6-digit passkey the device shows (0–999999).
    Passkey,
    /// Type this on the device: no reply; it closes when BlueZ cancels it
    /// or the device pairs.
    Display,
}

/// The device a question is about.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AgentDevice {
    /// Its address.
    pub address: String,
    /// Its alias, else name, else address.
    pub name: String,
    /// BlueZ's icon name.
    pub icon: String,
    /// Paired already.
    pub paired: bool,
    /// Trusted already.
    pub trusted: bool,
}

/// The words for a service UUID a device asks to use (bt-agent.py's table).
pub fn service_name(uuid: &str) -> &'static str {
    match uuid.get(..8).map(str::to_ascii_lowercase).as_deref() {
        Some("0000110a") => "audio from this computer",
        Some("0000110b") => "audio playback",
        Some("0000110c") | Some("0000110e") => "media controls",
        Some("0000110d") => "audio",
        Some("00001108") => "headset",
        Some("0000111e") | Some("0000111f") => "hands-free calls",
        Some("00001124") | Some("00001812") => "keyboard / mouse input",
        Some("00001105") => "file transfer (OBEX push)",
        Some("00001106") => "file transfer",
        Some("0000112f") => "contacts (phone book)",
        Some("00001132") => "messages",
        Some("00001101") => "a serial connection",
        Some("00001115") => "networking (PAN)",
        Some("00001116") => "internet sharing (PAN)",
        Some("0000180f") => "battery reporting",
        _ => "a service",
    }
}

/// What a BlueZ error means to a person (bt-agent.py's `friendly`): the
/// error name, else a known phrase in its message.
pub fn friendly(name: &str, message: &str) -> String {
    let known = match name {
        "org.bluez.Error.AuthenticationCanceled" => Some("Pairing cancelled"),
        "org.bluez.Error.AuthenticationFailed" => {
            Some("Pairing failed — the codes did not match, or the device refused")
        }
        "org.bluez.Error.AuthenticationRejected" => Some("The device rejected the pairing"),
        "org.bluez.Error.AuthenticationTimeout" => {
            Some("Pairing timed out — put the device in pairing mode and try again")
        }
        "org.bluez.Error.AlreadyExists" => Some("Already paired"),
        "org.bluez.Error.AlreadyConnected" => Some("Already connected"),
        "org.bluez.Error.ConnectionAttemptFailed" => {
            Some("Could not reach the device — is it in pairing mode and nearby?")
        }
        "org.bluez.Error.InProgress" => Some("Still working on the last request — wait a moment"),
        "org.bluez.Error.NotReady" => Some("Bluetooth is off"),
        "org.bluez.Error.NotAvailable" => Some("The device is not available right now"),
        "org.bluez.Error.DoesNotExist" => Some("The device is gone — search again"),
        "org.bluez.Error.NotPermitted" => Some("Not permitted"),
        _ => None,
    };
    if let Some(k) = known {
        return k.to_owned();
    }
    const HINTS: &[(&str, &str)] = &[
        (
            "br-connection-profile-unavailable",
            "No matching profile — for audio devices, check that PipeWire is running",
        ),
        ("br-connection-page-timeout", "The device did not answer — is it switched on and nearby?"),
        ("br-connection-canceled", "Connection cancelled"),
        ("br-connection-refused", "The device refused the connection"),
        ("br-connection-key-missing", "The device forgot this computer — forget it here and pair again"),
        ("le-connection-abort-by-local", "Connection aborted"),
        ("Protocol not available", "No matching profile — for audio devices, check that PipeWire is running"),
        ("Input/output error", "The device did not answer — is it switched on and nearby?"),
        ("Host is down", "The device is off or out of range"),
    ];
    if let Some((_, text)) = HINTS.iter().find(|(needle, _)| message.contains(needle)) {
        return (*text).to_owned();
    }
    if message.is_empty() { "Failed".into() } else { format!("Failed: {message}") }
}

#[cfg(feature = "bluetooth")]
mod agent;
#[cfg(feature = "bluetooth")]
mod backend;
#[cfg(feature = "bluetooth")]
pub use agent::{Agent, agent, agent_on};
#[cfg(feature = "bluetooth")]
pub use backend::{
    Discovery, cancel_pairing, connect, disconnect, discover, forget, pair, set_powered, watch, watch_on,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_from_the_icon_then_the_class() {
        assert_eq!(DeviceKind::from_bluez("audio-headset", None), DeviceKind::Headset);
        assert_eq!(DeviceKind::from_bluez("input-gaming", None), DeviceKind::Gamepad);
        // class 0x240404: audio/video, wearable headset
        assert_eq!(DeviceKind::from_bluez("", Some(0x240404)), DeviceKind::Headset);
        // 0x240418: headphones
        assert_eq!(DeviceKind::from_bluez("", Some(0x240418)), DeviceKind::Headphones);
        // 0x5a020c: phone, smartphone
        assert_eq!(DeviceKind::from_bluez("", Some(0x5a020c)), DeviceKind::Phone);
        // 0x002540: peripheral, keyboard
        assert_eq!(DeviceKind::from_bluez("", Some(0x002540)), DeviceKind::Keyboard);
        // 0x000704: wearable, wrist watch
        assert_eq!(DeviceKind::from_bluez("", Some(0x000704)), DeviceKind::Watch);
        assert_eq!(DeviceKind::from_bluez("", None), DeviceKind::Other);
    }

    #[test]
    fn errors_read_as_words() {
        assert_eq!(friendly("org.bluez.Error.AlreadyExists", ""), "Already paired");
        assert_eq!(
            friendly("org.bluez.Error.Failed", "br-connection-page-timeout"),
            "The device did not answer — is it switched on and nearby?"
        );
        assert_eq!(friendly("org.bluez.Error.Failed", "weird"), "Failed: weird");
        assert_eq!(service_name("0000110B-0000-1000-8000-00805F9B34FB"), "audio playback");
        assert_eq!(service_name("deadbeef"), "a service");
    }
}
