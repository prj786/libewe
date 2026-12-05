//! Open a path or a URI the way the person set up their desktop, and launch
//! desktop entries.
//!
//! [`open`] finds the default app itself — the type from [`crate::mime`], the
//! app from the one `mimeapps.list`, the command from the entry's `Exec` — and
//! starts it detached. That is what GIO's `launch_default_for_uri` did for the
//! Tauri apps, with no GIO. When no app is set for the type it hands the
//! target to `xdg-open`; from a UI prefer the portal's Open URI
//! (`portal::open_uri`, `ewe::desktop::open`), which lets ewe's own chooser
//! (the shell's Open with, decision 73) ask the person.
//!
//! Launched apps get their own process group and no stdin/stdout, and the
//! launcher's `XDG_ACTIVATION_TOKEN` / `DESKTOP_STARTUP_ID` are not passed on
//! (a stale token would be spent on the wrong window).

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::entry::{self, DesktopEntry};
use crate::{mime, xdg};

/// Why something did not open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenError {
    /// The path does not exist.
    NotFound(PathBuf),
    /// No app opens this type or scheme, and there is no `xdg-open` either.
    NoApp(String),
    /// The entry has no usable `Exec`.
    BadEntry(String),
    /// The program could not be started.
    Spawn(String),
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OpenError::NotFound(p) => write!(f, "{} does not exist", p.display()),
            OpenError::NoApp(t) => write!(f, "no app opens {t}"),
            OpenError::BadEntry(id) => write!(f, "{id} cannot be started"),
            OpenError::Spawn(m) => write!(f, "cannot start: {m}"),
        }
    }
}

impl std::error::Error for OpenError {}

/// What to open: a local path or a URI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// A file or folder on this computer.
    Path(PathBuf),
    /// Any other URI (`https:`, `mailto:` …).
    Uri(String),
}

impl Target {
    /// `file://` URIs become paths; other `scheme:` strings stay URIs;
    /// anything else is a path (relative ones joined to `cwd`).
    pub fn parse(s: &str, cwd: &Path) -> Target {
        if let Some(p) = xdg::path_from_uri(s) {
            return Target::Path(p);
        }
        if xdg::uri_scheme(s).is_some() && !s.starts_with("file:") {
            return Target::Uri(s.to_string());
        }
        let p = Path::new(s);
        Target::Path(if p.is_absolute() { p.to_path_buf() } else { cwd.join(p) })
    }

    /// The string an `Exec` line receives (a path or a URI).
    pub fn as_arg(&self) -> String {
        match self {
            Target::Path(p) => p.to_string_lossy().into_owned(),
            Target::Uri(u) => u.clone(),
        }
    }

    /// The type that picks the app: the file's type, or `x-scheme-handler/<scheme>`.
    pub fn mime(&self) -> String {
        match self {
            Target::Path(p) => mime::guess(p),
            Target::Uri(u) => format!("x-scheme-handler/{}", xdg::uri_scheme(u).unwrap_or_default()),
        }
    }
}

/// The app that would open `target` (`None` when nothing is set up for it).
pub fn app_for(target: &Target) -> Option<DesktopEntry> {
    mime::default_app(&target.mime())
}

/// Open a path or URI with its default app; `xdg-open` when none is set.
pub fn open(target: &str) -> Result<(), OpenError> {
    let cwd = std::env::current_dir().unwrap_or_else(|_| xdg::home());
    open_target(&Target::parse(target, &cwd))
}

/// [`open`] for a parsed target.
pub fn open_target(target: &Target) -> Result<(), OpenError> {
    if let Target::Path(p) = target
        && std::fs::symlink_metadata(p).is_err()
    {
        return Err(OpenError::NotFound(p.clone()));
    }
    match app_for(target) {
        Some(app) => launch_with(&app, std::slice::from_ref(target)),
        None => match entry::which("xdg-open") {
            Some(xdg_open) => spawn_detached(&[xdg_open.to_string_lossy().into_owned(), target.as_arg()], None),
            None => Err(OpenError::NoApp(target.mime())),
        },
    }
}

/// Open a path ([`open`]).
pub fn open_path(path: &Path) -> Result<(), OpenError> {
    open_target(&Target::Path(path.to_path_buf()))
}

/// Start an app with no files.
pub fn launch(app: &DesktopEntry) -> Result<(), OpenError> {
    launch_with(app, &[])
}

