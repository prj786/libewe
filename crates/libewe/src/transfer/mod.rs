//! Files between apps on Wayland: drops in, drags out, and the files
//! clipboard (copy, cut, paste). What a file manager needs that iced 0.14
//! does not have — winit 0.30's Wayland backend has no data device at all,
//! so `window::Event::FileDropped` never fires there and nothing can start a
//! drag.
//!
//! ```ignore
//! use ewe::transfer::{self, Action, Actions, DropEvent, Response};
//! // drops from other apps (and from our own windows), per window:
//! fn subscription(&self) -> Subscription<Msg> { transfer::drops().map(Msg::Drop) }
//! Msg::Drop(DropEvent::Enter { .. }) | Msg::Drop(DropEvent::Motion { .. }) =>
//!     transfer::respond(Response::accept(if self.ctrl { Action::Copy } else { Action::Move })),
//! Msg::Drop(DropEvent::Drop { position, payload, action, .. }) => self.take(payload.paths, action),
//! // a drag out of a selection (the chip is the icon):
//! transfer::start_drag(core.window?, paths, Actions::CopyOrMove, Some(icon)).map(Msg::Dragged)
//! // the files clipboard:
//! transfer::copy_files(paths, cut).map(Msg::Copied)
//! transfer::paste_files().map(Msg::Pasted)   // Option<FilesClip { paths, cut }>
//! ```
//!
//! Most apps never call this module directly: [`crate::widget::drag_area`]
//! lights its [`crate::widget::drop_target`]s under a system drag and reports
//! the drop with the target's key (`on_drop_files`), hands a [`crate::widget::drag_source`]
//! that carries files over to a system drag when it leaves the window, and
//! [`crate::widget::file_drop_events`] uses this on Wayland. An app that
//! runs its own runtime instead of [`crate::app::run`] calls
//! [`serve_text_clipboard`] in `main` and [`attach`] / [`detach`] for each
//! window, which the runtime otherwise does.
//!
//! **How it works.** One *transfer worker* thread per process, started when
//! iced connects its clipboard to the first window (or the first time
//! something here is used). It joins the app's own Wayland connection (the
//! `wl_display` winit opened) with its own event queue, its own seat
//! bindings (a pointer and a keyboard, for the input serials the protocol
//! wants) and the app's **only** `wl_data_device`: it also serves iced's
//! text clipboard ([`serve_text_clipboard`]) in smithay-clipboard's place.
//! One device per client is what Hyprland needs — it offers a drag, and the
//! selection, to the first data device of a client only
//! (`dataDeviceForClient` in its `DataDevice.cpp`), so with
//! smithay-clipboard's device made first no drag ever reached the app. The
//! compositor delivers drag-and-drop enters, motions and drops for every
//! window of the app to that device; the worker reads the offer (`text/uri-list` or GNOME's list;
//! plain text when that is all there is) on its own loop with a timeout,
//! finishes and destroys it, and publishes the result. Positions are
//! surface-local logical pixels, which are iced's coordinates (no scale
//! division). A drag out needs the serial of the pointer press that is still
//! held — the worker's own pointer saw it — and shows its icon as a `wl_shm`
//! surface with `set_buffer_scale` from the window's scale, so it is the same
//! size on a 2× display.
//!
//! **The clipboard transport.** Files are copied with the seat's selection
//! (`wl_data_device.set_selection`) from the transfer worker, not through
//! `wlr-data-control`: the selection is what every compositor has and what
//! every other app reads, it needs no privileged protocol, and the serial it
//! wants (a recent keyboard or pointer event on our window) is always at hand
//! when the person presses Ctrl+C. The price is the one every Wayland app
//! pays: the selection lives as long as the app does (ewe's clipboard manager
//! keeps it after that, as it does for text).
//!
//! **Text.** iced's clipboard (text fields' Ctrl+C / Ctrl+V,
//! `iced::clipboard::{read, write}` and their primary-selection twins) goes
//! through window_clipboard and `clipboard_wayland`, which libewe patches
//! (`third_party/clipboard_wayland`): [`serve_text_clipboard`] — the
//! runtime calls it before iced starts — hands it to the worker, which owns
//! the selection with `text/plain;charset=utf-8`, `UTF8_STRING` and
//! `text/plain` and reads another app's within [`TEXT_WAIT`] (iced waits on
//! the UI thread). Every app on libewe patches crates.io with that copy, as
//! the workspace's `Cargo.toml` does; without the patch it does not build.
//!
//! **Out of scope:** dragging anything but files and text (an image, a
//! colour); X11, where winit's own `FileDropped` keeps working for drops and
//! nothing starts a drag; touch-started drags.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use iced::futures::SinkExt;
use iced::futures::channel::oneshot;
use iced::{Point, Subscription, Task, window};
use tokio::sync::broadcast;

