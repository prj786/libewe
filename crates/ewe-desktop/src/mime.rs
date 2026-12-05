//! Content types and default apps, without GIO.
//!
//! - **Types** come from the shared MIME database (`mime/globs2`, `aliases`,
//!   `subclasses` in every `$XDG_DATA_DIRS`): a file's name decides; a regular
//!   file with no matching name gets a small look at its first bytes (text or
//!   a handful of well-known signatures). The full `magic` file is not read.
//!   eep's cards are `application/x-eep` through eep's own glob.
//! - **Default apps** come from **the one `mimeapps.list`** (ewe decision:
//!   one list as the single source for defaults), read with the spec's
//!   precedence — `$XDG_CONFIG_HOME/mimeapps.list` first. This module only
//!   *reads* it: the person writes it (ewe Settings → Default apps, `xdg-mime`);
//!   ewe's setup only seeds it where no working choice exists.
//!
//! A type with no default of its own falls back along its parents
//! (`text/x-python` → `text/plain`), as GIO does.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::entry::{self, DesktopEntry};
use crate::xdg;

/// The type of a folder.
pub const DIRECTORY: &str = "inode/directory";
/// The type of bytes nobody recognised.
pub const OCTET_STREAM: &str = "application/octet-stream";

// ---------------------------------------------------------------------------
// The shared MIME database
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct Glob {
    weight: u32,
    mime: String,
    pattern: String,
    case_sensitive: bool,
}

/// What the shared MIME database says about names and type relations.
#[derive(Debug, Clone, Default)]
pub struct MimeDb {
    literal: HashMap<String, Vec<usize>>,
    suffix: HashMap<String, Vec<usize>>,
    other: Vec<usize>,
    globs: Vec<Glob>,
    aliases: HashMap<String, String>,
    parents: HashMap<String, Vec<String>>,
}

fn has_wildcards(s: &str) -> bool {
    s.contains(['*', '?', '['])
}

impl MimeDb {
    /// Build from the text of the database files, most important first
    /// (`(globs2, aliases, subclasses)` per data folder).
    pub fn from_texts(sources: &[(&str, &str, &str)]) -> MimeDb {
        let mut db = MimeDb::default();
        let mut noglobs: HashSet<String> = HashSet::new();
        for (globs2, aliases, subclasses) in sources {
            let mut here_noglobs = Vec::new();
            for line in globs2.lines() {
                if line.starts_with('#') {
                    continue;
                }
                let mut parts = line.splitn(4, ':');
                let (Some(w), Some(mime), Some(pattern)) = (parts.next(), parts.next(), parts.next()) else { continue };
                let flags = parts.next().unwrap_or("");
                if pattern == "__NOGLOBS__" {
                    here_noglobs.push(mime.to_string());
                    continue;
                }
                if noglobs.contains(mime) || pattern.is_empty() {
                    continue;
                }
                let glob = Glob {
                    weight: w.parse().unwrap_or(50),
                    mime: mime.to_string(),
                    pattern: pattern.to_string(),
                    case_sensitive: flags.split(',').any(|f| f == "cs"),
                };
                let i = db.globs.len();
                if !has_wildcards(pattern) {
                    db.literal.entry(pattern.to_lowercase()).or_default().push(i);
                } else if let Some(ext) = pattern.strip_prefix("*.")
                    && !has_wildcards(ext)
                {
                    db.suffix.entry(ext.to_lowercase()).or_default().push(i);
                } else {
                    db.other.push(i);
                }
                db.globs.push(glob);
            }
            noglobs.extend(here_noglobs);
            for line in aliases.lines() {
                if let Some((alias, canonical)) = line.split_once(' ') {
                    db.aliases.entry(alias.trim().to_string()).or_insert_with(|| canonical.trim().to_string());
                }
            }
            for line in subclasses.lines() {
                if let Some((child, parent)) = line.split_once(' ') {
                    let list = db.parents.entry(child.trim().to_string()).or_default();
                    let parent = parent.trim().to_string();
                    if !list.contains(&parent) {
                        list.push(parent);
                    }
                }
            }
        }
        db
    }

