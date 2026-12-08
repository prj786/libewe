//! The polkit agent's thread: the bus, the helpers, the person's answers.

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Arc;

use futures_lite::StreamExt;
use zbus::Connection;
use zbus::message::Type as MessageType;
use zbus::zvariant::{OwnedValue, Value};
use zeroize::Zeroizing;

use super::{
    AGENT_IFACE, AGENT_PATH, AUTHORITY, AUTHORITY_IFACE, AUTHORITY_PATH, ERROR_CANCELLED, ERROR_FAILED, Failure,
    HELPER_PATHS, HELPER_SOCKET, HelperLine, Info, Model, Prompt, Request, Requester, after_failure, answer_fits,
    parse_line, requester_from, user_name,
};
use crate::bus::{self, Bus, DBUS};
use crate::{Emit, Watch, rt, watch::dedup};

/// A helper line longer than this is cut (and then not understood: failure).
const MAX_LINE: u64 = 16 * 1024;

/// How to reach `polkit-agent-helper-1`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Helper {
    /// polkit's own: the socket when it is there, else the setuid binary.
    System,
    /// A socket that speaks the socket protocol (`<user>\n<cookie>\n` first).
    Socket(PathBuf),
    /// A program run as `program <user>` with the cookie on stdin (tests:
    /// a fake; it never falls back to the real one).
    Exec(PathBuf),
}

/// Where and how the agent works.
#[derive(Clone)]
pub struct Config {
    /// polkitd's bus (`Bus::System`; tests: a private one).
    pub bus: Bus,
    /// The helper.
    pub helper: Helper,
    /// The login session to register for; `None`: `XDG_SESSION_ID`, then logind.
    pub session: Option<String>,
    /// polkit translates its messages into this.
    pub locale: String,
    /// `Err(why)`: don't register at all; the model says `why`.
    pub register: Result<(), String>,
    /// A process name → the app's name and icon (default: [`super::desktop_app`]).
    pub lookup: fn(&str) -> Option<(String, String)>,
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("bus", &self.bus)
            .field("helper", &self.helper)
            .field("session", &self.session)
            .field("register", &self.register)
            .finish_non_exhaustive()
    }
}

fn locale() -> String {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
        .unwrap_or_else(|| "C".into())
}

impl Config {
    /// The session's real agent: the system bus, polkit's helper, this login
    /// session. What the shell passes when it IS the desktop.
    pub fn system() -> Config {
        Config {
            bus: Bus::System,
            helper: Helper::System,
            session: std::env::var("XDG_SESSION_ID").ok().filter(|s| !s.is_empty()),
            locale: locale(),
            register: Ok(()),
            lookup: super::desktop_app,
        }
    }

    /// [`Config::system`] only with `EWE_POLKIT=1`; otherwise it does not
    /// register, and says so.
    pub fn from_env() -> Config {
        let asked = std::env::var("EWE_POLKIT").is_ok_and(|v| v == "1");
        Config {
            register: if asked {
                Ok(())
            } else {
                Err("not asked to be the authentication agent (EWE_POLKIT=1, or Config::system())".into())
            },
            ..Config::system()
        }
    }
}

/// polkit's identities (`a(sa{sv})`): our own uid when it is listed, else
/// the first `unix-user` (polkitd has already turned groups into users).
pub fn pick_identity(identities: &[(String, HashMap<String, OwnedValue>)], me: u32) -> Option<u32> {
    let uids: Vec<u32> = identities
        .iter()
        .filter(|(kind, _)| kind == "unix-user")
        .filter_map(|(_, d)| d.get("uid").and_then(|v| bus::v_i64(v)))
        .filter_map(|n| u32::try_from(n).ok())
        .collect();
    if uids.contains(&me) { Some(me) } else { uids.first().copied() }
}

/// A process's names and parent, from `/proc` (its own processes are readable).
fn proc_names(pid: u32) -> Option<(Vec<String>, u32)> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let open = stat.find('(')?;
    let close = stat.rfind(')')?;
    let comm = stat.get(open + 1..close)?.to_owned();
    let ppid = stat.get(close + 1..)?.split_whitespace().nth(1)?.parse().ok()?;
    let mut names = vec![comm];
    if let Ok(exe) = std::fs::read_link(format!("/proc/{pid}/exe"))
        && let Some(base) = exe.file_name().map(|f| f.to_string_lossy().into_owned())
        && !names.contains(&base)
    {
        names.push(base);
    }
    Some((names, ppid))
}

