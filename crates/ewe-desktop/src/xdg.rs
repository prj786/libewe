//! The XDG base directories, the user directories and `file://` URIs.
//!
//! Everything is read from the environment on every call: tests point the
//! variables at temp dirs, and a relative value is ignored as the spec says.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// `$HOME` (`/` when unset).
pub fn home() -> PathBuf {
    std::env::var_os("HOME").filter(|h| !h.is_empty()).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

fn absolute(v: Option<OsString>) -> Option<PathBuf> {
    v.filter(|v| !v.is_empty()).map(PathBuf::from).filter(|p| p.is_absolute())
}

fn base(var: &str, fallback: &[&str]) -> PathBuf {
    absolute(std::env::var_os(var)).unwrap_or_else(|| {
        let mut p = home();
        p.extend(fallback);
        p
    })
}

fn list(var: &str, fallback: &[&str]) -> Vec<PathBuf> {
    let from_env: Vec<PathBuf> = std::env::var_os(var)
        .map(|v| std::env::split_paths(&v).filter(|p| p.is_absolute()).collect())
        .unwrap_or_default();
    if from_env.is_empty() { fallback.iter().map(PathBuf::from).collect() } else { from_env }
}

/// `$XDG_CONFIG_HOME` (`~/.config`).
pub fn config_home() -> PathBuf {
    base("XDG_CONFIG_HOME", &[".config"])
}

/// `$XDG_DATA_HOME` (`~/.local/share`).
pub fn data_home() -> PathBuf {
    base("XDG_DATA_HOME", &[".local", "share"])
}

/// `$XDG_CACHE_HOME` (`~/.cache`).
pub fn cache_home() -> PathBuf {
    base("XDG_CACHE_HOME", &[".cache"])
}

/// `$XDG_STATE_HOME` (`~/.local/state`).
pub fn state_home() -> PathBuf {
    base("XDG_STATE_HOME", &[".local", "state"])
}

/// `$XDG_RUNTIME_DIR`, when the session has one (gone at sign-out).
pub fn runtime_dir() -> Option<PathBuf> {
    absolute(std::env::var_os("XDG_RUNTIME_DIR"))
}

/// `$XDG_DATA_DIRS` (`/usr/local/share:/usr/share`).
pub fn data_dirs() -> Vec<PathBuf> {
    list("XDG_DATA_DIRS", &["/usr/local/share", "/usr/share"])
}

/// `$XDG_CONFIG_DIRS` (`/etc/xdg`).
pub fn config_dirs() -> Vec<PathBuf> {
    list("XDG_CONFIG_DIRS", &["/etc/xdg"])
}

/// `$XDG_DATA_HOME` then every `$XDG_DATA_DIRS`: where to look for shared data,
/// most important first.
pub fn data_search() -> Vec<PathBuf> {
    let mut out = vec![data_home()];
    for d in data_dirs() {
        if !out.contains(&d) {
            out.push(d);
        }
    }
    out
}

/// `$XDG_CONFIG_HOME` then every `$XDG_CONFIG_DIRS`.
pub fn config_search() -> Vec<PathBuf> {
    let mut out = vec![config_home()];
    for d in config_dirs() {
        if !out.contains(&d) {
            out.push(d);
        }
    }
    out
}

/// `$XDG_CURRENT_DESKTOP`, lowercased, in order (`["hyprland"]` on ewe).
pub fn current_desktops() -> Vec<String> {
    std::env::var("XDG_CURRENT_DESKTOP")
        .map(|v| v.split(':').filter(|s| !s.is_empty()).map(str::to_ascii_lowercase).collect())
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// User directories (user-dirs.dirs)
// ---------------------------------------------------------------------------

/// The well-known folders of `xdg-user-dirs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UserDir {
    /// `XDG_DESKTOP_DIR` (`~/Desktop`).
    Desktop,
    /// `XDG_DOCUMENTS_DIR` (`~/Documents`).
    Documents,
    /// `XDG_DOWNLOAD_DIR` (`~/Downloads`).
    Download,
    /// `XDG_MUSIC_DIR` (`~/Music`).
    Music,
    /// `XDG_PICTURES_DIR` (`~/Pictures`).
    Pictures,
    /// `XDG_PUBLICSHARE_DIR` (`~/Public`).
    PublicShare,
    /// `XDG_TEMPLATES_DIR` (`~/Templates`).
    Templates,
    /// `XDG_VIDEOS_DIR` (`~/Videos`).
    Videos,
}

impl UserDir {
    /// Every user directory, in this order.
    pub const ALL: [UserDir; 8] = [
        UserDir::Desktop,
        UserDir::Documents,
        UserDir::Download,
        UserDir::Music,
        UserDir::Pictures,
        UserDir::PublicShare,
        UserDir::Templates,
        UserDir::Videos,
    ];

    /// The `XDG_<NAME>_DIR` key.
    pub fn key(self) -> &'static str {
        match self {
            UserDir::Desktop => "XDG_DESKTOP_DIR",
            UserDir::Documents => "XDG_DOCUMENTS_DIR",
            UserDir::Download => "XDG_DOWNLOAD_DIR",
            UserDir::Music => "XDG_MUSIC_DIR",
            UserDir::Pictures => "XDG_PICTURES_DIR",
            UserDir::PublicShare => "XDG_PUBLICSHARE_DIR",
            UserDir::Templates => "XDG_TEMPLATES_DIR",
            UserDir::Videos => "XDG_VIDEOS_DIR",
        }
    }

    fn default_name(self) -> &'static str {
        match self {
            UserDir::Desktop => "Desktop",
            UserDir::Documents => "Documents",
            UserDir::Download => "Downloads",
            UserDir::Music => "Music",
            UserDir::Pictures => "Pictures",
            UserDir::PublicShare => "Public",
            UserDir::Templates => "Templates",
            UserDir::Videos => "Videos",
        }
    }
}

