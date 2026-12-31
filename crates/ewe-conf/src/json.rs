//! JSON the way Python's `json` module reads and writes it: objects keep
//! their key order (a repeated key keeps its first place and its last
//! value), `NaN`/`Infinity` read and write, integers beyond 64 bits survive,
//! and the output is `json.dumps`'s bytes — `ensure_ascii`, `", "` and
//! `": "` between items, or `indent=2` for the files.

use crate::py;
use crate::value::{Map, Value};

/// `json.loads(text)`: `None` when Python would raise.
pub fn loads(text: &str) -> Option<Value> {
    let mut p = Parser { s: text.as_bytes(), src: text, i: 0 };
    p.ws();
    let v = p.value(0)?;
    p.ws();
    (p.i == p.s.len()).then_some(v)
}

/// `json.loads(bytes)`: UTF-8 (a UTF-8 BOM is refused, like Python).
pub fn loads_bytes(b: &[u8]) -> Option<Value> {
    loads(std::str::from_utf8(b).ok()?)
}

struct Parser<'a> {
    s: &'a [u8],
    src: &'a str,
    i: usize,
}

impl Parser<'_> {
    fn ws(&mut self) {
        while self.i < self.s.len() && matches!(self.s[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }

    fn eat(&mut self, lit: &str) -> bool {
        if self.s[self.i..].starts_with(lit.as_bytes()) {
            self.i += lit.len();
            true
        } else {
            false
        }
    }

    fn value(&mut self, depth: usize) -> Option<Value> {
        if depth > 900 {
            return None;
        }
        match *self.s.get(self.i)? {
            b'{' => {
                self.i += 1;
                let mut m = Map::new();
                self.ws();
                if self.eat("}") {
                    return Some(Value::Table(m));
                }
                loop {
                    self.ws();
                    if self.s.get(self.i) != Some(&b'"') {
                        return None;
                    }
                    let k = self.string()?;
                    self.ws();
                    if !self.eat(":") {
                        return None;
                    }
                    self.ws();
                    let v = self.value(depth + 1)?;
                    m.insert(k, v);
                    self.ws();
                    if self.eat(",") {
                        continue;
                    }
                    if self.eat("}") {
                        return Some(Value::Table(m));
                    }
                    return None;
                }
            }
            b'[' => {
                self.i += 1;
                let mut l = Vec::new();
                self.ws();
                if self.eat("]") {
                    return Some(Value::List(l));
                }
                loop {
                    self.ws();
                    l.push(self.value(depth + 1)?);
                    self.ws();
                    if self.eat(",") {
                        continue;
                    }
                    if self.eat("]") {
                        return Some(Value::List(l));
                    }
                    return None;
                }
            }
            b'"' => self.string().map(Value::Str),
            b'n' if self.eat("null") => Some(Value::Null),
            b't' if self.eat("true") => Some(Value::Bool(true)),
            b'f' if self.eat("false") => Some(Value::Bool(false)),
            b'N' if self.eat("NaN") => Some(Value::Float(f64::NAN)),
            b'I' if self.eat("Infinity") => Some(Value::Float(f64::INFINITY)),
            b'-' if self.s[self.i..].starts_with(b"-Infinity") => {
                self.i += 9;
                Some(Value::Float(f64::NEG_INFINITY))
            }
            b'-' | b'0'..=b'9' => self.number(),
            _ => None,
        }
    }

    fn number(&mut self) -> Option<Value> {
        let start = self.i;
        if self.s[self.i] == b'-' {
            self.i += 1;
        }
        let digits = |p: &mut Self| {
            let a = p.i;
            while p.i < p.s.len() && p.s[p.i].is_ascii_digit() {
                p.i += 1;
            }
            p.i - a
        };
        let int_start = self.i;
        let n = digits(self);
        if n == 0 || (n > 1 && self.s[int_start] == b'0') {
            // Python reads "01" as 0 then fails on the rest
            if n > 1 {
                self.i = int_start + 1;
            } else {
                return None;
            }
        }
        let mut float = false;
        if self.s.get(self.i) == Some(&b'.') && self.s.get(self.i + 1).is_some_and(u8::is_ascii_digit) {
            self.i += 1;
            digits(self);
            float = true;
        }
        if matches!(self.s.get(self.i), Some(b'e' | b'E')) {
            let save = self.i;
            self.i += 1;
            if matches!(self.s.get(self.i), Some(b'+' | b'-')) {
                self.i += 1;
            }
            if digits(self) == 0 {
                self.i = save;
            } else {
                float = true;
            }
        }
        let text = &self.src[start..self.i];
        if float {
            text.parse::<f64>().ok().map(Value::Float)
        } else {
            Some(text.parse::<i64>().map(Value::Int).unwrap_or_else(|_| Value::BigInt(text.to_string())))
        }
    }

    fn hex4(&mut self) -> Option<u32> {
        let h = self.src.get(self.i..self.i + 4)?;
        if !h.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        self.i += 4;
        u32::from_str_radix(h, 16).ok()
    }

    fn string(&mut self) -> Option<String> {
        self.i += 1; // the opening quote
        let mut out = String::new();
        loop {
            let rest = &self.src[self.i..];
            let stop = rest.find(|c: char| c == '"' || c == '\\' || (c as u32) < 0x20)?;
            out.push_str(&rest[..stop]);
            self.i += stop;
            match self.s[self.i] {
                b'"' => {
                    self.i += 1;
                    return Some(out);
                }
                b'\\' => {
                    self.i += 1;
                    let c = *self.s.get(self.i)?;
                    self.i += 1;
                    match c {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\x08'),
                        b'f' => out.push('\x0c'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let u = self.hex4()?;
                            if (0xD800..0xDC00).contains(&u) && self.s[self.i..].starts_with(b"\\u") {
                                let save = self.i;
                                self.i += 2;
                                match self.hex4() {
                                    Some(l) if (0xDC00..0xE000).contains(&l) => {
                                        let c = 0x10000 + ((u - 0xD800) << 10) + (l - 0xDC00);
                                        out.push(char::from_u32(c)?);
                                        continue;
                                    }
                                    _ => self.i = save,
                                }
                            }
                            if (0xD800..0xE000).contains(&u) {
                                out.push(py::surrogate_char(u));
                            } else {
                                out.push(char::from_u32(u)?);
                            }
                        }
                        _ => return None,
                    }
                }
                _ => return None, // a raw control character (strict mode)
            }
        }
    }
}

// ── output ──────────────────────────────────────────────────────────────────

/// A string as `json.dumps` writes it (`ensure_ascii`).
pub fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    escape_into(&mut out, s);
    out.push('"');
    out
}