/// Who asked, from polkit's `polkit.subject-pid` (else `polkit.caller-pid`):
/// up to six processes up the tree, matched against desktop entries.
fn requester(details: &HashMap<String, String>, lookup: fn(&str) -> Option<(String, String)>) -> Requester {
    let pid = ["polkit.subject-pid", "polkit.caller-pid"]
        .iter()
        .find_map(|k| details.get(*k).and_then(|p| p.parse::<u32>().ok()));
    let mut chain = Vec::new();
    let mut at = pid;
    while let Some(pid) = at.filter(|p| *p > 1) {
        let Some((names, ppid)) = proc_names(pid) else { break };
        chain.push(names);
        if chain.len() >= 6 {
            break;
        }
        at = Some(ppid);
    }
    requester_from(&chain, lookup)
}

// ----------------------------------------------------------- helper I/O

/// A running helper: what we write to, and how to stop it.
enum Link {
    Socket(UnixStream),
    Child { child: Child, stdin: Option<ChildStdin> },
}

impl Link {
    /// Writes `bytes` and a newline in one go, from a buffer that is wiped.
    fn write_line(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        let mut line = Zeroizing::new(Vec::with_capacity(bytes.len() + 1));
        line.extend_from_slice(bytes);
        line.push(b'\n');
        match self {
            Link::Socket(s) => s.write_all(&line),
            Link::Child { stdin: Some(stdin), .. } => stdin.write_all(&line).and_then(|_| stdin.flush()),
            Link::Child { stdin: None, .. } => Err(std::io::ErrorKind::BrokenPipe.into()),
        }
    }

    /// Ends it: closes our side (the helper's next read sees end of file);
    /// `kill` also sends a child SIGTERM. A child is reaped off this thread.
    fn close(self, kill: bool) {
        match self {
            Link::Socket(s) => {
                let _ = s.shutdown(std::net::Shutdown::Both);
            }
            Link::Child { mut child, stdin } => {
                drop(stdin);
                if kill && matches!(child.try_wait(), Ok(None)) {
                    // SAFETY: a plain kill(2) of our own child, by pid.
                    unsafe { libc::kill(child.id() as libc::pid_t, libc::SIGTERM) };
                }
                let _ = std::thread::Builder::new().name("ewe-polkit-reap".into()).spawn(move || {
                    let _ = child.wait();
                });
            }
        }
    }
}

/// Reads the helper's lines until it ends; each goes to the agent tagged
/// with the attempt, so a stopped helper's leftovers are ignored.
fn read_lines(reader: impl Read, attempt: u64, tx: async_channel::Sender<Input>) {
    let mut reader = BufReader::new(reader);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match (&mut reader).take(MAX_LINE).read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                if buf.last() == Some(&b'\n') {
                    buf.pop();
                }
                if tx.send_blocking(Input::Helper { attempt, line: parse_line(&buf) }).is_err() {
                    return;
                }
            }
        }
    }
    let _ = tx.send_blocking(Input::HelperEnded { attempt });
}

fn spawn_reader(reader: impl Read + Send + 'static, attempt: u64, tx: &async_channel::Sender<Input>) {
    let tx = tx.clone();
    let _ = std::thread::Builder::new().name("ewe-polkit-helper".into()).spawn(move || read_lines(reader, attempt, tx));
}

