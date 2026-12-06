//! `transfer-peer` — the other side of a drag, for testing `ewe::transfer`
//! in a headless compositor without touching anyone's desktop. Prints one
//! JSON object per line, exits 0 (house rule 5).
//!
//! ```text
//! transfer-peer sink   [--size W H] [--prefer copy|move] [--once]   # a window that takes drops
//! transfer-peer source [--size W H] [--actions copy,move,ask] PATH…  # a window that drags PATH… on press
//! transfer-peer pointer --extent W H move X Y | press | release | click X Y | drag X0 Y0 X1 Y1 [--steps N] [--hold MS]
//!                       [--button left|right]                       # which button press/release use
//!                       [--chord]   # drag: right down, left down, right up — a start_drag the compositor refuses
//!                       | flick X0 Y0 X1 Y1              # press; then the move and the release in one frame
//! transfer-peer keyboard                                             # a virtual keyboard, kept alive
//! ```
//!
//! `keyboard` gives a compositor without input devices (headless cage) a
//! keyboard, so the seat has keyboard focus and selections (the clipboard)
//! reach the focused client; it stays until killed.
//!
//! The sink and the source draw a plain 300×300 (default) window and keep
//! that size whatever the compositor configures, so under cage (one app
//! fullscreen) they sit on top of the app under test as a small square and
//! the virtual pointer can reach both. `--actions` is what the source
//! offers (default `copy,move`; `ask` alone is a source no destination here
//! can settle with, so the compositor settles on no action). `pointer` drives
//! `zwlr_virtual_pointer_v1` (wlroots, Hyprland): absolute moves in output
//! pixels, the left button, and a whole drag in steps.

use std::io::{Read, Write};
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use sctk::compositor::{CompositorHandler, CompositorState};
use sctk::data_device_manager::data_device::{DataDevice, DataDeviceHandler};
use sctk::data_device_manager::data_offer::{DataOfferHandler, DragOffer};
use sctk::data_device_manager::data_source::{DataSourceHandler, DragSource};
use sctk::data_device_manager::{DataDeviceManagerState, WritePipe};
use sctk::output::{OutputHandler, OutputState};
use sctk::reexports::calloop::EventLoop;
use sctk::reexports::calloop_wayland_source::WaylandSource;
use sctk::registry::{ProvidesRegistryState, RegistryState};
use sctk::seat::pointer::{PointerEvent, PointerEventKind, PointerHandler};
use sctk::seat::{Capability, SeatHandler, SeatState};
use sctk::shell::WaylandSurface;
use sctk::shell::xdg::XdgShell;
use sctk::shell::xdg::window::{Window, WindowConfigure, WindowDecorations, WindowHandler};
use sctk::shm::slot::SlotPool;
use sctk::shm::{Shm, ShmHandler};
use sctk::{
    delegate_compositor, delegate_data_device, delegate_output, delegate_pointer, delegate_registry, delegate_seat,
    delegate_shm, delegate_xdg_shell, delegate_xdg_window, registry_handlers,
};
use smithay_client_toolkit as sctk;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_data_device::WlDataDevice;
use wayland_client::protocol::wl_data_device_manager::DndAction;
use wayland_client::protocol::wl_data_source::WlDataSource;
use wayland_client::protocol::wl_output::{Transform, WlOutput};
use wayland_client::protocol::wl_pointer::{ButtonState, WlPointer};
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::protocol::wl_shm;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1;
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1;
use wayland_protocols_wlr::virtual_pointer::v1::client::zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1;
use wayland_protocols_wlr::virtual_pointer::v1::client::zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1;

const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;

fn say(v: serde_json::Value) {
    println!("{v}");
    let _ = std::io::stdout().flush();
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("sink") => peer(Mode::Sink, &args[1..]),
        Some("source") => peer(Mode::Source, &args[1..]),
        Some("pointer") => pointer(&args[1..]),
        Some("keyboard") => keyboard(),
        _ => say(serde_json::json!({"ok": true, "usage": "transfer-peer sink|source|pointer …"})),
    }
}

// ---------------------------------------------------------------------------
// The virtual pointer
// ---------------------------------------------------------------------------

struct Pointer;

