//! ewe.conf and Omarchy `colors.toml`, read exactly as Python's `tomllib`
//! (CPython 3.14, TOML 1.0) reads them: a port of `tomllib/_parser.py` and
//! `_re.py` — the same documents accepted, the same values (insertion order
//! kept), and the same error messages at the same positions, which `scheme
//! import` prints. Dates and times come back as the strings Python's `str()`
//! gives them (the engine never needs them as dates).

use std::collections::{HashMap, HashSet};

use crate::py::{self, Dict, Value};

/// A parse failure: `msg` is what `str(TOMLDecodeError)` prints; `decode` is
/// false for the few errors Python raises as something else.
#[derive(Debug, Clone, PartialEq)]
pub struct TomlError {
    /// The message.
    pub msg: String,
    /// A `TOMLDecodeError` (true) or another exception (false).
    pub decode: bool,
}

impl std::fmt::Display for TomlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.msg)
    }
}

type Key = Vec<String>;
type R<T> = Result<T, TomlError>;

const MAX_KEY_PARTS: usize = 1000;

fn is_ctrl(c: char) -> bool {
    (c as u32) < 32 || c as u32 == 127
}
fn illegal_basic(c: char) -> bool {
    is_ctrl(c) && c != '\t'
}
fn illegal_multiline(c: char) -> bool {
    is_ctrl(c) && c != '\t' && c != '\n'
}
fn bare_key(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-' || c == '_'
}

/// `tuple.__repr__` of a key: `('a', 'b')`, `('a',)`, `()`.
fn key_repr(k: &[String]) -> String {
    let parts: Vec<String> = k.iter().map(|p| py::str_repr(p)).collect();
    if parts.len() == 1 { format!("({},)", parts[0]) } else { format!("({})", parts.join(", ")) }
}

struct Src {
    s: Vec<char>,
}

impl Src {
    fn at(&self, pos: usize) -> Option<char> {
        self.s.get(pos).copied()
    }
    fn starts(&self, pos: usize, lit: &str) -> bool {
        let mut i = pos;
        for c in lit.chars() {
            if self.at(i) != Some(c) {
                return false;
            }
            i += 1;
        }
        true
    }
    fn slice(&self, a: usize, b: usize) -> String {
        let b = b.min(self.s.len());
        if a >= b { String::new() } else { self.s[a..b].iter().collect() }
    }
    fn err(&self, msg: impl Into<String>, pos: usize) -> TomlError {
        let msg = msg.into();
        let upto = pos.min(self.s.len());
        let lineno = self.s[..upto].iter().filter(|c| **c == '\n').count() + 1;
        let colno = if lineno == 1 {
            pos + 1
        } else {
            pos - self.s[..upto].iter().rposition(|c| *c == '\n').expect("a newline before pos")
        };
        let coord =
            if pos >= self.s.len() { "end of document".to_string() } else { format!("line {lineno}, column {colno}") };
        TomlError { msg: format!("{msg} (at {coord})"), decode: true }
    }
    fn skip(&self, mut pos: usize, f: impl Fn(char) -> bool) -> usize {
        while self.at(pos).is_some_and(&f) {
            pos += 1;
        }
        pos
    }
    fn skip_ws(&self, pos: usize) -> usize {
        self.skip(pos, |c| c == ' ' || c == '\t')
    }
    fn skip_ws_nl(&self, pos: usize) -> usize {
        self.skip(pos, |c| c == ' ' || c == '\t' || c == '\n')
    }
    fn index(&self, needle: &str, from: usize) -> Option<usize> {
        let n: Vec<char> = needle.chars().collect();
        if n.len() > self.s.len() {
            return None;
        }
        (from..=self.s.len() - n.len()).find(|&i| self.s[i..i + n.len()] == n[..])
    }
    fn skip_until(&self, pos: usize, expect: &str, error_on: fn(char) -> bool, error_on_eof: bool) -> R<usize> {
        let new_pos = match self.index(expect, pos) {
            Some(p) => p,
            None => {
                if error_on_eof {
                    return Err(self.err(format!("Expected {}", py::str_repr(expect)), self.s.len()));
                }
                self.s.len()
            }
        };
        if let Some(i) = (pos..new_pos).find(|&i| error_on(self.s[i])) {
            return Err(self.err(format!("Found invalid character {}", py::str_repr(&self.s[i].to_string())), i));
        }
        Ok(new_pos)
    }
    fn skip_comment(&self, pos: usize) -> R<usize> {
        if self.at(pos) == Some('#') {
            return self.skip_until(pos + 1, "\n", illegal_basic, false);
        }
        Ok(pos)
    }
    fn skip_comments_and_array_ws(&self, mut pos: usize) -> R<usize> {
        loop {
            let before = pos;
            pos = self.skip_ws_nl(pos);
            pos = self.skip_comment(pos)?;
            if pos == before {
                return Ok(pos);
            }
        }
    }
}

