//! The generated files, derived purely from the document — Hyprland's
//! `generated/*.lua`, `wallpapers.conf`, the managed block of
//! `~/.ssh/config` — and the parsers `import` reads them back with. Each is
//! byte-identical to what the Python tool (and before it the Settings UIs)
//! wrote.

use std::sync::OnceLock;

use regex::Regex;

use crate::doc::{gv, gv_or, table};
use crate::obj;
use crate::py;
use crate::schema;
use crate::value::{Fail, Map, R, Value};

fn re(cell: &'static OnceLock<Regex>, pat: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pat).expect("a valid pattern"))
}

/// `str(v)` for a Lua string body: `\` and `"` escaped, a line break as `\n`
/// (it would end the string, and with it the file), no other control character.
pub fn lua_esc(v: &Value) -> String {
    lua_esc_str(&v.py_str())
}

fn lua_esc_str(s: &str) -> String {
    let s = s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n");
    s.chars().filter(|c| !is_control(*c)).collect()
}

fn lua_unesc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match it.peek() {
            Some(&next) if c == '\\' && next != '\n' => {
                out.push(if next == 'n' { '\n' } else { next });
                it.next();
            }
            _ => out.push(c),
        }
    }
    out
}

fn is_control(c: char) -> bool {
    (c as u32) < 32 || c as u32 == 127
}

/// The number at `v`, whatever arrived: `"6"` is one too; a boolean, ∞, NaN
/// and anything else is none.
fn number(v: &Value) -> Option<Value> {
    static NUM: OnceLock<Regex> = OnceLock::new();
    match v {
        Value::Int(_) | Value::BigInt(_) => Some(v.clone()),
        Value::Float(f) if f.is_finite() => Some(v.clone()),
        Value::Str(s) => {
            let s = py::strip(s);
            if !re(&NUM, r"^-?[0-9]{1,9}(\.[0-9]{1,9})?$").is_match(s) {
                return None;
            }
            if s.contains('.') { s.parse().ok().map(Value::Float) } else { s.parse().ok().map(Value::Int) }
        }
        _ => None,
    }
}

fn num(v: Option<&Value>, default: f64) -> f64 {
    v.and_then(number).and_then(|n| n.as_f64()).filter(|f| f.is_finite()).unwrap_or(default)
}

/// A float as JavaScript prints it: 1.0 → 1, 0.5 → 0.5 (`_n`).
fn js_num(f: f64) -> String {
    if f.fract() == 0.0 { py::float_int_digits(f) } else { py::float_repr(f) }
}

/// A number in generated Lua — never the text that stood in the file: the
/// document comes from the account, and Hyprland RUNS these files (a string
/// `gaps_in` was code on every signed-in computer, 2026-12-31).
pub fn lua_num(v: &Value, default: f64) -> String {
    match number(v) {
        Some(Value::Float(f)) => js_num(f),
        Some(n) => n.py_str(),
        None => js_num(default),
    }
}

fn lua_bool(v: &Value) -> &'static str {
    if v.truthy() { "true" } else { "false" }
}

// ── animations.lua ──────────────────────────────────────────────────────────

/// The curves (ported from ewe-settings hypr.js — kept in lockstep); the
/// spring is critically damped, so nothing overshoots.
const ANIM_CURVES: &[(&str, Option<[[f64; 2]; 2]>)] = &[
    ("snap", Some([[0.16, 1.0], [0.3, 1.0]])),
    ("easeOutQuint", Some([[0.23, 1.0], [0.32, 1.0]])),
    ("quick", Some([[0.15, 0.0], [0.1, 1.0]])),
    ("easeInOutCubic", Some([[0.65, 0.05], [0.36, 1.0]])),
    ("linear", Some([[0.0, 0.0], [1.0, 1.0]])),
    ("spring", None),
];
const SPRING: (&str, &str, &str) = ("1", "71.2633", "16.8835186");
const ANIM_LEAVES: &[&str] = &["windows", "windowsOut", "fade", "workspaces", "layers", "border"];
const RETIRED_CURVES: &[&str] = &["overshoot"];

/// The default preset, "Snappy".
pub fn anim_default() -> Map {
    let leaf = |on: bool, ms: i64, curve: &str| obj![("on", on), ("ms", ms), ("curve", curve)];
    let mut windows = leaf(true, 280, "snap");
    windows.insert("style".into(), "popin".into());
    windows.insert("pct".into(), Value::Int(92));
    let mut windows_out = leaf(true, 180, "quick");
    windows_out.insert("style".into(), "popin".into());
    windows_out.insert("pct".into(), Value::Int(92));
    let mut workspaces = leaf(true, 280, "snap");
    workspaces.insert("style".into(), "slide".into());
    let mut layers = leaf(true, 200, "quick");
    layers.insert("style".into(), "fade".into());
    obj![
        ("global", Value::Table(obj![("ms", 300), ("curve", "snap")])),
        (
            "anims",
            Value::Table(obj![
                ("windows", windows),
                ("windowsOut", windows_out),
                ("fade", leaf(true, 180, "quick")),
                ("workspaces", workspaces),
                ("layers", layers),
                ("border", leaf(true, 300, "easeOutQuint")),
            ])
        ),
    ]
}

/// A saved animation detail that uses a retired overshooting curve becomes
/// the default preset, keeping whether animations are on.
pub fn no_overshoot(detail: Option<&Value>) -> Option<Value> {
    let d = match detail {
        Some(Value::Table(d)) => d,
        other => return other.cloned(),
    };
    let curve = |v: Option<&Value>| -> Option<Value> {
        match v {
            Some(t) if t.truthy() => t.as_table().and_then(|t| t.get("curve")).cloned(),
            _ => None,
        }
    };
    let mut curves = vec![curve(d.get("global"))];
    if let Some(Value::Table(anims)) = d.get("anims").filter(|a| a.truthy()) {
        for a in anims.values() {
            if a.is_table() {
                curves.push(curve(Some(a)));
            }
        }
    }
    let retired = curves.iter().any(|c| matches!(c, Some(Value::Str(s)) if RETIRED_CURVES.contains(&s.as_str())));
    if !retired {
        return detail.cloned();
    }
    let mut out = anim_default();
    let enabled = !matches!(d.get("enabled"), Some(Value::Bool(false)));
    out.insert("enabled".into(), enabled.into());
    Some(Value::Table(out))
}

