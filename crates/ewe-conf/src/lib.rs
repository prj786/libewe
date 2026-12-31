//! `ewe.conf` — the machine as one file (RFC-001, RFC-015, RFC-016 §6).
//!
//! The one reader and writer of `~/.config/ewe/ewe.conf` (TOML: data, never
//! code), as a library every ewe program links and as the `ewe-conf` CLI.
//! Up to 0.56 this was a Python tool; this crate is its port and holds every
//! byte it writes — the file, the shell's JSON copies, Hyprland's generated
//! Lua, its JSON answers — to what the Python tool wrote.
//!
//! - [`schema`]: every key's type, default, domain, whether it is this
//!   machine's own, how a list merges — as data, and as a JSON Schema.
//! - [`get`] / [`set`] / [`unset`]: read and write one key; a write is
//!   validated, saved atomically under the lock, applied (its domain's files
//!   regenerated, the hooks run) and, with auto-sync on, synced.
//! - [`apply()`] / [`import()`]: the document → the runtime files, and back.
//! - [`held`]: the commands in the file that another computer wrote: off here
//!   until this one says yes.
//! - [`merge`]: the key-by-key merge with item-by-item lists.
//! - [`sync`] (feature `sync`): push, pull, sync and status against the
//!   account (Nextcloud or Google Drive).
//!
//! Every function takes an [`Env`]: where the files are. The CLI builds it
//! from its environment ([`Env::from_process`]); an app builds the same.

pub mod apply;
pub mod cli;
pub mod doc;
pub mod generate;
pub mod held;
pub mod json;
pub mod merge;
pub mod py;
pub mod schema;
#[cfg(feature = "sync")]
pub mod sync;
pub mod sys;
mod toml_order;
mod toml_out;
pub mod validate;
pub mod value;

pub use doc::{Env, split_key};
pub use value::{Fail, Map, Value};

/// Why a call did not happen. [`Error::code`] is the CLI's `error` word.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The dotted key is malformed (an empty part, a stray quote).
    BadKey {
        /// The key as given.
        key: String,
        /// `bad key: <key>`.
        message: String,
    },
    /// `set` refused the value (a vocabulary, a type, null, half a surrogate pair).
    BadValue {
        /// The key the value was for.
        key: String,
        /// Why.
        message: String,
    },
    /// Something the Python tool would have crashed on (an unreadable file,
    /// a disk error …).
    Failed(String),
}

