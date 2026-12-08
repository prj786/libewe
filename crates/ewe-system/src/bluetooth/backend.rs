//! BlueZ over the system bus: the watcher, the actions, discovery.
//!
//! One `GetManagedObjects` per settled burst. What BlueZ reports that the
//! model does not show costs no read: a nearby device's signal strength and
//! advertising data (several a second while looking), and every
//! `org.bluez.Media*` change (a headset's transport and its player's position
//! tick during playback).

use std::collections::HashMap;
use std::time::Duration;

use zbus::Connection;
use zbus::zvariant::{OwnedObjectPath, Value};

use super::{Adapter, Device, DeviceKind, Model, friendly};
use crate::bus::{self, Bus, OBJECT_MANAGER, PROPS, Props, owner_rule, p_bool, p_i64, p_str, signal_rule};
use crate::{Error, Watch, rt, watch::dedup};

pub(super) const BLUEZ: &str = "org.bluez";
pub(super) const DEVICE: &str = "org.bluez.Device1";
const ADAPTER: &str = "org.bluez.Adapter1";
const BATTERY: &str = "org.bluez.Battery1";

pub(super) type Managed = HashMap<OwnedObjectPath, HashMap<String, Props>>;

/// The model from BlueZ's object tree.
pub(crate) fn from_managed(objects: &Managed) -> Model {
    let mut paths: Vec<&OwnedObjectPath> = objects.keys().collect();
    paths.sort_by_key(|p| p.as_str().to_owned());
    let mut m = Model { available: true, ..Model::default() };
    let mut adapter_path = None;
    for p in &paths {
        if let Some(a) = objects[*p].get(ADAPTER) {
            m.adapter = Some(Adapter {
                name: p_str(a, "Alias").or_else(|| p_str(a, "Name")).unwrap_or_default(),
                powered: p_bool(a, "Powered").unwrap_or(false),
                discovering: p_bool(a, "Discovering").unwrap_or(false),
                blocked: p_str(a, "PowerState").as_deref() == Some("off-blocked"),
                discoverable: p_bool(a, "Discoverable").unwrap_or(false),
            });
            adapter_path = Some(p.as_str().to_owned());
            break;
        }
    }
    let discovering = m.adapter.as_ref().is_some_and(|a| a.discovering);
    for p in &paths {
        let ifaces = &objects[*p];
        let Some(d) = ifaces.get(DEVICE) else { continue };
        if let Some(a) = &adapter_path
            && !p.as_str().starts_with(a.as_str())
        {
            continue; // a second adapter's devices
        }
        let address = p_str(d, "Address").unwrap_or_default();
        let icon = p_str(d, "Icon").unwrap_or_default();
        let device = Device {
            name: p_str(d, "Alias").or_else(|| p_str(d, "Name")).unwrap_or_else(|| address.clone()),
            kind: DeviceKind::from_bluez(&icon, p_i64(d, "Class").map(|c| c as u32)),
            icon,
            paired: p_bool(d, "Paired").unwrap_or(false) || p_bool(d, "Bonded").unwrap_or(false),
            trusted: p_bool(d, "Trusted").unwrap_or(false),
            connected: p_bool(d, "Connected").unwrap_or(false),
            battery: ifaces.get(BATTERY).and_then(|b| p_i64(b, "Percentage")).map(|n| n.clamp(0, 100) as u8),
            address,
        };
        if device.paired || device.connected {
            m.devices.push(device);
        } else if discovering {
            m.nearby.push(device);
        }
    }
    m.devices
        .sort_by(|a, b| b.connected.cmp(&a.connected).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    // named devices first: an address alone is not much to choose by
    m.nearby.sort_by(|a, b| (a.name == a.address).cmp(&(b.name == b.address)).then_with(|| a.name.cmp(&b.name)));
    m
}

pub(super) async fn managed(conn: &Connection) -> Option<Managed> {
    conn.call_method(Some(BLUEZ), "/", Some(OBJECT_MANAGER), "GetManagedObjects", &())
        .await
        .ok()?
        .body()
        .deserialize::<Managed>()
        .ok()
}

/// Signals that change nothing the model shows.
fn worth_a_read(m: &zbus::Message) -> bool {
    let (iface, member) = bus::member(m);
    if iface != PROPS || member != "PropertiesChanged" {
        return true;
    }
    let Ok((changed_iface, changed, invalidated)) = m.body().deserialize::<(String, Props, Vec<String>)>() else {
        return true;
    };
    if changed_iface.starts_with("org.bluez.Media") {
        return false;
    }
    const NOISE: &[&str] = &[
        "RSSI",
        "TxPower",
        "ManufacturerData",
        "ServiceData",
        "AdvertisingFlags",
        "AdvertisingData",
        "ServicesResolved",
        "UUIDs",
        "WakeAllowed",
        "Sets",
    ];
    !(changed_iface == DEVICE
        && invalidated.iter().all(|k| NOISE.contains(&k.as_str()))
        && changed.keys().all(|k| NOISE.contains(&k.as_str())))
}

/// Watch Bluetooth on the system bus: the whole model now and on every change.
pub fn watch(emit: impl Fn(Model) + Send + Sync + 'static) -> Watch {
    watch_on(Bus::System, emit)
}

/// [`watch`] on another bus (tests: a private one).
pub fn watch_on(bus: Bus, emit: impl Fn(Model) + Send + Sync + 'static) -> Watch {
    let rules = vec![
        signal_rule(BLUEZ, PROPS, Some("PropertiesChanged"), None),
        signal_rule(BLUEZ, OBJECT_MANAGER, None, None),
        owner_rule(BLUEZ),
    ];
    crate::watch_dbus_filtered(
        "bluetooth",
        bus,
        rules,
        Duration::from_millis(80),
        dedup(emit),
        worth_a_read,
        async |conn| managed(conn).await.map(|o| from_managed(&o)).unwrap_or_default(),
    )
}

// ---- actions -------------------------------------------------------------

/// A zbus error with BlueZ's name in words.
pub(super) fn bluez_error(e: zbus::Error) -> Error {
    match &e {
        zbus::Error::MethodError(name, message, _) => {
            let n = name.as_str();
            if n.ends_with(".ServiceUnknown") || n.ends_with(".NameHasNoOwner") {
                return Error::unavailable("Bluetooth is not running");
            }
            Error::failed(n, friendly(n, message.as_deref().unwrap_or("")))
        }
        _ => e.into(),
    }
}

async fn adapter_path(conn: &Connection) -> Result<String, Error> {
    let objects = managed(conn).await.ok_or_else(|| Error::unavailable("Bluetooth is not running"))?;
    let mut paths: Vec<&OwnedObjectPath> =
        objects.iter().filter(|(_, i)| i.contains_key(ADAPTER)).map(|(p, _)| p).collect();
    paths.sort_by_key(|p| p.as_str().to_owned());
    paths.first().map(|p| p.to_string()).ok_or_else(|| Error::unavailable("No Bluetooth adapter"))
}

pub(super) async fn device_path(conn: &Connection, address: &str) -> Result<String, Error> {
    let objects = managed(conn).await.ok_or_else(|| Error::unavailable("Bluetooth is not running"))?;
    let want = address.to_uppercase();
    objects
        .iter()
        .find(|(_, i)| i.get(DEVICE).and_then(|d| p_str(d, "Address")).is_some_and(|a| a.to_uppercase() == want))
        .map(|(p, _)| p.to_string())
        .ok_or_else(|| Error::invalid("The device is gone — search again"))
}

async fn device_call(conn: &Connection, path: &str, method: &str) -> Result<(), Error> {
    conn.call_method(Some(BLUEZ), path, Some(DEVICE), method, &()).await.map(|_| ()).map_err(bluez_error)
}

async fn trust(conn: &Connection, path: &str) {
    let _ = bus::set_prop(conn, BLUEZ, path, DEVICE, "Trusted", Value::Bool(true)).await;
}

async fn connect_path(conn: &Connection, path: &str) -> Result<(), Error> {
    trust(conn, path).await;
    match device_call(conn, path, "Connect").await {
        Err(Error::Failed { name, .. }) if name == "org.bluez.Error.AlreadyConnected" => Ok(()),
        r => r,
    }
}

/// Pairs with a device, trusts it, then connects (BtAgent's three steps; a
/// question on the way goes to the pairing agent). Up to three minutes.
pub fn pair(bus: &Bus, address: &str) -> Result<(), Error> {
    bus::call_timeout(bus, Duration::from_secs(180), async |conn| {
        let path = device_path(&conn, address).await?;
        match device_call(&conn, &path, "Pair").await {
            Ok(()) => {}
            Err(Error::Failed { name, .. }) if name == "org.bluez.Error.AlreadyExists" => {}
            Err(e) => return Err(e),
        }
        connect_path(&conn, &path).await
    })
}

/// Connects a paired device (trusting it first, so it may reconnect).
pub fn connect(bus: &Bus, address: &str) -> Result<(), Error> {
    bus::call_timeout(bus, Duration::from_secs(60), async |conn| {
        let path = device_path(&conn, address).await?;
        connect_path(&conn, &path).await
    })
}

/// Disconnects a device.
pub fn disconnect(bus: &Bus, address: &str) -> Result<(), Error> {
    bus::call(bus, async |conn| {
        let path = device_path(&conn, address).await?;
        device_call(&conn, &path, "Disconnect").await
    })
}

/// Stops a pairing in flight.
pub fn cancel_pairing(bus: &Bus, address: &str) -> Result<(), Error> {
    bus::call(bus, async |conn| {
        let path = device_path(&conn, address).await?;
        device_call(&conn, &path, "CancelPairing").await
    })
}

/// Forgets a device (BlueZ removes its pairing).
pub fn forget(bus: &Bus, address: &str) -> Result<(), Error> {
    bus::call(bus, async |conn| {
        let path = device_path(&conn, address).await?;
        let adapter = adapter_path(&conn).await?;
        let device = OwnedObjectPath::try_from(path).map_err(|e| Error::invalid(e.to_string()))?;
        conn.call_method(Some(BLUEZ), adapter.as_str(), Some(ADAPTER), "RemoveDevice", &(device,))
            .await
            .map(|_| ())
            .map_err(bluez_error)
    })
}

/// Turns the adapter on or off.
pub fn set_powered(bus: &Bus, on: bool) -> Result<(), Error> {
    bus::call(bus, async |conn| {
        let adapter = adapter_path(&conn).await?;
        bus::set_prop(&conn, BLUEZ, &adapter, ADAPTER, "Powered", Value::Bool(on)).await
    })
}

/// Looking for devices, for as long as this lives: BlueZ stops a client's
/// discovery when the client's connection goes, so the guard keeps one open.
#[derive(Debug)]
pub struct Discovery {
    _watch: Watch,
}

/// Starts looking for devices; found ones show in [`Model::nearby`].
pub fn discover(bus: &Bus) -> Result<Discovery, Error> {
    let (tx, rx) = std::sync::mpsc::channel();
    let bus = bus.clone();
    let watch = rt::spawn("bluetooth-discovery", move |stop| {
        rt::block_on(&stop, async {
            let conn = match bus::connect(&bus).await {
                Ok(c) => c,
                Err(e) => {
                    let _ = tx.send(Err(Error::from(e)));
                    return;
                }
            };
            bus::drive(&conn, async {
                let started = async {
                    let adapter = adapter_path(&conn).await?;
                    conn.call_method(Some(BLUEZ), adapter.as_str(), Some(ADAPTER), "StartDiscovery", &())
                        .await
                        .map_err(bluez_error)?;
                    Ok::<_, Error>(adapter)
                }
                .await;
                let adapter = match started {
                    Ok(a) => a,
                    Err(e) => {
                        let _ = tx.send(Err(e));
                        return;
                    }
                };
                let _ = tx.send(Ok(()));
                stop.wait().await;
                let _ = conn.call_method(Some(BLUEZ), adapter.as_str(), Some(ADAPTER), "StopDiscovery", &()).await;
            })
            .await
        });
    });
    match rx.recv_timeout(Duration::from_secs(30)) {
        Ok(Ok(())) => Ok(Discovery { _watch: watch }),
        Ok(Err(e)) => Err(e),
        Err(_) => Err(Error::unavailable("Bluetooth did not answer")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bus::props;

    fn obj(path: &str, ifaces: Vec<(&str, Props)>) -> (OwnedObjectPath, HashMap<String, Props>) {
        (OwnedObjectPath::try_from(path).unwrap(), ifaces.into_iter().map(|(n, p)| (n.to_owned(), p)).collect())
    }

    #[test]
    fn devices_batteries_and_nearby() {
        let adapter = |discovering: bool| {
            obj(
                "/org/bluez/hci0",
                vec![(
                    ADAPTER,
                    props(vec![
                        ("Alias", Value::from("ewe")),
                        ("Powered", Value::Bool(true)),
                        ("Discovering", Value::Bool(discovering)),
                        ("PowerState", Value::from("on")),
                    ]),
                )],
            )
        };
        let dev = |path: &str, name: &str, addr: &str, paired: bool, connected: bool| {
            obj(
                path,
                vec![(
                    DEVICE,
                    props(vec![
                        ("Alias", Value::from(name.to_owned())),
                        ("Address", Value::from(addr.to_owned())),
                        ("Icon", Value::from("audio-headphones")),
                        ("Paired", Value::Bool(paired)),
                        ("Connected", Value::Bool(connected)),
                    ]),
                )],
            )
        };
        let mut objects: Managed = [
            adapter(false),
            dev("/org/bluez/hci0/dev_A", "Zed buds", "AA", true, false),
            dev("/org/bluez/hci0/dev_B", "alpha", "BB", true, true),
            dev("/org/bluez/hci0/dev_C", "CC", "CC", false, false),
        ]
        .into_iter()
        .collect();
        objects
            .get_mut(&OwnedObjectPath::try_from("/org/bluez/hci0/dev_B").unwrap())
            .unwrap()
            .insert(BATTERY.into(), props(vec![("Percentage", Value::U8(73))]));
        let m = from_managed(&objects);
        assert!(m.bar_shown() && m.bar_filled());
        let names: Vec<(&str, bool, Option<u8>)> =
            m.devices.iter().map(|d| (d.name.as_str(), d.connected, d.battery)).collect();
        assert_eq!(names, [("alpha", true, Some(73)), ("Zed buds", false, None)]);
        assert_eq!(m.devices[0].kind, DeviceKind::Headphones);
        assert!(m.nearby.is_empty(), "nothing nearby unless looking");
        objects.insert(adapter(true).0, adapter(true).1);
        assert_eq!(from_managed(&objects).nearby.iter().map(|d| d.address.as_str()).collect::<Vec<_>>(), ["CC"]);
    }

    #[test]
    fn no_adapter_is_available_but_empty() {
        let m = from_managed(&Managed::new());
        assert!(m.available && m.adapter.is_none() && !m.bar_shown());
    }
}
