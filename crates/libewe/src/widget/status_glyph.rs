//! Status glyphs: the indicators in the bar's Quick settings pill (`Bar`
//! card, "Status indicators" and "Badges").
//!
//! Each indicator says, from the card's table, **which glyph**, **which
//! colour** and **the words** a screen reader (and the tooltip) gives it; the
//! shell decides whether it shows (the card: "Each shows only while it
//! applies, always in this order" — [`Indicator::ORDER`] is that order). A
//! count is the solid accent Badge pinned to the glyph's top-right corner,
//! "9+" past nine; a dot marks something new without a number.
//!
//! ```ignore
//! let glyphs = [
//!     Indicator::Notifications { unread: 4 },
//!     Indicator::Wifi { network: Some("home-5G".into()) },
//!     Indicator::Sound { output: SoundOutput::Headphones, level: 64, muted: false },
//!     Indicator::Battery { percent: 18, charging: false },
//! ];
//! row(glyphs.into_iter().map(|i| status_glyph(i).into()))
//! ```

use iced::widget::container;

use crate::Element;
use crate::icon::{IconSize, icon};
use crate::theme::{Text as TextClass, Tone};
use crate::tr;
use crate::widget::badge::{badge_count, badge_dot};

/// Where the sound goes ([`Indicator::Sound`]): it picks the glyph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundOutput {
    /// The computer's own speakers: the level's glyph.
    Speakers,
    /// Headphones.
    Headphones,
    /// A headset (headphones with a microphone).
    Headset,
    /// An external speaker (HDMI, a dock, Bluetooth speakers).
    External,
}

/// The power profile ([`Indicator::PowerProfile`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerProfile {
    /// Power saver: `leaf`.
    Saver,
    /// Balanced: `scale`.
    Balanced,
    /// Performance: `gauge`.
    Performance,
}

/// ewe Sync's state ([`Indicator::Sync`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncState {
    /// Syncing now: `refresh-cw` in `accent-text`.
    Syncing,
    /// Needs the person: `cloud-alert` in `danger`.
    Problem,
    /// Offline: `cloud-off` in `text-muted`.
    Offline,
}

/// One status indicator, with what it needs to say. The variants are the
/// rows of the card's table.
#[derive(Debug, Clone, PartialEq)]
pub enum Indicator {
    /// The network is connecting: `loader-circle` in `accent-text`.
    NetworkBusy,
    /// Sync is doing something or needs attention.
    Sync(SyncState),
    /// Unread notifications: `bell` with a count, `accent-text`.
    Notifications {
        /// How many.
        unread: u32,
    },
    /// An event within the hour: `calendar`.
    Calendar,
    /// Traffic leaves by a cable: `ethernet-port`.
    Wired,
    /// Traffic leaves by Wi-Fi: `wifi` (the network's name in the words).
    Wifi {
        /// The network, when connected.
        network: Option<String>,
    },
    /// Where the sound goes: the output's glyph, `volume-x` when muted
    /// (`text-muted`).
    Sound {
        /// The kind of output.
        output: SoundOutput,
        /// The level, 0–100.
        level: u8,
        /// Muted.
        muted: bool,
    },
    /// An app has the microphone open: `mic` in `accent-text`.
    MicInUse {
        /// The app, when known ("Firefox is using the microphone").
        app: Option<String>,
    },
    /// Bluetooth is on: `bluetooth`, `bluetooth-connected` with a device.
    Bluetooth {
        /// The connected device, if any.
        device: Option<String>,
    },
    /// The power profile.
    PowerProfile(PowerProfile),
    /// The battery: its level's glyph and %, `zap` while charging; `warning`
    /// at 20 % or less, `danger` at 10 % or less.
    Battery {
        /// The charge, 0–100.
        percent: u8,
        /// On the charger.
        charging: bool,
    },
}

impl Indicator {
    /// The order indicators show in, left to right (the card's table, the
    /// shell's own rows; plugins' rows go where the card puts them).
    pub const ORDER: [&'static str; 11] = [
        "network-busy",
        "sync",
        "notifications",
        "calendar",
        "network",
        "network",
        "sound",
        "mic",
        "bluetooth",
        "power",
        "battery",
    ];

