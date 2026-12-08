//! NetworkManager over the system bus + the routing table over netlink.
//!
//! **Freshness.** NetworkManager's signals (the manager, every device, every
//! active connection, the active access point) and the kernel's route and
//! rule events. A burst settles for 150 ms, then one read. No polling: the
//! QML shell ran `nmcli monitor` + a Python helper per event; this is the
//! same answer without either process.
//!
//! **Quiet.** NetworkManager reports things the model does not show: a scan
//! (`LastScan`, `AccessPoints`, access points coming and going), the bit
//! rate it re-reads every few seconds, statistics. Those signals are dropped
//! before they cost a read. The active access point's strength (NM updates it
//! every ~6 s while it moves) is applied from the signal itself, no read.
//!
//! **Same answers as net-state.py.** [`derive`] takes what nmcli, `ip
//! route` and ethtool told the script — here NetworkManager's properties,
//! netlink and ethtool — and decides `primary`, `uplink`, the wired ports,
//! Wi-Fi and the VPNs the same way; the script's test scenarios are this
//! file's tests. `ethtool <dev>` still runs as a process (unprivileged, once
//! per cable and speed, never while idle).

use std::collections::HashMap;
use std::time::Duration;

use futures_lite::StreamExt;
use zbus::Connection;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

use super::{
    AccessPoint, Connectivity, Device, DeviceState, Link, LinkKind, Model, Uplink, Vpn, VpnKind, Wifi, Wired, rtnl,
};
use crate::bus::{self, Bus, PROPS, Props, get_all, owner_rule, p_bool, p_i64, p_str, p_strings, v_bytes, v_i64};
use crate::{Error, Watch, rt, watch::dedup};

const NM: &str = "org.freedesktop.NetworkManager";
const NM_PATH: &str = "/org/freedesktop/NetworkManager";
const DEVICE: &str = "org.freedesktop.NetworkManager.Device";
const WIRED: &str = "org.freedesktop.NetworkManager.Device.Wired";
const WIRELESS: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const AP: &str = "org.freedesktop.NetworkManager.AccessPoint";
const ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";
const SETTINGS: &str = "org.freedesktop.NetworkManager.Settings";
const SETTINGS_PATH: &str = "/org/freedesktop/NetworkManager/Settings";
const CONNECTION: &str = "org.freedesktop.NetworkManager.Settings.Connection";

/// A burst of NetworkManager signals settles this long before one read.
const SETTLE: Duration = Duration::from_millis(150);

// ---- what NetworkManager, the kernel and ethtool said ---------------------

/// NetworkManager's side of a reading.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Nm {
    pub connectivity: Connectivity,
    /// WirelessEnabled and not blocked by rfkill.
    pub wifi_enabled: bool,
    pub devices: Vec<NmDevice>,
    pub active: Vec<NmActive>,
}

/// One device (`nmcli device status` + `device show`).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct NmDevice {
    pub path: String,
    pub dev: String,
    pub ifindex: u32,
    /// nmcli's type name.
    pub nm_type: String,
    /// `NMDeviceState`.
    pub state: i64,
    pub connection: Option<String>,
    pub ip4: Connectivity,
    pub ip6: Connectivity,
    pub autoconnect: bool,
    pub reason: u32,
    pub driver: String,
    pub carrier: Option<bool>,
    pub speed: Option<u32>,
    /// The access point a Wi-Fi device is on or joining.
    pub ap: Option<NmAp>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct NmAp {
    pub path: String,
    pub ssid: String,
    pub strength: u8,
    pub secure: bool,
}

/// One active connection (`nmcli connection show --active`).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct NmActive {
    pub name: String,
    /// The connection type (`802-11-wireless`, `vpn`, `wireguard`, `tun` …).
    pub nm_type: String,
    /// The device it runs on (a NetworkManager VPN: the device under it).
    pub dev: String,
    /// `NMActiveConnectionState`.
    pub state: i64,
    /// A NetworkManager VPN's plugin (`org.freedesktop.NetworkManager.openvpn`).
    pub vpn_service: Option<String>,
}

/// The routing table's side (`ip route show default`, `ip route get`), by name.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Routes {
    /// `(dev, metric)` of the main table's default routes, IPv4 then IPv6.
    pub defaults: Vec<(String, u32)>,
    /// Where a packet to 1.1.1.1 (else 2606:4700:4700::1111) leaves.
    pub primary: Option<String>,
}

/// `(max, partner max)` Mb/s by interface, from ethtool.
pub(crate) type Modes = HashMap<String, (Option<u32>, Option<u32>)>;

/// nmcli's name for a `NMDeviceType`.
pub(crate) fn type_name(n: i64) -> &'static str {
    match n {
        1 => "ethernet",
        2 => "wifi",
        5 => "bt",
        6 => "olpc-mesh",
        7 => "wimax",
        8 => "gsm",
        9 => "infiniband",
        10 => "bond",
        11 => "vlan",
        12 => "adsl",
        13 => "bridge",
        14 => "generic",
        15 => "team",
        16 => "tun",
        17 => "ip-tunnel",
        18 => "macvlan",
        19 => "vxlan",
        20 => "veth",
        21 => "macsec",
        22 => "dummy",
        23 => "ppp",
        24 => "ovs-interface",
        25 => "ovs-port",
        26 => "ovs-bridge",
        27 => "wpan",
        28 => "6lowpan",
        29 => "wireguard",
        30 => "wifi-p2p",
        31 => "vrf",
        32 => "loopback",
        33 => "hsr",
        34 => "ipvlan",
        _ => "unknown",
    }
}

