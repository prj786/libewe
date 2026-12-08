//! Scripted models: every state a status glyph draws, for tests, screenshots
//! and the gallery (feature `fake`). Nothing here touches the system.

use crate::{bluetooth, game, kdeconnect, network, power, privacy, session, sharing, sound, ssh, sync, updates};

/// KDE Connect with one phone, paired or only seen.
pub fn phone(paired: bool) -> kdeconnect::Model {
    kdeconnect::Model {
        available: true,
        devices: vec![kdeconnect::Device {
            id: "8f2c1a".into(),
            name: "Pixel 8".into(),
            kind: "phone".into(),
            paired,
            reachable: true,
        }],
    }
}

/// Sound out of the built-in speakers at `volume`.
pub fn speakers(volume: f32) -> sound::Model {
    let out = sound::Output {
        node: 61,
        id: "alsa_output.pci-0000_00_1f.3.analog-stereo".into(),
        name: "Speakers".into(),
        nick: "Speakers".into(),
        kind: sound::OutputKind::Internal,
        volume,
        muted: false,
        bluetooth: false,
    };
    let hdmi = sound::Output {
        node: 48,
        id: "alsa_output.pci-0000_01_00.1.hdmi-stereo".into(),
        name: "HP Z27".into(),
        nick: "HP Z27".into(),
        kind: sound::OutputKind::External,
        volume: 1.0,
        muted: false,
        bluetooth: false,
    };
    let mic = sound::Input {
        node: 59,
        id: "alsa_input.pci-0000_00_1f.3.analog-stereo".into(),
        name: "Microphone".into(),
        nick: "Microphone".into(),
        kind: sound::InputKind::Internal,
        volume: 0.8,
        muted: false,
        bluetooth: false,
    };
    sound::Model {
        available: true,
        output: Some(out.clone()),
        input: Some(mic.clone()),
        outputs: vec![hdmi, out],
        inputs: vec![mic],
        streams: vec![sound::Stream {
            node: 80,
            app: "Firefox".into(),
            icon: Some("firefox".into()),
            direction: sound::Direction::Playback,
            device: Some("alsa_output.pci-0000_00_1f.3.analog-stereo".into()),
            volume: 1.0,
            muted: false,
        }],
    }
}

/// Sound in Bluetooth headphones.
pub fn headphones() -> sound::Model {
    let mut m = speakers(0.45);
    let hp = sound::Output {
        node: 90,
        id: "bluez_output.AA_BB_CC_DD_EE_FF.1".into(),
        name: "WH-1000XM5".into(),
        nick: "WH-1000XM5".into(),
        kind: sound::OutputKind::Headphones,
        volume: 0.45,
        muted: false,
        bluetooth: true,
    };
    m.outputs.push(hp.clone());
    m.output = Some(hp);
    for s in &mut m.streams {
        s.device = Some("bluez_output.AA_BB_CC_DD_EE_FF.1".into());
    }
    m
}

/// An app has the microphone.
pub fn mic_in_use(app: &str) -> privacy::Model {
    privacy::Model {
        available: true,
        microphone: vec![privacy::App { name: app.into(), binary: None, pid: None, icon: None, streams: vec![81] }],
        camera: vec![],
        screen: vec![],
    }
}

/// On Wi-Fi with the internet behind it.
pub fn wifi(ssid: &str, strength: u8) -> network::Model {
    let wlan = network::Link { dev: "wlan0".into(), kind: network::LinkKind::Wifi };
    network::Model {
        available: true,
        connectivity: network::Connectivity::Full,
        primary: Some(wlan.clone()),
        uplink: Some(network::Uplink {
            dev: "wlan0".into(),
            kind: network::LinkKind::Wifi,
            internet: network::Connectivity::Full,
        }),
        devices: vec![network::Device {
            dev: "wlan0".into(),
            kind: network::LinkKind::Wifi,
            nm_type: "wifi".into(),
            state: network::DeviceState::Connected,
            connection: Some(ssid.into()),
            internet: network::Connectivity::Full,
        }],
        wifi: Some(network::Wifi {
            dev: "wlan0".into(),
            enabled: true,
            state: network::DeviceState::Connected,
            ssid: Some(ssid.into()),
            connection: Some(ssid.into()),
            strength: Some(strength),
            secure: true,
            internet: network::Connectivity::Full,
        }),
        wired: vec![],
        vpns: vec![],
        busy: false,
    }
}

