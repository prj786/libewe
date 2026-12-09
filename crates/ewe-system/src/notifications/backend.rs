//! The notification server on the session bus, and the read-only observer.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use futures_lite::StreamExt;
use zbus::fdo::{RequestNameFlags, RequestNameReply};
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{OwnedValue, Value};
use zbus::{Connection, MessageStream, interface};

use super::{
    Action, CloseReason, Event, Image, Model, NAME, Notification, PATH, Reply, Urgency, image_from_raw, phone_note,
    strip_markup,
};
use crate::bus::{self, Bus, DBUS, DBUS_PATH, v_bool, v_bytes, v_i64, v_str};
use crate::{Watch, rt, watch::dedup};

const HISTORY_LIMIT: usize = 200;
/// The action key KDE's inline reply uses.
const INLINE_REPLY: &str = "inline-reply";

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn now_secs() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

// ------------------------------------------------------------------ input

/// What `Notify` carried, decoded.
#[derive(Debug, Clone, Default)]
pub(crate) struct NotifyArgs {
    pub app_name: String,
    pub replaces_id: u32,
    pub app_icon: String,
    pub summary: String,
    pub body: String,
    pub actions: Vec<String>,
    pub expire_timeout: i32,
    pub urgency: Option<u8>,
    pub desktop_entry: String,
    pub category: String,
    pub resident: bool,
    pub transient: bool,
    pub image: Option<Image>,
    pub image_path: String,
    pub display_app_name: String,
    pub reply_placeholder: String,
    pub reply_submit: String,
    pub source_device: String,
    pub origin_name: String,
}

type NotifyBody = (String, u32, String, String, String, Vec<String>, HashMap<String, OwnedValue>, i32);

/// `(iiibiiay)` → an image.
fn image_hint(v: &Value<'_>) -> Option<Image> {
    let v = match v {
        Value::Value(inner) => &**inner,
        v => v,
    };
    let Value::Structure(s) = v else { return None };
    let [w, h, stride, alpha, bits, ch, data] = s.fields() else { return None };
    image_from_raw(
        v_i64(w)? as i32,
        v_i64(h)? as i32,
        v_i64(stride)? as i32,
        v_bool(alpha)?,
        v_i64(bits)? as i32,
        v_i64(ch)? as i32,
        &v_bytes(data)?,
    )
}

impl NotifyArgs {
    pub(crate) fn from_body(b: NotifyBody) -> NotifyArgs {
        let (app_name, replaces_id, app_icon, summary, body, actions, hints, expire_timeout) = b;
        let hint = |k: &str| hints.get(k).map(|v| &**v);
        let text = |k: &str| hint(k).and_then(v_str).unwrap_or_default();
        let image = ["image-data", "image_data", "icon_data"].iter().find_map(|k| hint(k).and_then(image_hint));
        let image_path =
            ["image-path", "image_path"].iter().map(|k| text(k)).find(|p| !p.is_empty()).unwrap_or_default();
        NotifyArgs {
            app_name,
            replaces_id,
            app_icon,
            summary,
            body,
            actions,
            expire_timeout,
            urgency: hint("urgency").and_then(v_i64).map(|n| n.clamp(0, 255) as u8),
            desktop_entry: text("desktop-entry"),
            category: text("category"),
            resident: hint("resident").and_then(v_bool).unwrap_or(false),
            transient: hint("transient").and_then(v_bool).unwrap_or(false),
            image,
            image_path,
            display_app_name: text("x-kde-display-appname"),
            reply_placeholder: text("x-kde-reply-placeholder-text"),
            reply_submit: text("x-kde-reply-submit-button-text"),
            source_device: text("x-kdeconnect-source-device"),
            origin_name: text("x-kde-origin-name"),
        }
    }
}

// ------------------------------------------------------------------ store

#[derive(Default)]
pub(crate) struct Store {
    last_id: u32,
    pub history: Vec<Notification>,
    /// Ids the spec still considers open (no NotificationClosed sent yet).
    live: HashSet<u32>,
    pub dnd: bool,
    pub held: bool,
}

