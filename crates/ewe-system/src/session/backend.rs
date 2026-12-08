//! systemd-logind over the system bus.
//!
//! Subscribed: the manager's property changes (`LidClosed`, `IdleHint`,
//! `NCurrentInhibitors` — so the inhibitor list follows without polling),
//! its `PrepareForSleep` / `PrepareForShutdown`, and our session's property
//! changes (`LockedHint`, `IdleHint`, `Active`). `Docked`, `OnExternalPower`
//! and `PreparingForSleep` send no change signal: they are read again with
//! everything else after each signal.

use std::os::fd::OwnedFd;
use std::time::Duration;

use futures_lite::StreamExt;
use zbus::Connection;
use zbus::zvariant::{OwnedObjectPath, Value};

use super::{Event, Inhibitor, Model, PowerAction};
use crate::bus::{self, Bus, PROPS, get_all, get_prop, owner_rule, p_bool, p_i64, p_str, signal_rule, v_str};
use crate::{Error, Watch, rt, watch::dedup};

const LOGIN: &str = "org.freedesktop.login1";
const LOGIN_PATH: &str = "/org/freedesktop/login1";
const MANAGER: &str = "org.freedesktop.login1.Manager";
const SESSION: &str = "org.freedesktop.login1.Session";
const USER: &str = "org.freedesktop.login1.User";

/// The session's object path: `XDG_SESSION_ID`, the user's `Display`
/// session, the session of our process — the first with a seat, else the
/// first found (logind-bridge.py's `find_session`).
async fn find_session(conn: &Connection) -> Option<String> {
    let mut cands = Vec::new();
    if let Some(id) = std::env::var("XDG_SESSION_ID").ok().filter(|s| !s.is_empty())
        && let Ok(r) = conn.call_method(Some(LOGIN), LOGIN_PATH, Some(MANAGER), "GetSession", &(id.as_str(),)).await
        && let Ok(p) = r.body().deserialize::<OwnedObjectPath>()
    {
        cands.push(p.to_string());
    }
    // SAFETY: getuid cannot fail.
    let uid = unsafe { libc::getuid() };
    if let Ok(r) = conn.call_method(Some(LOGIN), LOGIN_PATH, Some(MANAGER), "GetUser", &(uid,)).await
        && let Ok(user) = r.body().deserialize::<OwnedObjectPath>()
        && let Some(display) = get_prop(conn, LOGIN, user.as_str(), USER, "Display").await
        && let Value::Structure(s) = &*display
        && let Some(path) = s.fields().get(1).and_then(v_str)
        && path.len() > 1
    {
        cands.push(path);
    }
    if let Ok(r) =
        conn.call_method(Some(LOGIN), LOGIN_PATH, Some(MANAGER), "GetSessionByPID", &(std::process::id(),)).await
        && let Ok(p) = r.body().deserialize::<OwnedObjectPath>()
    {
        cands.push(p.to_string());
    }
    for c in &cands {
        let seat = get_prop(conn, LOGIN, c, SESSION, "Seat").await;
        let has = matches!(seat.as_deref(), Some(Value::Structure(s)) if s.fields().first().and_then(v_str).is_some_and(|id| !id.is_empty()));
        if has {
            return Some(c.clone());
        }
    }
    cands.into_iter().next()
}

/// A lid switch among the input devices (SW_LID is bit 0 of `capabilities/sw`).
fn has_lid() -> bool {
    if let Ok(v) = std::env::var("EWE_LID_STATE")
        && !v.is_empty()
    {
        return true; // Lid.qml's test hook: a lid that only exists in a test
    }
    if std::path::Path::new("/proc/acpi/button/lid").exists() {
        return true;
    }
    let Ok(dir) = std::fs::read_dir("/sys/class/input") else { return false };
    dir.flatten().any(|e| {
        std::fs::read_to_string(e.path().join("capabilities/sw"))
            .ok()
            .and_then(|s| s.split_whitespace().last().and_then(|w| u64::from_str_radix(w, 16).ok()))
            .is_some_and(|bits| bits & 1 != 0)
    })
}

async fn inhibitors(conn: &Connection) -> Vec<Inhibitor> {
    let Ok(r) = conn.call_method(Some(LOGIN), LOGIN_PATH, Some(MANAGER), "ListInhibitors", &()).await else {
        return Vec::new();
    };
    type Row = (String, String, String, String, u32, u32);
    let rows: Vec<Row> = r.body().deserialize().unwrap_or_default();
    rows.into_iter().map(|(what, who, why, mode, uid, pid)| Inhibitor { what, who, why, mode, uid, pid }).collect()
}

