//! A running watcher, and the callback it calls.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// A running watcher. Dropping it stops it: [`Watch::stopped`] turns true for
/// the watcher's thread and `on_stop` runs (kill a child process, close a
/// connection, wake a blocked thread). `Send + Sync`: a handle that keeps one
/// can be shared between threads.
pub struct Watch {
    stop: Arc<AtomicBool>,
    on_stop: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl Watch {
    /// A watcher whose thread checks `stop`; `on_stop` runs once on drop.
    pub fn new(stop: Arc<AtomicBool>, on_stop: impl FnOnce() + Send + 'static) -> Self {
        Watch { stop, on_stop: Mutex::new(Some(Box::new(on_stop))) }
    }

    /// Nothing to stop: a source that is not there, or a model sent once.
    pub fn none() -> Self {
        Watch { stop: Arc::new(AtomicBool::new(false)), on_stop: Mutex::new(None) }
    }

    /// The flag the watcher's thread checks.
    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let f = self.on_stop.get_mut().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(f) = f {
            f();
        }
    }
}

impl std::fmt::Debug for Watch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Watch").field("stopped", &self.stopped()).finish()
    }
}

/// The callback a watcher calls with every new model, from its own thread.
pub type Emit<M> = Arc<dyn Fn(M) + Send + Sync>;

/// `emit`, but the same model is never sent twice in a row.
pub fn dedup<M>(emit: impl Fn(M) + Send + Sync + 'static) -> Emit<M>
where
    M: PartialEq + Clone + Send + 'static,
{
    let last: Mutex<Option<M>> = Mutex::new(None);
    Arc::new(move |m: M| {
        let mut l = last.lock().unwrap_or_else(|e| e.into_inner());
        if l.as_ref() != Some(&m) {
            *l = Some(m.clone());
            drop(l);
            emit(m);
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dedup_drops_repeats_only() {
        let got = Arc::new(Mutex::new(Vec::new()));
        let g = got.clone();
        let e = dedup(move |n: u32| g.lock().unwrap().push(n));
        for n in [1, 1, 2, 2, 1] {
            e(n);
        }
        assert_eq!(*got.lock().unwrap(), vec![1, 2, 1]);
    }

    #[test]
    fn a_watch_can_be_shared_between_threads() {
        fn shared<T: Send + Sync>() {}
        shared::<Watch>();
    }

    #[test]
    fn drop_stops_and_runs_on_stop_once() {
        let ran = Arc::new(AtomicBool::new(false));
        let r = ran.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let w = Watch::new(stop.clone(), move || r.store(true, Ordering::SeqCst));
        assert!(!w.stopped());
        drop(w);
        assert!(stop.load(Ordering::SeqCst) && ran.load(Ordering::SeqCst));
    }
}
