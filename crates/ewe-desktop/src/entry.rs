//! Desktop entries (`.desktop` files, Desktop Entry Specification 1.5):
//! find them, read them in the person's language, turn `Exec` into an argv.
//!
//! - [`find`] resolves a desktop file id (`ewe-files-app.desktop`) through
//!   `$XDG_DATA_HOME/applications` then each `$XDG_DATA_DIRS/*/applications`
//!   — the first in line wins, a user entry replaces a system one entirely.
//! - [`all`] lists every entry once, in that precedence.
//! - [`DesktopEntry::name`] etc. pick the localized value
//!   (`Name[ka]`, `Name[sr@latin]`) for the messages locale.
//! - [`DesktopEntry::command`] expands `%f %F %u %U %i %c %k` and unquotes.
//!
//! What ewe does on top of the spec: `OnlyShowIn`/`NotShowIn` are not used to
//! hide an app (ewe's launcher shows them, decision 75), and hiding is
//! `NoDisplay`, never `Hidden` (eep's rule — `Hidden` means "deleted").
//! CRLF files are read like LF ones (Quickshell drops them; ewe works around it).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::locale::{self, Locale};
use crate::xdg;

/// The type of an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `Type=Application`: a program to run.
    Application,
    /// `Type=Link`: a URL to open.
    Link,
    /// `Type=Directory`: a menu folder.
    Directory,
    /// No `Type`, or one this crate does not know.
    Unknown,
}

/// One `[Desktop Action <id>]` of an entry ("New window", "New private window").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action {
    /// The `<id>` in the group name, as `Actions` lists it.
    pub id: String,
    /// `Name`, in the person's language.
    pub name: String,
    /// `Icon`, when the action has its own.
    pub icon: Option<String>,
    /// `Exec`, unexpanded.
    pub exec: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Group {
    /// key → (locale or "" → raw value)
    values: HashMap<String, HashMap<String, String>>,
}

impl Group {
    fn raw(&self, key: &str) -> Option<&str> {
        self.values.get(key)?.get("").map(String::as_str)
    }

    fn localized(&self, key: &str, locales: &[Locale]) -> Option<String> {
        let all = self.values.get(key)?;
        for l in locales {
            for k in l.entry_keys() {
                if let Some(v) = all.get(&k) {
                    return Some(unescape(v));
                }
            }
        }
        all.get("").map(|v| unescape(v))
    }
}

/// A parsed desktop entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopEntry {
    /// The desktop file id: `ewe-files-app.desktop` (`kde-foo.desktop` for
    /// `applications/kde/foo.desktop`).
    pub id: String,
    /// Where it was read from.
    pub path: PathBuf,
    main: Group,
    actions: Vec<(String, Group)>,
    locales: Vec<Locale>,
}