    /// The database in these data folders (`<dir>/mime/…`), most important first.
    pub fn from_dirs(dirs: &[PathBuf]) -> MimeDb {
        let texts: Vec<(String, String, String)> = dirs
            .iter()
            .map(|d| {
                let r = |f: &str| std::fs::read_to_string(d.join("mime").join(f)).unwrap_or_default();
                (r("globs2"), r("aliases"), r("subclasses"))
            })
            .collect();
        let refs: Vec<(&str, &str, &str)> =
            texts.iter().map(|(a, b, c)| (a.as_str(), b.as_str(), c.as_str())).collect();
        MimeDb::from_texts(&refs)
    }

    /// The database of this system ([`xdg::data_search`]).
    pub fn load() -> MimeDb {
        MimeDb::from_dirs(&xdg::data_search())
    }

    fn accept(&self, i: usize, name: &str, lower: &str, best: &mut Option<(u32, usize, bool, usize)>) {
        let g = &self.globs[i];
        let ok =
            if g.case_sensitive { glob_match(&g.pattern, name) } else { glob_match(&g.pattern.to_lowercase(), lower) };
        if !ok {
            return;
        }
        let rank = (g.weight, g.pattern.chars().count(), g.case_sensitive, i);
        let better = match best {
            None => true,
            Some((w, len, cs, _)) => (rank.0, rank.1, rank.2) > (*w, *len, *cs),
        };
        if better {
            *best = Some(rank);
        }
    }

    /// The type a file name says (`None` when no glob matches): the highest
    /// weight wins, then the longest pattern, then a case-sensitive one.
    pub fn type_for_name(&self, name: &str) -> Option<&str> {
        let lower = name.to_lowercase();
        let mut best = None;
        if let Some(list) = self.literal.get(&lower) {
            for &i in list {
                self.accept(i, name, &lower, &mut best);
            }
        }
        for (i, _) in lower.match_indices('.') {
            if let Some(list) = self.suffix.get(&lower[i + 1..]) {
                for &g in list {
                    self.accept(g, name, &lower, &mut best);
                }
            }
        }
        for &i in &self.other {
            self.accept(i, name, &lower, &mut best);
        }
        best.map(|(_, _, _, i)| self.globs[i].mime.as_str())
    }

    /// The canonical name of a type (`application/x-pdf` → `application/pdf`).
    pub fn canonical<'a>(&'a self, mime: &'a str) -> &'a str {
        self.aliases.get(mime).map(String::as_str).unwrap_or(mime)
    }

    /// Every ancestor of a type, nearest first: the database's `subclasses`,
    /// then the implicit ones (`text/*` → `text/plain`, everything but
    /// `inode/*` → `application/octet-stream`).
    pub fn ancestors(&self, mime: &str) -> Vec<String> {
        let start = self.canonical(mime).to_string();
        let mut out: Vec<String> = Vec::new();
        let mut queue = std::collections::VecDeque::from([start.clone()]);
        while let Some(t) = queue.pop_front() {
            let mut next: Vec<String> = self.parents.get(&t).cloned().unwrap_or_default();
            if t.starts_with("text/") && t != "text/plain" {
                next.push("text/plain".into());
            }
            for p in next {
                let p = self.canonical(&p).to_string();
                if p != start && !out.contains(&p) {
                    out.push(p.clone());
                    queue.push_back(p);
                }
            }
        }
        if !start.starts_with("inode/") && start != OCTET_STREAM && !out.iter().any(|p| p == OCTET_STREAM) {
            out.push(OCTET_STREAM.into());
        }
        out
    }

    /// Whether `mime` is `ancestor` or descends from it.
    pub fn is_a(&self, mime: &str, ancestor: &str) -> bool {
        let a = self.canonical(ancestor);
        self.canonical(mime) == a || self.ancestors(mime).iter().any(|p| p == a)
    }