// ── flags ──────────────────────────────────────────────────────────────────
const FROZEN: u8 = 0;
const EXPLICIT_NEST: u8 = 1;

#[derive(Default)]
struct FlagNode {
    flags: HashSet<u8>,
    rflags: HashSet<u8>,
    nested: HashMap<String, FlagNode>,
}

#[derive(Default)]
struct Flags {
    root: HashMap<String, FlagNode>,
    pending: Vec<(Key, u8)>,
}

impl Flags {
    fn add_pending(&mut self, key: Key, flag: u8) {
        if !self.pending.iter().any(|(k, f)| *k == key && *f == flag) {
            self.pending.push((key, flag));
        }
    }
    fn finalize_pending(&mut self) {
        for (k, f) in std::mem::take(&mut self.pending) {
            self.set(&k, f, false);
        }
    }
    fn unset_all(&mut self, key: &[String]) {
        let mut cont = &mut self.root;
        for k in &key[..key.len() - 1] {
            match cont.get_mut(k) {
                Some(n) => cont = &mut n.nested,
                None => return,
            }
        }
        cont.remove(&key[key.len() - 1]);
    }
    fn set(&mut self, key: &[String], flag: u8, recursive: bool) {
        let mut cont = &mut self.root;
        for k in &key[..key.len() - 1] {
            cont = &mut cont.entry(k.clone()).or_default().nested;
        }
        let node = cont.entry(key[key.len() - 1].clone()).or_default();
        if recursive {
            node.rflags.insert(flag);
        } else {
            node.flags.insert(flag);
        }
    }
    fn is(&self, key: &[String], flag: u8) -> bool {
        if key.is_empty() {
            return false;
        }
        let mut cont = &self.root;
        for k in &key[..key.len() - 1] {
            let Some(inner) = cont.get(k) else { return false };
            if inner.rflags.contains(&flag) {
                return true;
            }
            cont = &inner.nested;
        }
        match cont.get(&key[key.len() - 1]) {
            Some(n) => n.flags.contains(&flag) || n.rflags.contains(&flag),
            None => false,
        }
    }
}

// ── the nested output ──────────────────────────────────────────────────────
/// `get_or_create_nest`: `None` is Python's KeyError.
fn nest<'a>(root: &'a mut Dict, key: &[String], access_lists: bool) -> Option<&'a mut Dict> {
    let mut cont: &mut Dict = root;
    for k in key {
        if !cont.contains_key(k) {
            cont.insert(k.clone(), Value::Dict(Dict::new()));
        }
        let mut v = cont.get_mut(k).expect("just made");
        if access_lists && let Value::List(l) = v {
            v = l.last_mut()?;
        }
        cont = v.as_dict_mut()?;
    }
    Some(cont)
}

fn append_nest_to_list(root: &mut Dict, key: &[String]) -> Option<()> {
    let cont = nest(root, &key[..key.len() - 1], true)?;
    let last = &key[key.len() - 1];
    match cont.get_mut(last) {
        Some(Value::List(l)) => l.push(Value::Dict(Dict::new())),
        Some(_) => return None,
        None => {
            cont.insert(last.clone(), Value::List(vec![Value::Dict(Dict::new())]));
        }
    }
    Some(())
}

