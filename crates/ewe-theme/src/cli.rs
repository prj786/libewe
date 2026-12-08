//! `ewe-theme`'s command line: the same verbs, flags, JSON and exit codes as
//! the Python tool it replaces.
//!
//! ```text
//! show                                  -> {ok, input, color, shape, size, ...}
//! build [--json F] [--css F] [--scheme SLUG --selector SEL]  -> {ok, written}
//! check                                 -> {ok, drift:[...]}
//! preview [--out F]                     -> {ok, path}   a specimen page
//! scheme list|show|apply|import|export|set|remove|duplicate|from-wallpaper
//! toolkits [MODE] [ACCENT] [--tokens F] [--only NAME]   (new: colorscheme.sh)
//! ```
//!
//! Every command prints one JSON object and exits 0 (`scheme export` prints
//! YAML); a malformed command line is argparse's usage error and exit 2.

use std::collections::{HashMap, HashSet};
use std::io::Write as _;
use std::process::{Command, Stdio};

use crate::artefacts::{css_vars_value, gen_css, gen_json, specimen};
use crate::engine::{
    Config, DEFAULT_SCHEME, LEGACY_SCHEME, ROLES, accent_presets, design_tokens, hex6, is_builtin, is_builtin_slug,
    norm_scheme, read_conf_checked, sfield, slugify, tokens, truthy,
};
use crate::py::{self, Dict, Value};
use crate::schemes::{read_scheme_file, scheme_from_image, scheme_yaml};
use crate::{dict, paths};

/// Where the tool runs from: what Python's `__file__` would be, and the
/// checkout (or `/usr`) two levels up.
#[derive(Debug, Clone)]
pub struct Env {
    /// The parent of `bin/` (Python's `HERE`).
    pub here: String,
    /// `$XDG_CONFIG_HOME` or `~/.config` (Python's `CFG_DIR`).
    pub cfg_dir: String,
    /// The program name for usage messages.
    pub prog: String,
}

impl Env {
    /// From the process: `argv[0]` resolved the way the shell found it, never
    /// through symlinks (Python's `os.path.abspath(__file__)`).
    pub fn from_process() -> Env {
        let argv0 = std::env::args().next().unwrap_or_else(|| "ewe-theme".into());
        let file = if argv0.contains('/') {
            paths::abspath(&argv0)
        } else {
            paths::which(&argv0)
                .map(|p| paths::abspath(&p))
                .or_else(|| std::env::current_exe().ok().map(|p| p.to_string_lossy().into_owned()))
                .unwrap_or_else(|| paths::abspath(&argv0))
        };
        let here = paths::dirname(&paths::dirname(&file));
        Env { here, cfg_dir: cfg_dir(), prog: paths::basename(&argv0).to_string() }
    }

    /// `~/.config/ewe/ewe.conf`.
    pub fn ewe_conf(&self) -> String {
        paths::join(&paths::join(&self.cfg_dir, "ewe"), "ewe.conf")
    }

    /// `~/.config/quickshell/theme-tokens.json`.
    pub fn out_json(&self) -> String {
        paths::join(&paths::join(&self.cfg_dir, "quickshell"), "theme-tokens.json")
    }

    /// `<here>/design/tokens.css`.
    pub fn out_css(&self) -> String {
        paths::join(&paths::join(&self.here, "design"), "tokens.css")
    }
}

/// `$XDG_CONFIG_HOME` (any non-empty value, as Python's `or`) or `~/.config`.
pub fn cfg_dir() -> String {
    match std::env::var("XDG_CONFIG_HOME") {
        Ok(v) if !v.is_empty() => v,
        _ => paths::join(&home(), ".config"),
    }
}

/// `os.path.expanduser("~")`.
pub fn home() -> String {
    std::env::var("HOME").unwrap_or_else(|_| "/".into())
}

/// The early exit every command ends in.
pub struct Exit(pub i32);

type R<T> = Result<T, Exit>;

/// Print one JSON object and exit 0.
fn out(v: Value) -> Exit {
    let mut so = std::io::stdout().lock();
    let _ = writeln!(so, "{}", py::dumps(&v));
    let _ = so.flush();
    Exit(0)
}

/// `{"ok": false, "error": code, "message": msg}` and exit 0.
fn fail(code: &str, msg: &str) -> Exit {
    out(Value::Dict(dict! {"ok" => false, "error" => code, "message" => msg}))
}

// ═══ argparse, the parts this tool uses ═══════════════════════════════════
struct Opt {
    names: &'static [&'static str],
    dest: &'static str,
    flag: bool,
}

