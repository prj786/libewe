//! The polkit authentication agent: asks for the password when an app needs
//! administrator rights (`pkexec`, Komble, ewe Settings' `install_packages`).
//!
//! # Who does what
//! polkitd (the *Authority*, on the system bus) decides who may do what.
//! When an action needs the person to prove who they are, it calls
//! `BeginAuthentication` on the agent registered for their login session and
//! waits: the reply to that call ends the request. The agent never checks
//! the password itself: it hands it to `polkit-agent-helper-1` (root, PAM
//! service `polkit-1`), which tells polkitd directly when PAM said yes. So
//! the agent shows the prompt, relays PAM's conversation, and replies to
//! `BeginAuthentication` only when the helper says `SUCCESS`, or with
//! `org.freedesktop.PolicyKit1.Error.Cancelled` when the person cancels.
//!
//! # Registration, only when asked
//! `RegisterAuthenticationAgent(("unix-session", {session-id}), locale,
//! path)`; polkitd allows one agent per session (a second gets "already
//! exists", and the model says so). Calls to the agent are answered only
//! when they come from the Authority's current owner. When polkitd restarts
//! the agent registers again; when it goes, open requests are dropped.
//! **It registers for real only when asked**: [`Config::system`] (the shell
//! says so) or `EWE_POLKIT=1` ([`Config::from_env`]) — a shell started inside
//! another desktop (the nested harness) must never take its prompts.
//!
//! # The helper's protocol (polkit 128, `polkitagenthelper-pam.c`)
//! Socket first (polkit ≥ 126, `/run/polkit/agent-helper.socket`, write
//! `<user>\n<cookie>\n`), else the setuid `polkit-agent-helper-1 <user>` with
//! the cookie on stdin (never in argv: CVE-2015-4625). Then one line per PAM
//! message, `g_strescape`d ([`compress`] undoes it): `PAM_PROMPT_ECHO_OFF`,
//! `PAM_PROMPT_ECHO_ON` (answer one line, ≤ 510 bytes), `PAM_ERROR_MSG`,
//! `PAM_TEXT_INFO`, then `SUCCESS` or `FAILURE`. One helper is one PAM
//! attempt; after a wrong answer a new one starts with the same cookie and
//! the prompt stays up. Anything with "locked" in what PAM said is
//! [`Failure::Locked`] (pam_faillock), with no automatic new attempt.
//!
//! # Secrets
//! The answer travels as `Zeroizing<Vec<u8>>` and is wiped once written; the
//! cookie is kept as `Zeroizing<String>`. Neither is logged, put in an event
//! or a model, or `Debug`-printed.
//!
//! Adopted from ewe-services' agent (the ewe-ui shell, 2026-11-16), onto
//! this crate's async bus and model contract.

use serde::Serialize;

/// The agent, and what it asks now.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Model {
    /// We are the session's authentication agent.
    pub available: bool,
    /// Why not, in plain words (empty while available).
    pub reason: String,
    /// The request being asked now.
    pub request: Option<Request>,
    /// How many more wait behind it.
    pub queued: usize,
}

/// One `BeginAuthentication`, as the prompt shows it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Request {
    /// Ours, not polkit's: what `respond` / `cancel` / `retry` name.
    pub id: u64,
    /// polkit's action ("org.freedesktop.policykit.exec").
    pub action_id: String,
    /// polkit's sentence, in our locale ("Authentication is required to …").
    pub message: String,
    /// The action's icon from its `.policy` file (often empty).
    pub icon_name: String,
    /// The app that asked.
    pub requester: Requester,
    /// What pkexec will run (its `command_line` detail), when it is pkexec.
    pub command_line: Option<String>,
    /// Whose password: the user picked from polkit's identities.
    pub user: String,
    /// What PAM asks now; `None` before the first question, and after a
    /// failure that doesn't try again by itself.
    pub prompt: Option<Prompt>,
    /// An answer was sent (or is held for the next question); PAM is busy.
    pub checking: bool,
    /// The last thing PAM said that wasn't a question.
    pub info: Option<Info>,
    /// Why the last attempt failed, if one did.
    pub failure: Option<Failure>,
    /// Failed attempts so far; a new number means "clear the field".
    pub failures: u32,
}

