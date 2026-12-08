//! MPRIS over the session bus: the watcher and the player actions.

use std::collections::HashMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use zbus::Connection;
use zbus::zvariant::{ObjectPath, OwnedValue, Value};

use super::{Model, PATH, PREFIX, Player, Status, Tracker};
use crate::bus::{self, Bus, DBUS, Props, get_all, p_bool, p_f64, p_i64, p_str, v_str, v_strings};
use crate::{Error, Watch, watch::dedup};

const ROOT: &str = "org.mpris.MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";

/// Watch the media players on the session bus.
pub fn watch(emit: impl Fn(Model) + Send + Sync + 'static) -> Watch {
    watch_on(Bus::Session, emit)
}

/// [`watch`] on another bus (tests: a private one).
pub fn watch_on(bus: Bus, emit: impl Fn(Model) + Send + Sync + 'static) -> Watch {
    let rules = vec![
        format!("type='signal',interface='{}',member='PropertiesChanged',path='{PATH}'", bus::PROPS),
        format!("type='signal',interface='{PLAYER}',member='Seeked',path='{PATH}'"),
        format!("type='signal',sender='{DBUS}',interface='{DBUS}',member='NameOwnerChanged',arg0namespace='{ROOT}'"),
    ];
    let mut tracker = Tracker::default();
    crate::watch_dbus("mpris", bus, rules, Duration::from_millis(80), dedup(emit), async move |conn| {
        let names: Vec<String> = bus::list_names(conn).await.into_iter().filter(|n| n.starts_with(PREFIX)).collect();
        tracker.retain(&names);
        for name in &names {
            match read_player(conn, name).await {
                Some(p) => tracker.upsert(p),
                None => tracker.remove(name),
            }
        }
        tracker.model()
    })
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// A player's properties (the root's `Identity`, `DesktopEntry`, `CanRaise`
/// and the player's own) → a [`Player`].
pub(crate) fn player_from_props(
    bus_name: &str,
    unique: &str,
    root: Option<&Props>,
    p: &Props,
    read_at_ms: u64,
) -> Player {
    let meta: Props = p
        .get("Metadata")
        .and_then(|v| v.try_clone().ok())
        .and_then(|v| HashMap::<String, OwnedValue>::try_from(v).ok())
        .unwrap_or_default();
    let artist = meta
        .get("xesam:artist")
        .map(|v| {
            let list = v_strings(v);
            if list.is_empty() { v_str(v).unwrap_or_default() } else { list.join(", ") }
        })
        .unwrap_or_default();
    let root_str = |k: &str| root.and_then(|r| p_str(r, k)).unwrap_or_default();
    Player {
        bus_name: bus_name.to_owned(),
        unique: unique.to_owned(),
        identity: Some(root_str("Identity"))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| bus_name.trim_start_matches(PREFIX).to_owned()),
        desktop_entry: root_str("DesktopEntry"),
        status: match p_str(p, "PlaybackStatus").as_deref() {
            Some("Playing") => Status::Playing,
            Some("Paused") => Status::Paused,
            _ => Status::Stopped,
        },
        title: p_str(&meta, "xesam:title").unwrap_or_default(),
        artist,
        album: p_str(&meta, "xesam:album").unwrap_or_default(),
        art_url: p_str(&meta, "mpris:artUrl").unwrap_or_default(),
        track_id: p_str(&meta, "mpris:trackid").unwrap_or_default(),
        length_us: p_i64(&meta, "mpris:length").filter(|l| *l > 0),
        position_us: p_i64(p, "Position"),
        read_at_ms,
        rate: p_f64(p, "Rate").filter(|r| *r > 0.0).unwrap_or(1.0),
        volume: p_f64(p, "Volume"),
        can_play: p_bool(p, "CanPlay").unwrap_or(false),
        can_pause: p_bool(p, "CanPause").unwrap_or(false),
        can_go_next: p_bool(p, "CanGoNext").unwrap_or(false),
        can_go_previous: p_bool(p, "CanGoPrevious").unwrap_or(false),
        can_seek: p_bool(p, "CanSeek").unwrap_or(false),
        can_raise: root.and_then(|r| p_bool(r, "CanRaise")).unwrap_or(false),
    }
}

async fn read_player(conn: &Connection, bus_name: &str) -> Option<Player> {
    let p = get_all(conn, bus_name, PATH, PLAYER).await?;
    let root = get_all(conn, bus_name, PATH, ROOT).await;
    let unique = bus::name_owner(conn, bus_name).await.unwrap_or_default();
    Some(player_from_props(bus_name, &unique, root.as_ref(), &p, now_ms()))
}

fn player_call<B>(bus: &Bus, player: &str, iface: &'static str, method: &'static str, body: B) -> Result<(), Error>
where
    B: serde::Serialize + zbus::zvariant::DynamicType + Send + Sync,
{
    if !player.starts_with(PREFIX) {
        return Err(Error::invalid(format!("{player:?} is not an MPRIS player")));
    }
    bus::call(bus, async |conn| {
        conn.call_method(Some(player), PATH, Some(iface), method, &body).await?;
        Ok(())
    })
}

