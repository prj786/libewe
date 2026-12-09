//! The shell's servers end to end on a PRIVATE bus, with fakes only:
//! notifications (and the read-only observer), the tray (and the read-only
//! view), MPRIS, the polkit agent. Never the person's session — the servers
//! claim real names here (`org.freedesktop.Notifications`, the tray's
//! watcher), so the guard refuses anything but a private bus:
//!
//! ```sh
//! EWE_SYSTEM_PRIVATE_BUS=1 dbus-run-session -- cargo test -p ewe-system --test bus_servers -- --ignored --test-threads=1
//! ```
#![cfg(all(feature = "notifications", feature = "tray", feature = "mpris", feature = "polkit"))]

mod common;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{Seen, private_bus};
use ewe_system::Bus;
use zbus::blocking::Connection;
use zbus::blocking::connection::Builder;
use zbus::interface;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{Array, Dict, OwnedObjectPath, OwnedValue, Signature, StructureBuilder, Value};

const IGNORE: &str = "needs a private bus: EWE_SYSTEM_PRIVATE_BUS=1 dbus-run-session -- cargo test -p ewe-system --test bus_servers -- --ignored --test-threads=1";

/// The signals of one interface a client receives, as `member(args)` text.
fn listen(conn: &Connection, interface: &str) -> Seen<String> {
    let seen = Seen::new();
    let s = seen.clone();
    let text = format!("type='signal',interface='{interface}'");
    let rule = zbus::MatchRule::try_from(text.as_str()).unwrap();
    let it = zbus::blocking::MessageIterator::for_match_rule(rule, conn, None).unwrap();
    std::thread::spawn(move || {
        for m in it {
            let Ok(m) = m else { continue };
            let member = m.header().member().map(|m| m.to_string()).unwrap_or_default();
            let text = if let Ok((id, s)) = m.body().deserialize::<(u32, String)>() {
                format!("{member}({id}, {s})")
            } else if let Ok((a, b)) = m.body().deserialize::<(u32, u32)>() {
                format!("{member}({a}, {b})")
            } else {
                format!("{member}()")
            };
            s.push(text);
        }
    });
    seen
}

fn session() -> Connection {
    Builder::session().unwrap().build().unwrap()
}

// ------------------------------------------------------------ notifications

fn image_data() -> Value<'static> {
    // 2×1 RGB, row stride 6
    StructureBuilder::new()
        .add_field(2i32)
        .add_field(1i32)
        .add_field(6i32)
        .add_field(false)
        .add_field(8i32)
        .add_field(3i32)
        .add_field(vec![255u8, 0, 0, 0, 255, 0])
        .build()
        .unwrap()
        .into()
}

#[allow(clippy::too_many_arguments)]
fn notify(
    c: &Connection,
    app: &str,
    replaces: u32,
    summary: &str,
    body: &str,
    actions: &[&str],
    hints: HashMap<&str, Value<'_>>,
    timeout: i32,
) -> u32 {
    use ewe_system::notifications::{NAME, PATH};
    c.call_method(Some(NAME), PATH, Some(NAME), "Notify", &(app, replaces, "", summary, body, actions, hints, timeout))
        .expect("Notify")
        .body()
        .deserialize()
        .unwrap()
}

