//! The system-bus models against FAKE services on a PRIVATE bus: power,
//! network, the login session, Bluetooth. Never the person's buses — the
//! watchers are pointed at the private bus with `watch_on(Bus::Session, …)`
//! and the fakes own the daemons' names there:
//!
//! ```sh
//! EWE_SYSTEM_PRIVATE_BUS=1 dbus-run-session -- cargo test -p ewe-system --test bus_core -- --ignored --test-threads=1
//! ```
#![cfg(all(feature = "power", feature = "network", feature = "session", feature = "bluetooth"))]

mod common;

use std::time::Duration;

use common::{Seen, private_bus, serve};
use ewe_system::Bus;
use ewe_system::power::{self, ChargeState, Profile};
use zbus::interface;
use zbus::object_server::SignalEmitter;

// ---- power: UPower's display device, UPower, power-profiles-daemon -------

struct Display {
    percent: f64,
    state: u32,
}

#[interface(name = "org.freedesktop.UPower.Device")]
impl Display {
    #[zbus(property)]
    fn is_present(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn percentage(&self) -> f64 {
        self.percent
    }
    #[zbus(property)]
    fn state(&self) -> u32 {
        self.state
    }
    #[zbus(property)]
    fn time_to_empty(&self) -> i64 {
        5400
    }
    #[zbus(property)]
    fn time_to_full(&self) -> i64 {
        0
    }
    #[zbus(property)]
    fn warning_level(&self) -> u32 {
        1
    }
}

struct UPower;

#[interface(name = "org.freedesktop.UPower")]
impl UPower {
    #[zbus(property)]
    fn on_battery(&self) -> bool {
        true
    }
}

struct Profiles {
    active: String,
}

#[interface(name = "net.hadess.PowerProfiles")]
impl Profiles {
    #[zbus(property)]
    fn active_profile(&self) -> String {
        self.active.clone()
    }
    #[zbus(property)]
    fn set_active_profile(&mut self, p: String) {
        self.active = p;
    }
}

#[test]
#[ignore = "needs a private bus: EWE_SYSTEM_PRIVATE_BUS=1 dbus-run-session -- cargo test -p ewe-system --test bus_core -- --ignored"]
fn power_reads_upower_and_switches_the_profile() {
    if !private_bus() {
        return;
    }
    let upower = serve("org.freedesktop.UPower", |b| {
        b.serve_at("/org/freedesktop/UPower/devices/DisplayDevice", Display { percent: 61.0, state: 2 })?
            .serve_at("/org/freedesktop/UPower", UPower)
    });
    let _ppd = serve("net.hadess.PowerProfiles", |b| {
        b.serve_at("/net/hadess/PowerProfiles", Profiles { active: "balanced".into() })
    });

    let seen = Seen::new();
    let s = seen.clone();
    let _w = power::watch_on(Bus::Session, move |m| s.push(m));
    let m = seen.wait_for(|m: &power::Model| m.available && m.profile.is_some());
    let b = m.battery.clone().expect("a battery");
    assert_eq!((b.percent, b.state, b.time_left, b.low), (61.0, ChargeState::Discharging, Some(5400), false));
    assert!(!m.on_ac);
    assert_eq!(m.profile, Some(Profile::Balanced));

    // the action, and the watcher following the daemon's signal
    power::set_profile(&Bus::Session, Profile::PowerSaver).expect("set_profile");
    seen.wait_for(|m: &power::Model| m.profile == Some(Profile::PowerSaver));

    // a property change on the display device
    let iface =
        upower.object_server().interface::<_, Display>("/org/freedesktop/UPower/devices/DisplayDevice").unwrap();
    {
        let mut d = iface.get_mut();
        d.percent = 62.0;
        d.state = 1;
        zbus::block_on(async {
            let e: &SignalEmitter<'_> = iface.signal_emitter();
            d.percentage_changed(e).await.unwrap();
            d.state_changed(e).await.unwrap();
        });
    }
    let m = seen.wait_for(|m: &power::Model| m.battery.as_ref().is_some_and(|b| b.state == ChargeState::Charging));
    assert_eq!(m.battery.unwrap().percent, 62.0);

    // the daemon leaves: no profile; it is the only source of `profile`
    drop(_ppd);
    seen.wait_for(|m: &power::Model| m.profile.is_none());
    let _ = Duration::ZERO;
}

// ---- network: a fake NetworkManager -----------------------------------------

mod nm {
    use std::sync::{Arc, Mutex};

