//! The derivation: one Base24 scheme + one accent in, the whole Ewe token set
//! out (design system v3, `design/system/guidelines/10-color-schemes.md`).
//!
//! 1. every ROLE comes from one palette entry or an OKLCH mix of two; the
//!    accent roles are STEPS of the ramp generated from the accent; shadows
//!    and gradients are derived from the same roles and ramp;
//! 2. a user scheme's `overrides` are applied on top;
//! 3. the GUARANTEES run: text 4.5:1 and border-strong/focus-ring 3:1 on every
//!    surface role, surfaces at least 2 L apart (as far as the range allows),
//!    warning never within 20 degrees of the accent. Only lightness moves, hue
//!    stays, and every move is recorded (`adjusted`);
//! 4. look presets and accessibility modes are REMAPS of the finished set.
//!
//! `black` is the floor and `neutral-0` the ceiling of every colour emitted.
//! The foundations below are the one place raw values live.

use std::sync::LazyLock;

use indexmap::IndexMap;

use crate::color::{self, contrast, ok_mix, ok_shift, ok_toward, oklch, oklch_hex};
use crate::dict;
use crate::py::{self, Dict, Value};

/// design/system/tokens.json "version", named in every artefact.
pub const DS_VERSION: i64 = 3;

// ═══ FOUNDATIONS — the design system's fixed values ═══════════════════════
/// The brand hue and default accent.
pub const EWELLOW: &str = "#eeb407";
/// The deepest ground: the floor of every colour emitted.
pub const BLACK: &str = "#020202";
/// The warm neutral scale (`neutral-0` is the one white).
pub const NEUTRAL: [(i64, &str); 13] = [
    (0, "#fefdfc"),
    (50, "#faf9f6"),
    (100, "#f4f2ee"),
    (200, "#e9e6e0"),
    (300, "#d5d2cb"),
    (400, "#a8a49d"),
    (500, "#7f7b75"),
    (600, "#5d5a55"),
    (700, "#423f3a"),
    (800, "#2c2a26"),
    (850, "#201e1a"),
    (900, "#151411"),
    (950, "#0b0a08"),
];
/// `neutral-0`.
pub const WHITE: &str = "#fefdfc";
/// The reference accent ramp; its SHAPE is what a person's accent is run through.
pub const REF_RAMP: [(i64, &str); 11] = [
    (50, "#fff6e4"),
    (100, "#ffedc6"),
    (200, "#ffdf9a"),
    (300, "#fdcf64"),
    (400, "#f8c23a"),
    (500, EWELLOW),
    (600, "#ce9707"),
    (700, "#a77607"),
    (800, "#805708"),
    (900, "#5a3b09"),
    (950, "#352206"),
];
/// The Accent picker's presets: values to pick, not roles.
pub const ACCENT_PRESETS: [(&str, &str); 9] = [
    ("Ewellow", EWELLOW),
    ("Amber", "#f08a3c"),
    ("Coral", "#e5675b"),
    ("Rose", "#d86fb3"),
    ("Iris", "#9a8cf0"),
    ("Sky", "#62a8f5"),
    ("Teal", "#4cc1b0"),
    ("Moss", "#7cc36a"),
    ("Stone", "#a8a49d"),
];

fn ewe_status(dark: bool) -> [(&'static str, &'static str); 4] {
    if dark {
        [("success", "#69d6aa"), ("warning", "#f9a870"), ("danger", "#ffa196"), ("info", "#76c7ff")]
    } else {
        [("success", "#047554"), ("warning", "#964d09"), ("danger", "#a04038"), ("info", "#026a9d")]
    }
}

fn accent_step(dark: bool, role: &str) -> i64 {
    match (dark, role) {
        (true, "accent-hover") => 400,
        (true, "accent-pressed") => 600,
        (true, "accent-subtle") => 950,
        (true, "accent-text") => 400,
        (true, "focus-ring") => 400,
        (true, "glass-accent") => 400,
        (false, "accent-hover") => 600,
        (false, "accent-pressed") => 700,
        (false, "accent-subtle") => 50,
        (false, "accent-text") => 800,
        (false, "focus-ring") => 700,
        (false, "glass-accent") => 900,
        _ => 500,
    }
}

const SUNKEN_DL: f64 = 4.0;
fn pressed_dl(dark: bool) -> f64 {
    if dark { 8.0 } else { 6.0 }
}
const BORDER_SUBTLE_MIX: f64 = 0.3;
fn scrim_alpha(dark: bool) -> f64 {
    if dark { 0.64 } else { 0.32 }
}
fn glass_alpha(dark: bool) -> (f64, f64, f64) {
    if dark { (0.10, 0.08, 0.14) } else { (0.10, 0.06, 0.12) }
}
fn status_subtle_lc(dark: bool) -> (f64, f64) {
    if dark { (27.0, 0.045) } else { (95.0, 0.026) }
}
const CONTRAST_TEXT: f64 = 4.5;
const CONTRAST_BORDER: f64 = 3.0;
const SURFACE_STEP: f64 = 2.0;
const WARNING_HUE_GAP: f64 = 20.0;
const RED_HUE: f64 = 27.0;

const FONT_SANS: [&str; 2] = ["Geist", "Noto Sans Georgian"];
const FONT_MONO: [&str; 2] = ["Geist Mono", "Noto Sans Georgian"];
const FONT_RTL: [&str; 2] = ["Noto Sans Arabic UI", "Noto Sans Hebrew"];
const FONT_SIZE: [(&str, i64); 10] = [
    ("xs", 11),
    ("s", 12),
    ("md", 13),
    ("lg", 15),
    ("xl", 18),
    ("2xl", 22),
    ("3xl", 28),
    ("4xl", 36),
    ("5xl", 48),
    ("6xl", 64),
];
const LINE_HEIGHT: [(&str, i64); 11] = [
    ("xs", 14),
    ("s", 16),
    ("md", 18),
    ("lg", 20),
    ("lg-relaxed", 22),
    ("xl", 24),
    ("2xl", 28),
    ("3xl", 34),
    ("4xl", 44),
    ("5xl", 56),
    ("6xl", 72),
];
const FONT_WEIGHT: [(&str, i64); 9] = [
    ("thin", 100),
    ("extralight", 200),
    ("light", 300),
    ("regular", 400),
    ("medium", 500),
    ("semibold", 600),
    ("bold", 700),
    ("extrabold", 800),
    ("black", 900),
];
const TRACKING: [(&str, Num); 6] = [
    ("tightest", Num::Float(-0.03)),
    ("tighter", Num::Float(-0.02)),
    ("tight", Num::Float(-0.015)),
    ("snug", Num::Float(-0.01)),
    ("normal", Num::Int(0)),
    ("wide", Num::Float(0.06)),
];
/// name: (family, size, line height, weight, tracking em, italic)
const TYPE_STYLES: [(&str, &str, i64, i64, i64, Num, bool); 22] = [
    ("display-xl", "sans", 64, 72, 300, Num::Float(-0.03), false),
    ("display-lg", "sans", 48, 56, 400, Num::Float(-0.025), false),
    ("display", "sans", 36, 44, 500, Num::Float(-0.02), false),
    ("h1", "sans", 28, 34, 600, Num::Float(-0.02), false),
    ("h2", "sans", 22, 28, 600, Num::Float(-0.015), false),
    ("h3", "sans", 18, 24, 600, Num::Float(-0.01), false),
    ("h4", "sans", 15, 20, 600, Num::Int(0), false),
    ("h4-italic", "sans", 15, 20, 600, Num::Int(0), true),
    ("body-lg", "sans", 15, 22, 400, Num::Int(0), false),
    ("body", "sans", 13, 18, 400, Num::Int(0), false),
    ("body-strong", "sans", 13, 18, 500, Num::Int(0), false),
    ("body-italic", "sans", 13, 18, 400, Num::Int(0), true),
    ("body-strong-italic", "sans", 13, 18, 500, Num::Int(0), true),
    ("label", "sans", 12, 16, 500, Num::Int(0), false),
    ("label-italic", "sans", 12, 16, 500, Num::Int(0), true),
    ("caption", "sans", 11, 14, 400, Num::Int(0), false),
    ("caption-italic", "sans", 11, 14, 400, Num::Int(0), true),
    ("overline", "sans", 11, 14, 600, Num::Float(0.06), false),
    ("mono", "mono", 12, 16, 400, Num::Int(0), false),
    ("mono-strong", "mono", 12, 16, 600, Num::Int(0), false),
    ("mono-italic", "mono", 12, 16, 400, Num::Int(0), true),
    ("mono-numeric", "mono", 12, 16, 500, Num::Int(0), false),
];
/// The spacing scale.
pub const SPACING: [(&str, i64); 6] = [("xxs", 2), ("xs", 4), ("s", 8), ("md", 16), ("lg", 32), ("xl", 64)];