/// Starts one helper for `user` and hands it the cookie.
fn start_helper(
    how: &Helper,
    user: &str,
    cookie: &str,
    attempt: u64,
    tx: &async_channel::Sender<Input>,
) -> Result<Link, String> {
    let socket = match how {
        Helper::Socket(path) => Some(path.clone()),
        Helper::System if Path::new(HELPER_SOCKET).exists() => Some(PathBuf::from(HELPER_SOCKET)),
        _ => None,
    };
    if let Some(path) = socket {
        match UnixStream::connect(&path) {
            Ok(stream) => {
                let reader = stream.try_clone().map_err(|e| e.to_string())?;
                let mut link = Link::Socket(stream);
                let mut first = Zeroizing::new(format!("{user}\n").into_bytes());
                first.extend_from_slice(cookie.as_bytes());
                link.write_line(&first).map_err(|e| format!("cannot talk to polkit's helper: {e}"))?;
                spawn_reader(reader, attempt, tx);
                return Ok(link);
            }
            // like libpolkit-agent: a socket that doesn't answer → the setuid helper
            Err(_) if *how == Helper::System => {}
            Err(e) => return Err(format!("cannot reach polkit's helper: {e}")),
        }
    }
    let program = match how {
        Helper::Exec(p) => p.clone(),
        _ => HELPER_PATHS.iter().map(PathBuf::from).find(|p| p.exists()).ok_or("polkit's helper is not installed")?,
    };
    let mut child = Command::new(&program)
        .arg(user)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("cannot start {}: {e}", program.display()))?;
    let stdout = child.stdout.take().ok_or("no helper output")?;
    let stdin = child.stdin.take();
    let mut link = Link::Child { child, stdin };
    if let Err(e) = link.write_line(cookie.as_bytes()) {
        link.close(true);
        return Err(format!("cannot talk to polkit's helper: {e}"));
    }
    spawn_reader(stdout, attempt, tx);
    Ok(link)
}

// -------------------------------------------------------------- the agent

/// Everything the agent reacts to besides the bus. No `Debug`: it carries answers.
enum Input {
    Helper { attempt: u64, line: HelperLine },
    HelperEnded { attempt: u64 },
    Respond { id: u64, answer: Zeroizing<Vec<u8>> },
    Cancel { id: u64 },
    Retry { id: u64 },
}

/// A request we hold: the call to reply to, and what the prompt shows.
struct Pending {
    call: zbus::Message,
    cookie: Zeroizing<String>,
    view: Request,
}

/// The helper of the current attempt.
struct Run {
    attempt: u64,
    link: Link,
    /// A question waits for our answer.
    asked: bool,
    /// We sent an answer in this attempt.
    answered: bool,
    /// An answer typed before the helper asked (after a wrong one).
    held: Option<Zeroizing<Vec<u8>>>,
    /// What PAM said in this attempt, to spot "locked".
    said: Vec<String>,
}

struct Agent {
    conn: Connection,
    emit: Emit<Model>,
    config: Config,
    tx: async_channel::Sender<Input>,
    session: String,
    uid: u32,
    /// The Authority's unique name, while we know it.
    owner: Option<String>,
    registered: bool,
    reason: String,
    queue: VecDeque<Pending>,
    run: Option<Run>,
    next_id: u64,
    next_attempt: u64,
}

const INTROSPECTION: &str = r#"<!DOCTYPE node PUBLIC "-//freedesktop//DTD D-BUS Object Introspection 1.0//EN" "http://www.freedesktop.org/standards/dbus/1.0/introspect.dtd">
<node>
  <interface name="org.freedesktop.PolicyKit1.AuthenticationAgent">
    <method name="BeginAuthentication">
      <arg name="action_id" direction="in" type="s"/>
      <arg name="message" direction="in" type="s"/>
      <arg name="icon_name" direction="in" type="s"/>
      <arg name="details" direction="in" type="a{ss}"/>
      <arg name="cookie" direction="in" type="s"/>
      <arg name="identities" direction="in" type="a(sa{sv})"/>
    </method>
    <method name="CancelAuthentication">
      <arg name="cookie" direction="in" type="s"/>
    </method>
  </interface>
  <interface name="org.freedesktop.DBus.Introspectable">
    <method name="Introspect"><arg name="xml" direction="out" type="s"/></method>
  </interface>
  <interface name="org.freedesktop.DBus.Peer">
    <method name="Ping"/>
  </interface>
</node>"#;

type Identity = (String, HashMap<String, OwnedValue>);
type BeginArgs = (String, String, String, HashMap<String, String>, String, Vec<Identity>);

/// The person's words for a registration error.
fn describe(error: &zbus::Error) -> String {
    match error {
        zbus::Error::MethodError(name, text, _) => {
            let text = text.clone().unwrap_or_default();
            if name.as_str() == "org.freedesktop.DBus.Error.ServiceUnknown"
                || name.as_str() == "org.freedesktop.DBus.Error.NameHasNoOwner"
            {
                "polkit is not running".into()
            } else if text.contains("already exists") {
                "another authentication agent is registered for this session".into()
            } else if text.is_empty() {
                name.to_string()
            } else {
                text
            }
        }
        other => other.to_string(),
    }
}