    use zbus::interface;
    use zbus::zvariant::{ObjectPath, OwnedObjectPath};

    fn p(s: &str) -> OwnedObjectPath {
        OwnedObjectPath::try_from(s).unwrap()
    }

    /// What the actions asked for.
    #[derive(Default)]
    pub struct Calls(pub Mutex<Vec<String>>);

    pub struct Root {
        pub wifi: bool,
        pub calls: Arc<Calls>,
    }

    #[interface(name = "org.freedesktop.NetworkManager")]
    impl Root {
        #[zbus(property)]
        fn devices(&self) -> Vec<OwnedObjectPath> {
            vec![p("/org/freedesktop/NetworkManager/Devices/1"), p("/org/freedesktop/NetworkManager/Devices/2")]
        }
        #[zbus(property)]
        fn active_connections(&self) -> Vec<OwnedObjectPath> {
            vec![
                p("/org/freedesktop/NetworkManager/ActiveConnection/1"),
                p("/org/freedesktop/NetworkManager/ActiveConnection/2"),
            ]
        }
        #[zbus(property)]
        fn connectivity(&self) -> u32 {
            3 // limited
        }
        #[zbus(property)]
        fn wireless_enabled(&self) -> bool {
            self.wifi
        }
        #[zbus(property)]
        fn set_wireless_enabled(&mut self, on: bool) {
            self.wifi = on;
            self.calls.0.lock().unwrap().push(format!("wifi {on}"));
        }
        #[zbus(property)]
        fn wireless_hardware_enabled(&self) -> bool {
            true
        }
        fn activate_connection(&self, c: ObjectPath<'_>, d: ObjectPath<'_>, s: ObjectPath<'_>) -> OwnedObjectPath {
            self.calls.0.lock().unwrap().push(format!("activate {c} {d} {s}"));
            p("/org/freedesktop/NetworkManager/ActiveConnection/9")
        }
        fn check_connectivity(&self) -> u32 {
            self.calls.0.lock().unwrap().push("check".into());
            4
        }
    }

    pub struct Device {
        pub iface: &'static str,
        pub ty: u32,
        pub state: u32,
        pub active: &'static str,
        pub calls: Arc<Calls>,
    }

    #[interface(name = "org.freedesktop.NetworkManager.Device")]
    impl Device {
        #[zbus(property)]
        fn interface(&self) -> String {
            self.iface.into()
        }
        #[zbus(property)]
        fn device_type(&self) -> u32 {
            self.ty
        }
        #[zbus(property)]
        fn state(&self) -> u32 {
            self.state
        }
        #[zbus(property)]
        fn state_reason(&self) -> (u32, u32) {
            (self.state, if self.ty == 1 { 5 } else { 0 })
        }
        #[zbus(property)]
        fn ip4_connectivity(&self) -> u32 {
            if self.ty == 1 { 1 } else { 4 }
        }
        #[zbus(property)]
        fn ip6_connectivity(&self) -> u32 {
            0
        }
        #[zbus(property)]
        fn autoconnect(&self) -> bool {
            true
        }
        #[zbus(property)]
        fn driver(&self) -> String {
            if self.ty == 1 { "igc".into() } else { "iwlwifi".into() }
        }
        #[zbus(property)]
        fn ifindex(&self) -> u32 {
            900 + self.ty
        }
        #[zbus(property)]
        fn active_connection(&self) -> OwnedObjectPath {
            p(self.active)
        }
        fn disconnect(&self) {
            self.calls.0.lock().unwrap().push(format!("disconnect {}", self.iface));
        }
    }

    pub struct Wired;

