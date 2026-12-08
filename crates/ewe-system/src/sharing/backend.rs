//! The sharing watcher (systemd --user over D-Bus + the sshd's journal) and
//! the actions (`ewe-remote`).

use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::time::Duration;

use futures_lite::io::{AsyncBufReadExt, BufReader, Lines};
use futures_lite::{StreamExt, future};
use serde_json::Value;
use zbus::Connection;
use zbus::zvariant::OwnedObjectPath;

use super::{Code, Model, Person};
use crate::bus::{self, Bus, PROPS, owner_rule, signal_rule};
use crate::{Error, Watch, rt, watch::dedup};

const SYSTEMD: &str = "org.freedesktop.systemd1";
const SYSTEMD_PATH: &str = "/org/freedesktop/systemd1";
const MANAGER: &str = "org.freedesktop.systemd1.Manager";
const UNIT_IFACE: &str = "org.freedesktop.systemd1.Unit";
const UNIT: &str = "ewe-remote-sshd.service";
/// A login is a burst of lines; the status waits for the end of it.
const SETTLE: Duration = Duration::from_millis(600);

/// Where `ewe-remote` and `journalctl` come from: `PATH`, or a folder of fakes.
#[derive(Clone, Debug, Default)]
pub(crate) struct Tools {
    pub dir: Option<PathBuf>,
}

impl Tools {
    fn find(&self, name: &str) -> Option<PathBuf> {
        match &self.dir {
            Some(d) => Some(d.join(name)).filter(|p| p.is_file()),
            None => rt::which(name),
        }
    }

    /// `ewe-remote <args>`: its JSON; an `ok: false` answer is an error.
    fn remote(&self, args: &[&str]) -> Result<Value, Error> {
        let tool = self.find("ewe-remote").ok_or_else(|| Error::unavailable("ewe-remote is not installed"))?;
        let v =
            rt::run_json(&tool, args).ok_or_else(|| Error::failed("ewe-remote", "ewe-remote said nothing readable"))?;
        if v.get("ok").and_then(Value::as_bool) == Some(false) {
            let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_owned();
            let message = if s("message").is_empty() { s("error") } else { s("message") };
            return Err(Error::failed(s("error"), message));
        }
        Ok(v)
    }
}

/// The model from `ewe-remote status` (`sharing` from systemd).
pub(crate) fn from_status(v: &Value, sharing: bool) -> Model {
    let t = v.get("this").cloned().unwrap_or(Value::Null);
    let sessions = t.get("sessions").and_then(Value::as_array).cloned().unwrap_or_default();
    let str_of = |s: &Value, k: &str| s.get(k).and_then(Value::as_str).filter(|x| !x.is_empty()).map(str::to_owned);
    let connected = sessions
        .iter()
        .filter(|s| str_of(s, "id").is_some_and(|id| id != "pairing"))
        .map(|s| Person {
            id: str_of(s, "id").unwrap_or_default(),
            name: str_of(s, "name").unwrap_or_else(|| "a computer".into()),
            from: str_of(s, "from"),
            since: s.get("since").and_then(Value::as_i64),
        })
        .collect();
    Model {
        available: true,
        sharing,
        port: sharing.then(|| t.get("port").and_then(Value::as_u64).and_then(|p| u16::try_from(p).ok())).flatten(),
        connected: if sharing { connected } else { Vec::new() },
        pairing: sharing && sessions.iter().any(|s| str_of(s, "id").as_deref() == Some("pairing")),
        allowed: t.get("allowed").and_then(Value::as_array).map_or(0, |a| a.len() as u32),
    }
}

/// A line that means someone came or went (`RemoteState.qml`'s list).
pub(crate) fn is_login_line(l: &str) -> bool {
    [
        "Accepted publickey",
        "Disconnected from",
        "Connection closed",
        "Received disconnect",
        "Close session",
        "Connection reset",
    ]
    .iter()
    .any(|w| l.contains(w))
}

/// Watch ewe sharing: the whole model now and on every change.
pub fn watch(emit: impl Fn(Model) + Send + Sync + 'static) -> Watch {
    watch_on(Bus::Session, emit)
}

/// [`watch`] with systemd on another bus (tests: a private one, with a fake
/// systemd and a fake `ewe-remote`).
pub fn watch_on(bus: Bus, emit: impl Fn(Model) + Send + Sync + 'static) -> Watch {
    watch_with(bus, Tools::default(), emit)
}

/// The journal follower: killed with its owner.
struct Journal {
    child: Child,
    lines: Lines<BufReader<async_io::Async<ChildStdout>>>,
}

