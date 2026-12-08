//! Schemes in and out: base16/base24 YAML, Omarchy `colors.toml`,
//! Catppuccin `palette.json`, Gogh YAML, a wallpaper's colours, and the
//! Base24 YAML `export` writes.

use std::process::Command;

use crate::color::{hex_to_lch, lch_mix, lch_to_hex, shift_l};
use crate::engine::{ROLES, hex6, hex6_v, norm_scheme, scheme_keys};
use crate::py::{self, Dict, Value};
use crate::{dict, paths};

/// Enough YAML for scheme files: `key: value` lines, one level of nesting,
/// quotes, comments. Base16/Base24 and Gogh files are exactly this shape.
pub fn mini_yaml(text: &str) -> Dict {
    let mut root = Dict::new();
    // the stack holds paths into `root` (Python holds the dicts themselves)
    let mut stack: Vec<(isize, Option<Vec<String>>)> = vec![(-1, None)];
    for raw in py::splitlines(text) {
        let line: String = if !py::strip(raw).starts_with('#') {
            let cut = raw.split_once(" #").map_or(raw, |(a, _)| a);
            py::rstrip(cut).to_string()
        } else {
            String::new()
        };
        let stripped = py::strip(&line);
        if stripped.is_empty() || stripped.starts_with('#') {
            continue;
        }
        let indent = (line.chars().count() - line.trim_start_matches(' ').chars().count()) as isize;
        let body = py::strip(&line).to_string();
        if body.starts_with("- ") {
            continue;
        }
        let Some((key, val)) = body.split_once(':') else { continue };
        let key = py::strip(key).trim_matches(|c| c == '"' || c == '\'').to_string();
        let mut val = py::strip(val).to_string();
        while stack.len() > 1 && indent <= stack.last().expect("a frame").0 {
            stack.pop();
        }
        let path = stack.last().and_then(|f| f.1.clone()).unwrap_or_default();
        let Some(cur) = dig(&mut root, &path) else { continue };
        if val.is_empty() {
            cur.insert(key.clone(), Value::Dict(Dict::new()));
            let mut p = path.clone();
            p.push(key);
            stack.push((indent, Some(p)));
        } else {
            let n = val.chars().count();
            if (val.starts_with('"') && val.ends_with('"')) || (val.starts_with('\'') && val.ends_with('\'')) {
                val = val.chars().skip(1).take(n.saturating_sub(2)).collect();
            }
            cur.insert(key, Value::Str(val));
        }
    }
    root
}

fn dig<'a>(root: &'a mut Dict, path: &[String]) -> Option<&'a mut Dict> {
    let mut cur = root;
    for k in path {
        cur = cur.get_mut(k)?.as_dict_mut()?;
    }
    Some(cur)
}

fn get_truthy<'a>(d: &'a Dict, k: &str) -> Option<&'a Value> {
    d.get(k).filter(|v| v.truthy())
}

fn from_base16(d: &Dict, src: &str) -> Dict {
    let pal_src = match d.get("palette") {
        Some(Value::Dict(p)) => p,
        _ => d,
    };
    let name = get_truthy(d, "name")
        .or_else(|| get_truthy(d, "scheme"))
        .cloned()
        .unwrap_or_else(|| Value::Str(paths::basename(src).to_string()));
    let mut pal = Dict::new();
    for k in scheme_keys() {
        let v = get_truthy(pal_src, &k).or_else(|| pal_src.get(&k.to_lowercase()));
        if let Some(v) = v
            && v.truthy()
        {
            pal.insert(k, v.clone());
        }
    }
    let mut variant = d.get("variant").cloned().unwrap_or(Value::from(""));
    if !variant.truthy() {
        let b0 = hex6_v(Some(pal.get("base00").unwrap_or(&Value::from("#000")))).unwrap_or_else(|| "#000".into());
        variant = Value::from(if hex_to_lch(&b0).0 > 50.0 { "light" } else { "dark" });
    }
    let g = |k: &str| d.get(k).cloned().unwrap_or(Value::None);
    dict! {
        "name" => name, "author" => d.get("author").cloned().unwrap_or(Value::from("")),
        "variant" => variant, "palette" => pal,
        "slug" => g("slug"), "accent" => g("accent"), "semantic" => g("semantic"), "overrides" => g("overrides"),
    }
}