/// Start `app` on `targets` (its `Exec`, field codes expanded; a terminal
/// app runs in the terminal).
pub fn launch_with(app: &DesktopEntry, targets: &[Target]) -> Result<(), OpenError> {
    let args: Vec<String> = targets.iter().map(Target::as_arg).collect();
    let runs = app.command(&args).ok_or_else(|| OpenError::BadEntry(app.id.clone()))?;
    let cwd = app.working_dir();
    for argv in runs {
        let argv = if app.terminal() { in_terminal(argv) } else { argv };
        spawn_detached(&argv, cwd.as_deref())?;
    }
    Ok(())
}

/// Run one of an entry's actions (`[Desktop Action <id>]`).
pub fn launch_action(app: &DesktopEntry, action: &str) -> Result<(), OpenError> {
    let argv = app.action_command(action).ok_or_else(|| OpenError::BadEntry(format!("{}:{action}", app.id)))?;
    spawn_detached(&argv, app.working_dir().as_deref())
}

/// `argv` in a terminal: `$TERMINAL`, else kitty (ewe's terminal).
fn in_terminal(argv: Vec<String>) -> Vec<String> {
    let term = std::env::var("TERMINAL").ok().filter(|t| !t.trim().is_empty()).unwrap_or_else(|| "kitty".into());
    let mut out = vec![term.clone()];
    if Path::new(&term).file_name().is_some_and(|n| n != "kitty") {
        out.push("-e".into());
    }
    out.extend(argv);
    out
}

/// Start a program that outlives us: its own process group, no stdio, the
/// launch token not inherited. The child is reaped on a small thread.
pub fn spawn_detached(argv: &[String], cwd: Option<&Path>) -> Result<(), OpenError> {
    use std::os::unix::process::CommandExt;
    let (program, args) = argv.split_first().ok_or_else(|| OpenError::Spawn("empty command".into()))?;
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .env_remove("XDG_ACTIVATION_TOKEN")
        .env_remove("DESKTOP_STARTUP_ID")
        .process_group(0);
    if let Some(dir) = cwd.filter(|d| d.is_dir()) {
        cmd.current_dir(dir);
    }
    let mut child = cmd.spawn().map_err(|e| OpenError::Spawn(format!("{program}: {e}")))?;
    let _ = std::thread::Builder::new().name("ewe-desktop-reap".into()).spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_parse() {
        let cwd = Path::new("/home/me/work");
        assert_eq!(Target::parse("a b.txt", cwd), Target::Path("/home/me/work/a b.txt".into()));
        assert_eq!(Target::parse("/x/y", cwd), Target::Path("/x/y".into()));
        assert_eq!(Target::parse("file:///x/a%20b", cwd), Target::Path("/x/a b".into()));
        assert_eq!(Target::parse("https://example.org/?q=1", cwd), Target::Uri("https://example.org/?q=1".into()));
        assert_eq!(Target::parse("mailto:me@example.org", cwd), Target::Uri("mailto:me@example.org".into()));
        assert_eq!(Target::parse("mailto:x", cwd).mime(), "x-scheme-handler/mailto");
        assert_eq!(Target::parse("HTTPS://X", cwd).mime(), "x-scheme-handler/https");
    }

    #[test]
    fn terminal_apps() {
        let argv = vec!["htop".to_string()];
        let wrapped = in_terminal(argv);
        assert!(wrapped.ends_with(&["htop".to_string()]));
    }

    #[test]
    fn missing_paths_are_reported_not_opened() {
        let r = open_target(&Target::Path("/nonexistent/ewe-desktop-test".into()));
        assert!(matches!(r, Err(OpenError::NotFound(_))));
    }

    #[test]
    fn detached_children_run() {
        let dir = tempfile::tempdir().unwrap();
        let mark = dir.path().join("ran");
        let entry = DesktopEntry::parse_with(
            "t.desktop",
            Path::new("/t.desktop"),
            &format!("[Desktop Entry]\nType=Application\nName=T\nExec=sh -c \"echo %f > {}\" sh\n", mark.display()),
            vec![],
        )
        .unwrap();
        // Exec arguments with %f inside a word expand too
        launch_with(&entry, &[Target::Path("/x/y z".into())]).unwrap();
        for _ in 0..100 {
            if std::fs::read_to_string(&mark).is_ok_and(|s| !s.is_empty()) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(std::fs::read_to_string(&mark).unwrap().trim(), "/x/y z");
        assert!(matches!(spawn_detached(&[], None), Err(OpenError::Spawn(_))));
        assert!(matches!(spawn_detached(&["/nonexistent/prog".into()], None), Err(OpenError::Spawn(_))));
    }
}