/// What the file may say in an animation: the document syncs, and this text is
/// Lua that Hyprland runs — a name that is not one of these is not written.
fn anim_curve(v: Option<&Value>) -> (&'static str, bool) {
    let name = v.and_then(Value::as_str).unwrap_or("snap");
    if name == "default" {
        return ("default", false);
    }
    ANIM_CURVES.iter().find(|(id, _)| *id == name).map_or(("snap", false), |(id, pts)| (*id, pts.is_none()))
}

fn anim_style_ok(style: &str) -> bool {
    static STYLE: OnceLock<Regex> = OnceLock::new();
    re(&STYLE, r"^[A-Za-z]{1,20}( [A-Za-z0-9%]{1,10})?$").is_match(style)
}

fn anim_leaf(leaf: &str, a: &Map, mult: f64) -> String {
    if !a.get("on").is_some_and(Value::truthy) {
        return format!("hl.animation({{ leaf = \"{leaf}\", enabled = false }})");
    }
    let sp = f64::max(0.1, num(a.get("ms"), 300.0) / 100.0 / if mult > 0.0 { mult } else { 1.0 });
    let (curve, spring) = anim_curve(a.get("curve"));
    let mut s = format!("hl.animation({{ leaf = \"{leaf}\", enabled = true, speed = {sp:.2}");
    s.push_str(&format!(", {} = \"{curve}\"", if spring { "spring" } else { "bezier" }));
    let mut style = match a.get("style") {
        Some(v) if v.truthy() => v.py_str(),
        _ => String::new(),
    };
    if style == "popin" {
        let pct = match a.get("pct").and_then(number) {
            Some(Value::Float(f)) => py::float_int_digits(f.round_ties_even()),
            Some(n) => n.py_str(),
            None => "88".into(),
        };
        style = format!("popin {pct}%");
    }
    if anim_style_ok(&style) {
        s.push_str(&format!(", style = \"{style}\""));
    }
    s + " })"
}

/// `generated/animations.lua` from `desktop.animations.detail` and the speed.
pub fn animations_lua(detail: &Map, mult: &Value) -> String {
    let mut lines = Vec::new();
    for (id, pts) in ANIM_CURVES {
        match pts {
            None => lines.push(format!(
                "hl.curve(\"{id}\", {{ type = \"spring\", mass = {}, stiffness = {}, dampening = {} }})",
                SPRING.0, SPRING.1, SPRING.2
            )),
            Some(p) => lines.push(format!(
                "hl.curve(\"{id}\", {{ type = \"bezier\", points = {{ {{{}, {}}}, {{{}, {}}} }} }})",
                js_num(p[0][0]),
                js_num(p[0][1]),
                js_num(p[1][0]),
                js_num(p[1][1])
            )),
        }
    }
    let mult = num(Some(mult), 1.0);
    let on = detail.get("enabled").is_none_or(Value::truthy) && mult > 0.0;
    lines.push(format!("hl.config({{ animations = {{ enabled = {} }} }})", if on { "true" } else { "false" }));
    if on {
        // global has no switch and no style of its own
        let g = table(detail.get("global"));
        let mut global = obj![("on", true)];
        global.extend(["ms", "curve"].iter().filter_map(|k| Some((k.to_string(), g.get(*k)?.clone()))));
        lines.push(anim_leaf("global", &global, mult));
        let anims = table(detail.get("anims"));
        for leaf in ANIM_LEAVES {
            let a = table(anims.get(*leaf));
            if !a.is_empty() {
                lines.push(anim_leaf(leaf, a, mult));
            }
        }
    }
    format!(
        "-- AUTO-GENERATED by Settings → Animations (ewe-settings). Do not edit by hand.\n\
         -- Sourced after user.lua, so these win over the fallback speed-multiplier block.\n{}\n",
        lines.join("\n")
    )
}

// ── windowrules.lua ─────────────────────────────────────────────────────────

