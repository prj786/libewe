//! The operating system, the way the Python tool used it: `flock`, atomic
//! writes through a temp file, the host name, the clock, `shutil.which`,
//! children with a deadline, a detached child.

use std::ffi::OsStr;
use std::fs::File;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::io::AsRawFd;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// An `flock` held until dropped.
#[derive(Debug)]
pub struct Lock {
    _file: File,
}

impl Lock {
    /// Open (create, truncate) `path` and wait for its exclusive lock.
    pub fn exclusive(path: &Path) -> std::io::Result<Lock> {
        let f = File::create(path)?;
        flock(&f, libc::LOCK_EX)?;
        Ok(Lock { _file: f })
    }

    /// The lock if nobody holds it; `Ok(None)` when somebody does.
    pub fn try_exclusive(path: &Path) -> std::io::Result<Option<Lock>> {
        let f = File::create(path)?;
        match flock(&f, libc::LOCK_EX | libc::LOCK_NB) {
            Ok(()) => Ok(Some(Lock { _file: f })),
            Err(e) if e.raw_os_error() == Some(libc::EWOULDBLOCK) => Ok(None),
            Err(e) => Err(e),
        }
    }
}

fn flock(f: &File, op: i32) -> std::io::Result<()> {
    loop {
        // SAFETY: flock on a file descriptor this File owns.
        let r = unsafe { libc::flock(f.as_raw_fd(), op) };
        if r == 0 {
            return Ok(());
        }
        let e = std::io::Error::last_os_error();
        if e.kind() != std::io::ErrorKind::Interrupted {
            return Err(e);
        }
    }
}

/// Write `data` to a temp file in `dir` (named `<prefix>XXXXXX`, mode 0600
/// like Python's mkstemp) and rename it over `dest`. The temp file is gone
/// on any failure.
pub fn write_atomic(dir: &Path, prefix: &str, dest: &Path, data: &[u8]) -> std::io::Result<()> {
    let mut tmp = tempfile::Builder::new().prefix(prefix).rand_bytes(8).tempfile_in(dir)?;
    tmp.write_all(data)?;
    tmp.as_file().set_permissions(std::fs::Permissions::from_mode(0o600))?;
    tmp.persist(dest).map_err(|e| e.error)?;
    Ok(())
}

/// The account's home from the password database (when `$HOME` is unset).
pub fn passwd_home() -> String {
    // SAFETY: getpwuid returns a pointer into static storage or NULL; the
    // string is copied before any other libc call.
    unsafe {
        let pw = libc::getpwuid(libc::getuid());
        if pw.is_null() || (*pw).pw_dir.is_null() {
            return "/".into();
        }
        std::ffi::CStr::from_ptr((*pw).pw_dir).to_string_lossy().into_owned()
    }
}

/// `socket.gethostname()`.
pub fn hostname() -> String {
    let mut buf = [0u8; 256];
    // SAFETY: the buffer is writable for its length.
    let r = unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) };
    if r != 0 {
        return String::new();
    }
    let n = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..n]).into_owned()
}

/// Seconds since the epoch.
pub fn now_secs() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

unsafe extern "C" {
    // POSIX; not bound by the libc crate
    fn tzset();
}

struct Tm {
    year: i32,
    mon: u32,
    day: u32,
    hour: u32,
    min: u32,
    sec: u32,
}

fn tm_of(t: i64, local: bool) -> Tm {
    // SAFETY: gmtime_r / localtime_r write into the zeroed struct we own.
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        let tt = t as libc::time_t;
        if local {
            tzset();
            libc::localtime_r(&tt, &mut tm);
        } else {
            libc::gmtime_r(&tt, &mut tm);
        }
        Tm {
            year: tm.tm_year + 1900,
            mon: (tm.tm_mon + 1) as u32,
            day: tm.tm_mday as u32,
            hour: tm.tm_hour as u32,
            min: tm.tm_min as u32,
            sec: tm.tm_sec as u32,
        }
    }
}

/// `time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())`.
pub fn utc_stamp() -> String {
    let t = tm_of(now_secs() as i64, false);
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z", t.year, t.mon, t.day, t.hour, t.min, t.sec)
}

/// `time.strftime("%Y%m%d-%H%M%S")` (local time): the backup suffix.
pub fn local_stamp() -> String {
    let t = tm_of(now_secs() as i64, true);
    format!("{:04}{:02}{:02}-{:02}{:02}{:02}", t.year, t.mon, t.day, t.hour, t.min, t.sec)
}

/// Seconds since the epoch of a local wall-clock time (`mktime`).
pub fn local_to_epoch(year: i32, mon: u32, day: u32, hour: u32, min: u32, sec: u32) -> i64 {
    // SAFETY: mktime reads and normalises the struct we own.
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        tm.tm_year = year - 1900;
        tm.tm_mon = mon as i32 - 1;
        tm.tm_mday = day as i32;
        tm.tm_hour = hour as i32;
        tm.tm_min = min as i32;
        tm.tm_sec = sec as i32;
        tm.tm_isdst = -1;
        tzset();
        libc::mktime(&mut tm) as i64
    }
}