fn kind_of(nm_type: &str) -> LinkKind {
    match nm_type {
        "ethernet" => LinkKind::Wired,
        "wifi" => LinkKind::Wifi,
        "gsm" | "bt" | "cdma" => LinkKind::Cellular,
        "tun" | "wireguard" | "ppp" | "ip-tunnel" => LinkKind::Tunnel,
        _ => LinkKind::Other,
    }
}

/// The model from one reading. net-state.py's `main()`, line for line where
/// it decides something.
pub(crate) fn derive(nm: Option<&Nm>, routes: &Routes, modes: &Modes) -> Model {
    let Some(nm) = nm else { return Model::default() };
    let types: HashMap<&str, &str> = nm.devices.iter().map(|d| (d.dev.as_str(), d.nm_type.as_str())).collect();
    let internet = |d: &NmDevice| d.ip4.max(d.ip6);
    let devices: Vec<Device> = nm
        .devices
        .iter()
        .map(|d| Device {
            dev: d.dev.clone(),
            kind: kind_of(&d.nm_type),
            nm_type: d.nm_type.clone(),
            state: DeviceState::from_nm(d.state),
            connection: d.connection.clone(),
            internet: internet(d),
        })
        .collect();

    let pdev = routes.primary.clone().filter(|d| !d.is_empty());
    let primary =
        pdev.as_ref().map(|d| Link { dev: d.clone(), kind: kind_of(types.get(d.as_str()).copied().unwrap_or("")) });
    let physical = |dev: &str| kind_of(types.get(dev).copied().unwrap_or("")).is_physical();
    let mut phys: Vec<(u32, &str)> =
        routes.defaults.iter().filter(|(d, _)| physical(d)).map(|(d, m)| (*m, d.as_str())).collect();
    phys.sort();
    let uplink_dev = phys
        .first()
        .map(|(_, d)| (*d).to_owned())
        .or_else(|| primary.as_ref().filter(|p| p.kind.is_physical()).map(|p| p.dev.clone()));
    let uplink = uplink_dev.map(|dev| {
        let d = nm.devices.iter().find(|d| d.dev == dev);
        Uplink {
            kind: kind_of(types.get(dev.as_str()).copied().unwrap_or("")),
            internet: d.map(internet).unwrap_or_default(),
            dev,
        }
    });

    let wired = nm
        .devices
        .iter()
        .filter(|d| d.nm_type == "ethernet")
        .map(|d| {
            let carrier = d.carrier.unwrap_or(false);
            let (max, partner) =
                if carrier { modes.get(&d.dev).copied().unwrap_or((None, None)) } else { (None, None) };
            Wired {
                dev: d.dev.clone(),
                state: DeviceState::from_nm(d.state),
                carrier,
                speed_mbps: d.speed.filter(|s| carrier && *s > 0),
                max_speed_mbps: max,
                partner_max_mbps: partner,
                connection: d.connection.clone(),
                internet: internet(d),
                autoconnect: d.autoconnect,
                reason: d.reason,
                driver: d.driver.clone(),
            }
        })
        .collect();

    let wifi = nm.devices.iter().find(|d| d.nm_type == "wifi").map(|d| Wifi {
        dev: d.dev.clone(),
        enabled: nm.wifi_enabled,
        state: DeviceState::from_nm(d.state),
        ssid: d.ap.as_ref().map(|a| a.ssid.clone()).filter(|s| !s.is_empty()),
        connection: d.connection.clone(),
        strength: d.ap.as_ref().map(|a| a.strength),
        secure: d.ap.as_ref().is_some_and(|a| a.secure),
        internet: internet(d),
    });

    let vpns = nm
        .active
        .iter()
        .filter(|a| matches!(a.nm_type.as_str(), "vpn" | "wireguard" | "tun"))
        .map(|a| {
            let tailscale = a.dev.starts_with("tailscale") || a.name.starts_with("tailscale");
            let carries = pdev
                .as_deref()
                .is_some_and(|p| a.dev == p || (a.nm_type == "vpn" && !physical(p) && !p.starts_with("tailscale")));
            Vpn {
                name: a.name.clone(),
                kind: if tailscale {
                    VpnKind::Tailscale
                } else if a.nm_type == "wireguard" {
                    VpnKind::WireGuard
                } else if a.vpn_service.as_deref().is_some_and(|s| s.contains("openvpn")) {
                    VpnKind::OpenVpn
                } else {
                    VpnKind::Other
                },
                dev: a.dev.clone(),
                state: DeviceState::from_active(a.state),
                carries_traffic: carries,
            }
        })
        .collect();

    let busy = nm.devices.iter().any(|d| (40..=90).contains(&d.state)) || nm.active.iter().any(|a| a.state == 1);
    Model { available: true, connectivity: nm.connectivity, primary, uplink, devices, wifi, wired, vpns, busy }
}