impl Dispatch<WlRegistry, GlobalListContents> for Pointer {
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

impl Dispatch<ZwlrVirtualPointerManagerV1, ()> for Pointer {
    fn event(
        _: &mut Self,
        _: &ZwlrVirtualPointerManagerV1,
        _: <ZwlrVirtualPointerManagerV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwlrVirtualPointerV1, ()> for Pointer {
    fn event(
        _: &mut Self,
        _: &ZwlrVirtualPointerV1,
        _: <ZwlrVirtualPointerV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwpVirtualKeyboardManagerV1, ()> for Pointer {
    fn event(
        _: &mut Self,
        _: &ZwpVirtualKeyboardManagerV1,
        _: <ZwpVirtualKeyboardManagerV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwpVirtualKeyboardV1, ()> for Pointer {
    fn event(
        _: &mut Self,
        _: &ZwpVirtualKeyboardV1,
        _: <ZwpVirtualKeyboardV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlSeat, ()> for Pointer {
    fn event(_: &mut Self, _: &WlSeat, _: <WlSeat as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

/// The smallest keymap xkbcommon compiles: one key, no modifiers.
const KEYMAP: &str = "xkb_keymap {\n\
xkb_keycodes \"(unnamed)\" { minimum = 8; maximum = 255; <K1> = 38; };\n\
xkb_types \"(unnamed)\" { type \"ONE_LEVEL\" { modifiers = none; level_name[1] = \"Any\"; }; };\n\
xkb_compatibility \"(unnamed)\" { };\n\
xkb_symbols \"(unnamed)\" { key <K1> { [ a ] }; };\n\
};\n";

fn keyboard() {
    use std::os::fd::AsFd;
    let conn = Connection::connect_to_env().expect("WAYLAND_DISPLAY");
    let (globals, mut queue) = registry_queue_init::<Pointer>(&conn).expect("registry");
    let qh = queue.handle();
    let manager: ZwpVirtualKeyboardManagerV1 = match globals.bind(&qh, 1..=1, ()) {
        Ok(m) => m,
        Err(e) => return say(serde_json::json!({"ok": false, "error": format!("no virtual keyboard manager: {e}")})),
    };
    let seat: WlSeat = match globals.bind(&qh, 1..=7, ()) {
        Ok(s) => s,
        Err(e) => return say(serde_json::json!({"ok": false, "error": format!("no wl_seat: {e}")})),
    };
    let kb = manager.create_virtual_keyboard(&seat, &qh, ());
    let dir = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into());
    let path = format!("{dir}/transfer-peer-keymap-{}", std::process::id());
    std::fs::write(&path, KEYMAP).expect("keymap file");
    let file = std::fs::File::open(&path).expect("keymap file");
    kb.keymap(1, file.as_fd(), KEYMAP.len() as u32);
    let mut state = Pointer;
    let _ = queue.roundtrip(&mut state);
    say(serde_json::json!({"ok": true, "keyboard": true}));
    loop {
        if queue.blocking_dispatch(&mut state).is_err() {
            break;
        }
    }
}

fn pointer(args: &[String]) {
    let mut extent = (1280u32, 720u32);
    let mut steps = 20u32;
    let mut hold = 60u64;
    let mut button = BTN_LEFT;
    let mut chord = false;
    let mut rest: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--extent" => {
                extent = (args[i + 1].parse().unwrap_or(1280), args[i + 2].parse().unwrap_or(720));
                i += 3;
            }
            "--steps" => {
                steps = args[i + 1].parse().unwrap_or(20);
                i += 2;
            }
            "--chord" => {
                chord = true;
                i += 1;
            }
            "--button" => {
                button = if args[i + 1] == "right" { BTN_RIGHT } else { BTN_LEFT };
                i += 2;
            }
            "--hold" => {
                hold = args[i + 1].parse().unwrap_or(60);
                i += 2;
            }
            a => {
                rest.push(a.to_string());
                i += 1;
            }
        }
    }
    let conn = Connection::connect_to_env().expect("WAYLAND_DISPLAY");
    let (globals, mut queue) = registry_queue_init::<Pointer>(&conn).expect("registry");
    let qh = queue.handle();
    let manager: ZwlrVirtualPointerManagerV1 = match globals.bind(&qh, 1..=2, ()) {
        Ok(m) => m,
        Err(e) => {
            return say(serde_json::json!({"ok": false, "error": format!("no zwlr_virtual_pointer_manager_v1: {e}")}));
        }
    };
    let vp = manager.create_virtual_pointer(None, &qh, ());
    let mut state = Pointer;
    let start = Instant::now();
    let now = |start: Instant| start.elapsed().as_millis() as u32;
    let flush = |queue: &mut wayland_client::EventQueue<Pointer>, state: &mut Pointer| {
        let _ = queue.roundtrip(state);
    };
    let mv = |vp: &ZwlrVirtualPointerV1, x: f64, y: f64, start: Instant| {
        vp.motion_absolute(now(start), x.max(0.0) as u32, y.max(0.0) as u32, extent.0, extent.1);
        vp.frame();
    };
    let num = |s: &str| s.parse::<f64>().unwrap_or(0.0);
    match rest.first().map(String::as_str) {
        Some("move") if rest.len() >= 3 => {
            mv(&vp, num(&rest[1]), num(&rest[2]), start);
            flush(&mut queue, &mut state);
            say(serde_json::json!({"ok": true, "moved": [num(&rest[1]), num(&rest[2])]}));
        }
        Some("press") => {
            vp.button(now(start), button, ButtonState::Pressed);
            vp.frame();
            flush(&mut queue, &mut state);
            say(serde_json::json!({"ok": true, "pressed": true}));
        }
        Some("release") => {
            vp.button(now(start), button, ButtonState::Released);
            vp.frame();
            flush(&mut queue, &mut state);
            say(serde_json::json!({"ok": true, "released": true}));
        }
        Some("click") if rest.len() >= 3 => {
            let (x, y) = (num(&rest[1]), num(&rest[2]));
            mv(&vp, x, y, start);
            flush(&mut queue, &mut state);
            std::thread::sleep(Duration::from_millis(hold));
            vp.button(now(start), BTN_LEFT, ButtonState::Pressed);
            vp.frame();
            flush(&mut queue, &mut state);
            std::thread::sleep(Duration::from_millis(hold));
            vp.button(now(start), BTN_LEFT, ButtonState::Released);
            vp.frame();
            flush(&mut queue, &mut state);
            std::thread::sleep(Duration::from_millis(hold));
            say(serde_json::json!({"ok": true, "clicked": [x, y]}));
        }
        Some("flick") if rest.len() >= 5 => {
            // the press on its own (an app sees it where it happened), then
            // one move and the release in a single frame: the button is up
            // before the app under test can ask for a drag
            let (x0, y0, x1, y1) = (num(&rest[1]), num(&rest[2]), num(&rest[3]), num(&rest[4]));
            mv(&vp, x0, y0, start);
            flush(&mut queue, &mut state);
            std::thread::sleep(Duration::from_millis(hold));
            vp.button(now(start), BTN_LEFT, ButtonState::Pressed);
            vp.frame();
            flush(&mut queue, &mut state);
            std::thread::sleep(Duration::from_millis(40));
            vp.motion_absolute(now(start), x1.max(0.0) as u32, y1.max(0.0) as u32, extent.0, extent.1);
            vp.button(now(start), BTN_LEFT, ButtonState::Released);
            vp.frame();
            flush(&mut queue, &mut state);
            say(serde_json::json!({"ok": true, "flicked": [x0, y0, x1, y1]}));
        }
        Some("drag") if rest.len() >= 5 => {
            let (x0, y0, x1, y1) = (num(&rest[1]), num(&rest[2]), num(&rest[3]), num(&rest[4]));
            mv(&vp, x0, y0, start);
            flush(&mut queue, &mut state);
            std::thread::sleep(Duration::from_millis(hold));
            if chord {
                // the right button first: the implicit grab (and its serial)
                // is the right press's, so a start_drag with the left press's
                // serial is refused while the left button stays down
                vp.button(now(start), BTN_RIGHT, ButtonState::Pressed);
                vp.frame();
                flush(&mut queue, &mut state);
            }
            vp.button(now(start), BTN_LEFT, ButtonState::Pressed);
            vp.frame();
            flush(&mut queue, &mut state);
            if chord {
                vp.button(now(start), BTN_RIGHT, ButtonState::Released);
                vp.frame();
                flush(&mut queue, &mut state);
            }
            std::thread::sleep(Duration::from_millis(hold));
            for s in 1..=steps {
                let t = s as f64 / steps as f64;
                mv(&vp, x0 + (x1 - x0) * t, y0 + (y1 - y0) * t, start);
                flush(&mut queue, &mut state);
                std::thread::sleep(Duration::from_millis(hold / 2));
            }
            std::thread::sleep(Duration::from_millis(hold * 4));
            vp.button(now(start), BTN_LEFT, ButtonState::Released);
            vp.frame();
            flush(&mut queue, &mut state);
            say(serde_json::json!({"ok": true, "dragged": [x0, y0, x1, y1], "steps": steps}));
        }
        _ => say(serde_json::json!({
            "ok": false,
            "error": "pointer move X Y | press | release | click X Y | drag X0 Y0 X1 Y1 | flick X0 Y0 X1 Y1",
        })),
    }
    vp.destroy();
    flush(&mut queue, &mut state);
}

// ---------------------------------------------------------------------------
// The sink and the source: one small window
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Sink,
    Source,
}

struct Peer {
    mode: Mode,
    registry_state: RegistryState,
    seat_state: SeatState,
    output_state: OutputState,
    shm: Shm,
    ddm: DataDeviceManagerState,
    window: Window,
    pool: SlotPool,
    size: (u32, u32),
    prefer: DndAction,
    /// What the source offers.
    actions: DndAction,
    once: bool,
    paths: Vec<PathBuf>,
    pointer: Option<WlPointer>,
    device: Option<DataDevice>,
    press: Option<u32>,
    pressed_on: Option<WlSurface>,
    source: Option<DragSource>,
    icon: Option<(WlSurface, SlotPool)>,
    compositor: CompositorState,
    exit: bool,
    first_configure: bool,
}

fn peer(mode: Mode, args: &[String]) {
    let mut size = (300u32, 300u32);
    let mut prefer = DndAction::Move;
    let mut actions = DndAction::Copy | DndAction::Move;
    let mut once = false;
    let mut paths = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--size" => {
                size = (args[i + 1].parse().unwrap_or(300), args[i + 2].parse().unwrap_or(300));
                i += 3;
            }
            "--prefer" => {
                prefer = if args[i + 1] == "copy" { DndAction::Copy } else { DndAction::Move };
                i += 2;
            }
            "--actions" => {
                actions = args[i + 1]
                    .split(',')
                    .map(|a| match a.trim() {
                        "copy" => DndAction::Copy,
                        "move" => DndAction::Move,
                        "ask" => DndAction::Ask,
                        _ => DndAction::empty(),
                    })
                    .fold(DndAction::empty(), |acc, a| acc | a);
                i += 2;
            }
            "--once" => {
                once = true;
                i += 1;
            }
            p => {
                paths.push(PathBuf::from(p));
                i += 1;
            }
        }
    }
    let conn = Connection::connect_to_env().expect("WAYLAND_DISPLAY");
    let (globals, queue) = registry_queue_init::<Peer>(&conn).expect("registry");
    let qh = queue.handle();
    let compositor = CompositorState::bind(&globals, &qh).expect("wl_compositor");
    let xdg = XdgShell::bind(&globals, &qh).expect("xdg_wm_base");
    let shm = Shm::bind(&globals, &qh).expect("wl_shm");
    let ddm = DataDeviceManagerState::bind(&globals, &qh).expect("wl_data_device_manager");
    let surface = compositor.create_surface(&qh);
    let window = xdg.create_window(surface, WindowDecorations::RequestServer, &qh);
    window.set_title(if mode == Mode::Sink { "transfer-peer sink" } else { "transfer-peer source" });
    window.set_app_id("transfer-peer");
    window.set_min_size(Some((size.0, size.1)));
    window.set_max_size(Some((size.0, size.1)));
    window.commit();
    let pool = SlotPool::new((size.0 * size.1 * 4) as usize, &shm).expect("pool");
    let mut event_loop = EventLoop::<Peer>::try_new().expect("loop");
    let mut state = Peer {
        mode,
        registry_state: RegistryState::new(&globals),
        seat_state: SeatState::new(&globals, &qh),
        output_state: OutputState::new(&globals, &qh),
        shm,
        ddm,
        window,
        pool,
        size,
        prefer,
        actions,
        once,
        paths,
        pointer: None,
        device: None,
        press: None,
        pressed_on: None,
        source: None,
        icon: None,
        compositor,
        exit: false,
        first_configure: true,
    };
    WaylandSource::new(conn, queue).insert(event_loop.handle()).expect("source");
    while !state.exit {
        if event_loop.dispatch(None, &mut state).is_err() {
            break;
        }
    }
}

impl Peer {
    fn draw(&mut self, qh: &QueueHandle<Peer>) {
        let (w, h) = (self.size.0 as i32, self.size.1 as i32);
        let Ok((buffer, canvas)) = self.pool.create_buffer(w, h, w * 4, wl_shm::Format::Argb8888) else { return };
        // the sink is teal, the source is orange: tell them apart in a screenshot
        let (b, g, r) = if self.mode == Mode::Sink { (0x80u8, 0x60u8, 0x10u8) } else { (0x10u8, 0x70u8, 0xd0u8) };
        for px in canvas.as_chunks_mut::<4>().0 {
            px.copy_from_slice(&[b, g, r, 0xff]);
        }
        let surface = self.window.wl_surface();
        surface.damage_buffer(0, 0, w, h);
        surface.frame(qh, surface.clone());
        let _ = buffer.attach_to(surface);
        self.window.commit();
    }

    fn start_drag(&mut self, qh: &QueueHandle<Peer>) {
        let (Some(serial), Some(origin), Some(device)) = (self.press, self.pressed_on.clone(), self.device.as_ref())
        else {
            return;
        };
        let mimes = ["text/uri-list", "x-special/gnome-copied-files", "text/plain;charset=utf-8"];
        let source = self.ddm.create_drag_and_drop_source(qh, mimes, self.actions);
        // a 24×24 red square as the icon, hotspot at its middle
        let icon = self.compositor.create_surface(qh);
        let mut pool = SlotPool::new(24 * 24 * 4, &self.shm).expect("icon pool");
        if let Ok((buffer, canvas)) = pool.create_buffer(24, 24, 96, wl_shm::Format::Argb8888) {
            for px in canvas.as_chunks_mut::<4>().0 {
                px.copy_from_slice(&[0x20, 0x20, 0xe0, 0xff]);
            }
            let _ = buffer.attach_to(&icon);
            if icon.version() >= 5 {
                icon.offset(-12, -12);
            }
            icon.damage_buffer(0, 0, 24, 24);
            icon.commit();
        }
        source.start_drag(device, &origin, Some(&icon), serial);
        say(serde_json::json!({
            "event": "drag-started", "paths": self.paths, "serial": serial, "actions": format!("{:?}", self.actions),
        }));
        self.source = Some(source);
        self.icon = Some((icon, pool));
    }

    fn offer(&self) -> Option<DragOffer> {
        self.device.as_ref()?.data().drag_offer()
    }

    fn pick(mimes: &[String]) -> Option<String> {
        ["x-special/gnome-copied-files", "text/uri-list", "text/plain;charset=utf-8", "text/plain", "UTF8_STRING"]
            .iter()
            .find_map(|w| mimes.iter().find(|m| m == w).cloned())
    }
}

impl CompositorHandler for Peer {
    fn scale_factor_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: i32) {}
    fn transform_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: Transform) {}
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: u32) {}
    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: &WlOutput) {}
    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: &WlOutput) {}
}

