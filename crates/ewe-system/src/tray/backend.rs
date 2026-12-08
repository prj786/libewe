//! The tray's watcher, host and item actions over the session bus, and the
//! read-only view of another watcher's items.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_lite::StreamExt;
use zbus::connection::Builder;
use zbus::fdo::{RequestNameFlags, RequestNameReply};
use zbus::message::Header;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{OwnedValue, Value};
use zbus::{Connection, Message, MessageStream, interface};

use super::menu::{self, MenuNode};
use super::{Event, IconPixmap, Item, ItemStatus, Menu, Model, ToolTip, WATCHER, WATCHER_PATH, item_key, split_key};
use crate::bus::{self, Bus, DBUS, get_all, get_prop, p_bool, p_str, v_bytes, v_i64, v_str};
use crate::{Watch, rt, watch::dedup};

const ITEM_IFACE: &str = super::ITEM_IFACE;
/// Some items use the freedesktop name for the same interface.
const ITEM_IFACE_FDO: &str = "org.freedesktop.StatusNotifierItem";
/// How long a call to an item may take before we give up on it.
const CALL_TIMEOUT: Duration = Duration::from_secs(3);

fn builder(bus: &Bus) -> zbus::Result<Builder<'static>> {
    Ok(bus::builder(bus)?.method_timeout(CALL_TIMEOUT))
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// ---------------------------------------------------------------- parsing

/// An item from its properties (`GetAll` on the item interface).
pub(crate) fn item_from_props(key: &str, unique: &str, p: &HashMap<String, OwnedValue>) -> Item {
    let (service, path) = split_key(key);
    let s = |k: &str| p_str(p, k).unwrap_or_default();
    let pix = |k: &str| p.get(k).map(|v| pixmaps(v)).unwrap_or_default();
    Item {
        key: key.to_owned(),
        service: service.to_owned(),
        path: path.to_owned(),
        unique: unique.to_owned(),
        id: s("Id"),
        category: s("Category"),
        title: s("Title"),
        status: match s("Status").as_str() {
            "Passive" => ItemStatus::Passive,
            "NeedsAttention" => ItemStatus::NeedsAttention,
            _ => ItemStatus::Active,
        },
        icon_name: s("IconName"),
        icon_theme_path: s("IconThemePath"),
        icon_pixmaps: pix("IconPixmap"),
        attention_icon_name: s("AttentionIconName"),
        attention_pixmaps: pix("AttentionIconPixmap"),
        overlay_icon_name: s("OverlayIconName"),
        overlay_pixmaps: pix("OverlayIconPixmap"),
        tooltip: p.get("ToolTip").map(|v| tooltip(v)).unwrap_or_default(),
        // "/" or "/NO_DBUSMENU" mean none
        menu: p_str(p, "Menu").filter(|m| m.len() > 1 && m != "/NO_DBUSMENU"),
        item_is_menu: p_bool(p, "ItemIsMenu").unwrap_or(false),
    }
}

/// `a(iiay)` → pixmaps; malformed ones (size and length disagree) are left out.
pub(crate) fn pixmaps(v: &Value<'_>) -> Vec<IconPixmap> {
    let v = match v {
        Value::Value(inner) => &**inner,
        v => v,
    };
    let Value::Array(a) = v else { return Vec::new() };
    a.iter()
        .filter_map(|p| {
            let Value::Structure(s) = p else { return None };
            let [w, h, data] = s.fields() else { return None };
            let (w, h) = (u32::try_from(v_i64(w)?).ok()?, u32::try_from(v_i64(h)?).ok()?);
            let argb = v_bytes(data)?;
            (w > 0 && h > 0 && argb.len() == w as usize * h as usize * 4).then(|| IconPixmap {
                width: w,
                height: h,
                argb: argb.into(),
            })
        })
        .collect()
}

/// `(sa(iiay)ss)`: icon name, pixmaps, title, text.
fn tooltip(v: &Value<'_>) -> ToolTip {
    let v = match v {
        Value::Value(inner) => &**inner,
        v => v,
    };
    let Value::Structure(s) = v else { return ToolTip::default() };
    match s.fields() {
        [icon, _, title, text] => ToolTip {
            icon_name: v_str(icon).unwrap_or_default(),
            title: v_str(title).unwrap_or_default(),
            text: crate::notifications::strip_markup(&v_str(text).unwrap_or_default()),
        },
        _ => ToolTip::default(),
    }
}

