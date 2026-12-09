//! libpam, declared by hand; the fake; the checker thread.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use zeroize::Zeroizing;

use super::{Answer, AuthResult, Choice, choose, current_user, service_name};

/// How long a wrong answer is held back.
pub const WRONG_DELAY: Duration = Duration::from_secs(1);

/// Something that checks a password.
pub trait Authenticator: Send {
    /// Checks `password` for `user`. Never returns `Busy`.
    fn check(&mut self, user: &str, password: &[u8]) -> AuthResult;

    /// What the stack said during the last check — PAM's info and error
    /// texts, as written ("The account is locked due to 3 failed logins.",
    /// "(9 minutes left to unlock)") — for the lock screen's message line.
    /// Never the password, never a prompt.
    fn said(&mut self) -> Vec<String> {
        Vec::new()
    }
}

/// The authenticator [`choose`] picks: the fake with `EWE_FAKE_DIR`, PAM
/// otherwise.
pub fn authenticator() -> Box<dyn Authenticator> {
    let dir = std::env::var_os("EWE_FAKE_DIR").filter(|v| !v.is_empty()).map(PathBuf::from);
    match choose(dir) {
        Choice::Fake(dir) => Box::new(FakeAuthenticator::new(dir)),
        Choice::Pam => Box::new(PamAuthenticator::new()),
    }
}

// ------------------------------------------------------------------- fake

/// A password in a file, faillock's three strikes, and a log of checks.
pub struct FakeAuthenticator {
    dir: PathBuf,
    wrong_in_a_row: u32,
    locked: bool,
}

impl FakeAuthenticator {
    /// The fake in `dir` (`password`, `calls`).
    pub fn new(dir: PathBuf) -> Self {
        FakeAuthenticator { dir, wrong_in_a_row: 0, locked: false }
    }

    fn record(&self, word: &str) {
        use std::io::Write;
        let _ = std::fs::create_dir_all(&self.dir);
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(self.dir.join("calls")) {
            let _ = writeln!(f, "auth check {word}");
        }
    }
}

impl Authenticator for FakeAuthenticator {
    fn check(&mut self, _user: &str, password: &[u8]) -> AuthResult {
        let locked = self.wrong_in_a_row >= 3;
        let right =
            std::fs::read(self.dir.join("password")).map(|content| content.trim_ascii() == password).unwrap_or(false);
        if right && !locked {
            self.wrong_in_a_row = 0;
            self.record("ok");
            return AuthResult::Ok;
        }
        self.record("wrong");
        if !locked {
            self.wrong_in_a_row += 1;
        }
        self.locked = self.wrong_in_a_row >= 3;
        if self.locked { AuthResult::Locked } else { AuthResult::Wrong }
    }

    /// faillock's two lines once it locked, as Arch's `system-auth` says them.
    fn said(&mut self) -> Vec<String> {
        if self.locked {
            vec!["The account is locked due to 3 failed logins.".into(), "(10 minutes left to unlock)".into()]
        } else {
            Vec::new()
        }
    }
}

// -------------------------------------------------------------------- PAM

mod ffi {
    use super::*;

    #[repr(C)]
    pub struct PamMessage {
        pub style: c_int,
        pub msg: *const c_char,
    }
    #[repr(C)]
    pub struct PamResponse {
        pub resp: *mut c_char,
        pub retcode: c_int,
    }
    #[repr(C)]
    pub struct PamConv {
        pub conv: extern "C" fn(c_int, *mut *const PamMessage, *mut *mut PamResponse, *mut c_void) -> c_int,
        pub appdata: *mut c_void,
    }

    pub const SUCCESS: c_int = 0;
    pub const PERM_DENIED: c_int = 6;
    pub const AUTH_ERR: c_int = 7;
    // values from Linux-PAM's <security/_pam_types.h> (checked 2026-11-16)
    pub const MAXTRIES: c_int = 11;
    pub const NEW_AUTHTOK_REQD: c_int = 12;
    pub const CONV_ERR: c_int = 19;
    pub const BUF_ERR: c_int = 5;
    pub const DISALLOW_NULL_AUTHTOK: c_int = 1;
    pub const PROMPT_ECHO_OFF: c_int = 1;
    pub const ERROR_MSG: c_int = 3;
    pub const TEXT_INFO: c_int = 4;

    #[link(name = "pam")]
    unsafe extern "C" {
        pub fn pam_start(
            service: *const c_char,
            user: *const c_char,
            conv: *const PamConv,
            handle: *mut *mut c_void,
        ) -> c_int;
        pub fn pam_end(handle: *mut c_void, status: c_int) -> c_int;
        pub fn pam_authenticate(handle: *mut c_void, flags: c_int) -> c_int;
        pub fn pam_acct_mgmt(handle: *mut c_void, flags: c_int) -> c_int;
        pub fn pam_strerror(handle: *mut c_void, errnum: c_int) -> *const c_char;
    }
}