    #[interface(name = "org.freedesktop.NetworkManager.Device.Wired")]
    impl Wired {
        #[zbus(property)]
        fn carrier(&self) -> bool {
            true
        }
        #[zbus(property)]
        fn speed(&self) -> u32 {
            100
        }
    }

    pub struct Wireless;

    #[interface(name = "org.freedesktop.NetworkManager.Device.Wireless")]
    impl Wireless {
        #[zbus(property)]
        fn active_access_point(&self) -> OwnedObjectPath {
            p("/org/freedesktop/NetworkManager/AccessPoint/7")
        }
    }

    pub struct Ap {
        pub strength: u8,
    }

    #[interface(name = "org.freedesktop.NetworkManager.AccessPoint")]
    impl Ap {
        #[zbus(property)]
        fn ssid(&self) -> Vec<u8> {
            "Café: 5G".as_bytes().to_vec()
        }
        #[zbus(property)]
        fn strength(&self) -> u8 {
            self.strength
        }
        #[zbus(property)]
        fn rsn_flags(&self) -> u32 {
            0x188
        }
    }

    pub struct Active {
        pub id: &'static str,
        pub ty: &'static str,
        pub dev: &'static str,
    }

    #[interface(name = "org.freedesktop.NetworkManager.Connection.Active")]
    impl Active {
        #[zbus(property)]
        fn id(&self) -> String {
            self.id.into()
        }
        #[zbus(property, name = "Type")]
        fn kind(&self) -> String {
            self.ty.into()
        }
        #[zbus(property)]
        fn state(&self) -> u32 {
            2
        }
        #[zbus(property)]
        fn devices(&self) -> Vec<OwnedObjectPath> {
            vec![p(self.dev)]
        }
    }
}

#[test]
#[ignore = "needs a private bus: EWE_SYSTEM_PRIVATE_BUS=1 dbus-run-session -- cargo test -p ewe-system --test bus_core -- --ignored"]
fn network_reads_networkmanager_and_acts() {
    use ewe_system::network::{self, Connectivity, DeviceState};
    use std::sync::Arc;
    if !private_bus() {
        return;
    }
    let calls = Arc::new(nm::Calls::default());
    let c = calls.clone();
    let fake = serve("org.freedesktop.NetworkManager", move |b| {
        b.serve_at("/org/freedesktop/NetworkManager", nm::Root { wifi: true, calls: c.clone() })?
            .serve_at(
                "/org/freedesktop/NetworkManager/Devices/1",
                nm::Device {
                    iface: "enp3s0",
                    ty: 1,
                    state: 70,
                    active: "/org/freedesktop/NetworkManager/ActiveConnection/1",
                    calls: c.clone(),
                },
            )?
            .serve_at("/org/freedesktop/NetworkManager/Devices/1", nm::Wired)?
            .serve_at(
                "/org/freedesktop/NetworkManager/Devices/2",
                nm::Device {
                    iface: "wlo1",
                    ty: 2,
                    state: 100,
                    active: "/org/freedesktop/NetworkManager/ActiveConnection/2",
                    calls: c.clone(),
                },
            )?
            .serve_at("/org/freedesktop/NetworkManager/Devices/2", nm::Wireless)?
            .serve_at("/org/freedesktop/NetworkManager/AccessPoint/7", nm::Ap { strength: 71 })?
            .serve_at(
                "/org/freedesktop/NetworkManager/ActiveConnection/1",
                nm::Active {
                    id: "Wired connection 1",
                    ty: "802-3-ethernet",
                    dev: "/org/freedesktop/NetworkManager/Devices/1",
                },
            )?
            .serve_at(
                "/org/freedesktop/NetworkManager/ActiveConnection/2",
                nm::Active { id: "Café: 5G", ty: "802-11-wireless", dev: "/org/freedesktop/NetworkManager/Devices/2" },
            )
    });

    let seen = Seen::new();
    let s = seen.clone();
    let _w = network::watch_on(Bus::Session, move |m| s.push(m));
    let m = seen.wait_for(|m: &network::Model| m.available && m.wifi.is_some());
    assert_eq!(m.connectivity, Connectivity::Limited);
    let wifi = m.wifi.clone().unwrap();
    assert_eq!(
        (wifi.ssid.as_deref(), wifi.connection.as_deref(), wifi.strength, wifi.secure, wifi.internet),
        (Some("Café: 5G"), Some("Café: 5G"), Some(71), true, Connectivity::Full)
    );
    let w = &m.wired[0];
    assert_eq!(w.state, DeviceState::Connecting("getting IP configuration".into()));
    assert_eq!((w.carrier, w.speed_mbps, w.reason, w.driver.as_str()), (true, Some(100), 5, "igc"));
    assert_eq!(w.connection.as_deref(), Some("Wired connection 1"));
    assert!(m.busy, "a device is connecting");

    // the active access point's strength follows its own signal, no read
    let ap = fake.object_server().interface::<_, nm::Ap>("/org/freedesktop/NetworkManager/AccessPoint/7").unwrap();
    {
        let mut a = ap.get_mut();
        a.strength = 40;
        zbus::block_on(a.strength_changed(ap.signal_emitter())).unwrap();
    }
    seen.wait_for(|m: &network::Model| m.wifi.as_ref().and_then(|w| w.strength) == Some(40));

    // the actions
    network::set_wifi_enabled(&Bus::Session, false).unwrap();
    network::disconnect_device(&Bus::Session, "enp3s0").unwrap();
    network::connect_device(&Bus::Session, "enp3s0").unwrap();
    assert_eq!(network::check_connectivity(&Bus::Session).unwrap(), Connectivity::Full);
    let got = calls.0.lock().unwrap().clone();
    assert_eq!(
        got,
        ["wifi false", "disconnect enp3s0", "activate / /org/freedesktop/NetworkManager/Devices/1 /", "check"]
    );
    assert!(network::connect_device(&Bus::Session, "eth9").is_err(), "no such device");

    // NetworkManager leaves: unavailable (an interface handle keeps the
    // fake's connection, and so its name, alive)
    drop(ap);
    drop(fake);
    seen.wait_for(|m: &network::Model| !m.available);
    let _ = Duration::ZERO;
}

// ---- the login session: a fake logind ---------------------------------------

mod logind {
    use std::sync::Mutex;

