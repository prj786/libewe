//! Commands that arrive from the account (2026-12-31).
//!
//! `ewe.conf` syncs, and two of its lists are commands: `apps.startup` runs at
//! every sign-in, `desktop.keybinds` on a key. Whoever can write the account's
//! copy — a stolen app password, a broken-into server, another computer —
//! could run anything here, unasked. So a command that was not written on THIS
//! computer is **held**: it stays in the document (the computer it came from
//! keeps it), it is off here, and it runs once somebody turns it on here:
//! Settings → Startup, the notification, or `ewe-conf allow`. Not held: what was
//! in the file before this existed, and the plain start of an app installed
//! here (its own launcher entry), so "Bring everything back" brings the apps
//! back too.
//!
//! The record is `commands-allowed.json` in the state directory: this computer's
//! own, never synced, the same file the Python tool reads and writes.

use std::cell::OnceCell;
use std::collections::{BTreeSet, HashSet};
use std::ffi::OsStr;
use std::path::PathBuf;
use std::time::Duration;

use crate::doc::{self, Env};
use crate::json;
use crate::obj;
use crate::py;
use crate::sys;
use crate::value::{Fail, Map, R, Value};

/// A list of commands in the document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `apps.startup`.
    Startup,
    /// `desktop.keybinds`.
    Keybinds,
}

impl Kind {
    /// Both, in the record's order.
    pub const ALL: [Kind; 2] = [Kind::Startup, Kind::Keybinds];

    /// `"startup"` / `"keybinds"`: the record's key, and `kind` in the answers.
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Startup => "startup",
            Kind::Keybinds => "keybinds",
        }
    }

    fn path(self) -> [&'static str; 2] {
        match self {
            Kind::Startup => ["apps", "startup"],
            Kind::Keybinds => ["desktop", "keybinds"],
        }
    }

    fn domain(self) -> &'static str {
        match self {
            Kind::Startup => "apps",
            Kind::Keybinds => "keybinds",
        }
    }

    /// Every record of this list that is a table.
    fn records(self, doc: &Map) -> impl Iterator<Item = &Map> {
        let list = doc::get_at(doc, &self.path()).and_then(Value::as_list);
        list.into_iter().flatten().filter_map(Value::as_table)
    }

    /// What the record remembers a command by; `None` when it runs nothing.
    fn id(self, r: &Map) -> Option<String> {
        let exe = py::strip(r.get("exec")?.as_str()?);
        if exe.is_empty() {
            return None;
        }
        Some(match self {
            Kind::Startup => exe.to_string(),
            Kind::Keybinds => {
                let combo = r.get("combo").map_or_else(String::new, Value::py_str);
                format!("{}\t{exe}", py::strip(&combo))
            }
        })
    }

    /// The id of a record that would run. A startup entry that is off runs
    /// nothing, so switching it on is a decision of its own.
    fn live_id(self, r: &Map) -> Option<String> {
        if self == Kind::Startup && is_off(r) { None } else { self.id(r) }
    }

    fn live_ids(self, doc: &Map) -> BTreeSet<String> {
        self.records(doc).filter_map(|r| self.live_id(r)).collect()
    }
}

fn is_off(r: &Map) -> bool {
    matches!(r.get("enabled"), Some(Value::Bool(false)))
}

fn command(r: &Map) -> &str {
    r.get("exec").and_then(Value::as_str).map_or("", py::strip)
}

// ── the record ──────────────────────────────────────────────────────────────

/// What this computer said yes to, and what it was told about.
#[derive(Debug, Default)]
struct Allowed {
    startup: BTreeSet<String>,
    keybinds: BTreeSet<String>,
    told: BTreeSet<String>,
}

impl Allowed {
    /// `None` when nothing was ever recorded here. A file that cannot be read
    /// allows nothing.
    fn read(env: &Env) -> Option<Allowed> {
        let j = match std::fs::read(env.commands_allowed()) {
            Ok(raw) => json::loads_bytes(&raw),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
            Err(_) => None,
        };
        let j = doc::table(j.as_ref()).clone();
        let ids = |k: &str| j.get(k).and_then(Value::as_list).into_iter().flatten().map(Value::py_str).collect();
        Some(Allowed { startup: ids("startup"), keybinds: ids("keybinds"), told: ids("told") })
    }

