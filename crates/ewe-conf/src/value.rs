//! One value of the document — what TOML and JSON can hold, with Python's
//! semantics where the merge and the generators depend on them: tables keep
//! their insertion order, `1 == 1.0 == true`, an empty string is false.

use indexmap::IndexMap;

use crate::py;

/// A table: keys in the order they were written (a Python dict).
pub type Map = IndexMap<String, Value>;

/// One value of `ewe.conf`, or of a JSON document read beside it.
#[derive(Debug, Clone)]
pub enum Value {
    /// JSON `null` (never written to the file: TOML has no null).
    Null,
    /// A boolean.
    Bool(bool),
    /// An integer that fits 64 bits.
    Int(i64),
    /// A JSON integer beyond 64 bits, as its digits (the file cannot hold it).
    BigInt(String),
    /// A float.
    Float(f64),
    /// A string (lone surrogates as [`py::surrogate_char`] stand-ins).
    Str(String),
    /// An array.
    List(Vec<Value>),
    /// A table.
    Table(Map),
    /// A TOML date or time, as written (the file never holds one it wrote).
    Datetime(String),
}

/// An error Python would have raised and not caught: the CLI exits 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fail(pub String);

impl std::fmt::Display for Fail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Fail {}

/// Result of an operation that can fail the way the Python tool crashed.
pub type R<T> = Result<T, Fail>;

impl Value {
    /// A string value.
    pub fn str(s: impl Into<String>) -> Value {
        Value::Str(s.into())
    }

    /// The table, if this is one.
    pub fn as_table(&self) -> Option<&Map> {
        match self {
            Value::Table(t) => Some(t),
            _ => None,
        }
    }

    /// The table, mutably.
    pub fn as_table_mut(&mut self) -> Option<&mut Map> {
        match self {
            Value::Table(t) => Some(t),
            _ => None,
        }
    }

    /// The string, if this is one.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }

    /// The list, if this is one.
    pub fn as_list(&self) -> Option<&Vec<Value>> {
        match self {
            Value::List(l) => Some(l),
            _ => None,
        }
    }

    /// `true` for a table.
    pub fn is_table(&self) -> bool {
        matches!(self, Value::Table(_))
    }

    /// Python's name of the type (for messages).
    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Null => "NoneType",
            Value::Bool(_) => "bool",
            Value::Int(_) | Value::BigInt(_) => "int",
            Value::Float(_) => "float",
            Value::Str(_) => "str",
            Value::List(_) => "list",
            Value::Table(_) => "dict",
            Value::Datetime(_) => "datetime",
        }
    }

    /// `bool(v)`.
    pub fn truthy(&self) -> bool {
        match self {
            Value::Null => false,
            Value::Bool(b) => *b,
            Value::Int(i) => *i != 0,
            Value::BigInt(_) => true,
            Value::Float(f) => *f != 0.0,
            Value::Str(s) => !s.is_empty(),
            Value::List(l) => !l.is_empty(),
            Value::Table(t) => !t.is_empty(),
            Value::Datetime(_) => true,
        }
    }

    /// A number as f64 (bool, int, float), for arithmetic Python would do.
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Bool(b) => Some(*b as i64 as f64),
            Value::Int(i) => Some(*i as f64),
            Value::Float(f) => Some(*f),
            Value::BigInt(d) => d.parse().ok(),
            _ => None,
        }
    }

    /// `str(v)`.
    pub fn py_str(&self) -> String {
        match self {
            Value::Str(s) => s.clone(),
            other => other.py_repr(),
        }
    }

    /// `repr(v)`.
    pub fn py_repr(&self) -> String {
        match self {
            Value::Null => "None".into(),
            Value::Bool(b) => if *b { "True" } else { "False" }.into(),
            Value::Int(i) => i.to_string(),
            Value::BigInt(d) => d.clone(),
            Value::Float(f) => py::float_repr(*f),
            Value::Str(s) => py::str_repr(s),
            Value::List(l) => format!("[{}]", l.iter().map(Value::py_repr).collect::<Vec<_>>().join(", ")),
            Value::Table(t) => format!(
                "{{{}}}",
                t.iter().map(|(k, v)| format!("{}: {}", py::str_repr(k), v.py_repr())).collect::<Vec<_>>().join(", ")
            ),
            Value::Datetime(d) => d.clone(),
        }
    }

    /// `int(v)` as Python computes it (bool, int, truncated float, a decimal
    /// string): `Ok(None)` for a value Python refuses with TypeError or
    /// ValueError, `Err` for one it refuses with OverflowError (∞).
    pub fn py_int(&self) -> R<Option<PyInt>> {
        Ok(match self {
            Value::Bool(b) => Some(PyInt::Small(*b as i64)),
            Value::Int(i) => Some(PyInt::Small(*i)),
            Value::BigInt(_) => Some(PyInt::Big),
            Value::Float(f) => {
                if f.is_nan() {
                    None
                } else if f.is_infinite() {
                    return Err(Fail("OverflowError: cannot convert float infinity to integer".into()));
                } else {
                    let t = f.trunc();
                    if t.abs() < 9.2e18 { Some(PyInt::Small(t as i64)) } else { Some(PyInt::Big) }
                }
            }
            Value::Str(s) => parse_int_str(s),
            _ => None,
        })
    }

    /// `float(v)`: bool, int, float or a string Python's `float()` reads.
    pub fn py_float(&self) -> Option<f64> {
        match self {
            Value::Bool(_) | Value::Int(_) | Value::Float(_) | Value::BigInt(_) => self.as_f64(),
            Value::Str(s) => parse_float_str(s),
            _ => None,
        }
    }
}

