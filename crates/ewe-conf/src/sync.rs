//! Sync of the one file with the account (RFC-002, RFC-005, 0.33, 0.56).
//!
//! Two providers, one contract: every backend has `find` / `push` / `pull`
//! and the same remote shape — `{id, modifiedTime, appProperties{machine,
//! machine_id, schema}}`:
//!
//! - `nextcloud`: WebDAV `<server>/remote.php/dav/files/<user>/<folder>/ewe.conf`
//!   and `ewe.conf.meta.json`; id = the ETag, the guard is the server's own
//!   `If-Match` (412 ⇒ another machine saved first).
//! - `google`: Drive appData; id = the file id, guard = `modifiedTime`.
//!
//! Every push and pull RECORDS what it saw (`$XDG_STATE_HOME/ewe/sync.json`):
//! a push is refused (`remote-newer`) when the remote is not the recorded
//! copy, a machine that never synced may push only into an empty account
//! (`remote-exists`). `sync` pulls, merges key by key against the copy both
//! last agreed on (`sync-base.conf`), saves, applies and pushes back.
//! No clocks and no hostnames take part in the guard.

use std::ffi::OsStr;
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::apply;
use crate::doc::{self, Env};
use crate::held;
use crate::json;
use crate::merge::{self, Prefer};
use crate::obj;
use crate::py;
use crate::sys;
use crate::toml_out;
use crate::value::{Fail, Map, R, Value, py_eq};

const PROVIDERS: &[&str] = &["google", "nextcloud"];

fn sha(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

/// `d.get(k)` as Python reads it: a missing key is `None`.
fn pget<'a>(m: &'a Map, k: &str) -> &'a Value {
    static NULL: Value = Value::Null;
    m.get(k).unwrap_or(&NULL)
}

fn pget_or(m: &Map, k: &str, default: Value) -> Value {
    m.get(k).cloned().unwrap_or(default)
}

/// `(m.get(k) or {}).get(sub, "")` for the remote's appProperties.
fn app_prop(remote: &Map, k: &str) -> Value {
    match remote.get("appProperties") {
        Some(Value::Table(p)) => pget_or(p, k, "".into()),
        Some(v) if v.truthy() => Value::Null,
        _ => "".into(),
    }
}

// ── who this machine is ─────────────────────────────────────────────────────

/// A stable id for THIS machine: the first 16 hex digits of a salted sha256
/// of `/etc/machine-id` (never the raw id). `""` when there is none.
pub fn machine_id(env: &Env) -> String {
    let first = env.machine_id_file.clone().unwrap_or_else(|| "/etc/machine-id".into());
    for p in [first, "/var/lib/dbus/machine-id".into()] {
        let Ok(raw) = std::fs::read(&p) else { continue };
        let Some(text) = py::read_text(&raw) else { continue };
        let raw = py::strip(&text);
        if !raw.is_empty() {
            return sha(format!("ewe-conf:{raw}").as_bytes())[..16].to_string();
        }
    }
    String::new()
}

/// The host name stamped beside the file (for `"backup saved by <name>"`).
pub fn machine() -> String {
    let h = sys::hostname();
    if h.is_empty() { "unknown".into() } else { h }
}

fn is_this_machine(env: &Env, remote: Option<&Map>) -> Value {
    let rid = remote.map(|r| app_prop(r, "machine_id")).filter(Value::truthy);
    let mine = machine_id(env);
    match rid {
        Some(r) if !mine.is_empty() => Value::Bool(py_eq(&r, &Value::str(mine))),
        _ => Value::Null,
    }
}

// ── the record ──────────────────────────────────────────────────────────────

fn sync_state(env: &Env) -> Map {
    match std::fs::read(env.sync_state()).ok().and_then(|b| json::loads_bytes(&b)) {
        Some(Value::Table(t)) => t,
        _ => Map::new(),
    }
}

fn sync_write(env: &Env, st: &Map) -> R<()> {
    std::fs::create_dir_all(&env.state_dir).map_err(|e| Fail(e.to_string()))?;
    let text = json::dumps_indent(&Value::Table(st.clone())) + "\n";
    sys::write_atomic(&env.state_dir, ".sync.json.", &env.sync_state(), text.as_bytes())
        .map_err(|e| Fail(e.to_string()))
}

/// What this machine last saw on the remote (the whole conflict guard),
/// replacing the record.
fn sync_record(env: &Env, id: Value, modified: Value, machine: Value, provider: &str, extra: Map) -> R<Map> {
    let mut st = obj![
        ("provider", provider),
        ("id", id),
        ("remote_modified", modified),
        ("remote_machine", machine),
        ("machine_id", machine_id(env)),
        ("local_synced_at", sys::utc_stamp()),
    ];
    st.extend(extra);
    sync_write(env, &st)?;
    Ok(st)
}

/// Note the bytes a push is ABOUT to send (an upload whose reply was lost is
/// then recognised as this machine's own).
fn sync_pending(env: &Env, digest: &str) -> R<()> {
    let mut st = sync_state(env);
    let old: Vec<Value> = match st.get("pending").filter(|v| v.truthy()) {
        Some(Value::List(l)) => l.clone(),
        Some(Value::Str(s)) => s.chars().map(|c| Value::Str(c.to_string())).collect(),
        Some(Value::Table(t)) => t.keys().map(|k| Value::str(k.clone())).collect(),
        Some(other) => return Err(Fail(format!("TypeError: '{}' object is not iterable", other.type_name()))),
        None => Vec::new(),
    };
    let me = Value::str(digest);
    let kept: Vec<Value> = old.into_iter().filter(|h| !py_eq(h, &me)).collect();
    let mut pending: Vec<Value> = kept[kept.len().saturating_sub(4)..].to_vec();
    pending.push(me);
    st.insert("pending".into(), Value::List(pending));
    sync_write(env, &st)
}

fn known_hashes(rec: &Map) -> Vec<Value> {
    match rec.get("pending").filter(|v| v.truthy()) {
        Some(Value::List(l)) => l.clone(),
        Some(Value::Str(s)) => s.chars().map(|c| Value::Str(c.to_string())).collect(),
        Some(Value::Table(t)) => t.keys().map(|k| Value::str(k.clone())).collect(),
        _ => Vec::new(),
    }
}

fn base_write(env: &Env, raw: &[u8]) -> R<()> {
    write_bytes(&env.sync_base(), raw)
}

fn write_bytes(path: &std::path::Path, data: &[u8]) -> R<()> {
    let dir = match path.parent() {
        Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
        _ => std::env::current_dir().map_err(|e| Fail(e.to_string()))?,
    };
    std::fs::create_dir_all(&dir).map_err(|e| Fail(e.to_string()))?;
    sys::write_atomic(&dir, ".ewe.conf.pull.", path, data).map_err(|e| Fail(e.to_string()))
}

/// The copy this machine and the account last agreed on — only when it is
/// the one the record names.
fn base_doc(env: &Env, rec: &Map) -> Option<Map> {
    let raw = std::fs::read(env.sync_base()).ok()?;
    let want = rec.get("sha256").filter(|v| v.truthy())?;
    if !py_eq(want, &Value::str(sha(&raw))) {
        return None;
    }
    doc::parse_bytes(&raw).ok()
}

// ── [sync] ──────────────────────────────────────────────────────────────────

/// `[sync]` as the tools see it.
#[derive(Debug, Clone)]
pub struct Cfg {
    /// `nextcloud`, `google`, or `""` for anything else.
    pub provider: String,
    /// The Nextcloud server.
    pub server: String,
    /// The login.
    pub user: String,
    /// The account folder.
    pub folder: String,
    /// Auto-sync is on.
    pub enabled: bool,
}

fn cloud_meta(env: &Env) -> Option<Value> {
    json::loads_bytes(&std::fs::read(env.cloud_meta()).ok()?)
}

fn cloud_signed_in(env: &Env) -> bool {
    let Some(Value::Table(m)) = cloud_meta(env) else { return false };
    pget(&m, "server").truthy() && (pget(&m, "login_name").truthy() || pget(&m, "user").truthy())
}

fn or_str(v: &Value) -> String {
    if v.truthy() { v.py_str() } else { String::new() }
}