/// The escapes of [`quote`] without the quotes.
pub fn escape_into(out: &mut String, s: &str) {
    for c in s.chars() {
        escape_char(out, c);
    }
}

/// One character the way `json.dumps(c)[1:-1]` writes it.
pub fn escape_char(out: &mut String, c: char) {
    match c {
        '"' => out.push_str("\\\""),
        '\\' => out.push_str("\\\\"),
        '\n' => out.push_str("\\n"),
        '\r' => out.push_str("\\r"),
        '\t' => out.push_str("\\t"),
        '\x08' => out.push_str("\\b"),
        '\x0c' => out.push_str("\\f"),
        c if (' '..='~').contains(&c) => out.push(c),
        c => {
            let n = py::ord(c);
            if n < 0x10000 {
                out.push_str(&format!("\\u{n:04x}"));
            } else {
                let v = n - 0x10000;
                out.push_str(&format!("\\u{:04x}\\u{:04x}", 0xD800 + (v >> 10), 0xDC00 + (v & 0x3ff)));
            }
        }
    }
}

fn float(f: f64) -> String {
    if f.is_nan() {
        "NaN".into()
    } else if f.is_infinite() {
        if f > 0.0 { "Infinity".into() } else { "-Infinity".into() }
    } else {
        py::float_repr(f)
    }
}

fn scalar(v: &Value) -> Option<String> {
    Some(match v {
        Value::Null => "null".into(),
        Value::Bool(b) => if *b { "true" } else { "false" }.into(),
        Value::Int(i) => i.to_string(),
        Value::BigInt(d) => d.clone(),
        Value::Float(f) => float(*f),
        Value::Str(s) => quote(s),
        // Python cannot serialise a datetime; the TOML text is the next best
        Value::Datetime(d) => quote(d),
        Value::List(_) | Value::Table(_) => return None,
    })
}