/// What `int()` gave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PyInt {
    /// Fits 64 bits.
    Small(i64),
    /// Beyond 64 bits (in range of nothing ewe-conf accepts).
    Big,
}

fn digits_ok(s: &str) -> bool {
    // digits with single underscores between them (Python's int() and float())
    !s.is_empty()
        && !s.starts_with('_')
        && !s.ends_with('_')
        && !s.contains("__")
        && s.chars().all(|c| c.is_ascii_digit() || c == '_')
}

fn parse_int_str(s: &str) -> Option<PyInt> {
    let t = py::strip(s);
    let (neg, body) = match t.strip_prefix('-') {
        Some(b) => (true, b),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    if !digits_ok(body) {
        return None;
    }
    let clean: String = body.chars().filter(|c| *c != '_').collect();
    match clean.parse::<i64>() {
        Ok(v) => Some(PyInt::Small(if neg { -v } else { v })),
        Err(_) => Some(PyInt::Big),
    }
}

/// Python's `float(str)`.
pub fn parse_float_str(s: &str) -> Option<f64> {
    let t = py::strip(s);
    let (sign, body) = match t.strip_prefix('-') {
        Some(b) => (-1.0, b),
        None => (1.0, t.strip_prefix('+').unwrap_or(t)),
    };
    let lower = body.to_ascii_lowercase();
    match lower.as_str() {
        "inf" | "infinity" => return Some(sign * f64::INFINITY),
        "nan" => return Some(f64::NAN),
        _ => {}
    }
    // digits [. digits] [e[+-]digits], underscores only between digits
    let (mant, exp) = match lower.find('e') {
        Some(i) => (&lower[..i], Some(&lower[i + 1..])),
        None => (lower.as_str(), None),
    };
    let (ip, fp) = match mant.split_once('.') {
        Some((a, b)) => (a, Some(b)),
        None => (mant, None),
    };
    let part_ok = |p: &str| p.is_empty() || digits_ok(p);
    if !part_ok(ip) || !fp.is_none_or(part_ok) || (ip.is_empty() && fp.is_none_or(str::is_empty)) {
        return None;
    }
    if let Some(e) = exp {
        let e = e.strip_prefix(['+', '-']).unwrap_or(e);
        if !digits_ok(e) {
            return None;
        }
    }
    let clean: String = lower.chars().filter(|c| *c != '_').collect();
    clean.parse::<f64>().ok().map(|v| sign * v)
}

fn num_eq(a: &Value, b: &Value) -> Option<bool> {
    let as_int = |v: &Value| match v {
        Value::Bool(x) => Some(*x as i64),
        Value::Int(i) => Some(*i),
        _ => None,
    };
    match (a, b) {
        (Value::Float(x), Value::Float(y)) => Some(x == y),
        (Value::Float(f), o) | (o, Value::Float(f)) => {
            let i = as_int(o)?;
            Some(f.fract() == 0.0 && f.abs() < 9.3e18 && *f as i64 == i && (*f as i64) as f64 == *f)
        }
        _ => Some(as_int(a)? == as_int(b)?),
    }
}

/// Python's `==`, deep: tables compare without order, numbers across types.
pub fn py_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Null, Value::Null) => true,
        (Value::Str(x), Value::Str(y)) => x == y,
        (Value::BigInt(x), Value::BigInt(y)) => x == y,
        (Value::Datetime(x), Value::Datetime(y)) => x == y,
        (Value::List(x), Value::List(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| py_eq(p, q)),
        (Value::Table(x), Value::Table(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| py_eq(v, w)))
        }
        _ => num_eq(a, b).unwrap_or(false),
    }
}