fn regex_esc(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if ".*+?^${}()|[]\\".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// `generated/windowrules.lua` from `[[desktop.window_rules]]`. "Open on
/// workspace N" is a tag (`+ewe-ws-N`), never a raw Hyprland id.
pub fn windowrules_lua(rules: &Value) -> R<String> {
    let mut s = String::from("-- AUTO-GENERATED by Settings → Window Rules. Do not edit by hand.\n");
    let mut n = 0;
    let items: &[Value] = match rules {
        Value::List(l) => l,
        v if !v.truthy() => &[],
        other => return Err(Fail(format!("TypeError: window_rules is a {}", other.type_name()))),
    };
    for r in items {
        let r = r.as_table().ok_or_else(|| Fail("AttributeError: a window rule is not a table".into()))?;
        let klass = match r.get("class") {
            Some(v) if v.truthy() => py::strip(&v.py_str()).to_string(),
            _ => String::new(),
        };
        let ws = match r.get("workspace").filter(|v| v.truthy()) {
            None => 0,
            Some(v) => match v.py_float() {
                None => 0,
                Some(f) if f.is_nan() => 0,
                Some(f) if f.is_infinite() => {
                    return Err(Fail("OverflowError: cannot convert float infinity to integer".into()));
                }
                Some(f) => f.trunc() as i64,
            },
        };
        let mode = match r.get("mode") {
            Some(Value::Str(m)) if m == "float" || m == "tile" => m.clone(),
            _ => String::new(),
        };
        if klass.is_empty() || (ws <= 0 && mode.is_empty()) {
            continue;
        }
        n += 1;
        s.push_str("hl.window_rule({\n");
        s.push_str(&format!("    name  = \"user-rule-{n}\",\n"));
        s.push_str(&format!("    match = {{ class = \"(?i)^{}$\" }},\n", lua_esc_str(&regex_esc(&klass))));
        if ws > 0 {
            s.push_str(&format!("    tag   = \"+ewe-ws-{}\",\n", ws.min(10)));
        }
        if !mode.is_empty() {
            s.push_str(&format!("    {mode} = true,\n"));
        }
        s.push_str("})\n");
    }
    Ok(s)
}

// ── wallpapers.conf ─────────────────────────────────────────────────────────

/// `generated/wallpapers.conf` from `[desktop.wallpapers]`: one line per
/// setting, whatever a value holds.
pub fn wallpapers_conf(w: &Value) -> String {
    let w = table(Some(w));
    let mut s = String::from("# AUTO-GENERATED by Settings → Wallpaper. Do not edit by hand.\n");
    let mut line = |k: &str, v: String| {
        s.extend(format!("{k}={v}").chars().filter(|c| !is_control(*c)));
        s.push('\n');
    };
    line("mode", w.get("mode").map_or_else(|| "fill".into(), Value::py_str));
    line("mute", if w.get("mute").is_none_or(Value::truthy) { "1" } else { "0" }.into());
    if let Some(b) = w.get("backend").filter(|v| v.truthy()) {
        line("backend", b.py_str());
    }
    if let Some(d) = w.get("default").filter(|v| v.truthy()) {
        line("*", d.py_str());
    }
    let outputs = table(w.get("outputs"));
    let mut keys: Vec<&String> = outputs.keys().collect();
    keys.sort();
    for k in keys {
        line(k, outputs[k].py_str());
    }
    s
}

/// `wallpapers.conf` read back (import, and what this machine shows now).
pub fn parse_wallpapers_conf(text: &str) -> Map {
    let mut w = obj![("mode", "fill"), ("mute", true), ("outputs", Value::Table(Map::new()))];
    for line in py::splitlines(text) {
        let line = py::strip(line);
        if line.is_empty() || line.starts_with('#') || !line.contains('=') {
            continue;
        }
        let (k, v) = line.split_once('=').unwrap_or((line, ""));
        match k {
            "mode" => {
                w.insert("mode".into(), v.into());
            }
            "mute" => {
                w.insert("mute".into(), (v != "0" && v != "false").into());
            }
            "backend" => {
                w.insert("backend".into(), v.into());
            }
            "*" => {
                w.insert("default".into(), v.into());
            }
            _ => {
                if let Some(Value::Table(o)) = w.get_mut("outputs") {
                    o.insert(k.to_string(), v.into());
                }
            }
        }
    }
    w
}

// ── input.lua ───────────────────────────────────────────────────────────────

/// `generated/input.lua` from `[desktop.input]` (devices apart).
pub fn input_lua(inp: &Map, devices: &Value) -> String {
    let mut p = schema::input_defaults().clone();
    for (k, v) in inp {
        p.insert(k.clone(), v.clone());
    }
    let g = |k: &str| p.get(k).cloned().unwrap_or(Value::Null);
    let mut line = format!(
        "hl.config({{ input = {{ kb_layout = \"{}\", kb_variant = \"{}\", kb_options = \"{}\"",
        lua_esc(&g("kb_layout")),
        lua_esc(&g("kb_variant")),
        lua_esc(&g("kb_options"))
    );
    line += &format!(
        ", repeat_rate = {}, repeat_delay = {}",
        lua_num(&g("repeat_rate"), 25.0),
        lua_num(&g("repeat_delay"), 600.0)
    );
    line += &format!(", numlock_by_default = {}", lua_bool(&g("numlock_by_default")));
    line += &format!(", sensitivity = {}", lua_num(&g("sensitivity"), 0.0));
    let accel = g("accel_profile");
    if !matches!(&accel, Value::Str(s) if s.is_empty()) {
        line += &format!(", accel_profile = \"{}\"", lua_esc(&accel));
    }
    line += &format!(
        ", natural_scroll = {}, left_handed = {}",
        lua_bool(&g("natural_scroll")),
        lua_bool(&g("left_handed"))
    );
    line += &format!(", scroll_factor = {}", lua_num(&g("scroll_factor"), 1.0));
    line += &format!(
        ", touchpad = {{ natural_scroll = {}, tap_to_click = {}",
        lua_bool(&g("tp_natural_scroll")),
        lua_bool(&g("tp_tap"))
    );
    line += &format!(
        ", disable_while_typing = {}, clickfinger_behavior = {}",
        lua_bool(&g("tp_dwt")),
        lua_bool(&g("tp_clickfinger"))
    );
    line += &format!(
        ", scroll_factor = {}, middle_button_emulation = {}",
        lua_num(&g("tp_scroll_factor"), 1.0),
        lua_bool(&g("tp_mbe"))
    );
    line += &format!(
        ", drag_lock = {}, tap_and_drag = {} }} }} }})",
        lua_bool(&g("tp_drag_lock")),
        lua_bool(&g("tp_tap_drag"))
    );
    let mut out = format!("-- AUTO-GENERATED by Settings → Keyboard & Mouse. Do not edit by hand.\n{line}\n");
    let devices = table(Some(devices));
    let mut names: Vec<&String> = devices.keys().collect();
    names.sort();
    for name in names {
        let o = table(devices.get(name));
        let mut l = format!("hl.device({{ name = \"{}\"", lua_esc_str(name));
        if let Some(v) = o.get("sensitivity") {
            l += &format!(", sensitivity = {}", lua_num(v, 0.0));
        }
        if let Some(v) = o.get("natural_scroll") {
            l += &format!(", natural_scroll = {}", lua_bool(v));
        }
        if let Some(v) = o.get("left_handed") {
            l += &format!(", left_handed = {}", lua_bool(v));
        }
        if let Some(v) = o.get("accel_profile").filter(|v| v.truthy()) {
            l += &format!(", accel_profile = \"{}\"", lua_esc(v));
        }
        out += &format!("{l} }})\n");
    }
    out
}

/// `input.lua` read back (the file is machine-written, so the format is exact).
pub fn parse_input_lua(text: &str) -> R<Option<Map>> {
    static WHOLE: OnceLock<Regex> = OnceLock::new();
    let Some(m) = re(&WHOLE, r"hl\.config\(\{ input = \{ (.*) \} \}\)").captures(text) else { return Ok(None) };
    let body = m.get(1).map_or("", |g| g.as_str());
    let (top, tp) = body.split_once(", touchpad = {").unwrap_or((body, ""));
    let grab = |src: &str, key: &str, kind: char| -> R<Option<Value>> {
        let pat = match kind {
            's' => format!(r#"{key} = "((?:[^"\\]|\\.)*)""#),
            'b' => format!("{key} = (true|false)"),
            _ => format!("{key} = (-?[0-9.]+)"),
        };
        let Some(c) = Regex::new(&pat).expect("a valid pattern").captures(src) else { return Ok(None) };
        let v = c.get(1).map_or("", |g| g.as_str());
        Ok(Some(match kind {
            's' => Value::Str(lua_unesc(v)),
            'b' => Value::Bool(v == "true"),
            _ if v.contains('.') => Value::Float(
                crate::value::parse_float_str(v)
                    .ok_or_else(|| Fail(format!("ValueError: could not convert string to float: '{v}'")))?,
            ),
            _ => v
                .parse::<i64>()
                .map(Value::Int)
                .map_err(|_| Fail(format!("ValueError: invalid literal for int(): '{v}'")))?,
        }))
    };
    let mut inp = Map::new();
    for (key, kind) in [
        ("kb_layout", 's'),
        ("kb_variant", 's'),
        ("kb_options", 's'),
        ("repeat_rate", 'n'),
        ("repeat_delay", 'n'),
        ("numlock_by_default", 'b'),
        ("sensitivity", 'n'),
        ("accel_profile", 's'),
        ("natural_scroll", 'b'),
        ("left_handed", 'b'),
        ("scroll_factor", 'n'),
    ] {
        if let Some(v) = grab(top, key, kind)? {
            inp.insert(key.into(), v);
        }
    }
    for (lua, ours, kind) in [
        ("natural_scroll", "tp_natural_scroll", 'b'),
        ("tap_to_click", "tp_tap", 'b'),
        ("disable_while_typing", "tp_dwt", 'b'),
        ("clickfinger_behavior", "tp_clickfinger", 'b'),
        ("scroll_factor", "tp_scroll_factor", 'n'),
        ("middle_button_emulation", "tp_mbe", 'b'),
        ("drag_lock", "tp_drag_lock", 'b'),
        ("tap_and_drag", "tp_tap_drag", 'b'),
    ] {
        if let Some(v) = grab(tp, lua, kind)? {
            inp.insert(ours.into(), v);
        }
    }
    Ok(Some(inp))
}

// ── user.lua ────────────────────────────────────────────────────────────────

/// hyprland.lua's shipped "snappy" block, scaled by the speed (three-way lockstep).
const ANIM_BASE: &[(&str, f64, &str, Option<&str>)] = &[
    ("global", 3.0, "snap", None),
    ("border", 3.0, "easeOutQuint", None),
    ("windows", 2.8, "snap", Some("popin 92%")),
    ("windowsOut", 1.8, "quick", Some("popin 92%")),
    ("fade", 1.8, "quick", None),
    ("layers", 2.0, "quick", Some("fade")),
    ("workspaces", 2.8, "snap", Some("slide")),
];

fn anim_lua_lines(m: f64) -> Vec<String> {
    if m <= 0.0 {
        return vec!["hl.config({ animations = { enabled = false } })".into()];
    }
    let mut l = vec!["hl.config({ animations = { enabled = true } })".to_string()];
    for (leaf, s, bz, style) in ANIM_BASE {
        let mut x = format!("hl.animation({{ leaf = \"{leaf}\", enabled = true, speed = {:.2}", s / m);
        x += &format!(", bezier = \"{bz}\"");
        if let Some(st) = style {
            x += &format!(", style = \"{st}\"");
        }
        l.push(x + " })");
    }
    l
}

/// Six hex digits (this is Lua too), ewe's gold when the accent is not a colour.
fn hex6(c: &Value) -> String {
    let s = c.py_str().replace('#', "");
    let s = if s.chars().count() == 8 { s.chars().skip(2).collect() } else { s };
    if s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit()) { s } else { "eeb407".into() }
}

/// The bar's blur stops being worth it below this opacity.
const BAR_BLUR_MIN: i64 = 10;
/// Every window's opacity with App blur.
const APP_OPACITY: &str = "0.85";
const BLUR_ON_LUA: &str = "if os.getenv(\"EWE_NO_BLUR\") ~= \"1\" then\n    hl.config({ decoration = { blur = { enabled = true, size = 6, passes = 3, xray = false, ignore_opacity = true, new_optimizations = true, noise = 0.012 } } })\nend\n";
const BAR_BLUR_RULE_LUA: &str = "if os.getenv(\"EWE_NO_BLUR\") ~= \"1\" then\n    hl.layer_rule({ name = \"ewe-bar-blur\", match = { namespace = \"^quickshell:(bar|dock)$\" }, blur = true, ignore_alpha = 0.05 })\nend\n";
const APP_NO_BLUR_LUA: &str =
    "hl.window_rule({ name = \"ewe-no-app-blur\", match = { class = \".*\" }, no_blur = true })\n";

/// The one truthiness rule (ewe-theme's `_truthy`): 1.0, "yes", true … are on.
pub fn on(v: Option<&Value>, default: bool) -> bool {
    match v {
        Some(Value::Bool(b)) => *b,
        None => default,
        Some(v) => {
            let s = py::strip(&v.py_str()).to_lowercase();
            !matches!(s.as_str(), "0" | "0.0" | "false" | "no" | "off" | "")
        }
    }
}

/// `generated/user.lua`: gaps, border (accent-tinted), rounding, the layout,
/// window opacity and blur, the speed fallback, tiling off, shared workspaces.
pub fn user_lua(doc: &Map, accent: &Value) -> R<String> {
    let mut lay: Map = schema::LAYOUT_DEFAULTS.iter().map(|(k, v)| (k.to_string(), Value::Int(*v))).collect();
    lay.extend(table(gv(doc, "desktop.layout")).clone());
    let px = |k: &str| {
        let default = schema::LAYOUT_DEFAULTS.iter().find(|(d, _)| *d == k).map_or(0, |(_, v)| *v);
        lua_num(&lay[k], default as f64)
    };
    let mut s = String::from("-- AUTO-GENERATED by the Quickshell Settings app. Do not edit by hand.\n");
    let mut general = format!(
        "hl.config({{ general = {{ gaps_in = {}, gaps_out = {}, border_size = {}",
        px("gaps_in"),
        px("gaps_out"),
        px("border_size")
    );
    if gv_or(doc, "desktop.theme.tint_borders", Value::Bool(true)).truthy() {
        general += &format!(", col = {{ active_border = \"rgba({}ff)\" }}", hex6(accent));
    }
    s += &format!("{general} }} }})\n");
    s += &format!("hl.config({{ decoration = {{ rounding = {} }} }})\n", px("rounding"));
    let mode = lay.get("mode").map_or_else(|| "dwindle".into(), Value::py_str);
    if matches!(mode.as_str(), "master" | "scrolling" | "monocle") {
        s += &format!("hl.config({{ general = {{ layout = \"{mode}\" }} }})\n");
    }
    if mode == "scrolling" {
        s += &format!(
            "hl.config({{ scrolling = {{ column_width = {}, follow_focus = true, fullscreen_on_one_column = true }} }})\n",
            lua_num(lay.get("column_width").unwrap_or(&Value::Null), 0.5)
        );
    }
    let mut app_blur = on(Some(&gv_or(doc, "desktop.theme.app_blur", Value::Bool(false))), false);
    let a11y = table(gv(doc, "desktop.accessibility"));
    let reduce_t = on(Some(a11y.get("reduce_transparency").unwrap_or(&Value::Bool(false))), false);
    let inc_c = on(Some(a11y.get("increase_contrast").unwrap_or(&Value::Bool(false))), false);
    if reduce_t {
        app_blur = false;
    }
    let win_t = on(Some(&gv_or(doc, "desktop.theme.window_transparency", Value::Bool(false))), false) && !reduce_t;
    let solid = format!(
        "hl.config({{ decoration = {{ active_opacity = 1.0, inactive_opacity = {} }} }})\n",
        if win_t { "0.97" } else { "1.0" }
    );
    if app_blur {
        s += &format!(
            "if os.getenv(\"EWE_NO_BLUR\") ~= \"1\" then\n    hl.config({{ decoration = {{ active_opacity = {APP_OPACITY}, inactive_opacity = {APP_OPACITY}, fullscreen_opacity = 1.0 }} }})\nelse\n    {solid}end\n"
        );
    } else {
        s += &solid;
    }
    let mut op = match gv_or(doc, "desktop.theme.bar_opacity", Value::Int(100)).py_int()? {
        Some(crate::value::PyInt::Small(i)) => i.clamp(0, 100),
        Some(crate::value::PyInt::Big) => 100,
        None => 100,
    };
    if let Some(Value::BigInt(d)) = gv(doc, "desktop.theme.bar_opacity") {
        op = if d.starts_with('-') { 0 } else { 100 };
    }
    let surface_glass = matches!(gv(doc, "desktop.theme.surface"), Some(Value::Str(s)) if s == "glass");
    if gv(doc, "desktop.theme.bar_opacity").is_none() && surface_glass {
        op = 80;
    }
    let bar_blur = (BAR_BLUR_MIN..100).contains(&op) && !(reduce_t || inc_c);
    if bar_blur || app_blur {
        s += BLUR_ON_LUA;
    }
    if bar_blur {
        s += BAR_BLUR_RULE_LUA;
        if !app_blur {
            s += APP_NO_BLUR_LUA;
        }
    }
    let speed = num(gv(doc, "desktop.animations.speed"), 1.0);
    if (speed - 1.0).abs() >= 0.001 {
        s += &(anim_lua_lines(speed).join("\n") + "\n");
    }
    if !table(gv(doc, "desktop.tiling")).get("enabled").is_none_or(Value::truthy) {
        s += "hl.window_rule({ name = \"float-all\", match = { class = \".*\" }, float = true })\n";
    }
    if matches!(gv(doc, "desktop.workspaces.mode"), Some(Value::Str(m)) if m == "shared") {
        s += "_G.ewe_workspaces_mode = \"shared\"\n";
    }
    Ok(s)
}

/// `user.lua` read back: only the layout numbers live there.
pub fn parse_user_lua(text: &str) -> R<Option<Map>> {
    static GAPS: OnceLock<Regex> = OnceLock::new();
    static ROUND: OnceLock<Regex> = OnceLock::new();
    static LAYOUT: OnceLock<Regex> = OnceLock::new();
    static COL: OnceLock<Regex> = OnceLock::new();
    let Some(m) = re(&GAPS, r"gaps_in = ([0-9]+), gaps_out = ([0-9]+), border_size = ([0-9]+)").captures(text) else {
        return Ok(None);
    };
    let int = |s: &str| s.parse::<i64>().map(Value::Int).unwrap_or_else(|_| Value::BigInt(s.to_string()));
    let mut out = obj![("gaps_in", int(&m[1])), ("gaps_out", int(&m[2])), ("border_size", int(&m[3]))];
    if let Some(l) = re(&LAYOUT, r#"general = \{ layout = "(\w+)" \}"#).captures(text) {
        out.insert("mode".into(), l[1].into());
    }
    if let Some(c) = re(&COL, r"column_width = ([0-9.]+)").captures(text) {
        let f = crate::value::parse_float_str(&c[1])
            .ok_or_else(|| Fail(format!("ValueError: could not convert string to float: '{}'", &c[1])))?;
        out.insert("column_width".into(), Value::Float(f));
    }
    if let Some(r) = re(&ROUND, r"rounding = ([0-9]+)").captures(text) {
        out.insert("rounding".into(), int(&r[1]));
    }
    Ok(Some(out))
}

// ── keybinds.lua ────────────────────────────────────────────────────────────

/// `generated/keybinds.lua` from `[[desktop.keybinds]]` (exec binds only).
pub fn keybinds_lua(binds: &[Value]) -> R<String> {
    let mut s = String::from(
        "-- AUTO-GENERATED by ewe-conf from [[desktop.keybinds]]. Do not edit by hand.\n\
         -- Add binds with: ewe-conf set desktop.keybinds '[{\"combo\": \"SUPER + T\", \"exec\": \"kitty\"}]'\n",
    );
    for b in binds {
        let b = b.as_table().ok_or_else(|| Fail("AttributeError: a keybind is not a table".into()))?;
        let get = |k: &str| b.get(k).map_or_else(String::new, |v| py::strip(&v.py_str()).to_string());
        let (combo, exe) = (get("combo"), get("exec"));
        if combo.is_empty() || exe.is_empty() {
            continue;
        }
        s += &format!(
            "hl.bind(\"{}\", (ewe_launch or hl.dsp.exec_cmd)(\"{}\"))\n",
            lua_esc_str(&combo),
            lua_esc_str(&exe)
        );
    }
    Ok(s)
}

/// `keybinds.lua` read back: the 0.43 form and the plain `exec_cmd` one.
pub fn parse_keybinds_lua(text: &str) -> Vec<Value> {
    static BIND: OnceLock<Regex> = OnceLock::new();
    re(
        &BIND,
        r#"hl\.bind\("((?:[^"\\]|\\.)*)", (?:hl\.dsp\.exec_cmd|\(ewe_launch or hl\.dsp\.exec_cmd\))\("((?:[^"\\]|\\.)*)"\)\)"#,
    )
    .captures_iter(text)
    .map(|c| Value::Table(obj![("combo", lua_unesc(&c[1])), ("exec", lua_unesc(&c[2]))]))
    .collect()
}

// ── ~/.ssh/config ───────────────────────────────────────────────────────────

/// The managed block's first line.
pub const SSH_MARK_A: &str = "# >>> ewe managed hosts (ewe-conf writes this block; edits inside are overwritten) >>>";
/// The managed block's last line.
pub const SSH_MARK_B: &str = "# <<< ewe managed hosts <<<";

/// Options that never travel: the ones that run something or pull in more
/// config, and the ones that would make another computer's host look like
/// yours without a question, or lend it your keys (2026-12-31).
const SSH_NEVER_SYNC: &[&str] = &[
    "host",
    "match",
    "include",
    "proxycommand",
    "localcommand",
    "permitlocalcommand",
    "remotecommand",
    "knownhostscommand",
    "pkcs11provider",
    "securitykeyprovider",
    "stricthostkeychecking",
    "userknownhostsfile",
    "globalknownhostsfile",
    "verifyhostkeydns",
    "checkhostip",
    "nohostauthenticationforlocalhost",
    "updatehostkeys",
    "forwardagent",
    "forwardx11",
    "forwardx11trusted",
];

/// The whole name, a last line break included: "SendEnv\n" as an option
/// opened a line of its own in `~/.ssh/config` (2026-12-31).
fn ssh_host_ok(name: &str) -> bool {
    (1..=253).contains(&name.len()) && name.chars().all(|c| c.is_ascii_alphanumeric() || "._@:[]-".contains(c))
}

fn ssh_key_ok(k: &str) -> bool {
    k.len() <= 64 && k.starts_with(|c: char| c.is_ascii_alphabetic()) && k.chars().all(|c| c.is_ascii_alphanumeric())
}

/// One line of plain text: a string or number, no control character, at
/// most 1024 characters.
pub fn ssh_text_ok(v: &Value) -> bool {
    if !matches!(v, Value::Str(_) | Value::Int(_) | Value::Float(_) | Value::BigInt(_)) {
        return false;
    }
    let s = v.py_str();
    !s.chars().any(is_control) && s.chars().count() <= 1024
}

/// Every single-name, non-wildcard Host block → {host, options: [[k, v]…]}.
pub fn parse_ssh_hosts(text: &str) -> Vec<Map> {
    let mut hosts: Vec<Map> = Vec::new();
    let mut cur: Option<usize> = None;
    for raw in py::splitlines(text) {
        let line = py::strip(raw);
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let parts = py::split_ws_once(line);
        let key = parts[0].to_lowercase();
        let val = parts.get(1).map_or("", |v| py::strip(v));
        if key == "host" {
            let names = py::split_ws(val);
            cur = None;
            if names.len() == 1 && !names[0].contains(['*', '?', '!']) {
                hosts.push(obj![("host", names[0]), ("options", Value::List(vec![]))]);
                cur = Some(hosts.len() - 1);
            }
        } else if key == "match" {
            cur = None;
        } else if let Some(i) = cur
            && let Some(Value::List(opts)) = hosts[i].get_mut("options")
        {
            opts.push(Value::List(vec![parts[0].into(), val.into()]));
        }
    }
    hosts
}

/// The host definition as it may be written or adopted, or `None`.
pub fn ssh_host_clean(h: &Value) -> Option<Map> {
    let h = h.as_table()?;
    let name = h.get("host")?.as_str()?;
    if !ssh_host_ok(name) || name.starts_with('-') {
        return None;
    }
    let mut opts = Vec::new();
    if let Some(Value::List(l)) = h.get("options").filter(|v| v.truthy()) {
        for kv in l {
            let Value::List(kv) = kv else { continue };
            if kv.len() != 2 {
                continue;
            }
            let (Value::Str(k), v) = (&kv[0], &kv[1]) else { continue };
            if !ssh_key_ok(k) || SSH_NEVER_SYNC.contains(&k.to_lowercase().as_str()) || !ssh_text_ok(v) {
                continue;
            }
            opts.push(Value::List(vec![k.as_str().into(), py::strip(&v.py_str()).into()]));
        }
    }
    let mut out = h.clone();
    out.insert("host".into(), name.into());
    out.insert("options".into(), Value::List(opts));
    Some(out)
}

/// The managed block for these hosts, without the ones in `skip`.
pub fn ssh_block(hosts: &[Value], skip: &std::collections::HashSet<String>) -> String {
    let mut lines = vec![SSH_MARK_A.to_string()];
    for raw in hosts {
        let Some(h) = ssh_host_clean(raw) else { continue };
        let name = h["host"].py_str();
        if skip.contains(&name) {
            continue;
        }
        lines.push(format!("Host {name}"));
        for kv in h["options"].as_list().into_iter().flatten() {
            if let Some([k, v]) = kv.as_list().map(Vec::as_slice) {
                lines.push(format!("    {} {}", k.py_str(), v.py_str()));
            }
        }
    }
    lines.push(SSH_MARK_B.into());
    lines.join("\n") + "\n"
}

/// What `import` writes when the user.lua stub has no numbers: the four
/// layout defaults, in order.
pub fn layout_defaults() -> Map {
    schema::LAYOUT_DEFAULTS.iter().map(|(k, v)| (k.to_string(), Value::Int(*v))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json;

    #[test]
    fn keybinds_round_trip_both_forms() {
        let out = keybinds_lua(&[Value::Table(obj![("combo", "SUPER + T"), ("exec", "kitty")])]).unwrap();
        assert!(out.contains("hl.bind(\"SUPER + T\", (ewe_launch or hl.dsp.exec_cmd)(\"kitty\"))\n"));
        let old = "hl.bind(\"SUPER + Y\", hl.dsp.exec_cmd(\"nemo\"))\n";
        let parsed = parse_keybinds_lua(&(out + old));
        assert_eq!(
            Value::List(parsed).py_repr(),
            "[{'combo': 'SUPER + T', 'exec': 'kitty'}, {'combo': 'SUPER + Y', 'exec': 'nemo'}]"
        );
    }

    const EVIL: &str = "1 } }) os.execute(\"touch /tmp/PWNED\") hl.config({ general = { a = 1";

    /// The Lua outside every string literal: what of it runs.
    fn code(lua: &str) -> String {
        let strings = Regex::new(r#""(\\.|[^"\\])*""#).unwrap();
        let lines = lua.lines().filter(|l| !l.starts_with("--")).map(|l| strings.replace_all(l, "S").into_owned());
        lines.collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn a_number_in_lua_is_a_number() {
        for (v, want) in [
            (Value::str("6"), "6"),
            (Value::str(" -0.5 "), "-0.5"),
            (Value::Int(7), "7"),
            (Value::Float(1.0), "1"),
            (Value::Float(0.65), "0.65"),
            (Value::str(EVIL), "3"),
            (Value::str("6\n"), "6"),
            (Value::str("0x10"), "3"),
            (Value::str("1e9"), "3"),
            (Value::str("1234567890"), "3"),
            (Value::Bool(true), "3"),
            (Value::Null, "3"),
            (Value::Float(f64::INFINITY), "3"),
            (Value::Float(f64::NAN), "3"),
            (Value::List(vec![Value::Int(1)]), "3"),
        ] {
            assert_eq!(lua_num(&v, 3.0), want, "{v:?}");
        }
        assert_eq!(lua_num(&Value::Null, 0.5), "0.5");
    }

    #[test]
    fn a_string_in_lua_stays_a_string() {
        assert_eq!(lua_esc_str("a\\b\"c\nd\r\u{1b}\u{7f}é"), "a\\\\b\\\"c\\ndé");
        for s in ["a\\b\"c\nd", "\\n", "\\", "\"", "x\\\n", ""] {
            assert_eq!(lua_unesc(&lua_esc_str(s)), s, "{s:?}");
        }
        let binds = keybinds_lua(&[Value::Table(obj![("combo", "A\n]]"), ("exec", "x\nos.execute(\"PWNED\")\n")])]);
        let binds = binds.unwrap();
        assert!(!code(&binds).contains("os.execute"), "{binds}");
        assert_eq!(
            Value::List(parse_keybinds_lua(&binds)).py_repr(),
            "[{'combo': 'A\\n]]', 'exec': 'x\\nos.execute(\"PWNED\")'}]"
        );
    }

    #[test]
    fn no_value_of_the_document_is_code() {
        let evil = || Value::str(EVIL);
        let leaf =
            |ms: Value, curve: Value, style: Value| obj![("on", true), ("ms", ms), ("curve", curve), ("style", style)];
        let detail = obj![
            ("global", Value::Table(obj![("ms", evil()), ("curve", evil())])),
            (
                "anims",
                Value::Table(obj![
                    ("windows", leaf(evil(), evil(), evil())),
                    ("layers", leaf(200.into(), "spring".into(), "slidefade 20%".into())),
                    ("fade", leaf(200.into(), "default".into(), "popin".into())),
                    ("border", evil()),
                    ("workspaces", leaf(200.into(), Value::List(vec![]), "slide\" })".into())),
                ])
            ),
        ];
        let lua = animations_lua(&detail, &evil());
        assert!(!code(&lua).contains("os."), "{lua}");
        for line in [
            "hl.animation({ leaf = \"global\", enabled = true, speed = 3.00, bezier = \"snap\" })",
            "hl.animation({ leaf = \"windows\", enabled = true, speed = 3.00, bezier = \"snap\" })",
            "hl.animation({ leaf = \"layers\", enabled = true, speed = 2.00, spring = \"spring\", style = \"slidefade 20%\" })",
            "hl.animation({ leaf = \"fade\", enabled = true, speed = 2.00, bezier = \"default\", style = \"popin 88%\" })",
            "hl.animation({ leaf = \"workspaces\", enabled = true, speed = 2.00, bezier = \"snap\" })",
        ] {
            assert!(lua.lines().any(|l| l == line), "{line}\n{lua}");
        }
        assert!(!lua.contains("leaf = \"border\""), "{lua}");
        // tables that are not tables, numbers that are not numbers
        let doc = obj![(
            "desktop",
            Value::Table(obj![
                ("layout", Value::Table(obj![("gaps_in", evil()), ("mode", "scrolling"), ("column_width", evil())])),
                ("animations", Value::Table(obj![("speed", evil())])),
                ("accessibility", evil()),
                ("tiling", evil()),
            ])
        )];
        let lua = user_lua(&doc, &evil()).unwrap();
        assert!(!code(&lua).contains("os.execute"), "{lua}");
        assert!(
            lua.contains("gaps_in = 6, gaps_out = 14, border_size = 1, col = { active_border = \"rgba(eeb407ff)\" }"),
            "{lua}"
        );
        assert!(lua.contains("column_width = 0.5,"), "{lua}");
        let inp = obj![("kb_layout", "x\n]] os.execute(1)\n"), ("repeat_rate", evil()), ("sensitivity", evil())];
        let devices = Value::Table(obj![("m\"x", Value::Table(obj![("sensitivity", evil())])), ("n", evil())]);
        let lua = input_lua(&inp, &devices);
        assert!(!code(&lua).contains("os."), "{lua}");
        assert!(lua.contains("repeat_rate = 25, repeat_delay = 600"), "{lua}");
        assert!(
            lua.contains("hl.device({ name = \"m\\\"x\", sensitivity = 0 })\nhl.device({ name = \"n\" })\n"),
            "{lua}"
        );
    }

    #[test]
    fn a_colour_is_six_hex_digits() {
        for (c, want) in [
            ("#7E9cd8", "7E9cd8"),
            ("ff7e9cd8", "7e9cd8"),
            ("red", "eeb407"),
            ("abcdef\n", "eeb407"),
            ("1234é", "eeb407"),
        ] {
            assert_eq!(hex6(&c.into()), want, "{c:?}");
        }
    }

    #[test]
    fn a_wallpaper_setting_is_one_line() {
        let w = obj![
            ("mode", "fill\nbackend=evil"),
            ("default", "/a.png\r\n*=/b"),
            ("outputs", Value::Table(obj![("DP-1\nmute", "/c.png")])),
        ];
        assert_eq!(
            wallpapers_conf(&Value::Table(w)),
            "# AUTO-GENERATED by Settings → Wallpaper. Do not edit by hand.\n\
             mode=fillbackend=evil\nmute=1\n*=/a.png*=/b\nDP-1mute=/c.png\n"
        );
        let plain = "# AUTO-GENERATED by Settings → Wallpaper. Do not edit by hand.\nmode=fill\nmute=1\n";
        assert_eq!(wallpapers_conf(&"x".into()), plain);
        assert_eq!(wallpapers_conf(&Value::Table(obj![("outputs", "x")])), plain);
    }

    #[test]
    fn window_rules_tag_never_a_raw_id() {
        let r = windowrules_lua(&Value::List(vec![Value::Table(obj![("class", "kitty"), ("workspace", 3)])])).unwrap();
        assert!(r.contains("    tag   = \"+ewe-ws-3\",\n"));
        assert!(r.contains("class = \"(?i)^kitty$\""));
        assert!(!r.contains("workspace = "));
        let r = windowrules_lua(&Value::List(vec![Value::Table(obj![
            ("class", "a.b"),
            ("workspace", "12.7"),
            ("mode", "float")
        ])]))
        .unwrap();
        assert!(r.contains("(?i)^a\\\\.b$") && r.contains("+ewe-ws-10") && r.contains("    float = true,\n"));
    }

    #[test]
    fn overshoot_is_retired() {
        let bouncy =
            json::loads(r#"{"enabled": false, "global": {"ms": 300, "curve": "overshoot"}, "anims": {}}"#).unwrap();
        let d = no_overshoot(Some(&bouncy)).unwrap();
        assert_eq!(d.as_table().unwrap()["enabled"], Value::Bool(false));
        assert_eq!(
            d.as_table().unwrap()["anims"].as_table().unwrap()["layers"].as_table().unwrap()["curve"],
            Value::str("quick")
        );
    }

    #[test]
    fn ssh_hosts_are_data() {
        let hosts = parse_ssh_hosts(
            "# c\nHost *\n  X 1\nHost work\n    HostName 10.0.0.5\n    Port 2222\nMatch all\n  User x\nHost a b\n",
        );
        assert_eq!(hosts.len(), 1);
        assert_eq!(
            Value::Table(hosts[0].clone()).py_repr(),
            "{'host': 'work', 'options': [['HostName', '10.0.0.5'], ['Port', '2222']]}"
        );
        let bad = json::loads(
            r#"{"host": "ok", "options": [["ProxyCommand", "x"], ["Port", 22], ["User", "a\nb"], ["HostName", "h"]]}"#,
        )
        .unwrap();
        let c = ssh_host_clean(&bad).unwrap();
        assert_eq!(Value::Table(c).py_repr(), "{'host': 'ok', 'options': [['Port', '22'], ['HostName', 'h']]}");
        assert!(ssh_host_clean(&json::loads(r#"{"host": "-oProxyCommand=x"}"#).unwrap()).is_none());
    }

    #[test]
    fn no_ssh_option_opens_a_line_or_weakens_the_host_check() {
        assert!(!ssh_key_ok("SendEnv\n") && ssh_key_ok("SendEnv") && !ssh_key_ok("1x") && !ssh_key_ok(""));
        assert!(!ssh_host_ok("host\n") && ssh_host_ok("host.example.org") && !ssh_host_ok(""));
        let h = json::loads(
            r#"{"host": "h", "options": [["StrictHostKeyChecking", "no"], ["userknownhostsfile", "/dev/null"],
                ["ForwardAgent", "yes"], ["SendEnv\n", "ProxyCommand evil"], ["Port", "22"]]}"#,
        )
        .unwrap();
        let block = ssh_block(&[h], &Default::default());
        assert_eq!(block, format!("{SSH_MARK_A}\nHost h\n    Port 22\n{SSH_MARK_B}\n"));
    }
}
