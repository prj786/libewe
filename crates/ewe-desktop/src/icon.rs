//! App icons through the icon theme (Icon Theme Specification 0.13): an
//! `Icon=` name becomes a file, looked up in the person's theme, its
//! `Inherits`, `hicolor`, then the pixmaps folders.
//!
//! The theme is the one ewe's `colorscheme.sh` writes for GTK
//! (`gtk-icon-theme-name` in `gtk-3.0/settings.ini`) — read, never written. It
//! is `Ewe-<hash>`: Papirus painted in the scheme's colours by ewe's
//! `ewe-icons`, a new name for every scheme and accent, so a new look is a new
//! theme ([`watch`] notices it). The lookup only `stat`s the candidate files
//! the theme's `index.theme` names: **never walk an icon theme** (Reversal had
//! 208,000 files — eep's lesson). Answers are cached per process.
//!
//! Draw the file with iced's `svg` / `image` widgets.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use crate::xdg;

const EXTENSIONS: [&str; 3] = ["png", "svg", "xpm"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DirType {
    Fixed,
    Scalable,
    Threshold,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SubDir {
    path: String,
    size: u32,
    scale: u32,
    min: u32,
    max: u32,
    threshold: u32,
    kind: DirType,
}

impl SubDir {
    fn matches(&self, size: u32, scale: u32) -> bool {
        if self.scale != scale {
            return false;
        }
        match self.kind {
            DirType::Fixed => self.size == size,
            DirType::Scalable => self.min <= size && size <= self.max,
            DirType::Threshold => self.size.abs_diff(size) <= self.threshold,
        }
    }

    fn distance(&self, size: u32, scale: u32) -> u32 {
        let want = size * scale;
        let (lo, hi) = match self.kind {
            DirType::Fixed => (self.size * self.scale, self.size * self.scale),
            DirType::Scalable => (self.min * self.scale, self.max * self.scale),
            DirType::Threshold => {
                (self.size.saturating_sub(self.threshold) * self.scale, (self.size + self.threshold) * self.scale)
            }
        };
        if want < lo { lo - want } else { want.saturating_sub(hi) }
    }
}

/// One theme's `index.theme`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ThemeIndex {
    /// The theme's folder name (`Adwaita`).
    pub name: String,
    /// `Inherits`: the themes to look in next, in order.
    pub inherits: Vec<String>,
    dirs: Vec<SubDir>,
}

impl ThemeIndex {
    /// Parse an `index.theme`.
    pub fn parse(name: &str, text: &str) -> ThemeIndex {
        let mut groups: HashMap<String, HashMap<String, String>> = HashMap::new();
        let mut current: Option<String> = None;
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(g) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                current = Some(g.to_string());
                groups.entry(g.to_string()).or_default();
                continue;
            }
            let (Some(g), Some((k, v))) = (&current, line.split_once('=')) else { continue };
            if let Some(m) = groups.get_mut(g) {
                m.entry(k.trim().to_string()).or_insert_with(|| v.trim().to_string());
            }
        }
        let head = groups.get("Icon Theme").cloned().unwrap_or_default();
        let list = |k: &str| -> Vec<String> {
            head.get(k)
                .map(|v| v.split(',').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect())
                .unwrap_or_default()
        };
        let mut names = list("Directories");
        names.extend(list("ScaledDirectories"));
        let mut dirs = Vec::new();
        for d in names {
            let Some(g) = groups.get(&d) else { continue };
            let num = |k: &str| g.get(k).and_then(|v| v.parse::<u32>().ok());
            let Some(size) = num("Size") else { continue };
            let kind = match g.get("Type").map(String::as_str) {
                Some("Fixed") => DirType::Fixed,
                Some("Scalable") => DirType::Scalable,
                _ => DirType::Threshold,
            };
            dirs.push(SubDir {
                path: d.clone(),
                size,
                scale: num("Scale").unwrap_or(1).max(1),
                min: num("MinSize").unwrap_or(size),
                max: num("MaxSize").unwrap_or(size),
                threshold: num("Threshold").unwrap_or(2),
                kind,
            });
        }
        ThemeIndex { name: name.to_string(), inherits: list("Inherits"), dirs }
    }
}

