//! What the engine needs of Python's semantics, exactly.
//!
//! `ewe-theme` was a Python tool, and its output is the format: a token file is
//! `json.dumps` of a dict, a colour is the result of CPython's own `pow`,
//! `math.hypot` and `sum`, a contrast ratio in a message is `%.2f`. The Rust
//! engine is held byte-identical to it, so this module reproduces those pieces
//! of CPython 3.14 one for one: an insertion-ordered [`Value`] (Python's dict
//! and its int/float distinction), `json.dumps`/`json.loads`, `float.__repr__`,
//! `%g`/`%.Nf`, round-half-even, floored `%`, the compensated `sum()`, the
//! vector `hypot`, and the string methods whose Unicode rules differ from
//! Rust's (`strip`, `splitlines`, `isalnum`).

use std::fmt::Write as _;
use std::hint::black_box;

use indexmap::IndexMap;

/// A Python dict with string keys: insertion order kept, a re-set key keeps
/// its place, a removed one closes the gap (`shift_remove`).
pub type Dict = IndexMap<String, Value>;

/// A Python value as JSON, TOML and the engine use it.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// `None` / `null`.
    None,
    /// `bool`.
    Bool(bool),
    /// `int` inside i64.
    Int(i64),
    /// `int` beyond i64, kept as its decimal digits (JSON never loses them).
    BigInt(String),
    /// `float`.
    Float(f64),
    /// `str`.
    Str(String),
    /// `list`.
    List(Vec<Value>),
    /// `dict`.
    Dict(Dict),
}

impl Value {
    /// `bool(v)`.
    pub fn truthy(&self) -> bool {
        match self {
            Value::None => false,
            Value::Bool(b) => *b,
            Value::Int(i) => *i != 0,
            Value::BigInt(_) => true,
            Value::Float(f) => *f != 0.0,
            Value::Str(s) => !s.is_empty(),
            Value::List(l) => !l.is_empty(),
            Value::Dict(d) => !d.is_empty(),
        }
    }

    /// The string inside, if this is a `str`.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }

    /// The dict inside, if this is a `dict`.
    pub fn as_dict(&self) -> Option<&Dict> {
        match self {
            Value::Dict(d) => Some(d),
            _ => None,
        }
    }

    /// The dict inside, mutably.
    pub fn as_dict_mut(&mut self) -> Option<&mut Dict> {
        match self {
            Value::Dict(d) => Some(d),
            _ => None,
        }
    }

    /// `str(v)`.
    pub fn py_str(&self) -> String {
        match self {
            Value::Str(s) => s.clone(),
            _ => self.py_repr(),
        }
    }

    /// `repr(v)`.
    pub fn py_repr(&self) -> String {
        match self {
            Value::None => "None".into(),
            Value::Bool(true) => "True".into(),
            Value::Bool(false) => "False".into(),
            Value::Int(i) => i.to_string(),
            Value::BigInt(s) => s.clone(),
            Value::Float(f) => float_repr(*f),
            Value::Str(s) => str_repr(s),
            Value::List(l) => {
                let items: Vec<String> = l.iter().map(Value::py_repr).collect();
                format!("[{}]", items.join(", "))
            }
            Value::Dict(d) => {
                let items: Vec<String> = d.iter().map(|(k, v)| format!("{}: {}", str_repr(k), v.py_repr())).collect();
                format!("{{{}}}", items.join(", "))
            }
        }
    }

    /// A Python type name, for the messages Python would print.
    pub fn type_name(&self) -> &'static str {
        match self {
            Value::None => "NoneType",
            Value::Bool(_) => "bool",
            Value::Int(_) | Value::BigInt(_) => "int",
            Value::Float(_) => "float",
            Value::Str(_) => "str",
            Value::List(_) => "list",
            Value::Dict(_) => "dict",
        }
    }
}

impl From<&str> for Value {
    fn from(s: &str) -> Value {
        Value::Str(s.to_string())
    }
}
impl From<String> for Value {
    fn from(s: String) -> Value {
        Value::Str(s)
    }
}
impl From<bool> for Value {
    fn from(b: bool) -> Value {
        Value::Bool(b)
    }
}
impl From<i64> for Value {
    fn from(i: i64) -> Value {
        Value::Int(i)
    }
}
impl From<f64> for Value {
    fn from(f: f64) -> Value {
        Value::Float(f)
    }
}
impl From<Dict> for Value {
    fn from(d: Dict) -> Value {
        Value::Dict(d)
    }
}
impl From<Vec<Value>> for Value {
    fn from(l: Vec<Value>) -> Value {
        Value::List(l)
    }
}

