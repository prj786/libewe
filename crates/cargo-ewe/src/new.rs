//! `cargo ewe new <app-id>`: a complete ewe app from the templates in
//! `crates/cargo-ewe/templates/`.
//!
//! Templates are plain files with `{{key}}` placeholders and `{{#section}}…
//! {{/section}}` blocks (`shell`, `single`). A marker alone on its line takes
//! its line with it.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};

/// Where libewe lives when no `--path` is given.
pub const LIBEWE_GIT: &str = "https://github.com/prj786/libewe";

/// Every file a new app gets: its path (templated) and its text.
const FILES: &[(&str, &str)] = &[
    ("Cargo.toml", include_str!("../templates/Cargo.toml.tmpl")),
    ("rustfmt.toml", include_str!("../templates/rustfmt.toml")),
    (".gitignore", include_str!("../templates/gitignore")),
    ("README.md", include_str!("../templates/README.md.tmpl")),
    ("LICENSE", include_str!("../../../LICENSE")),
    ("src/main.rs", include_str!("../templates/src/main.rs.tmpl")),
    ("src/lib.rs", include_str!("../templates/src/lib.rs.tmpl")),
    ("src/app.rs", ""), // the shell or the single-window app, below
    ("src/prefs.rs", include_str!("../templates/src/prefs.rs.tmpl")),
    ("i18n/en/{{app_id}}.ftl", include_str!("../templates/i18n/en.ftl.tmpl")),
    ("i18n/ka/{{app_id}}.ftl", include_str!("../templates/i18n/ka.ftl.tmpl")),
    ("data/{{app_id}}.desktop", include_str!("../templates/data/app.desktop.tmpl")),
    ("data/icons/{{app_id}}.svg", include_str!("../templates/data/icon.svg.tmpl")),
    ("data/licenses/GEIST-LICENSE", include_str!("../../../assets/fonts/GEIST-LICENSE")),
    ("data/licenses/LUCIDE-LICENSE", include_str!("../../../assets/fonts/LUCIDE-LICENSE")),
    ("packaging/PKGBUILD", include_str!("../templates/packaging/PKGBUILD.tmpl")),
    (".github/workflows/ci.yml", include_str!("../templates/ci.yml.tmpl")),
    ("tests/ui.rs", include_str!("../templates/tests/ui.rs.tmpl")),
    ("examples/shots.rs", include_str!("../templates/examples/shots.rs.tmpl")),
];
const APP_SHELL: &str = include_str!("../templates/src/app_shell.rs.tmpl");
const APP_SINGLE: &str = include_str!("../templates/src/app_single.rs.tmpl");

/// The sections templates know.
const SECTIONS: &[&str] = &["shell", "single"];

/// Names the template uses itself: an app type may not take one.
const TAKEN: &[&str] = &[
    "App",
    "Message",
    "Page",
    "Prefs",
    "ViewState",
    "Core",
    "Task",
    "Element",
    "Subscription",
    "Settings",
    "State",
    "Shots",
    "Theme",
    "Conf",
    "ConfError",
    "Size",
];

/// What to generate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spec {
    pub id: String,
    pub name: String,
    pub single: bool,
    pub libewe: Source,
}

/// Where the app gets libewe from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    Git { url: String, pin: Option<(&'static str, String)> },
    Path(PathBuf),
}

impl Source {
    fn dependency(&self, test: bool) -> String {
        let features = if test { ", features = [\"test-utils\"]" } else { "" };
        match self {
            Source::Git { url, pin } => {
                let pin = pin.as_ref().map(|(k, v)| format!(", {k} = {}", toml_str(v))).unwrap_or_default();
                format!("{{ git = {}{pin}{features} }}", toml_str(url))
            }
            Source::Path(p) => format!("{{ path = {}{features} }}", toml_str(&p.display().to_string())),
        }
    }

