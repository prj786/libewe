//! What the private-bus tests share: the guard, fake services, and a
//! recorder of the models a watcher sent.
#![allow(dead_code)]

use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// True on a private bus (`EWE_SYSTEM_PRIVATE_BUS=1 dbus-run-session -- …`).
/// Anything else is skipped: these tests own well-known names (UPower,
/// NetworkManager, logind, BlueZ, the notification server) and must never
/// do that on the person's own buses.
pub fn private_bus() -> bool {
    if std::env::var_os("EWE_SYSTEM_PRIVATE_BUS").is_none() {
        eprintln!("skipped: not on a private bus (EWE_SYSTEM_PRIVATE_BUS=1 dbus-run-session -- …)");
        return false;
    }
    true
}

/// A fake service owning `name` on the (private) session bus, with the
/// objects `build` adds. Dropping the connection gives the name back.
pub fn serve(
    name: &str,
    build: impl FnOnce(
        zbus::blocking::connection::Builder<'static>,
    ) -> zbus::Result<zbus::blocking::connection::Builder<'static>>,
) -> zbus::blocking::Connection {
    let b = zbus::blocking::connection::Builder::session().expect("session bus");
    build(b).expect("objects").name(name.to_owned()).expect("name").build().expect("fake service")
}

/// Every model a watcher sent, in order.
pub struct Seen<M> {
    inner: Arc<(Mutex<Vec<M>>, Condvar)>,
}

impl<M> Clone for Seen<M> {
    fn clone(&self) -> Self {
        Seen { inner: self.inner.clone() }
    }
}

impl<M: Clone + std::fmt::Debug> Seen<M> {
    pub fn new() -> Self {
        Seen { inner: Arc::new((Mutex::new(Vec::new()), Condvar::new())) }
    }

    pub fn push(&self, m: M) {
        self.inner.0.lock().unwrap().push(m);
        self.inner.1.notify_all();
    }

    /// The first model (from now back to the start) that satisfies `ok`,
    /// waiting up to 10 s for it; panics with everything seen otherwise.
    pub fn wait_for(&self, ok: impl Fn(&M) -> bool) -> M {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut all = self.inner.0.lock().unwrap();
        loop {
            if let Some(m) = all.iter().rev().find(|m| ok(m)) {
                return m.clone();
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                panic!("never seen; got {:#?}", *all);
            }
            all = self.inner.1.wait_timeout(all, left).unwrap().0;
        }
    }

    pub fn all(&self) -> Vec<M> {
        self.inner.0.lock().unwrap().clone()
    }
}