/// Build a [`Dict`] from `key => value` pairs, in order.
#[macro_export]
macro_rules! dict {
    () => { $crate::py::Dict::new() };
    ($($k:expr => $v:expr),+ $(,)?) => {{
        let mut d = $crate::py::Dict::new();
        $( d.insert(::std::string::String::from($k), $crate::py::Value::from($v)); )+
        d
    }};
}

// ═══ numbers ═══════════════════════════════════════════════════════════════

/// `x ** y` for two floats, as CPython's `float_pow` does it: its own special
/// cases, then the platform `pow` on `|x|` (the sign put back for odd integer
/// exponents). `black_box` keeps LLVM from folding a constant exponent into
/// something that is not the libm call.
pub fn pow(iv: f64, iw: f64) -> f64 {
    if iw == 0.0 {
        return 1.0;
    }
    if iv.is_nan() {
        return iv;
    }
    if iw.is_nan() {
        return if iv == 1.0 { 1.0 } else { iw };
    }
    if iw.is_infinite() {
        let a = iv.abs();
        if a == 1.0 {
            return 1.0;
        }
        return if (iw > 0.0) == (a > 1.0) { f64::INFINITY } else { 0.0 };
    }
    if iv.is_infinite() {
        let odd = is_odd_integer(iw);
        if iw > 0.0 {
            return if odd { iv } else { iv.abs() };
        }
        return if odd { 0.0f64.copysign(iv) } else { 0.0 };
    }
    if iv == 0.0 {
        // a negative power of zero is a ZeroDivisionError in Python; the
        // engine never asks for one
        return if is_odd_integer(iw) { iv } else { 0.0 };
    }
    let mut x = iv;
    let mut negate = false;
    if x < 0.0 {
        // a fractional power of a negative number is complex in Python; the
        // engine never asks for one either
        x = -x;
        negate = is_odd_integer(iw);
    }
    if x == 1.0 {
        return if negate { -1.0 } else { 1.0 };
    }
    let r = black_box(x).powf(black_box(iw));
    if negate { -r } else { r }
}

fn is_odd_integer(x: f64) -> bool {
    (x.abs() % 2.0) == 1.0
}

/// `math.hypot(x, y)`: CPython's `vector_norm` (lossless scaling, FMA-exact
/// squares, compensated sum, one differential correction) — not libm's
/// `hypot`, which rounds differently in the last place.
pub fn hypot(x: f64, y: f64) -> f64 {
    let v = [x.abs(), y.abs()];
    let mut max = 0.0f64;
    let mut found_nan = false;
    for &c in &v {
        found_nan |= c.is_nan();
        if c > max {
            max = c;
        }
    }
    vector_norm(&v, max, found_nan)
}

fn vector_norm(vec: &[f64], max: f64, found_nan: bool) -> f64 {
    if max.is_infinite() {
        return max;
    }
    if found_nan {
        return f64::NAN;
    }
    if max == 0.0 || vec.len() <= 1 {
        return max;
    }
    let max_e = frexp_exp(max);
    if max_e < -1023 {
        let scaled: Vec<f64> = vec.iter().map(|c| c / f64::MIN_POSITIVE).collect();
        return f64::MIN_POSITIVE * vector_norm(&scaled, max / f64::MIN_POSITIVE, found_nan);
    }
    let scale = ldexp1(-max_e);
    let mut csum = 1.0f64;
    let mut frac1 = 0.0f64;
    let mut frac2 = 0.0f64;
    for &c in vec {
        let x = c * scale;
        let (pr_hi, pr_lo) = dl_mul(x, x);
        let (sm_hi, sm_lo) = dl_fast_sum(csum, pr_hi);
        csum = sm_hi;
        frac1 += pr_lo;
        frac2 += sm_lo;
    }
    let mut h = (csum - 1.0 + (frac1 + frac2)).sqrt();
    let (pr_hi, pr_lo) = dl_mul(-h, h);
    let (sm_hi, sm_lo) = dl_fast_sum(csum, pr_hi);
    csum = sm_hi;
    frac1 += pr_lo;
    frac2 += sm_lo;
    let x = csum - 1.0 + (frac1 + frac2);
    h += x / (2.0 * h);
    h / scale
}

fn dl_mul(x: f64, y: f64) -> (f64, f64) {
    let z = x * y;
    let zz = x.mul_add(y, -z);
    (z, zz)
}

fn dl_fast_sum(a: f64, b: f64) -> (f64, f64) {
    let x = a + b;
    let y = (a - x) + b;
    (x, y)
}

/// The exponent `frexp` would give: `x = m * 2**e`, `0.5 <= m < 1`.
fn frexp_exp(x: f64) -> i32 {
    let bits = x.to_bits();
    let exp = ((bits >> 52) & 0x7ff) as i32;
    if exp == 0 {
        // subnormal: normalise first
        let y = x * f64::from_bits(0x4350000000000000); // 2**54
        return frexp_exp(y) - 54;
    }
    exp - 1022
}

