//! Where the file is, reading it, and writing it: atomically (a temp file
//! renamed over the old one), under the lock every writer takes, never
//! anything that does not read back, with each write's heals (the app
//! manifest's sources, credentials in URLs).

use std::path::{Path, PathBuf};

use crate::py;
use crate::schema;
use crate::sys;
use crate::toml_out;
use crate::value::{Fail, Map, R, Value};

/// Every place the tool reads or writes, resolved once. [`Env::from_process`]
/// reads the environment the way the CLI always has; a library caller (or a
/// test) builds one with its own directories.
#[derive(Debug, Clone)]
pub struct Env {
    /// `$HOME`.
    pub home: PathBuf,
    /// `$XDG_CONFIG_HOME` (or `~/.config`).
    pub config_home: PathBuf,
    /// `$XDG_STATE_HOME/ewe` (or `~/.local/state/ewe`): the sync record, base and log.
    pub state_dir: PathBuf,
    /// `$XDG_RUNTIME_DIR` (or `/tmp`): the push stamp and the settle lock.
    pub runtime_dir: PathBuf,
    /// `$EWE_CONF_SSH_CONFIG` (or `~/.ssh/config`).
    pub ssh_config: PathBuf,
    /// `$EWE_CONF_MACHINE_ID_FILE` (or `/etc/machine-id`).
    pub machine_id_file: Option<PathBuf>,
    /// The `ewe-conf` program this runs as, as invoked (its siblings
    /// `ewe-theme`, `ewe-ime`, `ewe-auth`, `ewe-cloud` are found beside it;
    /// a write's auto-sync runs it). `None`: siblings come from `PATH`.
    pub tool: Option<PathBuf>,
    /// The running `ewe-conf` binary itself (the CLI sets it): what a
    /// write's auto-sync runs. [`Env::tool`] is the path as invoked, which
    /// Python's `abspath(__file__)` collapses lexically — the shell's
    /// `~/.config/quickshell/../../bin/ewe-conf` became `~/bin/ewe-conf`, and
    /// the auto-sync after such a write never started.
    pub exe: Option<PathBuf>,
    /// `$EWE_CONF_DRIVE_BASE` (tests point it at a mock Drive).
    pub drive_base: String,
    /// `$EWE_CONF_TEST_TOKEN` (tests only: skips the credential brokers).
    pub test_token: Option<String>,
    /// A Hyprland session is running (`$HYPRLAND_INSTANCE_SIGNATURE`).
    pub hyprland: bool,
    /// `$EWE_IME_SELF=1`: ewe-ime is the writer and applies next.
    pub ime_self: bool,
    /// `$XDG_DATA_HOME` and `$XDG_DATA_DIRS`: the installed apps' launcher
    /// entries ([`crate::held`]).
    pub data_dirs: Vec<PathBuf>,
    /// `$EWE_CONF_NO_NOTIFY` (tests): no notification about held commands.
    pub no_notify: bool,
}

fn var(name: &str) -> Option<String> {
    std::env::var_os(name).map(|v| py::decode_surrogateescape(v.as_encoded_bytes()))
}

fn nonempty(name: &str) -> Option<String> {
    var(name).filter(|v| !v.is_empty())
}

impl Env {
    /// The environment of this process.
    pub fn from_process() -> Env {
        let home = PathBuf::from(var("HOME").unwrap_or_else(sys::passwd_home));
        let config_home = nonempty("XDG_CONFIG_HOME").map_or_else(|| home.join(".config"), PathBuf::from);
        let state_home = nonempty("XDG_STATE_HOME").map_or_else(|| home.join(".local").join("state"), PathBuf::from);
        let runtime_dir = PathBuf::from(nonempty("XDG_RUNTIME_DIR").unwrap_or_else(|| "/tmp".into()));
        let ssh_config = var("EWE_CONF_SSH_CONFIG").map_or_else(|| home.join(".ssh").join("config"), PathBuf::from);
        let data_home = nonempty("XDG_DATA_HOME").map_or_else(|| home.join(".local").join("share"), PathBuf::from);
        let data_dirs = nonempty("XDG_DATA_DIRS").unwrap_or_else(|| "/usr/local/share:/usr/share".into());
        let data_dirs = data_dirs.split(':').filter(|d| !d.is_empty()).map(PathBuf::from);
        let data_dirs = std::iter::once(data_home).chain(data_dirs).collect();
        Env {
            home,
            config_home,
            state_dir: state_home.join("ewe"),
            runtime_dir,
            ssh_config,
            machine_id_file: nonempty("EWE_CONF_MACHINE_ID_FILE").map(PathBuf::from),
            tool: None,
            exe: None,
            drive_base: var("EWE_CONF_DRIVE_BASE").unwrap_or_else(|| "https://www.googleapis.com".into()),
            test_token: nonempty("EWE_CONF_TEST_TOKEN"),
            hyprland: nonempty("HYPRLAND_INSTANCE_SIGNATURE").is_some(),
            ime_self: var("EWE_IME_SELF").as_deref() == Some("1"),
            data_dirs,
            no_notify: nonempty("EWE_CONF_NO_NOTIFY").is_some(),
        }
    }

