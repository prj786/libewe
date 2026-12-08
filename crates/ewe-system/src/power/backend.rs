//! UPower's display device and power-profiles-daemon over the system bus.
//!
//! Only the two UPower objects the model reads are subscribed (the display
//! device and UPower itself): every other device (the raw battery, a mouse,
//! a headset) reports on its own and would wake us for nothing — the display
//! device already follows the battery (ewe-services, WP-S idle wakeups).
//! power-profiles-daemon answers on `net.hadess.PowerProfiles` or its newer
//! name `org.freedesktop.UPower.PowerProfiles` (tuned-ppd speaks both).

use std::time::Duration;

use zbus::Connection;
use zbus::zvariant::{OwnedValue, Value};

use super::{Battery, ChargeState, Model, Profile};
use crate::bus::{self, Bus, PROPS, Props, get_all, owner_rule, p_bool, p_f64, p_i64, p_str, signal_rule};
use crate::{Error, Watch, watch::dedup};

const UPOWER: &str = "org.freedesktop.UPower";
const UPOWER_PATH: &str = "/org/freedesktop/UPower";
const DISPLAY: &str = "/org/freedesktop/UPower/devices/DisplayDevice";
const PPD: [(&str, &str); 2] = [
    ("net.hadess.PowerProfiles", "/net/hadess/PowerProfiles"),
    ("org.freedesktop.UPower.PowerProfiles", "/org/freedesktop/UPower/PowerProfiles"),
];

/// Watch power on the system bus: the whole model now and on every change.
pub fn watch(emit: impl Fn(Model) + Send + Sync + 'static) -> Watch {
    watch_on(Bus::System, emit)
}

/// [`watch`] on another bus (tests: a private one).
pub fn watch_on(bus: Bus, emit: impl Fn(Model) + Send + Sync + 'static) -> Watch {
    let changed = |path: &str| signal_rule(UPOWER, PROPS, Some("PropertiesChanged"), Some(path));
    let mut rules = vec![changed(DISPLAY), changed(UPOWER_PATH), owner_rule(UPOWER)];
    for (name, path) in PPD {
        rules.push(signal_rule(name, PROPS, Some("PropertiesChanged"), Some(path)));
        rules.push(owner_rule(name));
    }
    crate::watch_dbus("power", bus, rules, Duration::from_millis(50), dedup(emit), async |conn| read(conn).await.0)
}

/// The model and the profile daemon's name (`None` when none runs).
async fn read(conn: &Connection) -> (Model, Option<(&'static str, &'static str)>) {
    let display = get_all(conn, UPOWER, DISPLAY, "org.freedesktop.UPower.Device").await;
    let root = get_all(conn, UPOWER, UPOWER_PATH, UPOWER).await;
    for (name, path) in PPD {
        if let Some(p) = get_all(conn, name, path, name).await
            && p_str(&p, "ActiveProfile").is_some()
        {
            return (build(display.as_ref(), root.as_ref(), Some(&p)), Some((name, path)));
        }
    }
    (build(display.as_ref(), root.as_ref(), None), None)
}

/// The model from the three property sets, each `None` when its daemon is
/// not there.
pub(crate) fn build(display: Option<&Props>, upower: Option<&Props>, ppd: Option<&Props>) -> Model {
    let mut m = Model { on_ac: true, ..Model::default() };
    if let Some(root) = upower {
        m.available = true;
        m.on_ac = !p_bool(root, "OnBattery").unwrap_or(false);
    }
    if let Some(d) = display {
        m.available = true;
        if p_bool(d, "IsPresent").unwrap_or(false) {
            let state = match p_i64(d, "State").unwrap_or(0) {
                1 => ChargeState::Charging,
                2 | 3 => ChargeState::Discharging,
                4 => ChargeState::Full,
                // pending charge: on a charger that holds the charge (a limit)
                5 | 6 => ChargeState::NotCharging,
                _ => ChargeState::Unknown,
            };
            let time_left = match state {
                ChargeState::Charging => p_i64(d, "TimeToFull"),
                ChargeState::Discharging => p_i64(d, "TimeToEmpty"),
                _ => None,
            };
            m.battery = Some(Battery {
                percent: p_f64(d, "Percentage").unwrap_or(0.0).clamp(0.0, 100.0) as f32,
                state,
                time_left: time_left.filter(|s| *s > 0).map(|s| s as u64),
                // UPower's WarningLevel: 3 low, 4 critical, 5 action
                low: p_i64(d, "WarningLevel").unwrap_or(0) >= 3,
            });
        }
    }
    if let Some(p) = ppd {
        m.profile = p_str(p, "ActiveProfile").as_deref().and_then(Profile::from_name);
        m.profiles = profile_names(p.get("Profiles"));
    }
    m
}

