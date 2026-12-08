//! The network: which link carries traffic, and whether there is internet.
//!
//! From NetworkManager over the system bus and the kernel's routing table
//! over netlink (signals and route events, no polling). The spec is ewe's
//! `scripts/net-state.py` + `NetState.qml`, and [`backend::derive`] gives the
//! same answers as net-state.py for the same inputs (its test's scenarios are
//! unit tests here): the bar shows the glyph of the PHYSICAL link that carries
//! traffic (the lowest-metric default route — a cable that is up beats
//! Wi-Fi), muted while there is no internet yet, with a warning dot when the
//! link is up but NetworkManager finds no internet (limited) or a sign-in page
//! (portal); nothing when offline. `unknown` connectivity (not checked) is
//! never shown as a problem. The words for each state live in
//! [`Model::wired_phase`], [`Model::bar_link`] and friends, once.
//!
//! [`backend::derive`]: crate::network

use serde::Serialize;

/// The network as it really is.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Model {
    /// NetworkManager answered.
    pub available: bool,
    /// NetworkManager's verdict for the whole machine.
    pub connectivity: Connectivity,
    /// The device a packet to the internet leaves by (`ip route get`, so
    /// policy routing — a Tailscale exit node, a wg-quick tunnel — counts).
    pub primary: Option<Link>,
    /// The physical link carrying traffic (the bar's glyph); `None` = offline.
    pub uplink: Option<Uplink>,
    /// Every network device NetworkManager knows (`nmcli device status`).
    pub devices: Vec<Device>,
    /// The Wi-Fi device, when the machine has one.
    pub wifi: Option<Wifi>,
    /// Every ethernet port.
    pub wired: Vec<Wired>,
    /// VPNs that are up or coming up (NetworkManager VPNs, WireGuard, Tailscale).
    pub vpns: Vec<Vpn>,
    /// A connection attempt is in flight (a device or a VPN is connecting).
    pub busy: bool,
}

/// NetworkManager's connectivity check.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Connectivity {
    /// Not checked (checks off, or not yet): never shown as a problem.
    #[default]
    Unknown,
    /// No network.
    None,
    /// A network, but no internet behind it.
    Limited,
    /// Behind a sign-in page.
    Portal,
    /// The internet answers.
    Full,
}

impl Connectivity {
    /// NetworkManager's number (`NMConnectivityState`).
    pub fn from_nm(n: i64) -> Connectivity {
        match n {
            1 => Connectivity::None,
            2 => Connectivity::Portal,
            3 => Connectivity::Limited,
            4 => Connectivity::Full,
            _ => Connectivity::Unknown,
        }
    }

    /// Limited, none or a sign-in page: something to say. `Unknown` is not.
    pub fn is_problem(self) -> bool {
        matches!(self, Connectivity::Limited | Connectivity::None | Connectivity::Portal)
    }
}

/// A device and what kind it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Link {
    /// The interface (`enp3s0`, `wlan0`, `tailscale0`).
    pub dev: String,
    /// What kind of link.
    pub kind: LinkKind,
}

/// The link traffic leaves by.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Uplink {
    /// The interface (`enp3s0`, `wlan0`).
    pub dev: String,
    /// What kind of link.
    pub kind: LinkKind,
    /// This device's own connectivity (the better of IPv4 and IPv6).
    pub internet: Connectivity,
}

/// The kind of a link.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum LinkKind {
    /// A cable.
    Wired,
    /// Wi-Fi.
    Wifi,
    /// A mobile modem, or a phone's Bluetooth tethering.
    Cellular,
    /// A VPN or tunnel (WireGuard, tun, ppp).
    Tunnel,
    /// Anything else (loopback, a bridge, a container's veth).
    Other,
}

impl LinkKind {
    /// A physical link the bar shows a glyph for (net-state.py's PHYSICAL).
    pub fn is_physical(self) -> bool {
        matches!(self, LinkKind::Wired | LinkKind::Wifi)
    }
}

/// A device's state, NetworkManager's first word (and, while connecting, the rest).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case", tag = "state", content = "detail")]
pub enum DeviceState {
    /// Up.
    Connected,
    /// Coming up; the detail says which step ("getting IP configuration").
    Connecting(String),
    /// Going down.
    Deactivating,
    /// Not connected.
    Disconnected,
    /// No link (no cable, radio off).
    Unavailable,
    /// NetworkManager doesn't manage it.
    Unmanaged,
    /// The last attempt failed.
    Failed,
    /// NetworkManager doesn't say.
    Unknown,
}