    /// The type of a file: a folder is `inode/directory`; otherwise its name,
    /// then (regular files only — never a FIFO or a device) its first bytes.
    pub fn guess(&self, path: &Path) -> String {
        let meta = std::fs::metadata(path);
        if meta.as_ref().is_ok_and(|m| m.is_dir()) {
            return DIRECTORY.into();
        }
        if let Some(t) = path.file_name().and_then(|n| n.to_str()).and_then(|n| self.type_for_name(n)) {
            return self.canonical(t).to_string();
        }
        if meta.is_ok_and(|m| m.is_file()) { sniff(path).to_string() } else { OCTET_STREAM.into() }
    }
}

/// The system's database, read once per process.
pub fn db() -> &'static MimeDb {
    static DB: OnceLock<MimeDb> = OnceLock::new();
    DB.get_or_init(MimeDb::load)
}

/// The type of a file ([`MimeDb::guess`] on the system database).
pub fn guess(path: &Path) -> String {
    db().guess(path)
}

/// A small look at the first bytes of a regular file.
fn sniff(path: &Path) -> &'static str {
    use std::io::Read;
    let mut head = Vec::with_capacity(512);
    if let Ok(f) = std::fs::File::open(path) {
        let _ = f.take(512).read_to_end(&mut head);
    }
    sniff_bytes(&head)
}

fn sniff_bytes(head: &[u8]) -> &'static str {
    const MAGIC: &[(&[u8], &str)] = &[
        (b"%PDF-", "application/pdf"),
        (b"\x89PNG\r\n\x1a\n", "image/png"),
        (b"\xff\xd8\xff", "image/jpeg"),
        (b"GIF8", "image/gif"),
        (b"PK\x03\x04", "application/zip"),
        (b"\x1f\x8b", "application/gzip"),
        (b"\x7fELF", "application/x-executable"),
        (b"#!", "application/x-shellscript"),
    ];
    if head.is_empty() {
        return "application/x-zerosize";
    }
    if head.len() >= 12 && &head[..4] == b"RIFF" && &head[8..12] == b"WEBP" {
        return "image/webp";
    }
    if let Some((_, t)) = MAGIC.iter().find(|(m, _)| head.starts_with(m)) {
        return t;
    }
    let text = match std::str::from_utf8(head) {
        Ok(_) => true,
        // a character cut at the 512th byte is still text
        Err(e) => e.error_len().is_none() && e.valid_up_to() + 4 > head.len(),
    };
    if text && !head.contains(&0) { "text/plain" } else { OCTET_STREAM }
}

/// `fnmatch` for MIME globs: `*`, `?`, `[abc]`, `[a-z]`, `[!x]`.
pub fn glob_match(pattern: &str, name: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let n: Vec<char> = name.chars().collect();
    let (mut pi, mut ni) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while ni < n.len() {
        if pi < p.len() {
            match p[pi] {
                '*' => {
                    star = Some((pi, ni));
                    pi += 1;
                    continue;
                }
                '?' => {
                    pi += 1;
                    ni += 1;
                    continue;
                }
                '[' => {
                    if let Some((matched, len)) = class_match(&p[pi..], n[ni])
                        && matched
                    {
                        pi += len;
                        ni += 1;
                        continue;
                    }
                }
                c if c == n[ni] => {
                    pi += 1;
                    ni += 1;
                    continue;
                }
                _ => {}
            }
        }
        match star {
            Some((sp, sn)) => {
                pi = sp + 1;
                ni = sn + 1;
                star = Some((sp, sn + 1));
            }
            None => return false,
        }
    }
    p[pi..].iter().all(|&c| c == '*')
}

