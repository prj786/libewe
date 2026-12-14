//! The wire formats files travel in — reading what other apps send, writing
//! what they expect. Pure functions, no Wayland: everything here is unit
//! tested.
//!
//! - `text/uri-list` (RFC 2483): one URI per line, CRLF (LF accepted), `#`
//!   comments. Files are `file:///path`, with `file://localhost/path` and an
//!   empty host both meaning this machine; a URI with another host is not a
//!   local file and is skipped. Paths are percent-decoded bytewise, so a
//!   name that is not UTF-8 survives.
//! - `x-special/gnome-copied-files` (Nautilus, Nemo, Caja, ewe Files): the
//!   word `copy` or `cut` on the first line, then URIs one per line.
//! - `application/x-kde-cutselection` (Dolphin): `1` when the files were cut.
//! - `text/plain`: a last resort both ways — read only when every non-empty
//!   line is an absolute path or a `file:` URI; written as paths, one per line.

use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

/// The MIME types a files transfer offers, best first. The receiving side
/// picks the first one it knows.
pub const URI_LIST: &str = "text/uri-list";
/// GNOME's copied-files list: the operation (copy or cut) plus the URIs.
pub const GNOME_COPIED_FILES: &str = "x-special/gnome-copied-files";
/// KDE's flag for a cut: `1` cut, `0` copy.
pub const KDE_CUT_SELECTION: &str = "application/x-kde-cutselection";
/// Plain text, UTF-8.
pub const TEXT_UTF8: &str = "text/plain;charset=utf-8";
/// Plain text, no charset (older apps).
pub const TEXT_PLAIN: &str = "text/plain";
/// X11's UTF-8 text atom, still offered by GTK and Qt.
pub const UTF8_STRING: &str = "UTF8_STRING";

/// What a drop or a paste offers, in the order we prefer to read it.
pub const READ_ORDER: &[&str] = &[GNOME_COPIED_FILES, URI_LIST, TEXT_UTF8, TEXT_PLAIN, UTF8_STRING];

/// The first type of `READ_ORDER` an offer has.
pub fn pick_mime(offered: &[String]) -> Option<&str> {
    READ_ORDER.iter().find_map(|want| offered.iter().find(|m| m == want).map(String::as_str))
}

/// Whether a MIME type carries files (not only text).
pub fn carries_files(mime: &str) -> bool {
    mime == URI_LIST || mime == GNOME_COPIED_FILES
}

/// What files travel as: the MIME types a drag or a copy offers, best first.
pub fn offered_mimes(cut: bool) -> Vec<String> {
    let mut v = vec![GNOME_COPIED_FILES.to_string(), URI_LIST.to_string()];
    if cut {
        v.push(KDE_CUT_SELECTION.to_string());
    }
    v.push(TEXT_UTF8.to_string());
    v.push(TEXT_PLAIN.to_string());
    v.push(UTF8_STRING.to_string());
    v
}

// ---------------------------------------------------------------------------
// Percent encoding
// ---------------------------------------------------------------------------

/// Percent-decode bytewise (`%E1%83%A1` is three bytes; a `%` that starts no
/// escape stays).
pub fn percent_decode(s: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        if s[i] == b'%'
            && i + 2 < s.len()
            && let (Some(h), Some(l)) = (hex(s[i + 1]), hex(s[i + 2]))
        {
            out.push(h << 4 | l);
            i += 3;
            continue;
        }
        out.push(s[i]);
        i += 1;
    }
    out
}