    /// The same environment with another `XDG_CONFIG_HOME`.
    pub fn with_config_home(mut self, dir: impl Into<PathBuf>) -> Env {
        self.config_home = dir.into();
        self
    }

    /// The same environment with another `XDG_STATE_HOME`.
    pub fn with_state_home(mut self, dir: impl Into<PathBuf>) -> Env {
        self.state_dir = dir.into().join("ewe");
        self
    }

    /// The same environment with the `ewe-conf` program to run as.
    pub fn with_tool(mut self, tool: Option<PathBuf>) -> Env {
        self.tool = tool;
        self
    }

    /// The same environment, running as this `ewe-conf` binary ([`Env::exe`]).
    pub fn with_exe(mut self, exe: Option<PathBuf>) -> Env {
        self.exe = exe;
        self
    }

    /// `~/.config/ewe`.
    pub fn ewe_dir(&self) -> PathBuf {
        self.config_home.join("ewe")
    }
    /// `~/.config/ewe/ewe.conf`.
    pub fn conf(&self) -> PathBuf {
        self.ewe_dir().join("ewe.conf")
    }
    /// `~/.config/quickshell`: the shell's JSON copies.
    pub fn qs(&self) -> PathBuf {
        self.config_home.join("quickshell")
    }
    /// `~/.config/hypr/generated`.
    pub fn hypr_gen(&self) -> PathBuf {
        self.config_home.join("hypr").join("generated")
    }
    /// `~/.config/ewe/cloud.json` (written by ewe-cloud at sign-in).
    pub fn cloud_meta(&self) -> PathBuf {
        self.ewe_dir().join("cloud.json")
    }
    /// The sync record.
    pub fn sync_state(&self) -> PathBuf {
        self.state_dir.join("sync.json")
    }
    /// The copy this machine and the account last agreed on.
    pub fn sync_base(&self) -> PathBuf {
        self.state_dir.join("sync-base.conf")
    }
    /// The commands this computer said yes to ([`crate::held`]).
    pub fn commands_allowed(&self) -> PathBuf {
        self.state_dir.join("commands-allowed.json")
    }
    /// One JSON line per sync verb.
    pub fn sync_log(&self) -> PathBuf {
        self.state_dir.join("sync.log")
    }
    /// One sync at a time per machine.
    pub fn sync_lock(&self) -> PathBuf {
        self.state_dir.join(".sync.lock")
    }
    /// When this machine last pushed (the 30 s throttle).
    pub fn push_stamp(&self) -> PathBuf {
        self.runtime_dir.join("ewe-conf-push.stamp")
    }
    /// One settling sync per session.
    pub fn settle_lock(&self) -> PathBuf {
        self.runtime_dir.join("ewe-conf-settle.lock")
    }

    /// The tool's directory as invoked (Python's `dirname(abspath(__file__))`).
    pub fn tool_dir(&self) -> Option<PathBuf> {
        self.tool.as_ref().and_then(|t| t.parent().map(Path::to_path_buf))
    }

    /// The tool's real directory (`dirname(realpath(__file__))`).
    pub fn tool_real_dir(&self) -> Option<PathBuf> {
        let t = self.tool.as_ref()?;
        std::fs::canonicalize(t).ok().and_then(|p| p.parent().map(Path::to_path_buf))
    }
}

// ── keys ────────────────────────────────────────────────────────────────────