    /// The glyph (a Lucide name).
    pub fn glyph(&self) -> &'static str {
        match self {
            Indicator::NetworkBusy => "loader-circle",
            Indicator::Sync(SyncState::Syncing) => "refresh-cw",
            Indicator::Sync(SyncState::Problem) => "cloud-alert",
            Indicator::Sync(SyncState::Offline) => "cloud-off",
            Indicator::Notifications { .. } => "bell",
            Indicator::Calendar => "calendar",
            Indicator::Wired => "ethernet-port",
            Indicator::Wifi { .. } => "wifi",
            Indicator::Sound { muted: true, .. } => "volume-x",
            Indicator::Sound { output: SoundOutput::Headphones, .. } => "headphones",
            Indicator::Sound { output: SoundOutput::Headset, .. } => "headset",
            Indicator::Sound { output: SoundOutput::External, .. } => "speaker",
            // the speakers' level in three steps, as the shell's `AudioState`
            // reads it: silent reads as muted, no wave under 34 %, one under
            // 67 %, two above
            Indicator::Sound { level, .. } if *level == 0 => "volume-x",
            Indicator::Sound { level, .. } if *level < 34 => "volume",
            Indicator::Sound { level, .. } if *level < 67 => "volume-1",
            Indicator::Sound { .. } => "volume-2",
            Indicator::MicInUse { .. } => "mic",
            Indicator::Bluetooth { device: Some(_) } => "bluetooth-connected",
            Indicator::Bluetooth { device: None } => "bluetooth",
            Indicator::PowerProfile(PowerProfile::Saver) => "leaf",
            Indicator::PowerProfile(PowerProfile::Balanced) => "scale",
            Indicator::PowerProfile(PowerProfile::Performance) => "gauge",
            Indicator::Battery { charging: true, .. } => "battery-charging",
            Indicator::Battery { percent, .. } if *percent <= 10 => "battery-warning",
            Indicator::Battery { percent, .. } if *percent <= 35 => "battery-low",
            Indicator::Battery { percent, .. } if *percent <= 75 => "battery-medium",
            Indicator::Battery { .. } => "battery-full",
        }
    }

    /// The colour role the card gives it.
    pub fn ink(&self) -> TextClass {
        match self {
            Indicator::NetworkBusy | Indicator::Notifications { .. } | Indicator::MicInUse { .. } => TextClass::Accent,
            Indicator::Sync(SyncState::Syncing) => TextClass::Accent,
            Indicator::Sync(SyncState::Problem) => TextClass::Tone(Tone::Danger),
            Indicator::Sync(SyncState::Offline) => TextClass::Muted,
            Indicator::Sound { muted: true, .. } => TextClass::Muted,
            Indicator::Battery { percent, charging: false } if *percent <= 10 => TextClass::Tone(Tone::Danger),
            Indicator::Battery { percent, charging: false } if *percent <= 20 => TextClass::Tone(Tone::Warning),
            _ => TextClass::Secondary,
        }
    }

    /// The words: the tooltip and the accessible name ("Battery, 72 percent,
    /// charging").
    pub fn words(&self) -> String {
        match self {
            Indicator::NetworkBusy => tr!("libewe-status-network-busy"),
            Indicator::Sync(SyncState::Syncing) => tr!("libewe-status-sync-busy"),
            Indicator::Sync(SyncState::Problem) => tr!("libewe-status-sync-problem"),
            Indicator::Sync(SyncState::Offline) => tr!("libewe-status-sync-offline"),
            Indicator::Notifications { unread } => tr!("libewe-status-notifications", count = *unread),
            Indicator::Calendar => tr!("libewe-status-calendar"),
            Indicator::Wired => tr!("libewe-status-wired"),
            Indicator::Wifi { network: Some(n) } => tr!("libewe-status-wifi-on", network = n.as_str()),
            Indicator::Wifi { network: None } => tr!("libewe-status-wifi"),
            Indicator::Sound { muted: true, .. } => tr!("libewe-status-sound-muted"),
            Indicator::Sound { level, .. } => tr!("libewe-status-sound", level = *level as u32),
            Indicator::MicInUse { app: Some(a) } => tr!("libewe-status-mic-app", app = a.as_str()),
            Indicator::MicInUse { app: None } => tr!("libewe-status-mic"),
            Indicator::Bluetooth { device: Some(d) } => tr!("libewe-status-bluetooth-on", device = d.as_str()),
            Indicator::Bluetooth { device: None } => tr!("libewe-status-bluetooth"),
            Indicator::PowerProfile(PowerProfile::Saver) => tr!("libewe-status-power-saver"),
            Indicator::PowerProfile(PowerProfile::Balanced) => tr!("libewe-status-power-balanced"),
            Indicator::PowerProfile(PowerProfile::Performance) => tr!("libewe-status-power-performance"),
            Indicator::Battery { percent, charging: true } => {
                tr!("libewe-status-battery-charging", percent = *percent as u32)
            }
            Indicator::Battery { percent, charging: false } => tr!("libewe-status-battery", percent = *percent as u32),
        }
    }

    /// The count on its badge, if it has one.
    fn count(&self) -> Option<u32> {
        match self {
            Indicator::Notifications { unread } if *unread > 0 => Some(*unread),
            _ => None,
        }
    }
}

/// One indicator, drawn. Build with [`status_glyph`].
#[derive(Debug, Clone)]
pub struct StatusGlyph {
    indicator: Indicator,
    size: IconSize,
    dot: bool,
    ink: Option<TextClass>,
}

/// An indicator at the bar's glyph size (`icon-lg`, 20).
pub fn status_glyph(indicator: Indicator) -> StatusGlyph {
    StatusGlyph { indicator, size: IconSize::Lg, dot: false, ink: None }
}