struct Spec {
    prog: String,
    opts: Vec<Opt>,
    positionals: Vec<(&'static str, bool)>,
    subs: Option<(&'static str, &'static [&'static str])>,
}

#[derive(Default, Debug)]
struct Parsed {
    values: HashMap<String, String>,
    flags: HashSet<String>,
    sub: Option<(String, Vec<String>)>,
}

/// argparse's usage error: exit 2.
fn usage_error(prog: &str, msg: &str) -> Exit {
    eprintln!("usage: {prog} [-h] ...");
    eprintln!("{prog}: error: {msg}");
    Exit(2)
}

fn looks_negative(a: &str) -> bool {
    let b = a.as_bytes();
    b.len() > 1 && b[0] == b'-' && (b[1].is_ascii_digit() || (b[1] == b'.' && b.len() > 2 && b[2].is_ascii_digit()))
}

fn is_option(a: &str, spec: &Spec) -> bool {
    if !a.starts_with('-') || a.len() == 1 {
        return false;
    }
    let name = a.split_once('=').map_or(a, |(n, _)| n);
    if spec.opts.iter().any(|o| o.names.contains(&name)) || a == "-h" || a == "--help" {
        return true;
    }
    if looks_negative(a) {
        return false;
    }
    !a.contains(' ')
}

enum Resolved<'a> {
    Opt(&'a Opt),
    Help,
    Ambiguous(Vec<&'static str>),
    Unknown,
}

fn resolve<'a>(spec: &'a Spec, name: &str) -> Resolved<'a> {
    if name == "-h" || name == "--help" {
        return Resolved::Help;
    }
    if let Some(o) = spec.opts.iter().find(|o| o.names.contains(&name)) {
        return Resolved::Opt(o);
    }
    if name.starts_with("--") && name.len() > 2 {
        let mut hits: Vec<(&'static str, &Opt)> = Vec::new();
        for o in &spec.opts {
            for n in o.names {
                if n.starts_with(name) {
                    hits.push((n, o));
                }
            }
        }
        if "--help".starts_with(name) {
            if hits.is_empty() {
                return Resolved::Help;
            }
            hits.push(("--help", &spec.opts[0]));
        }
        match hits.len() {
            0 => Resolved::Unknown,
            1 => Resolved::Opt(hits[0].1),
            _ => Resolved::Ambiguous(hits.iter().map(|h| h.0).collect()),
        }
    } else {
        Resolved::Unknown
    }
}

fn parse(spec: &Spec, args: &[String], extras: &mut Vec<String>) -> R<Parsed> {
    let mut p = Parsed::default();
    let mut pos = 0usize;
    let mut only_pos = false;
    let mut i = 0usize;
    while i < args.len() {
        let a = &args[i];
        if !only_pos && a == "--" {
            only_pos = true;
            i += 1;
            continue;
        }
        if !only_pos && is_option(a, spec) {
            let (name, inline) = match a.split_once('=') {
                Some((n, v)) if n.starts_with("--") => (n.to_string(), Some(v.to_string())),
                _ => (a.clone(), None),
            };
            match resolve(spec, &name) {
                Resolved::Help => {
                    println!("usage: {} [-h] ...", spec.prog);
                    return Err(Exit(0));
                }
                Resolved::Ambiguous(names) => {
                    return Err(usage_error(
                        &spec.prog,
                        &format!("ambiguous option: {name} could match {}", names.join(", ")),
                    ));
                }
                Resolved::Unknown => extras.push(a.clone()),
                Resolved::Opt(o) => {
                    if o.flag {
                        if let Some(v) = inline {
                            return Err(usage_error(
                                &spec.prog,
                                &format!("argument {}: ignored explicit argument '{v}'", o.names.join("/")),
                            ));
                        }
                        p.flags.insert(o.dest.to_string());
                    } else {
                        let v = match inline {
                            Some(v) => v,
                            None => {
                                let next = args.get(i + 1);
                                match next {
                                    Some(n) if !is_option(n, spec) => {
                                        i += 1;
                                        n.clone()
                                    }
                                    _ => {
                                        return Err(usage_error(
                                            &spec.prog,
                                            &format!("argument {}: expected one argument", o.names.join("/")),
                                        ));
                                    }
                                }
                            }
                        };
                        p.values.insert(o.dest.to_string(), v);
                    }
                }
            }
            i += 1;
            continue;
        }
        if pos < spec.positionals.len() {
            p.values.insert(spec.positionals[pos].0.to_string(), a.clone());
            pos += 1;
        } else if let Some((dest, choices)) = spec.subs
            && p.sub.is_none()
        {
            if !choices.contains(&a.as_str()) {
                let list: Vec<String> = choices.iter().map(|c| format!("'{c}'")).collect();
                return Err(usage_error(
                    &spec.prog,
                    &format!("argument {dest}: invalid choice: {} (choose from {})", py::str_repr(a), list.join(", ")),
                ));
            }
            p.sub = Some((a.clone(), args[i + 1..].to_vec()));
            break;
        } else {
            extras.push(a.clone());
        }
        i += 1;
    }
    let missing: Vec<&str> = spec.positionals[pos..].iter().filter(|(_, req)| *req).map(|(n, _)| *n).collect();
    if !missing.is_empty() {
        return Err(usage_error(&spec.prog, &format!("the following arguments are required: {}", missing.join(", "))));
    }
    Ok(p)
}

const CONF: Opt = Opt { names: &["--conf"], dest: "conf", flag: false };

fn opt(name: &'static [&'static str], dest: &'static str) -> Opt {
    Opt { names: name, dest, flag: false }
}
fn flag(name: &'static [&'static str], dest: &'static str) -> Opt {
    Opt { names: name, dest, flag: true }
}

/// Everything argparse put in the namespace.
#[derive(Debug, Default)]
pub struct Args {
    /// The top-level command (`None` = show).
    pub cmd: Option<String>,
    /// `scheme`'s verb.
    pub scheme_cmd: Option<String>,
    /// Option and positional values by dest.
    pub values: HashMap<String, String>,
    /// store_true flags set.
    pub flags: HashSet<String>,
    /// What follows `toolkits` (parsed by that verb).
    pub rest: Vec<String>,
}

impl Args {
    fn get(&self, k: &str) -> Option<&str> {
        self.values.get(k).map(String::as_str)
    }
    fn has(&self, k: &str) -> bool {
        self.flags.contains(k)
    }
}

/// Parse a command line (without `argv[0]`).
pub fn parse_args(prog: &str, argv: &[String]) -> R<Args> {
    let mut extras = Vec::new();
    let top = Spec {
        prog: prog.into(),
        opts: vec![CONF],
        positionals: vec![],
        subs: Some(("cmd", &["show", "build", "check", "preview", "scheme", "toolkits"])),
    };
    let p = parse(&top, argv, &mut extras)?;
    let mut a = Args { values: p.values, flags: p.flags, ..Default::default() };
    if let Some((cmd, rest)) = p.sub {
        let sub_prog = format!("{prog} {cmd}");
        // the subparser's own --conf default (None) replaces the top-level one
        a.values.remove("conf");
        let spec = match cmd.as_str() {
            "show" => Spec { prog: sub_prog, opts: vec![CONF], positionals: vec![("legacy_look", false)], subs: None },
            "build" => Spec {
                prog: sub_prog,
                opts: vec![
                    CONF,
                    opt(&["--json"], "json"),
                    opt(&["--css"], "css"),
                    opt(&["--scheme"], "scheme"),
                    opt(&["--selector"], "selector"),
                ],
                positionals: vec![],
                subs: None,
            },
            "check" => Spec {
                prog: sub_prog,
                opts: vec![CONF, opt(&["--json"], "json"), opt(&["--css"], "css")],
                positionals: vec![],
                subs: None,
            },
            "preview" => {
                Spec { prog: sub_prog, opts: vec![CONF, opt(&["--out"], "out")], positionals: vec![], subs: None }
            }
            "scheme" => Spec {
                prog: sub_prog,
                opts: vec![CONF, flag(&["--no-hooks"], "no_hooks")],
                positionals: vec![],
                subs: Some((
                    "scheme_cmd",
                    &["list", "show", "apply", "import", "duplicate", "remove", "export", "set", "from-wallpaper"],
                )),
            },
            _ => {
                // toolkits: its own small parser (crate::toolkits)
                a.cmd = Some(cmd);
                a.rest = rest;
                return Ok(a);
            }
        };
        let sp = parse(&spec, &rest, &mut extras)?;
        a.values.extend(sp.values);
        a.flags.extend(sp.flags);
        a.cmd = Some(cmd.clone());
        if let Some((verb, rest2)) = sp.sub {
            let vprog = format!("{prog} scheme {verb}");
            let vspec = match verb.as_str() {
                "list" => Spec { prog: vprog, opts: vec![], positionals: vec![], subs: None },
                "show" | "export" => Spec { prog: vprog, opts: vec![], positionals: vec![("slug", false)], subs: None },
                "apply" | "remove" => Spec { prog: vprog, opts: vec![], positionals: vec![("slug", true)], subs: None },
                "import" => Spec {
                    prog: vprog,
                    opts: vec![
                        opt(&["--name"], "name"),
                        opt(&["--slug"], "slug_opt"),
                        opt(&["--accent"], "accent"),
                        opt(&["--flavour"], "flavour"),
                        flag(&["--apply"], "apply"),
                    ],
                    positionals: vec![("path", true)],
                    subs: None,
                },
                "duplicate" => Spec {
                    prog: vprog,
                    opts: vec![opt(&["--name"], "name"), opt(&["--slug"], "slug_opt"), flag(&["--apply"], "apply")],
                    positionals: vec![("slug", true)],
                    subs: None,
                },
                "set" => Spec {
                    prog: vprog,
                    opts: vec![opt(&["--slug"], "slug_opt")],
                    positionals: vec![("field", true), ("value", true)],
                    subs: None,
                },
                _ => Spec {
                    prog: vprog,
                    opts: vec![
                        opt(&["--path"], "path"),
                        opt(&["--name"], "name"),
                        flag(&["--light"], "light"),
                        flag(&["--apply"], "apply"),
                        flag(&["--if-changed"], "if_changed"),
                    ],
                    positionals: vec![],
                    subs: None,
                },
            };
            let vp = parse(&vspec, &rest2, &mut extras)?;
            a.values.extend(vp.values);
            a.flags.extend(vp.flags);
            a.scheme_cmd = Some(verb);
        }
    }
    if !extras.is_empty() {
        return Err(usage_error(prog, &format!("unrecognized arguments: {}", extras.join(" "))));
    }
    if !a.values.contains_key("conf") {
        // argparse lets the subparser's default wipe a --conf given before
        // the command; the Python tool re-reads it with a parser that knows
        // only --conf. The same scan, here.
        if let Some(c) = pre_conf(argv) {
            a.values.insert("conf".into(), c);
        }
    }
    Ok(a)
}

fn pre_conf(argv: &[String]) -> Option<String> {
    let mut conf = None;
    let mut i = 0;
    while i < argv.len() {
        let a = &argv[i];
        if a == "--" {
            break;
        }
        let (name, inline) = match a.split_once('=') {
            Some((n, v)) => (n, Some(v.to_string())),
            None => (a.as_str(), None),
        };
        if name.len() >= 3 && name.starts_with("--") && "--conf".starts_with(name) {
            match inline {
                Some(v) => conf = Some(v),
                None => {
                    if let Some(n) = argv.get(i + 1) {
                        conf = Some(n.clone());
                        i += 1;
                    }
                }
            }
        }
        i += 1;
    }
    conf
}

// ═══ commands ═════════════════════════════════════════════════════════════

/// Run the tool with these arguments; the process exit code.
pub fn run(env: &Env, argv: &[String]) -> i32 {
    let a = match parse_args(&env.prog, argv) {
        Ok(a) => a,
        Err(Exit(code)) => return code,
    };
    let r = match a.cmd.as_deref().unwrap_or("show") {
        "build" => cmd_build(env, &a),
        "check" => cmd_check(env, &a),
        "preview" => cmd_preview(env, &a),
        "scheme" => cmd_scheme(env, &a),
        "toolkits" => crate::toolkits::cmd_toolkits(env, a.get("conf"), &a.rest),
        _ => cmd_show(env, &a),
    };
    match r {
        Ok(e) | Err(e) => e.0,
    }
}

/// ewe.conf, or the traceback Python's tool would end in.
fn load_conf(env: &Env, a: &Args) -> R<(Config, String)> {
    read_conf_checked(&conf_path(env, a)).map_err(crash)
}

fn conf_path(env: &Env, a: &Args) -> String {
    match a.get("conf") {
        Some(c) if !c.is_empty() => c.to_string(),
        _ => env.ewe_conf(),
    }
}

fn cmd_show(env: &Env, a: &Args) -> R<Exit> {
    let (cfg, src) = load_conf(env, a)?;
    let t = tokens(&cfg);
    Ok(out(Value::Dict(dict! {
        "ok" => true, "conf" => src, "input" => t.input.clone(), "color" => t.color_value(),
        "alpha" => t.alpha_value(), "shape" => t.shape_value(), "size" => t.size_value(), "type" => t.type_value(),
        "motion" => t.motion.clone(), "opacity" => t.opacity_value(), "surface" => t.surface.clone(),
        "bar" => t.bar.clone(), "dock" => t.dock.clone(), "presets" => t.presets.clone(),
        "accessibility" => t.accessibility.clone(), "brand" => t.brand.clone(), "scheme" => t.scheme.clone(),
        "adjusted" => t.adjusted_value(), "accent_presets" => accent_presets(), "css_vars" => css_vars_value(&t),
    })))
}

/// Write `text` to `path` through a temp file and a rename (dirs made).
pub fn write_atomic(path: &str, text: &str) -> std::io::Result<()> {
    let d = paths::dirname(path);
    if !d.is_empty() && !std::path::Path::new(&d).is_dir() {
        std::fs::create_dir_all(&d)?;
    }
    let tmp = format!("{path}.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

/// An uncaught Python exception: the traceback's last line, exit 1.
pub(crate) fn crash(e: impl std::fmt::Display) -> Exit {
    eprintln!("Traceback (most recent call last):\n{e}");
    Exit(1)
}

fn cmd_build(env: &Env, a: &Args) -> R<Exit> {
    let (cfg, src) = load_conf(env, a)?;
    let scheme = a.get("scheme").filter(|s| !s.is_empty());
    let selector = a.get("selector").filter(|s| !s.is_empty()).unwrap_or(":root");
    let t = match scheme {
        Some(s) => match design_tokens(&cfg, Some(s)) {
            Some(t) => t,
            None => return Err(fail("no-scheme", &format!("no scheme {} (ewe-theme scheme list)", py::str_repr(s)))),
        },
        None => tokens(&cfg),
    };
    let mut written: Vec<Value> = Vec::new();
    let mut skipped: Vec<Value> = Vec::new();
    let jp = match a.get("json") {
        Some(j) => Some(j.to_string()),
        None => scheme.is_none().then(|| env.out_json()),
    };
    match jp {
        None => skipped.push("json (asked to discard)".into()),
        Some(j) if j == "/dev/null" => skipped.push("json (asked to discard)".into()),
        Some(j) => {
            write_atomic(&j, &gen_json(&t)).map_err(crash)?;
            written.push(j.into());
        }
    }
    let cp = a.get("css").map(str::to_string).unwrap_or_else(|| env.out_css());
    if cp == "/dev/null" {
        skipped.push("css (asked to discard)".into());
    } else {
        let d = paths::dirname(&cp);
        let d = if d.is_empty() { ".".to_string() } else { d };
        if std::path::Path::new(&d).is_dir() {
            let dt = design_tokens(&cfg, scheme).expect("checked above");
            write_atomic(&cp, &gen_css(&dt, selector)).map_err(crash)?;
            written.push(cp.into());
        } else {
            skipped.push(format!("css (no {})", paths::dirname(&cp)).into());
        }
    }
    Ok(out(Value::Dict(dict! {
        "ok" => true, "conf" => src, "accent" => t.input_str("accent"), "scheme" => t.input_str("scheme_slug"),
        "css_scheme" => scheme.unwrap_or(DEFAULT_SCHEME), "written" => written, "skipped" => skipped,
    })))
}

fn read_text_file(path: &str) -> std::io::Result<String> {
    let bytes = std::fs::read(path)?;
    let text = String::from_utf8(bytes).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    Ok(crate::schemes::universal_newlines(&text))
}

fn cmd_check(env: &Env, a: &Args) -> R<Exit> {
    let (cfg, src) = load_conf(env, a)?;
    let t = tokens(&cfg);
    let mut drift: Vec<Value> = Vec::new();
    let jp = a.get("json").filter(|s| !s.is_empty()).map(str::to_string).unwrap_or_else(|| env.out_json());
    let cp = a.get("css").filter(|s| !s.is_empty()).map(str::to_string).unwrap_or_else(|| env.out_css());
    let want_css = || gen_css(&design_tokens(&cfg, None).expect("the default scheme"), ":root");
    for (path, want) in [(jp, gen_json(&t)), (cp, want_css())] {
        if path == "/dev/null" {
            continue;
        }
        match read_text_file(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::InvalidData => return Err(crash(e)),
            Err(_) => drift
                .push(Value::Dict(dict! {"path" => path.clone(), "why" => "missing \u{2014} run `ewe-theme build`"})),
            Ok(got) if got != want => drift.push(Value::Dict(
                dict! {"path" => path.clone(), "why" => "stale \u{2014} rebuild with `ewe-theme build`"},
            )),
            Ok(_) => {}
        }
    }
    Ok(out(Value::Dict(dict! {"ok" => drift.is_empty(), "conf" => src, "drift" => drift})))
}

fn cmd_preview(env: &Env, a: &Args) -> R<Exit> {
    let (cfg, src) = load_conf(env, a)?;
    let t = tokens(&cfg);
    let html = specimen(&t);
    let target = match a.get("out") {
        Some(o) if !o.is_empty() => o.to_string(),
        _ => paths::join(&paths::join(&env.here, "design"), "specimen.html"),
    };
    write_atomic(&target, &html).map_err(crash)?;
    Ok(out(Value::Dict(dict! {"ok" => true, "path" => target, "conf" => src, "accent" => t.input_str("accent")})))
}

// ── scheme ─────────────────────────────────────────────────────────────────

fn ewe_conf_exe(env: &Env) -> Option<String> {
    let sib = paths::join(&paths::join(&env.here, "bin"), "ewe-conf");
    if std::path::Path::new(&sib).exists() { Some(sib) } else { paths::which("ewe-conf") }
}

/// `ewe-conf set [--no-hooks] KEY JSON` — the one writer of ewe.conf.
pub fn conf_set(env: &Env, key: &str, value: &Value, hooks: bool) -> R<()> {
    let Some(exe) = ewe_conf_exe(env) else {
        return Err(fail("no-ewe-conf", "ewe-conf not found beside this tool or on PATH"));
    };
    let mut cmd = Command::new(&exe);
    cmd.arg("set");
    if !hooks {
        cmd.arg("--no-hooks");
    }
    cmd.arg(key).arg(py::dumps(value));
    cmd.stdin(Stdio::inherit());
    let r = cmd.output().map_err(crash)?;
    if !r.status.success() {
        let err = String::from_utf8_lossy(&r.stderr).into_owned();
        let msg = if err.is_empty() { String::from_utf8_lossy(&r.stdout).into_owned() } else { err };
        return Err(fail("conf-set", &format!("ewe-conf set {key} failed: {}", py::strip(&msg))));
    }
    Ok(())
}

fn current_wallpaper(env: &Env) -> Option<String> {
    let conf = paths::join(&paths::join(&paths::join(&env.cfg_dir, "hypr"), "generated"), "wallpapers.conf");
    let text = std::fs::read(&conf).ok()?;
    let text = crate::schemes::universal_newlines(&String::from_utf8_lossy(&text));
    for line in text.split_inclusive('\n') {
        let line = py::strip(line);
        if line.is_empty() || line.starts_with('#') || !line.contains('=') {
            continue;
        }
        let v = py::strip(line.split_once('=').expect("has '='").1).trim_matches('"');
        let lower = v.to_lowercase();
        if [".png", ".jpg", ".jpeg", ".webp", ".bmp"].iter().any(|e| lower.ends_with(e))
            && std::path::Path::new(v).is_file()
        {
            return Some(v.to_string());
        }
    }
    None
}

fn scheme_summary(sc: &Dict, cfg: &Config, current: &str) -> Value {
    let p = |k: &str| crate::engine::pal(sc, k).unwrap_or("").to_string();
    let acc = cfg.scheme_accent(sc);
    let slug = sfield(sc, "slug");
    let cur = current == slug || (current == LEGACY_SCHEME && slug == DEFAULT_SCHEME);
    let mut ov: Vec<String> =
        sc.get("overrides").and_then(Value::as_dict).map(|o| o.keys().cloned().collect()).unwrap_or_default();
    ov.sort();
    Value::Dict(dict! {
        "slug" => slug, "name" => sfield(sc, "name"), "variant" => sfield(sc, "variant"),
        "builtin" => is_builtin(sc), "semantic" => sc.get("semantic").cloned().unwrap_or(Value::Bool(true)),
        "accent" => acc.clone(), "current" => cur,
        "source" => sc.get("source").cloned().unwrap_or(Value::from("")),
        "overrides" => Value::List(ov.into_iter().map(Value::Str).collect()),
        "swatch" => Value::List(vec![p("base00").into(), p("base01").into(), p("base05").into(), acc.into(), p("base08").into()]),
    })
}

/// What goes into ewe.conf: the record minus the built-in mark.
fn user_record(sc: &Dict) -> Dict {
    sc.iter().filter(|(k, _)| k.as_str() != "builtin").map(|(k, v)| (k.clone(), v.clone())).collect()
}

fn cmd_scheme(env: &Env, a: &Args) -> R<Exit> {
    let (mut cfg, _src) = load_conf(env, a)?;
    let hooks = !a.has("no_hooks");
    let current = cfg.scheme.clone();
    let verb = a.scheme_cmd.clone().unwrap_or_else(|| "list".into());
    let shown_current = if current == LEGACY_SCHEME { DEFAULT_SCHEME.to_string() } else { current.clone() };
    let save_list = |lst: &[Dict]| -> R<()> {
        let v = Value::List(lst.iter().map(|s| Value::Dict(user_record(s))).collect());
        conf_set(env, "desktop.theme.schemes", &v, false)
    };
    let not_found =
        |slug: &str| fail("no-scheme", &format!("no scheme {} (ewe-theme scheme list)", py::str_repr(slug)));
    match verb.as_str() {
        "list" => {
            let list: Vec<Value> = cfg.all_schemes().iter().map(|s| scheme_summary(s, &cfg, &current)).collect();
            Ok(out(Value::Dict(dict! {"ok" => true, "current" => shown_current, "schemes" => list})))
        }
        "show" => {
            let slug = a.get("slug").filter(|s| !s.is_empty()).unwrap_or(&current).to_string();
            let Some(sc) = cfg.find_scheme(&slug).cloned() else { return Err(not_found(&slug)) };
            let mut c2 = cfg.clone();
            c2.scheme = sfield(&sc, "slug").to_string();
            let t = tokens(&c2);
            let roles: Dict = ROLES.iter().map(|k| (k.to_string(), Value::from(t.color[*k].as_str()))).collect();
            Ok(out(Value::Dict(dict! {
                "ok" => true, "current" => shown_current, "scheme" => sc, "accent" => t.input_str("accent"),
                "roles" => roles, "adjusted" => t.adjusted_value(),
            })))
        }
        "apply" => {
            let raw = a.get("slug").unwrap_or("");
            let slug = if raw == LEGACY_SCHEME { DEFAULT_SCHEME } else { raw };
            if cfg.find_scheme(slug).is_none() {
                return Err(fail(
                    "no-scheme",
                    &format!(
                        "no scheme {} \u{2014} import it first (ewe-theme scheme import FILE)",
                        py::str_repr(slug)
                    ),
                ));
            }
            conf_set(env, "desktop.theme.scheme", &Value::from(slug), hooks)?;
            Ok(out(Value::Dict(dict! {"ok" => true, "scheme" => slug})))
        }
        "import" => {
            let path = a.get("path").unwrap_or("");
            let mut sc = match read_scheme_file(path, a.get("flavour")) {
                Ok(sc) => sc,
                Err(e) => return Err(fail("import", &e)),
            };
            if let Some(n) = a.get("name").filter(|n| !n.is_empty()) {
                sc.insert("name".into(), Value::from(n));
                sc.insert("slug".into(), Value::from(slugify(n)));
            }
            if let Some(s) = a.get("slug_opt").filter(|s| !s.is_empty()) {
                sc.insert("slug".into(), Value::from(slugify(s)));
            }
            if let Some(acc) = a.get("accent").filter(|s| !s.is_empty()) {
                let Some(h) = hex6(acc) else { return Err(fail("bad-accent", "accent must be a hex colour")) };
                sc.insert("accent".into(), Value::from(h));
            }
            let slug = sfield(&sc, "slug").to_string();
            if is_builtin_slug(&slug) {
                return Err(fail(
                    "builtin",
                    &format!(
                        "{} is a built-in scheme \u{2014} import it under another name (--name or --slug), or duplicate it (ewe-theme scheme duplicate {slug})",
                        py::str_repr(&slug)
                    ),
                ));
            }
            let mut lst: Vec<Dict> = cfg.schemes.iter().filter(|s| sfield(s, "slug") != slug).cloned().collect();
            lst.push(sc.clone());
            save_list(&lst)?;
            let apply = a.has("apply");
            if apply {
                conf_set(env, "desktop.theme.scheme", &Value::from(slug.as_str()), hooks)?;
            }
            let cur = if apply { slug.clone() } else { current.clone() };
            Ok(out(Value::Dict(
                dict! {"ok" => true, "imported" => scheme_summary(&sc, &cfg, &cur), "applied" => apply},
            )))
        }
        "duplicate" => {
            let slug = a.get("slug").unwrap_or("");
            let Some(sc) = cfg.find_scheme(slug).cloned() else { return Err(not_found(slug)) };
            let mut cp = user_record(&sc);
            let name = match a.get("name").filter(|n| !n.is_empty()) {
                Some(n) => n.to_string(),
                None => format!("{} copy", sfield(&sc, "name")),
            };
            cp.insert("name".into(), Value::from(name.as_str()));
            let slug_src = a.get("slug_opt").filter(|s| !s.is_empty()).map(str::to_string).unwrap_or(name);
            let new_slug = slugify(&slug_src);
            cp.insert("slug".into(), Value::from(new_slug.as_str()));
            if is_builtin_slug(&new_slug) {
                return Err(fail(
                    "builtin",
                    &format!("{} is a built-in slug \u{2014} pick another with --slug", py::str_repr(&new_slug)),
                ));
            }
            cp.shift_remove("source");
            if is_builtin(&sc) {
                cp.insert("accent".into(), Value::from(cfg.scheme_accent(&sc)));
            }
            let cp = norm_scheme(&cp, false).expect("a copy of a valid scheme is valid");
            let cs = sfield(&cp, "slug").to_string();
            let mut lst: Vec<Dict> = cfg.schemes.iter().filter(|s| sfield(s, "slug") != cs).cloned().collect();
            lst.push(cp.clone());
            save_list(&lst)?;
            let apply = a.has("apply");
            if apply {
                conf_set(env, "desktop.theme.scheme", &Value::from(cs.as_str()), hooks)?;
            }
            let cur = if apply { cs.clone() } else { current.clone() };
            Ok(out(Value::Dict(dict! {
                "ok" => true, "duplicated" => scheme_summary(&cp, &cfg, &cur), "from" => sfield(&sc, "slug"), "applied" => apply,
            })))
        }
        "remove" => {
            let slug = a.get("slug").unwrap_or("");
            let sc = user_scheme(&cfg, slug, "removed")?;
            let ss = sfield(&sc, "slug").to_string();
            let lst: Vec<Dict> = cfg.schemes.iter().filter(|s| sfield(s, "slug") != ss).cloned().collect();
            save_list(&lst)?;
            let was_current = current == ss;
            if was_current {
                conf_set(env, "desktop.theme.scheme", &Value::from(DEFAULT_SCHEME), hooks)?;
            }
            Ok(out(Value::Dict(dict! {
                "ok" => true, "removed" => ss, "current" => if was_current { DEFAULT_SCHEME.to_string() } else { current.clone() },
            })))
        }
        "export" => {
            let slug = a.get("slug").filter(|s| !s.is_empty()).unwrap_or(&current).to_string();
            let Some(mut sc) = cfg.find_scheme(&slug).cloned() else {
                return Err(fail("no-scheme", &format!("no scheme {}", py::str_repr(&slug))));
            };
            if is_builtin(&sc) {
                let acc = cfg.scheme_accent(&sc);
                sc.insert("accent".into(), Value::from(acc));
            }
            let mut so = std::io::stdout().lock();
            let _ = so.write_all(scheme_yaml(&sc).as_bytes());
            let _ = so.flush();
            Ok(Exit(0))
        }
        "set" => {
            let target = a.get("slug_opt").filter(|s| !s.is_empty()).map(str::to_string).unwrap_or(current.clone());
            let found = user_scheme(&cfg, &target, "changed")?;
            let slug = sfield(&found, "slug").to_string();
            // the record lives in cfg.schemes: change it there (Python mutates in place)
            let idx = cfg.schemes.iter().position(|s| sfield(s, "slug") == slug).expect("a user scheme");
            let field = a.get("field").unwrap_or("").to_string();
            let value = a.get("value").unwrap_or("").to_string();
            let key_of = |f: &str| -> Option<String> {
                if !f.starts_with("base") {
                    return None;
                }
                let k = f.to_uppercase().replace("BASE", "base");
                crate::engine::scheme_keys().contains(&k).then_some(k)
            };
            {
                let sc = &mut cfg.schemes[idx];
                if field == "accent" {
                    let Some(v) = hex6(&value) else { return Err(fail("bad-value", "accent must be a hex colour")) };
                    sc.insert("accent".into(), Value::from(v));
                } else if let Some(k) = key_of(&field) {
                    let Some(v) = hex6(&value) else {
                        return Err(fail("bad-value", &format!("{field} must be a hex colour")));
                    };
                    if let Some(Value::Dict(p)) = sc.get_mut("palette") {
                        p.insert(k, Value::from(v));
                    }
                } else if field == "name" {
                    sc.insert("name".into(), Value::from(value.as_str()));
                } else if field == "variant" {
                    if value != "dark" && value != "light" {
                        return Err(fail("bad-value", "variant is dark or light"));
                    }
                    sc.insert("variant".into(), Value::from(value.as_str()));
                } else if field == "semantic" {
                    sc.insert("semantic".into(), Value::Bool(truthy(Some(&Value::from(value.as_str())), true)));
                } else if let Some(role) = field.strip_prefix("overrides.") {
                    if !ROLES.contains(&role) {
                        return Err(fail("bad-field", &format!("overrides.<role>: one of {}", ROLES.join(", "))));
                    }
                    let mut ov = sc.get("overrides").and_then(Value::as_dict).cloned().unwrap_or_default();
                    let v = py::strip(&value).to_lowercase();
                    if matches!(v.as_str(), "" | "none" | "null" | "-") {
                        ov.shift_remove(role);
                    } else {
                        let Some(h) = hex6(&value) else {
                            return Err(fail(
                                "bad-value",
                                &format!("{field} must be a hex colour (or `none` to clear it)"),
                            ));
                        };
                        ov.insert(role.to_string(), Value::from(h));
                    }
                    if ov.is_empty() {
                        sc.shift_remove("overrides");
                    } else {
                        sc.insert("overrides".into(), Value::Dict(ov));
                    }
                } else {
                    return Err(fail(
                        "bad-field",
                        "fields: accent, name, variant, semantic, base00\u{2026}base17, overrides.<role>",
                    ));
                }
            }
            save_list(&cfg.schemes)?;
            if current == slug {
                conf_set(env, "desktop.theme.scheme", &Value::from(slug.as_str()), hooks)?;
            }
            let sc = cfg.schemes[idx].clone();
            Ok(out(Value::Dict(dict! {"ok" => true, "scheme" => scheme_summary(&sc, &cfg, &current)})))
        }
        "from-wallpaper" => {
            let path = match a.get("path").filter(|p| !p.is_empty()) {
                Some(p) => Some(p.to_string()),
                None => current_wallpaper(env),
            };
            let Some(path) = path.filter(|p| std::path::Path::new(p).is_file()) else {
                return Err(fail("no-wallpaper", "no image wallpaper is set (pass --path FILE)"));
            };
            if a.has("if_changed") {
                let prev = cfg.schemes.iter().find(|s| sfield(s, "slug") == "wallpaper");
                if let Some(prev) = prev
                    && prev.get("wallpaper").and_then(Value::as_str) == Some(path.as_str())
                    && current == "wallpaper"
                {
                    return Ok(out(Value::Dict(dict! {"ok" => true, "unchanged" => true, "wallpaper" => path})));
                }
            }
            let name = a.get("name").filter(|n| !n.is_empty()).unwrap_or("Wallpaper");
            let sc = match scheme_from_image(&path, a.has("light"), name) {
                Ok(Some(sc)) => sc,
                Ok(None) => return Err(fail("wallpaper", &format!("could not derive a palette from {path}"))),
                Err(e) => return Err(fail("wallpaper", &e)),
            };
            let ss = sfield(&sc, "slug").to_string();
            let mut lst: Vec<Dict> = cfg.schemes.iter().filter(|s| sfield(s, "slug") != ss).cloned().collect();
            lst.push(sc.clone());
            save_list(&lst)?;
            let apply = a.has("apply");
            if apply {
                conf_set(env, "desktop.theme.scheme", &Value::from(ss.as_str()), hooks)?;
            }
            let cur = if apply { ss.clone() } else { current.clone() };
            Ok(out(Value::Dict(dict! {
                "ok" => true, "scheme" => scheme_summary(&sc, &cfg, &cur), "wallpaper" => path, "applied" => apply,
            })))
        }
        _ => Err(fail(
            "bad-verb",
            "scheme verbs: list, show, apply, import, duplicate, remove, export, set, from-wallpaper",
        )),
    }
}

fn user_scheme(cfg: &Config, slug: &str, what: &str) -> R<Dict> {
    let Some(sc) = cfg.find_scheme(slug) else {
        return Err(fail("no-scheme", &format!("no scheme {} (ewe-theme scheme list)", py::str_repr(slug))));
    };
    if is_builtin(sc) {
        return Err(fail(
            "builtin",
            &format!(
                "{} is built in and cannot be {what} \u{2014} duplicate it first (ewe-theme scheme duplicate {})",
                sfield(sc, "name"),
                sfield(sc, "slug")
            ),
        ));
    }
    Ok(sc.clone())
}