/// PAM's question.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Prompt {
    /// PAM's words ("Password: ").
    pub text: String,
    /// Show what is typed (a code); passwords are false.
    pub echo: bool,
}

/// Something PAM said that is not a question.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Info {
    /// The words.
    pub text: String,
    /// `PAM_ERROR_MSG` rather than `PAM_TEXT_INFO`.
    pub error: bool,
}

/// Why an attempt failed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case", tag = "kind", content = "message")]
pub enum Failure {
    /// PAM said no to an answer: the wrong password.
    Wrong,
    /// Too many wrong passwords (pam_faillock).
    Locked,
    /// The check couldn't run; the text says why.
    Error(String),
}

/// The app behind a request: its name and icon from its desktop entry when
/// one is found, else the process name and no icon.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Requester {
    /// "Komble", "ewe Settings", or a process name.
    pub name: String,
    /// The desktop entry's `Icon=` (empty: none known).
    pub icon: String,
}

/// One line from the helper, understood.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HelperLine {
    /// A question.
    Prompt {
        /// PAM's words.
        text: String,
        /// Visible answer.
        echo: bool,
    },
    /// `PAM_ERROR_MSG`.
    Error(String),
    /// `PAM_TEXT_INFO`.
    Info(String),
    /// PAM said yes and polkitd took the response.
    Success,
    /// Anything else.
    Failure,
    /// Not part of the protocol: treated as a failure.
    Unknown(String),
}

/// polkit's object path for our agent.
pub const AGENT_PATH: &str = "/org/ewe/PolicyKit1/AuthenticationAgent";
/// polkitd's name.
pub const AUTHORITY: &str = "org.freedesktop.PolicyKit1";
/// polkitd's object.
pub const AUTHORITY_PATH: &str = "/org/freedesktop/PolicyKit1/Authority";
/// polkitd's interface.
pub const AUTHORITY_IFACE: &str = "org.freedesktop.PolicyKit1.Authority";
/// The agent interface.
pub const AGENT_IFACE: &str = "org.freedesktop.PolicyKit1.AuthenticationAgent";
/// The reply polkitd hears when the person cancels.
pub const ERROR_CANCELLED: &str = "org.freedesktop.PolicyKit1.Error.Cancelled";
/// The reply for a request the agent could not run.
pub const ERROR_FAILED: &str = "org.freedesktop.PolicyKit1.Error.Failed";
/// polkit's socket-activated helper (polkit ≥ 126).
pub const HELPER_SOCKET: &str = "/run/polkit/agent-helper.socket";
/// The setuid helper, where distributions put it.
pub const HELPER_PATHS: [&str; 3] = [
    "/usr/lib/polkit-1/polkit-agent-helper-1",
    "/usr/libexec/polkit-agent-helper-1",
    "/usr/lib/policykit-1/polkit-agent-helper-1",
];
/// PAM_MAX_RESP_SIZE is 512; the helper's `fgets` keeps one byte for the
/// NUL and one for the newline.
pub const MAX_ANSWER: usize = 510;

/// GLib's `g_strcompress`: undoes `g_strescape` (`\b \f \n \r \t \v \\ \"`,
/// octal `\NNN`, any other `\c` is `c`; a trailing lone `\` is dropped).
pub fn compress(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        let c = raw[i];
        i += 1;
        if c != b'\\' {
            out.push(c);
            continue;
        }
        let Some(&e) = raw.get(i) else { break };
        i += 1;
        match e {
            b'0'..=b'7' => {
                let mut n = u32::from(e - b'0');
                for _ in 0..2 {
                    match raw.get(i) {
                        Some(&d @ b'0'..=b'7') => {
                            n = n * 8 + u32::from(d - b'0');
                            i += 1;
                        }
                        _ => break,
                    }
                }
                out.push((n & 0xff) as u8);
            }
            b'b' => out.push(0x08),
            b'f' => out.push(0x0c),
            b'n' => out.push(b'\n'),
            b'r' => out.push(b'\r'),
            b't' => out.push(b'\t'),
            b'v' => out.push(0x0b),
            other => out.push(other),
        }
    }
    out
}