pub mod formats;
pub(crate) mod icon;
mod wayland;

pub use formats::{GNOME_COPIED_FILES, KDE_CUT_SELECTION, TEXT_PLAIN, TEXT_UTF8, URI_LIST, UTF8_STRING};

// ---------------------------------------------------------------------------
// Types
// ---------------------------------------------------------------------------

/// What arrived: files when the source sent any, text when that is all there
/// was.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Payload {
    /// Local files, in the source's order.
    pub paths: Vec<PathBuf>,
    /// Text, when the source offered no files: what it offered as text, or
    /// the links (the non-`file:` URIs) of a `text/uri-list` without files —
    /// a link dragged out of a browser — one per line.
    pub text: Option<String>,
}

impl Payload {
    /// Nothing usable arrived.
    pub fn is_empty(&self) -> bool {
        self.paths.is_empty() && self.text.as_deref().is_none_or(str::is_empty)
    }
}

/// What a drop does with the files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// The destination copies them; the source keeps them.
    Copy,
    /// The destination moves them (it does the work; the source only learns).
    Move,
}

/// What a drag source allows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Actions {
    Copy,
    Move,
    /// Both; the destination's preference (Ctrl held = copy) decides.
    CopyOrMove,
}

impl Actions {
    /// Whether `a` is one of them.
    pub fn allows(self, a: Action) -> bool {
        matches!((self, a), (Actions::CopyOrMove, _) | (Actions::Copy, Action::Copy) | (Actions::Move, Action::Move))
    }
}

/// The destination's answer while a drag hovers: take it here, and how.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Response {
    /// Whether a drop at the current position would be taken (the pointer
    /// says "no drop" otherwise).
    pub accept: bool,
    /// The action asked for; the compositor picks it when the source allows
    /// it, else the one the source allows.
    pub preferred: Action,
}

impl Response {
    /// Take the drop, preferring `action`.
    pub fn accept(action: Action) -> Response {
        Response { accept: true, preferred: action }
    }
    /// Refuse the drop here.
    pub fn reject() -> Response {
        Response { accept: false, preferred: Action::Copy }
    }
}

/// A drag from another app (or one of ours) over one of our windows.
#[derive(Debug, Clone, PartialEq)]
pub enum DropEvent {
    /// It entered the window at `position` offering these MIME types.
    Enter { window: window::Id, position: Point, mimes: Vec<String> },
    /// It moved.
    Motion { window: window::Id, position: Point },
    /// It left the window (or was cancelled).
    Leave { window: window::Id },
    /// It was dropped and the data was read: what arrived, and the action the
    /// compositor settled on.
    Drop { window: window::Id, position: Point, payload: Payload, action: Action },
}

impl DropEvent {
    /// The window the event is about.
    pub fn window(&self) -> window::Id {
        match self {
            DropEvent::Enter { window, .. }
            | DropEvent::Motion { window, .. }
            | DropEvent::Leave { window }
            | DropEvent::Drop { window, .. } => *window,
        }
    }
}

/// How a drag out of the app ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragOutcome {
    /// Dropped somewhere that took it, with this action. After a `Move` the
    /// destination has moved the files; refresh.
    Finished(Action),
    /// Released over nothing, or refused.
    Cancelled,
    /// It could not start: no Wayland, no pointer button held on our window,
    /// or the worker is gone.
    Unavailable,
}

