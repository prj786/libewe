//! The lock screen's password check (PAM), off the UI thread.
//!
//! The lock screen hands the typed password to [`Checker::check`] in a
//! `Zeroizing` buffer and goes on drawing; the [`AuthResult`] comes back
//! through the checker's callback. One check runs at a time (a second gets
//! [`AuthResult::Busy`] at once), and a wrong answer is held back about a
//! second on the checker's thread, like other lockers, so guessing is slow and
//! the UI needs no timer.
//!
//! # Who checks
//! [`Authenticator`] is the seam: [`PamAuthenticator`] talks to libpam;
//! [`FakeAuthenticator`] never loads or calls PAM. [`choose`] is the only
//! place that decides (`EWE_FAKE_DIR` set → the fake), and tests check it
//! without running either. Why this matters: `pam_faillock` in
//! `system-auth` locks the whole account for ten minutes after three wrong
//! passwords — for login and sudo too. **Tests never run real PAM.**
//!
//! # PAM without bindgen
//! The four libpam calls (`pam_start`, `pam_authenticate`, `pam_acct_mgmt`,
//! `pam_end`) are declared by hand — the ABI is tiny and stable — so this
//! builds without libclang. The conversation answers the echo-off prompt with
//! the password and refuses anything else (a stack that asks for more fails
//! instead of hanging); info and error texts are kept only to spot a
//! faillock message ("locked"). The copy given to PAM is wiped before it is
//! freed; our own buffer is zeroized on drop.
//!
//! # The PAM service
//! `ewe-lock` when `/etc/pam.d/ewe-lock` exists, else `login`. What hyprlock
//! and swaylock ship:
//! ```text
//! auth     include login
//! account  include login
//! ```
//!
//! # The fake
//! The right password is the trimmed content of `<dir>/password` (no file:
//! every password is wrong). Every check appends `auth check ok|wrong` to
//! `<dir>/calls` (never the password). Like faillock, the third wrong
//! password in a row reports `Locked`, and the fake stays locked.
//!
//! Adopted from ewe-services' `auth.rs` (the ewe-ui shell, 2026-11-16).

use serde::Serialize;

/// The answer to one check.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case", tag = "result", content = "message")]
pub enum AuthResult {
    /// The password is right: unlock.
    Ok,
    /// The wrong password.
    Wrong,
    /// The account is locked (faillock): too many wrong passwords.
    Locked,
    /// A check is already running; this one was not started.
    Busy,
    /// PAM itself failed (no such service, no user …); not the person's fault.
    Error(String),
}

/// One check's answer with what PAM said on the way ([`Checker::reporting`]):
/// `{"result": "locked", "said": ["The account is locked …", "(9 minutes left to unlock)"]}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Answer {
    /// The verdict.
    #[serde(flatten)]
    pub result: AuthResult,
    /// PAM's info and error texts, as written; empty for most answers.
    /// Never the password, never a prompt.
    pub said: Vec<String>,
}

impl From<AuthResult> for Answer {
    fn from(result: AuthResult) -> Answer {
        Answer { result, said: Vec::new() }
    }
}

/// `ewe-lock` when it is installed, else the system's `login`.
pub fn service_name(ewe_lock_exists: bool) -> &'static str {
    if ewe_lock_exists { "ewe-lock" } else { "login" }
}

/// Which authenticator to use: a plain value, so the choice is testable
/// without constructing (let alone running) PAM.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    /// The fake, with its folder.
    Fake(std::path::PathBuf),
    /// Real PAM.
    Pam,
}

/// The fake whenever a fake folder is given, real PAM only without one.
pub fn choose(fake_dir: Option<std::path::PathBuf>) -> Choice {
    match fake_dir {
        Some(dir) => Choice::Fake(dir),
        None => Choice::Pam,
    }
}

/// The current user's login name from the passwd database (by `getuid`, not
/// from the environment).
pub fn current_user() -> Option<String> {
    // SAFETY: getuid never fails.
    crate::polkit::user_name(unsafe { libc::getuid() })
}

#[cfg(feature = "pam")]
mod backend;
#[cfg(feature = "pam")]
pub use backend::{Authenticator, Checker, FakeAuthenticator, PamAuthenticator, WRONG_DELAY, authenticator};
