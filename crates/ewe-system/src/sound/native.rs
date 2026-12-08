//! The graph from libpipewire itself (feature `pipewire`, pipewire-rs 0.10):
//! the registry, a proxy per node, link, client and the `default` metadata,
//! and each node's `Props` param (volume, mute) by subscription. Everything
//! arrives as PipeWire's own events on one main loop on the watcher's
//! thread; nothing polls.
//!
//! A batch of events is published once: after each change the loop asks
//! the server for a `sync`, and the graph goes out when the matching `done`
//! arrives with nothing new in between (a bound object's first info comes
//! after the sync that saw it, so the first graph is complete).
//!
//! Its bindgen build needs libclang; without it, the default `pw-dump`
//! backend does the same job.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::os::fd::{AsRawFd, RawFd};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use pipewire as pw;
use pw::link::{Link as PwLink, LinkState};
use pw::metadata::Metadata;
use pw::node::{Node as PwNode, NodeState};
use pw::spa;
use pw::spa::param::ParamType;
use pw::spa::pod::deserialize::PodDeserializer;
use pw::spa::pod::{Pod, Value, ValueArray};
use pw::types::ObjectType;

use super::graph::{Graph, Link, Node, cubic};
use crate::{Error, Watch, rt};

/// `SPA_PROP_volume`, `SPA_PROP_mute`, `SPA_PROP_channelVolumes`
/// (`spa/param/props.h`).
const PROP_VOLUME: u32 = 0x10003;
const PROP_MUTE: u32 = 0x10004;
const PROP_CHANNEL_VOLUMES: u32 = 0x10008;

/// A borrowed fd for the loop to watch (the stop signal).
struct Fd(RawFd);

impl AsRawFd for Fd {
    fn as_raw_fd(&self) -> RawFd {
        self.0
    }
}

pub(crate) fn start(publish: impl Fn(Graph) + Send + 'static) -> Watch {
    let publish: Arc<dyn Fn(Graph) + Send + Sync> = {
        let p = std::sync::Mutex::new(publish);
        Arc::new(move |g| (p.lock().unwrap_or_else(|e| e.into_inner()))(g))
    };
    rt::spawn("pipewire", move |stop| {
        let mut backoff = Duration::from_secs(1);
        loop {
            let ran = run_once(&stop, publish.clone());
            if stop.is_set() {
                return;
            }
            publish(Graph::default());
            if ran {
                backoff = Duration::from_secs(1);
            }
            if stop.sleep(backoff) {
                return;
            }
            backoff = (backoff * 2).min(Duration::from_secs(30));
        }
    })
}

#[derive(Default)]
struct State {
    graph: Graph,
    /// Proxies and their listeners, kept alive by global id.
    held: HashMap<u32, Vec<Box<dyn Any>>>,
    /// A sync we wait for.
    pending: Option<spa::utils::result::AsyncSeq>,
    /// Something changed since that sync was asked for.
    changed_since: bool,
    /// Syncs in a row that saw changes (a stream of changes still publishes).
    rounds: u32,
    published: bool,
}

