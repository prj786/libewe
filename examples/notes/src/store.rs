//! Where ewe Notes keeps things. Three places, three kinds of thing:
//!
//! - **The notebook** is the person's documents: `$XDG_DATA_HOME/ewe-notes/
//!   notes.json`, written atomically. Not state (losing it loses work), not
//!   `ewe.conf` (it is not a setting).
//! - **`ewe.conf`** (`apps.ewe-notes.previews`): whether the list shows a
//!   line of each note — a choice that follows the person to every computer,
//!   written only through `ewe-conf`.
//! - **App state** (`$XDG_STATE_HOME/ewe-notes/view.json`): the open note and
//!   the sort order — this computer, this window.

use std::path::{Path, PathBuf};

use ewe::desktop::{AppState, Conf, ConfError};
use ewe::iced::Task;
use serde::{Deserialize, Serialize};

/// One note.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    /// Never reused.
    pub id: u64,
    /// The first line in the list; empty is "Untitled".
    pub title: String,
    /// The text.
    pub body: String,
    /// Pinned notes come first.
    pub pinned: bool,
    /// The notebook's clock when it last changed (newest first).
    pub changed: u64,
}

/// How the list is ordered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Sort {
    /// Last changed first.
    #[default]
    Recent,
    /// A to Z.
    Title,
}

/// Every note, and the counters that order them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Notebook {
    /// The notes, in no particular order.
    pub notes: Vec<Note>,
    next_id: u64,
    clock: u64,
}

impl Notebook {
    /// `$XDG_DATA_HOME/ewe-notes/notes.json`.
    pub fn path() -> PathBuf {
        ewe::desktop::xdg::data_home().join("ewe-notes").join("notes.json")
    }

    /// Read it; empty when it is missing or unreadable.
    pub fn load_from(path: &Path) -> Notebook {
        std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    /// Write it atomically. Blocks: call it from a `Task`.
    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        let bytes = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        ewe::desktop::state::write_atomic(path, &bytes)
    }

    /// Three notes to look at (screenshots, tests, a first start).
    pub fn demo() -> Notebook {
        let mut book = Notebook::default();
        let a = book.add("Shopping", "Milk, bread, apples\nCoffee beans");
        book.add("Ideas", "A notes app built on libewe\nPin what matters");
        book.add("Trip to Tbilisi", "Sololaki, the botanical garden, Fabrika");
        book.toggle_pin(a);
        book
    }

    /// A new note; its id.
    pub fn add(&mut self, title: &str, body: &str) -> u64 {
        self.next_id += 1;
        self.clock += 1;
        let note =
            Note { id: self.next_id, title: title.into(), body: body.into(), pinned: false, changed: self.clock };
        self.notes.push(note);
        self.next_id
    }

    /// The note with this id.
    pub fn get(&self, id: u64) -> Option<&Note> {
        self.notes.iter().find(|n| n.id == id)
    }

    /// Change a note and mark it as the newest.
    pub fn edit(&mut self, id: u64, change: impl FnOnce(&mut Note)) {
        self.clock += 1;
        let clock = self.clock;
        if let Some(n) = self.notes.iter_mut().find(|n| n.id == id) {
            change(n);
            n.changed = clock;
        }
    }

    /// Pin or unpin (without making it the newest).
    pub fn toggle_pin(&mut self, id: u64) {
        if let Some(n) = self.notes.iter_mut().find(|n| n.id == id) {
            n.pinned = !n.pinned;
        }
    }

    /// Take a note out; it can be put back with [`Notebook::restore`].
    pub fn remove(&mut self, id: u64) -> Option<Note> {
        let at = self.notes.iter().position(|n| n.id == id)?;
        Some(self.notes.remove(at))
    }

    /// Put a removed note back.
    pub fn restore(&mut self, note: Note) {
        if self.get(note.id).is_none() {
            self.notes.push(note);
        }
    }