fn from_omarchy(d: &Dict, src: &str) -> Dict {
    let g = |ks: &[&str]| -> Option<Value> { ks.iter().find_map(|k| get_truthy(d, k).cloned()) };
    let table: [(&str, &[&str]); 24] = [
        ("base00", &["background"]),
        ("base01", &["lighter_background", "background"]),
        ("base02", &["selection", "lighter_background"]),
        ("base03", &["muted"]),
        ("base04", &["dark_foreground", "muted"]),
        ("base05", &["foreground"]),
        ("base06", &["light_foreground", "foreground"]),
        ("base07", &["bright_foreground", "foreground"]),
        ("base08", &["red"]),
        ("base09", &["orange", "yellow"]),
        ("base0A", &["yellow"]),
        ("base0B", &["green"]),
        ("base0C", &["cyan"]),
        ("base0D", &["blue"]),
        ("base0E", &["magenta"]),
        ("base0F", &["brown", "orange"]),
        ("base10", &["dark_background"]),
        ("base11", &["darker_background"]),
        ("base12", &["bright_red"]),
        ("base13", &["bright_yellow"]),
        ("base14", &["bright_green"]),
        ("base15", &["bright_cyan"]),
        ("base16", &["bright_blue"]),
        ("base17", &["bright_magenta"]),
    ];
    let mut pal = Dict::new();
    for (k, ks) in table {
        if let Some(v) = g(ks)
            && v.truthy()
        {
            pal.insert(k.into(), v);
        }
    }
    let dir_name = paths::basename(&paths::dirname(&paths::abspath(src))).to_string();
    dict! {
        "name" => if dir_name.is_empty() { "Omarchy theme".to_string() } else { dir_name },
        "variant" => d.get("mode").cloned().unwrap_or(Value::from("dark")),
        "accent" => g(&["accent"]).unwrap_or(Value::None),
        "palette" => pal,
    }
}

fn from_catppuccin(d: &Dict, flavour: Option<&str>) -> Result<Dict, String> {
    let flavour = flavour.filter(|f| !f.is_empty()).unwrap_or("mocha").to_lowercase();
    let has_colors = |v: Option<&Value>| v.and_then(Value::as_dict).is_some_and(|f| f.contains_key("colors"));
    let Some(fl) = d.get(&flavour).and_then(Value::as_dict).filter(|_| has_colors(d.get(&flavour))) else {
        let have: Vec<&str> = d.keys().filter(|k| has_colors(d.get(*k))).map(String::as_str).collect();
        return Err(format!("no flavour {} in this palette.json (have: {})", py::str_repr(&flavour), have.join(", ")));
    };
    let colors = match fl.get("colors") {
        Some(Value::Dict(c)) => c,
        Some(other) => return Err(format!("'{}' object has no attribute 'items'", other.type_name())),
        None => unreachable!("checked above"),
    };
    let mut c = Dict::new();
    for (k, v) in colors {
        if let Some(h) = v.as_dict().and_then(|x| get_truthy(x, "hex")) {
            c.insert(k.clone(), h.clone());
        }
    }
    let dark = fl.get("dark").is_none_or(Value::truthy);
    let get = |k: &str| c.get(k).cloned().ok_or_else(|| py::str_repr(k));
    let mut pal = Dict::new();
    for (k, src) in [
        ("base00", "base"),
        ("base01", "surface0"),
        ("base02", "surface1"),
        ("base03", "surface2"),
        ("base04", "subtext0"),
        ("base05", "text"),
        ("base06", "subtext1"),
        ("base07", "text"),
        ("base08", "red"),
        ("base09", "peach"),
        ("base0A", "yellow"),
        ("base0B", "green"),
        ("base0C", "teal"),
        ("base0D", "blue"),
        ("base0E", "mauve"),
        ("base0F", "flamingo"),
        ("base10", "mantle"),
        ("base11", "crust"),
        ("base12", "maroon"),
        ("base13", "yellow"),
        ("base14", "green"),
        ("base15", "sky"),
        ("base16", "sapphire"),
        ("base17", "pink"),
    ] {
        pal.insert(k.into(), get(src)?);
    }
    if !dark {
        // Latte: panels are the mantle, wells the crust, the overlay (base07)
        // the base itself — the lightest the flavour has
        for (k, src) in [
            ("base01", "mantle"),
            ("base02", "surface0"),
            ("base03", "surface2"),
            ("base07", "base"),
            ("base10", "crust"),
            ("base11", "crust"),
        ] {
            pal.insert(k.into(), get(src)?);
        }
    }
    Ok(dict! {
        "name" => format!("Catppuccin {}", py::capitalize(&flavour)),
        "variant" => if dark { "dark" } else { "light" },
        "accent" => c.get("blue").cloned().unwrap_or(Value::None),
        "palette" => pal,
    })
}