/// corner -> (slight, secondary, primary, rounded, fully-rounded)
pub fn corner_table(name: &str) -> Option<[i64; 5]> {
    Some(match name {
        "none" => [0, 0, 0, 0, 0],
        "small" => [2, 2, 4, 6, 9999],
        "medium" => [4, 6, 8, 10, 9999],
        "large" => [6, 8, 12, 16, 9999],
        _ => return None,
    })
}
/// density -> (control-md, control-lg)
pub fn density_table(name: &str) -> Option<(i64, i64)> {
    Some(match name {
        "compact" => (24, 28),
        "comfortable" => (28, 32),
        "roomy" => (32, 40),
        _ => return None,
    })
}
/// stroke -> (border-width-1, border-width-2)
pub fn stroke_table(name: &str) -> Option<(i64, i64)> {
    Some(match name {
        "none" => (0, 2),
        "thin" => (1, 2),
        "thick" => (2, 3),
        _ => return None,
    })
}
const FOCUS_WIDTH: i64 = 1;
const FIELD_BORDER_WIDTH: i64 = 1;
const SIZES: [(&str, i64); 16] = [
    ("control-sm", 24),
    ("control-xl", 40),
    ("control-2xl", 48),
    ("icon-xs", 12),
    ("icon-sm", 14),
    ("icon-md", 16),
    ("icon-lg", 20),
    ("icon-xl", 24),
    ("icon-2xl", 32),
    ("icon-3xl", 48),
    ("icon-4xl", 64),
    ("panel-sm", 360),
    ("panel-md", 400),
    ("panel-lg", 560),
    ("window-gap", 8),
    ("blur-glass", 24),
];
fn sizes(k: &str) -> i64 {
    SIZES.iter().find(|(n, _)| *n == k).map(|(_, v)| *v).expect("a known size")
}
const BAR_STEPS: [&str; 3] = ["small", "normal", "large"];
fn bar_step(name: &str) -> Option<(&'static str, &'static str)> {
    Some(match name {
        "small" => ("control-md", "icon-md"),
        "normal" => ("control-lg", "icon-lg"),
        "large" => ("control-xl", "icon-xl"),
        _ => return None,
    })
}
fn bar_module(ctrl: &str) -> i64 {
    match ctrl {
        "control-md" => 28,
        "control-lg" => 32,
        _ => 40,
    }
}
const BAR_PAD: &str = "space-xs";
const TEXT_SCALES: [i64; 3] = [100, 115, 130];
const GRADIENT_EWELLOW_MIX: (f64, f64) = (0.5, 0.25);
const EMBER_TINT: f64 = 0.4;
const GLOW_ALPHA: f64 = 0.08;
const GLASS_PRESET: i64 = 80;
const BAR_BLUR_MIN: i64 = 10;
fn opacity_table() -> IndexMap<String, Num> {
    let mut o = IndexMap::new();
    o.insert("opacity-solid".into(), Num::Int(1));
    o.insert("opacity-glass".into(), Num::Float(GLASS_PRESET as f64 / 100.0));
    o.insert("opacity-app".into(), Num::Float(0.85));
    o.insert("opacity-inactive".into(), Num::Float(0.97));
    o
}
const MOTION: [(&str, i64); 4] = [("durFast", 150), ("durBase", 200), ("durSlow", 250), ("durDim", 1500)];
const EASING: [(&str, &str); 4] =
    [("fast", "OutCubic"), ("base", "OutCubic"), ("slow", "InOutCubic"), ("dim", "Linear")];
const SLIDE_OFFSET: i64 = 4;

/// An int or a float, as Python keeps them apart (JSON writes `1` vs `1.0`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Num {
    /// `int`
    Int(i64),
    /// `float`
    Float(f64),
}

impl Num {
    /// The value as a float.
    pub fn f(self) -> f64 {
        match self {
            Num::Int(i) => i as f64,
            Num::Float(f) => f,
        }
    }
}

impl From<Num> for Value {
    fn from(n: Num) -> Value {
        match n {
            Num::Int(i) => Value::Int(i),
            Num::Float(f) => Value::Float(f),
        }
    }
}

// ═══ the two built-in schemes (design/system/assets/Schemes) ═══════════════
/// Ewe Dark and Ewe Light exactly as `bin/ewe-theme` embeds them: palette +
/// accent, nothing else.
pub fn builtin_records() -> Vec<Dict> {
    let pal = |p: [(&str, &str); 24]| {
        let mut d = Dict::new();
        for (k, v) in p {
            d.insert(k.into(), Value::from(v));
        }
        d
    };
    vec![
        dict! {
            "slug" => "ewe-dark", "name" => "Ewe Dark", "author" => "ewe", "variant" => "dark",
            "builtin" => true, "accent" => EWELLOW, "semantic" => true,
            "palette" => pal([("base00", "#0b0a08"), ("base01", "#151411"), ("base02", "#2c2a26"), ("base03", "#5d5a55"),
                ("base04", "#a8a49d"), ("base05", "#faf9f6"), ("base06", "#d5d2cb"), ("base07", "#fefdfc"),
                ("base08", "#ffa196"), ("base09", "#f9a870"), ("base0A", "#eeb407"), ("base0B", "#69d6aa"),
                ("base0C", "#64d1d7"), ("base0D", "#76c7ff"), ("base0E", "#e0a4ee"), ("base0F", "#805708"),
                ("base10", "#020202"), ("base11", "#020202"), ("base12", "#febfb7"), ("base13", "#ffc29a"),
                ("base14", "#7deabd"), ("base15", "#79e5eb"), ("base16", "#a3d8ff"), ("base17", "#f1bafe")]),
        },
        dict! {
            "slug" => "ewe-light", "name" => "Ewe Light", "author" => "ewe", "variant" => "light",
            "builtin" => true, "accent" => EWELLOW, "semantic" => true,
            "palette" => pal([("base00", "#f4f2ee"), ("base01", "#faf9f6"), ("base02", "#e9e6e0"), ("base03", "#a8a49d"),
                ("base04", "#5d5a55"), ("base05", "#0b0a08"), ("base06", "#423f3a"), ("base07", "#fefdfc"),
                ("base08", "#a04038"), ("base09", "#964d09"), ("base0A", "#eeb407"), ("base0B", "#047554"),
                ("base0C", "#057176"), ("base0D", "#026a9d"), ("base0E", "#814a8d"), ("base0F", "#805708"),
                ("base10", "#e9e6e0"), ("base11", "#d5d2cb"), ("base12", "#8c2e28"), ("base13", "#7f3f02"),
                ("base14", "#016245"), ("base15", "#035e62"), ("base16", "#025884"), ("base17", "#6f397b")]),
        },
    ]
}

/// The default scheme.
pub const DEFAULT_SCHEME: &str = "ewe-dark";
/// The pre-v3 "derive everything from the accent" = Ewe Dark.
pub const LEGACY_SCHEME: &str = "accent";

/// The built-in slugs.
pub fn is_builtin_slug(slug: &str) -> bool {
    slug == "ewe-dark" || slug == "ewe-light"
}

/// The surface roles, in emission order.
pub const SURFACES: [&str; 7] = [
    "surface-base",
    "surface-raised",
    "surface-overlay",
    "surface-sunken",
    "surface-hover",
    "surface-pressed",
    "surface-selected",
];
const RESTING: [&str; 6] =
    ["surface-base", "surface-raised", "surface-overlay", "surface-sunken", "surface-hover", "surface-selected"];
/// The four status roles.
pub const STATUS: [&str; 4] = ["success", "warning", "danger", "info"];
/// The colour roles a scheme may override, in emission order.
pub const ROLES: [&str; 30] = [
    "surface-base",
    "surface-raised",
    "surface-overlay",
    "surface-sunken",
    "surface-hover",
    "surface-pressed",
    "surface-selected",
    "border-subtle",
    "border-strong",
    "text-primary",
    "text-secondary",
    "text-muted",
    "text-disabled",
    "accent",
    "accent-hover",
    "accent-pressed",
    "on-accent",
    "accent-subtle",
    "accent-text",
    "focus-ring",
    "success",
    "warning",
    "danger",
    "info",
    "success-subtle",
    "warning-subtle",
    "danger-subtle",
    "info-subtle",
    "on-status",
    "glass-accent",
];

/// Whether `k` is an overridable role.
pub fn is_role(k: &str) -> bool {
    ROLES.contains(&k)
}

const TEXT_ROLES: [&str; 8] =
    ["text-primary", "text-secondary", "text-muted", "accent-text", "success", "warning", "danger", "info"];
const STATUS_FINISH: [&str; 5] = ["on-status", "success-subtle", "warning-subtle", "danger-subtle", "info-subtle"];