impl Error {
    /// `bad-key`, `bad-value` or `failed`.
    pub fn code(&self) -> &'static str {
        match self {
            Error::BadKey { .. } => "bad-key",
            Error::BadValue { .. } => "bad-value",
            Error::Failed(_) => "failed",
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::BadKey { message, .. } => write!(f, "{message}"),
            Error::BadValue { key, message } => write!(f, "{key}: {message}"),
            Error::Failed(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<Fail> for Error {
    fn from(f: Fail) -> Error {
        Error::Failed(f.0)
    }
}

fn parts(key: &str) -> Result<Vec<String>, Error> {
    split_key(key).map_err(|message| Error::BadKey { key: key.to_string(), message })
}

/// The whole document (`{schema = 1}` when there is no file yet).
pub fn load(env: &Env) -> Result<Map, Error> {
    Ok(doc::load(env)?)
}

/// The value at a dotted key as stored; `None` when absent.
pub fn get_stored(env: &Env, key: &str) -> Result<Option<Value>, Error> {
    let p = parts(key)?;
    Ok(doc::get_at(&doc::load(env)?, &p).cloned())
}

/// `ewe-conf get`: the stored value, or the default for a key the tool
/// answers while unset (the theme keys, `check_spelling`); `None` when there
/// is neither.
pub fn get(env: &Env, key: &str) -> Result<Option<Value>, Error> {
    Ok(get_stored(env, key)?.or_else(|| schema::get_default(key)))
}

/// `ewe-conf set`: validate (and normalise) the value, save it under the
/// lock, apply its domain, and sync when auto-sync is on. A startup command or
/// shortcut it adds was written here, so it runs here ([`held`]).
pub fn set(env: &Env, key: &str, value: Value, hooks: bool) -> Result<(), Error> {
    let p = parts(key)?;
    let val = match validate::validate(key, &value)? {
        Ok(v) => v,
        Err(message) => return Err(Error::BadValue { key: key.into(), message }),
    };
    if let Some(why) = doc::unwritable(&val) {
        return Err(Error::BadValue { key: key.into(), message: why.into() });
    }
    let _lock = doc::lock(env)?;
    let mut d = doc::load(env)?;
    let before = d.clone();
    held::allow_what_is_here(env, &before)?;
    doc::set_at(&mut d, &p, val);
    if p[0] == "apps" {
        held::startup_answers(env, &before, &mut d)?;
    }
    held::allow_written_here(env, &before, &d)?;
    doc::save(env, &mut d)?;
    apply::apply(env, &d, schema::domain(&p), hooks)?;
    auto_push(env, &d, hooks);
    Ok(())
}

/// `ewe-conf unset`: remove a key (and apply, and sync). `false` when there
/// was nothing to remove.
pub fn unset(env: &Env, key: &str, hooks: bool) -> Result<bool, Error> {
    let p = parts(key)?;
    let _lock = doc::lock(env)?;
    let mut d = doc::load(env)?;
    let last = p.last().expect("a key has a part");
    let removed = doc::dig(&d, &p).is_some_and(|node| node.contains_key(last));
    if !removed {
        return Ok(false);
    }
    doc::dig_mut(&mut d, &p).shift_remove(last);
    doc::save(env, &mut d)?;
    apply::apply(env, &d, schema::domain(&p), hooks)?;
    auto_push(env, &d, hooks);
    Ok(true)
}

/// `ewe-conf apply [--only DOMAIN]`: regenerate the artifacts (under the lock).
pub fn apply(env: &Env, only: Option<&str>, hooks: bool) -> Result<(), Error> {
    let _lock = doc::lock(env)?;
    let d = doc::load(env)?;
    Ok(apply::apply(env, &d, only, hooks)?)
}

/// `ewe-conf import`: build the document from the live runtime files.
pub fn import(env: &Env) -> Result<Map, Error> {
    let _lock = doc::lock(env)?;
    Ok(apply::import(env)?)
}

/// `ewe-conf absorb user-theme <json>`: a whole user-theme.json object from a
/// Settings UI, mapped back key by key (the mapping lives only here).
pub fn absorb_user_theme(env: &Env, ut: &Value, hooks: bool) -> Result<(), Error> {
    if let Some(why) = doc::unwritable(ut) {
        return Err(Error::BadValue { key: "user-theme".into(), message: why.into() });
    }
    let has = |jk: &str| -> Result<bool, Error> {
        Ok(match ut {
            Value::Table(t) => t.contains_key(jk),
            Value::List(l) => l.iter().any(|x| matches!(x, Value::Str(s) if s == jk)),
            Value::Str(s) => s.contains(jk),
            other => {
                return Err(Error::Failed(format!(
                    "TypeError: argument of type '{}' is not iterable",
                    other.type_name()
                )));
            }
        })
    };
    let _lock = doc::lock(env)?;
    let mut d = doc::load(env)?;
    for (ck, jk, _) in schema::theme_map() {
        if has(jk)? {
            let Value::Table(t) = ut else {
                return Err(Error::Failed(format!("TypeError: {} indices must be integers", ut.type_name())));
            };
            let p: Vec<&str> = ck.split('.').collect();
            doc::set_at(&mut d, &p, t[*jk].clone());
        }
    }
    doc::save(env, &mut d)?;
    apply::apply(env, &d, Some("theme"), hooks)?;
    auto_push(env, &d, hooks);
    Ok(())
}

/// After a write: a sync, only when the user opted in (`[sync].enabled`).
/// `ewe-conf sync --settle` waits out the push throttle in a detached
/// process (its own session), so a burst of writes costs one upload and its
/// last change is never dropped; the result lands in `sync.log`. It runs
/// [`Env::exe`], else [`Env::tool`]; nothing happens when both are unknown.
pub fn auto_push(env: &Env, doc: &Map, hooks: bool) {
    use std::ffi::OsStr;
    if !doc::gv(doc, "sync.enabled").is_some_and(Value::truthy) {
        return;
    }
    let Some(tool) = env.exe.clone().or_else(|| env.tool.clone()) else { return };
    let mut argv: Vec<&OsStr> = vec![tool.as_os_str(), OsStr::new("sync"), OsStr::new("--settle")];
    if !hooks {
        argv.push(OsStr::new("--no-hooks"));
    }
    let _ = sys::spawn_detached(&argv, &[]);
}
