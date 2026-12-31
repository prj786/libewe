//! `apply` turns the document into the files the shell and Hyprland read
//! (and pokes them); `import` builds the document from those files. The
//! QML-side JSON copies live in `~/.config/quickshell/`, Hyprland's files in
//! `~/.config/hypr/generated/`.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use regex::Regex;

use crate::doc::{self, Env, dig_mut, gv, gv_or, set_at};
use crate::generate as gn;
use crate::held;
use crate::json;
use crate::obj;
use crate::py;
use crate::schema;
use crate::sys;
use crate::value::{Fail, Map, PyKey, R, Value};

// ── the JSON copies ─────────────────────────────────────────────────────────

/// A JSON file in `~/.config/quickshell/`, or `None` when missing or not JSON.
pub fn read_json(env: &Env, name: &str) -> R<Option<Value>> {
    read_json_at(&env.qs().join(name))
}

fn read_json_at(path: &Path) -> R<Option<Value>> {
    match std::fs::read(path) {
        Ok(raw) => match std::str::from_utf8(&raw) {
            Ok(text) => Ok(json::loads(text)),
            Err(e) => Err(Fail(format!("UnicodeDecodeError: {}: {e}", path.display()))),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(Fail(format!("{}: {e}", path.display()))),
    }
}

/// Write a JSON copy (`indent=2`, a final newline), atomically.
pub fn write_json(env: &Env, name: &str, data: &Value) -> R<()> {
    let dir = env.qs();
    std::fs::create_dir_all(&dir).map_err(|e| Fail(e.to_string()))?;
    let text = json::dumps_indent(data) + "\n";
    sys::write_atomic(&dir, &format!(".{name}."), &dir.join(name), text.as_bytes()).map_err(|e| Fail(e.to_string()))
}

/// Write a generated file, atomically.
pub fn write_text(path: &Path, text: &str) -> R<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir).map_err(|e| Fail(e.to_string()))?;
    sys::write_atomic(dir, ".gen.", path, text.as_bytes()).map_err(|e| Fail(e.to_string()))
}

fn user_theme(env: &Env) -> R<Map> {
    match read_json(env, "user-theme.json")? {
        None => Ok(Map::new()),
        Some(Value::Table(t)) => Ok(t),
        Some(other) => Err(Fail(format!("TypeError: user-theme.json holds a {}", other.type_name()))),
    }
}

// ── the theme ───────────────────────────────────────────────────────────────

/// `desktop.theme.accent` — unless a scheme is active, then the scheme's
/// accent as ewe-theme resolved it (theme-tokens.json `input.accent`). The
/// window border and colorscheme.sh follow the palette.
pub fn effective_accent(env: &Env, doc: &Map) -> R<Value> {
    let theme = doc::dig(doc, &["desktop", "theme", "x"]).filter(|t| !t.is_empty());
    let acc = theme.and_then(|t| t.get("accent")).cloned().unwrap_or_else(|| "#eeb407".into());
    let scheme = theme.and_then(|t| t.get("scheme")).cloned().unwrap_or_else(|| "ewe-dark".into());
    if scheme.truthy()
        && let Ok(raw) = std::fs::read(env.qs().join("theme-tokens.json"))
        && let Some(tokens) = std::str::from_utf8(&raw).ok().and_then(json::loads)
    {
        let t = tokens.as_table().ok_or_else(|| Fail("AttributeError: theme-tokens.json is not an object".into()))?;
        match t.get("input").filter(|v| v.truthy()) {
            Some(Value::Table(inp)) => {
                if inp.get("scheme").is_some_and(|s| crate::value::py_eq(s, &scheme))
                    && let Some(Value::Str(a)) = inp.get("accent")
                {
                    return Ok(Value::str(a.clone()));
                }
            }
            Some(v) => return Err(Fail(format!("AttributeError: input is a {}", v.type_name()))),
            None => {}
        }
    }
    Ok(acc)
}