// ═══ one black, one white ══════════════════════════════════════════════════
static L_FLOOR: LazyLock<f64> = LazyLock::new(|| oklch(BLACK).0);
static L_CEIL: LazyLock<f64> = LazyLock::new(|| oklch(WHITE).0);

/// `hexv`, or `black` / `neutral-0` when it lies beyond them.
pub fn in_range(hexv: &str) -> String {
    let l = oklch(hexv).0;
    if l < *L_FLOOR - 1e-6 {
        return BLACK.into();
    }
    if l > *L_CEIL + 1e-6 {
        return WHITE.into();
    }
    hexv.into()
}

/// `hexv` at lightness `l` (hue and chroma kept), inside the range.
pub fn at_l(hexv: &str, l: f64) -> String {
    let (_, c, h) = oklch(hexv);
    in_range(&oklch_hex(py::max(*L_FLOOR, py::min(*L_CEIL, l)), c, h))
}

/// `black` or `neutral-0`, whichever contrasts more with `fill`.
pub fn on_color(fill: &str) -> &'static str {
    if contrast(fill, BLACK) >= contrast(fill, WHITE) { BLACK } else { WHITE }
}

// ═══ the accent ramp ═══════════════════════════════════════════════════════
/// A ramp step's (L, chroma ratio to step 500, hue delta).
type Step = (i64, (f64, f64, f64));

static PROFILE: LazyLock<Vec<Step>> = LazyLock::new(|| {
    let (_, c5, h5) = oklch(EWELLOW);
    REF_RAMP
        .iter()
        .map(|(step, hx)| {
            let (l, c, h) = oklch(hx);
            (*step, (l, c / c5, py::fmod(h - h5 + 180.0, 360.0) - 180.0))
        })
        .collect()
});

/// Every ramp step as `#rrggbb`, the accent itself at 500.
pub fn accent_ramp(accent: &str) -> Vec<(i64, String)> {
    let (l0, c0, h0) = oklch(accent);
    let la = PROFILE.iter().find(|(s, _)| *s == 500).expect("step 500").1.0;
    PROFILE
        .iter()
        .map(|(step, (l, cr, dh))| {
            if *step == 500 {
                return (*step, hex6(accent).expect("an accent is a hex colour"));
            }
            let ls = if *l >= la { l0 + (100.0 - l0) * (l - la) / (100.0 - la) } else { l0 * l / la };
            (*step, oklch_hex(ls, c0 * cr, py::fmod(h0 + dh, 360.0)))
        })
        .collect()
}

// ═══ SCHEMES — Base24 records ══════════════════════════════════════════════
/// `base00` … `base17`.
pub fn scheme_keys() -> Vec<String> {
    (0..0x18).map(|i| format!("base{i:02X}")).collect()
}

/// `'#abc'` / `'abcdef'` / `'#AABBCC'` → `'#aabbcc'`; anything else `None`.
pub fn hex6(v: &str) -> Option<String> {
    let h = py::strip(v).trim_start_matches('#').to_lowercase();
    let h: String = if h.chars().count() == 3 { h.chars().flat_map(|c| [c, c]).collect() } else { h };
    if h.chars().count() != 6 || !h.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()) {
        return None;
    }
    Some(format!("#{h}"))
}

/// `_hex6` of any value (only strings can be colours).
pub fn hex6_v(v: Option<&Value>) -> Option<String> {
    v.and_then(Value::as_str).and_then(hex6)
}

/// A name -> a slug (`Gruvbox dark, medium` -> `gruvbox-dark-medium`).
pub fn slugify(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if py::isalnum(c) {
            out.extend(c.to_lowercase());
        } else {
            out.push('-');
        }
    }
    let mut out = out.trim_matches('-').to_string();
    while out.contains("--") {
        out = out.replace("--", "-");
    }
    if out.is_empty() { "scheme".into() } else { out }
}

/// The one truthiness rule (the same list as ewe-conf's `_on`).
pub fn truthy(v: Option<&Value>, default: bool) -> bool {
    match v {
        None | Some(Value::None) => default,
        Some(Value::Bool(b)) => *b,
        Some(v) => {
            let s = v.py_str();
            let s = py::strip(&s).to_lowercase();
            !matches!(s.as_str(), "0" | "0.0" | "false" | "no" | "off" | "")
        }
    }
}

/// A scheme record (a `[[desktop.theme.schemes]]` entry or an imported file),
/// validated; `None` if unusable. `builtin` is only set for the shipped two.
pub fn norm_scheme(rec: &Dict, builtin: bool) -> Option<Dict> {
    let empty = Dict::new();
    let pal_in = rec.get("palette").and_then(Value::as_dict).unwrap_or(&empty);
    let mut pal = Dict::new();
    for k in scheme_keys() {
        let v = match pal_in.get(&k) {
            Some(v) if v.truthy() => Some(v),
            _ => pal_in.get(&k.to_lowercase()),
        };
        if let Some(h) = hex6_v(v) {
            pal.insert(k, Value::Str(h));
        }
    }
    if scheme_keys()[..16].iter().any(|k| !pal.contains_key(k)) {
        return None;
    }
    let name_v = match rec.get("name") {
        Some(v) if v.truthy() => v.py_str(),
        _ => String::new(),
    };
    let name = {
        let s = py::strip(&name_v);
        if s.is_empty() { "Untitled".to_string() } else { s.to_string() }
    };
    let variant_raw = match rec.get("variant") {
        Some(v) => v.py_str(),
        None => "dark".into(),
    };
    let variant = if variant_raw.to_lowercase() == "light" { "light" } else { "dark" };
    let slug_src = match rec.get("slug") {
        Some(v) if v.truthy() => v.py_str(),
        _ => name.clone(),
    };
    let mut out = dict! {
        "name" => name.clone(), "slug" => slugify(&slug_src), "variant" => variant,
        "palette" => pal, "semantic" => truthy(rec.get("semantic"), true),
    };
    if let Some(acc) = hex6_v(rec.get("accent")) {
        out.insert("accent".into(), Value::Str(acc));
    }
    let mut ov = Dict::new();
    if let Some(ov_in) = rec.get("overrides").and_then(Value::as_dict) {
        for (k, v) in ov_in {
            if is_role(k)
                && let Some(h) = hex6_v(Some(v))
            {
                ov.insert(k.clone(), Value::Str(h));
            }
        }
    }
    if !ov.is_empty() {
        out.insert("overrides".into(), Value::Dict(ov));
    }
    for k in ["author", "source", "wallpaper"] {
        if let Some(v) = rec.get(k)
            && v.truthy()
        {
            out.insert(k.into(), Value::Str(v.py_str()));
        }
    }
    if builtin {
        out.insert("builtin".into(), Value::Bool(true));
    }
    Some(out)
}

static BUILTINS: LazyLock<Vec<Dict>> =
    LazyLock::new(|| builtin_records().iter().map(|r| norm_scheme(r, true).expect("a valid built-in")).collect());

/// The two built-in schemes, normalised.
pub fn builtins() -> &'static [Dict] {
    &BUILTINS
}

/// A string field of a scheme record.
pub fn sfield<'a>(sc: &'a Dict, k: &str) -> &'a str {
    sc.get(k).and_then(Value::as_str).unwrap_or("")
}

/// A scheme record's palette.
pub fn palette(sc: &Dict) -> &Dict {
    sc.get("palette").and_then(Value::as_dict).expect("a normalised scheme has a palette")
}

/// A palette entry.
pub fn pal<'a>(sc: &'a Dict, k: &str) -> Option<&'a str> {
    palette(sc).get(k).and_then(Value::as_str)
}

/// Whether a record carries the built-in mark.
pub fn is_builtin(sc: &Dict) -> bool {
    sc.get("builtin").is_some_and(Value::truthy)
}

// ═══ reading the one config ═══════════════════════════════════════════════
/// `[desktop.theme]`, `[desktop.bar]`, `[desktop.accessibility]` and the
/// animation speed, normalised (Python's `cfg` dict after `read_conf`).
#[derive(Debug, Clone)]
pub struct Config {
    /// The accent the person picked (`#rrggbb`).
    pub accent: String,
    /// The scheme slug as configured (`accent` = the pre-v3 Ewe Dark).
    pub scheme: String,
    /// none | small | medium | large
    pub corner: String,
    /// compact | comfortable | roomy
    pub density: String,
    /// none | thin | thick
    pub stroke: String,
    /// Read and reported, changes nothing (pre-v3).
    pub neutral_tint: i64,
    /// 0..100
    pub bar_opacity: i64,
    /// Every window at opacity-app, blurred behind.
    pub app_blur: bool,
    /// Unfocused windows at opacity-inactive.
    pub window_transparency: bool,
    /// small | normal | large
    pub bar_icon_size: String,
    /// Reduce motion.
    pub reduce_motion: bool,
    /// Reduce transparency.
    pub reduce_transparency: bool,
    /// Increase contrast.
    pub increase_contrast: bool,
    /// 100 | 115 | 130
    pub text_scale: i64,
    /// The animation speed (an int in the defaults, a float once read).
    pub speed: Num,
    /// The user schemes (normalised records, built-in slugs dropped).
    pub schemes: Vec<Dict>,
}

