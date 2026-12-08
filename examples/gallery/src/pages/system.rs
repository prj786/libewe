//! System: what the desktop is doing, from `ewe-system` — every model, read-only.
//!
//! Live (`ewe-gallery --page=system`): each model comes from its watcher
//! (`ewe::system::subscribe`), started while this page is on screen and
//! stopped when it is left. Nothing here acts on the system: the tray and the
//! notifications are read from whoever serves them (the shell), never served.
//! In screenshots (`ewe-shot system`) the scripted models (`ewe_system::fake`)
//! stand in, so the page is the same on every machine.

use ewe::app::Core;
use ewe::prelude::*;
use ewe::system::{
    bluetooth, game, hyprland, ime, mpris, network, notifications, power, privacy, session, sharing, sound, ssh, sync,
    tray, updates,
};
use ewe::theme::{Container, Text as TextClass};
use ewe::widget::{KeyValueItem, badge, column, container, key_value, kv, page, section_header};

use crate::{Gallery, Message};

/// A new model from a watcher.
#[derive(Debug, Clone)]
pub enum Msg {
    Sound(sound::Model),
    Privacy(privacy::Model),
    Network(network::Model),
    Bluetooth(bluetooth::Model),
    Power(power::Model),
    Session(session::Model),
    Tray(tray::Model),
    Mpris(mpris::Model),
    Notifications(notifications::Model),
    Hyprland(hyprland::Model),
    Sharing(sharing::Model),
    Ssh(ssh::Model),
    Sync(sync::Model),
    Game(game::Model),
    Ime(ime::Model),
    Updates(updates::Model),
}

/// The models on the page; `None` until the watcher's first answer.
#[derive(Debug, Default, Clone)]
pub struct State {
    /// The models come from the system (else: the scripted ones).
    pub live: bool,
    pub sound: Option<sound::Model>,
    pub privacy: Option<privacy::Model>,
    pub network: Option<network::Model>,
    pub bluetooth: Option<bluetooth::Model>,
    pub power: Option<power::Model>,
    pub session: Option<session::Model>,
    pub tray: Option<tray::Model>,
    pub mpris: Option<mpris::Model>,
    pub notifications: Option<notifications::Model>,
    pub hyprland: Option<hyprland::Model>,
    pub sharing: Option<sharing::Model>,
    pub ssh: Option<ssh::Model>,
    pub sync: Option<sync::Model>,
    pub game: Option<game::Model>,
    pub ime: Option<ime::Model>,
    pub updates: Option<updates::Model>,
}

impl State {
    /// Waiting for the watchers.
    pub fn live() -> State {
        State { live: true, ..State::default() }
    }

    /// The scripted models: every row filled, the same on every machine.
    pub fn demo() -> State {
        use ewe::system::fake;
        State {
            live: false,
            sound: Some(fake::headphones()),
            privacy: Some(fake::mic_in_use("Firefox")),
            network: Some(fake::wifi("Home", 72)),
            bluetooth: Some(fake::bluetooth_on(&[
                ("WH-1000XM5", bluetooth::DeviceKind::Headphones, Some(73)),
                ("MX Master 3S", bluetooth::DeviceKind::Mouse, Some(40)),
            ])),
            power: Some(fake::battery(64.0, power::ChargeState::Discharging)),
            session: Some(fake::laptop_session(false)),
            tray: Some(fake::tray(&[("nm-applet", "Network", "network-wireless"), ("Fcitx", "Input method", "fcitx")])),
            mpris: Some(fake::playing("Spotify", "Weightless", "Marconi Union")),
            notifications: Some(fake::notifications(vec![
                fake::notification(1, "Firefox", "Download finished", "photos.zip"),
                fake::phone_message(2, "Pixel 8", "Signal", "Ana", "See you at 8"),
            ])),
            hyprland: Some(fake::hyprland()),
            sharing: Some(fake::sharing(&["ewe-desktop"])),
            ssh: Some(fake::ssh_session("build-box")),
            sync: Some(fake::sync(sync::SyncState::Syncing, 0)),
            game: Some(game::Model { available: true, ..game::Model::default() }),
            ime: Some(ime::Model { available: true, ..ime::Model::default() }),
            updates: Some(fake::updates(11, 8)),
        }
    }