/// `ldexp(1.0, e)`.
fn ldexp1(e: i32) -> f64 {
    if (-1022..=1023).contains(&e) {
        f64::from_bits(((e + 1023) as u64) << 52)
    } else if (-1074..-1022).contains(&e) {
        f64::from_bits(1u64 << (e + 1074))
    } else if e > 1023 {
        f64::INFINITY
    } else {
        0.0
    }
}

/// `math.degrees(x)`: `x * (180 / pi)` with the constant CPython folds.
pub fn degrees(x: f64) -> f64 {
    const RAD_TO_DEG: f64 = 180.0 / std::f64::consts::PI;
    x * RAD_TO_DEG
}

/// `math.radians(x)`.
pub fn radians(x: f64) -> f64 {
    const DEG_TO_RAD: f64 = std::f64::consts::PI / 180.0;
    x * DEG_TO_RAD
}

/// `math.cos` (libm, never folded).
pub fn cos(x: f64) -> f64 {
    black_box(x).cos()
}

/// `math.sin` (libm, never folded).
pub fn sin(x: f64) -> f64 {
    black_box(x).sin()
}

/// `math.atan2` (libm, never folded; its special cases agree with CPython's).
pub fn atan2(y: f64, x: f64) -> f64 {
    black_box(y).atan2(black_box(x))
}

/// `x % y` for floats: floored, the result takes the divisor's sign, and a
/// zero result is `copysign(0, y)`.
pub fn fmod(x: f64, y: f64) -> f64 {
    let m = x % y;
    if m != 0.0 { if (y < 0.0) != (m < 0.0) { m + y } else { m } } else { 0.0f64.copysign(y) }
}

/// `round(x)` for a float: half to even, as an integer-valued float.
pub fn round(x: f64) -> f64 {
    // Python's round() is an int: never a negative zero
    x.round_ties_even() + 0.0
}

/// `round(x)` as an `int` (the engine's values all fit).
pub fn round_i(x: f64) -> i64 {
    x.round_ties_even() as i64
}

/// `min(a, b)` for floats: the first unless the second is smaller.
pub fn min(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}

/// `max(a, b)` for floats: the first unless the second is larger.
pub fn max(a: f64, b: f64) -> f64 {
    if b > a { b } else { a }
}

/// `sum(xs)` of floats: CPython 3.12+'s Neumaier compensated summation,
/// started from the int 0.
pub fn sum(xs: &[f64]) -> f64 {
    let Some((&first, rest)) = xs.split_first() else { return 0.0 };
    // 0 (int) + first: a float add of 0.0
    let mut f = 0.0 + first;
    let mut c = 0.0f64;
    for &x in rest {
        let t = f + x;
        if f.abs() >= x.abs() {
            c += (f - t) + x;
        } else {
            c += (x - t) + f;
        }
        f = t;
    }
    if c != 0.0 && c.is_finite() {
        f += c;
    }
    f
}

/// `float.__repr__`: the shortest digits that round-trip, fixed between
/// 1e-4 and 1e16, else `1e-05` / `1.5e+16`.
pub fn float_repr(x: f64) -> String {
    if x.is_nan() {
        return "nan".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "inf".into() } else { "-inf".into() };
    }
    // Rust's shortest digits; but where two strings of that length both
    // round-trip (an exact decimal tie), CPython keeps the even one: take
    // the correctly rounded (half-even) string of the same length when it
    // round-trips
    let shortest = format!("{:e}", x.abs());
    let n = shortest.split_once('e').map_or(0, |(m, _)| m.chars().filter(char::is_ascii_digit).count());
    let rounded = format!("{:.*e}", n.saturating_sub(1), x.abs());
    let e = if rounded.parse::<f64>() == Ok(x.abs()) { rounded } else { shortest };
    let (mant, exp) = e.split_once('e').expect("LowerExp has an exponent");
    let exp: i32 = exp.parse().expect("an integer exponent");
    let digits: String = mant.chars().filter(|c| *c != '.').collect();
    let decpt = exp + 1;
    let sign = if x.is_sign_negative() { "-" } else { "" };
    let n = digits.len() as i32;
    if decpt <= -4 || decpt > 16 {
        let mut s = String::from(sign);
        s.push_str(&digits[..1]);
        if n > 1 {
            s.push('.');
            s.push_str(&digits[1..]);
        }
        let e = decpt - 1;
        let _ = write!(s, "e{}{:02}", if e < 0 { '-' } else { '+' }, e.abs());
        s
    } else if decpt <= 0 {
        format!("{sign}0.{}{}", "0".repeat((-decpt) as usize), digits)
    } else if decpt < n {
        format!("{sign}{}.{}", &digits[..decpt as usize], &digits[decpt as usize..])
    } else {
        format!("{sign}{}{}.0", digits, "0".repeat((decpt - n) as usize))
    }
}