    use zbus::interface;
    use zbus::object_server::SignalEmitter;
    use zbus::zvariant::{OwnedFd, OwnedObjectPath};

    pub const SESSION: &str = "/org/freedesktop/login1/session/c1";

    fn p(s: &str) -> OwnedObjectPath {
        OwnedObjectPath::try_from(s).unwrap()
    }

    pub struct Manager {
        pub lid: bool,
        /// The far ends of the inhibitor pipes handed out.
        pub held: Mutex<Vec<std::os::fd::OwnedFd>>,
    }

    #[interface(name = "org.freedesktop.login1.Manager")]
    impl Manager {
        fn get_session(&self, _id: &str) -> OwnedObjectPath {
            p(SESSION)
        }
        fn get_user(&self, _uid: u32) -> OwnedObjectPath {
            p("/org/freedesktop/login1/user/_1000")
        }
        #[zbus(name = "GetSessionByPID")]
        fn get_session_by_pid(&self, _pid: u32) -> OwnedObjectPath {
            p(SESSION)
        }
        fn list_inhibitors(&self) -> Vec<(String, String, String, String, u32, u32)> {
            vec![("handle-lid-switch".into(), "ewe".into(), "Shell owns the lid".into(), "block".into(), 1000, 42)]
        }
        fn inhibit(&self, _what: &str, _who: &str, _why: &str, _mode: &str) -> OwnedFd {
            let (r, w) = std::io::pipe().unwrap();
            self.held.lock().unwrap().push(std::os::fd::OwnedFd::from(r));
            OwnedFd::from(std::os::fd::OwnedFd::from(w))
        }
        #[zbus(property)]
        fn lid_closed(&self) -> bool {
            self.lid
        }
        #[zbus(property)]
        fn docked(&self) -> bool {
            false
        }
        #[zbus(property)]
        fn on_external_power(&self) -> bool {
            false
        }
        #[zbus(property)]
        fn preparing_for_sleep(&self) -> bool {
            false
        }
        #[zbus(property)]
        fn preparing_for_shutdown(&self) -> bool {
            false
        }
        #[zbus(property, name = "InhibitDelayMaxUSec")]
        fn inhibit_delay_max_usec(&self) -> u64 {
            5_000_000
        }
        #[zbus(signal)]
        pub async fn prepare_for_sleep(e: &SignalEmitter<'_>, start: bool) -> zbus::Result<()>;
    }