/// Split a dotted key the TOML way: a quoted part keeps its dots
/// (`plugins.settings."ewe.passwords".provider`); an empty part or a stray
/// quote is an error (`bad key: <key>`).
pub fn split_key(dotted: &str) -> Result<Vec<String>, String> {
    let bad = || format!("bad key: {dotted}");
    let chars: Vec<char> = dotted.chars().collect();
    let mut parts = Vec::new();
    let mut cur: Option<String> = None;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '"' || c == '\'' {
            let end = chars[i + 1..].iter().position(|&d| d == c).map(|p| p + i + 1);
            let Some(end) = end.filter(|_| cur.is_none()) else { return Err(bad()) };
            cur = Some(chars[i + 1..end].iter().collect());
            i = end + 1;
            if i < chars.len() && chars[i] != '.' {
                return Err(bad());
            }
            continue;
        }
        if c == '.' {
            match cur.take() {
                Some(p) if !p.is_empty() => parts.push(p),
                _ => return Err(bad()),
            }
        } else {
            cur.get_or_insert_with(String::new).push(c);
        }
        i += 1;
    }
    match cur {
        Some(p) if !p.is_empty() => parts.push(p),
        _ => return Err(bad()),
    }
    Ok(parts)
}

/// The table holding the last part of `parts`, if every table on the way is
/// there (Python's `dig(doc, key)`).
pub fn dig<'a, S: AsRef<str>>(doc: &'a Map, parts: &[S]) -> Option<&'a Map> {
    let (_, head) = parts.split_last()?;
    let mut node = doc;
    for p in head {
        node = node.get(p.as_ref())?.as_table()?;
    }
    Some(node)
}

/// The table holding the last part, creating (or replacing a non-table
/// with) an empty table on the way (`dig(doc, key, create=True)`).
pub fn dig_mut<'a, S: AsRef<str>>(doc: &'a mut Map, parts: &[S]) -> &'a mut Map {
    let head = parts.split_last().map_or(&[][..], |(_, h)| h);
    let mut node = doc;
    for p in head {
        let p = p.as_ref();
        if !node.get(p).is_some_and(Value::is_table) {
            node.insert(p.to_string(), Value::Table(Map::new()));
        }
        node = node.get_mut(p).and_then(Value::as_table_mut).expect("just made a table");
    }
    node
}

/// The value at `parts`, if present.
pub fn get_at<'a, S: AsRef<str>>(doc: &'a Map, parts: &[S]) -> Option<&'a Value> {
    dig(doc, parts)?.get(parts.last()?.as_ref())
}

/// The value at a dotted key (unquoted parts only; for the tool's own keys).
pub fn gv<'a>(doc: &'a Map, dotted: &str) -> Option<&'a Value> {
    get_at(doc, &dotted.split('.').collect::<Vec<_>>())
}

/// The table at `v`, or an empty one: the document may come from another
/// computer, and a value of another type where a table belongs is as good as
/// none.
pub fn table(v: Option<&Value>) -> &Map {
    static EMPTY: std::sync::OnceLock<Map> = std::sync::OnceLock::new();
    v.and_then(Value::as_table).unwrap_or_else(|| EMPTY.get_or_init(Map::new))
}

/// `(node or {}).get(last, default) if node else default` — the value at a
/// key, or `default`.
pub fn gv_or(doc: &Map, dotted: &str, default: Value) -> Value {
    gv(doc, dotted).cloned().unwrap_or(default)
}

/// Set the value at `parts`, creating tables on the way.
pub fn set_at<S: AsRef<str>>(doc: &mut Map, parts: &[S], v: Value) {
    if let Some(last) = parts.last() {
        dig_mut(doc, parts).insert(last.as_ref().to_string(), v);
    }
}

// ── reading ─────────────────────────────────────────────────────────────────

/// A TOML document, in its order. `Err` names what is wrong with it.
pub fn parse(text: &str) -> R<Map> {
    let t: toml::Table =
        text.parse().map_err(|e: toml::de::Error| Fail(format!("TOMLDecodeError: {}", e.message())))?;
    Ok(crate::toml_order::tomllib_order(text, crate::value::table_from_toml(t)))
}

/// A TOML document from bytes (UTF-8, as tomllib reads them).
pub fn parse_bytes(raw: &[u8]) -> R<Map> {
    let text = std::str::from_utf8(raw).map_err(|e| Fail(format!("TOMLDecodeError: {e}")))?;
    parse(text)
}