/// logind's id for the session our process is in.
async fn logind_session(conn: &Connection) -> Option<String> {
    let reply = conn
        .call_method(
            Some("org.freedesktop.login1"),
            "/org/freedesktop/login1",
            Some("org.freedesktop.login1.Manager"),
            "GetSessionByPID",
            &(std::process::id(),),
        )
        .await
        .ok()?;
    let path: zbus::zvariant::OwnedObjectPath = reply.body().deserialize().ok()?;
    let id =
        bus::get_prop(conn, "org.freedesktop.login1", path.as_str(), "org.freedesktop.login1.Session", "Id").await?;
    bus::v_str(&id)
}

impl Agent {
    fn publish(&self) {
        (self.emit)(Model {
            available: self.registered,
            reason: if self.registered { String::new() } else { self.reason.clone() },
            request: self.queue.front().map(|p| p.view.clone()),
            queued: self.queue.len().saturating_sub(1),
        });
    }

    async fn register(&mut self) {
        let subject = ("unix-session", HashMap::from([("session-id", Value::from(self.session.as_str()))]));
        let result = self
            .conn
            .call_method(
                Some(AUTHORITY),
                AUTHORITY_PATH,
                Some(AUTHORITY_IFACE),
                "RegisterAuthenticationAgent",
                &(subject, self.config.locale.as_str(), AGENT_PATH),
            )
            .await;
        match result {
            Ok(_) => {
                self.registered = true;
                self.reason.clear();
                self.owner = bus::name_owner(&self.conn, AUTHORITY).await;
            }
            Err(e) => {
                self.registered = false;
                self.reason = describe(&e);
            }
        }
        self.publish();
    }

    async fn on_input(&mut self, input: Input) {
        match input {
            Input::Helper { attempt, line } => self.on_helper(attempt, line).await,
            Input::HelperEnded { attempt } => {
                if self.run.as_ref().is_some_and(|r| r.attempt == attempt) {
                    self.attempt_failed();
                }
            }
            Input::Respond { id, answer } => self.respond(id, answer),
            Input::Cancel { id } => self.cancel(id).await,
            Input::Retry { id } => {
                if self.queue.front().is_some_and(|p| p.view.id == id) && self.run.is_none() {
                    self.start_attempt();
                    self.publish();
                }
            }
        }
    }

    async fn on_bus(&mut self, msg: zbus::Message) {
        match msg.message_type() {
            MessageType::MethodCall => self.on_call(msg).await,
            MessageType::Signal => {
                let (iface, member) = bus::member(&msg);
                if iface != DBUS || member != "NameOwnerChanged" {
                    return;
                }
                let Ok((name, _old, new)) = msg.body().deserialize::<(String, String, String)>() else { return };
                if name != AUTHORITY {
                    return;
                }
                if new.is_empty() {
                    self.drop_all();
                    self.owner = None;
                    self.registered = false;
                    self.reason = "polkit is not running".into();
                    self.publish();
                } else if self.owner.as_deref() != Some(new.as_str()) {
                    // a new polkitd knows no agents: register again
                    self.drop_all();
                    self.owner = Some(new);
                    self.register().await;
                }
            }
            _ => {}
        }
    }

    async fn on_call(&mut self, msg: zbus::Message) {
        let header = msg.header();
        let path = header.path().map(|p| p.to_string()).unwrap_or_default();
        let iface = header.interface().map(|i| i.to_string()).unwrap_or_default();
        let member = header.member().map(|m| m.to_string()).unwrap_or_default();
        let sender = header.sender().map(|s| s.to_string());
        if path != AGENT_PATH {
            let _ = self
                .conn
                .reply_dbus_error(&header, zbus::fdo::Error::UnknownObject(format!("no object at {path}")))
                .await;
            return;
        }
        match (iface.as_str(), member.as_str()) {
            ("org.freedesktop.DBus.Introspectable", "Introspect") => {
                let _ = self.conn.reply(&header, &INTROSPECTION).await;
            }
            ("org.freedesktop.DBus.Peer", "Ping") => {
                let _ = self.conn.reply(&header, &()).await;
            }
            (AGENT_IFACE | "", "BeginAuthentication" | "CancelAuthentication") => {
                // only polkitd may start or stop a request
                if sender.is_none() || sender != self.owner {
                    let _ = self
                        .conn
                        .reply_dbus_error(
                            &header,
                            zbus::fdo::Error::AccessDenied("only polkit may call the agent".into()),
                        )
                        .await;
                    return;
                }
                if member == "BeginAuthentication" { self.begin(msg).await } else { self.cancel_by_cookie(msg).await }
            }
            _ => {
                let _ = self
                    .conn
                    .reply_dbus_error(&header, zbus::fdo::Error::UnknownMethod(format!("no method {iface}.{member}")))
                    .await;
            }
        }
    }

