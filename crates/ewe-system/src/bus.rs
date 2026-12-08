//! D-Bus, the way every watcher and action here uses it.
//!
//! - **Connected by hand.** zbus's `Connection::system()` / `session()`
//!   connect on the `blocking` crate's thread pool, whose threads (since
//!   blocking 1.7) never exit and wake every 500 ms — six wakeups a second in
//!   an idle shell (ewe-services, 2026-11-16). Here the unix socket is
//!   connected with std and handed to zbus, so the pool never starts.
//! - **No executor thread.** Each connection runs with
//!   `internal_executor(false)`; the watcher's own thread ticks it while it
//!   waits (`conn.executor().run(..)`), so a watcher is one thread, not two.
//! - **Signals by match rule.** A watcher subscribes with one
//!   `MessageStream::for_match_rule` per rule and never reads the generic
//!   stream: that one also queues every method reply, and a full queue
//!   stops zbus's socket reader — the next reply never arrives.
//! - **Reconnect = re-read.** Calls go to well-known names, so a daemon that
//!   restarts is reached again; `NameOwnerChanged` for its name triggers the
//!   re-read.

#![allow(dead_code)]

use std::collections::HashMap;
use std::pin::Pin;
use std::time::Duration;

use futures_lite::{Stream, StreamExt};
use zbus::connection::Builder;
use zbus::zvariant::{OwnedValue, Value};
use zbus::{Connection, Message, MessageStream};

use crate::Error;

/// How long a call may take before it fails.
pub(crate) const CALL_TIMEOUT: Duration = Duration::from_secs(25);

pub(crate) const DBUS: &str = "org.freedesktop.DBus";
pub(crate) const DBUS_PATH: &str = "/org/freedesktop/DBus";
pub(crate) const PROPS: &str = "org.freedesktop.DBus.Properties";
pub(crate) const OBJECT_MANAGER: &str = "org.freedesktop.DBus.ObjectManager";

/// A property set (`a{sv}`).
pub(crate) type Props = HashMap<String, OwnedValue>;

/// Which message bus to talk to.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum Bus {
    /// The system bus (NetworkManager, UPower, logind, BlueZ, polkit).
    #[default]
    System,
    /// The session bus (notifications, the tray, MPRIS, fcitx5, systemd --user).
    Session,
    /// A bus by address. **Tests**: a private `dbus-daemon`, never the
    /// person's own buses.
    Address(String),
}

impl Bus {
    fn address(&self) -> zbus::Result<zbus::Address> {
        match self {
            Bus::System => zbus::Address::system(),
            Bus::Session => zbus::Address::session(),
            Bus::Address(a) => a
                .split(';')
                .find_map(|one| zbus::Address::try_from(one).ok())
                .ok_or_else(|| zbus::Error::Address(a.clone())),
        }
    }
}

/// A connection builder for `bus`: the socket connected here, no executor
/// thread, calls time out.
pub(crate) fn builder(bus: &Bus) -> zbus::Result<Builder<'static>> {
    let address = bus.address()?;
    let builder = match unix_stream(&address) {
        Some(stream) => Builder::async_io_unix_stream(stream?),
        None => Builder::address(address)?,
    };
    Ok(builder.internal_executor(false).method_timeout(CALL_TIMEOUT))
}

/// A plain client connection to `bus`.
pub(crate) async fn connect(bus: &Bus) -> zbus::Result<Connection> {
    builder(bus)?.build().await
}

/// Connects a unix-socket address with std (no thread pool); `None` for
/// other transports.
fn unix_stream(address: &zbus::Address) -> Option<zbus::Result<std::os::unix::net::UnixStream>> {
    use std::os::unix::net::UnixStream;
    use zbus::address::transport::{Transport, UnixSocket};
    let Transport::Unix(unix) = address.transport() else { return None };
    let stream = match unix.path() {
        UnixSocket::File(path) => UnixStream::connect(path),
        UnixSocket::Abstract(name) => {
            use std::os::linux::net::SocketAddrExt;
            std::os::unix::net::SocketAddr::from_abstract_name(name.as_encoded_bytes())
                .and_then(|a| UnixStream::connect_addr(&a))
        }
        _ => return None,
    };
    Some(stream.map_err(|e| zbus::Error::InputOutput(std::sync::Arc::new(e))))
}

/// Runs one action against `bus` on this thread: connect, `f`, done.
pub(crate) fn call<T, F, Fut>(bus: &Bus, f: F) -> Result<T, Error>
where
    F: FnOnce(Connection) -> Fut,
    Fut: std::future::Future<Output = Result<T, Error>>,
{
    async_io::block_on(async {
        let conn = connect(bus).await?;
        drive(&conn.clone(), f(conn)).await
    })
}

