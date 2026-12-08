//! Updates: how many are waiting, and whether pacman is busy right now.
//!
//! The bar's Komble indicator (ewe `Globals.qml` + `scripts/updates-check.sh`).
//! Two things are watched, both with inotify, so the model costs nothing
//! while idle:
//!
//! - **The last check's counts**: `$XDG_STATE_HOME/ewe/updates.json`
//!   (`{"repo": N, "aur": M}`), written by every check — [`check`] here, the
//!   QML shell's script, Komble. Whoever checks, the bar follows.
//! - **A transaction running**: `/var/lib/pacman/db.lck` exists while pacman
//!   (or Komble, through it) installs or upgrades. When it goes, the counts
//!   are stale: the shell checks again.
//!
//! What cannot be watched is the network: new packages in the repositories.
//! That is [`check`] — `checkupdates` into ewe's own sync database (never
//! `pacman -Sy`, which arms a partial upgrade) and `paru -Qua` — and WHEN to
//! run it is the shell's choice (the QML shell: a minute after login, then
//! hourly; this crate runs no timer).

use serde::Serialize;

/// Updates on this computer.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Model {
    /// pacman is here (`/var/lib/pacman`).
    pub available: bool,
    /// Packages from the official repositories with a newer version, as of
    /// the last check.
    pub repo: u32,
    /// AUR packages with a newer version, as of the last check.
    pub aur: u32,
    /// A check has run on this computer (the counts mean something).
    pub checked: bool,
    /// A pacman transaction holds the database now (the bar spins).
    pub busy: bool,
}

impl Model {
    /// Everything waiting.
    pub fn total(&self) -> u32 {
        self.repo + self.aur
    }
}

/// What one check found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Counts {
    /// Official packages.
    pub repo: u32,
    /// AUR packages.
    pub aur: u32,
}

/// The counts from the cache file's JSON.
pub fn parse_cache(json: Option<&[u8]>) -> Option<Counts> {
    let v: serde_json::Value = serde_json::from_slice(json?).ok()?;
    Some(Counts { repo: v["repo"].as_u64().unwrap_or(0) as u32, aur: v["aur"].as_u64().unwrap_or(0) as u32 })
}

/// How many lines of `checkupdates` / `paru -Qua` output are updates
/// (`name 1.0-1 -> 1.1-1`).
pub fn count_updates(out: &str) -> u32 {
    out.lines().filter(|l| l.contains(" -> ")).count() as u32
}

#[cfg(feature = "updates")]
mod backend {
    use std::path::PathBuf;
    use std::process::{Command, Stdio};
    use std::sync::{Arc, Mutex};

    use super::{Counts, Model, count_updates, parse_cache};
    use crate::{Error, Watch, rt, watch::dedup};

    fn pacman_dir() -> PathBuf {
        std::env::var_os("EWE_PACMAN_DB")
            .filter(|v| !v.is_empty())
            .map(Into::into)
            .unwrap_or_else(|| "/var/lib/pacman".into())
    }

    fn cache_path() -> PathBuf {
        std::env::var_os("XDG_STATE_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| rt::home().join(".local/state"))
            .join("ewe/updates.json")
    }

    /// Watch updates: the whole model now, after every check, and when a
    /// transaction starts or ends.
    pub fn watch(emit: impl Fn(Model) + Send + Sync + 'static) -> Watch {
        let emit = dedup(emit);
        let available = pacman_dir().is_dir();
        let both: Arc<Mutex<(Option<Counts>, bool)>> = Arc::new(Mutex::new((None, false)));
        let model = move |b: &(Option<Counts>, bool)| Model {
            available,
            repo: b.0.map(|c| c.repo).unwrap_or(0),
            aur: b.0.map(|c| c.aur).unwrap_or(0),
            checked: b.0.is_some(),
            busy: b.1,
        };
        // both sources and the emit under ONE lock: an older model never
        // lands after a newer one
        let (b1, e1) = (both.clone(), emit.clone());
        let nothing: crate::Emit<()> = Arc::new(|()| {});
        let counts = rt::watch_file("updates", cache_path(), nothing.clone(), move |bytes| {
            let mut b = b1.lock().unwrap_or_else(|e| e.into_inner());
            b.0 = parse_cache(bytes.as_deref());
            e1(model(&b));
        });
        let (b2, e2) = (both, emit);
        let lock = rt::watch_file("updates-lock", pacman_dir().join("db.lck"), nothing, move |bytes| {
            let mut b = b2.lock().unwrap_or_else(|e| e.into_inner());
            b.1 = bytes.is_some();
            e2(model(&b));
        });
        Watch::new(Arc::new(std::sync::atomic::AtomicBool::new(false)), move || {
            drop(counts);
            drop(lock);
        })
    }

    /// `(exit code, stdout)` of a low-priority tool run.
    fn quiet(program: &str, args: &[&str], env: &[(&str, PathBuf)]) -> Option<(i32, String)> {
        let path = rt::which(program)?;
        let mut cmd = match rt::which("nice") {
            Some(nice) => {
                let mut c = Command::new(nice);
                c.args(["-n", "19"]).arg(&path);
                c
            }
            None => Command::new(&path),
        };
        cmd.args(args).stdin(Stdio::null()).stderr(Stdio::null());
        for (k, v) in env {
            cmd.env(k, v);
        }
        let out = cmd.output().ok()?;
        Some((out.status.code().unwrap_or(1), String::from_utf8_lossy(&out.stdout).into_owned()))
    }

    /// Checks for updates now (network; seconds to a minute) and writes the
    /// counts for every watcher. `checkupdates` syncs into ewe's own copy of
    /// the database (`$XDG_CACHE_HOME/ewe/checkup-db`: the shared default
    /// collides with Komble's check and a terminal's, and a collision read as
    /// "0 updates"); its error is retried once, then reported — never a
    /// silent zero.
    pub fn check() -> Result<Counts, Error> {
        let db = std::env::var_os("XDG_CACHE_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| rt::home().join(".cache"))
            .join("ewe/checkup-db");
        let mut counts = Counts::default();
        if rt::which("checkupdates").is_some() {
            let run = || quiet("checkupdates", &[], &[("CHECKUPDATES_DB", db.clone())]);
            let mut r = run();
            if matches!(r, Some((1, _)) | None) {
                std::thread::sleep(std::time::Duration::from_secs(3));
                r = run();
            }
            match r {
                Some((0, out)) => counts.repo = count_updates(&out),
                Some((2, _)) => {}
                _ => return Err(Error::failed("checkupdates", "Could not check for updates")),
            }
        }
        if let Some((_, out)) = quiet("paru", &["-Qua"], &[]) {
            counts.aur = count_updates(&out);
        }
        let json = serde_json::json!({ "repo": counts.repo, "aur": counts.aur });
        rt::write_atomic(&cache_path(), json.to_string().as_bytes())?;
        Ok(counts)
    }
}

#[cfg(feature = "updates")]
pub use backend::{check, watch};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_and_cache() {
        assert_eq!(count_updates("linux 6.1-1 -> 6.2-1\nzbus 5 -> 5.1\n\n"), 2);
        assert_eq!(count_updates(""), 0);
        assert_eq!(parse_cache(Some(br#"{"repo":11,"aur":8}"#)), Some(Counts { repo: 11, aur: 8 }));
        assert_eq!(parse_cache(None), None);
        assert_eq!(Model { repo: 2, aur: 3, ..Model::default() }.total(), 5);
    }
}