/// Parse `user-dirs.dirs` (`XDG_MUSIC_DIR="$HOME/Music"`). A value that names
/// `$HOME` itself means "not set" (xdg-user-dirs' way of disabling one).
pub fn parse_user_dirs(text: &str, home: &Path) -> HashMap<String, PathBuf> {
    let mut out = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        let value = value.trim();
        let Some(value) = value.strip_prefix('"').and_then(|v| v.strip_suffix('"')) else { continue };
        let value = value.replace("\\\"", "\"");
        let path = if let Some(rest) = value.strip_prefix("$HOME") {
            let rest = rest.trim_start_matches('/');
            if rest.is_empty() {
                continue;
            }
            home.join(rest)
        } else if value.starts_with('/') {
            PathBuf::from(value)
        } else {
            continue;
        };
        out.insert(key.trim().to_string(), path);
    }
    out
}

/// A user directory: `user-dirs.dirs`, else `~/<English name>` when that exists.
pub fn user_dir(which: UserDir) -> Option<PathBuf> {
    let home = home();
    let text = std::fs::read_to_string(config_home().join("user-dirs.dirs")).unwrap_or_default();
    if let Some(p) = parse_user_dirs(&text, &home).remove(which.key()) {
        return Some(p);
    }
    let fallback = home.join(which.default_name());
    fallback.is_dir().then_some(fallback)
}

// ---------------------------------------------------------------------------
// file:// URIs
// ---------------------------------------------------------------------------

/// `file://` URI for an absolute path, escaped the way GLib's
/// `g_filename_to_uri` does (what GTK writes into recently-used.xbel and what
/// the thumbnail spec hashes).
pub fn file_uri(path: &Path) -> String {
    use percent_encoding::{AsciiSet, CONTROLS, utf8_percent_encode};
    // g_escape_uri_string with UNSAFE_PATH: unreserved chars, `/` and
    // `!$&'()*+,:;=@` stay; space and `"#%<>?[\]^`{|}` are escaped.
    const UNSAFE: &AsciiSet = &CONTROLS
        .add(b' ')
        .add(b'"')
        .add(b'#')
        .add(b'%')
        .add(b'<')
        .add(b'>')
        .add(b'?')
        .add(b'[')
        .add(b'\\')
        .add(b']')
        .add(b'^')
        .add(b'`')
        .add(b'{')
        .add(b'|')
        .add(b'}');
    let text = path.to_string_lossy();
    format!("file://{}", utf8_percent_encode(&text, UNSAFE))
}

