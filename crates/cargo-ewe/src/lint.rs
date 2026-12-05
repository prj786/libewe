//! The token lint: app code keeps the design system.
//!
//! Every colour, size and duration in an ewe app comes from the person's
//! tokens (`ewe::theme::tokens()`, `ControlSize`, `IconSize`, the theme
//! classes, `t.motion.base()`), so the app follows their scheme, Text size,
//! Density and Reduce motion like the shell does. This lint finds the places
//! that don't:
//!
//! | rule | finds | instead |
//! |---|---|---|
//! | `hex-colour` | a string that is a colour, `"#3b82f6"` | a colour role through a theme class |
//! | `raw-colour` | `Color::from_rgb(..)`, `Color::BLACK`, `Color { .. }`, `color!(..)`, `Rgba::from_rgba8(..)` | the same |
//! | `raw-size` | a number literal as the whole argument of `.padding(`, `.spacing(`, `.size(`, `.text_size(`, `.line_height(`, `.radius(`, `.border_radius(`, `.icon_size(` | `t.size.space_md`, `ControlSize::Lg`, `IconSize::Md`… |
//! | `raw-duration` | `Duration::from_millis(<number>)` | `t.motion.fast()` / `base()` / `slow()` |
//!
//! Zero is fine (`.padding(0)`), and so is arithmetic on tokens
//! (`.spacing(s.space_s + s.space_xs)`, `.padding(s.space_md * 2.0)`): an
//! argument that names anything is left alone. A deliberate exception is
//! marked on its line, or on a comment line just above it:
//! `// ewe-lint: allow` (or `allow(raw-size)` for one rule). `#[cfg(test)]`
//! modules are skipped.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

/// `cargo ewe lint [PATH…]` (default `src/`).
pub fn run(args: Vec<String>) -> Value {
    let root = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let paths: Vec<PathBuf> = if args.is_empty() {
        match crate::project::root(None) {
            Ok(r) => vec![r.join("src")],
            Err(e) => return json!({"ok": false, "error": e}),
        }
    } else {
        if let Some(flag) = args.iter().find(|a| a.starts_with("--")) {
            return json!({"ok": false, "error": format!("unknown option {flag:?}")});
        }
        args.iter().map(PathBuf::from).collect()
    };
    scan_paths(&paths, &root)
}

/// Lint every `.rs` file under `paths`; file names in the report are relative
/// to `base` when they can be.
pub fn scan_paths(paths: &[PathBuf], base: &Path) -> Value {
    let mut files = Vec::new();
    for p in paths {
        collect(p, &mut files);
    }
    files.sort();
    let mut findings = Vec::new();
    let mut errors = Vec::new();
    for f in &files {
        match std::fs::read_to_string(f) {
            Ok(text) => {
                let shown = f.strip_prefix(base).unwrap_or(f).display().to_string();
                for found in scan(&text) {
                    findings.push(json!({
                        "file": shown,
                        "line": found.line,
                        "column": found.column,
                        "rule": found.rule,
                        "message": found.message,
                        "code": text.lines().nth(found.line - 1).unwrap_or("").trim(),
                    }));
                }
            }
            Err(e) => errors.push(format!("{}: {e}", f.display())),
        }
    }
    let missing: Vec<String> = paths.iter().filter(|p| !p.exists()).map(|p| p.display().to_string()).collect();
    json!({
        "ok": findings.is_empty() && errors.is_empty() && missing.is_empty(),
        "files": files.len(),
        "findings": findings,
        "errors": errors,
        "missing": missing,
    })
}

fn collect(path: &Path, out: &mut Vec<PathBuf>) {
    if path.is_file() {
        if path.extension().is_some_and(|e| e == "rs") {
            out.push(path.to_path_buf());
        }
        return;
    }
    let Ok(entries) = std::fs::read_dir(path) else { return };
    for e in entries.flatten() {
        let p = e.path();
        let name = e.file_name();
        if name.to_string_lossy().starts_with('.') || name == "target" {
            continue;
        }
        collect(&p, out);
    }
}

/// One place that should use a token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub line: usize,
    pub column: usize,
    pub rule: &'static str,
    pub message: String,
}

