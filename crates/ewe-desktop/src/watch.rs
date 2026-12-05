//! Follow one file while an app runs: the lesson `ewe-tokens/src/watch.rs`
//! learned, shared.
//!
//! Writers replace files atomically (a temp file renamed over the old one), so
//! the file itself is a moving target: its *directory* is watched and only
//! events naming the file count. A change arrives as a burst of events; one
//! callback happens [`SETTLE`] after the last of them. notify's inotify mask
//! includes OPEN and CLOSE_NOWRITE, so our own read of the file is an event too
//! — unfiltered, every read asks for the next one (ewe Files re-themed five
//! times a second until ewe-app-core learned this): access events are dropped.

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use notify::{RecursiveMode, Watcher};

/// How long the directory must be quiet before the file is read.
pub const SETTLE: Duration = Duration::from_millis(200);

/// A running watch; dropping it stops the thread.
pub struct Watch {
    _watcher: notify::RecommendedWatcher,
    stop: mpsc::Sender<()>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.stop.send(());
    }
}

impl std::fmt::Debug for Watch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Watch")
    }
}

/// Call `on_change` (on the watch's own thread) after `path` changed and the
/// directory settled. `None` when the directory does not exist or cannot be
/// watched.
pub(crate) fn watch_file<F>(path: PathBuf, settle: Duration, on_change: F) -> Option<Watch>
where
    F: FnMut() + Send + 'static,
{
    let dir = path.parent()?.to_path_buf();
    if !dir.is_dir() {
        return None;
    }
    let file_name: OsString = path.file_name()?.to_os_string();
    let (tx, rx) = mpsc::channel::<()>();
    let (stop_tx, stop_rx) = mpsc::channel::<()>();
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        let Ok(event) = res else { return };
        if matches!(event.kind, notify::EventKind::Access(_)) {
            return;
        }
        let ours = event.paths.is_empty() || event.paths.iter().any(|p| p.file_name() == Some(file_name.as_os_str()));
        if ours {
            let _ = tx.send(());
        }
    })
    .ok()?;
    watcher.watch(&dir, RecursiveMode::NonRecursive).ok()?;
    let mut on_change = on_change;
    std::thread::Builder::new()
        .name("ewe-desktop-watch".into())
        .spawn(move || {
            loop {
                if rx.recv().is_err() {
                    return;
                }
                loop {
                    if stop_rx.try_recv().is_ok() {
                        return;
                    }
                    match rx.recv_timeout(settle) {
                        Ok(()) => continue,
                        Err(mpsc::RecvTimeoutError::Timeout) => break,
                        Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    }
                }
                if stop_rx.try_recv().is_ok() {
                    return;
                }
                on_change();
            }
        })
        .ok()?;
    Some(Watch { _watcher: watcher, stop: stop_tx })
}