impl Store {
    fn next_id(&mut self) -> u32 {
        loop {
            self.last_id = self.last_id.wrapping_add(1);
            if self.last_id != 0
                && !self.history.iter().any(|n| n.id == self.last_id)
                && !self.live.contains(&self.last_id)
            {
                return self.last_id;
            }
        }
    }

    /// Adds or replaces. A `replaces_id` that isn't known gets a fresh id
    /// (`force_id`: the id is already given — the observer's case).
    pub(crate) fn add(&mut self, a: NotifyArgs, now: i64, force_id: Option<u32>) -> (Notification, bool) {
        let known = a.replaces_id != 0
            && (self.live.contains(&a.replaces_id) || self.history.iter().any(|n| n.id == a.replaces_id));
        let id = match force_id {
            Some(id) => id,
            None if known => a.replaces_id,
            None => self.next_id(),
        };
        let urgency = match a.urgency {
            Some(0) => Urgency::Low,
            Some(2..) => Urgency::Critical,
            _ => Urgency::Normal,
        };
        let mut reply = None;
        let mut actions = Vec::new();
        for pair in a.actions.chunks(2).filter(|p| p.len() == 2) {
            if pair[0] == INLINE_REPLY {
                reply = Some(Reply {
                    label: pair[1].clone(),
                    placeholder: a.reply_placeholder.clone(),
                    submit: a.reply_submit.clone(),
                });
            } else {
                actions.push(Action { key: pair[0].clone(), label: pair[1].clone() });
            }
        }
        let phone = phone_note(&a.app_name, &a.desktop_entry, &a.source_device, &a.origin_name, &a.display_app_name);
        let n = Notification {
            id,
            body_text: strip_markup(&a.body),
            app_name: a.app_name,
            app_icon: a.app_icon,
            summary: a.summary,
            body: a.body,
            actions,
            urgency,
            timeout_ms: a.expire_timeout,
            time: now,
            desktop_entry: a.desktop_entry,
            category: a.category,
            resident: a.resident,
            transient: a.transient,
            image: a.image,
            image_path: a.image_path,
            display_app_name: a.display_app_name,
            reply,
            phone,
        };
        match self.history.iter_mut().find(|x| x.id == id) {
            Some(slot) => *slot = n.clone(),
            None => {
                self.history.push(n.clone());
                if self.history.len() > HISTORY_LIMIT {
                    let dropped = self.history.remove(0);
                    self.live.remove(&dropped.id);
                }
            }
        }
        self.live.insert(id);
        let popup = !self.held && (!self.dnd || urgency == Urgency::Critical);
        (n, popup)
    }

    /// Closes `id` (the spec's NotificationClosed). `forget`: also drops it
    /// from the history. Whether a signal is due.
    pub(crate) fn close(&mut self, id: u32, forget: bool) -> bool {
        let was_live = self.live.remove(&id);
        let had = self.history.iter().any(|n| n.id == id);
        if forget {
            self.history.retain(|n| n.id != id);
        }
        was_live || (forget && had)
    }
}

// ----------------------------------------------------------------- server

/// A signal for the server thread to send.
enum Out {
    Closed(u32, u32),
    Action(u32, String),
    Token(u32, String),
    Replied(u32, String),
}

struct Shared {
    store: Mutex<Store>,
    emit: Arc<dyn Fn(Event) + Send + Sync>,
    /// (available, reason)
    status: Mutex<(bool, String)>,
}

impl Shared {
    fn model(&self) -> Model {
        let s = lock(&self.store);
        let (available, reason) = lock(&self.status).clone();
        Model { available, reason, dnd: s.dnd, held: s.held, notifications: s.history.clone() }
    }

    fn publish(&self) {
        (self.emit)(Event::Model(self.model()));
    }
}

struct Iface {
    shared: Arc<Shared>,
}

#[interface(name = "org.freedesktop.Notifications")]
impl Iface {
    /// What this server does with a notification. Not `body-markup` or
    /// `body-hyperlinks`: the shell draws the body as plain words (the
    /// card's line-clamped text takes no spans yet), so the spec's markup
    /// is stripped (`strip_markup`), never drawn — advertised, it made apps
    /// send `<b>`, `<a href>` and escaped `&` that came out as plain text.
    /// Drawing `<b> <i> <u> <a>` waits for a rich clamped line in libewe.
    async fn get_capabilities(&self) -> Vec<String> {
        ["actions", "body", "icon-static", "persistence", "inline-reply", "x-kde-display-appname"]
            .iter()
            .map(|s| s.to_string())
            .collect()
    }

