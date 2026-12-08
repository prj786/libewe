//! Sound: where the output goes, how loud, the input, and what plays.
//!
//! From PipeWire's graph: the default sink and source (the `default`
//! metadata's `default.audio.sink` / `.source`), every device to choose
//! from, and the apps playing or recording. The kinds follow ewe's
//! `AudioState.kindOf` exactly: a Bluetooth node's `device.form-factor` /
//! `api.bluez5.profile`, an ALSA node's icon name and nick, the node's names
//! as the last resort (a node that just appeared offers only those). The bar
//! shows the level on the built-in speakers and the DEVICE when the sound
//! goes somewhere else.
//!
//! Two backends fill the same graph: `pw-dump --monitor` (one child process,
//! event-driven; the default) and, with the `pipewire` feature, libpipewire
//! itself through pipewire-rs. One graph source is shared by every sound and
//! privacy watcher in the process.
//!
//! Actions ([`set_volume`], [`set_mute`], [`set_default`], [`move_stream`])
//! go through WirePlumber's own tools (`wpctl`, `pw-metadata`): WirePlumber's
//! mixer is what puts a device's volume on its hardware route. The
//! follow-the-headset policy is a separate actor, [`follow_devices`].

use serde::Serialize;

/// Where the sound goes and what records.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Model {
    /// PipeWire answered. `false`: no graph (no session, no `pw-dump`); the
    /// other fields are then empty.
    pub available: bool,
    /// The default sink; `None` when there is none.
    pub output: Option<Output>,
    /// The default source; `None` when there is none.
    pub input: Option<Input>,
    /// Every output to choose from (the default among them), by name.
    pub outputs: Vec<Output>,
    /// Every input to choose from (never a sink's monitor), by name.
    pub inputs: Vec<Input>,
    /// Apps playing or recording now, by app name.
    pub streams: Vec<Stream>,
}

/// A sink.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Output {
    /// PipeWire's object id: what the actions take. Not stable across restarts.
    pub node: u32,
    /// `node.name`: stable across restarts.
    pub id: String,
    /// What people call it: `node.description`, else the nick, else the name.
    pub name: String,
    /// `node.nick`, the short name ("Speaker", "HP Z27"); empty when the
    /// node has none. See [`Output::label`].
    pub nick: String,
    /// What kind of thing it is.
    pub kind: OutputKind,
    /// 0.0 is silent, 1.0 is 100 %, above 1.0 is over-amplified — the number
    /// `wpctl get-volume` prints (cubic, what people mean by "50 %").
    pub volume: f32,
    /// Muted.
    pub muted: bool,
    /// A Bluetooth device (`device.api = bluez5`).
    pub bluetooth: bool,
}

/// What a sink is, as `AudioState.kindOf` decides it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum OutputKind {
    /// Worn, with a microphone (Bluetooth HFP/HSP, a USB headset).
    Headset,
    /// Worn, no microphone.
    Headphones,
    /// A box that is not built in: USB DAC, HDMI/DisplayPort, a Bluetooth speaker.
    External,
    /// The computer's own speakers.
    Internal,
    /// Not a device: a cast sink, a monitor, a null or effect sink.
    Virtual,
}

impl Output {
    /// The name a device list shows (Quick settings' `audioLabel`): the
    /// nick, else [`Output::name`]. A card publishes one node per port and
    /// every description starts with the card's name ("Core Ultra 200V
    /// Series Processors HD Audio …"), so in a narrow row they all elide to
    /// the same words; the nick tells them apart.
    pub fn label(&self) -> &str {
        if self.nick.is_empty() { &self.name } else { &self.nick }
    }
}

impl Input {
    /// As [`Output::label`].
    pub fn label(&self) -> &str {
        if self.nick.is_empty() { &self.name } else { &self.nick }
    }
}

impl OutputKind {
    /// A device you put on or plug in: the kinds output FOLLOWS.
    pub fn wearable(self) -> bool {
        matches!(self, OutputKind::Headset | OutputKind::Headphones)
    }
}

/// A source.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Input {
    /// PipeWire's object id (the actions take it).
    pub node: u32,
    /// `node.name`.
    pub id: String,
    /// `node.description`, else the nick, else the name.
    pub name: String,
    /// `node.nick`; empty when none. See [`Input::label`].
    pub nick: String,
    /// What kind of microphone.
    pub kind: InputKind,
    /// As [`Output::volume`].
    pub volume: f32,
    /// Muted.
    pub muted: bool,
    /// A Bluetooth device.
    pub bluetooth: bool,
}

/// What a source is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum InputKind {
    /// The computer's own microphone.
    Internal,
    /// A headset's microphone.
    Headset,
    /// A separate microphone (USB, an audio interface).
    External,
    /// Not a device (a monitor, a virtual source).
    Virtual,
}

/// An app's stream.
///
/// What it plays (`media.name`) is not here: browsers name their stream
/// after the page's title and rename it as the title changes (a clock in a
/// player's title renames it every second), and nothing in the shell draws
/// it — in the model, each rename was a new model, an update and a redraw
/// of every surface. A part that shows it should get its own feed, watched
/// only while it is on screen.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Stream {
    /// PipeWire's object id (what [`move_stream`] and the volume actions take).
    pub node: u32,
    /// The app: `application.name`, else the binary, else the node's name.
    pub app: String,
    /// `application.icon-name`, when the app says.
    pub icon: Option<String>,
    /// Playing or recording.
    pub direction: Direction,
    /// The `node.name` of the device it is linked to now.
    pub device: Option<String>,
    /// As [`Output::volume`].
    pub volume: f32,
    /// Muted.
    pub muted: bool,
}

/// Which way a stream goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Direction {
    /// To a sink.
    Playback,
    /// From a source.
    Record,
}

#[cfg(feature = "sound")]
mod actions;
#[cfg(feature = "sound")]
mod backend;
#[cfg(feature = "sound")]
mod follow;
#[cfg(feature = "sound")]
pub(crate) mod graph;
#[cfg(feature = "sound")]
pub(crate) mod hub;
#[cfg(feature = "pipewire")]
mod native;
#[cfg(feature = "sound")]
mod pwdump;

#[cfg(feature = "sound")]
pub(crate) use actions::destroy as actions_destroy;
#[cfg(feature = "sound")]
pub use actions::{Device, move_stream, set_default, set_mute, set_volume};
#[cfg(feature = "sound")]
pub use backend::watch;
#[cfg(feature = "sound")]
pub use follow::follow_devices;