/// Days since 1970-01-01 of a civil date (proleptic Gregorian).
pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// A file's mtime as Python's `os.path.getmtime` gives it.
pub fn mtime(path: &Path) -> std::io::Result<f64> {
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::metadata(path)?;
    Ok(m.mtime() as f64 + m.mtime_nsec() as f64 * 1e-9)
}

/// `shutil.which(name)`.
pub fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).filter(|d| !d.as_os_str().is_empty()).map(|d| d.join(name)).find(|p| is_exec_file(p))
}

/// An executable regular file (`os.path.isfile(p) and os.access(p, X_OK)`).
pub fn is_exec_file(p: &Path) -> bool {
    std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// What a finished child left.
#[derive(Debug, Clone)]
pub struct Output {
    /// Exit code (`None`: killed by a signal).
    pub code: Option<i32>,
    /// Its stdout.
    pub stdout: Vec<u8>,
}

/// How running a child went.
#[derive(Debug)]
pub enum RunError {
    /// It could not be started (not there, not executable).
    Spawn(std::io::Error),
    /// It outlived its deadline and was killed.
    Timeout,
}

/// Run `argv` with stdout and stderr captured (stderr dropped) and a
/// deadline; the child is killed at the deadline. `env` adds variables.
pub fn run(argv: &[&OsStr], timeout: Duration, env: &[(&str, &str)]) -> Result<Output, RunError> {
    let (prog, args) = argv.split_first().ok_or_else(|| RunError::Spawn(std::io::ErrorKind::InvalidInput.into()))?;
    let mut cmd = Command::new(prog);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    for (k, v) in env {
        cmd.env(k, v);
    }
    let mut child = cmd.spawn().map_err(RunError::Spawn)?;
    let mut out = child.stdout.take();
    let mut err = child.stderr.take();
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(o) = out.as_mut() {
            let _ = o.read_to_end(&mut buf);
        }
        buf
    });
    let drain = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(e) = err.as_mut() {
            let _ = e.read_to_end(&mut buf);
        }
    });
    let deadline = Instant::now() + timeout;
    let mut nap = Duration::from_millis(2);
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(RunError::Timeout);
            }
            Ok(None) => {
                std::thread::sleep(nap);
                nap = (nap * 2).min(Duration::from_millis(50));
            }
            Err(e) => return Err(RunError::Spawn(e)),
        }
    };
    // a grandchild that kept the pipe open is not waited for
    let stdout = wait_thread(reader, Duration::from_millis(500)).unwrap_or_default();
    let _ = wait_thread(drain, Duration::from_millis(100));
    Ok(Output { code: status.code(), stdout })
}

fn wait_thread<T: Send + 'static>(h: std::thread::JoinHandle<T>, grace: Duration) -> Option<T> {
    let until = Instant::now() + grace;
    while !h.is_finished() {
        if Instant::now() >= until {
            return None;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    h.join().ok()
}

/// Start `argv` in a session of its own (`start_new_session=True`), stdout
/// and stderr to /dev/null, and do not wait for it. `env` adds variables.
pub fn spawn_detached(argv: &[&OsStr], env: &[(&str, &OsStr)]) -> std::io::Result<()> {
    use std::os::unix::process::CommandExt;
    let (prog, args) = argv.split_first().ok_or(std::io::ErrorKind::InvalidInput)?;
    let mut cmd = Command::new(prog);
    cmd.args(args).envs(env.iter().copied()).stdout(Stdio::null()).stderr(Stdio::null());
    // SAFETY: setsid is async-signal-safe; nothing else runs between fork and exec.
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    cmd.spawn().map(drop)
}

/// `shutil.copy2`: the bytes, the mode and the times.
pub fn copy2(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::copy(from, to)?;
    let meta = std::fs::metadata(from)?;
    let times = std::fs::FileTimes::new().set_accessed(meta.accessed()?).set_modified(meta.modified()?);
    std::fs::OpenOptions::new().write(true).open(to)?.set_times(times)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_days() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2026, 9, 1), 20697);
        assert_eq!(days_from_civil(2000, 3, 1), 11017);
    }

    #[test]
    fn locks_exclude() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join(".lock");
        let held = Lock::exclusive(&p).unwrap();
        assert!(Lock::try_exclusive(&p).unwrap().is_none());
        drop(held);
        // a child that another test forks right now shares the lock until it execs
        let free = (0..100).any(|_| {
            let got = Lock::try_exclusive(&p).unwrap().is_some();
            if !got {
                std::thread::sleep(Duration::from_millis(10));
            }
            got
        });
        assert!(free);
    }

    #[test]
    fn children_have_deadlines() {
        let out =
            run(&[OsStr::new("sh"), OsStr::new("-c"), OsStr::new("echo hi")], Duration::from_secs(5), &[]).unwrap();
        assert_eq!(out.stdout, b"hi\n");
        assert_eq!(out.code, Some(0));
        let t = Instant::now();
        assert!(matches!(
            run(&[OsStr::new("sleep"), OsStr::new("5")], Duration::from_millis(100), &[]),
            Err(RunError::Timeout)
        ));
        assert!(t.elapsed() < Duration::from_secs(3));
        assert!(matches!(run(&[OsStr::new("/nonexistent/x")], Duration::from_secs(1), &[]), Err(RunError::Spawn(_))));
    }
}