    pub struct User;

    #[interface(name = "org.freedesktop.login1.User")]
    impl User {
        #[zbus(property)]
        fn display(&self) -> (String, OwnedObjectPath) {
            ("c1".into(), p(SESSION))
        }
    }

    pub struct Session {
        pub locked: bool,
    }

    #[interface(name = "org.freedesktop.login1.Session")]
    impl Session {
        #[zbus(property)]
        fn id(&self) -> String {
            "c1".into()
        }
        #[zbus(property)]
        fn active(&self) -> bool {
            true
        }
        #[zbus(property)]
        fn locked_hint(&self) -> bool {
            self.locked
        }
        #[zbus(property)]
        fn idle_hint(&self) -> bool {
            false
        }
        #[zbus(property)]
        fn seat(&self) -> (String, OwnedObjectPath) {
            ("seat0".into(), p("/org/freedesktop/login1/seat/seat0"))
        }
        async fn set_locked_hint(&mut self, on: bool, #[zbus(signal_emitter)] e: SignalEmitter<'_>) {
            self.locked = on;
            let _ = self.locked_hint_changed(&e).await;
        }
        async fn lock(&self, #[zbus(signal_emitter)] e: SignalEmitter<'_>) {
            let _ = Self::lock_signal(&e).await;
        }
        #[zbus(signal, name = "Lock")]
        async fn lock_signal(e: &SignalEmitter<'_>) -> zbus::Result<()>;
    }
}

#[test]
#[ignore = "needs a private bus: EWE_SYSTEM_PRIVATE_BUS=1 dbus-run-session -- cargo test -p ewe-system --test bus_core -- --ignored"]
fn session_follows_logind_and_its_requests() {
    use ewe_system::session::{self, Event};
    if !private_bus() {
        return;
    }
    let fake = serve("org.freedesktop.login1", |b| {
        b.serve_at("/org/freedesktop/login1", logind::Manager { lid: false, held: Default::default() })?
            .serve_at("/org/freedesktop/login1/user/_1000", logind::User)?
            .serve_at(logind::SESSION, logind::Session { locked: false })
    });
    let seen = Seen::new();
    let s = seen.clone();
    let _w = session::watch_on(Bus::Session, move |m| s.push(m));
    let m = seen.wait_for(|m: &session::Model| m.available);
    assert_eq!(m.session.as_deref(), Some("c1"));
    assert!(m.active && !m.locked && !m.on_external_power);
    assert_eq!(m.delay_max_ms, 5000);
    assert_eq!(m.inhibitors.len(), 1);
    assert_eq!(m.blocking().count(), 0, "a lid block is not 'why won't it sleep'");

    let events = Seen::new();
    let ev = events.clone();
    let _e = session::events_on(Bus::Session, move |e| ev.push(e));
    std::thread::sleep(Duration::from_millis(300)); // let the events watcher subscribe

    session::set_locked_hint(&Bus::Session, true).unwrap();
    seen.wait_for(|m: &session::Model| m.locked);

    session::lock(&Bus::Session).unwrap();
    events.wait_for(|e: &Event| *e == Event::Lock);

    let mgr = fake.object_server().interface::<_, logind::Manager>("/org/freedesktop/login1").unwrap();
    zbus::block_on(logind::Manager::prepare_for_sleep(mgr.signal_emitter(), true)).unwrap();
    events.wait_for(|e: &Event| *e == Event::Sleep { starting: true });

    // the sleep delay: logind's end of the pipe sees it go on release
    let held =
        session::inhibit(&Bus::Session, "sleep:shutdown", "ewe", "Lock the session before sleep", "delay").unwrap();
    let far = mgr.get().held.lock().unwrap().pop().unwrap();
    held.release();
    let mut buf = [0u8; 1];
    let n = std::io::Read::read(&mut std::fs::File::from(far), &mut buf).unwrap();
    assert_eq!(n, 0, "released: the inhibitor's descriptor is closed");
}

// ---- Bluetooth: a fake BlueZ, with our agent answering its question ---------

mod bluez {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

