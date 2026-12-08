//! Typing in other languages: whether an input method engine is on.
//!
//! fcitx5 is on demand in ewe (`bin/ewe-ime` owns it; ewe's `ImeState.qml`).
//! ONE indicator: the bar's keyboard-layout module shows the engine's mark
//! ("拼", "あ", "한") while an engine is on, and fcitx5's own tray icon is
//! hidden. No polling: fcitx5's tray item changes its icon whenever the input
//! method changes (Ctrl+Space, a click, ewe Settings), so this follows the
//! signals of fcitx5's StatusNotifierItem — from whoever owns
//! `org.fcitx.Fcitx5`, read-only, no tray host needed — and asks `ewe-ime
//! current` once per change. No fcitx5 running = nothing to show.

use serde::Serialize;

/// The input method now.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Model {
    /// `ewe-ime` is installed.
    pub available: bool,
    /// fcitx5 runs.
    pub running: bool,
    /// An engine is on (not the plain keyboard layout).
    pub active: bool,
    /// fcitx5's name for the input method (`pinyin`, `keyboard-us`).
    pub im: String,
    /// What the bar shows while an engine is on ("拼").
    pub glyph: String,
    /// In words ("Chinese — Pinyin").
    pub label: String,
}

/// The model from `ewe-ime current`'s JSON.
pub fn parse(available: bool, v: &serde_json::Value) -> Model {
    if v["ok"].as_bool() == Some(false) {
        return Model { available, ..Model::default() };
    }
    Model {
        available,
        running: v["running"].as_bool().unwrap_or(false),
        active: v["active"].as_bool().unwrap_or(false),
        im: v["im"].as_str().unwrap_or("").to_owned(),
        glyph: v["glyph"].as_str().unwrap_or("").to_owned(),
        label: v["label"].as_str().unwrap_or("").to_owned(),
    }
}

/// The tray item to keep out of the bar's tray (fcitx5's own).
pub fn is_ime_item(id: &str) -> bool {
    id == "Fcitx"
}

#[cfg(feature = "ime")]
mod backend {
    use std::time::Duration;

    use futures_lite::StreamExt;

    use super::{Model, parse};
    use crate::bus::{self, Bus, owner_rule};
    use crate::{Error, Watch, rt, watch::dedup};

    const FCITX: &str = "org.fcitx.Fcitx5";
    const SNI: &str = "org.kde.StatusNotifierItem";

    fn tool() -> Option<std::path::PathBuf> {
        rt::ewe_tool("ewe-ime", "EWE_IME_TOOL")
    }

    fn current(running: bool) -> Model {
        let Some(t) = tool() else { return Model { running, ..Model::default() } };
        if !running {
            return Model { available: true, ..Model::default() };
        }
        match rt::run_json(&t, &["current"]) {
            Some(v) => parse(true, &v),
            None => Model { available: true, running, ..Model::default() },
        }
    }

    /// Watch the input method on the session bus: the whole model now and on
    /// every change.
    pub fn watch(emit: impl Fn(Model) + Send + Sync + 'static) -> Watch {
        watch_on(Bus::Session, emit)
    }

    /// [`watch`] on another bus (tests: a private one).
    pub fn watch_on(bus: Bus, emit: impl Fn(Model) + Send + Sync + 'static) -> Watch {
        let emit = dedup(emit);
        rt::spawn("ime", move |stop| {
            let e = emit.clone();
            let ran = rt::block_on(&stop, async move {
                let Ok(conn) = bus::connect(&bus).await else { return };
                bus::drive(&conn, async {
                    let Ok(mut owner) = bus::signals(&conn, &[owner_rule(FCITX)]).await else { return };
                    loop {
                        // fcitx5's tray item speaks for it: follow its signals
                        // while it runs, its name's owner otherwise
                        let unique = bus::name_owner(&conn, FCITX).await;
                        e(current(unique.is_some()));
                        let mut item = match &unique {
                            Some(u) => {
                                let rule = format!("type='signal',sender='{u}',interface='{SNI}'");
                                bus::signals(&conn, &[rule]).await.ok()
                            }
                            None => None,
                        };
                        loop {
                            enum Wake {
                                Owner(bool),
                                Item(bool),
                            }
                            let wake =
                                futures_lite::future::or(async { Wake::Owner(owner.next().await.is_some()) }, async {
                                    match &mut item {
                                        Some(s) => Wake::Item(s.next().await.is_some()),
                                        None => std::future::pending().await,
                                    }
                                })
                                .await;
                            match wake {
                                Wake::Owner(false) => return,
                                Wake::Owner(true) => break, // started or ended: look again
                                Wake::Item(false) => item = None,
                                Wake::Item(true) => {
                                    if let Some(s) = &mut item {
                                        bus::settle(s, Duration::from_millis(100)).await;
                                    }
                                    e(current(true));
                                }
                            }
                        }
                    }
                })
                .await
            });
            if ran.is_some() {
                emit(Model::default());
            }
        })
    }

    fn remote(arg: &str) -> Result<(), Error> {
        let remote = rt::which("fcitx5-remote").ok_or_else(|| Error::unavailable("fcitx5 is not installed"))?;
        let status = std::process::Command::new(remote).arg(arg).status()?;
        if status.success() { Ok(()) } else { Err(Error::failed("fcitx5-remote", "fcitx5 did not answer")) }
    }

    /// Back to the plain keyboard layout (the bar's click while an engine is on).
    pub fn off() -> Result<(), Error> {
        remote("-c")
    }

    /// Toggles the engine (what Ctrl+Space does).
    pub fn toggle() -> Result<(), Error> {
        remote("-t")
    }
}

#[cfg(feature = "ime")]
pub use backend::{off, toggle, watch, watch_on};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_reads() {
        let v = serde_json::json!({"ok": true, "running": true, "im": "pinyin", "active": true, "glyph": "拼", "label": "Chinese — Pinyin"});
        let m = parse(true, &v);
        assert!(m.running && m.active);
        assert_eq!((m.im.as_str(), m.glyph.as_str()), ("pinyin", "拼"));
        let off = parse(
            true,
            &serde_json::json!({"ok": true, "running": false, "im": "", "active": false, "glyph": "", "label": ""}),
        );
        assert!(off.available && !off.running);
        assert!(is_ime_item("Fcitx") && !is_ime_item("nm-applet"));
    }
}