const NONE_LSTRIP: &str = "'NoneType' object has no attribute 'lstrip'";

fn from_gogh(d: &Dict, src: &str) -> Result<Dict, String> {
    let bg = d.get("background").cloned().unwrap_or(Value::None);
    let fg = d.get("foreground").cloned().unwrap_or(Value::None);
    let c: Vec<Value> = (1..=16).map(|i| d.get(&format!("color_{i:02}")).cloned().unwrap_or(Value::None)).collect();
    if !(bg.truthy() && fg.truthy() && c.iter().all(Value::truthy)) {
        return Err("not a Gogh theme (needs background, foreground, color_01..16)".into());
    }
    let ci = |i: usize| c[i - 1].clone();
    let bgh = hex6_v(Some(&bg));
    let fgh = hex6_v(Some(&fg));
    let light = hex_to_lch(bgh.as_deref().unwrap_or("#000")).0 > 50.0;
    let sgn = if light { 1.0 } else { -1.0 };
    let bgx = bgh.clone().ok_or(NONE_LSTRIP)?;
    let base01 = shift_l(&bgx, -4.0 * sgn);
    let base02 = shift_l(&bgx, -8.0 * sgn);
    let fgx = fgh.clone().ok_or(NONE_LSTRIP)?;
    let base04 = lch_mix(&fgx, &bgx, 0.3);
    let base06 = shift_l(&fgx, 4.0 * -sgn);
    let pal = dict! {
        "base00" => bg, "base01" => base01, "base02" => base02, "base03" => ci(9),
        "base04" => base04, "base05" => fg, "base06" => base06, "base07" => ci(16),
        "base08" => ci(2), "base09" => ci(4), "base0A" => ci(12), "base0B" => ci(3), "base0C" => ci(7),
        "base0D" => ci(5), "base0E" => ci(6), "base0F" => ci(10),
        "base12" => ci(10), "base13" => ci(12), "base14" => ci(11), "base15" => ci(15), "base16" => ci(13), "base17" => ci(14),
    };
    let name = get_truthy(d, "name")
        .cloned()
        .unwrap_or_else(|| Value::Str(paths::splitext(paths::basename(src)).0.to_string()));
    Ok(dict! {"name" => name, "variant" => if light { "light" } else { "dark" }, "palette" => pal})
}

/// A file's text as Python's `open(path, encoding="utf-8").read()` gives it
/// (universal newlines), or the message its exception would print.
pub fn read_text(path: &str) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| paths::os_error(&e, path))?;
    let text = String::from_utf8(bytes).map_err(|e| utf8_error(&e))?;
    Ok(universal_newlines(&text))
}

/// `\r\n` and `\r` read as `\n`.
pub fn universal_newlines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

fn utf8_error(e: &std::string::FromUtf8Error) -> String {
    let u = e.utf8_error();
    let pos = u.valid_up_to();
    let b = e.as_bytes()[pos];
    let reason = match u.error_len() {
        None => "unexpected end of data",
        Some(_) if (0x80..0xc2).contains(&b) || b >= 0xf5 => "invalid start byte",
        Some(_) => "invalid continuation byte",
    };
    format!("'utf-8' codec can't decode byte 0x{b:02x} in position {pos}: {reason}")
}

