//! The transfer worker: one thread on the app's own `wl_display` with its
//! own event queue, seat bindings, `wl_data_device` and primary selection
//! device — the app's only ones. It serves drops in, drags out, the files
//! clipboard and iced's text clipboard (in smithay-clipboard's place, see
//! `transfer::serve_text_clipboard`), and never blocks on another client:
//! every pipe is read or written non-blocking from the loop, reads time out.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::os::fd::{AsRawFd, BorrowedFd};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

use iced::futures::channel::oneshot;
use iced::{Point, window};
use sctk::compositor::{CompositorHandler, CompositorState};
use sctk::data_device_manager::data_device::{DataDevice, DataDeviceData, DataDeviceHandler};
use sctk::data_device_manager::data_offer::{DataOfferHandler, DragOffer, SelectionOffer};
use sctk::data_device_manager::data_source::{CopyPasteSource, DataSourceHandler, DragSource};
use sctk::data_device_manager::{DataDeviceManagerState, ReadPipe, WritePipe};
use sctk::output::{OutputHandler, OutputState};
use sctk::primary_selection::PrimarySelectionManagerState;
use sctk::primary_selection::device::{PrimarySelectionDevice, PrimarySelectionDeviceHandler};
use sctk::primary_selection::selection::{PrimarySelectionSource, PrimarySelectionSourceHandler};
use sctk::reexports::calloop;
use sctk::reexports::calloop::channel::{self, Channel};
use sctk::reexports::calloop::timer::{TimeoutAction, Timer};
use sctk::reexports::calloop::{EventLoop, LoopHandle, PostAction, RegistrationToken};
use sctk::reexports::calloop_wayland_source::WaylandSource;
use sctk::reexports::client::backend::{Backend, ObjectId};
use sctk::reexports::client::globals::{GlobalList, registry_queue_init};
use sctk::reexports::client::protocol::wl_callback::{self, WlCallback};
use sctk::reexports::client::protocol::wl_data_device::WlDataDevice;
use sctk::reexports::client::protocol::wl_data_device_manager::DndAction;
use sctk::reexports::client::protocol::wl_data_source::WlDataSource;
use sctk::reexports::client::protocol::wl_keyboard::{self, WlKeyboard};
use sctk::reexports::client::protocol::wl_output::WlOutput;
use sctk::reexports::client::protocol::wl_pointer::WlPointer;
use sctk::reexports::client::protocol::wl_seat::WlSeat;
use sctk::reexports::client::protocol::wl_shm;
use sctk::reexports::client::protocol::wl_surface::WlSurface;
use sctk::reexports::client::{Connection, Dispatch, Proxy, QueueHandle};
use sctk::reexports::protocols::wp::primary_selection::zv1::client::zwp_primary_selection_device_v1::ZwpPrimarySelectionDeviceV1;
use sctk::reexports::protocols::wp::primary_selection::zv1::client::zwp_primary_selection_source_v1::ZwpPrimarySelectionSourceV1;
use sctk::registry::{ProvidesRegistryState, RegistryState};
use sctk::seat::pointer::{PointerData, PointerEvent, PointerEventKind, PointerHandler};
use sctk::seat::{Capability, SeatHandler, SeatState};
use sctk::shm::slot::{Buffer, SlotPool};
use sctk::shm::{Shm, ShmHandler};
use sctk::{
    delegate_compositor, delegate_data_device, delegate_output, delegate_pointer, delegate_primary_selection,
    delegate_registry, delegate_seat, delegate_shm, registry_handlers,
};
use smithay_client_toolkit as sctk;

use super::formats::{self, pick_mime};
use super::{
    Action, Actions, Attached, DragIcon, DragOutcome, DropEvent, Event, FilesClip, Handover, Payload, Response,
    SystemDrag, clear_hover, publish, scale_of, set_dropped, set_handover, set_hover,
};

/// How long a source gets to deliver a drop or a paste before we give up, and
/// how long a destination gets to take what we send.
const READ_TIMEOUT: Duration = Duration::from_secs(10);

/// The most a drop or a paste may carry: a list of paths, not the files.
/// A source that sends more is misbehaving; the read fails.
const MAX_READ: usize = 16 * 1024 * 1024;

/// How long a `start_drag` gets to take effect (the compositor takes the
/// pointer away from us the moment it does) before it counts as ignored.
const START_TIMEOUT: Duration = Duration::from_millis(500);

/// How long a source gets to deliver text for iced's clipboard. iced reads
/// the clipboard on the UI thread and waits (`transfer::TEXT_WAIT` is this
/// and a margin): a source that never writes freezes the window this long,
/// not forever (smithay-clipboard waited without end).
pub(crate) const TEXT_TIMEOUT: Duration = Duration::from_secs(2);

/// What the app asks the worker to do.
pub(crate) enum Command {
    Attach(Attached),
    Detach(window::Id),
    Respond(Response),
    StartDrag {
        /// The drag's number (see `transfer::handover`).
        seq: u64,
        window: Option<window::Id>,
        paths: Vec<PathBuf>,
        actions: Actions,
        icon: Option<DragIcon>,
        reply: Option<oneshot::Sender<DragOutcome>>,
    },
    CopyFiles {
        paths: Vec<PathBuf>,
        cut: bool,
        reply: oneshot::Sender<bool>,
    },
    PasteFiles {
        reply: oneshot::Sender<Option<FilesClip>>,
    },
    /// iced's clipboard: put text on the selection (`primary`: the primary
    /// selection).
    StoreText {
        primary: bool,
        text: String,
    },
    /// iced's clipboard: the selection's text, `None` when it holds none,
    /// the app has no keyboard focus, or the source did not deliver in
    /// [`TEXT_TIMEOUT`]. A std channel: the UI thread blocks on it.
    LoadText {
        primary: bool,
        reply: mpsc::Sender<Option<String>>,
    },
}

/// The handle the app side keeps.
#[derive(Clone)]
pub(crate) struct Worker {
    tx: channel::Sender<Command>,
}

impl Worker {
    pub(crate) fn send(&self, c: Command) {
        let _ = self.tx.send(c);
    }

    /// A worker that has gone (its thread ended): every command is dropped.
    #[cfg(test)]
    pub(crate) fn gone() -> Worker {
        let (tx, _) = channel::channel();
        Worker { tx }
    }
}

/// Start the worker on the display behind `display` (a `*mut wl_display`
/// that winit owns and keeps alive for the life of the process).
pub(crate) fn spawn(display: usize) -> Option<Worker> {
    if display == 0 {
        return None;
    }
    // SAFETY: the pointer is the live `wl_display` winit opened for the
    // app's windows (from the raw display handle); winit never closes it
    // while the app runs, and a foreign backend does not close it either.
    let backend = unsafe { Backend::from_foreign_display((display as *mut std::ffi::c_void).cast()) };
    let conn = Connection::from_backend(backend);
    let (tx, rx) = channel::channel();
    std::thread::Builder::new().name("ewe-transfer".into()).spawn(move || run(conn, rx)).ok()?;
    Some(Worker { tx })
}

fn run(conn: Connection, rx: Channel<Command>) {
    let Ok((globals, queue)) = registry_queue_init::<State>(&conn) else { return };
    let Ok(mut event_loop) = EventLoop::<State>::try_new() else { return };
    let handle = event_loop.handle();
    let Some(mut state) = State::new(&globals, &queue.handle(), conn.clone(), handle.clone()) else { return };
    if handle
        .insert_source(rx, |event, _, state| match event {
            channel::Event::Msg(c) => state.command(c),
            channel::Event::Closed => state.exit = true,
        })
        .is_err()
    {
        return;
    }
    if WaylandSource::new(conn, queue).insert(handle).is_err() {
        return;
    }
    while !state.exit {
        if event_loop.dispatch(None, &mut state).is_err() {
            break;
        }
    }
}

// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

#[derive(Default)]
struct Seat {
    keyboard: Option<WlKeyboard>,
    pointer: Option<WlPointer>,
    device: Option<DataDevice>,
    /// The primary selection's device, when the compositor has the protocol.
    primary_device: Option<PrimarySelectionDevice>,
    /// The latest input serial (a key, a modifier change, a press): what
    /// `set_selection` wants.
    serial: u32,
    kb_focus: bool,
    /// The serial of the pointer press still held, if any.
    press: Option<u32>,
    /// The surface under our pointer.
    focus: Option<WlSurface>,
}

impl Drop for Seat {
    fn drop(&mut self) {
        if let Some(k) = self.keyboard.take()
            && k.version() >= 3
        {
            k.release();
        }
        if let Some(p) = self.pointer.take()
            && p.version() >= 3
        {
            p.release();
        }
    }
}

/// A drag from outside (or from us) over one of our windows.
struct Hover {
    window: window::Id,
    seat: ObjectId,
    mime: Option<String>,
    position: (f64, f64),
    response: Response,
    applied: Option<Response>,
}

/// What to do with the bytes of a read, once it ends.
enum ReadKind {
    Drop {
        window: window::Id,
        position: Point,
        action: Action,
        offer: DragOffer,
    },
    Paste {
        reply: oneshot::Sender<Option<FilesClip>>,
        offer: SelectionOffer,
        kde_cut: bool,
    },
    /// The second read of a paste: KDE's cut flag for a uri-list.
    PasteKde {
        reply: oneshot::Sender<Option<FilesClip>>,
        paths: Vec<PathBuf>,
    },
    /// Text for iced's clipboard.
    Text {
        reply: mpsc::Sender<Option<String>>,
    },
}

/// Our drag out.
struct OutDrag {
    source: DragSource,
    paths: Vec<PathBuf>,
    icon: Option<IconSurface>,
    reply: Option<oneshot::Sender<DragOutcome>>,
    action: Option<Action>,
    /// The drag's number: what the worker reports under.
    seq: u64,
    /// The seat the drag started on.
    seat: ObjectId,
    /// The compositor took it: our pointer left the origin, or the source
    /// heard from a target. Until then the request may still be ignored (a
    /// serial the compositor no longer honours, a button already released).
    started: bool,
    /// The compositor has processed the `start_drag`: pointer events after
    /// this reflect its answer (events queued before it say nothing).
    synced: bool,
    /// The backstop: nothing at all heard back in [`START_TIMEOUT`].
    backstop: Option<RegistrationToken>,
}

struct IconSurface {
    surface: WlSurface,
    _buffer: Buffer,
    _pool: SlotPool,
}

/// Our clipboard selection.
struct Clip {
    source: CopyPasteSource,
    content: Content,
}

/// What our selection holds.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Content {
    /// Files (the files clipboard).
    Files { paths: Vec<PathBuf>, cut: bool },
    /// Text (iced's clipboard).
    Text(String),
}

impl Content {
    /// The types it is offered as.
    fn mimes(&self) -> Vec<String> {
        match self {
            Content::Files { cut, .. } => formats::offered_mimes(*cut),
            Content::Text(_) => formats::TEXT_ORDER.iter().map(|m| m.to_string()).collect(),
        }
    }

    /// The bytes for a type it was offered as.
    fn bytes(&self, mime: &str) -> Option<Vec<u8>> {
        match self {
            Content::Files { paths, cut } => formats::write_by_mime(mime, paths, *cut),
            Content::Text(t) => formats::TEXT_ORDER.contains(&mime).then(|| t.clone().into_bytes()),
        }
    }

    /// What a text field pasting it gets — what another app reading its
    /// text would (files: their paths, one per line).
    fn text(&self) -> Option<String> {
        self.bytes(formats::TEXT_UTF8).map(|b| formats::text_from_bytes(formats::TEXT_UTF8, &b))
    }
}

/// Our primary selection (iced's `Kind::Primary`).
struct PrimaryClip {
    source: PrimarySelectionSource,
    text: String,
}

struct State {
    registry_state: RegistryState,
    seat_state: SeatState,
    output_state: OutputState,
    compositor: CompositorState,
    shm: Shm,
    ddm: DataDeviceManagerState,
    /// `zwp_primary_selection_device_manager_v1`, when the compositor has it.
    psm: Option<PrimarySelectionManagerState>,
    qh: QueueHandle<State>,
    conn: Connection,
    handle: LoopHandle<'static, State>,
    seats: HashMap<ObjectId, Seat>,
    latest_seat: Option<ObjectId>,
    windows: Vec<Attached>,
    hover: Option<Hover>,
    out: Option<OutDrag>,
    clip: Option<Clip>,
    primary_clip: Option<PrimaryClip>,
    exit: bool,
}

fn dnd(a: Action) -> DndAction {
    match a {
        Action::Copy => DndAction::Copy,
        Action::Move => DndAction::Move,
    }
}

fn dnd_actions(a: Actions) -> DndAction {
    match a {
        Actions::Copy => DndAction::Copy,
        Actions::Move => DndAction::Move,
        Actions::CopyOrMove => DndAction::Copy | DndAction::Move,
    }
}

/// The action a drop is taken as: the one the compositor settled on, if it
/// is one a drop can be taken as. `None` when it settled on ask (which no
/// one here answers) or on nothing: `wl_data_offer.finish` would then be a
/// protocol error (`invalid_finish`) and the connection would be gone.
/// Below version 3 there are no actions at all; `preferred` is the
/// destination's own idea.
///
/// A compositor that never settles is Hyprland (0.57): it sends the offer
/// its one `action` before `enter` — sctk drops an action that arrives
/// before the offer is a drag — and answers no `set_actions`. Compositors
/// that negotiate (wlroots, mutter, KWin) send a drop only once an action
/// is settled, so `selected` is empty at a drop only where no one checks a
/// finish against it: the drop is taken as the negotiation would have it —
/// `preferred` when the source allows it, else what the source allows.
fn settled(selected: DndAction, source: DndAction, version: u32, preferred: Action) -> Option<Action> {
    let pick = |a: DndAction| {
        if a.contains(DndAction::Move) {
            Some(Action::Move)
        } else if a.contains(DndAction::Copy) {
            Some(Action::Copy)
        } else {
            None
        }
    };
    if version < 3 {
        Some(preferred)
    } else if !selected.is_empty() {
        pick(selected)
    } else if source.contains(dnd(preferred)) {
        Some(preferred)
    } else {
        pick(source)
    }
}

/// The action a target settled on for our drag, as the source hears it.
fn heard(action: DndAction, before: Option<Action>) -> Option<Action> {
    if action.contains(DndAction::Move) {
        Some(Action::Move)
    } else if action.contains(DndAction::Copy) {
        Some(Action::Copy)
    } else {
        before
    }
}

/// What a drag icon's `wl_shm` buffer and surface take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct IconGeometry {
    width: i32,
    height: i32,
    stride: i32,
    /// The whole buffer, in bytes.
    bytes: usize,
    /// Device pixels per logical pixel (`wl_surface.set_buffer_scale`).
    scale: i32,
    /// The hotspot in surface (logical) coordinates.
    hotspot: (i32, i32),
}

