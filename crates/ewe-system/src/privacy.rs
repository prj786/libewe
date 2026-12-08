//! Privacy: which apps are using the microphone, a camera, or the screen.
//!
//! The same PipeWire graph as [`crate::sound`]. An app is "using" a device
//! while a stream node of the app is linked to it and the link is ACTIVE —
//! PipeWire reports link states (Quickshell never did, so ewe's QML bar took
//! a link's existence as the signal); a paused, negotiating or failed link
//! is not in use. A sink's monitor (recording what plays) is not the
//! microphone. The bar shows the microphone in the accent, the way a camera
//! light reads, with the app's name, and one click to [`stop`] it.
//!
//! What PipeWire cannot see: an app that opens `/dev/video*` or an ALSA
//! device itself, or captures the screen without the portal. Those never
//! appear here.

use serde::Serialize;

/// Who is listening, watching or capturing right now.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Model {
    /// PipeWire answered.
    pub available: bool,
    /// Apps with a stream from an audio source that is a microphone (any, not
    /// only the default one; never a sink's monitor).
    pub microphone: Vec<App>,
    /// Apps with a stream from a camera (a `Video/Source` from v4l2 or libcamera).
    pub camera: Vec<App>,
    /// Apps capturing the screen (a portal ScreenCast stream, e.g.
    /// xdg-desktop-portal-hyprland's video sources).
    pub screen: Vec<App>,
}

impl Model {
    /// Anything at all in use.
    pub fn any(&self) -> bool {
        !(self.microphone.is_empty() && self.camera.is_empty() && self.screen.is_empty())
    }
}

/// An app using a device. One entry per app (several streams of one app are one).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct App {
    /// What to call it: `application.name` (else the binary, else the node's name).
    pub name: String,
    /// `application.process.binary`.
    pub binary: Option<String>,
    /// `application.process.id`.
    pub pid: Option<u32>,
    /// `application.icon-name` (or `application.icon_name`).
    pub icon: Option<String>,
    /// The app's stream nodes doing it: what [`stop`] ends.
    pub streams: Vec<u32>,
}

#[cfg(feature = "sound")]
mod backend;
#[cfg(feature = "sound")]
pub use backend::{stop, watch};