fn hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Percent-encode a path for a `file:` URI: unreserved characters and `/`
/// stay, everything else (spaces, `%`, `#`, `?`, non-ASCII) is escaped, as
/// `g_filename_to_uri` does.
pub fn percent_encode_path(path: &Path) -> String {
    let mut out = String::new();
    for &b in path.as_os_str().as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// file: URIs
// ---------------------------------------------------------------------------

/// The local path of a `file:` URI, or `None` when it is not one (another
/// scheme, another host, a relative form).
pub fn file_uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file:")?;
    // file:///p (empty host), file://localhost/p, file://host/p (not ours), file:/p (sloppy)
    let path = if let Some(after) = rest.strip_prefix("//") {
        let slash = after.find('/')?;
        let host = &after[..slash];
        if !(host.is_empty() || host.eq_ignore_ascii_case("localhost")) {
            return None;
        }
        &after[slash..]
    } else if rest.starts_with('/') {
        rest
    } else {
        return None;
    };
    // the fragment and query never belong to a file
    let path = path.split(['#', '?']).next().unwrap_or(path);
    let bytes = percent_decode(path.as_bytes());
    Some(PathBuf::from(OsString::from_vec(bytes)))
}

/// A `file:///…` URI for an absolute path.
pub fn path_to_file_uri(path: &Path) -> String {
    format!("file://{}", percent_encode_path(path))
}

/// A line that is an absolute path or a file URI, as a path.
fn path_line(line: &str) -> Option<PathBuf> {
    if line.starts_with('/') { Some(PathBuf::from(line)) } else { file_uri_to_path(line) }
}

// ---------------------------------------------------------------------------
// Reading
// ---------------------------------------------------------------------------

/// Split on LF, drop a trailing CR, skip empty lines.
fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).filter(|l| !l.is_empty())
}

/// The local files of a `text/uri-list`. Comments and non-file URIs are
/// skipped; the order is kept; a URI that appears twice is one file.
pub fn parse_uri_list(text: &str) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for line in lines(text) {
        if line.starts_with('#') {
            continue;
        }
        if let Some(p) = file_uri_to_path(line.trim())
            && !out.contains(&p)
        {
            out.push(p);
        }
    }
    out
}

/// The URIs of a `text/uri-list` that are not `file:` URIs (http(s) links,
/// say), one per line in the list's order, each once; `None` when there are
/// none. Comment lines (`#`, RFC 2483) are skipped.
fn uri_list_links(text: &str) -> Option<String> {
    let mut out: Vec<&str> = Vec::new();
    for line in lines(text) {
        let l = line.trim();
        let file = l.get(..5).is_some_and(|s| s.eq_ignore_ascii_case("file:"));
        if l.is_empty() || l.starts_with('#') || file || out.contains(&l) {
            continue;
        }
        out.push(l);
    }
    (!out.is_empty()).then(|| out.join("\n"))
}

/// A GNOME copied-files list: whether it was a cut, and the files.
pub fn parse_gnome_list(text: &str) -> Option<(bool, Vec<PathBuf>)> {
    let mut it = lines(text);
    let cut = match it.next()?.trim() {
        "cut" => true,
        "copy" => false,
        // an older Nautilus wrote the URIs only
        first => {
            let mut rest = Vec::new();
            if let Some(p) = file_uri_to_path(first) {
                rest.push(p);
            }
            rest.extend(it.filter_map(file_uri_to_path));
            return (!rest.is_empty()).then_some((false, rest));
        }
    };
    let mut paths: Vec<PathBuf> = Vec::new();
    for l in it {
        if let Some(p) = file_uri_to_path(l.trim())
            && !paths.contains(&p)
        {
            paths.push(p);
        }
    }
    Some((cut, paths))
}

/// Whether a KDE cut-selection value says "cut".
pub fn parse_kde_cut(text: &str) -> bool {
    text.trim() == "1"
}

/// Paths from text, only when every non-empty line is an absolute path or a
/// file URI (so a sentence pasted as text never becomes a file).
pub fn parse_path_text(text: &str) -> Option<Vec<PathBuf>> {
    let mut out = Vec::new();
    for l in lines(text) {
        out.push(path_line(l.trim())?);
    }
    (!out.is_empty()).then_some(out)
}