/// `(max, partner max)` Mb/s from `ethtool <dev>`'s output: the fastest of
/// "Supported link modes" and of "Link partner advertised link modes".
pub(crate) fn ethtool_modes(out: &str) -> (Option<u32>, Option<u32>) {
    let mut blocks: Vec<(String, Vec<String>)> = Vec::new();
    for line in out.lines() {
        let s = line.trim();
        if s.is_empty() {
            continue;
        }
        match s.split_once(':') {
            Some((k, v)) => blocks.push((k.trim().to_owned(), vec![v.trim().to_owned()])),
            None => {
                if let Some(last) = blocks.last_mut() {
                    last.1.push(s.to_owned());
                }
            }
        }
    }
    let fastest = |key: &str| {
        let text = blocks.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v.join(" "))?;
        let mut best = None;
        let mut rest = text.as_str();
        while let Some(i) = rest.find("base") {
            let digits: String = rest[..i].chars().rev().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(n) = digits.chars().rev().collect::<String>().parse::<u32>() {
                best = best.max(Some(n));
            }
            rest = &rest[i + 4..];
        }
        best
    };
    (fastest("Supported link modes"), fastest("Link partner advertised link modes"))
}

fn run_ethtool(dev: &str) -> (Option<u32>, Option<u32>) {
    let Some(ethtool) = rt::which("ethtool") else { return (None, None) };
    let out = std::process::Command::new(ethtool)
        .arg(dev)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output();
    match out {
        Ok(o) => ethtool_modes(&String::from_utf8_lossy(&o.stdout)),
        Err(_) => (None, None),
    }
}

// ---- reading NetworkManager ---------------------------------------------

fn connectivity(p: &Props, key: &str) -> Connectivity {
    Connectivity::from_nm(p_i64(p, key).unwrap_or(0))
}

fn struct_field(v: Option<&OwnedValue>, i: usize) -> Option<i64> {
    match v.map(|v| &**v) {
        Some(Value::Structure(s)) => s.fields().get(i).and_then(v_i64),
        _ => None,
    }
}

async fn read_ap(conn: &Connection, path: &str) -> Option<NmAp> {
    if path.len() <= 1 {
        return None;
    }
    let p = get_all(conn, NM, path, AP).await?;
    let ssid =
        p.get("Ssid").and_then(|v| v_bytes(v)).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    let secure = p_i64(&p, "Flags").unwrap_or(0) & 1 != 0
        || p_i64(&p, "WpaFlags").unwrap_or(0) != 0
        || p_i64(&p, "RsnFlags").unwrap_or(0) != 0;
    Some(NmAp { path: path.to_owned(), ssid, strength: p_i64(&p, "Strength").unwrap_or(0).clamp(0, 100) as u8, secure })
}

async fn active_name(conn: &Connection, path: &str) -> Option<String> {
    if path.len() <= 1 {
        return None;
    }
    get_all(conn, NM, path, ACTIVE).await.and_then(|p| p_str(&p, "Id"))
}

/// Everything the model needs from NetworkManager; `None`: not running.
pub(crate) async fn read_nm(conn: &Connection) -> Option<Nm> {
    let root = get_all(conn, NM, NM_PATH, NM).await?;
    let mut nm = Nm {
        connectivity: connectivity(&root, "Connectivity"),
        wifi_enabled: p_bool(&root, "WirelessEnabled").unwrap_or(false)
            && p_bool(&root, "WirelessHardwareEnabled").unwrap_or(true),
        ..Nm::default()
    };
    for path in p_strings(&root, "Devices") {
        let Some(p) = get_all(conn, NM, &path, DEVICE).await else { continue };
        let nm_type = type_name(p_i64(&p, "DeviceType").unwrap_or(0)).to_owned();
        let connection = match p_str(&p, "ActiveConnection") {
            Some(a) => active_name(conn, &a).await,
            None => None,
        };
        let mut d = NmDevice {
            dev: p_str(&p, "Interface").unwrap_or_default(),
            ifindex: p_i64(&p, "Ifindex").unwrap_or(0) as u32,
            state: p_i64(&p, "State").unwrap_or(0),
            connection,
            ip4: connectivity(&p, "Ip4Connectivity"),
            ip6: connectivity(&p, "Ip6Connectivity"),
            autoconnect: p_bool(&p, "Autoconnect").unwrap_or(true),
            reason: struct_field(p.get("StateReason"), 1).unwrap_or(0) as u32,
            driver: p_str(&p, "Driver").unwrap_or_default(),
            path: path.clone(),
            nm_type,
            ..NmDevice::default()
        };
        if d.nm_type == "ethernet"
            && let Some(w) = get_all(conn, NM, &path, WIRED).await
        {
            d.carrier = p_bool(&w, "Carrier");
            d.speed = p_i64(&w, "Speed").map(|s| s.max(0) as u32);
        }
        if d.nm_type == "wifi"
            && let Some(w) = get_all(conn, NM, &path, WIRELESS).await
            && let Some(ap) = p_str(&w, "ActiveAccessPoint")
        {
            d.ap = read_ap(conn, &ap).await;
        }
        nm.devices.push(d);
    }
    for path in p_strings(&root, "ActiveConnections") {
        let Some(p) = get_all(conn, NM, &path, ACTIVE).await else { continue };
        let devs = p_strings(&p, "Devices");
        let dev = devs.first().and_then(|dp| nm.devices.iter().find(|d| &d.path == dp)).map(|d| d.dev.clone());
        let nm_type = p_str(&p, "Type").unwrap_or_default();
        let vpn_service = if nm_type == "vpn" {
            match p_str(&p, "Connection") {
                Some(c) => settings(conn, &c).await.and_then(|s| s.get("vpn").and_then(|v| p_str(v, "service-type"))),
                None => None,
            }
        } else {
            None
        };
        nm.active.push(NmActive {
            name: p_str(&p, "Id").unwrap_or_default(),
            nm_type,
            dev: dev.unwrap_or_default(),
            state: p_i64(&p, "State").unwrap_or(0),
            vpn_service,
        });
    }
    Some(nm)
}