/// `PlayPause`.
pub fn play_pause(bus: &Bus, player: &str) -> Result<(), Error> {
    player_call(bus, player, PLAYER, "PlayPause", ())
}

/// `Play`.
pub fn play(bus: &Bus, player: &str) -> Result<(), Error> {
    player_call(bus, player, PLAYER, "Play", ())
}

/// `Pause`.
pub fn pause(bus: &Bus, player: &str) -> Result<(), Error> {
    player_call(bus, player, PLAYER, "Pause", ())
}

/// `Stop`.
pub fn stop(bus: &Bus, player: &str) -> Result<(), Error> {
    player_call(bus, player, PLAYER, "Stop", ())
}

/// `Next`.
pub fn next(bus: &Bus, player: &str) -> Result<(), Error> {
    player_call(bus, player, PLAYER, "Next", ())
}

/// `Previous`.
pub fn previous(bus: &Bus, player: &str) -> Result<(), Error> {
    player_call(bus, player, PLAYER, "Previous", ())
}

/// `Seek`: jump by `offset_us` microseconds (negative: back).
pub fn seek(bus: &Bus, player: &str, offset_us: i64) -> Result<(), Error> {
    player_call(bus, player, PLAYER, "Seek", (offset_us,))
}

/// `SetPosition`: to `position_us` in the track `track_id` (the player
/// ignores it when the track has changed meanwhile).
pub fn set_position(bus: &Bus, player: &str, track_id: &str, position_us: i64) -> Result<(), Error> {
    let track =
        ObjectPath::try_from(track_id).map_err(|_| Error::invalid(format!("{track_id:?} is not a track id")))?;
    player_call(bus, player, PLAYER, "SetPosition", (track, position_us))
}

/// The player's own `Volume`, 0.0–1.0.
pub fn set_volume(bus: &Bus, player: &str, volume: f64) -> Result<(), Error> {
    if !player.starts_with(PREFIX) {
        return Err(Error::invalid(format!("{player:?} is not an MPRIS player")));
    }
    let v = volume.clamp(0.0, 1.0);
    bus::call(bus, async |conn| bus::set_prop(&conn, player, PATH, PLAYER, "Volume", Value::F64(v)).await)
}

/// `Raise`: bring the player's window forward.
pub fn raise(bus: &Bus, player: &str) -> Result<(), Error> {
    player_call(bus, player, ROOT, "Raise", ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bus::props;

    #[test]
    fn properties_decode_with_metadata() {
        let mut meta: HashMap<String, Value<'static>> = HashMap::new();
        meta.insert("xesam:title".into(), Value::from("Song"));
        meta.insert("xesam:artist".into(), Value::from(vec!["A", "B"]));
        meta.insert("xesam:album".into(), Value::from("Album"));
        meta.insert("mpris:artUrl".into(), Value::from("file:///a.png"));
        meta.insert("mpris:length".into(), Value::I64(180_000_000));
        meta.insert("mpris:trackid".into(), Value::ObjectPath("/org/x/track/1".try_into().unwrap()));
        let p = props(vec![
            ("PlaybackStatus", Value::from("Playing")),
            ("Metadata", Value::from(zbus::zvariant::Dict::from(meta))),
            ("Position", Value::I64(42_000_000)),
            ("Rate", Value::F64(1.0)),
            ("CanGoNext", Value::Bool(true)),
            ("CanGoPrevious", Value::Bool(false)),
            ("CanPlay", Value::Bool(true)),
            ("CanSeek", Value::Bool(true)),
        ]);
        let root = props(vec![("Identity", Value::from("X Player")), ("DesktopEntry", Value::from("x-player"))]);
        let pl = player_from_props("org.mpris.MediaPlayer2.x", ":1.5", Some(&root), &p, 1000);
        assert_eq!((pl.title.as_str(), pl.artist.as_str(), pl.album.as_str()), ("Song", "A, B", "Album"));
        assert_eq!((pl.identity.as_str(), pl.desktop_entry.as_str()), ("X Player", "x-player"));
        assert_eq!(
            (pl.length_us, pl.position_us, pl.track_id.as_str()),
            (Some(180_000_000), Some(42_000_000), "/org/x/track/1")
        );
        assert!(pl.can_go_next && !pl.can_go_previous && pl.can_play && pl.can_seek);
        assert_eq!(pl.status, Status::Playing);
        // no root interface: the name is the identity
        let bare = player_from_props("org.mpris.MediaPlayer2.mpv", ":1.6", None, &props(vec![]), 0);
        assert_eq!((bare.identity.as_str(), bare.status, bare.rate), ("mpv", Status::Stopped, 1.0));
    }

    #[test]
    fn actions_refuse_names_that_are_not_players() {
        assert!(matches!(
            play_pause(&Bus::Address("unix:path=/nonexistent".into()), "org.evil"),
            Err(Error::Invalid { .. })
        ));
    }
}