// ---------------------------------------------------------------- watcher

#[derive(Default)]
struct Registry {
    items: Vec<String>,
    hosts: Vec<String>,
}

struct Watcher {
    registry: Arc<Mutex<Registry>>,
}

#[interface(name = "org.kde.StatusNotifierWatcher")]
impl Watcher {
    async fn register_status_notifier_item(
        &self,
        service: &str,
        #[zbus(header)] header: Header<'_>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) {
        let sender = header.sender().map(|s| s.to_string()).unwrap_or_default();
        if service.is_empty() || (service.starts_with('/') && sender.is_empty()) {
            return;
        }
        let key = item_key(service, &sender);
        let new = {
            let mut r = lock(&self.registry);
            let new = !r.items.contains(&key);
            if new {
                r.items.push(key.clone());
            }
            new
        };
        if new {
            let _ = Self::status_notifier_item_registered(&emitter, &key).await;
        }
    }

    async fn register_status_notifier_host(
        &self,
        service: &str,
        #[zbus(header)] header: Header<'_>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) {
        let sender = header.sender().map(|s| s.to_string()).unwrap_or_default();
        let name = if service.is_empty() || service.starts_with('/') { sender } else { service.to_owned() };
        let first = {
            let mut r = lock(&self.registry);
            let first = r.hosts.is_empty();
            if !r.hosts.contains(&name) {
                r.hosts.push(name);
            }
            first
        };
        if first {
            let _ = Self::status_notifier_host_registered(&emitter).await;
        }
    }

    #[zbus(property)]
    async fn registered_status_notifier_items(&self) -> Vec<String> {
        lock(&self.registry).items.clone()
    }

    #[zbus(property)]
    async fn is_status_notifier_host_registered(&self) -> bool {
        !lock(&self.registry).hosts.is_empty()
    }

    #[zbus(property)]
    async fn protocol_version(&self) -> i32 {
        0
    }