/// What the conversation callback works with (on the caller's stack for
/// one check).
struct ConvData<'a> {
    password: &'a [u8],
    /// Lowercased, to spot faillock.
    texts: Vec<String>,
    /// As written, for the person.
    said: Vec<String>,
}

extern "C" fn converse(
    count: c_int,
    msgs: *mut *const ffi::PamMessage,
    resps: *mut *mut ffi::PamResponse,
    appdata: *mut c_void,
) -> c_int {
    if count <= 0 || msgs.is_null() || resps.is_null() || appdata.is_null() {
        return ffi::CONV_ERR;
    }
    // SAFETY: appdata is the `ConvData` passed to pam_start, alive during the
    // call; msgs holds `count` valid pointers; the response array is calloc'ed
    // and owned by PAM after return.
    unsafe {
        let data = &mut *(appdata as *mut ConvData);
        let out = libc::calloc(count as usize, std::mem::size_of::<ffi::PamResponse>()) as *mut ffi::PamResponse;
        if out.is_null() {
            return ffi::BUF_ERR;
        }
        let free_all = |upto: usize| {
            for i in 0..upto {
                let r = &mut *out.add(i);
                if !r.resp.is_null() {
                    // wipe the password copy before giving the memory back
                    // (zeroize writes volatilely: a plain store may be optimized away)
                    let len = libc::strlen(r.resp);
                    zeroize::Zeroize::zeroize(std::slice::from_raw_parts_mut(r.resp as *mut u8, len));
                    libc::free(r.resp as *mut c_void);
                }
            }
            libc::free(out as *mut c_void);
        };
        for i in 0..count as usize {
            let msg = &**msgs.add(i);
            match msg.style {
                ffi::PROMPT_ECHO_OFF => {
                    let buf = libc::malloc(data.password.len() + 1) as *mut u8;
                    if buf.is_null() {
                        free_all(i);
                        return ffi::BUF_ERR;
                    }
                    std::ptr::copy_nonoverlapping(data.password.as_ptr(), buf, data.password.len());
                    *buf.add(data.password.len()) = 0;
                    (*out.add(i)).resp = buf as *mut c_char;
                }
                ffi::ERROR_MSG | ffi::TEXT_INFO => {
                    if !msg.msg.is_null() {
                        let text = CStr::from_ptr(msg.msg).to_string_lossy();
                        data.texts.push(text.to_lowercase());
                        data.said.push(text.trim().to_owned());
                    }
                }
                // echo-on prompts and anything unknown: refuse, never guess an answer
                _ => {
                    free_all(i);
                    return ffi::CONV_ERR;
                }
            }
        }
        *resps = out;
    }
    ffi::SUCCESS
}

/// Real PAM.
pub struct PamAuthenticator {
    service: CString,
    said: Vec<String>,
}

impl PamAuthenticator {
    /// Picks the service name; does not touch PAM.
    pub fn new() -> Self {
        let name = service_name(Path::new("/etc/pam.d/ewe-lock").exists());
        PamAuthenticator { service: CString::new(name).unwrap_or_default(), said: Vec::new() }
    }
}

impl Default for PamAuthenticator {
    fn default() -> Self {
        Self::new()
    }
}

/// A PAM return code (plus what the stack said) → a result.
fn classify(rc: c_int, texts: &[String], strerror: impl FnOnce() -> String) -> AuthResult {
    if rc == ffi::SUCCESS {
        AuthResult::Ok
    } else if rc == ffi::MAXTRIES || texts.iter().any(|t| t.contains("locked")) {
        AuthResult::Locked
    } else if rc == ffi::AUTH_ERR || rc == ffi::PERM_DENIED {
        AuthResult::Wrong
    } else {
        AuthResult::Error(strerror())
    }
}

impl Authenticator for PamAuthenticator {
    fn check(&mut self, user: &str, password: &[u8]) -> AuthResult {
        let Ok(user) = CString::new(user) else { return AuthResult::Error("bad user name".into()) };
        if password.contains(&0) {
            return AuthResult::Wrong; // cannot be a C string, so cannot be the password
        }
        self.said.clear();
        let mut data = ConvData { password, texts: Vec::new(), said: Vec::new() };
        let conv = ffi::PamConv { conv: converse, appdata: &mut data as *mut ConvData as *mut c_void };
        let mut handle: *mut c_void = std::ptr::null_mut();
        // SAFETY: plain libpam calls; `conv` and `data` outlive the handle (pam_end below).
        unsafe {
            let rc = ffi::pam_start(self.service.as_ptr(), user.as_ptr(), &conv, &mut handle);
            if rc != ffi::SUCCESS || handle.is_null() {
                return AuthResult::Error(format!("pam_start failed ({rc})"));
            }
            let strerror = |rc: c_int| {
                let s = ffi::pam_strerror(handle, rc);
                if s.is_null() { format!("PAM error {rc}") } else { CStr::from_ptr(s).to_string_lossy().into_owned() }
            };
            let mut rc = ffi::pam_authenticate(handle, ffi::DISALLOW_NULL_AUTHTOK);
            let mut result = classify(rc, &data.texts, || strerror(rc));
            if result == AuthResult::Ok {
                rc = ffi::pam_acct_mgmt(handle, 0);
                // an expired password still proves who is at the keyboard
                if rc != ffi::NEW_AUTHTOK_REQD {
                    result = classify(rc, &data.texts, || strerror(rc));
                }
            }
            ffi::pam_end(handle, rc);
            self.said = std::mem::take(&mut data.said);
            result
        }
    }

