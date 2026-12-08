//! The desktop's Bluetooth pairing agent (`org.bluez.Agent1`), bt-agent.py
//! in Rust: registered as BlueZ's DEFAULT agent with capability
//! KeyboardDisplay, re-registered whenever bluetoothd comes back, and one
//! question at a time handed to the shell as [`AgentModel::request`]. The
//! D-Bus call that asked waits for [`Agent::reply`]; BlueZ's own `Cancel`,
//! a device that pairs while a passkey is on screen, or the agent going away
//! close the question.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use futures_lite::StreamExt;
use zbus::zvariant::OwnedObjectPath;
use zbus::{Connection, interface};

use super::backend::{BLUEZ, DEVICE};
use super::{AgentDevice, AgentModel, Request, RequestKind, friendly, service_name};
use crate::bus::{self, Bus, PROPS, Props, get_all, owner_rule, p_bool, p_str, signal_rule};
use crate::{Emit, Watch, rt, watch::dedup};

const AGENT_PATH: &str = "/org/ewe/bt/agent";
const MANAGER: &str = "org.bluez.AgentManager1";
const CAPABILITY: &str = "KeyboardDisplay";

/// BlueZ's agent errors.
#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "org.bluez.Error")]
enum AgentError {
    #[zbus(error)]
    ZBus(zbus::Error),
    Rejected(String),
    Canceled(String),
}

/// What a person answered.
enum Answer {
    Yes(String),
    No,
}

struct Pending {
    path: String,
    answer: async_channel::Sender<Answer>,
}

#[derive(Default)]
struct State {
    next_id: u64,
    pending: HashMap<u64, Pending>,
    /// Display questions (no reply) by device path.
    display: HashMap<String, u64>,
    /// Every question on screen, by id.
    shown: HashMap<u64, Request>,
    registered: bool,
    reason: String,
}

struct Shared {
    state: Mutex<State>,
    emit: Emit<AgentModel>,
}

impl Shared {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn publish(&self) {
        let model = {
            let s = self.lock();
            AgentModel {
                registered: s.registered,
                reason: s.reason.clone(),
                // the newest question
                request: s.shown.values().max_by_key(|r| r.id).cloned(),
            }
        };
        (self.emit)(model);
    }

    fn next_id(&self) -> u64 {
        let mut s = self.lock();
        s.next_id += 1;
        s.next_id
    }

    /// Rejects every open question (of one device, or all), closing them.
    fn reject_all(&self, path: Option<&str>) {
        {
            let mut s = self.lock();
            let ids: Vec<u64> =
                s.pending.iter().filter(|(_, p)| path.is_none_or(|x| p.path == x)).map(|(id, _)| *id).collect();
            for id in ids {
                if let Some(p) = s.pending.remove(&id) {
                    let _ = p.answer.try_send(Answer::No);
                }
                s.shown.remove(&id);
            }
            let shown: Vec<(String, u64)> = s
                .display
                .iter()
                .filter(|(p, _)| path.is_none_or(|x| x == p.as_str()))
                .map(|(p, i)| (p.clone(), *i))
                .collect();
            for (p, id) in shown {
                s.display.remove(&p);
                s.shown.remove(&id);
            }
        }
        self.publish();
    }
}

async fn dev_info(conn: &Connection, path: &str) -> AgentDevice {
    match get_all(conn, BLUEZ, path, DEVICE).await {
        Some(p) => {
            let address = p_str(&p, "Address").unwrap_or_default();
            AgentDevice {
                name: p_str(&p, "Alias").or_else(|| p_str(&p, "Name")).unwrap_or_else(|| address.clone()),
                icon: p_str(&p, "Icon").unwrap_or_default(),
                paired: p_bool(&p, "Paired").unwrap_or(false),
                trusted: p_bool(&p, "Trusted").unwrap_or(false),
                address,
            }
        }
        // a device that vanished mid-question: still show the question
        None => {
            let a = path.rsplit("dev_").next().unwrap_or(path).replace('_', ":");
            AgentDevice { name: a.clone(), address: a, icon: String::new(), paired: false, trusted: false }
        }
    }
}

struct Agent1 {
    shared: Arc<Shared>,
}