/// Regenerate the shell's tokens from `[desktop.theme]`: an artifact, not a
/// hook (the shell applies with `--no-hooks` and still needs them). The
/// `ewe-theme` beside this tool first, `PATH` second; a missing tool is not
/// fatal.
fn build_theme_tokens(env: &Env) {
    let sib = env.tool_dir().map(|d| d.join("ewe-theme")).filter(|p| p.exists());
    let Some(exe) = sib.or_else(|| sys::which("ewe-theme")) else { return };
    let _ = sys::run(
        &[exe.as_os_str(), OsStr::new("build"), OsStr::new("--css"), OsStr::new("/dev/null")],
        Duration::from_secs(30),
        // the tokens of THIS document, not of the session the caller runs in
        &[("XDG_CONFIG_HOME", &env.config_home.to_string_lossy())],
    );
}

// ── typing in other languages ───────────────────────────────────────────────

fn ime_tool(env: &Env) -> Option<PathBuf> {
    let mut cands: Vec<PathBuf> = Vec::new();
    if let Some(d) = env.tool_real_dir() {
        cands.push(d.join("ewe-ime"));
    }
    cands.push(env.qs().join("..").join("..").join("bin").join("ewe-ime"));
    if let Some(w) = sys::which("ewe-ime") {
        cands.push(w);
    }
    cands.into_iter().find(|c| sys::is_exec_file(c))
}

/// `ewe-ime apply` when this machine has (or had) `[desktop.ime]` — never
/// for a machine that never used it. `EWE_IME_SELF=1`: ewe-ime is the writer.
fn apply_ime(env: &Env, doc: &Map) {
    if env.ime_self {
        return;
    }
    let used = matches!(gv(doc, "desktop.ime"), Some(Value::Table(t)) if !t.is_empty());
    if !used && !env.hypr_gen().join("ime.env").exists() {
        return;
    }
    if let Some(tool) = ime_tool(env) {
        let _ = sys::run(&[tool.as_os_str(), OsStr::new("apply")], Duration::from_secs(30), &[]);
    }
}

// ── wallpapers ──────────────────────────────────────────────────────────────

fn readable(p: Option<&Value>) -> bool {
    let Some(Value::Str(s)) = p else { return false };
    if s.is_empty() {
        return false;
    }
    let Ok(c) = std::ffi::CString::new(s.as_bytes()) else { return false };
    // SAFETY: access() reads a NUL-terminated path we own.
    unsafe { libc::access(c.as_ptr(), libc::R_OK) == 0 }
}

/// `[desktop.wallpapers]` as THIS machine shows it: a path that does not
/// exist here never takes the place of one that does (the document still
/// says what the account says).
fn wallpapers_here(env: &Env, w: &Value) -> Value {
    let Value::Table(wt) = w else { return w.clone() };
    let Ok(text) = std::fs::read(env.hypr_gen().join("wallpapers.conf")) else { return w.clone() };
    let Some(text) = py::read_text(&text) else { return w.clone() };
    let cur = gn::parse_wallpapers_conf(&text);
    let kept = |new: &Value, old: Option<&Value>| -> Value {
        if new.truthy() && !readable(Some(new)) && readable(old) {
            old.cloned().unwrap_or(Value::Null)
        } else {
            new.clone()
        }
    };
    let mut out = wt.clone();
    if let Some(d) = wt.get("default").filter(|d| d.truthy()) {
        out.insert("default".into(), kept(d, cur.get("default")));
    }
    if let Some(Value::Table(o)) = wt.get("outputs") {
        let cur_out = cur.get("outputs").and_then(Value::as_table);
        let m: Map = o.iter().map(|(k, p)| (k.clone(), kept(p, cur_out.and_then(|c| c.get(k))))).collect();
        out.insert("outputs".into(), Value::Table(m));
    }
    Value::Table(out)
}

// ── SSH and VPN ─────────────────────────────────────────────────────────────