/// The document; `{schema = 1}` when there is no file yet.
pub fn load(env: &Env) -> R<Map> {
    match std::fs::read(env.conf()) {
        Ok(raw) => parse_bytes(&raw),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let mut m = Map::new();
            m.insert("schema".into(), Value::Int(schema::SCHEMA));
            Ok(m)
        }
        Err(e) => Err(Fail(format!("cannot read {}: {e}", env.conf().display()))),
    }
}

// ── writing ─────────────────────────────────────────────────────────────────

/// The exclusive lock every writer of the file holds (`~/.config/ewe/.lock`).
pub fn lock(env: &Env) -> R<sys::Lock> {
    std::fs::create_dir_all(env.ewe_dir()).map_err(|e| Fail(e.to_string()))?;
    sys::Lock::exclusive(&env.ewe_dir().join(".lock")).map_err(|e| Fail(e.to_string()))
}

/// Komble < 0.9.13 wrote the built package FILE PATH as `source`; fold any
/// such value to the words the readers expect (repo, aur, first-party,
/// appimage).
pub fn normalize_source(
    src: Option<&Value>,
    name: Option<&Value>,
    foreign: Option<&std::collections::HashSet<String>>,
) -> String {
    let s = match src {
        Some(v) if v.truthy() => v.py_str(),
        _ => String::new(),
    };
    if matches!(s.as_str(), "repo" | "aur" | "first-party" | "appimage") {
        return s;
    }
    if s.contains("/first-party/") || s.starts_with("first-party") {
        return "first-party".into();
    }
    if s.contains("/aur/") || s == "AUR" {
        return "aur".into();
    }
    let is_foreign = || foreign.is_some_and(|f| !f.is_empty() && matches!(name, Some(Value::Str(n)) if f.contains(n)));
    if s.starts_with('/') {
        return if is_foreign() { "aur" } else { "repo" }.into();
    }
    if s.is_empty() {
        return if is_foreign() { "aur" } else { "repo" }.into();
    }
    s
}

/// Every write heals the app list: entries from another machine's backup
/// keep whatever `source` that machine wrote, and nothing else rewrites them.
fn normalize_manifest(doc: &mut Map) {
    let Some(Value::Table(apps)) = doc.get_mut("apps") else { return };
    let Some(Value::Table(man)) = apps.get_mut("installed") else { return };
    let Some(Value::List(pkgs)) = man.get_mut("packages") else { return };
    for e in pkgs.iter_mut() {
        if let Value::Table(e) = e {
            let s = normalize_source(e.get("source"), e.get("package"), None);
            e.insert("source".into(), Value::Str(s));
        }
    }
}

/// A URL as the file may keep it. http(s): the whole user part goes (a name
/// alone is how a token is passed). Any other scheme keeps its user
/// (`ssh://git@host`) and loses the password.
pub fn no_credentials(url: &str) -> String {
    let stop = |c: char| matches!(c, '/' | '?' | '#') || c.is_whitespace() || ('\x1c'..='\x1f').contains(&c);
    // ^(https?://)[^/?#\s]*@  (case-insensitive)
    let lower = url.to_ascii_lowercase();
    let mut s = url.to_string();
    let scheme_len = if lower.starts_with("https://") {
        8
    } else if lower.starts_with("http://") {
        7
    } else {
        0
    };
    if scheme_len > 0 {
        let rest = &s[scheme_len..];
        let run = rest.find(stop).unwrap_or(rest.len());
        if let Some(at) = rest[..run].rfind('@') {
            s = format!("{}{}", &s[..scheme_len], &rest[at + 1..]);
        }
    }
    // ^([a-z][a-z0-9+.-]*://[^/?#@:\s]*):[^/?#\s]*@  (case-insensitive)
    let b = s.as_bytes();
    if b.first().is_some_and(u8::is_ascii_alphabetic) {
        let scheme_end = s.find(|c: char| !(c.is_ascii_alphanumeric() || "+.-".contains(c))).unwrap_or(s.len());
        if s[scheme_end..].starts_with("://") {
            let user_start = scheme_end + 3;
            let rest = &s[user_start..];
            let user_end = rest.find(|c: char| stop(c) || c == '@' || c == ':').unwrap_or(rest.len());
            if rest[user_end..].starts_with(':') {
                let after = &rest[user_end + 1..];
                let run = after.find(stop).unwrap_or(after.len());
                if let Some(at) = after[..run].rfind('@') {
                    s = format!("{}@{}", &s[..user_start + user_end], &after[at + 1..]);
                }
            }
        }
    }
    s
}