    #[zbus(signal)]
    async fn status_notifier_item_registered(emitter: &SignalEmitter<'_>, service: &str) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn status_notifier_item_unregistered(emitter: &SignalEmitter<'_>, service: &str) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn status_notifier_host_registered(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn status_notifier_host_unregistered(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

async fn claim(conn: &Connection, name: &str) -> bool {
    matches!(
        conn.request_name_with_flags(name, RequestNameFlags::DoNotQueue.into()).await,
        Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner)
    )
}

/// Serves the watcher, takes the name when it is free (and when its other
/// owner leaves), and drops items and hosts whose bus names go away.
async fn run_watcher(bus: Bus) {
    let registry = Arc::new(Mutex::new(Registry::default()));
    let built = async { builder(&bus)?.serve_at(WATCHER_PATH, Watcher { registry: registry.clone() })?.build().await };
    let Ok(conn) = built.await else { return };
    bus::drive(&conn, async {
        let rule = format!("type='signal',sender='{DBUS}',interface='{DBUS}',member='NameOwnerChanged'");
        let Ok(mut s) = bus::signals(&conn, &[rule]).await else { return };
        let mut ours = claim(&conn, WATCHER).await;
        while let Some(m) = s.next().await {
            let Ok((name, _old, new)) = m.body().deserialize::<(String, String, String)>() else { continue };
            if !new.is_empty() {
                continue;
            }
            if name == WATCHER {
                if !ours {
                    // the other watcher left: the name is free now
                    ours = claim(&conn, WATCHER).await;
                }
                continue;
            }
            let (gone, hosts_left) = {
                let mut r = lock(&registry);
                let gone: Vec<String> = r.items.iter().filter(|k| split_key(k).0 == name).cloned().collect();
                r.items.retain(|k| split_key(k).0 != name);
                let had = r.hosts.len();
                r.hosts.retain(|h| *h != name);
                (gone, (had != r.hosts.len()).then_some(r.hosts.len()))
            };
            for key in gone {
                let _ = conn
                    .emit_signal(
                        None::<&str>,
                        WATCHER_PATH,
                        WATCHER,
                        "StatusNotifierItemUnregistered",
                        &(key.as_str(),),
                    )
                    .await;
            }
            if hosts_left == Some(0) {
                let _ =
                    conn.emit_signal(None::<&str>, WATCHER_PATH, WATCHER, "StatusNotifierHostUnregistered", &()).await;
            }
        }
    })
    .await
}

// ------------------------------------------------------------------- host

/// Reads one item; `None` if it doesn't answer.
async fn read_item(conn: &Connection, key: &str) -> Option<Item> {
    let (service, path) = split_key(key);
    let unique = bus::name_owner(conn, service).await?;
    let props = match get_all(conn, service, path, ITEM_IFACE).await {
        Some(p) => p,
        None => get_all(conn, service, path, ITEM_IFACE_FDO).await?,
    };
    Some(item_from_props(key, &unique, &props))
}

/// The items as a host (or a read-only viewer) knows them.
#[derive(Default)]
struct Host {
    items: Vec<Item>,
    available: bool,
}

impl Host {
    fn model(&self) -> Model {
        Model { available: self.available, items: self.items.clone() }
    }

    fn upsert(&mut self, item: Item) {
        match self.items.iter_mut().find(|i| i.key == item.key) {
            Some(slot) => *slot = item,
            None => self.items.push(item),
        }
    }

    /// Reads the watcher's list (registering first, as a host, when
    /// `register` names us): at start, and whenever the watcher changes hands.
    async fn sync(&mut self, conn: &Connection, register: Option<&str>) {
        let present = bus::name_has_owner(conn, WATCHER).await;
        self.available = match register {
            Some(host) => conn
                .call_method(Some(WATCHER), WATCHER_PATH, Some(WATCHER), "RegisterStatusNotifierHost", &(host,))
                .await
                .is_ok(),
            None => present,
        };
        let keys: Vec<String> =
            match get_prop(conn, WATCHER, WATCHER_PATH, WATCHER, "RegisteredStatusNotifierItems").await {
                Some(v) => bus::v_strings(&v),
                None => Vec::new(),
            };
        // items the new watcher doesn't know will register again
        self.items.retain(|i| keys.contains(&i.key));
        for key in keys {
            if let Some(item) = read_item(conn, &key).await {
                self.upsert(item);
            }
        }
    }

    /// One signal; true when the model may have changed.
    async fn on_signal(&mut self, conn: &Connection, m: &Message, register: Option<&str>) -> bool {
        let (iface, member) = bus::member(m);
        match (iface.as_str(), member.as_str()) {
            (DBUS, "NameOwnerChanged") => {
                let Ok((name, _old, new)) = m.body().deserialize::<(String, String, String)>() else { return false };
                if name != WATCHER {
                    return false;
                }
                if new.is_empty() {
                    self.available = false;
                } else {
                    self.sync(conn, register).await;
                }
                true
            }
            (WATCHER, "StatusNotifierItemRegistered") => {
                let Ok(key) = m.body().deserialize::<String>() else { return false };
                match read_item(conn, &key).await {
                    Some(item) => {
                        self.upsert(item);
                        true
                    }
                    None => false,
                }
            }
            (WATCHER, "StatusNotifierItemUnregistered") => {
                let Ok(key) = m.body().deserialize::<String>() else { return false };
                self.items.retain(|i| i.key != key);
                true
            }
            (ITEM_IFACE | ITEM_IFACE_FDO, _) => {
                // NewIcon, NewTitle, NewStatus, NewToolTip …: read that item again
                let (sender, path) = (bus::sender(m), bus::path(m));
                let keys: Vec<String> =
                    self.items.iter().filter(|i| i.unique == sender && i.path == path).map(|i| i.key.clone()).collect();
                for key in &keys {
                    match read_item(conn, key).await {
                        Some(item) => self.upsert(item),
                        None => self.items.retain(|i| i.key != *key),
                    }
                }
                !keys.is_empty()
            }
            _ => false,
        }
    }
}

fn host_rules() -> Vec<String> {
    vec![
        format!("type='signal',sender='{WATCHER}',interface='{WATCHER}'"),
        format!("type='signal',interface='{ITEM_IFACE}'"),
        format!("type='signal',interface='{ITEM_IFACE_FDO}'"),
        bus::owner_rule(WATCHER),
    ]
}

/// Watch the tray on the session bus, read-only: an existing watcher's items
/// and their changes. Never registers as a host, never claims a name.
pub fn watch(emit: impl Fn(Model) + Send + Sync + 'static) -> Watch {
    watch_on(Bus::Session, emit)
}

/// [`watch`] on another bus (tests: a private one).
pub fn watch_on(bus: Bus, emit: impl Fn(Model) + Send + Sync + 'static) -> Watch {
    let emit = dedup(emit);
    rt::spawn("tray-view", move |stop| {
        let e = emit.clone();
        let ended = rt::block_on(&stop, async move {
            let Ok(conn) = async { builder(&bus)?.build().await }.await else { return };
            bus::drive(&conn, async {
                let Ok(mut s) = bus::signals(&conn, &host_rules()).await else { return };
                let mut host = Host::default();
                host.sync(&conn, None).await;
                e(host.model());
                while let Some(m) = s.next().await {
                    if host.on_signal(&conn, &m, None).await {
                        e(host.model());
                    }
                }
            })
            .await
        });
        if ended.is_some() {
            emit(Model::default());
        }
    })
}

// --------------------------------------------------------------- the server

/// The menu that is open, and the task following its signals.
struct OpenMenu {
    key: String,
    /// Dropping it cancels the task, which drops its match rule.
    _follow: zbus::Task<()>,
}

struct Shared {
    emit: Arc<dyn Fn(Event) + Send + Sync>,
    model: Mutex<Option<Model>>,
    open: Mutex<Option<OpenMenu>>,
    /// The last menu sent, so an update that changes nothing sends nothing.
    last_menu: Mutex<Option<Menu>>,
}

impl Shared {
    fn publish(&self, model: Model) {
        {
            let mut last = lock(&self.model);
            if last.as_ref() == Some(&model) {
                return;
            }
            *last = Some(model.clone());
        }
        (self.emit)(Event::Model(model));
    }

    fn find(&self, key: &str) -> Option<Item> {
        lock(&self.model).as_ref()?.items.iter().find(|i| i.key == key).cloned()
    }
}

enum Cmd {
    Activate { key: String, x: i32, y: i32 },
    SecondaryActivate { key: String, x: i32, y: i32 },
    ContextMenu { key: String, x: i32, y: i32 },
    Scroll { key: String, delta: i32, horizontal: bool },
    OpenMenu(String),
    Submenu { key: String, id: i32 },
    Clicked { key: String, id: i32 },
    CloseMenu(String),
}

/// The running tray (watcher + host). Cheap to clone; dropping the last
/// clone stops it and gives the names back.
#[derive(Clone)]
pub struct Server {
    tx: async_channel::Sender<Cmd>,
    shared: Arc<Shared>,
    /// A Mutex only so the handle is Sync (a Watch's stop hook is Send, not Sync).
    _watches: Arc<Mutex<(Watch, Watch)>>,
}

impl std::fmt::Debug for Server {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("tray::Server").finish_non_exhaustive()
    }
}

/// The shell's tray on the session bus: the watcher (when the name is
/// free), the host, and the item actions. Events: the items, menus.
pub fn serve(emit: impl Fn(Event) + Send + Sync + 'static) -> Server {
    serve_on(Bus::Session, emit)
}

/// [`serve`] on another bus. **Tests pass a private bus**: the real
/// session's watcher belongs to the live desktop.
pub fn serve_on(bus: Bus, emit: impl Fn(Event) + Send + Sync + 'static) -> Server {
    let shared = Arc::new(Shared {
        emit: Arc::new(emit),
        model: Mutex::new(None),
        open: Mutex::new(None),
        last_menu: Mutex::new(None),
    });
    let (tx, rx) = async_channel::unbounded();
    let watcher_bus = bus.clone();
    let watcher = rt::spawn("tray-watcher", move |stop| {
        rt::block_on(&stop, run_watcher(watcher_bus));
    });
    let s = shared.clone();
    let host = rt::spawn("tray-host", move |stop| {
        let s2 = s.clone();
        if rt::block_on(&stop, run_host(bus, s, rx)).is_some() {
            s2.publish(Model::default());
        }
    });
    Server { tx, shared, _watches: Arc::new(Mutex::new((watcher, host))) }
}

async fn run_host(bus: Bus, shared: Arc<Shared>, rx: async_channel::Receiver<Cmd>) {
    let Ok(conn) = async { builder(&bus)?.build().await }.await else { return };
    bus::drive(&conn, async {
        let host_name = format!("org.kde.StatusNotifierHost-{}", std::process::id());
        let _ = claim(&conn, &host_name).await;
        let Ok(mut s) = bus::signals(&conn, &host_rules()).await else { return };
        let mut host = Host::default();
        host.sync(&conn, Some(&host_name)).await;
        shared.publish(host.model());
        enum In {
            Signal(Option<Message>),
            Cmd(Option<Cmd>),
        }
        loop {
            let next =
                futures_lite::future::or(async { In::Signal(s.next().await) }, async { In::Cmd(rx.recv().await.ok()) })
                    .await;
            match next {
                In::Signal(None) => return,
                In::Signal(Some(m)) => {
                    if host.on_signal(&conn, &m, Some(&host_name)).await {
                        shared.publish(host.model());
                    }
                }
                // the Server is gone: so are we
                In::Cmd(None) => return,
                In::Cmd(Some(cmd)) => {
                    // each command its own task: an app that hangs holds nothing up
                    let (c, sh) = (conn.clone(), shared.clone());
                    conn.executor().spawn(command(c, sh, cmd), "tray-command").detach();
                }
            }
        }
    })
    .await
}

async fn call_item(conn: &Connection, item: &Item, method: &str, args: &(i32, i32)) -> zbus::Result<()> {
    conn.call_method(Some(item.service.as_str()), item.path.as_str(), Some(ITEM_IFACE), method, args).await.map(|_| ())
}

async fn command(conn: Connection, shared: Arc<Shared>, cmd: Cmd) {
    match cmd {
        Cmd::Activate { key, x, y } => {
            let Some(item) = shared.find(&key) else { return };
            // only a menu, or no Activate: show the menu
            if (item.item_is_menu || call_item(&conn, &item, "Activate", &(x, y)).await.is_err()) && item.menu.is_some()
            {
                open_menu(&conn, &shared, &item).await;
            }
        }
        Cmd::SecondaryActivate { key, x, y } => {
            if let Some(item) = shared.find(&key) {
                let _ = call_item(&conn, &item, "SecondaryActivate", &(x, y)).await;
            }
        }
        Cmd::ContextMenu { key, x, y } => {
            let Some(item) = shared.find(&key) else { return };
            if item.menu.is_some() {
                open_menu(&conn, &shared, &item).await;
            } else {
                let _ = call_item(&conn, &item, "ContextMenu", &(x, y)).await;
            }
        }
        Cmd::Scroll { key, delta, horizontal } => {
            if let Some(item) = shared.find(&key) {
                let orientation = if horizontal { "horizontal" } else { "vertical" };
                let _ = conn
                    .call_method(
                        Some(item.service.as_str()),
                        item.path.as_str(),
                        Some(ITEM_IFACE),
                        "Scroll",
                        &(delta, orientation),
                    )
                    .await;
            }
        }
        Cmd::OpenMenu(key) => {
            if let Some(item) = shared.find(&key) {
                open_menu(&conn, &shared, &item).await;
            }
        }
        Cmd::Submenu { key, id } => {
            let Some(item) = shared.find(&key) else { return };
            let Some(path) = item.menu.clone() else { return };
            let _ = menu_event(&conn, &item, &path, id, "opened").await;
            // Qt fills submenus when they are about to show
            let update = conn
                .call_method(Some(item.service.as_str()), path.as_str(), Some(menu::IFACE), "AboutToShow", &(id,))
                .await
                .ok()
                .and_then(|m| m.body().deserialize::<bool>().ok())
                .unwrap_or(false);
            if update {
                send_menu(&conn, &shared, &item, false).await;
            }
        }
        Cmd::Clicked { key, id } => {
            if let Some(item) = shared.find(&key)
                && let Some(path) = item.menu.as_deref()
            {
                let _ = menu_event(&conn, &item, path, id, "clicked").await;
            }
        }
        Cmd::CloseMenu(key) => {
            let was = lock(&shared.open).take_if(|o| o.key == key);
            *lock(&shared.last_menu) = None;
            if let (Some(_), Some(item)) = (was, shared.find(&key))
                && let Some(path) = item.menu.as_deref()
            {
                let _ = menu_event(&conn, &item, path, 0, "closed").await;
            }
        }
    }
}

async fn menu_event(conn: &Connection, item: &Item, path: &str, id: i32, event: &str) -> zbus::Result<()> {
    let timestamp =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as u32).unwrap_or(0);
    conn.call_method(
        Some(item.service.as_str()),
        path,
        Some(menu::IFACE),
        "Event",
        &(id, event, Value::I32(0), timestamp),
    )
    .await?;
    Ok(())
}