#[test]
#[ignore = "needs a private bus"]
fn notifications_server_observer_reply_phone_and_tokens() {
    use ewe_system::notifications::{self, CloseReason, Event, Model, NAME, PATH, Urgency};
    if !private_bus() {
        return;
    }
    let _ = IGNORE;
    let events: Seen<Event> = Seen::new();
    let e = events.clone();
    let server = notifications::serve_on(Bus::Session, move |ev| e.push(ev));
    events.wait_for(|e| matches!(e, Event::Model(m) if m.available));

    // a read-only observer beside it (BecomeMonitor: it can only listen)
    let observed: Seen<Model> = Seen::new();
    let o = observed.clone();
    let _observer = notifications::observe_on(Bus::Session, move |m| o.push(m));
    observed.wait_for(|m| m.available);

    let client = session();
    let signals = listen(&client, NAME);
    let caps: Vec<String> =
        client.call_method(Some(NAME), PATH, Some(NAME), "GetCapabilities", &()).unwrap().body().deserialize().unwrap();
    for c in ["actions", "body", "inline-reply", "x-kde-display-appname", "persistence"] {
        assert!(caps.iter().any(|x| x == c), "{c} in {caps:?}");
    }
    // the body is drawn as plain words: markup is stripped, never drawn, so
    // it is not promised (a spec-following app then sends plain text)
    assert!(!caps.iter().any(|x| x == "body-markup" || x == "body-hyperlinks"), "{caps:?}");

    // a phone's message, with a picture and an inline reply
    let hints = HashMap::from([
        ("x-kdeconnect-source-device", Value::from("a1b2c3")),
        ("x-kde-origin-name", Value::from("Pixel 8")),
        ("x-kde-display-appname", Value::from("Signal")),
        ("x-kde-reply-placeholder-text", Value::from("Reply to Ana")),
        ("urgency", Value::U8(1)),
        ("image-data", image_data()),
    ]);
    let id = notify(
        &client,
        "KDE Connect",
        0,
        "Ana",
        "See you <b>at 8</b> &amp; bring cake",
        &["default", "Open", "inline-reply", "Reply"],
        hints,
        -1,
    );
    let n = events.wait_for(|e| matches!(e, Event::Notified { notification, .. } if notification.id == id));
    let Event::Notified { notification: n, popup } = n else { unreachable!() };
    assert!(popup);
    assert_eq!(
        (n.summary.as_str(), n.body_text.as_str(), n.urgency),
        ("Ana", "See you at 8 & bring cake", Urgency::Normal)
    );
    assert_eq!(n.body, "See you <b>at 8</b> &amp; bring cake", "the markup is kept as sent");
    let phone = n.phone.clone().expect("a phone note");
    assert_eq!(
        (phone.app.as_str(), phone.phone.as_str(), phone.key.as_str()),
        ("Signal", "Pixel 8", "Pixel 8\u{1f}Signal")
    );
    assert_eq!(n.reply.as_ref().map(|r| r.placeholder.as_str()), Some("Reply to Ana"));
    assert_eq!(n.actions.iter().map(|a| a.key.as_str()).collect::<Vec<_>>(), ["default"]);
    assert_eq!(n.image.as_ref().map(|i| &i.rgba[..]), Some(&[255u8, 0, 0, 255, 0, 255, 0, 255][..]));
    let seen = observed.wait_for(|m| m.notifications.iter().any(|x| x.id == id));
    assert_eq!(seen.notifications[0].phone, n.phone, "the observer reads the same notification");

    // the inline reply, then a click on the card with an activation token
    assert!(server.reply(id, "On my way"));
    signals.wait_for(|s| s == &format!("NotificationReplied({id}, On my way)"));
    server.invoke(id, "default", Some("token-42"));
    signals.wait_for(|s| s == &format!("NotificationClosed({id}, 2)"));
    let all = signals.all();
    let token = all.iter().position(|s| s == &format!("ActivationToken({id}, token-42)")).expect("the token");
    let action = all.iter().position(|s| s == &format!("ActionInvoked({id}, default)")).expect("the action");
    assert!(token < action, "the token goes before the action: {all:?}");
    events.wait_for(|e| matches!(e, Event::Model(m) if m.notifications.is_empty()));
    observed.wait_for(|m| m.notifications.is_empty());

    // replaced in place, then closed by the app
    let a = notify(&client, "Firefox", 0, "Download", "50%", &[], HashMap::new(), 0);
    let b = notify(&client, "Firefox", a, "Download", "100%", &[], HashMap::new(), 0);
    assert_eq!(a, b);
    let m = events.wait_for(|e| matches!(e, Event::Model(m) if m.notifications.iter().any(|n| n.body == "100%")));
    let Event::Model(m) = m else { unreachable!() };
    assert_eq!(m.notifications.len(), 1);
    client.call_method(Some(NAME), PATH, Some(NAME), "CloseNotification", &(a,)).unwrap();
    events.wait_for(|e| matches!(e, Event::Closed { id, reason: CloseReason::Closed } if *id == a));
    signals.wait_for(|s| s == &format!("NotificationClosed({a}, 3)"));

    // game mode holds banners, DND lets critical ones through
    server.set_held(true);
    notify(&client, "x", 0, "held", "", &[], HashMap::new(), -1);
    events.wait_for(|e| matches!(e, Event::Notified { notification, popup: false } if notification.summary == "held"));
    server.set_held(false);
    server.set_dnd(true);
    notify(&client, "x", 0, "quiet", "", &[], HashMap::new(), -1);
    notify(&client, "x", 0, "loud", "", &[], HashMap::from([("urgency", Value::U8(2))]), -1);
    events.wait_for(|e| matches!(e, Event::Notified { notification, popup: false } if notification.summary == "quiet"));
    events.wait_for(|e| matches!(e, Event::Notified { notification, popup: true } if notification.summary == "loud"));

    // a second server never takes the name
    let other: Seen<Event> = Seen::new();
    let o2 = other.clone();
    let _second = notifications::serve_on(Bus::Session, move |ev| o2.push(ev));
    let refused = other.wait_for(|e| matches!(e, Event::Model(m) if !m.available && !m.reason.is_empty()));
    let Event::Model(refused) = refused else { unreachable!() };
    assert!(refused.reason.starts_with("another notification server is running"), "{}", refused.reason);
    assert_eq!(server.model().notifications.len(), 3, "the first server keeps serving");

    // dropping the server gives the name back
    drop(server);
    let has_owner = |c: &Connection| -> bool {
        c.call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "NameHasOwner",
            &(NAME,),
        )
        .unwrap()
        .body()
        .deserialize()
        .unwrap()
    };
    for _ in 0..50 {
        if !has_owner(&client) {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!has_owner(&client));
    observed.wait_for(|m| !m.available);
}

// --------------------------------------------------------------------- tray

#[derive(Default)]
struct App {
    title: String,
    item_is_menu: bool,
    quit_label: String,
    calls: Vec<String>,
}

type Shared = Arc<Mutex<App>>;

struct Item(Shared);

type Pixmaps = Vec<(i32, i32, Vec<u8>)>;
type Layout = (u32, (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>));