    /// This machine's models read once: each watcher's first answers (up to
    /// `wait`, and a moment longer for the reads that follow), then every
    /// watcher stops. `EWE_SHOT_LIVE=1 ewe-shot system` draws the page from
    /// it — for looking, never for goldens.
    pub fn snapshot(wait: std::time::Duration) -> State {
        use std::sync::mpsc;
        use std::time::{Duration, Instant};
        let (tx, rx) = mpsc::channel::<Msg>();
        macro_rules! start {
            ($watch:path, $msg:ident) => {{
                let tx = tx.clone();
                $watch(move |m| {
                    let _ = tx.send(Msg::$msg(m));
                })
            }};
        }
        use ewe::system as sys;
        let watches = vec![
            start!(sys::sound::watch, Sound),
            start!(sys::privacy::watch, Privacy),
            start!(sys::network::watch, Network),
            start!(sys::bluetooth::watch, Bluetooth),
            start!(sys::power::watch, Power),
            start!(sys::session::watch, Session),
            start!(sys::tray::watch, Tray),
            start!(sys::mpris::watch, Mpris),
            start!(sys::notifications::observe, Notifications),
            start!(sys::hyprland::watch, Hyprland),
            start!(sys::sharing::watch, Sharing),
            start!(sys::ssh::watch, Ssh),
            start!(sys::sync::watch, Sync),
            start!(sys::game::watch, Game),
            start!(sys::ime::watch, Ime),
            start!(sys::updates::watch, Updates),
        ];
        let mut s = State::live();
        let complete = |s: &State| {
            s.sound.is_some()
                && s.privacy.is_some()
                && s.network.is_some()
                && s.bluetooth.is_some()
                && s.power.is_some()
                && s.session.is_some()
                && s.tray.is_some()
                && s.mpris.is_some()
                && s.notifications.is_some()
                && s.hyprland.is_some()
                && s.sharing.is_some()
                && s.ssh.is_some()
                && s.sync.is_some()
                && s.game.is_some()
                && s.ime.is_some()
                && s.updates.is_some()
        };
        let mut deadline = Instant::now() + wait;
        let mut grace = false;
        while let Ok(m) = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            s.update(m);
            if !grace && complete(&s) {
                grace = true;
                deadline = Instant::now() + Duration::from_millis(500);
            }
        }
        drop(watches);
        s
    }

    pub fn update(&mut self, m: Msg) {
        match m {
            Msg::Sound(v) => self.sound = Some(v),
            Msg::Privacy(v) => self.privacy = Some(v),
            Msg::Network(v) => self.network = Some(v),
            Msg::Bluetooth(v) => self.bluetooth = Some(v),
            Msg::Power(v) => self.power = Some(v),
            Msg::Session(v) => self.session = Some(v),
            Msg::Tray(v) => self.tray = Some(v),
            Msg::Mpris(v) => self.mpris = Some(v),
            Msg::Notifications(v) => self.notifications = Some(v),
            Msg::Hyprland(v) => self.hyprland = Some(v),
            Msg::Sharing(v) => self.sharing = Some(v),
            Msg::Ssh(v) => self.ssh = Some(v),
            Msg::Sync(v) => self.sync = Some(v),
            Msg::Game(v) => self.game = Some(v),
            Msg::Ime(v) => self.ime = Some(v),
            Msg::Updates(v) => self.updates = Some(v),
        }
    }

    /// Every watcher, while live (the gallery asks only while this page shows).
    pub fn subscription(&self) -> Subscription<Msg> {
        if !self.live {
            return Subscription::none();
        }
        use ewe::system::subscribe as s;
        Subscription::batch([
            s::sound().map(Msg::Sound),
            s::privacy().map(Msg::Privacy),
            s::network().map(Msg::Network),
            s::bluetooth().map(Msg::Bluetooth),
            s::power().map(Msg::Power),
            s::session().map(Msg::Session),
            s::tray().map(Msg::Tray),
            s::mpris().map(Msg::Mpris),
            s::notifications().map(Msg::Notifications),
            s::hyprland().map(Msg::Hyprland),
            s::sharing().map(Msg::Sharing),
            s::ssh().map(Msg::Ssh),
            s::sync().map(Msg::Sync),
            s::game().map(Msg::Game),
            s::ime().map(Msg::Ime),
            s::updates().map(Msg::Updates),
        ])
    }
}

type Row<'a> = KeyValueItem<'a, Message>;

fn yes(b: bool) -> &'static str {
    if b { "Yes" } else { "No" }
}

fn pct(v: f32) -> String {
    format!("{:.0} %", (v * 100.0).round())
}

fn list(items: Vec<String>, none: &str) -> String {
    if items.is_empty() { none.to_owned() } else { items.join(", ") }
}