impl OutputHandler for Peer {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}
}

impl WindowHandler for Peer {
    fn request_close(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Window) {
        self.exit = true;
    }

    fn configure(&mut self, _: &Connection, qh: &QueueHandle<Self>, _: &Window, configure: WindowConfigure, _: u32) {
        // keep our own size whatever is asked: a small square over the app under test
        let asked = (configure.new_size.0.map(NonZeroU32::get), configure.new_size.1.map(NonZeroU32::get));
        if self.first_configure {
            self.first_configure = false;
            say(serde_json::json!({"event": "configured", "asked": asked, "size": self.size}));
            self.draw(qh);
        }
    }
}

impl SeatHandler for Peer {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}
    fn new_capability(&mut self, _: &Connection, qh: &QueueHandle<Self>, seat: WlSeat, capability: Capability) {
        if capability == Capability::Pointer && self.pointer.is_none() {
            self.pointer = self.seat_state.get_pointer(qh, &seat).ok();
        }
        if self.device.is_none() {
            self.device = Some(self.ddm.get_data_device(qh, &seat));
        }
    }
    fn remove_capability(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat, capability: Capability) {
        if capability == Capability::Pointer {
            self.pointer = None;
        }
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}
}

impl PointerHandler for Peer {
    fn pointer_frame(&mut self, _: &Connection, qh: &QueueHandle<Self>, _: &WlPointer, events: &[PointerEvent]) {
        for e in events {
            match e.kind {
                PointerEventKind::Press { serial, button, .. } if button == BTN_LEFT => {
                    self.press = Some(serial);
                    self.pressed_on = Some(e.surface.clone());
                    say(serde_json::json!({"event": "press", "at": [e.position.0, e.position.1]}));
                    if self.mode == Mode::Source && self.source.is_none() {
                        self.start_drag(qh);
                    }
                }
                PointerEventKind::Release { .. } => self.press = None,
                _ => {}
            }
        }
    }
}