impl DesktopEntry {
    /// Parse the text of a `.desktop` file. `None` without a `[Desktop Entry]`
    /// group. Values are localized for `locales` (best first; empty = the
    /// untranslated value).
    pub fn parse_with(id: &str, path: &Path, text: &str, locales: Vec<Locale>) -> Option<DesktopEntry> {
        let mut groups: Vec<(String, Group)> = Vec::new();
        let mut current: Option<usize> = None;
        for line in text.lines() {
            let line = line.strip_suffix('\r').unwrap_or(line);
            let trimmed = line.trim_start();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if let Some(name) = trimmed.strip_prefix('[') {
                let Some(name) = name.trim_end().strip_suffix(']') else { continue };
                // a repeated group keeps the first one (the spec forbids it)
                current = match groups.iter().position(|(n, _)| n == name) {
                    Some(_) => None,
                    None => {
                        groups.push((name.to_string(), Group::default()));
                        Some(groups.len() - 1)
                    }
                };
                continue;
            }
            let Some(i) = current else { continue };
            let Some((key, value)) = line.split_once('=') else { continue };
            let key = key.trim();
            let value = value.trim_start();
            let (name, loc) = match key.split_once('[') {
                Some((n, rest)) => match rest.strip_suffix(']') {
                    Some(l) => (n.trim_end(), l),
                    None => continue,
                },
                None => (key, ""),
            };
            if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
                continue;
            }
            // first value wins, as in GLib's key file
            groups[i].1.values.entry(name.to_string()).or_default().entry(loc.to_string()).or_insert(value.to_string());
        }
        let main_index = groups.iter().position(|(n, _)| n == "Desktop Entry")?;
        let main = groups[main_index].1.clone();
        let wanted: Vec<String> = main.raw("Actions").map(split_list).unwrap_or_default();
        let actions = wanted
            .into_iter()
            .filter_map(|a| {
                let g = groups.iter().find(|(n, _)| n.strip_prefix("Desktop Action ") == Some(a.as_str()))?;
                Some((a, g.1.clone()))
            })
            .collect();
        Some(DesktopEntry { id: id.to_string(), path: path.to_path_buf(), main, actions, locales })
    }

    /// [`DesktopEntry::parse_with`] for this process's languages.
    pub fn parse(id: &str, path: &Path, text: &str) -> Option<DesktopEntry> {
        DesktopEntry::parse_with(id, path, text, locale::languages())
    }

    /// Read a file; the id is its file name.
    pub fn read(path: &Path) -> Option<DesktopEntry> {
        let id = path.file_name()?.to_str()?.to_string();
        DesktopEntry::read_as(&id, path)
    }

    fn read_as(id: &str, path: &Path) -> Option<DesktopEntry> {
        let bytes = std::fs::read(path).ok()?;
        DesktopEntry::parse(id, path, &String::from_utf8_lossy(&bytes))
    }

    /// The untranslated value of a key in `[Desktop Entry]`, escapes resolved.
    pub fn get(&self, key: &str) -> Option<String> {
        self.main.raw(key).map(unescape)
    }

    /// The value of a key for the entry's languages (`Name[ka]` before `Name`).
    pub fn localized(&self, key: &str) -> Option<String> {
        self.main.localized(key, &self.locales)
    }

    fn bool(&self, key: &str) -> bool {
        self.main.raw(key).is_some_and(|v| v.trim() == "true")
    }

    fn list(&self, key: &str) -> Vec<String> {
        self.main.raw(key).map(split_list).unwrap_or_default()
    }

    /// `Type`.
    pub fn kind(&self) -> Kind {
        match self.main.raw("Type") {
            Some("Application") => Kind::Application,
            Some("Link") => Kind::Link,
            Some("Directory") => Kind::Directory,
            _ => Kind::Unknown,
        }
    }

    /// `Name`, in the person's language.
    pub fn name(&self) -> String {
        self.localized("Name").unwrap_or_else(|| self.id.trim_end_matches(".desktop").to_string())
    }

    /// The untranslated `Name` (what the shell matches on, `Globals.englishName`).
    pub fn english_name(&self) -> Option<String> {
        self.get("Name")
    }

    /// `GenericName`, in the person's language ("Web browser").
    pub fn generic_name(&self) -> Option<String> {
        self.localized("GenericName")
    }

    /// `Comment`, in the person's language (the tooltip line).
    pub fn comment(&self) -> Option<String> {
        self.localized("Comment")
    }

    /// `Keywords`, localized, for search.
    pub fn keywords(&self) -> Vec<String> {
        self.main.localized("Keywords", &self.locales).map(|v| split_list_unescaped(&v)).unwrap_or_default()
    }

    /// `Icon`: a theme name or an absolute path (see [`crate::icon`]).
    pub fn icon(&self) -> Option<String> {
        self.get("Icon").filter(|i| !i.is_empty())
    }

    /// `Exec`, unexpanded; `None` when empty.
    pub fn exec(&self) -> Option<String> {
        self.get("Exec").filter(|e| !e.trim().is_empty())
    }

    /// `TryExec`: the program that must exist for the entry to show.
    pub fn try_exec(&self) -> Option<String> {
        self.get("TryExec").filter(|e| !e.is_empty())
    }

    /// The working directory (`Path`).
    pub fn working_dir(&self) -> Option<PathBuf> {
        self.get("Path").filter(|p| !p.is_empty()).map(PathBuf::from)
    }

    /// `URL` (for a `Link` entry).
    pub fn url(&self) -> Option<String> {
        self.get("URL")
    }

    /// `Terminal`: the program runs in a terminal.
    pub fn terminal(&self) -> bool {
        self.bool("Terminal")
    }

    /// `NoDisplay`: installed, but kept out of menus.
    pub fn no_display(&self) -> bool {
        self.bool("NoDisplay")
    }

    /// `Hidden`: the entry counts as deleted.
    pub fn hidden(&self) -> bool {
        self.bool("Hidden")
    }

    /// `DBusActivatable`: start it over D-Bus, not through `Exec`.
    pub fn dbus_activatable(&self) -> bool {
        self.bool("DBusActivatable")
    }

    /// `StartupNotify`: the app reports when it has started.
    pub fn startup_notify(&self) -> bool {
        self.bool("StartupNotify")
    }

    /// `StartupWMClass`: the window class (app id) the app's windows use.
    pub fn startup_wm_class(&self) -> Option<String> {
        self.get("StartupWMClass").filter(|c| !c.is_empty())
    }

    /// `MimeType`: the content types the app opens.
    pub fn mime_types(&self) -> Vec<String> {
        self.list("MimeType")
    }

    /// `Categories` (`Network`, `WebBrowser` …).
    pub fn categories(&self) -> Vec<String> {
        self.list("Categories")
    }

    /// `OnlyShowIn`: the desktops that show the entry; empty means all.
    pub fn only_show_in(&self) -> Vec<String> {
        self.list("OnlyShowIn")
    }

    /// `NotShowIn`: the desktops that hide the entry.
    pub fn not_show_in(&self) -> Vec<String> {
        self.list("NotShowIn")
    }

    /// Whether `TryExec` (when present) names a program that exists.
    pub fn try_exec_ok(&self) -> bool {
        match self.try_exec() {
            None => true,
            Some(t) if t.starts_with('/') => is_executable(Path::new(&t)),
            Some(t) => which(&t).is_some(),
        }
    }

    /// An app a launcher lists: an application, not `NoDisplay`, not `Hidden`,
    /// with a working `TryExec`. (ewe ignores `OnlyShowIn`/`NotShowIn`.)
    pub fn should_show(&self) -> bool {
        self.kind() == Kind::Application && !self.no_display() && !self.hidden() && self.try_exec_ok()
    }

    /// The entry's desktop actions, localized.
    pub fn actions(&self) -> Vec<Action> {
        self.actions
            .iter()
            .map(|(id, g)| Action {
                id: id.clone(),
                name: g.localized("Name", &self.locales).unwrap_or_else(|| id.clone()),
                icon: g.raw("Icon").map(unescape),
                exec: g.raw("Exec").map(unescape),
            })
            .collect()
    }

    /// The argv that opens `targets` (paths or URIs; empty = just start the
    /// app). Usually one command; an `Exec` with `%f`/`%u` and several targets
    /// gives one command per target (the spec). `None` without a usable `Exec`.
    pub fn command(&self, targets: &[String]) -> Option<Vec<Vec<String>>> {
        let exec = self.exec()?;
        expand_exec(&exec, targets, self.icon().as_deref(), &self.name(), &self.path)
    }

    /// The argv of an action (`Desktop Action <id>`).
    pub fn action_command(&self, action: &str) -> Option<Vec<String>> {
        let exec = self.actions().into_iter().find(|a| a.id == action)?.exec?;
        expand_exec(&exec, &[], self.icon().as_deref(), &self.name(), &self.path)?.into_iter().next()
    }
}

