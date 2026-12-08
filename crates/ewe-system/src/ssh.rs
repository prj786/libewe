//! SSH: connections out of this computer that are open now.
//!
//! Sessions (`ssh host`) and tunnels (`ssh -D`, `-L`, `-R`, and ewe's own
//! SOCKS tunnel from the `ewe.ssh` plugin): this user's `ssh` processes,
//! read from `/proc`, their command lines parsed the way ssh parses them.
//!
//! Linux tells an unprivileged process nothing when another process starts,
//! but `execve` OPENS the program it runs: an inotify `IN_OPEN` watch on
//! each `ssh` binary on `PATH` fires when an ssh starts (verified on Linux
//! 7.3: open at exec, close-nowrite at exit), and a pidfd per ssh process
//! says when it ends. So this watcher is event-driven too: `/proc` is read
//! once at the start, 150 ms after an ssh binary is opened (its command line
//! is set by then), and when one of the processes exits. An ssh run from a
//! binary that is not on `PATH` at the start is seen at the next of those
//! moments.

use serde::Serialize;

/// Open SSH connections.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Model {
    /// `/proc` was read.
    pub available: bool,
    /// Interactive sessions or commands.
    pub sessions: Vec<Session>,
    /// Tunnels.
    pub tunnels: Vec<Tunnel>,
}

/// An SSH session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Session {
    /// The host as typed (an alias from `~/.ssh/config`, or a name), without
    /// the `user@`.
    pub host: String,
    /// The `ssh` process.
    pub pid: u32,
}

/// An SSH tunnel.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Tunnel {
    /// The host.
    pub host: String,
    /// What it forwards.
    pub kind: TunnelKind,
    /// The local (or remote, for `-R`) port.
    pub port: u16,
    /// The `ssh` process.
    pub pid: u32,
}

/// What a tunnel forwards.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TunnelKind {
    /// `-D`: a SOCKS proxy.
    Socks,
    /// `-L`: a local port to a remote one.
    Local,
    /// `-R`: a remote port to a local one.
    Remote,
}

/// What one ssh command line does.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Parsed {
    /// The destination as typed, without `user@` (and `ssh://` and `:port`).
    pub host: Option<String>,
    /// A session: not `-N`, not a `-W` stdio forward, not a control command
    /// (`-O`), not a git transfer.
    pub session: bool,
    pub tunnels: Vec<(TunnelKind, u16)>,
}

/// ssh's options that take an argument (OpenSSH 10: `-BbcDEeFIiJLlmOoPpQRSWw`).
const WITH_ARG: &str = "BbcDEeFIiJLlmOoPpQRSWw";