impl Drop for Journal {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn journal(tools: &Tools) -> Option<Journal> {
    let mut cmd = Command::new(tools.find("journalctl")?);
    cmd.args(["--user", "-u", UNIT, "-f", "-n", "0", "-o", "cat"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    // SAFETY: prctl in the child before exec; async-signal-safe.
    unsafe {
        cmd.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
            Ok(())
        });
    }
    let mut child = cmd.spawn().ok()?;
    let out = child.stdout.take()?;
    let lines = BufReader::new(async_io::Async::new(out).ok()?).lines();
    Some(Journal { child, lines })
}

async fn unit_path(conn: &Connection) -> Option<OwnedObjectPath> {
    for method in ["GetUnit", "LoadUnit"] {
        if let Ok(m) = conn.call_method(Some(SYSTEMD), SYSTEMD_PATH, Some(MANAGER), method, &(UNIT,)).await
            && let Ok(p) = m.body().deserialize::<OwnedObjectPath>()
        {
            return Some(p);
        }
    }
    None
}

async fn active(conn: &Connection, path: &str) -> bool {
    bus::get_prop(conn, SYSTEMD, path, UNIT_IFACE, "ActiveState")
        .await
        .and_then(|v| bus::v_str(&v))
        .is_some_and(|s| s == "active" || s == "reloading")
}

enum Wake {
    Unit,
    Login,
    JournalEnd,
    BusEnd,
}

pub(crate) fn watch_with(bus: Bus, tools: Tools, emit: impl Fn(Model) + Send + Sync + 'static) -> Watch {
    let emit = dedup(emit);
    rt::spawn("sharing", move |stop| {
        let installed = tools.find("ewe-remote").is_some();
        let idle = Model { available: installed, ..Model::default() };
        let e = emit.clone();
        let done = rt::block_on(&stop, async {
            let Ok(conn) = bus::connect(&bus).await else { return };
            bus::drive(&conn, async {
                // systemd sends unit signals only to subscribed clients
                let _ = conn.call_method(Some(SYSTEMD), SYSTEMD_PATH, Some(MANAGER), "Subscribe", &()).await;
                let mut path = unit_path(&conn).await;
                let mut rules =
                    vec![owner_rule(SYSTEMD), signal_rule(SYSTEMD, MANAGER, Some("UnitNew"), Some(SYSTEMD_PATH))];
                if let Some(p) = &path {
                    rules.push(signal_rule(SYSTEMD, PROPS, Some("PropertiesChanged"), Some(p.as_str())));
                }
                let Ok(mut sig) = bus::signals(&conn, &rules).await else { return };
                let mut journal_on: Option<Journal> = None;
                let mut status_due = true;
                let mut was_sharing = None;
                loop {
                    if path.is_none() {
                        path = unit_path(&conn).await;
                    }
                    let sharing = match &path {
                        Some(p) => active(&conn, p.as_str()).await,
                        None => false,
                    };
                    if sharing && journal_on.is_none() {
                        journal_on = journal(&tools);
                    }
                    if !sharing {
                        journal_on = None;
                    }
                    if was_sharing != Some(sharing) {
                        status_due = true;
                        was_sharing = Some(sharing);
                    }
                    if status_due && installed {
                        status_due = false;
                        let m = match tools.remote(&["status", "--offline"]) {
                            Ok(v) => from_status(&v, sharing),
                            Err(_) => Model { available: true, sharing, ..Model::default() },
                        };
                        e(m);
                    } else if !installed {
                        e(Model { sharing, ..idle.clone() });
                    }
                    let wake = future::or(
                        async {
                            match sig.next().await {
                                Some(_) => Wake::Unit,
                                None => Wake::BusEnd,
                            }
                        },
                        async {
                            let Some(j) = journal_on.as_mut() else { return future::pending().await };
                            loop {
                                match j.lines.next().await {
                                    Some(Ok(l)) if is_login_line(&l) => return Wake::Login,
                                    Some(Ok(_)) => continue,
                                    _ => return Wake::JournalEnd,
                                }
                            }
                        },
                    )
                    .await;
                    match wake {
                        Wake::BusEnd => return,
                        Wake::Unit => {
                            if !bus::settle(&mut sig, Duration::from_millis(100)).await {
                                return;
                            }
                        }
                        Wake::JournalEnd => journal_on = None,
                        Wake::Login => {
                            // the rest of the burst, then one look
                            if let Some(j) = journal_on.as_mut() {
                                loop {
                                    let more = future::or(async { j.lines.next().await.is_some() }, async {
                                        async_io::Timer::after(SETTLE).await;
                                        false
                                    })
                                    .await;
                                    if !more {
                                        break;
                                    }
                                }
                            }
                            status_due = true;
                        }
                    }
                }
            })
            .await
        });
        if done.is_some() {
            emit(idle);
        }
    })
}

// ---- actions ------------------------------------------------------------------

/// Starts (`true`) or stops sharing this computer (`ewe-remote share on|off`:
/// the unit, the account record, `remote.sharing` in ewe.conf).
pub fn share(on: bool) -> Result<(), Error> {
    Tools::default().remote(&["share", if on { "on" } else { "off" }]).map(|_| ())
}

fn code_of(v: &Value) -> Result<Code, Error> {
    let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
    match (s("code"), s("code_display")) {
        (Some(code), Some(display)) => Ok(Code { code, display }),
        _ => Err(Error::failed("ewe-remote", "no code in the answer")),
    }
}

/// This computer's pairing code (made when there is none).
pub fn code() -> Result<Code, Error> {
    code_of(&Tools::default().remote(&["code"])?)
}

/// A new pairing code (the old one stops working).
pub fn new_code() -> Result<Code, Error> {
    code_of(&Tools::default().remote(&["code", "--new"])?)
}

/// Ends a computer's live sessions here; it stays paired.
pub fn disconnect(id: &str) -> Result<(), Error> {
    Tools::default().remote(&["disconnect", id]).map(|_| ())
}

/// A computer that paired with this one may not log in any more (its live
/// sessions end too).
pub fn revoke(id: &str) -> Result<(), Error> {
    Tools::default().remote(&["revoke", id]).map(|_| ())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;
    use std::os::unix::fs::PermissionsExt;

    pub(crate) fn status(sessions: Value) -> Value {
        json!({"ok": true, "this": {"id": "b4d2", "name": "emoh", "sharing": true, "port": 3933, "code": "72135109",
            "sessions": sessions, "allowed": [{"id": "e33b", "name": "laptop"}]}})
    }

    #[test]
    fn the_status_becomes_the_model() {
        let v = status(json!([
            {"id": "e33b", "name": "laptop", "from": "100.90.1.2", "since": 1765000000, "pid": 7},
            {"id": "pairing", "name": "pairing", "from": "100.90.1.3"},
            {"id": "e33b", "name": "laptop", "from": "100.90.1.2", "since": 1765000100}
        ]));
        let m = from_status(&v, true);
        assert_eq!((m.available, m.sharing, m.port, m.pairing, m.allowed), (true, true, Some(3933), true, 1));
        assert_eq!(m.connected.len(), 2, "a pairing in flight is not a person");
        assert_eq!(
            m.connected[0],
            Person {
                id: "e33b".into(),
                name: "laptop".into(),
                from: Some("100.90.1.2".into()),
                since: Some(1765000000)
            }
        );
        assert_eq!(m.names(), ["laptop"]);
        // not sharing: nobody is on, whatever the file said
        let off = from_status(&v, false);
        assert!(!off.sharing && off.connected.is_empty() && off.port.is_none() && !off.pairing);
        assert!(!format!("{m:?}").contains("72135109"), "the code never enters the model");
    }

    #[test]
    fn login_lines() {
        assert!(is_login_line("Accepted publickey for me from 100.90.1.2 port 51234 ssh2: ED25519 SHA256:abc"));
        assert!(is_login_line("Received disconnect from 100.90.1.2 port 51234:11: disconnected by user"));
        assert!(!is_login_line("Server listening on 0.0.0.0 port 3933."));
    }

    /// A fake `ewe-remote` that answers from `$dir/status.json` and logs its argv.
    pub(crate) fn fake_tools(dir: &std::path::Path) {
        let script = format!(
            "#!/bin/sh\necho \"$@\" >> '{d}/calls'\ncase \"$1\" in\n status) cat '{d}/status.json' ;;\n code) echo '{{\"ok\": true, \"code\": \"11112222\", \"code_display\": \"1111 2222\"}}' ;;\n revoke) echo '{{\"ok\": false, \"error\": \"unknown\", \"message\": \"No such computer\"}}' ;;\n *) echo '{{\"ok\": true}}' ;;\nesac\n",
            d = dir.display()
        );
        let p = dir.join("ewe-remote");
        std::fs::write(&p, script).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        // journalctl -f: the lines of $dir/journal as they are written
        let j = dir.join("journalctl");
        std::fs::write(&j, format!("#!/bin/sh\nexec tail -n 0 -f '{}/journal'\n", dir.display())).unwrap();
        std::fs::set_permissions(&j, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(dir.join("journal"), "").unwrap();
        std::fs::write(dir.join("status.json"), status(json!([])).to_string()).unwrap();
    }

    struct FakeManager;

    #[zbus::interface(name = "org.freedesktop.systemd1.Manager")]
    impl FakeManager {
        fn subscribe(&self) {}
        fn get_unit(&self, _name: &str) -> zbus::zvariant::OwnedObjectPath {
            zbus::zvariant::OwnedObjectPath::try_from(UNIT_OBJ).unwrap()
        }
    }

    struct FakeUnit {
        state: String,
    }

    #[zbus::interface(name = "org.freedesktop.systemd1.Unit")]
    impl FakeUnit {
        #[zbus(property)]
        fn active_state(&self) -> String {
            self.state.clone()
        }
    }

    const UNIT_OBJ: &str = "/org/freedesktop/systemd1/unit/ewe_2dremote_2dsshd_2eservice";

    /// On a PRIVATE bus, a fake systemd --user, a fake ewe-remote and a fake
    /// journal: sharing turns on, someone logs in, sharing turns off.
    /// `EWE_SYSTEM_PRIVATE_BUS=1 dbus-run-session -- cargo test -p ewe-system --lib sharing -- --ignored`
    #[test]
    #[ignore = "needs a private bus (EWE_SYSTEM_PRIVATE_BUS=1 dbus-run-session -- …)"]
    fn sharing_follows_the_unit_and_the_journal() {
        if std::env::var_os("EWE_SYSTEM_PRIVATE_BUS").is_none() {
            eprintln!("skipped: not on a private bus");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        fake_tools(dir.path());
        let systemd = zbus::blocking::connection::Builder::session()
            .unwrap()
            .serve_at(SYSTEMD_PATH, FakeManager)
            .unwrap()
            .serve_at(UNIT_OBJ, FakeUnit { state: "inactive".into() })
            .unwrap()
            .name(SYSTEMD)
            .unwrap()
            .build()
            .unwrap();
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<Model>::new()));
        let s = seen.clone();
        let _w =
            watch_with(Bus::Session, Tools { dir: Some(dir.path().to_path_buf()) }, move |m| s.lock().unwrap().push(m));
        let wait = |ok: &dyn Fn(&Model) -> bool| {
            for _ in 0..250 {
                if seen.lock().unwrap().last().is_some_and(ok) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            panic!("never: {:#?}", seen.lock().unwrap());
        };
        wait(&|m| m.available && !m.sharing);
        let set = |state: &str| {
            let iface = systemd.object_server().interface::<_, FakeUnit>(UNIT_OBJ).unwrap();
            let mut u = iface.get_mut();
            u.state = state.into();
            zbus::block_on(u.active_state_changed(iface.signal_emitter())).unwrap();
        };
        set("active");
        wait(&|m| m.sharing && m.port == Some(3933) && m.connected.is_empty());
        // someone logs in: the journal says so, the status says who
        std::thread::sleep(Duration::from_millis(300)); // the follower is up
        std::fs::write(
            dir.path().join("status.json"),
            status(json!([{"id": "e33b", "name": "laptop", "from": "100.90.1.2"}])).to_string(),
        )
        .unwrap();
        use std::io::Write;
        let mut j = std::fs::OpenOptions::new().append(true).open(dir.path().join("journal")).unwrap();
        writeln!(j, "Accepted publickey for me from 100.90.1.2 port 51234 ssh2: ED25519 SHA256:abc").unwrap();
        wait(&|m| m.connected.len() == 1 && m.connected[0].name == "laptop");
        set("inactive");
        wait(&|m| !m.sharing && m.connected.is_empty());
        let calls = std::fs::read_to_string(dir.path().join("calls")).unwrap();
        assert!(calls.lines().all(|l| l == "status --offline"), "only status was run: {calls}");
    }

    #[test]
    fn actions_read_ewe_remotes_answers() {
        let dir = tempfile::tempdir().unwrap();
        fake_tools(dir.path());
        let t = Tools { dir: Some(dir.path().to_path_buf()) };
        assert_eq!(
            code_of(&t.remote(&["code", "--new"]).unwrap()).unwrap(),
            Code { code: "11112222".into(), display: "1111 2222".into() }
        );
        let e = t.remote(&["revoke", "zz"]).unwrap_err();
        assert_eq!(e, Error::failed("unknown", "No such computer"));
        t.remote(&["disconnect", "e33b"]).unwrap();
        let calls = std::fs::read_to_string(dir.path().join("calls")).unwrap();
        assert_eq!(calls.lines().collect::<Vec<_>>(), ["code --new", "revoke zz", "disconnect e33b"]);
        let none = Tools { dir: Some(dir.path().join("nothing")) };
        assert!(matches!(none.remote(&["status"]), Err(Error::Unavailable { .. })));
    }
}