/// One model's card: its rows, "Waiting…" before the first answer, "Not
/// available here" when the source is not there.
fn card<'a>(title: &'a str, rows: Option<Vec<Row<'a>>>) -> Element<'a, Message> {
    let t = ewe::theme::tokens();
    let body: Element<'a, Message> = match rows {
        None => caption("Waiting…").class(TextClass::Muted).into(),
        Some(r) if r.is_empty() => caption("Not available here").class(TextClass::Muted).into(),
        Some(r) => key_value(r),
    };
    container(column![section_header(title), body].spacing(t.size.space_xs))
        .padding(t.size.space_md)
        .width(Length::Fill)
        .class(Container::Card)
        .into()
}

/// The model's rows, or none when it says it is not available.
fn rows<'a, M>(
    m: &'a Option<M>,
    available: impl Fn(&M) -> bool,
    f: impl Fn(&'a M) -> Vec<Row<'a>>,
) -> Option<Vec<Row<'a>>> {
    m.as_ref().map(|m| if available(m) { f(m) } else { Vec::new() })
}

fn link_word(k: network::LinkKind) -> &'static str {
    match k {
        network::LinkKind::Wired => "cable",
        network::LinkKind::Wifi => "Wi-Fi",
        network::LinkKind::Cellular => "mobile",
        network::LinkKind::Tunnel => "tunnel",
        network::LinkKind::Other => "other",
    }
}

fn internet_word(c: network::Connectivity) -> &'static str {
    match c {
        network::Connectivity::Full => "Yes",
        network::Connectivity::Limited => "Limited — no internet behind the network",
        network::Connectivity::Portal => "Behind a sign-in page",
        network::Connectivity::None => "No network",
        network::Connectivity::Unknown => "Not checked",
    }
}

fn phase_word(p: network::WiredPhase) -> &'static str {
    match p {
        network::WiredPhase::Unmanaged => "Not managed here",
        network::WiredPhase::Connected => "Connected",
        network::WiredPhase::Unplugged => "No cable detected",
        network::WiredPhase::Waiting => "Waiting for an address",
        network::WiredPhase::Off => "Off",
    }
}

fn network_rows(m: &network::Model) -> Vec<Row<'_>> {
    let mut r = vec![kv("Internet", internet_word(m.connectivity))];
    r.push(kv(
        "Traffic leaves by",
        match (&m.primary, &m.uplink) {
            (Some(p), Some(u)) if p.dev != u.dev => format!("{} through {} ({})", p.dev, u.dev, link_word(u.kind)),
            (_, Some(u)) => format!("{} ({})", u.dev, link_word(u.kind)),
            (Some(p), None) => p.dev.clone(),
            (None, None) => "Offline".into(),
        },
    ));
    if let Some(w) = &m.wifi {
        let state = if !w.enabled {
            "Off".to_owned()
        } else {
            match (&w.ssid, w.strength) {
                (Some(s), Some(n)) => format!("{s} · {n} %{}", if w.secure { " · secured" } else { "" }),
                _ => format!("{:?}", w.state).to_lowercase(),
            }
        };
        r.push(kv("Wi-Fi", state));
    }
    if let Some(w) = m.wired_main() {
        let speed = w.speed_mbps.map(|s| format!(" · {s} Mb/s")).unwrap_or_default();
        let slow = if w.slow() { " · the cable may be faulty" } else { "" };
        r.push(kv("Cable", format!("{}{speed}{slow}", phase_word(w.phase()))));
    }
    r.push(kv(
        "VPN",
        list(
            m.vpns
                .iter()
                .map(|v| format!("{}{}", v.name, if v.carries_traffic { " (all traffic)" } else { "" }))
                .collect(),
            "None",
        ),
    ));
    let glyph = m.bar_link().map(|k| format!("the {} glyph", link_word(k))).unwrap_or_else(|| "nothing".into());
    let mut bar = kv("The bar shows", format!("{glyph}{}", if m.bar_muted() { ", muted" } else { "" }));
    if m.bar_warn() {
        bar = bar.badge(badge("No internet").tone(Tone::Warning));
    }
    r.push(bar);
    r
}

fn sound_rows(m: &sound::Model) -> Vec<Row<'_>> {
    let mut r = Vec::new();
    match &m.output {
        Some(o) => r.push(kv(
            "Output",
            format!("{} · {:?} · {}", o.name, o.kind, if o.muted { "muted".into() } else { pct(o.volume) }),
        )),
        None => r.push(kv("Output", "None")),
    }
    if let Some(i) = &m.input {
        r.push(kv("Input", format!("{} · {}", i.name, if i.muted { "muted".into() } else { pct(i.volume) })));
    }
    r.push(kv("Devices", format!("{} out, {} in", m.outputs.len(), m.inputs.len())));
    r.push(kv("Streams", m.streams.len().to_string()));
    r
}