impl Config {
    /// DEFAULTS: a fresh machine still themes.
    pub fn defaults() -> Config {
        Config {
            accent: EWELLOW.into(),
            scheme: DEFAULT_SCHEME.into(),
            corner: "medium".into(),
            density: "comfortable".into(),
            stroke: "thin".into(),
            neutral_tint: 8,
            bar_opacity: 100,
            app_blur: false,
            window_transparency: false,
            bar_icon_size: "normal".into(),
            reduce_motion: false,
            reduce_transparency: false,
            increase_contrast: false,
            text_scale: 100,
            speed: Num::Int(1),
            schemes: Vec::new(),
        }
    }

    /// Built-ins first, then the user's — the order Settings lists them.
    pub fn all_schemes(&self) -> Vec<&Dict> {
        builtins().iter().chain(self.schemes.iter()).collect()
    }

    /// The scheme with this slug (`accent` resolves to Ewe Dark).
    pub fn find_scheme(&self, slug: &str) -> Option<&Dict> {
        let slug = if slug == LEGACY_SCHEME { DEFAULT_SCHEME } else { slug };
        self.all_schemes().into_iter().find(|sc| sfield(sc, "slug") == slug)
    }

    /// The scheme in use.
    pub fn active_scheme(&self) -> &Dict {
        let slug = if self.scheme.is_empty() { DEFAULT_SCHEME } else { self.scheme.as_str() };
        self.find_scheme(slug).or_else(|| self.find_scheme(DEFAULT_SCHEME)).expect("Ewe Dark is built in")
    }

    /// The accent a scheme wears: a built-in wears the person's accent, a user
    /// scheme its own `accent`, else its base0A.
    pub fn scheme_accent(&self, sc: &Dict) -> String {
        if is_builtin(sc) {
            return hex6(&self.accent).unwrap_or_else(|| EWELLOW.into());
        }
        match sc.get("accent").and_then(Value::as_str) {
            Some(a) if !a.is_empty() => a.into(),
            _ => pal(sc, "base0A").unwrap_or(EWELLOW).into(),
        }
    }
}

/// Read ewe.conf at `path`. Missing file, section or key falls back to the
/// defaults; a file that does not parse is the defaults too. Returns the
/// config and where it came from (`"defaults"` or the path).
pub fn read_conf(path: &str) -> (Config, String) {
    match read_conf_checked(path) {
        Ok(r) => r,
        Err(_) => (normalise(Dict::new(), Config::defaults()), "defaults".into()),
    }
}

/// [`read_conf`], except where Python's tool stops with a traceback: a file
/// that is not UTF-8 (`UnicodeDecodeError`) or a key of over 1000 parts.
pub fn read_conf_checked(path: &str) -> Result<(Config, String), String> {
    let mut src = "defaults".to_string();
    let mut doc = Dict::new();
    if std::path::Path::new(path).is_file()
        && let Ok(bytes) = std::fs::read(path)
    {
        let text = String::from_utf8(bytes).map_err(|e| format!("UnicodeDecodeError: {e}"))?;
        match crate::toml::parse(&text) {
            Ok(d) => {
                doc = d;
                src = path.to_string();
            }
            Err(e) if !e.decode => return Err(e.msg),
            Err(_) => {}
        }
    }
    Ok((normalise(doc, Config::defaults()), src))
}

fn normalise(doc: Dict, mut cfg: Config) -> Config {
    let sub = |d: &Dict, k: &str| -> Dict { d.get(k).and_then(Value::as_dict).cloned().unwrap_or_default() };
    let desk = sub(&doc, "desktop");
    let t = sub(&desk, "theme");
    // raw values, as Python's cfg holds them before normalising
    let raw = |k: &str| t.get(k).cloned();
    let accent_raw = raw("accent").unwrap_or(Value::from(EWELLOW));
    let scheme_raw = raw("scheme").unwrap_or(Value::from(DEFAULT_SCHEME));
    let corner_raw = raw("corner").unwrap_or(Value::from("medium"));
    let density_raw = raw("density").unwrap_or(Value::from("comfortable"));
    let stroke_raw = raw("stroke").unwrap_or(Value::from("thin"));
    let tint_raw = raw("neutral_tint").unwrap_or(Value::Int(8));
    let opacity_raw = raw("bar_opacity").unwrap_or(Value::Int(100));
    let blur_raw = raw("app_blur").unwrap_or(Value::Bool(false));
    let wt_raw = raw("window_transparency").unwrap_or(Value::Bool(false));

    let bar = sub(&desk, "bar");
    if let Some(Value::Str(s)) = bar.get("icon_size")
        && bar_step(s).is_some()
    {
        cfg.bar_icon_size = s.clone();
    }
    if bar.get("size") == Some(&Value::from("large")) && cfg.bar_icon_size == "normal" {
        cfg.bar_icon_size = "large".into();
    }
    let a11y = sub(&desk, "accessibility");
    cfg.reduce_motion = truthy(a11y.get("reduce_motion"), false);
    cfg.reduce_transparency = truthy(a11y.get("reduce_transparency"), false);
    cfg.increase_contrast = truthy(a11y.get("increase_contrast"), false);
    let ts = py::py_int(a11y.get("text_scale").unwrap_or(&Value::Int(100))).unwrap_or(100);
    cfg.text_scale = if TEXT_SCALES.contains(&ts) {
        ts
    } else {
        // min() keeps the first of equals
        let dist = |s: i64| (s as i128 - ts as i128).abs();
        let mut best = TEXT_SCALES[0];
        for s in TEXT_SCALES {
            if dist(s) < dist(best) {
                best = s;
            }
        }
        best
    };
    let anim = sub(&desk, "animations");
    cfg.speed = Num::Float(match py::py_float(anim.get("speed").unwrap_or(&Value::Int(1))) {
        Some(f) => py::max(0.0, f),
        None => 1.0,
    });
    cfg.accent = hex6_v(Some(&accent_raw)).unwrap_or_else(|| EWELLOW.into());
    cfg.scheme = {
        let s = if scheme_raw.truthy() { scheme_raw.py_str() } else { DEFAULT_SCHEME.into() };
        let s = py::strip(&s);
        if s.is_empty() { DEFAULT_SCHEME.into() } else { s.to_string() }
    };
    let user: Vec<Dict> = match t.get("schemes") {
        Some(Value::List(l)) => l.iter().filter_map(Value::as_dict).filter_map(|r| norm_scheme(r, false)).collect(),
        _ => Vec::new(),
    };
    cfg.schemes = user.into_iter().filter(|s| !is_builtin_slug(sfield(s, "slug"))).collect();
    if cfg.find_scheme(&cfg.scheme.clone()).is_none() {
        cfg.scheme = DEFAULT_SCHEME.into();
    }
    let pick = |v: &Value, ok: &dyn Fn(&str) -> bool, default: &str| -> String {
        match v {
            Value::Str(s) if ok(s) => s.clone(),
            _ => default.into(),
        }
    };
    let corner_raw = match &corner_raw {
        Value::Str(s) if s == "round" => Value::from("large"),
        v => v.clone(),
    };
    cfg.corner = pick(&corner_raw, &|s| corner_table(s).is_some(), "medium");
    cfg.density = pick(&density_raw, &|s| density_table(s).is_some(), "comfortable");
    cfg.stroke = pick(&stroke_raw, &|s| stroke_table(s).is_some(), "thin");
    cfg.neutral_tint = py::py_int(&tint_raw).map(|i| i.clamp(0, 40)).unwrap_or(8);
    cfg.bar_opacity = py::py_int(&opacity_raw).map(|i| i.clamp(0, 100)).unwrap_or(100);
    cfg.app_blur = truthy(Some(&blur_raw), false);
    cfg.window_transparency = truthy(Some(&wt_raw), false);
    let surface = t.get("surface").map(Value::py_str).unwrap_or_else(|| "solid".into());
    if surface == "glass" && !t.contains_key("bar_opacity") {
        cfg.bar_opacity = GLASS_PRESET;
    }
    cfg
}

// ═══ role derivation ═══════════════════════════════════════════════════════
/// The colour roles while they are derived: insertion-ordered, `""` = `None`.
pub type Colors = IndexMap<String, String>;

fn set(c: &mut Colors, k: &str, v: impl Into<String>) {
    c.insert(k.to_string(), v.into());
}

