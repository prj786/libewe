//! The two files, watched; the announcement, written.

use std::sync::{Arc, Mutex};

use super::{Model, SyncState, parse};
use crate::{Error, Watch, rt, watch::dedup};

fn announced_path() -> std::path::PathBuf {
    std::env::var_os("EWE_SYNC_STATE")
        .filter(|v| !v.is_empty())
        .map(Into::into)
        .unwrap_or_else(|| rt::runtime_dir().join("ewe/sync.json"))
}

fn folders_path() -> std::path::PathBuf {
    std::env::var_os("XDG_STATE_HOME")
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| rt::home().join(".local/state"))
        .join("ewe/ewe-sync.json")
}

/// Watch ewe Sync: the whole model now and whenever either file changes.
pub fn watch(emit: impl Fn(Model) + Send + Sync + 'static) -> Watch {
    watch_paths(announced_path(), folders_path(), emit)
}

fn watch_paths(
    announced: std::path::PathBuf,
    folders: std::path::PathBuf,
    emit: impl Fn(Model) + Send + Sync + 'static,
) -> Watch {
    let emit = dedup(emit);
    // both files' bytes, and the emit, under ONE lock: a model is computed
    // and sent in one step, so an older one can never land after a newer
    type Both = (Option<Vec<u8>>, Option<Vec<u8>>);
    let both: Arc<Mutex<Both>> = Arc::new(Mutex::new((None, None)));
    let side = |which: usize| {
        let (both, emit) = (both.clone(), emit.clone());
        move |bytes: Option<Vec<u8>>| {
            let mut b = both.lock().unwrap_or_else(|e| e.into_inner());
            if which == 0 {
                b.0 = bytes;
            } else {
                b.1 = bytes;
            }
            emit(parse(b.0.as_deref(), b.1.as_deref()));
        }
    };
    let nothing: crate::Emit<()> = Arc::new(|()| {});
    let a = rt::watch_file("sync", announced, nothing.clone(), side(0));
    let f = rt::watch_file("sync-folders", folders, nothing, side(1));
    Watch::new(Arc::new(std::sync::atomic::AtomicBool::new(false)), move || {
        drop(a);
        drop(f);
    })
}

/// Announces ewe Sync's state (what `qs ipc call sync state <state> <detail>`
/// did): every watcher sees it at once.
pub fn publish(state: SyncState, detail: &str) -> Result<(), Error> {
    publish_to(&announced_path(), state, detail)
}

fn publish_to(path: &std::path::Path, state: SyncState, detail: &str) -> Result<(), Error> {
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let json = serde_json::json!({ "state": state.word(), "detail": detail, "at": at });
    rt::write_atomic(path, json.to_string().as_bytes()).map_err(Error::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn a_publish_reaches_the_watcher() {
        let dir = tempfile::tempdir().unwrap();
        // the folder does not exist yet: it appears with the first publish
        let state = dir.path().join("ewe/sync.json");
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let _w = watch_paths(state.clone(), dir.path().join("state/ewe-sync.json"), move |m| {
            let _ = tx.lock().unwrap().send(m);
        });
        let first = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(!first.available);
        publish_to(&state, SyncState::Conflict, "2 files differ").unwrap();
        let m = loop {
            let m = rx.recv_timeout(Duration::from_secs(5)).expect("the watcher saw the publish");
            if m.available {
                break m;
            }
        };
        assert_eq!((m.state, m.detail.as_str()), (SyncState::Conflict, "2 files differ"));
    }
}
