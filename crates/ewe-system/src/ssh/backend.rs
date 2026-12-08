//! The SSH watcher: inotify on the `ssh` binaries + a pidfd per ssh process
//! (see the module docs). No timer except the 150 ms settle after an exec.

use std::collections::{BTreeMap, HashMap};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::{Model, Session, Tunnel, parse};
use crate::rt::{self, Inotify};
use crate::{Watch, watch::dedup};

/// An exec'd ssh sets its command line a moment after the binary is opened.
const SETTLE: Duration = Duration::from_millis(150);

/// Watch SSH: the whole model now and on every change (see the module docs).
pub fn watch(emit: impl Fn(Model) + Send + Sync + 'static) -> Watch {
    watch_with(Path::new("/proc").to_path_buf(), binaries(), emit)
}

/// Every `ssh` on `PATH` (and `/usr/bin/ssh`), resolved, once each.
fn binaries() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let path = std::env::var_os("PATH").unwrap_or_default();
    for p in std::env::split_paths(&path).map(|d| d.join("ssh")).chain([PathBuf::from("/usr/bin/ssh")]) {
        if let Ok(real) = std::fs::canonicalize(&p)
            && real.is_file()
            && !out.contains(&real)
        {
            out.push(real);
        }
    }
    out
}

fn pidfd(pid: u32) -> Option<OwnedFd> {
    // SAFETY: a plain syscall; a non-negative result is a new fd we own.
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid as libc::c_int, 0) };
    (fd >= 0).then(|| unsafe { OwnedFd::from_raw_fd(fd as i32) })
}

/// This user's ssh processes: pid → argv (without the program).
pub(crate) fn ssh_processes(proc_root: &Path, uid: u32) -> BTreeMap<u32, Vec<String>> {
    let mut out = BTreeMap::new();
    let Ok(dir) = std::fs::read_dir(proc_root) else { return out };
    for e in dir.flatten() {
        let Some(pid) = e.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else { continue };
        let p = e.path();
        if std::fs::metadata(&p).map(|m| m.uid()).ok() != Some(uid) {
            continue;
        }
        if !std::fs::read_to_string(p.join("comm")).is_ok_and(|c| c.trim() == "ssh") {
            continue;
        }
        let Ok(raw) = std::fs::read(p.join("cmdline")) else { continue };
        let args: Vec<String> =
            raw.split(|b| *b == 0).filter(|a| !a.is_empty()).map(|a| String::from_utf8_lossy(a).into_owned()).collect();
        // a ControlMaster's mux process rewrites its title ("ssh: /path [mux]")
        if args.first().is_none_or(|a| a.starts_with("ssh: ")) {
            continue;
        }
        out.insert(pid, args[1..].to_vec());
    }
    out
}

/// The model from the processes.
pub(crate) fn model(procs: &BTreeMap<u32, Vec<String>>) -> Model {
    let mut m = Model { available: true, ..Model::default() };
    for (pid, args) in procs {
        let p = parse(args);
        let Some(host) = p.host else { continue };
        if p.session {
            m.sessions.push(Session { host: host.clone(), pid: *pid });
        }
        for (kind, port) in p.tunnels {
            m.tunnels.push(Tunnel { host: host.clone(), kind, port, pid: *pid });
        }
    }
    m.tunnels.sort_by_key(|t| (t.port, t.pid));
    m
}