// ---------------------------------------------------------------------------
// Values
// ---------------------------------------------------------------------------

/// `\s \n \t \r \\` → the characters (a string value's escapes).
fn unescape(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    let mut chars = v.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// A `;` list (raw value): `\;` is a literal semicolon; the trailing `;` is optional.
fn split_list(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some(';') => cur.push(';'),
                Some(n) => {
                    cur.push('\\');
                    cur.push(n);
                }
                None => cur.push('\\'),
            },
            ';' => {
                let item = unescape(cur.trim());
                if !item.is_empty() {
                    out.push(item);
                }
                cur.clear();
            }
            _ => cur.push(c),
        }
    }
    let item = unescape(cur.trim());
    if !item.is_empty() {
        out.push(item);
    }
    out
}

fn split_list_unescaped(v: &str) -> Vec<String> {
    v.split(';').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect()
}

// ---------------------------------------------------------------------------
// Exec
// ---------------------------------------------------------------------------

/// Split an `Exec` value (string escapes already resolved) into arguments:
/// spaces separate, double quotes group, and inside quotes `\"`, `` \` ``,
/// `\$` and `\\` are the characters. `None` for an unterminated quote.
pub fn split_exec(exec: &str) -> Option<Vec<String>> {
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut in_arg = false;
    let mut chars = exec.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                in_arg = true;
                loop {
                    match chars.next()? {
                        '"' => break,
                        '\\' => match chars.next()? {
                            e @ ('"' | '`' | '$' | '\\') => cur.push(e),
                            other => {
                                cur.push('\\');
                                cur.push(other);
                            }
                        },
                        other => cur.push(other),
                    }
                }
            }
            ' ' | '\t' | '\n' => {
                if in_arg {
                    args.push(std::mem::take(&mut cur));
                    in_arg = false;
                }
            }
            other => {
                in_arg = true;
                cur.push(other);
            }
        }
    }
    if in_arg {
        args.push(cur);
    }
    Some(args)
}