/// What arrived, read by its type: files when the type carries them, text
/// otherwise (text that is only paths counts as files too).
pub fn parse_by_mime(mime: &str, bytes: &[u8]) -> Parsed {
    let text = String::from_utf8_lossy(bytes);
    match mime {
        GNOME_COPIED_FILES => match parse_gnome_list(&text) {
            Some((cut, paths)) => Parsed { paths, cut, text: None },
            None => Parsed::default(),
        },
        URI_LIST => {
            let paths = parse_uri_list(&text);
            // no files: the links it carries (one dragged out of a browser) as
            // text, for an app that takes links; a file list stays a file list
            let text = if paths.is_empty() { uri_list_links(&text) } else { None };
            Parsed { paths, cut: false, text }
        }
        _ => match parse_path_text(&text) {
            Some(paths) => Parsed { paths, cut: false, text: None },
            None => Parsed { paths: Vec::new(), cut: false, text: Some(text.into_owned()) },
        },
    }
}

/// The result of reading one offer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Parsed {
    pub paths: Vec<PathBuf>,
    pub cut: bool,
    pub text: Option<String>,
}

// ---------------------------------------------------------------------------
// Writing
// ---------------------------------------------------------------------------

/// A `text/uri-list`: `file:` URIs, CRLF after each (RFC 2483).
pub fn write_uri_list(paths: &[PathBuf]) -> Vec<u8> {
    let mut s = String::new();
    for p in paths {
        s.push_str(&path_to_file_uri(p));
        s.push_str("\r\n");
    }
    s.into_bytes()
}

/// A GNOME copied-files list: `copy` or `cut`, then the URIs, LF-separated,
/// no trailing newline (what Nautilus writes and reads).
pub fn write_gnome_list(paths: &[PathBuf], cut: bool) -> Vec<u8> {
    let mut s = String::from(if cut { "cut" } else { "copy" });
    for p in paths {
        s.push('\n');
        s.push_str(&path_to_file_uri(p));
    }
    s.into_bytes()
}

/// KDE's cut flag.
pub fn write_kde_cut(cut: bool) -> Vec<u8> {
    (if cut { "1" } else { "0" }).as_bytes().to_vec()
}

/// Plain text: paths one per line.
pub fn write_path_text(paths: &[PathBuf]) -> Vec<u8> {
    let mut s = String::new();
    for (i, p) in paths.iter().enumerate() {
        if i > 0 {
            s.push('\n');
        }
        s.push_str(&p.to_string_lossy());
    }
    s.into_bytes()
}