    /// The `[patch.crates-io]` entry for one of libewe's vendored crates
    /// (`third_party/<name>`) from the same source: the same git pin (cargo
    /// finds the package in the repository), or the checkout's own copy.
    fn vendored(&self, name: &str) -> String {
        match self {
            Source::Git { .. } => self.dependency(false),
            Source::Path(crate_dir) => {
                let rel = Path::new("third_party").join(name);
                // the checkout's root: the crate dir is <root>/crates/libewe
                let dir = crate_dir
                    .ancestors()
                    .map(|d| d.join(&rel))
                    .find(|d| d.join("Cargo.toml").is_file())
                    .unwrap_or_else(|| crate_dir.join("../..").join(&rel));
                format!("{{ path = {} }}", toml_str(&dir.display().to_string()))
            }
        }
    }

    fn json(&self) -> Value {
        match self {
            Source::Git { url, pin } => {
                let mut v = json!({"git": url});
                if let Some((k, val)) = pin {
                    v[*k] = json!(val);
                }
                v
            }
            Source::Path(p) => json!({"path": p.display().to_string()}),
        }
    }
}

fn toml_str(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// `cargo ewe new <app-id> [--name NAME] [--shell|--single] [--path LIBEWE]
/// [--git URL] [--branch B|--tag T|--rev R] [--dir PARENT] [--no-git]`
pub fn run(args: Vec<String>) -> Value {
    let mut id = None;
    let mut name = None;
    let mut single = false;
    let mut path = None;
    let mut git = LIBEWE_GIT.to_string();
    let mut pin = None;
    let mut parent = None;
    let mut init_git = true;
    let mut args = args.into_iter();
    while let Some(a) = args.next() {
        let mut value =
            |flag: &str| args.next().ok_or_else(|| json!({"ok": false, "error": format!("{flag} needs a value")}));
        match a.as_str() {
            "--name" => match value("--name") {
                Ok(v) => name = Some(v),
                Err(e) => return e,
            },
            "--shell" => single = false,
            "--single" => single = true,
            "--path" => match value("--path") {
                Ok(v) => path = Some(v),
                Err(e) => return e,
            },
            "--git" => match value("--git") {
                Ok(v) => git = v,
                Err(e) => return e,
            },
            "--branch" | "--tag" | "--rev" => match value(&a) {
                Ok(v) => pin = Some((a[2..].to_string(), v)),
                Err(e) => return e,
            },
            "--dir" => match value("--dir") {
                Ok(v) => parent = Some(v),
                Err(e) => return e,
            },
            "--no-git" => init_git = false,
            flag if flag.starts_with('-') => return json!({"ok": false, "error": format!("unknown option {flag:?}")}),
            other if id.is_none() => id = Some(other.to_string()),
            other => return json!({"ok": false, "error": format!("one app at a time: {other:?}")}),
        }
    }
    let Some(id) = id else {
        return json!({"ok": false, "error": "name the app: cargo ewe new ewe-notes", "usage": crate::USAGE});
    };
    if let Err(e) = check_id(&id) {
        return json!({"ok": false, "error": e});
    }
    let name = name.unwrap_or_else(|| product_name(&id));
    if name.trim().is_empty() || name.contains(['"', '\\', '\n', '\r', '{', '}']) {
        return json!({"ok": false, "error": "the name can't be empty or hold quotes, backslashes, braces or line breaks"});
    }
    let libewe = match path {
        Some(p) => match libewe_crate(Path::new(&p)) {
            Ok(dir) => Source::Path(dir),
            Err(e) => return json!({"ok": false, "error": e}),
        },
        None => {
            let pin = pin.map(|(k, v)| {
                let k: &'static str = match k.as_str() {
                    "branch" => "branch",
                    "tag" => "tag",
                    _ => "rev",
                };
                (k, v)
            });
            Source::Git { url: git, pin }
        }
    };
    let spec = Spec { id: id.clone(), name, single, libewe };
    let parent = match parent {
        Some(p) => PathBuf::from(p),
        None => std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
    };
    let dir = parent.join(&id);
    if dir.exists() && std::fs::read_dir(&dir).map(|mut d| d.next().is_some()).unwrap_or(true) {
        return json!({"ok": false, "error": format!("{} already exists and is not empty", dir.display())});
    }
    let files = match write(&spec, &dir) {
        Ok(f) => f,
        Err(e) => return json!({"ok": false, "error": e}),
    };
    // a local libewe: start from its lock file, so the app builds with the
    // versions libewe is tested with (cargo adds and drops what differs)
    let mut locked = false;
    if let Source::Path(crate_dir) = &spec.libewe
        && let Some(lock) = crate_dir.ancestors().map(|d| d.join("Cargo.lock")).find(|p| p.is_file())
    {
        locked = std::fs::copy(lock, dir.join("Cargo.lock")).is_ok();
    }
    let formatted = Command::new(crate::project::cargo_bin())
        .args(["fmt", "--all"])
        .current_dir(&dir)
        .output()
        .is_ok_and(|o| o.status.success());
    let git = init_git
        && !inside_git(&parent)
        && Command::new("git").args(["init", "-q"]).current_dir(&dir).status().is_ok_and(|s| s.success());
    let dir = dir.canonicalize().unwrap_or(dir);
    json!({
        "ok": true,
        "app": spec.id,
        "name": spec.name,
        "type": type_name(&spec.id),
        "layout": if spec.single { "single" } else { "shell" },
        "dir": dir.display().to_string(),
        "libewe": spec.libewe.json(),
        "files": files,
        "lockfile": locked,
        "formatted": formatted,
        "git": git,
        "next": [format!("cd {}", dir.display()), "cargo run".to_string(), "cargo ewe check".to_string(), "cargo ewe shot".to_string()],
    })
}