/// The most an icon may be: a chip, not a wallpaper (also keeps every product
/// below inside an `i32`, which is what the protocol carries).
const MAX_ICON_BYTES: u64 = 64 * 1024 * 1024;

/// The buffer geometry of `icon` for a window at `window_scale` (none: not
/// known), or `None` when the icon is empty, short of pixels or too large.
/// The icon's own scale wins when it says one (it was drawn at it); the
/// window's is used when it says none. A buffer whose size is not a multiple
/// of the scale cannot be shown at it (the protocol wants whole logical
/// pixels), so it shows at 1.
fn icon_geometry(icon: &DragIcon, window_scale: Option<f32>) -> Option<IconGeometry> {
    if icon.width == 0 || icon.height == 0 {
        return None;
    }
    let bytes = u64::from(icon.width).checked_mul(u64::from(icon.height))?.checked_mul(4)?;
    if bytes > MAX_ICON_BYTES || bytes > icon.rgba.len() as u64 {
        return None;
    }
    let (width, height) = (i32::try_from(icon.width).ok()?, i32::try_from(icon.height).ok()?);
    let stride = width.checked_mul(4)?;
    let own = i32::try_from(icon.scale).ok().filter(|s| *s >= 1);
    let scale = match own {
        Some(s) => s,
        None => window_scale
            .filter(|s| s.is_finite() && *s >= 1.0)
            .and_then(|s| i32::try_from(s.ceil() as i64).ok())
            .unwrap_or(1),
    };
    let scale = if width % scale == 0 && height % scale == 0 { scale } else { 1 };
    let hotspot = (icon.hotspot.0 / scale, icon.hotspot.1 / scale);
    Some(IconGeometry { width, height, stride, bytes: bytes as usize, scale, hotspot })
}

/// The user data of the `wl_display.sync` sent after a `start_drag`: the
/// drag's number (a late answer for an older drag says nothing about this one).
struct OutSync(u64);

/// What a pointer event on the seat of a drag out says while the compositor
/// has not confirmed the drag: `Some(true)` it took it (the pointer left us —
/// a drag takes the pointer away), `Some(false)` it did not (the button came
/// up on our surface, which a drag would have had; or any event came after
/// the compositor had processed the request), `None` nothing yet (an event
/// from before it had).
fn verdict(kind: &PointerEventKind, synced: bool) -> Option<bool> {
    match kind {
        PointerEventKind::Leave { .. } => Some(true),
        PointerEventKind::Release { .. } => Some(false),
        _ if synced => Some(false),
        _ => None,
    }
}

fn set_nonblocking(fd: &impl AsRawFd) -> bool {
    // SAFETY: the pipe owns the descriptor and outlives this borrow.
    let fd = unsafe { BorrowedFd::borrow_raw(fd.as_raw_fd()) };
    rustix::fs::fcntl_getfl(fd)
        .and_then(|flags| rustix::fs::fcntl_setfl(fd, flags | rustix::fs::OFlags::NONBLOCK))
        .is_ok()
}

// ---------------------------------------------------------------------------
// Pipes on the loop
// ---------------------------------------------------------------------------

/// A pipe on the loop with its deadline: whichever ends first takes `done`
/// and removes the other, so a stalled peer never keeps a source (and its
/// descriptor) on the loop.
struct OnLoop<D> {
    done: Option<D>,
    pipe: Option<RegistrationToken>,
    timer: Option<RegistrationToken>,
}

/// Put `pipe` on the loop with a deadline. `on_ready` runs on each readiness
/// and returns `Some(result)` when the transfer ended; the deadline ends it
/// with `expired`. `done` gets the result once, after which both sources are
/// gone (removing the pipe's source drops it: the descriptor closes). When
/// the pipe cannot go on the loop, `done` comes back unrun.
fn on_loop<S, P, R, D>(
    handle: &LoopHandle<'static, S>,
    pipe: P,
    timeout: Duration,
    expired: R,
    mut on_ready: impl FnMut(&mut std::fs::File) -> Option<R> + 'static,
    done: D,
) -> Result<(), D>
where
    S: 'static,
    P: calloop::EventSource<Event = (), Metadata = calloop::generic::NoIoDrop<std::fs::File>, Ret = PostAction>
        + AsRawFd
        + 'static,
    R: 'static,
    D: FnOnce(&mut S, R) + 'static,
{
    if !set_nonblocking(&pipe) {
        return Err(done);
    }
    let slot = Rc::new(RefCell::new(OnLoop { done: Some(done), pipe: None, timer: None }));
    let (s, h) = (slot.clone(), handle.clone());
    let token = handle.insert_source(pipe, move |_, file, state: &mut S| {
        // SAFETY: calloop hands the file back for the duration of the callback.
        let Some(result) = on_ready(unsafe { file.get_mut() }) else { return PostAction::Continue };
        let (done, timer) = {
            let mut p = s.borrow_mut();
            (p.done.take(), p.timer.take())
        };
        if let Some(t) = timer {
            h.remove(t);
        }
        if let Some(done) = done {
            done(state, result);
        }
        PostAction::Remove
    });
    let Ok(token) = token else {
        return slot.borrow_mut().done.take().map_or(Ok(()), Err);
    };
    let (s, h) = (slot.clone(), handle.clone());
    let mut expired = Some(expired);
    let timer = handle.insert_source(Timer::from_duration(timeout), move |_, _, state: &mut S| {
        let (done, pipe) = {
            let mut p = s.borrow_mut();
            (p.done.take(), p.pipe.take())
        };
        if let Some(p) = pipe {
            h.remove(p);
        }
        if let (Some(done), Some(r)) = (done, expired.take()) {
            done(state, r);
        }
        TimeoutAction::Drop
    });
    match timer {
        Ok(timer) => {
            let mut p = slot.borrow_mut();
            p.pipe = Some(token);
            p.timer = Some(timer);
            Ok(())
        }
        Err(_) => {
            handle.remove(token);
            slot.borrow_mut().done.take().map_or(Ok(()), Err)
        }
    }
}

/// Read `pipe` to its end on the loop: at most `cap` bytes, within
/// `timeout`. `done` gets the bytes, or `None` when the read failed, ran over
/// `cap` (a source that never stops is not sending a list of files) or took
/// too long. When the pipe cannot go on the loop, `done` comes back unrun.
fn read_on_loop<S: 'static, D: FnOnce(&mut S, Option<Vec<u8>>) + 'static>(
    handle: &LoopHandle<'static, S>,
    pipe: ReadPipe,
    cap: usize,
    timeout: Duration,
    done: D,
) -> Result<(), D> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    let read = move |file: &mut std::fs::File| loop {
        match file.read(&mut chunk) {
            Ok(0) => return Some(Some(std::mem::take(&mut buf))),
            Ok(n) if buf.len() + n > cap => return Some(None),
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) if e.kind() == ErrorKind::WouldBlock => return None,
            Err(_) => return Some(None),
        }
    };
    on_loop(handle, pipe, timeout, None, read, done)
}

/// Write `bytes` to `pipe` on the loop. A destination that stops reading gets
/// `timeout`; then the pipe is closed and the rest dropped. `done` hears
/// whether everything went. When the pipe cannot go on the loop, `done`
/// comes back unrun (and the pipe is closed).
fn write_on_loop<S: 'static, D: FnOnce(&mut S, bool) + 'static>(
    handle: &LoopHandle<'static, S>,
    pipe: WritePipe,
    bytes: Vec<u8>,
    timeout: Duration,
    done: D,
) -> Result<(), D> {
    let mut written = 0;
    let write = move |file: &mut std::fs::File| loop {
        if written >= bytes.len() {
            return Some(true);
        }
        match file.write(&bytes[written..]) {
            Ok(0) => return Some(false),
            Ok(n) => written += n,
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) if e.kind() == ErrorKind::WouldBlock => return None,
            Err(_) => return Some(false),
        }
    };
    on_loop(handle, pipe, timeout, false, write, done)
}