pub(crate) fn watch_with(
    proc_root: PathBuf,
    bins: Vec<PathBuf>,
    emit: impl Fn(Model) + Send + Sync + 'static,
) -> Watch {
    let emit = dedup(emit);
    // SAFETY: getuid cannot fail.
    let uid = unsafe { libc::getuid() };
    rt::spawn("ssh", move |stop| {
        let ino = Inotify::new().ok();
        // wd → what it watches: a binary, or the folder it lives in (an
        // upgrade replaces the file: the folder says when the new one is there)
        let mut files: HashMap<i32, PathBuf> = HashMap::new();
        let mut dirs: HashMap<i32, PathBuf> = HashMap::new();
        let add_file = |ino: &Inotify, files: &mut HashMap<i32, PathBuf>, b: &Path| {
            if let Ok(wd) = ino.add(b, libc::IN_OPEN | libc::IN_DELETE_SELF | libc::IN_MOVE_SELF) {
                files.insert(wd, b.to_path_buf());
            }
        };
        if let Some(ino) = &ino {
            for b in &bins {
                add_file(ino, &mut files, b);
                if let Some(d) = b.parent()
                    && !dirs.values().any(|x| x == d)
                    && let Ok(wd) = ino.add(d, libc::IN_CREATE | libc::IN_MOVED_TO)
                {
                    dirs.insert(wd, d.to_path_buf());
                }
            }
        }
        let mut pids: BTreeMap<u32, OwnedFd> = BTreeMap::new();
        let mut rescan_at: Option<Instant> = Some(Instant::now());
        loop {
            if rescan_at.is_some_and(|t| t <= Instant::now()) {
                rescan_at = None;
                let procs = ssh_processes(&proc_root, uid);
                pids.retain(|p, _| procs.contains_key(p));
                for p in procs.keys() {
                    if !pids.contains_key(p)
                        && let Some(fd) = pidfd(*p)
                    {
                        pids.insert(*p, fd);
                    }
                }
                emit(model(&procs));
            }
            let mut fds: Vec<i32> = ino.iter().map(|i| i.raw()).collect();
            let pid_list: Vec<u32> = pids.keys().copied().collect();
            fds.extend(pids.values().map(|f| f.as_raw_fd()));
            let timeout = rescan_at.map(|t| t.saturating_duration_since(Instant::now()));
            let Some(ready) = rt::wait(&stop, &fds, timeout) else { return };
            let base = usize::from(ino.is_some());
            if ready[base..].iter().any(|r| *r) {
                // an ssh ended: look now (and close its pidfd)
                for (i, r) in ready[base..].iter().enumerate() {
                    if *r {
                        pids.remove(&pid_list[i]);
                    }
                }
                rescan_at = Some(Instant::now());
            }
            if let Some(ino) = ino.as_ref().filter(|_| ready.first() == Some(&true)) {
                for e in ino.read() {
                    if let Some(b) = files.get(&e.wd).cloned() {
                        if e.mask & libc::IN_OPEN != 0 {
                            rescan_at.get_or_insert(Instant::now() + SETTLE);
                        }
                        if e.mask & (libc::IN_DELETE_SELF | libc::IN_MOVE_SELF | libc::IN_IGNORED) != 0 {
                            files.remove(&e.wd);
                            ino.remove(e.wd);
                            // the new file may already be there
                            if b.is_file() {
                                add_file(ino, &mut files, &b);
                            }
                        }
                    } else if let Some(d) = dirs.get(&e.wd) {
                        let Some(name) = e.name else { continue };
                        let b = d.join(name);
                        if bins.contains(&b) && !files.values().any(|f| *f == b) {
                            add_file(ino, &mut files, &b);
                            rescan_at.get_or_insert(Instant::now() + SETTLE);
                        }
                    }
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn processes_become_the_model() {
        let procs: BTreeMap<u32, Vec<String>> = [
            (10, "me@box".split(' ').map(str::to_owned).collect()),
            (11, "-N -D 127.0.0.1:41080 home".split(' ').map(str::to_owned).collect()),
            (12, "-L 8080:localhost:80 box".split(' ').map(str::to_owned).collect()),
            (13, "-O check box".split(' ').map(str::to_owned).collect()),
        ]
        .into();
        let m = model(&procs);
        assert_eq!(m.sessions, [Session { host: "box".into(), pid: 10 }, Session { host: "box".into(), pid: 12 }]);
        assert_eq!(
            m.tunnels.iter().map(|t| (t.host.as_str(), t.kind, t.port, t.pid)).collect::<Vec<_>>(),
            [("box", super::super::TunnelKind::Local, 8080, 12), ("home", super::super::TunnelKind::Socks, 41080, 11)]
        );
    }

    /// The real thing, with nothing on the network: an ssh whose
    /// ProxyCommand is `sleep` waits for a banner that never comes. It must
    /// appear because the binary was opened (there is no polling at all),
    /// and go when it ends.
    #[test]
    fn a_real_ssh_appears_and_goes_without_polling() {
        let Some(ssh) = rt::which("ssh") else {
            eprintln!("skipped: no ssh");
            return;
        };
        let seen = Arc::new(Mutex::new(Vec::<Model>::new()));
        let s = seen.clone();
        let _w = watch(move |m| s.lock().unwrap().push(m));
        let wait = |ok: &dyn Fn(&Model) -> bool| {
            for _ in 0..150 {
                if seen.lock().unwrap().last().is_some_and(ok) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            panic!("never: {:#?}", seen.lock().unwrap().last());
        };
        wait(&|m| m.available);
        let started = Instant::now();
        let mut child = std::process::Command::new(ssh)
            .args([
                "-N",
                "-D",
                "127.0.0.1:41999",
                "-o",
                "ProxyCommand=sleep 60",
                "-o",
                "BatchMode=yes",
                "-F",
                "/dev/null",
                "ewe-test-host",
            ])
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        wait(&|m| m.tunnels.iter().any(|t| t.host == "ewe-test-host" && t.port == 41999 && t.pid == child.id()));
        assert!(started.elapsed() < Duration::from_secs(2), "seen in {:?}", started.elapsed());
        // SIGTERM: ssh ends its ProxyCommand too
        // SAFETY: a plain kill(2) of our own child.
        unsafe { libc::kill(child.id() as i32, libc::SIGTERM) };
        let _ = child.wait();
        wait(&|m| !m.tunnels.iter().any(|t| t.host == "ewe-test-host"));
    }
}
