//! Game mode: what gets in a game's way, out of it until it ends.
//!
//! The shell's half of ewe's `GameMode.qml`. `ewe-game` (bin/) owns the rest —
//! Hyprland's effects, GameMode's CPU boost, the power profile, the
//! background apps it closes and opens again — and its state file
//! (`$XDG_RUNTIME_DIR/ewe/game.json`, written atomically) is the one truth,
//! whoever changed it: the Quick settings tile, ewe Settings, Shaun, or a game
//! asking Feral GameMode. So this watches the file (inotify) and keeps no
//! second copy. While it is on the shell holds banners (both levels); Ultra
//! also hides desktop widgets and freezes a video wallpaper.

use serde::Serialize;

/// Game mode now.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Model {
    /// `ewe-game` is installed (or its state file exists).
    pub available: bool,
    /// On.
    pub on: bool,
    /// Which level (the one it would use when off: `[desktop.game] level`).
    pub level: Level,
    /// Who turned it on (an automatic off removes only its own reason).
    pub reasons: Vec<Reason>,
    /// When it went on (Unix seconds).
    pub since: Option<u64>,
    /// What it changed, in ewe-game's words (for ewe Settings' details).
    pub steps: Vec<String>,
}

impl Model {
    /// Ultra and on: hide desktop widgets, freeze a video wallpaper.
    pub fn ultra(&self) -> bool {
        self.on && self.level == Level::Ultra
    }

    /// What the tile says: "Off", "Balanced", "Ultra".
    pub fn label(&self) -> &'static str {
        match (self.on, self.level) {
            (false, _) => "Off",
            (true, Level::Ultra) => "Ultra",
            (true, Level::Balanced) => "Balanced",
        }
    }
}

/// How far game mode goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Level {
    /// Banners quiet, no animations/blur/shadows, GameMode held.
    Balanced,
    /// Balanced, and the Performance profile, direct scanout, ewe's
    /// background apps closed, widgets hidden.
    #[default]
    Ultra,
}

/// Who asked for game mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reason {
    /// The person (the tile, ewe Settings, a key).
    Manual,
    /// A game window is on screen (`ewe-game scan`).
    Window,
    /// A game asked Feral GameMode.
    Gamemode,
}

/// The model from the state file's JSON (`None`: no file — off).
pub fn parse(available: bool, json: Option<&[u8]>) -> Model {
    let v: serde_json::Value = json.and_then(|b| serde_json::from_slice(b).ok()).unwrap_or_default();
    Model {
        available: available || json.is_some(),
        on: v["on"].as_bool().unwrap_or(false),
        level: if v["level"].as_str() == Some("balanced") { Level::Balanced } else { Level::Ultra },
        reasons: v["reasons"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|r| match r.as_str()? {
                        "manual" => Some(Reason::Manual),
                        "window" => Some(Reason::Window),
                        "gamemode" => Some(Reason::Gamemode),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default(),
        since: v["since"].as_u64(),
        steps: v["steps"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|s| {
                        s.as_str().map(str::to_owned).or_else(|| s.get("what")?.as_str().map(str::to_owned))
                    })
                    .collect()
            })
            .unwrap_or_default(),
    }
}

#[cfg(feature = "game")]
mod backend {
    use super::{Model, parse};
    use crate::{Error, Watch, rt, watch::dedup};

    fn state_path() -> std::path::PathBuf {
        std::env::var_os("EWE_GAME_STATE")
            .filter(|v| !v.is_empty())
            .map(Into::into)
            .unwrap_or_else(|| rt::runtime_dir().join("ewe/game.json"))
    }

    fn tool() -> Option<std::path::PathBuf> {
        rt::ewe_tool("ewe-game", "EWE_GAME_TOOL")
    }

    /// Watch game mode: the whole model now and whenever the state file changes.
    pub fn watch(emit: impl Fn(Model) + Send + Sync + 'static) -> Watch {
        let available = tool().is_some();
        rt::watch_file("game", state_path(), dedup(emit), move |b| parse(available, b.as_deref()))
    }

    fn run(args: &[&str]) -> Result<Model, Error> {
        let tool = tool().ok_or_else(|| Error::unavailable("ewe-game is not installed"))?;
        let v = rt::run_json(&tool, args).ok_or_else(|| Error::failed("", "ewe-game said nothing readable"))?;
        if v["ok"].as_bool() == Some(false) {
            return Err(Error::failed(
                v["code"].as_str().unwrap_or(""),
                v["error"].as_str().unwrap_or("ewe-game failed"),
            ));
        }
        Ok(parse(true, Some(v.to_string().as_bytes())))
    }

    /// Turns game mode on or off by hand (`ewe-game on|off`).
    pub fn set(on: bool) -> Result<Model, Error> {
        run(&[if on { "on" } else { "off" }])
    }

    /// The tile's tap (`ewe-game toggle`).
    pub fn toggle() -> Result<Model, Error> {
        run(&["toggle"])
    }

    /// A window opened or closed: is a game on screen? (`ewe-game scan`;
    /// does nothing while `[desktop.game] auto` is off.)
    pub fn scan() -> Result<Model, Error> {
        run(&["scan"])
    }
}

#[cfg(feature = "game")]
pub use backend::{scan, set, toggle, watch};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_state_file_reads() {
        let m = parse(true, Some(br#"{"on": true, "level": "balanced", "reasons": ["window", "nope"], "since": 17, "steps": ["animations off"]}"#));
        assert_eq!(
            m,
            Model {
                available: true,
                on: true,
                level: Level::Balanced,
                reasons: vec![Reason::Window],
                since: Some(17),
                steps: vec!["animations off".into()]
            }
        );
        assert_eq!(m.label(), "Balanced");
        assert!(!m.ultra());
        let off = parse(
            false,
            Some(br#"{"on": false, "level": "ultra", "reasons": [], "since": null, "steps": [], "ended": 1}"#),
        );
        assert!(off.available && !off.on && off.label() == "Off");
        assert_eq!(parse(false, None), Model { level: Level::Ultra, ..Model::default() });
    }
}