/// Write every file of `spec` under `dir`; the relative paths written.
pub fn write(spec: &Spec, dir: &Path) -> Result<Vec<String>, String> {
    let vars = vars(spec);
    let on: Vec<&str> = vec![if spec.single { "single" } else { "shell" }];
    let mut written = Vec::new();
    for (path, text) in FILES {
        let text = match *path {
            "src/app.rs" if spec.single => APP_SINGLE,
            "src/app.rs" => APP_SHELL,
            _ => text,
        };
        let rel = render(path, &vars, &on);
        // the licence texts are copied as they are
        let body = if rel == "LICENSE" || rel.starts_with("data/licenses/") {
            text.to_string()
        } else {
            render(text, &vars, &on)
        };
        let target = dir.join(&rel);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        std::fs::write(&target, body).map_err(|e| format!("{}: {e}", target.display()))?;
        written.push(rel);
    }
    Ok(written)
}

fn vars(spec: &Spec) -> Vec<(&'static str, String)> {
    vec![
        ("app_id", spec.id.clone()),
        ("name", spec.name.clone()),
        ("crate", spec.id.replace('-', "_")),
        ("Type", type_name(&spec.id)),
        ("slug", slug(&spec.id)),
        ("libewe", spec.libewe.dependency(false)),
        ("libewe_test", spec.libewe.dependency(true)),
        ("clipboard_wayland", spec.libewe.vendored("clipboard_wayland")),
    ]
}

