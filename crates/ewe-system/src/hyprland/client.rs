//! Hyprland's two sockets.

use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::{Client, Event, Keyboard, Model, Monitor, Window, Workspace, address};
use crate::{Error, Watch, rt, watch::dedup};

/// How long a request may take.
const TIMEOUT: Duration = Duration::from_secs(5);
/// How long the events that follow a change wait before they are applied as
/// one. The first batch is applied the moment it arrives (a workspace
/// switch reaches the bar on its first event); what Hyprland sends within
/// the settle after it — the rest of a flood — goes as one batch at its end,
/// so a storm of events costs one look at Hyprland per settle, not one per
/// event.
const SETTLE: Duration = Duration::from_millis(50);

/// One Hyprland instance: the folder its sockets are in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instance {
    dir: PathBuf,
}

impl Instance {
    /// The Hyprland this process runs under (`HYPRLAND_INSTANCE_SIGNATURE`),
    /// `None` outside Hyprland.
    pub fn current() -> Option<Instance> {
        let sig = std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok().filter(|s| !s.is_empty())?;
        Some(Instance::signature(&sig))
    }

    /// A Hyprland by its signature (a nested one, in tests).
    pub fn signature(sig: &str) -> Instance {
        let dir = rt::runtime_dir().join("hypr").join(sig);
        // before 0.40 the sockets were in /tmp/hypr
        let legacy = Path::new("/tmp/hypr").join(sig);
        Instance { dir: if !dir.exists() && legacy.exists() { legacy } else { dir } }
    }

    /// A Hyprland whose sockets are in `dir`.
    pub fn at(dir: impl Into<PathBuf>) -> Instance {
        Instance { dir: dir.into() }
    }

    /// One request on `.socket.sock`, its whole answer.
    pub fn request(&self, cmd: &str) -> Result<String, Error> {
        let mut s = UnixStream::connect(self.dir.join(".socket.sock"))
            .map_err(|e| Error::unavailable(format!("Hyprland: {e}")))?;
        s.set_read_timeout(Some(TIMEOUT))?;
        s.set_write_timeout(Some(TIMEOUT))?;
        s.write_all(cmd.as_bytes())?;
        let mut out = String::new();
        s.read_to_string(&mut out)?;
        Ok(out)
    }

    /// A JSON query: `monitors`, `workspaces`, `activewindow`, `clients`,
    /// `devices`, `activeworkspace` … (the `j/` is added).
    pub fn query(&self, what: &str) -> Result<Value, Error> {
        let text = self.request(&format!("j/{what}"))?;
        serde_json::from_str(&text).map_err(|_| Error::failed("hyprland", text.trim().to_owned()))
    }

    /// Runs a dispatcher: a Lua expression for ewe's Hyprland
    /// (`hl.dsp.focus({ workspace = 3 })`).
    pub fn dispatch(&self, expr: &str) -> Result<(), Error> {
        let reply = self.request(&format!("dispatch {expr}"))?;
        if reply.trim() == "ok" { Ok(()) } else { Err(Error::failed("hyprland", reply.trim().to_owned())) }
    }

    /// Runs Lua in Hyprland (`hyprctl eval`); its answer.
    pub fn eval(&self, lua: &str) -> Result<String, Error> {
        self.request(&format!("eval {lua}"))
    }

    fn events_socket(&self) -> PathBuf {
        self.dir.join(".socket2.sock")
    }
}

fn current() -> Result<Instance, Error> {
    Instance::current().ok_or_else(|| Error::unavailable("not running under Hyprland"))
}

/// [`Instance::request`] on this session's Hyprland.
pub fn request(cmd: &str) -> Result<String, Error> {
    current()?.request(cmd)
}

/// [`Instance::query`] on this session's Hyprland.
pub fn query(what: &str) -> Result<Value, Error> {
    current()?.query(what)
}

/// [`Instance::dispatch`] on this session's Hyprland.
pub fn dispatch(expr: &str) -> Result<(), Error> {
    current()?.dispatch(expr)
}

/// [`Instance::eval`] on this session's Hyprland.
pub fn eval(lua: &str) -> Result<String, Error> {
    current()?.eval(lua)
}

// ---- events -------------------------------------------------------------------

/// Hyprland's events, as they come, from this session's Hyprland
/// (reconnecting when it restarts). Outside Hyprland: nothing.
pub fn events(emit: impl Fn(Event) + Send + Sync + 'static) -> Watch {
    match Instance::current() {
        Some(i) => events_at(i, emit),
        None => Watch::none(),
    }
}

/// [`events`] from another instance.
pub(crate) fn events_at(instance: Instance, emit: impl Fn(Event) + Send + Sync + 'static) -> Watch {
    rt::spawn("hyprland-events", move |stop| {
        follow(
            &stop,
            &instance,
            |_| {},
            |lines| {
                let mut took = Took::Nothing;
                for l in lines {
                    if let Some(e) = Event::parse(&l) {
                        emit(e);
                        took = Took::Something;
                    }
                }
                took
            },
        );
    })
}

/// What a batch of event lines came to, for [`follow`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Took {
    /// Nothing anyone hears of (a `v1` twin alone, an event nobody reads):
    /// the next batch is applied at once as well.
    Nothing,
    /// Something was applied or emitted: the lines that follow within the
    /// settle wait for its end, then go as one batch.
    Something,
    /// Stop following.
    Stop,
}

