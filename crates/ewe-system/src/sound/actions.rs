//! Changing the sound: through WirePlumber's and PipeWire's own tools.
//!
//! - volume and mute: `wpctl` — WirePlumber's mixer puts a device's volume
//!   on its hardware route (the speakers' ALSA mixer, a headset's own
//!   volume), which writing the node's `Props` would not;
//! - the default output / input: the `default` metadata's
//!   `default.configured.audio.sink|source` = `{"name": …}`, what `wpctl
//!   set-default` and pavucontrol write (`pw-metadata`, or libpipewire with
//!   the `pipewire` feature);
//! - moving a stream: its `target.object` in the same metadata;
//! - [`crate::privacy::stop`]: destroying the app's stream nodes (`pw-cli
//!   destroy`, or the registry with `pipewire`) — what `pactl
//!   kill-source-output` does. The app sees its stream end.

use std::path::PathBuf;
use std::process::{Command, Stdio};

use crate::{Error, rt};

/// Where the tools come from: `PATH`, or a folder (tests put fakes there).
#[derive(Clone, Debug, Default)]
pub(crate) struct Tools {
    pub dir: Option<PathBuf>,
}

impl Tools {
    fn find(&self, name: &str) -> Result<PathBuf, Error> {
        match &self.dir {
            Some(d) => Some(d.join(name)).filter(|p| p.is_file()),
            None => rt::which(name),
        }
        .ok_or_else(|| Error::unavailable(format!("{name} is not installed")))
    }

    fn run(&self, name: &str, args: &[&str]) -> Result<String, Error> {
        let out = Command::new(self.find(name)?)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .map_err(|e| Error::unavailable(format!("{name}: {e}")))?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        } else {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_owned();
            Err(Error::failed(name, if err.is_empty() { format!("{name} failed ({})", out.status) } else { err }))
        }
    }

    pub fn set_volume(&self, node: u32, volume: f32) -> Result<(), Error> {
        if !volume.is_finite() {
            return Err(Error::invalid("the volume is not a number"));
        }
        let v = format!("{:.3}", volume.clamp(0.0, 1.5));
        self.run("wpctl", &["set-volume", &node.to_string(), &v]).map(|_| ())
    }

    pub fn set_mute(&self, node: u32, muted: bool) -> Result<(), Error> {
        self.run("wpctl", &["set-mute", &node.to_string(), if muted { "1" } else { "0" }]).map(|_| ())
    }

    pub fn set_default(&self, key: &str, name: &str) -> Result<(), Error> {
        let value = serde_json::json!({ "name": name }).to_string();
        self.run("pw-metadata", &["-n", "default", "0", key, &value, "Spa:String:JSON"]).map(|_| ())
    }

    pub fn move_stream(&self, stream: u32, device: &str) -> Result<(), Error> {
        self.run("pw-metadata", &["-n", "default", &stream.to_string(), "target.object", device]).map(|_| ())
    }

    pub fn destroy(&self, nodes: &[u32]) -> Result<(), Error> {
        let mut first_err = None;
        for n in nodes {
            if let Err(e) = self.run("pw-cli", &["destroy", &n.to_string()]) {
                first_err.get_or_insert(e);
            }
        }
        first_err.map_or(Ok(()), Err)
    }
}

/// Sets a sink's, source's or stream's volume (`node` = its PipeWire id;
/// cubic like [`super::Output::volume`], clamped to 0–1.5).
pub fn set_volume(node: u32, volume: f32) -> Result<(), Error> {
    Tools::default().set_volume(node, volume)
}

/// Mutes or unmutes a sink, source or stream.
pub fn set_mute(node: u32, muted: bool) -> Result<(), Error> {
    Tools::default().set_mute(node, muted)
}

