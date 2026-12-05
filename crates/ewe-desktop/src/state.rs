//! An app's own state: what it remembers on *this* computer and nobody else
//! reads — window size, last page, sort order, a view mode, recent searches.
//! JSON files under `$XDG_STATE_HOME/<app-id>/`, written atomically (temp file
//! and rename, `0600`). Never synced, never in `ewe.conf` (that file is for
//! what the person chose and wants on every computer — see the crate docs).
//!
//! ```no_run
//! # use ewe_desktop::state::{AppState, WindowState};
//! let state = AppState::new("ewe-files-app");
//! let window: WindowState = state.load_or_default("window");
//! state.save("window", &WindowState { width: 1100.0, ..window }).ok();
//! ```

use std::io::Write;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::xdg;

/// The state folder of one app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppState {
    dir: PathBuf,
}

impl AppState {
    /// `$XDG_STATE_HOME/<app_id>/`. The id is the app's binary name; anything
    /// that could leave the folder (`/`, `..`) is replaced.
    pub fn new(app_id: &str) -> AppState {
        AppState { dir: xdg::state_home().join(clean(app_id)) }
    }

    /// The state of the app [`crate::init`] named (else the binary's name).
    pub fn current() -> AppState {
        AppState::new(&crate::app_id())
    }

    /// A state folder somewhere else (tests).
    pub fn at(dir: impl Into<PathBuf>) -> AppState {
        AppState { dir: dir.into() }
    }

    /// The folder the files are kept in.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The file a name is kept in: `<dir>/<name>.json`.
    pub fn file(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{}.json", clean(name)))
    }

    /// Read `name`; `None` when it was never saved or no longer parses as `T`
    /// (an older or newer app wrote another shape: start fresh, never fail).
    pub fn load<T: DeserializeOwned>(&self, name: &str) -> Option<T> {
        let bytes = std::fs::read(self.file(name)).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    /// [`AppState::load`] or `T::default()`.
    pub fn load_or_default<T: DeserializeOwned + Default>(&self, name: &str) -> T {
        self.load(name).unwrap_or_default()
    }

    /// Write `name` atomically: the old file stays whole until the new one is
    /// complete on disk.
    pub fn save<T: Serialize + ?Sized>(&self, name: &str, value: &T) -> std::io::Result<()> {
        let bytes = serde_json::to_vec_pretty(value).map_err(std::io::Error::other)?;
        write_atomic(&self.file(name), &bytes)
    }

    /// Forget `name` (no error when it was never saved).
    pub fn remove(&self, name: &str) -> std::io::Result<()> {
        match std::fs::remove_file(self.file(name)) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }
}

/// The usual window record: size in logical pixels, maximized.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowState {
    /// Width in logical pixels.
    pub width: f32,
    /// Height in logical pixels.
    pub height: f32,
    /// Whether the window was maximized.
    pub maximized: bool,
}

impl Default for WindowState {
    fn default() -> Self {
        WindowState { width: 960.0, height: 640.0, maximized: false }
    }
}

fn clean(name: &str) -> String {
    let s: String =
        name.chars().map(|c| if c.is_alphanumeric() || matches!(c, '-' | '_' | '.') { c } else { '_' }).collect();
    let s = s.trim_start_matches('.').to_string();
    if s.is_empty() { "_".into() } else { s }
}

/// Write a file the safe way: a temp file beside it (`0600`), synced, renamed
/// over. The folder is created `0700`.
pub fn write_atomic(target: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    let dir = target.parent().ok_or_else(|| std::io::Error::other("no parent folder"))?;
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    // per call, not per process: two saves of one file in flight must not share a temp path
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = dir.join(format!(
        ".{}.{}.{seq}.tmp",
        target.file_name().unwrap_or_default().to_string_lossy(),
        std::process::id()
    ));
    let written = (|| {
        let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()
    })();
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    std::fs::rename(&tmp, target).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
    struct Prefs {
        page: String,
        zoom: u32,
    }

    #[test]
    fn saves_loads_and_forgets() {
        let dir = tempfile::tempdir().unwrap();
        let s = AppState::at(dir.path().join("ewe-files-app"));
        assert_eq!(s.load::<Prefs>("prefs"), None);
        assert_eq!(s.load_or_default::<WindowState>("window"), WindowState::default());
        s.save("prefs", &Prefs { page: "recent".into(), zoom: 120 }).unwrap();
        assert_eq!(s.load::<Prefs>("prefs"), Some(Prefs { page: "recent".into(), zoom: 120 }));
        // another shape on disk: start fresh, do not fail
        std::fs::write(s.file("prefs"), b"{\"page\": 3}").unwrap();
        assert_eq!(s.load::<Prefs>("prefs"), None);
        s.remove("prefs").unwrap();
        s.remove("prefs").unwrap();

        use std::os::unix::fs::PermissionsExt;
        s.save("window", &WindowState { width: 1200.0, ..Default::default() }).unwrap();
        assert_eq!(std::fs::metadata(s.file("window")).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::metadata(s.dir()).unwrap().permissions().mode() & 0o777, 0o700);
        let names: Vec<_> = std::fs::read_dir(s.dir()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, vec![std::ffi::OsString::from("window.json")], "no temp file left");
        // a partial record fills in the rest
        std::fs::write(s.file("window"), b"{\"width\": 800}").unwrap();
        assert_eq!(s.load::<WindowState>("window").unwrap().height, 640.0);
    }

    #[test]
    fn names_cannot_leave_the_folder() {
        let s = AppState::at("/state/app");
        assert_eq!(s.file("../../etc/passwd"), PathBuf::from("/state/app/_.._etc_passwd.json"));
        assert_eq!(s.file("window"), PathBuf::from("/state/app/window.json"));
        assert_eq!(clean(".."), "_");
        assert_eq!(clean("ewe-files-app"), "ewe-files-app");
    }
}