async fn settings(conn: &Connection, path: &str) -> Option<HashMap<String, Props>> {
    conn.call_method(Some(NM), path, Some(CONNECTION), "GetSettings", &())
        .await
        .ok()?
        .body()
        .deserialize::<HashMap<String, Props>>()
        .ok()
}

/// The routing table, by name (NetworkManager's devices first, else the kernel's).
pub(crate) fn read_routes(nm: Option<&Nm>) -> Routes {
    let name = |i: u32| {
        nm.and_then(|n| n.devices.iter().find(|d| d.ifindex == i && i > 0).map(|d| d.dev.clone()))
            .or_else(|| rtnl::ifname(i))
            .unwrap_or_default()
    };
    Routes {
        defaults: rtnl::default_routes()
            .into_iter()
            .map(|r| (name(r.ifindex), r.metric))
            .filter(|(d, _)| !d.is_empty())
            .collect(),
        primary: rtnl::route_get().map(name).filter(|d| !d.is_empty()),
    }
}

/// Runs ethtool for cables that came up or changed speed since last time.
fn refresh_modes(nm: Option<&Nm>, modes: &mut Modes, seen: &mut HashMap<String, Option<u32>>) {
    let Some(nm) = nm else { return };
    for d in nm.devices.iter().filter(|d| d.nm_type == "ethernet") {
        if d.carrier != Some(true) {
            seen.remove(&d.dev);
            modes.remove(&d.dev);
            continue;
        }
        if seen.get(&d.dev) != Some(&d.speed) {
            seen.insert(d.dev.clone(), d.speed);
            modes.insert(d.dev.clone(), run_ethtool(&d.dev));
        }
    }
}

/// Signals that change nothing the model shows: a scan, the bit rate,
/// statistics, the list of nearby networks.
fn worth_a_read(m: &zbus::Message) -> bool {
    let (iface, member) = bus::member(m);
    if iface == WIRELESS {
        return false; // AccessPointAdded / AccessPointRemoved
    }
    if iface != PROPS || member != "PropertiesChanged" {
        return true;
    }
    let Ok((changed_iface, changed, invalidated)) = m.body().deserialize::<(String, Props, Vec<String>)>() else {
        return true;
    };
    let quiet: &[&str] = match changed_iface.as_str() {
        WIRELESS => &["LastScan", "AccessPoints", "Bitrate"],
        "org.freedesktop.NetworkManager.Device.Statistics" => return false,
        DEVICE => &["AvailableConnections", "LldpNeighbors"],
        _ => &[],
    };
    !(invalidated.is_empty() && changed.keys().all(|k| quiet.contains(&k.as_str())))
}

/// The active access point's new strength, from its PropertiesChanged.
fn strength_of(m: &zbus::Message) -> Option<u8> {
    let (_, changed, _) = m.body().deserialize::<(String, Props, Vec<String>)>().ok()?;
    p_i64(&changed, "Strength").map(|s| s.clamp(0, 100) as u8)
}

async fn ap_stream(conn: &Connection, nm: Option<&Nm>) -> Option<(String, zbus::MessageStream)> {
    let path = nm?.devices.iter().find_map(|d| d.ap.as_ref().map(|a| a.path.clone()))?;
    let rule = bus::signal_rule(NM, PROPS, Some("PropertiesChanged"), Some(&path));
    let rule = zbus::MatchRule::try_from(rule.as_str()).ok()?;
    let s = zbus::MessageStream::for_match_rule(rule, conn, Some(16)).await.ok()?;
    Some((path, s))
}

/// Watch the network on the system bus: the whole model now and on every change.
pub fn watch(emit: impl Fn(Model) + Send + Sync + 'static) -> Watch {
    watch_on(Bus::System, emit)
}

/// [`watch`] on another bus (tests: a private one; the routing table is
/// still this machine's).
pub fn watch_on(bus: Bus, emit: impl Fn(Model) + Send + Sync + 'static) -> Watch {
    let emit = dedup(emit);
    rt::spawn("network", move |stop| {
        let e = emit.clone();
        let ran = rt::block_on(&stop, async move {
            let Ok(conn) = bus::connect(&bus).await else { return };
            bus::drive(&conn, run(&conn, &e)).await
        });
        if ran.is_some() {
            emit(Model::default());
        }
    })
}

enum Wake {
    Signal(Option<zbus::Message>),
    Routes,
    Strength(Option<zbus::Message>),
}