    /// The notes matching `query` (in the title or the text, any case),
    /// pinned first, then in `sort` order.
    pub fn find(&self, query: &str, sort: Sort, pinned_only: bool) -> Vec<&Note> {
        let q = query.trim().to_lowercase();
        let mut found: Vec<&Note> = self
            .notes
            .iter()
            .filter(|n| !pinned_only || n.pinned)
            .filter(|n| q.is_empty() || n.title.to_lowercase().contains(&q) || n.body.to_lowercase().contains(&q))
            .collect();
        found.sort_by(|a, b| {
            b.pinned.cmp(&a.pinned).then_with(|| match sort {
                Sort::Recent => b.changed.cmp(&a.changed),
                Sort::Title => a.title.to_lowercase().cmp(&b.title.to_lowercase()),
            })
        });
        found
    }
}

/// The `ewe.conf` key of the previews choice.
pub const PREVIEWS_KEY: &str = "apps.ewe-notes.previews";

/// The person's choices, from `ewe.conf`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Prefs {
    /// Show a line of each note in the list.
    pub previews: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs { previews: true }
    }
}

impl Prefs {
    /// Pick the app's keys out of a parsed `ewe.conf`.
    pub fn from_conf(conf: &Conf) -> Prefs {
        Prefs { previews: conf.get_or(PREVIEWS_KEY, Prefs::default().previews) }
    }

    /// Write the previews choice through `ewe-conf`, off the UI thread.
    pub fn save_previews(on: bool) -> Task<Result<(), ConfError>> {
        ewe::desktop::set_conf(PREVIEWS_KEY, &on)
    }
}

/// What this computer remembers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewState {
    /// The note that was open.
    pub open: Option<u64>,
    /// The list's order.
    pub sort: Sort,
}

impl ViewState {
    /// Read it from a state folder (`ewe::desktop::app_state()` in the app).
    pub fn load_from(state: &AppState) -> ViewState {
        state.load_or_default("view")
    }

    /// Write it. Blocks: call it from a `Task`.
    pub fn save_to(&self, state: &AppState) -> std::io::Result<()> {
        state.save("view", self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_finds_titles_and_text_pinned_first() {
        let book = Notebook::demo();
        let titles = |q: &str, sort| book.find(q, sort, false).iter().map(|n| n.title.clone()).collect::<Vec<_>>();
        assert_eq!(titles("", Sort::Recent), ["Shopping", "Trip to Tbilisi", "Ideas"]);
        assert_eq!(titles("", Sort::Title), ["Shopping", "Ideas", "Trip to Tbilisi"]);
        assert_eq!(titles("MILK", Sort::Recent), ["Shopping"]);
        assert_eq!(titles("libewe", Sort::Recent), ["Ideas"]);
        assert!(titles("nothing like this", Sort::Recent).is_empty());
        assert_eq!(book.find("", Sort::Recent, true).len(), 1, "only the pinned one");
    }

    #[test]
    fn removed_notes_come_back() {
        let mut book = Notebook::demo();
        let note = book.remove(2).expect("there is a note 2");
        assert!(book.get(2).is_none());
        book.restore(note.clone());
        assert_eq!(book.get(2), Some(&note));
    }

    #[test]
    fn the_notebook_round_trips_on_disk() {
        let dir = std::env::temp_dir().join(format!("ewe-notes-test-{}", std::process::id()));
        let path = dir.join("notes.json");
        assert_eq!(Notebook::load_from(&path), Notebook::default(), "missing reads as empty");
        let mut book = Notebook::demo();
        book.edit(1, |n| n.body.push_str("\nTea"));
        book.save_to(&path).expect("saved");
        assert_eq!(Notebook::load_from(&path), book);
        let state = AppState::at(dir.join("state"));
        let view = ViewState { open: Some(3), sort: Sort::Title };
        view.save_to(&state).expect("saved");
        assert_eq!(ViewState::load_from(&state), view);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn previews_default_on_and_follow_the_file() {
        assert!(Prefs::from_conf(&Conf::default()).previews);
        let conf = Conf::parse("[apps.ewe-notes]\npreviews = false\n").expect("valid TOML");
        assert!(!Prefs::from_conf(&conf).previews);
    }
}