/// A cable with link but no address yet, Wi-Fi off (the owner's work
/// desktop, 2026-10-28): the glyph is the cable, muted.
pub fn wired_waiting() -> network::Model {
    network::Model {
        available: true,
        connectivity: network::Connectivity::None,
        wired: vec![network::Wired {
            dev: "enp3s0".into(),
            state: network::DeviceState::Connecting("getting IP configuration".into()),
            carrier: true,
            speed_mbps: Some(1000),
            max_speed_mbps: Some(1000),
            partner_max_mbps: Some(1000),
            connection: Some("Wired connection 1".into()),
            internet: network::Connectivity::None,
            autoconnect: true,
            reason: 5,
            driver: "igc".into(),
        }],
        busy: true,
        ..network::Model::default()
    }
}

/// On Wi-Fi behind a sign-in page (a hotel, a café).
pub fn portal(ssid: &str) -> network::Model {
    let mut m = wifi(ssid, 64);
    m.connectivity = network::Connectivity::Portal;
    if let Some(u) = m.uplink.as_mut() {
        u.internet = network::Connectivity::Portal;
    }
    m
}

/// A Bluetooth adapter that is on, with these devices connected.
pub fn bluetooth_on(connected: &[(&str, bluetooth::DeviceKind, Option<u8>)]) -> bluetooth::Model {
    bluetooth::Model {
        available: true,
        adapter: Some(bluetooth::Adapter {
            name: "ewe".into(),
            powered: true,
            discovering: false,
            blocked: false,
            discoverable: false,
        }),
        devices: connected
            .iter()
            .enumerate()
            .map(|(i, (name, kind, battery))| bluetooth::Device {
                address: format!("AA:BB:CC:DD:EE:{i:02X}"),
                name: (*name).into(),
                kind: *kind,
                icon: String::new(),
                paired: true,
                trusted: true,
                connected: true,
                battery: *battery,
            })
            .collect(),
        nearby: vec![],
    }
}

/// The pairing agent asking whether a passkey matches.
pub fn pairing_question(name: &str, passkey: &str) -> bluetooth::AgentModel {
    bluetooth::AgentModel {
        registered: true,
        reason: String::new(),
        request: Some(bluetooth::Request {
            id: 1,
            kind: bluetooth::RequestKind::Confirm,
            device: bluetooth::AgentDevice {
                address: "AA:BB:CC:DD:EE:01".into(),
                name: name.into(),
                icon: "phone".into(),
                paired: false,
                trusted: false,
            },
            passkey: Some(passkey.into()),
            entered: 0,
            service: None,
        }),
    }
}

/// A laptop battery.
pub fn battery(percent: f32, state: power::ChargeState) -> power::Model {
    power::Model {
        available: true,
        battery: Some(power::Battery { percent, state, time_left: None, low: percent < 10.0 }),
        on_ac: matches!(
            state,
            power::ChargeState::Charging | power::ChargeState::Full | power::ChargeState::NotCharging
        ),
        profile: Some(power::Profile::Balanced),
        profiles: vec![power::Profile::PowerSaver, power::Profile::Balanced, power::Profile::Performance],
    }
}

/// This computer is shared, with these people connected.
pub fn sharing(connected: &[&str]) -> sharing::Model {
    sharing::Model {
        available: true,
        sharing: true,
        port: Some(3933),
        connected: connected
            .iter()
            .enumerate()
            .map(|(i, n)| sharing::Person {
                id: format!("c0ffee{i:02}"),
                name: (*n).into(),
                from: Some(format!("100.90.0.{}", i + 2)),
                since: None,
            })
            .collect(),
        pairing: false,
        allowed: connected.len() as u32,
    }
}

