//! Python's text and number semantics, where the files `ewe-conf` writes
//! depend on them: `repr(float)`, `str.strip()`, `str.split()`,
//! `str.splitlines()`, `repr(str)`.
//!
//! The tool was Python up to 0.56; every byte it wrote (the TOML file, the
//! JSON copies, the generated Lua, its JSON answers) is held to what the
//! Python tool wrote, so these follow CPython exactly where a value can reach
//! a file, and closely elsewhere.
//!
//! Lone surrogates: Python strings may hold half a UTF-16 surrogate pair
//! (`"\ud83d"` in JSON, or an undecodable byte in argv under
//! `surrogateescape`); Rust strings cannot. They are carried as the code
//! points U+10F800..U+10FFFF (one per surrogate, in order) — see
//! [`surrogate_char`] — so that a value holding one is refused the way
//! Python refuses it ("half a surrogate pair") and is printed as `\udXXX`.

/// The first code point that stands for a lone surrogate (U+D800).
const SURROGATE_BASE: u32 = 0x10F800;

/// The stand-in for the lone surrogate `u` (0xD800..=0xDFFF).
pub fn surrogate_char(u: u32) -> char {
    char::from_u32(SURROGATE_BASE + (u - 0xD800)).unwrap_or('\u{FFFD}')
}

/// The lone surrogate a stand-in carries, if `c` is one.
pub fn lone_surrogate(c: char) -> Option<u32> {
    let n = c as u32;
    (n >= SURROGATE_BASE).then(|| 0xD800 + (n - SURROGATE_BASE))
}

/// Python's code point: a stand-in is its surrogate.
pub fn ord(c: char) -> u32 {
    lone_surrogate(c).unwrap_or(c as u32)
}

/// `str.isspace()` for one character.
pub fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\x1c'..='\x1f').contains(&c)
}

/// `str.strip()`.
pub fn strip(s: &str) -> &str {
    s.trim_matches(is_space)
}

/// `str.rstrip()`.
pub fn rstrip(s: &str) -> &str {
    s.trim_end_matches(is_space)
}

/// `str.split()` (no separator): runs of whitespace, no empty parts.
pub fn split_ws(s: &str) -> Vec<&str> {
    s.split(is_space).filter(|p| !p.is_empty()).collect()
}

/// `str.split(None, 1)`: the first word and the rest (leading whitespace
/// dropped, the rest kept as it is).
pub fn split_ws_once(s: &str) -> Vec<&str> {
    let t = s.trim_start_matches(is_space);
    if t.is_empty() {
        return Vec::new();
    }
    match t.find(is_space) {
        None => vec![t],
        Some(i) => {
            let rest = t[i..].trim_start_matches(is_space);
            if rest.is_empty() { vec![&t[..i]] } else { vec![&t[..i], rest] }
        }
    }
}

/// `str.splitlines()`.
pub fn splitlines(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut it = s.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        let brk =
            matches!(c, '\n' | '\r' | '\x0b' | '\x0c' | '\x1c' | '\x1d' | '\x1e' | '\u{85}' | '\u{2028}' | '\u{2029}');
        if brk {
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

/// What Python's text-mode `open().read()` gives for these bytes: UTF-8,
/// `\r\n` and `\r` read as `\n`. `None` when the bytes are not UTF-8 (Python
/// raises there).
pub fn read_text(bytes: &[u8]) -> Option<String> {
    let s = std::str::from_utf8(bytes).ok()?;
    if !s.contains('\r') {
        return Some(s.to_string());
    }
    Some(s.replace("\r\n", "\n").replace('\r', "\n"))
}

/// `repr(float)` (and `str(float)`): the shortest digits that read back the
/// same, in exponent form when the decimal point is more than 16 places
/// right or 4 left of the first digit.
pub fn float_repr(x: f64) -> String {
    if x.is_nan() {
        return "nan".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "inf".into() } else { "-inf".into() };
    }
    let sci = format!("{:e}", x.abs());
    let (mant, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let digits: String = mant.chars().filter(|c| *c != '.').collect();
    let exp: i32 = exp.parse().unwrap_or(0);
    let decpt = exp + 1;
    let sign = if x.is_sign_negative() { "-" } else { "" };
    let n = digits.len() as i32;
    let body = if decpt <= -4 || decpt > 16 {
        let m = if digits.len() > 1 { format!("{}.{}", &digits[..1], &digits[1..]) } else { digits.clone() };
        let e = decpt - 1;
        format!("{m}e{}{:02}", if e < 0 { '-' } else { '+' }, e.abs())
    } else if decpt <= 0 {
        format!("0.{}{}", "0".repeat((-decpt) as usize), digits)
    } else if decpt >= n {
        format!("{}{}.0", digits, "0".repeat((decpt - n) as usize))
    } else {
        format!("{}.{}", &digits[..decpt as usize], &digits[decpt as usize..])
    };
    format!("{sign}{body}")
}

/// `str(int(x))` for an integral float (any size): its exact digits.
pub fn float_int_digits(x: f64) -> String {
    let s = format!("{x:.0}");
    if s == "-0" { "0".into() } else { s }
}

/// `str.isprintable()` for one character, close to CPython's table: the
/// controls, the format characters, the separators other than the space,
/// private use and the stand-ins for lone surrogates are not printable.
fn printable(c: char) -> bool {
    let n = c as u32;
    if lone_surrogate(c).is_some() {
        return false;
    }
    if n < 0x20 || (0x7f..0xa0).contains(&n) {
        return false;
    }
    if n < 0x7f {
        return true;
    }
    const NOT: &[(u32, u32)] = &[
        (0xa0, 0xa0),
        (0xad, 0xad),
        (0x600, 0x605),
        (0x61c, 0x61c),
        (0x6dd, 0x6dd),
        (0x70f, 0x70f),
        (0x890, 0x891),
        (0x8e2, 0x8e2),
        (0x1680, 0x1680),
        (0x180e, 0x180e),
        (0x2000, 0x200f),
        (0x2028, 0x202f),
        (0x205f, 0x2064),
        (0x2066, 0x206f),
        (0x3000, 0x3000),
        (0xe000, 0xf8ff),
        (0xfeff, 0xfeff),
        (0xfff9, 0xfffb),
        (0x110bd, 0x110bd),
        (0x110cd, 0x110cd),
        (0x13430, 0x1343f),
        (0x1bca0, 0x1bca3),
        (0x1d173, 0x1d17a),
        (0xe0001, 0xe0001),
        (0xe0020, 0xe007f),
        (0xf0000, 0x10ffff),
    ];
    !NOT.iter().any(|&(a, b)| (a..=b).contains(&n))
}

/// `repr(str)`.
pub fn str_repr(s: &str) -> String {
    let quote = if s.contains('\'') && !s.contains('"') { '"' } else { '\'' };
    let mut out = String::with_capacity(s.len() + 2);
    out.push(quote);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if printable(c) => out.push(c),
            c => {
                let n = ord(c);
                if n < 0x100 {
                    out.push_str(&format!("\\x{n:02x}"));
                } else if n < 0x10000 {
                    out.push_str(&format!("\\u{n:04x}"));
                } else {
                    out.push_str(&format!("\\U{n:08x}"));
                }
            }
        }
    }
    out.push(quote);
    out
}