fn privacy_rows(m: &privacy::Model) -> Vec<Row<'_>> {
    let names = |apps: &[privacy::App]| list(apps.iter().map(|a| a.name.clone()).collect(), "Not in use");
    let mut mic = kv("Microphone", names(&m.microphone));
    if !m.microphone.is_empty() {
        mic = mic.badge(badge("In use").tone(Tone::Accent));
    }
    vec![mic, kv("Camera", names(&m.camera)), kv("Screen", names(&m.screen))]
}

fn bluetooth_rows(m: &bluetooth::Model) -> Vec<Row<'_>> {
    let mut r = vec![kv(
        "Adapter",
        match &m.adapter {
            Some(a) if a.blocked => format!("{} · blocked", a.name),
            Some(a) => format!("{} · {}", a.name, if a.powered { "on" } else { "off" }),
            None => "None".into(),
        },
    )];
    for d in &m.devices {
        let battery = d.battery.map(|b| format!(" · {b} %")).unwrap_or_default();
        r.push(kv(&d.name, format!("{:?} · {}{battery}", d.kind, if d.connected { "connected" } else { "paired" })));
    }
    if !m.nearby.is_empty() {
        r.push(kv("Nearby", m.nearby.len().to_string()));
    }
    r
}

fn power_rows(m: &power::Model) -> Vec<Row<'_>> {
    let mut r = vec![kv(
        "Battery",
        match &m.battery {
            Some(b) => {
                let left = b.time_left.map(|s| format!(" · {} h {} min", s / 3600, s / 60 % 60)).unwrap_or_default();
                format!("{:.0} % · {:?}{left}", b.percent, b.state)
            }
            None => "No battery".into(),
        },
    )];
    r.push(kv("On a charger", yes(m.on_ac)));
    r.push(kv("Power mode", m.profile.map(|p| p.name().to_owned()).unwrap_or_else(|| "No profile daemon".into())));
    r
}

fn session_rows(m: &session::Model) -> Vec<Row<'_>> {
    vec![
        kv("Session", m.session.clone().unwrap_or_else(|| "Not found".into())).mono(),
        kv("Locked", yes(m.locked)),
        kv("Idle", yes(m.idle)),
        kv(
            "Lid",
            if !m.has_lid {
                "No lid".into()
            } else if m.lid_closed {
                "Closed".to_owned()
            } else {
                "Open".into()
            },
        ),
        kv("Docked", yes(m.docked)),
        kv("Holding sleep off", list(m.blocking().map(|i| i.who.clone()).collect(), "Nobody")),
        kv("Inhibitors", m.inhibitors.len().to_string()),
    ]
}

fn tray_rows(m: &tray::Model) -> Vec<Row<'_>> {
    vec![kv(
        "Items",
        list(m.items.iter().map(|i| if i.title.is_empty() { i.id.clone() } else { i.title.clone() }).collect(), "None"),
    )]
}

fn mpris_rows(m: &mpris::Model) -> Vec<Row<'_>> {
    let mut r = vec![kv("Players", list(m.players.iter().map(|p| p.identity.clone()).collect(), "None"))];
    if let Some(p) = m.active.as_ref().and_then(|a| m.players.iter().find(|p| &p.bus_name == a)) {
        let what = if p.artist.is_empty() { p.title.clone() } else { format!("{} — {}", p.title, p.artist) };
        r.push(kv("Now", format!("{what} · {:?}", p.status)));
    }
    r
}

fn notification_rows(m: &notifications::Model) -> Vec<Row<'_>> {
    let mut r: Vec<Row<'_>> = m
        .notifications
        .iter()
        .rev()
        .take(5)
        .map(|n| {
            let app =
                n.phone.as_ref().map(|p| format!("{} · {}", p.app, p.phone)).unwrap_or_else(|| n.app_name.clone());
            kv(app, if n.body_text.is_empty() { n.summary.clone() } else { format!("{} — {}", n.summary, n.body_text) })
        })
        .collect();
    if r.is_empty() {
        r.push(kv("Seen", "None yet"));
    }
    r
}