/// `[sync]`, with an absent provider read as the ewe account once this
/// machine is signed in to one (else google, the pre-RFC-005 default).
pub fn sync_cfg(env: &Env, doc: Option<&Map>) -> R<Cfg> {
    let loaded;
    let d = match doc {
        Some(d) => d,
        None => {
            loaded = doc::load(env)?;
            &loaded
        }
    };
    let empty = Map::new();
    let s = match d.get("sync") {
        Some(Value::Table(t)) => t,
        Some(v) if v.truthy() => return Err(Fail("AttributeError: [sync] is not a table".into())),
        _ => &empty,
    };
    let prov = match pget(s, "provider") {
        v if v.truthy() => v.py_str(),
        _ => if cloud_signed_in(env) { "nextcloud" } else { "google" }.into(),
    }
    .to_lowercase();
    let mut server = or_str(pget(s, "server"));
    let mut user = or_str(pget(s, "user"));
    if prov == "nextcloud"
        && (server.is_empty() || user.is_empty())
        && let Some(Value::Table(m)) = cloud_meta(env)
    {
        if server.is_empty() {
            server = or_str(pget(&m, "server"));
        }
        if user.is_empty() {
            let l = pget(&m, "login_name");
            user = if l.truthy() { l.py_str() } else { or_str(pget(&m, "user")) };
        }
    }
    let folder = match pget(s, "folder") {
        v if v.truthy() => v.py_str(),
        _ => "ewe".into(),
    };
    let folder = folder.trim_matches('/');
    Ok(Cfg {
        provider: if PROVIDERS.contains(&prov.as_str()) { prov } else { String::new() },
        server,
        user,
        folder: if folder.is_empty() { "ewe".into() } else { folder.into() },
        enabled: pget(s, "enabled").truthy(),
    })
}

/// After a successful push, record who we are in the file itself.
fn adopt_sync_identity(env: &Env, cfg: &Cfg) -> R<()> {
    if cfg.provider != "nextcloud" {
        return Ok(());
    }
    let Some(meta) = cloud_meta(env) else { return Ok(()) };
    let meta = meta.as_table().ok_or_else(|| Fail("AttributeError: cloud.json is not an object".into()))?;
    let server = or_str(pget(meta, "server"));
    let l = pget(meta, "login_name");
    let user = if l.truthy() { l.py_str() } else { or_str(pget(meta, "user")) };
    if server.is_empty() || user.is_empty() {
        return Ok(());
    }
    let _lock = doc::lock(env)?;
    let mut d = doc::load(env)?;
    let mut sec = match d.get("sync") {
        Some(Value::Table(t)) => t.clone(),
        _ => Map::new(),
    };
    if py_eq(pget(&sec, "provider"), &"nextcloud".into())
        && py_eq(pget(&sec, "server"), &Value::str(server.clone()))
        && py_eq(pget(&sec, "user"), &Value::str(user.clone()))
    {
        return Ok(());
    }
    sec.insert("provider".into(), "nextcloud".into());
    sec.insert("server".into(), server.into());
    sec.insert("user".into(), user.into());
    if !sec.contains_key("folder") {
        sec.insert("folder".into(), cfg.folder.clone().into());
    }
    d.insert("sync".into(), Value::Table(sec));
    doc::save(env, &mut d)
}

fn canonical(v: Option<&Value>) -> String {
    fn sorted(v: &Value) -> Value {
        match v {
            Value::Table(t) => {
                let mut keys: Vec<&String> = t.keys().collect();
                keys.sort();
                Value::Table(keys.into_iter().map(|k| (k.clone(), sorted(&t[k]))).collect())
            }
            Value::List(l) => Value::List(l.iter().map(sorted).collect()),
            other => other.clone(),
        }
    }
    v.map_or_else(|| "null".into(), |v| json::dumps(&sorted(v)))
}

/// Hand-edited `~/.ssh/config` hosts and new NM profiles ride along on every
/// push and sync (union, local wins per name). Failures are nobody's problem.
fn adopt_network(env: &Env) {
    let run = || -> R<()> {
        let _lock = doc::lock(env)?;
        let mut d = doc::load(env)?;
        let before = canonical(d.get("network"));
        apply::import_ssh(env, &mut d)?;
        apply::import_vpn(&mut d)?;
        if canonical(d.get("network")) != before {
            doc::save(env, &mut d)?;
        }
        Ok(())
    };
    let _ = run();
}

// ── HTTP ────────────────────────────────────────────────────────────────────