/// `"%.Nf" % x`.
pub fn fmt_f(x: f64, prec: usize) -> String {
    if x.is_nan() {
        return "nan".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "inf".into() } else { "-inf".into() };
    }
    format!("{x:.prec$}")
}

/// `"%g" % x` (precision 6).
pub fn fmt_g(x: f64) -> String {
    if x.is_nan() {
        return "nan".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "inf".into() } else { "-inf".into() };
    }
    if x == 0.0 {
        return if x.is_sign_negative() { "-0".into() } else { "0".into() };
    }
    let p = 6usize;
    let e = format!("{:.*e}", p - 1, x);
    let (mant, exp) = e.split_once('e').expect("LowerExp has an exponent");
    let exp: i32 = exp.parse().expect("an integer exponent");
    if exp < -4 || exp >= p as i32 {
        let mant = strip_zeros(mant);
        format!("{}e{}{:02}", mant, if exp < 0 { '-' } else { '+' }, exp.abs())
    } else {
        let decimals = (p as i32 - 1 - exp).max(0) as usize;
        strip_zeros(&format!("{x:.decimals$}"))
    }
}

fn strip_zeros(s: &str) -> String {
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s.to_string() }
}

/// The exact decimal value of an integer-valued float (`int(x)` printed).
pub fn float_int_digits(x: f64) -> String {
    if x.abs() < 9.0e15 {
        return format!("{}", x as i64);
    }
    // exact: mantissa * 2**exp, in base 1e9 limbs
    let bits = x.to_bits();
    let neg = bits >> 63 == 1;
    let exp = ((bits >> 52) & 0x7ff) as i32 - 1075;
    let mant = (bits & ((1u64 << 52) - 1)) | (1u64 << 52);
    let mut limbs: Vec<u64> =
        vec![mant % 1_000_000_000, (mant / 1_000_000_000) % 1_000_000_000, mant / 1_000_000_000_000_000_000];
    for _ in 0..exp.max(0) {
        let mut carry = 0u64;
        for l in limbs.iter_mut() {
            let v = *l * 2 + carry;
            *l = v % 1_000_000_000;
            carry = v / 1_000_000_000;
        }
        if carry > 0 {
            limbs.push(carry);
        }
    }
    while limbs.len() > 1 && *limbs.last().unwrap() == 0 {
        limbs.pop();
    }
    let mut s = String::from(if neg { "-" } else { "" });
    let _ = write!(s, "{}", limbs.last().unwrap());
    for l in limbs.iter().rev().skip(1) {
        let _ = write!(s, "{l:09}");
    }
    s
}

// ═══ strings ═══════════════════════════════════════════════════════════════

