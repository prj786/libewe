//! One graph source per process, shared by every sound and privacy watcher
//! and the follow-the-headset actor: the first subscriber starts it (one
//! `pw-dump --monitor`, or one libpipewire connection), the last one to go
//! stops it.

use std::sync::{Arc, Mutex};

use super::graph::Graph;
use crate::Watch;

type Sub = Arc<dyn Fn(&Graph) + Send + Sync>;

#[derive(Default)]
struct Hub {
    next: u64,
    subs: Vec<(u64, Sub)>,
    source: Option<Watch>,
    /// Bumped on every start: a stopped source's late graphs are dropped.
    generation: u64,
    last: Option<Arc<Graph>>,
}

static HUB: Mutex<Option<Hub>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&mut Hub) -> T) -> T {
    let mut g = HUB.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Hub::default))
}

/// Calls `f` with every new graph (and at once with the current one, when
/// there is one). Dropping the returned watch unsubscribes.
pub(crate) fn subscribe(f: impl Fn(&Graph) + Send + Sync + 'static) -> Watch {
    let f: Sub = Arc::new(f);
    let (id, last, start) = with(|h| {
        h.next += 1;
        h.subs.push((h.next, f.clone()));
        let start = h.source.is_none().then(|| {
            h.generation += 1;
            h.generation
        });
        (h.next, h.last.clone(), start)
    });
    if let Some(g) = last {
        f(&g);
    }
    if let Some(generation) = start {
        let w = super::backend::start_source(move |g| publish(generation, g));
        let spare = with(|h| {
            if h.generation == generation && h.source.is_none() && !h.subs.is_empty() {
                h.source = Some(w);
                None
            } else {
                Some(w)
            }
        });
        drop(spare);
    }
    Watch::new(Arc::new(std::sync::atomic::AtomicBool::new(false)), move || {
        let source = with(|h| {
            h.subs.retain(|(i, _)| *i != id);
            if h.subs.is_empty() {
                h.last = None;
                h.generation += 1;
                h.source.take()
            } else {
                None
            }
        });
        drop(source);
    })
}

/// A new graph from the source: remembered, and handed to every subscriber.
fn publish(generation: u64, g: Graph) {
    let g = Arc::new(g);
    let subs: Vec<Sub> = with(|h| {
        if h.generation != generation {
            return Vec::new();
        }
        h.last = Some(g.clone());
        h.subs.iter().map(|(_, s)| s.clone()).collect()
    });
    for s in subs {
        s(&g);
    }
}