/// Everything the transfer worker reports.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// A drag over one of our windows.
    Drop(DropEvent),
    /// A drag out of the app is under way: the compositor took it (until
    /// then a [`start_drag`] is a request it may still ignore).
    DragStarted,
    /// A drag out of the app ended.
    Drag(DragOutcome),
}

/// Where the drag out asked for last ([`start_drag`], [`begin_drag`]) stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handover {
    /// Asked for; the compositor has not answered yet.
    Pending,
    /// The compositor took it: the pointer is the drag's now.
    Started,
    /// Over — [`DragOutcome::Unavailable`] when it never started.
    Ended(DragOutcome),
}

/// The picture under the pointer during a drag out: straight (not
/// premultiplied) RGBA, `scale` device pixels per logical pixel, and the
/// pixel of it that sits under the pointer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DragIcon {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// Where the pointer is inside the picture, in device pixels.
    pub hotspot: (i32, i32),
    /// Device pixels per logical pixel (1 or 2).
    pub scale: u32,
}

impl DragIcon {
    /// The icon's size in logical pixels.
    pub fn logical_size(&self) -> (u32, u32) {
        (self.width / self.scale.max(1), self.height / self.scale.max(1))
    }
}

/// Files on the clipboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilesClip {
    pub paths: Vec<PathBuf>,
    /// They were cut: paste moves them.
    pub cut: bool,
}

/// A system drag as a widget sees it (see [`hovering`]).
#[derive(Debug, Clone, PartialEq)]
pub struct SystemDrag {
    pub window: window::Id,
    /// Surface-local, logical: iced's coordinates.
    pub position: Point,
    pub mimes: Vec<String>,
}

impl SystemDrag {
    /// Whether the source offers files (not only text).
    pub fn carries_files(&self) -> bool {
        self.mimes.iter().any(|m| formats::carries_files(m))
    }
}

// ---------------------------------------------------------------------------
// Shared state: windows, the worker, what hovers
// ---------------------------------------------------------------------------

/// A window the runtime attached: its Wayland display and surface, as raw
/// pointers (`usize`, so they can sit in a static).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Attached {
    pub(crate) window: window::Id,
    pub(crate) display: usize,
    pub(crate) surface: usize,
}

pub(crate) static WINDOWS: Mutex<Vec<Attached>> = Mutex::new(Vec::new());

/// Each window's scale factor as the runtime last reported it. Kept apart
/// from [`WINDOWS`]: the scale may be reported before the window is
/// attached, and attaching must never forget a scale already known.
static SCALES: Mutex<Vec<(window::Id, f32)>> = Mutex::new(Vec::new());

/// Something asked for transfers: the worker may start.
static IN_USE: AtomicBool = AtomicBool::new(false);

static WORKER: Mutex<Option<wayland::Worker>> = Mutex::new(None);

static EVENTS: LazyLock<broadcast::Sender<Event>> = LazyLock::new(|| broadcast::channel(64).0);

/// The drag hovering one of our windows, and its drop once it happened, for
/// widgets to read on the next redraw.
#[derive(Debug, Clone)]
struct Hover {
    drag: SystemDrag,
    dropped: Option<(Payload, Action)>,
}

static HOVER: Mutex<Option<Hover>> = Mutex::new(None);

/// The last drag out asked for — its number — and where it stands as the
/// worker reports on it (see [`handover`]).
static HANDOVER: Mutex<(u64, Option<Handover>)> = Mutex::new((0, None));

/// Something will use transfers (a subscription, a drag area that takes
/// system drops, a source that carries files): the worker starts with the
/// first window, so its pointer and data device exist before a drag can
/// reach the window.
pub(crate) fn mark_in_use() {
    IN_USE.store(true, Ordering::Relaxed);
}

/// Whether anything asked for transfers in this process (the runtime then
/// listens to [`events`] so widgets get a redraw per event).
pub(crate) fn in_use() -> bool {
    IN_USE.load(Ordering::Relaxed)
}

/// Start the worker if it is wanted, not running, and a Wayland window is
/// attached. Returns its command sender.
fn worker() -> Option<wayland::Worker> {
    if !in_use() {
        return None;
    }
    let mut w = WORKER.lock().ok()?;
    if w.is_none() {
        let display = WINDOWS.lock().ok()?.first().map(|a| a.display)?;
        start(&mut w, display);
    }
    w.clone()
}