fn hyprland_rows(m: &hyprland::Model) -> Vec<Row<'_>> {
    let mut r: Vec<Row<'_>> = m
        .monitors
        .iter()
        .map(|o| {
            kv(
                &o.name,
                format!(
                    "{}×{} · {}× · workspace {}{}",
                    o.width,
                    o.height,
                    o.scale,
                    o.active_workspace,
                    if o.focused { " · focused" } else { "" }
                ),
            )
        })
        .collect();
    r.push(kv("Workspaces", m.workspaces.len().to_string()));
    if let Some(w) = &m.active_window {
        r.push(kv("Active window", format!("{} — {}", w.class, w.title)));
    }
    r
}

fn sharing_rows(m: &sharing::Model) -> Vec<Row<'_>> {
    let mut shared = kv("This computer", if m.sharing { "Shared" } else { "Not shared" });
    // the accent and a count only while someone is connected (the Bar card)
    if m.sharing && !m.connected.is_empty() {
        shared = shared.badge(badge(m.connected.len().to_string()).tone(Tone::Accent));
    }
    vec![shared, kv("Connected", list(m.connected.iter().map(|p| p.name.clone()).collect(), "Nobody"))]
}

fn ssh_rows(m: &ssh::Model) -> Vec<Row<'_>> {
    vec![
        kv("Sessions", list(m.sessions.iter().map(|s| s.host.clone()).collect(), "None")),
        kv(
            "Tunnels",
            list(m.tunnels.iter().map(|t| format!("{} ({:?} {})", t.host, t.kind, t.port)).collect(), "None"),
        ),
    ]
}

fn small_rows<'a>(
    sync: &'a Option<sync::Model>,
    game: &'a Option<game::Model>,
    ime: &'a Option<ime::Model>,
    updates: &'a Option<updates::Model>,
) -> Option<Vec<Row<'a>>> {
    let mut r = Vec::new();
    if let Some(s) = sync {
        r.push(kv(
            "ewe Sync",
            if s.available {
                format!(
                    "{:?}{}",
                    s.state,
                    if s.problems > 0 { format!(" · {} need you", s.problems) } else { String::new() }
                )
            } else {
                "Not here".into()
            },
        ));
    }
    if let Some(g) = game {
        r.push(kv("Game mode", if g.available { g.label().to_owned() } else { "Not installed".into() }));
    }
    if let Some(i) = ime {
        r.push(kv(
            "Typing",
            if !i.running {
                "Keyboard layout".into()
            } else if i.active {
                format!("{} {}", i.glyph, i.label)
            } else {
                i.im.clone()
            },
        ));
    }
    if let Some(u) = updates {
        r.push(kv(
            "Updates",
            if u.busy {
                "Installing…".into()
            } else if u.checked {
                format!("{} waiting ({} official, {} AUR)", u.total(), u.repo, u.aur)
            } else {
                "Not checked yet".into()
            },
        ));
    }
    (sync.is_some() || game.is_some() || ime.is_some() || updates.is_some()).then_some(r)
}

pub fn view<'a>(g: &'a Gallery, _core: &'a Core) -> Element<'a, Message> {
    let s = &g.system;
    let description = if s.live {
        "What the desktop is doing now, read-only, from ewe-system's watchers"
    } else {
        "ewe-system's models (scripted: ewe_system::fake)"
    };
    page()
        .title("System")
        .description(description)
        .push(card("Network", rows(&s.network, |m| m.available, network_rows)))
        .push(card("Sound", rows(&s.sound, |m| m.available, sound_rows)))
        .push(card("Privacy", rows(&s.privacy, |m| m.available, privacy_rows)))
        .push(card("Bluetooth", rows(&s.bluetooth, |m| m.available, bluetooth_rows)))
        .push(card("Power", rows(&s.power, |m| m.available, power_rows)))
        .push(card("Session", rows(&s.session, |m| m.available, session_rows)))
        .push(card("Notifications", rows(&s.notifications, |m| m.available, notification_rows)))
        .push(card("Media", rows(&s.mpris, |_| true, mpris_rows)))
        .push(card("Tray", rows(&s.tray, |m| m.available, tray_rows)))
        .push(card("Hyprland", rows(&s.hyprland, |m| m.available, hyprland_rows)))
        .push(card("ewe sharing", rows(&s.sharing, |m| m.available, sharing_rows)))
        .push(card("SSH", rows(&s.ssh, |_| true, ssh_rows)))
        .push(card("Sync, game mode, typing, updates", small_rows(&s.sync, &s.game, &s.ime, &s.updates)))
        .max_width(960.0)
        .into()
}