impl State {
    fn new(
        globals: &GlobalList,
        qh: &QueueHandle<State>,
        conn: Connection,
        handle: LoopHandle<'static, State>,
    ) -> Option<State> {
        let ddm = DataDeviceManagerState::bind(globals, qh).ok()?;
        let psm = PrimarySelectionManagerState::bind(globals, qh).ok();
        let compositor = CompositorState::bind(globals, qh).ok()?;
        let shm = Shm::bind(globals, qh).ok()?;
        let seat_state = SeatState::new(globals, qh);
        #[allow(clippy::mutable_key_type)] // an ObjectId's interior flag is not part of its hash
        let seats = seat_state.seats().map(|s| (s.id(), Seat::default())).collect();
        Some(State {
            registry_state: RegistryState::new(globals),
            output_state: OutputState::new(globals, qh),
            seat_state,
            compositor,
            shm,
            ddm,
            psm,
            qh: qh.clone(),
            conn,
            handle,
            seats,
            latest_seat: None,
            windows: Vec::new(),
            hover: None,
            out: None,
            clip: None,
            primary_clip: None,
            exit: false,
        })
    }

    fn command(&mut self, c: Command) {
        match c {
            Command::Attach(a) => {
                self.windows.retain(|w| w.window != a.window);
                self.windows.push(a);
            }
            Command::Detach(id) => self.windows.retain(|w| w.window != id),
            Command::Respond(r) => {
                if let Some(h) = &mut self.hover {
                    h.response = r;
                }
                self.apply_response();
            }
            Command::StartDrag { seq, window, paths, actions, icon, reply } => {
                self.start_drag(seq, window, paths, actions, icon, reply);
            }
            Command::CopyFiles { paths, cut, reply } => {
                let ok = self.copy_files(paths, cut);
                let _ = reply.send(ok);
            }
            Command::PasteFiles { reply } => self.paste_files(reply),
            Command::StoreText { primary, text } => {
                self.store_text(primary, text);
            }
            Command::LoadText { primary, reply } => self.load_text(primary, reply),
        }
    }

    /// The window a surface belongs to.
    fn window_of(&self, surface: &WlSurface) -> Option<window::Id> {
        let p = surface.id().as_ptr() as usize;
        self.windows.iter().find(|a| a.surface == p).map(|a| a.window)
    }

    fn device_of(&self, seat: &ObjectId) -> Option<&DataDevice> {
        self.seats.get(seat)?.device.as_ref()
    }

    /// A fresh snapshot of the drag offer on a seat.
    fn drag_offer(&self, seat: &ObjectId) -> Option<DragOffer> {
        self.device_of(seat)?.data().drag_offer()
    }

    // -- drops in ---------------------------------------------------------

    /// Tell the compositor the current answer, once per change.
    fn apply_response(&mut self) {
        let Some(h) = &self.hover else { return };
        if h.applied == Some(h.response) {
            return;
        }
        let (seat, mime, response) = (h.seat.clone(), h.mime.clone(), h.response);
        let Some(offer) = self.drag_offer(&seat) else { return };
        match mime {
            Some(m) if response.accept => {
                offer.accept_mime_type(offer.serial, Some(m));
                offer.set_actions(DndAction::Copy | DndAction::Move, dnd(response.preferred));
            }
            _ => {
                offer.accept_mime_type(offer.serial, None);
                offer.set_actions(DndAction::empty(), DndAction::empty());
            }
        }
        if let Some(h) = &mut self.hover {
            h.applied = Some(response);
        }
    }

    fn end_hover(&mut self, window: window::Id) {
        self.hover = None;
        clear_hover();
        publish(Event::Drop(DropEvent::Leave { window }));
    }

    // -- reading pipes ----------------------------------------------------

    /// Read `pipe` on the loop and finish `kind` with the bytes (with `None`
    /// at once when the read cannot even start).
    fn start_read(&mut self, pipe: ReadPipe, mime: String, kind: ReadKind) {
        // iced waits on the UI thread for text: a shorter leash
        let timeout = if matches!(kind, ReadKind::Text { .. }) { TEXT_TIMEOUT } else { READ_TIMEOUT };
        let done = move |state: &mut State, bytes| state.finish_read(mime, kind, bytes);
        if let Err(done) = read_on_loop(&self.handle, pipe, MAX_READ, timeout, done) {
            done(self, None);
        }
    }

    fn finish_read(&mut self, mime: String, kind: ReadKind, bytes: Option<Vec<u8>>) {
        match kind {
            ReadKind::Drop { window, position, action, offer } => match bytes {
                Some(b) => {
                    let parsed = formats::parse_by_mime(&mime, &b);
                    let payload = Payload { paths: parsed.paths, text: parsed.text };
                    offer.finish();
                    offer.destroy();
                    set_dropped(window, position, payload.clone(), action);
                    publish(Event::Drop(DropEvent::Drop { window, position, payload, action }));
                }
                None => {
                    offer.destroy();
                    clear_hover();
                    publish(Event::Drop(DropEvent::Leave { window }));
                }
            },
            ReadKind::Paste { reply, offer, kde_cut } => {
                let Some(b) = bytes else {
                    let _ = reply.send(None);
                    return;
                };
                let parsed = formats::parse_by_mime(&mime, &b);
                if parsed.paths.is_empty() {
                    let _ = reply.send(None);
                    return;
                }
                if kde_cut && mime == formats::URI_LIST {
                    // Dolphin: the cut flag travels separately (a flag that
                    // cannot be read leaves a copy, the safe answer)
                    let kind = ReadKind::PasteKde { reply, paths: parsed.paths };
                    let mime = formats::KDE_CUT_SELECTION.to_string();
                    match offer.receive(mime.clone()) {
                        Ok(pipe) => self.start_read(pipe, mime, kind),
                        Err(_) => self.finish_read(mime, kind, None),
                    }
                    return;
                }
                let _ = reply.send(Some(FilesClip { paths: parsed.paths, cut: parsed.cut }));
            }
            ReadKind::PasteKde { reply, paths } => {
                let cut = bytes.is_some_and(|b| formats::parse_kde_cut(&String::from_utf8_lossy(&b)));
                let _ = reply.send(Some(FilesClip { paths, cut }));
            }
            ReadKind::Text { reply } => {
                let _ = reply.send(bytes.map(|b| formats::text_from_bytes(&mime, &b)));
            }
        }
    }

    // -- drags out --------------------------------------------------------