/// The connection loop both watchers share: connect, `connected(true)`,
/// hand the event lines to `on_lines` in batches, and on a lost connection
/// `connected(false)` and retry with a growing delay. Ends when stopped, or
/// when `on_lines` says [`Took::Stop`].
///
/// The first lines to arrive are handed over the moment they are read
/// (Hyprland writes the events of one change back to back, so the three of a
/// workspace switch are one read). Once a batch did something, the lines of
/// the next [`SETTLE`] are gathered and handed over at its end — and a flood
/// that keeps coming is applied once per settle, never once per event.
fn follow(
    stop: &rt::Stop,
    instance: &Instance,
    mut connected: impl FnMut(bool),
    mut on_lines: impl FnMut(Vec<String>) -> Took,
) {
    let mut backoff = Duration::from_millis(500);
    loop {
        if let Ok(s) = UnixStream::connect(instance.events_socket()) {
            backoff = Duration::from_millis(500);
            let _ = s.set_nonblocking(true);
            connected(true);
            let fd = s.as_raw_fd();
            let mut lines = rt::Lines::default();
            let mut pending: Vec<String> = Vec::new();
            // a batch was applied: until when the lines after it wait
            let mut settling: Option<Instant> = None;
            loop {
                let timeout = settling.map(|until| until.saturating_duration_since(Instant::now()));
                let Some(ready) = rt::wait(stop, &[fd], timeout) else { return };
                if ready[0] {
                    let (got, eof) = lines.read(fd);
                    pending.extend(got);
                    if eof {
                        break;
                    }
                    if settling.is_none() && !pending.is_empty() {
                        // the leading edge: applied now
                        match on_lines(std::mem::take(&mut pending)) {
                            Took::Stop => return,
                            Took::Something => settling = Some(Instant::now() + SETTLE),
                            Took::Nothing => {}
                        }
                    }
                    continue;
                }
                // the settle ended: what gathered meanwhile goes as one batch,
                // and starts another settle when it changed something
                settling = None;
                if !pending.is_empty() {
                    match on_lines(std::mem::take(&mut pending)) {
                        Took::Stop => return,
                        Took::Something => settling = Some(Instant::now() + SETTLE),
                        Took::Nothing => {}
                    }
                }
            }
            if !pending.is_empty() && on_lines(pending) == Took::Stop {
                return;
            }
            connected(false);
        } else if backoff == Duration::from_millis(500) {
            connected(false);
        }
        if stop.sleep(backoff) {
            return;
        }
        backoff = (backoff * 2).min(Duration::from_secs(10));
    }
}

// ---- the model ----------------------------------------------------------------

/// Watch Hyprland: the whole model now and on every change.
pub fn watch(emit: impl Fn(Model) + Send + Sync + 'static) -> Watch {
    match Instance::current() {
        Some(i) => watch_at(i, emit),
        None => {
            emit(Model::default());
            Watch::none()
        }
    }
}

/// What a batch of events made stale: asked again after the batch.
#[derive(Default, Clone, Copy, Debug, PartialEq)]
struct Stale {
    monitors: bool,
    workspaces: bool,
    /// The window in front, when the list cannot say which it is.
    window: bool,
    devices: bool,
    /// The window list: an event it cannot be patched from.
    clients: bool,
}

impl Stale {
    fn all() -> Stale {
        Stale { monitors: true, workspaces: true, window: true, devices: true, clients: true }
    }
    fn any(self) -> bool {
        self.monitors || self.workspaces || self.window || self.devices || self.clients
    }
}

/// What applying a batch did to the model without asking, and what it
/// left stale.
#[derive(Default, Debug)]
struct Applied {
    stale: Stale,
    /// The list (or the front window's title) changed.
    changed: bool,
    /// The last `activewindowv2` of the batch (`Some(None)`: no window).
    active: Option<Option<String>>,
    /// Windows that went to another workspace: their workspace's name and
    /// monitor are looked up once the workspaces are known.
    moved: Vec<String>,
    /// Workspaces were renamed or moved to another monitor.
    relocated: bool,
}

/// `<address>,<0|1>` (`changefloatingmode`, `pin`).
fn address_flag(data: &str) -> Option<(String, bool)> {
    let (a, f) = data.rsplit_once(',')?;
    Some((address(a), f.trim() == "1"))
}

/// Applies a batch of event lines to `m` as far as the events say enough
/// (see the module docs); the rest is marked stale.
fn apply(m: &mut Model, lines: &[String]) -> Applied {
    let mut out = Applied::default();
    for l in lines {
        let Some(e) = Event::parse(l) else { continue };
        match e {
            Event::Workspace { .. }
            | Event::FocusedMonitor { .. }
            | Event::CreateWorkspace { .. }
            | Event::DestroyWorkspace { .. } => {
                out.stale.monitors = true;
                out.stale.workspaces = true;
            }
            Event::MonitorAdded { .. } | Event::MonitorRemoved { .. } => {
                out.stale.monitors = true;
                out.stale.workspaces = true;
                // windows of a display that went are moved by Hyprland itself
                out.stale.clients = true;
            }
            Event::ActiveWindow { address } => {
                if let Some(a) = &address {
                    match focus(m, a) {
                        Some(grouped) => {
                            out.changed = true;
                            // which tab a group shows is Hyprland's to say (its
                            // `hidden` flags do not simply follow the focus)
                            out.stale.clients |= grouped;
                        }
                        None => out.stale.clients = true,
                    }
                }
                out.active = Some(address);
            }
            // what a new window is (its process, floating, monitor) is not in the event
            Event::OpenWindow { .. } => {
                out.stale.workspaces = true;
                out.stale.clients = true;
            }
            Event::CloseWindow { address } => {
                out.stale.workspaces = true;
                match close(m, &address) {
                    Some(grouped) => {
                        out.changed = true;
                        // its group's other tabs change too
                        out.stale.clients |= grouped;
                    }
                    None => out.stale.clients = true,
                }
            }
            Event::MoveWindow { address, workspace } => {
                out.stale.workspaces = true;
                match m.clients.iter_mut().find(|c| c.address == address) {
                    Some(c) => {
                        c.workspace = workspace;
                        // the event's own name for it, until the list of workspaces says
                        if let Some(name) = l.split_once(">>").and_then(|(_, d)| d.splitn(3, ',').nth(2)) {
                            c.workspace_name = name.to_owned();
                        }
                        out.moved.push(address);
                        out.changed = true;
                    }
                    None => out.stale.clients = true,
                }
            }
            // no address in the event: whose state changed is not said
            Event::Fullscreen { .. } => {
                out.stale.workspaces = true;
                out.stale.clients = true;
            }
            Event::ActiveLayout { .. } => out.stale.devices = true,
            Event::ConfigReloaded => out.stale = Stale::all(),
            Event::WindowTitle { address, title } => {
                if let Some(c) = m.clients.iter_mut().find(|c| c.address == address) {
                    c.title = title.clone();
                    out.changed = true;
                }
                if let Some(w) = m.active_window.as_mut().filter(|w| w.address == address) {
                    w.title = title;
                    out.changed = true;
                }
            }
            Event::Urgent { address } => {
                // the window in front as of this event (a focus earlier in the batch counts)
                let front = match &out.active {
                    Some(a) => a.as_deref() == Some(address.as_str()),
                    None => m.active_window.as_ref().is_some_and(|w| w.address == address),
                };
                if let Some(c) = m.clients.iter_mut().find(|c| c.address == address)
                    && !front
                {
                    c.urgent = true;
                    out.changed = true;
                }
            }
            Event::Other { name, data } => match name.as_str() {
                // a workspace renamed or on another display (a special one
                // shown elsewhere takes its windows along): their windows'
                // names and monitors follow the workspace list
                "moveworkspacev2" | "renameworkspace" | "activespecialv2" => {
                    out.stale.monitors = true;
                    out.stale.workspaces = true;
                    out.relocated = true;
                }
                "changefloatingmode" | "pin" => {
                    let floating = name == "changefloatingmode";
                    match address_flag(&data)
                        .and_then(|(a, on)| m.clients.iter_mut().find(|c| c.address == a).map(|c| (c, on)))
                    {
                        Some((c, on)) => {
                            if floating {
                                c.floating = on;
                            } else {
                                c.pinned = on;
                            }
                            out.changed = true;
                        }
                        None => out.stale.clients = true,
                    }
                }
                "togglegroup" | "moveintogroup" | "moveoutofgroup" => out.stale.clients = true,
                _ => {}
            },
            _ => {}
        }
    }
    out
}