async fn run(conn: &Connection, emit: &crate::Emit<Model>) {
    let ns = |n: &str| format!("type='signal',sender='{NM}',path_namespace='{NM_PATH}/{n}'");
    let rules = vec![
        format!("type='signal',sender='{NM}',path='{NM_PATH}'"),
        ns("Devices"),
        ns("ActiveConnection"),
        owner_rule(NM),
    ];
    let Ok(mut signals) = bus::signals(conn, &rules).await else { return };
    let routes_fd = rtnl::events().ok().and_then(|fd| async_io::Async::new(fd).ok());

    let mut modes = Modes::new();
    let mut seen = HashMap::new();
    let mut nm = read_nm(conn).await;
    refresh_modes(nm.as_ref(), &mut modes, &mut seen);
    let mut routes = read_routes(nm.as_ref());
    // subscribed before the first model goes out: no strength change is lost
    let mut ap = ap_stream(conn, nm.as_ref()).await;
    emit(derive(nm.as_ref(), &routes, &modes));

    loop {
        let wake = futures_lite::future::or(async { Wake::Signal(signals.next().await) }, async {
            futures_lite::future::or(
                async {
                    match &routes_fd {
                        Some(fd) => {
                            let _ = fd.readable().await;
                            Wake::Routes
                        }
                        None => std::future::pending().await,
                    }
                },
                async {
                    match &mut ap {
                        Some((_, s)) => Wake::Strength(s.next().await.and_then(|m| m.ok())),
                        None => std::future::pending().await,
                    }
                },
            )
            .await
        })
        .await;
        match wake {
            Wake::Signal(None) => return,
            Wake::Signal(Some(m)) => {
                if !worth_a_read(&m) {
                    continue;
                }
                if !bus::settle(&mut signals, SETTLE).await {
                    return;
                }
                nm = read_nm(conn).await;
                refresh_modes(nm.as_ref(), &mut modes, &mut seen);
                routes = read_routes(nm.as_ref());
                let path =
                    nm.as_ref().and_then(|n| n.devices.iter().find_map(|d| d.ap.as_ref().map(|a| a.path.clone())));
                if ap.as_ref().map(|(p, _)| p) != path.as_ref() {
                    ap = ap_stream(conn, nm.as_ref()).await;
                }
            }
            Wake::Routes => {
                let Some(fd) = &routes_fd else { continue };
                if !rtnl::drain(fd.get_ref()) {
                    continue;
                }
                // a route change comes with its siblings: settle, then read
                async_io::Timer::after(Duration::from_millis(100)).await;
                rtnl::drain(fd.get_ref());
                routes = read_routes(nm.as_ref());
            }
            Wake::Strength(None) => ap = None,
            Wake::Strength(Some(m)) => {
                let Some(s) = strength_of(&m) else { continue };
                let Some(n) = nm.as_mut() else { continue };
                for a in n.devices.iter_mut().filter_map(|d| d.ap.as_mut()) {
                    a.strength = s;
                }
            }
        }
        emit(derive(nm.as_ref(), &routes, &modes));
    }
}

// ---- actions -------------------------------------------------------------

fn root() -> ObjectPath<'static> {
    ObjectPath::from_static_str_unchecked("/")
}

fn opath(p: &str) -> Result<ObjectPath<'static>, Error> {
    ObjectPath::try_from(p.to_owned()).map_err(|_| Error::invalid(format!("not an object path: {p}")))
}

async fn device_path(conn: &Connection, dev: &str) -> Result<String, Error> {
    let nm = read_nm(conn).await.ok_or_else(|| Error::unavailable("NetworkManager is not running"))?;
    nm.devices
        .into_iter()
        .find(|d| d.dev == dev)
        .map(|d| d.path)
        .ok_or_else(|| Error::invalid(format!("no network device {dev}")))
}

/// Turns Wi-Fi on or off (`nmcli radio wifi on|off`).
pub fn set_wifi_enabled(bus: &Bus, on: bool) -> Result<(), Error> {
    bus::call(bus, async |conn| bus::set_prop(&conn, NM, NM_PATH, NM, "WirelessEnabled", Value::Bool(on)).await)
}

/// Asks every Wi-Fi device to look for networks now.
pub fn request_scan(bus: &Bus) -> Result<(), Error> {
    bus::call(bus, async |conn| {
        let nm = read_nm(&conn).await.ok_or_else(|| Error::unavailable("NetworkManager is not running"))?;
        for d in nm.devices.iter().filter(|d| d.nm_type == "wifi") {
            let opts: HashMap<&str, Value<'_>> = HashMap::new();
            conn.call_method(Some(NM), d.path.as_str(), Some(WIRELESS), "RequestScan", &(opts,)).await?;
        }
        Ok(())
    })
}

/// Asks NetworkManager to check connectivity now (it otherwise re-checks
/// every 5 minutes); the watcher sees the answer. Quick settings does this
/// when it opens.
pub fn check_connectivity(bus: &Bus) -> Result<Connectivity, Error> {
    bus::call(bus, async |conn| {
        let reply = conn.call_method(Some(NM), NM_PATH, Some(NM), "CheckConnectivity", &()).await?;
        Ok(Connectivity::from_nm(reply.body().deserialize::<u32>().unwrap_or(0) as i64))
    })
}

/// `nmcli device connect DEV`: activates the port's best connection again —
/// ONE call, which also starts a fresh DHCP attempt and lifts
/// NetworkManager's autoconnect block (NetState.reconnectWired).
pub fn connect_device(bus: &Bus, dev: &str) -> Result<(), Error> {
    bus::call(bus, async |conn| {
        let path = opath(&device_path(&conn, dev).await?)?;
        conn.call_method(Some(NM), NM_PATH, Some(NM), "ActivateConnection", &(root(), path, root())).await?;
        Ok(())
    })
}