/// `str.isspace()` for one character.
pub fn isspace(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// `str.strip()`.
pub fn strip(s: &str) -> &str {
    s.trim_matches(isspace)
}

/// `str.rstrip()`.
pub fn rstrip(s: &str) -> &str {
    s.trim_end_matches(isspace)
}

/// `str.lstrip()`.
pub fn lstrip(s: &str) -> &str {
    s.trim_start_matches(isspace)
}

/// `str.isalnum()` for one character.
pub fn isalnum(c: char) -> bool {
    if !c.is_alphanumeric() {
        return false;
    }
    let u = c as u32;
    crate::py_unicode::NOT_PY_ALNUM
        .binary_search_by(|&(a, b)| {
            if u < a {
                std::cmp::Ordering::Greater
            } else if u > b {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_err()
}

/// `str.splitlines()`.
pub fn splitlines(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut it = s.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        let is_break = matches!(
            c,
            '\n' | '\r' | '\u{0b}' | '\u{0c}' | '\u{1c}' | '\u{1d}' | '\u{1e}' | '\u{85}' | '\u{2028}' | '\u{2029}'
        );
        if is_break {
            out.push(&s[start..i]);
            let mut end = i + c.len_utf8();
            if c == '\r'
                && let Some(&(_, '\n')) = it.peek()
            {
                it.next();
                end += 1;
            }
            start = end;
        }
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

/// `str.capitalize()` (first character upper, the rest lower).
pub fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        None => String::new(),
        Some(c) => {
            let mut out: String = c.to_uppercase().collect();
            out.push_str(&chars.as_str().to_lowercase());
            out
        }
    }
}

/// `repr(str)`: single quotes unless the text has one and no double quote.
pub fn str_repr(s: &str) -> String {
    let quote = if s.contains('\'') && !s.contains('"') { '"' } else { '\'' };
    let mut out = String::with_capacity(s.len() + 2);
    out.push(quote);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                let _ = write!(out, "\\x{:02x}", c as u32);
            }
            c if (c as u32) >= 0x80 && c.is_control() => {
                let u = c as u32;
                if u <= 0xff {
                    let _ = write!(out, "\\x{u:02x}");
                } else if u <= 0xffff {
                    let _ = write!(out, "\\u{u:04x}");
                } else {
                    let _ = write!(out, "\\U{u:08x}");
                }
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

/// `int(v)` for what a TOML/JSON value can hold: `None` when Python raises
/// TypeError or ValueError (the callers' fallback). Floats truncate; strings
/// take surrounding whitespace, a sign and `_` between digits.
pub fn py_int(v: &Value) -> Option<i64> {
    match v {
        Value::Bool(b) => Some(*b as i64),
        Value::Int(i) => Some(*i),
        Value::BigInt(_) => None,
        Value::Float(f) => {
            if f.is_finite() {
                Some(f.trunc() as i64)
            } else {
                None
            }
        }
        Value::Str(s) => parse_py_int(s),
        _ => None,
    }
}

fn parse_py_int(s: &str) -> Option<i64> {
    let t = strip(s);
    let (neg, body) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    if body.is_empty() || body.starts_with('_') || body.ends_with('_') || body.contains("__") {
        return None;
    }
    let digits: String = body.chars().filter(|c| *c != '_').collect();
    if !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let n: i64 = digits.parse().ok()?;
    Some(if neg { -n } else { n })
}

/// `float(v)`: `None` when Python raises TypeError or ValueError.
pub fn py_float(v: &Value) -> Option<f64> {
    match v {
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        Value::Int(i) => Some(*i as f64),
        Value::BigInt(s) => s.parse().ok(),
        Value::Float(f) => Some(*f),
        Value::Str(s) => parse_py_float(s),
        _ => None,
    }
}

fn parse_py_float(s: &str) -> Option<f64> {
    let t = strip(s);
    let lower = t.to_ascii_lowercase();
    let (sign, body) = match lower.as_bytes().first() {
        Some(b'-') => (-1.0, &lower[1..]),
        Some(b'+') => (1.0, &lower[1..]),
        _ => (1.0, lower.as_str()),
    };
    match body {
        "inf" | "infinity" => return Some(sign * f64::INFINITY),
        "nan" => return Some(f64::NAN),
        _ => {}
    }
    // underscores only between digits
    let b = body.as_bytes();
    for (i, &c) in b.iter().enumerate() {
        if c == b'_' {
            let ok = i > 0 && i + 1 < b.len() && b[i - 1].is_ascii_digit() && b[i + 1].is_ascii_digit();
            if !ok {
                return None;
            }
        }
    }
    let clean: String = body.chars().filter(|c| *c != '_').collect();
    if clean.is_empty() || !clean.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | 'e' | '+' | '-')) {
        return None;
    }
    // Rust accepts what Python's float() accepts for this alphabet, except
    // forms like "1e" or "." which both reject
    clean.parse::<f64>().ok().map(|f| sign * f)
}

// ═══ json.dumps ════════════════════════════════════════════════════════════

/// `json.dumps(v)`: `", "` and `": "`, ASCII only.
pub fn dumps(v: &Value) -> String {
    let mut out = String::new();
    dump(v, &mut out, None, 0, ", ", ": ");
    out
}

/// `json.dumps(v, indent=n)`.
pub fn dumps_indent(v: &Value, indent: usize) -> String {
    let mut out = String::new();
    dump(v, &mut out, Some(indent), 0, ",", ": ");
    out
}

/// `json.dumps(v, separators=(",", ":"))`.
pub fn dumps_compact(v: &Value) -> String {
    let mut out = String::new();
    dump(v, &mut out, None, 0, ",", ":");
    out
}

fn dump(v: &Value, out: &mut String, indent: Option<usize>, level: usize, item_sep: &str, key_sep: &str) {
    match v {
        Value::None => out.push_str("null"),
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        Value::Int(i) => {
            let _ = write!(out, "{i}");
        }
        Value::BigInt(s) => out.push_str(s),
        Value::Float(f) => out.push_str(&json_float(*f)),
        Value::Str(s) => json_str(s, out),
        Value::List(l) => {
            if l.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push('[');
            let nl = indent.map(|n| format!("\n{}", " ".repeat(n * (level + 1))));
            if let Some(nl) = &nl {
                out.push_str(nl);
            }
            for (i, x) in l.iter().enumerate() {
                if i > 0 {
                    out.push_str(item_sep);
                    if let Some(nl) = &nl {
                        out.push_str(nl);
                    }
                }
                dump(x, out, indent, level + 1, item_sep, key_sep);
            }
            if let Some(n) = indent {
                out.push('\n');
                out.push_str(&" ".repeat(n * level));
            }
            out.push(']');
        }
        Value::Dict(d) => {
            if d.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push('{');
            let nl = indent.map(|n| format!("\n{}", " ".repeat(n * (level + 1))));
            if let Some(nl) = &nl {
                out.push_str(nl);
            }
            for (i, (k, x)) in d.iter().enumerate() {
                if i > 0 {
                    out.push_str(item_sep);
                    if let Some(nl) = &nl {
                        out.push_str(nl);
                    }
                }
                json_str(k, out);
                out.push_str(key_sep);
                dump(x, out, indent, level + 1, item_sep, key_sep);
            }
            if let Some(n) = indent {
                out.push('\n');
                out.push_str(&" ".repeat(n * level));
            }
            out.push('}');
        }
    }
}

fn json_float(f: f64) -> String {
    if f.is_nan() {
        "NaN".into()
    } else if f.is_infinite() {
        if f > 0.0 { "Infinity".into() } else { "-Infinity".into() }
    } else {
        float_repr(f)
    }
}

/// A JSON string literal with `ensure_ascii` (Python's escaping, lowercase hex).
pub fn json_str(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            ' '..='~' => out.push(c),
            c => {
                let u = c as u32;
                if u > 0xffff {
                    let v = u - 0x10000;
                    let hi = 0xd800 | ((v >> 10) & 0x3ff);
                    let lo = 0xdc00 | (v & 0x3ff);
                    let _ = write!(out, "\\u{hi:04x}\\u{lo:04x}");
                } else {
                    let _ = write!(out, "\\u{u:04x}");
                }
            }
        }
    }
    out.push('"');
}

