//! The constrained TOML emitter: the document is tables, arrays and scalars,
//! written in a stable order with each section's note above it, so the file
//! explains itself and diffs are honest. Byte for byte what the Python tool
//! wrote (0.56), so a file never changes just because the writer did.

use crate::json;
use crate::py;
use crate::schema;
use crate::value::{Fail, Map, R, Value};

/// The comment block at the top of every write.
pub const HEADER: &str = "\
# ewe.conf — the machine as one file (RFC-001).
# Owned by `ewe-conf`; edit by hand if you like, but every Settings change
# rewrites it wholesale and comments do not survive. `ewe-conf apply` turns
# this document into the runtime files Hyprland and the shell read.
";

/// A small leaf table at most this long is written inline, on one line.
pub const INLINE_MAX: usize = 96;

/// A TOML basic string: JSON's escapes, except a character beyond U+FFFF
/// (`\UXXXXXXXX` — JSON's surrogate pair is no TOML) and DEL (`\u007f`).
/// Everything non-ASCII is escaped, so the file's values are ASCII.
pub fn string(s: &str) -> String {
    if s.is_ascii() && !s.contains('\x7f') {
        return json::quote(s);
    }
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        if py::lone_surrogate(c).is_none() && c as u32 > 0xFFFF {
            out.push_str(&format!("\\U{:08X}", c as u32));
        } else if c == '\x7f' {
            out.push_str("\\u007f");
        } else {
            json::escape_char(&mut out, c);
        }
    }
    out.push('"');
    out
}

/// `^[A-Za-z0-9_-]+$` the way Python's `re.match` reads it (`$` also
/// matches before a final newline).
fn is_bare(k: &str) -> bool {
    let k = k.strip_suffix('\n').unwrap_or(k);
    !k.is_empty() && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// A key: bare when it can be, quoted otherwise.
pub fn key(k: &str) -> String {
    if is_bare(k) { k.to_string() } else { string(k) }
}

/// One value on one line.
pub fn scalar(v: &Value) -> R<String> {
    Ok(match v {
        Value::Bool(b) => if *b { "true" } else { "false" }.into(),
        Value::Int(i) => i.to_string(),
        Value::BigInt(d) => d.clone(),
        Value::Float(f) => py::float_repr(*f),
        Value::Str(s) => string(s),
        Value::List(l) => format!("[{}]", l.iter().map(scalar).collect::<R<Vec<_>>>()?.join(", ")),
        Value::Table(t) => format!(
            "{{{}}}",
            t.iter().map(|(k, x)| Ok(format!("{} = {}", key(k), scalar(x)?))).collect::<R<Vec<_>>>()?.join(", ")
        ),
        other => return Err(Fail(format!("TypeError: unsupported value: {}", other.type_name()))),
    })
}

fn is_record_list(v: &Value) -> bool {
    matches!(v, Value::List(l) if !l.is_empty() && l.iter().all(Value::is_table))
}

fn note(out: &mut Vec<String>, path: &[&str]) {
    if let Some(n) = schema::section_note(&path.join(".")) {
        out.push(format!("# {n}"));
    }
}

fn header(path: &[&str]) -> String {
    path.iter().map(|p| key(p)).collect::<Vec<_>>().join(".")
}

fn emit_table(out: &mut Vec<String>, path: &[&str], table: &Map) -> R<()> {
    let mut scalars: Vec<(&str, &Value)> = Vec::new();
    let mut inlines = Vec::new();
    let mut records = Vec::new();
    let mut subs = Vec::new();
    for (k, v) in table {
        match v {
            Value::Table(t) => {
                let flat = !t.values().any(Value::is_table);
                let mut full = path.to_vec();
                full.push(k);
                let documented = schema::section_note(&full.join(".")).is_some();
                if flat && !documented && !path.is_empty() && scalar(v)?.chars().count() <= INLINE_MAX {
                    inlines.push((k.as_str(), v));
                } else {
                    subs.push((k.as_str(), t));
                }
            }
            _ if is_record_list(v) && scalar(v)?.chars().count() > INLINE_MAX => records.push((k.as_str(), v)),
            _ => scalars.push((k.as_str(), v)),
        }
    }
    let plain: Vec<(&str, &Value)> = scalars.into_iter().chain(inlines).collect();
    let bare = !plain.is_empty() || (subs.is_empty() && records.is_empty());
    if !path.is_empty() && bare {
        note(out, path);
        out.push(format!("[{}]", header(path)));
    }
    for (k, v) in &plain {
        out.push(format!("{} = {}", key(k), scalar(v)?));
    }
    if bare {
        out.push(String::new());
    }
    for (k, v) in records {
        let mut full = path.to_vec();
        full.push(k);
        note(out, &full);
        let head = format!("[[{}]]", header(&full));
        for rec in v.as_list().into_iter().flatten() {
            out.push(head.clone());
            for (rk, rv) in rec.as_table().into_iter().flatten() {
                out.push(format!("{} = {}", key(rk), scalar(rv)?));
            }
            out.push(String::new());
        }
    }
    for (k, t) in subs {
        let mut full = path.to_vec();
        full.push(k);
        emit_table(out, &full, t)?;
    }
    Ok(())
}

/// The whole file: the header, then `schema`, `desktop`, `apps`, `plugins`,
/// `system`, `sync`, then every other top-level key in the document's order.
pub fn emit(doc: &Map) -> R<String> {
    let mut ordered = Map::new();
    for k in schema::TOP_ORDER {
        if let Some(v) = doc.get(*k) {
            ordered.insert(k.to_string(), v.clone());
        }
    }
    for (k, v) in doc {
        if !ordered.contains_key(k) {
            ordered.insert(k.clone(), v.clone());
        }
    }
    let mut out = vec![HEADER.to_string()];
    emit_table(&mut out, &[], &ordered)?;
    Ok(format!("{}\n", py::rstrip(&out.join("\n"))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_escape_like_the_python_tool() {
        assert_eq!(string("plain"), "\"plain\"");
        assert_eq!(string("📚 Books"), "\"\\U0001F4DA Books\"");
        assert_eq!(string("ქა"), "\"\\u10e5\\u10d0\"");
        assert_eq!(string("del\x7fete"), "\"del\\u007fete\"");
        assert_eq!(string("say \"hi\" \\ back\t"), "\"say \\\"hi\\\" \\\\ back\\t\"");
        assert_eq!(key("ewe.passwords"), "\"ewe.passwords\"");
        assert_eq!(key("gaps_in"), "gaps_in");
        assert_eq!(key("plugin:x"), "\"plugin:x\"");
    }
}