/// `address` took the focus: first in the focus history (Hyprland moves it
/// to the front of its history), no longer urgent. `None`: not in the
/// list; else whether it is a tab of a group.
fn focus(m: &mut Model, address: &str) -> Option<bool> {
    let (was, grouped) = m.client(address).map(|c| (c.focus_history, c.grouped.len() > 1))?;
    for c in &mut m.clients {
        if c.address == address {
            c.focus_history = 0;
            c.urgent = false;
        } else if c.focus_history >= 0 && (was < 0 || c.focus_history < was) {
            c.focus_history += 1;
        }
    }
    Some(grouped)
}

/// `address` closed. `None`: not in the list; else whether it was grouped.
fn close(m: &mut Model, address: &str) -> Option<bool> {
    let i = m.clients.iter().position(|c| c.address == address)?;
    let gone = m.clients.remove(i);
    if gone.focus_history >= 0 {
        for c in &mut m.clients {
            if c.focus_history > gone.focus_history {
                c.focus_history -= 1;
            }
        }
    }
    Some(gone.grouped.len() > 1)
}

/// After a batch and the answers: each moved window's workspace name and
/// monitor from the workspace list, and the window in front from the list.
/// True: the front window is not in the list (ask Hyprland).
fn settle(m: &mut Model, applied: &Applied) -> bool {
    let place = |c: &mut Client, workspaces: &[Workspace], monitors: &[Monitor]| {
        if let Some(w) = workspaces.iter().find(|w| w.id == c.workspace) {
            c.workspace_name = w.name.clone();
            if let Some(mon) = monitors.iter().find(|x| x.name == w.monitor) {
                c.monitor = mon.id;
            }
        }
    };
    for c in &mut m.clients {
        if applied.relocated || applied.moved.contains(&c.address) {
            place(c, &m.workspaces, &m.monitors);
        }
    }
    let front = match &applied.active {
        Some(None) => {
            m.active_window = None;
            return false;
        }
        Some(Some(a)) => Some(a.clone()),
        None => m.active_window.as_ref().map(|w| w.address.clone()),
    };
    match front {
        Some(a) => match m.client(&a).map(Client::window) {
            Some(w) => {
                m.active_window = Some(w);
                false
            }
            None => true,
        },
        None => false,
    }
}

/// [`watch`] on another instance (a nested Hyprland, a test's fake).
pub(crate) fn watch_at(instance: Instance, emit: impl Fn(Model) + Send + Sync + 'static) -> Watch {
    let emit = dedup(emit);
    rt::spawn("hyprland", move |stop| {
        let mut model = Model::default();
        let inst = instance.clone();
        let emit2 = emit.clone();
        let model_cell = std::cell::RefCell::new(&mut model);
        follow(
            &stop,
            &instance,
            |up| {
                let mut m = model_cell.borrow_mut();
                if up {
                    refresh(&inst, &mut m, Stale::all());
                } else {
                    **m = Model::default();
                }
                emit2((**m).clone());
            },
            |lines| {
                let mut m = model_cell.borrow_mut();
                let applied = apply(&mut m, &lines);
                if applied.stale.any() {
                    refresh(&inst, &mut m, applied.stale);
                }
                if settle(&mut m, &applied) && !applied.stale.window {
                    // a window the list does not know is in front: ask
                    refresh(&inst, &mut m, Stale { window: true, ..Stale::default() });
                }
                if applied.stale.any() || applied.changed || applied.active.is_some() {
                    emit((**m).clone());
                    Took::Something
                } else {
                    Took::Nothing
                }
            },
        );
    })
}

/// Asks Hyprland again for what is stale.
fn refresh(inst: &Instance, m: &mut Model, stale: Stale) {
    let mut ok = true;
    if stale.monitors {
        match inst.query("monitors") {
            Ok(v) => m.monitors = v.as_array().map(|a| a.iter().map(monitor).collect()).unwrap_or_default(),
            Err(_) => ok = false,
        }
        m.active_workspace = m.monitors.iter().find(|x| x.focused).map(|x| x.active_workspace);
    }
    if stale.workspaces {
        match inst.query("workspaces") {
            Ok(v) => {
                let mut w: Vec<Workspace> = v.as_array().map(|a| a.iter().map(workspace).collect()).unwrap_or_default();
                w.sort_by_key(|w| w.id);
                m.workspaces = w;
            }
            Err(_) => ok = false,
        }
    }
    if stale.window {
        match inst.query("activewindow") {
            Ok(v) => m.active_window = window(&v),
            Err(_) => ok = false,
        }
    }
    if stale.devices {
        match inst.query("devices") {
            Ok(v) => m.keyboard = keyboard(&v),
            Err(_) => ok = false,
        }
    }
    if stale.clients {
        match inst.query("clients") {
            Ok(v) => {
                let fresh: Vec<Client> =
                    v.as_array().map(|a| a.iter().filter_map(client).collect()).unwrap_or_default();
                // the order they appeared in, as Quickshell kept it: Hyprland's
                // own order is its stacking order (a window floated or raised
                // moves to the end), and the dock's tiles would jump with it
                let mut list: Vec<Client> = m
                    .clients
                    .iter()
                    .filter_map(|old| fresh.iter().find(|c| c.address == old.address).cloned())
                    .collect();
                for c in fresh {
                    if !list.iter().any(|x| x.address == c.address) {
                        list.push(c);
                    }
                }
                // Hyprland's list has no urgency: keep what the events said
                for c in &mut list {
                    c.urgent = c.focus_history != 0 && m.client(&c.address).is_some_and(|o| o.urgent);
                }
                m.clients = list;
            }
            Err(_) => ok = false,
        }
    }
    m.available = ok;
}

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").to_owned()
}