/// Marks the item's menu open (following its signals), tells the app, and
/// sends its layout.
async fn open_menu(conn: &Connection, shared: &Arc<Shared>, item: &Item) {
    let Some(path) = item.menu.clone() else { return };
    let rule = format!("type='signal',interface='{}',sender='{}',path='{path}'", menu::IFACE, item.unique);
    let follow = {
        let (c, sh, it) = (conn.clone(), shared.clone(), item.clone());
        conn.executor().spawn(
            async move {
                let Ok(rule) = zbus::MatchRule::try_from(rule.as_str()) else { return };
                let Ok(mut s) = MessageStream::for_match_rule(rule, &c, None).await else { return };
                while let Some(Ok(m)) = s.next().await {
                    let (_, member) = bus::member(&m);
                    if member == "LayoutUpdated" || member == "ItemsPropertiesUpdated" {
                        send_menu(&c, &sh, &it, false).await;
                    }
                }
            },
            "tray-menu",
        )
    };
    *lock(&shared.open) = Some(OpenMenu { key: item.key.clone(), _follow: follow });
    *lock(&shared.last_menu) = None;
    let _ =
        conn.call_method(Some(item.service.as_str()), path.as_str(), Some(menu::IFACE), "AboutToShow", &(0i32,)).await;
    let _ = menu_event(conn, item, &path, 0, "opened").await;
    send_menu(conn, shared, item, true).await;
}