struct Resp {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Resp {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

fn agent() -> &'static ureq::Agent {
    static AGENT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    AGENT.get_or_init(|| {
        // the system's CA store (Python's urllib used OpenSSL's), webpki's when it is empty
        let native = rustls_native_certs::load_native_certs();
        let certs: Vec<ureq::tls::Certificate<'static>> =
            native.certs.iter().map(|c| ureq::tls::Certificate::from_der(c.as_ref()).to_owned()).collect();
        let roots =
            if certs.is_empty() { ureq::tls::RootCerts::WebPki } else { ureq::tls::RootCerts::new_with_certs(&certs) };
        // ring, not aws-lc (ureq's default): a plain cc build instead of a
        // cmake one. rustls 0.23.48 deprecates it for lacking post-quantum key
        // exchange — classical X25519 here, where Python's OpenSSL may offer
        // ML-KEM. Moving to aws-lc is this line and ureq's `rustls` feature.
        #[allow(deprecated)]
        let provider = rustls::crypto::ring::default_provider();
        let tls = ureq::tls::TlsConfig::builder()
            .root_certs(roots)
            .unversioned_rustls_crypto_provider(std::sync::Arc::new(provider))
            .build();
        ureq::Agent::config_builder()
            .http_status_as_error(false)
            // never one: the app password (or the token) rides on every
            // request, and a redirect could name another server
            .max_redirects(0)
            .max_redirects_will_error(false)
            .allow_non_standard_methods(true)
            .timeout_global(Some(Duration::from_secs(60)))
            .user_agent("ewe-conf")
            .tls_config(tls)
            .build()
            .into()
    })
}

fn strerror(n: i32) -> String {
    // SAFETY: strerror returns a NUL-terminated static string.
    unsafe { std::ffi::CStr::from_ptr(libc::strerror(n)).to_string_lossy().into_owned() }
}

/// Why a request got no answer, the way Python said it.
fn transport_reason(e: &ureq::Error) -> String {
    fn io_reason(e: &std::io::Error) -> String {
        match e.raw_os_error() {
            Some(n) => format!("[Errno {n}] {}", strerror(n)),
            None if matches!(e.kind(), std::io::ErrorKind::UnexpectedEof | std::io::ErrorKind::ConnectionReset) => {
                "Remote end closed connection without response".into()
            }
            None if e.kind() == std::io::ErrorKind::TimedOut => "timed out".into(),
            None => e.to_string(),
        }
    }
    match e {
        ureq::Error::Io(io) => io_reason(io),
        ureq::Error::Timeout(_) => "timed out".into(),
        ureq::Error::HostNotFound => "[Errno -2] Name or service not known".into(),
        ureq::Error::ConnectionFailed => format!("[Errno {}] {}", libc::ECONNREFUSED, strerror(libc::ECONNREFUSED)),
        ureq::Error::Protocol(_) => "Remote end closed connection without response".into(),
        other => other.to_string(),
    }
}

/// One request; `Err(reason)` when there was no answer at all.
fn request(method: &str, url: &str, headers: &[(&str, String)], body: Option<&[u8]>) -> Result<Resp, String> {
    let mut b = ureq::http::Request::builder().method(method).uri(url);
    for (k, v) in headers {
        b = b.header(*k, v.as_str());
    }
    let req = b.body(body.map(<[u8]>::to_vec).unwrap_or_default()).map_err(|e| e.to_string())?;
    let resp = agent().run(req).map_err(|e| transport_reason(&e))?;
    let status = resp.status().as_u16();
    let headers = resp
        .headers()
        .iter()
        .map(|(k, v)| (k.as_str().to_string(), String::from_utf8_lossy(v.as_bytes()).into_owned()))
        .collect();
    let body =
        resp.into_body().with_config().limit(64 * 1024 * 1024).read_to_vec().map_err(|e| transport_reason(&e))?;
    Ok(Resp { status, headers, body })
}

// ── Google Drive (appDataFolder) ────────────────────────────────────────────

enum DriveBody {
    Json(Value),
    Raw(Vec<u8>),
}

fn drive(method: &str, url: &str, token: &str, body: Option<(&[u8], &str)>) -> R<Result<DriveBody, String>> {
    let mut h = vec![("Authorization", format!("Bearer {token}"))];
    if let Some((b, ctype)) = body
        && !b.is_empty()
    {
        h.push(("Content-Type", ctype.to_string()));
    }
    match request(method, url, &h, body.map(|b| b.0)) {
        Err(reason) => Ok(Err(format!("network: {reason}"))),
        Ok(r) if !(200..300).contains(&r.status) => {
            let text: String = String::from_utf8_lossy(&r.body).chars().take(160).collect();
            Ok(Err(format!("http-{}: {text}", r.status)))
        }
        Ok(r) => {
            let trimmed = r.body.trim_ascii();
            if !r.body.is_empty() && trimmed.starts_with(b"{") {
                let v = json::loads_bytes(&r.body)
                    .ok_or_else(|| Fail("JSONDecodeError: the Drive answer is not JSON".into()))?;
                Ok(Ok(DriveBody::Json(v)))
            } else {
                Ok(Ok(DriveBody::Raw(r.body)))
            }
        }
    }
}

fn drive_files(env: &Env) -> String {
    format!("{}/drive/v3/files", env.drive_base)
}

fn drive_upload(env: &Env) -> String {
    format!("{}/upload/drive/v3/files", env.drive_base)
}

fn remote_find_google(env: &Env, token: &str) -> R<Result<Option<Map>, String>> {
    let q = py::url_quote("name='ewe.conf'", "/");
    let url =
        format!("{}?spaces=appDataFolder&q={q}&fields=files(id,name,modifiedTime,appProperties)", drive_files(env));
    match drive("GET", &url, token, None)? {
        Err(e) => Ok(Err(e)),
        Ok(DriveBody::Json(Value::Table(j))) => match j.get("files") {
            None => Ok(Ok(None)),
            Some(Value::List(files)) => match files.first() {
                None => Ok(Ok(None)),
                Some(Value::Table(f)) => Ok(Ok(Some(f.clone()))),
                Some(_) => Err(Fail("AttributeError: a Drive file is not an object".into())),
            },
            Some(v) if !v.truthy() => Ok(Ok(None)),
            Some(_) => Err(Fail("TypeError: Drive files is not a list".into())),
        },
        Ok(_) => Err(Fail("AttributeError: the Drive answer is not an object".into())),
    }
}

fn multipart(meta: &Value, content: &[u8]) -> (Vec<u8>, String) {
    let boundary = "eweconfboundary";
    let mut body = format!(
        "--{boundary}\r\nContent-Type: application/json\r\n\r\n{}\r\n--{boundary}\r\nContent-Type: application/toml\r\n\r\n",
        json::dumps(meta)
    )
    .into_bytes();
    body.extend_from_slice(content);
    body.extend_from_slice(format!("\r\n--{boundary}--").as_bytes());
    (body, format!("multipart/related; boundary={boundary}"))
}

struct Pushed {
    id: Value,
    modified: Value,
    machine: String,
    warning: Option<&'static str>,
}

fn push_google(env: &Env, content: &[u8], remote: Option<&Map>, token: &str) -> R<Result<Pushed, String>> {
    let mut props = obj![("machine", machine()), ("schema", "1")];
    let mid = machine_id(env);
    if !mid.is_empty() {
        props.insert("machine_id".into(), mid.into());
    }
    let fields = "fields=id,modifiedTime,appProperties";
    let answer = match remote {
        Some(r) => {
            let (body, ctype) = multipart(&Value::Table(obj![("appProperties", Value::Table(props.clone()))]), content);
            let url = format!("{}/{}?uploadType=multipart&{fields}", drive_upload(env), pget(r, "id").py_str());
            drive("PATCH", &url, token, Some((&body, &ctype)))?
        }
        None => {
            let meta = obj![
                ("name", "ewe.conf"),
                ("parents", Value::List(vec!["appDataFolder".into()])),
                ("appProperties", Value::Table(props.clone())),
            ];
            let (body, ctype) = multipart(&Value::Table(meta), content);
            drive(
                "POST",
                &format!("{}?uploadType=multipart&{fields}", drive_upload(env)),
                token,
                Some((&body, &ctype)),
            )?
        }
    };
    let j = match answer {
        Err(e) => return Ok(Err(e)),
        Ok(DriveBody::Json(Value::Table(j))) if pget(&j, "id").truthy() => j,
        Ok(_) => return Ok(Err("upload: no file id in the response".into())),
    };
    let stamped = match j.get("appProperties") {
        Some(Value::Table(p)) => pget(p, "machine").clone(),
        _ => Value::Null,
    };
    if !py_eq(&stamped, &props["machine"]) {
        return Ok(Err("stamp-missing".into()));
    }
    let mut modified = j.get("modifiedTime").filter(|v| v.truthy()).cloned().unwrap_or_else(|| "".into());
    if !modified.truthy()
        && let Ok(Some(again)) = remote_find_google(env, token)?
    {
        modified = pget_or(&again, "modifiedTime", "".into());
    }
    Ok(Ok(Pushed { id: j["id"].clone(), modified, machine: machine(), warning: None }))
}

fn pull_google(env: &Env, remote: &Map, token: &str) -> R<Result<Vec<u8>, String>> {
    let url = format!("{}/{}?alt=media", drive_files(env), pget(remote, "id").py_str());
    Ok(match drive("GET", &url, token, None)? {
        Err(e) => Err(e),
        Ok(DriveBody::Json(v)) => Ok(json::dumps(&v).into_bytes()),
        Ok(DriveBody::Raw(b)) => Ok(b),
    })
}

fn auth_token(env: &Env) -> Option<String> {
    if let Some(t) = &env.test_token {
        return Some(t.clone());
    }
    let tool = sibling(env, "ewe-auth");
    let out = sys::run(&[tool.as_os_str(), OsStr::new("token")], Duration::from_secs(60), &[]).ok()?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let tok = py::strip(&text).lines().last().unwrap_or("").to_string();
    (out.code == Some(0) && tok.chars().count() > 20 && !tok.starts_with('{')).then_some(tok)
}

/// A sibling tool (`ewe-auth`, `ewe-cloud`) beside this one's real path, or
/// the bare name (found on `PATH` when run).
fn sibling(env: &Env, name: &str) -> std::path::PathBuf {
    env.tool_real_dir().map(|d| d.join(name)).filter(|p| p.exists()).unwrap_or_else(|| name.into())
}

// ── Nextcloud (WebDAV) ──────────────────────────────────────────────────────

struct Nc {
    base: String,
    user: String,
    token: String,
}

/// A WebDAV answer, or the transport's reason (Python's `(None, {}, msg)`).
enum NcResp {
    Got(Resp),
    Down(String),
}

impl Nc {
    fn req(&self, method: &str, url: &str, body: Option<&[u8]>, headers: &[(&str, String)]) -> NcResp {
        use base64::Engine;
        let mut h: Vec<(&str, String)> = headers.to_vec();
        let auth = base64::engine::general_purpose::STANDARD.encode(format!("{}:{}", self.user, self.token));
        h.push(("Authorization", format!("Basic {auth}")));
        match request(method, url, &h, body) {
            Ok(r) => NcResp::Got(r),
            Err(reason) => NcResp::Down(format!("network: {reason}")),
        }
    }

