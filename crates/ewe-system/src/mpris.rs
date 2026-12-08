//! Media players through MPRIS (`org.mpris.MediaPlayer2.*` on the session
//! bus): every player, and the one the shell's controls drive — the one that
//! started playing last, else the one that changed last (ewe-services'
//! rule, what the bar's music module and the media plugin show).
//!
//! No polling. Players say when their state changes (`PropertiesChanged`)
//! and when they jump (`Seeked`); `Position` is never signalled while it
//! simply runs, so each [`Player`] carries the position read at
//! [`Player::read_at_ms`] and its `rate`: the UI extrapolates
//! ([`Player::position_now`]).

use serde::Serialize;

/// Every media player, and the active one.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Model {
    /// At least one player is there.
    pub available: bool,
    /// Every player, in the order they appeared.
    pub players: Vec<Player>,
    /// The active player's bus name.
    pub active: Option<String>,
}

impl Model {
    /// The player the shell's controls drive.
    pub fn active_player(&self) -> Option<&Player> {
        let name = self.active.as_deref()?;
        self.players.iter().find(|p| p.bus_name == name)
    }
}

/// `PlaybackStatus`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    /// Playing.
    Playing,
    /// Paused.
    Paused,
    /// Stopped (or not said).
    #[default]
    Stopped,
}

/// One player.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Player {
    /// `org.mpris.MediaPlayer2.<name>`: what the actions take.
    pub bus_name: String,
    /// Its unique name (`:1.42`).
    pub unique: String,
    /// `Identity` ("Firefox", "mpv").
    pub identity: String,
    /// `DesktopEntry`: its desktop id, for the app's icon.
    pub desktop_entry: String,
    /// `PlaybackStatus`.
    pub status: Status,
    /// `xesam:title`.
    pub title: String,
    /// `xesam:artist`, joined with ", ".
    pub artist: String,
    /// `xesam:album`.
    pub album: String,
    /// `mpris:artUrl`.
    pub art_url: String,
    /// `mpris:trackid` (what `set_position` needs).
    pub track_id: String,
    /// `mpris:length` in microseconds, when known.
    pub length_us: Option<i64>,
    /// `Position` in microseconds at `read_at_ms`, when the player says.
    pub position_us: Option<i64>,
    /// Unix milliseconds when `position_us` was read.
    pub read_at_ms: u64,
    /// `Rate` (1.0 is normal speed).
    pub rate: f64,
    /// `Volume`, 0.0–1.0, when the player has one.
    pub volume: Option<f64>,
    /// `CanPlay`.
    pub can_play: bool,
    /// `CanPause`.
    pub can_pause: bool,
    /// `CanGoNext`.
    pub can_go_next: bool,
    /// `CanGoPrevious`.
    pub can_go_previous: bool,
    /// `CanSeek`.
    pub can_seek: bool,
    /// `CanRaise` (on the root interface): its window can be brought forward.
    pub can_raise: bool,
}

impl Player {
    /// Where playback is at `now_ms` (unix milliseconds), extrapolated from
    /// the last read while playing; clamped to the length.
    pub fn position_now(&self, now_ms: u64) -> Option<i64> {
        let at = self.position_us?;
        let moved = if self.status == Status::Playing {
            (now_ms.saturating_sub(self.read_at_ms) as f64 * 1000.0 * self.rate) as i64
        } else {
            0
        };
        let p = at.saturating_add(moved).max(0);
        Some(match self.length_us {
            Some(len) if len > 0 => p.min(len),
            _ => p,
        })
    }

    /// The same player and track, apart from where it is.
    fn same_but_position(&self, other: &Player) -> bool {
        let strip = |p: &Player| Player { position_us: None, read_at_ms: 0, ..p.clone() };
        strip(self) == strip(other)
    }
}

/// Which player is "the" player, as players come, change and go.
#[derive(Default)]
pub struct Tracker {
    /// player, last change, last start of playing
    players: Vec<(Player, u64, u64)>,
    clock: u64,
}