fn n(v: &Value, k: &str) -> i64 {
    v.get(k).and_then(Value::as_i64).unwrap_or(0)
}

fn b(v: &Value, k: &str) -> bool {
    v.get(k).and_then(Value::as_bool).unwrap_or(false)
}

pub(crate) fn monitor(v: &Value) -> Monitor {
    let special = v.get("specialWorkspace").map(|w| s(w, "name")).filter(|s| !s.is_empty());
    Monitor {
        id: n(v, "id"),
        name: s(v, "name"),
        description: s(v, "description"),
        width: n(v, "width").max(0) as u32,
        height: n(v, "height").max(0) as u32,
        x: n(v, "x") as i32,
        y: n(v, "y") as i32,
        scale: v.get("scale").and_then(Value::as_f64).unwrap_or(1.0) as f32,
        focused: b(v, "focused"),
        active_workspace: v.get("activeWorkspace").map(|w| n(w, "id")).unwrap_or(0),
        special_workspace: special,
        disabled: b(v, "disabled"),
    }
}

pub(crate) fn workspace(v: &Value) -> Workspace {
    Workspace {
        id: n(v, "id"),
        name: s(v, "name"),
        monitor: s(v, "monitor"),
        windows: n(v, "windows").max(0) as u32,
        fullscreen: b(v, "hasfullscreen"),
    }
}

/// `{}` (no window) is `None`.
pub(crate) fn window(v: &Value) -> Option<Window> {
    let address = s(v, "address");
    if address.is_empty() {
        return None;
    }
    Some(Window {
        address,
        class: s(v, "class"),
        title: s(v, "title"),
        workspace: v.get("workspace").map(|w| n(w, "id")).unwrap_or(0),
        pid: n(v, "pid"),
        floating: b(v, "floating"),
        fullscreen: fullscreen(v),
        xwayland: b(v, "xwayland"),
    })
}

/// One entry of `j/clients`; `None` without an address.
pub(crate) fn client(v: &Value) -> Option<Client> {
    let address = s(v, "address");
    if address.is_empty() {
        return None;
    }
    let ws = v.get("workspace");
    Some(Client {
        address,
        class: s(v, "class"),
        title: s(v, "title"),
        initial_class: s(v, "initialClass"),
        workspace: ws.map(|w| n(w, "id")).unwrap_or(0),
        workspace_name: ws.map(|w| s(w, "name")).unwrap_or_default(),
        monitor: v.get("monitor").and_then(Value::as_i64).unwrap_or(-1),
        pid: n(v, "pid"),
        floating: b(v, "floating"),
        fullscreen: fullscreen(v),
        pinned: b(v, "pinned"),
        grouped: v
            .get("grouped")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(super::address).collect())
            .unwrap_or_default(),
        hidden: b(v, "hidden"),
        urgent: false,
        xwayland: b(v, "xwayland"),
        focus_history: v.get("focusHistoryID").and_then(Value::as_i64).unwrap_or(-1),
    })
}

/// `fullscreen` is a mode number since Hyprland 0.42 (a bool before).
fn fullscreen(v: &Value) -> bool {
    v.get("fullscreen").is_some_and(|f| f.as_i64().map(|i| i != 0).or(f.as_bool()).unwrap_or(false))
}