impl Agent1 {
    /// Asks the person and waits for the answer.
    async fn ask(
        &self,
        conn: &Connection,
        kind: RequestKind,
        device: &OwnedObjectPath,
        passkey: Option<String>,
        service: Option<(String, String)>,
    ) -> Result<String, AgentError> {
        let id = self.shared.next_id();
        let (tx, rx) = async_channel::bounded(1);
        let device_info = dev_info(conn, device.as_str()).await;
        {
            let mut s = self.shared.lock();
            s.pending.insert(id, Pending { path: device.to_string(), answer: tx });
            s.shown.insert(id, Request { id, kind, device: device_info, passkey, entered: 0, service });
        }
        self.shared.publish();
        let answer = rx.recv().await;
        {
            let mut s = self.shared.lock();
            s.pending.remove(&id);
            s.shown.remove(&id);
        }
        self.shared.publish();
        match answer {
            Ok(Answer::Yes(v)) => Ok(v),
            _ => Err(AgentError::Rejected("Rejected by user".into())),
        }
    }

    async fn show(&self, conn: &Connection, device: &OwnedObjectPath, code: String, entered: u16) {
        let info = dev_info(conn, device.as_str()).await;
        {
            let mut s = self.shared.lock();
            let id = match s.display.get(device.as_str()) {
                Some(id) => *id,
                None => {
                    s.next_id += 1;
                    let id = s.next_id;
                    s.display.insert(device.to_string(), id);
                    id
                }
            };
            s.shown.insert(
                id,
                Request { id, kind: RequestKind::Display, device: info, passkey: Some(code), entered, service: None },
            );
        }
        self.shared.publish();
    }
}

#[interface(name = "org.bluez.Agent1")]
impl Agent1 {
    async fn release(&self) {
        self.shared.lock().registered = false;
        self.shared.lock().reason = "released by BlueZ".into();
        self.shared.reject_all(None);
    }

    async fn request_pin_code(
        &self,
        device: OwnedObjectPath,
        #[zbus(connection)] conn: &Connection,
    ) -> Result<String, AgentError> {
        let v = self.ask(conn, RequestKind::Pin, &device, None, None).await?;
        let v = v.trim().to_owned();
        if v.is_empty() || v.chars().count() > 16 {
            return Err(AgentError::Rejected("a PIN is 1-16 characters".into()));
        }
        Ok(v)
    }

    async fn display_pin_code(&self, device: OwnedObjectPath, pincode: String, #[zbus(connection)] conn: &Connection) {
        self.show(conn, &device, pincode, 0).await;
    }

    async fn request_passkey(
        &self,
        device: OwnedObjectPath,
        #[zbus(connection)] conn: &Connection,
    ) -> Result<u32, AgentError> {
        let v = self.ask(conn, RequestKind::Passkey, &device, None, None).await?;
        match v.trim().parse::<u32>() {
            Ok(n) if n <= 999_999 => Ok(n),
            _ => Err(AgentError::Rejected("a passkey is 0-999999".into())),
        }
    }

    async fn display_passkey(
        &self,
        device: OwnedObjectPath,
        passkey: u32,
        entered: u16,
        #[zbus(connection)] conn: &Connection,
    ) {
        // called again for every key typed on the device: same id, new count
        self.show(conn, &device, format!("{passkey:06}"), entered).await;
    }

    async fn request_confirmation(
        &self,
        device: OwnedObjectPath,
        passkey: u32,
        #[zbus(connection)] conn: &Connection,
    ) -> Result<(), AgentError> {
        self.ask(conn, RequestKind::Confirm, &device, Some(format!("{passkey:06}")), None).await.map(|_| ())
    }

    async fn request_authorization(
        &self,
        device: OwnedObjectPath,
        #[zbus(connection)] conn: &Connection,
    ) -> Result<(), AgentError> {
        self.ask(conn, RequestKind::Authorize, &device, None, None).await.map(|_| ())
    }