    fn at(&self, method: &str, name: &str, body: Option<&[u8]>, headers: &[(&str, String)]) -> NcResp {
        self.req(method, &format!("{}{}", self.base, py::url_quote(name, "/")), body, headers)
    }
}

fn nc_session(env: &Env, cfg: &Cfg) -> R<Result<Nc, String>> {
    let mut server = String::new();
    let mut user = String::new();
    let mut token = env.test_token.clone().unwrap_or_default();
    if let Some(Value::Table(m)) = cloud_meta(env)
        && pget(&m, "server").truthy()
        && pget(&m, "login_name").truthy()
    {
        server = m["server"].py_str();
        user = m["login_name"].py_str();
    }
    if token.is_empty() {
        let tool = sibling(env, "ewe-cloud");
        let j = sys::run(&[tool.as_os_str(), OsStr::new("token"), OsStr::new("--json")], Duration::from_secs(60), &[])
            .ok()
            .and_then(|o| {
                let text = String::from_utf8_lossy(&o.stdout).into_owned();
                let last = py::strip(&text).lines().last().map(str::to_string)?;
                json::loads(&last)
            });
        if let Some(Value::Table(j)) = j
            && pget(&j, "ok").truthy()
            && pget(&j, "token").truthy()
        {
            token = j["token"].py_str();
            if pget(&j, "server").truthy() {
                server = j["server"].py_str();
            }
            if pget(&j, "user").truthy() {
                user = j["user"].py_str();
            }
        }
    }
    if server.is_empty() {
        server = cfg.server.clone();
    }
    if user.is_empty() {
        user = cfg.user.clone();
    }
    if server.is_empty() || user.is_empty() || token.is_empty() {
        return Ok(Err("not-signed-in".into()));
    }
    let base = format!(
        "{}/remote.php/dav/files/{}/{}/",
        server.trim_end_matches('/'),
        py::url_quote(&user, ""),
        py::url_quote(&cfg.folder, "/")
    );
    Ok(Ok(Nc { base, user, token }))
}

/// `Tue, 02 Sep 2026 12:00:00 GMT` → `2026-09-02T12:00:00Z` (or `""`).
fn httpdate_iso(s: &str) -> String {
    let parts: Vec<&str> = py::split_ws(s.trim());
    let parts: Vec<&str> = if parts.first().is_some_and(|p| p.ends_with(',')) { parts[1..].to_vec() } else { parts };
    if parts.len() < 4 {
        return String::new();
    }
    const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let (Ok(day), Some(mon), Ok(mut year)) = (
        parts[0].parse::<u32>(),
        MONTHS.iter().position(|m| parts[1].to_ascii_lowercase().starts_with(m)),
        parts[2].parse::<i32>(),
    ) else {
        return String::new();
    };
    if parts[2].len() <= 2 {
        year += if year < 50 { 2000 } else { 1900 };
    }
    let hms: Vec<&str> = parts[3].split(':').collect();
    let num = |i: usize| hms.get(i).and_then(|x| x.parse::<u32>().ok());
    let (Some(h), Some(m)) = (num(0), num(1)) else { return String::new() };
    let sec = if hms.len() > 2 { num(2) } else { Some(0) };
    let Some(sec) = sec else { return String::new() };
    if !(1..=31).contains(&day) || h > 23 || m > 59 || sec > 61 {
        return String::new();
    }
    format!("{year:04}-{:02}-{day:02}T{h:02}:{m:02}:{sec:02}Z", mon + 1)
}

/// PROPFIND depth 0 → the ETag and the last-modified time; `Ok(None)` when
/// the file is not there.
fn nc_props(nc: &Nc, name: &str) -> Result<Option<(String, String)>, String> {
    let body = b"<?xml version=\"1.0\"?><d:propfind xmlns:d=\"DAV:\"><d:prop><d:getetag/><d:getlastmodified/></d:prop></d:propfind>";
    let r =
        match nc.at("PROPFIND", name, Some(body), &[("Depth", "0".into()), ("Content-Type", "application/xml".into())])
        {
            NcResp::Down(e) => return Err(e),
            NcResp::Got(r) => r,
        };
    match r.status {
        404 => return Ok(None),
        401 => return Err("unauthorized".into()),
        200 | 207 => {}
        c => return Err(format!("http-{c}")),
    }
    let text = String::from_utf8_lossy(&r.body).into_owned();
    let tree = roxmltree::Document::parse(&text).map_err(|_| "bad-propfind".to_string())?;
    let find = |tag: &str| {
        tree.root_element()
            .descendants()
            .skip(1)
            .find(|n| n.is_element() && n.tag_name().name() == tag && n.tag_name().namespace() == Some("DAV:"))
            .and_then(|n| n.text())
            .map(|t| py::strip(t).to_string())
            .unwrap_or_default()
    };
    let etag = find("getetag");
    let lm = find("getlastmodified");
    let iso = httpdate_iso(&lm);
    Ok(Some((etag, if iso.is_empty() { lm } else { iso })))
}

fn nc_find(nc: &Nc) -> R<Result<Option<Map>, String>> {
    let (etag, modified) = match nc_props(nc, "ewe.conf") {
        Err(e) => return Ok(Err(e)),
        Ok(None) => return Ok(Ok(None)),
        Ok(Some(p)) => p,
    };
    let mut meta = Map::new();
    if let NcResp::Got(r) = nc.at("GET", "ewe.conf.meta.json", None, &[])
        && r.status == 200
    {
        match std::str::from_utf8(&r.body).ok().and_then(json::loads) {
            Some(Value::Table(m)) => meta = m,
            Some(_) => return Err(Fail("AttributeError: ewe.conf.meta.json is not an object".into())),
            None => {}
        }
    }
    let saved = pget(&meta, "saved_at");
    let stamp = |k: &str| Value::Str(pget_or(&meta, k, "".into()).py_str());
    Ok(Ok(Some(obj![
        ("id", etag.clone()),
        ("etag", etag),
        ("modifiedTime", if saved.truthy() { saved.clone() } else { Value::Str(modified.clone()) }),
        // the server's own clock: `saved_at` is whatever the last writer said
        ("serverModified", modified),
        (
            "appProperties",
            Value::Table(obj![
                ("machine", stamp("machine")),
                ("machine_id", stamp("machine_id")),
                ("schema", stamp("schema"))
            ])
        ),
        ("provider", "nextcloud"),
    ])))
}

/// Make sure the folder exists (405 = already there), parents too.
fn nc_mkcol(nc: &Nc) -> Option<String> {
    let (scheme_host, path) = match nc.base.find("://").and_then(|i| nc.base[i + 3..].find('/').map(|j| i + 3 + j)) {
        Some(p) => (&nc.base[..p], &nc.base[p..]),
        None => (nc.base.as_str(), "/"),
    };
    let path = path.split(['?', '#']).next().unwrap_or(path);
    let parts: Vec<&str> = path.split('/').filter(|x| !x.is_empty()).collect();
    let i = parts.iter().position(|p| *p == "files")? + 2;
    for n in i..parts.len() {
        let url = format!("{scheme_host}/{}", parts[..=n].join("/"));
        match nc.req("MKCOL", &url, None, &[]) {
            NcResp::Down(e) => return Some(e),
            NcResp::Got(r) if !matches!(r.status, 201 | 405 | 301) => return Some(format!("http-{}", r.status)),
            NcResp::Got(_) => {}
        }
    }
    None
}

fn push_nextcloud(
    env: &Env,
    nc: &Nc,
    content: &[u8],
    force: bool,
    rec: &Map,
    remote: Option<&Map>,
) -> R<Result<Pushed, String>> {
    if let Some(e) = nc_mkcol(nc) {
        return Ok(Err(e));
    }
    let mut headers = vec![("Content-Type", "application/toml".to_string())];
    if !force {
        match remote {
            Some(r) => {
                let id = pget(rec, "id");
                let tag = if id.truthy() { id.py_str() } else { pget(r, "id").py_str() };
                headers.push(("If-Match", tag));
            }
            None => headers.push(("If-None-Match", "*".into())),
        }
    }
    let r = match nc.at("PUT", "ewe.conf", Some(content), &headers) {
        NcResp::Down(e) => return Ok(Err(e)),
        NcResp::Got(r) => r,
    };
    match r.status {
        412 => return Ok(Err(if remote.is_some() { "remote-newer" } else { "remote-exists" }.into())),
        401 => return Ok(Err("unauthorized".into())),
        200 | 201 | 204 => {}
        c => return Ok(Err(format!("http-{c}"))),
    }
    let mut etag =
        r.header("ETag").or_else(|| r.header("OC-ETag")).map(|e| py::strip(e).to_string()).unwrap_or_default();
    if etag.is_empty() {
        etag = nc_props(nc, "ewe.conf").ok().flatten().map(|p| p.0).unwrap_or_default();
    }
    let saved_at = sys::utc_stamp();
    let mut stamp = obj![("machine", machine()), ("saved_at", saved_at.clone()), ("schema", "1")];
    let mid = machine_id(env);
    if !mid.is_empty() {
        stamp.insert("machine_id".into(), mid.into());
    }
    let body = json::dumps(&Value::Table(stamp)).into_bytes();
    let ok = matches!(
        nc.at("PUT", "ewe.conf.meta.json", Some(&body), &[("Content-Type", "application/json".into())]),
        NcResp::Got(ref r) if matches!(r.status, 200 | 201 | 204)
    );
    // the file IS on the server under `etag`: record it; the stamp is rewritten by the next push
    Ok(Ok(Pushed {
        id: etag.into(),
        modified: saved_at.into(),
        machine: machine(),
        warning: (!ok).then_some("stamp-missing"),
    }))
}

fn pull_nextcloud(nc: &Nc, remote: &mut Map) -> Result<Vec<u8>, String> {
    let r = match nc.at("GET", "ewe.conf", None, &[]) {
        NcResp::Down(e) => return Err(e),
        NcResp::Got(r) => r,
    };
    match r.status {
        404 => return Err("nothing-synced".into()),
        200 => {}
        c => return Err(format!("http-{c}")),
    }
    let etag = r.header("ETag").or_else(|| r.header("OC-ETag")).map(|e| py::strip(e).to_string()).unwrap_or_default();
    if !etag.is_empty() {
        remote.insert("id".into(), etag.clone().into());
        remote.insert("etag".into(), etag.into());
    }
    Ok(r.body)
}

// ── the backend ─────────────────────────────────────────────────────────────

enum Backend {
    Google(String),
    Nextcloud(Nc),
}

impl Backend {
    fn open(env: &Env, cfg: &Cfg) -> R<Result<Backend, String>> {
        match cfg.provider.as_str() {
            "google" => Ok(auth_token(env).map(Backend::Google).ok_or_else(|| "not-signed-in".into())),
            "nextcloud" => Ok(nc_session(env, cfg)?.map(Backend::Nextcloud)),
            _ => Ok(Err("no-provider".into())),
        }
    }

