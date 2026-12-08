//! Colour math, the same operations in the same order as `bin/ewe-theme`.
//!
//! Two spaces: OKLCH for every role derivation ("mixes use OKLCH, so hue
//! stays steady") and CIELAB LCH for the palette importers and the wallpaper
//! extractor, which were tuned in Lab and produce a PALETTE (an input), not
//! roles. Every power, hypot and modulo goes through [`crate::py`], so each
//! result is bit for bit what CPython computes.

use crate::py;

/// `'#rrggbb'` (or `#rgb`) -> its three channels.
pub fn rgb(hexv: &str) -> (i64, i64, i64) {
    let h = hexv.trim_start_matches('#');
    let h: String = if h.chars().count() == 3 { h.chars().flat_map(|c| [c, c]).collect() } else { h.to_string() };
    let p = |i: usize| i64::from_str_radix(h.get(i..i + 2).unwrap_or("00"), 16).unwrap_or(0);
    (p(0), p(2), p(4))
}

/// Three channels (any float, rounded half to even and clamped) -> `#rrggbb`.
pub fn hex(r: f64, g: f64, b: f64) -> String {
    let q = |c: f64| py::round_i(c).clamp(0, 255);
    format!("#{:02x}{:02x}{:02x}", q(r), q(g), q(b))
}

fn lin(c: i64) -> f64 {
    let c = c as f64 / 255.0;
    if c <= 0.04045 { c / 12.92 } else { py::pow((c + 0.055) / 1.055, 2.4) }
}

fn gam(c: f64) -> f64 {
    if c <= 0.0031308 { 12.92 * c } else { 1.055 * py::pow(c, 1.0 / 2.4) - 0.055 }
}

fn cbrt(x: f64) -> f64 {
    py::pow(x.abs(), 1.0 / 3.0).copysign(x)
}

/// `'#rrggbb'` -> (L 0..100, C, h degrees) in OKLCH.
pub fn oklch(hexv: &str) -> (f64, f64, f64) {
    let (r, g, b) = rgb(hexv);
    let (r, g, b) = (lin(r), lin(g), lin(b));
    let l = cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
    let m = cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
    let s = cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
    let ll = 0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s;
    let a = 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s;
    let bb = 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s;
    (ll * 100.0, py::hypot(a, bb), py::fmod(py::degrees(py::atan2(bb, a)), 360.0))
}

fn oklch_rgb(l: f64, c: f64, h: f64) -> (f64, f64, f64) {
    let ll = l / 100.0;
    let a = c * py::cos(py::radians(h));
    let b = c * py::sin(py::radians(h));
    let l3 = py::pow(ll + 0.3963377774 * a + 0.2158037573 * b, 3.0);
    let m3 = py::pow(ll - 0.1055613458 * a - 0.0638541728 * b, 3.0);
    let s3 = py::pow(ll - 0.0894841775 * a - 1.2914855480 * b, 3.0);
    (
        gam(4.0767416621 * l3 - 3.3077115913 * m3 + 0.2309699292 * s3),
        gam(-1.2684380046 * l3 + 2.6097574011 * m3 - 0.3413193965 * s3),
        gam(-0.0041960863 * l3 - 0.7034186147 * m3 + 1.7076147010 * s3),
    )
}

fn fits(t: (f64, f64, f64)) -> bool {
    [t.0, t.1, t.2].iter().all(|c| -0.0005 <= *c && *c <= 1.0005)
}

