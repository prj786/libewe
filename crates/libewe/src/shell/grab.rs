//! `hyprland-focus-grab-v1`: a panel that closes when the person clicks
//! anywhere else.
//!
//! While a grab holds a set of surfaces, the pointer and touch work in them
//! as usual, the keyboard goes to them, and a press anywhere else — a window,
//! the desktop, another output — clears the grab: the compositor sends
//! `cleared` and the runtime sends the panel's `on_close`. Quickshell's
//! `HyprlandFocusGrab` is the same protocol.
//!
//! The grab lives on its own event queue and thread on the shell's Wayland
//! connection (iced_exwlshell's event loop owns the main queue), as libewe's
//! transfer worker does for an app's window. The surfaces it names are the
//! runtime's own, found from their raw handles.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use iced::window;
use sctk::reexports::calloop::EventLoop;
use sctk::reexports::calloop::channel::{self, Channel};
use sctk::reexports::calloop_wayland_source::WaylandSource;
use tokio::sync::mpsc;
use wayland_client::backend::ObjectId;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};

use smithay_client_toolkit as sctk;

#[allow(non_upper_case_globals, non_camel_case_types, unused_imports, missing_docs, dead_code, clippy::all)]
mod protocol {
    use wayland_client;
    use wayland_client::protocol::*;

    pub mod __interfaces {
        use wayland_client::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("protocols/hyprland-focus-grab-v1.xml");
    }
    use self::__interfaces::*;

    wayland_scanner::generate_client_code!("protocols/hyprland-focus-grab-v1.xml");
}

use protocol::hyprland_focus_grab_manager_v1::HyprlandFocusGrabManagerV1;
use protocol::hyprland_focus_grab_v1::{self, HyprlandFocusGrabV1};

/// What the runtime asks of the worker.
pub(crate) enum Command {
    /// Hold `surfaces` (raw `wl_surface` pointers of our own surfaces) for
    /// `window`'s panel; a grab it already had is replaced.
    Grab { window: window::Id, surfaces: Vec<usize> },
    /// Let it go (the panel closed).
    Release(window::Id),
}

struct Worker {
    tx: channel::Sender<Command>,
}

