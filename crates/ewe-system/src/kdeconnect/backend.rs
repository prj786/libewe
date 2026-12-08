//! kdeconnectd over the session bus.

use std::time::Duration;

use zbus::Connection;

use super::{Device, Model};
use crate::Watch;
use crate::bus::{self, Bus, Props, get_all, owner_rule, p_bool, p_str, signal_rule};
use crate::watch::dedup;

const SERVICE: &str = "org.kde.kdeconnect";
const DAEMON_PATH: &str = "/modules/kdeconnect";
const DAEMON_IFACE: &str = "org.kde.kdeconnect.daemon";
const DEV_IFACE: &str = "org.kde.kdeconnect.device";

/// Watch kdeconnectd on the session bus: the whole model now and on every
/// change. Nothing is read while kdeconnectd is not running.
pub fn watch(emit: impl Fn(Model) + Send + Sync + 'static) -> Watch {
    watch_on(Bus::Session, emit)
}

/// [`watch`] on another bus (tests: a private one).
pub fn watch_on(bus: Bus, emit: impl Fn(Model) + Send + Sync + 'static) -> Watch {
    let mut rules = vec![owner_rule(SERVICE), signal_rule(SERVICE, DAEMON_IFACE, None, Some(DAEMON_PATH))];
    for member in ["pairStateChanged", "reachableChanged", "nameChanged"] {
        rules.push(signal_rule(SERVICE, DEV_IFACE, Some(member), None));
    }
    crate::watch_dbus("kdeconnect", bus, rules, Duration::from_millis(50), dedup(emit), async |conn| read(conn).await)
}

async fn read(conn: &Connection) -> Model {
    // a call on the name would start kdeconnectd: only ask a running one
    if !bus::name_has_owner(conn, SERVICE).await {
        return Model::default();
    }
    let ids: Vec<String> = conn
        .call_method(Some(SERVICE), DAEMON_PATH, Some(DAEMON_IFACE), "devices", &(false, false))
        .await
        .ok()
        .and_then(|m| m.body().deserialize::<Vec<String>>().ok())
        .unwrap_or_default();
    let mut devices = Vec::new();
    for id in ids {
        let path = format!("{DAEMON_PATH}/devices/{id}");
        if let Some(p) = get_all(conn, SERVICE, &path, DEV_IFACE).await {
            devices.push(device(&id, &p));
        }
    }
    Model { available: true, devices }
}

/// A device from its properties.
pub(crate) fn device(id: &str, p: &Props) -> Device {
    Device {
        id: id.to_owned(),
        name: p_str(p, "name").unwrap_or_else(|| id.to_owned()),
        kind: p_str(p, "type").unwrap_or_default(),
        paired: p_bool(p, "isPaired").unwrap_or(false),
        reachable: p_bool(p, "isReachable").unwrap_or(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::zvariant::Value;

    #[test]
    fn a_device_from_its_properties() {
        let p = bus::props(vec![
            ("name", Value::from("Pixel 8")),
            ("type", Value::from("phone")),
            ("isPaired", Value::from(true)),
            ("isReachable", Value::from(false)),
        ]);
        let d = device("abc", &p);
        assert_eq!(
            d,
            Device { id: "abc".into(), name: "Pixel 8".into(), kind: "phone".into(), paired: true, reachable: false }
        );
        let m = Model { available: true, devices: vec![d] };
        assert!(m.paired() && !m.connected());
        assert!(!Model::default().paired());
    }
}