/// [`call`] with another method timeout (pairing a device takes minutes).
pub(crate) fn call_timeout<T, F, Fut>(bus: &Bus, timeout: Duration, f: F) -> Result<T, Error>
where
    F: FnOnce(Connection) -> Fut,
    Fut: std::future::Future<Output = Result<T, Error>>,
{
    async_io::block_on(async {
        let conn = builder(bus)?.method_timeout(timeout).build().await?;
        drive(&conn.clone(), f(conn)).await
    })
}

/// Runs `fut` while ticking `conn`'s executor (its socket reader and the
/// object server live there: `internal_executor(false)`).
pub(crate) async fn drive<T>(conn: &Connection, fut: impl std::future::Future<Output = T>) -> T {
    let ex = conn.executor().clone();
    futures_lite::future::or(fut, async move {
        loop {
            ex.tick().await;
        }
    })
    .await
}

/// The signals matching any of `rules`, as one stream. Each rule is added
/// on the bus and removed when the stream is dropped.
pub(crate) async fn signals(
    conn: &Connection,
    rules: &[String],
) -> zbus::Result<Pin<Box<dyn Stream<Item = Message> + Send>>> {
    let mut all: Pin<Box<dyn Stream<Item = Message> + Send>> = futures_lite::stream::pending().boxed();
    for rule in rules {
        let rule = zbus::MatchRule::try_from(rule.as_str())?;
        let s = MessageStream::for_match_rule(rule, conn, Some(256)).await?;
        all = all.or(s.filter_map(|m| m.ok())).boxed();
    }
    Ok(all)
}

/// After a signal: takes the ones that follow until none comes for `quiet`
/// (a daemon sends a burst per change). False: the stream ended.
pub(crate) async fn settle(s: &mut (impl Stream<Item = Message> + Unpin), quiet: Duration) -> bool {
    loop {
        let next = futures_lite::future::or(async { Some(s.next().await) }, async {
            async_io::Timer::after(quiet).await;
            None
        })
        .await;
        match next {
            Some(Some(_)) => continue,
            Some(None) => return false,
            None => return true,
        }
    }
}

/// A rule for the signals of `sender` (a well-known name) on `interface`.
pub(crate) fn signal_rule(sender: &str, interface: &str, member: Option<&str>, path: Option<&str>) -> String {
    let mut rule = format!("type='signal',sender='{sender}',interface='{interface}'");
    if let Some(m) = member {
        rule.push_str(&format!(",member='{m}'"));
    }
    if let Some(p) = path {
        rule.push_str(&format!(",path='{p}'"));
    }
    rule
}

/// A rule for `NameOwnerChanged` of one name.
pub(crate) fn owner_rule(name: &str) -> String {
    format!("type='signal',sender='{DBUS}',interface='{DBUS}',member='NameOwnerChanged',arg0='{name}'")
}

/// `(interface, member)` of a message.
pub(crate) fn member(m: &Message) -> (String, String) {
    let h = m.header();
    (h.interface().map(|i| i.to_string()).unwrap_or_default(), h.member().map(|m| m.to_string()).unwrap_or_default())
}

/// The object path of a message.
pub(crate) fn path(m: &Message) -> String {
    m.header().path().map(|p| p.to_string()).unwrap_or_default()
}

/// The sender (unique name) of a message.
pub(crate) fn sender(m: &Message) -> String {
    m.header().sender().map(|s| s.to_string()).unwrap_or_default()
}

pub(crate) async fn name_has_owner(conn: &Connection, name: &str) -> bool {
    conn.call_method(Some(DBUS), DBUS_PATH, Some(DBUS), "NameHasOwner", &(name,))
        .await
        .ok()
        .and_then(|m| m.body().deserialize::<bool>().ok())
        .unwrap_or(false)
}

pub(crate) async fn name_owner(conn: &Connection, name: &str) -> Option<String> {
    if name.starts_with(':') {
        return Some(name.to_owned());
    }
    conn.call_method(Some(DBUS), DBUS_PATH, Some(DBUS), "GetNameOwner", &(name,))
        .await
        .ok()?
        .body()
        .deserialize::<String>()
        .ok()
}

pub(crate) async fn list_names(conn: &Connection) -> Vec<String> {
    conn.call_method(Some(DBUS), DBUS_PATH, Some(DBUS), "ListNames", &())
        .await
        .ok()
        .and_then(|m| m.body().deserialize::<Vec<String>>().ok())
        .unwrap_or_default()
}

pub(crate) async fn get_all(conn: &Connection, dest: &str, path: &str, iface: &str) -> Option<Props> {
    conn.call_method(Some(dest), path, Some(PROPS), "GetAll", &(iface,)).await.ok()?.body().deserialize::<Props>().ok()
}