    fn start_drag(
        &mut self,
        seq: u64,
        window: Option<window::Id>,
        paths: Vec<PathBuf>,
        actions: Actions,
        icon: Option<DragIcon>,
        reply: Option<oneshot::Sender<DragOutcome>>,
    ) {
        let fail = |reply: Option<oneshot::Sender<DragOutcome>>| {
            if let Some(r) = reply {
                let _ = r.send(DragOutcome::Unavailable);
            }
            set_handover(seq, Handover::Ended(DragOutcome::Unavailable));
            publish(Event::Drag(DragOutcome::Unavailable));
        };
        if self.out.is_some() {
            return fail(reply);
        }
        // the seat whose pointer is pressed on one of our surfaces
        let Some((seat_id, serial, origin)) = self.seats.iter().find_map(|(id, s)| {
            let serial = s.press?;
            let origin = s.focus.clone()?;
            s.device.as_ref()?;
            Some((id.clone(), serial, origin))
        }) else {
            return fail(reply);
        };
        let origin_window = window.or_else(|| self.window_of(&origin));
        let icon = icon.and_then(|i| self.make_icon(i, origin_window));
        let device = self.seats[&seat_id].device.as_ref().expect("checked above");
        let source =
            self.ddm.create_drag_and_drop_source(&self.qh, formats::offered_mimes(false), dnd_actions(actions));
        source.start_drag(device, &origin, icon.as_ref().map(|i| &i.surface), serial);
        // the compositor may refuse the request (the serial is stale: the
        // button went up first) — cage and mutter cancel the source then, a
        // compositor that says nothing leaves `out` taken for good. A sync
        // marks the point in its event stream after which our pointer's
        // events are its answer (see `verdict`), and a timer is the backstop
        // when nothing at all comes back
        self.conn.display().sync(&self.qh, OutSync(seq));
        let backstop = self
            .handle
            .insert_source(Timer::from_duration(START_TIMEOUT), |_, _, state: &mut State| {
                if state.out.as_ref().is_some_and(|o| !o.started) {
                    state.finish_out(DragOutcome::Unavailable);
                }
                TimeoutAction::Drop
            })
            .ok();
        self.out = Some(OutDrag {
            source,
            paths,
            icon,
            reply,
            action: None,
            seq,
            seat: seat_id,
            started: false,
            synced: false,
            backstop,
        });
    }

    /// A `wl_shm` surface with the icon, scaled for the window it starts from.
    fn make_icon(&mut self, icon: DragIcon, window: Option<window::Id>) -> Option<IconSurface> {
        let g = icon_geometry(&icon, window.map(scale_of))?;
        let mut pool = SlotPool::new(g.bytes, &self.shm).ok()?;
        let (buffer, canvas) = pool.create_buffer(g.width, g.height, g.stride, wl_shm::Format::Argb8888).ok()?;
        // straight RGBA in, premultiplied ARGB8888 (little-endian: B G R A) out
        for (dst, src) in canvas.as_chunks_mut::<4>().0.iter_mut().zip(icon.rgba.as_chunks::<4>().0) {
            let a = src[3] as u32;
            let pm = |c: u8| ((c as u32 * a + 127) / 255) as u8;
            dst[0] = pm(src[2]);
            dst[1] = pm(src[1]);
            dst[2] = pm(src[0]);
            dst[3] = a as u8;
        }
        let surface = self.compositor.create_surface(&self.qh);
        surface.set_buffer_scale(g.scale);
        let (hx, hy) = g.hotspot;
        if surface.version() >= 5 {
            buffer.attach_to(&surface).ok()?;
            surface.offset(-hx, -hy);
        } else {
            surface.attach(Some(buffer.wl_buffer()), -hx, -hy);
        }
        surface.damage_buffer(0, 0, g.width, g.height);
        surface.commit();
        Some(IconSurface { surface, _buffer: buffer, _pool: pool })
    }

    /// The compositor took our drag: it is no longer a request that may be
    /// ignored.
    fn out_started(&mut self) {
        let Some(o) = self.out.as_mut() else { return };
        if o.started {
            return;
        }
        o.started = true;
        let seq = o.seq;
        if let Some(t) = o.backstop.take() {
            self.handle.remove(t);
        }
        set_handover(seq, Handover::Started);
        publish(Event::DragStarted);
    }

    fn finish_out(&mut self, outcome: DragOutcome) {
        let Some(out) = self.out.take() else { return };
        if let Some(t) = out.backstop {
            self.handle.remove(t);
        }
        if let Some(icon) = out.icon {
            icon.surface.destroy();
        }
        drop(out.source);
        if let Some(r) = out.reply {
            let _ = r.send(outcome);
        }
        set_handover(out.seq, Handover::Ended(outcome));
        publish(Event::Drag(outcome));
    }

    // -- the clipboard ----------------------------------------------------

    fn copy_files(&mut self, paths: Vec<PathBuf>, cut: bool) -> bool {
        let Some(seat_id) = self.latest_seat.clone() else { return false };
        let Some(seat) = self.seats.get(&seat_id) else { return false };
        let Some(device) = seat.device.as_ref() else { return false };
        if seat.serial == 0 {
            return false;
        }
        let content = Content::Files { paths, cut };
        let source = self.ddm.create_copy_paste_source(&self.qh, content.mimes());
        source.set_selection(device, seat.serial);
        self.clip = Some(Clip { source, content });
        true
    }

    /// iced's clipboard: our text becomes the selection (or the primary
    /// selection), with the serial of the latest input on the latest seat.
    fn store_text(&mut self, primary: bool, text: String) -> bool {
        let Some(seat) = self.latest_seat.as_ref().and_then(|s| self.seats.get(s)) else { return false };
        if seat.serial == 0 {
            return false;
        }
        if primary {
            let (Some(psm), Some(device)) = (self.psm.as_ref(), seat.primary_device.as_ref()) else { return false };
            let source = psm.create_selection_source(&self.qh, formats::TEXT_ORDER.iter());
            source.set_selection(device, seat.serial);
            self.primary_clip = Some(PrimaryClip { source, text });
        } else {
            let Some(device) = seat.device.as_ref() else { return false };
            let content = Content::Text(text);
            let source = self.ddm.create_copy_paste_source(&self.qh, content.mimes());
            source.set_selection(device, seat.serial);
            self.clip = Some(Clip { source, content });
        }
        true
    }

    /// iced's clipboard: the text on the selection (or the primary one).
    fn load_text(&mut self, primary: bool, reply: mpsc::Sender<Option<String>>) {
        // ours: no trip through the compositor (whose offer for a selection
        // set a moment ago may not be here yet)
        let own = if primary {
            self.primary_clip.as_ref().map(|c| c.text.clone())
        } else {
            self.clip.as_ref().and_then(|c| c.content.text())
        };
        if own.is_some() {
            let _ = reply.send(own);
            return;
        }
        // the selection is offered to the client with keyboard focus: without
        // it the offer we hold is stale (smithay-clipboard's rule too)
        let focused = self
            .latest_seat
            .as_ref()
            .and_then(|s| self.seats.get(s))
            .filter(|s| s.kb_focus)
            .or_else(|| self.seats.values().find(|s| s.kb_focus));
        let pipe = focused.and_then(|seat| {
            if primary {
                let offer = seat.primary_device.as_ref()?.data().selection_offer()?;
                let mime = offer.with_mime_types(|m| formats::pick_text_mime(m).map(str::to_string))?;
                offer.receive(mime.clone()).ok().map(|p| (p, mime))
            } else {
                let offer = seat.device.as_ref()?.data().selection_offer()?;
                let mime = offer.with_mime_types(|m| formats::pick_text_mime(m).map(str::to_string))?;
                offer.receive(mime.clone()).ok().map(|p| (p, mime))
            }
        });
        match pipe {
            Some((pipe, mime)) => self.start_read(pipe, mime, ReadKind::Text { reply }),
            None => {
                let _ = reply.send(None);
            }
        }
    }