/// `nmcli device disconnect DEV`: drops the link and stops autoconnect on it
/// until `connect_device` or a re-plug (the Wired switch's off).
pub fn disconnect_device(bus: &Bus, dev: &str) -> Result<(), Error> {
    bus::call(bus, async |conn| {
        let path = device_path(&conn, dev).await?;
        conn.call_method(Some(NM), path.as_str(), Some(DEVICE), "Disconnect", &()).await?;
        Ok(())
    })
}

/// The SSIDs of the saved Wi-Fi connections, by connection path.
async fn saved_wifi(conn: &Connection) -> HashMap<String, String> {
    let mut saved = HashMap::new();
    let Ok(reply) = conn.call_method(Some(NM), SETTINGS_PATH, Some(SETTINGS), "ListConnections", &()).await else {
        return saved;
    };
    for c in reply.body().deserialize::<Vec<OwnedObjectPath>>().unwrap_or_default() {
        let Some(s) = settings(conn, c.as_str()).await else { continue };
        if let Some(ssid) = s.get("802-11-wireless").and_then(|w| w.get("ssid")).and_then(|v| v_bytes(v)) {
            let ssid = String::from_utf8_lossy(&ssid).into_owned();
            if !ssid.is_empty() {
                saved.entry(ssid).or_insert_with(|| c.to_string());
            }
        }
    }
    saved
}

/// Nearby Wi-Fi networks: the active one first, then the strongest; one per
/// name (the strongest of its access points); hidden networks left out.
pub fn access_points(bus: &Bus) -> Result<Vec<AccessPoint>, Error> {
    bus::call(bus, async |conn| {
        let nm = read_nm(&conn).await.ok_or_else(|| Error::unavailable("NetworkManager is not running"))?;
        let saved = saved_wifi(&conn).await;
        let mut aps = Vec::new();
        for d in nm.devices.iter().filter(|d| d.nm_type == "wifi") {
            let reply = conn.call_method(Some(NM), d.path.as_str(), Some(WIRELESS), "GetAllAccessPoints", &()).await?;
            for p in reply.body().deserialize::<Vec<OwnedObjectPath>>().unwrap_or_default() {
                if let Some(a) = read_ap(&conn, p.as_str()).await {
                    aps.push(AccessPoint {
                        active: d.ap.as_ref().is_some_and(|x| x.path == a.path),
                        saved: saved.contains_key(&a.ssid),
                        ssid: a.ssid,
                        strength: a.strength,
                        secure: a.secure,
                    });
                }
            }
        }
        Ok(sort_access_points(aps))
    })
}

/// Active first, then the strongest, one per SSID, hidden ones dropped.
pub(crate) fn sort_access_points(mut aps: Vec<AccessPoint>) -> Vec<AccessPoint> {
    aps.retain(|a| !a.ssid.is_empty());
    aps.sort_by(|a, b| b.active.cmp(&a.active).then(b.strength.cmp(&a.strength)).then_with(|| a.ssid.cmp(&b.ssid)));
    let mut seen = std::collections::HashSet::new();
    aps.retain(|a| seen.insert(a.ssid.clone()));
    aps
}

/// Joins a Wi-Fi network: its saved connection, else a new one (WPA-PSK
/// with `password`, open without).
pub fn connect_wifi(bus: &Bus, ssid: &str, password: Option<&str>) -> Result<(), Error> {
    bus::call(bus, async |conn| {
        let nm = read_nm(&conn).await.ok_or_else(|| Error::unavailable("NetworkManager is not running"))?;
        let dev = nm.devices.iter().find(|d| d.nm_type == "wifi").ok_or_else(|| Error::invalid("no Wi-Fi device"))?;
        let saved = saved_wifi(&conn).await;
        if let (Some(c), None) = (saved.get(ssid), password) {
            conn.call_method(
                Some(NM),
                NM_PATH,
                Some(NM),
                "ActivateConnection",
                &(opath(c)?, opath(&dev.path)?, root()),
            )
            .await?;
            return Ok(());
        }
        let mut wifi: HashMap<&str, Value<'_>> = HashMap::new();
        wifi.insert("ssid", Value::from(ssid.as_bytes().to_vec()));
        let mut settings: HashMap<&str, HashMap<&str, Value<'_>>> = HashMap::new();
        settings.insert("802-11-wireless", wifi);
        if let Some(pw) = password {
            let mut sec: HashMap<&str, Value<'_>> = HashMap::new();
            sec.insert("key-mgmt", Value::from("wpa-psk"));
            sec.insert("psk", Value::from(pw));
            settings.insert("802-11-wireless-security", sec);
        }
        conn.call_method(
            Some(NM),
            NM_PATH,
            Some(NM),
            "AddAndActivateConnection",
            &(settings, opath(&dev.path)?, root()),
        )
        .await?;
        Ok(())
    })
}