/// Fetches the whole layout and sends it, unless it is what was sent last.
async fn send_menu(conn: &Connection, shared: &Shared, item: &Item, force: bool) {
    let Some(path) = item.menu.as_deref() else { return };
    let Some(root) = fetch_layout(conn, &item.service, path).await else { return };
    let menu = Menu { item: item.key.clone(), root };
    {
        let mut last = lock(&shared.last_menu);
        if !force && last.as_ref() == Some(&menu) {
            return;
        }
        *last = Some(menu.clone());
    }
    (shared.emit)(Event::Menu(menu));
}

/// `GetLayout(0, -1, [])`: the whole tree, every property.
async fn fetch_layout(conn: &Connection, service: &str, path: &str) -> Option<MenuNode> {
    let reply = conn
        .call_method(Some(service), path, Some(menu::IFACE), "GetLayout", &(0i32, -1i32, Vec::<&str>::new()))
        .await
        .ok()?;
    type Layout = (u32, (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>));
    let (_revision, (id, props, children)): Layout = reply.body().deserialize().ok()?;
    Some(menu::node(id, &props, &children))
}

impl Server {
    /// The items as last read.
    pub fn model(&self) -> Model {
        lock(&self.shared.model).clone().unwrap_or_default()
    }

    fn send(&self, cmd: Cmd) {
        let _ = self.tx.try_send(cmd);
    }