/// The local path of a `file://` URI (`file:///a%20b`, `file://localhost/x`).
/// Any other scheme, a remote host or a relative path is `None`.
pub fn path_from_uri(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let path = rest.strip_prefix("localhost").unwrap_or(rest);
    if !path.starts_with('/') {
        return None;
    }
    let bytes: Vec<u8> = percent_encoding::percent_decode_str(path).collect();
    use std::os::unix::ffi::OsStringExt;
    Some(PathBuf::from(OsString::from_vec(bytes)))
}

/// `scheme:` of a URI (`https`, `mailto`), lowercased; `None` for a plain path.
pub fn uri_scheme(s: &str) -> Option<String> {
    let (scheme, _) = s.split_once(':')?;
    let ok = scheme.len() >= 2
        && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    ok.then(|| scheme.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_uri_escapes_like_glib() {
        assert_eq!(file_uri(Path::new("/home/me/My Files/a b#1.png")), "file:///home/me/My%20Files/a%20b%231.png");
        assert_eq!(file_uri(Path::new("/x/ü.txt")), "file:///x/%C3%BC.txt");
        assert_eq!(file_uri(Path::new("/x/a+b,c.txt")), "file:///x/a+b,c.txt");
        assert_eq!(file_uri(Path::new("/x/ფაილი.txt")), "file:///x/%E1%83%A4%E1%83%90%E1%83%98%E1%83%9A%E1%83%98.txt");
    }

    #[test]
    fn uris_round_trip_to_paths() {
        for p in ["/home/me/My Files/a b#1.png", "/x/ფაილი.txt", "/a/100%.txt"] {
            assert_eq!(path_from_uri(&file_uri(Path::new(p))), Some(PathBuf::from(p)));
        }
        assert_eq!(path_from_uri("file://localhost/x/y"), Some(PathBuf::from("/x/y")));
        assert_eq!(path_from_uri("file://otherhost/x"), None);
        assert_eq!(path_from_uri("https://x.y/z"), None);
    }

    #[test]
    fn schemes() {
        assert_eq!(uri_scheme("https://x").as_deref(), Some("https"));
        assert_eq!(uri_scheme("mailto:a@b").as_deref(), Some("mailto"));
        assert_eq!(uri_scheme("/home/me:x"), None);
        assert_eq!(uri_scheme("C:/x"), None);
        assert_eq!(uri_scheme("a b:c"), None);
    }

    #[test]
    fn user_dirs_parse() {
        let home = Path::new("/home/me");
        let text = "# written by xdg-user-dirs-update\nXDG_DESKTOP_DIR=\"$HOME/Desktop\"\nXDG_DOWNLOAD_DIR=\"$HOME/Downloads\"\nXDG_MUSIC_DIR=\"/data/Music\"\nXDG_TEMPLATES_DIR=\"$HOME/\"\nXDG_PICTURES_DIR=\"$HOME/ჩემი სურათები\"\nbroken line\n";
        let dirs = parse_user_dirs(text, home);
        assert_eq!(dirs["XDG_DESKTOP_DIR"], PathBuf::from("/home/me/Desktop"));
        assert_eq!(dirs["XDG_MUSIC_DIR"], PathBuf::from("/data/Music"));
        assert_eq!(dirs["XDG_PICTURES_DIR"], PathBuf::from("/home/me/ჩემი სურათები"));
        assert!(!dirs.contains_key("XDG_TEMPLATES_DIR"), "$HOME itself = disabled");
        assert_eq!(dirs.len(), 4);
    }
}