    #[allow(clippy::too_many_arguments)]
    async fn notify(
        &self,
        app_name: String,
        replaces_id: u32,
        app_icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
        hints: HashMap<String, OwnedValue>,
        expire_timeout: i32,
    ) -> u32 {
        let args =
            NotifyArgs::from_body((app_name, replaces_id, app_icon, summary, body, actions, hints, expire_timeout));
        let (notification, popup) = lock(&self.shared.store).add(args, now_secs(), None);
        let id = notification.id;
        (self.shared.emit)(Event::Notified { notification, popup });
        self.shared.publish();
        id
    }

    async fn close_notification(&self, id: u32, #[zbus(signal_emitter)] emitter: SignalEmitter<'_>) {
        let due = lock(&self.shared.store).close(id, true);
        if due {
            let _ = Self::notification_closed(&emitter, id, CloseReason::Closed.code()).await;
            (self.shared.emit)(Event::Closed { id, reason: CloseReason::Closed });
            self.shared.publish();
        }
    }

    async fn get_server_information(&self) -> (String, String, String, String) {
        ("ewe".into(), "ewe".into(), env!("CARGO_PKG_VERSION").into(), "1.2".into())
    }

    #[zbus(signal)]
    async fn notification_closed(emitter: &SignalEmitter<'_>, id: u32, reason: u32) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn action_invoked(emitter: &SignalEmitter<'_>, id: u32, action_key: &str) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn activation_token(emitter: &SignalEmitter<'_>, id: u32, activation_token: &str) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn notification_replied(emitter: &SignalEmitter<'_>, id: u32, text: &str) -> zbus::Result<()>;
}

/// The running server. Cheap to clone; dropping the last clone gives the
/// name back.
#[derive(Clone)]
pub struct Server {
    shared: Arc<Shared>,
    tx: async_channel::Sender<Out>,
    /// A Mutex only so the handle is Sync (a Watch's stop hook is Send, not Sync).
    _watch: Arc<Mutex<Watch>>,
}

impl std::fmt::Debug for Server {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("notifications::Server").finish_non_exhaustive()
    }
}

/// The shell's notification server on the session bus. Never takes the
/// name from another server: then the model says `available: false` and
/// who has it.
pub fn serve(emit: impl Fn(Event) + Send + Sync + 'static) -> Server {
    serve_on(Bus::Session, emit)
}

/// [`serve`] on another bus. **Tests pass a private bus**: the real
/// session's notification server is the live shell.
pub fn serve_on(bus: Bus, emit: impl Fn(Event) + Send + Sync + 'static) -> Server {
    let shared = Arc::new(Shared {
        store: Mutex::new(Store::default()),
        emit: Arc::new(emit),
        status: Mutex::new((false, String::new())),
    });
    let (tx, rx) = async_channel::unbounded::<Out>();
    let s = shared.clone();
    let watch = rt::spawn("notifications", move |stop| {
        let s2 = s.clone();
        rt::block_on(&stop, run(bus, s, rx));
        // stopped, or the bus went away
        *lock(&s2.status) = (false, "stopped".into());
    });
    Server { shared, tx, _watch: Arc::new(Mutex::new(watch)) }
}