    fn said(&mut self) -> Vec<String> {
        std::mem::take(&mut self.said)
    }
}

// ---------------------------------------------------------------- checker

type Job = Zeroizing<Vec<u8>>;

/// Checks passwords for the current user on a thread of its own. Dropping
/// it ends the thread.
pub struct Checker {
    tx: mpsc::Sender<Job>,
    busy: Arc<AtomicBool>,
    on_answer: Arc<dyn Fn(Answer) + Send + Sync>,
}

impl std::fmt::Debug for Checker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("pam::Checker").field("busy", &self.busy.load(Ordering::SeqCst)).finish()
    }
}

impl Checker {
    /// The checker [`authenticator`] picks (the fake with `EWE_FAKE_DIR`).
    pub fn new(on_result: impl Fn(AuthResult) + Send + Sync + 'static) -> Checker {
        Checker::with(authenticator(), WRONG_DELAY, on_result)
    }

    /// With an authenticator and wrong-answer delay of your own (tests).
    pub fn with(
        authenticator: Box<dyn Authenticator>,
        wrong_delay: Duration,
        on_result: impl Fn(AuthResult) + Send + Sync + 'static,
    ) -> Checker {
        Checker::reporting(authenticator, wrong_delay, move |a: Answer| on_result(a.result))
    }

    /// Like [`Checker::with`], answering with what PAM said too
    /// ([`Answer::said`]: the lock screen's message line).
    pub fn reporting(
        mut authenticator: Box<dyn Authenticator>,
        wrong_delay: Duration,
        on_answer: impl Fn(Answer) + Send + Sync + 'static,
    ) -> Checker {
        let (tx, rx) = mpsc::channel::<Job>();
        let busy = Arc::new(AtomicBool::new(false));
        let on_answer: Arc<dyn Fn(Answer) + Send + Sync> = Arc::new(on_answer);
        let (worker_busy, worker_emit) = (busy.clone(), on_answer.clone());
        let _ = std::thread::Builder::new().name("ewe-pam".into()).spawn(move || {
            let user = current_user();
            while let Ok(password) = rx.recv() {
                let result = match &user {
                    Some(user) => authenticator.check(user, &password),
                    None => AuthResult::Error("cannot find the current user".into()),
                };
                drop(password); // zeroized
                let said = authenticator.said();
                if result == AuthResult::Wrong {
                    std::thread::sleep(wrong_delay);
                }
                worker_busy.store(false, Ordering::SeqCst); // before the answer: the UI may retry at once
                worker_emit(Answer { result, said });
            }
        });
        Checker { tx, busy, on_answer }
    }

    /// Starts a check; the answer comes through the callback. While one is
    /// running it answers `Busy` at once and drops (wipes) the password.
    pub fn check(&self, password: Zeroizing<Vec<u8>>) {
        if self.busy.swap(true, Ordering::SeqCst) {
            (self.on_answer)(Answer::from(AuthResult::Busy));
            return;
        }
        if self.tx.send(password).is_err() {
            self.busy.store(false, Ordering::SeqCst);
            (self.on_answer)(Answer::from(AuthResult::Error("the check's thread is gone".into())));
        }
    }