/// (theme, icon name, size, scale)
type LookupKey = (String, String, u32, u32);

/// An icon lookup over a fixed set of base folders, with its caches.
#[derive(Debug)]
pub struct Themes {
    bases: Vec<PathBuf>,
    pixmaps: Vec<PathBuf>,
    indexes: Mutex<HashMap<String, Option<Arc<ThemeIndex>>>>,
    found: Mutex<HashMap<LookupKey, Option<PathBuf>>>,
}

impl Themes {
    /// The spec's folders: `$XDG_DATA_HOME/icons`, `~/.icons`,
    /// `$XDG_DATA_DIRS/icons`, and `/usr/share/pixmaps` for the last resort.
    pub fn system() -> Themes {
        let mut bases = vec![xdg::data_home().join("icons"), xdg::home().join(".icons")];
        bases.extend(xdg::data_dirs().into_iter().map(|d| d.join("icons")));
        let mut pixmaps: Vec<PathBuf> = xdg::data_dirs().into_iter().map(|d| d.join("pixmaps")).collect();
        if !pixmaps.iter().any(|p| p == Path::new("/usr/share/pixmaps")) {
            pixmaps.push(PathBuf::from("/usr/share/pixmaps"));
        }
        Themes::with_dirs(bases, pixmaps)
    }

    /// Explicit folders (tests, sandboxes).
    pub fn with_dirs(bases: Vec<PathBuf>, pixmaps: Vec<PathBuf>) -> Themes {
        Themes { bases, pixmaps, indexes: Mutex::new(HashMap::new()), found: Mutex::new(HashMap::new()) }
    }

    fn index(&self, theme: &str) -> Option<Arc<ThemeIndex>> {
        if theme.is_empty() || theme.contains('/') || theme.starts_with('.') {
            return None;
        }
        let mut cache = self.indexes.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(hit) = cache.get(theme) {
            return hit.clone();
        }
        let parsed = self
            .bases
            .iter()
            .find_map(|b| std::fs::read_to_string(b.join(theme).join("index.theme")).ok())
            .map(|text| Arc::new(ThemeIndex::parse(theme, &text)));
        cache.insert(theme.to_string(), parsed.clone());
        parsed
    }

    fn lookup_in_theme(&self, theme: &ThemeIndex, name: &str, size: u32, scale: u32) -> Option<PathBuf> {
        let roots: Vec<PathBuf> = self.bases.iter().map(|b| b.join(&theme.name)).filter(|r| r.is_dir()).collect();
        let mut best: Option<(u32, PathBuf)> = None;
        for dir in &theme.dirs {
            for root in &roots {
                let folder = root.join(&dir.path);
                for ext in EXTENSIONS {
                    let file = folder.join(format!("{name}.{ext}"));
                    if !file.is_file() {
                        continue;
                    }
                    if dir.matches(size, scale) {
                        return Some(file);
                    }
                    let d = dir.distance(size, scale);
                    if best.as_ref().is_none_or(|(bd, _)| d < *bd) {
                        best = Some((d, file));
                    }
                }
            }
        }
        best.map(|(_, f)| f)
    }

    fn helper(&self, theme: &str, name: &str, size: u32, scale: u32, seen: &mut Vec<String>) -> Option<PathBuf> {
        if seen.iter().any(|s| s == theme) {
            return None;
        }
        seen.push(theme.to_string());
        let index = self.index(theme)?;
        if let Some(f) = self.lookup_in_theme(&index, name, size, scale) {
            return Some(f);
        }
        index.inherits.iter().find_map(|parent| self.helper(parent, name, size, scale, seen))
    }

