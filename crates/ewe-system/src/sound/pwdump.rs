//! The graph from `pw-dump --monitor`: one child process for the whole
//! process (see `hub`), event-driven — it prints the graph once, then one
//! JSON array per batch of changes, and nothing at all while nothing
//! changes. Killed when the last watcher goes; started again with a growing
//! delay (1 s → 30 s) only while it keeps failing (PipeWire restarting, not
//! installed).
//!
//! **Bursts are read whole.** pw-dump prints every object that changed in
//! full (a stream or a sink node is 12–20 KB with its params), in 4 KiB
//! writes as it formats them, and a change often comes as two batches: a
//! browser renaming its stream is the stream, then — PipeWire's `Tag` param
//! carrying the name downstream — the sink and its ports. Read as it comes,
//! one such change woke the reader once per 4 KiB (a playing browser tab
//! with a clock in its title: ~1000 wakeups a minute). So when the pipe
//! turns readable the reader waits [`SETTLE`] for the rest, reads it all,
//! and publishes once — and only when the graph differs from the one it
//! published last (a port's latency or tag is not in the graph). The settle
//! is not a timer: it starts only when pw-dump has written something.

use std::io::Read;
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::graph::{ArraySplitter, Graph};
use crate::{Watch, rt};

/// How long a burst may take to arrive once its first bytes are in the pipe.
pub(crate) const SETTLE: Duration = Duration::from_millis(25);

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
    // what subscribers last got: `None` until the first graph
    let mut published: Option<Graph> = None;
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        // the first bytes of a burst: let the rest of it arrive, then read it
        // all (not before the first graph: the bar waits for that one)
        if rt::wait(stop, &[fd], None).is_none() || (published.is_some() && stop.sleep(SETTLE)) {
            let _ = child.kill();
            let _ = child.wait();
            return published.is_some();
        }
        let (applied, eof) = drain(&mut out, &mut buf, &mut split, &mut graph);
        if applied && published.as_ref() != Some(&graph) {
            published = Some(graph.clone());
            publish(graph.clone());
        }
        if eof {
            let _ = child.kill();
            let _ = child.wait();
            return published.is_some();
        }
    }
}

/// Reads what the pipe holds, applying every whole array to `graph`:
/// (an array was applied, pw-dump ended).
fn drain(out: &mut impl Read, buf: &mut [u8], split: &mut ArraySplitter, graph: &mut Graph) -> (bool, bool) {
    let mut applied = false;
    loop {
        match out.read(buf) {
            Ok(0) => return (applied, true),
            Ok(n) => {
                for array in split.feed(&buf[..n]) {
                    graph.apply_dump(&array);
                    applied = true;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => return (applied, false),
            Err(_) => return (applied, true),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A batch as pw-dump prints it, in 4 KiB pieces.
    fn pieces(text: &str) -> Vec<Vec<u8>> {
        text.as_bytes().chunks(4096).map(<[u8]>::to_vec).collect()
    }

    fn node(id: u32, name: &str, class: &str, media: &str, port_latency: u32) -> String {
        format!(
            r#"{{"id":{id},"type":"PipeWire:Interface:Node","info":{{"state":"running","props":{{"node.name":"{name}","media.class":"{class}","media.name":"{media}","pad":"{pad}"}},"params":{{"Props":[{{"channelVolumes":[0.5,0.5],"mute":false}}],"Latency":[{{"minNs":{port_latency}}}]}}}}}}"#,
            pad = "x".repeat(6000)
        )
    }

    #[test]
    fn a_burst_in_pieces_is_one_graph_and_a_repeat_is_none() {
        let mut split = ArraySplitter::default();
        let mut graph = Graph::default();
        let mut buf = vec![0u8; 64 * 1024];
        let first = format!(
            "[{},{}]\n",
            node(61, "alsa_output.x", "Audio/Sink", "", 0),
            node(79, "ewe Web", "Stream/Output/Audio", "Song", 0)
        );
        let bytes: Vec<u8> = pieces(&first).concat();
        assert!(pieces(&first).len() > 3);
        let (applied, eof) = drain(&mut std::io::Cursor::new(bytes), &mut buf, &mut split, &mut graph);
        assert!(applied && eof && graph.available);
        assert_eq!(graph.sound().streams.len(), 1);
        // the same node printed again with a param the graph does not keep: same graph
        let before = graph.clone();
        let again = format!("[{}]\n", node(61, "alsa_output.x", "Audio/Sink", "", 7));
        let (applied, _) = drain(&mut std::io::Cursor::new(again.into_bytes()), &mut buf, &mut split, &mut graph);
        assert!(applied);
        assert_eq!(graph, before);
    }
}