impl StatusGlyph {
    /// The glyph size: `Md` in the small bar, `Lg` (default), `Xl` in the large.
    pub fn size(mut self, size: IconSize) -> Self {
        self.size = size;
        self
    }

    /// A dot: something new, no number (the phone's unread items).
    pub fn dot(mut self, dot: bool) -> Self {
        self.dot = dot;
        self
    }

    /// Another ink than the card's (the pill hands `text-primary` to its
    /// glyphs while it is hovered or open).
    pub fn ink(mut self, ink: TextClass) -> Self {
        self.ink = Some(ink);
        self
    }

    /// The words it says (its tooltip and accessible name).
    pub fn words(&self) -> String {
        self.indicator.words()
    }
}

impl<'a, Message: 'a> From<StatusGlyph> for Element<'a, Message> {
    fn from(g: StatusGlyph) -> Self {
        // the card's colour wins for an indicator that is saying something
        // (accent, danger, warning, muted); a quiet one follows the pill
        let ink = match (g.indicator.ink(), g.ink) {
            (TextClass::Secondary, Some(over)) => over,
            (own, _) => own,
        };
        // set as the shell sets its glyphs: its box is its advance
        let mut body: Element<'a, Message> = icon(g.indicator.glyph()).size(g.size).class(ink).typeset().into();
        if let Indicator::Battery { percent, .. } = g.indicator {
            // the % in the bar's small text (12px, 13px beside an `icon-xl`
            // glyph), tabular numbers, `space-xs` after the glyph
            let s = crate::theme::tokens().size;
            let px = if g.size == IconSize::Xl { s.font_md } else { s.font_s };
            let figure = crate::widget::typeset::typeset(format!("{percent}%")).size(px).tabular().class(ink);
            body = crate::widget::bar::center_row([body, figure.into()], s.space_xs);
        }
        // the bar's badges: on the glyph's corner, the glyph's box grown by
        // what hangs over it
        let px = g.size.px();
        if let Some(n) = g.indicator.count() {
            return crate::widget::bar::bar_badge(body, px, badge_count(n).max(9).tone(Tone::Accent).solid(), false);
        }
        if g.dot {
            return crate::widget::bar::bar_badge(body, px, badge_dot(Tone::Accent), false);
        }
        container(body).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_battery_warns_and_alarms_as_the_card_says() {
        let b = |percent, charging| Indicator::Battery { percent, charging };
        assert_eq!(b(72, false).ink(), TextClass::Secondary);
        assert_eq!(b(20, false).ink(), TextClass::Tone(Tone::Warning));
        assert_eq!(b(10, false).ink(), TextClass::Tone(Tone::Danger));
        assert_eq!(b(5, true).ink(), TextClass::Secondary);
        assert_eq!(b(5, true).glyph(), "battery-charging");
        assert_eq!(b(90, false).glyph(), "battery-full");
    }

    #[test]
    fn sound_follows_the_output_and_mute() {
        let s = |output, level, muted| Indicator::Sound { output, level, muted };
        // three steps (the shell's `AudioState`): none under 34 %, one under 67 %, two above
        assert_eq!(s(SoundOutput::Speakers, 80, false).glyph(), "volume-2");
        assert_eq!(s(SoundOutput::Speakers, 64, false).glyph(), "volume-1");
        assert_eq!(s(SoundOutput::Speakers, 20, false).glyph(), "volume");
        assert_eq!(s(SoundOutput::Speakers, 0, false).glyph(), "volume-x", "silent reads as muted");
        assert_eq!(s(SoundOutput::Headset, 64, false).glyph(), "headset");
        assert_eq!(s(SoundOutput::Headphones, 64, true).glyph(), "volume-x");
        assert_eq!(s(SoundOutput::Headphones, 64, true).ink(), TextClass::Muted);
    }

    #[test]
    fn every_glyph_is_in_the_icon_font() {
        let all = [
            Indicator::NetworkBusy,
            Indicator::Sync(SyncState::Syncing),
            Indicator::Sync(SyncState::Problem),
            Indicator::Sync(SyncState::Offline),
            Indicator::Notifications { unread: 3 },
            Indicator::Calendar,
            Indicator::Wired,
            Indicator::Wifi { network: None },
            Indicator::Sound { output: SoundOutput::External, level: 50, muted: false },
            Indicator::Sound { output: SoundOutput::Speakers, level: 0, muted: false },
            Indicator::MicInUse { app: None },
            Indicator::Bluetooth { device: Some("Buds".into()) },
            Indicator::PowerProfile(PowerProfile::Saver),
            Indicator::PowerProfile(PowerProfile::Balanced),
            Indicator::PowerProfile(PowerProfile::Performance),
            Indicator::Battery { percent: 8, charging: false },
            Indicator::Battery { percent: 30, charging: false },
            Indicator::Battery { percent: 60, charging: false },
        ];
        for i in all {
            assert!(crate::icon::exists(i.glyph()), "{} is not in Lucide", i.glyph());
            assert!(!i.words().is_empty());
        }
    }
}