/// Rewrite only the managed block of `~/.ssh/config`; the user's own lines
/// are never touched, and hosts defined outside the block are skipped.
pub fn apply_ssh(env: &Env, hosts: &[Value]) -> R<()> {
    let path = &env.ssh_config;
    let text = match std::fs::read(path) {
        Ok(b) => py::read_text(&b).ok_or_else(|| Fail(format!("UnicodeDecodeError: {}", path.display())))?,
        Err(_) => String::new(),
    };
    let mut outside = text.clone();
    if text.contains(gn::SSH_MARK_A) && text.contains(gn::SSH_MARK_B) {
        let (pre, rest) = text.split_once(gn::SSH_MARK_A).unwrap_or((&text, ""));
        let post = rest.split_once(gn::SSH_MARK_B).map_or("", |(_, p)| p);
        outside = format!("{pre}{}", post.trim_start_matches('\n'));
    }
    let own: HashSet<String> = gn::parse_ssh_hosts(&outside).iter().map(|h| h["host"].py_str()).collect();
    let block = gn::ssh_block(hosts, &own);
    let trimmed = outside.trim_end_matches('\n');
    let new = if trimmed.is_empty() { block } else { format!("{trimmed}\n\n{block}") };
    if new != text {
        let dir =
            path.parent().filter(|d| !d.as_os_str().is_empty()).ok_or_else(|| Fail("FileNotFoundError: ''".into()))?;
        std::fs::create_dir_all(dir).map_err(|e| Fail(e.to_string()))?;
        sys::write_atomic(dir, ".ewe-ssh.", path, new.as_bytes()).map_err(|e| Fail(e.to_string()))?;
    }
    Ok(())
}

/// Merge records by a field, the way a Python dict keyed by it does: a
/// later record takes an earlier one's place; records without the field (or
/// not tables) are dropped.
fn union_by(have: &[Value], local: Vec<Value>, field: &str) -> R<Vec<Value>> {
    let mut keys: Vec<PyKey> = Vec::new();
    let mut vals: Vec<Value> = Vec::new();
    let put = |v: Value, keys: &mut Vec<PyKey>, vals: &mut Vec<Value>| -> R<()> {
        let k = PyKey::need(&v.as_table().expect("tables only")[field])?;
        match keys.iter().position(|x| *x == k) {
            Some(i) => vals[i] = v,
            None => {
                keys.push(k);
                vals.push(v);
            }
        }
        Ok(())
    };
    for h in have {
        if h.as_table().is_some_and(|t| t.contains_key(field)) {
            put(h.clone(), &mut keys, &mut vals)?;
        }
    }
    for h in local {
        put(h, &mut keys, &mut vals)?;
    }
    Ok(vals)
}

/// Adopt every local host definition; union with what the file carries
/// (local wins per host — foreign machines' hosts survive).
pub fn import_ssh(env: &Env, doc: &mut Map) -> R<()> {
    let Ok(raw) = std::fs::read(&env.ssh_config) else { return Ok(()) };
    let text = py::read_text(&raw).ok_or_else(|| Fail(format!("UnicodeDecodeError: {}", env.ssh_config.display())))?;
    let local: Vec<Value> = gn::parse_ssh_hosts(&text)
        .into_iter()
        .filter_map(|h| gn::ssh_host_clean(&Value::Table(h)))
        .map(Value::Table)
        .collect();
    if local.is_empty() {
        return Ok(());
    }
    let node = dig_mut(doc, &["network", "ssh", "hosts"]);
    let have = node.get("hosts").filter(|v| v.truthy()).cloned().unwrap_or(Value::List(vec![]));
    let have = iterate(&have)?;
    let merged = union_by(&have, local, "host")?;
    node.insert("hosts".into(), Value::List(merged));
    Ok(())
}

/// Python's `for x in v` over a value read from the file.
fn iterate(v: &Value) -> R<Vec<Value>> {
    Ok(match v {
        Value::List(l) => l.clone(),
        Value::Table(t) => t.keys().map(|k| Value::str(k.clone())).collect(),
        Value::Str(s) => s.chars().map(|c| Value::Str(c.to_string())).collect(),
        other => return Err(Fail(format!("TypeError: '{}' object is not iterable", other.type_name()))),
    })
}