    async fn authorize_service(
        &self,
        device: OwnedObjectPath,
        uuid: String,
        #[zbus(connection)] conn: &Connection,
    ) -> Result<(), AgentError> {
        // a device we paired (or trust) may use any profile without a question
        let info = dev_info(conn, device.as_str()).await;
        if info.paired || info.trusted {
            return Ok(());
        }
        let name = service_name(&uuid).to_owned();
        self.ask(conn, RequestKind::Service, &device, None, Some((uuid, name))).await.map(|_| ())
    }

    async fn cancel(&self) {
        // BlueZ withdraws the question: paired after a Display*, timed out,
        // or the other side gave up
        self.shared.reject_all(None);
    }
}

enum Cmd {
    Reply { id: u64, ok: bool, value: String },
    Cancel(String),
}

/// The running agent. Dropping it unregisters and stops answering.
pub struct Agent {
    shared: Arc<Shared>,
    cmd: async_channel::Sender<Cmd>,
    _watch: Watch,
}

impl Agent {
    /// The answer to question `id`: `ok` false rejects; `value` is the PIN
    /// or passkey typed (ignored for yes/no questions). A display question's
    /// "no" stops that pairing.
    pub fn reply(&self, id: u64, ok: bool, value: &str) {
        let _ = self.cmd.try_send(Cmd::Reply { id, ok, value: value.to_owned() });
    }

    /// Stops a pairing in flight and rejects its questions.
    pub fn cancel(&self, address: &str) {
        let _ = self.cmd.try_send(Cmd::Cancel(address.to_owned()));
    }

    /// The model as it is now.
    pub fn model(&self) -> AgentModel {
        let s = self.shared.lock();
        AgentModel {
            registered: s.registered,
            reason: s.reason.clone(),
            request: s.shown.values().max_by_key(|r| r.id).cloned(),
        }
    }
}

impl std::fmt::Debug for Agent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Agent").field("model", &self.model()).finish()
    }
}

/// Becomes the desktop's pairing agent on the system bus.
pub fn agent(emit: impl Fn(AgentModel) + Send + Sync + 'static) -> Agent {
    agent_on(Bus::System, emit)
}

/// [`agent`] on another bus. **Tests**: a private one, with a fake BlueZ.
pub fn agent_on(bus: Bus, emit: impl Fn(AgentModel) + Send + Sync + 'static) -> Agent {
    let shared = Arc::new(Shared { state: Mutex::new(State::default()), emit: dedup(emit) });
    let (tx, rx) = async_channel::unbounded();
    let sh = shared.clone();
    let watch = rt::spawn("bluetooth-agent", move |stop| {
        let s2 = sh.clone();
        rt::block_on(&stop, async move {
            let conn = match bus::builder(&bus).and_then(|b| b.serve_at(AGENT_PATH, Agent1 { shared: s2.clone() })) {
                Ok(b) => match b.build().await {
                    Ok(c) => c,
                    Err(e) => return fail(&s2, &e.to_string()),
                },
                Err(e) => return fail(&s2, &e.to_string()),
            };
            bus::drive(&conn, serve(&conn, &s2, rx)).await;
        });
        // stopped (or the bus went): the connection is gone, and BlueZ drops
        // an agent (and its default slot) whose owner leaves the bus
        sh.lock().registered = false;
    });
    shared.publish();
    Agent { shared, cmd: tx, _watch: watch }
}

fn fail(shared: &Shared, why: &str) {
    {
        let mut s = shared.lock();
        s.registered = false;
        s.reason = why.to_owned();
    }
    shared.publish();
}

async fn register(conn: &Connection, shared: &Shared) {
    let path = || OwnedObjectPath::try_from(AGENT_PATH).expect("a valid path");
    let call = |method: &'static str| {
        let body = (path(), CAPABILITY);
        async move { conn.call_method(Some(BLUEZ), "/org/bluez", Some(MANAGER), method, &body).await }
    };
    let mut r = call("RegisterAgent").await;
    if let Err(zbus::Error::MethodError(n, _, _)) = &r
        && n.as_str() == "org.bluez.Error.AlreadyExists"
    {
        let _ = conn.call_method(Some(BLUEZ), "/org/bluez", Some(MANAGER), "UnregisterAgent", &(path(),)).await;
        r = call("RegisterAgent").await;
    }
    let r = match r {
        Ok(_) => conn.call_method(Some(BLUEZ), "/org/bluez", Some(MANAGER), "RequestDefaultAgent", &(path(),)).await,
        Err(e) => Err(e),
    };
    {
        let mut s = shared.lock();
        match r {
            Ok(_) => {
                s.registered = true;
                s.reason.clear();
            }
            Err(e) => {
                s.registered = false;
                s.reason = match &e {
                    zbus::Error::MethodError(n, _, _)
                        if n.as_str().ends_with(".ServiceUnknown") || n.as_str().ends_with(".NameHasNoOwner") =>
                    {
                        "bluetooth.service is not running".into()
                    }
                    zbus::Error::MethodError(n, m, _) => friendly(n.as_str(), m.as_deref().unwrap_or("")),
                    e => e.to_string(),
                };
            }
        }
    }
    shared.publish();
}