fn derive_roles(sc: &Dict, accent: &str) -> (Colors, IndexMap<String, f64>) {
    let p = |k: &str| pal(sc, k).unwrap_or("").to_string();
    let dark = sfield(sc, "variant") == "dark";
    let mut c = Colors::new();
    set(&mut c, "ewellow", EWELLOW);
    set(&mut c, "black", BLACK);
    let ramp = accent_ramp(accent);
    for (s, h) in &ramp {
        set(&mut c, &format!("ewellow-{s}"), h.clone());
    }
    for (k, v) in NEUTRAL {
        set(&mut c, &format!("neutral-{k}"), v);
    }
    let sunken = match pal(sc, "base10") {
        Some(v) if !v.is_empty() => v.to_string(),
        _ => ok_shift(&p("base00"), -SUNKEN_DL),
    };
    let pressed = ok_toward(&p("base02"), &p("base05"), pressed_dl(dark));
    if dark {
        set(&mut c, "surface-base", p("base00"));
        set(&mut c, "surface-raised", p("base01"));
        set(&mut c, "surface-overlay", ok_mix(&p("base01"), &p("base02"), 0.5));
        set(&mut c, "surface-sunken", sunken);
        set(&mut c, "surface-hover", p("base02"));
        set(&mut c, "surface-pressed", pressed);
        set(&mut c, "surface-selected", p("base02"));
        set(&mut c, "border-subtle", p("base02"));
        set(&mut c, "border-strong", ok_mix(&p("base03"), &p("base04"), 0.5));
    } else {
        let top = if oklch(&p("base07")).0 >= oklch(&p("base00")).0 {
            p("base07")
        } else {
            ok_shift(&p("base00"), SURFACE_STEP)
        };
        set(&mut c, "surface-base", p("base00"));
        set(&mut c, "surface-raised", p("base01"));
        set(&mut c, "surface-overlay", top.clone());
        set(&mut c, "surface-sunken", sunken);
        set(&mut c, "surface-hover", p("base02"));
        set(&mut c, "surface-pressed", pressed);
        set(&mut c, "surface-selected", top);
        set(&mut c, "border-subtle", ok_mix(&p("base02"), &p("base03"), BORDER_SUBTLE_MIX));
        set(&mut c, "border-strong", ok_mix(&p("base03"), &p("base04"), 0.5));
    }
    set(&mut c, "text-primary", p("base05"));
    set(&mut c, "text-secondary", p("base06"));
    set(&mut c, "text-muted", p("base04"));
    set(&mut c, "text-disabled", p("base03"));
    let step = |s: i64| ramp.iter().find(|(k, _)| *k == s).expect("a ramp step").1.clone();
    set(&mut c, "accent", step(500));
    for role in
        ["accent-hover", "accent-pressed", "on-accent", "accent-subtle", "accent-text", "focus-ring", "glass-accent"]
    {
        let v = if role == "on-accent" { String::new() } else { step(accent_step(dark, role)) };
        set(&mut c, role, v);
    }
    if truthy(sc.get("semantic"), true) {
        set(&mut c, "danger", p("base08"));
        set(&mut c, "warning", p("base09"));
        set(&mut c, "success", p("base0B"));
        set(&mut c, "info", p("base0D"));
    } else {
        for (k, v) in ewe_status(dark) {
            set(&mut c, k, v);
        }
    }
    let mut alpha = IndexMap::new();
    alpha.insert("scrim".to_string(), scrim_alpha(dark));
    let scrim = if dark {
        match pal(sc, "base11") {
            Some(v) if !v.is_empty() => v.to_string(),
            _ => BLACK.to_string(),
        }
    } else {
        p("base05")
    };
    set(&mut c, "scrim", scrim);
    let keys: Vec<String> = c.keys().cloned().collect();
    for k in keys {
        if !c[&k].is_empty() {
            let v = in_range(&c[&k]);
            c.insert(k, v);
        }
    }
    let oa = on_color(&c["accent"]).to_string();
    set(&mut c, "on-accent", oa);
    (c, alpha)
}

fn status_subtle(color: &str, dark: bool) -> String {
    let (ls, cmax) = status_subtle_lc(dark);
    let (_, c, h) = oklch(color);
    in_range(&oklch_hex(ls, py::min(c, cmax), h))
}

fn finish_status(c: &mut Colors, dark: bool) {
    for s in STATUS {
        let v = status_subtle(&c[s], dark);
        set(c, &format!("{s}-subtle"), v);
    }
    let worst = |cand: &str| STATUS.iter().map(|s| contrast(&c[*s], cand)).fold(f64::INFINITY, py::min);
    let pick = if worst(WHITE) > worst(BLACK) { WHITE } else { BLACK };
    set(c, "on-status", pick);
}

/// One move a guarantee made.
#[derive(Debug, Clone, PartialEq)]
pub struct Adjusted {
    /// The role moved.
    pub role: String,
    /// Its value before.
    pub from: String,
    /// Its value after.
    pub to: String,
    /// Why, in words (Settings shows it).
    pub why: String,
}

impl Adjusted {
    fn new(role: &str, from: &str, to: &str, why: String) -> Adjusted {
        Adjusted { role: role.into(), from: from.into(), to: to.into(), why }
    }
    /// `{"role", "from", "to", "why"}`.
    pub fn to_value(&self) -> Value {
        Value::Dict(
            dict! {"role" => self.role.clone(), "from" => self.from.clone(), "to" => self.to.clone(), "why" => self.why.clone()},
        )
    }
}

fn min_contrast(c: &Colors, cand: &str, surfaces: &[&str]) -> f64 {
    surfaces.iter().map(|s| contrast(cand, &c[*s])).fold(f64::INFINITY, py::min)
}

fn ensure_contrast(
    c: &mut Colors,
    role: &str,
    surfaces: &[&str],
    target: f64,
    adjusted: &mut Vec<Adjusted>,
    why: &str,
) {
    let worst = min_contrast(c, &c[role].clone(), surfaces);
    if worst >= target - 1e-9 {
        return;
    }
    let (l, cc, h) = oklch(&c[role]);
    let ls: Vec<f64> = surfaces.iter().map(|s| oklch(&c[*s]).0).collect();
    let mean = py::sum(&ls) / surfaces.len() as f64;
    let first: f64 = if l >= mean { 1.0 } else { -1.0 };
    let msg = |why: &str| format!("{why} (was {}:1)", py::fmt_f(worst, 2));
    for direction in [first, -first] {
        for step in 1..=100 {
            let ln = l + direction * step as f64;
            if !(*L_FLOOR <= ln && ln <= *L_CEIL) {
                break;
            }
            let cand = in_range(&oklch_hex(ln, cc, h));
            if min_contrast(c, &cand, surfaces) >= target {
                adjusted.push(Adjusted::new(role, &c[role], &cand, msg(why)));
                set(c, role, cand);
                return;
            }
        }
        let edge = if direction > 0.0 { *L_CEIL } else { *L_FLOOR };
        let cand = at_l(&c[role], edge);
        if min_contrast(c, &cand, surfaces) >= target {
            adjusted.push(Adjusted::new(role, &c[role], &cand, msg(why)));
            set(c, role, cand);
            return;
        }
    }
    let v = c[role].clone();
    adjusted.push(Adjusted::new(
        role,
        &v,
        &v,
        format!("{why} \u{2014} could not be reached by moving lightness alone ({}:1)", py::fmt_f(worst, 2)),
    ));
}