/// One line of the helper's output (without its newline).
pub fn parse_line(raw: &[u8]) -> HelperLine {
    let line = String::from_utf8_lossy(&compress(raw)).into_owned();
    let rest = |prefix: &str| line.strip_prefix(prefix).map(str::to_owned);
    if let Some(text) = rest("PAM_PROMPT_ECHO_OFF ") {
        HelperLine::Prompt { text, echo: false }
    } else if let Some(text) = rest("PAM_PROMPT_ECHO_ON ") {
        HelperLine::Prompt { text, echo: true }
    } else if let Some(text) = rest("PAM_ERROR_MSG ") {
        HelperLine::Error(text)
    } else if let Some(text) = rest("PAM_TEXT_INFO ") {
        HelperLine::Info(text)
    } else if line.starts_with("SUCCESS") {
        HelperLine::Success
    } else if line.starts_with("FAILURE") {
        HelperLine::Failure
    } else {
        HelperLine::Unknown(line)
    }
}

/// What a failed attempt means, and whether to start a new attempt by
/// itself. `answered`: we sent at least one answer in it; `said`: what PAM
/// said in it (errors and info).
pub fn after_failure(answered: bool, said: &[String]) -> (Failure, bool) {
    if said.iter().any(|t| t.to_lowercase().contains("locked")) {
        (Failure::Locked, false)
    } else if answered {
        (Failure::Wrong, true)
    } else {
        let why = said.last().cloned().unwrap_or_else(|| "The password check could not start.".into());
        (Failure::Error(why), false)
    }
}

/// Whether an answer can go to the helper as one line.
pub fn answer_fits(answer: &[u8]) -> bool {
    answer.len() <= MAX_ANSWER && !answer.contains(&b'\n') && !answer.contains(&0)
}

/// Processes that only pass a request on: never "the app that asked".
const GO_BETWEENS: &[&str] = &[
    "sh",
    "bash",
    "zsh",
    "fish",
    "dash",
    "ksh",
    "mksh",
    "tcsh",
    "csh",
    "nu",
    "xonsh",
    "elvish",
    "pkexec",
    "sudo",
    "doas",
    "run0",
    "env",
    "setsid",
    "nohup",
    "timeout",
    "script",
    "systemd-run",
    "flatpak-spawn",
    "xdg-open",
    "python3",
    "python",
];

/// The requester from a process chain (the subject first, then its
/// parents; each process with its candidate names: `comm`, the executable's
/// file name). The first process with a desktop entry (`lookup` → name and
/// icon) wins, shells, interpreters and `pkexec` skipped; with none, the
/// first process that isn't a go-between, by name.
pub fn requester_from(chain: &[Vec<String>], lookup: impl Fn(&str) -> Option<(String, String)>) -> Requester {
    let go_between = |names: &Vec<String>| names.iter().any(|n| GO_BETWEENS.contains(&n.as_str()));
    for names in chain.iter().filter(|n| !go_between(n)) {
        for name in names {
            if let Some((name, icon)) = lookup(name) {
                return Requester { name, icon };
            }
        }
    }
    let name = chain.iter().find(|n| !go_between(n)).or(chain.first()).and_then(|n| n.first().cloned());
    Requester { name: name.unwrap_or_else(|| "An app".into()), icon: String::new() }
}