// ---------------------------------------------------------------------------
// A small Rust lexer: enough to tell code from comments and strings.
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Ident(String),
    Num(String),
    Str(String),
    Punct(char),
    /// `ewe-lint: allow` or `ewe-lint: allow(rule, …)`; `own_line` when the
    /// comment is alone on its line (then it covers the next line too).
    Allow {
        rules: Vec<String>,
        own_line: bool,
    },
}

#[derive(Debug, Clone)]
struct Token {
    tok: Tok,
    line: usize,
    column: usize,
}

fn lex(src: &str) -> Vec<Token> {
    let chars: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let (mut i, mut line, mut col) = (0usize, 1usize, 1usize);
    let mut line_has_code = false;
    // advance one char, keeping line and column
    macro_rules! bump {
        () => {{
            if chars[i] == '\n' {
                line += 1;
                col = 1;
                line_has_code = false;
            } else {
                col += 1;
            }
            i += 1;
        }};
    }
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        let (l, cl) = (line, col);
        if c.is_whitespace() {
            bump!();
            continue;
        }
        if c == '/' && next == Some('/') {
            let start = i;
            while i < chars.len() && chars[i] != '\n' {
                bump!();
            }
            let text: String = chars[start..i].iter().collect();
            if let Some(rules) = allow_in(&text) {
                out.push(Token { tok: Tok::Allow { rules, own_line: !line_has_code }, line: l, column: cl });
            }
            continue;
        }
        if c == '/' && next == Some('*') {
            let mut depth = 0;
            let start = i;
            while i < chars.len() {
                if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
                    depth += 1;
                    bump!();
                    bump!();
                } else if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                    depth -= 1;
                    bump!();
                    bump!();
                    if depth == 0 {
                        break;
                    }
                } else {
                    bump!();
                }
            }
            let text: String = chars[start..i].iter().collect();
            if let Some(rules) = allow_in(&text) {
                out.push(Token { tok: Tok::Allow { rules, own_line: !line_has_code }, line: l, column: cl });
            }
            continue;
        }
        line_has_code = true;
        // raw strings: r"…", r#"…"#, br"…"
        let raw_start = if c == 'r' && matches!(next, Some('"') | Some('#')) {
            Some(i + 1)
        } else if c == 'b' && next == Some('r') && matches!(chars.get(i + 2), Some('"') | Some('#')) {
            Some(i + 2)
        } else {
            None
        };
        if let Some(mut j) = raw_start {
            let mut hashes = 0;
            while chars.get(j) == Some(&'#') {
                hashes += 1;
                j += 1;
            }
            if chars.get(j) == Some(&'"') {
                while i <= j {
                    bump!();
                }
                let start = i;
                loop {
                    if i >= chars.len() {
                        break;
                    }
                    if chars[i] == '"' && (1..=hashes).all(|k| chars.get(i + k) == Some(&'#')) {
                        break;
                    }
                    bump!();
                }
                let text: String = chars[start..i.min(chars.len())].iter().collect();
                for _ in 0..=hashes {
                    if i < chars.len() {
                        bump!();
                    }
                }
                out.push(Token { tok: Tok::Str(text), line: l, column: cl });
                continue;
            }
        }
        if c == '"' || (c == 'b' && next == Some('"')) {
            if c == 'b' {
                bump!();
            }
            bump!();
            let mut text = String::new();
            while i < chars.len() && chars[i] != '"' {
                if chars[i] == '\\' {
                    text.push(chars[i]);
                    bump!();
                }
                if i < chars.len() {
                    text.push(chars[i]);
                    bump!();
                }
            }
            if i < chars.len() {
                bump!();
            }
            out.push(Token { tok: Tok::Str(text), line: l, column: cl });
            continue;
        }
        if c == '\'' {
            // a char literal ('a', '\n', '\u{1F600}') or a lifetime ('a)
            let is_char = matches!((next, chars.get(i + 2)), (Some('\\'), _) | (Some(_), Some('\'')));
            if is_char {
                bump!();
                while i < chars.len() && chars[i] != '\'' {
                    if chars[i] == '\\' {
                        bump!();
                    }
                    if i < chars.len() {
                        bump!();
                    }
                }
                if i < chars.len() {
                    bump!();
                }
                out.push(Token { tok: Tok::Str(String::new()), line: l, column: cl });
            } else {
                bump!();
                let start = i;
                while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                    bump!();
                }
                let name: String = chars[start..i].iter().collect();
                out.push(Token { tok: Tok::Ident(format!("'{name}")), line: l, column: cl });
            }
            continue;
        }
        if c.is_ascii_digit() {
            let start = i;
            while i < chars.len() {
                let d = chars[i];
                let more = d.is_ascii_alphanumeric()
                    || d == '_'
                    || (d == '.' && chars.get(i + 1).is_some_and(|n| n.is_ascii_digit()))
                    || ((d == '+' || d == '-')
                        && matches!(chars.get(i - 1), Some('e') | Some('E'))
                        && !is_hex(&chars[start..i]));
                if !more {
                    break;
                }
                bump!();
            }
            out.push(Token { tok: Tok::Num(chars[start..i].iter().collect()), line: l, column: cl });
            continue;
        }
        if c.is_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                bump!();
            }
            out.push(Token { tok: Tok::Ident(chars[start..i].iter().collect()), line: l, column: cl });
            continue;
        }
        out.push(Token { tok: Tok::Punct(c), line: l, column: cl });
        bump!();
    }
    out
}

