//! ewe Sync: is my stuff safe?
//!
//! The account app owns the state machine (ewe-sync's `bar.rs`: signed-out ·
//! offline · syncing · conflict · idle) and announces every change. The QML
//! shell took it as `qs ipc call sync state <state> <detail>`; here the
//! announcement is a small file, `$XDG_RUNTIME_DIR/ewe/sync.json`, written
//! by [`publish`] (the new shell's `sync state` IPC verb, or ewe-sync itself)
//! and watched with inotify. The folder runner's own record
//! (`~/.local/state/ewe/ewe-sync.json`: each folder pair's conflicts and last
//! result) adds how many things need the person. The bar stays silent while
//! all is well — a tick that is always there teaches people to stop reading
//! it — and speaks up while syncing or when something needs you.

use serde::Serialize;

/// ewe Sync's state.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Model {
    /// ewe Sync runs on this computer (it has announced a state, or its
    /// folder record exists).
    pub available: bool,
    /// What the bar says.
    pub state: SyncState,
    /// ewe Sync's words for it ("3 files waiting").
    pub detail: String,
    /// How many things need the person (conflicts, folders that keep
    /// failing).
    pub problems: u32,
}

impl Model {
    /// The bar shows the glyph: syncing, a conflict, offline.
    pub fn bar_shown(&self) -> bool {
        matches!(self.state, SyncState::Syncing | SyncState::Conflict | SyncState::Offline)
    }
}

/// ewe Sync's state, as the bar shows it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SyncState {
    /// Everything is in step (the bar shows nothing).
    #[default]
    Idle,
    /// Moving files or settings now.
    Syncing,
    /// Something needs the person.
    Conflict,
    /// The account can't be reached.
    Offline,
    /// Not signed in to the ewe account.
    SignedOut,
}

impl SyncState {
    /// From ewe-sync's word.
    pub fn from_word(s: &str) -> Option<SyncState> {
        Some(match s {
            "idle" => SyncState::Idle,
            "syncing" => SyncState::Syncing,
            "conflict" => SyncState::Conflict,
            "offline" => SyncState::Offline,
            "signed-out" => SyncState::SignedOut,
            _ => return None,
        })
    }

    /// ewe-sync's word for it.
    pub fn word(self) -> &'static str {
        match self {
            SyncState::Idle => "idle",
            SyncState::Syncing => "syncing",
            SyncState::Conflict => "conflict",
            SyncState::Offline => "offline",
            SyncState::SignedOut => "signed-out",
        }
    }
}

/// The model from the announcement and the folder record (each `None` when
/// its file is not there).
pub fn parse(announced: Option<&[u8]>, folders: Option<&[u8]>) -> Model {
    let a: serde_json::Value = announced.and_then(|b| serde_json::from_slice(b).ok()).unwrap_or_default();
    let f: serde_json::Value = folders.and_then(|b| serde_json::from_slice(b).ok()).unwrap_or_default();
    let folder_problems: u32 = f["pairs"]
        .as_object()
        .map(|pairs| {
            pairs
                .values()
                .map(|p| {
                    let conflicts = p["conflicts"].as_array().map(|c| c.len() as u32).unwrap_or(0);
                    let failing = u32::from(p["last_ok"].as_bool() == Some(false));
                    conflicts + failing
                })
                .sum()
        })
        .unwrap_or(0);
    let state = a["state"].as_str().and_then(SyncState::from_word).unwrap_or_default();
    Model {
        available: announced.is_some() || folders.is_some(),
        state,
        detail: a["detail"].as_str().unwrap_or("").to_owned(),
        problems: a["problems"].as_u64().map(|n| n as u32).unwrap_or(folder_problems),
    }
}

#[cfg(feature = "sync")]
mod backend;
#[cfg(feature = "sync")]
pub use backend::{publish, watch};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn announcement_and_folders() {
        let folders = br#"{"pairs": {"|two-way": {"last_ok": true, "conflicts": []}, "docs": {"last_ok": false, "conflicts": ["a", "b"]}}}"#;
        let m = parse(Some(br#"{"state": "syncing", "detail": "3 files"}"#), Some(folders));
        assert_eq!(m, Model { available: true, state: SyncState::Syncing, detail: "3 files".into(), problems: 3 });
        assert!(m.bar_shown());
        let quiet = parse(None, Some(br#"{"pairs": {}}"#));
        assert!(quiet.available && quiet.state == SyncState::Idle && !quiet.bar_shown());
        assert!(!parse(None, None).available);
        assert_eq!(parse(Some(br#"{"state": "signed-out"}"#), None).state, SyncState::SignedOut);
    }
}
