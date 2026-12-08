//! The two artefacts the desktop reads, and the specimen page:
//!
//! - `theme-tokens.json` (the shell, ewe Web's chrome, libewe's fallback);
//! - `tokens.css` (the apps): every token as a custom property, the type
//!   styles as classes;
//! - `preview`: a specimen page generated from the tokens.

use indexmap::IndexMap;

use crate::dict;
use crate::engine::{DS_VERSION, Gradient, SPACING, Shadow, Tokens, accent_presets};
use crate::py::{self, Dict, Value};

/// `_fmt`: three decimals, trailing zeros dropped.
pub fn fmt3(x: f64) -> String {
    let s = py::fmt_f(x, 3);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() { "0".into() } else { s.into() }
}

fn rgba(hex6: &str, alpha: f64) -> String {
    let (r, g, b) = crate::color::rgb(hex6);
    format!("rgba({r}, {g}, {b}, {})", fmt3(alpha))
}

/// A colour as CSS reads it: translucent roles as `rgba()`.
pub fn color_css(t: &Tokens, role: &str) -> String {
    let v = &t.color[role];
    match t.alpha.get(role) {
        Some(a) => rgba(v, *a),
        None => v.clone(),
    }
}

/// The same colour as QML reads it: `#AARRGGBB`.
pub fn color_qml(t: &Tokens, role: &str) -> String {
    let v = &t.color[role];
    match t.alpha.get(role) {
        Some(a) => format!("#{:02x}{}", py::round_i(a * 255.0), v.trim_start_matches('#')),
        None => v.clone(),
    }
}

fn px(v: i64) -> String {
    if v == 0 { "0".into() } else { format!("{v}px") }
}

fn shadow_css(sh: &Option<Shadow>) -> String {
    match sh {
        None => "none".into(),
        Some(s) => format!("{} {} {} {}", px(s.x), px(s.y), px(s.blur), rgba(&s.color, s.alpha)),
    }
}

/// A gradient as CSS.
pub fn gradient_css(g: &Gradient) -> String {
    let stops: Vec<String> = g
        .stops
        .iter()
        .map(|(c, a, pos)| {
            let col = if a.f() < 1.0 { rgba(c, a.f()) } else { c.clone() };
            format!("{col} {pos}%")
        })
        .collect();
    let stops = stops.join(", ");
    if g.kind == "radial" {
        format!("radial-gradient(circle at {}, {stops})", g.at.unwrap_or(""))
    } else {
        format!("linear-gradient({}deg, {stops})", g.angle.unwrap_or(0))
    }
}

fn shadow_qml(sh: &Option<Shadow>) -> Value {
    match sh {
        None => Value::None,
        Some(s) => Value::Dict(dict! {
            "x" => s.x, "y" => s.y, "blur" => s.blur,
            "color" => format!("#{:02x}{}", py::round_i(s.alpha * 255.0), s.color.trim_start_matches('#')),
        }),
    }
}

/// The token file document (before it is written as JSON).
pub fn json_doc(t: &Tokens) -> Value {
    let color: Dict = t.color.keys().map(|k| (k.clone(), Value::from(color_qml(t, k)))).collect();
    let shadow: Dict = t.shadow.iter().map(|(k, v)| (k.clone(), shadow_qml(v))).collect();
    let mut gradient = Dict::new();
    for (k, g) in &t.gradient {
        let mut d = gradient_dict(g);
        d.insert("css".into(), Value::from(gradient_css(g)));
        gradient.insert(k.clone(), Value::Dict(d));
    }
    Value::Dict(dict! {
        "version" => DS_VERSION,
        "input" => t.input.clone(),
        "color" => color,
        "shape" => t.shape_value(),
        "size" => t.size_value(),
        "type" => t.type_value(),
        "motion" => t.motion.clone(),
        "opacity" => t.opacity_value(),
        "shadow" => shadow,
        "gradient" => gradient,
        "surface" => t.surface.clone(),
        "bar" => t.bar.clone(),
        "dock" => t.dock.clone(),
        "presets" => t.presets.clone(),
        "accessibility" => t.accessibility.clone(),
        "adjusted" => t.adjusted_value(),
        "brand" => t.brand.clone(),
        "grey" => t.grey.clone(),
        "scheme" => t.scheme.clone(),
        "accent_presets" => accent_presets(),
    })
}

fn gradient_dict(g: &Gradient) -> Dict {
    let mut d = dict! {"kind" => g.kind};
    if let Some(a) = g.angle {
        d.insert("angle".into(), Value::Int(a));
    }
    if let Some(at) = g.at {
        d.insert("at".into(), Value::from(at));
    }
    let stops: Vec<Value> = g
        .stops
        .iter()
        .map(|(c, a, p)| Value::List(vec![Value::from(c.as_str()), Value::from(*a), Value::Int(*p)]))
        .collect();
    d.insert("stops".into(), Value::List(stops));
    d
}

/// `theme-tokens.json`, byte for byte.
pub fn gen_json(t: &Tokens) -> String {
    py::dumps_indent(&json_doc(t), 2) + "\n"
}

