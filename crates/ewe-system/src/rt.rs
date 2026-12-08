//! The plumbing every watcher shares: its own thread, the stop signal, and
//! waiting on file descriptors without a timer.
//!
//! A watcher's thread gets a [`Stop`]. Its fd turns readable (end of file)
//! the moment the [`Watch`] is dropped, so a thread blocked in `poll(2)` or
//! in an async wait wakes and ends: no thread ever checks a flag on a clock.

#![allow(dead_code)]

use std::ffi::OsString;
use std::io;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::OsStringExt;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::Watch;

/// What a watcher's thread is handed: it says when to end.
pub(crate) struct Stop {
    flag: Arc<AtomicBool>,
    fd: OwnedFd,
}

impl Stop {
    /// The watcher was dropped.
    pub fn is_set(&self) -> bool {
        self.flag.load(Ordering::SeqCst)
    }

    /// Readable (end of file) once the watcher is dropped.
    pub fn fd(&self) -> BorrowedFd<'_> {
        self.fd.as_fd()
    }

    /// Sleeps `d`, or less when the watcher is dropped meanwhile. True: stopped.
    pub fn sleep(&self, d: Duration) -> bool {
        match wait(self, &[], Some(d)) {
            None => true,
            Some(_) => self.is_set(),
        }
    }

    /// Resolves when the watcher is dropped.
    #[cfg(feature = "dbus")]
    pub async fn wait(&self) {
        let Ok(fd) = self.fd.try_clone() else { return std::future::pending().await };
        match async_io::Async::new(fd) {
            Ok(a) => {
                let _ = a.readable().await;
            }
            Err(_) => std::future::pending().await,
        }
    }
}

/// Runs `f` on a thread of its own (named `ewe-<name>`); dropping the
/// returned [`Watch`] tells it to stop.
pub(crate) fn spawn(name: &str, f: impl FnOnce(Stop) + Send + 'static) -> Watch {
    let (read, write) = match pipe() {
        Ok(p) => p,
        Err(_) => return Watch::none(),
    };
    let flag = Arc::new(AtomicBool::new(false));
    let stop = Stop { flag: flag.clone(), fd: read };
    let spawned = std::thread::Builder::new().name(format!("ewe-{name}")).spawn(move || f(stop));
    if spawned.is_err() {
        return Watch::none();
    }
    Watch::new(flag, move || drop(write))
}

/// Runs `fut` on this thread until it ends or the watcher is dropped
/// (`None` then).
#[cfg(feature = "dbus")]
pub(crate) fn block_on<T>(stop: &Stop, fut: impl std::future::Future<Output = T>) -> Option<T> {
    async_io::block_on(futures_lite::future::or(async { Some(fut.await) }, async {
        stop.wait().await;
        None
    }))
}

/// A close-on-exec pipe: (read, write).
pub(crate) fn pipe() -> io::Result<(OwnedFd, OwnedFd)> {
    let mut fds = [0 as libc::c_int; 2];
    // SAFETY: pipe2 fills both slots on success; each fd is then owned once.
    let rc = unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: fresh descriptors from pipe2, owned by nothing else.
    Ok(unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) })
}

/// Waits until one of `fds` is readable (or hung up), `timeout` passes, or
/// the watcher is dropped. `None`: stopped. Otherwise one flag per fd
/// (all false on a timeout).
pub(crate) fn wait(stop: &Stop, fds: &[RawFd], timeout: Option<Duration>) -> Option<Vec<bool>> {
    let deadline = timeout.map(|t| Instant::now() + t);
    let mut pfds: Vec<libc::pollfd> = fds
        .iter()
        .chain(std::iter::once(&stop.fd.as_raw_fd()))
        .map(|&fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 })
        .collect();
    loop {
        let ms = match deadline {
            None => -1,
            Some(d) => d.saturating_duration_since(Instant::now()).as_millis().min(i32::MAX as u128) as i32,
        };
        // SAFETY: pfds is a valid, exclusively borrowed array of pollfd.
        let rc = unsafe { libc::poll(pfds.as_mut_ptr(), pfds.len() as libc::nfds_t, ms) };
        if rc < 0 {
            if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return None;
        }
        let last = pfds.len() - 1;
        if pfds[last].revents != 0 || stop.is_set() {
            return None;
        }
        return Some(pfds[..last].iter().map(|p| p.revents != 0).collect());
    }
}

/// Puts an fd in non-blocking mode.
pub(crate) fn set_nonblocking(fd: RawFd) {
    // SAFETY: fcntl on a descriptor we own; flags read then written back.
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        if flags >= 0 {
            libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK);
        }
    }
}

/// Lines from a non-blocking reader, as they complete.
#[derive(Default)]
pub(crate) struct Lines {
    buf: Vec<u8>,
}