fn nmcli(args: &[&str]) -> Option<String> {
    let mut argv: Vec<&OsStr> = vec![OsStr::new("nmcli")];
    argv.extend(args.iter().map(OsStr::new));
    match sys::run(&argv, Duration::from_secs(30), &[]) {
        Ok(o) if o.code == Some(0) => py::read_text(&o.stdout),
        _ => None,
    }
}

/// `vpn.data` minus the `*-flags` entries (where THIS machine stores a
/// secret is machine state, not a definition) and minus the secrets
/// themselves (an old L2TP profile keeps its shared key here).
pub fn vpn_data_definition(data: &str) -> String {
    static SECRET: OnceLock<Regex> = OnceLock::new();
    let secret = SECRET.get_or_init(|| {
        Regex::new(r"(?i)(password|passwd|secret|psk|passphrase|private-key-data|token)$").expect("a valid pattern")
    });
    let mut keep = Vec::new();
    for part in data.split(',') {
        let Some((k, v)) = part.split_once('=') else { continue };
        let k = py::strip(k);
        if k.is_empty() || k.ends_with("-flags") || secret.is_match(k) {
            continue;
        }
        keep.push(format!("{k} = {}", py::strip(v)));
    }
    keep.join(", ")
}

/// NetworkManager VPN/WireGuard profile DEFINITIONS (never secrets).
pub fn import_vpn(doc: &mut Map) -> R<()> {
    let Some(out) = nmcli(&["-t", "-f", "NAME,TYPE", "connection", "show"]) else { return Ok(()) };
    let mut profiles = Vec::new();
    for line in py::splitlines(&out) {
        let (name, ctype) = line.split_once(':').unwrap_or((line, ""));
        if ctype != "vpn" && ctype != "wireguard" {
            continue;
        }
        let mut rec = obj![("name", name), ("type", ctype)];
        if ctype == "vpn"
            && let Some(detail) = nmcli(&["-t", "-g", "vpn.service-type,vpn.data", "connection", "show", name])
            && !detail.is_empty()
        {
            let rows = py::splitlines(&detail);
            if let Some(r0) = rows.first().filter(|r| !r.is_empty()) {
                rec.insert("service".into(), (*r0).into());
            }
            if let Some(r1) = rows.get(1).filter(|r| !r.is_empty()) {
                let data = vpn_data_definition(r1);
                if !data.is_empty() {
                    rec.insert("data".into(), data.into());
                }
            }
        }
        profiles.push(Value::Table(rec));
    }
    if profiles.is_empty() {
        return Ok(());
    }
    let node = dig_mut(doc, &["network", "vpn"]);
    let have = node.get("vpn").filter(|v| v.truthy()).cloned().unwrap_or(Value::List(vec![]));
    let merged = union_by(&iterate(&have)?, profiles, "name")?;
    node.insert("vpn".into(), Value::List(merged));
    Ok(())
}

/// The restore path: create missing plugin-VPN profiles as skeletons; never
/// touch an existing one; WireGuard records are informational.
pub fn apply_vpn(profiles: &[Value]) -> R<()> {
    let Some(out) = nmcli(&["-t", "-f", "NAME", "connection", "show"]) else { return Ok(()) };
    let have: HashSet<&str> = py::splitlines(&out).into_iter().collect();
    for p in profiles {
        let Value::Table(p) = p else { continue };
        if !matches!(p.get("type"), Some(Value::Str(t)) if t == "vpn") {
            continue;
        }
        let name = p.get("name").cloned().unwrap_or_else(|| "".into());
        let service = p.get("service").filter(|s| s.truthy());
        let name_s = match &name {
            Value::Str(s) => s.clone(),
            v if !v.truthy() => continue,
            other => return Err(Fail(format!("TypeError: a VPN name is a {}", other.type_name()))),
        };
        if name_s.is_empty() || have.contains(name_s.as_str()) || service.is_none() {
            continue;
        }
        let service =
            service.and_then(Value::as_str).ok_or_else(|| Fail("AttributeError: service is not a string".into()))?;
        let vtype = service.rsplit('.').next().unwrap_or(service).to_string();
        let mut args: Vec<String> = ["connection", "add", "type", "vpn", "con-name", &name_s, "vpn-type", &vtype]
            .iter()
            .map(|s| s.to_string())
            .collect();
        if let Some(d) = p.get("data").filter(|d| d.truthy()) {
            let data = vpn_data_definition(&d.py_str());
            if !data.is_empty() {
                args.push("vpn.data".into());
                args.push(data);
            }
        }
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let _ = nmcli(&refs);
    }
    Ok(())
}