async fn run(bus: Bus, shared: Arc<Shared>, rx: async_channel::Receiver<Out>) {
    let fail = |why: String| {
        *lock(&shared.status) = (false, why);
        shared.publish();
    };
    let built = async { bus::builder(&bus)?.serve_at(PATH, Iface { shared: shared.clone() })?.build().await };
    let conn = match built.await {
        Ok(c) => c,
        Err(e) => return fail(format!("no session bus: {e}")),
    };
    bus::drive(&conn, async {
        // never queue behind another server: that would claim "available"
        // while someone else answers
        match conn.request_name_with_flags(NAME, RequestNameFlags::DoNotQueue.into()).await {
            Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner) => {
                *lock(&shared.status) = (true, String::new());
                shared.publish();
            }
            _ => {
                let who = owner_process(&conn, NAME).await;
                return fail(match who {
                    Some(w) => format!("another notification server is running ({w})"),
                    None => "another notification server is running".into(),
                });
            }
        }
        let Ok(emitter) = SignalEmitter::new(&conn, PATH) else { return };
        while let Ok(out) = rx.recv().await {
            let _ = match out {
                Out::Closed(id, reason) => Iface::notification_closed(&emitter, id, reason).await,
                Out::Action(id, key) => Iface::action_invoked(&emitter, id, &key).await,
                Out::Token(id, token) => Iface::activation_token(&emitter, id, &token).await,
                Out::Replied(id, text) => Iface::notification_replied(&emitter, id, &text).await,
            };
        }
    })
    .await
}

/// The process that owns `name` (its `comm`), for "who has it".
async fn owner_process(conn: &Connection, name: &str) -> Option<String> {
    let pid: u32 = conn
        .call_method(Some(DBUS), DBUS_PATH, Some(DBUS), "GetConnectionUnixProcessID", &(name,))
        .await
        .ok()?
        .body()
        .deserialize()
        .ok()?;
    std::fs::read_to_string(format!("/proc/{pid}/comm")).ok().map(|s| s.trim().to_owned())
}

impl Server {
    /// The model now.
    pub fn model(&self) -> Model {
        self.shared.model()
    }

    /// Do not disturb: banners only for critical notifications.
    pub fn set_dnd(&self, on: bool) {
        let changed = std::mem::replace(&mut lock(&self.shared.store).dnd, on) != on;
        if changed {
            self.shared.publish();
        }
    }

    /// Game mode: hold every banner (the person's DND switch is untouched).
    pub fn set_held(&self, on: bool) {
        let changed = std::mem::replace(&mut lock(&self.shared.store).held, on) != on;
        if changed {
            self.shared.publish();
        }
    }

    /// The person closed it: out of the history, `NotificationClosed(id, 2)`.
    pub fn dismiss(&self, id: u32) {
        self.close(id, CloseReason::Dismissed, true);
    }

    /// Its banner timed out: `NotificationClosed(id, 1)`; it stays in the history.
    pub fn expire(&self, id: u32) {
        self.close(id, CloseReason::Expired, false);
    }

    /// Everything dismissed.
    pub fn clear_all(&self) {
        let ids: Vec<u32> = lock(&self.shared.store).history.iter().map(|n| n.id).collect();
        for id in ids {
            self.close(id, CloseReason::Dismissed, true);
        }
    }

    /// The person chose an action (`"default"`: a click on the card):
    /// `ActivationToken(id, token)` first when the shell has one (the app
    /// may then take focus), `ActionInvoked(id, key)`, then it closes
    /// (dismissed, `NotificationClosed(id, 2)`) — unless the app marked it
    /// `resident` (a media player's, KDE Connect's): then it stays in the
    /// list, still open, and nothing is signalled. (It used to signal the
    /// close while keeping the notification: the app took it for gone.)
    pub fn invoke(&self, id: u32, key: &str, token: Option<&str>) {
        let resident = lock(&self.shared.store).history.iter().find(|n| n.id == id).map(|n| n.resident);
        let Some(resident) = resident else { return };
        if let Some(t) = token.filter(|t| !t.is_empty()) {
            let _ = self.tx.try_send(Out::Token(id, t.to_owned()));
        }
        let _ = self.tx.try_send(Out::Action(id, key.to_owned()));
        if !resident {
            self.close(id, CloseReason::Dismissed, true);
        }
    }

    /// The person typed a reply in the card: `NotificationReplied(id, text)`.
    /// The notification stays (the app usually replaces it). False when it
    /// offers no inline reply.
    pub fn reply(&self, id: u32, text: &str) -> bool {
        let offers = lock(&self.shared.store).history.iter().any(|n| n.id == id && n.reply.is_some());
        if offers {
            let _ = self.tx.try_send(Out::Replied(id, text.to_owned()));
        }
        offers
    }