/// Parse a TOML document into an ordered dict.
pub fn parse(text: &str) -> Result<Dict, TomlError> {
    let src = Src { s: text.replace("\r\n", "\n").chars().collect() };
    let mut data = Dict::new();
    let mut flags = Flags::default();
    let mut header: Key = Vec::new();
    let mut pos = 0usize;
    loop {
        pos = src.skip_ws(pos);
        let Some(c) = src.at(pos) else { break };
        if c == '\n' {
            pos += 1;
            continue;
        }
        if bare_key(c) || c == '"' || c == '\'' {
            pos = key_value_rule(&src, pos, &mut data, &mut flags, &header)?;
            pos = src.skip_ws(pos);
        } else if c == '[' {
            flags.finalize_pending();
            let r = if src.at(pos + 1) == Some('[') {
                create_list_rule(&src, pos, &mut data, &mut flags)?
            } else {
                create_dict_rule(&src, pos, &mut data, &mut flags)?
            };
            pos = r.0;
            header = r.1;
            pos = src.skip_ws(pos);
        } else if c != '#' {
            return Err(src.err("Invalid statement", pos));
        }
        pos = src.skip_comment(pos)?;
        let Some(c) = src.at(pos) else { break };
        if c != '\n' {
            return Err(src.err("Expected newline or end of document after a statement", pos));
        }
        pos += 1;
    }
    Ok(data)
}

fn create_dict_rule(src: &Src, pos: usize, data: &mut Dict, flags: &mut Flags) -> R<(usize, Key)> {
    let pos = src.skip_ws(pos + 1);
    let (pos, key) = parse_key(src, pos)?;
    if flags.is(&key, EXPLICIT_NEST) || flags.is(&key, FROZEN) {
        return Err(src.err(format!("Cannot declare {} twice", key_repr(&key)), pos));
    }
    flags.set(&key, EXPLICIT_NEST, false);
    if nest(data, &key, true).is_none() {
        return Err(src.err("Cannot overwrite a value", pos));
    }
    if !src.starts(pos, "]") {
        return Err(src.err("Expected ']' at the end of a table declaration", pos));
    }
    Ok((pos + 1, key))
}

fn create_list_rule(src: &Src, pos: usize, data: &mut Dict, flags: &mut Flags) -> R<(usize, Key)> {
    let pos = src.skip_ws(pos + 2);
    let (pos, key) = parse_key(src, pos)?;
    if flags.is(&key, FROZEN) {
        return Err(src.err(format!("Cannot mutate immutable namespace {}", key_repr(&key)), pos));
    }
    flags.unset_all(&key);
    flags.set(&key, EXPLICIT_NEST, false);
    if append_nest_to_list(data, &key).is_none() {
        return Err(src.err("Cannot overwrite a value", pos));
    }
    if !src.starts(pos, "]]") {
        return Err(src.err("Expected ']]' at the end of an array declaration", pos));
    }
    Ok((pos + 2, key))
}

fn key_value_rule(src: &Src, pos: usize, data: &mut Dict, flags: &mut Flags, header: &[String]) -> R<usize> {
    let (pos, key, value) = parse_key_value_pair(src, pos)?;
    let (key_parent, key_stem) = (&key[..key.len() - 1], &key[key.len() - 1]);
    let abs_parent: Key = header.iter().chain(key_parent.iter()).cloned().collect();
    for i in 1..key.len() {
        let cont_key: Key = header.iter().chain(key[..i].iter()).cloned().collect();
        if flags.is(&cont_key, EXPLICIT_NEST) {
            return Err(src.err(format!("Cannot redefine namespace {}", key_repr(&cont_key)), pos));
        }
        flags.add_pending(cont_key, EXPLICIT_NEST);
    }
    if flags.is(&abs_parent, FROZEN) {
        return Err(src.err(format!("Cannot mutate immutable namespace {}", key_repr(&abs_parent)), pos));
    }
    let Some(n) = nest(data, &abs_parent, true) else {
        return Err(src.err("Cannot overwrite a value", pos));
    };
    if n.contains_key(key_stem) {
        return Err(src.err("Cannot overwrite a value", pos));
    }
    let container = matches!(value, Value::Dict(_) | Value::List(_));
    n.insert(key_stem.clone(), value);
    if container {
        let full: Key = header.iter().chain(key.iter()).cloned().collect();
        flags.set(&full, FROZEN, true);
    }
    Ok(pos)
}

fn parse_key_value_pair(src: &Src, pos: usize) -> R<(usize, Key, Value)> {
    let (pos, key) = parse_key(src, pos)?;
    if src.at(pos) != Some('=') {
        return Err(src.err("Expected '=' after a key in a key/value pair", pos));
    }
    let pos = src.skip_ws(pos + 1);
    let (pos, value) = parse_value(src, pos)?;
    Ok((pos, key, value))
}

