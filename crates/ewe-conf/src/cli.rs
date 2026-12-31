//! The `ewe-conf` command line: the Python tool's verbs, flags, answers and
//! exit codes (0, 1 for a refusal or a failure, 2 for usage), plus `schema`.

use std::io::Write;

use crate::doc::Env;
use crate::json;
use crate::obj;
use crate::py;
use crate::value::{Fail, Value};
use crate::{Error, held, schema};

/// The usage text (printed on stderr, exit 2).
pub const USAGE: &str = "\
ewe-conf — the ONE writer of the ONE file (RFC-001).

The machine is a single declarative document, ~/.config/ewe/ewe.conf (TOML).
Settings UIs, the installer and komble never touch it directly — they call
this tool, and everything the shell/Hyprland actually read is a build
artifact of `ewe-conf apply`.

    ewe-conf path                     canonical file path
    ewe-conf dump                     whole document as JSON on stdout
    ewe-conf get <dotted.key>         value (JSON for structures)
    ewe-conf set <dotted.key> <val>   val parsed as JSON, else string; applies
    ewe-conf unset <dotted.key>       remove a key; applies
                                      (a part with dots is quoted, as in TOML:
                                      plugins.settings.\"ewe.passwords\".provider;
                                      a broken key is refused: bad-key, exit 1)
    ewe-conf import                  build ewe.conf FROM the live runtime files
    ewe-conf apply [--only DOMAIN] [--no-hooks]
                                      regenerate artifacts (+ colorscheme +
                                      settings-reload poke + hyprctl reload
                                      unless --no-hooks)
    ewe-conf push [--force]           upload the file to the account (RFC-005:
                                      [sync].provider = nextcloud | google)
    ewe-conf pull [--out PATH]        download it — then `apply` to make it live
    ewe-conf sync [--settle] [--join] pull + merge key by key + push (0.33); --settle
                                      waits out the push throttle first (after a write).
                                      A machine that never synced is refused while the
                                      account holds a file (remote-exists): pull, push
                                      --force, or --join to merge the two
    ewe-conf sync-status              the remote copy + this machine's sync record
    ewe-conf held                     commands another computer put in the file
                                      (startup apps, shortcuts): off here until allowed
    ewe-conf allow <command>|--all    … allow them on this computer
    ewe-conf schema                   every key as a JSON Schema (types, defaults,
                                      enums, domains, local or shared, list keys)