fn is_hex(s: &[char]) -> bool {
    s.len() > 1 && s[0] == '0' && matches!(s[1], 'x' | 'X')
}

fn allow_in(comment: &str) -> Option<Vec<String>> {
    let rest = comment.split("ewe-lint:").nth(1)?.trim_start();
    let rest = rest.strip_prefix("allow")?;
    let rules = match rest.trim_start().strip_prefix('(') {
        Some(inner) => inner.split(')').next().unwrap_or("").split(',').map(|r| r.trim().to_string()).collect(),
        None => Vec::new(),
    };
    Some(rules)
}

// ---------------------------------------------------------------------------
// The rules
// ---------------------------------------------------------------------------

const SIZE_METHODS: &[&str] =
    &["padding", "spacing", "size", "text_size", "line_height", "radius", "border_radius", "icon_size"];
const COLOUR_CONSTRUCTORS: &[&str] =
    &["from_rgb", "from_rgba", "from_rgb8", "from_rgba8", "from_linear_rgba", "new", "BLACK", "WHITE"];
const RGBA_CONSTRUCTORS: &[&str] = &["from_rgba8", "from_rgb8", "parse", "new"];
/// Names that wrap a number without being a token.
const WRAPPERS: &[&str] = &[
    "Padding",
    "Pixels",
    "Length",
    "Fixed",
    "from",
    "new",
    "all",
    "horizontal",
    "vertical",
    "top",
    "bottom",
    "left",
    "right",
    "as",
    "f32",
    "f64",
    "u16",
    "u32",
    "i32",
    "usize",
    "into",
];