/// An SSH session to `host`.
pub fn ssh_session(host: &str) -> ssh::Model {
    ssh::Model { available: true, sessions: vec![ssh::Session { host: host.into(), pid: 4242 }], tunnels: vec![] }
}

/// ewe Sync in this state.
pub fn sync(state: sync::SyncState, problems: u32) -> sync::Model {
    sync::Model { available: true, state, detail: String::new(), problems }
}

/// A laptop's session: the lid, unlocked, on its own.
pub fn laptop_session(lid_closed: bool) -> session::Model {
    session::Model {
        available: true,
        session: Some("3".into()),
        active: true,
        has_lid: true,
        lid_closed,
        on_external_power: true,
        delay_max_ms: 5000,
        inhibitors: vec![session::Inhibitor {
            what: "handle-lid-switch".into(),
            who: "ewe".into(),
            why: "Shell owns clamshell policy".into(),
            mode: "block".into(),
            uid: 1000,
            pid: 4242,
        }],
        ..session::Model::default()
    }
}

/// Game mode on at this level, turned on by hand.
pub fn game(level: game::Level) -> game::Model {
    game::Model {
        available: true,
        on: true,
        level,
        reasons: vec![game::Reason::Manual],
        since: Some(1_796_700_000),
        steps: vec!["animations off".into()],
    }
}

/// Updates waiting.
pub fn updates(repo: u32, aur: u32) -> updates::Model {
    updates::Model { available: true, repo, aur, checked: true, busy: false }
}

// ---- the shell's servers (notifications, tray, MPRIS, polkit) ------------

/// One plain notification from `app`.
pub fn notification(id: u32, app: &str, summary: &str, body: &str) -> crate::notifications::Notification {
    use crate::notifications::{Notification, Urgency};
    Notification {
        id,
        app_name: app.into(),
        app_icon: String::new(),
        summary: summary.into(),
        body: body.into(),
        body_text: crate::notifications::strip_markup(body),
        actions: vec![],
        urgency: Urgency::Normal,
        timeout_ms: -1,
        time: 1_789_000_000,
        desktop_entry: String::new(),
        category: String::new(),
        resident: false,
        transient: false,
        image: None,
        image_path: String::new(),
        display_app_name: String::new(),
        reply: None,
        phone: None,
    }
}

/// A phone's message (KDE Connect) with an inline reply.
pub fn phone_message(id: u32, phone: &str, app: &str, from: &str, text: &str) -> crate::notifications::Notification {
    use crate::notifications::{Action, Reply, phone_note};
    let mut n = notification(id, "KDE Connect", from, text);
    n.display_app_name = app.into();
    n.actions = vec![Action { key: "default".into(), label: "Open".into() }];
    n.reply = Some(Reply { label: "Reply".into(), placeholder: format!("Reply to {from}"), submit: String::new() });
    n.phone = phone_note("KDE Connect", "", "", phone, app);
    n
}

/// The notification server with these in its history.
pub fn notifications(list: Vec<crate::notifications::Notification>) -> crate::notifications::Model {
    crate::notifications::Model { available: true, reason: String::new(), dnd: false, held: false, notifications: list }
}

/// A tray with these items (`(id, title, icon name)`).
pub fn tray(items: &[(&str, &str, &str)]) -> crate::tray::Model {
    use crate::tray::{Item, Model};
    Model {
        available: true,
        items: items
            .iter()
            .enumerate()
            .map(|(i, (id, title, icon))| Item {
                key: format!(":1.{}/StatusNotifierItem", 40 + i),
                service: format!(":1.{}", 40 + i),
                path: "/StatusNotifierItem".into(),
                unique: format!(":1.{}", 40 + i),
                id: (*id).into(),
                title: (*title).into(),
                icon_name: (*icon).into(),
                menu: Some("/MenuBar".into()),
                ..Item::default()
            })
            .collect(),
    }
}