/// `[…]` at the start of `p`: (whether `c` is in it, the class's length).
fn class_match(p: &[char], c: char) -> Option<(bool, usize)> {
    let mut i = 1;
    let negate = matches!(p.get(i), Some('!' | '^'));
    if negate {
        i += 1;
    }
    let mut hit = false;
    let mut first = true;
    while i < p.len() {
        if p[i] == ']' && !first {
            return Some((hit != negate, i + 1));
        }
        first = false;
        if i + 2 < p.len() && p[i + 1] == '-' && p[i + 2] != ']' {
            if p[i] <= c && c <= p[i + 2] {
                hit = true;
            }
            i += 3;
        } else {
            if p[i] == c {
                hit = true;
            }
            i += 1;
        }
    }
    None
}

// ---------------------------------------------------------------------------
// mimeapps.list
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct AppsList {
    defaults: HashMap<String, Vec<String>>,
    added: HashMap<String, Vec<String>>,
    removed: HashMap<String, Vec<String>>,
}

fn parse_list(text: &str) -> AppsList {
    let mut out = AppsList::default();
    let mut section = "";
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            section = match line {
                "[Default Applications]" => "default",
                "[Added Associations]" => "added",
                "[Removed Associations]" => "removed",
                "[MIME Cache]" => "added",
                _ => "",
            };
            continue;
        }
        let target = match section {
            "default" => &mut out.defaults,
            "added" => &mut out.added,
            "removed" => &mut out.removed,
            _ => continue,
        };
        let Some((mime, ids)) = line.split_once('=') else { continue };
        let ids: Vec<String> = ids.split(';').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect();
        let list = target.entry(mime.trim().to_string()).or_default();
        for id in ids {
            if !list.contains(&id) {
                list.push(id);
            }
        }
    }
    out
}

/// The default-app lists and associations, in the spec's precedence.
#[derive(Debug, Clone, Default)]
pub struct MimeApps {
    lists: Vec<AppsList>,
    caches: Vec<AppsList>,
}

impl MimeApps {
    /// Build from texts: `mimeapps.list` files most important first, then
    /// `mimeinfo.cache`-style association sets (one per applications folder).
    pub fn from_texts(lists: &[&str], caches: &[&str]) -> MimeApps {
        MimeApps {
            lists: lists.iter().map(|t| parse_list(t)).collect(),
            caches: caches.iter().map(|t| parse_list(t)).collect(),
        }
    }

    /// Where `mimeapps.list` files are looked for, most important first
    /// (`$desktop-mimeapps.list` before each plain one).
    pub fn list_paths() -> Vec<PathBuf> {
        let desktops = xdg::current_desktops();
        let mut dirs: Vec<PathBuf> = xdg::config_search();
        dirs.extend(xdg::data_search().into_iter().map(|d| d.join("applications")));
        let mut out = Vec::new();
        for d in dirs {
            for desk in &desktops {
                out.push(d.join(format!("{desk}-mimeapps.list")));
            }
            out.push(d.join("mimeapps.list"));
        }
        out
    }

    /// This system's lists and associations.
    pub fn load() -> MimeApps {
        let lists: Vec<String> = Self::list_paths().iter().filter_map(|p| std::fs::read_to_string(p).ok()).collect();
        let mut caches = Vec::new();
        for dir in entry::application_dirs() {
            match std::fs::read_to_string(dir.join("mimeinfo.cache")) {
                Ok(text) => caches.push(parse_list(&text)),
                Err(_) => caches.push(scan_entries(&dir)),
            }
        }
        MimeApps { lists: lists.iter().map(|t| parse_list(t)).collect(), caches }
    }

    /// The default app for exactly `mime`: the first installed id in the
    /// most important `[Default Applications]` that names one; else the most
    /// preferred association.
    pub fn default_for(&self, mime: &str, installed: &dyn Fn(&str) -> bool) -> Option<String> {
        for list in &self.lists {
            if let Some(ids) = list.defaults.get(mime)
                && let Some(id) = ids.iter().find(|id| installed(id))
            {
                return Some(id.clone());
            }
        }
        self.associated(mime, installed).into_iter().next()
    }