async fn read(conn: &Connection, session: Option<&str>, lid: bool) -> Model {
    let Some(m) = get_all(conn, LOGIN, LOGIN_PATH, MANAGER).await else { return Model::default() };
    let s = match session {
        Some(p) => get_all(conn, LOGIN, p, SESSION).await,
        None => None,
    };
    Model {
        available: true,
        session: s.as_ref().and_then(|s| p_str(s, "Id")),
        active: s.as_ref().and_then(|s| p_bool(s, "Active")).unwrap_or(false),
        locked: s.as_ref().and_then(|s| p_bool(s, "LockedHint")).unwrap_or(false),
        idle: s.as_ref().and_then(|s| p_bool(s, "IdleHint")).unwrap_or(false),
        has_lid: lid,
        lid_closed: p_bool(&m, "LidClosed").unwrap_or(false),
        docked: p_bool(&m, "Docked").unwrap_or(false),
        on_external_power: p_bool(&m, "OnExternalPower").unwrap_or(true),
        preparing_for_sleep: p_bool(&m, "PreparingForSleep").unwrap_or(false),
        preparing_for_shutdown: p_bool(&m, "PreparingForShutdown").unwrap_or(false),
        delay_max_ms: p_i64(&m, "InhibitDelayMaxUSec").map(|us| (us / 1000).max(0) as u64).unwrap_or(5000),
        inhibitors: inhibitors(conn).await,
    }
}

/// Watch the session on the system bus: the whole model now and on every change.
pub fn watch(emit: impl Fn(Model) + Send + Sync + 'static) -> Watch {
    watch_on(Bus::System, emit)
}

/// [`watch`] on another bus (tests: a private one).
pub fn watch_on(bus: Bus, emit: impl Fn(Model) + Send + Sync + 'static) -> Watch {
    let emit = dedup(emit);
    rt::spawn("session", move |stop| {
        let e = emit.clone();
        let ran = rt::block_on(&stop, async move {
            let Ok(conn) = bus::connect(&bus).await else { return };
            bus::drive(&conn, async {
                let lid = has_lid();
                let mut session = find_session(&conn).await;
                let mut rules = vec![
                    signal_rule(LOGIN, PROPS, Some("PropertiesChanged"), Some(LOGIN_PATH)),
                    signal_rule(LOGIN, MANAGER, Some("PrepareForSleep"), None),
                    signal_rule(LOGIN, MANAGER, Some("PrepareForShutdown"), None),
                    owner_rule(LOGIN),
                ];
                if let Some(p) = &session {
                    rules.push(signal_rule(LOGIN, PROPS, Some("PropertiesChanged"), Some(p)));
                }
                let Ok(mut s) = bus::signals(&conn, &rules).await else { return };
                e(read(&conn, session.as_deref(), lid).await);
                while let Some(m) = s.next().await {
                    if bus::member(&m).1 == "NameOwnerChanged" {
                        // logind restarted: our session's path may differ
                        session = find_session(&conn).await;
                    }
                    if !bus::settle(&mut s, Duration::from_millis(30)).await {
                        break;
                    }
                    e(read(&conn, session.as_deref(), lid).await);
                }
            })
            .await
        });
        if ran.is_some() {
            emit(Model::default());
        }
    })
}

/// logind's requests as they come: lock, unlock, sleep, shutdown.
pub fn events(emit: impl Fn(Event) + Send + Sync + 'static) -> Watch {
    events_on(Bus::System, emit)
}

/// [`events`] on another bus (tests: a private one).
pub fn events_on(bus: Bus, emit: impl Fn(Event) + Send + Sync + 'static) -> Watch {
    rt::spawn("session-events", move |stop| {
        rt::block_on(&stop, async move {
            let Ok(conn) = bus::connect(&bus).await else { return };
            bus::drive(&conn, async {
                let session = find_session(&conn).await;
                let mut rules = vec![
                    signal_rule(LOGIN, MANAGER, Some("PrepareForSleep"), Some(LOGIN_PATH)),
                    signal_rule(LOGIN, MANAGER, Some("PrepareForShutdown"), Some(LOGIN_PATH)),
                ];
                if let Some(p) = &session {
                    rules.push(signal_rule(LOGIN, SESSION, Some("Lock"), Some(p)));
                    rules.push(signal_rule(LOGIN, SESSION, Some("Unlock"), Some(p)));
                }
                let Ok(mut s) = bus::signals(&conn, &rules).await else { return };
                while let Some(m) = s.next().await {
                    let ev = match bus::member(&m).1.as_str() {
                        "Lock" => Event::Lock,
                        "Unlock" => Event::Unlock,
                        "PrepareForSleep" => Event::Sleep { starting: m.body().deserialize::<bool>().unwrap_or(false) },
                        "PrepareForShutdown" => {
                            Event::Shutdown { starting: m.body().deserialize::<bool>().unwrap_or(false) }
                        }
                        _ => continue,
                    };
                    emit(ev);
                }
            })
            .await
        });
    })
}