/// `Profiles` is `aa{sv}`, each with a `Profile` string; the three standard
/// ones when the daemon doesn't list them.
fn profile_names(value: Option<&OwnedValue>) -> Vec<Profile> {
    let listed: Vec<Profile> = match value.map(|v| &**v) {
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|e| match e {
                Value::Dict(d) => d.get::<&str, Value<'_>>(&"Profile").ok().flatten().and_then(|v| bus::v_str(&v)),
                _ => None,
            })
            .filter_map(|n| Profile::from_name(&n))
            .collect(),
        _ => Vec::new(),
    };
    if listed.is_empty() { vec![Profile::PowerSaver, Profile::Balanced, Profile::Performance] } else { listed }
}

/// Switches the power profile (power-profiles-daemon's `ActiveProfile`).
pub fn set_profile(bus: &Bus, profile: Profile) -> Result<(), Error> {
    bus::call(bus, async |conn| {
        let (_, daemon) = read(&conn).await;
        let Some((name, path)) = daemon else { return Err(Error::unavailable("no power profile daemon")) };
        bus::set_prop(&conn, name, path, name, "ActiveProfile", Value::from(profile.name())).await
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bus::props;

    #[test]
    fn battery_discharging_and_low() {
        let d = props(vec![
            ("IsPresent", Value::Bool(true)),
            ("Percentage", Value::F64(8.0)),
            ("State", Value::U32(2)),
            ("TimeToEmpty", Value::I64(1200)),
            ("TimeToFull", Value::I64(0)),
            ("WarningLevel", Value::U32(3)),
        ]);
        let root = props(vec![("OnBattery", Value::Bool(true))]);
        let ppd = props(vec![("ActiveProfile", Value::from("power-saver"))]);
        let m = build(Some(&d), Some(&root), Some(&ppd));
        assert!(m.available && !m.on_ac);
        assert_eq!(
            m.battery,
            Some(Battery { percent: 8.0, state: ChargeState::Discharging, time_left: Some(1200), low: true })
        );
        assert_eq!(m.profile, Some(Profile::PowerSaver));
        assert_eq!(m.profiles, [Profile::PowerSaver, Profile::Balanced, Profile::Performance]);
    }

    #[test]
    fn charging_full_and_a_charge_limit() {
        let state = |n: u32| {
            let d = props(vec![
                ("IsPresent", Value::Bool(true)),
                ("Percentage", Value::F64(80.0)),
                ("State", Value::U32(n)),
                ("TimeToFull", Value::I64(600)),
            ]);
            build(Some(&d), Some(&props(vec![("OnBattery", Value::Bool(false))])), None).battery.unwrap()
        };
        assert_eq!((state(1).state, state(1).time_left), (ChargeState::Charging, Some(600)));
        assert_eq!((state(4).state, state(4).time_left), (ChargeState::Full, None));
        assert_eq!(state(5).state, ChargeState::NotCharging);
    }

    #[test]
    fn a_desktop_has_no_battery_and_no_daemon_means_unavailable() {
        let none = build(None, None, None);
        assert!(!none.available && none.on_ac && none.battery.is_none() && none.profile.is_none());
        let d = props(vec![("IsPresent", Value::Bool(false))]);
        let m = build(Some(&d), Some(&props(vec![("OnBattery", Value::Bool(false))])), None);
        assert!(m.available && m.battery.is_none() && m.on_ac);
    }
}
