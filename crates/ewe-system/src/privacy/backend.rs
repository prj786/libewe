//! The privacy watcher (the sound module's shared graph), and stop.

use super::{App, Model};
use crate::{Error, Watch, watch::dedup};

/// Watch privacy: the whole model now and on every change (see the crate docs).
pub fn watch(emit: impl Fn(Model) + Send + Sync + 'static) -> Watch {
    let emit = dedup(emit);
    crate::sound::hub::subscribe(move |g| emit(g.privacy()))
}

/// Stops an app using the microphone, a camera or the screen: its stream
/// nodes are destroyed, what `pactl kill-source-output` does. The app sees
/// its stream end (a browser drops the call's microphone; OBS shows the
/// source as gone).
///
/// A portal screencast: the app's consumer stream ends, so no more frames
/// reach it; the portal session itself belongs to the app and stays open
/// until the app closes it (the shell cannot close another app's portal
/// session), so Hyprland's screencast indicator may stay until it does.
pub fn stop(app: &App) -> Result<(), Error> {
    if app.streams.is_empty() {
        return Err(Error::invalid("nothing to stop"));
    }
    crate::sound::actions_destroy(&app.streams)
}
