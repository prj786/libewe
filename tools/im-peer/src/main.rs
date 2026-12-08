//! im-peer: a stand-in input method (zwp_input_method_v2, what fcitx5 speaks
//! under Hyprland) for nest tests of text fields on layer surfaces — from the
//! RFC-016 Phase 0 IME spike (`ewe-shell/spikes/ime`, `imtest`). It waits
//! until a text field is active, logs what the field reports (the surrounding
//! text, the content type and, with `POPUP=1`, where the compositor puts a
//! candidate list: the caret rectangle), shows a preedit, holds it, then
//! commits text.
//!
//! ```text
//! im-peer <preedit> <commit> [hold_ms=2500] [wait_s=20]
//! ```
//!
//! Run it with the NESTED compositor's `WAYLAND_DISPLAY`, never the session's:
//! one input method per seat — it would take the live session's.
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use std::os::fd::AsFd;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{
    wl_buffer::WlBuffer, wl_compositor::WlCompositor, wl_registry, wl_seat::WlSeat, wl_shm, wl_shm::WlShm,
    wl_shm_pool::WlShmPool, wl_surface::WlSurface,
};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols_misc::zwp_input_method_v2::client::zwp_input_popup_surface_v2::{self, ZwpInputPopupSurfaceV2};
use wayland_protocols_misc::zwp_input_method_v2::client::{
    zwp_input_method_manager_v2::ZwpInputMethodManagerV2,
    zwp_input_method_v2::{self, ZwpInputMethodV2},
};

fn ms() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis()
}