impl DataDeviceHandler for Peer {
    fn enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice, x: f64, y: f64, _: &WlSurface) {
        let Some(offer) = self.offer() else { return };
        let mimes = offer.with_mime_types(|m| m.to_vec());
        say(serde_json::json!({"event": "enter", "at": [x, y], "mimes": mimes}));
        if self.mode == Mode::Sink {
            match Peer::pick(&mimes) {
                Some(m) => {
                    offer.accept_mime_type(offer.serial, Some(m));
                    offer.set_actions(DndAction::Copy | DndAction::Move, self.prefer);
                }
                None => offer.accept_mime_type(offer.serial, None),
            }
        }
    }

    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {
        say(serde_json::json!({"event": "leave"}));
    }

    fn motion(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice, _: f64, _: f64) {}

    fn selection(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {}

    fn drop_performed(&mut self, conn: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {
        let Some(offer) = self.offer() else { return };
        let mimes = offer.with_mime_types(|m| m.to_vec());
        let Some(mime) = Peer::pick(&mimes) else {
            say(serde_json::json!({"event": "drop", "error": "no known mime", "mimes": mimes}));
            offer.destroy();
            return;
        };
        let action = if offer.selected_action.contains(DndAction::Move) {
            "move"
        } else if offer.selected_action.contains(DndAction::Copy) {
            "copy"
        } else {
            "none"
        };
        match offer.receive(mime.clone()) {
            Ok(mut pipe) => {
                // the source is another client: a blocking read after a flush is safe here
                let _ = conn.flush();
                let mut data = Vec::new();
                let _ = pipe.read_to_end(&mut data);
                offer.finish();
                offer.destroy();
                say(serde_json::json!({
                    "event": "drop", "at": [offer.x, offer.y], "mime": mime, "action": action,
                    "data": String::from_utf8_lossy(&data),
                }));
            }
            Err(e) => {
                offer.destroy();
                say(serde_json::json!({"event": "drop", "error": e.to_string()}));
            }
        }
        if self.once {
            self.exit = true;
        }
    }
}

impl DataOfferHandler for Peer {
    fn source_actions(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &mut DragOffer, _: DndAction) {}
    fn selected_action(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &mut DragOffer, _: DndAction) {}
}

impl DataSourceHandler for Peer {
    fn accept_mime(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource, mime: Option<String>) {
        say(serde_json::json!({"event": "target-accepts", "mime": mime}));
    }

    fn send_request(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlDataSource,
        mime: String,
        mut pipe: WritePipe,
    ) {
        let uris: Vec<String> = self.paths.iter().map(|p| format!("file://{}", p.display())).collect();
        let bytes = match mime.as_str() {
            "text/uri-list" => uris.iter().map(|u| format!("{u}\r\n")).collect::<String>(),
            "x-special/gnome-copied-files" => format!("copy\n{}", uris.join("\n")),
            _ => self.paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n"),
        };
        // the destination is another client reading concurrently
        let _ = pipe.write_all(bytes.as_bytes());
        say(serde_json::json!({"event": "sent", "mime": mime, "bytes": bytes.len()}));
    }

    fn cancelled(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {
        say(serde_json::json!({"event": "cancelled"}));
        self.source = None;
        if let Some((s, _)) = self.icon.take() {
            s.destroy();
        }
        if self.once {
            self.exit = true;
        }
    }

    fn dnd_dropped(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {
        say(serde_json::json!({"event": "dropped"}));
    }

    fn dnd_finished(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {
        say(serde_json::json!({"event": "finished"}));
        self.source = None;
        if let Some((s, _)) = self.icon.take() {
            s.destroy();
        }
        if self.once {
            self.exit = true;
        }
    }

    fn action(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource, action: DndAction) {
        say(serde_json::json!({"event": "action", "action": format!("{action:?}")}));
    }
}

impl ShmHandler for Peer {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for Peer {
    registry_handlers![OutputState, SeatState];
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }
}

delegate_compositor!(Peer);
delegate_output!(Peer);
delegate_shm!(Peer);
delegate_seat!(Peer);
delegate_pointer!(Peer);
delegate_xdg_shell!(Peer);
delegate_xdg_window!(Peer);
delegate_data_device!(Peer);
delegate_registry!(Peer);
