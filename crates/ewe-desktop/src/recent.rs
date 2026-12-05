//! `$XDG_DATA_HOME/recently-used.xbel`, read and written the way GTK's
//! GtkRecentManager does, so ewe Browser's Home, the file picker and the shell
//! see what libewe apps opened (ported from ewe-app-core, without chrono).
//!
//! [`add`] parses the file, bumps (or adds) the entry for the path, drops
//! entries older than GTK's default max age (30 days) and writes the whole
//! thing back atomically, mode `0600`.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::xdg;

/// Entries older than this are dropped on write (GTK's default).
pub const MAX_AGE_DAYS: u64 = 30;

/// One application that opened a bookmark.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Application {
    /// The app's name, as the app gave it.
    pub name: String,
    /// The command that opened it (`'imv %u'`).
    pub exec: String,
    /// When this app last opened it (an ISO 8601 stamp, UTC).
    pub modified: String,
    /// How many times this app opened it.
    pub count: u32,
}

/// One recently used file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bookmark {
    /// The file's URI (`file:///home/me/a%20b.png`).
    pub href: String,
    /// When it was first added (an ISO 8601 stamp, UTC).
    pub added: String,
    /// When it was last opened or changed.
    pub modified: String,
    /// When it was last visited.
    pub visited: String,
    /// The content type, when known.
    pub mime: Option<String>,
    /// A title to show instead of the file name.
    pub title: Option<String>,
    /// A description.
    pub desc: Option<String>,
    /// Only the apps in `applications` should show it.
    pub private: bool,
    /// The groups it belongs to.
    pub groups: Vec<String>,
    /// The apps that opened it.
    pub applications: Vec<Application>,
}

impl Bookmark {
    /// The local path, for a `file://` entry.
    pub fn path(&self) -> Option<PathBuf> {
        xdg::path_from_uri(&self.href)
    }

    /// When it was last used.
    pub fn modified_at(&self) -> Option<SystemTime> {
        parse_stamp(&self.modified)
    }
}

/// `$XDG_DATA_HOME/recently-used.xbel`.
pub fn xbel_path() -> PathBuf {
    xdg::data_home().join("recently-used.xbel")
}

// ---------------------------------------------------------------------------
// Time stamps (RFC 3339, UTC, microseconds — GTK's format)
// ---------------------------------------------------------------------------

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = m as i64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// `2026-11-19T15:00:00.000000Z`.
pub fn stamp(t: SystemTime) -> String {
    let d = t.duration_since(UNIX_EPOCH).unwrap_or_default();
    let secs = d.as_secs() as i64;
    let (y, m, day) = civil_from_days(secs.div_euclid(86400));
    let rem = secs.rem_euclid(86400);
    format!("{y:04}-{m:02}-{day:02}T{:02}:{:02}:{:02}.{:06}Z", rem / 3600, rem / 60 % 60, rem % 60, d.subsec_micros())
}

/// Parse an RFC 3339 stamp (`Z` or `±hh:mm`, optional fraction).
pub fn parse_stamp(s: &str) -> Option<SystemTime> {
    let s = s.trim();
    let num = |a: usize, b: usize| s.get(a..b)?.parse::<i64>().ok();
    if s.len() < 20 || s.as_bytes()[4] != b'-' || s.as_bytes()[10] != b'T' {
        return None;
    }
    let (y, mo, d, h, mi, se) = (num(0, 4)?, num(5, 7)?, num(8, 10)?, num(11, 13)?, num(14, 16)?, num(17, 19)?);
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || se > 60 {
        return None;
    }
    let mut rest = &s[19..];
    let mut micros = 0i64;
    if let Some(frac) = rest.strip_prefix('.') {
        let digits: String = frac.chars().take_while(char::is_ascii_digit).collect();
        rest = &frac[digits.len()..];
        let padded = format!("{:0<6}", &digits[..digits.len().min(6)]);
        micros = padded.parse().ok()?;
    }
    let offset = match rest {
        "Z" | "z" => 0,
        o if o.len() == 6 && o.is_ascii() && (o.starts_with('+') || o.starts_with('-')) => {
            // `get`, not `[..]`: the file is shared with every GTK app and hand-editable
            let sign = if o.starts_with('-') { -1 } else { 1 };
            sign * (o.get(1..3)?.parse::<i64>().ok()? * 3600 + o.get(4..6)?.parse::<i64>().ok()? * 60)
        }
        _ => return None,
    };
    let secs = days_from_civil(y, mo as u32, d as u32) * 86400 + h * 3600 + mi * 60 + se - offset;
    let secs = u64::try_from(secs).ok()?;
    Some(UNIX_EPOCH + Duration::from_secs(secs) + Duration::from_micros(micros as u64))
}