pub(crate) async fn get_prop(conn: &Connection, dest: &str, path: &str, iface: &str, name: &str) -> Option<OwnedValue> {
    conn.call_method(Some(dest), path, Some(PROPS), "Get", &(iface, name))
        .await
        .ok()?
        .body()
        .deserialize::<OwnedValue>()
        .ok()
}

pub(crate) async fn set_prop(
    conn: &Connection,
    dest: &str,
    path: &str,
    iface: &str,
    name: &str,
    value: Value<'_>,
) -> Result<(), Error> {
    conn.call_method(Some(dest), path, Some(PROPS), "Set", &(iface, name, value)).await?;
    Ok(())
}

// ---- values: lenient about integer widths, since daemons differ ----------

pub(crate) fn v_str(v: &Value<'_>) -> Option<String> {
    match v {
        Value::Str(s) => Some(s.to_string()),
        Value::ObjectPath(p) => Some(p.to_string()),
        Value::Value(inner) => v_str(inner),
        _ => None,
    }
}

pub(crate) fn v_bool(v: &Value<'_>) -> Option<bool> {
    match v {
        Value::Bool(b) => Some(*b),
        Value::Value(inner) => v_bool(inner),
        _ => None,
    }
}

pub(crate) fn v_i64(v: &Value<'_>) -> Option<i64> {
    Some(match v {
        Value::U8(n) => *n as i64,
        Value::I16(n) => *n as i64,
        Value::U16(n) => *n as i64,
        Value::I32(n) => *n as i64,
        Value::U32(n) => *n as i64,
        Value::I64(n) => *n,
        Value::U64(n) => i64::try_from(*n).ok()?,
        Value::F64(n) => *n as i64,
        Value::Value(inner) => return v_i64(inner),
        _ => return None,
    })
}

pub(crate) fn v_f64(v: &Value<'_>) -> Option<f64> {
    match v {
        Value::F64(n) => Some(*n),
        Value::Value(inner) => v_f64(inner),
        other => v_i64(other).map(|n| n as f64),
    }
}

/// Strings (or object paths) of an array.
pub(crate) fn v_strings(v: &Value<'_>) -> Vec<String> {
    match v {
        Value::Array(a) => a.iter().filter_map(v_str).collect(),
        Value::Value(inner) => v_strings(inner),
        _ => Vec::new(),
    }
}

/// Bytes of an `ay`.
pub(crate) fn v_bytes(v: &Value<'_>) -> Option<Vec<u8>> {
    match v {
        Value::Array(a) => a.iter().map(|b| if let Value::U8(b) = b { Some(*b) } else { None }).collect(),
        Value::Value(inner) => v_bytes(inner),
        _ => None,
    }
}

pub(crate) fn p_str(p: &Props, key: &str) -> Option<String> {
    p.get(key).and_then(|v| v_str(v))
}

pub(crate) fn p_bool(p: &Props, key: &str) -> Option<bool> {
    p.get(key).and_then(|v| v_bool(v))
}

pub(crate) fn p_i64(p: &Props, key: &str) -> Option<i64> {
    p.get(key).and_then(|v| v_i64(v))
}

pub(crate) fn p_f64(p: &Props, key: &str) -> Option<f64> {
    p.get(key).and_then(|v| v_f64(v))
}

pub(crate) fn p_strings(p: &Props, key: &str) -> Vec<String> {
    p.get(key).map(|v| v_strings(v)).unwrap_or_default()
}

/// Test helper: a property set from plain values.
#[cfg(test)]
pub(crate) fn props(items: Vec<(&str, Value<'static>)>) -> Props {
    items.into_iter().map(|(k, v)| (k.to_owned(), OwnedValue::try_from(v).unwrap())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decoding_is_lenient_about_widths() {
        let p = props(vec![
            ("a", Value::U32(7)),
            ("b", Value::F64(12.5)),
            ("c", Value::from("hi")),
            ("d", Value::Bool(true)),
            ("e", Value::from(vec!["x", "y"])),
        ]);
        assert_eq!(p_i64(&p, "a"), Some(7));
        assert_eq!(p_f64(&p, "a"), Some(7.0));
        assert_eq!(p_f64(&p, "b"), Some(12.5));
        assert_eq!(p_str(&p, "c").as_deref(), Some("hi"));
        assert_eq!(p_bool(&p, "d"), Some(true));
        assert_eq!(p_strings(&p, "e"), ["x", "y"]);
        assert_eq!(p_str(&p, "missing"), None);
    }

    #[test]
    fn rules() {
        assert_eq!(
            signal_rule("org.freedesktop.UPower", PROPS, Some("PropertiesChanged"), Some("/x")),
            "type='signal',sender='org.freedesktop.UPower',interface='org.freedesktop.DBus.Properties',member='PropertiesChanged',path='/x'"
        );
        assert!(owner_rule("org.bluez").contains("arg0='org.bluez'"));
    }
}