fn as_path(target: &str) -> Option<String> {
    if target.starts_with('/') {
        return Some(target.to_string());
    }
    xdg::path_from_uri(target).map(|p| p.to_string_lossy().into_owned())
}

fn as_uri(target: &str) -> String {
    if target.starts_with('/') { xdg::file_uri(Path::new(target)) } else { target.to_string() }
}

/// Expand the field codes of an `Exec` line for `targets` (absolute paths or
/// URIs). `%f`/`%F` take local paths (a `file://` URI becomes its path; other
/// URIs are dropped for them), `%u`/`%U` take URIs (a path becomes `file://`).
/// `%i` → `--icon <Icon>`, `%c` → the name, `%k` → the entry's file, `%%` → `%`;
/// deprecated codes vanish. Targets with no field code to take them are not
/// appended (the spec). `%f`/`%u` with several targets → one argv per target.
pub fn expand_exec(
    exec: &str,
    targets: &[String],
    icon: Option<&str>,
    name: &str,
    entry_path: &Path,
) -> Option<Vec<Vec<String>>> {
    let args = split_exec(exec)?;
    let single = args.iter().any(|a| a == "%f" || a == "%u" || a.contains("%f") || a.contains("%u"));
    let runs: Vec<Option<&String>> =
        if single && targets.len() > 1 { targets.iter().map(Some).collect() } else { vec![targets.first()] };
    let mut out = Vec::new();
    for one in runs {
        let mut argv = Vec::new();
        for arg in &args {
            match arg.as_str() {
                "%F" => argv.extend(targets.iter().filter_map(|t| as_path(t))),
                "%U" => argv.extend(targets.iter().map(|t| as_uri(t))),
                "%f" => argv.extend(one.and_then(|t| as_path(t))),
                "%u" => argv.extend(one.map(|t| as_uri(t))),
                "%i" => {
                    if let Some(i) = icon {
                        argv.push("--icon".into());
                        argv.push(i.to_string());
                    }
                }
                _ => {
                    let mut s = String::new();
                    let mut chars = arg.chars();
                    while let Some(c) = chars.next() {
                        if c != '%' {
                            s.push(c);
                            continue;
                        }
                        match chars.next() {
                            Some('%') => s.push('%'),
                            Some('c') => s.push_str(name),
                            Some('k') => s.push_str(&entry_path.to_string_lossy()),
                            Some('f') => s.push_str(&one.and_then(|t| as_path(t)).unwrap_or_default()),
                            Some('u') => s.push_str(&one.map(|t| as_uri(t)).unwrap_or_default()),
                            // %F %U %i inside a word, and the deprecated %d %D %n %N %v %m: dropped
                            Some(_) | None => {}
                        }
                    }
                    if !s.is_empty() || arg.is_empty() {
                        argv.push(s);
                    }
                }
            }
        }
        if argv.is_empty() {
            return None;
        }
        out.push(argv);
    }
    Some(out)
}