/// Fill `{{key}}`s and keep or drop `{{#section}}…{{/section}}` blocks.
pub fn render(template: &str, vars: &[(&str, String)], on: &[&str]) -> String {
    // whole-line markers first: they take their line
    let mut kept = Vec::new();
    let mut stack: Vec<bool> = Vec::new();
    for line in template.split_inclusive('\n') {
        let t = line.trim();
        if let Some(name) = t.strip_prefix("{{#").and_then(|r| r.strip_suffix("}}")).filter(|n| SECTIONS.contains(n)) {
            stack.push(on.contains(&name));
            continue;
        }
        if t.strip_prefix("{{/").and_then(|r| r.strip_suffix("}}")).is_some_and(|n| SECTIONS.contains(&n)) {
            stack.pop();
            continue;
        }
        if stack.iter().all(|k| *k) {
            kept.push(line);
        }
    }
    let mut text: String = kept.concat();
    // then markers inside a line
    for name in SECTIONS {
        let (open, close) = (format!("{{{{#{name}}}}}"), format!("{{{{/{name}}}}}"));
        while let Some(a) = text.find(&open) {
            let Some(b) = text[a..].find(&close).map(|k| a + k) else { break };
            if on.contains(name) {
                text.replace_range(b..b + close.len(), "");
                text.replace_range(a..a + open.len(), "");
            } else {
                text.replace_range(a..b + close.len(), "");
            }
        }
    }
    for (key, value) in vars {
        text = text.replace(&format!("{{{{{key}}}}}"), value);
    }
    text
}

/// An app id is a binary name, a Wayland app id and a desktop file name:
/// lowercase letters and digits in `-`-separated words, starting with a letter.
pub fn check_id(id: &str) -> Result<(), String> {
    let ok = id.len() <= 64
        && id.starts_with(|c: char| c.is_ascii_lowercase())
        && id.split('-').all(|w| !w.is_empty() && w.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()));
    if ok {
        Ok(())
    } else {
        Err(format!(
            "{id:?} can't be an app id: use lowercase letters and digits in words joined by '-', starting with a letter (ewe-notes)"
        ))
    }
}

fn words(id: &str) -> Vec<&str> {
    let rest = id.strip_prefix("ewe-").unwrap_or(id);
    rest.split('-').collect()
}

/// "ewe-photo-booth" → "ewe Photo booth"; "notes" → "Notes" (sentence case).
pub fn product_name(id: &str) -> String {
    let words = words(id);
    let mut out = words.join(" ");
    if let Some(first) = out.get(0..1) {
        out.replace_range(0..1, &first.to_uppercase());
    }
    if id.starts_with("ewe-") { format!("ewe {out}") } else { out }
}

/// "ewe-photo-booth" → "PhotoBooth"; never a name the template uses itself.
pub fn type_name(id: &str) -> String {
    let mut out: String = words(id)
        .iter()
        .map(|w| {
            let mut c = w.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        })
        .collect();
    if out.is_empty() || out.starts_with(|c: char| c.is_ascii_digit()) {
        out = format!("Ewe{out}");
    }
    if TAKEN.contains(&out.as_str()) {
        out.push_str("App");
    }
    out
}

/// The message-id prefix: "ewe-notes" → "notes".
pub fn slug(id: &str) -> String {
    match id.strip_prefix("ewe-") {
        Some(rest) if !rest.is_empty() => rest.to_string(),
        _ => id.to_string(),
    }
}

/// The libewe crate in a checkout: `<dir>/crates/libewe`, or `<dir>` itself.
fn libewe_crate(dir: &Path) -> Result<PathBuf, String> {
    let dir = dir.canonicalize().map_err(|e| format!("--path {}: {e}", dir.display()))?;
    for candidate in [dir.join("crates/libewe"), dir.clone()] {
        let manifest = candidate.join("Cargo.toml");
        if std::fs::read_to_string(&manifest).is_ok_and(|t| t.lines().any(|l| l.trim() == "name = \"libewe\"")) {
            return Ok(candidate);
        }
    }
    Err(format!("{} is not a libewe checkout (no crates/libewe/Cargo.toml)", dir.display()))
}