/// `==` between two slots that may be absent (Python's `_GONE`).
pub fn opt_eq(a: Option<&Value>, b: Option<&Value>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => py_eq(x, y),
        _ => false,
    }
}

impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        py_eq(self, other)
    }
}

/// A value as a dict key or set member, hashed the way Python hashes it:
/// `1`, `1.0` and `True` are one key.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PyKey {
    /// `None`.
    None,
    /// An integral number (bool, int, integral float).
    Int(i64),
    /// Any other float (its bits).
    Float(u64),
    /// A NaN: never equal to another.
    Nan(usize),
    /// A big integer's digits.
    Big(String),
    /// A string.
    Str(String),
    /// A tuple.
    Tuple(Vec<PyKey>),
}

impl PyKey {
    /// The key of a hashable value; `None` for a list or a table
    /// (unhashable — Python raises TypeError).
    pub fn of(v: &Value) -> Option<PyKey> {
        static NANS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        Some(match v {
            Value::Null => PyKey::None,
            Value::Bool(b) => PyKey::Int(*b as i64),
            Value::Int(i) => PyKey::Int(*i),
            Value::BigInt(d) => PyKey::Big(d.clone()),
            Value::Float(f) if f.is_nan() => PyKey::Nan(NANS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)),
            Value::Float(f) if f.fract() == 0.0 && f.abs() < 9.2e18 => PyKey::Int(*f as i64),
            Value::Float(f) => PyKey::Float(f.to_bits()),
            Value::Str(s) => PyKey::Str(s.clone()),
            Value::Datetime(d) => PyKey::Str(format!("\u{0}datetime:{d}")),
            Value::List(_) | Value::Table(_) => return None,
        })
    }

    /// [`PyKey::of`], or Python's TypeError.
    pub fn need(v: &Value) -> R<PyKey> {
        PyKey::of(v).ok_or_else(|| Fail(format!("TypeError: unhashable type: '{}'", v.type_name())))
    }
}

// ── conversions ─────────────────────────────────────────────────────────────

impl From<toml::Value> for Value {
    fn from(v: toml::Value) -> Value {
        match v {
            toml::Value::String(s) => Value::Str(s),
            toml::Value::Integer(i) => Value::Int(i),
            toml::Value::Float(f) => Value::Float(f),
            toml::Value::Boolean(b) => Value::Bool(b),
            toml::Value::Datetime(d) => Value::Datetime(d.to_string()),
            toml::Value::Array(a) => Value::List(a.into_iter().map(Value::from).collect()),
            toml::Value::Table(t) => Value::Table(table_from_toml(t)),
        }
    }
}

/// A parsed TOML table as a [`Map`], in document order.
pub fn table_from_toml(t: toml::Table) -> Map {
    t.into_iter().map(|(k, v)| (k, Value::from(v))).collect()
}

/// A [`Map`] as a `toml` table, in its order; `None` when a value inside
/// cannot be TOML.
pub fn table_to_toml(m: &Map) -> Option<toml::Table> {
    m.iter().map(|(k, v)| Some((k.clone(), v.to_toml()?))).collect()
}

impl From<&serde_json::Value> for Value {
    fn from(v: &serde_json::Value) -> Value {
        match v {
            serde_json::Value::Null => Value::Null,
            serde_json::Value::Bool(b) => Value::Bool(*b),
            serde_json::Value::Number(n) => {
                if let Some(i) = n.as_i64() {
                    Value::Int(i)
                } else if n.is_u64() {
                    Value::BigInt(n.to_string())
                } else {
                    Value::Float(n.as_f64().unwrap_or(f64::NAN))
                }
            }
            serde_json::Value::String(s) => Value::Str(s.clone()),
            serde_json::Value::Array(a) => Value::List(a.iter().map(Value::from).collect()),
            serde_json::Value::Object(o) => Value::Table(o.iter().map(|(k, v)| (k.clone(), Value::from(v))).collect()),
        }
    }
}

impl Value {
    /// As a `toml` value; `None` for what TOML cannot hold (null, an integer
    /// beyond 64 bits) anywhere inside.
    pub fn to_toml(&self) -> Option<toml::Value> {
        Some(match self {
            Value::Null | Value::BigInt(_) => return None,
            Value::Bool(b) => toml::Value::Boolean(*b),
            Value::Int(i) => toml::Value::Integer(*i),
            Value::Float(f) => toml::Value::Float(*f),
            Value::Str(s) => toml::Value::String(s.clone()),
            Value::Datetime(d) => toml::Value::Datetime(d.parse().ok()?),
            Value::List(l) => toml::Value::Array(l.iter().map(Value::to_toml).collect::<Option<_>>()?),
            Value::Table(t) => toml::Value::Table(table_to_toml(t)?),
        })
    }