async fn serve(conn: &Connection, shared: &Arc<Shared>, rx: async_channel::Receiver<Cmd>) {
    let rules = vec![owner_rule(BLUEZ), signal_rule(BLUEZ, PROPS, Some("PropertiesChanged"), None)];
    let Ok(mut signals) = bus::signals(conn, &rules).await else { return };
    register(conn, shared).await;
    enum Wake {
        Signal(Option<zbus::Message>),
        Command(Option<Cmd>),
    }
    loop {
        let wake = futures_lite::future::or(async { Wake::Signal(signals.next().await) }, async {
            Wake::Command(rx.recv().await.ok())
        })
        .await;
        match wake {
            // the bus went, or the handle was dropped
            Wake::Signal(None) | Wake::Command(None) => return,
            Wake::Signal(Some(m)) => {
                let (iface, member) = bus::member(&m);
                if member == "NameOwnerChanged" {
                    let owner =
                        m.body().deserialize::<(String, String, String)>().map(|(_, _, n)| n).unwrap_or_default();
                    if owner.is_empty() {
                        {
                            let mut s = shared.lock();
                            s.registered = false;
                            s.reason = "bluetooth.service is not running".into();
                        }
                        shared.reject_all(None);
                    } else {
                        register(conn, shared).await;
                    }
                } else if iface == PROPS {
                    // a device that pairs while a passkey is on screen: the
                    // question is answered
                    let path = bus::path(&m);
                    let has = shared.lock().display.contains_key(&path);
                    if has
                        && let Ok((i, changed, _)) = m.body().deserialize::<(String, Props, Vec<String>)>()
                        && i == DEVICE
                        && p_bool(&changed, "Paired") == Some(true)
                    {
                        {
                            let mut s = shared.lock();
                            if let Some(id) = s.display.remove(&path) {
                                s.shown.remove(&id);
                            }
                        }
                        shared.publish();
                    }
                }
            }
            Wake::Command(Some(cmd)) => match cmd {
                Cmd::Reply { id, ok, value } => {
                    let (pending, display_path) = {
                        let mut s = shared.lock();
                        let p = s.pending.remove(&id);
                        let d = s.display.iter().find(|(_, i)| **i == id).map(|(p, _)| p.clone());
                        (p, d)
                    };
                    if let Some(p) = pending {
                        let _ = p.answer.try_send(if ok { Answer::Yes(value) } else { Answer::No });
                        if !ok {
                            let _ = conn
                                .call_method(Some(BLUEZ), p.path.as_str(), Some(DEVICE), "CancelPairing", &())
                                .await;
                        }
                    } else if let Some(path) = display_path {
                        // nothing to answer: a "no" stops the pairing itself
                        {
                            let mut s = shared.lock();
                            s.display.remove(&path);
                            s.shown.remove(&id);
                        }
                        shared.publish();
                        if !ok {
                            let _ =
                                conn.call_method(Some(BLUEZ), path.as_str(), Some(DEVICE), "CancelPairing", &()).await;
                        }
                    }
                }
                Cmd::Cancel(address) => {
                    if let Ok(path) = super::backend::device_path(conn, &address).await {
                        shared.reject_all(Some(&path));
                        let _ = conn.call_method(Some(BLUEZ), path.as_str(), Some(DEVICE), "CancelPairing", &()).await;
                    }
                }
            },
        }
    }
}