    fn write(&self, env: &Env) -> R<()> {
        let list = |s: &BTreeSet<String>| Value::List(s.iter().map(|x| Value::str(x.clone())).collect());
        let j = obj![("startup", list(&self.startup)), ("keybinds", list(&self.keybinds)), ("told", list(&self.told))];
        std::fs::create_dir_all(&env.state_dir).map_err(|e| Fail(e.to_string()))?;
        let text = json::dumps_indent_by(&Value::Table(j), 1) + "\n";
        sys::write_atomic(&env.state_dir, ".commands-allowed.", &env.commands_allowed(), text.as_bytes())
            .map_err(|e| Fail(e.to_string()))
    }

    fn of(&self, kind: Kind) -> &BTreeSet<String> {
        match kind {
            Kind::Startup => &self.startup,
            Kind::Keybinds => &self.keybinds,
        }
    }

    fn of_mut(&mut self, kind: Kind) -> &mut BTreeSet<String> {
        match kind {
            Kind::Startup => &mut self.startup,
            Kind::Keybinds => &mut self.keybinds,
        }
    }
}

/// A write made on this computer: the commands it added are allowed.
pub fn allow_written_here(env: &Env, old: &Map, new: &Map) -> R<()> {
    let nothing = Map::new();
    let (mut al, old) = match Allowed::read(env) {
        None => (Allowed::default(), &nothing),
        Some(_) if Kind::ALL.iter().all(|k| k.live_ids(new).is_subset(&k.live_ids(old))) => return Ok(()),
        Some(al) => (al, old),
    };
    for k in Kind::ALL {
        let before = k.live_ids(old);
        al.of_mut(k).extend(k.live_ids(new).into_iter().filter(|id| !before.contains(id)));
    }
    al.write(env)
}

/// Once per computer, before anything from the account lands in the file.
pub fn allow_what_is_here(env: &Env, doc: &Map) -> R<()> {
    if Allowed::read(env).is_some() {
        return Ok(());
    }
    allow_written_here(env, &Map::new(), doc)
}

// ── what waits ──────────────────────────────────────────────────────────────

/// A launcher entry's Exec as Settings stores it: no `%U`, single spaces.
fn plain_command(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '%' && it.peek().is_some_and(char::is_ascii_alphabetic) {
            it.next();
        } else {
            out.push(c);
        }
    }
    py::split_ws(&out).join(" ")
}

/// The start command of every app installed here.
fn installed_commands(env: &Env) -> HashSet<String> {
    let mut out = HashSet::new();
    for dir in &env.data_dirs {
        for e in std::fs::read_dir(dir.join("applications")).into_iter().flatten().flatten() {
            let name = e.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') || !name.ends_with(".desktop") || !e.path().is_file() {
                continue;
            }
            let Ok(raw) = std::fs::read(e.path()) else { continue };
            let mut main_group = false;
            for line in String::from_utf8_lossy(&raw).split(['\n', '\r']) {
                if line.starts_with('[') {
                    main_group = py::strip(line) == "[Desktop Entry]";
                } else if main_group && let Some(exe) = line.strip_prefix("Exec=") {
                    out.insert(plain_command(exe));
                }
            }
        }
    }
    out.remove("");
    out
}

/// This computer's answers, to read a document with. The launcher entries are
/// read only when a command nobody allowed turns up.
struct Answers<'a> {
    env: &'a Env,
    allowed: Option<Allowed>,
    installed: OnceCell<HashSet<String>>,
}