    use zbus::object_server::SignalEmitter;
    use zbus::zvariant::{ObjectPath, OwnedObjectPath};
    use zbus::{Connection, interface};

    pub const DEV: &str = "/org/bluez/hci0/dev_AA_BB_CC_DD_EE_01";

    #[derive(Default)]
    pub struct AgentManager {
        /// (owner, path, capability), and whether it asked to be the default.
        pub agent: Mutex<Option<(String, String, String, bool)>>,
    }

    #[interface(name = "org.bluez.AgentManager1")]
    impl AgentManager {
        fn register_agent(&self, path: ObjectPath<'_>, cap: &str, #[zbus(header)] h: zbus::message::Header<'_>) {
            let owner = h.sender().map(|s| s.to_string()).unwrap_or_default();
            *self.agent.lock().unwrap() = Some((owner, path.to_string(), cap.into(), false));
        }
        fn request_default_agent(&self, _path: ObjectPath<'_>) {
            if let Some(a) = self.agent.lock().unwrap().as_mut() {
                a.3 = true;
            }
        }
        fn unregister_agent(&self, _path: ObjectPath<'_>) {
            *self.agent.lock().unwrap() = None;
        }
    }

    pub struct Adapter;

    #[interface(name = "org.bluez.Adapter1")]
    impl Adapter {
        #[zbus(property)]
        fn alias(&self) -> String {
            "ewe-test".into()
        }
        #[zbus(property)]
        fn powered(&self) -> bool {
            true
        }
        #[zbus(property)]
        fn discovering(&self) -> bool {
            true
        }
        #[zbus(property)]
        fn power_state(&self) -> String {
            "on".into()
        }
    }

    /// `&self` everywhere (atomics): bluetoothd answers GetAll while a
    /// Pair is pending, and our agent reads the device then.
    pub struct Device {
        pub paired: AtomicBool,
        pub trusted: AtomicBool,
        pub connected: AtomicBool,
    }

    #[interface(name = "org.bluez.Device1")]
    impl Device {
        #[zbus(property)]
        fn address(&self) -> String {
            "AA:BB:CC:DD:EE:01".into()
        }
        #[zbus(property)]
        fn alias(&self) -> String {
            "Pixel 8".into()
        }
        #[zbus(property)]
        fn icon(&self) -> String {
            "phone".into()
        }
        #[zbus(property)]
        fn paired(&self) -> bool {
            self.paired.load(SeqCst)
        }
        #[zbus(property)]
        fn trusted(&self) -> bool {
            self.trusted.load(SeqCst)
        }
        #[zbus(property)]
        fn set_trusted(&self, on: bool) {
            self.trusted.store(on, SeqCst);
        }
        #[zbus(property)]
        fn connected(&self) -> bool {
            self.connected.load(SeqCst)
        }
        /// Asks the registered agent to confirm 123456, as bluetoothd does.
        async fn pair(
            &self,
            #[zbus(connection)] conn: &Connection,
            #[zbus(signal_emitter)] e: SignalEmitter<'_>,
        ) -> zbus::fdo::Result<()> {
            let agent = match conn.object_server().interface::<_, AgentManager>("/org/bluez").await {
                Ok(m) => m.get().await.agent.lock().unwrap().clone(),
                Err(_) => None,
            }
            .ok_or_else(|| zbus::fdo::Error::Failed("no agent".into()))?;
            let (owner, path, _, _) = agent;
            let dev = OwnedObjectPath::try_from(DEV).unwrap();
            let r = conn
                .call_method(
                    Some(owner.as_str()),
                    path.as_str(),
                    Some("org.bluez.Agent1"),
                    "RequestConfirmation",
                    &(dev, 123_456u32),
                )
                .await;
            match r {
                Ok(_) => {
                    self.paired.store(true, SeqCst);
                    let _ = self.paired_changed(&e).await;
                    Ok(())
                }
                Err(_) => Err(zbus::fdo::Error::AuthFailed("org.bluez.Error.AuthenticationRejected".into())),
            }
        }
        async fn connect(&self, #[zbus(signal_emitter)] e: SignalEmitter<'_>) {
            self.connected.store(true, SeqCst);
            let _ = self.connected_changed(&e).await;
        }
    }