// ---- actions -------------------------------------------------------------

async fn session_path(conn: &Connection) -> Result<String, Error> {
    find_session(conn).await.ok_or_else(|| Error::unavailable("no login session"))
}

async fn session_call<B>(conn: &Connection, method: &str, body: &B) -> Result<(), Error>
where
    B: serde::Serialize + zbus::zvariant::DynamicType,
{
    let p = session_path(conn).await?;
    conn.call_method(Some(LOGIN), p.as_str(), Some(SESSION), method, body).await?;
    Ok(())
}

/// Tells logind the screen is locked (or not): the lock screen's one truth,
/// seen by `loginctl` and everything else.
pub fn set_locked_hint(bus: &Bus, locked: bool) -> Result<(), Error> {
    bus::call(bus, async |conn| session_call(&conn, "SetLockedHint", &(locked,)).await)
}

/// Tells logind the session is idle (or not).
pub fn set_idle_hint(bus: &Bus, idle: bool) -> Result<(), Error> {
    bus::call(bus, async |conn| session_call(&conn, "SetIdleHint", &(idle,)).await)
}

/// `loginctl lock-session`: asks every locker of our session (the shell
/// included, through [`events`]) to lock now.
pub fn lock(bus: &Bus) -> Result<(), Error> {
    bus::call(bus, async |conn| session_call(&conn, "Lock", &()).await)
}

/// Sets a backlight through logind (no udev rule, no setuid helper):
/// `subsystem` `backlight` or `leds`, `name` the device under it.
pub fn set_brightness(bus: &Bus, subsystem: &str, name: &str, value: u32) -> Result<(), Error> {
    bus::call(bus, async |conn| session_call(&conn, "SetBrightness", &(subsystem, name, value)).await)
}

/// Suspend, hibernate, power off, restart (not interactive: polkit's rules
/// for the active session decide).
pub fn power(bus: &Bus, action: PowerAction) -> Result<(), Error> {
    let method = match action {
        PowerAction::Suspend => "Suspend",
        PowerAction::SuspendThenHibernate => "SuspendThenHibernate",
        PowerAction::Hibernate => "Hibernate",
        PowerAction::PowerOff => "PowerOff",
        PowerAction::Reboot => "Reboot",
    };
    bus::call(bus, async |conn| {
        conn.call_method(Some(LOGIN), LOGIN_PATH, Some(MANAGER), method, &(false,)).await?;
        Ok(())
    })
}

/// An inhibitor lock this process holds. Dropping it (or [`Inhibit::release`])
/// lets go — and so does the process ending, crash included, which is why
/// the lid block is safe to hold for the whole session.
#[derive(Debug)]
pub struct Inhibit {
    fd: OwnedFd,
}

impl Inhibit {
    /// Lets go now (the sleep delay: "locked, you may suspend").
    pub fn release(self) {
        drop(self.fd);
    }
}

/// Takes an inhibitor lock: `what` (`sleep:shutdown`, `handle-lid-switch`,
/// `idle` …), `who` and `why` (what `loginctl list-inhibitors` shows), `mode`
/// (`delay` or `block`).
pub fn inhibit(bus: &Bus, what: &str, who: &str, why: &str, mode: &str) -> Result<Inhibit, Error> {
    bus::call(bus, async |conn| {
        let r = conn.call_method(Some(LOGIN), LOGIN_PATH, Some(MANAGER), "Inhibit", &(what, who, why, mode)).await?;
        let fd: zbus::zvariant::OwnedFd =
            r.body().deserialize().map_err(|e| Error::failed("", format!("no inhibitor descriptor: {e}")))?;
        Ok(Inhibit { fd: fd.into() })
    })
}