fn guarantees(c: &mut Colors, dark: bool, accent: &str, adjusted: &mut Vec<Adjusted>) {
    // 1. surfaces stay apart, as far as the range allows
    for (below, role) in
        [("surface-base", "surface-raised"), ("surface-raised", "surface-overlay"), ("surface-raised", "surface-hover")]
    {
        let (lb, l) = (oklch(&c[below]).0, oklch(&c[role]).0);
        if (l - lb).abs() >= SURFACE_STEP - 0.05 {
            continue;
        }
        let sign = if (l - lb).abs() > 1e-6 {
            if l > lb { 1.0 } else { -1.0 }
        } else if dark {
            1.0
        } else {
            -1.0
        };
        let want = py::max(*L_FLOOR, py::min(*L_CEIL, lb + sign * SURFACE_STEP));
        if (want - lb).abs() <= (l - lb).abs() + 0.05 {
            continue;
        }
        let new = at_l(&c[role], want);
        if new != c[role] {
            adjusted.push(Adjusted::new(
                role,
                &c[role],
                &new,
                format!("at least {} L from {below}", py::fmt_g(SURFACE_STEP)),
            ));
            set(c, role, new);
        }
    }
    // 2. warning never looks like the accent
    let (_, ca, ha) = oklch(accent);
    let (lw, cw, hw) = oklch(&c["warning"]);
    if ca > 0.02 && cw > 0.02 {
        let d = py::fmod(hw - ha + 180.0, 360.0) - 180.0;
        if d.abs() < WARNING_HUE_GAP {
            let toward = py::fmod(RED_HUE - ha + 180.0, 360.0) - 180.0;
            let sign = if toward >= 0.0 { 1.0 } else { -1.0 };
            let new = in_range(&oklch_hex(lw, cw, py::fmod(ha + sign * WARNING_HUE_GAP, 360.0)));
            adjusted.push(Adjusted::new(
                "warning",
                &c["warning"],
                &new,
                format!("hue within {}\u{b0} of the accent; turned toward red", py::fmt_g(WARNING_HUE_GAP)),
            ));
            set(c, "warning", new);
        }
    }
    // 3. text reads on every surface role; pressed carries primary/secondary
    let on_every = format!("{}:1 on every surface", py::fmt_g(CONTRAST_TEXT));
    for role in TEXT_ROLES {
        ensure_contrast(c, role, &RESTING, CONTRAST_TEXT, adjusted, &on_every);
    }
    let on_pressed = format!("{}:1 on surface-pressed", py::fmt_g(CONTRAST_TEXT));
    for role in ["text-primary", "text-secondary"] {
        ensure_contrast(c, role, &["surface-pressed"], CONTRAST_TEXT, adjusted, &on_pressed);
    }
    // 4. control outlines and the focus ring are visible on every surface
    let border = format!("{}:1 on every surface", py::fmt_g(CONTRAST_BORDER));
    for role in ["border-strong", "focus-ring"] {
        ensure_contrast(c, role, &RESTING, CONTRAST_BORDER, adjusted, &border);
    }
}

fn scheme_colors(sc: &Dict, accent: &str) -> (Colors, IndexMap<String, f64>, Vec<Adjusted>) {
    let dark = sfield(sc, "variant") == "dark";
    let (mut c, alpha) = derive_roles(sc, accent);
    let mut ov: Vec<(String, String)> = Vec::new();
    if let Some(o) = sc.get("overrides").and_then(Value::as_dict) {
        for (k, v) in o {
            ov.push((k.clone(), in_range(v.as_str().unwrap_or(""))));
        }
    }
    for (k, v) in &ov {
        if !STATUS_FINISH.contains(&k.as_str()) {
            set(&mut c, k, v.clone());
        }
    }
    let mut adjusted = Vec::new();
    guarantees(&mut c, dark, accent, &mut adjusted);
    if !ov.iter().any(|(k, _)| k == "glass-accent")
        && accent_step(dark, "glass-accent") == accent_step(dark, "accent-text")
    {
        let v = c["accent-text"].clone();
        set(&mut c, "glass-accent", v);
    }
    finish_status(&mut c, dark);
    for k in STATUS_FINISH {
        if let Some((_, v)) = ov.iter().find(|(o, _)| o == k) {
            set(&mut c, k, v.clone());
        }
    }
    (c, alpha, adjusted)
}

// ═══ the token set ═════════════════════════════════════════════════════════
fn scale(px: i64, pct: i64) -> i64 {
    py::round_i((px * pct) as f64 / 100.0)
}

/// One shadow (`x y blur` and the colour at an alpha).
#[derive(Debug, Clone, PartialEq)]
pub struct Shadow {
    /// Offset x.
    pub x: i64,
    /// Offset y.
    pub y: i64,
    /// Blur radius.
    pub blur: i64,
    /// `#rrggbb`.
    pub color: String,
    /// 0..1
    pub alpha: f64,
}

/// One gradient: geometry from the foundations, stops derived.
#[derive(Debug, Clone, PartialEq)]
pub struct Gradient {
    /// `linear` | `radial`
    pub kind: &'static str,
    /// Linear: the CSS angle.
    pub angle: Option<i64>,
    /// Radial: where.
    pub at: Option<&'static str>,
    /// (colour, alpha, position %)
    pub stops: Vec<(String, Num, i64)>,
}

impl Gradient {
    fn to_dict(&self) -> Dict {
        let mut d = dict! {"kind" => self.kind};
        if let Some(a) = self.angle {
            d.insert("angle".into(), Value::Int(a));
        }
        if let Some(at) = self.at {
            d.insert("at".into(), Value::from(at));
        }
        let stops: Vec<Value> = self
            .stops
            .iter()
            .map(|(c, a, p)| Value::List(vec![Value::from(c.as_str()), Value::from(*a), Value::Int(*p)]))
            .collect();
        d.insert("stops".into(), Value::List(stops));
        d
    }
}

/// One type style.
#[derive(Debug, Clone, PartialEq)]
pub struct Style {
    /// `sans` | `mono`
    pub family: &'static str,
    /// px
    pub size: i64,
    /// px
    pub line_height: i64,
    /// 100..900
    pub weight: i64,
    /// em
    pub tracking: Num,
    /// italic
    pub italic: bool,
}

/// The finished token set (Python's `t`).
#[derive(Debug, Clone)]
pub struct Tokens {
    /// What went in: the person's choices, the scheme, the effective accent.
    pub input: Dict,
    /// Every colour role and ramp step (`#rrggbb`).
    pub color: Colors,
    /// The roles that are translucent, with their alpha.
    pub alpha: IndexMap<String, f64>,
    /// Radii and widths.
    pub shape: IndexMap<String, i64>,
    /// Type scale, spacing, controls, icons, panels, the bar.
    pub size: IndexMap<String, i64>,
    /// Text size in percent.
    pub type_scale: i64,
    /// The type styles, in design-system order.
    pub styles: Vec<(&'static str, Style)>,
    /// The motion table.
    pub motion: Dict,
    /// The opacity presets.
    pub opacity: IndexMap<String, Num>,
    /// shadow-none / shadow-sm / shadow-float.
    pub shadow: IndexMap<String, Option<Shadow>>,
    /// The four gradients.
    pub gradient: IndexMap<String, Gradient>,
    /// What the shell and ewe-conf act on (bar alpha, blur …).
    pub surface: Dict,
    /// The bar block.
    pub bar: Dict,
    /// The dock block.
    pub dock: Dict,
    /// corner / density / stroke.
    pub presets: Dict,
    /// The accessibility modes.
    pub accessibility: Dict,
    /// Every move the guarantees made.
    pub adjusted: Vec<Adjusted>,
    /// The accent ramp by step.
    pub brand: Dict,
    /// The neutrals by step.
    pub grey: Dict,
    /// The scheme these came from.
    pub scheme: Dict,
}

impl Tokens {
    /// The `type` block (`sans`, `mono`, `css`, `weight`, `tracking`, `scale`, `styles`).
    pub fn type_value(&self) -> Value {
        let list = |fs: &[&str]| Value::List(fs.iter().map(|f| Value::from(*f)).collect());
        let quoted = |fs: &[&str]| fs.iter().map(|f| format!("\"{f}\"")).collect::<Vec<_>>().join(", ");
        let sans: Vec<&str> = FONT_SANS.iter().chain(FONT_RTL.iter()).copied().collect();
        let mono: Vec<&str> = FONT_MONO.iter().chain(FONT_RTL.iter()).copied().collect();
        let mut weight = Dict::new();
        for (k, v) in FONT_WEIGHT {
            weight.insert(format!("font-weight-{k}"), Value::Int(v));
        }
        let mut tracking = Dict::new();
        for (k, v) in TRACKING {
            tracking.insert(format!("tracking-{k}"), v.into());
        }
        let mut styles = Dict::new();
        for (name, st) in &self.styles {
            styles.insert(
                name.to_string(),
                Value::Dict(dict! {
                    "family" => st.family, "size" => st.size, "lineHeight" => st.line_height,
                    "weight" => st.weight, "tracking" => st.tracking, "italic" => st.italic,
                }),
            );
        }
        Value::Dict(dict! {
            "sans" => list(&FONT_SANS), "mono" => list(&FONT_MONO),
            "css" => dict! {"sans" => format!("{}, sans-serif", quoted(&sans)), "mono" => format!("{}, monospace", quoted(&mono))},
            "weight" => weight, "tracking" => tracking, "scale" => self.type_scale, "styles" => styles,
        })
    }

    /// The weights, by token name.
    pub fn weights(&self) -> Vec<(String, i64)> {
        FONT_WEIGHT.iter().map(|(k, v)| (format!("font-weight-{k}"), *v)).collect()
    }

    /// The tracking values, by token name.
    pub fn tracking(&self) -> Vec<(String, Num)> {
        TRACKING.iter().map(|(k, v)| (format!("tracking-{k}"), *v)).collect()
    }