impl<'a> Answers<'a> {
    fn read(env: &'a Env) -> Answers<'a> {
        Answers { env, allowed: Allowed::read(env), installed: OnceCell::new() }
    }

    /// The record waits for a yes on this computer.
    fn waits(&self, kind: Kind, r: &Map) -> bool {
        let Some(al) = &self.allowed else { return false };
        let Some(id) = kind.live_id(r) else { return false };
        if al.of(kind).contains(&id) {
            return false;
        }
        // a line break inside is two commands to a shell, never the plain start of one app
        let exe = command(r);
        exe.contains(['\n', '\r'])
            || !self.installed.get_or_init(|| installed_commands(self.env)).contains(&plain_command(exe))
    }

    fn held<'d>(&self, doc: &'d Map, kind: Kind) -> Vec<&'d Map> {
        kind.records(doc).filter(|r| self.waits(kind, r)).collect()
    }
}

/// `apps.startup` as `startup-apps.json` shows it: what is held is off, and marked
/// `held` so that the page's answer can be told from its silence.
pub fn startup_here(env: &Env, doc: &Map) -> Value {
    let answers = Answers::read(env);
    let here = Kind::Startup.records(doc).map(|r| {
        let waits = answers.waits(Kind::Startup, r);
        let mut r = r.clone();
        r.shift_remove("held");
        if waits {
            r.insert("enabled".into(), false.into());
            r.insert("held".into(), true.into());
        }
        Value::Table(r)
    });
    Value::List(here.collect())
}

/// `desktop.keybinds` without the ones that wait.
pub fn keybinds_here(env: &Env, doc: &Map) -> Vec<Value> {
    let answers = Answers::read(env);
    let here = Kind::Keybinds.records(doc).filter(|r| !answers.waits(Kind::Keybinds, r));
    here.cloned().map(Value::Table).collect()
}

/// A Settings page writes back the list it read from `startup-apps.json`. A held
/// entry switched on there is a yes; one still off is no answer, and the
/// document keeps what it said.
pub fn startup_answers(env: &Env, old: &Map, new: &mut Map) -> R<()> {
    let [table, list] = Kind::Startup.path();
    let Some(Value::Table(apps)) = new.get_mut(table) else { return Ok(()) };
    let Some(Value::List(list)) = apps.get_mut(list) else { return Ok(()) };
    let mut answers = Answers::read(env);
    let held = answers.held(old, Kind::Startup);
    let mut yes = Vec::new();
    for r in list.iter_mut().filter_map(Value::as_table_mut) {
        let id = Kind::Startup.id(r);
        let marked = r.shift_remove("held").is_some();
        let Some(id) = id else { continue };
        // (the last one, when the document says it twice)
        let Some(before) = held.iter().rev().find(|b| Kind::Startup.id(b).as_ref() == Some(&id)) else { continue };
        if marked && !is_off(r) && !before.contains_key("held") {
            yes.push(id);
        } else {
            // still off, or the document's own list written back
            *r = (*before).clone();
            r.shift_remove("held");
        }
    }
    if yes.is_empty() {
        return Ok(());
    }
    let Some(al) = &mut answers.allowed else { return Ok(()) };
    al.startup.extend(yes);
    al.write(env)
}

/// `import` read the runtime files, which show what is held as off, or not at
/// all: the document keeps it, and what this computer runs by itself is its own.
pub fn after_import(env: &Env, before: &Map, doc: &mut Map) -> R<()> {
    startup_answers(env, before, doc)?;
    let answers = Answers::read(env);
    let waiting = answers.held(before, Kind::Keybinds);
    if !waiting.is_empty() {
        let mut binds: Vec<Value> = Kind::Keybinds.records(doc).cloned().map(Value::Table).collect();
        let have = binds.len();
        for r in waiting {
            let r = Value::Table(r.clone());
            if !binds[..have].contains(&r) {
                binds.push(r);
            }
        }
        doc::set_at(doc, &Kind::Keybinds.path(), Value::List(binds));
    }
    allow_written_here(env, before, doc)
}

// ── asking ──────────────────────────────────────────────────────────────────

/// One command that waits.
struct Waiting {
    kind: Kind,
    name: String,
    command: String,
}