impl Tracker {
    /// A player's newest state.
    pub fn upsert(&mut self, p: Player) {
        self.clock += 1;
        let now = self.clock;
        match self.players.iter_mut().find(|(o, _, _)| o.bus_name == p.bus_name) {
            Some((old, changed, started)) => {
                if old.status != Status::Playing && p.status == Status::Playing {
                    *started = now;
                }
                if !old.same_but_position(&p) {
                    *changed = now;
                }
                *old = p;
            }
            None => {
                let started = if p.status == Status::Playing { now } else { 0 };
                self.players.push((p, now, started));
            }
        }
    }

    /// A player that left.
    pub fn remove(&mut self, bus_name: &str) {
        self.players.retain(|(p, _, _)| p.bus_name != bus_name);
    }

    /// Only these players are left.
    pub fn retain(&mut self, names: &[String]) {
        self.players.retain(|(p, _, _)| names.contains(&p.bus_name));
    }

    /// The playing player that started last, else the one that changed last.
    pub fn active(&self) -> Option<&Player> {
        let playing =
            self.players.iter().filter(|(p, _, _)| p.status == Status::Playing).max_by_key(|(_, _, started)| *started);
        playing.or_else(|| self.players.iter().max_by_key(|(_, changed, _)| *changed)).map(|(p, _, _)| p)
    }

    /// The model.
    pub fn model(&self) -> Model {
        Model {
            available: !self.players.is_empty(),
            players: self.players.iter().map(|(p, _, _)| p.clone()).collect(),
            active: self.active().map(|p| p.bus_name.clone()),
        }
    }
}

/// The prefix of every player's bus name.
pub const PREFIX: &str = "org.mpris.MediaPlayer2.";
/// Every player's object path.
pub const PATH: &str = "/org/mpris/MediaPlayer2";

#[cfg(feature = "mpris")]
mod backend;
#[cfg(feature = "mpris")]
pub use backend::{
    next, pause, play, play_pause, previous, raise, seek, set_position, set_volume, stop, watch, watch_on,
};

#[cfg(test)]
mod tests {
    use super::*;

    fn player(name: &str, status: Status, title: &str) -> Player {
        Player { bus_name: name.into(), status, title: title.into(), rate: 1.0, ..Default::default() }
    }

    #[test]
    fn the_most_recently_active_player_wins() {
        let mut t = Tracker::default();
        assert!(!t.model().available);
        t.upsert(player("a", Status::Paused, "song a"));
        assert_eq!(t.model().active.as_deref(), Some("a"));
        t.upsert(player("bb", Status::Paused, "song b"));
        assert_eq!(t.model().active.as_deref(), Some("bb"), "newest change when nothing plays");
        t.upsert(player("a", Status::Playing, "song a"));
        assert_eq!(t.model().active.as_deref(), Some("a"));
        t.upsert(player("bb", Status::Playing, "song b"));
        assert_eq!(t.model().active.as_deref(), Some("bb"), "the one that started last");
        t.upsert(player("bb", Status::Playing, "song b2"));
        assert_eq!(t.model().active_player().unwrap().title, "song b2");
        t.upsert(player("bb", Status::Paused, "song b2"));
        assert_eq!(t.model().active.as_deref(), Some("a"), "the player that still plays beats the paused one");
        t.remove("a");
        assert_eq!(t.model().active.as_deref(), Some("bb"));
        t.retain(&[]);
        assert!(!t.model().available);
    }

    #[test]
    fn a_position_read_is_not_a_change() {
        let mut t = Tracker::default();
        t.upsert(player("a", Status::Paused, "x"));
        t.upsert(player("b", Status::Paused, "y"));
        // only a's position moved: b stays the last changed
        t.upsert(Player { position_us: Some(5), read_at_ms: 9, ..player("a", Status::Paused, "x") });
        assert_eq!(t.model().active.as_deref(), Some("b"));
    }

    #[test]
    fn the_position_runs_on_while_playing() {
        let p = Player {
            status: Status::Playing,
            position_us: Some(10_000_000),
            read_at_ms: 1_000,
            rate: 1.0,
            length_us: Some(12_000_000),
            ..Default::default()
        };
        assert_eq!(p.position_now(2_500), Some(11_500_000));
        assert_eq!(p.position_now(60_000), Some(12_000_000), "clamped to the length");
        let paused = Player { status: Status::Paused, ..p.clone() };
        assert_eq!(paused.position_now(60_000), Some(10_000_000));
        assert_eq!(Player::default().position_now(5), None);
    }
}