    /// The CSS font stacks (sans, mono).
    pub fn css_fonts(&self) -> (String, String) {
        let quoted = |fs: Vec<&str>| fs.iter().map(|f| format!("\"{f}\"")).collect::<Vec<_>>().join(", ");
        (
            format!("{}, sans-serif", quoted(FONT_SANS.iter().chain(FONT_RTL.iter()).copied().collect())),
            format!("{}, monospace", quoted(FONT_MONO.iter().chain(FONT_RTL.iter()).copied().collect())),
        )
    }

    /// `color` as a dict of strings.
    pub fn color_value(&self) -> Value {
        Value::Dict(self.color.iter().map(|(k, v)| (k.clone(), Value::from(v.as_str()))).collect())
    }

    /// `alpha` as a dict.
    pub fn alpha_value(&self) -> Value {
        Value::Dict(self.alpha.iter().map(|(k, v)| (k.clone(), Value::Float(*v))).collect())
    }

    /// `shape` as a dict.
    pub fn shape_value(&self) -> Value {
        Value::Dict(self.shape.iter().map(|(k, v)| (k.clone(), Value::Int(*v))).collect())
    }

    /// `size` as a dict.
    pub fn size_value(&self) -> Value {
        Value::Dict(self.size.iter().map(|(k, v)| (k.clone(), Value::Int(*v))).collect())
    }

    /// `opacity` as a dict.
    pub fn opacity_value(&self) -> Value {
        Value::Dict(self.opacity.iter().map(|(k, v)| (k.clone(), Value::from(*v))).collect())
    }

    /// `adjusted` as a list.
    pub fn adjusted_value(&self) -> Value {
        Value::List(self.adjusted.iter().map(Adjusted::to_value).collect())
    }

    /// `gradient` as a dict (without the css).
    pub fn gradient_dicts(&self) -> Vec<(String, Dict)> {
        self.gradient.iter().map(|(k, g)| (k.clone(), g.to_dict())).collect()
    }