    async fn reply_error(&self, call: &zbus::Message, name: &str, text: &str) {
        let _ = self.conn.reply_error(&call.header(), name, &(text,)).await;
    }

    async fn begin(&mut self, call: zbus::Message) {
        let args: BeginArgs = match call.body().deserialize() {
            Ok(a) => a,
            Err(e) => return self.reply_error(&call, ERROR_FAILED, &format!("bad arguments: {e}")).await,
        };
        let (action_id, message, icon_name, details, cookie, identities) = args;
        let cookie = Zeroizing::new(cookie);
        let Some(uid) = pick_identity(&identities, self.uid) else {
            return self.reply_error(&call, ERROR_FAILED, "no unix user to authenticate as").await;
        };
        let Some(user) = user_name(uid) else {
            return self.reply_error(&call, ERROR_FAILED, &format!("no user with uid {uid}")).await;
        };
        self.next_id += 1;
        let view = Request {
            id: self.next_id,
            action_id,
            message,
            icon_name,
            requester: requester(&details, self.config.lookup),
            command_line: details.get("command_line").filter(|c| !c.is_empty()).cloned(),
            user,
            prompt: None,
            checking: false,
            info: None,
            failure: None,
            failures: 0,
        };
        self.queue.push_back(Pending { call, cookie, view });
        if self.queue.len() == 1 {
            self.start_attempt();
        }
        self.publish();
    }

    /// Starts a helper for the first request.
    fn start_attempt(&mut self) {
        let Some(front) = self.queue.front_mut() else { return };
        self.next_attempt += 1;
        let attempt = self.next_attempt;
        match start_helper(&self.config.helper, &front.view.user, &front.cookie, attempt, &self.tx) {
            Ok(link) => {
                self.run = Some(Run { attempt, link, asked: false, answered: false, held: None, said: Vec::new() })
            }
            Err(why) => {
                front.view.prompt = None;
                front.view.checking = false;
                front.view.failures += 1;
                front.view.failure = Some(Failure::Error(why));
            }
        }
    }

    async fn on_helper(&mut self, attempt: u64, line: HelperLine) {
        if self.run.as_ref().is_none_or(|r| r.attempt != attempt) {
            return; // a stopped helper's leftovers
        }
        let (Some(run), Some(front)) = (self.run.as_mut(), self.queue.front_mut()) else { return };
        match line {
            HelperLine::Prompt { text, echo } => {
                run.asked = true;
                front.view.prompt = Some(Prompt { text, echo });
                match run.held.take() {
                    // typed while the new attempt was starting: send it now
                    Some(answer) => {
                        run.asked = false;
                        run.answered = true;
                        if run.link.write_line(&answer).is_err() {
                            return self.attempt_failed();
                        }
                    }
                    None => front.view.checking = false,
                }
            }
            HelperLine::Info(text) | HelperLine::Error(text) if text.trim().is_empty() => return,
            HelperLine::Info(text) => {
                run.said.push(text.clone());
                front.view.info = Some(Info { text, error: false });
            }
            HelperLine::Error(text) => {
                run.said.push(text.clone());
                front.view.info = Some(Info { text, error: true });
            }
            HelperLine::Success => return self.finish_ok().await,
            HelperLine::Failure | HelperLine::Unknown(_) => return self.attempt_failed(),
        }
        self.publish();
    }

    fn attempt_failed(&mut self) {
        let Some(run) = self.run.take() else { return };
        run.link.close(true);
        let (failure, again) = after_failure(run.answered, &run.said);
        let Some(front) = self.queue.front_mut() else { return };
        front.view.failures += 1;
        front.view.failure = Some(failure);
        front.view.checking = false;
        if again {
            // the question stays on screen: the new helper asks the same
            self.start_attempt();
        } else if let Some(front) = self.queue.front_mut() {
            front.view.prompt = None;
        }
        self.publish();
    }

