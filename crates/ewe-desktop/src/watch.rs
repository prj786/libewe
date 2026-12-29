//! Follow one file, or the files in some folders, while an app runs: the
//! lesson `ewe-tokens/src/watch.rs` learned, shared.
//!
//! Writers replace files atomically (a temp file renamed over the old one), so
//! a file itself is a moving target: its *directory* is watched and only
//! events naming the file count. A change arrives as a burst of events; one
//! callback happens [`SETTLE`] after the last of them.
//!
//! inotify directly, with the events that mean a change and nothing else
//! ([`changes`]): never OPEN, ACCESS or CLOSE_NOWRITE. notify's watcher asks
//! for OPEN on every folder and has no way not to, so any program reading a
//! `.desktop` file or `ewe.conf` woke the watcher — 2–3 times a second on a
//! desktop whose shell re-reads its entries — only for the event to be
//! dropped (RFC-016 Phase 2's idle check found it).

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use inotify::{EventMask, Inotify, WatchDescriptor, WatchMask, Watches};

/// How long the directory must be quiet before the file is read.
pub const SETTLE: Duration = Duration::from_millis(200);

/// The events that mean something changed: a file written and closed,
/// created, deleted, moved in or out, its attributes; the folder itself
/// deleted or moved.
pub(crate) fn changes() -> WatchMask {
    WatchMask::CLOSE_WRITE
        | WatchMask::CREATE
        | WatchMask::DELETE
        | WatchMask::MOVED_FROM
        | WatchMask::MOVED_TO
        | WatchMask::ATTRIB
        | WatchMask::DELETE_SELF
        | WatchMask::MOVE_SELF
}

/// The folders being watched, by descriptor (an event names its folder by it).
type Folders = Arc<Mutex<HashMap<WatchDescriptor, PathBuf>>>;

/// A running watch; dropping it stops its threads.
pub struct Watch {
    watches: Watches,
    folders: Folders,
    stop: Arc<AtomicBool>,
    settle_stop: mpsc::Sender<()>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.settle_stop.send(());
        // removing the watches queues IN_IGNORED: the blocked reader wakes,
        // sees `stop` and ends (it owns the inotify descriptor)
        let wds: Vec<WatchDescriptor> = self.folders.lock().map(|f| f.keys().cloned().collect()).unwrap_or_default();
        for wd in wds {
            let _ = self.watches.remove(wd);
        }
    }
}

impl std::fmt::Debug for Watch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Watch")
    }
}

/// Watch `dir` (and, `recursive`, every folder under it); `false` when it
/// cannot be watched.
fn add(watches: &mut Watches, folders: &Folders, dir: &Path, recursive: bool) -> bool {
    let Ok(wd) = watches.add(dir, changes()) else { return false };
    if let Ok(mut f) = folders.lock() {
        f.insert(wd, dir.to_path_buf());
    }
    if recursive && let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                add(watches, folders, &e.path(), true);
            }
        }
    }
    true
}

/// The shared machinery: watch `dirs`; `counts(path)` says whether an event
/// about `path` (`None`: the folder itself) is a change; `on_change` runs on
/// the watch's own thread once a burst settled.
fn start<C, F>(dirs: &[PathBuf], recursive: bool, settle: Duration, counts: C, on_change: F) -> Option<Watch>
where
    C: Fn(Option<&Path>) -> bool + Send + 'static,
    F: FnMut() + Send + 'static,
{
    let mut inotify = Inotify::init().ok()?;
    let mut watches = inotify.watches();
    let folders: Folders = Arc::default();
    let mut any = false;
    for d in dirs.iter().filter(|d| d.is_dir()) {
        any |= add(&mut watches, &folders, d, recursive);
    }
    if !any {
        return None;
    }
    let stop = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel::<()>();
    let (settle_stop, settle_rx) = mpsc::channel::<()>();

    // the reader: blocks in read(2) until the kernel has a change for us
    let (r_folders, r_stop, mut r_watches) = (folders.clone(), stop.clone(), watches.clone());
    std::thread::Builder::new()
        .name("ewe-desktop-inotify".into())
        .spawn(move || {
            let mut buf = [0u8; 4096];
            loop {
                let Ok(events) = inotify.read_events_blocking(&mut buf) else { return };
                if r_stop.load(Ordering::SeqCst) {
                    return;
                }
                let mut changed = false;
                let mut new_dirs = Vec::new();
                for ev in events {
                    if ev.mask.contains(EventMask::IGNORED) {
                        if let Ok(mut f) = r_folders.lock() {
                            f.remove(&ev.wd);
                        }
                        continue;
                    }
                    let dir = r_folders.lock().ok().and_then(|f| f.get(&ev.wd).cloned());
                    let path = match (&dir, ev.name) {
                        (Some(d), Some(n)) => Some(d.join(n)),
                        _ => None,
                    };
                    if recursive
                        && ev.mask.contains(EventMask::ISDIR)
                        && ev.mask.intersects(EventMask::CREATE | EventMask::MOVED_TO)
                        && let Some(p) = &path
                    {
                        new_dirs.push(p.clone());
                    }
                    changed |= counts(path.as_deref());
                }
                for d in new_dirs {
                    add(&mut r_watches, &r_folders, &d, true);
                }
                if changed && tx.send(()).is_err() {
                    return;
                }
            }
        })
        .ok()?;

    // the settler: one call after the burst went quiet
    let mut on_change = on_change;
    std::thread::Builder::new()
        .name("ewe-desktop-watch".into())
        .spawn(move || {
            loop {
                if rx.recv().is_err() {
                    return;
                }
                loop {
                    if settle_rx.try_recv().is_ok() {
                        return;
                    }
                    match rx.recv_timeout(settle) {
                        Ok(()) => continue,
                        Err(mpsc::RecvTimeoutError::Timeout) => break,
                        Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    }
                }
                if settle_rx.try_recv().is_ok() {
                    return;
                }
                on_change();
            }
        })
        .ok()?;
    Some(Watch { watches, folders, stop, settle_stop })
}