#[interface(name = "org.kde.StatusNotifierItem")]
impl Item {
    fn activate(&self, x: i32, y: i32) {
        self.0.lock().unwrap().calls.push(format!("Activate {x} {y}"));
    }
    fn secondary_activate(&self, x: i32, y: i32) {
        self.0.lock().unwrap().calls.push(format!("SecondaryActivate {x} {y}"));
    }
    fn context_menu(&self, x: i32, y: i32) {
        self.0.lock().unwrap().calls.push(format!("ContextMenu {x} {y}"));
    }
    fn scroll(&self, delta: i32, orientation: String) {
        self.0.lock().unwrap().calls.push(format!("Scroll {delta} {orientation}"));
    }
    #[zbus(property)]
    fn id(&self) -> String {
        "fake-applet".into()
    }
    #[zbus(property)]
    fn category(&self) -> String {
        "Hardware".into()
    }
    #[zbus(property)]
    fn title(&self) -> String {
        self.0.lock().unwrap().title.clone()
    }
    #[zbus(property)]
    fn status(&self) -> String {
        "Active".into()
    }
    #[zbus(property)]
    fn icon_name(&self) -> String {
        "bluetooth-active".into()
    }
    #[zbus(property)]
    fn icon_pixmap(&self) -> Pixmaps {
        vec![(2, 2, vec![255; 16])]
    }
    #[zbus(property)]
    fn tool_tip(&self) -> (String, Pixmaps, String, String) {
        (String::new(), vec![], "Fake".into(), "a <b>fake</b> item".into())
    }
    #[zbus(property)]
    fn menu(&self) -> OwnedObjectPath {
        OwnedObjectPath::try_from("/MenuBar").unwrap()
    }
    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        self.0.lock().unwrap().item_is_menu
    }
}

struct Menu(Shared);

fn node(id: i32, props: Vec<(&str, Value<'static>)>, children: Vec<Value<'static>>) -> Value<'static> {
    let mut dict = Dict::new(&Signature::Str, &Signature::Variant);
    for (k, v) in props {
        dict.append(Value::from(k.to_owned()), Value::Value(Box::new(v))).unwrap();
    }
    let mut array = Array::new(&Signature::Variant);
    for c in children {
        array.append(Value::Value(Box::new(c))).unwrap();
    }
    StructureBuilder::new()
        .add_field(id)
        .append_field(Value::Dict(dict))
        .append_field(Value::Array(array))
        .build()
        .unwrap()
        .into()
}

#[interface(name = "com.canonical.dbusmenu")]
impl Menu {
    fn get_layout(&self, _parent: i32, _depth: i32, _names: Vec<String>) -> Layout {
        let quit = self.0.lock().unwrap().quit_label.clone();
        let children = vec![
            node(1, vec![("label", Value::from("_Devices…")), ("icon-name", Value::from("bluetooth"))], vec![]),
            node(2, vec![("type", Value::from("separator"))], vec![]),
            node(
                3,
                vec![
                    ("label", Value::from("Show icon")),
                    ("toggle-type", Value::from("checkmark")),
                    ("toggle-state", Value::I32(1)),
                ],
                vec![],
            ),
            node(
                4,
                vec![("label", Value::from("Recent")), ("children-display", Value::from("submenu"))],
                vec![node(5, vec![("label", Value::from("Phone"))], vec![])],
            ),
            node(6, vec![("label", Value::from(quit))], vec![]),
        ];
        let props =
            HashMap::from([("children-display".to_owned(), OwnedValue::try_from(Value::from("submenu")).unwrap())]);
        (7, (0, props, children.into_iter().map(|c| OwnedValue::try_from(c).unwrap()).collect()))
    }
    fn about_to_show(&self, id: i32) -> bool {
        self.0.lock().unwrap().calls.push(format!("AboutToShow {id}"));
        false
    }
    fn event(&self, id: i32, event_id: String, _data: OwnedValue, _timestamp: u32) {
        self.0.lock().unwrap().calls.push(format!("Event {id} {event_id}"));
    }
}

/// A fake app with an item and a menu. `well_known`: registers as a bus
/// name (KDE style), else as an object path (Ayatana style).
fn fake_app(well_known: Option<&str>, item_path: &str, app: Shared) -> Connection {
    use ewe_system::tray::{WATCHER, WATCHER_PATH};
    let mut b = Builder::session()
        .unwrap()
        .serve_at(item_path, Item(app.clone()))
        .unwrap()
        .serve_at("/MenuBar", Menu(app))
        .unwrap();
    if let Some(name) = well_known {
        b = b.name(name).unwrap();
    }
    let conn = b.build().unwrap();
    let service = well_known.map(str::to_owned).unwrap_or_else(|| item_path.to_owned());
    conn.call_method(Some(WATCHER), WATCHER_PATH, Some(WATCHER), "RegisterStatusNotifierItem", &(service.as_str(),))
        .unwrap();
    conn
}