/// A user's login name by uid (the passwd database).
pub fn user_name(uid: u32) -> Option<String> {
    let mut buf = vec![0u8; 4096];
    loop {
        // SAFETY: plain getpwuid_r with buffers valid for the sizes passed.
        let mut pwd: libc::passwd = unsafe { std::mem::zeroed() };
        let mut found: *mut libc::passwd = std::ptr::null_mut();
        let rc = unsafe { libc::getpwuid_r(uid, &mut pwd, buf.as_mut_ptr().cast(), buf.len(), &mut found) };
        if rc == libc::ERANGE && buf.len() < 1 << 20 {
            buf.resize(buf.len() * 2, 0);
            continue;
        }
        if rc != 0 || found.is_null() {
            return None;
        }
        // SAFETY: pw_name points into `buf`, NUL-terminated.
        return Some(unsafe { std::ffi::CStr::from_ptr(pwd.pw_name) }.to_string_lossy().into_owned());
    }
}

/// The installed app called `name` (a process name, an executable): its
/// desktop entry's `Name` and `Icon`. Matches the entry id (or its last
/// reverse-DNS part), `StartupWMClass`, or the program its `Exec` runs;
/// entries the launcher shows win over hidden ones.
pub fn desktop_app(name: &str) -> Option<(String, String)> {
    let mut dirs = Vec::new();
    let data_home = std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| crate::rt::home().join(".local/share"));
    dirs.push(data_home.join("applications"));
    let data_dirs = std::env::var("XDG_DATA_DIRS").ok().filter(|v| !v.is_empty());
    for d in data_dirs.as_deref().unwrap_or("/usr/local/share:/usr/share").split(':') {
        dirs.push(std::path::Path::new(d).join("applications"));
    }
    desktop_app_in(name, &dirs)
}

/// [`desktop_app`] in these `applications` folders.
fn desktop_app_in(name: &str, dirs: &[std::path::PathBuf]) -> Option<(String, String)> {
    let want = name.to_lowercase();
    if want.is_empty() {
        return None;
    }
    let mut hidden = None;
    for dir in dirs {
        let Ok(rd) = std::fs::read_dir(dir) else { continue };
        for f in rd.flatten() {
            let path = f.path();
            if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            let id = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_lowercase();
            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            let e = entry_fields(&text);
            let exec = e.exec.split_whitespace().find(|t| *t != "env" && !t.contains('=')).unwrap_or_default();
            let exec = exec.rsplit('/').next().unwrap_or_default().to_lowercase();
            let matches = id == want
                || id.rsplit('.').next() == Some(want.as_str())
                || e.wm_class.to_lowercase() == want
                || exec == want;
            if !matches || e.name.is_empty() {
                continue;
            }
            if e.no_display {
                hidden.get_or_insert((e.name, e.icon));
            } else {
                return Some((e.name, e.icon));
            }
        }
    }
    hidden
}

struct EntryFields {
    name: String,
    icon: String,
    exec: String,
    wm_class: String,
    no_display: bool,
}

fn entry_fields(text: &str) -> EntryFields {
    let mut e = EntryFields {
        name: String::new(),
        icon: String::new(),
        exec: String::new(),
        wm_class: String::new(),
        no_display: false,
    };
    let mut in_main = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_main = line == "[Desktop Entry]";
            continue;
        }
        if !in_main {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else { continue };
        let v = v.trim().to_owned();
        match k.trim() {
            "Name" => e.name = v,
            "Icon" => e.icon = v,
            "Exec" => e.exec = v,
            "StartupWMClass" => e.wm_class = v,
            "NoDisplay" | "Hidden" => e.no_display |= v == "true",
            _ => {}
        }
    }
    e
}