/// OKLCH -> `#rrggbb`. Holds L and h, drops chroma until sRGB fits.
pub fn oklch_hex(l: f64, c: f64, h: f64) -> String {
    let l = py::max(0.0, py::min(100.0, l));
    let mut c = c;
    if !fits(oklch_rgb(l, c, h)) {
        let (mut lo, mut hi) = (0.0, c);
        for _ in 0..32 {
            let mid = (lo + hi) / 2.0;
            if fits(oklch_rgb(l, mid, h)) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        c = lo;
    }
    let (r, g, b) = oklch_rgb(l, c, h);
    hex(r * 255.0, g * 255.0, b * 255.0)
}

/// `h1` -> `h2` at `f` in OKLCH, hue along the short arc; a grey takes the
/// other's hue so the mix does not swing through an arbitrary angle.
pub fn ok_mix(h1: &str, h2: &str, f: f64) -> String {
    let (l1, c1, mut hh1) = oklch(h1);
    let (l2, c2, mut hh2) = oklch(h2);
    if c1 < 0.005 {
        hh1 = hh2;
    }
    if c2 < 0.005 {
        hh2 = hh1;
    }
    let d = py::fmod(hh2 - hh1 + 180.0, 360.0) - 180.0;
    oklch_hex(l1 + (l2 - l1) * f, c1 + (c2 - c1) * f, py::fmod(hh1 + d * f, 360.0))
}

/// `hexv` moved `dl` in OKLCH lightness.
pub fn ok_shift(hexv: &str, dl: f64) -> String {
    let (l, c, h) = oklch(hexv);
    oklch_hex(l + dl, c, h)
}

/// `hexv` moved `dl` in lightness toward `target`, keeping its own hue and chroma.
pub fn ok_toward(hexv: &str, target: &str, dl: f64) -> String {
    let (l, c, h) = oklch(hexv);
    let lt = oklch(target).0;
    oklch_hex(l + if lt >= l { dl } else { -dl }, c, h)
}

// ── CIELAB LCH: the importers' and the wallpaper extractor's space ─────────
const XN: f64 = 0.95047;
const YN: f64 = 1.0;
const ZN: f64 = 1.08883;

/// `'#rrggbb'` -> (L, C, H) in CIELAB LCH.
pub fn hex_to_lch(h: &str) -> (f64, f64, f64) {
    let (r, g, b) = rgb(h);
    let (r, g, b) = (lin(r), lin(g), lin(b));
    let x = 0.4124564 * r + 0.3575761 * g + 0.1804375 * b;
    let y = 0.2126729 * r + 0.7151522 * g + 0.0721750 * b;
    let z = 0.0193339 * r + 0.1191920 * g + 0.9503041 * b;
    let f = |t: f64| if t > 216.0 / 24389.0 { py::pow(t, 1.0 / 3.0) } else { (24389.0 / 27.0 * t + 16.0) / 116.0 };
    let (fx, fy, fz) = (f(x / XN), f(y / YN), f(z / ZN));
    let (l, a, bb) = (116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz));
    (l, py::hypot(a, bb), py::fmod(py::degrees(py::atan2(bb, a)), 360.0))
}

fn lch_to_rgb(l: f64, c: f64, h: f64) -> (f64, f64, f64) {
    let a = c * py::cos(py::radians(h));
    let b = c * py::sin(py::radians(h));
    let fy = (l + 16.0) / 116.0;
    let (fx, fz) = (fy + a / 500.0, fy - b / 200.0);
    let g = |t: f64| {
        if py::pow(t, 3.0) > 216.0 / 24389.0 { py::pow(t, 3.0) } else { (116.0 * t - 16.0) / (24389.0 / 27.0) }
    };
    let x = g(fx) * XN;
    let y = (if l > 8.0 { py::pow((l + 16.0) / 116.0, 3.0) } else { l / (24389.0 / 27.0) }) * YN;
    let z = g(fz) * ZN;
    (
        gam(3.2404542 * x - 1.5371385 * y - 0.4985314 * z),
        gam(-0.9692660 * x + 1.8760108 * y + 0.0415560 * z),
        gam(0.0556434 * x - 0.2040259 * y + 1.0572252 * z),
    )
}

/// CIELAB LCH -> `#rrggbb`, chroma dropped until it fits.
pub fn lch_to_hex(l: f64, c: f64, h: f64) -> String {
    let mut c = c;
    if !fits(lch_to_rgb(l, c, h)) {
        let (mut lo, mut hi) = (0.0, c);
        for _ in 0..32 {
            let mid = (lo + hi) / 2.0;
            if fits(lch_to_rgb(l, mid, h)) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        c = lo;
    }
    let (r, g, b) = lch_to_rgb(l, c, h);
    hex(r * 255.0, g * 255.0, b * 255.0)
}

/// A CIELAB LCH mix (the importers').
pub fn lch_mix(h1: &str, h2: &str, f: f64) -> String {
    let (l1, c1, mut hh1) = hex_to_lch(h1);
    let (l2, c2, mut hh2) = hex_to_lch(h2);
    if c1 < 2.0 {
        hh1 = hh2;
    }
    if c2 < 2.0 {
        hh2 = hh1;
    }
    let d = py::fmod(hh2 - hh1 + 180.0, 360.0) - 180.0;
    lch_to_hex(l1 + (l2 - l1) * f, c1 + (c2 - c1) * f, py::fmod(hh1 + d * f, 360.0))
}

/// A CIELAB lightness shift, clamped to 0..100.
pub fn shift_l(h: &str, dl: f64) -> String {
    let (l, c, hh) = hex_to_lch(h);
    lch_to_hex(py::max(0.0, py::min(100.0, l + dl)), c, hh)
}

// ── WCAG contrast ──────────────────────────────────────────────────────────

/// WCAG relative luminance.
pub fn luminance(hexv: &str) -> f64 {
    let (r, g, b) = rgb(hexv);
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
}

/// WCAG contrast ratio.
pub fn contrast(a: &str, b: &str) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = (py::max(la, lb), py::min(la, lb));
    (hi + 0.05) / (lo + 0.05)
}

/// `fg` at `alpha` composited over `bg` (sRGB, as the compositor does).
pub fn over(fg: &str, alpha: f64, bg: &str) -> String {
    let (f, b) = (rgb(fg), rgb(bg));
    let mix = |x: i64, y: i64| x as f64 * alpha + y as f64 * (1.0 - alpha);
    hex(mix(f.0, b.0), mix(f.1, b.1), mix(f.2, b.2))
}