/// The main keyboard (else the first), from `j/devices`.
pub(crate) fn keyboard(v: &Value) -> Option<Keyboard> {
    let all = v.get("keyboards")?.as_array()?;
    let k = all.iter().find(|k| b(k, "main")).or_else(|| all.first())?;
    Some(Keyboard {
        name: s(k, "name"),
        layout: s(k, "active_keymap"),
        layouts: s(k, "layout").split(',').map(|l| l.trim().to_owned()).filter(|l| !l.is_empty()).collect(),
        index: n(k, "active_layout_index").max(0) as usize,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;
    use std::sync::{Arc, Mutex, mpsc};

    const MONITORS: &str = r#"[{"id":0,"name":"DP-1","description":"HP Inc. HP Z27","width":3840,"height":2160,"x":0,"y":0,
        "activeWorkspace":{"id":2,"name":"2"},"specialWorkspace":{"name":""},"scale":1.25,"focused":false,"disabled":false},
        {"id":1,"name":"HDMI-A-1","description":"Dell","width":2560,"height":1440,"x":3072,"y":0,
        "activeWorkspace":{"id":13,"name":"13"},"specialWorkspace":{"name":"special:minimized"},"scale":1.0,"focused":true}]"#;
    const WORKSPACES: &str = r#"[{"id":13,"name":"13","monitor":"HDMI-A-1","windows":3,"hasfullscreen":false},
        {"id":2,"name":"2","monitor":"DP-1","windows":1,"hasfullscreen":true}]"#;
    const WINDOW: &str = r#"{"address":"0x55b795bb9cc0","class":"kitty","title":"vim","workspace":{"id":13,"name":"13"},
        "pid":971817,"floating":false,"fullscreen":0,"xwayland":false}"#;
    const DEVICES: &str = r#"{"keyboards":[{"name":"mouse","layout":"us,ge","active_keymap":"English (US)","active_layout_index":0,"main":false},
        {"name":"logitech-keyboard","layout":"us,ge","active_keymap":"Georgian","active_layout_index":1,"main":true}]}"#;
    /// The window in front (WINDOW), a browser on the other display, a
    /// minimized player and two tabs of a group.
    const CLIENTS: &str = r#"[
        {"address":"0x55b795bb9cc0","class":"kitty","title":"vim","initialClass":"kitty","workspace":{"id":13,"name":"13"},
         "monitor":1,"pid":971817,"floating":false,"fullscreen":0,"pinned":false,"grouped":[],"hidden":false,"xwayland":false,"focusHistoryID":0},
        {"address":"0x55b7aaaa0001","class":"ewe-web","title":"Inbox","initialClass":"ewe-web","workspace":{"id":2,"name":"2"},
         "monitor":0,"pid":4242,"floating":false,"fullscreen":0,"pinned":false,"grouped":[],"hidden":false,"xwayland":false,"focusHistoryID":1},
        {"address":"0x55b7aaaa0002","class":"ewe-player","title":"A song","initialClass":"ewe-player","workspace":{"id":-98,"name":"special:minimized"},
         "monitor":1,"pid":5151,"floating":true,"fullscreen":0,"pinned":false,"grouped":[],"hidden":false,"xwayland":false,"focusHistoryID":2},
        {"address":"0x55b7aaaa0003","class":"kitty","title":"tab one","initialClass":"kitty","workspace":{"id":13,"name":"13"},
         "monitor":1,"pid":6161,"floating":false,"fullscreen":0,"pinned":false,"grouped":["0x55b7aaaa0003","0x55b7aaaa0004"],"hidden":false,"xwayland":false,"focusHistoryID":3},
        {"address":"0x55b7aaaa0004","class":"kitty","title":"tab two","initialClass":"kitty","workspace":{"id":13,"name":"13"},
         "monitor":1,"pid":6262,"floating":false,"fullscreen":0,"pinned":false,"grouped":["0x55b7aaaa0003","0x55b7aaaa0004"],"hidden":true,"xwayland":false,"focusHistoryID":-1}
    ]"#;

    fn listed() -> Model {
        let v: Value = serde_json::from_str(CLIENTS).unwrap();
        let mut m = Model {
            available: true,
            monitors: serde_json::from_str::<Value>(MONITORS)
                .unwrap()
                .as_array()
                .unwrap()
                .iter()
                .map(monitor)
                .collect(),
            workspaces: serde_json::from_str::<Value>(WORKSPACES)
                .unwrap()
                .as_array()
                .unwrap()
                .iter()
                .map(workspace)
                .collect(),
            clients: v.as_array().unwrap().iter().filter_map(client).collect(),
            ..Model::default()
        };
        m.workspaces.sort_by_key(|w| w.id);
        m.active_window = window(&serde_json::from_str(WINDOW).unwrap());
        m
    }

    fn lines(text: &str) -> Vec<String> {
        text.lines().map(str::to_owned).collect()
    }

    fn history(m: &Model) -> Vec<(String, i64)> {
        m.clients.iter().map(|c| (c.address[c.address.len() - 4..].to_owned(), c.focus_history)).collect()
    }

    #[test]
    fn the_list_parses_like_the_front_window() {
        let m = listed();
        assert_eq!(m.clients.len(), 5);
        assert_eq!(m.clients[0].window(), m.active_window.clone().unwrap());
        let p = &m.clients[2];
        assert!(p.minimized() && p.floating && p.workspace == -98 && p.monitor == 1);
        assert_eq!(m.clients[3].grouped, ["0x55b7aaaa0003", "0x55b7aaaa0004"]);
        assert!(m.clients[4].hidden && m.clients[4].focus_history == -1 && !m.clients[4].urgent);
    }

    #[test]
    fn events_that_say_enough_are_applied_without_asking() {
        let mut m = listed();
        // a title of a window behind, floating, pinning: patched, nothing stale
        let a = apply(
            &mut m,
            &lines("windowtitlev2>>55b7aaaa0001,Inbox (3)\nchangefloatingmode>>55b7aaaa0001,1\npin>>55b7aaaa0001,1"),
        );
        assert_eq!(a.stale, Stale::default());
        assert!(a.changed);
        let web = m.client("0x55b7aaaa0001").unwrap();
        assert_eq!((web.title.as_str(), web.floating, web.pinned), ("Inbox (3)", true, true));
        // the focus moves: the history follows Hyprland's (moved to the front)
        let a = apply(&mut m, &lines("activewindow>>ewe-web,Inbox (3)\nactivewindowv2>>55b7aaaa0001"));
        assert_eq!(a.stale, Stale::default());
        assert!(!settle(&mut m, &a));
        assert_eq!(m.active_window.as_ref().unwrap().address, "0x55b7aaaa0001");
        assert_eq!(m.active_window.as_ref().unwrap().title, "Inbox (3)");
        assert_eq!(
            history(&m),
            [("9cc0".into(), 1), ("0001".into(), 0), ("0002".into(), 2), ("0003".into(), 3), ("0004".into(), -1)]
        );
        // a window never focused takes the focus: everyone else moves back one
        let a = apply(&mut m, &lines("urgent>>55b795bb9cc0\nactivewindowv2>>55b7aaaa0004"));
        assert!(m.client("0x55b795bb9cc0").unwrap().urgent);
        assert!(!settle(&mut m, &a));
        assert_eq!(
            history(&m),
            [("9cc0".into(), 2), ("0001".into(), 1), ("0002".into(), 3), ("0003".into(), 4), ("0004".into(), 0)]
        );
        // a tab of a group took the focus: which tab shows is asked again
        assert_eq!(a.stale, Stale { clients: true, ..Stale::default() });
        // urgency ends with the focus
        apply(&mut m, &lines("activewindowv2>>55b795bb9cc0"));
        assert!(!m.client("0x55b795bb9cc0").unwrap().urgent);
        // a window moves to the other display's workspace: the event's id and
        // name now, the monitor once the workspaces are known
        let a = apply(&mut m, &lines("movewindow>>55b7aaaa0002,2\nmovewindowv2>>55b7aaaa0002,2,2"));
        assert_eq!(a.stale, Stale { workspaces: true, ..Stale::default() });
        settle(&mut m, &a);
        let p = m.client("0x55b7aaaa0002").unwrap();
        assert_eq!((p.workspace, p.workspace_name.as_str(), p.monitor, p.minimized()), (2, "2", 0, false));
        // a window closes: gone, the history closes up
        let a = apply(&mut m, &lines("closewindow>>55b7aaaa0001"));
        assert_eq!(a.stale, Stale { workspaces: true, ..Stale::default() });
        assert!(m.client("0x55b7aaaa0001").is_none());
        assert_eq!(history(&m), [("9cc0".into(), 0), ("0002".into(), 2), ("0003".into(), 3), ("0004".into(), 1)]);
        // nothing to focus: no window in front
        let a = apply(&mut m, &lines("activewindowv2>>,"));
        assert!(!settle(&mut m, &a));
        assert_eq!(m.active_window, None);
    }

    #[test]
    fn events_that_do_not_say_enough_read_the_list_again() {
        for (event, workspaces) in [
            ("openwindow>>55b7ffff0001,13,kitty,new", true),
            ("fullscreen>>1", true),
            ("togglegroup>>1,55b795bb9cc0,55b7aaaa0001", false),
            ("moveintogroup>>55b7aaaa0001", false),
            ("moveoutofgroup>>55b7aaaa0003", false),
            ("monitorremovedv2>>1,HDMI-A-1,Dell", true),
            ("activewindowv2>>55b7ffff0002", false),
            ("closewindow>>55b7aaaa0003", true),
            ("changefloatingmode>>55b7ffff0003,1", false),
        ] {
            let mut m = listed();
            let a = apply(&mut m, &lines(event));
            assert!(a.stale.clients, "{event}");
            assert_eq!(a.stale.workspaces, workspaces, "{event}");
        }
        let mut m = listed();
        assert_eq!(apply(&mut m, &lines("configreloaded>>")).stale, Stale::all());
    }

    #[test]
    fn query_answers_become_the_model() {
        let m: Vec<Monitor> =
            serde_json::from_str::<Value>(MONITORS).unwrap().as_array().unwrap().iter().map(monitor).collect();
        assert_eq!(
            (m[0].name.as_str(), m[0].active_workspace, m[0].scale, m[0].special_workspace.clone()),
            ("DP-1", 2, 1.25, None)
        );
        assert_eq!((m[1].focused, m[1].special_workspace.as_deref()), (true, Some("special:minimized")));
        let w = window(&serde_json::from_str(WINDOW).unwrap()).unwrap();
        assert_eq!(
            (w.address.as_str(), w.class.as_str(), w.workspace, w.pid, w.fullscreen),
            ("0x55b795bb9cc0", "kitty", 13, 971817, false)
        );
        assert_eq!(window(&serde_json::json!({})), None);
        let k = keyboard(&serde_json::from_str(DEVICES).unwrap()).unwrap();
        assert_eq!(
            (k.name.as_str(), k.layout.as_str(), k.layouts.clone(), k.index),
            ("logitech-keyboard", "Georgian", vec!["us".to_string(), "ge".into()], 1)
        );
    }

    /// A fake Hyprland in a folder: answers queries from fixtures, logs
    /// requests, and streams the events the test sends.
    struct Fake {
        dir: tempfile::TempDir,
        requests: Arc<Mutex<Vec<String>>>,
        events: mpsc::Sender<Option<String>>,
    }

    fn fake() -> Fake {
        let dir = tempfile::tempdir().unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let req = UnixListener::bind(dir.path().join(".socket.sock")).unwrap();
        let log = requests.clone();
        std::thread::spawn(move || {
            for c in req.incoming() {
                let Ok(mut c) = c else { continue };
                let mut buf = [0u8; 4096];
                let n = c.read(&mut buf).unwrap_or(0);
                let cmd = String::from_utf8_lossy(&buf[..n]).into_owned();
                log.lock().unwrap().push(cmd.clone());
                let reply = match cmd.as_str() {
                    "j/monitors" => MONITORS,
                    "j/workspaces" => WORKSPACES,
                    "j/activewindow" => WINDOW,
                    "j/devices" => DEVICES,
                    "j/clients" => CLIENTS,
                    c if c.starts_with("dispatch hl.dsp.") => "ok",
                    _ => "unknown request",
                };
                let _ = c.write_all(reply.as_bytes());
            }
        });
        let ev = UnixListener::bind(dir.path().join(".socket2.sock")).unwrap();
        let (tx, rx) = mpsc::channel::<Option<String>>();
        std::thread::spawn(move || {
            let mut conn: Option<UnixStream> = None;
            // lines sent before the watcher has connected wait for it: a
            // test that sent one too early used to lose it (flaky under load)
            let mut pending: Vec<String> = Vec::new();
            ev.set_nonblocking(true).unwrap();
            loop {
                if let Ok((mut c, _)) = ev.accept() {
                    for line in pending.drain(..) {
                        let _ = c.write_all(line.as_bytes());
                    }
                    conn = Some(c);
                }
                match rx.recv_timeout(Duration::from_millis(20)) {
                    // None: drop the connection (Hyprland restarting)
                    Ok(None) => {
                        conn = None;
                        pending.clear();
                    }
                    Ok(Some(line)) => match conn.as_mut() {
                        Some(c) => {
                            let _ = c.write_all(line.as_bytes());
                        }
                        None => pending.push(line),
                    },
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(_) => return,
                }
            }
        });
        Fake { dir, requests, events: tx }
    }

    fn wait_for<M: Clone + std::fmt::Debug>(seen: &Arc<Mutex<Vec<M>>>, ok: impl Fn(&M) -> bool) -> M {
        for _ in 0..200 {
            if let Some(m) = seen.lock().unwrap().iter().rev().find(|m| ok(m)) {
                return m.clone();
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("never seen: {:#?}", seen.lock().unwrap());
    }

    #[test]
    fn the_watcher_follows_events_and_reconnects() {
        let f = fake();
        let seen = Arc::new(Mutex::new(Vec::<Model>::new()));
        let s = seen.clone();
        let _w = watch_at(Instance::at(f.dir.path()), move |m| s.lock().unwrap().push(m));
        let m = wait_for(&seen, |m| m.available);
        assert_eq!((m.active_workspace, m.monitors.len(), m.workspaces[0].id), (Some(13), 2, 2));
        assert_eq!(m.active_window.as_ref().unwrap().title, "vim");
        assert_eq!(m.keyboard.as_ref().unwrap().layout, "Georgian");
        // the title of the window in front: patched without asking
        f.requests.lock().unwrap().clear();
        f.events.send(Some("windowtitlev2>>55b795bb9cc0,vim: notes.md\n".into())).unwrap();
        wait_for(&seen, |m| m.active_window.as_ref().is_some_and(|w| w.title == "vim: notes.md"));
        assert!(f.requests.lock().unwrap().is_empty(), "{:?}", f.requests.lock().unwrap());
        // a workspace switch is three events and one look at monitors + workspaces
        f.events.send(Some("workspace>>2\nworkspacev2>>2,2\nfocusedmonv2>>DP-1,2\n".into())).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let asked = f.requests.lock().unwrap().clone();
        assert_eq!(asked, ["j/monitors", "j/workspaces"]);
        // Hyprland goes away: unavailable, then back
        let before = seen.lock().unwrap().len();
        f.events.send(None).unwrap();
        wait_for(&seen, |m: &Model| !m.available);
        let m = wait_for(&seen, |m: &Model| m.available);
        assert!(seen.lock().unwrap().len() > before && m.available);
    }

    /// Milliseconds until `ok` holds for the fake's request log (polled every
    /// millisecond), or 1000.
    fn ms_until(f: &Fake, ok: impl Fn(&[String]) -> bool) -> u128 {
        let t0 = std::time::Instant::now();
        while t0.elapsed() < Duration::from_secs(1) {
            if ok(&f.requests.lock().unwrap()) {
                return t0.elapsed().as_millis();
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        1000
    }

    #[test]
    fn a_change_is_applied_on_its_first_event_and_a_flood_once_per_settle() {
        let f = fake();
        let seen = Arc::new(Mutex::new(Vec::<Model>::new()));
        let s = seen.clone();
        let _w = watch_at(Instance::at(f.dir.path()), move |m| s.lock().unwrap().push(m));
        wait_for(&seen, |m| m.available);
        std::thread::sleep(Duration::from_millis(100));
        // a workspace switch: Hyprland is asked at once, not after the settle
        f.requests.lock().unwrap().clear();
        f.events.send(Some("workspace>>2\nworkspacev2>>2,2\nfocusedmonv2>>DP-1,2\n".into())).unwrap();
        let took = ms_until(&f, |r| r.contains(&"j/workspaces".to_string()));
        assert!(took < SETTLE.as_millis(), "asked after {took} ms (the settle is {} ms)", SETTLE.as_millis());
        // a v1 twin alone does nothing, and does not make the v2 line wait
        std::thread::sleep(SETTLE + Duration::from_millis(20));
        f.requests.lock().unwrap().clear();
        f.events.send(Some("workspace>>3\n".into())).unwrap();
        std::thread::sleep(Duration::from_millis(5));
        f.events.send(Some("workspacev2>>3,3\n".into())).unwrap();
        let took = ms_until(&f, |r| r.contains(&"j/workspaces".to_string()));
        assert!(took < SETTLE.as_millis(), "the v2 line waited {took} ms behind a v1 twin");
        // a flood: twenty moves over 100 ms are one look at the workspaces
        // at once and then one per settle
        std::thread::sleep(SETTLE + Duration::from_millis(20));
        f.requests.lock().unwrap().clear();
        for _ in 0..20 {
            f.events.send(Some("movewindowv2>>55b7aaaa0002,2,2\n".into())).unwrap();
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(SETTLE + Duration::from_millis(50));
        let asked = f.requests.lock().unwrap().iter().filter(|r| *r == "j/workspaces").count();
        assert!((2..=4).contains(&asked), "{asked} looks at the workspaces for twenty events in 100 ms");
    }

    #[test]
    fn the_window_list_is_read_once_and_kept_from_events() {
        let f = fake();
        let seen = Arc::new(Mutex::new(Vec::<Model>::new()));
        let s = seen.clone();
        let _w = watch_at(Instance::at(f.dir.path()), move |m| s.lock().unwrap().push(m));
        let m = wait_for(&seen, |m| m.available);
        assert_eq!(m.clients.len(), 5);
        assert_eq!(f.requests.lock().unwrap().iter().filter(|r| *r == "j/clients").count(), 1);
        // a title behind, the focus moving: applied, nothing asked
        f.requests.lock().unwrap().clear();
        f.events.send(Some("windowtitlev2>>55b7aaaa0001,Inbox (1)\nactivewindowv2>>55b7aaaa0001\n".into())).unwrap();
        let m = wait_for(&seen, |m| m.active_window.as_ref().is_some_and(|w| w.address == "0x55b7aaaa0001"));
        assert_eq!(m.active_window.as_ref().unwrap().title, "Inbox (1)");
        assert_eq!(m.client("0x55b7aaaa0001").unwrap().focus_history, 0);
        std::thread::sleep(Duration::from_millis(100));
        assert!(f.requests.lock().unwrap().is_empty(), "{:?}", f.requests.lock().unwrap());
        // a window moves: only the workspaces (their window counts) are asked
        f.events.send(Some("movewindowv2>>55b7aaaa0002,2,2\n".into())).unwrap();
        wait_for(&seen, |m| m.client("0x55b7aaaa0002").is_some_and(|c| c.workspace == 2 && c.monitor == 0));
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(*f.requests.lock().unwrap(), ["j/workspaces"]);
        // a window opens: the event does not say enough, the list is read again
        f.requests.lock().unwrap().clear();
        f.events.send(Some("openwindow>>55b7ffff0001,13,kitty,new\nactivewindowv2>>55b7ffff0001\n".into())).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        // (the fake's list has no such window: the one in front is then asked for)
        assert_eq!(*f.requests.lock().unwrap(), ["j/workspaces", "j/clients", "j/activewindow"]);
    }

    #[test]
    fn requests_and_dispatch() {
        let f = fake();
        let i = Instance::at(f.dir.path());
        assert_eq!(i.query("workspaces").unwrap().as_array().unwrap().len(), 2);
        i.dispatch("hl.dsp.focus({ workspace = 3 })").unwrap();
        let e = i.dispatch("nonsense").unwrap_err();
        assert!(matches!(&e, Error::Failed { message, .. } if message == "unknown request"), "{e:?}");
        assert!(matches!(Instance::at("/nonexistent").request("j/version"), Err(Error::Unavailable { .. })));
        assert_eq!(f.requests.lock().unwrap()[1], "dispatch hl.dsp.focus({ workspace = 3 })");
    }

    /// Against a NESTED Hyprland only (the run-ewe driver's): `EWE_SYSTEM_NEST_SIG=<its signature>
    /// cargo test -p ewe-system --lib hyprland -- --ignored`. Never the host's.
    #[test]
    #[ignore = "needs a nested Hyprland: EWE_SYSTEM_NEST_SIG=<signature>"]
    fn dispatch_in_a_nested_hyprland() {
        let Some(sig) = std::env::var("EWE_SYSTEM_NEST_SIG").ok().filter(|s| !s.is_empty()) else {
            eprintln!("skipped: no nested Hyprland");
            return;
        };
        assert_ne!(
            std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok().as_deref(),
            Some(sig.as_str()),
            "never the host's Hyprland"
        );
        let i = Instance::signature(&sig);
        let seen = Arc::new(Mutex::new(Vec::<Model>::new()));
        let s = seen.clone();
        let _w = watch_at(i.clone(), move |m| s.lock().unwrap().push(m));
        wait_for(&seen, |m| m.available);
        i.dispatch("hl.dsp.focus({ workspace = 4 })").unwrap();
        let m = wait_for(&seen, |m| m.active_workspace == Some(4));
        assert!(m.workspaces.iter().any(|w| w.id == 4), "{m:#?}");
        i.dispatch("hl.dsp.focus({ workspace = 1 })").unwrap();
        wait_for(&seen, |m| m.active_workspace == Some(1));
        let bad = i.dispatch("hl.dsp.no_such_dispatcher()").unwrap_err();
        eprintln!("a bad dispatch says: {bad}");
        eprintln!("eval says: {:?}", i.eval("return 1 + 1"));
    }

    /// The list kept from events against the list Hyprland gives, step by
    /// step, in a NESTED Hyprland only (with kitty):
    /// `EWE_SYSTEM_NEST_SIG=<its signature> cargo test -p ewe-system --lib window_list_in -- --ignored`.
    #[test]
    #[ignore = "needs a nested Hyprland: EWE_SYSTEM_NEST_SIG=<signature>"]
    fn window_list_in_a_nested_hyprland() {
        let Some(sig) = std::env::var("EWE_SYSTEM_NEST_SIG").ok().filter(|s| !s.is_empty()) else {
            eprintln!("skipped: no nested Hyprland");
            return;
        };
        assert_ne!(
            std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok().as_deref(),
            Some(sig.as_str()),
            "never the host's"
        );
        let i = Instance::signature(&sig);
        let seen = Arc::new(Mutex::new(Vec::<Model>::new()));
        let s = seen.clone();
        let _w = watch_at(i.clone(), move |m| s.lock().unwrap().push(m));
        wait_for(&seen, |m| m.available);
        let fresh = |i: &Instance| -> Vec<Client> {
            i.query("clients").unwrap().as_array().unwrap().iter().filter_map(client).collect()
        };
        let check = |step: &str| {
            std::thread::sleep(Duration::from_millis(400));
            let mut kept = seen.lock().unwrap().last().unwrap().clients.clone();
            for c in &mut kept {
                c.urgent = false;
            }
            // the same windows; the list keeps the order they appeared in,
            // Hyprland's is its stacking order
            kept.sort_by(|a, b| a.address.cmp(&b.address));
            let mut got = fresh(&i);
            got.sort_by(|a, b| a.address.cmp(&b.address));
            assert_eq!(kept, got, "after {step}");
            eprintln!("{step}: {} windows, the same", got.len());
        };
        let by_title = |t: &str| {
            let m = wait_for(&seen, |m| m.clients.iter().any(|c| c.title == t));
            m.clients.iter().find(|c| c.title == t).unwrap().address.clone()
        };
        i.dispatch("hl.dsp.exec_cmd(\"kitty --title ewe-t1 sleep 30\")").unwrap();
        let a1 = by_title("ewe-t1");
        check("open t1");
        i.dispatch("hl.dsp.exec_cmd(\"kitty --title ewe-t2 sleep 30\")").unwrap();
        let a2 = by_title("ewe-t2");
        check("open t2");
        i.dispatch(&format!("hl.dsp.focus({{ window = \"address:{a1}\" }})")).unwrap();
        check("focus t1");
        i.dispatch(&format!("hl.dsp.window.move({{ workspace = 5, window = \"address:{a2}\", follow = false }})"))
            .unwrap();
        check("move t2 to 5");
        i.dispatch("hl.dsp.window.float()").unwrap();
        check("float t1");
        i.dispatch(&format!("hl.dsp.focus({{ window = \"address:{a2}\" }})")).unwrap();
        check("focus t2 (workspace 5)");
        i.dispatch(&format!("hl.dsp.window.close({{ window = \"address:{a2}\" }})")).unwrap();
        check("close t2");
        i.dispatch(&format!("hl.dsp.window.close({{ window = \"address:{a1}\" }})")).unwrap();
        check("close t1");
        // a title the program sets later (windowtitlev2, applied without asking)
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("title.sh");
        std::fs::write(
            &script,
            "#!/bin/sh\nprintf '\\033]2;ewe-before\\007'; sleep 1; printf '\\033]2;ewe-after\\007'; sleep 30\n",
        )
        .unwrap();
        std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        i.dispatch(&format!("hl.dsp.exec_cmd(\"kitty {}\")", script.display())).unwrap();
        let a3 = by_title("ewe-after");
        check("a title set by the program");
        // a group: the tabs' hidden flags follow the focus
        i.dispatch("hl.dsp.group.toggle()").unwrap();
        check("group it");
        i.dispatch("hl.dsp.exec_cmd(\"kitty --title ewe-g2 sleep 30\")").unwrap();
        let g2 = by_title("ewe-g2");
        check("a second tab joins");
        i.dispatch(&format!("hl.dsp.focus({{ window = \"address:{a3}\" }})")).unwrap();
        check("focus the first tab");
        i.dispatch(&format!("hl.dsp.focus({{ window = \"address:{g2}\" }})")).unwrap();
        check("focus the second tab");
        i.dispatch(&format!("hl.dsp.window.close({{ window = \"address:{g2}\" }})")).unwrap();
        check("close a tab");
        i.dispatch(&format!("hl.dsp.window.close({{ window = \"address:{a3}\" }})")).unwrap();
        check("close the last");
    }

    #[test]
    fn events_come_typed() {
        let f = fake();
        let seen = Arc::new(Mutex::new(Vec::<Event>::new()));
        let s = seen.clone();
        let _w = events_at(Instance::at(f.dir.path()), move |e| s.lock().unwrap().push(e));
        std::thread::sleep(Duration::from_millis(100));
        f.events.send(Some("urgent>>abc\nsubmap>>resize\n".into())).unwrap();
        wait_for(&seen, |e| *e == Event::Submap { name: "resize".into() });
        assert_eq!(seen.lock().unwrap()[0], Event::Urgent { address: "0xabc".into() });
    }
}