#[cfg(feature = "polkit")]
mod backend;
#[cfg(feature = "polkit")]
pub use backend::{Config, Helper, Server, pick_identity, serve, serve_with};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compress_undoes_g_strescape() {
        assert_eq!(compress(b"plain"), b"plain");
        assert_eq!(compress(br#"a\tb\nc\\d\"e"#), b"a\tb\nc\\d\"e");
        assert_eq!(compress(br"Contrase\303\261a"), "Contraseña".as_bytes());
        assert_eq!(compress(br"\101\1012"), b"AA2");
        assert_eq!(compress(br"x\q"), b"xq");
        assert_eq!(compress(b"trailing\\"), b"trailing");
    }

    #[test]
    fn helper_lines_parse() {
        assert_eq!(
            parse_line(b"PAM_PROMPT_ECHO_OFF Password: "),
            HelperLine::Prompt { text: "Password: ".into(), echo: false }
        );
        assert_eq!(parse_line(b"PAM_PROMPT_ECHO_ON Code:"), HelperLine::Prompt { text: "Code:".into(), echo: true });
        assert_eq!(parse_line(b"PAM_ERROR_MSG nope"), HelperLine::Error("nope".into()));
        assert_eq!(parse_line(b"PAM_TEXT_INFO Hello\\tthere"), HelperLine::Info("Hello\tthere".into()));
        assert_eq!(parse_line(b"SUCCESS"), HelperLine::Success);
        assert_eq!(parse_line(b"FAILURE"), HelperLine::Failure);
        assert_eq!(parse_line(b"what"), HelperLine::Unknown("what".into()));
    }

    #[test]
    fn failures_are_wrong_locked_or_broken() {
        assert_eq!(after_failure(true, &[]), (Failure::Wrong, true));
        assert_eq!(
            after_failure(true, &["The account is LOCKED due to 3 failed logins.".into()]),
            (Failure::Locked, false)
        );
        assert_eq!(after_failure(false, &["no helper".into()]), (Failure::Error("no helper".into()), false));
        assert!(matches!(after_failure(false, &[]), (Failure::Error(_), false)));
    }

    #[test]
    fn answers_must_fit_one_helper_line() {
        assert!(answer_fits(b"hunter2"));
        assert!(answer_fits(&[b'a'; MAX_ANSWER]));
        assert!(!answer_fits(&[b'a'; MAX_ANSWER + 1]));
        assert!(!answer_fits(b"two\nlines"));
        assert!(!answer_fits(b"nul\0"));
    }

    #[test]
    fn requester_skips_shells_and_prefers_desktop_entries() {
        let lookup = |n: &str| (n == "komble").then(|| ("Komble".to_string(), "komble".to_string()));
        let chain =
            vec![vec!["pkexec".to_string()], vec!["bash".into()], vec!["komble".into()], vec!["systemd".into()]];
        assert_eq!(requester_from(&chain, lookup), Requester { name: "Komble".into(), icon: "komble".into() });
        let chain = vec![vec!["pkexec".to_string()], vec!["zsh".into()], vec!["kitty".into()]];
        assert_eq!(requester_from(&chain, |_| None).name, "kitty");
        assert_eq!(requester_from(&[], |_| None).name, "An app");
    }

    #[test]
    fn user_names_resolve() {
        assert_eq!(user_name(0).as_deref(), Some("root"));
    }

    #[test]
    fn desktop_entries_are_read() {
        let e = entry_fields(
            "[Desktop Entry]\nName=Komble\nIcon=komble\nExec=env FOO=1 /usr/bin/komble %U\nNoDisplay=false\n[Desktop Action x]\nName=Other\n",
        );
        assert_eq!((e.name.as_str(), e.icon.as_str(), e.no_display), ("Komble", "komble", false));
        assert!(e.exec.contains("/usr/bin/komble"));
        let dir = tempfile::tempdir().unwrap();
        let apps = dir.path().join("applications");
        std::fs::create_dir_all(&apps).unwrap();
        std::fs::write(apps.join("org.ewe.Komble.desktop"), "[Desktop Entry]\nName=Komble\nIcon=komble\nExec=komble\n")
            .unwrap();
        assert_eq!(desktop_app_in("komble", std::slice::from_ref(&apps)), Some(("Komble".into(), "komble".into())));
        assert_eq!(desktop_app_in("no-such-app", &[apps]), None);
    }
}