#[derive(Default)]
struct S {
    serial: u32,
    pending_active: Option<bool>,
    active: bool,
    unavailable: bool,
    activations: u32,
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for S {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<WlSeat, ()> for S {
    fn event(_: &mut Self, _: &WlSeat, _: <WlSeat as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<WlCompositor, ()> for S {
    fn event(
        _: &mut Self,
        _: &WlCompositor,
        _: <WlCompositor as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<WlSurface, ()> for S {
    fn event(
        _: &mut Self,
        _: &WlSurface,
        e: <WlSurface as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        println!("{} im: candidate surface {e:?}", ms());
    }
}
impl Dispatch<WlShm, ()> for S {
    fn event(_: &mut Self, _: &WlShm, _: wl_shm::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<WlShmPool, ()> for S {
    fn event(
        _: &mut Self,
        _: &WlShmPool,
        _: <WlShmPool as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<WlBuffer, ()> for S {
    fn event(_: &mut Self, _: &WlBuffer, _: <WlBuffer as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
    }
}
impl Dispatch<ZwpInputPopupSurfaceV2, ()> for S {
    fn event(
        _: &mut Self,
        _: &ZwpInputPopupSurfaceV2,
        e: zwp_input_popup_surface_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwp_input_popup_surface_v2::Event::TextInputRectangle { x, y, width, height } = e {
            println!(
                "{} im: candidate popup: text cursor rectangle {x},{y} {width}x{height} (relative to the field's surface)",
                ms()
            );
        }
    }
}
impl Dispatch<ZwpInputMethodManagerV2, ()> for S {
    fn event(
        _: &mut Self,
        _: &ZwpInputMethodManagerV2,
        _: <ZwpInputMethodManagerV2 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<ZwpInputMethodV2, ()> for S {
    fn event(
        s: &mut Self,
        _: &ZwpInputMethodV2,
        e: zwp_input_method_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwp_input_method_v2::Event as E;
        match e {
            E::Activate => {
                s.pending_active = Some(true);
                println!("{} im: activate (a text field on the focused surface enabled text-input-v3)", ms());
            }
            E::Deactivate => {
                s.pending_active = Some(false);
                println!("{} im: deactivate", ms());
            }
            E::SurroundingText { text, cursor, anchor } => {
                println!("{} im: surrounding_text {text:?} cursor {cursor} anchor {anchor}", ms())
            }
            E::TextChangeCause { cause } => println!("{} im: text_change_cause {cause:?}", ms()),
            E::ContentType { hint, purpose } => println!("{} im: content_type hint {hint:?} purpose {purpose:?}", ms()),
            E::Done => {
                s.serial += 1;
                if let Some(a) = s.pending_active.take() {
                    s.active = a;
                    if a {
                        s.activations += 1;
                    }
                }
                println!("{} im: done (serial {}) active={}", ms(), s.serial, s.active);
            }
            E::Unavailable => {
                s.unavailable = true;
                println!("{} im: UNAVAILABLE (another input method holds the seat)", ms());
            }
            _ => {}
        }
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let preedit = a.get(1).cloned().unwrap_or_else(|| "ქა".into());
    let commit = a.get(2).cloned().unwrap_or_else(|| "ქართული".into());
    let hold: u64 = a.get(3).and_then(|v| v.parse().ok()).unwrap_or(2500);
    let wait: u64 = a.get(4).and_then(|v| v.parse().ok()).unwrap_or(20);
    let conn = Connection::connect_to_env().unwrap();
    let (globals, mut q) = registry_queue_init::<S>(&conn).unwrap();
    let qh = q.handle();
    let seat: WlSeat = globals.bind(&qh, 1..=8, ()).unwrap();
    let mgr: ZwpInputMethodManagerV2 = globals.bind(&qh, 1..=1, ()).expect("zwp_input_method_manager_v2");
    let im = mgr.get_input_method(&seat, &qh, ());
    let mut s = S::default();
    q.roundtrip(&mut s).unwrap();
    println!("{} im: bound, waiting up to {wait} s for a text field", ms());
    let t0 = Instant::now();
    while !s.active && !s.unavailable && t0.elapsed() < Duration::from_secs(wait) {
        q.blocking_dispatch(&mut s).unwrap();
    }
    if !s.active {
        println!("{} im: never activated", ms());
        return;
    }
    // a candidate list, like fcitx5's: an input popup surface the compositor
    // places at the field's cursor rectangle (a 160x48 orange box)
    let _popup = if std::env::var("POPUP").is_ok() {
        let comp: WlCompositor = globals.bind(&qh, 4..=6, ()).unwrap();
        let shm: WlShm = globals.bind(&qh, 1..=1, ()).unwrap();
        let (w, h) = (160i32, 48i32);
        let fd = rustix::fs::memfd_create("cand", rustix::fs::MemfdFlags::CLOEXEC).unwrap();
        let file = std::fs::File::from(fd);
        let px: Vec<u8> = (0..w * h).flat_map(|_| [0x00u8, 0x80, 0xff, 0xff]).collect();
        use std::io::Write;
        (&file).write_all(&px).unwrap();
        let pool = shm.create_pool(file.as_fd(), w * h * 4, &qh, ());
        let buf = pool.create_buffer(0, w, h, w * 4, wl_shm::Format::Argb8888, &qh, ());
        let surf = comp.create_surface(&qh, ());
        let popup = im.get_input_popup_surface(&surf, &qh, ());
        surf.attach(Some(&buf), 0, 0);
        surf.damage_buffer(0, 0, w, h);
        surf.commit();
        q.roundtrip(&mut s).unwrap();
        Some((surf, popup, buf, pool, file))
    } else {
        None
    };
    let len = preedit.len() as i32;
    im.set_preedit_string(preedit.clone(), len, len);
    im.commit(s.serial);
    q.flush().unwrap();
    println!("{} im: SENT preedit {preedit:?} (serial {})", ms(), s.serial);
    let until = Instant::now() + Duration::from_millis(hold);
    while Instant::now() < until {
        q.dispatch_pending(&mut s).unwrap();
        q.flush().unwrap();
        std::thread::sleep(Duration::from_millis(20));
        let _ = q.roundtrip(&mut s);
    }
    im.set_preedit_string(String::new(), 0, 0);
    im.commit_string(commit.clone());
    im.commit(s.serial);
    q.flush().unwrap();
    println!("{} im: SENT commit {commit:?} (serial {})", ms(), s.serial);
    let until = Instant::now() + Duration::from_millis(1500);
    while Instant::now() < until {
        let _ = q.roundtrip(&mut s);
        std::thread::sleep(Duration::from_millis(50));
    }
    println!("{} im: activations seen {}", ms(), s.activations);
}