/// Every write: no credential rides in a URL the file keeps (it goes to the
/// account) — `plugins.sources` and a scheme's `source`.
fn strip_url_credentials(doc: &mut Map) {
    if let Some(Value::Table(p)) = doc.get_mut("plugins")
        && let Some(Value::Table(src)) = p.get_mut("sources")
    {
        for v in src.values_mut() {
            if let Value::Str(s) = v {
                *s = no_credentials(s);
            }
        }
    }
    if let Some(Value::Table(d)) = doc.get_mut("desktop")
        && let Some(Value::Table(t)) = d.get_mut("theme")
        && let Some(Value::List(schemes)) = t.get_mut("schemes")
    {
        for rec in schemes.iter_mut() {
            if let Value::Table(rec) = rec
                && let Some(Value::Str(s)) = rec.get_mut("source")
            {
                *s = no_credentials(s);
            }
        }
    }
}

/// Write the document: `schema = 1`, the heals, the emitter, a read-back
/// check (never persist what cannot be read back), then a temp file renamed
/// over the old one. The caller holds [`lock`].
pub fn save(env: &Env, doc: &mut Map) -> R<()> {
    doc.insert("schema".into(), Value::Int(schema::SCHEMA));
    normalize_manifest(doc);
    strip_url_credentials(doc);
    let dir = env.ewe_dir();
    std::fs::create_dir_all(&dir).map_err(|e| Fail(e.to_string()))?;
    let text = toml_out::emit(doc)?;
    parse(&text)?;
    sys::write_atomic(&dir, ".ewe.conf.", &env.conf(), text.as_bytes()).map_err(|e| Fail(e.to_string()))
}

/// Why `v` cannot go into the file, or `None`: TOML has no null, and half a
/// surrogate pair is not a character.
pub fn unwritable(v: &Value) -> Option<&'static str> {
    match v {
        Value::Null => Some("null has no place in ewe.conf (unset the key instead)"),
        Value::Str(s) => {
            s.chars().any(|c| py::lone_surrogate(c).is_some()).then_some("not text: half a surrogate pair")
        }
        Value::Table(t) => {
            for k in t.keys() {
                if k.chars().any(|c| py::lone_surrogate(c).is_some()) {
                    return Some("not text: half a surrogate pair");
                }
            }
            t.values().find_map(unwritable)
        }
        Value::List(l) => l.iter().find_map(unwritable),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_split_the_toml_way() {
        assert_eq!(split_key("a.b").unwrap(), vec!["a", "b"]);
        assert_eq!(split_key("plugins.settings.\"ewe.passwords\".provider").unwrap()[2], "ewe.passwords");
        assert_eq!(split_key("a.'b.c'").unwrap(), vec!["a", "b.c"]);
        for bad in ["", ".", "a.", ".a", "a..b", "a.\"b", "a.\"b\"c", "a\"b\"", "a.\"\""] {
            assert!(split_key(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn credentials_leave_urls() {
        for (url, want) in [
            ("https://user:s3cret@example.org/a.git", "https://example.org/a.git"),
            ("https://ghp_tokenAsUser@github.com/x/b.git", "https://github.com/x/b.git"),
            ("ssh://git:pw0rd@example.org/c.git", "ssh://git@example.org/c.git"),
            ("ssh://git@example.org:2222/d.git", "ssh://git@example.org:2222/d.git"),
            ("git@github.com:x/e.git", "git@github.com:x/e.git"),
            ("https://example.org:8443/p@th/f.git", "https://example.org:8443/p@th/f.git"),
            ("HTTPS://a:b@c@d/x", "HTTPS://d/x"),
            ("bundled", "bundled"),
        ] {
            assert_eq!(no_credentials(url), want, "{url}");
        }
    }

    #[test]
    fn sources_normalise() {
        let s = |v: &str| normalize_source(Some(&Value::str(v)), None, None);
        assert_eq!(s("/var/cache/komble/aur/x/x-1.pkg.tar.zst"), "aur");
        assert_eq!(s("/x/first-party/y"), "first-party");
        assert_eq!(s("/usr/x"), "repo");
        assert_eq!(s("weird"), "weird");
        assert_eq!(normalize_source(None, None, None), "repo");
    }
}