fn node_state(s: &NodeState<'_>) -> &'static str {
    match s {
        NodeState::Running => "running",
        NodeState::Idle => "idle",
        NodeState::Suspended => "suspended",
        NodeState::Creating => "creating",
        NodeState::Error(_) => "error",
    }
}

fn link_state(s: &LinkState<'_>) -> &'static str {
    match s {
        LinkState::Active => "active",
        LinkState::Paused => "paused",
        LinkState::Allocating => "allocating",
        LinkState::Negotiating => "negotiating",
        LinkState::Init => "init",
        LinkState::Unlinked => "unlinked",
        LinkState::Error(_) => "error",
    }
}

/// Volume (cubic) and mute from a node's `Props` param.
fn props_param(pod: &Pod) -> (Option<f32>, Option<bool>) {
    let Ok((_, Value::Object(obj))) = PodDeserializer::deserialize_any_from(pod.as_bytes()) else {
        return (None, None);
    };
    let mut volume = None;
    let mut master = None;
    let mut mute = None;
    for p in obj.properties {
        match (p.key, p.value) {
            (PROP_CHANNEL_VOLUMES, Value::ValueArray(ValueArray::Float(v))) => volume = cubic(&v),
            (PROP_VOLUME, Value::Float(f)) => master = cubic(&[f]),
            (PROP_MUTE, Value::Bool(b)) => mute = Some(b),
            _ => {}
        }
    }
    (volume.or(master), mute)
}

/// One connection, until it ends or the watcher stops. True: it published.
fn run_once(stop: &rt::Stop, publish: Arc<dyn Fn(Graph) + Send + Sync>) -> bool {
    pw::init();
    let Ok(main_loop) = pw::main_loop::MainLoopRc::new(None) else { return false };
    let Ok(context) = pw::context::ContextRc::new(&main_loop, None) else { return false };
    let Ok(core) = context.connect_rc(None) else { return false };
    let Ok(registry) = core.get_registry_rc() else { return false };

    let state =
        Rc::new(RefCell::new(State { graph: Graph { available: true, ..Graph::default() }, ..State::default() }));

    // the stop signal ends the loop
    let weak = main_loop.downgrade();
    let _stop = main_loop.loop_().add_io(Fd(stop.fd().as_raw_fd()), spa::support::system::IoFlags::IN, move |_| {
        if let Some(l) = weak.upgrade() {
            l.quit();
        }
    });

    // something changed: ask for a sync (one at a time)
    let schedule: Rc<dyn Fn()> = {
        let (state, core) = (state.clone(), core.clone());
        Rc::new(move || {
            let mut s = state.borrow_mut();
            if s.pending.is_some() {
                s.changed_since = true;
                return;
            }
            s.changed_since = false;
            s.pending = core.sync(0).ok();
        })
    };

    let weak = main_loop.downgrade();
    let _core_listener = core
        .add_listener_local()
        .done({
            let (state, core, publish) = (state.clone(), core.clone(), publish.clone());
            move |id, seq| {
                let mut s = state.borrow_mut();
                if id != pw::core::PW_ID_CORE || s.pending != Some(seq) {
                    return;
                }
                if s.changed_since && s.rounds < 3 {
                    s.rounds += 1;
                    s.changed_since = false;
                    s.pending = core.sync(0).ok();
                    return;
                }
                s.pending = None;
                s.rounds = 0;
                s.changed_since = false;
                s.published = true;
                let g = s.graph.clone();
                drop(s);
                publish(g);
            }
        })
        .error(move |id, _seq, _res, _message| {
            // the connection to PipeWire is gone
            if id == pw::core::PW_ID_CORE
                && let Some(l) = weak.upgrade()
            {
                l.quit();
            }
        })
        .register();

    let reg_weak = registry.downgrade();
    let _registry_listener = registry
        .add_listener_local()
        .global({
            let (state, schedule) = (state.clone(), schedule.clone());
            move |obj| {
                let Some(reg) = reg_weak.upgrade() else { return };
                let id = obj.id;
                let mut held: Vec<Box<dyn Any>> = Vec::new();
                match obj.type_ {
                    ObjectType::Node => {
                        let Ok(node) = reg.bind::<PwNode, _>(obj) else { return };
                        let (st, sc) = (state.clone(), schedule.clone());
                        let (st2, sc2) = (state.clone(), schedule.clone());
                        let listener = node
                            .add_listener_local()
                            .info(move |info| {
                                {
                                    let mut s = st.borrow_mut();
                                    let n = s.graph.nodes.entry(id).or_insert_with(|| Node { id, ..Node::default() });
                                    if let Some(p) = info.props() {
                                        n.props = p.iter().map(|(k, v)| (k.to_owned(), v.to_owned())).collect();
                                    }
                                    n.state = Some(node_state(&info.state()).to_owned());
                                }
                                sc();
                            })
                            .param(move |_seq, kind, _index, _next, pod| {
                                if kind != ParamType::Props {
                                    return;
                                }
                                let Some(pod) = pod else { return };
                                let (volume, mute) = props_param(pod);
                                {
                                    let mut s = st2.borrow_mut();
                                    let n = s.graph.nodes.entry(id).or_insert_with(|| Node { id, ..Node::default() });
                                    if volume.is_some() {
                                        n.volume = volume;
                                    }
                                    if mute.is_some() {
                                        n.muted = mute;
                                    }
                                }
                                sc2();
                            })
                            .register();
                        node.subscribe_params(&[ParamType::Props]);
                        held.push(Box::new(node));
                        held.push(Box::new(listener));
                    }
                    ObjectType::Link => {
                        let Ok(link) = reg.bind::<PwLink, _>(obj) else { return };
                        let (st, sc) = (state.clone(), schedule.clone());
                        let listener = link
                            .add_listener_local()
                            .info(move |info| {
                                st.borrow_mut().graph.links.insert(
                                    id,
                                    Link {
                                        id,
                                        output: info.output_node_id(),
                                        input: info.input_node_id(),
                                        state: Some(link_state(&info.state()).to_owned()),
                                    },
                                );
                                sc();
                            })
                            .register();
                        held.push(Box::new(link));
                        held.push(Box::new(listener));
                    }
                    ObjectType::Client => {
                        // the client's global props carry application.*
                        if let Some(p) = obj.props {
                            state
                                .borrow_mut()
                                .graph
                                .clients
                                .insert(id, p.iter().map(|(k, v)| (k.to_owned(), v.to_owned())).collect());
                            schedule();
                        }
                        return;
                    }
                    ObjectType::Metadata => {
                        if obj.props.and_then(|p| p.get("metadata.name")) != Some("default") {
                            return;
                        }
                        let Ok(meta) = reg.bind::<Metadata, _>(obj) else { return };
                        state.borrow_mut().graph.default_meta = Some(id);
                        let (st, sc) = (state.clone(), schedule.clone());
                        let listener = meta
                            .add_listener_local()
                            .property(move |subject, key, _type, value| {
                                if subject == 0 {
                                    match key {
                                        Some(k) => st.borrow_mut().graph.set_default_meta(k, value),
                                        // all keys cleared
                                        None => {
                                            let mut s = st.borrow_mut();
                                            s.graph.default_sink = None;
                                            s.graph.default_source = None;
                                        }
                                    }
                                    sc();
                                }
                                0
                            })
                            .register();
                        held.push(Box::new(meta));
                        held.push(Box::new(listener));
                    }
                    _ => return,
                }
                state.borrow_mut().held.insert(id, held);
            }
        })
        .global_remove({
            let (state, schedule) = (state.clone(), schedule.clone());
            move |id| {
                let gone = {
                    let mut s = state.borrow_mut();
                    s.graph.remove(id);
                    s.held.remove(&id)
                };
                drop(gone);
                schedule();
            }
        })
        .register();

    // the first sync: the globals as they are now
    schedule();
    main_loop.run();
    let published = state.borrow().published;
    // listeners before proxies, proxies before the core
    state.borrow_mut().held.clear();
    published
}

// ---- actions ------------------------------------------------------------------

fn pw_err(e: pw::Error) -> Error {
    Error::unavailable(format!("PipeWire: {e}"))
}

/// Runs the loop until the server has handled everything sent so far
/// (3 s at most).
fn roundtrip(core: &pw::core::CoreRc, main_loop: &pw::main_loop::MainLoopRc) -> Result<(), Error> {
    let done = Rc::new(Cell::new(false));
    let pending = core.sync(0).map_err(pw_err)?;
    let (d, weak) = (done.clone(), main_loop.downgrade());
    let _listener = core
        .add_listener_local()
        .done(move |id, seq| {
            if id == pw::core::PW_ID_CORE && seq == pending {
                d.set(true);
                if let Some(l) = weak.upgrade() {
                    l.quit();
                }
            }
        })
        .register();
    let weak = main_loop.downgrade();
    let timer = main_loop.loop_().add_timer(move |_| {
        if let Some(l) = weak.upgrade() {
            l.quit();
        }
    });
    let _ = timer.update_timer(Some(Duration::from_secs(3)), None);
    main_loop.run();
    if done.get() { Ok(()) } else { Err(Error::failed("pipewire", "PipeWire did not answer")) }
}

/// Sets a property on the `default` metadata (a default device, a stream's
/// target).
pub(crate) fn set_metadata(subject: u32, key: &str, type_: Option<&str>, value: Option<&str>) -> Result<(), Error> {
    pw::init();
    let main_loop = pw::main_loop::MainLoopRc::new(None).map_err(pw_err)?;
    let context = pw::context::ContextRc::new(&main_loop, None).map_err(pw_err)?;
    let core = context.connect_rc(None).map_err(pw_err)?;
    let registry = core.get_registry_rc().map_err(pw_err)?;
    let found: Rc<RefCell<Option<Metadata>>> = Rc::new(RefCell::new(None));
    let (f, reg_weak) = (found.clone(), registry.downgrade());
    let _listener = registry
        .add_listener_local()
        .global(move |obj| {
            if obj.type_ == ObjectType::Metadata
                && obj.props.and_then(|p| p.get("metadata.name")) == Some("default")
                && let Some(reg) = reg_weak.upgrade()
                && let Ok(m) = reg.bind::<Metadata, _>(obj)
            {
                *f.borrow_mut() = Some(m);
            }
        })
        .register();
    roundtrip(&core, &main_loop)?;
    let meta =
        found.borrow_mut().take().ok_or_else(|| Error::unavailable("no default metadata (is WirePlumber running?)"))?;
    meta.set_property(subject, key, type_, value);
    roundtrip(&core, &main_loop)
}

/// Destroys globals (stream nodes) through the registry.
pub(crate) fn destroy(ids: &[u32]) -> Result<(), Error> {
    pw::init();
    let main_loop = pw::main_loop::MainLoopRc::new(None).map_err(pw_err)?;
    let context = pw::context::ContextRc::new(&main_loop, None).map_err(pw_err)?;
    let core = context.connect_rc(None).map_err(pw_err)?;
    let registry = core.get_registry_rc().map_err(pw_err)?;
    for id in ids {
        let _ = registry.destroy_global(*id);
    }
    roundtrip(&core, &main_loop)
}
