//! Run blocking work (a subprocess, a file walk) off the caller's thread and
//! await it from any executor — iced's tokio, zbus's async-io or a plain
//! `block_on`. One short-lived thread per call; nothing here needs a runtime.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

struct Slot<T> {
    value: Option<T>,
    waker: Option<Waker>,
    gone: bool,
}

/// The future [`unblock`] returns.
pub struct Unblock<T> {
    slot: Arc<Mutex<Slot<T>>>,
}

impl<T> Future for Unblock<T> {
    type Output = T;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<T> {
        let mut slot = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(v) = slot.value.take() {
            return Poll::Ready(v);
        }
        if slot.gone {
            // the worker panicked: there is nothing to wait for
            panic!("ewe-desktop: a background task panicked");
        }
        slot.waker = Some(cx.waker().clone());
        Poll::Pending
    }
}

struct Finish<T> {
    slot: Arc<Mutex<Slot<T>>>,
}

impl<T> Drop for Finish<T> {
    fn drop(&mut self) {
        let mut slot = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        slot.gone = slot.value.is_none();
        if let Some(w) = slot.waker.take() {
            w.wake();
        }
    }
}

/// Run `f` on its own thread; the returned future resolves to its result.
pub fn unblock<T, F>(f: F) -> Unblock<T>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    let slot = Arc::new(Mutex::new(Slot { value: None, waker: None, gone: false }));
    let finish = Finish { slot: slot.clone() };
    let spawned = std::thread::Builder::new().name("ewe-desktop-unblock".into()).spawn(move || {
        let v = f();
        finish.slot.lock().unwrap_or_else(|e| e.into_inner()).value = Some(v);
        drop(finish);
    });
    if let Err(e) = spawned {
        // no thread to be had: say so rather than hang
        panic!("ewe-desktop: cannot start a thread: {e}");
    }
    Unblock { slot }
}

#[cfg(test)]
pub(crate) fn block_on<F: Future>(fut: F) -> F::Output {
    use std::task::Wake;
    struct Thread(std::thread::Thread);
    impl Wake for Thread {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Waker::from(Arc::new(Thread(std::thread::current())));
    let mut cx = Context::from_waker(&waker);
    let mut fut = std::pin::pin!(fut);
    loop {
        if let Poll::Ready(v) = fut.as_mut().poll(&mut cx) {
            return v;
        }
        std::thread::park();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_with_the_value() {
        let v = block_on(unblock(|| {
            std::thread::sleep(std::time::Duration::from_millis(20));
            41 + 1
        }));
        assert_eq!(v, 42);
    }
}