    /// As `serde_json` (NaN and ±∞ become null; a big integer its digits'
    /// float).
    pub fn to_serde(&self) -> serde_json::Value {
        match self {
            Value::Null => serde_json::Value::Null,
            Value::Bool(b) => (*b).into(),
            Value::Int(i) => (*i).into(),
            Value::BigInt(d) => {
                d.parse::<f64>().ok().and_then(serde_json::Number::from_f64).map_or(serde_json::Value::Null, Into::into)
            }
            Value::Float(f) => serde_json::Number::from_f64(*f).map_or(serde_json::Value::Null, Into::into),
            Value::Str(s) => s.clone().into(),
            Value::List(l) => serde_json::Value::Array(l.iter().map(Value::to_serde).collect()),
            Value::Table(t) => serde_json::Value::Object(t.iter().map(|(k, v)| (k.clone(), v.to_serde())).collect()),
            Value::Datetime(d) => d.clone().into(),
        }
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
impl From<Map> for Value {
    fn from(m: Map) -> Value {
        Value::Table(m)
    }
}
impl From<Vec<Value>> for Value {
    fn from(l: Vec<Value>) -> Value {
        Value::List(l)
    }
}
impl<T: Into<Value>> From<Option<T>> for Value {
    fn from(o: Option<T>) -> Value {
        o.map_or(Value::Null, Into::into)
    }
}

/// An ordered table literal: `obj![("ok", true), ("error", "x")]`.
#[macro_export]
macro_rules! obj {
    ($(($k:expr, $v:expr)),* $(,)?) => {{
        #[allow(unused_mut)]
        let mut m = $crate::value::Map::new();
        $( m.insert(String::from($k), $crate::value::Value::from($v)); )*
        m
    }};
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn python_equality() {
        assert!(py_eq(&Value::Int(1), &Value::Float(1.0)));
        assert!(py_eq(&Value::Bool(true), &Value::Int(1)));
        assert!(py_eq(&Value::Bool(false), &Value::Float(0.0)));
        assert!(!py_eq(&Value::Int(1), &Value::str("1")));
        assert!(!py_eq(&Value::Float(f64::NAN), &Value::Float(f64::NAN)));
        let a: Map = obj![("x", 1), ("y", "z")];
        let b: Map = obj![("y", "z"), ("x", 1.0)];
        assert!(py_eq(&Value::Table(a), &Value::Table(b)));
        assert_eq!(PyKey::of(&Value::Bool(true)), PyKey::of(&Value::Float(1.0)));
        assert!(PyKey::of(&Value::List(vec![])).is_none());
    }

    #[test]
    fn int_and_float_conversions() {
        assert_eq!(Value::str(" 12 ").py_int().unwrap(), Some(PyInt::Small(12)));
        assert_eq!(Value::str("1_000").py_int().unwrap(), Some(PyInt::Small(1000)));
        assert_eq!(Value::str("12.0").py_int().unwrap(), None);
        assert_eq!(Value::Float(-1.9).py_int().unwrap(), Some(PyInt::Small(-1)));
        assert!(Value::Float(f64::INFINITY).py_int().is_err());
        assert_eq!(Value::Float(f64::NAN).py_int().unwrap(), None);
        assert_eq!(parse_float_str(" 3 "), Some(3.0));
        assert_eq!(parse_float_str("1_0.5"), Some(10.5));
        assert_eq!(parse_float_str(".5"), Some(0.5));
        assert_eq!(parse_float_str("5."), Some(5.0));
        assert_eq!(parse_float_str("."), None);
        assert_eq!(parse_float_str("-Infinity"), Some(f64::NEG_INFINITY));
        assert_eq!(parse_float_str("1e"), None);
    }

    #[test]
    fn repr_and_str() {
        let v =
            Value::List(vec![Value::Table(obj![("combo", "SUPER + T"), ("exec", "kitty")]), Value::Null, true.into()]);
        assert_eq!(v.py_repr(), "[{'combo': 'SUPER + T', 'exec': 'kitty'}, None, True]");
        assert_eq!(Value::Float(1.0).py_str(), "1.0");
        assert_eq!(Value::str("x").py_str(), "x");
    }
}