fn fetch_url(src: &str) -> Result<String, String> {
    let out = Command::new("curl")
        .args(["-fsSL", "--max-time", "20", "--", src])
        .output()
        .map_err(|e| format!("<urlopen error {e}>"))?;
    if !out.status.success() {
        let msg = String::from_utf8_lossy(&out.stderr);
        return Err(format!("<urlopen error {}>", py::strip(&msg)));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// A scheme record from any supported file or URL; the format is sniffed.
pub fn read_scheme_file(src: &str, flavour: Option<&str>) -> Result<Dict, String> {
    let text =
        if src.starts_with("http://") || src.starts_with("https://") { fetch_url(src)? } else { read_text(src)? };
    let stripped = py::lstrip(&text);
    let mut rec = if stripped.starts_with('{') {
        let d = match py::loads(&text)? {
            Value::Dict(d) => d,
            other => return Err(format!("'{}' object has no attribute 'get'", other.type_name())),
        };
        let catppuccin = d.keys().any(|k| d.get(k).and_then(Value::as_dict).is_some_and(|f| f.contains_key("colors")));
        if catppuccin { from_catppuccin(&d, flavour)? } else { from_base16(&d, src) }
    } else if src.ends_with(".toml") || {
        let lines = py::splitlines(stripped);
        let first = lines.first().ok_or_else(|| "list index out of range".to_string())?;
        first.contains('=') && !first.contains(':')
    } {
        let d = crate::toml::parse(&text).map_err(|e| e.msg)?;
        from_omarchy(&d, src)
    } else {
        let d = mini_yaml(&text);
        if d.contains_key("color_01") { from_gogh(&d, src)? } else { from_base16(&d, src) }
    };
    rec.insert("source".into(), Value::from(src));
    norm_scheme(&rec, false).ok_or_else(|| format!("no usable palette in {src} (need base00-base0F or an equivalent)"))
}

/// A scheme as a Base24 YAML file — what `export` prints and `import` reads back.
pub fn scheme_yaml(sc: &Dict) -> String {
    let q = |v: Option<&Value>, d: &str| v.map_or(d.to_string(), Value::py_str).replace('"', "'");
    let s = |k: &str| sc.get(k).map(Value::py_str).unwrap_or_default();
    let mut lines = vec![
        "system: \"base24\"".to_string(),
        format!("name: \"{}\"", q(sc.get("name"), "")),
        format!("author: \"{}\"", q(sc.get("author"), "ewe")),
        format!("slug: \"{}\"", s("slug")),
        format!("variant: \"{}\"", s("variant")),
    ];
    if sc.get("builtin").is_some_and(Value::truthy) {
        lines.push("builtin: true".into());
    }
    if let Some(a) = sc.get("accent").filter(|v| v.truthy()) {
        lines.push(format!("accent: \"{}\"", a.py_str()));
    }
    let semantic = sc.get("semantic").is_none_or(Value::truthy);
    lines.push(format!("semantic: {}", if semantic { "true" } else { "false" }));
    lines.push("palette:".into());
    let pal = sc.get("palette").and_then(Value::as_dict).cloned().unwrap_or_default();
    for k in scheme_keys() {
        if let Some(v) = pal.get(&k) {
            lines.push(format!("  {k}: \"{}\"", v.py_str()));
        }
    }
    if let Some(ov) = sc.get("overrides").and_then(Value::as_dict).filter(|o| !o.is_empty()) {
        lines.push("overrides:".into());
        for k in ROLES {
            if let Some(v) = ov.get(k) {
                lines.push(format!("  {k}: \"{}\"", v.py_str()));
            }
        }
    }
    lines.join("\n") + "\n"
}

// ── the wallpaper: a palette from an image, no daemon ───────────────────────

/// `[(count, '#rrggbb')]` — the image's dominant colours, through ImageMagick
/// (a hard dependency of ewe). Python falls back to Pillow; ewe does not ship
/// Pillow, so the message is the one Python gives without it.
pub fn image_colors(path: &str) -> Result<Vec<(i64, String)>, String> {
    let exe = paths::which("magick").or_else(|| paths::which("convert"));
    let exe_found = exe.is_some();
    if let Some(exe) = exe {
        let out = Command::new(exe)
            .args([
                &format!("{path}[0]"),
                "-resize",
                "96x96!",
                "-depth",
                "8",
                "-colors",
                "32",
                "-format",
                "%c",
                "histogram:info:-",
            ])
            .output();
        if let Ok(out) = out {
            let text = String::from_utf8_lossy(&out.stdout);
            let mut cols = Vec::new();
            for line in py::splitlines(&text) {
                let line = py::strip(line);
                if !line.contains(':') || !line.contains('#') {
                    continue;
                }
                let n = py::strip(line.split_once(':').expect("has ':'").0);
                let h: String = line.split_once('#').expect("has '#'").1.chars().take(6).collect();
                if !n.is_empty()
                    && n.chars().all(|c| c.is_ascii_digit())
                    && let Some(hx) = hex6(&h)
                    && let Ok(count) = n.parse::<i64>()
                {
                    cols.push((count, hx));
                }
            }
            if !cols.is_empty() {
                return Ok(cols);
            }
        }
    }
    if exe_found {
        // ImageMagick could not read it. Python falls back to Pillow here,
        // and Pillow says this about a file it cannot read either.
        return Err(format!("cannot identify image file {}", py::str_repr(path)));
    }
    Err("no image tool \u{2014} install imagemagick".into())
}

/// A dark (or light) scheme from an image's colours.
pub fn scheme_from_image(path: &str, light: bool, name: &str) -> Result<Option<Dict>, String> {
    let cols = image_colors(path)?;
    let total: i64 = cols.iter().map(|(n, _)| n).sum();
    let total = if total == 0 { 1 } else { total };
    // (share, hex, L, C, H)
    let lch: Vec<(f64, String, f64, f64, f64)> = cols
        .iter()
        .map(|(n, h)| {
            let (l, c, hh) = hex_to_lch(h);
            (*n as f64 / total as f64, h.clone(), l, c, hh)
        })
        .collect();
    type Lch = (f64, String, f64, f64, f64);
    let first_max = |xs: &[&Lch], key: &dyn Fn(&Lch) -> f64| {
        let mut best = xs[0];
        let mut bk = key(best);
        for x in &xs[1..] {
            let k = key(x);
            if k > bk {
                best = x;
                bk = k;
            }
        }
        best.clone()
    };
    let all: Vec<&_> = lch.iter().collect();
    let surf = first_max(&all, &|x| x.0 * if x.3 < 40.0 { 1.0 } else { 0.5 });
    let (hue_bg, c_bg) = (surf.4, py::min(surf.3, 10.0));
    let cand: Vec<&_> = lch.iter().filter(|x| x.0 >= 0.01 && 30.0 <= x.2 && x.2 <= 78.0 && x.3 >= 18.0).collect();
    let acc = if cand.is_empty() { first_max(&all, &|x| x.3) } else { first_max(&cand, &|x| x.3 * (0.6 + x.0)) };
    let accent = lch_to_hex(py::max(45.0, py::min(70.0, acc.2)), py::max(30.0, acc.3), acc.4);
    let sgn = if light { 1.0 } else { -1.0 };
    let l0 = if light { 95.0 } else { 13.0 };
    let step = |dl: f64| lch_to_hex(py::max(0.0, py::min(100.0, l0 + dl * sgn)), c_bg, hue_bg);
    let text = |l: f64| lch_to_hex(l, py::min(c_bg, 4.0), hue_bg);
    let tl = if light { [38.0, 12.0, 24.0] } else { [62.0, 92.0, 82.0] };
    let top = if light { step(-4.0) } else { text(96.0) };
    let hue = |l: f64, c: f64, h: f64| lch_to_hex(if light { l - 12.0 } else { l }, c, h);
    let pal = dict! {
        "base11" => step(-4.0), "base10" => step(-2.0), "base00" => step(0.0), "base01" => step(5.0),
        "base02" => step(9.0), "base03" => lch_to_hex(l0 + 28.0 * sgn, py::min(c_bg, 6.0), hue_bg),
        "base04" => text(tl[0]), "base05" => text(tl[1]), "base06" => text(tl[2]), "base07" => top,
        "base08" => hue(62.0, 48.0, 27.0), "base09" => hue(68.0, 55.0, 58.0), "base0A" => hue(78.0, 60.0, 92.0),
        "base0B" => hue(66.0, 45.0, 140.0), "base0C" => hue(70.0, 32.0, 205.0), "base0D" => accent.clone(),
        "base0E" => hue(64.0, 40.0, 320.0), "base0F" => hue(52.0, 30.0, 50.0),
    };
    let rec = dict! {
        "name" => if name.is_empty() { "Wallpaper" } else { name }, "slug" => "wallpaper",
        "variant" => if light { "light" } else { "dark" }, "accent" => accent, "palette" => pal,
        "source" => "wallpaper", "wallpaper" => path,
    };
    Ok(norm_scheme(&rec, false))
}