// ═══ json.loads ════════════════════════════════════════════════════════════

/// `json.loads(text)`: the value, or the message `str(JSONDecodeError)` is.
pub fn loads(text: &str) -> Result<Value, String> {
    let s: Vec<char> = text.chars().collect();
    let err = |msg: &str, pos: usize| -> String {
        let line = s[..pos.min(s.len())].iter().filter(|c| **c == '\n').count() + 1;
        let col = match s[..pos.min(s.len())].iter().rposition(|c| *c == '\n') {
            Some(i) => pos - i,
            None => pos + 1,
        };
        format!("{msg}: line {line} column {col} (char {pos})")
    };
    if s.first() == Some(&'\u{feff}') {
        return Err(err("Unexpected UTF-8 BOM (decode using utf-8-sig)", 0));
    }
    let ws = |mut i: usize| {
        while i < s.len() && matches!(s[i], ' ' | '\t' | '\n' | '\r') {
            i += 1;
        }
        i
    };
    let start = ws(0);
    let mut p = Scanner { s: &s };
    let (v, end) = match p.scan_once(start) {
        Ok(x) => x,
        Err(JsonErr::Stop(pos)) => return Err(err("Expecting value", pos)),
        Err(JsonErr::Msg(m, pos)) => return Err(err(m, pos)),
    };
    let end = ws(end);
    if end != s.len() {
        return Err(err("Extra data", end));
    }
    Ok(v)
}

enum JsonErr {
    Stop(usize),
    Msg(&'static str, usize),
}

struct Scanner<'a> {
    s: &'a [char],
}