    /// The file for `name` at `size`×`scale` in `theme` (then its parents,
    /// `hicolor`, the pixmaps). An absolute path is returned when it exists.
    pub fn lookup(&self, theme: &str, name: &str, size: u32, scale: u32) -> Option<PathBuf> {
        if name.is_empty() {
            return None;
        }
        if name.starts_with('/') {
            let p = PathBuf::from(name);
            return p.is_file().then_some(p);
        }
        if name.contains('/') {
            return None;
        }
        // legacy `Icon=foo.png`: the name without the extension
        let name = EXTENSIONS.iter().find_map(|e| name.strip_suffix(&format!(".{e}"))).unwrap_or(name);
        let key = (theme.to_string(), name.to_string(), size, scale.max(1));
        if let Some(hit) = self.found.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
            return hit.clone();
        }
        let mut seen = Vec::new();
        let scale = scale.max(1);
        let found = self
            .helper(theme, name, size, scale, &mut seen)
            .or_else(|| self.helper("hicolor", name, size, scale, &mut seen))
            .or_else(|| {
                self.pixmaps
                    .iter()
                    .chain(self.bases.iter())
                    .find_map(|d| EXTENSIONS.iter().map(|e| d.join(format!("{name}.{e}"))).find(|f| f.is_file()))
            });
        self.found.lock().unwrap_or_else(|e| e.into_inner()).insert(key, found.clone());
        found
    }

    /// Forget cached answers (after an icon theme change).
    pub fn clear(&self) {
        self.indexes.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.found.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
}

/// `gtk-icon-theme-name` from a GTK `settings.ini`.
pub fn parse_gtk_settings(text: &str) -> Option<String> {
    let mut in_settings = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_settings = line == "[Settings]";
            continue;
        }
        if !in_settings {
            continue;
        }
        if let Some((k, v)) = line.split_once('=')
            && k.trim() == "gtk-icon-theme-name"
        {
            let v = v.trim().trim_matches('"').trim();
            if !v.is_empty() {
                return Some(v.to_string());
            }
        }
    }
    None
}

/// The person's icon theme: `$EWE_ICON_THEME`, else GTK's `settings.ini`
/// (gtk-3.0, then gtk-4.0), else `hicolor`.
pub fn theme_name() -> String {
    if let Ok(t) = std::env::var("EWE_ICON_THEME")
        && !t.is_empty()
    {
        return t;
    }
    for v in ["gtk-3.0", "gtk-4.0"] {
        if let Ok(text) = std::fs::read_to_string(xdg::config_home().join(v).join("settings.ini"))
            && let Some(name) = parse_gtk_settings(&text)
        {
            return name;
        }
    }
    "hicolor".into()
}

fn shared() -> &'static Themes {
    static THEMES: OnceLock<Themes> = OnceLock::new();
    THEMES.get_or_init(Themes::system)
}

fn cached_theme_name() -> &'static std::sync::Mutex<Option<String>> {
    static NAME: OnceLock<std::sync::Mutex<Option<String>>> = OnceLock::new();
    NAME.get_or_init(|| std::sync::Mutex::new(None))
}

/// The file of icon `name` (an `Icon=` value) at `size` logical pixels and
/// `scale`, in the person's theme. Cached for the process, the theme name
/// too (it is two `settings.ini` reads; `view` asks per icon).
pub fn lookup(name: &str, size: u32, scale: u32) -> Option<PathBuf> {
    let theme = {
        let mut cached = cached_theme_name().lock().unwrap_or_else(|e| e.into_inner());
        cached.get_or_insert_with(theme_name).clone()
    };
    shared().lookup(&theme, name, size, scale)
}