    /// A check is running.
    pub fn busy(&self) -> bool {
        self.busy.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{Receiver, channel};

    fn pw(s: &str) -> Zeroizing<Vec<u8>> {
        Zeroizing::new(s.as_bytes().to_vec())
    }

    #[test]
    fn the_handle_can_live_in_a_ui_state() {
        fn send_sync<T: Send + Sync>() {}
        send_sync::<Checker>();
    }

    fn fake(password: Option<&str>, delay_ms: u64) -> (Checker, Receiver<AuthResult>, tempfile::TempDir) {
        let d = tempfile::tempdir().unwrap();
        if let Some(p) = password {
            std::fs::write(d.path().join("password"), format!("{p}\n")).unwrap();
        }
        let (tx, rx) = channel();
        let c = Checker::with(
            Box::new(FakeAuthenticator::new(d.path().to_path_buf())),
            Duration::from_millis(delay_ms),
            move |r| {
                let _ = tx.send(r);
            },
        );
        (c, rx, d)
    }

    fn next(rx: &Receiver<AuthResult>) -> AuthResult {
        rx.recv_timeout(Duration::from_secs(5)).unwrap()
    }

    #[test]
    fn right_and_wrong_and_never_the_password_in_the_log() {
        let (c, rx, d) = fake(Some("hunter2"), 5);
        c.check(pw("nope"));
        assert_eq!(next(&rx), AuthResult::Wrong);
        c.check(pw("hunter2"));
        assert_eq!(next(&rx), AuthResult::Ok);
        let calls = std::fs::read_to_string(d.path().join("calls")).unwrap();
        assert_eq!(calls, "auth check wrong\nauth check ok\n");
    }

    #[test]
    fn missing_password_file_means_wrong() {
        let (c, rx, _d) = fake(None, 5);
        c.check(pw(""));
        assert_eq!(next(&rx), AuthResult::Wrong);
    }

    #[test]
    fn third_wrong_is_locked_and_stays_locked() {
        let (c, rx, _d) = fake(Some("x"), 1);
        for (p, want) in
            [("a", AuthResult::Wrong), ("b", AuthResult::Wrong), ("c", AuthResult::Locked), ("x", AuthResult::Locked)]
        {
            c.check(pw(p));
            assert_eq!(next(&rx), want);
        }
    }

    #[test]
    fn what_pam_said_comes_with_the_answer() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("password"), "x").unwrap();
        let (tx, rx) = channel();
        let c = Checker::reporting(Box::new(FakeAuthenticator::new(d.path().into())), Duration::ZERO, move |a| {
            let _ = tx.send(a);
        });
        let next = || rx.recv_timeout(Duration::from_secs(5)).unwrap();
        for p in ["a", "b"] {
            c.check(pw(p));
            assert_eq!(next(), Answer::from(AuthResult::Wrong), "nothing said on a plain wrong answer");
        }
        c.check(pw("c"));
        let a = next();
        assert_eq!(a.result, AuthResult::Locked);
        assert_eq!(a.said, ["The account is locked due to 3 failed logins.", "(10 minutes left to unlock)"]);
        assert_eq!(
            serde_json::to_value(&a).unwrap(),
            serde_json::json!({"result": "locked", "said": ["The account is locked due to 3 failed logins.", "(10 minutes left to unlock)"]})
        );
        let e = Answer::from(AuthResult::Error("no such service".into()));
        assert_eq!(
            serde_json::to_value(&e).unwrap(),
            serde_json::json!({"result": "error", "message": "no such service", "said": []})
        );
    }

    #[test]
    fn a_second_check_while_one_runs_is_busy_and_wrong_is_delayed() {
        let (c, rx, _d) = fake(Some("x"), 300);
        let t = std::time::Instant::now();
        c.check(pw("bad"));
        c.check(pw("x"));
        assert_eq!(next(&rx), AuthResult::Busy);
        assert_eq!(next(&rx), AuthResult::Wrong);
        assert!(t.elapsed() >= Duration::from_millis(300));
        let t = std::time::Instant::now();
        c.check(pw("x"));
        assert_eq!(next(&rx), AuthResult::Ok);
        assert!(t.elapsed() < Duration::from_millis(250), "ok is not delayed");
    }

    #[test]
    fn real_pam_only_without_a_fake_dir() {
        assert_eq!(choose(None), Choice::Pam);
        let d = PathBuf::from("/tmp/somewhere");
        assert_eq!(choose(Some(d.clone())), Choice::Fake(d));
    }

    #[test]
    fn service_names_and_classification() {
        assert_eq!(service_name(true), "ewe-lock");
        assert_eq!(service_name(false), "login");
        let none: Vec<String> = vec![];
        assert_eq!(classify(0, &none, || unreachable!()), AuthResult::Ok);
        assert_eq!(classify(ffi::AUTH_ERR, &none, || unreachable!()), AuthResult::Wrong);
        assert_eq!(classify(ffi::MAXTRIES, &none, || unreachable!()), AuthResult::Locked);
        let faillock = vec!["the account is locked due to 3 failed logins.".to_string()];
        assert_eq!(classify(ffi::AUTH_ERR, &faillock, || unreachable!()), AuthResult::Locked);
        assert_eq!(classify(4, &none, || "System error".into()), AuthResult::Error("System error".into()));
        assert_eq!(serde_json::to_value(AuthResult::Locked).unwrap(), serde_json::json!({"result": "locked"}));
    }

    #[test]
    fn the_current_user_is_found() {
        assert!(current_user().is_some_and(|u| !u.is_empty()));
    }
}