fn parse_key(src: &Src, pos: usize) -> R<(usize, Key)> {
    let (mut pos, part) = parse_key_part(src, pos)?;
    let mut key = vec![part];
    pos = src.skip_ws(pos);
    loop {
        if src.at(pos) != Some('.') {
            return Ok((pos, key));
        }
        pos = src.skip_ws(pos + 1);
        let (p, part) = parse_key_part(src, pos)?;
        pos = p;
        key.push(part);
        if key.len() > MAX_KEY_PARTS {
            return Err(TomlError {
                msg: format!("TOML key has more than the allowed {MAX_KEY_PARTS} parts"),
                decode: false,
            });
        }
        pos = src.skip_ws(pos);
    }
}

fn parse_key_part(src: &Src, pos: usize) -> R<(usize, String)> {
    match src.at(pos) {
        Some(c) if bare_key(c) => {
            let end = src.skip(pos, bare_key);
            Ok((end, src.slice(pos, end)))
        }
        Some('\'') => parse_literal_str(src, pos),
        Some('"') => parse_basic_str(src, pos + 1, false),
        _ => Err(src.err("Invalid initial character for a key part", pos)),
    }
}

fn parse_array(src: &Src, pos: usize) -> R<(usize, Value)> {
    let mut arr = Vec::new();
    let mut pos = src.skip_comments_and_array_ws(pos + 1)?;
    if src.starts(pos, "]") {
        return Ok((pos + 1, Value::List(arr)));
    }
    loop {
        let (p, v) = parse_value(src, pos)?;
        arr.push(v);
        pos = src.skip_comments_and_array_ws(p)?;
        match src.at(pos) {
            Some(']') => return Ok((pos + 1, Value::List(arr))),
            Some(',') => {}
            _ => return Err(src.err("Unclosed array", pos)),
        }
        pos = src.skip_comments_and_array_ws(pos + 1)?;
        if src.starts(pos, "]") {
            return Ok((pos + 1, Value::List(arr)));
        }
    }
}

fn parse_inline_table(src: &Src, pos: usize) -> R<(usize, Value)> {
    let mut d = Dict::new();
    let mut flags = Flags::default();
    let mut pos = src.skip_ws(pos + 1);
    if src.starts(pos, "}") {
        return Ok((pos + 1, Value::Dict(d)));
    }
    loop {
        let (p, key, value) = parse_key_value_pair(src, pos)?;
        pos = p;
        let (key_parent, key_stem) = (&key[..key.len() - 1], &key[key.len() - 1]);
        if flags.is(&key, FROZEN) {
            return Err(src.err(format!("Cannot mutate immutable namespace {}", key_repr(&key)), pos));
        }
        let Some(n) = nest(&mut d, key_parent, false) else {
            return Err(src.err("Cannot overwrite a value", pos));
        };
        if n.contains_key(key_stem) {
            return Err(src.err(format!("Duplicate inline table key {}", py::str_repr(key_stem)), pos));
        }
        let container = matches!(value, Value::Dict(_) | Value::List(_));
        n.insert(key_stem.clone(), value);
        pos = src.skip_ws(pos);
        match src.at(pos) {
            Some('}') => return Ok((pos + 1, Value::Dict(d))),
            Some(',') => {}
            _ => return Err(src.err("Unclosed inline table", pos)),
        }
        if container {
            flags.set(&key, FROZEN, true);
        }
        pos = src.skip_ws(pos + 1);
    }
}

fn parse_basic_str_escape(src: &Src, pos: usize, multiline: bool) -> R<(usize, String)> {
    let id = src.slice(pos, pos + 2);
    let mut pos = pos + 2;
    if multiline && (id == "\\ " || id == "\\\t" || id == "\\\n") {
        if id != "\\\n" {
            pos = src.skip_ws(pos);
            match src.at(pos) {
                None => return Ok((pos, String::new())),
                Some('\n') => {}
                Some(_) => return Err(src.err("Unescaped '\\' in a string", pos)),
            }
            pos += 1;
        }
        pos = src.skip_ws_nl(pos);
        return Ok((pos, String::new()));
    }
    match id.as_str() {
        "\\u" => parse_hex_char(src, pos, 4),
        "\\U" => parse_hex_char(src, pos, 8),
        "\\b" => Ok((pos, "\u{8}".into())),
        "\\t" => Ok((pos, "\t".into())),
        "\\n" => Ok((pos, "\n".into())),
        "\\f" => Ok((pos, "\u{c}".into())),
        "\\r" => Ok((pos, "\r".into())),
        "\\\"" => Ok((pos, "\"".into())),
        "\\\\" => Ok((pos, "\\".into())),
        _ => Err(src.err("Unescaped '\\' in a string", pos)),
    }
}