    fn paste_files(&mut self, reply: oneshot::Sender<Option<FilesClip>>) {
        let offer = self
            .latest_seat
            .as_ref()
            .or_else(|| self.seats.keys().next())
            .and_then(|s| self.device_of(s))
            .and_then(|d| d.data().selection_offer());
        let Some(offer) = offer else {
            let _ = reply.send(None);
            return;
        };
        let mimes = offer.with_mime_types(|m| m.to_vec());
        let Some(mime) = pick_mime(&mimes).map(str::to_string) else {
            let _ = reply.send(None);
            return;
        };
        let kde_cut = mimes.iter().any(|m| m == formats::KDE_CUT_SELECTION);
        match offer.receive(mime.clone()) {
            Ok(pipe) => self.start_read(pipe, mime, ReadKind::Paste { reply, offer, kde_cut }),
            Err(_) => {
                let _ = reply.send(None);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// sctk handlers
// ---------------------------------------------------------------------------

impl SeatHandler for State {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }

    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, seat: WlSeat) {
        self.seats.insert(seat.id(), Seat::default());
    }

    fn new_capability(&mut self, _: &Connection, qh: &QueueHandle<Self>, seat: WlSeat, capability: Capability) {
        let Some(s) = self.seats.get_mut(&seat.id()) else { return };
        match capability {
            Capability::Keyboard => {
                if s.keyboard.is_none() {
                    s.keyboard = Some(seat.get_keyboard(qh, seat.id()));
                }
            }
            Capability::Pointer => {
                if s.pointer.is_none() {
                    s.pointer = self.seat_state.get_pointer(qh, &seat).ok();
                }
            }
            _ => return,
        }
        // the app's one data device (and primary selection device) per seat
        if s.device.is_none() {
            s.device = Some(self.ddm.get_data_device(qh, &seat));
        }
        if s.primary_device.is_none()
            && let Some(psm) = self.psm.as_ref()
        {
            s.primary_device = Some(psm.get_selection_device(qh, &seat));
        }
    }

    fn remove_capability(&mut self, _: &Connection, _: &QueueHandle<Self>, seat: WlSeat, capability: Capability) {
        let Some(s) = self.seats.get_mut(&seat.id()) else { return };
        match capability {
            Capability::Keyboard => {
                if let Some(k) = s.keyboard.take()
                    && k.version() >= 3
                {
                    k.release();
                }
                s.kb_focus = false;
            }
            Capability::Pointer => {
                if let Some(p) = s.pointer.take()
                    && p.version() >= 3
                {
                    p.release();
                }
                s.press = None;
                s.focus = None;
            }
            _ => {}
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, seat: WlSeat) {
        self.seats.remove(&seat.id());
        if self.latest_seat.as_ref() == Some(&seat.id()) {
            self.latest_seat = None;
        }
    }
}

impl PointerHandler for State {
    fn pointer_frame(&mut self, _: &Connection, _: &QueueHandle<Self>, pointer: &WlPointer, events: &[PointerEvent]) {
        let Some(seat_id) = pointer.data::<PointerData>().map(|d| d.seat().id()) else { return };
        let Some(seat) = self.seats.get_mut(&seat_id) else { return };
        let mut touched = false;
        // our drag out on this seat, still a request the compositor may ignore
        let pending_out = self.out.as_ref().filter(|o| !o.started && o.seat == seat_id).map(|o| o.synced);
        let mut out_verdict = None;
        for e in events {
            if let Some(synced) = pending_out
                && out_verdict.is_none()
            {
                out_verdict = verdict(&e.kind, synced);
            }
            match e.kind {
                PointerEventKind::Enter { .. } => seat.focus = Some(e.surface.clone()),
                PointerEventKind::Leave { .. } => {
                    seat.focus = None;
                    seat.press = None;
                }
                PointerEventKind::Press { serial, .. } => {
                    seat.press = Some(serial);
                    seat.serial = serial;
                    seat.focus = Some(e.surface.clone());
                    touched = true;
                }
                PointerEventKind::Release { serial, .. } => {
                    seat.press = None;
                    seat.serial = serial;
                    touched = true;
                }
                _ => {}
            }
        }
        if touched {
            self.latest_seat = Some(seat_id);
        }
        match out_verdict {
            Some(true) => self.out_started(),
            Some(false) => self.finish_out(DragOutcome::Unavailable),
            None => {}
        }
    }
}

impl Dispatch<WlKeyboard, ObjectId, State> for State {
    fn event(
        state: &mut State,
        _: &WlKeyboard,
        event: wl_keyboard::Event,
        seat_id: &ObjectId,
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        let Some(seat) = state.seats.get_mut(seat_id) else { return };
        match event {
            wl_keyboard::Event::Key { serial, .. } | wl_keyboard::Event::Modifiers { serial, .. } => {
                seat.serial = serial;
                state.latest_seat = Some(seat_id.clone());
            }
            wl_keyboard::Event::Enter { serial, .. } => {
                seat.serial = serial;
                seat.kb_focus = true;
                state.latest_seat = Some(seat_id.clone());
            }
            wl_keyboard::Event::Leave { .. } => seat.kb_focus = false,
            _ => {}
        }
    }
}

impl DataDeviceHandler for State {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        device: &WlDataDevice,
        x: f64,
        y: f64,
        surface: &WlSurface,
    ) {
        let Some(seat) = device.data::<DataDeviceData>().map(|d| d.seat().id()) else { return };
        let Some(window) = self.window_of(surface) else {
            // a surface that is not one of our windows (not attached yet, or
            // not ours to serve): refuse, so nothing is dropped there
            if let Some(offer) = self.drag_offer(&seat) {
                offer.accept_mime_type(offer.serial, None);
                offer.set_actions(DndAction::empty(), DndAction::empty());
            }
            return;
        };
        let mimes = self.drag_offer(&seat).map(|o| o.with_mime_types(|m| m.to_vec())).unwrap_or_default();
        let mime = pick_mime(&mimes).map(str::to_string);
        let position = Point::new(x as f32, y as f32);
        self.hover = Some(Hover {
            window,
            seat,
            mime,
            position: (x, y),
            response: Response::accept(Action::Copy),
            applied: None,
        });
        self.apply_response();
        set_hover(SystemDrag { window, position, mimes: mimes.clone() });
        publish(Event::Drop(DropEvent::Enter { window, position, mimes }));
    }

    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {
        if let Some(h) = self.hover.take() {
            clear_hover();
            publish(Event::Drop(DropEvent::Leave { window: h.window }));
        }
    }

    fn motion(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice, x: f64, y: f64) {
        let Some(h) = &mut self.hover else { return };
        h.position = (x, y);
        let position = Point::new(x as f32, y as f32);
        let (window, seat) = (h.window, h.seat.clone());
        let mimes = self.drag_offer(&seat).map(|o| o.with_mime_types(|m| m.to_vec())).unwrap_or_default();
        set_hover(SystemDrag { window, position, mimes });
        publish(Event::Drop(DropEvent::Motion { window, position }));
    }

    fn selection(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {}

    fn drop_performed(&mut self, _: &Connection, _: &QueueHandle<Self>, device: &WlDataDevice) {
        let Some(h) = self.hover.take() else {
            // a drop we never saw enter: a dropped offer is ours to destroy
            // (sctk keeps it past the leave)
            let seat = device.data::<DataDeviceData>().map(|d| d.seat().id());
            if let Some(offer) = seat.and_then(|s| self.drag_offer(&s)) {
                offer.destroy();
            }
            return;
        };
        let window = h.window;
        let position = Point::new(h.position.0 as f32, h.position.1 as f32);
        let Some(offer) = self.drag_offer(&h.seat) else { return self.end_hover(window) };
        let Some(mime) = h.mime.filter(|_| h.response.accept) else {
            offer.destroy();
            return self.end_hover(window);
        };
        // only an action the compositor settled on can be finished (or, where
        // it settles none, one the source allows — see `settled`); with none
        // the drop is refused (the source hears `cancelled` from the compositor)
        let version = offer.inner().version();
        let Some(action) = settled(offer.selected_action, offer.source_actions, version, h.response.preferred) else {
            offer.destroy();
            return self.end_hover(window);
        };
        match offer.receive(mime.clone()) {
            // a read that cannot start ends like a failed one: the offer is
            // destroyed and the drag leaves
            Ok(pipe) => self.start_read(pipe, mime, ReadKind::Drop { window, position, action, offer }),
            Err(_) => {
                offer.destroy();
                self.end_hover(window);
            }
        }
    }
}

impl DataOfferHandler for State {
    fn source_actions(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &mut DragOffer, _: DndAction) {}
    fn selected_action(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &mut DragOffer, _: DndAction) {}
}

impl Dispatch<WlCallback, OutSync, State> for State {
    fn event(
        state: &mut State,
        _: &WlCallback,
        event: wl_callback::Event,
        sync: &OutSync,
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        // the compositor has processed the start_drag: from here its pointer
        // events are its answer
        if let wl_callback::Event::Done { .. } = event
            && let Some(o) = state.out.as_mut().filter(|o| o.seq == sync.0)
        {
            o.synced = true;
        }
    }
}

impl DataSourceHandler for State {
    fn accept_mime(&mut self, _: &Connection, _: &QueueHandle<Self>, source: &WlDataSource, _: Option<String>) {
        // a target heard of us: the drag is under way
        if self.out.as_ref().is_some_and(|o| o.source.inner() == source) {
            self.out_started();
        }
    }

    fn send_request(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        source: &WlDataSource,
        mime: String,
        pipe: WritePipe,
    ) {
        let content = if let Some(o) = self.out.as_ref().filter(|o| o.source.inner() == source) {
            formats::write_by_mime(&mime, &o.paths, false)
        } else if let Some(c) = self.clip.as_ref().filter(|c| c.source.inner() == source) {
            c.content.bytes(&mime)
        } else {
            None
        };
        if let Some(bytes) = content {
            // a destination that stops reading gets the read timeout, then
            // the pipe is closed and the rest dropped
            let _ = write_on_loop(&self.handle, pipe, bytes, READ_TIMEOUT, |_: &mut State, _| {});
        }
    }

    fn cancelled(&mut self, _: &Connection, _: &QueueHandle<Self>, source: &WlDataSource) {
        if let Some(o) = self.out.as_ref().filter(|o| o.source.inner() == source) {
            // cancelled before it ever started: the compositor refused the
            // request (cage and mutter cancel a start_drag whose serial they
            // no longer honour) — it could not start
            let outcome = if o.started { DragOutcome::Cancelled } else { DragOutcome::Unavailable };
            self.finish_out(outcome);
        } else if self.clip.as_ref().is_some_and(|c| c.source.inner() == source) {
            self.clip = None;
        }
    }

    fn dnd_dropped(&mut self, _: &Connection, _: &QueueHandle<Self>, source: &WlDataSource) {
        if self.out.as_ref().is_some_and(|o| o.source.inner() == source) {
            self.out_started();
        }
    }

    fn dnd_finished(&mut self, _: &Connection, _: &QueueHandle<Self>, source: &WlDataSource) {
        if self.out.as_ref().is_some_and(|o| o.source.inner() == source) {
            let action = self.out.as_ref().and_then(|o| o.action).unwrap_or(Action::Move);
            self.finish_out(DragOutcome::Finished(action));
        }
    }

    fn action(&mut self, _: &Connection, _: &QueueHandle<Self>, source: &WlDataSource, action: DndAction) {
        if self.out.as_ref().is_some_and(|o| o.source.inner() == source) {
            self.out_started();
            if let Some(o) = self.out.as_mut() {
                o.action = heard(action, o.action);
            }
        }
    }
}

impl PrimarySelectionDeviceHandler for State {
    fn selection(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &ZwpPrimarySelectionDeviceV1) {}
}

impl PrimarySelectionSourceHandler for State {
    fn send_request(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        source: &ZwpPrimarySelectionSourceV1,
        mime: String,
        pipe: WritePipe,
    ) {
        let text = self.primary_clip.as_ref().filter(|c| c.source.inner() == source).map(|c| c.text.clone());
        if let Some(text) = text.filter(|_| formats::TEXT_ORDER.contains(&mime.as_str())) {
            let _ = write_on_loop(&self.handle, pipe, text.into_bytes(), READ_TIMEOUT, |_: &mut State, _| {});
        }
    }

    fn cancelled(&mut self, _: &Connection, _: &QueueHandle<Self>, source: &ZwpPrimarySelectionSourceV1) {
        if self.primary_clip.as_ref().is_some_and(|c| c.source.inner() == source) {
            self.primary_clip = None;
        }
    }
}

impl CompositorHandler for State {
    fn scale_factor_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: i32) {}
    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: sctk::reexports::client::protocol::wl_output::Transform,
    ) {
    }
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: u32) {}
    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: &WlOutput) {}
    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: &WlOutput) {}
}