Rust since 0.57 (libewe's ewe-conf crate); byte-identical to the Python tool
it replaced.";

fn out(s: &str) {
    let mut o = std::io::stdout().lock();
    let _ = o.write_all(s.as_bytes());
    let _ = o.write_all(b"\n");
}

fn err(s: &str) {
    let mut e = std::io::stderr().lock();
    let _ = e.write_all(s.as_bytes());
    let _ = e.write_all(b"\n");
}

/// What `get` prints: JSON for tables, lists and booleans, the bare value
/// otherwise (a string as it is, a float as Python writes it).
pub fn print_form(v: &Value) -> String {
    match v {
        Value::Table(_) | Value::List(_) | Value::Bool(_) => json::dumps(v),
        other => other.py_str(),
    }
}

fn refuse(error: &str, key: &str, message: Option<&str>) -> i32 {
    let mut m = obj![("error", error), ("key", key)];
    if let Some(msg) = message {
        m.insert("message".into(), msg.into());
    }
    err(&json::dumps(&Value::Table(m)));
    1
}

fn crash(f: impl std::fmt::Display) -> i32 {
    err(&format!("ewe-conf: error: {f}"));
    1
}

/// `json.loads(raw)`, else the string itself.
pub fn parse_value(raw: &str) -> Value {
    json::loads(raw).unwrap_or_else(|| Value::str(raw))
}

/// Run one command line (without the program name). Returns the exit code.
pub fn main(argv: &[String], env: &Env) -> i32 {
    // --no-hooks anywhere: no colorscheme run, no settings poke, no reload
    let hooks = !argv.iter().any(|a| a == "--no-hooks");
    let argv: Vec<&str> = argv.iter().map(String::as_str).filter(|a| *a != "--no-hooks").collect();
    let cmd = argv.first().copied().unwrap_or("help");
    if matches!(cmd, "get" | "set" | "unset")
        && argv.len() >= 2
        && let Err(message) = crate::split_key(argv[1])
    {
        return refuse("bad-key", argv[1], Some(&message));
    }
    let result: Result<i32, Fail> = (|| {
        match (cmd, argv.len()) {
            ("path", _) => out(&env.conf().to_string_lossy()),
            ("dump", _) => out(&json::dumps_indent(&Value::Table(crate::doc::load(env)?))),
            ("schema", _) => out(&json::dumps_indent(&schema::json_schema())),
            ("get", 2) => match crate::get(env, argv[1]) {
                Ok(Some(v)) => out(&print_form(&v)),
                Ok(None) => {
                    // exit 1 stays (Komble keys on it); stderr says which failure
                    let e = if argv[1] == "apps.installed" { "no-manifest" } else { "no-key" };
                    return Ok(refuse(e, argv[1], None));
                }
                Err(e) => return Err(Fail(e.to_string())),
            },
            ("set", 3) => match crate::set(env, argv[1], parse_value(argv[2]), hooks) {
                Ok(()) => {}
                Err(Error::BadValue { key, message }) => return Ok(refuse("bad-value", &key, Some(&message))),
                Err(Error::BadKey { key, message }) => return Ok(refuse("bad-key", &key, Some(&message))),
                Err(Error::Failed(m)) => return Err(Fail(m)),
            },
            ("unset", 2) => {
                crate::unset(env, argv[1], hooks).map_err(|e| Fail(e.to_string()))?;
            }
            ("absorb", 3) if argv[1] == "user-theme" => {
                // legacy adapter: a full user-theme.json object from a Settings UI
                let ut = json::loads(argv[2]).ok_or_else(|| Fail("JSONDecodeError: user-theme is not JSON".into()))?;
                match crate::absorb_user_theme(env, &ut, hooks) {
                    Ok(()) => {}
                    Err(Error::BadValue { message, .. }) => {
                        return Ok(refuse("bad-value", "user-theme", Some(&message)));
                    }
                    Err(e) => return Err(Fail(e.to_string())),
                }
            }
            ("sync-status" | "sync" | "push" | "pull", _) => {
                out(&json::dumps(&Value::Table(sync_cmd(cmd, &argv, env, hooks)?)));
            }
            ("held", _) if argv.contains(&"--ask") => out(&json::dumps(&Value::Table(held::ask(env)?))),
            ("held", _) => out(&json::dumps(&Value::Table(held::list(env)?))),
            ("allow", _) => {
                let which = argv[1..].iter().copied().find(|a| *a != "--all");
                let res = if which.is_none() && !argv.contains(&"--all") {
                    obj![("ok", false), ("error", "usage"), ("message", "ewe-conf allow <command> | --all")]
                } else {
                    held::allow(env, which, hooks)?
                };
                out(&json::dumps(&Value::Table(res)));
            }
            ("import", _) => {
                crate::import(env).map_err(|e| Fail(e.to_string()))?;
                out(&env.conf().to_string_lossy());
            }
            ("apply", _) => {
                let mut only = None;
                let mut rest = argv[1..].iter();
                while let Some(a) = rest.next() {
                    if *a == "--only"
                        && let Some(d) = rest.next()
                    {
                        only = Some(*d);
                    }
                }
                crate::apply(env, only, hooks).map_err(|e| Fail(e.to_string()))?;
            }
            _ => {
                err(USAGE);
                return Ok(2);
            }
        }
        Ok(0)
    })();
    result.unwrap_or_else(crash)
}

#[cfg(feature = "sync")]
fn sync_cmd(cmd: &str, argv: &[&str], env: &Env, hooks: bool) -> Result<crate::value::Map, Fail> {
    use crate::sync;
    match cmd {
        "sync-status" => sync::status(env),
        "sync" if argv.contains(&"--settle") => sync::settle(env, hooks),
        "sync" => sync::sync(env, hooks, argv.contains(&"--join")).map(|r| sync::log(env, "sync", r)),
        "push" => sync::push(env, argv.contains(&"--force")).map(|r| sync::log(env, "push", r)),
        _ => match argv.iter().position(|a| *a == "--out") {
            Some(i) => {
                let p = argv.get(i + 1).ok_or_else(|| Fail("IndexError: --out needs a path".into()))?;
                sync::pull(env, Some(std::path::Path::new(p)))
            }
            None => sync::pull(env, None).map(|r| sync::log(env, "pull", r)),
        },
    }
}

#[cfg(not(feature = "sync"))]
fn sync_cmd(_: &str, _: &[&str], _: &Env, _: bool) -> Result<crate::value::Map, Fail> {
    Ok(obj![("ok", false), ("error", "no-sync")])
}

/// The program as invoked, made absolute the way Python's
/// `os.path.abspath(__file__)` is (lexically), or found on `PATH`.
pub fn invoked_path(argv0: &std::ffi::OsStr) -> Option<std::path::PathBuf> {
    let s = py::decode_surrogateescape(argv0.as_encoded_bytes());
    if s.contains('/') {
        let p = std::path::Path::new(&s);
        let abs = if p.is_absolute() { p.to_path_buf() } else { std::env::current_dir().ok()?.join(p) };
        let mut norm = std::path::PathBuf::from("/");
        for c in abs.components() {
            match c {
                std::path::Component::ParentDir => {
                    norm.pop();
                }
                std::path::Component::Normal(x) => norm.push(x),
                _ => {}
            }
        }
        return Some(norm);
    }
    crate::sys::which(&s).or_else(|| std::env::current_exe().ok())
}