fn parse_hex_char(src: &Src, pos: usize, len: usize) -> R<(usize, String)> {
    let hex = src.slice(pos, pos + len);
    if hex.chars().count() != len || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(src.err("Invalid hex value", pos));
    }
    let pos = pos + len;
    let v = u32::from_str_radix(&hex, 16).unwrap_or(u32::MAX);
    match char::from_u32(v) {
        Some(c) => Ok((pos, c.to_string())),
        None => Err(src.err("Escaped character is not a Unicode scalar value", pos)),
    }
}

fn parse_literal_str(src: &Src, pos: usize) -> R<(usize, String)> {
    let start = pos + 1;
    let end = src.skip_until(start, "'", illegal_basic, true)?;
    Ok((end + 1, src.slice(start, end)))
}

fn parse_multiline_str(src: &Src, pos: usize, literal: bool) -> R<(usize, Value)> {
    let mut pos = pos + 3;
    if src.starts(pos, "\n") {
        pos += 1;
    }
    let delim;
    let mut result;
    if literal {
        delim = "'";
        let end = src.skip_until(pos, "'''", illegal_multiline, true)?;
        result = src.slice(pos, end);
        pos = end + 3;
    } else {
        delim = "\"";
        let r = parse_basic_str(src, pos, true)?;
        pos = r.0;
        result = r.1;
    }
    if !src.starts(pos, delim) {
        return Ok((pos, Value::Str(result)));
    }
    pos += 1;
    if !src.starts(pos, delim) {
        result.push_str(delim);
        return Ok((pos, Value::Str(result)));
    }
    pos += 1;
    result.push_str(delim);
    result.push_str(delim);
    Ok((pos, Value::Str(result)))
}

fn parse_basic_str(src: &Src, pos: usize, multiline: bool) -> R<(usize, String)> {
    let error_on: fn(char) -> bool = if multiline { illegal_multiline } else { illegal_basic };
    let mut result = String::new();
    let mut pos = pos;
    let mut start = pos;
    loop {
        let Some(c) = src.at(pos) else { return Err(src.err("Unterminated string", pos)) };
        if c == '"' {
            if !multiline {
                result.push_str(&src.slice(start, pos));
                return Ok((pos + 1, result));
            }
            if src.starts(pos, "\"\"\"") {
                result.push_str(&src.slice(start, pos));
                return Ok((pos + 3, result));
            }
            pos += 1;
            continue;
        }
        if c == '\\' {
            result.push_str(&src.slice(start, pos));
            let (p, esc) = parse_basic_str_escape(src, pos, multiline)?;
            result.push_str(&esc);
            pos = p;
            start = pos;
            continue;
        }
        if error_on(c) {
            return Err(src.err(format!("Illegal character {}", py::str_repr(&c.to_string())), pos));
        }
        pos += 1;
    }
}

fn parse_value(src: &Src, pos: usize) -> R<(usize, Value)> {
    match src.at(pos) {
        Some('"') => {
            if src.starts(pos, "\"\"\"") {
                return parse_multiline_str(src, pos, false);
            }
            return parse_basic_str(src, pos + 1, false).map(|(p, s)| (p, Value::Str(s)));
        }
        Some('\'') => {
            if src.starts(pos, "'''") {
                return parse_multiline_str(src, pos, true);
            }
            return parse_literal_str(src, pos).map(|(p, s)| (p, Value::Str(s)));
        }
        Some('t') if src.starts(pos, "true") => return Ok((pos + 4, Value::Bool(true))),
        Some('f') if src.starts(pos, "false") => return Ok((pos + 5, Value::Bool(false))),
        Some('[') => return parse_array(src, pos),
        Some('{') => return parse_inline_table(src, pos),
        _ => {}
    }
    if let Some(m) = match_datetime(src, pos) {
        return match m.value() {
            Some(v) => Ok((m.end, Value::Str(v))),
            None => Err(src.err("Invalid date or datetime", pos)),
        };
    }
    if let Some((end, t)) = match_time(src, pos) {
        return Ok((end, Value::Str(t.to_string())));
    }
    if let Some((end, v)) = match_number(src, pos) {
        return Ok((end, v));
    }
    match src.slice(pos, pos + 3).as_str() {
        "inf" => return Ok((pos + 3, Value::Float(f64::INFINITY))),
        "nan" => return Ok((pos + 3, Value::Float(f64::NAN))),
        _ => {}
    }
    match src.slice(pos, pos + 4).as_str() {
        "-inf" => return Ok((pos + 4, Value::Float(f64::NEG_INFINITY))),
        "+inf" => return Ok((pos + 4, Value::Float(f64::INFINITY))),
        "-nan" | "+nan" => return Ok((pos + 4, Value::Float(f64::NAN))),
        _ => {}
    }
    Err(src.err("Invalid value", pos))
}