// ---------------------------------------------------------------------------
// Finding entries
// ---------------------------------------------------------------------------

/// `$XDG_DATA_HOME/applications`, then each `$XDG_DATA_DIRS/*/applications`.
pub fn application_dirs() -> Vec<PathBuf> {
    xdg::data_search().into_iter().map(|d| d.join("applications")).collect()
}

/// The desktop file id of a file under an `applications` folder:
/// `kde/foo.desktop` → `kde-foo.desktop`.
pub fn id_for(path: &Path, applications_dir: &Path) -> Option<String> {
    let rel = path.strip_prefix(applications_dir).ok()?;
    let parts: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    let id = parts.join("-");
    id.ends_with(".desktop").then_some(id)
}

/// Resolve an id in the given folders (first wins). An id with dashes may sit
/// in a subfolder (`kde-foo.desktop` = `kde/foo.desktop`).
pub fn find_in(id: &str, dirs: &[PathBuf]) -> Option<DesktopEntry> {
    let id = if id.ends_with(".desktop") { id.to_string() } else { format!("{id}.desktop") };
    for dir in dirs {
        let direct = dir.join(&id);
        if direct.is_file() {
            return DesktopEntry::read_as(&id, &direct);
        }
        // kde-foo.desktop → kde/foo.desktop, a-b-c.desktop → a/b-c.desktop, a-b/c.desktop …
        let dashes: Vec<usize> = id.match_indices('-').map(|(i, _)| i).collect();
        for &i in &dashes {
            let (prefix, rest) = id.split_at(i);
            let candidate = dir.join(prefix.replace('-', "/")).join(&rest[1..]);
            if candidate.is_file() && id_for(&candidate, dir).as_deref() == Some(id.as_str()) {
                return DesktopEntry::read_as(&id, &candidate);
            }
        }
    }
    None
}

/// Resolve a desktop file id (`firefox.desktop` or `firefox`).
pub fn find(id: &str) -> Option<DesktopEntry> {
    find_in(id, &application_dirs())
}

fn collect(dir: &Path, root: &Path, depth: usize, seen: &mut HashSet<String>, out: &mut Vec<DesktopEntry>) {
    let Ok(read) = std::fs::read_dir(dir) else { return };
    let mut items: Vec<_> = read.flatten().collect();
    items.sort_by_key(|e| e.file_name());
    for e in items {
        let p = e.path();
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_dir() || (ft.is_symlink() && p.is_dir()) {
            if depth < 4 {
                collect(&p, root, depth + 1, seen, out);
            }
            continue;
        }
        let Some(id) = id_for(&p, root) else { continue };
        if !seen.insert(id.clone()) {
            continue;
        }
        if let Some(entry) = DesktopEntry::read_as(&id, &p) {
            out.push(entry);
        }
    }
}

/// Every entry in the given folders, each id once (the first folder wins —
/// including a user entry that hides a system one with `NoDisplay`/`Hidden`;
/// filter with [`DesktopEntry::should_show`]).
pub fn all_in(dirs: &[PathBuf]) -> Vec<DesktopEntry> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for d in dirs {
        collect(d, d, 0, &mut seen, &mut out);
    }
    out
}

/// Every installed entry ([`all_in`] over [`application_dirs`]).
pub fn all() -> Vec<DesktopEntry> {
    all_in(&application_dirs())
}