/// Waits until the NEWEST item list (of the server's events) satisfies `ok`.
fn latest_items(
    events: &Seen<ewe_system::tray::Event>,
    ok: impl Fn(&ewe_system::tray::Model) -> bool,
) -> ewe_system::tray::Model {
    for _ in 0..500 {
        let last = events.all().into_iter().rev().find_map(|e| match e {
            ewe_system::tray::Event::Model(m) => Some(m),
            _ => None,
        });
        if let Some(m) = last.filter(|m| ok(m)) {
            return m;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the item list never got there: {:#?}", events.all().last());
}

/// Waits until the NEWEST model of a read-only view satisfies `ok`.
fn latest<M: Clone + std::fmt::Debug>(seen: &Seen<M>, ok: impl Fn(&M) -> bool) -> M {
    for _ in 0..500 {
        if let Some(m) = seen.all().last().filter(|m| ok(m)) {
            return m.clone();
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("never got there: {:#?}", seen.all().last());
}

fn wait_call(app: &Shared, call: &str) {
    for _ in 0..500 {
        if app.lock().unwrap().calls.iter().any(|c| c == call) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the app never got {call:?}; it got {:?}", app.lock().unwrap().calls);
}

#[test]
#[ignore = "needs a private bus"]
fn tray_server_menus_and_the_read_only_view() {
    use ewe_system::tray::{self, Event, ItemStatus, Toggle, WATCHER};
    if !private_bus() {
        return;
    }
    let events: Seen<Event> = Seen::new();
    let e = events.clone();
    let tray = tray::serve_on(Bus::Session, move |ev| e.push(ev));
    events.wait_for(|e| matches!(e, Event::Model(m) if m.available));
    let items = |n: usize| move |e: &Event| matches!(e, Event::Model(m) if m.items.len() == n);

    // the read-only view of the same watcher
    let view: Seen<tray::Model> = Seen::new();
    let v = view.clone();
    let _view = tray::watch_on(Bus::Session, move |m| v.push(m));
    view.wait_for(|m| m.available);

    // a KDE-style item, registered by bus name
    let app: Shared = Arc::new(Mutex::new(App { title: "Fake".into(), quit_label: "_Quit".into(), ..App::default() }));
    let name = format!("org.kde.StatusNotifierItem-{}-1", std::process::id());
    let app_conn = fake_app(Some(&name), "/StatusNotifierItem", app.clone());
    let Event::Model(m) = events.wait_for(items(1)) else { unreachable!() };
    let item = &m.items[0];
    let key = format!("{name}/StatusNotifierItem");
    assert_eq!(item.key, key);
    assert_eq!(
        (item.id.as_str(), item.title.as_str(), item.icon_name.as_str()),
        ("fake-applet", "Fake", "bluetooth-active")
    );
    assert_eq!((item.status, item.icon_pixmaps.len(), item.icon_pixmaps[0].width), (ItemStatus::Active, 1, 2));
    assert_eq!((item.tooltip.title.as_str(), item.tooltip.text.as_str()), ("Fake", "a fake item"));
    assert_eq!(item.menu.as_deref(), Some("/MenuBar"));
    let seen = view.wait_for(|m| m.items.len() == 1);
    assert_eq!(seen.items[0], *item, "the read-only view sees the same item");

    // a signal makes both read it again (no polling)
    app.lock().unwrap().title = "Fake, renamed".into();
    app_conn.emit_signal(None::<&str>, "/StatusNotifierItem", "org.kde.StatusNotifierItem", "NewTitle", &()).unwrap();
    events.wait_for(|e| matches!(e, Event::Model(m) if m.items.first().is_some_and(|i| i.title == "Fake, renamed")));
    view.wait_for(|m| m.items.first().is_some_and(|i| i.title == "Fake, renamed"));

    // clicks and the wheel reach the app
    tray.activate(&key, 0, 0);
    wait_call(&app, "Activate 0 0");
    tray.secondary_activate(&key, 0, 0);
    wait_call(&app, "SecondaryActivate 0 0");
    tray.scroll(&key, -3, false);
    wait_call(&app, "Scroll -3 vertical");

    // a right click on an item with a menu fetches the menu
    tray.context_menu(&key, 0, 0);
    let Event::Menu(menu) = events.wait_for(|e| matches!(e, Event::Menu(_))) else { unreachable!() };
    assert_eq!(menu.item, key);
    let shown: Vec<i32> = menu.root.shown_children().iter().map(|n| n.id).collect();
    assert_eq!(shown, [1, 2, 3, 4, 6]);
    assert_eq!(menu.root.find(1).unwrap().label, "Devices…");
    assert_eq!(menu.root.find(3).unwrap().toggle, Toggle::Check(true));
    assert!(menu.root.find(4).unwrap().submenu);
    wait_call(&app, "AboutToShow 0");
    wait_call(&app, "Event 0 opened");
    assert!(
        !app.lock().unwrap().calls.iter().any(|c| c.starts_with("ContextMenu")),
        "it has a DBusMenu: no ContextMenu call"
    );

    // the app changes its menu while it is open: the new one arrives
    app.lock().unwrap().quit_label = "Quit Fake".into();
    app_conn.emit_signal(None::<&str>, "/MenuBar", "com.canonical.dbusmenu", "LayoutUpdated", &(8u32, 0i32)).unwrap();
    events.wait_for(|e| matches!(e, Event::Menu(m) if m.root.find(6).is_some_and(|n| n.label == "Quit Fake")));

    // a submenu, a choice, closing
    tray.submenu_opened(&key, 4);
    wait_call(&app, "AboutToShow 4");
    wait_call(&app, "Event 4 opened");
    tray.menu_clicked(&key, 6);
    wait_call(&app, "Event 6 clicked");
    tray.close_menu(&key);
    wait_call(&app, "Event 0 closed");
    // closed: a layout change no longer sends a menu
    let menus = events.all().iter().filter(|e| matches!(e, Event::Menu(_))).count();
    app_conn.emit_signal(None::<&str>, "/MenuBar", "com.canonical.dbusmenu", "LayoutUpdated", &(9u32, 0i32)).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(events.all().iter().filter(|e| matches!(e, Event::Menu(_))).count(), menus);

    // an Ayatana-style item: registered by object path, only a menu — a
    // click opens the menu instead of Activate
    let ayatana: Shared = Arc::new(Mutex::new(App {
        title: "Indicator".into(),
        item_is_menu: true,
        quit_label: "Quit".into(),
        ..App::default()
    }));
    let ayatana_conn = fake_app(None, "/org/ayatana/NotificationItem/fake", ayatana.clone());
    let Event::Model(m) = events.wait_for(items(2)) else { unreachable!() };
    let second = m.items[1].clone();
    assert_eq!(second.key, format!("{}/org/ayatana/NotificationItem/fake", ayatana_conn.unique_name().unwrap()));
    assert!(second.item_is_menu);
    tray.activate(&second.key, 0, 0);
    events.wait_for(|e| matches!(e, Event::Menu(m) if m.item == second.key));
    assert!(!ayatana.lock().unwrap().calls.iter().any(|c| c.starts_with("Activate")));
    tray.close_menu(&second.key);

    // a second tray on the same bus: the watcher's name is taken, it only hosts
    let first_owner: String = app_conn
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "GetNameOwner",
            &(WATCHER,),
        )
        .unwrap()
        .body()
        .deserialize()
        .unwrap();
    let other: Seen<Event> = Seen::new();
    let o = other.clone();
    let _second_tray = tray::serve_on(Bus::Session, move |ev| o.push(ev));
    other.wait_for(|e| matches!(e, Event::Model(m) if m.available && m.items.len() == 2));
    let owner_now: String = app_conn
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "GetNameOwner",
            &(WATCHER,),
        )
        .unwrap()
        .body()
        .deserialize()
        .unwrap();
    assert_eq!(owner_now, first_owner, "the name stays with the first watcher");

    // an app that quits leaves the tray (and the view)
    drop(app_conn);
    let m = latest_items(&events, |m| m.items.len() == 1);
    assert_eq!(m.items[0].key, second.key);
    latest(&view, |m| m.items.len() == 1 && m.items[0].key == second.key);
    drop(ayatana_conn);
    latest_items(&events, |m| m.items.is_empty());
    latest(&view, |m| m.items.is_empty());
}

// -------------------------------------------------------------------- MPRIS

struct Player {
    playing: bool,
    title: String,
    calls: Arc<Mutex<Vec<String>>>,
}

#[interface(name = "org.mpris.MediaPlayer2.Player")]
impl Player {
    async fn play_pause(&mut self, #[zbus(signal_emitter)] e: SignalEmitter<'_>) {
        self.playing = !self.playing;
        self.calls.lock().unwrap().push("PlayPause".into());
        let _ = self.playback_status_changed(&e).await;
    }
    fn next(&mut self) {
        self.calls.lock().unwrap().push("Next".into());
    }
    fn seek(&mut self, offset: i64) {
        self.calls.lock().unwrap().push(format!("Seek {offset}"));
    }
    fn set_position(&mut self, track: OwnedObjectPath, position: i64) {
        self.calls.lock().unwrap().push(format!("SetPosition {} {position}", track.as_str()));
    }
    #[zbus(property)]
    fn playback_status(&self) -> String {
        if self.playing { "Playing".into() } else { "Paused".into() }
    }
    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedValue> {
        HashMap::from([
            ("xesam:title".to_owned(), OwnedValue::try_from(Value::from(self.title.clone())).unwrap()),
            ("xesam:artist".to_owned(), OwnedValue::try_from(Value::from(vec!["Ewe", "Lamb"])).unwrap()),
            ("mpris:length".to_owned(), OwnedValue::from(200_000_000i64)),
            (
                "mpris:trackid".to_owned(),
                OwnedValue::try_from(Value::ObjectPath("/org/fake/track/1".try_into().unwrap())).unwrap(),
            ),
        ])
    }
    #[zbus(property)]
    fn position(&self) -> i64 {
        30_000_000
    }
    #[zbus(property)]
    fn rate(&self) -> f64 {
        1.0
    }
    #[zbus(property)]
    fn can_play(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_pause(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_seek(&self) -> bool {
        true
    }
}

struct Root;

#[interface(name = "org.mpris.MediaPlayer2")]
impl Root {
    #[zbus(property)]
    fn identity(&self) -> String {
        "Fake Player".into()
    }
    #[zbus(property)]
    fn desktop_entry(&self) -> String {
        "fake-player".into()
    }
}

#[test]
#[ignore = "needs a private bus"]
fn mpris_players_and_their_actions() {
    use ewe_system::mpris::{self, Status};
    if !private_bus() {
        return;
    }
    let seen: Seen<mpris::Model> = Seen::new();
    let s = seen.clone();
    let _w = mpris::watch_on(Bus::Session, move |m| s.push(m));
    seen.wait_for(|m| !m.available);

    let calls = Arc::new(Mutex::new(Vec::new()));
    let a = common::serve("org.mpris.MediaPlayer2.fakea", |b| {
        b.serve_at("/org/mpris/MediaPlayer2", Player { playing: false, title: "Song A".into(), calls: calls.clone() })?
            .serve_at("/org/mpris/MediaPlayer2", Root)
    });
    let m = seen.wait_for(|m| m.available);
    let p = m.active_player().expect("the player");
    assert_eq!(
        (p.identity.as_str(), p.desktop_entry.as_str(), p.title.as_str(), p.artist.as_str()),
        ("Fake Player", "fake-player", "Song A", "Ewe, Lamb")
    );
    assert_eq!((p.status, p.length_us, p.position_us), (Status::Paused, Some(200_000_000), Some(30_000_000)));

    let other_calls = Arc::new(Mutex::new(Vec::new()));
    let _b = common::serve("org.mpris.MediaPlayer2.fakeb", |b| {
        b.serve_at(
            "/org/mpris/MediaPlayer2",
            Player { playing: false, title: "Song B".into(), calls: other_calls.clone() },
        )
    });
    seen.wait_for(|m| m.players.len() == 2 && m.active.as_deref() == Some("org.mpris.MediaPlayer2.fakeb"));

    // playing A makes it the active one (the player that started last)
    mpris::play_pause(&Bus::Session, "org.mpris.MediaPlayer2.fakea").unwrap();
    seen.wait_for(|m| {
        m.active.as_deref() == Some("org.mpris.MediaPlayer2.fakea")
            && m.active_player().unwrap().status == Status::Playing
    });
    mpris::next(&Bus::Session, "org.mpris.MediaPlayer2.fakea").unwrap();
    mpris::seek(&Bus::Session, "org.mpris.MediaPlayer2.fakea", -5_000_000).unwrap();
    mpris::set_position(&Bus::Session, "org.mpris.MediaPlayer2.fakea", "/org/fake/track/1", 1_000_000).unwrap();
    assert_eq!(*calls.lock().unwrap(), ["PlayPause", "Next", "Seek -5000000", "SetPosition /org/fake/track/1 1000000"]);
    assert!(other_calls.lock().unwrap().is_empty());

    drop(a);
    seen.wait_for(|m| m.players.len() == 1 && m.active.as_deref() == Some("org.mpris.MediaPlayer2.fakeb"));
}

// ------------------------------------------------------------------- polkit

mod polkit_fakes {
    use super::*;
    use ewe_system::polkit::{AGENT_IFACE, AGENT_PATH};

    /// What a registration carried.
    #[derive(Debug, Clone)]
    pub struct Registration {
        pub sender: String,
        pub kind: String,
        pub session: String,
        pub locale: String,
        pub path: String,
    }

    /// The fake polkitd: remembers agents per session, refuses a second one.
    pub struct FakeAuthority {
        pub agents: Arc<Mutex<Vec<Registration>>>,
    }

    #[zbus::interface(name = "org.freedesktop.PolicyKit1.Authority")]
    impl FakeAuthority {
        async fn register_authentication_agent(
            &self,
            subject: (String, HashMap<String, OwnedValue>),
            locale: String,
            object_path: String,
            #[zbus(header)] header: zbus::message::Header<'_>,
        ) -> zbus::fdo::Result<()> {
            let session =
                subject.1.get("session-id").and_then(|v| String::try_from(v.clone()).ok()).unwrap_or_default();
            let mut agents = self.agents.lock().unwrap();
            if agents.iter().any(|a| a.session == session) {
                return Err(zbus::fdo::Error::Failed(
                    "An authentication agent already exists for the given subject".into(),
                ));
            }
            agents.push(Registration {
                sender: header.sender().map(|s| s.to_string()).unwrap_or_default(),
                kind: subject.0,
                session,
                locale,
                path: object_path,
            });
            Ok(())
        }
    }

    pub fn authority() -> (Connection, Arc<Mutex<Vec<Registration>>>) {
        let agents = Arc::new(Mutex::new(Vec::new()));
        let conn = common::serve(ewe_system::polkit::AUTHORITY, |b| {
            b.serve_at(ewe_system::polkit::AUTHORITY_PATH, FakeAuthority { agents: agents.clone() })
        });
        (conn, agents)
    }

    /// Calls `BeginAuthentication` like polkitd (blocks until the agent
    /// answers) on a thread; the result arrives on the returned channel.
    pub fn begin(
        conn: &Connection,
        agent: &str,
        action: &str,
        cookie: &str,
        uids: &[u32],
    ) -> std::sync::mpsc::Receiver<Result<(), String>> {
        let (tx, rx) = std::sync::mpsc::channel();
        let (conn, agent, action, cookie) = (conn.clone(), agent.to_owned(), action.to_owned(), cookie.to_owned());
        let identities: Vec<(String, HashMap<String, Value<'static>>)> = uids
            .iter()
            .map(|u| ("unix-user".to_string(), HashMap::from([("uid".to_string(), Value::U32(*u))])))
            .collect();
        std::thread::spawn(move || {
            let details = HashMap::from([
                ("polkit.subject-pid".to_string(), std::process::id().to_string()),
                ("command_line".to_string(), "/usr/bin/true --fake".to_string()),
            ]);
            let reply = conn.call_method(
                Some(agent.as_str()),
                AGENT_PATH,
                Some(AGENT_IFACE),
                "BeginAuthentication",
                &(
                    action.as_str(),
                    "Authentication is required to test things",
                    "",
                    details,
                    cookie.as_str(),
                    identities,
                ),
            );
            let _ = tx.send(reply.map(|_| ()).map_err(|e| match e {
                zbus::Error::MethodError(name, _, _) => name.to_string(),
                other => other.to_string(),
            }));
        });
        rx
    }

    pub fn done(rx: &std::sync::mpsc::Receiver<Result<(), String>>) -> Result<(), String> {
        rx.recv_timeout(Duration::from_secs(8)).expect("BeginAuthentication returned")
    }
}

fn uid() -> u32 {
    // SAFETY: getuid never fails.
    unsafe { libc::getuid() }
}

fn polkit_config(helper: ewe_system::polkit::Helper, session: &str) -> ewe_system::polkit::Config {
    ewe_system::polkit::Config {
        bus: Bus::Session,
        helper,
        session: Some(session.into()),
        locale: "en_US.UTF-8".into(),
        register: Ok(()),
        lookup: |_| None,
    }
}

fn pw(s: &str) -> zeroize::Zeroizing<Vec<u8>> {
    zeroize::Zeroizing::new(s.as_bytes().to_vec())
}

#[test]
#[ignore = "needs a private bus"]
fn polkit_agent_end_to_end_with_the_fake_helper() {
    use ewe_system::polkit::{self, AGENT_IFACE, AGENT_PATH, AUTHORITY, Failure, Helper, Model};
    use polkit_fakes::{authority, begin, done};
    if !private_bus() {
        return;
    }
    let fake = tempfile::tempdir().unwrap();
    let helper = fake.path().join("polkit-agent-helper-1");
    std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fakes/polkit-agent-helper-1"), &helper).unwrap();
    std::fs::write(fake.path().join("password"), "hunter2\n").unwrap();
    let me = polkit::user_name(uid()).unwrap();

    // the agent starts first: no polkit yet
    let seen: Seen<Model> = Seen::new();
    let s = seen.clone();
    let agent = polkit::serve_with(move |m| s.push(m), polkit_config(Helper::Exec(helper.clone()), "s7"));
    let m = seen.wait_for(|m| !m.available && !m.reason.is_empty());
    assert_eq!(m.reason, "polkit is not running");

    // polkit appears: the agent registers by itself
    let (auth, agents) = authority();
    seen.wait_for(|m| m.available);
    let reg = agents.lock().unwrap()[0].clone();
    assert_eq!(
        (reg.kind.as_str(), reg.session.as_str(), reg.locale.as_str(), reg.path.as_str()),
        ("unix-session", "s7", "en_US.UTF-8", AGENT_PATH)
    );

    // a request: who asks, for whom, and PAM's question
    let first = begin(&auth, &reg.sender, "org.ewe.test.one", "cookie-1", &[0, uid()]);
    let m = seen.wait_for(|m| m.request.as_ref().is_some_and(|r| r.prompt.is_some()));
    let r = m.request.clone().unwrap();
    assert_eq!(
        (r.action_id.as_str(), r.message.as_str(), r.user.clone()),
        ("org.ewe.test.one", "Authentication is required to test things", me.clone())
    );
    assert_eq!(r.command_line.as_deref(), Some("/usr/bin/true --fake"));
    assert_eq!(r.prompt.as_ref().map(|p| (p.text.as_str(), p.echo)), Some(("Password: ", false)));
    assert!(!r.requester.name.is_empty());
    assert_eq!((r.failures, r.checking, m.queued), (0, false, 0));

    // a second request waits behind it
    let second = begin(&auth, &reg.sender, "org.ewe.test.two", "cookie-2", &[uid()]);
    seen.wait_for(|m| m.queued == 1);

    // wrong: checking, then Wrong and the same question again (a new helper)
    agent.respond(r.id, pw("nope"));
    let m = seen.wait_for(|m| m.request.as_ref().is_some_and(|q| q.failures == 1 && !q.checking));
    let q = m.request.unwrap();
    assert_eq!((q.id, q.failure, q.prompt.is_some()), (r.id, Some(Failure::Wrong), true));
    assert!(first.try_recv().is_err(), "polkit hears nothing about a wrong password");

    // right: polkit gets its reply, the second request comes up
    agent.respond(r.id, pw("hunter2"));
    assert_eq!(done(&first), Ok(()));
    let m =
        seen.wait_for(|m| m.request.as_ref().is_some_and(|q| q.action_id == "org.ewe.test.two" && q.prompt.is_some()));
    assert_eq!(m.queued, 0);
    let two = m.request.unwrap();

    // the person cancels it: polkit hears "cancelled"
    agent.cancel(two.id);
    assert_eq!(done(&second), Err(polkit::ERROR_CANCELLED.into()));
    seen.wait_for(|m| m.available && m.request.is_none());

    // polkit cancels one itself (by cookie); an unknown cookie is an error
    let third = begin(&auth, &reg.sender, "org.ewe.test.three", "cookie-3", &[uid()]);
    seen.wait_for(|m| m.request.as_ref().is_some_and(|q| q.action_id == "org.ewe.test.three" && q.prompt.is_some()));
    auth.call_method(Some(reg.sender.as_str()), AGENT_PATH, Some(AGENT_IFACE), "CancelAuthentication", &("cookie-3",))
        .unwrap();
    assert_eq!(done(&third), Err(polkit::ERROR_CANCELLED.into()));
    assert!(
        auth.call_method(Some(reg.sender.as_str()), AGENT_PATH, Some(AGENT_IFACE), "CancelAuthentication", &("nope",))
            .is_err()
    );

    // locked (faillock after three wrong): no question, no new attempt by itself
    std::fs::write(fake.path().join("polkit-wrong"), "3").unwrap();
    let fourth = begin(&auth, &reg.sender, "org.ewe.test.four", "cookie-4", &[uid()]);
    let m = seen
        .wait_for(|m| m.request.as_ref().is_some_and(|q| q.action_id == "org.ewe.test.four" && q.failure.is_some()));
    let q = m.request.unwrap();
    assert_eq!((q.failure, q.prompt), (Some(Failure::Locked), None));
    assert!(q.info.is_some_and(|i| i.error && i.text.contains("10 minutes")), "PAM's own words are kept");
    std::fs::write(fake.path().join("polkit-wrong"), "0").unwrap();
    agent.retry(q.id);
    seen.wait_for(|m| m.request.as_ref().is_some_and(|r| r.action_id == "org.ewe.test.four" && r.prompt.is_some()));
    agent.respond(q.id, pw("hunter2"));
    assert_eq!(done(&fourth), Ok(()));

    // only polkit may call the agent
    let stranger = session();
    let denied = begin(&stranger, &reg.sender, "org.ewe.evil", "cookie-x", &[uid()]);
    assert_eq!(done(&denied), Err("org.freedesktop.DBus.Error.AccessDenied".into()));

    // the fake helper logged every check, never the password
    let calls = std::fs::read_to_string(fake.path().join("calls")).unwrap();
    assert!(
        calls.contains("polkit-helper wrong")
            && calls.contains("polkit-helper ok")
            && calls.contains("polkit-helper locked"),
        "{calls}"
    );
    assert!(!calls.contains("hunter2") && !calls.contains("nope"));

    // a second agent for the same session: polkit says no, we say why
    let other: Seen<Model> = Seen::new();
    let o = other.clone();
    let _other = polkit::serve_with(move |m| o.push(m), polkit_config(Helper::Exec(helper.clone()), "s7"));
    let m = other.wait_for(|m| !m.available && !m.reason.is_empty());
    assert_eq!(m.reason, "another authentication agent is registered for this session");

    // polkit goes away with a request open: it goes, we're unavailable
    let _sixth = begin(&auth, &reg.sender, "org.ewe.test.six", "cookie-6", &[uid()]);
    seen.wait_for(|m| m.request.as_ref().is_some_and(|q| q.action_id == "org.ewe.test.six"));
    auth.release_name(AUTHORITY).unwrap();
    let m = seen.wait_for(|m| !m.available && m.reason == "polkit is not running");
    assert!(m.request.is_none());
}

/// The socket-activated helper (polkit ≥ 126): the first two lines are the
/// user and the cookie, then the same conversation.
#[test]
#[ignore = "needs a private bus"]
fn polkit_agent_talks_to_a_socket_helper() {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;

    use ewe_system::polkit::{self, Helper, Model};
    use polkit_fakes::{authority, begin, done};
    if !private_bus() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("agent-helper.socket");
    let listener = UnixListener::bind(&socket).unwrap();
    let (seen_tx, seen_rx) = std::sync::mpsc::channel::<Vec<String>>();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { return };
            let seen_tx = seen_tx.clone();
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut out = stream;
                let mut line = || {
                    let mut l = String::new();
                    reader.read_line(&mut l).ok().filter(|n| *n > 0).map(|_| l.trim_end_matches('\n').to_owned())
                };
                let (Some(user), Some(cookie)) = (line(), line()) else { return };
                // an escaped prompt, as g_strescape writes it
                let _ = writeln!(out, "PAM_TEXT_INFO Hello\\tthere");
                let _ = writeln!(out, "PAM_PROMPT_ECHO_OFF Contrase\\303\\261a: ");
                let answer = line().unwrap_or_default();
                let ok = answer == "s3cret";
                let _ = writeln!(out, "{}", if ok { "SUCCESS" } else { "FAILURE" });
                let _ = seen_tx.send(vec![user, cookie, if ok { "ok".into() } else { "wrong".into() }]);
            });
        }
    });

    let (auth, agents) = authority();
    let seen: Seen<Model> = Seen::new();
    let s = seen.clone();
    let agent = polkit::serve_with(move |m| s.push(m), polkit_config(Helper::Socket(socket.clone()), "s9"));
    seen.wait_for(|m| m.available);
    let sender = agents.lock().unwrap()[0].sender.clone();

    let reply = begin(&auth, &sender, "org.ewe.test.socket", "cookie-s", &[uid()]);
    let m = seen.wait_for(|m| m.request.as_ref().is_some_and(|r| r.prompt.is_some()));
    let r = m.request.unwrap();
    assert_eq!(r.prompt.unwrap().text, "Contraseña: ");
    assert_eq!(r.info.map(|i| i.text), Some("Hello\tthere".into()));
    agent.respond(r.id, pw("wrong"));
    let me = polkit::user_name(uid()).unwrap();
    assert_eq!(seen_rx.recv_timeout(Duration::from_secs(5)).unwrap(), [me, "cookie-s".into(), "wrong".into()]);
    let m = seen.wait_for(|m| m.request.as_ref().is_some_and(|q| q.failures == 1 && q.prompt.is_some()));
    agent.respond(m.request.unwrap().id, pw("s3cret"));
    assert_eq!(done(&reply), Ok(()));
    assert_eq!(seen_rx.recv_timeout(Duration::from_secs(5)).unwrap()[2], "ok");
}

/// A fake helper that is not there fails the attempt: never the real one.
#[test]
#[ignore = "needs a private bus"]
fn polkit_a_missing_fake_helper_is_an_error_not_the_real_one() {
    use ewe_system::polkit::{self, Failure, Helper, Model};
    use polkit_fakes::{authority, begin, done};
    if !private_bus() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (auth, agents) = authority();
    let seen: Seen<Model> = Seen::new();
    let s = seen.clone();
    let agent = polkit::serve_with(
        move |m| s.push(m),
        polkit_config(Helper::Exec(dir.path().join("polkit-agent-helper-1")), "s3"),
    );
    seen.wait_for(|m| m.available);
    let sender = agents.lock().unwrap()[0].sender.clone();
    let reply = begin(&auth, &sender, "org.ewe.test.missing", "cookie-m", &[uid()]);
    let m = seen.wait_for(|m| m.request.as_ref().is_some_and(|r| r.failure.is_some()));
    let r = m.request.unwrap();
    assert!(
        matches!(&r.failure, Some(Failure::Error(why)) if why.contains("polkit-agent-helper-1")),
        "{:?}",
        r.failure
    );
    assert!(r.prompt.is_none());
    agent.cancel(r.id);
    assert_eq!(done(&reply), Err(polkit::ERROR_CANCELLED.into()));
}