/// The port of a `-D` / `-L` / `-R` spec: `[bind:]port[:host:hostport]`,
/// IPv6 binds in brackets; a unix socket path has none.
fn forward_port(kind: TunnelKind, spec: &str) -> Option<u16> {
    // fields split on ':' outside [brackets]
    let mut fields = Vec::new();
    let mut cur = String::new();
    let mut depth = 0;
    for c in spec.chars() {
        match c {
            '[' => depth += 1,
            ']' => depth -= 1,
            ':' if depth == 0 => {
                fields.push(std::mem::take(&mut cur));
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    fields.push(cur);
    let port = |s: &str| s.trim().parse::<u16>().ok();
    match (kind, fields.len()) {
        // -D port | -D bind:port ; -R port (remote dynamic) | -R bind:port
        (TunnelKind::Socks, 1) | (TunnelKind::Remote, 1) => port(&fields[0]),
        (TunnelKind::Socks, 2) | (TunnelKind::Remote, 2) => port(&fields[1]),
        // port:host:hostport | port:socket
        (_, 3) => port(&fields[0]),
        (_, 2) => port(&fields[0]),
        // bind:port:host:hostport
        (_, 4) => port(&fields[1]),
        _ => None,
    }
}

/// Parses ssh's argv (without the program name) like ssh does: options
/// until the destination, combined flags (`-NfL 8080:h:80`), an option's
/// argument glued on (`-p22`) or next.
pub(crate) fn parse(args: &[String]) -> Parsed {
    let mut p = Parsed { session: true, ..Parsed::default() };
    let mut command: Vec<&str> = Vec::new();
    let mut i = 0;
    let mut no_command = false;
    while i < args.len() {
        let a = args[i].as_str();
        if p.host.is_some() {
            command.push(a);
            i += 1;
            continue;
        }
        if a == "--" {
            i += 1;
            if let Some(h) = args.get(i) {
                p.host = Some(h.clone());
            }
            i += 1;
            continue;
        }
        if let Some(flags) = a.strip_prefix('-').filter(|f| !f.is_empty()) {
            let chars: Vec<char> = flags.chars().collect();
            let mut j = 0;
            while j < chars.len() {
                let c = chars[j];
                if WITH_ARG.contains(c) {
                    let glued: String = chars[j + 1..].iter().collect();
                    let value = if glued.is_empty() {
                        i += 1;
                        args.get(i).cloned().unwrap_or_default()
                    } else {
                        glued
                    };
                    match c {
                        'D' => {
                            p.tunnels.extend(forward_port(TunnelKind::Socks, &value).map(|n| (TunnelKind::Socks, n)))
                        }
                        'L' => {
                            p.tunnels.extend(forward_port(TunnelKind::Local, &value).map(|n| (TunnelKind::Local, n)))
                        }
                        'R' => {
                            p.tunnels.extend(forward_port(TunnelKind::Remote, &value).map(|n| (TunnelKind::Remote, n)))
                        }
                        'W' | 'O' => p.session = false,
                        'o' if value.to_ascii_lowercase().starts_with("sessiontype")
                            && value.to_ascii_lowercase().contains("none") =>
                        {
                            no_command = true
                        }
                        _ => {}
                    }
                    break;
                }
                if c == 'N' {
                    no_command = true;
                }
                j += 1;
            }
            i += 1;
            continue;
        }
        p.host = Some(a.to_owned());
        i += 1;
    }
    if let Some(h) = p.host.take() {
        let h = h.strip_prefix("ssh://").unwrap_or(&h);
        let h = h.rsplit_once('@').map(|(_, h)| h).unwrap_or(h);
        let h = match h.strip_prefix('[') {
            Some(v6) => v6.split(']').next().unwrap_or(v6),
            None if h.matches(':').count() == 1 => h.split(':').next().unwrap_or(h),
            None => h,
        };
        p.host = Some(h.to_owned());
    }
    if no_command || p.host.is_none() {
        p.session = false;
    }
    if command.first().is_some_and(|c| {
        c.starts_with("git-upload-pack") || c.starts_with("git-receive-pack") || c.starts_with("git-upload-archive")
    }) {
        p.session = false;
    }
    p
}

#[cfg(feature = "ssh")]
mod backend;
#[cfg(feature = "ssh")]
pub use backend::watch;

#[cfg(test)]
mod tests {
    use super::*;

    fn p(cmd: &str) -> Parsed {
        parse(&cmd.split_whitespace().map(str::to_owned).collect::<Vec<_>>())
    }

    #[test]
    fn sessions_and_hosts() {
        assert_eq!(p("myserver"), Parsed { host: Some("myserver".into()), session: true, tunnels: vec![] });
        assert_eq!(p("-p 2222 me@build.example.org").host.as_deref(), Some("build.example.org"));
        assert_eq!(p("-p2222 -i ~/.ssh/k -o StrictHostKeyChecking=no box uptime").host.as_deref(), Some("box"));
        assert_eq!(p("-l me -J jump box").host.as_deref(), Some("box"), "-J takes the jump host, not the destination");
        assert_eq!(p("ssh://me@box:2200").host.as_deref(), Some("box"));
        assert_eq!(p("-6 me@[fe80::1]").host.as_deref(), Some("fe80::1"));
        assert_eq!(p("-t -- host").host.as_deref(), Some("host"));
        // not sessions: control commands, stdio forwards (ProxyJump's helper), git
        assert!(!p("-O check box").session);
        assert!(!p("-W [%h]:%p jump").session);
        assert!(!p("-o SendEnv=GIT_PROTOCOL git@github.com git-upload-pack 'prj786/ewe.git'").session);
        assert!(p("git@github.com").session);
    }

    #[test]
    fn tunnels_like_ssh_reads_them() {
        let t = p("-NfL 8080:localhost:80 -D 1080 -R 9000:localhost:22 host");
        assert_eq!(t.tunnels, [(TunnelKind::Local, 8080), (TunnelKind::Socks, 1080), (TunnelKind::Remote, 9000)]);
        assert!(!t.session, "-N: a tunnel, not a session");
        assert_eq!(t.host.as_deref(), Some("host"));
        assert_eq!(p("-D 127.0.0.1:1080 -N h").tunnels, [(TunnelKind::Socks, 1080)]);
        assert_eq!(p("-D[::1]:1081 -N h").tunnels, [(TunnelKind::Socks, 1081)]);
        assert_eq!(p("-L 0.0.0.0:5432:db:5432 h").tunnels, [(TunnelKind::Local, 5432)]);
        assert_eq!(p("-L [::1]:5432:db:5432 h").tunnels, [(TunnelKind::Local, 5432)]);
        assert_eq!(p("-R 2222 h").tunnels, [(TunnelKind::Remote, 2222)], "-R port: remote dynamic forward");
        assert_eq!(p("-L 7000:/run/sock h").tunnels, [(TunnelKind::Local, 7000)]);
        assert_eq!(p("-L /tmp/a.sock:/run/b.sock h").tunnels, []);
        // a tunnel in an interactive session: both
        let both = p("-L 8080:localhost:80 h");
        assert!(both.session && both.tunnels.len() == 1);
        // the ewe.ssh plugin's SOCKS tunnel
        let ewe = p("-N -D 127.0.0.1:41080 -o ExitOnForwardFailure=yes -o ServerAliveInterval=30 home");
        assert_eq!(
            (ewe.session, ewe.tunnels.clone(), ewe.host.as_deref()),
            (false, vec![(TunnelKind::Socks, 41080)], Some("home"))
        );
        assert!(!p("-o SessionType=none -D 1 h").session);
    }
}