/// `json.dumps(v)`.
pub fn dumps(v: &Value) -> String {
    let mut out = String::new();
    compact(&mut out, v);
    out
}

fn compact(out: &mut String, v: &Value) {
    match v {
        Value::List(l) => {
            out.push('[');
            for (i, x) in l.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                compact(out, x);
            }
            out.push(']');
        }
        Value::Table(t) => {
            out.push('{');
            for (i, (k, x)) in t.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                out.push_str(&quote(k));
                out.push_str(": ");
                compact(out, x);
            }
            out.push('}');
        }
        other => out.push_str(&scalar(other).unwrap_or_default()),
    }
}

/// `json.dumps(v, indent=2)` (no trailing newline).
pub fn dumps_indent(v: &Value) -> String {
    dumps_indent_by(v, 2)
}

/// `json.dumps(v, indent=by)` (no trailing newline).
pub fn dumps_indent_by(v: &Value, by: usize) -> String {
    let mut out = String::new();
    indented(&mut out, v, 0, by);
    out
}

fn indented(out: &mut String, v: &Value, level: usize, by: usize) {
    let pad = |out: &mut String, n: usize| {
        out.push('\n');
        out.push_str(&" ".repeat(n * by));
    };
    match v {
        Value::List(l) if !l.is_empty() => {
            out.push('[');
            for (i, x) in l.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                pad(out, level + 1);
                indented(out, x, level + 1, by);
            }
            pad(out, level);
            out.push(']');
        }
        Value::Table(t) if !t.is_empty() => {
            out.push('{');
            for (i, (k, x)) in t.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                pad(out, level + 1);
                out.push_str(&quote(k));
                out.push_str(": ");
                indented(out, x, level + 1, by);
            }
            pad(out, level);
            out.push('}');
        }
        Value::List(_) => out.push_str("[]"),
        Value::Table(_) => out.push_str("{}"),
        other => out.push_str(&scalar(other).unwrap_or_default()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::obj;

    #[test]
    fn reads_like_python() {
        let v = loads(" {\"b\": 1, \"a\": [1.5, true, null, \"\\u00e9\\ud83d\\ude00\"], \"b\": 2} ").unwrap();
        let t = v.as_table().unwrap();
        assert_eq!(t.keys().collect::<Vec<_>>(), vec!["b", "a"]);
        assert!(matches!(t["b"], Value::Int(2)));
        assert_eq!(t["a"].as_list().unwrap()[3].as_str(), Some("é😀"));
        assert!(matches!(loads("NaN"), Some(Value::Float(f)) if f.is_nan()));
        assert!(matches!(loads("123456789012345678901234567890"), Some(Value::BigInt(_))));
        assert!(matches!(loads("1.0"), Some(Value::Float(_))));
        assert!(matches!(loads("-0"), Some(Value::Int(0))));
        for bad in ["", "{", "[1,]", "01", "1.", "\"\t\"", "'x'", "#ff0000", "true x", "\u{feff}1"] {
            assert!(loads(bad).is_none(), "{bad:?}");
        }
        let lone = loads(r#""\ud83d""#).unwrap();
        assert_eq!(lone.as_str().unwrap().chars().count(), 1);
        assert_eq!(quote(lone.as_str().unwrap()), r#""\ud83d""#);
    }

    #[test]
    fn writes_like_python() {
        let v = Value::Table(obj![
            ("a", 1),
            ("b", Value::List(vec![Value::Float(1.0), Value::Float(1e16), Value::Float(f64::NAN)])),
            ("c", Value::Table(Map::new())),
            ("d", "é\u{7f}😀\n"),
        ]);
        assert_eq!(
            dumps(&v),
            "{\"a\": 1, \"b\": [1.0, 1e+16, NaN], \"c\": {}, \"d\": \"\\u00e9\\u007f\\ud83d\\ude00\\n\"}"
        );
        assert_eq!(
            dumps_indent(&v),
            "{\n  \"a\": 1,\n  \"b\": [\n    1.0,\n    1e+16,\n    NaN\n  ],\n  \"c\": {},\n  \"d\": \"\\u00e9\\u007f\\ud83d\\ude00\\n\"\n}"
        );
        assert_eq!(dumps_indent(&Value::List(vec![])), "[]");
    }
}
