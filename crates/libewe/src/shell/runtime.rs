//! The shell runtime: iced_exwlshell's daemon, driven by [`Shell`].

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use iced::keyboard::{self, Key, Modifiers, key::Named};
use iced::{Color, Event, Size, Subscription, Task, window};
use iced_exwlshell::actions::{ExWlShellCustomAction, ExWlShellCustomActionWithId, IcedNewPopupSettings};
use iced_exwlshell::reexport::{
    Anchor, BlurOption, Extent as LsExtent, KeyboardInteractivity, Layer as LsLayer, LayerSize, Margin,
    NewLayerShellSettings, OutputOption, PixelSize, PopupAnchor, PopupGravity, Position,
};
use iced_exwlshell::settings::{ExWlSettings, LayerShellSettings, StartMode};
use iced_wayland_subscriber::shell::{ShellEvent, ShellInfo, ShellReceiver, ShellType};

use super::plan::{self, LayerProps, Live, Op, PopupProps, Resolved, Role};
use super::widgets::{anchor_bounds, as_surface, forget_anchors, root, set_anchor};
use super::{
    Core, Edges, FrameOutcome, FrameReport, Keyboard, Kind, Layer, LockEvent, LockState, Mapped, Output, OutputId,
    Placement, Shell, Surface, SurfaceId, grab, measure, tooltip,
};

/// The surface each mapped window is, shared by the runtime (which fills
/// it on map and empties it on close) and the frame hook (which names the
/// surface a frame was drawn for); both run on the UI thread.
type Names = Rc<RefCell<HashMap<window::Id, SurfaceId>>>;
use crate::app::Args;
use crate::{Element, font, theme};

static START: OnceLock<Instant> = OnceLock::new();

/// Milliseconds since [`run`] began.
fn since_start() -> f64 {
    START.get().map(|s| s.elapsed().as_secs_f64() * 1000.0).unwrap_or(0.0)
}

/// `EWE_SHELL_TRACE` set to anything: one JSON line on stderr per surface
/// opened, mapped and closed, with the time since start (what the nest
/// measurements read). `extra` is built only when the trace is on; the line
/// goes out in one write.
fn trace(event: &str, surface: &str, extra: impl FnOnce() -> serde_json::Value) {
    static ON: OnceLock<bool> = OnceLock::new();
    if *ON.get_or_init(|| std::env::var_os("EWE_SHELL_TRACE").is_some()) {
        // `t`: the wall clock, as the frame trace's lines (`EWE_SHELL_TRACE=frames`) carry it
        let t = (iced_exwlshell::trace::trace_now() * 1000.0).round() / 1000.0;
        let line = serde_json::json!({ "shell": event, "surface": surface, "ms": (since_start() * 10.0).round() / 10.0, "t": t, "extra": extra() });
        iced_exwlshell::trace::trace_line(|b| {
            use std::fmt::Write;
            let _ = write!(b, "{line}");
        });
    }
}