impl DeviceState {
    /// From NetworkManager's `NMDeviceState`, with nmcli's words for the steps.
    pub fn from_nm(n: i64) -> DeviceState {
        match n {
            10 => DeviceState::Unmanaged,
            20 => DeviceState::Unavailable,
            30 => DeviceState::Disconnected,
            40 => DeviceState::Connecting("prepare".into()),
            50 => DeviceState::Connecting("configuring".into()),
            60 => DeviceState::Connecting("need authentication".into()),
            70 => DeviceState::Connecting("getting IP configuration".into()),
            80 => DeviceState::Connecting("checking IP connectivity".into()),
            90 => DeviceState::Connecting("starting secondary connections".into()),
            100 => DeviceState::Connected,
            110 => DeviceState::Deactivating,
            120 => DeviceState::Failed,
            _ => DeviceState::Unknown,
        }
    }

    /// From an active connection's `NMActiveConnectionState`.
    pub fn from_active(n: i64) -> DeviceState {
        match n {
            1 => DeviceState::Connecting(String::new()),
            2 => DeviceState::Connected,
            3 => DeviceState::Deactivating,
            4 => DeviceState::Disconnected,
            _ => DeviceState::Unknown,
        }
    }

    /// Coming up.
    pub fn is_connecting(&self) -> bool {
        matches!(self, DeviceState::Connecting(_))
    }
}

/// A network device (one row of `nmcli device status`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Device {
    /// The interface.
    pub dev: String,
    /// What kind of link.
    pub kind: LinkKind,
    /// NetworkManager's type name (`ethernet`, `wifi`, `tun`, `wireguard`, `loopback` …).
    pub nm_type: String,
    /// Its state.
    pub state: DeviceState,
    /// The connection profile active on it.
    pub connection: Option<String>,
    /// This device's own connectivity (the better of IPv4 and IPv6).
    pub internet: Connectivity,
}

/// The Wi-Fi device.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Wifi {
    /// The interface.
    pub dev: String,
    /// The radio is on (switched on here, and not blocked by a key or rfkill).
    pub enabled: bool,
    /// The device's state.
    pub state: DeviceState,
    /// The network it is on or joining.
    pub ssid: Option<String>,
    /// The connection profile in use (usually the network's name).
    pub connection: Option<String>,
    /// Signal, 0–100.
    pub strength: Option<u8>,
    /// The network asks for a password (WPA/WEP/802.1X).
    pub secure: bool,
    /// The Wi-Fi link's own connectivity.
    pub internet: Connectivity,
}

/// An ethernet port.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Wired {
    /// The interface.
    pub dev: String,
    /// The device's state.
    pub state: DeviceState,
    /// A cable is in and the other end is on.
    pub carrier: bool,
    /// The negotiated speed, Mb/s (only with a carrier).
    pub speed_mbps: Option<u32>,
    /// The fastest mode the port supports (`ethtool`), Mb/s.
    pub max_speed_mbps: Option<u32>,
    /// The fastest mode the other end advertises (`ethtool`), Mb/s.
    pub partner_max_mbps: Option<u32>,
    /// The connection profile in use.
    pub connection: Option<String>,
    /// This port's own connectivity.
    pub internet: Connectivity,
    /// NetworkManager may bring it up by itself (`nmcli device disconnect`
    /// turns this off until `connect` or a re-plug).
    pub autoconnect: bool,
    /// Why it is in its state (`NMDeviceStateReason`; 5 = no address).
    pub reason: u32,
    /// The kernel driver (`igc`, `r8169`).
    pub driver: String,
}

/// What the wired row says, as `NetState.wiredPhase` decides it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum WiredPhase {
    /// NetworkManager doesn't manage the port.
    Unmanaged,
    /// Has an address; `internet` says whether it goes anywhere.
    Connected,
    /// No link (unavailable, or no carrier).
    Unplugged,
    /// A cable is in and NetworkManager is asking for an address (or will
    /// again: failed or disconnected with autoconnect still on — the 45 s
    /// fail and 5-minute block the owner rebooted through).
    Waiting,
    /// A cable is in, but the port was turned off here.
    Off,
}

impl Wired {
    /// What the row says.
    pub fn phase(&self) -> WiredPhase {
        match &self.state {
            DeviceState::Unmanaged => WiredPhase::Unmanaged,
            DeviceState::Connected => WiredPhase::Connected,
            DeviceState::Unavailable => WiredPhase::Unplugged,
            _ if !self.carrier => WiredPhase::Unplugged,
            DeviceState::Connecting(_) => WiredPhase::Waiting,
            _ if self.autoconnect => WiredPhase::Waiting,
            _ => WiredPhase::Off,
        }
    }