impl Scanner<'_> {
    fn ws(&self, mut i: usize) -> usize {
        while i < self.s.len() && matches!(self.s[i], ' ' | '\t' | '\n' | '\r') {
            i += 1;
        }
        i
    }

    fn starts(&self, i: usize, lit: &str) -> bool {
        let lit: Vec<char> = lit.chars().collect();
        i + lit.len() <= self.s.len() && self.s[i..i + lit.len()] == lit[..]
    }

    fn scan_once(&mut self, idx: usize) -> Result<(Value, usize), JsonErr> {
        let s = self.s;
        if idx >= s.len() {
            return Err(JsonErr::Stop(idx));
        }
        match s[idx] {
            '"' => self.scanstring(idx + 1).map(|(t, e)| (Value::Str(t), e)),
            '{' => self.object(idx + 1),
            '[' => self.array(idx + 1),
            'n' if self.starts(idx, "null") => Ok((Value::None, idx + 4)),
            't' if self.starts(idx, "true") => Ok((Value::Bool(true), idx + 4)),
            'f' if self.starts(idx, "false") => Ok((Value::Bool(false), idx + 5)),
            'N' if self.starts(idx, "NaN") => Ok((Value::Float(f64::NAN), idx + 3)),
            'I' if self.starts(idx, "Infinity") => Ok((Value::Float(f64::INFINITY), idx + 8)),
            '-' if self.starts(idx, "-Infinity") => Ok((Value::Float(f64::NEG_INFINITY), idx + 9)),
            _ => self.number(idx),
        }
    }

    fn number(&self, start: usize) -> Result<(Value, usize), JsonErr> {
        let s = self.s;
        let end_idx = s.len() - 1;
        let mut idx = start;
        if s[idx] == '-' {
            idx += 1;
            if idx > end_idx {
                return Err(JsonErr::Stop(start));
            }
        }
        if ('1'..='9').contains(&s[idx]) {
            idx += 1;
            while idx <= end_idx && s[idx].is_ascii_digit() {
                idx += 1;
            }
        } else if s[idx] == '0' {
            idx += 1;
        } else {
            return Err(JsonErr::Stop(start));
        }
        let mut is_float = false;
        if idx < end_idx && s[idx] == '.' && s[idx + 1].is_ascii_digit() {
            is_float = true;
            idx += 2;
            while idx <= end_idx && s[idx].is_ascii_digit() {
                idx += 1;
            }
        }
        if idx < end_idx && (s[idx] == 'e' || s[idx] == 'E') {
            let e_start = idx;
            idx += 1;
            if idx < end_idx && (s[idx] == '-' || s[idx] == '+') {
                idx += 1;
            }
            while idx <= end_idx && s[idx].is_ascii_digit() {
                idx += 1;
            }
            if s[idx - 1].is_ascii_digit() {
                is_float = true;
            } else {
                idx = e_start;
            }
        }
        let text: String = s[start..idx].iter().collect();
        let v = if is_float {
            Value::Float(text.parse().unwrap_or(f64::NAN))
        } else {
            match text.parse::<i64>() {
                Ok(i) => Value::Int(i),
                Err(_) => Value::BigInt(text),
            }
        };
        Ok((v, idx))
    }

    fn scanstring(&self, mut end: usize) -> Result<(String, usize), JsonErr> {
        let s = self.s;
        let len = s.len();
        let begin = end - 1;
        let mut out = String::new();
        loop {
            let mut next = end;
            let mut c = '\0';
            while next < len {
                let d = s[next];
                if d == '"' || d == '\\' {
                    c = d;
                    break;
                }
                if (d as u32) <= 0x1f {
                    return Err(JsonErr::Msg("Invalid control character at", next));
                }
                next += 1;
            }
            if next >= len {
                return Err(JsonErr::Msg("Unterminated string starting at", begin));
            }
            out.extend(&s[end..next]);
            next += 1;
            if c == '"' {
                end = next;
                break;
            }
            if next == len {
                return Err(JsonErr::Msg("Unterminated string starting at", begin));
            }
            let e = s[next];
            if e != 'u' {
                end = next + 1;
                let ch = match e {
                    '"' => '"',
                    '\\' => '\\',
                    '/' => '/',
                    'b' => '\u{08}',
                    'f' => '\u{0c}',
                    'n' => '\n',
                    'r' => '\r',
                    't' => '\t',
                    _ => return Err(JsonErr::Msg("Invalid \\escape", end - 2)),
                };
                out.push(ch);
            } else {
                next += 1;
                end = next + 4;
                if end >= len {
                    return Err(JsonErr::Msg("Invalid \\uXXXX escape", next - 1));
                }
                let mut cu: u32 = 0;
                while next < end {
                    let Some(dg) = s[next].to_digit(16) else {
                        return Err(JsonErr::Msg("Invalid \\uXXXX escape", end - 5));
                    };
                    cu = (cu << 4) | dg;
                    next += 1;
                }
                if (0xd800..=0xdbff).contains(&cu) && end + 6 < len && s[next] == '\\' && s[next + 1] == 'u' {
                    next += 2;
                    let mut c2: u32 = 0;
                    let end2 = end + 6;
                    while next < end2 {
                        let Some(dg) = s[next].to_digit(16) else {
                            return Err(JsonErr::Msg("Invalid \\uXXXX escape", end2 - 5));
                        };
                        c2 = (c2 << 4) | dg;
                        next += 1;
                    }
                    if (0xdc00..=0xdfff).contains(&c2) {
                        cu = 0x10000 + (((cu - 0xd800) << 10) | (c2 - 0xdc00));
                        end = end2;
                    }
                }
                // a lone surrogate (Python keeps it; a Rust string cannot)
                out.push(char::from_u32(cu).unwrap_or('\u{fffd}'));
            }
        }
        Ok((out, end))
    }

    fn object(&mut self, idx: usize) -> Result<(Value, usize), JsonErr> {
        let s = self.s;
        let end_idx = s.len() as isize - 1;
        let mut d = Dict::new();
        let mut idx = self.ws(idx);
        let le = |i: usize| (i as isize) <= end_idx;
        if !le(idx) || s[idx] != '}' {
            loop {
                if !le(idx) || s[idx] != '"' {
                    return Err(JsonErr::Msg("Expecting property name enclosed in double quotes", idx));
                }
                let (key, next) = self.scanstring(idx + 1)?;
                idx = self.ws(next);
                if !le(idx) || s[idx] != ':' {
                    return Err(JsonErr::Msg("Expecting ':' delimiter", idx));
                }
                idx = self.ws(idx + 1);
                let (val, next) = self.scan_once(idx)?;
                d.insert(key, val);
                idx = self.ws(next);
                if le(idx) && s[idx] == '}' {
                    break;
                }
                if !le(idx) || s[idx] != ',' {
                    return Err(JsonErr::Msg("Expecting ',' delimiter", idx));
                }
                let comma = idx;
                idx = self.ws(idx + 1);
                if le(idx) && s[idx] == '}' {
                    return Err(JsonErr::Msg("Illegal trailing comma before end of object", comma));
                }
            }
        }
        Ok((Value::Dict(d), idx + 1))
    }

    fn array(&mut self, idx: usize) -> Result<(Value, usize), JsonErr> {
        let s = self.s;
        let end_idx = s.len() as isize - 1;
        let le = |i: usize| (i as isize) <= end_idx;
        let mut l = Vec::new();
        let mut idx = self.ws(idx);
        if !le(idx) || s[idx] != ']' {
            loop {
                let (val, next) = self.scan_once(idx)?;
                l.push(val);
                idx = self.ws(next);
                if le(idx) && s[idx] == ']' {
                    break;
                }
                if !le(idx) || s[idx] != ',' {
                    return Err(JsonErr::Msg("Expecting ',' delimiter", idx));
                }
                let comma = idx;
                idx = self.ws(idx + 1);
                if le(idx) && s[idx] == ']' {
                    return Err(JsonErr::Msg("Illegal trailing comma before end of array", comma));
                }
            }
        }
        Ok((Value::List(l), idx + 1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn float_repr_matches_python() {
        let cases = [
            (1.0, "1.0"),
            (0.1, "0.1"),
            (1e-5, "1e-05"),
            (1e16, "1e+16"),
            (1e15, "1000000000000000.0"),
            (0.0001, "0.0001"),
            (-0.0, "-0.0"),
            (123.456, "123.456"),
            (1.5e300, "1.5e+300"),
            (0.8, "0.8"),
            (2.0, "2.0"),
        ];
        for (x, want) in cases {
            assert_eq!(float_repr(x), want, "{x}");
        }
    }

    #[test]
    fn fmt_g_matches_python() {
        for (x, want) in [
            (2.0, "2"),
            (4.5, "4.5"),
            (-0.03, "-0.03"),
            (0.06, "0.06"),
            (-0.025, "-0.025"),
            (20.0, "20"),
            (1e-5, "1e-05"),
            (1234567.0, "1.23457e+06"),
            (0.0001, "0.0001"),
        ] {
            assert_eq!(fmt_g(x), want, "{x}");
        }
    }

    #[test]
    fn json_round_trip_keeps_order_and_types() {
        let v = loads(r#"{"b": 1, "a": [1.0, 2, "xé"], "c": {"z": null, "y": true}}"#).unwrap();
        assert_eq!(dumps(&v), r#"{"b": 1, "a": [1.0, 2, "x\u00e9"], "c": {"z": null, "y": true}}"#);
        assert_eq!(
            dumps_indent(&v, 2),
            "{\n  \"b\": 1,\n  \"a\": [\n    1.0,\n    2,\n    \"x\\u00e9\"\n  ],\n  \"c\": {\n    \"z\": null,\n    \"y\": true\n  }\n}"
        );
    }

    #[test]
    fn json_errors_read_like_python() {
        assert_eq!(loads("").unwrap_err(), "Expecting value: line 1 column 1 (char 0)");
        assert_eq!(loads("{\"a\" 1}").unwrap_err(), "Expecting ':' delimiter: line 1 column 6 (char 5)");
        assert_eq!(loads("[1,]").unwrap_err(), "Illegal trailing comma before end of array: line 1 column 3 (char 2)");
        assert_eq!(loads("{} x").unwrap_err(), "Extra data: line 1 column 4 (char 3)");
    }

    #[test]
    fn python_strings() {
        assert_eq!(splitlines("a\r\nb\rc\n"), vec!["a", "b", "c"]);
        assert_eq!(strip("\u{1c} x \t"), "x");
        assert!(!isalnum('\u{345}'));
        assert!(isalnum('é'));
        assert_eq!(str_repr("it's"), "\"it's\"");
        assert_eq!(str_repr("frappe"), "'frappe'");
    }

    #[test]
    fn sum_and_mod_follow_cpython() {
        assert_eq!(sum(&[0.1, 0.2, 0.3]), 0.6);
        assert_eq!(fmod(-30.0, 360.0), 330.0);
        assert_eq!(fmod(0.0, 360.0).to_bits(), 0.0f64.to_bits());
        assert_eq!(round(2.5), 2.0);
        assert_eq!(round(3.5), 4.0);
    }
}