/// Every token as a CSS custom property (names = token names), plus
/// `--accent-default`, which the apps' runtime accent falls back to.
pub fn css_vars(t: &Tokens) -> IndexMap<String, String> {
    let mut v = IndexMap::new();
    for k in t.color.keys() {
        v.insert(format!("--{k}"), color_css(t, k));
    }
    let (sans, mono) = t.css_fonts();
    v.insert("--font-sans".into(), sans);
    v.insert("--font-mono".into(), mono);
    for (k, val) in &t.size {
        if k.starts_with("font-size-") {
            v.insert(format!("--{k}"), format!("{val}px"));
        }
    }
    for (k, val) in &t.size {
        if k.starts_with("line-height-") {
            v.insert(format!("--{k}"), format!("{val}px"));
        }
    }
    for (k, val) in t.weights() {
        v.insert(format!("--{k}"), val.to_string());
    }
    for (k, val) in t.tracking() {
        let s = if val.f() == 0.0 { "0".to_string() } else { format!("{}em", py::fmt_g(val.f())) };
        v.insert(format!("--{k}"), s);
    }
    for (k, val) in &t.size {
        if let Some(rest) = k.strip_prefix("space-")
            && SPACING.iter().any(|(n, _)| *n == rest)
        {
            v.insert(format!("--{k}"), format!("{val}px"));
        }
    }
    for k in ["slight", "secondary", "primary", "rounded", "fully-rounded"] {
        v.insert(format!("--{k}"), format!("{}px", t.shape[k]));
    }
    for (k, sh) in &t.shadow {
        v.insert(format!("--{k}"), shadow_css(sh));
    }
    for (k, g) in &t.gradient {
        v.insert(format!("--{k}"), gradient_css(g));
    }
    for k in ["border-width-1", "border-width-2", "focus-width", "field-border-width"] {
        v.insert(format!("--{k}"), format!("{}px", t.shape[k]));
    }
    for k in [
        "control-sm",
        "control-md",
        "control-lg",
        "control-xl",
        "control-2xl",
        "bar-height",
        "bar-height-lg",
        "icon-xs",
        "icon-sm",
        "icon-md",
        "icon-lg",
        "icon-xl",
        "icon-2xl",
        "icon-3xl",
        "icon-4xl",
        "panel-sm",
        "panel-md",
        "panel-lg",
        "window-gap",
        "blur-glass",
    ] {
        v.insert(format!("--{k}"), format!("{}px", t.size[k]));
    }
    for (k, val) in &t.opacity {
        v.insert(format!("--{k}"), fmt3(val.f()));
    }
    v.insert("--accent-default".into(), t.color["accent"].clone());
    v
}

/// `css_vars` as a dict value (what `show` prints).
pub fn css_vars_value(t: &Tokens) -> Value {
    Value::Dict(css_vars(t).into_iter().map(|(k, v)| (k, Value::Str(v))).collect())
}

/// The type styles as classes: `.body`, `.label`, `.h1` …
pub fn type_css(t: &Tokens) -> String {
    let mut s = Vec::new();
    for (name, st) in &t.styles {
        let fam = if st.family == "mono" { "var(--font-mono)" } else { "var(--font-sans)" };
        let mut rule = vec![
            format!("font-family: {fam}"),
            format!("font-size: {}px", st.size),
            format!("line-height: {}px", st.line_height),
            format!("font-weight: {}", st.weight),
        ];
        if st.tracking.f() != 0.0 {
            rule.push(format!("letter-spacing: {}em", py::fmt_g(st.tracking.f())));
        }
        if st.italic {
            rule.push("font-style: italic".into());
        }
        if *name == "mono-numeric" {
            rule.push("font-variant-numeric: tabular-nums".into());
        }
        s.push(format!(".{name} {{ {}; }}", rule.join("; ")));
    }
    s.join("\n")
}

/// `tokens.css`, byte for byte.
pub fn gen_css(t: &Tokens, selector: &str) -> String {
    let sc = &t.scheme;
    let g = |k: &str| sc.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let mut s: Vec<String> = vec![
        "/* AUTO-GENERATED by `ewe-theme build`. Do not edit by hand.".into(),
        " *".into(),
        format!(" * Ewe design system, version {DS_VERSION} (design/system/). Every value below is"),
        " * DERIVED from the active scheme and accent in ewe.conf [desktop.theme]:".into(),
        " *".into(),
        " *     ewe-theme scheme apply ewe-light".into(),
        " *     ewe-conf set desktop.theme.accent '#7e9cd8'".into(),
        " *".into(),
        format!(" * This file: scheme {} ({}, {}), accent {}.", g("slug"), g("name"), g("variant"), g("accent")),
        " *".into(),
        " * Custom property names are the token names (--surface-raised,".into(),
        " * --control-md); the type styles are classes (.body, .label). A".into(),
        " * component asks for a role and this layer decides the value; no".into(),
        " * component carries a palette literal.".into(),
        " *".into(),
        " * --accent is the person's pick, injected inline at runtime, which".into(),
        " * beats any rule here.".into(),
        " */".into(),
        String::new(),
        format!("{selector} {{"),
    ];
    for (k, val) in css_vars(t) {
        s.push(format!("  {k}: {val};"));
    }
    s.push("  --accent: var(--accent-default);".into());
    s.push("}".into());
    s.push(String::new());
    s.push("/* type styles */".into());
    s.push(type_css(t));
    s.push(String::new());
    s.join("\n")
}

/// The specimen page (`preview`), generated FROM the tokens.
pub fn specimen(t: &Tokens) -> String {
    let durfast = match t.motion.get("durFast") {
        Some(Value::Int(i)) => i.to_string(),
        Some(v) => v.py_str(),
        None => "0".into(),
    };
    let css = gen_css(t, ":root") + &format!("\n:root {{ --dur-fast: {durfast}ms; }}\n");
    let color: Dict = t.color.keys().map(|k| (k.clone(), Value::from(color_css(t, k)))).collect();
    let doc = Value::Dict(dict! {
        "input" => t.input.clone(), "color" => color, "shape" => t.shape_value(), "size" => t.size_value(),
        "type" => t.type_value(), "brand" => t.brand.clone(), "grey" => t.grey.clone(), "adjusted" => t.adjusted_value(),
    });
    include_str!("specimen.html").replace("__TOKENS__", &css).replace("__TOKENS_JSON__", &py::dumps(&doc))
}