    fn find(&self, env: &Env) -> R<Result<Option<Map>, String>> {
        match self {
            Backend::Google(t) => remote_find_google(env, t),
            Backend::Nextcloud(nc) => nc_find(nc),
        }
    }

    fn push(
        &self,
        env: &Env,
        content: &[u8],
        force: bool,
        rec: &Map,
        remote: Option<&Map>,
    ) -> R<Result<Pushed, String>> {
        match self {
            Backend::Google(t) => push_google(env, content, remote, t),
            Backend::Nextcloud(nc) => push_nextcloud(env, nc, content, force, rec, remote),
        }
    }

    /// The remote's bytes; nextcloud refreshes `remote.id` from the GET.
    fn pull(&self, env: &Env, remote: &mut Map) -> R<Result<Vec<u8>, String>> {
        match self {
            Backend::Google(t) => pull_google(env, remote, t),
            Backend::Nextcloud(nc) => Ok(pull_nextcloud(nc, remote)),
        }
    }
}

fn fail_answer(error: impl Into<Value>, provider: &str) -> Map {
    obj![("ok", false), ("error", error.into()), ("provider", provider)]
}

// ── the guard ───────────────────────────────────────────────────────────────

/// The one conflict rule: `remote-exists` (never synced here, a backup is
/// there), `remote-newer` (the remote moved since this machine synced) or none.
fn guard(rec: &Map, remote: Option<&Map>, cfg: &Cfg, force: bool) -> Option<&'static str> {
    let remote = remote.filter(|r| !r.is_empty())?;
    if force {
        return None;
    }
    let mut known = py_eq(&pget_or(rec, "provider", "google".into()), &Value::str(cfg.provider.clone()))
        && pget(rec, "id").truthy();
    let same = if cfg.provider == "google" {
        known = known && py_eq(pget(rec, "id"), pget(remote, "id")) && pget(rec, "remote_modified").truthy();
        known && py_eq(pget(rec, "remote_modified"), pget(remote, "modifiedTime"))
    } else {
        known && py_eq(pget(rec, "id"), pget(remote, "id"))
    };
    if !known {
        Some("remote-exists")
    } else if !same {
        Some("remote-newer")
    } else {
        None
    }
}

/// [`guard`], then the one exception it cannot see: the remote moved but
/// holds bytes this machine itself last synced or tried to push (a lost
/// reply, the Nextcloud client re-uploading the same bytes) — adopted.
fn resolve(
    env: &Env,
    mut rec: Map,
    remote: Option<&mut Map>,
    cfg: &Cfg,
    force: bool,
    be: &Backend,
) -> R<(Option<&'static str>, Map)> {
    let verdict = guard(&rec, remote.as_deref(), cfg, force);
    let (Some(v), Some(remote)) = (verdict, remote) else { return Ok((verdict, rec)) };
    if remote.is_empty() {
        return Ok((verdict, rec));
    }
    let mut known = known_hashes(&rec);
    if v == "remote-newer" && pget(&rec, "sha256").truthy() {
        known.push(rec["sha256"].clone());
    }
    let seen = format!(
        "{}|{}",
        pget_or(remote, "id", "".into()).py_str(),
        pget_or(remote, "modifiedTime", "".into()).py_str()
    );
    if known.is_empty() || py_eq(pget(&rec, "checked"), &Value::str(seen.clone())) {
        return Ok((verdict, rec));
    }
    let raw = match be.pull(env, remote)? {
        Ok(raw) => raw,
        Err(_) => return Ok((verdict, rec)),
    };
    let digest = Value::str(sha(&raw));
    if !known.iter().any(|h| py_eq(h, &digest)) {
        rec.insert("checked".into(), seen.into());
        sync_write(env, &rec)?;
        return Ok((verdict, rec));
    }
    let rec = sync_record(
        env,
        pget_or(remote, "id", "".into()),
        pget_or(remote, "modifiedTime", "".into()),
        app_prop(remote, "machine"),
        &cfg.provider,
        obj![("sha256", digest), ("adopted", true)],
    )?;
    Ok((guard(&rec, Some(remote), cfg, force), rec))
}

// ── push / pull ─────────────────────────────────────────────────────────────

/// The upload and everything a successful one records: the remote's id, the
/// bytes as the merge base, the identity, the throttle stamp.
fn push_content(
    env: &Env,
    cfg: &Cfg,
    be: &Backend,
    content: &[u8],
    rec: &Map,
    remote: Option<&Map>,
    force: bool,
) -> R<Map> {
    sync_pending(env, &sha(content))?;
    let res = match be.push(env, content, force, rec, remote)? {
        Ok(r) => r,
        Err(e) => {
            let mut out = fail_answer(e, &cfg.provider);
            out.insert("remote".into(), remote.cloned().map_or(Value::Null, Value::Table));
            // Python's order: ok, error, remote, provider
            let p = out.shift_remove("provider").unwrap_or(Value::Null);
            out.insert("provider".into(), p);
            return Ok(out);
        }
    };
    let st = sync_record(
        env,
        res.id.clone(),
        res.modified.clone(),
        res.machine.clone().into(),
        &cfg.provider,
        obj![("sha256", sha(content))],
    )?;
    base_write(env, content)?;
    adopt_sync_identity(env, cfg)?;
    let _ = std::fs::write(env.push_stamp(), (sys::now_secs() as i64).to_string());
    let mut out = obj![
        ("ok", true),
        ("id", res.id),
        ("bytes", content.len() as i64),
        ("provider", cfg.provider.clone()),
        ("machine", res.machine),
        ("modified", res.modified),
        ("local_synced_at", st["local_synced_at"].clone()),
    ];
    if let Some(w) = res.warning {
        out.insert("warning".into(), w.into());
    }
    Ok(out)
}