    /// A click: `Activate(x, y)`, or the menu ([`Event::Menu`]) when that is
    /// all the item has. `x`, `y`: where on screen, if known (0, 0 is what
    /// Wayland hosts send).
    pub fn activate(&self, key: &str, x: i32, y: i32) {
        self.send(Cmd::Activate { key: key.to_owned(), x, y });
    }

    /// A middle click: `SecondaryActivate`.
    pub fn secondary_activate(&self, key: &str, x: i32, y: i32) {
        self.send(Cmd::SecondaryActivate { key: key.to_owned(), x, y });
    }

    /// A right click: its DBusMenu ([`Event::Menu`]), or `ContextMenu` for
    /// items that draw their own.
    pub fn context_menu(&self, key: &str, x: i32, y: i32) {
        self.send(Cmd::ContextMenu { key: key.to_owned(), x, y });
    }

    /// The wheel: `Scroll(delta, "vertical" | "horizontal")`.
    pub fn scroll(&self, key: &str, delta: i32, horizontal: bool) {
        self.send(Cmd::Scroll { key: key.to_owned(), delta, horizontal });
    }

    /// Fetches the item's menu: [`Event::Menu`] follows, and again whenever
    /// the app changes it, until [`Server::close_menu`].
    pub fn open_menu(&self, key: &str) {
        self.send(Cmd::OpenMenu(key.to_owned()));
    }