/// Call `on_change` (on the watch's own thread) after an app was installed,
/// removed or changed: a `.desktop` file (or a folder) in any applications
/// folder, bursts coalesced ([`crate::conf::SETTLE`]). What Quickshell's
/// `DesktopEntries` followed; a launcher reads [`all`] again then. `None`
/// when no applications folder exists.
#[cfg(feature = "watch")]
pub fn watch<F>(on_change: F) -> Option<crate::conf::Watch>
where
    F: FnMut() + Send + 'static,
{
    watch_in(application_dirs(), on_change)
}

/// [`watch`] over the given folders (tests, sandboxes).
#[cfg(feature = "watch")]
pub fn watch_in<F>(dirs: Vec<PathBuf>, on_change: F) -> Option<crate::conf::Watch>
where
    F: FnMut() + Send + 'static,
{
    let wanted = |p: &Path| p.extension().is_some_and(|e| e == "desktop") || p.extension().is_none();
    crate::watch::watch_dirs(dirs, crate::conf::SETTLE, wanted, on_change)
}

/// The entry of a window class: `StartupWMClass`, else the id, else the id's
/// last reverse-DNS part (`org.gnome.Nautilus` → `nautilus`), case-insensitive.
pub fn for_window_class<'a>(class: &str, entries: &'a [DesktopEntry]) -> Option<&'a DesktopEntry> {
    let class = class.to_lowercase();
    if class.is_empty() {
        return None;
    }
    let stem = |e: &DesktopEntry| e.id.trim_end_matches(".desktop").to_lowercase();
    entries
        .iter()
        .find(|e| e.startup_wm_class().is_some_and(|c| c.to_lowercase() == class))
        .or_else(|| entries.iter().find(|e| stem(e) == class))
        .or_else(|| entries.iter().find(|e| stem(e).rsplit('.').next() == Some(class.as_str())))
}

fn is_executable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// A program on `PATH`.
pub fn which(program: &str) -> Option<PathBuf> {
    if program.contains('/') {
        let p = PathBuf::from(program);
        return is_executable(&p).then_some(p);
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(program)).find(|p| is_executable(p))
}

#[cfg(test)]
mod tests {
    #[cfg(feature = "watch")]
    #[test]
    fn a_new_entry_is_noticed() {
        let dir = tempfile::tempdir().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let _w = watch_in(vec![dir.path().to_path_buf()], move || {
            let _ = tx.send(());
        })
        .expect("watched");
        std::fs::write(dir.path().join("x.txt"), b"not an app").unwrap();
        assert!(rx.recv_timeout(std::time::Duration::from_millis(600)).is_err(), "only .desktop files count");
        std::fs::write(dir.path().join("acme.desktop"), b"[Desktop Entry]\nType=Application\nName=Acme\n").unwrap();
        assert!(rx.recv_timeout(std::time::Duration::from_secs(3)).is_ok());
        assert!(watch_in(vec![dir.path().join("nope")], || {}).is_none());
    }

    use super::*;

    const FILES: &str = "[Desktop Entry]\r
Type=Application\r
Name=ewe Files\r
Name[ka]=ewe ფაილები\r
Name[sr@latin]=ewe Datoteke\r
Name[pt_BR]=ewe Arquivos\r
GenericName=File manager\r
Comment=Browse your files\\sand folders\r
Comment[ka]=ფაილები და საქაღალდეები\r
Keywords=folder;explorer;\r
Keywords[ka]=საქაღალდე;ფაილი;\r
Icon=ewe-files\r
Exec=ewe-files-app %U\r
MimeType=inode/directory;application/zip;\r
Categories=System;FileManager;\r
StartupWMClass=ewe-files-app\r
Actions=new-window;bogus;\r
\r
# a comment\r
[Desktop Action new-window]\r
Name=New window\r
Name[ka]=ახალი ფანჯარა\r
Exec=ewe-files-app --new-window\r
";

    fn loc(s: &str) -> Vec<Locale> {
        Locale::parse(s).into_iter().collect()
    }