    /// Every installed app associated with exactly `mime`, most preferred
    /// first: added associations (minus those a more important list removed),
    /// then the entries' own `MimeType` (the caches).
    pub fn associated(&self, mime: &str, installed: &dyn Fn(&str) -> bool) -> Vec<String> {
        let mut removed: HashSet<&str> = HashSet::new();
        let mut out: Vec<String> = Vec::new();
        let mut push = |id: &str, removed: &HashSet<&str>| {
            if !removed.contains(id) && !out.iter().any(|o| o == id) && installed(id) {
                out.push(id.to_string());
            }
        };
        for list in &self.lists {
            if let Some(r) = list.removed.get(mime) {
                removed.extend(r.iter().map(String::as_str));
            }
            for id in list.added.get(mime).into_iter().flatten() {
                push(id, &removed);
            }
        }
        for cache in &self.caches {
            for id in cache.added.get(mime).into_iter().flatten() {
                push(id, &removed);
            }
        }
        out
    }

    /// The default for `mime` or, failing that, for its nearest ancestor that
    /// has one (`text/x-python` → `text/plain`; `application/octet-stream` is
    /// not used as a fallback).
    pub fn default_with_parents(&self, db: &MimeDb, mime: &str, installed: &dyn Fn(&str) -> bool) -> Option<String> {
        let canonical = db.canonical(mime);
        if let Some(id) = self.default_for(mime, installed).or_else(|| self.default_for(canonical, installed)) {
            return Some(id);
        }
        db.ancestors(mime).iter().filter(|p| *p != OCTET_STREAM).find_map(|p| self.default_for(p, installed))
    }
}

/// A folder without `mimeinfo.cache` (usually `~/.local/share/applications`):
/// the entries' own `MimeType` lines.
fn scan_entries(dir: &Path) -> AppsList {
    let mut out = AppsList::default();
    for e in entry::all_in(&[dir.to_path_buf()]) {
        if e.hidden() {
            continue;
        }
        for m in e.mime_types() {
            out.added.entry(m).or_default().push(e.id.clone());
        }
    }
    out
}

fn installed(id: &str) -> bool {
    entry::find(id).is_some_and(|e| !e.hidden())
}

/// The default app for a type (with the parent fallback).
pub fn default_app(mime: &str) -> Option<DesktopEntry> {
    let apps = MimeApps::load();
    apps.default_with_parents(db(), mime, &installed).and_then(|id| entry::find(&id))
}

