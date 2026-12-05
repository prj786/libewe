//! Following `theme-tokens.json` while an app runs.
//!
//! `ewe-theme build` writes a temp file and renames it over the old one, so the
//! file itself is a moving target: the *directory* is watched. A change arrives
//! as a burst of events; one read happens 200 ms after the last of them.
//!
//! notify's inotify mask includes OPEN and CLOSE_NOWRITE, so our own read of the
//! file is an event too. Unfiltered, every read asks for the next one (ewe Files
//! re-themed five times a second until ewe-app-core learned this) — access
//! events are dropped.

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use notify::{RecursiveMode, Watcher};

use crate::Tokens;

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

/// Watch the token file at `path` and call `on_change` with the new tokens
/// (`None` when the file went away or stopped being a v3 token file).
/// Returns `None` when the directory does not exist or cannot be watched.
pub fn watch<F>(path: PathBuf, on_change: F) -> Option<Watch>
where
    F: Fn(Option<Tokens>) + Send + 'static,
{
    let dir = path.parent()?.to_path_buf();
    if !dir.is_dir() {
        return None;
    }
    let file_name = path.file_name()?.to_os_string();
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
    std::thread::Builder::new()
        .name("ewe-tokens-watch".into())
        .spawn(move || {
            loop {
                if rx.recv().is_err() {
                    return;
                }
                loop {
                    if stop_rx.try_recv().is_ok() {
                        return;
                    }
                    match rx.recv_timeout(SETTLE) {
                        Ok(()) => continue,
                        Err(mpsc::RecvTimeoutError::Timeout) => break,
                        Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    }
                }
                if stop_rx.try_recv().is_ok() {
                    return;
                }
                on_change(Tokens::read(&path));
            }
        })
        .ok()?;
    Some(Watch { _watcher: watcher, stop: stop_tx })
}