/// The worker, started on `display` if it is not running: the text
/// clipboard needs it whether or not anything asked for transfers.
fn worker_on(display: usize) -> Option<wayland::Worker> {
    let mut w = WORKER.lock().ok()?;
    if w.is_none() {
        start(&mut w, display);
    }
    w.clone()
}

/// Start the worker into `slot` and tell it the windows known so far.
fn start(slot: &mut Option<wayland::Worker>, display: usize) {
    *slot = wayland::spawn(display);
    if let Some(worker) = slot.as_ref()
        && let Ok(windows) = WINDOWS.lock()
    {
        for a in windows.iter() {
            worker.send(wayland::Command::Attach(*a));
        }
    }
}

/// Make a window known to the transfer worker: its raw Wayland handles go to
/// the registry (and to the worker when it runs), so drags over it reach
/// [`drops`] / [`events`] and a drag out of it can start. The worker serves
/// only the surfaces it knows and refuses a drag over any other.
///
/// [`crate::app::run`] attaches every window it opens (and [`detach`]es it
/// when it closes): apps on it never call this. **An app with a runtime of
/// its own** (one that runs `iced::daemon` itself, say for a window libewe's
/// runtime cannot open yet) calls it once each window has opened, [`detach`]
/// when the window closes, and [`serve_text_clipboard`] first thing in
/// `main` — so the worker's data device is the app's only one and Hyprland
/// hands it the drags. Attaching a window again replaces its entry; a window
/// that is not a Wayland surface (X11) is not attached.
///
/// ```no_run
/// use ewe::iced::{Task, window};
///
/// enum Msg {
///     Opened(window::Id),
///     Closed(window::Id),
/// }
///
/// fn update(msg: Msg) -> Task<Msg> {
///     match msg {
///         Msg::Opened(id) => ewe::transfer::attach(id).discard(),
///         Msg::Closed(id) => {
///             ewe::transfer::detach(id);
///             Task::none()
///         }
///     }
/// }
/// ```
pub fn attach(id: window::Id) -> Task<()> {
    window::run(id, move |w| {
        use raw_window_handle::{RawDisplayHandle, RawWindowHandle};
        let display = match w.display_handle().map(|h| h.as_raw()) {
            Ok(RawDisplayHandle::Wayland(h)) => h.display.as_ptr() as usize,
            _ => return,
        };
        let surface = match w.window_handle().map(|h| h.as_raw()) {
            Ok(RawWindowHandle::Wayland(h)) => h.surface.as_ptr() as usize,
            _ => return,
        };
        let a = Attached { window: id, display, surface };
        if let Ok(mut ws) = WINDOWS.lock() {
            ws.retain(|w| w.window != id);
            ws.push(a);
        }
        if let Some(w) = worker() {
            w.send(wayland::Command::Attach(a));
        }
    })
}

/// A window closed: forget its surface (and its scale). The other half of
/// [`attach`], for an app with a runtime of its own; [`crate::app::run`]
/// calls it for its windows.
pub fn detach(id: window::Id) {
    if let Ok(mut ws) = WINDOWS.lock() {
        ws.retain(|w| w.window != id);
    }
    if let Ok(mut ss) = SCALES.lock() {
        ss.retain(|(w, _)| *w != id);
    }
    if let Ok(w) = WORKER.lock()
        && let Some(w) = w.as_ref()
    {
        w.send(wayland::Command::Detach(id));
    }
}

/// The runtime reports a window's scale factor (`window::Event::Rescaled`,
/// and `window::scale_factor` once the window opened). Kept whether or not
/// the window is attached yet.
pub(crate) fn set_scale(id: window::Id, scale: f32) {
    if !(scale.is_finite() && scale > 0.0) {
        return;
    }
    if let Ok(mut ss) = SCALES.lock() {
        match ss.iter_mut().find(|(w, _)| *w == id) {
            Some(s) => s.1 = scale,
            None => ss.push((id, scale)),
        }
    }
}