fn inside_git(dir: &Path) -> bool {
    Command::new("git")
        .args(["rev-parse", "--is-inside-work-tree"])
        .current_dir(dir)
        .output()
        .is_ok_and(|o| o.status.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_come_from_the_id() {
        assert_eq!(product_name("ewe-photo-booth"), "ewe Photo booth");
        assert_eq!(product_name("notes"), "Notes");
        assert_eq!(type_name("ewe-photo-booth"), "PhotoBooth");
        assert_eq!(type_name("ewe-2048"), "Ewe2048");
        assert_eq!(type_name("ewe-page"), "PageApp");
        assert_eq!(slug("ewe-notes"), "notes");
        assert_eq!(slug("notes"), "notes");
    }

    #[test]
    fn ids_are_checked() {
        assert!(check_id("ewe-notes").is_ok());
        assert!(check_id("a2").is_ok());
        for bad in ["", "Ewe", "ewe_notes", "-ewe", "ewe-", "ewe--x", "2ewe", "ewe notes"] {
            assert!(check_id(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn sections_and_placeholders_render() {
        let vars = vec![("x", "1".to_string())];
        let t = "a {{x}}\n{{#shell}}\nshell only\n{{/shell}}\n{{#single}}\nsingle only\n{{/single}}\nb{{#shell}}, S{{/shell}}{{#single}}, O{{/single}}\n";
        assert_eq!(render(t, &vars, &["shell"]), "a 1\nshell only\nb, S\n");
        assert_eq!(render(t, &vars, &["single"]), "a 1\nsingle only\nb, O\n");
        // GitHub expressions are not placeholders
        assert_eq!(render("${{ hashFiles('x') }}", &vars, &[]), "${{ hashFiles('x') }}");
    }

    #[test]
    fn dependencies_point_at_git_or_a_path() {
        let git = Source::Git { url: LIBEWE_GIT.into(), pin: Some(("branch", "main".into())) };
        assert_eq!(git.dependency(false), "{ git = \"https://github.com/prj786/libewe\", branch = \"main\" }");
        let path = Source::Path(PathBuf::from("/src/libewe/crates/libewe"));
        assert_eq!(path.dependency(true), "{ path = \"/src/libewe/crates/libewe\", features = [\"test-utils\"] }");
        // a vendored crate's patch: the same git pin, or the checkout's own copy
        assert_eq!(git.vendored("clipboard_wayland"), git.dependency(false));
        assert_eq!(
            path.vendored("clipboard_wayland"),
            "{ path = \"/src/libewe/crates/libewe/../../third_party/clipboard_wayland\" }",
            "a checkout that is not there: its usual place"
        );
        let here = Source::Path(Path::new(env!("CARGO_MANIFEST_DIR")).join("../libewe"));
        let patch = here.vendored("clipboard_wayland");
        assert!(patch.ends_with("third_party/clipboard_wayland\" }") && !patch.contains("crates/libewe"), "{patch}");
    }

    #[test]
    fn every_template_renders_without_leftovers() {
        let dir = std::env::temp_dir().join(format!("cargo-ewe-new-{}", std::process::id()));
        for single in [false, true] {
            let out = dir.join(if single { "single" } else { "shell" });
            let spec = Spec {
                id: "ewe-demo".into(),
                name: "ewe Demo".into(),
                single,
                libewe: Source::Git { url: LIBEWE_GIT.into(), pin: None },
            };
            let files = write(&spec, &out).expect("written");
            assert!(files.contains(&"i18n/ka/ewe-demo.ftl".to_string()));
            assert!(files.contains(&"data/icons/ewe-demo.svg".to_string()));
            for f in &files {
                let text = std::fs::read_to_string(out.join(f)).unwrap();
                for marker in
                    ["{{app_id", "{{name", "{{crate", "{{Type", "{{slug", "{{libewe", "{{clipboard", "{{#", "{{/"]
                {
                    assert!(!text.contains(marker), "{f} keeps {marker}");
                }
            }
            let app = std::fs::read_to_string(out.join("src/app.rs")).unwrap();
            assert!(app.contains("pub struct Demo"));
            assert_eq!(app.contains("app_shell("), !single);
            let desktop = std::fs::read_to_string(out.join("data/ewe-demo.desktop")).unwrap();
            assert!(desktop.contains("StartupWMClass=ewe-demo\n"));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