impl OutputHandler for State {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}
}

impl ShmHandler for State {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for State {
    registry_handlers![SeatState, OutputState];

    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }
}

delegate_registry!(State);
delegate_seat!(State);
delegate_pointer!(State);
delegate_output!(State);
delegate_compositor!(State);
delegate_shm!(State);
delegate_data_device!(State);
delegate_primary_selection!(State);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_settled_action_prefers_move_then_copy_and_refuses_the_rest() {
        let both = DndAction::Move | DndAction::Copy;
        assert_eq!(settled(both, both, 3, Action::Copy), Some(Action::Move));
        assert_eq!(settled(DndAction::Copy, both, 3, Action::Move), Some(Action::Copy));
        // ask settled on: finishing would be a protocol error — refuse
        assert_eq!(settled(DndAction::Ask, both, 3, Action::Copy), None);
        // nothing settled (Hyprland never does): as the negotiation would
        // have it — the destination's preference when the source allows it…
        assert_eq!(settled(DndAction::empty(), both, 3, Action::Copy), Some(Action::Copy));
        assert_eq!(settled(DndAction::empty(), both, 3, Action::Move), Some(Action::Move));
        // …else what the source allows; a source that allows neither: refuse
        assert_eq!(settled(DndAction::empty(), DndAction::Copy, 3, Action::Move), Some(Action::Copy));
        assert_eq!(settled(DndAction::empty(), DndAction::Ask, 3, Action::Copy), None);
        assert_eq!(settled(DndAction::empty(), DndAction::empty(), 3, Action::Copy), None);
        // before version 3 there are no actions: the destination's own idea
        assert_eq!(settled(DndAction::empty(), DndAction::empty(), 2, Action::Copy), Some(Action::Copy));
        assert_eq!(heard(DndAction::Copy, None), Some(Action::Copy));
        assert_eq!(heard(DndAction::empty(), Some(Action::Move)), Some(Action::Move));
        assert_eq!(heard(DndAction::Ask, None), None);
        assert_eq!(dnd_actions(Actions::CopyOrMove), DndAction::Copy | DndAction::Move);
        assert_eq!(dnd(Action::Move), DndAction::Move);
    }

    #[test]
    fn our_selection_is_offered_and_read_back_as_what_it_holds() {
        let text = Content::Text("a\r\nb".into());
        assert_eq!(text.mimes(), [formats::TEXT_UTF8, formats::UTF8_STRING, formats::TEXT_PLAIN]);
        assert_eq!(text.bytes(formats::UTF8_STRING).as_deref(), Some(&b"a\r\nb"[..]), "sent as it was copied");
        assert_eq!(text.bytes(formats::URI_LIST), None, "only as what it was offered as");
        assert_eq!(text.text().as_deref(), Some("a\nb"), "pasted back as another app would read it");
        let files = Content::Files { paths: vec![PathBuf::from("/a b"), PathBuf::from("/c")], cut: true };
        assert!(files.mimes().iter().any(|m| m == formats::KDE_CUT_SELECTION));
        assert_eq!(files.bytes(formats::KDE_CUT_SELECTION).as_deref(), Some(&b"1"[..]));
        assert_eq!(files.text().as_deref(), Some("/a b\n/c"), "a text field gets the paths");
    }

    fn icon(width: u32, height: u32, scale: u32, pixels: usize) -> DragIcon {
        DragIcon { width, height, rgba: vec![0; pixels * 4], hotspot: (8, 6), scale }
    }

    #[test]
    fn the_icon_geometry_is_checked_and_whole_at_its_scale() {
        let g = icon_geometry(&icon(40, 20, 2, 800), None).expect("a 2x icon");
        assert_eq!((g.width, g.height, g.stride, g.bytes, g.scale), (40, 20, 160, 3200, 2));
        assert_eq!(g.hotspot, (4, 3), "the hotspot is in logical pixels");
        // the icon says no scale: the window's, rounded up
        assert_eq!(icon_geometry(&icon(40, 20, 0, 800), Some(1.5)).map(|g| g.scale), Some(2));
        assert_eq!(icon_geometry(&icon(40, 20, 0, 800), None).map(|g| g.scale), Some(1));
        // a size that is not a multiple of the scale shows at 1
        assert_eq!(icon_geometry(&icon(41, 20, 2, 820), None).map(|g| (g.scale, g.hotspot)), Some((1, (8, 6))));
        // empty, short of pixels, or absurd: none (and no overflow on the way)
        assert_eq!(icon_geometry(&icon(0, 20, 1, 0), None), None);
        assert_eq!(icon_geometry(&icon(40, 20, 1, 799), None), None);
        assert_eq!(icon_geometry(&icon(u32::MAX, u32::MAX, 1, 16), None), None);
        assert_eq!(icon_geometry(&icon(65536, 65536, 1, 16), None), None, "4 GiB: over the cap, not a wrap");
    }

    #[test]
    fn the_pointer_says_whether_a_drag_out_was_taken() {
        let leave = PointerEventKind::Leave { serial: 1 };
        let release = PointerEventKind::Release { time: 0, button: 0x110, serial: 2 };
        let motion = PointerEventKind::Motion { time: 0 };
        // the compositor took the pointer: a drag (whenever it is seen)
        assert_eq!(verdict(&leave, false), Some(true));
        assert_eq!(verdict(&leave, true), Some(true));
        // the button came up on our surface: no drag had it
        assert_eq!(verdict(&release, false), Some(false));
        // motion from before the compositor processed the request says
        // nothing; after it, the pointer is still ours: ignored
        assert_eq!(verdict(&motion, false), None);
        assert_eq!(verdict(&motion, true), Some(false));
        assert_eq!(verdict(&PointerEventKind::Enter { serial: 3 }, true), Some(false));
    }

    /// The pipe helpers on a real loop, no compositor.
    struct Loop {
        reads: Vec<Option<Vec<u8>>>,
        writes: Vec<bool>,
    }

    fn run_until(lp: &mut calloop::EventLoop<'static, Loop>, l: &mut Loop, until: impl Fn(&Loop) -> bool) {
        let end = std::time::Instant::now() + Duration::from_secs(5);
        while !until(l) && std::time::Instant::now() < end {
            lp.dispatch(Some(Duration::from_millis(10)), l).expect("dispatch");
        }
        assert!(until(l), "the loop got there");
    }

    #[test]
    fn a_read_ends_with_its_bytes_and_never_runs_over_its_cap_or_its_time() {
        let mut lp = calloop::EventLoop::<Loop>::try_new().expect("a loop");
        let h = lp.handle();
        let mut l = Loop { reads: Vec::new(), writes: Vec::new() };
        let push = |l: &mut Loop, b| l.reads.push(b);
        // a list of files, then the end
        let (r, mut w) = std::io::pipe().expect("a pipe");
        w.write_all(b"file:///a\r\n").expect("write");
        drop(w);
        assert!(read_on_loop(&h, ReadPipe::from(std::os::fd::OwnedFd::from(r)), 64, READ_TIMEOUT, push).is_ok());
        run_until(&mut lp, &mut l, |l| l.reads.len() == 1);
        assert_eq!(l.reads[0].as_deref(), Some(&b"file:///a\r\n"[..]));
        // a source that sends more than the cap (and has not stopped): failed
        let (r, mut w) = std::io::pipe().expect("a pipe");
        w.write_all(&[b'x'; 4096]).expect("write");
        assert!(read_on_loop(&h, ReadPipe::from(std::os::fd::OwnedFd::from(r)), 1024, READ_TIMEOUT, push).is_ok());
        run_until(&mut lp, &mut l, |l| l.reads.len() == 2);
        assert_eq!(l.reads[1], None);
        // a source that never sends: timed out
        let (r, _w) = std::io::pipe().expect("a pipe");
        let t = Duration::from_millis(50);
        assert!(read_on_loop(&h, ReadPipe::from(std::os::fd::OwnedFd::from(r)), 1024, t, push).is_ok());
        run_until(&mut lp, &mut l, |l| l.reads.len() == 3);
        assert_eq!(l.reads[2], None);
        // nothing is called twice once both sources are gone
        lp.dispatch(Some(Duration::from_millis(100)), &mut l).expect("dispatch");
        assert_eq!(l.reads.len(), 3);
    }

    #[test]
    fn a_write_a_destination_stops_reading_is_closed_after_its_time() {
        let mut lp = calloop::EventLoop::<Loop>::try_new().expect("a loop");
        let h = lp.handle();
        let mut l = Loop { reads: Vec::new(), writes: Vec::new() };
        let push = |l: &mut Loop, all| l.writes.push(all);
        // a destination that reads: everything goes, then the end
        let (mut r, w) = std::io::pipe().expect("a pipe");
        let pipe = WritePipe::from(std::os::fd::OwnedFd::from(w));
        assert!(write_on_loop(&h, pipe, b"copy\nfile:///a".to_vec(), READ_TIMEOUT, push).is_ok());
        run_until(&mut lp, &mut l, |l| l.writes.len() == 1);
        assert!(l.writes[0]);
        let mut got = Vec::new();
        r.read_to_end(&mut got).expect("read to the end");
        assert_eq!(got, b"copy\nfile:///a");
        // one that never reads: more than a pipe holds, and then the time is up
        let (r, w) = std::io::pipe().expect("a pipe");
        let pipe = WritePipe::from(std::os::fd::OwnedFd::from(w));
        let t = Duration::from_millis(50);
        assert!(write_on_loop(&h, pipe, vec![b'x'; 4 << 20], t, push).is_ok());
        run_until(&mut lp, &mut l, |l| l.writes.len() == 2);
        assert!(!l.writes[1], "not everything went");
        // the write end is closed: the destination drains what fit and sees
        // the end (a pipe still open would block, so read without blocking)
        assert!(set_nonblocking(&r));
        let mut r = r;
        let mut buf = vec![0u8; 1 << 16];
        let mut total = 0;
        loop {
            match r.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => total += n,
                Err(e) => panic!("the write end is still open: {e}"),
            }
        }
        assert!(total > 0 && total < 4 << 20, "{total} bytes fit before the time ran out");
    }
}