/// The scale factor of a window (device pixels per logical pixel), 1 when
/// unknown — what a [`DragIcon`] for it should be drawn at.
pub fn scale_of(id: window::Id) -> f32 {
    SCALES.lock().ok().and_then(|ss| ss.iter().find(|(w, _)| *w == id).map(|(_, s)| *s)).unwrap_or(1.0)
}

/// The scale a drag icon should be drawn at when the window is not known:
/// the given window's, else the largest among the app's windows (a 2× icon
/// on a 1× display is merely sharp; the reverse is blurry).
pub(crate) fn likely_scale(window: Option<window::Id>) -> f32 {
    if let Some(id) = window {
        return scale_of(id);
    }
    SCALES
        .lock()
        .ok()
        .and_then(|ss| ss.iter().map(|(_, s)| *s).fold(None, |m: Option<f32>, s| Some(m.map_or(s, |m| m.max(s)))))
        .unwrap_or(1.0)
}

/// A drag out is asked for: it gets the next number, and is pending.
fn ask_handover() -> u64 {
    let Ok(mut s) = HANDOVER.lock() else { return 0 };
    s.0 = s.0.wrapping_add(1);
    s.1 = Some(Handover::Pending);
    s.0
}

/// Called by the worker: how drag `seq` is doing. Only the drag asked for
/// last is reported; word about an older one is stale and dropped.
fn set_handover(seq: u64, h: Handover) {
    if let Ok(mut s) = HANDOVER.lock()
        && s.0 == seq
    {
        s.1 = Some(h);
    }
}

/// Where the drag out asked for last ([`start_drag`], [`begin_drag`]) stands,
/// for a widget that keeps its own drag alive until the system took over.
/// Read it on `RedrawRequested`: the runtime redraws after every transfer
/// event. `None` before any drag was asked for.
pub fn handover() -> Option<Handover> {
    HANDOVER.lock().ok().and_then(|s| s.1)
}

/// Called by the worker: a drag hovers (or moved over) a window.
fn set_hover(drag: SystemDrag) {
    if let Ok(mut h) = HOVER.lock() {
        *h = Some(Hover { drag, dropped: None });
    }
}

/// Called by the worker: the drag left, or a drop was consumed elsewhere.
fn clear_hover() {
    if let Ok(mut h) = HOVER.lock() {
        *h = None;
    }
}

/// Called by the worker: the hovering drag was dropped and read.
fn set_dropped(window: window::Id, position: Point, payload: Payload, action: Action) {
    if let Ok(mut h) = HOVER.lock() {
        let mimes = h.as_ref().map(|h| h.drag.mimes.clone()).unwrap_or_default();
        *h = Some(Hover { drag: SystemDrag { window, position, mimes }, dropped: Some((payload, action)) });
    }
}

fn publish(event: Event) {
    let _ = EVENTS.send(event);
}

// ---------------------------------------------------------------------------
// The API
// ---------------------------------------------------------------------------

/// Everything the worker reports: drops over our windows and the end of our
/// drags. Subscribing starts the worker.
pub fn events() -> Subscription<Event> {
    mark_in_use();
    let _ = worker();
    Subscription::run(event_stream)
}

/// Drags over our windows only (see [`DropEvent`]). Answer `Enter` and
/// `Motion` with [`respond`] when some places take drops and others do not;
/// without an answer everything is accepted as a copy.
pub fn drops() -> Subscription<DropEvent> {
    events().filter_map(|e| match e {
        Event::Drop(d) => Some(d),
        Event::DragStarted | Event::Drag(_) => None,
    })
}

/// The drop events as a stream (for subscriptions that need several outputs
/// per event). Starts the worker.
pub(crate) fn drop_stream() -> impl iced::futures::Stream<Item = DropEvent> {
    use iced::futures::StreamExt;
    mark_in_use();
    let _ = worker();
    event_stream().filter_map(|e| async move {
        match e {
            Event::Drop(d) => Some(d),
            Event::DragStarted | Event::Drag(_) => None,
        }
    })
}