/// One player playing `title` by `artist`, a third of the way in.
pub fn playing(identity: &str, title: &str, artist: &str) -> crate::mpris::Model {
    use crate::mpris::{Model, Player, Status};
    let bus_name = format!("org.mpris.MediaPlayer2.{}", identity.to_lowercase().replace(' ', ""));
    Model {
        available: true,
        active: Some(bus_name.clone()),
        players: vec![Player {
            bus_name,
            identity: identity.into(),
            status: Status::Playing,
            title: title.into(),
            artist: artist.into(),
            length_us: Some(240_000_000),
            position_us: Some(80_000_000),
            rate: 1.0,
            can_play: true,
            can_pause: true,
            can_go_next: true,
            can_go_previous: true,
            can_seek: true,
            ..Player::default()
        }],
    }
}

/// The polkit agent asking for the password on behalf of `app`.
pub fn polkit_prompt(app: &str, command_line: &str) -> crate::polkit::Model {
    use crate::polkit::{Model, Prompt, Request, Requester};
    Model {
        available: true,
        reason: String::new(),
        request: Some(Request {
            id: 1,
            action_id: "org.freedesktop.policykit.exec".into(),
            message: format!("Authentication is needed to run `{command_line}' as the super user"),
            icon_name: String::new(),
            requester: Requester { name: app.into(), icon: String::new() },
            command_line: Some(command_line.into()),
            user: "ewe".into(),
            prompt: Some(Prompt { text: "Password: ".into(), echo: false }),
            checking: false,
            info: None,
            failure: None,
            failures: 0,
        }),
        queued: 0,
    }
}

// ---- hyprland (main) --------------------------------------------------------

/// Two displays, ewe's workspace numbering (ten ids per display), a window
/// in front and two keyboard layouts (no window list: see [`windows`]).
pub fn hyprland() -> crate::hyprland::Model {
    use crate::hyprland::{Keyboard, Model, Monitor, Window, Workspace};
    let monitor = |id: i64, name: &str, x: i32, focused: bool, ws: i64| Monitor {
        id,
        name: name.into(),
        description: "HP Z27".into(),
        width: 3840,
        height: 2160,
        x,
        y: 0,
        scale: 1.25,
        focused,
        active_workspace: ws,
        special_workspace: None,
        disabled: false,
    };
    let ws = |id: i64, monitor: &str, windows: u32| Workspace {
        id,
        name: id.to_string(),
        monitor: monitor.into(),
        windows,
        fullscreen: false,
    };
    Model {
        available: true,
        monitors: vec![monitor(0, "DP-1", 0, true, 2), monitor(1, "HDMI-A-1", 3072, false, 11)],
        workspaces: vec![ws(1, "DP-1", 3), ws(2, "DP-1", 1), ws(11, "HDMI-A-1", 2)],
        active_workspace: Some(2),
        active_window: Some(Window {
            address: "0x5a1d3c0".into(),
            class: "ewe-web".into(),
            title: "ewe — RFC-016".into(),
            workspace: 2,
            pid: 4242,
            floating: false,
            fullscreen: false,
            xwayland: false,
        }),
        keyboard: Some(Keyboard {
            name: "at-translated-set-2-keyboard".into(),
            layout: "English (US)".into(),
            layouts: vec!["us".into(), "ge".into()],
            index: 0,
        }),
        // no window list: the shots that use this draw no window tiles
        clients: Vec::new(),
    }
}

/// [`hyprland`] with its window list: the window in front, a second one on
/// the same workspace and a minimized one.
pub fn windows() -> crate::hyprland::Model {
    use crate::hyprland::Client;
    let mut m = hyprland();
    let w = |address: &str, class: &str, title: &str, workspace: i64, name: &str, history: i64| Client {
        address: address.into(),
        class: class.into(),
        title: title.into(),
        initial_class: class.into(),
        workspace,
        workspace_name: name.into(),
        monitor: 0,
        pid: 4242,
        focus_history: history,
        ..Client::default()
    };
    m.clients = vec![
        w("0x5a1d3c0", "ewe-web", "ewe — RFC-016", 2, "2", 0),
        w("0x5a1d3d0", "kitty", "~", 2, "2", 1),
        w("0x5a1d3e0", "ewe-player", "A song", -98, "special:minimized", 2),
    ];
    m
}