    /// A submenu was shown: tells the app (`opened`, `AboutToShow`), and
    /// sends the layout again if the app filled it just now.
    pub fn submenu_opened(&self, key: &str, id: i32) {
        self.send(Cmd::Submenu { key: key.to_owned(), id });
    }

    /// The person chose a menu item: `Event(id, "clicked")`.
    pub fn menu_clicked(&self, key: &str, id: i32) {
        self.send(Cmd::Clicked { key: key.to_owned(), id });
    }

    /// The menu closed: `Event(0, "closed")`; no more updates for it.
    pub fn close_menu(&self, key: &str) {
        self.send(Cmd::CloseMenu(key.to_owned()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bus::props;
    use zbus::zvariant::{Array, Signature, StructureBuilder};

    #[test]
    fn the_handle_can_live_in_a_ui_state() {
        fn send_sync<T: Send + Sync>() {}
        send_sync::<Server>();
    }

    fn pixmap_value(list: &[(i32, i32, Vec<u8>)]) -> Value<'static> {
        let mut a = Array::new(&Signature::try_from("(iiay)").unwrap());
        for (w, h, data) in list {
            a.append(
                StructureBuilder::new().add_field(*w).add_field(*h).add_field(data.clone()).build().unwrap().into(),
            )
            .unwrap();
        }
        Value::Array(a)
    }

    #[test]
    fn items_parse_from_their_properties() {
        let tip = StructureBuilder::new()
            .add_field("dialog-information")
            .append_field(pixmap_value(&[]))
            .add_field("Bluetooth")
            .add_field("<b>2</b> devices")
            .build()
            .unwrap();
        let p = props(vec![
            ("Id", Value::from("blueman")),
            ("Category", Value::from("Hardware")),
            ("Title", Value::from("Blueman")),
            ("Status", Value::from("NeedsAttention")),
            ("IconName", Value::from("blueman-tray")),
            ("IconPixmap", pixmap_value(&[(2, 2, vec![255; 16]), (1, 1, vec![255, 1, 2, 3]), (3, 3, vec![0; 5])])),
            ("AttentionIconName", Value::from("blueman-active")),
            ("ToolTip", tip.into()),
            ("Menu", Value::ObjectPath("/org/blueman/sni/menu".try_into().unwrap())),
            ("ItemIsMenu", Value::Bool(false)),
        ]);
        let item = item_from_props(":1.4/org/blueman/sni", ":1.4", &p);
        assert_eq!((item.service.as_str(), item.path.as_str()), (":1.4", "/org/blueman/sni"));
        assert_eq!(
            (item.id.as_str(), item.title.as_str(), item.status),
            ("blueman", "Blueman", ItemStatus::NeedsAttention)
        );
        // the broken 3×3 (5 bytes) is dropped
        assert_eq!(item.icon_pixmaps.iter().map(|p| p.width).collect::<Vec<_>>(), [2, 1]);
        assert_eq!((item.tooltip.title.as_str(), item.tooltip.text.as_str()), ("Bluetooth", "2 devices"));
        assert_eq!(item.menu.as_deref(), Some("/org/blueman/sni/menu"));
        assert_eq!(item.shown_icon().0, "blueman-active");
        assert_eq!(Item::pixmap_for(&item.icon_pixmaps, 1).map(|p| p.width), Some(1));
        assert_eq!(Item::pixmap_for(&item.icon_pixmaps, 2).map(|p| p.width), Some(2));
        let none = item_from_props(
            "x/StatusNotifierItem",
            "x",
            &props(vec![("Menu", Value::ObjectPath("/NO_DBUSMENU".try_into().unwrap()))]),
        );
        assert_eq!((none.menu, none.status), (None, ItemStatus::Active));
    }
}