    /// An `input` string.
    pub fn input_str(&self, k: &str) -> &str {
        self.input.get(k).and_then(Value::as_str).unwrap_or("")
    }
}

/// The whole token set, derived. This is the only place it is decided.
pub fn tokens(cfg: &Config) -> Tokens {
    let sc = cfg.active_scheme().clone();
    let variant = sfield(&sc, "variant").to_string();
    let dark = variant == "dark";
    let accent = in_range(&cfg.scheme_accent(&sc));
    let (mut color, mut alpha, mut adjusted) = scheme_colors(&sc, &accent);
    let inc = cfg.increase_contrast;
    let red_t = cfg.reduce_transparency;

    // ── accessibility: Increase contrast remaps roles ─────────────────────
    if inc {
        let v = color["border-strong"].clone();
        set(&mut color, "border-subtle", v);
        let v = color["text-secondary"].clone();
        set(&mut color, "text-muted", v);
        let v = color["surface-pressed"].clone();
        set(&mut color, "surface-hover", v);
    }

    // ── Glass: the bar, dock and lock card's roles ─────────────────────────
    let op = cfg.bar_opacity;
    let glass_solid = inc || red_t;
    let opacity = opacity_table();
    let opacity_glass = opacity["opacity-glass"].f();
    let glass_alpha_v = if glass_solid {
        1.0
    } else if op < 100 {
        op as f64 / 100.0
    } else {
        opacity_glass
    };
    let p05 = in_range(pal(&sc, "base05").unwrap_or(""));
    let p07 = in_range(pal(&sc, "base07").unwrap_or(""));
    let tint = if contrast(&p07, &color["surface-base"]) > contrast(&p05, &color["surface-base"]) { p07 } else { p05 };
    let (ga_border, ga_hover, ga_pressed) = glass_alpha(dark);
    let base = color["surface-base"].clone();
    let raised = color["surface-raised"].clone();
    set(&mut color, "glass-base", base);
    set(&mut color, "glass-raised", raised);
    if glass_solid {
        let v = color["border-subtle"].clone();
        set(&mut color, "glass-border", v);
        let v = color["surface-hover"].clone();
        set(&mut color, "glass-hover", v);
        let v = color["surface-pressed"].clone();
        set(&mut color, "glass-pressed", v);
    } else {
        set(&mut color, "glass-border", tint.clone());
        set(&mut color, "glass-hover", tint.clone());
        set(&mut color, "glass-pressed", tint);
        alpha.insert("glass-base".into(), opacity_glass);
        alpha.insert("glass-raised".into(), opacity_glass);
        alpha.insert("glass-border".into(), ga_border);
        alpha.insert("glass-hover".into(), ga_hover);
        alpha.insert("glass-pressed".into(), ga_pressed);
    }
    if !glass_solid && op < 100 {
        // the Glass contrast rule, over the fill composited on white AND black
        let ga0 = opacity_glass;
        let mut backs = Vec::new();
        for k in ["glass-base", "glass-raised"] {
            for w in ["#ffffff", "#000000"] {
                backs.push(color::over(&color[k], ga0, w));
            }
        }
        let direction = if dark { 1.0 } else { -1.0 };
        let worst_of = |cand: &str| backs.iter().map(|b| contrast(cand, b)).fold(f64::INFINITY, py::min);
        for (role, target) in [
            ("text-primary", CONTRAST_TEXT),
            ("text-secondary", CONTRAST_TEXT),
            ("glass-accent", CONTRAST_TEXT),
            ("success", CONTRAST_BORDER),
            ("warning", CONTRAST_BORDER),
            ("danger", CONTRAST_BORDER),
            ("info", CONTRAST_BORDER),
        ] {
            let worst = worst_of(&color[role]);
            if worst >= target - 1e-9 {
                continue;
            }
            let (l, _, _) = oklch(&color[role]);
            for step in 1..=100 {
                let ln = l + direction * step as f64;
                let edge = !(*L_FLOOR <= ln && ln <= *L_CEIL);
                let cand = at_l(&color[role], ln);
                if worst_of(&cand) >= target {
                    adjusted.push(Adjusted::new(
                        role,
                        &color[role],
                        &cand,
                        format!(
                            "{}:1 over glass at {}% (was {}:1)",
                            py::fmt_g(target),
                            GLASS_PRESET,
                            py::fmt_f(worst, 2)
                        ),
                    ));
                    set(&mut color, role, cand);
                    break;
                }
                if edge {
                    break;
                }
            }
        }
        for st in STATUS {
            if adjusted.iter().any(|a| a.role == st && a.why.contains("glass")) {
                let v = status_subtle(&color[st], dark);
                set(&mut color, &format!("{st}-subtle"), v);
            }
        }
    }

    // ── look presets: a remap of a few tokens, never colours or type ───────
    let [slight, secondary, primary, rounded, full] = corner_table(&cfg.corner).unwrap_or([4, 6, 8, 10, 9999]);
    let (ctrl_md, ctrl_lg) = density_table(&cfg.density).unwrap_or((28, 32));
    let (bw1, bw2) = stroke_table(&cfg.stroke).unwrap_or((1, 2));
    let focus_w = if inc { 2 } else { FOCUS_WIDTH };
    let field_bw = (if inc { 2 } else { FIELD_BORDER_WIDTH }).max(bw1);
    let mut shape = IndexMap::new();
    for (k, v) in [
        ("slight", slight),
        ("secondary", secondary),
        ("primary", primary),
        ("rounded", rounded),
        ("fully-rounded", full),
        ("border-width-1", bw1),
        ("border-width-2", bw2),
        ("focus-width", focus_w),
        ("field-border-width", field_bw),
    ] {
        shape.insert(k.to_string(), v);
    }

    // ── sizes, with Text size scaling the type scale ───────────────────────
    let ts = cfg.text_scale;
    let mut step = if bar_step(&cfg.bar_icon_size).is_some() { cfg.bar_icon_size.clone() } else { "normal".into() };
    if ts == 130 {
        let i = BAR_STEPS.iter().position(|s| *s == step).unwrap_or(1);
        step = BAR_STEPS[(i + 1).min(BAR_STEPS.len() - 1)].into();
    }
    let mut size = IndexMap::new();
    for (k, v) in FONT_SIZE {
        size.insert(format!("font-size-{k}"), scale(v, ts));
    }
    for (k, v) in LINE_HEIGHT {
        size.insert(format!("line-height-{k}"), scale(v, ts));
    }
    for (k, v) in SPACING {
        size.insert(format!("space-{k}"), v);
    }
    size.insert("control-sm".into(), scale(sizes("control-sm"), ts));
    size.insert("control-md".into(), scale(ctrl_md, ts));
    size.insert("control-lg".into(), scale(ctrl_lg, ts));
    size.insert("control-xl".into(), scale(sizes("control-xl"), ts));
    size.insert("control-2xl".into(), scale(sizes("control-2xl"), ts));
    for k in [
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
        size.insert(k.into(), sizes(k));
    }
    let pad = size[BAR_PAD];
    size.insert("bar-height".into(), bar_module(bar_step("normal").unwrap().0) + 2 * pad);
    size.insert("bar-height-lg".into(), bar_module(bar_step("large").unwrap().0) + 2 * pad);
    let dock = dict! {"cell" => dict! {"small" => sizes("control-xl"), "medium" => sizes("control-2xl"), "large" => sizes("icon-4xl")}};
    let (b_mod, b_ico) = bar_step(&step).expect("a bar step");
    let bar = dict! {
        "icon_size" => step.clone(), "size" => step.clone(), "height" => bar_module(b_mod) + 2 * pad,
        "module" => bar_module(b_mod), "icon" => size[b_ico], "padding" => pad,
    };

    // ── type ──────────────────────────────────────────────────────────────
    let styles: Vec<(&'static str, Style)> = TYPE_STYLES
        .iter()
        .map(|(name, fam, fs, lh, w, tr, it)| {
            (
                *name,
                Style {
                    family: fam,
                    size: scale(*fs, ts),
                    line_height: scale(*lh, ts),
                    weight: *w,
                    tracking: *tr,
                    italic: *it,
                },
            )
        })
        .collect();

    // ── motion: the table, divided by the speed; Reduce motion = fades ─────
    let sp = cfg.speed;
    let div = |ms: i64| -> Value {
        if sp.f() > 0.0 {
            let q = ms as f64 / sp.f();
            let r = py::round(q);
            if r.abs() < 9.0e15 { Value::Int(r as i64) } else { Value::BigInt(py::float_int_digits(r)) }
        } else {
            Value::Int(0)
        }
    };
    let mut motion = Dict::new();
    for (k, v) in MOTION {
        motion.insert(k.into(), div(v));
    }
    let mut easing = Dict::new();
    for (k, v) in EASING {
        easing.insert(k.into(), Value::from(v));
    }
    motion.insert("easing".into(), Value::Dict(easing));
    motion.insert("speed".into(), sp.into());
    motion.insert("reduceMotion".into(), Value::Bool(cfg.reduce_motion));
    motion.insert("slideOffset".into(), Value::Int(SLIDE_OFFSET));
    if cfg.reduce_motion {
        let fast = motion["durFast"].clone();
        motion.insert("durBase".into(), fast.clone());
        motion.insert("durSlow".into(), fast);
        motion.insert("slideOffset".into(), Value::Int(0));
        if let Some(Value::Dict(e)) = motion.get_mut("easing") {
            e.insert("slow".into(), Value::from("OutCubic"));
        }
    }

    // ── opacity + the surface block ─────────────────────────────────────────
    let app_blur = cfg.app_blur && !red_t;
    let win_t = cfg.window_transparency && !red_t;
    let surface = dict! {
        "bar_alpha" => if op < 100 { glass_alpha_v } else { 1.0 },
        "glass" => op < 100 && !glass_solid,
        "blur" => (BAR_BLUR_MIN..100).contains(&op) && !glass_solid,
        "app_blur" => app_blur,
        "app_alpha" => if app_blur { opacity["opacity-app"].f() } else { 1.0 },
        "inactive_alpha" => if win_t { opacity["opacity-inactive"].f() } else { 1.0 },
        "solid" => glass_solid,
    };

    let mut shadow = IndexMap::new();
    shadow.insert("shadow-none".to_string(), None);
    let ink = if dark { BLACK.to_string() } else { in_range(pal(&sc, "base05").unwrap_or("")) };
    shadow.insert(
        "shadow-sm".to_string(),
        Some(Shadow { x: 0, y: 1, blur: 2, color: ink.clone(), alpha: if dark { 0.40 } else { 0.08 } }),
    );
    shadow.insert(
        "shadow-float".to_string(),
        Some(Shadow { x: 0, y: 2, blur: 6, color: ink, alpha: if dark { 0.35 } else { 0.10 } }),
    );

    let presets =
        dict! {"corner" => cfg.corner.clone(), "density" => cfg.density.clone(), "stroke" => cfg.stroke.clone()};
    let a11y = dict! {
        "reduce_motion" => cfg.reduce_motion, "reduce_transparency" => cfg.reduce_transparency,
        "increase_contrast" => cfg.increase_contrast, "text_scale" => cfg.text_scale,
    };
    let input = dict! {
        "accent" => accent.clone(), "scheme" => cfg.scheme.clone(), "scheme_name" => sfield(&sc, "name"),
        "scheme_slug" => sfield(&sc, "slug"), "variant" => variant.clone(), "corner" => cfg.corner.clone(),
        "density" => cfg.density.clone(), "stroke" => cfg.stroke.clone(), "neutral_tint" => cfg.neutral_tint,
        "bar_opacity" => cfg.bar_opacity, "app_blur" => cfg.app_blur,
        "window_transparency" => cfg.window_transparency, "bar_icon_size" => cfg.bar_icon_size.clone(),
        "reduce_motion" => cfg.reduce_motion, "reduce_transparency" => cfg.reduce_transparency,
        "increase_contrast" => cfg.increase_contrast, "text_scale" => cfg.text_scale, "speed" => sp,
    };
    let gradient = gradients(&color);
    let mut brand = Dict::new();
    for (s, _) in REF_RAMP {
        brand.insert(s.to_string(), Value::from(color[&format!("ewellow-{s}")].as_str()));
    }
    let mut grey = Dict::new();
    for (k, v) in NEUTRAL {
        grey.insert(k.to_string(), Value::from(v));
    }
    let scheme = dict! {
        "slug" => sfield(&sc, "slug"), "name" => sfield(&sc, "name"), "variant" => variant,
        "builtin" => is_builtin(&sc), "accent" => accent,
        "semantic" => sc.get("semantic").cloned().unwrap_or(Value::Bool(true)),
        "palette" => palette(&sc).clone(),
        "overrides" => sc.get("overrides").and_then(Value::as_dict).cloned().unwrap_or_default(),
    };
    Tokens {
        input,
        color,
        alpha,
        shape,
        size,
        type_scale: ts,
        styles,
        motion,
        opacity,
        shadow,
        gradient,
        surface,
        bar,
        dock,
        presets,
        accessibility: a11y,
        adjusted: std::mem::take(&mut adjusted),
        brand,
        grey,
        scheme,
    }
}

fn gradients(c: &Colors) -> IndexMap<String, Gradient> {
    let (fa, fb) = GRADIENT_EWELLOW_MIX;
    let (_, cs, hs) = oklch(&c["accent-subtle"]);
    let lr = oklch(&c["surface-raised"]).0;
    let ember = in_range(&oklch_hex(lr, cs * EMBER_TINT, hs));
    let mut g = IndexMap::new();
    g.insert(
        "gradient-ewellow".to_string(),
        Gradient {
            kind: "linear",
            angle: Some(135),
            at: None,
            stops: vec![
                (in_range(&ok_mix(&c["ewellow-400"], &c["accent"], fa)), Num::Int(1), 0),
                (in_range(&ok_mix(&c["accent"], &c["ewellow-600"], fb)), Num::Int(1), 100),
            ],
        },
    );
    g.insert(
        "gradient-ember".to_string(),
        Gradient {
            kind: "linear",
            angle: Some(160),
            at: None,
            stops: vec![(ember, Num::Int(1), 0), (c["surface-base"].clone(), Num::Int(1), 100)],
        },
    );
    g.insert(
        "gradient-night".to_string(),
        Gradient {
            kind: "linear",
            angle: Some(180),
            at: None,
            stops: vec![(c["surface-raised"].clone(), Num::Int(1), 0), (c["surface-base"].clone(), Num::Int(1), 100)],
        },
    );
    g.insert(
        "gradient-glow".to_string(),
        Gradient {
            kind: "radial",
            angle: None,
            at: Some("50% 0%"),
            stops: vec![(c["accent"].clone(), Num::Float(GLOW_ALPHA), 0), (c["accent"].clone(), Num::Int(0), 60)],
        },
    );
    g
}

/// The Accent picker's swatches, each with the ink its check mark takes.
pub fn accent_presets() -> Value {
    Value::List(
        ACCENT_PRESETS
            .iter()
            .map(|(n, h)| Value::Dict(dict! {"name" => *n, "hex" => *h, "ink" => on_color(h)}))
            .collect(),
    )
}

/// The token set the REPO file is built from: the defaults (never the
/// machine's own knobs), for the named built-in or user scheme. `None` when
/// the slug names no scheme.
pub fn design_tokens(cfg: &Config, slug: Option<&str>) -> Option<Tokens> {
    let mut d = Config::defaults();
    d.schemes = cfg.schemes.clone();
    if let Some(slug) = slug {
        d.find_scheme(slug)?;
        d.scheme = slug.to_string();
    }
    Some(tokens(&d))
}