// ── apply ───────────────────────────────────────────────────────────────────

/// Regenerate the artifacts of one domain (`None`: all of them), then —
/// with `hooks` — re-theme the toolkits, poke the shell's Settings and
/// reload Hyprland (inside a live session).
pub fn apply(env: &Env, doc: &Map, only: Option<&str>, hooks: bool) -> R<()> {
    let want = |d: &str| only.is_none_or(|o| o == d);
    let gen_dir = env.hypr_gen();
    held::allow_what_is_here(env, doc)?;

    if want("theme") {
        let mut ut = user_theme(env)?;
        for (ck, jk, dflt) in schema::theme_map() {
            ut.insert(jk.to_string(), gv(doc, ck).cloned().unwrap_or_else(|| dflt.clone()));
        }
        write_json(env, "user-theme.json", &Value::Table(ut))?;
        build_theme_tokens(env);
    }
    if want("animations") {
        let detail = gn::no_overshoot(gv(doc, "desktop.animations.detail"));
        if let Some(Value::Table(d)) = detail.filter(Value::truthy) {
            let mult = gv_or(doc, "desktop.animations.speed", Value::Int(1));
            let lua = gn::animations_lua(&d, &mult) + "\n";
            write_json(env, "animations.json", &Value::Table(d))?;
            write_text(&gen_dir.join("animations.lua"), &lua)?;
        }
    }
    if want("apps") {
        if let Some(v) = gv(doc, "apps.pinned") {
            write_json(env, "pinned-apps.json", v)?;
        }
        if gv(doc, "apps.startup").is_some() {
            write_json(env, "startup-apps.json", &Value::Table(obj![("apps", held::startup_here(env, doc))]))?;
        }
        if let Some(v) = gv(doc, "apps.places") {
            write_json(env, "places.json", v)?;
        }
    }
    if want("displays")
        && let Some(v) = gv(doc, "desktop.displays")
    {
        write_json(env, "display-profiles.json", v)?;
    }
    if want("window_rules")
        && let Some(v) = gv(doc, "desktop.window_rules")
    {
        write_json(env, "window-rules.json", &Value::Table(obj![("rules", v.clone())]))?;
        write_text(&gen_dir.join("windowrules.lua"), &gn::windowrules_lua(v)?)?;
    }
    if want("wallpapers")
        && let Some(v) = gv(doc, "desktop.wallpapers")
    {
        let here = wallpapers_here(env, v);
        write_text(&gen_dir.join("wallpapers.conf"), &(gn::wallpapers_conf(&here) + "\n"))?;
    }
    if want("workspaces") && !want("theme") {
        // only the shell's copy of the mode: a workspace switch must not re-run the theme
        let mut ut = user_theme(env)?;
        ut.insert(
            "workspacesMode".into(),
            gv(doc, "desktop.workspaces.mode").cloned().unwrap_or_else(|| "separate".into()),
        );
        write_json(env, "user-theme.json", &Value::Table(ut))?;
    }
    if want("theme") || want("animations") || want("layout") || want("workspaces") {
        let accent = effective_accent(env, doc)?;
        write_text(&gen_dir.join("user.lua"), &(gn::user_lua(doc, &accent)? + "\n"))?;
    }
    if want("network") {
        if let Some(Value::List(hosts)) = gv(doc, "network.ssh.hosts") {
            apply_ssh(env, hosts)?;
        }
        if let Some(Value::List(vpn)) = gv(doc, "network.vpn") {
            apply_vpn(vpn)?;
        }
    }
    if want("keybinds")
        && let Some(Value::List(_)) = gv(doc, "desktop.keybinds")
    {
        let binds = held::keybinds_here(env, doc);
        write_text(&gen_dir.join("keybinds.lua"), &(gn::keybinds_lua(&binds)? + "\n"))?;
    }
    if want("input")
        && let Some(v) = gv(doc, "desktop.input")
    {
        let mut st = doc::table(Some(v)).clone();
        let devices = st.shift_remove("devices").filter(Value::truthy).unwrap_or(Value::Table(Map::new()));
        write_json(env, "input-devices.json", &devices)?;
        write_text(&gen_dir.join("input.lua"), &(gn::input_lua(&st, &devices) + "\n"))?;
    }
    if want("apps") || want("keybinds") {
        held::tell(env, doc)?;
    }
    // fcitx5's group follows the FIRST keyboard layout: a layout change
    // re-applies it too (Settings writes desktop.input with --no-hooks)
    if want("ime") || want("input") {
        apply_ime(env, doc);
    }

    if hooks {
        if want("theme") {
            let cs = env.qs().join("scripts").join("colorscheme.sh");
            let scheme = gv(doc, "desktop.theme.color_scheme").cloned().unwrap_or_else(|| "dark".into());
            let accent = effective_accent(env, doc)?;
            let accent = accent.as_str().ok_or_else(|| Fail("AttributeError: the accent is not a string".into()))?;
            let accent = accent.trim_start_matches('#');
            if cs.exists() {
                let scheme = scheme.as_str().ok_or_else(|| Fail("TypeError: color_scheme is not a string".into()))?;
                let _ = sys::run(
                    &[OsStr::new("sh"), cs.as_os_str(), OsStr::new(scheme), OsStr::new(accent)],
                    Duration::from_secs(120),
                    &[],
                );
            }
        }
        let _ = sys::run(
            &[OsStr::new("qs"), OsStr::new("ipc"), OsStr::new("call"), OsStr::new("settings"), OsStr::new("reload")],
            Duration::from_secs(10),
            &[],
        );
        // Hyprland reads the generated lua only on reload; only inside a live session
        if env.hyprland
            && ["theme", "animations", "layout", "window_rules", "keybinds", "input", "workspaces"]
                .iter()
                .any(|d| want(d))
        {
            let _ = sys::run(&[OsStr::new("hyprctl"), OsStr::new("reload")], Duration::from_secs(10), &[]);
        }
    }
    Ok(())
}