// ── _re.py: numbers, dates and times ───────────────────────────────────────

/// `(?:_?[digit])*` after a first digit.
fn digits_us(src: &Src, mut pos: usize, ok: impl Fn(char) -> bool) -> usize {
    loop {
        match src.at(pos) {
            Some(c) if ok(c) => pos += 1,
            Some('_') if src.at(pos + 1).is_some_and(&ok) => pos += 2,
            _ => return pos,
        }
    }
}

fn match_number(src: &Src, pos: usize) -> Option<(usize, Value)> {
    // 0x / 0b / 0o
    if src.at(pos) == Some('0') {
        let (radix, ok): (u32, fn(char) -> bool) = match src.at(pos + 1) {
            Some('x') => (16, |c| c.is_ascii_hexdigit()),
            Some('b') => (2, |c| c == '0' || c == '1'),
            Some('o') => (8, |c| ('0'..='7').contains(&c)),
            _ => (0, |_| false),
        };
        if radix != 0 && src.at(pos + 2).is_some_and(ok) {
            let end = digits_us(src, pos + 3, ok);
            let digits: String = src.slice(pos + 2, end).chars().filter(|c| *c != '_').collect();
            let v = match i64::from_str_radix(&digits, radix) {
                Ok(i) => Value::Int(i),
                Err(_) => Value::BigInt(u128::from_str_radix(&digits, radix).map(|u| u.to_string()).unwrap_or(digits)),
            };
            return Some((end, v));
        }
    }
    let mut p = pos;
    if matches!(src.at(p), Some('+') | Some('-')) {
        p += 1;
    }
    match src.at(p) {
        Some('0') => p += 1,
        Some(c) if ('1'..='9').contains(&c) => p = digits_us(src, p + 1, |c| c.is_ascii_digit()),
        _ => return None,
    }
    let int_end = p;
    if src.at(p) == Some('.') && src.at(p + 1).is_some_and(|c| c.is_ascii_digit()) {
        p = digits_us(src, p + 2, |c| c.is_ascii_digit());
    }
    if matches!(src.at(p), Some('e') | Some('E')) {
        let mut q = p + 1;
        if matches!(src.at(q), Some('+') | Some('-')) {
            q += 1;
        }
        if src.at(q).is_some_and(|c| c.is_ascii_digit()) {
            p = digits_us(src, q + 1, |c| c.is_ascii_digit());
        }
    }
    let text: String = src.slice(pos, p).chars().filter(|c| *c != '_').collect();
    let v = if p > int_end {
        Value::Float(text.parse().unwrap_or(f64::NAN))
    } else {
        match text.parse::<i64>() {
            Ok(i) => Value::Int(i),
            Err(_) => Value::BigInt(text.trim_start_matches('+').to_string()),
        }
    };
    Some((p, v))
}

/// A local time, as `str(datetime.time)` prints it.
#[derive(Clone, Copy)]
struct Time {
    h: u32,
    m: u32,
    s: u32,
    micros: u32,
}

impl std::fmt::Display for Time {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:02}:{:02}:{:02}", self.h, self.m, self.s)?;
        if self.micros != 0 {
            write!(f, ".{:06}", self.micros)?;
        }
        Ok(())
    }
}

fn two(src: &Src, pos: usize) -> Option<u32> {
    let a = src.at(pos)?.to_digit(10)?;
    let b = src.at(pos + 1)?.to_digit(10)?;
    Some(a * 10 + b)
}