fn event_stream() -> impl iced::futures::Stream<Item = Event> {
    iced::stream::channel(16, async |mut out: iced::futures::channel::mpsc::Sender<Event>| {
        let mut rx = EVENTS.subscribe();
        loop {
            match rx.recv().await {
                Ok(e) => {
                    if out.send(e).await.is_err() {
                        break;
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    })
}

/// Tell the compositor whether a drop at the hovering drag's position would
/// be taken, and as what. Cheap and synchronous: call it from `update` on
/// every `Enter` and `Motion` (and when Ctrl changes), or let a
/// [`crate::widget::drag_area`] do it per target.
pub fn respond(response: Response) {
    if let Some(w) = worker() {
        w.send(wayland::Command::Respond(response));
    }
}

/// Start dragging `paths` out of `window` while the pointer button is held
/// on it. `icon` is what follows the pointer (none: the compositor's
/// default). The task finishes when the drag ends.
pub fn start_drag(
    window: window::Id,
    paths: Vec<PathBuf>,
    actions: Actions,
    icon: Option<DragIcon>,
) -> Task<DragOutcome> {
    mark_in_use();
    let (tx, rx) = oneshot::channel();
    let seq = ask_handover();
    match worker() {
        Some(w) if !paths.is_empty() => {
            w.send(wayland::Command::StartDrag { seq, window: Some(window), paths, actions, icon, reply: Some(tx) });
        }
        _ => {
            set_handover(seq, Handover::Ended(DragOutcome::Unavailable));
            let _ = tx.send(DragOutcome::Unavailable);
        }
    }
    Task::future(async move { rx.await.unwrap_or(DragOutcome::Unavailable) })
}

/// Start a drag from inside a widget (no task): the origin is the window the
/// pointer is pressed on; the outcome arrives through [`events`] and
/// [`handover`]. Returns whether it was asked for — not whether the system
/// took it: that is [`Handover::Started`], a moment later.
pub fn begin_drag(paths: Vec<PathBuf>, actions: Actions, icon: Option<DragIcon>) -> bool {
    mark_in_use();
    let seq = ask_handover();
    if PRETEND_WORKER.load(Ordering::Relaxed) && !paths.is_empty() {
        return true;
    }
    match worker() {
        Some(w) if !paths.is_empty() => {
            w.send(wayland::Command::StartDrag { seq, window: None, paths, actions, icon, reply: None });
            true
        }
        _ => {
            set_handover(seq, Handover::Ended(DragOutcome::Unavailable));
            false
        }
    }
}

/// Put files on the clipboard, as a copy or a cut (Ctrl+C / Ctrl+X in a file
/// manager). Offers `x-special/gnome-copied-files`, `text/uri-list`,
/// `application/x-kde-cutselection` (for a cut) and plain text. The task
/// says whether the clipboard took it (it needs a recent key or click on one
/// of our windows).
pub fn copy_files(paths: Vec<PathBuf>, cut: bool) -> Task<bool> {
    mark_in_use();
    let (tx, rx) = oneshot::channel();
    match worker() {
        Some(w) if !paths.is_empty() => w.send(wayland::Command::CopyFiles { paths, cut, reply: tx }),
        _ => {
            let _ = tx.send(false);
        }
    }
    Task::future(async move { rx.await.unwrap_or(false) })
}

/// The files on the clipboard, if it holds any: GNOME's list first (it says
/// cut or copy), then `text/uri-list`, then text that is only paths or file
/// URIs. `None` for anything else (text, an image, nothing).
pub fn paste_files() -> Task<Option<FilesClip>> {
    mark_in_use();
    let (tx, rx) = oneshot::channel();
    match worker() {
        Some(w) => w.send(wayland::Command::PasteFiles { reply: tx }),
        None => {
            let _ = tx.send(None);
        }
    }
    Task::future(async move { rx.await.unwrap_or(None) })
}

// ---------------------------------------------------------------------------
// iced's text clipboard
// ---------------------------------------------------------------------------

/// The longest iced's clipboard waits for text (it reads on the UI thread):
/// the worker's own limit for a source, and a margin.
pub const TEXT_WAIT: Duration = Duration::from_millis(wayland::TEXT_TIMEOUT.as_millis() as u64 + 500);

/// Serve iced's Wayland text clipboard from the transfer worker, so the app
/// has one `wl_data_device` and drags from other apps reach it on Hyprland
/// too. Call it before iced opens the first window: [`crate::app::run`]
/// does; an app with a runtime of its own calls it first thing in `main`.
/// Once per process; later calls change nothing. Returns whether libewe
/// serves the clipboard. X11 is not affected.
pub fn serve_text_clipboard() -> bool {
    clipboard_wayland::set_backend(text_clipboard) || clipboard_wayland::has_backend()
}

/// The backend `clipboard_wayland` asks for when iced connects a window's
/// clipboard: the worker on that display (started if it is not running).
fn text_clipboard(display: *mut std::ffi::c_void) -> Option<Arc<dyn clipboard_wayland::Backend>> {
    let worker = worker_on(display as usize)?;
    Some(Arc::new(TextClipboard { worker }))
}

/// iced's text clipboard, through the worker.
struct TextClipboard {
    worker: wayland::Worker,
}

impl clipboard_wayland::Backend for TextClipboard {
    fn load(&self, primary: bool) -> Result<String, Box<dyn std::error::Error>> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.worker.send(wayland::Command::LoadText { primary, reply: tx });
        match rx.recv_timeout(TEXT_WAIT) {
            Ok(Some(text)) => Ok(text),
            Ok(None) => Err("the clipboard holds no text".into()),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Err("the clipboard did not answer in time".into()),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Err("the transfer worker is gone".into()),
        }
    }

    fn store(&self, primary: bool, contents: String) -> Result<(), Box<dyn std::error::Error>> {
        self.worker.send(wayland::Command::StoreText { primary, text: contents });
        Ok(())
    }
}

/// The system drag hovering `window` right now (any window when `None`), for
/// a widget to light what is under it. Read it on `RedrawRequested`: the
/// runtime redraws after every transfer event.
pub fn hovering(window: Option<window::Id>) -> Option<SystemDrag> {
    mark_in_use();
    let h = HOVER.lock().ok()?;
    let h = h.as_ref()?;
    (h.dropped.is_none() && window.is_none_or(|w| w == h.drag.window)).then(|| h.drag.clone())
}

/// A drop that landed on `window` (any when `None`) and has not been taken
/// yet: where, what, and as what. Taking it clears it, so one widget gets it.
pub fn take_drop(window: Option<window::Id>) -> Option<(SystemDrag, Payload, Action)> {
    let mut h = HOVER.lock().ok()?;
    let hit = h.as_ref().is_some_and(|h| h.dropped.is_some() && window.is_none_or(|w| w == h.drag.window));
    if !hit {
        return None;
    }
    let Hover { drag, dropped } = h.take()?;
    let (payload, action) = dropped?;
    Some((drag, payload, action))
}

/// Testing hook: pretend a drag hovers `window` at `position` (used by the
/// widget tests; there is no compositor under them).
#[doc(hidden)]
pub fn simulate_hover(window: window::Id, position: Point, mimes: Vec<String>) {
    set_hover(SystemDrag { window, position, mimes });
}

/// Testing hook: pretend the hovering drag was dropped with `payload`.
#[doc(hidden)]
pub fn simulate_drop(window: window::Id, position: Point, payload: Payload, action: Action) {
    set_dropped(window, position, payload, action);
}

/// Testing hook: no drag hovers.
#[doc(hidden)]
pub fn simulate_leave() {
    clear_hover();
}

/// Testing hook: pretend the worker reported this about the last drag out.
#[doc(hidden)]
pub fn simulate_handover(h: Handover) {
    let last = HANDOVER.lock().map(|s| s.0).unwrap_or(0);
    set_handover(last, h);
}

/// Testing hook: [`begin_drag`] pretends a worker took the request (and
/// leaves it [`Handover::Pending`]) while this is on, so a widget's handover
/// can be driven without a compositor.
static PRETEND_WORKER: AtomicBool = AtomicBool::new(false);

#[doc(hidden)]
pub fn simulate_worker(present: bool) {
    PRETEND_WORKER.store(present, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_allow_what_they_say() {
        assert!(Actions::CopyOrMove.allows(Action::Copy) && Actions::CopyOrMove.allows(Action::Move));
        assert!(Actions::Copy.allows(Action::Copy) && !Actions::Copy.allows(Action::Move));
        assert!(Actions::Move.allows(Action::Move) && !Actions::Move.allows(Action::Copy));
    }

    #[test]
    fn hover_state_is_read_once_per_drop() {
        let w = window::Id::unique();
        let other = window::Id::unique();
        simulate_leave();
        assert!(hovering(None).is_none());
        simulate_hover(w, Point::new(10.0, 20.0), vec![URI_LIST.into()]);
        assert!(hovering(Some(other)).is_none(), "another window sees nothing");
        let d = hovering(Some(w)).expect("hovering");
        assert!(d.carries_files());
        assert_eq!(d.position, Point::new(10.0, 20.0));
        let payload = Payload { paths: vec![PathBuf::from("/a")], text: None };
        simulate_drop(w, Point::new(11.0, 21.0), payload.clone(), Action::Move);
        assert!(hovering(Some(w)).is_none(), "a dropped drag no longer hovers");
        assert!(take_drop(Some(other)).is_none());
        let (drag, got, action) = take_drop(Some(w)).expect("the drop");
        assert_eq!((drag.position, got, action), (Point::new(11.0, 21.0), payload, Action::Move));
        assert!(take_drop(None).is_none(), "taken once");
    }

    #[test]
    fn a_known_scale_survives_attaching_and_is_kept_before_it() {
        let w = window::Id::unique();
        assert_eq!(scale_of(w), 1.0, "unknown: 1");
        // the runtime may report the scale before the window is attached
        set_scale(w, 2.0);
        assert_eq!(scale_of(w), 2.0);
        // attaching (the registry entry is remade) keeps it
        let a = Attached { window: w, display: 1, surface: 1 };
        WINDOWS.lock().unwrap().retain(|x| x.window != w);
        WINDOWS.lock().unwrap().push(a);
        assert_eq!(scale_of(w), 2.0);
        assert_eq!(likely_scale(Some(w)), 2.0);
        assert!(likely_scale(None) >= 2.0, "the largest among the windows");
        // nonsense is not a scale
        set_scale(w, 0.0);
        set_scale(w, f32::NAN);
        assert_eq!(scale_of(w), 2.0);
        detach(w);
        assert_eq!(scale_of(w), 1.0, "forgotten with the window");
    }

    #[test]
    fn without_a_compositor_everything_is_unavailable() {
        assert!(!begin_drag(vec![PathBuf::from("/a")], Actions::Copy, None));
        assert_eq!(handover(), Some(Handover::Ended(DragOutcome::Unavailable)), "a drag that never started says so");
        assert!(Payload::default().is_empty());
        assert_eq!(
            DragIcon { width: 40, height: 20, rgba: vec![], hotspot: (0, 0), scale: 2 }.logical_size(),
            (20, 10)
        );
        assert_eq!(Response::reject(), Response { accept: false, preferred: Action::Copy });
    }

    #[test]
    fn libewe_serves_the_text_clipboard_and_a_gone_worker_answers_at_once() {
        use clipboard_wayland::Backend;
        assert!(serve_text_clipboard());
        assert!(serve_text_clipboard(), "once per process, and it stays served");
        assert!(clipboard_wayland::has_backend());
        // no display: no worker, so no backend (and smithay-clipboard is not
        // asked for one either — iced only connects with a live display)
        assert!(text_clipboard(std::ptr::null_mut()).is_none());
        // a worker whose thread ended: a paste fails now, not after TEXT_WAIT
        let clip = TextClipboard { worker: wayland::Worker::gone() };
        let t = std::time::Instant::now();
        assert!(clip.load(false).is_err());
        assert!(clip.load(true).is_err());
        assert!(t.elapsed() < TEXT_WAIT, "it did not wait for an answer that cannot come");
        assert!(clip.store(false, "x".into()).is_ok(), "a copy is fire and forget, as smithay-clipboard's");
    }
}