/// Call `on_change` (on the watch's own thread) after `path` changed and the
/// directory settled. `None` when the directory does not exist or cannot be
/// watched.
pub(crate) fn watch_file<F>(path: PathBuf, settle: Duration, on_change: F) -> Option<Watch>
where
    F: FnMut() + Send + 'static,
{
    let dir = path.parent()?.to_path_buf();
    let file_name: OsString = path.file_name()?.to_os_string();
    let counts = move |p: Option<&Path>| p.is_none_or(|p| p.file_name() == Some(file_name.as_os_str()));
    start(&[dir], false, settle, counts, on_change)
}

/// Call `on_change` (on the watch's own thread) after one of `paths` changed
/// and the burst settled. Only their folders are watched, never what is under
/// them; folders that do not exist are skipped, `None` when none can be watched.
pub(crate) fn watch_files<F>(paths: Vec<PathBuf>, settle: Duration, on_change: F) -> Option<Watch>
where
    F: FnMut() + Send + 'static,
{
    let mut dirs: Vec<PathBuf> = paths.iter().filter_map(|p| p.parent().map(Path::to_path_buf)).collect();
    dirs.sort();
    dirs.dedup();
    let counts = move |p: Option<&Path>| p.is_none_or(|p| paths.iter().any(|w| w == p));
    start(&dirs, false, settle, counts, on_change)
}

/// Call `on_change` (on the watch's own thread) after something in one of
/// `dirs` (and their subfolders) changed that `wanted` says counts, once the
/// burst settled. Folders that do not exist are skipped; `None` when none can
/// be watched.
pub(crate) fn watch_dirs<W, F>(dirs: Vec<PathBuf>, settle: Duration, wanted: W, on_change: F) -> Option<Watch>
where
    W: Fn(&Path) -> bool + Send + 'static,
    F: FnMut() + Send + 'static,
{
    start(&dirs, true, settle, move |p: Option<&Path>| p.is_none_or(&wanted), on_change)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quiet(rx: &mpsc::Receiver<()>) -> bool {
        rx.recv_timeout(Duration::from_millis(500)).is_err()
    }

    #[test]
    fn reading_never_wakes_a_watch_writing_does() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("ewe.conf");
        std::fs::write(&file, "a = 1\n").unwrap();
        let (tx, rx) = mpsc::channel();
        let _w = watch_file(file.clone(), Duration::from_millis(50), move || {
            let _ = tx.send(());
        })
        .expect("watched");
        for _ in 0..20 {
            let _ = std::fs::read_to_string(&file).unwrap();
        }
        assert!(quiet(&rx), "reads are not changes");
        std::fs::write(dir.path().join("other"), "x").unwrap();
        assert!(quiet(&rx), "another file in the folder is not ours");
        let tmp = dir.path().join(".ewe.conf.tmp");
        std::fs::write(&tmp, "a = 2\n").unwrap();
        std::fs::rename(&tmp, &file).unwrap();
        assert!(rx.recv_timeout(Duration::from_secs(3)).is_ok(), "an atomic replace is a change");
        assert!(quiet(&rx), "one burst, one call");
    }

    #[test]
    fn a_new_subfolder_is_watched_too_and_dropping_stops() {
        let dir = tempfile::tempdir().unwrap();
        let (tx, rx) = mpsc::channel();
        let w = watch_dirs(
            vec![dir.path().to_path_buf()],
            Duration::from_millis(50),
            |p| p.extension().is_some_and(|e| e == "desktop"),
            move || {
                let _ = tx.send(());
            },
        )
        .expect("watched");
        std::fs::create_dir(dir.path().join("kde")).unwrap();
        let _ = rx.recv_timeout(Duration::from_millis(300)); // the folder itself may count
        std::thread::sleep(Duration::from_millis(100));
        std::fs::write(dir.path().join("kde/acme.desktop"), "[Desktop Entry]\n").unwrap();
        assert!(rx.recv_timeout(Duration::from_secs(3)).is_ok(), "an entry in a folder made later");
        drop(w);
        std::fs::write(dir.path().join("late.desktop"), "[Desktop Entry]\n").unwrap();
        assert!(quiet(&rx), "a dropped watch is quiet");
    }
}