/// Milliseconds, for the frame trace.
fn ms(d: std::time::Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

/// Every frame the runtime draws (`iced_exwlshell`'s report, named by
/// `names`): the trace's draw line when `EWE_SHELL_TRACE=frames`, and the
/// shell's [`Shell::slow_frame`] for a frame at or over
/// [`Shell::SLOW_FRAME`] — presented or not. Registered only when one of
/// the two wants it.
fn report<S: Shell>(names: &Names, r: &iced_exwlshell::FrameReport) {
    use iced_exwlshell::trace::{Ms, frames_traced, trace_line, trace_now};
    let report = FrameReport {
        surface: names.borrow().get(&r.window).cloned(),
        window: r.window,
        size: Size::new(r.width, r.height),
        events: r.events,
        update: r.update,
        draw: r.draw,
        present: r.present,
        outcome: match r.outcome {
            iced_exwlshell::FrameOutcome::Presented => FrameOutcome::Presented,
            iced_exwlshell::FrameOutcome::Unchanged => FrameOutcome::Unchanged,
            iced_exwlshell::FrameOutcome::Failed => FrameOutcome::Failed,
        },
        input_age: r.input_age,
    };
    if frames_traced() {
        trace_line(|b| {
            use std::fmt::Write;
            let _ = write!(
                b,
                "{{\"frame\":\"draw\",\"t\":{:.3},\"unit\":\"{:?}\",\"win\":\"{:?}\",\"surface\":",
                trace_now(),
                r.unit,
                r.window,
            );
            match &report.surface {
                Some(s) => {
                    let _ = write!(b, "\"{}\"", s.name);
                }
                None => b.push_str("null"),
            }
            let _ = write!(
                b,
                ",\"w\":{},\"h\":{},\"events\":{},\"update_ms\":{:.2},\"draw_ms\":{:.2},\"present_ms\":{:.2},\"presented\":{},\"error\":{},\"input_ms\":{}}}",
                r.width,
                r.height,
                r.events,
                ms(r.update),
                ms(r.draw),
                ms(r.present),
                report.outcome == FrameOutcome::Presented,
                report.outcome == FrameOutcome::Failed,
                Ms(r.input_age.map(ms)),
            );
        });
    }
    if let Some(threshold) = S::SLOW_FRAME
        && report.cost() >= threshold
    {
        S::slow_frame(&report);
    }
}

/// The runtime's own messages around the shell's.
#[derive(Debug, Clone)]
pub(crate) enum Msg<M> {
    App(M),
    /// A layer-shell action for iced_exwlshell (it takes these from the
    /// message stream before `update` sees them).
    Wl(ExWlShellCustomActionWithId),
    Shell(ShellEvent),
    NewShell(ShellInfo),
    Opened(window::Id, Size),
    Closed(window::Id),
    Resized(window::Id, Size),
    Unfocused(window::Id),
    Theme(Arc<ewe_tokens::Tokens>),
    Key(window::Id, Key, Modifiers, bool),
    /// A surface's raw `wl_surface` pointer (for focus grabs).
    Handle(window::Id, Option<usize>),
    /// An anchor moved: popups may have to follow.
    Anchors,
    /// The focused field's surrounding text changed (`crate::ime`).
    Ime,
    GrabCleared(window::Id),
}

impl<M> TryFrom<Msg<M>> for ExWlShellCustomActionWithId {
    type Error = Msg<M>;
    fn try_from(m: Msg<M>) -> Result<Self, Msg<M>> {
        match m {
            Msg::Wl(a) => Ok(a),
            other => Err(other),
        }
    }
}

/// A surface the runtime opened.
struct LiveSurface {
    window: window::Id,
    plan: Live,
    mapped: bool,
    size: Option<Size>,
    output: Option<OutputId>,
}

struct Runtime<S: Shell> {
    shell: S,
    core: Core,
    live: BTreeMap<SurfaceId, LiveSurface>,
    /// The surface of each mapped window, shared with the frame hook.
    names: Names,
    /// The specs of the last reconcile (`on_close`, grabs, kinds).
    specs: Vec<Surface<S::Message>>,
    /// Session-lock surfaces and the output each is on.
    locks: HashMap<window::Id, Option<OutputId>>,
    /// Raw `wl_surface` pointers of mapped surfaces (focus grabs name them).
    handles: HashMap<window::Id, usize>,
    /// What the runtime last asked of the lock.
    lock_asked: bool,
    shell_events: ShellReceiver,
    first_mapped: bool,
    /// Surfaces the compositor closed on its own, and how often in a row
    /// without mapping again (a reopen loop stops at three).
    dropped: HashMap<SurfaceId, u8>,
}

impl<S: Shell> Runtime<S> {
    fn id_of(&self, window: window::Id) -> Option<&SurfaceId> {
        self.live.iter().find(|(_, l)| l.window == window).map(|(id, _)| id)
    }

    fn spec_of(&self, window: window::Id) -> Option<&Surface<S::Message>> {
        let id = self.id_of(window)?;
        self.specs.iter().find(|s| &s.id == id)
    }

    fn sync_mapped(&mut self) {
        self.core.mapped = self
            .live
            .iter()
            .filter(|(_, l)| l.mapped && !l.plan.closing)
            .map(|(id, l)| Mapped { id: id.clone(), window: l.window, size: l.size, output: l.output })
            .collect();
    }
}

/// Run a shell. Prints `--version` JSON and exits for `--version`.
pub fn run<S: Shell>() -> super::Result {
    START.set(Instant::now()).ok();
    // the software renderer unless told otherwise: a shell's surfaces are CPU
    // buffers (no GPU context per surface), what RFC-016 §4.1 measured
    if std::env::var_os("ICED_BACKEND").is_none() {
        // SAFETY: the first thing the shell's process does; no other thread
        // exists yet to read the environment
        unsafe { std::env::set_var("ICED_BACKEND", "tiny-skia,wgpu") };
    }
    let args = Args::from_env();
    if args.has("--version") {
        println!(
            "{}",
            serde_json::json!({
                "ok": true,
                "name": S::ID,
                "product": S::NAME,
                "version": S::VERSION,
                "toolkit": format!("libewe {}", crate::app::TOOLKIT_VERSION),
            })
        );
        std::process::exit(0);
    }
    crate::desktop::init(S::ID, S::NAME, S::VERSION);
    // tooltips in a shell are popup surfaces of their own (`tooltip`)
    tooltip::set_active();
    // the faces go into iced's font system now: surfaces are measured before
    // the first one (and the compositor with it) exists
    measure::load_fonts();

    let (broadcast, events) = iced_wayland_subscriber::shell::channel();
    // the surface of each window, for the frame hook (the runtime fills it)
    let names: Names = Rc::new(RefCell::new(HashMap::new()));
    let hook_names = names.clone();
    iced_exwlshell::daemon(
        move || boot::<S>(args.clone(), events.clone(), names.clone()),
        || S::ID.to_string(),
        update::<S>,
        view::<S>,
    )
    .theme(|_: &Runtime<S>, _: window::Id| theme::current())
    .style(|_: &Runtime<S>, t: &crate::Theme| iced::theme::Style {
        // layer surfaces are see-through: only what a view paints shows
        background_color: Color::TRANSPARENT,
        text_color: theme::color(t.colors().text_primary),
    })
    .subscription(subscription::<S>)
    .executor::<Executor>()
    .on_new_shell(|info: ShellInfo| Some(Msg::NewShell(info)))
    .default_font(font::SANS)
    .wl_settings(ExWlSettings {
        // no surface of its own: the shell's come from `surfaces()`
        layer_settings: LayerShellSettings { start_mode: StartMode::Background, ..Default::default() },
        shell_broadcast: broadcast,
        // frames are timed only for a consumer: the trace, or a slow-frame threshold
        on_frame: (iced_exwlshell::trace::frames_traced() || S::SLOW_FRAME.is_some())
            .then(|| iced_exwlshell::FrameHook::new(move |r| report::<S>(&hook_names, r))),
        ..Default::default()
    })
    .run()
}

/// The shell's async runtime: tokio with two workers, not one per core.
///
/// A shell's futures only pass models and events along (its watchers, its
/// servers and its blocking work run on threads of their own), and every
/// model a watcher sends wakes the runtime: with iced's default — a worker
/// per core, 24 here — each wake could also wake idle workers to look for
/// work (and each worker is a thread with its own stack).
pub(crate) struct Executor(tokio::runtime::Runtime);

impl iced::Executor for Executor {
    fn new() -> Result<Self, iced::futures::io::Error> {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("ewe-shell-rt")
            .enable_all()
            .build()
            .map(Executor)
    }

    fn spawn(&self, future: impl Future<Output = ()> + Send + 'static) {
        drop(self.0.spawn(future));
    }

    fn block_on<T>(&self, future: impl Future<Output = T>) -> T {
        self.0.block_on(future)
    }

    fn enter<R>(&self, f: impl FnOnce() -> R) -> R {
        let _entered = self.0.enter();
        f()
    }
}

fn boot<S: Shell>(args: Args, events: ShellReceiver, names: Names) -> (Runtime<S>, Task<Msg<S::Message>>) {
    trace("boot", "", || serde_json::Value::Null);
    let core = Core {
        id: S::ID,
        name: S::NAME,
        version: S::VERSION,
        args,
        outputs: Vec::new(),
        lock: LockState::Unlocked,
        mapped: Vec::new(),
    };
    let (shell, task) = S::init(&core);
    let mut r = Runtime {
        shell,
        core,
        live: BTreeMap::new(),
        names,
        specs: Vec::new(),
        locks: HashMap::new(),
        handles: HashMap::new(),
        lock_asked: false,
        shell_events: events,
        first_mapped: false,
        dropped: HashMap::new(),
    };
    let reconcile = reconcile(&mut r);
    (r, Task::batch([task.map(Msg::App), reconcile]))
}

fn update<S: Shell>(r: &mut Runtime<S>, message: Msg<S::Message>) -> Task<Msg<S::Message>> {
    let task = handle(r, message);
    let reconcile = reconcile(r);
    Task::batch([task, reconcile])
}

fn app<S: Shell>(r: &mut Runtime<S>, m: S::Message) -> Task<Msg<S::Message>> {
    r.shell.update(&r.core, m).map(Msg::App)
}

fn handle<S: Shell>(r: &mut Runtime<S>, message: Msg<S::Message>) -> Task<Msg<S::Message>> {
    match message {
        Msg::App(m) => app(r, m),
        Msg::Wl(_) | Msg::Anchors => Task::none(),
        Msg::Ime => match crate::ime::take_changed() {
            Some(s) => Task::done(Msg::Wl(ExWlShellCustomActionWithId::new(
                None,
                ExWlShellCustomAction::SetSurroundingText { text: s.text, cursor: s.cursor, anchor: s.anchor },
            ))),
            None => Task::none(),
        },
        Msg::Theme(tokens) => {
            theme::set((*tokens).clone());
            r.shell.theme_changed(&r.core).map(Msg::App)
        }
        Msg::Shell(event) => shell_event(r, event),
        Msg::NewShell(info) => {
            if info.shell == ShellType::SessionLock {
                r.locks.entry(info.window).or_insert(None);
                trace("lock-surface", "lock", || serde_json::Value::Null);
            }
            Task::none()
        }
        Msg::Opened(id, size) => {
            // ask the compositor about focus grabs before a panel needs one
            grab::start(|| Some(iced_exwlshell::get_wlconnection()));
            if let Some(sid) = r.id_of(id).cloned() {
                r.names.borrow_mut().insert(id, sid.clone());
                // `win` is the iced window the frame trace names (`EWE_SHELL_TRACE=frames`)
                let event = if r.first_mapped { "mapped" } else { "first-mapped" };
                r.first_mapped = true;
                trace(
                    event,
                    &sid.name,
                    || serde_json::json!({ "w": size.width, "h": size.height, "win": format!("{id:?}") }),
                );
                if let Some(l) = r.live.get_mut(&sid) {
                    l.mapped = true;
                    l.size = Some(size);
                }
                r.dropped.remove(&sid);
                r.sync_mapped();
            }
            // its raw surface, for focus grabs (its own, or a bar's in one)
            let handle = window::run(id, move |w| {
                use raw_window_handle::RawWindowHandle;
                match w.window_handle().map(|h| h.as_raw()) {
                    Ok(RawWindowHandle::Wayland(h)) => Some(h.surface.as_ptr() as usize),
                    _ => None,
                }
            })
            .map(move |ptr| Msg::Handle(id, ptr));
            // the field it asked to have focused (`Surface::focus`)
            match r.spec_of(id).and_then(|s| s.focus.clone()) {
                Some(field) => Task::batch([handle, crate::focus::to(field)]),
                None => handle,
            }
        }
        Msg::Handle(id, ptr) => {
            if let Some(p) = ptr {
                r.handles.insert(id, p);
            }
            if r.spec_of(id).is_some_and(|s| s.close_on_outside_click && s.on_close.is_some()) {
                trace("grab", &r.id_of(id).map(|s| s.name.clone()).unwrap_or_default(), || serde_json::Value::Null);
                start_grab(r, id);
            }
            Task::none()
        }
        Msg::Resized(id, size) => {
            if let Some(sid) = r.id_of(id).cloned()
                && let Some(l) = r.live.get_mut(&sid)
            {
                l.size = Some(size);
                r.sync_mapped();
            }
            Task::none()
        }
        Msg::Closed(id) => closed(r, id),
        Msg::Unfocused(id) => {
            // no focus grab on this compositor: losing the keyboard to
            // something else is the outside click
            if let Some(sid) = r.id_of(id) {
                trace("unfocused", &sid.name.clone(), || serde_json::Value::Null);
            }
            if grab::available() != Some(false) {
                // the grab says what "outside" is; focus moves for other
                // reasons too (the grab itself re-enters the keyboard)
                return Task::none();
            }
            match r.spec_of(id) {
                Some(s) if s.close_on_outside_click => match s.on_close.clone() {
                    Some(m) => app(r, m),
                    None => Task::none(),
                },
                _ => Task::none(),
            }
        }
        Msg::GrabCleared(id) => match r
            .spec_of(id)
            .inspect(|s| trace("grab-cleared", &s.id.name, || serde_json::Value::Null))
            .and_then(|s| s.on_close.clone())
        {
            Some(m) => app(r, m),
            None => Task::none(),
        },
        Msg::Key(id, key, modifiers, captured) => {
            if crate::shortcuts::take_spent() {
                return Task::none();
            }
            if !captured
                && key == Key::Named(Named::Escape)
                && let Some(m) = r.spec_of(id).and_then(|s| s.on_escape.clone().or_else(|| s.on_close.clone()))
            {
                return app(r, m);
            }
            let map = r.shell.shortcuts();
            match map.dispatch(&key, modifiers, captured).cloned() {
                Some(m) => app(r, m),
                None => Task::none(),
            }
        }
    }
}

fn shell_event<S: Shell>(r: &mut Runtime<S>, event: ShellEvent) -> Task<Msg<S::Message>> {
    match event {
        ShellEvent::OutputAdded(info) | ShellEvent::OutputUpdated(info) => {
            let o = Output::from_info(&info);
            trace(
                "output",
                &o.name,
                || serde_json::json!({ "id": o.id.0, "w": o.size.width, "h": o.size.height, "scale": o.scale }),
            );
            match r.core.outputs.iter_mut().find(|x| x.id == o.id) {
                Some(x) if *x == o => return Task::none(),
                Some(x) => *x = o,
                None => r.core.outputs.push(o),
            }
            r.shell.outputs_changed(&r.core).map(Msg::App)
        }
        ShellEvent::OutputRemoved(info) => {
            r.core.outputs.retain(|o| o.id.0 != info.info.id);
            r.shell.outputs_changed(&r.core).map(Msg::App)
        }
        ShellEvent::WindowOutputChanged { window, output } => {
            let out = output.map(|o| OutputId(o.info.id));
            if let Some(slot) = r.locks.get_mut(&window) {
                *slot = out;
            } else if let Some(sid) = r.id_of(window).cloned()
                && let Some(l) = r.live.get_mut(&sid)
            {
                l.output = out;
                r.sync_mapped();
            }
            Task::none()
        }
        ShellEvent::Locked => {
            r.core.lock = LockState::Locked;
            trace("locked", "lock", || serde_json::Value::Null);
            r.shell.lock_changed(&r.core, LockEvent::Locked).map(Msg::App)
        }
        ShellEvent::LockDenied => {
            r.core.lock = LockState::Unlocked;
            r.shell.lock_changed(&r.core, LockEvent::Denied).map(Msg::App)
        }
        ShellEvent::LockedFinished => {
            r.core.lock = LockState::Unlocked;
            r.locks.clear();
            r.shell.lock_changed(&r.core, LockEvent::Finished).map(Msg::App)
        }
        _ => Task::none(),
    }
}

fn closed<S: Shell>(r: &mut Runtime<S>, id: window::Id) -> Task<Msg<S::Message>> {
    forget_anchors(id);
    tooltip::clear_window(id);
    r.names.borrow_mut().remove(&id);
    r.handles.remove(&id);
    grab::send(|| None, grab::Command::Release(id));
    if r.locks.remove(&id).is_some() {
        return Task::none();
    }
    let Some(sid) = r.id_of(id).cloned() else { return Task::none() };
    let on_close = r.specs.iter().find(|s| s.id == sid).and_then(|s| s.on_close.clone());
    let kind = r.specs.iter().find(|s| s.id == sid).map(|s| s.kind);
    let Some(l) = r.live.remove(&sid) else { return Task::none() };
    trace("closed", &sid.name, || serde_json::json!({ "asked": l.plan.closing }));
    r.sync_mapped();
    if l.plan.closing {
        return Task::none();
    }
    // the compositor closed it: a popup was dismissed (a click outside), or
    // its output went. Popups and panels tell the shell; the rest come back
    // on the next reconcile while they are wanted (three times at most).
    match (kind, on_close) {
        (Some(Kind::Popup | Kind::Panel | Kind::Overlay), Some(m)) => app(r, m),
        _ => {
            *r.dropped.entry(sid).or_insert(0) += 1;
            Task::none()
        }
    }
}

fn start_grab<S: Shell>(r: &Runtime<S>, id: window::Id) {
    let Some(&own) = r.handles.get(&id) else { return };
    // a click on a bar is not "outside": the bar toggles its panels itself
    let mut surfaces = vec![own];
    for (sid, l) in &r.live {
        if r.specs.iter().any(|s| &s.id == sid && s.kind == Kind::Bar)
            && let Some(&p) = r.handles.get(&l.window)
        {
            surfaces.push(p);
        }
    }
    grab::send(|| Some(iced_exwlshell::get_wlconnection()), grab::Command::Grab { window: id, surfaces });
}

// ---------------------------------------------------------------------------
// Reconcile: make the screen match `surfaces()` and `locked()`
// ---------------------------------------------------------------------------

fn reconcile<S: Shell>(r: &mut Runtime<S>) -> Task<Msg<S::Message>> {
    let mut specs = r.shell.surfaces(&r.core);
    // no tooltip while a menu (a grabbing popup) is open: a popup opened
    // beside a grabbing one is dismissed by the compositor
    tooltip::set_suppressed(
        specs.iter().any(|s| s.kind == Kind::Popup && s.grab && r.live.get(&s.id).is_some_and(|l| !l.plan.closing)),
    );
    if let Some(t) = tooltip::shown()
        && let Some((parent, _)) = r.live.iter().find(|(_, l)| l.window == t.window && l.mapped && !l.plan.closing)
    {
        // under a top strip, over a bottom one (the Tooltip card)
        let above = specs
            .iter()
            .find(|s| &s.id == parent)
            .is_some_and(|s| s.edges.contains(Edges::BOTTOM) && !s.edges.contains(Edges::TOP));
        set_anchor(t.window, tooltip::SURFACE, t.bounds);
        specs.push(
            Surface::popup(tooltip::SURFACE, parent.clone(), tooltip::SURFACE)
                .placement(if above { Placement::AboveCenter } else { Placement::BelowCenter })
                .grab(false),
        );
    }
    let specs = specs;
    let mut wanted: Vec<(SurfaceId, Resolved)> = Vec::new();
    for spec in &specs {
        if wanted.iter().any(|(id, _)| id == &spec.id) {
            continue; // the first of two with one id wins
        }
        if r.dropped.get(&spec.id).is_some_and(|n| *n >= 3) && !r.live.contains_key(&spec.id) {
            continue;
        }
        let output = spec.output.and_then(|o| r.core.output(o)).or_else(|| {
            // an output-less surface: measured against the first output
            spec.output.is_none().then(|| r.core.outputs.first()).flatten()
        });
        let needs_content =
            matches!(spec.width, super::Extent::Content) || matches!(spec.height, super::Extent::Content);
        let content = needs_content.then(|| {
            let max = plan::measure_limits(spec, output);
            if spec.id.name == tooltip::SURFACE {
                match tooltip::shown() {
                    Some(t) => measure::measure(Element::<S::Message>::from(t.tip), max),
                    None => Size::ZERO,
                }
            } else {
                measure::measure(S::view(&r.shell, &r.core, &spec.id), max)
            }
        });
        let anchor = if spec.kind == Kind::Popup {
            let parent = spec.parent.as_ref().and_then(|p| r.live.get(p)).filter(|p| p.mapped);
            let mut a = parent.and_then(|p| anchor_bounds(p.window, spec.anchor.as_deref().unwrap_or_default()));
            // a flyout opens beside its parent's CARD, not its row: the
            // anchor spans the parent surface's width
            if spec.placement == Placement::Beside
                && let (Some(a), Some(size)) = (a.as_mut(), parent.and_then(|p| p.size))
            {
                a.x = 0.0;
                a.width = size.width;
            }
            a
        } else {
            None
        };
        if let Some(res) = plan::resolve(spec, &r.core.outputs, content, anchor) {
            wanted.push((spec.id.clone(), res));
        }
    }
    // forget the drop count of what is no longer wanted
    r.dropped.retain(|id, _| specs.iter().any(|s| &s.id == id));

    let plan_live: BTreeMap<SurfaceId, Live> = r.live.iter().map(|(id, l)| (id.clone(), l.plan.clone())).collect();
    let ops = plan::plan(&wanted, &plan_live);
    let mut tasks = Vec::new();
    for op in ops {
        match op {
            Op::Open(id) => {
                let Some((_, res)) = wanted.iter().find(|(w, _)| *w == id) else { continue };
                if let Some(task) = open(r, &id, res) {
                    tasks.push(task);
                }
            }
            Op::Close(id) => {
                if let Some(l) = r.live.get_mut(&id) {
                    l.plan.closing = true;
                    trace("close", &id.name, || serde_json::Value::Null);
                    tasks.push(window::close(l.window));
                }
            }
            change => {
                let id = match &change {
                    Op::Layout(id)
                    | Op::Layer(id)
                    | Op::Margin(id)
                    | Op::Zone(id)
                    | Op::Keyboard(id)
                    | Op::Reposition(id) => id.clone(),
                    Op::Open(_) | Op::Close(_) => unreachable!("handled above"),
                };
                let (Some((_, res)), Some(l)) = (wanted.iter().find(|(w, _)| *w == id), r.live.get_mut(&id)) else {
                    continue;
                };
                let window = l.window;
                let action = match (&change, &res.role) {
                    (Op::Layout(_), Role::Layer(p)) => {
                        ExWlShellCustomAction::LayoutChange { anchor: anchor_of(p.edges), size: layer_size(p) }
                    }
                    (Op::Layer(_), Role::Layer(p)) => ExWlShellCustomAction::LayerChange(layer_of(p.layer)),
                    (Op::Margin(_), Role::Layer(p)) => ExWlShellCustomAction::MarginChange(margin_of(p)),
                    (Op::Zone(_), Role::Layer(p)) => ExWlShellCustomAction::ExclusiveZoneChange(p.zone),
                    (Op::Keyboard(_), Role::Layer(p)) => {
                        ExWlShellCustomAction::KeyboardInteractivityChange(keyboard_of(p.keyboard))
                    }
                    (Op::Reposition(_), Role::Popup(p)) => {
                        let Some(parent) = r.live.get(&p.parent).map(|l| l.window) else { continue };
                        ExWlShellCustomAction::PopUpReposition { settings: popup_settings(parent, p) }
                    }
                    _ => continue,
                };
                if let Some(l) = r.live.get_mut(&id) {
                    l.plan.applied = res.clone();
                }
                trace("change", &id.name, || serde_json::json!(format!("{change:?}")));
                tasks.push(Task::done(Msg::Wl(ExWlShellCustomActionWithId::new(Some(window), action))));
            }
        }
    }
    r.specs = specs;
    r.sync_mapped();

    // the lock follows `locked()`
    let want_lock = r.shell.locked();
    if want_lock != r.lock_asked {
        r.lock_asked = want_lock;
        let action = if want_lock {
            r.core.lock = LockState::Locking;
            trace("lock", "lock", || serde_json::Value::Null);
            ExWlShellCustomAction::Lock
        } else {
            r.core.lock = LockState::Unlocked;
            r.locks.clear();
            trace("unlock", "lock", || serde_json::Value::Null);
            ExWlShellCustomAction::UnLock
        };
        tasks.push(Task::done(Msg::Wl(ExWlShellCustomActionWithId::new(None, action))));
    }
    Task::batch(tasks)
}

fn open<S: Shell>(r: &mut Runtime<S>, id: &SurfaceId, res: &Resolved) -> Option<Task<Msg<S::Message>>> {
    let window = window::Id::unique();
    let action = match &res.role {
        Role::Layer(p) => ExWlShellCustomAction::NewLayerShell {
            settings: NewLayerShellSettings {
                size: layer_size(p),
                layer: layer_of(p.layer),
                anchor: anchor_of(p.edges),
                exclusive_zone: Some(p.zone),
                margin: Some(margin_of(p)),
                keyboard_interactivity: keyboard_of(p.keyboard),
                output_option: match res.output {
                    Some(o) => OutputOption::GlobalName(o.0),
                    None => OutputOption::Active,
                },
                events_transparent: res.click_through,
                namespace: Some(res.namespace.clone()),
                blur_option: BlurOption::None,
            },
            id: window,
        },
        Role::Popup(p) => {
            let parent = r.live.get(&p.parent).map(|l| l.window)?;
            ExWlShellCustomAction::NewPopUp { settings: popup_settings(parent, p), id: window }
        }
    };
    trace("open", &id.name, || serde_json::json!(format!("{:?}", res.role)));
    r.live.insert(
        id.clone(),
        LiveSurface {
            window,
            plan: Live { applied: res.clone(), closing: false },
            mapped: false,
            size: None,
            output: res.output,
        },
    );
    Some(Task::done(Msg::Wl(ExWlShellCustomActionWithId::new(None, action))))
}

fn layer_size(p: &LayerProps) -> LayerSize {
    let ext = |v: Option<u32>| match v {
        Some(px) => LsExtent::px(px.max(1)),
        None => LsExtent::Fill,
    };
    LayerSize { width: ext(p.width), height: ext(p.height) }
}

fn anchor_of(e: Edges) -> Anchor {
    let mut a = Anchor::empty();
    if e.contains(Edges::TOP) {
        a |= Anchor::Top;
    }
    if e.contains(Edges::BOTTOM) {
        a |= Anchor::Bottom;
    }
    if e.contains(Edges::LEFT) {
        a |= Anchor::Left;
    }
    if e.contains(Edges::RIGHT) {
        a |= Anchor::Right;
    }
    a
}

fn layer_of(l: Layer) -> LsLayer {
    match l {
        Layer::Background => LsLayer::Background,
        Layer::Bottom => LsLayer::Bottom,
        Layer::Top => LsLayer::Top,
        Layer::Overlay => LsLayer::Overlay,
    }
}

fn keyboard_of(k: Keyboard) -> KeyboardInteractivity {
    match k {
        Keyboard::None => KeyboardInteractivity::None,
        Keyboard::OnDemand => KeyboardInteractivity::OnDemand,
        Keyboard::Exclusive => KeyboardInteractivity::Exclusive,
    }
}

fn margin_of(p: &LayerProps) -> Margin {
    let [top, right, bottom, left] = p.margin;
    Margin { top, right, bottom, left }
}

/// A popup `space-xs` off its anchor, on the side `placement` says.
fn popup_settings(parent: window::Id, p: &PopupProps) -> IcedNewPopupSettings {
    use iced_exwlshell::reexport::PopupConstraintAdjustment as Adjust;
    let t = theme::tokens();
    let gap = t.size.space_xs.round() as i32;
    let [x, y, w, h] = p.anchor;
    // the anchor rectangle grows by the gap on the popup's side, so the
    // popup lands `space-xs` away
    let (anchor, gravity, rect) = match p.placement {
        Placement::Below => (PopupAnchor::BottomLeft, PopupGravity::BottomRight, [x, y, w, h + gap]),
        Placement::BelowEnd => (PopupAnchor::BottomRight, PopupGravity::BottomLeft, [x, y, w, h + gap]),
        Placement::BelowCenter => (PopupAnchor::Bottom, PopupGravity::Bottom, [x, y, w, h + gap]),
        Placement::Above => (PopupAnchor::TopLeft, PopupGravity::TopRight, [x, y - gap, w, h + gap]),
        Placement::AboveEnd => (PopupAnchor::TopRight, PopupGravity::TopLeft, [x, y - gap, w, h + gap]),
        Placement::AboveCenter => (PopupAnchor::Top, PopupGravity::Top, [x, y - gap, w, h + gap]),
        // the flyout's first row level with the row that opened it: the
        // card's padding and border above (`TrayMenu.qml`'s `ry - spaceXs - border`)
        Placement::Beside => {
            let up = (t.size.space_xs + t.shape.border_1).round() as i32;
            (PopupAnchor::TopRight, PopupGravity::BottomRight, [x, y - up, w + gap, h])
        }
    };
    let adjust = match p.placement {
        // to the left when the right has no room; slid, never flipped, vertically
        Placement::Beside => Adjust::FlipX | Adjust::SlideX | Adjust::SlideY,
        _ => Adjust::FlipX | Adjust::FlipY | Adjust::SlideX | Adjust::SlideY,
    };
    IcedNewPopupSettings::new(
        parent,
        PixelSize::px(p.size.0.max(1), p.size.1.max(1)),
        Position::new(rect[0], rect[1]),
        PixelSize::px(rect[2].max(1) as u32, rect[3].max(1) as u32),
    )
    .anchor(anchor)
    .gravity(gravity)
    .constraint_adjustment(adjust)
    .grab(p.grab)
}

// ---------------------------------------------------------------------------
// View and subscriptions
// ---------------------------------------------------------------------------

fn view<S: Shell>(r: &Runtime<S>, id: window::Id) -> Element<'_, Msg<S::Message>> {
    let inner: Element<'_, S::Message> = if let Some(out) = r.locks.get(&id) {
        let output = out.and_then(|o| r.core.output(o));
        as_surface(id, || r.shell.view_lock(&r.core, output))
    } else if let Some(sid) = r.id_of(id) {
        if sid.name == tooltip::SURFACE {
            // the runtime's own surface: the tooltip card
            match tooltip::shown() {
                Some(t) => Element::from(t.tip),
                None => crate::widget::space().into(),
            }
        } else {
            as_surface(id, || r.shell.view(&r.core, sid))
        }
    } else {
        crate::widget::space().into()
    };
    root(crate::focus::scope(inner.map(Msg::App)), Msg::Anchors, Msg::Ime, id).into()
}