/// Brings a VPN profile up or down by its name.
pub fn set_vpn(bus: &Bus, name: &str, on: bool) -> Result<(), Error> {
    bus::call(bus, async |conn| {
        let root_props =
            get_all(&conn, NM, NM_PATH, NM).await.ok_or_else(|| Error::unavailable("NetworkManager is not running"))?;
        if !on {
            for a in p_strings(&root_props, "ActiveConnections") {
                if active_name(&conn, &a).await.as_deref() == Some(name) {
                    conn.call_method(Some(NM), NM_PATH, Some(NM), "DeactivateConnection", &(opath(&a)?,)).await?;
                    return Ok(());
                }
            }
            return Ok(());
        }
        let reply = conn.call_method(Some(NM), SETTINGS_PATH, Some(SETTINGS), "ListConnections", &()).await?;
        for c in reply.body().deserialize::<Vec<OwnedObjectPath>>().unwrap_or_default() {
            let Some(s) = settings(&conn, c.as_str()).await else { continue };
            if s.get("connection").and_then(|x| p_str(x, "id")).as_deref() == Some(name) {
                conn.call_method(
                    Some(NM),
                    NM_PATH,
                    Some(NM),
                    "ActivateConnection",
                    &(opath(c.as_str())?, root(), root()),
                )
                .await?;
                return Ok(());
            }
        }
        Err(Error::invalid(format!("no connection called {name}")))
    })
}

#[cfg(test)]
mod tests {
    use super::super::WiredPhase;
    use super::*;

    // ewe/tests/ewe-netstate-test.sh's scenarios, as NetworkManager, the
    // routing table and ethtool would state them.

    const ETHTOOL: &str = "Settings for enp3s0:\n\tSupported ports: [ TP ]\n\tSupported link modes:   10baseT/Half 10baseT/Full\n\t                        100baseT/Half 100baseT/Full\n\t                        1000baseT/Full\n\t                        2500baseT/Full\n\tSupported pause frame use: Symmetric\n\tAdvertised link modes:  10baseT/Half 10baseT/Full\n\t                        100baseT/Half 100baseT/Full\n\tLink partner advertised link modes:  10baseT/Half 10baseT/Full\n\t                                     100baseT/Half 100baseT/Full\n\t                                     1000baseT/Full\n\tSpeed: 100Mb/s\n\tDuplex: Full\n";

    fn dev(dev: &str, ty: &str, state: i64, ip4: Connectivity, ip6: Connectivity, conn: &str) -> NmDevice {
        NmDevice {
            path: format!("/dev/{dev}"),
            dev: dev.into(),
            nm_type: ty.into(),
            state,
            ip4,
            ip6,
            connection: (!conn.is_empty()).then(|| conn.into()),
            autoconnect: true,
            ..NmDevice::default()
        }
    }

    fn enp(state: i64, ip4: Connectivity, ip6: Connectivity) -> NmDevice {
        NmDevice {
            carrier: Some(true),
            speed: Some(100),
            reason: 5,
            driver: "igc".into(),
            ..dev("enp3s0", "ethernet", state, ip4, ip6, "Wired connection 1")
        }
    }

    fn active(name: &str, ty: &str, dev: &str) -> NmActive {
        NmActive { name: name.into(), nm_type: ty.into(), dev: dev.into(), state: 2, vpn_service: None }
    }

    fn modes() -> Modes {
        Modes::from([("enp3s0".to_owned(), ethtool_modes(ETHTOOL))])
    }

    use Connectivity::{Full, Limited, None as NoNet, Unknown};

    fn waiting() -> (Nm, Routes) {
        let nm = Nm {
            connectivity: Full,
            wifi_enabled: true,
            devices: vec![
                dev("wlo1", "wifi", 100, Full, Full, "Café: 5G"),
                enp(70, NoNet, NoNet),
                dev("lo", "loopback", 100, Unknown, Unknown, "lo"),
            ],
            active: vec![active("Café: 5G", "802-11-wireless", "wlo1")],
        };
        (nm, Routes { defaults: vec![("wlo1".into(), 600)], primary: Some("wlo1".into()) })
    }

    #[test]
    fn waiting_for_an_address_with_the_cable_in() {
        let (nm, routes) = waiting();
        let m = derive(Some(&nm), &routes, &modes());
        assert!(m.available);
        assert_eq!(m.connectivity, Full);
        assert_eq!(m.primary, Some(Link { dev: "wlo1".into(), kind: LinkKind::Wifi }));
        assert_eq!(m.uplink.as_ref().map(|u| (u.dev.as_str(), u.kind)), Some(("wlo1", LinkKind::Wifi)));
        let w = &m.wired[0];
        assert_eq!(w.state, DeviceState::Connecting("getting IP configuration".into()));
        assert!(w.carrier);
        assert_eq!((w.speed_mbps, w.max_speed_mbps, w.partner_max_mbps), (Some(100), Some(2500), Some(1000)));
        assert_eq!((w.autoconnect, w.reason, w.driver.as_str()), (true, 5, "igc"));
        assert_eq!(m.wifi.as_ref().and_then(|w| w.connection.as_deref()), Some("Café: 5G"));
        assert!(m.vpns.is_empty());
        // NetState's words
        assert_eq!(m.wired_phase(), Some(WiredPhase::Waiting));
        assert!(w.slow(), "a 2.5 Gb port at 100 with a gigabit partner: the cable");
        assert_eq!(m.bar_link(), Some(LinkKind::Wifi));
        assert!(!m.bar_muted() && !m.bar_warn());
        assert!(m.busy);
    }

    #[test]
    fn without_ethtool_what_the_port_can_do_is_unknown() {
        let (nm, routes) = waiting();
        let m = derive(Some(&nm), &routes, &Modes::new());
        assert_eq!((m.wired[0].speed_mbps, m.wired[0].max_speed_mbps), (Some(100), None));
        assert!(!m.wired[0].slow());
    }