/// Decode argv bytes the way Python does (UTF-8 with `surrogateescape`):
/// an undecodable byte b becomes the lone surrogate U+DC00+b.
pub fn decode_surrogateescape(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    let mut rest = bytes;
    loop {
        match std::str::from_utf8(rest) {
            Ok(s) => {
                out.push_str(s);
                return out;
            }
            Err(e) => {
                let (good, bad) = rest.split_at(e.valid_up_to());
                out.push_str(std::str::from_utf8(good).unwrap_or_default());
                let n = e.error_len().unwrap_or(bad.len()).max(1);
                for &b in &bad[..n] {
                    out.push(surrogate_char(0xDC00 + b as u32));
                }
                rest = &bad[n..];
            }
        }
    }
}

/// `urllib.parse.quote(s, safe)`: percent-encode everything but letters,
/// digits, `_.-~` and the `safe` characters (UTF-8 for the rest).
pub fn url_quote(s: &str, safe: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_ascii_alphanumeric() || "_.-~".contains(c) || (c.is_ascii() && safe.contains(c)) {
            out.push(c);
        } else {
            let mut buf = [0u8; 4];
            for b in c.encode_utf8(&mut buf).bytes() {
                out.push_str(&format!("%{b:02X}"));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floats_print_like_python() {
        for (x, want) in [
            (0.0, "0.0"),
            (-0.0, "-0.0"),
            (1.0, "1.0"),
            (0.5, "0.5"),
            (0.1, "0.1"),
            (1e16, "1e+16"),
            (1e15, "1000000000000000.0"),
            (1.5e16, "1.5e+16"),
            (0.0001, "0.0001"),
            (0.00001, "1e-05"),
            (123.456, "123.456"),
            (5e-324, "5e-324"),
            (1.7976931348623157e308, "1.7976931348623157e+308"),
            (-2.5, "-2.5"),
            (16.8835186, "16.8835186"),
            (71.2633, "71.2633"),
            (f64::INFINITY, "inf"),
            (f64::NEG_INFINITY, "-inf"),
            (f64::NAN, "nan"),
            (123456789012345680.0, "1.2345678901234568e+17"),
        ] {
            assert_eq!(float_repr(x), want, "{x}");
        }
        assert_eq!(float_int_digits(1e20), "100000000000000000000");
        assert_eq!(float_int_digits(-3.0), "-3");
    }

    #[test]
    fn text_helpers() {
        assert_eq!(splitlines("a\nb\r\nc\rd\x0be\u{2028}f\n"), vec!["a", "b", "c", "d", "e", "f"]);
        assert_eq!(splitlines(""), Vec::<&str>::new());
        assert_eq!(splitlines("\n"), vec![""]);
        assert_eq!(split_ws("  a  b\tc "), vec!["a", "b", "c"]);
        assert_eq!(split_ws_once("Host  a b "), vec!["Host", "a b "]);
        assert_eq!(split_ws_once("Host"), vec!["Host"]);
        assert_eq!(strip("\x1c x \u{3000}"), "x");
        assert_eq!(str_repr("a'b"), "\"a'b\"");
        assert_eq!(str_repr("a\nb\x7f\u{a0}é"), "'a\\nb\\x7f\\xa0é'");
        assert_eq!(str_repr(&surrogate_char(0xd83d).to_string()), "'\\ud83d'");
        assert_eq!(decode_surrogateescape(b"a\xffb"), format!("a{}b", surrogate_char(0xdcff)));
        assert_eq!(url_quote("name='ewe.conf'", "/"), "name%3D%27ewe.conf%27");
        assert_eq!(url_quote("a b/ü", "/"), "a%20b/%C3%BC");
        assert_eq!(url_quote("a/b", ""), "a%2Fb");
    }
}
