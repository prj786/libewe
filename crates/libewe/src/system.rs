//! What the desktop is doing (feature `system`): `ewe-system`'s models — sound,
//! privacy, the network, Bluetooth, power, the session, the tray, media
//! players, notifications, Hyprland, ewe sharing, SSH, ewe Sync, game mode,
//! the input method, updates — and, in [`subscribe`], each one as an iced
//! subscription.
//!
//! ```ignore
//! fn subscription(&self) -> Subscription<Message> {
//!     Subscription::batch([
//!         ewe::system::subscribe::network().map(Message::Network),
//!         ewe::system::subscribe::power().map(Message::Power),
//!     ])
//! }
//! ```
//!
//! A subscription starts its watcher when it first appears in
//! `subscription()` and stops it (thread, connection, child process) when it
//! no longer does: watch only what is on screen. Every watcher is read-only;
//! the actions (`network::set_wifi_enabled`, `bluetooth::connect` …) are
//! blocking functions — run them with [`crate::desktop::blocking`].

pub use ewe_system::*;

/// Each model as a subscription: the whole model at once, then again on
/// every change.
pub mod subscribe {
    use iced::Subscription;
    use iced::futures::{SinkExt, Stream};

    use ewe_system::Watch;

    /// A watcher's models as a stream; dropping the stream stops it.
    fn follow<M: Send + 'static>(
        start: impl FnOnce(Box<dyn Fn(M) + Send + Sync>) -> Watch + Send + 'static,
    ) -> impl Stream<Item = M> {
        iced::stream::channel(8, async move |mut out: iced::futures::channel::mpsc::Sender<M>| {
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            let watch = start(Box::new(move |m| {
                let _ = tx.send(m);
            }));
            while let Some(m) = rx.recv().await {
                if out.send(m).await.is_err() {
                    break;
                }
            }
            drop(watch);
        })
    }

    macro_rules! subscriptions {
        ($($(#[$doc:meta])* $name:ident: $model:ty = $watch:path;)*) => {
            $(
                $(#[$doc])*
                pub fn $name() -> Subscription<$model> {
                    fn stream() -> impl Stream<Item = $model> {
                        follow(|e| $watch(e))
                    }
                    Subscription::run(stream)
                }
            )*
        };
    }

    subscriptions! {
        /// Where the sound goes, how loud, the input.
        sound: ewe_system::sound::Model = ewe_system::sound::watch;
        /// Which apps use the microphone, a camera, the screen.
        privacy: ewe_system::privacy::Model = ewe_system::privacy::watch;
        /// The link that carries traffic, Wi-Fi, the cables, VPNs.
        network: ewe_system::network::Model = ewe_system::network::watch;
        /// The adapter and the devices, with their batteries.
        bluetooth: ewe_system::bluetooth::Model = ewe_system::bluetooth::watch;
        /// The battery, the charger, the power profile.
        power: ewe_system::power::Model = ewe_system::power::watch;
        /// The lid, the lock hint, sleep, the inhibitors.
        session: ewe_system::session::Model = ewe_system::session::watch;
        /// logind's requests: lock now, unlock, sleep, shutdown.
        session_events: ewe_system::session::Event = ewe_system::session::events;
        /// The tray's items, read from whoever is the watcher (never one ourselves).
        tray: ewe_system::tray::Model = ewe_system::tray::watch;
        /// Every media player and the active one.
        mpris: ewe_system::mpris::Model = ewe_system::mpris::watch;
        /// KDE Connect's phones (never starts kdeconnectd).
        kdeconnect: ewe_system::kdeconnect::Model = ewe_system::kdeconnect::watch;
        /// The notifications passing by, observed (never the server).
        notifications: ewe_system::notifications::Model = ewe_system::notifications::observe;
        /// Hyprland's monitors, workspaces and the active window.
        hyprland: ewe_system::hyprland::Model = ewe_system::hyprland::watch;
        /// ewe sharing: shared or not, and who is connected.
        sharing: ewe_system::sharing::Model = ewe_system::sharing::watch;
        /// SSH sessions and tunnels out of this computer.
        ssh: ewe_system::ssh::Model = ewe_system::ssh::watch;
        /// ewe Sync's state.
        sync: ewe_system::sync::Model = ewe_system::sync::watch;
        /// Game mode.
        game: ewe_system::game::Model = ewe_system::game::watch;
        /// The input method (fcitx5).
        ime: ewe_system::ime::Model = ewe_system::ime::watch;
        /// Updates waiting, and pacman busy.
        updates: ewe_system::updates::Model = ewe_system::updates::watch;
    }
}