// ── import ──────────────────────────────────────────────────────────────────

/// `[apps.installed]` baseline from pacman: every explicitly installed
/// package, unioned with what the file has (existing entries win per name,
/// AppImages untouched).
fn seed_installed(doc: &mut Map) -> R<()> {
    if sys::which("pacman").is_none() {
        return Ok(());
    }
    let run = |args: &[&str]| {
        let mut argv = vec![OsStr::new("pacman")];
        argv.extend(args.iter().map(OsStr::new));
        sys::run(&argv, Duration::from_secs(30), &[])
    };
    let (Ok(q), Ok(m)) = (run(&["-Qe"]), run(&["-Qmq"])) else { return Ok(()) };
    if q.code != Some(0) {
        return Ok(());
    }
    let q_out = py::read_text(&q.stdout).ok_or_else(|| Fail("UnicodeDecodeError: pacman -Qe".into()))?;
    let foreign: HashSet<String> = if m.code == Some(0) {
        py::split_ws(&py::read_text(&m.stdout).unwrap_or_default()).into_iter().map(String::from).collect()
    } else {
        HashSet::new()
    };
    let node = dig_mut(doc, &["apps", "installed"]);
    let mut man = match node.get("installed") {
        Some(Value::Table(t)) => t.clone(),
        _ => Map::new(),
    };
    let listed = man.get("packages").filter(|v| v.truthy()).cloned().unwrap_or(Value::List(vec![]));
    let mut pkgs: Vec<Value> = iterate(&listed)?.into_iter().filter(Value::is_table).collect();
    for e in pkgs.iter_mut() {
        if let Value::Table(e) = e {
            let s = doc::normalize_source(e.get("source"), e.get("package"), Some(&foreign));
            e.insert("source".into(), s.into());
        }
    }
    let mut have: HashSet<PyKey> = HashSet::new();
    for e in &pkgs {
        have.insert(PyKey::need(e.as_table().and_then(|t| t.get("package")).unwrap_or(&Value::Null))?);
    }
    for line in py::splitlines(&q_out) {
        let parts = py::split_ws(line);
        if parts.len() != 2 || have.contains(&PyKey::Str(parts[0].to_string())) {
            continue;
        }
        let src = if foreign.contains(parts[0]) { "aur" } else { "repo" };
        pkgs.push(Value::Table(obj![("package", parts[0]), ("version", parts[1]), ("source", src)]));
    }
    man.insert("packages".into(), Value::List(pkgs));
    if !man.contains_key("appimages") {
        man.insert("appimages".into(), Value::List(vec![]));
    }
    node.insert("installed".into(), Value::Table(man));
    Ok(())
}