    fn close(&self, id: u32, reason: CloseReason, forget: bool) {
        let due = lock(&self.shared.store).close(id, forget);
        if due {
            let _ = self.tx.try_send(Out::Closed(id, reason.code()));
            (self.shared.emit)(Event::Closed { id, reason });
            self.shared.publish();
        }
    }
}

// --------------------------------------------------------------- observer

/// Watch the session's notification server READ-ONLY: the notifications it
/// is showing, as they pass by on the bus (`BecomeMonitor`: this connection
/// can only listen — the bus drops a monitor that sends anything). For a
/// second view of the live shell's notifications (system-watch, the
/// gallery's System page); `dnd` and `held` are unknown here (false).
pub fn observe(emit: impl Fn(Model) + Send + Sync + 'static) -> Watch {
    observe_on(Bus::Session, emit)
}

/// [`observe`] on another bus (tests: a private one).
pub fn observe_on(bus: Bus, emit: impl Fn(Model) + Send + Sync + 'static) -> Watch {
    let emit = dedup(emit);
    rt::spawn("notifications-observe", move |stop| {
        let e = emit.clone();
        rt::block_on(&stop, async move {
            let Ok(conn) = bus::connect(&bus).await else { return e(Model::default()) };
            bus::drive(&conn, async {
                let mut model = Model { available: bus::name_has_owner(&conn, NAME).await, ..Model::default() };
                if !model.available {
                    model.reason = "no notification server".into();
                }
                // the whole stream before BecomeMonitor: after it no call may be made
                let mut s = MessageStream::from(&conn);
                let rules = [
                    format!("type='method_call',interface='{NAME}',member='Notify'"),
                    format!("type='method_call',interface='{NAME}',member='CloseNotification'"),
                    format!("type='method_return',sender='{NAME}'"),
                    format!("type='signal',interface='{NAME}'"),
                    bus::owner_rule(NAME),
                ];
                let became = conn
                    .call_method(
                        Some(DBUS),
                        DBUS_PATH,
                        Some("org.freedesktop.DBus.Monitoring"),
                        "BecomeMonitor",
                        &(&rules[..], 0u32),
                    )
                    .await;
                if let Err(err) = became {
                    model.reason = format!("cannot observe the bus: {err}");
                    return e(model);
                }
                e(model.clone());
                let mut store = Store::default();
                // Notify calls waiting for their reply: (sender, serial) → args
                let mut pending: Vec<((String, u32), NotifyArgs)> = Vec::new();
                while let Some(Ok(m)) = s.next().await {
                    let h = m.header();
                    let changed = match m.message_type() {
                        zbus::message::Type::MethodCall => {
                            let member = h.member().map(|m| m.to_string()).unwrap_or_default();
                            if member == "Notify"
                                && let Ok(body) = m.body().deserialize::<NotifyBody>()
                            {
                                let key = (bus::sender(&m), h.primary().serial_num().get());
                                pending.push((key, NotifyArgs::from_body(body)));
                                if pending.len() > 64 {
                                    pending.remove(0);
                                }
                            }
                            false
                        }
                        zbus::message::Type::MethodReturn => {
                            let dest = h.destination().map(|d| d.to_string()).unwrap_or_default();
                            let serial = h.reply_serial().map(|s| s.get()).unwrap_or(0);
                            match pending.iter().position(|(k, _)| k.0 == dest && k.1 == serial) {
                                Some(i) => {
                                    let (_, args) = pending.remove(i);
                                    match m.body().deserialize::<u32>() {
                                        Ok(id) => {
                                            store.add(args, now_secs(), Some(id));
                                            true
                                        }
                                        Err(_) => false,
                                    }
                                }
                                None => false,
                            }
                        }
                        zbus::message::Type::Signal => {
                            let (iface, member) = bus::member(&m);
                            if iface == DBUS && member == "NameOwnerChanged" {
                                let owned = m.body().deserialize::<(String, String, String)>().ok();
                                if let Some((_, _, new)) = owned {
                                    model.available = !new.is_empty();
                                    model.reason =
                                        if model.available { String::new() } else { "no notification server".into() };
                                    if new.is_empty() {
                                        store.history.clear();
                                    }
                                }
                                true
                            } else if member == "NotificationClosed" {
                                match m.body().deserialize::<(u32, u32)>() {
                                    Ok((id, _)) => store.close(id, true),
                                    Err(_) => false,
                                }
                            } else {
                                false
                            }
                        }
                        _ => false,
                    };
                    if changed {
                        model.notifications = store.history.clone();
                        e(model.clone());
                    }
                }
            })
            .await
        });
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(summary: &str) -> NotifyArgs {
        NotifyArgs { app_name: "app".into(), summary: summary.into(), expire_timeout: -1, ..Default::default() }
    }

    #[test]
    fn the_handle_can_live_in_a_ui_state() {
        fn send_sync<T: Send + Sync>() {}
        send_sync::<Server>();
    }

    #[test]
    fn ids_count_from_one_and_replacement_keeps_the_id() {
        let mut s = Store::default();
        let (a, _) = s.add(args("one"), 10, None);
        let (b, _) = s.add(args("two"), 11, None);
        assert_eq!((a.id, b.id), (1, 2));
        let (c, _) = s.add(NotifyArgs { replaces_id: 1, ..args("one, edited") }, 12, None);
        assert_eq!(c.id, 1);
        assert_eq!(s.history.len(), 2);
        assert_eq!((s.history[0].summary.as_str(), s.history[0].time), ("one, edited", 12));
        // unknown replaces_id → a new id, never the requested one
        let (d, _) = s.add(NotifyArgs { replaces_id: 99, ..args("stale") }, 13, None);
        assert_eq!(d.id, 3);
        s.last_id = u32::MAX;
        let (e, _) = s.add(args("wrap"), 14, None);
        assert_eq!(e.id, 4, "ids are never 0 and never reused while kept");
    }

    #[test]
    fn actions_reply_urgency_dnd_hold_and_timeouts() {
        let mut s = Store::default();
        let a = NotifyArgs {
            actions: ["default", "Open", "inline-reply", "Reply", "mark", "Mark as read", "dangling"]
                .map(String::from)
                .to_vec(),
            urgency: Some(2),
            body: "<b>hi</b> &amp; bye".into(),
            reply_placeholder: "Reply to Ana".into(),
            ..args("x")
        };
        let (n, popup) = s.add(a, 1, None);
        assert_eq!(n.actions.iter().map(|a| a.key.as_str()).collect::<Vec<_>>(), ["default", "mark"]);
        assert!(n.has_default_action());
        assert_eq!(
            n.reply,
            Some(Reply { label: "Reply".into(), placeholder: "Reply to Ana".into(), submit: String::new() })
        );
        assert_eq!(
            (n.urgency, n.body.as_str(), n.body_text.as_str(), popup),
            (Urgency::Critical, "<b>hi</b> &amp; bye", "hi & bye", true)
        );
        assert_eq!(n.popup_timeout(5000), None);

        s.dnd = true;
        let (low, popup) = s.add(NotifyArgs { urgency: Some(0), expire_timeout: 3000, ..args("low") }, 2, None);
        assert!(!popup);
        assert_eq!(low.popup_timeout(5000), Some(std::time::Duration::from_millis(3000)));
        let (_, popup) = s.add(NotifyArgs { urgency: Some(2), ..args("crit") }, 3, None);
        assert!(popup, "critical shows under DND");
        s.held = true;
        let (_, popup) = s.add(NotifyArgs { urgency: Some(2), ..args("crit in a game") }, 3, None);
        assert!(!popup, "game mode holds even critical banners");
        let (never, _) = s.add(NotifyArgs { expire_timeout: 0, ..args("n") }, 4, None);
        assert_eq!(never.popup_timeout(5000), None);
    }

    #[test]
    fn a_phone_notification_is_marked() {
        let mut s = Store::default();
        let (n, _) = s.add(
            NotifyArgs {
                app_name: "KDE Connect".into(),
                source_device: "abc".into(),
                origin_name: "Pixel 8".into(),
                display_app_name: "Signal".into(),
                ..args("Ana")
            },
            1,
            None,
        );
        let p = n.phone.clone().unwrap();
        assert_eq!((p.app.as_str(), p.phone.as_str()), ("Signal", "Pixel 8"));
        assert_eq!(n.shown_app_name(), "Signal");
    }

    /// A server with no bus thread: its store and the signals it would send.
    fn server() -> (Server, async_channel::Receiver<Out>) {
        let shared = Arc::new(Shared {
            store: Mutex::new(Store::default()),
            emit: Arc::new(|_: Event| {}),
            status: Mutex::new((true, String::new())),
        });
        let (tx, rx) = async_channel::unbounded();
        (Server { shared, tx, _watch: Arc::new(Mutex::new(rt::spawn("notifications-test", |_| {}))) }, rx)
    }

    #[test]
    fn an_action_on_a_resident_notification_closes_nothing() {
        let (s, rx) = server();
        let (kept, _) = lock(&s.shared.store).add(NotifyArgs { resident: true, ..args("Now playing") }, 1, None);
        let (gone, _) = lock(&s.shared.store).add(args("Mail"), 2, None);
        s.invoke(kept.id, "next", None);
        s.invoke(gone.id, "default", Some("token"));
        let mut out = Vec::new();
        while let Ok(o) = rx.try_recv() {
            out.push(o);
        }
        // resident: the action and nothing else; the rest: token, action, closed (dismissed)
        assert!(matches!(out[0], Out::Action(id, ref k) if id == kept.id && k == "next"));
        assert!(matches!(out[1], Out::Token(id, ref t) if id == gone.id && t == "token"));
        assert!(matches!(out[2], Out::Action(id, ref k) if id == gone.id && k == "default"));
        assert!(matches!(out[3], Out::Closed(id, 2) if id == gone.id));
        assert_eq!(out.len(), 4, "no NotificationClosed for the one that stays");
        let store = lock(&s.shared.store);
        assert_eq!(store.history.iter().map(|n| n.id).collect::<Vec<_>>(), vec![kept.id]);
        assert!(store.live.contains(&kept.id), "still open for the spec: a later dismiss signals once");
        drop(store);
        s.dismiss(kept.id);
        assert!(matches!(rx.try_recv(), Ok(Out::Closed(id, 2)) if id == kept.id));
        assert!(lock(&s.shared.store).history.is_empty());
    }

    #[test]
    fn closing_tracks_live_ids_and_history() {
        let mut s = Store::default();
        let (a, _) = s.add(args("a"), 1, None);
        assert!(s.close(a.id, false), "first close signals");
        assert!(!s.close(a.id, false), "already closed: no second signal");
        assert_eq!(s.history.len(), 1, "expired stays in history");
        assert!(s.close(a.id, true), "dismissing it later still removes it");
        assert!(s.history.is_empty());
        assert!(!s.close(77, true), "unknown id: nothing");
    }

    #[test]
    fn hints_decode() {
        let mut hints = HashMap::new();
        let ov = |v: Value<'static>| OwnedValue::try_from(v).unwrap();
        hints.insert("urgency".to_owned(), ov(Value::U8(2)));
        hints.insert("desktop-entry".to_owned(), ov(Value::from("kitty")));
        hints.insert("resident".to_owned(), ov(Value::Bool(true)));
        hints.insert("image-path".to_owned(), ov(Value::from("/tmp/a.png")));
        hints.insert("x-kde-display-appname".to_owned(), ov(Value::from("WhatsApp")));
        let img = zbus::zvariant::StructureBuilder::new()
            .add_field(1i32)
            .add_field(1i32)
            .add_field(3i32)
            .add_field(false)
            .add_field(8i32)
            .add_field(3i32)
            .add_field(vec![10u8, 20, 30])
            .build()
            .unwrap();
        hints.insert("image-data".to_owned(), ov(Value::from(img)));
        let a = NotifyArgs::from_body(("a".into(), 0, "".into(), "s".into(), "b".into(), vec![], hints, 0));
        assert_eq!((a.urgency, a.desktop_entry.as_str(), a.resident, a.transient), (Some(2), "kitty", true, false));
        assert_eq!((a.image_path.as_str(), a.display_app_name.as_str()), ("/tmp/a.png", "WhatsApp"));
        assert_eq!(a.image.map(|i| i.rgba.to_vec()), Some(vec![10, 20, 30, 255]));
    }
}