    fn entry(text: &str, locales: Vec<Locale>) -> DesktopEntry {
        DesktopEntry::parse_with(
            "ewe-files-app.desktop",
            Path::new("/usr/share/applications/ewe-files-app.desktop"),
            text,
            locales,
        )
        .unwrap()
    }

    #[test]
    fn localized_values() {
        let e = entry(FILES, loc("ka_GE.UTF-8"));
        assert_eq!(e.name(), "ewe ფაილები");
        assert_eq!(e.english_name().as_deref(), Some("ewe Files"));
        assert_eq!(e.comment().as_deref(), Some("ფაილები და საქაღალდეები"));
        assert_eq!(e.keywords(), vec!["საქაღალდე", "ფაილი"]);
        assert_eq!(e.generic_name().as_deref(), Some("File manager"), "untranslated falls back");
        assert_eq!(entry(FILES, loc("sr_RS@latin")).name(), "ewe Datoteke");
        assert_eq!(entry(FILES, loc("pt_BR.UTF-8")).name(), "ewe Arquivos");
        assert_eq!(entry(FILES, loc("pt_PT.UTF-8")).name(), "ewe Files");
        let en = entry(FILES, vec![]);
        assert_eq!(en.name(), "ewe Files");
        assert_eq!(en.comment().as_deref(), Some("Browse your files and folders"));
        // LANGUAGE order: the first that has a translation wins
        let two: Vec<Locale> = ["de", "ka"].iter().filter_map(|s| Locale::parse(s)).collect();
        assert_eq!(entry(FILES, two).name(), "ewe ფაილები");
    }

    #[test]
    fn fields_and_actions() {
        let e = entry(FILES, loc("ka"));
        assert_eq!(e.kind(), Kind::Application);
        assert_eq!(e.icon().as_deref(), Some("ewe-files"));
        assert_eq!(e.mime_types(), vec!["inode/directory", "application/zip"]);
        assert_eq!(e.categories(), vec!["System", "FileManager"]);
        assert_eq!(e.startup_wm_class().as_deref(), Some("ewe-files-app"));
        assert!(e.should_show());
        let actions = e.actions();
        assert_eq!(actions.len(), 1, "an action without a group is dropped");
        assert_eq!(actions[0].name, "ახალი ფანჯარა");
        assert_eq!(e.action_command("new-window").unwrap(), vec!["ewe-files-app", "--new-window"]);
        let hidden = entry("[Desktop Entry]\nType=Application\nName=x\nExec=x\nNoDisplay=true\n", vec![]);
        assert!(!hidden.should_show());
        let gone = entry("[Desktop Entry]\nType=Application\nName=x\nExec=x\nTryExec=/nonexistent/x\n", vec![]);
        assert!(!gone.should_show());
        assert!(DesktopEntry::parse_with("x", Path::new("/x"), "[Other]\nName=x\n", vec![]).is_none());
    }

    #[test]
    fn lists_and_escapes() {
        assert_eq!(split_list("a;b\\;c;;d"), vec!["a", "b;c", "d"]);
        assert_eq!(split_list("a\\sb;"), vec!["a b"]);
        assert_eq!(unescape("a\\\\b\\nc\\q"), "a\\b\nc\\q");
    }