/// `HH:MM:SS(.f{1,6}[0-9]*)?`.
fn match_time(src: &Src, pos: usize) -> Option<(usize, Time)> {
    let h = two(src, pos).filter(|h| *h <= 23)?;
    if src.at(pos + 2) != Some(':') {
        return None;
    }
    let m = two(src, pos + 3).filter(|m| *m <= 59)?;
    if src.at(pos + 5) != Some(':') {
        return None;
    }
    let s = two(src, pos + 6).filter(|s| *s <= 59)?;
    let mut end = pos + 8;
    let mut micros = 0;
    if src.at(end) == Some('.') && src.at(end + 1).is_some_and(|c| c.is_ascii_digit()) {
        let mut frac = String::new();
        let mut p = end + 1;
        while let Some(c) = src.at(p).filter(char::is_ascii_digit) {
            if frac.len() < 6 {
                frac.push(c);
            }
            p += 1;
        }
        while frac.len() < 6 {
            frac.push('0');
        }
        micros = frac.parse().unwrap_or(0);
        end = p;
    }
    Some((end, Time { h, m, s, micros }))
}

struct DateMatch {
    end: usize,
    y: u32,
    mo: u32,
    d: u32,
    time: Option<Time>,
    tz: Option<String>,
}

impl DateMatch {
    /// `str()` of the date/datetime, or `None` for a date that does not exist.
    fn value(&self) -> Option<String> {
        let leap = (self.y.is_multiple_of(4) && !self.y.is_multiple_of(100)) || self.y.is_multiple_of(400);
        let dim = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][self.mo as usize - 1];
        if self.y == 0 || self.d > dim {
            return None;
        }
        let date = format!("{:04}-{:02}-{:02}", self.y, self.mo, self.d);
        match self.time {
            None => Some(date),
            Some(t) => Some(format!("{date} {t}{}", self.tz.clone().unwrap_or_default())),
        }
    }
}

fn match_datetime(src: &Src, pos: usize) -> Option<DateMatch> {
    let mut y = 0;
    for i in 0..4 {
        y = y * 10 + src.at(pos + i)?.to_digit(10)?;
    }
    if src.at(pos + 4) != Some('-') {
        return None;
    }
    let mo = two(src, pos + 5).filter(|m| (1..=12).contains(m))?;
    if src.at(pos + 7) != Some('-') {
        return None;
    }
    let d = two(src, pos + 8).filter(|d| (1..=31).contains(d))?;
    let mut m = DateMatch { end: pos + 10, y, mo, d, time: None, tz: None };
    if matches!(src.at(pos + 10), Some('T') | Some('t') | Some(' '))
        && let Some((end, t)) = match_time(src, pos + 11)
    {
        m.time = Some(t);
        m.end = end;
        match src.at(end) {
            Some('Z') | Some('z') => {
                m.tz = Some("+00:00".into());
                m.end = end + 1;
            }
            Some(sign @ ('+' | '-')) => {
                if let (Some(oh), Some(':'), Some(om)) =
                    (two(src, end + 1).filter(|h| *h <= 23), src.at(end + 3), two(src, end + 4).filter(|m| *m <= 59))
                {
                    m.tz =
                        Some(if oh == 0 && om == 0 { "+00:00".to_string() } else { format!("{sign}{oh:02}:{om:02}") });
                    m.end = end + 6;
                }
            }
            _ => {}
        }
    }
    Some(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn err(s: &str) -> String {
        parse(s).unwrap_err().msg
    }

    #[test]
    fn values_and_order() {
        let d =
            parse("b = 1\na = \"x\"\n[t]\nz = 1.5\ny = [1, 'two', {k = true}]\n[[l]]\nn = 0x1f\n[[l]]\nn = -3_000\n")
                .unwrap();
        assert_eq!(d.keys().collect::<Vec<_>>(), ["b", "a", "t", "l"]);
        assert_eq!(
            crate::py::dumps(&Value::Dict(d)),
            r#"{"b": 1, "a": "x", "t": {"z": 1.5, "y": [1, "two", {"k": true}]}, "l": [{"n": 31}, {"n": -3000}]}"#
        );
    }

    #[test]
    fn errors_read_like_tomllib() {
        assert_eq!(err("a = = 1"), "Invalid value (at line 1, column 5)");
        assert_eq!(err("a = {x = 1,}"), "Invalid initial character for a key part (at line 1, column 12)");
        assert_eq!(err("a = \"\\e\""), "Unescaped '\\' in a string (at line 1, column 8)");
        assert_eq!(err("t = 12:30"), "Expected newline or end of document after a statement (at line 1, column 7)");
        assert_eq!(err("[a]\nx=1\n[a]\n"), "Cannot declare ('a',) twice (at line 3, column 3)");
        assert_eq!(err("a = 'x"), "Expected \"'\" (at end of document)");
    }
}