impl Lines {
    /// Reads what is there. Returns the complete lines, and whether the
    /// other end is closed.
    pub fn read(&mut self, fd: RawFd) -> (Vec<String>, bool) {
        let mut eof = false;
        let mut chunk = [0u8; 16 * 1024];
        loop {
            // SAFETY: reading into a stack buffer of the length passed.
            let n = unsafe { libc::read(fd, chunk.as_mut_ptr().cast(), chunk.len()) };
            if n > 0 {
                self.buf.extend_from_slice(&chunk[..n as usize]);
                continue;
            }
            if n == 0 {
                eof = true;
            } else {
                let e = io::Error::last_os_error();
                if e.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                if e.kind() != io::ErrorKind::WouldBlock {
                    eof = true;
                }
            }
            break;
        }
        let mut lines = Vec::new();
        while let Some(i) = self.buf.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.buf.drain(..=i).collect();
            lines.push(String::from_utf8_lossy(&line[..line.len() - 1]).into_owned());
        }
        (lines, eof)
    }

    /// Whatever is left after the last newline.
    pub fn rest(&mut self) -> String {
        String::from_utf8_lossy(&std::mem::take(&mut self.buf)).into_owned()
    }
}

/// inotify, with only what the watchers use.
pub(crate) struct Inotify {
    fd: OwnedFd,
}

/// One inotify event.
#[derive(Debug, Clone)]
pub(crate) struct InotifyEvent {
    pub wd: i32,
    pub mask: u32,
    pub name: Option<OsString>,
}

impl Inotify {
    pub fn new() -> io::Result<Inotify> {
        // SAFETY: plain syscall; the fd is owned below.
        let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC | libc::IN_NONBLOCK) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: a fresh descriptor.
        Ok(Inotify { fd: unsafe { OwnedFd::from_raw_fd(fd) } })
    }

    pub fn add(&self, path: &Path, mask: u32) -> io::Result<i32> {
        let c = std::ffi::CString::new(path.as_os_str().as_encoded_bytes())
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        // SAFETY: valid fd and NUL-terminated path.
        let wd = unsafe { libc::inotify_add_watch(self.fd.as_raw_fd(), c.as_ptr(), mask) };
        if wd < 0 { Err(io::Error::last_os_error()) } else { Ok(wd) }
    }

    pub fn remove(&self, wd: i32) {
        // SAFETY: valid fd; a stale wd only returns EINVAL.
        unsafe { libc::inotify_rm_watch(self.fd.as_raw_fd(), wd) };
    }

    pub fn raw(&self) -> RawFd {
        self.fd.as_raw_fd()
    }

    /// The events waiting now (non-blocking).
    pub fn read(&self) -> Vec<InotifyEvent> {
        let mut out = Vec::new();
        let mut buf = [0u8; 8192];
        loop {
            // SAFETY: reading into a stack buffer of the length passed.
            let n = unsafe { libc::read(self.fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
            if n <= 0 {
                break;
            }
            let mut at = 0usize;
            let n = n as usize;
            let head = std::mem::size_of::<libc::inotify_event>();
            while at + head <= n {
                // SAFETY: the kernel wrote whole inotify_event records; read unaligned.
                let ev: libc::inotify_event = unsafe { std::ptr::read_unaligned(buf.as_ptr().add(at).cast()) };
                let len = ev.len as usize;
                let name = (len > 0 && at + head + len <= n).then(|| {
                    let raw = &buf[at + head..at + head + len];
                    let end = raw.iter().position(|b| *b == 0).unwrap_or(raw.len());
                    OsString::from_vec(raw[..end].to_vec())
                });
                out.push(InotifyEvent { wd: ev.wd, mask: ev.mask, name });
                at += head + len;
            }
        }
        out
    }
}

/// The user's runtime folder (`$XDG_RUNTIME_DIR`, else `/run/user/<uid>`).
pub(crate) fn runtime_dir() -> std::path::PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|v| !v.is_empty())
        .map(Into::into)
        // SAFETY: getuid cannot fail.
        .unwrap_or_else(|| format!("/run/user/{}", unsafe { libc::getuid() }).into())
}

/// `$HOME`.
pub(crate) fn home() -> std::path::PathBuf {
    std::env::var_os("HOME").filter(|v| !v.is_empty()).map(Into::into).unwrap_or_else(|| "/".into())
}

/// A program on `PATH` (or a path), resolved.
pub(crate) fn which(program: &str) -> Option<std::path::PathBuf> {
    if program.contains('/') {
        let p = Path::new(program);
        return p.is_file().then(|| p.to_path_buf());
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(program)).find(|p| p.is_file())
}

/// Runs a tool that prints one JSON object (ewe's rule 5) and parses it.
/// `None`: it is not there, or it printed nothing readable.
pub(crate) fn run_json(program: &std::path::Path, args: &[&str]) -> Option<serde_json::Value> {
    let out = std::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    // the last line that parses: tools sometimes print a warning first
    text.lines()
        .rev()
        .find_map(|l| serde_json::from_str(l.trim()).ok())
        .or_else(|| serde_json::from_str(text.trim()).ok())
}