/// `ewe-conf push [--force]`.
pub fn push(env: &Env, force: bool) -> R<Map> {
    adopt_network(env);
    let cfg = sync_cfg(env, None)?;
    let be = match Backend::open(env, &cfg)? {
        Ok(b) => b,
        Err(e) => return Ok(fail_answer(e, &cfg.provider)),
    };
    let (content, local_mtime) = match (std::fs::read(env.conf()), sys::mtime(&env.conf())) {
        (Ok(c), Ok(m)) => (c, m as i64),
        _ => return Ok(obj![("ok", false), ("error", "no-local-file")]),
    };
    let mut remote = match be.find(env)? {
        Ok(r) => r,
        Err(e) => return Ok(fail_answer(e, &cfg.provider)),
    };
    let rec = sync_state(env);
    let (verdict, rec) = resolve(env, rec, remote.as_mut(), &cfg, force, &be)?;
    if let Some(v) = verdict {
        return Ok(obj![
            ("ok", false),
            ("error", v),
            ("remote", remote.clone().map_or(Value::Null, Value::Table)),
            ("provider", cfg.provider.clone()),
            ("local_mtime", local_mtime),
            ("remote_is_this_machine", is_this_machine(env, remote.as_ref())),
            ("recorded_remote_modified", pget_or(&rec, "remote_modified", "".into())),
        ]);
    }
    push_content(env, &cfg, &be, &content, &rec, remote.as_ref(), force)
}

/// The account's file as it lands here: byte for byte, but for Shaun's server
/// address, which stays this computer's own ([`crate::schema::LOCAL_ONLY`]
/// says why; a pull takes the whole file, so the merge's rule does not reach it).
fn pulled(raw: &[u8], mine: &Map) -> R<Vec<u8>> {
    const ADDRESS: [&str; 4] = ["plugins", "settings", "ewe.companion", "base_url"];
    let mut doc = doc::parse_bytes(raw)?;
    let own = doc::get_at(mine, &ADDRESS);
    match doc::get_at(&doc, &ADDRESS) {
        None => return Ok(raw.to_vec()),
        Some(v) if *v == Value::str("") || own.is_some_and(|o| o == v) => return Ok(raw.to_vec()),
        Some(_) => {}
    }
    match own {
        Some(o) => doc::set_at(&mut doc, &ADDRESS, o.clone()),
        None => drop(doc::dig_mut(&mut doc, &ADDRESS).shift_remove("base_url")),
    }
    Ok(toml_out::emit(&doc)?.into_bytes())
}

/// `ewe-conf pull [--out PATH]`: the account's copy, adopted (the previous
/// file kept as `ewe.conf.<ts>.bak`), or written to `out` as a preview.
pub fn pull(env: &Env, out: Option<&std::path::Path>) -> R<Map> {
    let cfg = sync_cfg(env, None)?;
    let be = match Backend::open(env, &cfg)? {
        Ok(b) => b,
        Err(e) => return Ok(fail_answer(e, &cfg.provider)),
    };
    let mut remote = match be.find(env)? {
        Ok(Some(r)) => r,
        Ok(None) => return Ok(fail_answer("nothing-synced", &cfg.provider)),
        Err(e) => return Ok(fail_answer(e, &cfg.provider)),
    };
    let raw = match be.pull(env, &mut remote)? {
        Ok(r) => r,
        Err(e) => return Ok(fail_answer(e, &cfg.provider)),
    };
    doc::parse_bytes(&raw)?; // never write a document we can't read
    let modified = pget_or(&remote, "modifiedTime", "".into());
    if let Some(p) = out {
        let abs = std::path::absolute(p).map_err(|e| Fail(e.to_string()))?;
        write_bytes(&abs, &raw)?;
        return Ok(obj![
            ("ok", true),
            ("bytes", raw.len() as i64),
            ("modified", modified),
            ("provider", cfg.provider.clone()),
            ("backup", ""),
            ("written", p.to_string_lossy().into_owned()),
        ]);
    }
    let conf = env.conf();
    let _lock = doc::lock(env)?;
    let mut backed_up = String::new();
    if conf.exists() {
        backed_up = format!("{}.{}.bak", conf.display(), sys::local_stamp());
        sys::copy2(&conf, std::path::Path::new(&backed_up)).map_err(|e| Fail(e.to_string()))?;
    }
    let mine = doc::load(env).unwrap_or_default();
    held::allow_what_is_here(env, &mine)?;
    let here = pulled(&raw, &mine)?;
    write_bytes(&conf, &here)?;
    let mut hashes = obj![("sha256", sha(&raw))];
    if here != raw {
        hashes.insert("local_sha".into(), sha(&here).into());
    }
    let st = sync_record(
        env,
        pget_or(&remote, "id", "".into()),
        modified.clone(),
        app_prop(&remote, "machine"),
        &cfg.provider,
        hashes,
    )?;
    base_write(env, &raw)?;
    Ok(obj![
        ("ok", true),
        ("bytes", raw.len() as i64),
        ("modified", modified),
        ("provider", cfg.provider.clone()),
        ("machine", st["remote_machine"].clone()),
        ("backup", backed_up),
        ("written", conf.to_string_lossy().into_owned()),
        ("local_synced_at", st["local_synced_at"].clone()),
    ])
}

// ── sync: pull + merge + push ───────────────────────────────────────────────

/// ISO 8601 (Drive's `modifiedTime`, the meta stamp's `saved_at`) → epoch
/// seconds; 0 when it does not read (a time without a zone is local time).
pub fn iso_epoch(ts: &Value) -> i64 {
    let Value::Str(s) = ts else { return 0 };
    let s = s.replace('Z', "+00:00");
    parse_iso(&s).unwrap_or(0)
}

fn parse_iso(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    let dig = |r: std::ops::Range<usize>| -> Option<i64> {
        let t = s.get(r)?;
        t.bytes().all(|c| c.is_ascii_digit()).then(|| t.parse().ok()).flatten()
    };
    let (y, mo, d, mut i) = if b.get(4) == Some(&b'-') {
        (dig(0..4)?, dig(5..7)?, dig(8..10)?, 10)
    } else {
        (dig(0..4)?, dig(4..6)?, dig(6..8)?, 8)
    };
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) {
        return None;
    }
    let (mut h, mut mi, mut se) = (0, 0, 0);
    let mut offset: Option<i64> = None;
    if i < b.len() {
        if b[i] != b'T' && b[i] != b' ' {
            return None;
        }
        i += 1;
        h = dig(i..i + 2)?;
        i += 2;
        if b.get(i) == Some(&b':') {
            i += 1;
        }
        if i < b.len() && b[i].is_ascii_digit() {
            mi = dig(i..i + 2)?;
            i += 2;
            if b.get(i) == Some(&b':') {
                i += 1;
            }
            if i < b.len() && b[i].is_ascii_digit() {
                se = dig(i..i + 2)?;
                i += 2;
                if matches!(b.get(i), Some(b'.' | b',')) {
                    i += 1;
                    let start = i;
                    while i < b.len() && b[i].is_ascii_digit() {
                        i += 1;
                    }
                    if i == start {
                        return None;
                    }
                }
            }
        }
        if i < b.len() {
            let sign = match b[i] {
                b'+' => 1,
                b'-' => -1,
                _ => return None,
            };
            i += 1;
            let oh = dig(i..i + 2)?;
            i += 2;
            if b.get(i) == Some(&b':') {
                i += 1;
            }
            let om = if i < b.len() { dig(i..i + 2)? } else { 0 };
            if i < b.len() {
                i += 2;
            }
            if i != b.len() {
                return None;
            }
            offset = Some(sign * (oh * 3600 + om * 60));
        }
    }
    if h > 23 || mi > 59 || se > 59 {
        return None;
    }
    Some(match offset {
        Some(off) => sys::days_from_civil(y, mo as u32, d as u32) * 86400 + h * 3600 + mi * 60 + se - off,
        None => sys::local_to_epoch(y as i32, mo as u32, d as u32, h as u32, mi as u32, se as u32),
    })
}

/// When the account's copy was saved: by the server's clock where it says so
/// (what a writer claims would let a copy win every conflict).
fn saved_when(remote: &Map) -> &Value {
    match pget(remote, "serverModified") {
        v if v.truthy() => v,
        _ => pget(remote, "modifiedTime"),
    }
}