fn subscription<S: Shell>(r: &Runtime<S>) -> Subscription<Msg<S::Message>> {
    let mut subs = vec![
        r.shell.subscription().map(Msg::App),
        r.shell_events.listen().map(Msg::Shell),
        Subscription::run(theme_stream).map(Msg::Theme),
        window::events().filter_map(|(id, e)| match e {
            window::Event::Opened { size, .. } => Some(Msg::Opened(id, size)),
            window::Event::Closed => Some(Msg::Closed(id)),
            window::Event::Resized(size) => Some(Msg::Resized(id, size)),
            window::Event::Unfocused => Some(Msg::Unfocused(id)),
            _ => None,
        }),
        iced::event::listen_with(|event, status, window| match event {
            Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
                Some(Msg::Key(window, key, modifiers, status == iced::event::Status::Captured))
            }
            _ => None,
        }),
    ];
    if grab::started() {
        subs.push(Subscription::run(grab::cleared).map(Msg::GrabCleared));
    }
    Subscription::batch(subs)
}

/// `theme-tokens.json`, watched (as the app runtime does); a pinned scheme
/// (`LIBEWE_SCHEME`) is not.
fn theme_stream() -> impl iced::futures::Stream<Item = Arc<ewe_tokens::Tokens>> {
    use iced::futures::SinkExt;
    iced::stream::channel(4, async |mut out: iced::futures::channel::mpsc::Sender<Arc<ewe_tokens::Tokens>>| {
        if std::env::var_os("LIBEWE_SCHEME").is_some() {
            return std::future::pending().await;
        }
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let _watch = ewe_tokens::watch(ewe_tokens::tokens_path(), move |t| {
            let _ = tx.send(t.unwrap_or_else(|| ewe_tokens::Tokens::ewe_dark().clone()));
        });
        if _watch.is_none() {
            return std::future::pending().await;
        }
        while let Some(t) = rx.recv().await {
            if out.send(Arc::new(t)).await.is_err() {
                break;
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced_exwlshell::reexport::{PopupConstraintAdjustment as Adjust, PopupPlacement};

    fn props(placement: Placement, grab: bool) -> PopupProps {
        PopupProps { parent: SurfaceId::new("bar"), anchor: [100, 4, 32, 32], size: (200, 120), placement, grab }
    }

    fn anchored(s: &IcedNewPopupSettings) -> ([i32; 2], [u32; 2]) {
        match s.placement {
            PopupPlacement::Anchored { position, size } => {
                ([position.x, position.y], [size.width.get(), size.height.get()])
            }
            PopupPlacement::Position(p) => ([p.x, p.y], [0, 0]),
        }
    }

    #[test]
    fn a_popup_lands_a_gap_off_its_anchor_on_the_side_its_placement_says() {
        theme::set(ewe_tokens::Tokens::ewe_dark().clone());
        let t = theme::tokens();
        let gap = t.size.space_xs.round() as i32;
        let w = window::Id::unique();
        let below = popup_settings(w, &props(Placement::BelowCenter, true));
        assert_eq!((below.anchor, below.gravity), (PopupAnchor::Bottom, PopupGravity::Bottom));
        assert_eq!(anchored(&below), ([100, 4], [32, (32 + gap) as u32]), "the gap under the anchor");
        assert!(below.grab);
        let above = popup_settings(w, &props(Placement::AboveCenter, false));
        assert_eq!((above.anchor, above.gravity), (PopupAnchor::Top, PopupGravity::Top));
        assert_eq!(anchored(&above), ([100, 4 - gap], [32, (32 + gap) as u32]), "the gap over the anchor");
        assert!(!above.grab, "a tooltip takes no grab");
        let beside = popup_settings(w, &props(Placement::Beside, true));
        let up = (t.size.space_xs + t.shape.border_1).round() as i32;
        assert_eq!((beside.anchor, beside.gravity), (PopupAnchor::TopRight, PopupGravity::BottomRight));
        assert_eq!(
            anchored(&beside),
            ([100, 4 - up], [(32 + gap) as u32, 32]),
            "level with the row, a gap to the right"
        );
        assert_eq!(
            beside.constraint_adjustment,
            Adjust::FlipX | Adjust::SlideX | Adjust::SlideY,
            "never flipped above"
        );
        let plain = popup_settings(w, &props(Placement::Below, true));
        assert_eq!(plain.constraint_adjustment, Adjust::FlipX | Adjust::FlipY | Adjust::SlideX | Adjust::SlideY);
    }
}