    /// "Cable runs at 100 Mb/s": the port can do ≥ 1 Gb/s, runs slower, and
    /// the other end does not say it is itself that slow (a 100 Mb switch is
    /// not a faulty cable; a gigabit link at 100 is two dead pairs).
    pub fn slow(&self) -> bool {
        let (Some(speed), Some(max)) = (self.speed_mbps, self.max_speed_mbps) else { return false };
        if !self.carrier || speed >= 1000 || max < 1000 {
            return false;
        }
        self.partner_max_mbps.is_none_or(|p| p > speed)
    }
}

/// A VPN.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Vpn {
    /// The profile's name.
    pub name: String,
    /// What kind.
    pub kind: VpnKind,
    /// The device it runs on (for a NetworkManager VPN, the device under it).
    pub dev: String,
    /// Its state.
    pub state: DeviceState,
    /// Traffic to the internet goes through it (a full tunnel, an exit node).
    pub carries_traffic: bool,
}

/// The kind of a VPN.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum VpnKind {
    /// WireGuard.
    WireGuard,
    /// OpenVPN.
    OpenVpn,
    /// Tailscale (`tailscale0`).
    Tailscale,
    /// Anything else NetworkManager runs.
    Other,
}

impl Model {
    /// The ethernet port to talk about: the one carrying traffic, else one
    /// that is connected, else one with a cable in, else the first (a dock's
    /// port with nothing plugged in).
    pub fn wired_main(&self) -> Option<&Wired> {
        let w = &self.wired;
        let up = self.uplink.as_ref().map(|u| u.dev.as_str());
        w.iter()
            .find(|p| Some(p.dev.as_str()) == up)
            .or_else(|| w.iter().find(|p| p.state == DeviceState::Connected))
            .or_else(|| w.iter().find(|p| p.carrier))
            .or_else(|| w.first())
    }

    /// The wired row's phase, `None` without a port.
    pub fn wired_phase(&self) -> Option<WiredPhase> {
        self.wired_main().map(Wired::phase)
    }

    /// Online by a link, but NetworkManager finds no internet (limited, none
    /// or a sign-in page).
    pub fn no_internet(&self) -> bool {
        self.uplink.is_some() && self.connectivity.is_problem()
    }

    /// Behind a sign-in page.
    pub fn portal(&self) -> bool {
        self.uplink.is_some() && self.connectivity == Connectivity::Portal
    }

    /// The VPN to blame when the internet is gone (not Tailscale: it has a row
    /// of its own).
    pub fn active_vpn(&self) -> Option<&Vpn> {
        self.vpns.iter().find(|v| v.kind != VpnKind::Tailscale && v.state == DeviceState::Connected)
    }

    /// The bar's glyph: the link that carries traffic; with none yet, a cable
    /// waiting for an address or Wi-Fi joining a network; `None`: nothing.
    pub fn bar_link(&self) -> Option<LinkKind> {
        if let Some(u) = &self.uplink {
            return Some(u.kind);
        }
        if self.wired_phase() == Some(WiredPhase::Waiting) {
            return Some(LinkKind::Wired);
        }
        if self.wifi.as_ref().is_some_and(|w| w.state.is_connecting()) {
            return Some(LinkKind::Wifi);
        }
        None
    }

    /// The bar's glyph is muted: no link yet, or no internet behind it.
    pub fn bar_muted(&self) -> bool {
        self.uplink.is_none() || self.no_internet()
    }

    /// The bar's warning dot.
    pub fn bar_warn(&self) -> bool {
        self.no_internet()
    }
}

/// A nearby Wi-Fi network (Quick settings' list).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AccessPoint {
    /// Its name.
    pub ssid: String,
    /// Signal, 0–100 (the strongest of its access points).
    pub strength: u8,
    /// It asks for a password.
    pub secure: bool,
    /// The one we are on.
    pub active: bool,
    /// A saved connection exists for it: joining needs no password.
    pub saved: bool,
}

#[cfg(feature = "network")]
mod backend;
#[cfg(feature = "network")]
mod rtnl;
#[cfg(feature = "network")]
pub use backend::{
    access_points, check_connectivity, connect_device, connect_wifi, disconnect_device, request_scan, set_vpn,
    set_wifi_enabled, watch, watch_on,
};