    fn respond(&mut self, id: u64, answer: Zeroizing<Vec<u8>>) {
        let (Some(front), Some(run)) = (self.queue.front_mut(), self.run.as_mut()) else { return };
        if front.view.id != id || front.view.checking {
            return; // stale, or already sent: dropped (and wiped)
        }
        if !answer_fits(&answer) {
            front.view.failures += 1;
            front.view.failure = Some(Failure::Error("That answer is too long.".into()));
            return self.publish();
        }
        front.view.checking = true;
        if run.asked {
            run.asked = false;
            run.answered = true;
            if run.link.write_line(&answer).is_err() {
                return self.attempt_failed();
            }
        } else {
            run.held = Some(answer);
        }
        self.publish();
    }

    async fn finish_ok(&mut self) {
        if let Some(run) = self.run.take() {
            run.link.close(false);
        }
        if let Some(done) = self.queue.pop_front() {
            let _ = self.conn.reply(&done.call.header(), &()).await;
        }
        self.start_attempt();
        self.publish();
    }

    /// Ends request `index` with Cancelled (the person said no, or polkit did).
    async fn end_cancelled(&mut self, index: usize, why: &str) {
        if index == 0
            && let Some(run) = self.run.take()
        {
            run.link.close(true);
        }
        if let Some(done) = self.queue.remove(index) {
            self.reply_error(&done.call, ERROR_CANCELLED, why).await;
        }
        if index == 0 {
            self.start_attempt();
        }
        self.publish();
    }

    async fn cancel(&mut self, id: u64) {
        if let Some(index) = self.queue.iter().position(|p| p.view.id == id) {
            self.end_cancelled(index, "Authentication was cancelled by the user").await;
        }
    }

    async fn cancel_by_cookie(&mut self, call: zbus::Message) {
        let Ok(cookie) = call.body().deserialize::<String>() else {
            return self.reply_error(&call, ERROR_FAILED, "bad arguments").await;
        };
        let cookie = Zeroizing::new(cookie);
        match self.queue.iter().position(|p| *p.cookie == *cookie) {
            Some(index) => {
                let _ = self.conn.reply(&call.header(), &()).await;
                self.end_cancelled(index, "Authentication was cancelled").await;
            }
            None => self.reply_error(&call, ERROR_FAILED, "No pending authentication request for that cookie").await,
        }
    }

    /// polkit or the bus went away: nobody waits for answers any more.
    fn drop_all(&mut self) {
        if let Some(run) = self.run.take() {
            run.link.close(true);
        }
        self.queue.clear();
    }
}

/// The running agent. Cheap to clone; dropping the last clone unregisters
/// (the connection closes, polkitd forgets the agent). Answers are
/// fire-and-forget: what happens comes back as the model.
#[derive(Clone)]
pub struct Server {
    tx: async_channel::Sender<Input>,
    /// A Mutex only so the handle is Sync (a Watch's stop hook is Send, not Sync).
    _watch: Arc<std::sync::Mutex<Watch>>,
}

impl std::fmt::Debug for Server {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("polkit::Server").finish_non_exhaustive()
    }
}

/// The agent with [`Config::from_env`]: it registers only with `EWE_POLKIT=1`.
pub fn serve(emit: impl Fn(Model) + Send + Sync + 'static) -> Server {
    serve_with(emit, Config::from_env())
}

/// The agent with an explicit config. **Tests pass a private bus and a fake
/// helper**, never `Bus::System` with `Helper::System`.
pub fn serve_with(emit: impl Fn(Model) + Send + Sync + 'static, config: Config) -> Server {
    let (tx, rx) = async_channel::unbounded::<Input>();
    let emit = dedup(emit);
    let agent_tx = tx.clone();
    let watch = rt::spawn("polkit", move |stop| {
        let e = emit.clone();
        let ended = rt::block_on(&stop, run(config, e, agent_tx, rx));
        if ended.is_some() {
            emit(Model { reason: "the bus connection ended".into(), ..Model::default() });
        }
    });
    Server { tx, _watch: Arc::new(std::sync::Mutex::new(watch)) }
}