/// Lint one file's text.
pub fn scan(src: &str) -> Vec<Finding> {
    let tokens = lex(src);
    let mut out = Vec::new();
    let skip = test_modules(&tokens);
    let mut i = 0;
    while i < tokens.len() {
        if let Some(end) = skip.iter().find(|(s, _)| *s == i).map(|(_, e)| *e) {
            i = end + 1;
            continue;
        }
        let t = &tokens[i];
        let at = |k: usize| tokens.get(i + k).map(|t| &t.tok);
        let mut found = |rule: &'static str, message: String| {
            out.push(Finding { line: t.line, column: t.column, rule, message });
        };
        match &t.tok {
            Tok::Str(s) if is_hex_colour(s) => {
                found("hex-colour", format!("\"{s}\" is a raw colour: paint with a theme class (a colour role)"))
            }
            Tok::Ident(name) if name == "Color" => match (at(1), at(2), at(3)) {
                (Some(Tok::Punct(':')), Some(Tok::Punct(':')), Some(Tok::Ident(f)))
                    if COLOUR_CONSTRUCTORS.contains(&f.as_str()) =>
                {
                    found("raw-colour", format!("Color::{f} is a raw colour: paint with a theme class (a colour role)"))
                }
                (Some(Tok::Punct('{')), _, _) => {
                    found("raw-colour", "a Color literal is a raw colour: paint with a theme class".into())
                }
                _ => {}
            },
            Tok::Ident(name) if name == "Rgba" => {
                if let (Some(Tok::Punct(':')), Some(Tok::Punct(':')), Some(Tok::Ident(f))) = (at(1), at(2), at(3))
                    && RGBA_CONSTRUCTORS.contains(&f.as_str())
                {
                    found("raw-colour", format!("Rgba::{f} makes a colour of its own: read one from the tokens"))
                }
            }
            Tok::Ident(name) if name == "color" && at(1) == Some(&Tok::Punct('!')) => {
                found("raw-colour", "color!(..) is a raw colour: paint with a theme class".into())
            }
            Tok::Ident(name) if name == "Duration" => {
                if let (
                    Some(Tok::Punct(':')),
                    Some(Tok::Punct(':')),
                    Some(Tok::Ident(f)),
                    Some(Tok::Punct('(')),
                    Some(Tok::Num(n)),
                ) = (at(1), at(2), at(3), at(4), at(5))
                    && f == "from_millis"
                    && at(6) == Some(&Tok::Punct(')'))
                    && !is_zero(n)
                {
                    found("raw-duration", format!("{n} ms is a raw duration: use t.motion.fast() / base() / slow()"))
                }
            }
            Tok::Punct('.') => {
                if let (Some(Tok::Ident(m)), Some(Tok::Punct('('))) = (at(1), at(2))
                    && SIZE_METHODS.contains(&m.as_str())
                    && let Some(end) = closing(&tokens, i + 2)
                    && let Some(n) = raw_number(&tokens[i + 3..end])
                {
                    let t = &tokens[i + 1];
                    out.push(Finding {
                        line: t.line,
                        column: t.column,
                        rule: "raw-size",
                        message: format!(
                            ".{m}({n}) is a raw size: use a token (t.size.space_md, ControlSize, IconSize…)"
                        ),
                    });
                }
            }
            _ => {}
        }
        i += 1;
    }
    // drop what an allow comment covers
    let allows: Vec<(usize, &Vec<String>)> = tokens
        .iter()
        .flat_map(|t| match &t.tok {
            Tok::Allow { rules, own_line: true } => vec![(t.line, rules), (t.line + 1, rules)],
            Tok::Allow { rules, own_line: false } => vec![(t.line, rules)],
            _ => vec![],
        })
        .collect();
    out.retain(|f| {
        !allows.iter().any(|(line, rules)| *line == f.line && (rules.is_empty() || rules.iter().any(|r| r == f.rule)))
    });
    out
}

fn is_hex_colour(s: &str) -> bool {
    let Some(hex) = s.strip_prefix('#') else { return false };
    matches!(hex.len(), 3 | 4 | 6 | 8) && hex.chars().all(|c| c.is_ascii_hexdigit())
}

fn is_zero(n: &str) -> bool {
    let digits: String = n.chars().take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '_').collect();
    !digits.is_empty() && digits.chars().all(|c| matches!(c, '0' | '.' | '_'))
}

/// The index of the `)` closing the `(` at `open`.
fn closing(tokens: &[Token], open: usize) -> Option<usize> {
    let mut depth = 0;
    for (k, t) in tokens.iter().enumerate().skip(open) {
        match t.tok {
            Tok::Punct('(') | Tok::Punct('[') | Tok::Punct('{') => depth += 1,
            Tok::Punct(')') | Tok::Punct(']') | Tok::Punct('}') => {
                depth -= 1;
                if depth == 0 {
                    return Some(k);
                }
            }
            _ => {}
        }
    }
    None
}

/// The first non-zero number when an argument is only numbers (and the
/// wrappers that hold them): `14`, `[0, 8]`, `Padding::from([4.0, 8.0])`.
/// `None` when it names anything else (a token) or is zero.
fn raw_number(arg: &[Token]) -> Option<String> {
    let mut first = None;
    for t in arg {
        match &t.tok {
            Tok::Ident(name) if WRAPPERS.contains(&name.as_str()) => {}
            Tok::Ident(_) | Tok::Str(_) => return None,
            Tok::Num(n) if first.is_none() && !is_zero(n) => first = Some(n.clone()),
            _ => {}
        }
    }
    first
}

