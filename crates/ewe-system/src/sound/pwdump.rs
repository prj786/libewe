//! The graph from `pw-dump --monitor`: one child process for the whole
//! process (see `hub`), event-driven — it prints the graph once, then one
//! JSON array per batch of changes, and nothing at all while nothing
//! changes. Killed when the last watcher goes; started again with a growing
//! delay (1 s → 30 s) only while it keeps failing (PipeWire restarting, not
//! installed).

use std::io::Read;
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::graph::{ArraySplitter, Graph};
use crate::{Watch, rt};

/// Starts the source; `publish` gets every new graph (an unavailable one
/// while pw-dump is not running).
pub(crate) fn start(publish: impl Fn(Graph) + Send + 'static) -> Watch {
    rt::spawn("pw-dump", move |stop| {
        let mut backoff = Duration::from_secs(1);
        loop {
            let started = Instant::now();
            let produced = run_once(&stop, &publish);
            if stop.is_set() {
                return;
            }
            publish(Graph::default());
            if produced && started.elapsed() > Duration::from_secs(10) {
                backoff = Duration::from_secs(1);
            }
            if stop.sleep(backoff) {
                return;
            }
            backoff = (backoff * 2).min(Duration::from_secs(30));
        }
    })
}

/// One pw-dump run, until it ends or the watcher stops. True: it sent a graph.
fn run_once(stop: &rt::Stop, publish: &impl Fn(Graph)) -> bool {
    let Some(tool) = rt::which("pw-dump") else { return false };
    let mut cmd = Command::new(tool);
    cmd.args(["--monitor", "--no-colors"]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    // SAFETY: prctl in the child before exec; async-signal-safe.
    unsafe {
        cmd.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
            Ok(())
        });
    }
    let Ok(mut child) = cmd.spawn() else { return false };
    let Some(mut out) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return false;
    };
    let fd = out.as_raw_fd();
    rt::set_nonblocking(fd);
    let mut split = ArraySplitter::default();
    let mut graph = Graph::default();
    let mut produced = false;
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        if rt::wait(stop, &[fd], None).is_none() {
            let _ = child.kill();
            let _ = child.wait();
            return produced;
        }
        let mut eof = false;
        let mut changed = false;
        loop {
            match out.read(&mut buf) {
                Ok(0) => {
                    eof = true;
                    break;
                }
                Ok(n) => {
                    for array in split.feed(&buf[..n]) {
                        graph.apply_dump(&array);
                        changed = true;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(_) => {
                    eof = true;
                    break;
                }
            }
        }
        if changed {
            produced = true;
            publish(graph.clone());
        }
        if eof {
            let _ = child.kill();
            let _ = child.wait();
            return produced;
        }
    }
}