async fn run(config: Config, emit: Emit<Model>, tx: async_channel::Sender<Input>, rx: async_channel::Receiver<Input>) {
    let fail = |reason: String| emit(Model { reason, ..Model::default() });
    if let Err(why) = &config.register {
        fail(why.clone());
        // stay until dropped: the model stands
        return std::future::pending().await;
    }
    let conn = match bus::connect(&config.bus).await {
        Ok(c) => c,
        Err(e) => return fail(format!("no bus: {e}")),
    };
    let c = conn.clone();
    let fail2 = emit.clone();
    let fail = move |reason: String| fail2(Model { reason, ..Model::default() });
    bus::drive(&c, async move {
        let rules = ["type='method_call'".to_owned(), bus::owner_rule(AUTHORITY)];
        let mut s = match bus::signals(&conn, &rules).await {
            Ok(s) => s,
            Err(e) => return fail(format!("no bus: {e}")),
        };
        let session = match config.session.clone() {
            Some(s) => Some(s),
            None => logind_session(&conn).await,
        };
        let Some(session) = session else { return fail("cannot find this login session".into()) };
        // SAFETY: getuid never fails.
        let uid = unsafe { libc::getuid() };
        let mut agent = Agent {
            conn,
            emit: emit.clone(),
            config,
            tx,
            session,
            uid,
            owner: None,
            registered: false,
            reason: String::new(),
            queue: VecDeque::new(),
            run: None,
            next_id: 0,
            next_attempt: 0,
        };
        agent.register().await;
        enum In {
            Bus(Option<zbus::Message>),
            Input(Option<Input>),
        }
        loop {
            let next =
                futures_lite::future::or(async { In::Bus(s.next().await) }, async { In::Input(rx.recv().await.ok()) })
                    .await;
            match next {
                In::Bus(Some(m)) => agent.on_bus(m).await,
                In::Input(Some(i)) => agent.on_input(i).await,
                In::Bus(None) | In::Input(None) => {
                    agent.drop_all();
                    return;
                }
            }
        }
    })
    .await
}

impl Server {
    /// The person's answer to request `id`'s question (wiped after use).
    pub fn respond(&self, id: u64, answer: Zeroizing<Vec<u8>>) {
        let _ = self.tx.try_send(Input::Respond { id, answer });
    }

    /// The person said no: polkit hears "cancelled", the next request starts.
    pub fn cancel(&self, id: u64) {
        let _ = self.tx.try_send(Input::Cancel { id });
    }

    /// Try again by hand after a failure that doesn't retry by itself
    /// (locked, or the check couldn't start).
    pub fn retry(&self, id: u64) {
        let _ = self.tx.try_send(Input::Retry { id });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(uid: u32) -> Identity {
        ("unix-user".into(), HashMap::from([("uid".to_string(), OwnedValue::from(uid))]))
    }

    #[test]
    fn the_handle_can_live_in_a_ui_state() {
        fn send_sync<T: Send + Sync>() {}
        send_sync::<Server>();
    }

    #[test]
    fn identity_is_us_if_listed_else_the_first_user() {
        let group: Identity = ("unix-group".into(), HashMap::new());
        assert_eq!(pick_identity(&[user(0), user(1000)], 1000), Some(1000));
        assert_eq!(pick_identity(&[group.clone(), user(0), user(1001)], 1000), Some(0));
        assert_eq!(pick_identity(&[group], 1000), None);
    }

    #[test]
    fn registration_errors_read_well() {
        let e = |name: &str, text: &str| {
            zbus::Error::MethodError(
                zbus::names::OwnedErrorName::try_from(name).unwrap(),
                Some(text.into()),
                zbus::message::Message::method_call("/", "x").unwrap().build(&()).unwrap(),
            )
        };
        assert_eq!(describe(&e("org.freedesktop.DBus.Error.ServiceUnknown", "")), "polkit is not running");
        assert_eq!(
            describe(&e(
                "org.freedesktop.PolicyKit1.Error.Failed",
                "An authentication agent already exists for the given subject"
            )),
            "another authentication agent is registered for this session"
        );
    }

    #[test]
    fn our_own_process_is_readable() {
        let (names, ppid) = proc_names(std::process::id()).unwrap();
        assert!(!names.is_empty() && ppid > 0);
    }

    #[test]
    fn from_env_never_registers_unasked() {
        if std::env::var("EWE_POLKIT").is_ok_and(|v| v == "1") {
            return;
        }
        assert!(Config::from_env().register.is_err());
        assert_eq!(Config::system().helper, Helper::System);
    }
}