/// The bytes to send for one requested type, or `None` for a type we did not
/// offer.
pub fn write_by_mime(mime: &str, paths: &[PathBuf], cut: bool) -> Option<Vec<u8>> {
    match mime {
        URI_LIST => Some(write_uri_list(paths)),
        GNOME_COPIED_FILES => Some(write_gnome_list(paths, cut)),
        KDE_CUT_SELECTION => Some(write_kde_cut(cut)),
        TEXT_UTF8 | TEXT_PLAIN | UTF8_STRING => Some(write_path_text(paths)),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Text (iced's clipboard)
// ---------------------------------------------------------------------------

/// What text travels as on the clipboard, best first — what iced's clipboard
/// offered and read before libewe served it (smithay-clipboard's three).
pub const TEXT_ORDER: &[&str] = &[TEXT_UTF8, UTF8_STRING, TEXT_PLAIN];

/// The first type of [`TEXT_ORDER`] an offer has.
pub fn pick_text_mime(offered: &[String]) -> Option<&str> {
    TEXT_ORDER.iter().find_map(|want| offered.iter().find(|m| m == want).map(String::as_str))
}

/// Text that arrived as `mime`: UTF-8 (a stray byte becomes U+FFFD), and
/// for the `text/plain` types lines end in LF — RFC 2046 puts CRLF on the
/// wire, every editor wants LF. `UTF8_STRING` (X11's) is taken as it is.
pub fn text_from_bytes(mime: &str, bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    if mime == UTF8_STRING { text.into_owned() } else { text.replace("\r\n", "\n").replace('\r', "\n") }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    #[test]
    fn uri_list_reads_spaces_unicode_percent_crlf_comments_and_hosts() {
        let text = "# a comment\r\nfile:///home/me/My%20Report.pdf\r\nfile://localhost/tmp/%E1%83%A1.txt\r\n\
                    file://otherhost/not/ours\r\nhttps://example.org/x\r\nfile:///tmp/100%25.txt\nfile:///tmp/100%25.txt\r\n";
        assert_eq!(
            parse_uri_list(text),
            vec![p("/home/me/My Report.pdf"), p("/tmp/ს.txt"), p("/tmp/100%.txt")],
            "the other host, the https URI and the duplicate are skipped"
        );
        assert_eq!(parse_uri_list("file:///a#frag?q=1"), vec![p("/a")]);
        assert_eq!(parse_uri_list("file:/sloppy/form"), vec![p("/sloppy/form")]);
        assert!(parse_uri_list("not a uri\n").is_empty());
    }

    #[test]
    fn uri_list_keeps_bytes_that_are_not_utf8() {
        let paths = parse_uri_list("file:///tmp/%FF%FEname");
        assert_eq!(paths[0].as_os_str().as_bytes(), b"/tmp/\xFF\xFEname");
    }

    #[test]
    fn gnome_list_reads_copy_cut_and_the_bare_form() {
        assert_eq!(parse_gnome_list("cut\nfile:///a/b%20c\nfile:///d"), Some((true, vec![p("/a/b c"), p("/d")])));
        assert_eq!(parse_gnome_list("copy\r\nfile:///a\r\n"), Some((false, vec![p("/a")])));
        assert_eq!(parse_gnome_list("file:///x\nfile:///y"), Some((false, vec![p("/x"), p("/y")])));
        assert_eq!(parse_gnome_list(""), None);
        assert_eq!(parse_gnome_list("hello"), None);
    }

    #[test]
    fn kde_flag_and_text_fallback() {
        assert!(parse_kde_cut("1\n"));
        assert!(!parse_kde_cut("0"));
        assert_eq!(parse_path_text("/a\nfile:///b%20c\r\n"), Some(vec![p("/a"), p("/b c")]));
        assert_eq!(parse_path_text("/a\nhello world"), None, "a sentence is not a file");
        assert_eq!(parse_path_text(""), None);
    }

    #[test]
    fn a_uri_list_without_files_gives_its_links_as_text() {
        // a link dragged out of a browser: its URIs, one per line, each once
        let l = parse_by_mime(
            URI_LIST,
            b"# dragged from a browser\r\nhttps://www.youtube.com/watch?v=x\r\nhttps://example.org/a.mp4\r\nhttps://www.youtube.com/watch?v=x\r\n",
        );
        assert_eq!(
            l,
            Parsed {
                paths: vec![],
                cut: false,
                text: Some("https://www.youtube.com/watch?v=x\nhttps://example.org/a.mp4".into())
            }
        );
        // a list with files is a file list, as before: its links are not text
        let mixed = parse_by_mime(URI_LIST, b"file:///a\r\nhttps://example.org/\r\n");
        assert_eq!(mixed, Parsed { paths: vec![p("/a")], cut: false, text: None });
        // another host's file is neither a file here nor a link; a comment is nothing
        assert_eq!(parse_by_mime(URI_LIST, b"file://nas/film.mkv\r\n"), Parsed::default());
        assert_eq!(parse_by_mime(URI_LIST, b"# only a comment\r\n"), Parsed::default());
    }

    #[test]
    fn parse_by_mime_prefers_files_and_keeps_text_as_text() {
        let g = parse_by_mime(GNOME_COPIED_FILES, b"cut\nfile:///a");
        assert_eq!(g, Parsed { paths: vec![p("/a")], cut: true, text: None });
        let u = parse_by_mime(URI_LIST, b"file:///a\r\nfile:///b\r\n");
        assert_eq!(u.paths, vec![p("/a"), p("/b")]);
        let t = parse_by_mime(TEXT_UTF8, "just words".as_bytes());
        assert_eq!(t, Parsed { paths: vec![], cut: false, text: Some("just words".into()) });
        let tp = parse_by_mime(TEXT_PLAIN, b"/only/a/path");
        assert_eq!(tp.paths, vec![p("/only/a/path")]);
        assert_eq!(pick_mime(&["text/plain".into(), "text/uri-list".into()]).unwrap(), URI_LIST);
        assert_eq!(
            pick_mime(&["text/uri-list".into(), "x-special/gnome-copied-files".into()]).unwrap(),
            GNOME_COPIED_FILES
        );
        assert_eq!(pick_mime(&["image/png".into()]), None);
    }

    #[test]
    fn writing_escapes_and_round_trips() {
        let paths = vec![p("/home/me/My Report.pdf"), p("/tmp/ს 100%.txt"), p("/a#b?c")];
        let uri = String::from_utf8(write_uri_list(&paths)).unwrap();
        assert_eq!(
            uri,
            "file:///home/me/My%20Report.pdf\r\nfile:///tmp/%E1%83%A1%20100%25.txt\r\nfile:///a%23b%3Fc\r\n"
        );
        assert_eq!(parse_uri_list(&uri), paths);
        let gnome = String::from_utf8(write_gnome_list(&paths, true)).unwrap();
        assert!(gnome.starts_with("cut\nfile:///home/me/My%20Report.pdf\n"));
        assert!(!gnome.ends_with('\n'));
        assert_eq!(parse_gnome_list(&gnome), Some((true, paths.clone())));
        assert_eq!(write_kde_cut(true), b"1");
        assert_eq!(write_path_text(&paths[..2]), b"/home/me/My Report.pdf\n/tmp/\xE1\x83\xA1 100%.txt");
        assert_eq!(write_by_mime("image/png", &paths, false), None);
        assert_eq!(parse_path_text(std::str::from_utf8(&write_path_text(&paths)).unwrap()), Some(paths.clone()));
    }

    #[test]
    fn offered_types_in_order() {
        let copy = offered_mimes(false);
        assert_eq!(copy[0], GNOME_COPIED_FILES);
        assert_eq!(copy[1], URI_LIST);
        assert!(!copy.iter().any(|m| m == KDE_CUT_SELECTION));
        assert!(offered_mimes(true).iter().any(|m| m == KDE_CUT_SELECTION));
        assert!(carries_files(URI_LIST) && !carries_files(TEXT_PLAIN));
    }

    #[test]
    fn text_is_read_in_the_clipboards_order_with_lf_line_ends() {
        let offer = |m: &[&str]| m.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        // UTF-8 first, whatever order the source lists them in
        assert_eq!(pick_text_mime(&offer(&[TEXT_PLAIN, UTF8_STRING, TEXT_UTF8])), Some(TEXT_UTF8));
        assert_eq!(pick_text_mime(&offer(&["TEXT", TEXT_PLAIN, UTF8_STRING])), Some(UTF8_STRING));
        // a charset-less text/plain only as the fallback
        assert_eq!(pick_text_mime(&offer(&[URI_LIST, TEXT_PLAIN])), Some(TEXT_PLAIN));
        // files alone, an image: no text
        assert_eq!(pick_text_mime(&offer(&[URI_LIST, GNOME_COPIED_FILES])), None);
        assert_eq!(pick_text_mime(&offer(&["image/png"])), None);
        assert_eq!(text_from_bytes(TEXT_UTF8, b"a\r\nb\rc\nd"), "a\nb\nc\nd");
        assert_eq!(text_from_bytes(TEXT_PLAIN, "ს\r\n".as_bytes()), "ს\n");
        assert_eq!(text_from_bytes(UTF8_STRING, b"a\r\nb"), "a\r\nb", "X11's type is taken as it is");
        assert_eq!(text_from_bytes(TEXT_UTF8, b"a\xffb"), "a\u{fffd}b");
    }
}