/// One of ewe's own tools (`ewe-game`, `ewe-ime`, `ewe-remote` …): `$<env>`
/// (tests), else on `PATH`, else beside the shell (`~/.config/quickshell` is
/// a link into ewe's tree: `../../bin/<name>`).
pub(crate) fn ewe_tool(name: &str, env: &str) -> Option<std::path::PathBuf> {
    if let Some(p) = std::env::var_os(env).filter(|v| !v.is_empty()) {
        return Some(p.into());
    }
    which(name).or_else(|| {
        let shell = home().join(".config/quickshell");
        let p = std::fs::canonicalize(shell).ok()?.join("../../bin").join(name);
        p.is_file().then_some(p)
    })
}

/// Watches one file: `read` runs now and after every change to it (written,
/// replaced, removed — `None` then). inotify on the FILE itself while it
/// exists, so other files in its folder never wake us (ewe-sync rewrites
/// `sync-folders.json` beside ewe's other state every few seconds); an atomic
/// replace deletes the watched inode and the watch moves to the new one. The
/// folder is watched only while the file is missing or unreadable (pacman's
/// `db.lck` is mode 0000), and the folder above while the folder is missing
/// (`$XDG_RUNTIME_DIR/ewe` appears with the first ewe tool that writes
/// there). A burst of writes settles for 30 ms.
pub(crate) fn watch_file<M: Send + 'static>(
    name: &str,
    path: std::path::PathBuf,
    emit: crate::Emit<M>,
    read: impl Fn(Option<Vec<u8>>) -> M + Send + 'static,
) -> Watch {
    spawn(name, move |stop| {
        let Ok(ino) = Inotify::new() else {
            emit(read(load(&path)));
            return;
        };
        let (Some(dir), Some(file)) =
            (path.parent().map(Path::to_path_buf), path.file_name().map(|f| f.to_os_string()))
        else {
            return;
        };
        let dir_name = dir.file_name().map(|f| f.to_os_string());
        let up = dir.parent().map(Path::to_path_buf);
        const FILE: u32 =
            libc::IN_MODIFY | libc::IN_CLOSE_WRITE | libc::IN_ATTRIB | libc::IN_DELETE_SELF | libc::IN_MOVE_SELF;
        const DIR: u32 = libc::IN_CREATE
            | libc::IN_MOVED_TO
            | libc::IN_DELETE
            | libc::IN_MOVED_FROM
            | libc::IN_DELETE_SELF
            | libc::IN_MOVE_SELF;
        #[derive(Clone, Copy, PartialEq)]
        enum On {
            File(i32),
            Dir(i32),
            Up(i32),
            Nothing,
        }
        let arm = |ino: &Inotify| -> On {
            if let Ok(wd) = ino.add(&path, FILE) {
                return On::File(wd);
            }
            if let Ok(wd) = ino.add(&dir, DIR) {
                return On::Dir(wd);
            }
            match up.as_ref().map(|u| ino.add(u, libc::IN_CREATE | libc::IN_MOVED_TO)) {
                Some(Ok(wd)) => On::Up(wd),
                _ => On::Nothing,
            }
        };
        let mut on = arm(&ino);
        emit(read(load(&path)));
        loop {
            if wait(&stop, &[ino.raw()], None).is_none() {
                return;
            }
            let changed = ino.read().into_iter().any(|e| match on {
                On::File(wd) => e.wd == wd,
                On::Dir(wd) => {
                    e.wd == wd
                        && (e.name.as_deref() == Some(file.as_os_str())
                            || e.mask & (libc::IN_DELETE_SELF | libc::IN_MOVE_SELF | libc::IN_IGNORED) != 0)
                }
                On::Up(wd) => e.wd == wd && e.name.as_deref() == dir_name.as_deref(),
                On::Nothing => false,
            });
            if !changed {
                continue;
            }
            // a burst of writes: settle, then look again from scratch
            while let Some(r) = wait(&stop, &[ino.raw()], Some(Duration::from_millis(30))) {
                if !r[0] {
                    break;
                }
                ino.read();
            }
            if stop.is_set() {
                return;
            }
            if let On::File(wd) | On::Dir(wd) | On::Up(wd) = on {
                ino.remove(wd);
            }
            on = arm(&ino);
            emit(read(load(&path)));
        }
    })
}

/// A file's bytes; `None` only when it is not there (a file that exists but
/// cannot be read — pacman's `db.lck` is mode 0000 — is `Some(empty)`).
fn load(path: &Path) -> Option<Vec<u8>> {
    match std::fs::read(path) {
        Ok(b) => Some(b),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(_) => Some(Vec::new()),
    }
}

/// Writes a file atomically (a temporary beside it, then a rename), so a
/// watcher sees one change and never half a file.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension(format!("tmp.{}", std::process::id()));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}