    #[test]
    fn a_cable_that_is_the_default_route_beats_wifi() {
        let nm = Nm {
            connectivity: Full,
            wifi_enabled: true,
            devices: vec![enp(100, Limited, Full), dev("wlo1", "wifi", 100, Full, Full, "786  ")],
            active: vec![],
        };
        let routes =
            Routes { defaults: vec![("wlo1".into(), 600), ("enp3s0".into(), 100)], primary: Some("enp3s0".into()) };
        let m = derive(Some(&nm), &routes, &modes());
        assert_eq!(m.primary.as_ref().map(|p| p.kind), Some(LinkKind::Wired));
        assert_eq!(m.uplink.as_ref().map(|u| (u.dev.as_str(), u.kind)), Some(("enp3s0", LinkKind::Wired)));
        assert_eq!(m.wired[0].internet, Full, "the better of IPv4 (limited) and IPv6 (full)");
        assert_eq!(m.wifi.as_ref().and_then(|w| w.connection.as_deref()), Some("786  "), "trailing spaces survive");
        assert_eq!(m.bar_link(), Some(LinkKind::Wired));
    }

    #[test]
    fn a_vpn_carries_traffic_and_tailscale_is_marked() {
        let nm = Nm {
            connectivity: Limited,
            wifi_enabled: true,
            devices: vec![
                dev("wlo1", "wifi", 100, Full, Full, "home"),
                dev("ppp0", "ppp", 100, Limited, Unknown, "ppp0"),
                dev("tailscale0", "tun", 100, Limited, Limited, "tailscale0"),
            ],
            active: vec![
                active("home", "802-11-wireless", "wlo1"),
                NmActive {
                    vpn_service: Some("org.freedesktop.NetworkManager.openvpn".into()),
                    ..active("Work: VPN", "vpn", "wlo1")
                },
                active("tailscale0", "tun", "tailscale0"),
            ],
        };
        let routes = Routes { defaults: vec![("ppp0".into(), 50), ("wlo1".into(), 600)], primary: Some("ppp0".into()) };
        let m = derive(Some(&nm), &routes, &Modes::new());
        assert_eq!(m.primary.as_ref().map(|p| p.dev.as_str()), Some("ppp0"));
        assert_eq!(m.uplink.as_ref().map(|u| u.dev.as_str()), Some("wlo1"), "ppp0 is not a physical link");
        assert_eq!(m.connectivity, Limited);
        let v: Vec<(&str, bool, VpnKind)> =
            m.vpns.iter().map(|v| (v.name.as_str(), v.carries_traffic, v.kind)).collect();
        assert_eq!(v, [("Work: VPN", true, VpnKind::OpenVpn), ("tailscale0", false, VpnKind::Tailscale)]);
        assert!(m.no_internet() && m.bar_muted() && m.bar_warn());
        assert_eq!(m.active_vpn().map(|v| v.name.as_str()), Some("Work: VPN"));
    }

    #[test]
    fn networkmanager_down_is_unavailable() {
        assert_eq!(derive(None, &Routes::default(), &Modes::new()), Model::default());
    }

    #[test]
    fn unplugged_off_and_waiting() {
        let mut nm = Nm { connectivity: NoNet, devices: vec![enp(20, NoNet, NoNet)], ..Nm::default() };
        nm.devices[0].carrier = Some(false);
        let m = derive(Some(&nm), &Routes::default(), &Modes::new());
        assert_eq!(m.wired_phase(), Some(WiredPhase::Unplugged));
        assert_eq!(m.bar_link(), None);
        nm.devices[0].state = 30;
        nm.devices[0].carrier = Some(true);
        nm.devices[0].autoconnect = false;
        let m = derive(Some(&nm), &Routes::default(), &Modes::new());
        assert_eq!(m.wired_phase(), Some(WiredPhase::Off));
        nm.devices[0].autoconnect = true;
        let m = derive(Some(&nm), &Routes::default(), &Modes::new());
        assert_eq!(m.wired_phase(), Some(WiredPhase::Waiting));
        assert_eq!(m.bar_link(), Some(LinkKind::Wired));
        assert!(m.bar_muted() && !m.bar_warn(), "no link yet: muted, no warning");
    }

    #[test]
    fn ethtool_without_a_partner_or_modes() {
        assert_eq!(ethtool_modes(""), (None, None));
        assert_eq!(ethtool_modes("Settings for x:\n\tSupported link modes:   Not reported\n"), (None, None));
        assert_eq!(ethtool_modes("\tSupported link modes:   10000baseT/Full 1000baseT/Full\n"), (Some(10000), None));
    }

    #[test]
    fn access_points_sort_and_dedup() {
        let ap = |ssid: &str, strength: u8, active: bool| AccessPoint {
            ssid: ssid.into(),
            strength,
            secure: true,
            active,
            saved: false,
        };
        let got = sort_access_points(vec![
            ap("b", 40, false),
            ap("a", 90, false),
            ap("b", 70, false),
            ap("c", 20, true),
            ap("", 99, false),
        ]);
        let names: Vec<(&str, u8)> = got.iter().map(|a| (a.ssid.as_str(), a.strength)).collect();
        assert_eq!(names, [("c", 20), ("a", 90), ("b", 70)]);
    }
}