/// Every app that opens a type, the default first (then the type's own
/// associations, then those of its parents).
pub fn apps_for(mime: &str) -> Vec<DesktopEntry> {
    let apps = MimeApps::load();
    let db = db();
    let mut ids: Vec<String> = apps.default_with_parents(db, mime, &installed).into_iter().collect();
    let mut types = vec![mime.to_string(), db.canonical(mime).to_string()];
    types.extend(db.ancestors(mime).into_iter().filter(|p| p != OCTET_STREAM));
    for t in types {
        for id in apps.associated(&t, &installed) {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
    }
    ids.iter().filter_map(|id| entry::find(id)).collect()
}

/// The default app for a URI scheme (`x-scheme-handler/<scheme>`).
pub fn default_for_scheme(scheme: &str) -> Option<DesktopEntry> {
    default_app(&format!("x-scheme-handler/{}", scheme.to_ascii_lowercase()))
}

/// The default web browser: `https`, then `http`, then `text/html`.
pub fn default_browser() -> Option<DesktopEntry> {
    default_for_scheme("https").or_else(|| default_for_scheme("http")).or_else(|| default_app("text/html"))
}

/// The default file manager (`inode/directory`).
pub fn default_file_manager() -> Option<DesktopEntry> {
    default_app(DIRECTORY)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GLOBS: &str = "# This file was automatically generated
50:application/pdf:*.pdf
50:application/gzip:*.gz
50:application/x-compressed-tar:*.tar.gz
50:text/x-csrc:*.c
50:text/x-c++src:*.C:cs
50:text/x-makefile:makefile
50:text/x-makefile:Makefile
10:text/x-readme:README*
50:image/png:*.png
50:text/x-python:*.py
60:application/x-eep:*.eep
50:image/x-foo:*.foo
50:text/x-log:*.[0-9]
";

    fn db() -> MimeDb {
        MimeDb::from_texts(&[(
            GLOBS,
            "application/x-pdf application/pdf\n",
            "text/x-python application/x-executable\ntext/x-csrc text/plain\napplication/x-compressed-tar application/gzip\n",
        )])
    }

    #[test]
    fn names_decide() {
        let db = db();
        assert_eq!(db.type_for_name("Report.PDF"), Some("application/pdf"));
        assert_eq!(db.type_for_name("a.tar.gz"), Some("application/x-compressed-tar"), "the longest pattern");
        assert_eq!(db.type_for_name("a.gz"), Some("application/gzip"));
        assert_eq!(db.type_for_name("main.c"), Some("text/x-csrc"));
        assert_eq!(db.type_for_name("main.C"), Some("text/x-c++src"), "case-sensitive wins the tie");
        assert_eq!(db.type_for_name("Makefile"), Some("text/x-makefile"));
        assert_eq!(db.type_for_name("README.md"), Some("text/x-readme"));
        assert_eq!(db.type_for_name("GIMP.eep"), Some("application/x-eep"));
        assert_eq!(db.type_for_name("syslog.1"), Some("text/x-log"));
        assert_eq!(db.type_for_name("სურათი.png"), Some("image/png"));
        assert_eq!(db.type_for_name("noext"), None);
    }

    #[test]
    fn noglobs_in_a_more_important_folder_wins() {
        let db = MimeDb::from_texts(&[("50:image/x-foo:__NOGLOBS__\n", "", ""), (GLOBS, "", "")]);
        assert_eq!(db.type_for_name("x.foo"), None);
        assert_eq!(db.type_for_name("x.png"), Some("image/png"));
    }

    #[test]
    fn relations() {
        let db = db();
        assert_eq!(db.canonical("application/x-pdf"), "application/pdf");
        assert_eq!(db.ancestors("text/x-csrc"), vec!["text/plain", OCTET_STREAM]);
        assert_eq!(db.ancestors("text/x-python"), vec!["application/x-executable", "text/plain", OCTET_STREAM]);
        assert!(db.is_a("application/x-compressed-tar", "application/gzip"));
        assert!(!db.is_a("image/png", "text/plain"));
        assert!(db.ancestors(DIRECTORY).is_empty());
    }

    #[test]
    fn guessing_files() {
        let db = db();
        let dir = tempfile::tempdir().unwrap();
        let w = |name: &str, bytes: &[u8]| {
            let p = dir.path().join(name);
            std::fs::write(&p, bytes).unwrap();
            p
        };
        assert_eq!(db.guess(dir.path()), DIRECTORY);
        assert_eq!(db.guess(&w("a.pdf", b"whatever")), "application/pdf", "the name first");
        assert_eq!(db.guess(&w("scan", b"%PDF-1.7\n")), "application/pdf");
        assert_eq!(db.guess(&w("notes", "ფაილი — notes\n".as_bytes())), "text/plain");
        assert_eq!(db.guess(&w("blob", b"\x00\x01\x02\xff")), OCTET_STREAM);
        assert_eq!(db.guess(&w("empty", b"")), "application/x-zerosize");
        assert_eq!(db.guess(&dir.path().join("missing")), OCTET_STREAM);
        // a FIFO is named, never opened (opening one with no writer never returns)
        let fifo = dir.path().join("steam.pipe");
        if std::process::Command::new("mkfifo").arg(&fifo).status().is_ok_and(|s| s.success()) {
            assert_eq!(db.guess(&fifo), OCTET_STREAM);
        }
        // a multi-byte character cut by the 512-byte read is still text
        let mut long = "ა".repeat(171).into_bytes();
        long.truncate(512);
        assert_eq!(sniff_bytes(&long), "text/plain");
    }

    #[test]
    fn globs() {
        assert!(glob_match("*.tar.gz", "a.tar.gz"));
        assert!(glob_match("README*", "README"));
        assert!(glob_match("*.[0-9]", "x.7"));
        assert!(!glob_match("*.[0-9]", "x.a"));
        assert!(glob_match("*.[!0-9]", "x.a"));
        assert!(glob_match("a?c", "abc"));
        assert!(!glob_match("a?c", "ac"));
        assert!(glob_match("*", ""));
        assert!(glob_match("*a*b*", "xxaYYb"));
        assert!(!glob_match("*a*b", "xxaYYbc"));
        assert!(glob_match("[]x]", "]"));
    }

    const USER_LIST: &str = "[Default Applications]
inode/directory=ewe-files-app.desktop
application/pdf=not-installed.desktop;ewe-viewer.desktop;
x-scheme-handler/https=ewe-web.desktop
text/plain=zed.desktop

[Added Associations]
image/png=ewe-viewer.desktop;gimp.desktop;

[Removed Associations]
image/png=imv.desktop;
";

    const SYSTEM_LIST: &str = "[Default Applications]
inode/directory=nemo.desktop
image/png=imv.desktop
";

    const CACHE: &str = "[MIME Cache]
image/png=imv.desktop;gimp.desktop;krita.desktop;
application/pdf=ewe-viewer.desktop;zathura.desktop;
text/plain=zed.desktop;
";

    fn installed(id: &str) -> bool {
        !matches!(id, "not-installed.desktop" | "krita.desktop")
    }

    #[test]
    fn defaults_follow_precedence() {
        let apps = MimeApps::from_texts(&[USER_LIST, SYSTEM_LIST], &[CACHE]);
        assert_eq!(apps.default_for(DIRECTORY, &installed).as_deref(), Some("ewe-files-app.desktop"));
        assert_eq!(
            apps.default_for("application/pdf", &installed).as_deref(),
            Some("ewe-viewer.desktop"),
            "first INSTALLED"
        );
        assert_eq!(apps.default_for("x-scheme-handler/https", &installed).as_deref(), Some("ewe-web.desktop"));
        // the system list's default still counts when the user's names none
        assert_eq!(apps.default_for("image/png", &installed).as_deref(), Some("imv.desktop"));
        // with no list default, the most preferred association
        let no_sys = MimeApps::from_texts(&[USER_LIST], &[CACHE]);
        assert_eq!(no_sys.default_for("image/png", &installed).as_deref(), Some("ewe-viewer.desktop"));
        assert_eq!(no_sys.default_for("video/mp4", &installed), None);
    }

    #[test]
    fn associations_respect_removals() {
        let apps = MimeApps::from_texts(&[USER_LIST, SYSTEM_LIST], &[CACHE]);
        assert_eq!(apps.associated("image/png", &installed), vec!["ewe-viewer.desktop", "gimp.desktop"]);
        assert_eq!(apps.associated("application/pdf", &installed), vec!["ewe-viewer.desktop", "zathura.desktop"]);
    }

    #[test]
    fn parents_supply_a_default() {
        let apps = MimeApps::from_texts(&[USER_LIST], &[CACHE]);
        let db = db();
        assert_eq!(apps.default_with_parents(&db, "text/x-csrc", &installed).as_deref(), Some("zed.desktop"));
        assert_eq!(
            apps.default_with_parents(&db, "application/x-pdf", &installed).as_deref(),
            Some("ewe-viewer.desktop")
        );
        assert_eq!(apps.default_with_parents(&db, "image/x-foo", &installed), None, "octet-stream is no fallback");
    }

    #[test]
    fn a_folder_without_a_cache_is_scanned() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("my-app.desktop"),
            "[Desktop Entry]\nType=Application\nName=Mine\nExec=mine %f\nMimeType=text/markdown;image/png;\n",
        )
        .unwrap();
        let list = scan_entries(dir.path());
        assert_eq!(list.added["text/markdown"], vec!["my-app.desktop"]);
        assert_eq!(list.added["image/png"], vec!["my-app.desktop"]);
    }
}