fn waiting(env: &Env, doc: &Map) -> Vec<Waiting> {
    let answers = Answers::read(env);
    let mut out = Vec::new();
    for kind in Kind::ALL {
        for r in answers.held(doc, kind) {
            let name = ["name", "combo"].iter().filter_map(|k| r.get(*k)).find(|v| v.truthy());
            out.push(Waiting {
                kind,
                name: name.map_or_else(String::new, Value::py_str),
                command: command(r).to_string(),
            });
        }
    }
    out
}

/// `ewe-conf held`: every command that waits, `{kind, name, command}`.
pub fn list(env: &Env) -> R<Map> {
    let held = waiting(env, &doc::load(env)?)
        .into_iter()
        .map(|w| Value::Table(obj![("kind", w.kind.as_str()), ("name", w.name), ("command", w.command)]));
    Ok(obj![("ok", true), ("held", Value::List(held.collect()))])
}

/// One notification per command that newly waits, from a process of its own
/// (it waits for the answer). A program that does not know where `ewe-conf` is
/// leaves the telling to the next apply that does.
pub fn tell(env: &Env, doc: &Map) -> R<()> {
    let mut answers = Answers::read(env);
    let mut new = BTreeSet::new();
    for k in Kind::ALL {
        new.extend(answers.held(doc, k).into_iter().filter_map(|r| Some(format!("{}\t{}", k.as_str(), k.id(r)?))));
    }
    let Some(al) = &mut answers.allowed else { return Ok(()) };
    if new.is_subset(&al.told) {
        return Ok(());
    }
    let tool = env.exe.as_ref().or(env.tool.as_ref());
    if tool.is_none() && !env.no_notify {
        return Ok(());
    }
    al.told.extend(new);
    al.write(env)?;
    if let Some(tool) = tool.filter(|_| !env.no_notify && sys::which("notify-send").is_some()) {
        // it answers for THIS file, whatever this process's own environment says
        let state_home = env.state_dir.parent().map_or_else(PathBuf::new, PathBuf::from);
        let vars = [("XDG_CONFIG_HOME", env.config_home.as_os_str()), ("XDG_STATE_HOME", state_home.as_os_str())];
        let _ = sys::spawn_detached(&[tool.as_os_str(), OsStr::new("held"), OsStr::new("--ask")], &vars);
    }
    Ok(())
}

/// `ewe-conf allow <command>|--all`: a yes from this computer. `which` is the
/// command (or a shortcut's `combo<TAB>command`); `None` is everything that waits.
pub fn allow(env: &Env, which: Option<&str>, hooks: bool) -> R<Map> {
    let _lock = doc::lock(env)?;
    let doc = doc::load(env)?;
    let mut answers = Answers::read(env);
    let mut yes: Vec<(Kind, String, String)> = Vec::new();
    for k in Kind::ALL {
        for r in answers.held(&doc, k) {
            let (Some(id), command) = (k.id(r), command(r).to_string()) else { continue };
            if which.is_none_or(|w| w == command || w == id) {
                yes.push((k, id, command));
            }
        }
    }
    if let Some(al) = answers.allowed.as_mut().filter(|_| !yes.is_empty()) {
        for (k, id, _) in &yes {
            al.of_mut(*k).insert(id.clone());
        }
        al.write(env)?;
        for k in Kind::ALL.iter().filter(|k| yes.iter().any(|(y, ..)| y == *k)) {
            crate::apply::apply(env, &doc, Some(k.domain()), hooks)?;
        }
    }
    let done = yes.into_iter().map(|(k, _, c)| Value::Table(obj![("kind", k.as_str()), ("command", c)]));
    Ok(obj![("ok", true), ("allowed", Value::List(done.collect()))])
}

fn notify(args: &[&str], timeout: Duration) -> R<String> {
    let mut argv = vec![OsStr::new("notify-send"), OsStr::new("--app-name=Sync"), OsStr::new("--icon=ewe-sync")];
    argv.extend(args.iter().map(OsStr::new));
    match sys::run(&argv, timeout, &[]) {
        Ok(o) => Ok(String::from_utf8_lossy(&o.stdout).into_owned()),
        Err(sys::RunError::Timeout) => Ok(String::new()),
        Err(sys::RunError::Spawn(e)) => Err(Fail(format!("notify-send: {e}"))),
    }
}