// ---------------------------------------------------------------------------
// The file
// ---------------------------------------------------------------------------

/// Parse the text of a `recently-used.xbel`; garbage is an empty list.
pub fn parse(text: &str) -> Vec<Bookmark> {
    let Ok(doc) = roxmltree::Document::parse(text) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for node in doc.root_element().children().filter(|n| n.has_tag_name("bookmark")) {
        let attr = |name: &str| node.attribute(name).unwrap_or("").to_string();
        let href = attr("href");
        if href.is_empty() {
            continue;
        }
        let mut b = Bookmark {
            href,
            added: attr("added"),
            modified: attr("modified"),
            visited: attr("visited"),
            mime: None,
            title: None,
            desc: None,
            private: false,
            groups: Vec::new(),
            applications: Vec::new(),
        };
        for child in node.children() {
            match child.tag_name().name() {
                "title" => b.title = child.text().map(str::to_string),
                "desc" => b.desc = child.text().map(str::to_string),
                "info" => {
                    for meta in child.children().filter(|n| n.has_tag_name("metadata")) {
                        for item in meta.children() {
                            match item.tag_name().name() {
                                "mime-type" => b.mime = item.attribute("type").map(str::to_string),
                                "private" => b.private = true,
                                "groups" => {
                                    b.groups = item
                                        .children()
                                        .filter(|n| n.has_tag_name("group"))
                                        .filter_map(|n| n.text().map(str::to_string))
                                        .collect()
                                }
                                "applications" => {
                                    b.applications = item
                                        .children()
                                        .filter(|n| n.has_tag_name("application"))
                                        .map(|n| Application {
                                            name: n.attribute("name").unwrap_or("").to_string(),
                                            exec: n.attribute("exec").unwrap_or("").to_string(),
                                            modified: n.attribute("modified").unwrap_or("").to_string(),
                                            count: n.attribute("count").and_then(|c| c.parse().ok()).unwrap_or(1),
                                        })
                                        .collect()
                                }
                                _ => {}
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        out.push(b);
    }
    out
}

fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(c),
        }
    }
    out
}

/// The text GTK writes for these bookmarks.
pub fn render(items: &[Bookmark]) -> String {
    use std::fmt::Write;
    let mut s = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<xbel version=\"1.0\"\n      xmlns:bookmark=\"http://www.freedesktop.org/standards/desktop-bookmarks\"\n      xmlns:mime=\"http://www.freedesktop.org/standards/shared-mime-info\"\n>\n",
    );
    for b in items {
        let _ = writeln!(
            s,
            "  <bookmark href=\"{}\" added=\"{}\" modified=\"{}\" visited=\"{}\">",
            esc(&b.href),
            esc(&b.added),
            esc(&b.modified),
            esc(&b.visited)
        );
        if let Some(t) = &b.title {
            let _ = writeln!(s, "    <title>{}</title>", esc(t));
        }
        if let Some(d) = &b.desc {
            let _ = writeln!(s, "    <desc>{}</desc>", esc(d));
        }
        s.push_str("    <info>\n      <metadata owner=\"http://freedesktop.org\">\n");
        if let Some(m) = &b.mime {
            let _ = writeln!(s, "        <mime:mime-type type=\"{}\"/>", esc(m));
        }
        if !b.groups.is_empty() {
            s.push_str("        <bookmark:groups>\n");
            for g in &b.groups {
                let _ = writeln!(s, "          <bookmark:group>{}</bookmark:group>", esc(g));
            }
            s.push_str("        </bookmark:groups>\n");
        }
        if b.private {
            s.push_str("        <bookmark:private/>\n");
        }
        s.push_str("        <bookmark:applications>\n");
        for a in &b.applications {
            let _ = writeln!(
                s,
                "          <bookmark:application name=\"{}\" exec=\"{}\" modified=\"{}\" count=\"{}\"/>",
                esc(&a.name),
                esc(&a.exec),
                esc(&a.modified),
                a.count
            );
        }
        s.push_str("        </bookmark:applications>\n      </metadata>\n    </info>\n  </bookmark>\n");
    }
    s.push_str("</xbel>\n");
    s
}

/// Every recent file, most recently used first.
pub fn list() -> Vec<Bookmark> {
    let mut items = std::fs::read_to_string(xbel_path()).map(|t| parse(&t)).unwrap_or_default();
    items.sort_by_key(|b| std::cmp::Reverse(b.modified_at()));
    items
}

/// Record that this app opened `path` (`mime` when known). The app's name and
/// binary come from [`crate::init`].
pub fn add(path: &Path, mime: Option<&str>) -> std::io::Result<()> {
    let (name, binary) = match crate::identity() {
        Some(i) => (i.name.to_string(), i.id.to_string()),
        None => {
            let id = crate::app_id();
            (id.clone(), id)
        }
    };
    add_at(&xbel_path(), path, mime, &name, &binary, SystemTime::now())
}

/// The real operation: read, bump, prune, write. `app_binary` is what `Exec` runs.
pub fn add_at(
    xbel: &Path,
    path: &Path,
    mime: Option<&str>,
    app_name: &str,
    app_binary: &str,
    now: SystemTime,
) -> std::io::Result<()> {
    let existing = match std::fs::read_to_string(xbel) {
        Ok(t) => {
            let items = parse(&t);
            if items.is_empty() && !t.trim().is_empty() && !t.contains("<xbel") {
                // not an xbel file at all: leave the shared history alone rather than overwrite it
                return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "recently-used.xbel is not XBEL"));
            }
            items
        }
        Err(_) => Vec::new(),
    };
    let href = xdg::file_uri(path);
    let stamp_now = stamp(now);
    let exec = format!("'{app_binary} %u'");
    let cutoff = now.checked_sub(Duration::from_secs(MAX_AGE_DAYS * 86400)).unwrap_or(UNIX_EPOCH);
    let mut old: Option<Bookmark> = None;
    let mut items: Vec<Bookmark> = Vec::with_capacity(existing.len() + 1);
    for b in existing {
        if b.href == href {
            old = Some(b);
        } else if parse_stamp(&b.modified).is_none_or(|m| m >= cutoff) {
            items.push(b);
        }
    }
    let mut entry = old.unwrap_or_else(|| Bookmark {
        href: href.clone(),
        added: stamp_now.clone(),
        modified: stamp_now.clone(),
        visited: stamp_now.clone(),
        mime: None,
        title: None,
        desc: None,
        private: false,
        groups: Vec::new(),
        applications: Vec::new(),
    });
    entry.modified = stamp_now.clone();
    entry.visited = stamp_now.clone();
    if let Some(m) = mime {
        entry.mime = Some(m.to_string());
    }
    match entry.applications.iter_mut().find(|a| a.name == app_name) {
        Some(a) => {
            a.count += 1;
            a.modified = stamp_now.clone();
            a.exec = exec;
        }
        None => {
            entry.applications.push(Application { name: app_name.to_string(), exec, modified: stamp_now, count: 1 })
        }
    }
    items.push(entry);
    crate::state::write_atomic(xbel, render(&items).as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    const GTK_SAMPLE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<xbel version="1.0"
      xmlns:bookmark="http://www.freedesktop.org/standards/desktop-bookmarks"
      xmlns:mime="http://www.freedesktop.org/standards/shared-mime-info"
>
  <bookmark href="file:///home/me/old.pdf" added="2020-01-01T10:00:00.000000Z" modified="2020-01-02T10:00:00.000000Z" visited="2020-01-02T10:00:00.000000Z">
    <info>
      <metadata owner="http://freedesktop.org">
        <mime:mime-type type="application/pdf"/>
        <bookmark:applications>
          <bookmark:application name="Zathura" exec="&apos;zathura %u&apos;" modified="2020-01-02T10:00:00.000000Z" count="2"/>
        </bookmark:applications>
      </metadata>
    </info>
  </bookmark>
  <bookmark href="file:///home/me/a%20b.png" added="2026-11-18T10:00:00.000000Z" modified="2026-11-18T10:00:00.000000Z" visited="2026-11-18T10:00:00.000000Z">
    <title>a b &amp; ფოტო</title>
    <info>
      <metadata owner="http://freedesktop.org">
        <mime:mime-type type="image/png"/>
        <bookmark:groups>
          <bookmark:group>Graphics</bookmark:group>
        </bookmark:groups>
        <bookmark:private/>
        <bookmark:applications>
          <bookmark:application name="imv" exec="&apos;imv %u&apos;" modified="2026-11-18T10:00:00.000000Z" count="1"/>
        </bookmark:applications>
      </metadata>
    </info>
  </bookmark>
</xbel>
"#;

    fn at(s: &str) -> SystemTime {
        parse_stamp(s).unwrap()
    }

    #[test]
    fn stamps_round_trip() {
        let t = at("2026-11-19T15:00:00.000000Z");
        assert_eq!(stamp(t), "2026-11-19T15:00:00.000000Z");
        assert_eq!(stamp(at("2024-02-29T23:59:59.123456Z")), "2024-02-29T23:59:59.123456Z");
        assert_eq!(stamp(at("2026-11-19T17:00:00+02:00")), "2026-11-19T15:00:00.000000Z");
        assert_eq!(stamp(at("1970-01-01T00:00:00Z")), "1970-01-01T00:00:00.000000Z");
        assert_eq!(stamp(at("2026-12-05T08:30:00.5Z")), "2026-12-05T08:30:00.500000Z");
        assert!(parse_stamp("yesterday").is_none());
        assert!(parse_stamp("2026-13-01T00:00:00Z").is_none());
        // a 6-byte offset that is not 6 ASCII chars must not slice inside a char
        assert!(parse_stamp("2026-11-19T17:00:00+ფ12").is_none());
        assert!(parse_stamp("2026-11-19T17:00:00+0x:00").is_none());
        assert_eq!(at("2026-11-19T15:00:00Z").duration_since(UNIX_EPOCH).unwrap().as_secs(), 1_795_100_400);
    }

    #[test]
    fn parses_gtk_output_and_round_trips() {
        let items = parse(GTK_SAMPLE);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].mime.as_deref(), Some("application/pdf"));
        assert_eq!(items[0].applications[0].exec, "'zathura %u'");
        assert_eq!(items[0].applications[0].count, 2);
        assert_eq!(items[1].title.as_deref(), Some("a b & ფოტო"));
        assert_eq!(items[1].groups, vec!["Graphics"]);
        assert!(items[1].private);
        assert_eq!(items[1].path(), Some(PathBuf::from("/home/me/a b.png")));
        assert_eq!(parse(&render(&items)), items);
        assert!(parse("garbage").is_empty());
    }

    #[test]
    fn add_bumps_prunes_and_writes_atomically() {
        let dir = tempfile::tempdir().unwrap();
        let xbel = dir.path().join("share").join("recently-used.xbel");
        std::fs::create_dir_all(xbel.parent().unwrap()).unwrap();
        std::fs::write(&xbel, GTK_SAMPLE).unwrap();
        let now = at("2026-11-19T15:00:00Z");

        add_at(&xbel, Path::new("/home/me/new file.mkv"), Some("video/x-matroska"), "ewe Player", "ewe-player", now)
            .unwrap();
        let items = parse(&std::fs::read_to_string(&xbel).unwrap());
        assert_eq!(items.len(), 2, "the 2020 entry is older than 30 days");
        assert_eq!(items[0].href, "file:///home/me/a%20b.png");
        let n = &items[1];
        assert_eq!(n.href, "file:///home/me/new%20file.mkv");
        assert_eq!(n.added, "2026-11-19T15:00:00.000000Z");
        assert_eq!(n.applications[0].exec, "'ewe-player %u'");

        let later = now + Duration::from_secs(300);
        add_at(&xbel, Path::new("/home/me/a b.png"), None, "ewe Viewer", "ewe-viewer", later).unwrap();
        add_at(&xbel, Path::new("/home/me/a b.png"), None, "ewe Viewer", "ewe-viewer", later).unwrap();
        let items = parse(&std::fs::read_to_string(&xbel).unwrap());
        let p = &items[1];
        assert_eq!(p.href, "file:///home/me/a%20b.png");
        assert_eq!(p.added, "2026-11-18T10:00:00.000000Z");
        assert_eq!(p.modified, "2026-11-19T15:05:00.000000Z");
        assert_eq!(p.mime.as_deref(), Some("image/png"));
        assert_eq!(p.applications.len(), 2);
        assert_eq!(p.applications[1].count, 2);

        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&xbel).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::read_dir(xbel.parent().unwrap()).unwrap().count(), 1, "no temp left");

        let fresh = dir.path().join("fresh").join("recently-used.xbel");
        add_at(&fresh, Path::new("/x/y.txt"), Some("text/plain"), "ewe Viewer", "ewe-viewer", now).unwrap();
        assert_eq!(parse(&std::fs::read_to_string(&fresh).unwrap()).len(), 1);
    }
}