    #[test]
    fn exec_splitting() {
        assert_eq!(split_exec("foo --bar  baz").unwrap(), vec!["foo", "--bar", "baz"]);
        assert_eq!(
            split_exec(r#""/opt/My App/run" "a \"b\" \$HOME \\ \`x\`""#).unwrap(),
            vec!["/opt/My App/run", r#"a "b" $HOME \ `x`"#]
        );
        assert_eq!(split_exec(r#"sh -c "echo ''""#).unwrap(), vec!["sh", "-c", "echo ''"]);
        assert_eq!(split_exec(r#"x """#).unwrap(), vec!["x", ""]);
        assert!(split_exec(r#"x "open"#).is_none());
    }

    #[test]
    fn exec_expansion() {
        let k = Path::new("/usr/share/applications/x.desktop");
        let t = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let files = t(&["/home/me/a b.png", "file:///home/me/c.txt", "https://example.org/x"]);
        assert_eq!(
            expand_exec("viewer %F", &files, None, "V", k).unwrap(),
            vec![t(&["viewer", "/home/me/a b.png", "/home/me/c.txt"])]
        );
        assert_eq!(
            expand_exec("viewer %U", &files, None, "V", k).unwrap(),
            vec![t(&["viewer", "file:///home/me/a%20b.png", "file:///home/me/c.txt", "https://example.org/x"])]
        );
        // %f with several targets: one run each
        let runs = expand_exec("viewer --one %f", &files[..2], None, "V", k).unwrap();
        assert_eq!(runs, vec![t(&["viewer", "--one", "/home/me/a b.png"]), t(&["viewer", "--one", "/home/me/c.txt"])]);
        // no targets: the code vanishes
        assert_eq!(expand_exec("viewer %u", &[], None, "V", k).unwrap(), vec![t(&["viewer"])]);
        // %i %c %k %% and deprecated codes
        assert_eq!(
            expand_exec("app %i --title=%c --from %k 100%% %d %m", &[], Some("app-icon"), "My App", k).unwrap(),
            vec![t(&[
                "app",
                "--icon",
                "app-icon",
                "--title=My App",
                "--from",
                "/usr/share/applications/x.desktop",
                "100%"
            ])]
        );
        // targets with nothing to take them are not appended (the spec)
        assert_eq!(expand_exec("kitty", &files, None, "K", k).unwrap(), vec![t(&["kitty"])]);
        assert!(expand_exec("\"broken", &[], None, "x", k).is_none());
        assert!(expand_exec("%f", &[], None, "x", k).is_none());
    }

    #[test]
    fn lookup_and_precedence() {
        let dir = tempfile::tempdir().unwrap();
        let user = dir.path().join("user/applications");
        let sys = dir.path().join("sys/applications");
        std::fs::create_dir_all(user.join("kde")).unwrap();
        std::fs::create_dir_all(&sys).unwrap();
        let mk = |p: PathBuf, name: &str, extra: &str| {
            std::fs::write(p, format!("[Desktop Entry]\nType=Application\nName={name}\nExec=x\n{extra}")).unwrap()
        };
        mk(sys.join("a.desktop"), "A system", "");
        mk(user.join("a.desktop"), "A user", "NoDisplay=true\n");
        mk(sys.join("b.desktop"), "B", "StartupWMClass=Bee\n");
        mk(user.join("kde").join("foo.desktop"), "Foo", "");
        mk(sys.join("org.gnome.Nautilus.desktop"), "Files", "");
        std::fs::write(sys.join("notes.txt"), "not an entry").unwrap();
        let dirs = vec![user.clone(), sys.clone()];

        assert_eq!(find_in("a.desktop", &dirs).unwrap().get("Name").as_deref(), Some("A user"));
        assert_eq!(find_in("b", &dirs).unwrap().id, "b.desktop");
        let kde = find_in("kde-foo.desktop", &dirs).unwrap();
        assert_eq!(kde.id, "kde-foo.desktop");
        assert_eq!(kde.path, user.join("kde/foo.desktop"));
        assert!(find_in("missing.desktop", &dirs).is_none());

        let every = all_in(&dirs);
        let ids: Vec<&str> = every.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, vec!["a.desktop", "kde-foo.desktop", "b.desktop", "org.gnome.Nautilus.desktop"]);
        assert!(!every[0].should_show(), "the user's NoDisplay copy hides the system one");

        assert_eq!(for_window_class("bee", &every).unwrap().id, "b.desktop");
        assert_eq!(for_window_class("org.gnome.Nautilus", &every).unwrap().id, "org.gnome.Nautilus.desktop");
        assert_eq!(for_window_class("nautilus", &every).unwrap().id, "org.gnome.Nautilus.desktop");
        assert!(for_window_class("", &every).is_none());
    }
}