/// Forget cached lookups and the theme name (call when the theme or the
/// accent changed).
pub fn clear_cache() {
    shared().clear();
    *cached_theme_name().lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// The files that say which icons are on screen: GTK's settings (the theme's
/// name) and what ewe's `ewe-icons` painted last (the same theme gains the
/// icons of an app installed since).
#[cfg(feature = "watch")]
fn state_files(config: &Path) -> Vec<PathBuf> {
    vec![config.join("gtk-3.0/settings.ini"), config.join("quickshell/icon-theme.json")]
}

/// Call `on_change` (on the watch's own thread) after the person's icons
/// changed: another icon theme — every new scheme or accent is one — or new
/// drawings in it. Call [`clear_cache`] then, and draw again. Rewriting those
/// files as they were is no change. `None` when neither folder exists.
#[cfg(feature = "watch")]
pub fn watch<F>(on_change: F) -> Option<crate::conf::Watch>
where
    F: FnMut() + Send + 'static,
{
    watch_in(&xdg::config_home(), crate::conf::SETTLE, on_change)
}

#[cfg(feature = "watch")]
fn watch_in<F>(config: &Path, settle: std::time::Duration, mut on_change: F) -> Option<crate::conf::Watch>
where
    F: FnMut() + Send + 'static,
{
    let files = state_files(config);
    let read = {
        let files = files.clone();
        move || {
            let name = std::fs::read_to_string(&files[0]).ok().and_then(|t| parse_gtk_settings(&t));
            (name, std::fs::read(&files[1]).ok())
        }
    };
    let mut last = read();
    crate::watch::watch_files(files, settle, move || {
        let now = read();
        if now != last {
            last = now;
            on_change();
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "watch")]
    #[test]
    fn a_new_theme_name_or_new_drawings_wake_the_watch() {
        use std::time::Duration;
        let dir = tempfile::tempdir().unwrap();
        let (gtk, qs) = (dir.path().join("gtk-3.0"), dir.path().join("quickshell"));
        std::fs::create_dir_all(&gtk).unwrap();
        std::fs::create_dir_all(&qs).unwrap();
        let ini = |font: &str, theme: &str| format!("[Settings]\ngtk-font-name={font}\ngtk-icon-theme-name={theme}\n");
        std::fs::write(gtk.join("settings.ini"), ini("Geist 11", "Ewe-aaaaaaaa")).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let _w = watch_in(dir.path(), Duration::from_millis(50), move || {
            let _ = tx.send(());
        })
        .expect("watched");
        let woke = |ms| rx.recv_timeout(Duration::from_millis(ms)).is_ok();
        std::fs::write(gtk.join("settings.ini"), ini("Geist 12", "Ewe-aaaaaaaa")).unwrap();
        std::fs::write(qs.join("theme-tokens.json"), "{}").unwrap();
        assert!(!woke(500), "the same icons");
        std::fs::write(gtk.join("settings.ini"), ini("Geist 12", "Ewe-bbbbbbbb")).unwrap();
        assert!(woke(3000), "another theme");
        std::fs::write(qs.join("icon-theme.json"), "{\"apps\": {}}").unwrap();
        assert!(woke(3000), "an app's icon came in");
        std::fs::write(qs.join("icon-theme.json"), "{\"apps\": {}}").unwrap();
        assert!(!woke(500), "written again as it was");
    }

    const INDEX: &str = "[Icon Theme]
Name=Test
Inherits=Parent,hicolor
Directories=16x16/apps,48x48/apps,scalable/apps,32x32@2/apps

[16x16/apps]
Size=16
Type=Fixed

[48x48/apps]
Size=48
Type=Threshold

[scalable/apps]
Size=48
MinSize=8
MaxSize=512
Type=Scalable

[32x32@2/apps]
Size=32
Scale=2
Type=Fixed
";

    fn touch(p: PathBuf) -> PathBuf {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, b"x").unwrap();
        p
    }

    #[test]
    fn index_parses() {
        let t = ThemeIndex::parse("Test", INDEX);
        assert_eq!(t.inherits, vec!["Parent", "hicolor"]);
        assert_eq!(t.dirs.len(), 4);
        assert_eq!(t.dirs[2].kind, DirType::Scalable);
        assert_eq!(t.dirs[3].scale, 2);
        assert!(t.dirs[1].matches(47, 1) && !t.dirs[1].matches(52, 1));
        assert_eq!(t.dirs[0].distance(24, 1), 8);
        assert_eq!(t.dirs[2].distance(1024, 1), 512);
    }

    #[test]
    fn lookups_follow_the_spec() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("icons");
        let pix = dir.path().join("pixmaps");
        std::fs::create_dir_all(base.join("Test")).unwrap();
        std::fs::write(base.join("Test/index.theme"), INDEX).unwrap();
        std::fs::create_dir_all(base.join("Parent")).unwrap();
        std::fs::write(
            base.join("Parent/index.theme"),
            "[Icon Theme]\nName=Parent\nInherits=Test\nDirectories=apps\n[apps]\nSize=64\nType=Fixed\n",
        )
        .unwrap();
        std::fs::create_dir_all(base.join("hicolor")).unwrap();
        std::fs::write(
            base.join("hicolor/index.theme"),
            "[Icon Theme]\nName=Hicolor\nDirectories=48x48/apps\n[48x48/apps]\nSize=48\nType=Threshold\n",
        )
        .unwrap();

        let small = touch(base.join("Test/16x16/apps/files.png"));
        let scal = touch(base.join("Test/scalable/apps/files.svg"));
        let hi2 = touch(base.join("Test/32x32@2/apps/files.png"));
        let parent = touch(base.join("Parent/apps/only-parent.png"));
        let hicolor = touch(base.join("hicolor/48x48/apps/only-hicolor.png"));
        let pixmap = touch(pix.join("legacy.xpm"));
        let themes = Themes::with_dirs(vec![base.clone()], vec![pix.clone()]);

        assert_eq!(themes.lookup("Test", "files", 16, 1), Some(small.clone()));
        assert_eq!(themes.lookup("Test", "files", 64, 1), Some(scal.clone()), "scalable covers 64");
        assert_eq!(themes.lookup("Test", "files", 32, 2), Some(hi2));
        assert_eq!(themes.lookup("Test", "files.png", 16, 1), Some(small), "a legacy extension is dropped");
        assert_eq!(themes.lookup("Test", "only-parent", 24, 1), Some(parent), "Inherits (with a loop back)");
        assert_eq!(themes.lookup("Test", "only-hicolor", 48, 1), Some(hicolor.clone()));
        assert_eq!(themes.lookup("Missing-Theme", "only-hicolor", 48, 1), Some(hicolor), "hicolor always");
        assert_eq!(themes.lookup("Test", "legacy", 48, 1), Some(pixmap));
        assert_eq!(themes.lookup("Test", "nothing", 48, 1), None);
        assert_eq!(themes.lookup("Test", scal.to_str().unwrap(), 48, 1), Some(scal), "absolute paths");
        assert_eq!(themes.lookup("Test", "../etc/passwd", 48, 1), None);
        assert_eq!(themes.lookup("../..", "x", 48, 1), None);
    }

    #[test]
    fn closest_size_when_nothing_matches() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("icons");
        std::fs::create_dir_all(base.join("T")).unwrap();
        std::fs::write(
            base.join("T/index.theme"),
            "[Icon Theme]\nDirectories=16,128\n[16]\nSize=16\nType=Fixed\n[128]\nSize=128\nType=Fixed\n",
        )
        .unwrap();
        touch(base.join("T/16/a.png"));
        let big = touch(base.join("T/128/a.png"));
        let themes = Themes::with_dirs(vec![base], vec![]);
        assert_eq!(themes.lookup("T", "a", 96, 1), Some(big));
    }

    #[test]
    fn gtk_settings() {
        let text = "[Settings]\ngtk-theme-name=adw-gtk3-dark\ngtk-icon-theme-name=Ewe-8a6a0f70\n";
        assert_eq!(parse_gtk_settings(text).as_deref(), Some("Ewe-8a6a0f70"));
        assert_eq!(parse_gtk_settings("[Other]\ngtk-icon-theme-name=X\n"), None);
        assert_eq!(parse_gtk_settings("[Settings]\ngtk-icon-theme-name = \"Papirus\"\n").as_deref(), Some("Papirus"));
    }
}