    pub struct Battery;

    #[interface(name = "org.bluez.Battery1")]
    impl Battery {
        #[zbus(property)]
        fn percentage(&self) -> u8 {
            64
        }
    }
}

#[test]
#[ignore = "needs a private bus: EWE_SYSTEM_PRIVATE_BUS=1 dbus-run-session -- cargo test -p ewe-system --test bus_core -- --ignored"]
fn bluetooth_pairs_through_our_agent() {
    use ewe_system::bluetooth::{self, AgentModel, DeviceKind, RequestKind};
    if !private_bus() {
        return;
    }
    let fake = serve("org.bluez", |b| {
        b.serve_at("/", zbus::fdo::ObjectManager)?
            .serve_at("/org/bluez", bluez::AgentManager::default())?
            .serve_at("/org/bluez/hci0", bluez::Adapter)?
            .serve_at(
                bluez::DEV,
                bluez::Device { paired: false.into(), trusted: false.into(), connected: false.into() },
            )?
            .serve_at(bluez::DEV, bluez::Battery)
    });

    let answers = Seen::new();
    let a = answers.clone();
    let agent = bluetooth::agent_on(Bus::Session, move |m| a.push(m));
    answers.wait_for(|m: &AgentModel| m.registered);
    let mgr = fake.object_server().interface::<_, bluez::AgentManager>("/org/bluez").unwrap();
    let reg = mgr.get().agent.lock().unwrap().clone().unwrap();
    assert_eq!((reg.1.as_str(), reg.2.as_str(), reg.3), ("/org/ewe/bt/agent", "KeyboardDisplay", true));

    let seen = Seen::new();
    let s = seen.clone();
    let _w = bluetooth::watch_on(Bus::Session, move |m| s.push(m));
    let m = seen.wait_for(|m: &bluetooth::Model| m.available && !m.nearby.is_empty());
    assert_eq!(m.adapter.as_ref().map(|a| a.name.as_str()), Some("ewe-test"));
    assert_eq!(
        (m.nearby[0].name.as_str(), m.nearby[0].kind, m.nearby[0].battery),
        ("Pixel 8", DeviceKind::Phone, Some(64))
    );

    // pair: BlueZ asks our agent, the person says yes, then trust + connect
    let pairing = std::thread::spawn(|| bluetooth::pair(&Bus::Session, "aa:bb:cc:dd:ee:01"));
    let q = answers.wait_for(|m: &AgentModel| m.request.is_some()).request.unwrap();
    assert_eq!(
        (q.kind, q.passkey.as_deref(), q.device.name.as_str()),
        (RequestKind::Confirm, Some("123456"), "Pixel 8")
    );
    agent.reply(q.id, true, "");
    pairing.join().unwrap().expect("paired");
    answers.wait_for(|m: &AgentModel| m.request.is_none());
    let m = seen.wait_for(|m: &bluetooth::Model| m.devices.iter().any(|d| d.paired && d.connected && d.trusted));
    assert!(m.bar_filled());
    assert!(m.nearby.is_empty());

    // an unknown device: words, not an error name
    let e = bluetooth::connect(&Bus::Session, "00:00:00:00:00:00").unwrap_err();
    assert_eq!(e.message(), "The device is gone — search again");
    drop(agent);
}