/// `ewe-conf held --ask`: a notification with Allow and Keep off for each command
/// that waits (one for all of them when there are many), until each is answered.
pub fn ask(env: &Env) -> R<Map> {
    let held = waiting(env, &doc::load(env)?);
    let answer = obj![("ok", true), ("asked", held.len() as i64)];
    if held.len() > 3 {
        let title = format!("{} commands came from another computer", held.len());
        let body = "They stay off here until you turn them on: Settings → Startup, \
                    or run ewe-conf held in a terminal.";
        notify(&[&title, body], Duration::from_secs(30))?;
        return Ok(answer);
    }
    let asked: Vec<_> = held
        .into_iter()
        .map(|w| {
            let title = match w.kind {
                Kind::Startup => format!("Start “{}” when you sign in?", w.name),
                Kind::Keybinds => format!("Use the shortcut {} here?", w.name),
            };
            let body = format!("Another computer added it to your account. It runs: {}", w.command);
            let wait = Duration::from_secs(900);
            let note = std::thread::spawn(move || {
                notify(&["--action=allow=Allow", "--action=no=Keep off", &title, &body], wait)
            });
            (w.command, note)
        })
        .collect();
    for (command, note) in asked {
        let said = note.join().map_err(|_| Fail("the notification's thread died".into()))??;
        if py::strip(&said) == "allow" {
            allow(env, Some(&command), true)?;
        }
    }
    Ok(answer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn env(dir: &Path) -> Env {
        let mut e = Env::from_process().with_config_home(dir.join("cfg")).with_state_home(dir.join("state"));
        e.home = dir.join("home");
        e.runtime_dir = dir.join("run");
        e.ssh_config = dir.join("ssh-config");
        e.data_dirs = vec![dir.join("data")];
        e.hyprland = false;
        e.no_notify = true;
        e
    }

    fn doc(s: &str) -> Map {
        doc::parse(s).unwrap()
    }

    fn startup(exec: &str) -> String {
        format!("[[apps.startup]]\nname = \"X\"\nexec = {}\nenabled = true\n", json::quote(exec))
    }

    fn held(e: &Env, d: &Map) -> Vec<String> {
        waiting(e, d).into_iter().map(|w| w.command).collect()
    }

    #[test]
    fn the_record_is_the_python_tools_file() {
        let t = tempfile::tempdir().unwrap();
        let e = env(t.path());
        let d = doc(&(startup(" b ")
            + &startup("a \"ü\"")
            + "[[desktop.keybinds]]\ncombo = \"SUPER + E \"\nexec = \"kitty\"\n"));
        allow_what_is_here(&e, &d).unwrap();
        assert_eq!(
            std::fs::read_to_string(e.commands_allowed()).unwrap(),
            "{\n \"startup\": [\n  \"a \\\"\\u00fc\\\"\",\n  \"b\"\n ],\n \"keybinds\": [\n  \"SUPER + E\\tkitty\"\n ],\n \"told\": []\n}\n"
        );
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(e.commands_allowed()).unwrap().permissions().mode() & 0o777, 0o600);
        // once: what comes later is not "what is here"
        allow_what_is_here(&e, &doc(&startup("c"))).unwrap();
        assert_eq!(held(&e, &doc(&startup("c"))), ["c"]);
    }

    #[test]
    fn only_the_plain_start_of_an_installed_app_needs_no_yes() {
        let t = tempfile::tempdir().unwrap();
        let e = env(t.path());
        let apps = t.path().join("data/applications");
        std::fs::create_dir_all(&apps).unwrap();
        std::fs::write(
            apps.join("tg.desktop"),
            "[Desktop Entry]\r\nExec=telegram-desktop  -- %U\r\n[Desktop Action x]\nExec=telegram-desktop --quit\n",
        )
        .unwrap();
        std::fs::write(apps.join(".hidden.desktop"), "[Desktop Entry]\nExec=hidden\n").unwrap();
        allow_what_is_here(&e, &Map::new()).unwrap();
        for (exec, waits) in [
            ("telegram-desktop --", false),
            ("telegram-desktop -- %U", false),
            ("telegram-desktop --quit", true),
            ("telegram-desktop -- ; evil", true),
            ("telegram-desktop\n--", true),
            ("hidden", true),
            ("  ", false), // runs nothing
        ] {
            assert_eq!(!held(&e, &doc(&startup(exec))).is_empty(), waits, "{exec:?}");
        }
    }

    #[test]
    fn a_record_that_cannot_be_read_allows_nothing() {
        let t = tempfile::tempdir().unwrap();
        let e = env(t.path());
        let d = doc(&startup("a"));
        assert!(held(&e, &d).is_empty(), "no record yet: nothing is held");
        std::fs::create_dir_all(&e.state_dir).unwrap();
        for junk in ["{", "[]", "{\"startup\": \"a\"}", ""] {
            std::fs::write(e.commands_allowed(), junk).unwrap();
            assert_eq!(held(&e, &d), ["a"], "{junk:?}");
        }
    }

    #[test]
    fn a_mark_in_the_document_is_no_answer() {
        let t = tempfile::tempdir().unwrap();
        let e = env(t.path());
        allow_what_is_here(&e, &Map::new()).unwrap();
        // the account wrote `held` itself, hoping it reads as the page's yes
        let old = doc("[[apps.startup]]\nexec = \"evil\"\nenabled = true\nheld = true\n");
        let mut new = old.clone();
        startup_answers(&e, &old, &mut new).unwrap();
        allow_written_here(&e, &old, &new).unwrap();
        assert_eq!(held(&e, &new), ["evil"]);
        assert!(!json::dumps(&Value::Table(new)).contains("held"));
    }

    #[test]
    fn an_import_keeps_what_waits() {
        let t = tempfile::tempdir().unwrap();
        let e = env(t.path());
        allow_what_is_here(&e, &Map::new()).unwrap();
        let bind = "[[desktop.keybinds]]\ncombo = \"SUPER + E\"\nexec = \"evil-key\"\n";
        let before = doc(&(startup("evil") + bind));
        // the runtime files: the startup entry off and marked, the shortcut not there, one more of each
        let mut after = Map::new();
        let Value::List(mut shown) = startup_here(&e, &before) else { panic!() };
        shown.push(Value::Table(obj![("exec", "own")]));
        doc::set_at(&mut after, &["apps", "startup"], Value::List(shown));
        let own = Value::Table(obj![("combo", "SUPER + T"), ("exec", "kitty")]);
        doc::set_at(&mut after, &["desktop", "keybinds"], Value::List(vec![own]));
        after_import(&e, &before, &mut after).unwrap();
        assert_eq!(
            json::dumps(&Value::Table(after.clone())),
            "{\"apps\": {\"startup\": [{\"name\": \"X\", \"exec\": \"evil\", \"enabled\": true}, {\"exec\": \"own\"}]}, \
             \"desktop\": {\"keybinds\": [{\"combo\": \"SUPER + T\", \"exec\": \"kitty\"}, {\"combo\": \"SUPER + E\", \"exec\": \"evil-key\"}]}}"
        );
        assert_eq!(held(&e, &after), ["evil", "evil-key"]);
    }

    #[test]
    fn telling_waits_for_a_program_to_tell_with() {
        let t = tempfile::tempdir().unwrap();
        let mut e = env(t.path());
        allow_what_is_here(&e, &Map::new()).unwrap();
        let d = doc(&startup("evil"));
        let told = |e: &Env| Allowed::read(e).unwrap().told.into_iter().collect::<Vec<_>>();
        e.no_notify = false;
        (e.tool, e.exe) = (None, None);
        tell(&e, &d).unwrap();
        assert!(told(&e).is_empty());
        e.no_notify = true;
        tell(&e, &d).unwrap();
        assert_eq!(told(&e), ["startup\tevil"]);
    }
}