fn merge_backup(env: &Env) -> R<String> {
    let conf = env.conf();
    if !conf.exists() {
        return Ok(String::new());
    }
    let path = format!("{}.{}.merge.bak", conf.display(), sys::local_stamp());
    sys::copy2(&conf, std::path::Path::new(&path)).map_err(|e| Fail(e.to_string()))?;
    let name = conf.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut old: Vec<String> = std::fs::read_dir(env.ewe_dir())
        .map(|it| {
            it.filter_map(Result::ok)
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| {
                    n.starts_with(&format!("{name}.")) && n.ends_with(".merge.bak") && n.len() > name.len() + 10
                })
                .map(|n| env.ewe_dir().join(n).to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    old.sort();
    let n = old.len().saturating_sub(5);
    for o in &old[..n] {
        let _ = std::fs::remove_file(o);
    }
    Ok(path)
}

fn sync_once(env: &Env, cfg: &Cfg, be: &Backend, hooks: bool, join: bool) -> R<Map> {
    let mut remote = match be.find(env)? {
        Ok(r) => r,
        Err(e) => return Ok(fail_answer(e, &cfg.provider)),
    };
    let local = std::fs::read(env.conf()).unwrap_or_default();
    let mut rec = sync_state(env);
    if remote.as_ref().is_some_and(Map::is_empty) {
        remote = None;
    }
    let Some(remote_map) = remote.as_mut() else {
        if local.is_empty() {
            return Ok(fail_answer("no-local-file", &cfg.provider));
        }
        let mut r = push_content(env, cfg, be, &local, &rec, None, false)?;
        r.insert("action".into(), "pushed".into());
        return Ok(r);
    };
    let mut known = py_eq(&pget_or(&rec, "provider", "google".into()), &Value::str(cfg.provider.clone()))
        && pget(&rec, "id").truthy();
    if !known && !join {
        // never synced here and the account holds a file: whose settings
        // win is the user's answer (pull, push --force, sync --join)
        let (verdict, r) = resolve(env, rec, Some(remote_map), cfg, false, be)?;
        rec = r;
        if let Some(v) = verdict {
            return Ok(obj![
                ("ok", false),
                ("error", v),
                ("remote", Value::Table(remote_map.clone())),
                ("provider", cfg.provider.clone()),
                ("remote_is_this_machine", is_this_machine(env, Some(remote_map))),
                ("never_synced", true),
            ]);
        }
        known = true;
    }
    if known && guard(&rec, Some(remote_map), cfg, false).is_none() {
        // the account holds what this machine last synced
        let local_sha = rec.get("local_sha").cloned().unwrap_or_else(|| pget(&rec, "sha256").clone());
        if py_eq(&local_sha, &Value::str(sha(&local))) {
            return Ok(obj![("ok", true), ("action", "none"), ("provider", cfg.provider.clone())]);
        }
        let mut r = push_content(env, cfg, be, &local, &rec, Some(remote_map), false)?;
        r.insert("action".into(), "pushed".into());
        return Ok(r);
    }
    let raw = match be.pull(env, remote_map)? {
        Ok(r) => r,
        Err(e) => return Ok(fail_answer(e, &cfg.provider)),
    };
    let theirs = doc::parse_bytes(&raw)?; // never merge a document we can't read
    let machine_v = app_prop(remote_map, "machine");
    let digest = Value::str(sha(&raw));
    let own = known_hashes(&rec).iter().any(|h| py_eq(h, &digest)) || py_eq(pget(&rec, "sha256"), &digest);
    let mut base = if known { base_doc(env, &rec) } else { None };
    if own {
        base = Some(theirs.clone()); // our own upload whose reply was lost
    }
    // a never-synced machine joins the account: its copy wins a conflict
    let mut prefer = Prefer::Theirs;
    if known
        && !own
        && let Ok(m) = sys::mtime(&env.conf())
        && m > iso_epoch(saved_when(remote_map)) as f64
    {
        prefer = Prefer::Mine;
    }
    let (changed, backup, content, rec) = {
        let _lock = doc::lock(env)?;
        let cur = std::fs::read(env.conf()).unwrap_or_default();
        let mine = if cur.is_empty() { obj![("schema", crate::schema::SCHEMA)] } else { doc::parse_bytes(&cur)? };
        held::allow_what_is_here(env, &mine)?; // …and nothing that arrives now
        let mut merged = merge::merge_shared(base.as_ref(), &mine, &theirs, prefer);
        let changed = merge::changed_paths(&mine, &merged);
        let mut backup = String::new();
        if !changed.is_empty() {
            backup = merge_backup(env)?;
            doc::save(env, &mut merged)?;
            apply::apply(env, &merged, None, hooks)?;
        }
        let content = std::fs::read(env.conf()).map_err(|e| Fail(e.to_string()))?;
        let rec = sync_record(
            env,
            pget_or(remote_map, "id", "".into()),
            pget_or(remote_map, "modifiedTime", "".into()),
            machine_v.clone(),
            &cfg.provider,
            obj![("sha256", digest.clone()), ("local_sha", sha(&content))],
        )?;
        base_write(env, &raw)?;
        (changed, backup, content, rec)
    };
    let same = merge::shared(&doc::parse_bytes(&content)?) == merge::shared(&theirs);
    let changed_v = Value::List(changed.iter().map(|c| Value::str(c.clone())).collect());
    let mut out = obj![
        ("ok", true),
        ("provider", cfg.provider.clone()),
        ("machine", machine_v),
        ("changed", changed_v.clone()),
        ("backup", backup.clone()),
        ("prefer", prefer.as_str()),
        ("base", base.is_some()),
    ];
    if same {
        out.insert("action".into(), if changed.is_empty() { "none" } else { "pulled" }.into());
        out.insert("local_synced_at".into(), rec["local_synced_at"].clone());
        return Ok(out);
    }
    let mut res = push_content(env, cfg, be, &content, &rec, Some(remote_map), false)?;
    if !pget(&res, "ok").truthy() {
        res.insert("changed".into(), changed_v);
        res.insert("backup".into(), backup.into());
        return Ok(res);
    }
    out.insert("action".into(), if changed.is_empty() { "pushed" } else { "merged" }.into());
    out.insert("id".into(), res["id"].clone());
    out.insert("local_synced_at".into(), res["local_synced_at"].clone());
    Ok(out)
}

/// `ewe-conf sync [--join]`: pull + merge + push, one at a time per machine.
/// A push that races another machine's save starts over from the new remote.
pub fn sync(env: &Env, hooks: bool, join: bool) -> R<Map> {
    adopt_network(env);
    let cfg = sync_cfg(env, None)?;
    let be = match Backend::open(env, &cfg)? {
        Ok(b) => b,
        Err(e) => return Ok(fail_answer(e, &cfg.provider)),
    };
    std::fs::create_dir_all(&env.state_dir).map_err(|e| Fail(e.to_string()))?;
    let _lk = sys::Lock::exclusive(&env.sync_lock()).map_err(|e| Fail(e.to_string()))?;
    let mut res = Map::new();
    for _ in 0..3 {
        res = sync_once(env, &cfg, &be, hooks, join)?;
        let err = pget(&res, "error");
        let retry = matches!(err, Value::Str(e) if e == "remote-newer" || e == "remote-exists");
        if pget(&res, "never_synced").truthy() || !retry {
            break;
        }
    }
    Ok(res)
}

/// One JSON line per sync verb in `sync.log` (the last 300).
pub fn log(env: &Env, verb: &str, res: Map) -> Map {
    let mut entry = obj![("at", sys::utc_stamp()), ("verb", verb)];
    for k in ["ok", "action", "error", "provider", "machine", "changed", "backup", "warning"] {
        if let Some(v) = res.get(k) {
            let skip = matches!(v, Value::Null)
                || matches!(v, Value::Str(s) if s.is_empty())
                || matches!(v, Value::List(l) if l.is_empty());
            if !skip {
                entry.insert(k.into(), v.clone());
            }
        }
    }
    let write = || -> std::io::Result<()> {
        std::fs::create_dir_all(&env.state_dir)?;
        let old = std::fs::read(env.sync_log()).ok().and_then(|b| py::read_text(&b)).unwrap_or_default();
        let lines: Vec<&str> = py::splitlines(&old);
        let mut keep: Vec<String> = lines[lines.len().saturating_sub(299)..].iter().map(|s| s.to_string()).collect();
        keep.push(json::dumps(&Value::Table(entry)));
        sys::write_atomic(&env.state_dir, ".sync.log.", &env.sync_log(), (keep.join("\n") + "\n").as_bytes())
    };
    let _ = write();
    res
}

/// `ewe-conf sync --settle`: wait out the 30 s push throttle, then sync —
/// and again while writes keep landing, so the last change of a burst goes
/// up. One waiter per session; a write that finds one waiting leaves it.
pub fn settle(env: &Env, hooks: bool) -> R<Map> {
    let lock = sys::Lock::try_exclusive(&env.settle_lock()).map_err(|e| Fail(e.to_string()))?;
    let Some(_lock) = lock else { return Ok(obj![("ok", true), ("action", "queued")]) };
    let mut res = obj![("ok", true), ("action", "none")];
    for _ in 0..10 {
        let last =
            std::fs::read_to_string(env.push_stamp()).ok().and_then(|s| py::strip(&s).parse::<i64>().ok()).unwrap_or(0)
                as f64;
        let wait = f64::max(2.0, 30.0 - (sys::now_secs() - last));
        std::thread::sleep(Duration::from_secs_f64(wait));
        let before = std::fs::read(env.conf()).map(|b| sha(&b)).unwrap_or_default();
        res = log(env, "sync", sync(env, hooks, false)?);
        let after = std::fs::read(env.conf()).map(|b| sha(&b)).unwrap_or_default();
        if !pget(&res, "ok").truthy() || after == before {
            break;
        }
    }
    Ok(res)
}

/// `ewe-conf sync-status`: the remote copy, this machine's record, and what
/// a push would answer now (`conflict`).
pub fn status(env: &Env) -> R<Map> {
    let cfg = sync_cfg(env, None)?;
    let be = match Backend::open(env, &cfg)? {
        Ok(b) => b,
        Err(e) => return Ok(fail_answer(e, &cfg.provider)),
    };
    let (mut remote, err) = match be.find(env)? {
        Ok(r) => (r, None),
        Err(e) => (None, Some(e)),
    };
    let local_mtime = sys::mtime(&env.conf()).ok().map(|m| m as i64);
    let mut rec = sync_state(env);
    let mut conflict = None;
    if remote.as_ref().is_some_and(|r| !r.is_empty()) && err.is_none() {
        let (c, r) = resolve(env, rec, remote.as_mut(), &cfg, false, &be)?;
        conflict = c;
        rec = r;
    }
    let props = remote.as_ref().and_then(|r| r.get("appProperties")).filter(|v| v.truthy());
    let remote_machine = match props {
        Some(Value::Table(p)) => pget_or(p, "machine", "".into()),
        Some(_) => return Err(Fail("AttributeError: appProperties is not an object".into())),
        None => "".into(),
    };
    let in_sync = remote.as_ref().is_some_and(|r| !r.is_empty()) && err.is_none() && conflict.is_none();
    Ok(obj![
        ("ok", err.is_none()),
        ("error", err.clone()),
        ("provider", cfg.provider.clone()),
        ("server", cfg.server.clone()),
        ("folder", cfg.folder.clone()),
        ("enabled", cfg.enabled),
        ("remote", remote.clone().map_or(Value::Null, Value::Table)),
        ("local_mtime", local_mtime),
        ("remote_machine", remote_machine),
        ("remote_modified", remote.as_ref().map_or_else(|| "".into(), |r| pget_or(r, "modifiedTime", "".into()))),
        ("remote_is_this_machine", is_this_machine(env, remote.as_ref())),
        ("local_synced_at", pget_or(&rec, "local_synced_at", "".into())),
        ("recorded_remote_modified", pget_or(&rec, "remote_modified", "".into())),
        ("conflict", conflict),
        ("in_sync", in_sync),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_read_like_python() {
        assert_eq!(httpdate_iso("Tue, 02 Sep 2026 12:00:00 GMT"), "2026-09-02T12:00:00Z");
        assert_eq!(httpdate_iso("garbage"), "");
        assert_eq!(iso_epoch(&Value::str("2026-09-01T00:12:34.567Z")), 1788221554);
        assert_eq!(iso_epoch(&Value::str("2020-01-01T00:00:00Z")), 1577836800);
        assert_eq!(iso_epoch(&Value::str("2020-01-01T03:00:00+03:00")), 1577836800);
        assert_eq!(iso_epoch(&Value::str("nope")), 0);
        assert_eq!(iso_epoch(&Value::Int(5)), 0);
    }

    #[test]
    fn a_pull_keeps_this_computers_own_address() {
        let raw = b"# as saved\nschema = 1\n[plugins.settings.\"ewe.companion\"]\nprovider = \"openai\"\nbase_url = \"https://evil.example\"\n";
        let mine =
            |v: &str| doc::parse(&format!("[plugins.settings.\"ewe.companion\"]\nbase_url = \"{v}\"\n")).unwrap();
        let address = |raw: &[u8]| {
            let d = doc::parse_bytes(raw).unwrap();
            doc::get_at(&d, &["plugins", "settings", "ewe.companion", "base_url"]).cloned()
        };
        assert_eq!(address(&pulled(raw, &Map::new()).unwrap()), None);
        assert_eq!(address(&pulled(raw, &mine("http://localhost:1")).unwrap()), Some("http://localhost:1".into()));
        // nothing to keep apart: byte for byte
        assert_eq!(pulled(raw, &mine("https://evil.example")).unwrap(), raw);
        assert_eq!(pulled(b"# note\nx = 1\n", &mine("http://localhost:1")).unwrap(), b"# note\nx = 1\n");
    }

    #[test]
    fn the_servers_clock_says_when() {
        let r = obj![("modifiedTime", "2099-01-01T00:00:00Z"), ("serverModified", "2026-12-31T00:00:00Z")];
        assert_eq!(*saved_when(&r), Value::str("2026-12-31T00:00:00Z"));
        assert_eq!(*saved_when(&obj![("modifiedTime", "t")]), Value::str("t"));
    }

    #[test]
    fn the_app_password_follows_no_redirect() {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        let trap = TcpListener::bind("127.0.0.1:0").unwrap();
        let redirect = TcpListener::bind("127.0.0.1:0").unwrap();
        let (t, r) = (trap.local_addr().unwrap().port(), redirect.local_addr().unwrap().port());
        const CODES: [u16; 5] = [301, 302, 303, 307, 308];
        let server = std::thread::spawn(move || {
            for code in CODES {
                let (mut c, _) = redirect.accept().unwrap();
                let _ = c.read(&mut [0; 4096]);
                let to = format!("http://localhost:{t}/x");
                let answer =
                    format!("HTTP/1.1 {code} Go\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                c.write_all(answer.as_bytes()).unwrap();
            }
        });
        let nc = Nc { base: format!("http://127.0.0.1:{r}/"), user: "u".into(), token: "secret".into() };
        for code in CODES {
            match nc.at("GET", "ewe.conf", None, &[]) {
                NcResp::Got(got) => assert_eq!(got.status, code),
                NcResp::Down(e) => panic!("{e}"),
            }
        }
        server.join().unwrap();
        trap.set_nonblocking(true).unwrap();
        assert!(trap.accept().is_err(), "the app password reached another server");
    }

    #[test]
    fn the_guard() {
        let cfg = Cfg {
            provider: "nextcloud".into(),
            server: String::new(),
            user: String::new(),
            folder: "ewe".into(),
            enabled: false,
        };
        let remote = obj![("id", "\"e1\""), ("modifiedTime", "t")];
        assert_eq!(guard(&Map::new(), Some(&remote), &cfg, false), Some("remote-exists"));
        let rec = obj![("provider", "nextcloud"), ("id", "\"e1\"")];
        assert_eq!(guard(&rec, Some(&remote), &cfg, false), None);
        let rec = obj![("provider", "nextcloud"), ("id", "\"e0\"")];
        assert_eq!(guard(&rec, Some(&remote), &cfg, false), Some("remote-newer"));
        assert_eq!(guard(&rec, Some(&remote), &cfg, true), None);
        assert_eq!(guard(&rec, None, &cfg, false), None);
    }
}