static WORKER: Mutex<Option<Worker>> = Mutex::new(None);
/// 0 = not known yet, 1 = the compositor has the focus grab, 2 = it has not.
static AVAILABLE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Whether the compositor offers `hyprland-focus-grab-v1` (`None` until the
/// worker has asked).
pub(crate) fn available() -> Option<bool> {
    match AVAILABLE.load(std::sync::atomic::Ordering::Acquire) {
        1 => Some(true),
        2 => Some(false),
        _ => None,
    }
}

fn set_available(yes: bool) {
    AVAILABLE.store(if yes { 1 } else { 2 }, std::sync::atomic::Ordering::Release);
}
static CLEARED: OnceLock<Mutex<Option<mpsc::UnboundedReceiver<window::Id>>>> = OnceLock::new();

/// Start the worker on `conn` (once), so whether the compositor has the
/// focus grab is known before the first panel opens.
pub(crate) fn start(conn: impl FnOnce() -> Option<Connection>) {
    let Ok(mut w) = WORKER.lock() else { return };
    spawn(&mut w, conn);
}

fn spawn(w: &mut Option<Worker>, conn: impl FnOnce() -> Option<Connection>) {
    if w.is_some() {
        return;
    }
    let Some(conn) = conn() else { return };
    let (tx, rx) = channel::channel();
    let (cleared_tx, cleared_rx) = mpsc::unbounded_channel();
    let _ = CLEARED.set(Mutex::new(Some(cleared_rx)));
    let spawned =
        std::thread::Builder::new().name("ewe-focus-grab".into()).spawn(move || run(conn, rx, cleared_tx)).is_ok();
    if spawned {
        *w = Some(Worker { tx });
    } else {
        set_available(false);
    }
}

/// Send a command, starting the worker on `conn` the first time.
pub(crate) fn send(conn: impl FnOnce() -> Option<Connection>, command: Command) {
    let Ok(mut w) = WORKER.lock() else { return };
    spawn(&mut w, conn);
    if let Some(w) = w.as_ref() {
        let _ = w.tx.send(command);
    }
}

/// The panels whose grab the compositor cleared (a click outside).
pub(crate) fn cleared() -> impl iced::futures::Stream<Item = window::Id> {
    iced::stream::channel(4, async |mut out: iced::futures::channel::mpsc::Sender<window::Id>| {
        use iced::futures::SinkExt;
        let rx = CLEARED.get_or_init(|| Mutex::new(None)).lock().ok().and_then(|mut r| r.take());
        let Some(mut rx) = rx else { return std::future::pending().await };
        while let Some(id) = rx.recv().await {
            if out.send(id).await.is_err() {
                break;
            }
        }
    })
}

/// Whether a grab worker was started (the subscription is only needed then).
pub(crate) fn started() -> bool {
    WORKER.lock().map(|w| w.is_some()).unwrap_or(false)
}

struct State {
    conn: Connection,
    qh: QueueHandle<State>,
    manager: HyprlandFocusGrabManagerV1,
    grabs: HashMap<window::Id, HyprlandFocusGrabV1>,
    cleared: mpsc::UnboundedSender<window::Id>,
}

impl State {
    fn command(&mut self, c: Command) {
        match c {
            Command::Grab { window, surfaces } => {
                if let Some(old) = self.grabs.remove(&window) {
                    old.destroy();
                }
                let grab = self.manager.create_grab(&self.qh, window);
                let mut surfaces = surfaces.into_iter().filter_map(|ptr| surface(&self.conn, ptr));
                // the panel alone first: the compositor gives the keyboard to
                // a surface of the grab when none of them has it, and picks
                // any — a bar (which takes no keys) got it and the panel lost
                // Esc. Then the rest (a click on them is not "outside").
                let Some(own) = surfaces.next() else {
                    grab.destroy();
                    return;
                };
                grab.add_surface(&own);
                grab.commit();
                let mut more = false;
                for s in surfaces {
                    grab.add_surface(&s);
                    more = true;
                }
                if more {
                    grab.commit();
                }
                self.grabs.insert(window, grab);
            }
            Command::Release(window) => {
                if let Some(g) = self.grabs.remove(&window) {
                    g.destroy();
                }
            }
        }
    }
}

/// Our own `wl_surface` behind a raw handle's pointer.
fn surface(conn: &Connection, ptr: usize) -> Option<WlSurface> {
    if ptr == 0 {
        return None;
    }
    // SAFETY: the pointer is a live `wl_proxy` for a `wl_surface` this process
    // created on `conn` (a surface of the shell, from its raw window handle,
    // read while the surface was open); the interface is checked by
    // `from_ptr`, and the proxy is only used for requests that name it.
    let id = unsafe { ObjectId::from_ptr(WlSurface::interface(), ptr as *mut _) }.ok()?;
    WlSurface::from_id(conn, id).ok()
}

fn run(conn: Connection, rx: Channel<Command>, cleared: mpsc::UnboundedSender<window::Id>) {
    let Ok((globals, queue)) = registry_queue_init::<State>(&conn) else {
        set_available(false);
        return;
    };
    let qh = queue.handle();
    let Ok(manager) = globals.bind::<HyprlandFocusGrabManagerV1, _, _>(&qh, 1..=1, ()) else {
        // not Hyprland (or too old): panels fall back to closing when they
        // lose the keyboard
        set_available(false);
        return;
    };
    set_available(true);
    let Ok(mut event_loop) = EventLoop::<State>::try_new() else { return };
    let handle = event_loop.handle();
    let mut state = State { conn: conn.clone(), qh, manager, grabs: HashMap::new(), cleared };
    if handle
        .insert_source(rx, |event, _, state: &mut State| match event {
            channel::Event::Msg(c) => state.command(c),
            channel::Event::Closed => {}
        })
        .is_err()
    {
        return;
    }
    if WaylandSource::new(conn, queue).insert(handle).is_err() {
        return;
    }
    while event_loop.dispatch(None, &mut state).is_ok() {}
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<HyprlandFocusGrabManagerV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &HyprlandFocusGrabManagerV1,
        _: <HyprlandFocusGrabManagerV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<HyprlandFocusGrabV1, window::Id> for State {
    fn event(
        state: &mut Self,
        grab: &HyprlandFocusGrabV1,
        event: hyprland_focus_grab_v1::Event,
        window: &window::Id,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            hyprland_focus_grab_v1::Event::Cleared => {
                if state.grabs.get(window).is_some_and(|g| g == grab) {
                    state.grabs.remove(window);
                }
                grab.destroy();
                let _ = state.cleared.send(*window);
            }
        }
    }
}