/// `#[cfg(test)] mod … { … }` blocks, as token index ranges.
fn test_modules(tokens: &[Token]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let is = |k: usize, tok: Tok| tokens.get(k).map(|t| &t.tok) == Some(&tok);
    for k in 0..tokens.len() {
        let cfg_test = is(k, Tok::Punct('#'))
            && is(k + 1, Tok::Punct('['))
            && is(k + 2, Tok::Ident("cfg".into()))
            && is(k + 3, Tok::Punct('('))
            && is(k + 4, Tok::Ident("test".into()))
            && is(k + 5, Tok::Punct(')'))
            && is(k + 6, Tok::Punct(']'));
        if !cfg_test {
            continue;
        }
        // the item after the attribute: skip to its body
        let mut j = k + 7;
        while j < tokens.len() && !matches!(tokens[j].tok, Tok::Punct('{') | Tok::Punct(';')) {
            j += 1;
        }
        if is(j, Tok::Punct('{'))
            && let Some(end) = closing(tokens, j)
        {
            out.push((k, end));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(src: &str) -> Vec<&'static str> {
        scan(src).into_iter().map(|f| f.rule).collect()
    }

    #[test]
    fn raw_values_are_found() {
        let src = r##"
fn view() {
    let a = container(x).padding(12);
    let b = column![].spacing(8.0);
    let c = text("hi").size(14);
    let d = Color::from_rgb(1.0, 0.0, 0.0);
    let e = "#3b82f6";
    let f = row![].padding([0, 8]);
    let g = Duration::from_millis(150);
    let h = color!(0xff0000);
    let i = Padding::from([4.0, 8.0]);
    let j = x.padding(Padding::new(6.0));
}
"##;
        assert_eq!(
            rules(src),
            vec![
                "raw-size",
                "raw-size",
                "raw-size",
                "raw-colour",
                "hex-colour",
                "raw-size",
                "raw-duration",
                "raw-colour",
                "raw-size"
            ]
        );
        let f = &scan(src)[0];
        assert_eq!((f.line, f.column), (3, 26));
    }

    #[test]
    fn tokens_zero_and_arithmetic_pass() {
        let src = r##"
fn view() {
    let s = &tokens().size;
    container(x).padding(s.space_md).width(240);
    column![].spacing(s.space_s + s.space_xs).padding(0);
    row![].padding([0.0, s.space_md]).spacing(s.space_s * 2.0);
    button("Go").size(ControlSize::Lg);
    icon("x").size(IconSize::Md);
    let t = t.motion.base();
    let c = Color::TRANSPARENT;
    let w = window.size(Size::new(960.0, 640.0));
    let label = "#1 in the list";
    let ch = '#';
    let lifetime: &'static str = "a";
}
"##;
        assert_eq!(scan(src), vec![]);
    }

    #[test]
    fn allow_comments_and_test_modules_are_respected() {
        let src = r##"
fn view() {
    let a = x.padding(12); // ewe-lint: allow
    // ewe-lint: allow(raw-size)
    let b = x.spacing(3);
    let c = x.size(5); // ewe-lint: allow(raw-colour)
}
#[cfg(test)]
mod tests {
    fn t() { let a = x.padding(99); let b = "#fff"; }
}
"##;
        let found = scan(src);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!((found[0].rule, found[0].line), ("raw-size", 6));
    }

    #[test]
    fn comments_strings_and_raw_strings_hide_code() {
        let src = r####"
// x.padding(12) in a comment
/* x.padding(12) /* nested */ Color::BLACK */
let s = "x.padding(12)";
let r = r#"Color::WHITE "quoted" .size(3)"#;
let n = 1e-3;
let hex = 0xff;
"####;
        assert_eq!(scan(src), vec![]);
    }

    #[test]
    fn hex_colours_need_the_whole_string() {
        assert!(is_hex_colour("#fff") && is_hex_colour("#3b82f6cc") && is_hex_colour("#ABCD"));
        assert!(!is_hex_colour("#ff") && !is_hex_colour("#ggg") && !is_hex_colour("fff") && !is_hex_colour("#12345"));
    }

    #[test]
    fn scanning_a_folder_reports_relative_paths() {
        let dir = std::env::temp_dir().join(format!("cargo-ewe-lint-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("src/ui")).unwrap();
        std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
        std::fs::write(dir.join("src/ui/page.rs"), "fn v() { x.padding(10); }\n").unwrap();
        let r = scan_paths(&[dir.join("src")], &dir);
        assert_eq!(r["ok"], false);
        assert_eq!(r["files"], 2);
        assert_eq!(r["findings"][0]["file"], "src/ui/page.rs");
        assert_eq!(r["findings"][0]["code"], "fn v() { x.padding(10); }");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