fn read_gen(env: &Env, name: &str) -> R<Option<String>> {
    match std::fs::read(env.hypr_gen().join(name)) {
        Ok(b) => Ok(Some(py::read_text(&b).ok_or_else(|| Fail(format!("UnicodeDecodeError: {name}")))?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(Fail(format!("{name}: {e}"))),
    }
}

/// Build the document FROM the live runtime files (migration and repair),
/// and seed what a fresh machine lacks. The caller holds the lock.
pub fn import(env: &Env) -> R<Map> {
    let mut doc = doc::load(env)?;
    let before = doc.clone();
    let ut = user_theme(env)?;
    for (ck, jk, dflt) in schema::theme_map() {
        let parts: Vec<&str> = ck.split('.').collect();
        set_at(&mut doc, &parts, ut.get(*jk).cloned().unwrap_or_else(|| dflt.clone()));
    }
    if let Some(an) = read_json(env, "animations.json")?.filter(|v| !matches!(v, Value::Null)) {
        set_at(&mut doc, &["desktop", "animations", "detail"], gn::no_overshoot(Some(&an)).unwrap_or(Value::Null));
    }
    set_at(&mut doc, &["apps", "pinned"], read_json(env, "pinned-apps.json")?.unwrap_or(Value::List(vec![])));
    let startup =
        read_json(env, "startup-apps.json")?.unwrap_or_else(|| Value::Table(obj![("apps", Value::List(vec![]))]));
    let startup = match startup {
        Value::Table(t) => t.get("apps").cloned().unwrap_or(Value::List(vec![])),
        other => return Err(Fail(format!("AttributeError: startup-apps.json holds a {}", other.type_name()))),
    };
    set_at(&mut doc, &["apps", "startup"], startup);
    set_at(&mut doc, &["apps", "places"], read_json(env, "places.json")?.unwrap_or(Value::List(vec![])));
    if let Some(dp) = read_json(env, "display-profiles.json")?.filter(|v| !matches!(v, Value::Null)) {
        set_at(&mut doc, &["desktop", "displays"], dp);
    }
    if let Some(wr) = read_json(env, "window-rules.json")?.filter(|v| !matches!(v, Value::Null)) {
        let rules = match wr {
            Value::Table(t) => t.get("rules").cloned().unwrap_or(Value::List(vec![])),
            other => return Err(Fail(format!("AttributeError: window-rules.json holds a {}", other.type_name()))),
        };
        set_at(&mut doc, &["desktop", "window_rules"], rules);
    }
    if let Some(text) = read_gen(env, "keybinds.lua")? {
        let kb = gn::parse_keybinds_lua(&text);
        if !kb.is_empty() {
            set_at(&mut doc, &["desktop", "keybinds"], Value::List(kb));
        }
    }
    let lay = match read_gen(env, "user.lua")? {
        Some(text) => gn::parse_user_lua(&text)?,
        None => None,
    };
    let node = dig_mut(&mut doc, &["desktop", "layout"]);
    match lay {
        Some(l) => {
            node.insert("layout".into(), Value::Table(l));
        }
        None if !node.get("layout").is_some_and(Value::is_table) => {
            // a fresh machine's user.lua is the comment-only stub: the section always EXISTS
            node.insert("layout".into(), Value::Table(gn::layout_defaults()));
        }
        None => {}
    }
    seed_installed(&mut doc)?;
    if let Some(text) = read_gen(env, "input.lua")?
        && let Some(mut parsed) = gn::parse_input_lua(&text)?
    {
        parsed.insert("devices".into(), read_json(env, "input-devices.json")?.unwrap_or(Value::Table(Map::new())));
        set_at(&mut doc, &["desktop", "input"], Value::Table(parsed));
    }
    match read_gen(env, "wallpapers.conf")? {
        Some(text) => set_at(&mut doc, &["desktop", "wallpapers"], Value::Table(gn::parse_wallpapers_conf(&text))),
        None => {
            // nothing configured → the shipped default, through the config farm
            let farm =
                env.qs().join("..").join("..").join("system").join("branding").join("wallpapers").join("ewe-dark.png");
            if let Ok(real) = std::fs::canonicalize(&farm) {
                let w = obj![
                    ("mode", "fill"),
                    ("mute", true),
                    ("default", real.to_string_lossy().into_owned()),
                    ("outputs", Value::Table(Map::new()))
                ];
                set_at(&mut doc, &["desktop", "wallpapers"], Value::Table(w));
            }
        }
    }
    import_ssh(env, &mut doc)?;
    import_vpn(&mut doc)?;
    // [system] flags reflect what the machine has (flags only raise)
    if !doc.contains_key("system") {
        doc.insert("system".into(), Value::Table(Map::new()));
    }
    let sysd = doc
        .get_mut("system")
        .and_then(Value::as_table_mut)
        .ok_or_else(|| Fail("TypeError: [system] is not a table".into()))?;
    if sys::which("steam").is_some() {
        sysd.insert("gaming".into(), true.into());
    } else if !sysd.contains_key("gaming") {
        sysd.insert("gaming".into(), false.into());
    }
    if sys::which("mise").is_some() && sys::which("zeditor").is_some() {
        sysd.insert("development".into(), true.into());
    } else if !sysd.contains_key("development") {
        sysd.insert("development".into(), false.into());
    }
    if !doc.contains_key("sync") {
        doc.insert("sync".into(), Value::Table(Map::new()));
    }
    let s = doc
        .get_mut("sync")
        .and_then(Value::as_table_mut)
        .ok_or_else(|| Fail("AttributeError: [sync] is not a table".into()))?;
    if !s.contains_key("enabled") {
        s.insert("enabled".into(), false.into());
    }
    held::after_import(env, &before, &mut doc)?;
    doc::save(env, &mut doc)?;
    Ok(doc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vpn_definition_holds_no_secret() {
        assert_eq!(
            vpn_data_definition(
                "gateway = vpn.example.org, ipsec-psk = s3cret, IPsec-Secret=x, password-flags = 1, xauth-password = y, \
                 cert-pass = kept, user = me, http-proxy-token=z"
            ),
            "gateway = vpn.example.org, cert-pass = kept, user = me"
        );
        assert_eq!(vpn_data_definition("junk, = x, ipsec-enabled = yes"), "ipsec-enabled = yes");
    }
}