/// Makes a sink the default output (by its `node.name`, [`super::Output::id`]),
/// or a source the default input ([`super::Input::id`]): WirePlumber
/// remembers it as the person's choice.
pub fn set_default(device: Device<'_>) -> Result<(), Error> {
    let (key, name) = match device {
        Device::Output(n) => ("default.configured.audio.sink", n),
        Device::Input(n) => ("default.configured.audio.source", n),
    };
    #[cfg(feature = "pipewire")]
    if std::env::var_os("EWE_SYSTEM_PW_DUMP").is_none() {
        let value = serde_json::json!({ "name": name }).to_string();
        return super::native::set_metadata(0, key, Some("Spa:String:JSON"), Some(&value));
    }
    Tools::default().set_default(key, name)
}

/// Which default to set, by `node.name`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device<'a> {
    /// A sink.
    Output(&'a str),
    /// A source.
    Input(&'a str),
}

/// Moves an app's stream to another device (`device` = its `node.name`).
pub fn move_stream(stream: u32, device: &str) -> Result<(), Error> {
    #[cfg(feature = "pipewire")]
    if std::env::var_os("EWE_SYSTEM_PW_DUMP").is_none() {
        return super::native::set_metadata(stream, "target.object", None, Some(device));
    }
    Tools::default().move_stream(stream, device)
}

/// Destroys stream nodes (privacy's stop).
pub(crate) fn destroy(nodes: &[u32]) -> Result<(), Error> {
    #[cfg(feature = "pipewire")]
    if std::env::var_os("EWE_SYSTEM_PW_DUMP").is_none() {
        return super::native::destroy(nodes);
    }
    Tools::default().destroy(nodes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// Fake wpctl / pw-metadata / pw-cli that append their argv to a log;
    /// `pw-cli destroy 13` fails like the real one for a gone object.
    fn fakes() -> (tempfile::TempDir, Tools, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("calls");
        for tool in ["wpctl", "pw-metadata", "pw-cli"] {
            let p = dir.path().join(tool);
            std::fs::write(
                &p,
                format!(
                    "#!/bin/sh\nprintf '%s' '{tool}' >> '{log}'\nfor a in \"$@\"; do printf ' [%s]' \"$a\" >> '{log}'; done\necho >> '{log}'\n[ \"$2\" = 13 ] && {{ echo 'Error: \"no object 13\"' >&2; exit 1; }}\nexit 0\n",
                    log = log.display()
                ),
            )
            .unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let tools = Tools { dir: Some(dir.path().to_path_buf()) };
        (dir, tools, log)
    }

    #[test]
    fn actions_run_the_tools_with_these_arguments() {
        let (_d, t, log) = fakes();
        t.set_volume(61, 0.5).unwrap();
        t.set_volume(61, 9.0).unwrap();
        t.set_mute(59, true).unwrap();
        t.set_default("default.configured.audio.sink", "bluez_output.AA.1").unwrap();
        t.move_stream(80, "alsa_output.pci.hdmi-stereo").unwrap();
        t.destroy(&[81, 82]).unwrap();
        let err = t.destroy(&[13, 84]).unwrap_err();
        assert!(
            matches!(&err, Error::Failed { name, message } if name == "pw-cli" && message.contains("no object 13")),
            "{err:?}"
        );
        assert!(t.set_volume(1, f32::NAN).is_err());
        let calls = std::fs::read_to_string(log).unwrap();
        assert_eq!(
            calls.lines().collect::<Vec<_>>(),
            [
                "wpctl [set-volume] [61] [0.500]",
                "wpctl [set-volume] [61] [1.500]",
                "wpctl [set-mute] [59] [1]",
                r#"pw-metadata [-n] [default] [0] [default.configured.audio.sink] [{"name":"bluez_output.AA.1"}] [Spa:String:JSON]"#,
                "pw-metadata [-n] [default] [80] [target.object] [alsa_output.pci.hdmi-stereo]",
                "pw-cli [destroy] [81]",
                "pw-cli [destroy] [82]",
                "pw-cli [destroy] [13]",
                "pw-cli [destroy] [84]",
            ],
            "the second destroy still ran after the first failed"
        );
    }

    #[test]
    fn a_missing_tool_is_unavailable() {
        let dir = tempfile::tempdir().unwrap();
        let t = Tools { dir: Some(dir.path().to_path_buf()) };
        assert!(matches!(t.set_mute(1, false), Err(Error::Unavailable { .. })));
    }
}
