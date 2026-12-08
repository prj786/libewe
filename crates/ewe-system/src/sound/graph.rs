//! PipeWire's graph as the sound and privacy models need it, and the pure
//! derivations from it. Both backends (pw-dump, libpipewire) fill a
//! [`Graph`]; everything a person sees is computed here, so it is tested
//! here with fixtures.

use std::collections::BTreeMap;

use serde_json::Value;

use super::{Direction, Input, InputKind, Model, Output, OutputKind, Stream};
use crate::privacy;

/// Props of a node or client, as strings.
pub(crate) type Dict = BTreeMap<String, String>;

/// The part of PipeWire's graph the models read.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Graph {
    /// PipeWire answered.
    pub available: bool,
    pub nodes: BTreeMap<u32, Node>,
    pub links: BTreeMap<u32, Link>,
    pub clients: BTreeMap<u32, Dict>,
    /// `default.audio.sink` (a `node.name`): what WirePlumber uses now.
    pub default_sink: Option<String>,
    /// `default.audio.source`.
    pub default_source: Option<String>,
    /// The id of the `default` metadata object.
    pub default_meta: Option<u32>,
    /// Names of the metadata objects seen (pw-dump sends a name once).
    pub meta_names: BTreeMap<u32, String>,
}

/// A node.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Node {
    pub id: u32,
    pub props: Dict,
    /// Cubic, as wpctl prints it; `None` until its `Props` param is known.
    pub volume: Option<f32>,
    pub muted: Option<bool>,
    /// "running", "idle", "suspended", "creating", "error".
    pub state: Option<String>,
}

/// A link between two nodes' ports (one per port pair; several per node pair).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Link {
    pub id: u32,
    /// The node the data comes from.
    pub output: u32,
    /// The node it goes to.
    pub input: u32,
    /// "active", "paused", "allocating", "negotiating", "init", "unlinked",
    /// "error"; `None` when not reported.
    pub state: Option<String>,
}

impl Node {
    pub fn prop(&self, key: &str) -> &str {
        self.props.get(key).map(String::as_str).unwrap_or("")
    }
    pub fn class(&self) -> &str {
        self.prop("media.class")
    }
    pub fn name(&self) -> &str {
        self.prop("node.name")
    }
    pub fn is_stream(&self) -> bool {
        self.class().starts_with("Stream/")
    }
    pub fn is_sink(&self) -> bool {
        self.class() == "Audio/Sink" || self.class() == "Audio/Duplex"
    }
    pub fn is_source(&self) -> bool {
        self.class().starts_with("Audio/Source") || self.class() == "Audio/Duplex"
    }
    /// `node.description`, else the nick, else the name.
    pub fn label(&self) -> String {
        ["node.description", "node.nick", "node.name"]
            .iter()
            .map(|k| self.prop(k))
            .find(|s| !s.is_empty())
            .unwrap_or("")
            .to_owned()
    }
    pub fn bluetooth(&self) -> bool {
        self.prop("device.api") == "bluez5" || self.name().starts_with("bluez_")
    }
}

impl Link {
    /// In use: active, or no state reported (Quickshell's rule). A state that
    /// is reported and is not active (paused, negotiating, an error) is not.
    pub fn in_use(&self) -> bool {
        matches!(self.state.as_deref(), None | Some("active"))
    }
}

/// `AudioState.kindOf`, line for line: works on a node that just appeared,
/// from its names alone.
pub(crate) fn output_kind(n: &Node) -> OutputKind {
    let api = n.prop("device.api");
    let icon =
        if n.prop("device.icon_name").is_empty() { n.prop("device.icon-name") } else { n.prop("device.icon_name") }
            .to_lowercase();
    let ff = n.prop("device.form-factor").to_lowercase();
    let prof = n.prop("api.bluez5.profile").to_lowercase();
    let name = n.name().to_lowercase();
    let text = format!("{} {} {}", name, n.prop("node.nick"), n.prop("node.description")).to_lowercase();
    let icon_text = format!("{icon} {text}");
    if is_virtual_name(&name) {
        return OutputKind::Virtual;
    }
    if api == "bluez5" || name.starts_with("bluez_output") {
        if ff == "headset"
            || ["headset", "hfp", "hsp"].iter().any(|w| prof.contains(w))
            || icon_text.contains("headset")
        {
            return OutputKind::Headset;
        }
        if ff == "headphone" || ff == "headphones" || icon_text.contains("headphone") {
            return OutputKind::Headphones;
        }
        if ff == "speaker" || ff == "portable" || ff == "car" || text.contains("speaker") {
            return OutputKind::External;
        }
        // an unnamed Bluetooth audio device is worn far more often than not
        return OutputKind::Headphones;
    }
    if icon_text.contains("headset") {
        return OutputKind::Headset;
    }
    if icon_text.contains("headphone") {
        return OutputKind::Headphones;
    }
    if ["hdmi", "displayport", ".usb-", "usb_", "usb-"].iter().any(|w| text.contains(w))
        || ff == "external"
        || icon.contains("external")
    {
        return OutputKind::External;
    }
    OutputKind::Internal
}

/// `^ewe_cast|\.monitor$|^null-|null_sink|^effect_` (lower-case names).
fn is_virtual_name(name: &str) -> bool {
    name.starts_with("ewe_cast")
        || name.ends_with(".monitor")
        || name.starts_with("null-")
        || name.contains("null_sink")
        || name.starts_with("effect_")
}

/// What a source is: a monitor or a virtual source, a headset's microphone
/// (Bluetooth, or "headset" in its names), a USB / external one, else the
/// computer's own.
pub(crate) fn input_kind(n: &Node) -> InputKind {
    let name = n.name().to_lowercase();
    if is_virtual_name(&name) || n.class().contains("/Virtual") {
        return InputKind::Virtual;
    }
    if n.prop("device.api") == "bluez5" || name.starts_with("bluez_input") {
        return InputKind::Headset;
    }
    let icon = format!("{}{}", n.prop("device.icon_name"), n.prop("device.icon-name")).to_lowercase();
    let text = format!("{} {} {}", name, n.prop("node.nick"), n.prop("node.description")).to_lowercase();
    if icon.contains("headset") || text.contains("headset") {
        return InputKind::Headset;
    }
    let ff = n.prop("device.form-factor").to_lowercase();
    if [".usb-", "usb_", "usb-"].iter().any(|w| text.contains(w))
        || ff == "external"
        || ff == "microphone"
        || ff == "webcam"
    {
        return InputKind::External;
    }
    InputKind::Internal
}

fn output(n: &Node) -> Output {
    Output {
        node: n.id,
        id: n.name().to_owned(),
        name: n.label(),
        nick: n.prop("node.nick").to_owned(),
        kind: output_kind(n),
        volume: n.volume.unwrap_or(0.0),
        muted: n.muted.unwrap_or(false),
        bluetooth: n.bluetooth(),
    }
}

fn input(n: &Node) -> Input {
    Input {
        node: n.id,
        id: n.name().to_owned(),
        name: n.label(),
        nick: n.prop("node.nick").to_owned(),
        kind: input_kind(n),
        volume: n.volume.unwrap_or(0.0),
        muted: n.muted.unwrap_or(false),
        bluetooth: n.bluetooth(),
    }
}

/// A sink's monitor: never the microphone, never an input to choose.
fn is_monitor(n: &Node) -> bool {
    n.name().ends_with(".monitor") || n.prop("stream.monitor") == "true"
}

impl Graph {
    /// The app props of a node: its own, then its client's.
    fn app_prop<'a>(&'a self, n: &'a Node, keys: &[&str]) -> Option<&'a str> {
        let client = n.prop("client.id").parse::<u32>().ok().and_then(|c| self.clients.get(&c));
        keys.iter()
            .find_map(|k| n.props.get(*k).filter(|v| !v.is_empty()))
            .or_else(|| client.and_then(|c| keys.iter().find_map(|k| c.get(*k).filter(|v| !v.is_empty()))))
            .map(String::as_str)
    }

    fn app_name(&self, n: &Node) -> String {
        self.app_prop(n, &["application.name"])
            .or_else(|| self.app_prop(n, &["application.process.binary"]))
            .map(str::to_owned)
            .unwrap_or_else(|| if n.name().is_empty() { "An app".into() } else { n.name().to_owned() })
    }

    fn sink_named(&self, name: &str) -> Option<&Node> {
        self.nodes.values().find(|n| n.is_sink() && n.name() == name)
    }

    fn source_named(&self, name: &str) -> Option<&Node> {
        self.nodes.values().find(|n| n.is_source() && !is_monitor(n) && n.name() == name)
    }

    /// The default sink's node, when there is one.
    pub fn default_sink_node(&self) -> Option<&Node> {
        self.default_sink.as_deref().and_then(|s| self.sink_named(s))
    }

    /// The default source's node.
    pub fn default_source_node(&self) -> Option<&Node> {
        self.default_source.as_deref().and_then(|s| self.source_named(s))
    }

    /// The device sinks (not streams), by id.
    pub fn sinks(&self) -> impl Iterator<Item = &Node> {
        self.nodes.values().filter(|n| n.is_sink())
    }

    /// The device sources (not streams, not monitors), by id.
    pub fn sources(&self) -> impl Iterator<Item = &Node> {
        self.nodes.values().filter(|n| n.is_source() && !is_monitor(n))
    }

    /// The sound model.
    pub fn sound(&self) -> Model {
        if !self.available {
            return Model::default();
        }
        let by_name = |a: &String, b: &String| a.to_lowercase().cmp(&b.to_lowercase());
        let mut outputs: Vec<Output> = self.sinks().map(output).collect();
        outputs.sort_by(|a, b| by_name(&a.name, &b.name).then(a.node.cmp(&b.node)));
        let mut inputs: Vec<Input> = self.sources().map(input).collect();
        inputs.sort_by(|a, b| by_name(&a.name, &b.name).then(a.node.cmp(&b.node)));
        let mut streams: Vec<Stream> = self
            .nodes
            .values()
            .filter_map(|n| {
                let direction = match n.class() {
                    "Stream/Output/Audio" => Direction::Playback,
                    "Stream/Input/Audio" => Direction::Record,
                    _ => return None,
                };
                let device = self
                    .links
                    .values()
                    .find_map(|l| match direction {
                        Direction::Playback if l.output == n.id => self.nodes.get(&l.input),
                        Direction::Record if l.input == n.id => self.nodes.get(&l.output),
                        _ => None,
                    })
                    .filter(|d| !d.is_stream())
                    .map(|d| d.name().to_owned());
                Some(Stream {
                    node: n.id,
                    app: self.app_name(n),
                    icon: self.app_prop(n, &["application.icon-name", "application.icon_name"]).map(str::to_owned),
                    direction,
                    device,
                    volume: n.volume.unwrap_or(0.0),
                    muted: n.muted.unwrap_or(false),
                })
            })
            .collect();
        streams.sort_by(|a, b| by_name(&a.app, &b.app).then(a.node.cmp(&b.node)));
        Model {
            available: true,
            output: self.default_sink_node().map(output),
            input: self.default_source_node().map(input),
            outputs,
            inputs,
            streams,
        }
    }

    /// The privacy model.
    pub fn privacy(&self) -> privacy::Model {
        if !self.available {
            return privacy::Model::default();
        }
        let mut mic = Apps::default();
        let mut cam = Apps::default();
        let mut screen = Apps::default();
        for l in self.links.values().filter(|l| l.in_use()) {
            let (Some(from), Some(to)) = (self.nodes.get(&l.output), self.nodes.get(&l.input)) else { continue };
            if !to.is_stream() || from.is_stream() && !is_screencast(from) {
                continue;
            }
            if from.class().starts_with("Audio/Source") && !is_monitor(from) && to.class() == "Stream/Input/Audio" {
                mic.add(self, to);
            } else if is_camera(from) && to.class().starts_with("Stream/Input/Video") {
                cam.add(self, to);
            } else if is_screencast(from) && to.class().starts_with("Stream/Input/Video") {
                screen.add(self, to);
            }
        }
        privacy::Model { available: true, microphone: mic.done(), camera: cam.done(), screen: screen.done() }
    }
}

/// A camera: a video source from v4l2 or libcamera.
fn is_camera(n: &Node) -> bool {
    n.class() == "Video/Source"
        && (matches!(n.prop("device.api"), "v4l2" | "libcamera")
            || n.name().starts_with("v4l2_")
            || n.name().starts_with("libcamera_"))
}

/// A screen-capture source: a portal's ScreenCast stream
/// (xdg-desktop-portal-hyprland / -wlr / -gnome / -kde make one per
/// session: a `Video/Source` or a `Stream/Output/Video`).
pub(crate) fn is_screencast(n: &Node) -> bool {
    if !(n.class() == "Video/Source" || n.class() == "Stream/Output/Video") || is_camera(n) {
        return false;
    }
    let who = format!(
        "{} {} {} {}",
        n.prop("application.name"),
        n.prop("application.process.binary"),
        n.name(),
        n.prop("media.role")
    )
    .to_lowercase();
    ["xdg-desktop-portal", "xdph", "xdpw", "gnome-shell", "kwin", "screen"].iter().any(|w| who.contains(w))
}

/// Apps, one entry per app, in order of their first stream.
#[derive(Default)]
struct Apps(Vec<(String, privacy::App)>);

impl Apps {
    fn add(&mut self, g: &Graph, n: &Node) {
        let pid = g.app_prop(n, &["application.process.id"]).and_then(|p| p.parse::<u32>().ok());
        let name = g.app_name(n);
        let key = match pid {
            Some(p) => format!("pid:{p}"),
            None => format!("name:{name}"),
        };
        match self.0.iter_mut().find(|(k, _)| *k == key) {
            Some((_, app)) => {
                if !app.streams.contains(&n.id) {
                    app.streams.push(n.id);
                }
            }
            None => self.0.push((
                key,
                privacy::App {
                    name,
                    binary: g.app_prop(n, &["application.process.binary"]).map(str::to_owned),
                    pid,
                    icon: g.app_prop(n, &["application.icon-name", "application.icon_name"]).map(str::to_owned),
                    streams: vec![n.id],
                },
            )),
        }
    }

    fn done(self) -> Vec<privacy::App> {
        let mut v: Vec<privacy::App> = self.0.into_iter().map(|(_, a)| a).collect();
        for a in &mut v {
            a.streams.sort_unstable();
        }
        v.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.pid.cmp(&b.pid)));
        v
    }
}

// ---- volume from a `Props` param ------------------------------------------

/// The cubic volume `wpctl` prints, from linear channel volumes (their mean).
pub(crate) fn cubic(linear: &[f32]) -> Option<f32> {
    if linear.is_empty() {
        return None;
    }
    let mean = linear.iter().sum::<f32>() / linear.len() as f32;
    Some((mean.max(0.0).cbrt() * 1000.0).round() / 1000.0)
}

// ---- pw-dump's JSON ---------------------------------------------------------

fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn dict(v: Option<&Value>) -> Option<Dict> {
    Some(v?.as_object()?.iter().map(|(k, v)| (k.clone(), text(v))).collect())
}

impl Graph {
    /// Applies one array of objects from `pw-dump` (the first is the whole
    /// graph; with `--monitor`, each later one holds what changed). An object
    /// with no `type` is a removal. Updates merge: a field an update leaves
    /// out keeps its value.
    pub fn apply_dump(&mut self, objects: &[Value]) {
        self.available = true;
        for o in objects {
            let Some(id) = o.get("id").and_then(Value::as_u64).map(|i| i as u32) else { continue };
            let Some(kind) = o.get("type").and_then(Value::as_str) else {
                self.remove(id);
                continue;
            };
            let info = o.get("info").filter(|i| !i.is_null());
            match kind {
                "PipeWire:Interface:Node" => {
                    let Some(info) = info else {
                        self.remove(id);
                        continue;
                    };
                    let n = self.nodes.entry(id).or_insert_with(|| Node { id, ..Node::default() });
                    if let Some(p) = dict(info.get("props")) {
                        n.props = p;
                    }
                    if let Some(s) = info.get("state").and_then(Value::as_str) {
                        n.state = Some(s.to_owned());
                    }
                    let props = info.get("params").and_then(|p| p.get("Props")).and_then(Value::as_array);
                    for p in props.into_iter().flatten() {
                        let vols: Option<Vec<f32>> = p
                            .get("channelVolumes")
                            .and_then(Value::as_array)
                            .map(|a| a.iter().filter_map(Value::as_f64).map(|f| f as f32).collect());
                        if let Some(v) = vols.as_deref().and_then(cubic) {
                            n.volume = Some(v);
                        } else if let Some(v) = p.get("volume").and_then(Value::as_f64) {
                            n.volume = cubic(&[v as f32]);
                        }
                        if let Some(m) = p.get("mute").and_then(Value::as_bool) {
                            n.muted = Some(m);
                        }
                    }
                }
                "PipeWire:Interface:Link" => {
                    let Some(info) = info else {
                        self.remove(id);
                        continue;
                    };
                    let num = |k: &str| info.get(k).and_then(Value::as_u64).map(|n| n as u32);
                    let l = self.links.entry(id).or_insert_with(|| Link { id, ..Link::default() });
                    if let Some(n) = num("output-node-id") {
                        l.output = n;
                    }
                    if let Some(n) = num("input-node-id") {
                        l.input = n;
                    }
                    if let Some(s) = info.get("state").and_then(Value::as_str) {
                        l.state = Some(s.to_owned());
                    }
                }
                "PipeWire:Interface:Client" => {
                    if let Some(p) = info.and_then(|i| dict(i.get("props"))) {
                        self.clients.insert(id, p);
                    }
                }
                "PipeWire:Interface:Metadata" => {
                    if let Some(name) = o.get("props").and_then(|p| p.get("metadata.name")).and_then(Value::as_str) {
                        self.meta_names.insert(id, name.to_owned());
                        if name == "default" {
                            self.default_meta = Some(id);
                        }
                    }
                    if o.get("metadata").is_some_and(Value::is_null) {
                        self.remove(id);
                        continue;
                    }
                    if self.default_meta == Some(id) {
                        for e in o.get("metadata").and_then(Value::as_array).into_iter().flatten() {
                            if e.get("subject").and_then(Value::as_u64) != Some(0) {
                                continue;
                            }
                            let key = e.get("key").and_then(Value::as_str).unwrap_or("");
                            let value = e.get("value").and_then(meta_name);
                            match key {
                                "default.audio.sink" => self.default_sink = value,
                                "default.audio.source" => self.default_source = value,
                                _ => {}
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// A global went away.
    pub fn remove(&mut self, id: u32) {
        self.nodes.remove(&id);
        self.links.remove(&id);
        self.clients.remove(&id);
        self.meta_names.remove(&id);
        if self.default_meta == Some(id) {
            self.default_meta = None;
            self.default_sink = None;
            self.default_source = None;
        }
    }

    /// A metadata property from libpipewire (or a test): `default.audio.*`
    /// on subject 0 of the `default` metadata.
    #[cfg_attr(not(feature = "pipewire"), allow(dead_code))]
    pub fn set_default_meta(&mut self, key: &str, value: Option<&str>) {
        let name = value.and_then(|v| {
            serde_json::from_str::<Value>(v).ok().and_then(|j| meta_name(&j)).or_else(|| {
                // a plain string, not JSON
                (!v.trim_start().starts_with('{')).then(|| v.to_owned())
            })
        });
        match key {
            "default.audio.sink" => self.default_sink = name,
            "default.audio.source" => self.default_source = name,
            _ => {}
        }
    }
}

/// `{"name": "…"}` (or a JSON string holding it, or a plain name).
fn meta_name(v: &Value) -> Option<String> {
    match v {
        Value::Object(o) => o.get("name").and_then(Value::as_str).map(str::to_owned),
        Value::String(s) => match serde_json::from_str::<Value>(s) {
            Ok(Value::Object(o)) => o.get("name").and_then(Value::as_str).map(str::to_owned),
            _ => Some(s.clone()),
        },
        _ => None,
    }
}

/// Splits `pw-dump`'s output into whole top-level JSON arrays as they
/// complete (it prints one array per batch, indented over many lines).
#[derive(Default)]
pub(crate) struct ArraySplitter {
    buf: Vec<u8>,
    depth: i32,
    in_str: bool,
    escape: bool,
    start: Option<usize>,
    scanned: usize,
}

impl ArraySplitter {
    /// Feeds bytes; returns every array that completed.
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<Vec<Value>> {
        self.buf.extend_from_slice(bytes);
        let mut out = Vec::new();
        let mut i = self.scanned;
        while i < self.buf.len() {
            let c = self.buf[i];
            if self.in_str {
                if self.escape {
                    self.escape = false;
                } else if c == b'\\' {
                    self.escape = true;
                } else if c == b'"' {
                    self.in_str = false;
                }
            } else {
                match c {
                    b'"' => self.in_str = true,
                    b'[' | b'{' => {
                        if self.depth == 0 && c == b'[' {
                            self.start = Some(i);
                        }
                        self.depth += 1;
                    }
                    b']' | b'}' => {
                        self.depth -= 1;
                        if self.depth == 0 && c == b']' {
                            if let Some(s) = self.start.take()
                                && let Ok(v) = serde_json::from_slice::<Vec<Value>>(&self.buf[s..=i])
                            {
                                out.push(v);
                            }
                            self.buf.drain(..=i);
                            i = 0;
                            continue;
                        }
                        if self.depth < 0 {
                            // garbage before an array: start over
                            self.depth = 0;
                        }
                    }
                    _ => {}
                }
            }
            i += 1;
        }
        if self.depth == 0 && self.start.is_none() {
            // nothing pending: drop what was scanned (whitespace between arrays)
            self.buf.clear();
            i = 0;
        }
        self.scanned = i;
        out
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    pub(crate) fn node(id: u32, class: &str, name: &str, extra: &[(&str, &str)]) -> Node {
        let mut props: Dict =
            [("media.class", class), ("node.name", name)].iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        for (k, v) in extra {
            props.insert(k.to_string(), v.to_string());
        }
        Node { id, props, volume: Some(0.5), muted: Some(false), state: Some("idle".into()) }
    }

    pub(crate) fn graph(nodes: Vec<Node>, links: &[(u32, u32, u32, Option<&str>)]) -> Graph {
        Graph {
            available: true,
            nodes: nodes.into_iter().map(|n| (n.id, n)).collect(),
            links: links
                .iter()
                .map(|(id, o, i, s)| (*id, Link { id: *id, output: *o, input: *i, state: s.map(str::to_owned) }))
                .collect(),
            ..Graph::default()
        }
    }

    fn kind(name: &str, extra: &[(&str, &str)]) -> OutputKind {
        output_kind(&node(1, "Audio/Sink", name, extra))
    }

    #[test]
    fn output_kinds_follow_audio_state() {
        // virtual, by name alone
        for n in ["ewe_cast.sink", "alsa_output.x.monitor", "null-sink-1", "my_null_sink", "effect_output.eq"] {
            assert_eq!(kind(n, &[]), OutputKind::Virtual, "{n}");
        }
        // Bluetooth: form factor, profile, names; unnamed = headphones
        assert_eq!(kind("bluez_output.AA.1", &[("device.form-factor", "headset")]), OutputKind::Headset);
        assert_eq!(kind("bluez_output.AA.1", &[("api.bluez5.profile", "headset-head-unit")]), OutputKind::Headset);
        assert_eq!(kind("x", &[("device.api", "bluez5"), ("api.bluez5.profile", "hfp-hf")]), OutputKind::Headset);
        assert_eq!(kind("bluez_output.AA.1", &[("device.icon-name", "audio-headset-bluetooth")]), OutputKind::Headset);
        assert_eq!(kind("bluez_output.AA.1", &[("device.form-factor", "headphone")]), OutputKind::Headphones);
        assert_eq!(kind("bluez_output.AA.1", &[("node.description", "WH-1000XM5 Headphones")]), OutputKind::Headphones);
        assert_eq!(kind("bluez_output.AA.1", &[("device.form-factor", "portable")]), OutputKind::External);
        assert_eq!(kind("bluez_output.AA.1", &[("node.description", "JBL Speaker")]), OutputKind::External);
        assert_eq!(kind("bluez_output.AA.1", &[("api.bluez5.profile", "a2dp-sink")]), OutputKind::Headphones);
        // ALSA: icon and nick, then the bus in the names
        assert_eq!(kind("alsa_output.pci.analog-stereo", &[("node.nick", "Headphones")]), OutputKind::Headphones);
        assert_eq!(
            kind("alsa_output.usb-Logi_H390-00.analog-stereo", &[("device.icon_name", "audio-headset")]),
            OutputKind::Headset
        );
        assert_eq!(kind("alsa_output.pci-0000_01_00.1.hdmi-stereo", &[]), OutputKind::External);
        assert_eq!(kind("alsa_output.usb-FiiO_K3-00.analog-stereo", &[]), OutputKind::External);
        assert_eq!(kind("alsa_output.pci.analog-stereo", &[("device.form-factor", "external")]), OutputKind::External);
        assert_eq!(
            kind("alsa_output.pci.analog-stereo", &[("device.icon-name", "audio-speakers-external")]),
            OutputKind::External
        );
        assert_eq!(
            kind(
                "alsa_output.pci-0000_00_1f.3.analog-stereo",
                &[("device.icon-name", "audio-card-analog"), ("device.form-factor", "internal")]
            ),
            OutputKind::Internal
        );
        // DisplayPort in the description
        assert_eq!(kind("alsa_output.pci.x", &[("node.description", "GA107 DisplayPort 1")]), OutputKind::External);
    }

    #[test]
    fn input_kinds() {
        let k = |name: &str, class: &str, extra: &[(&str, &str)]| input_kind(&node(1, class, name, extra));
        assert_eq!(k("alsa_input.pci-0000_00_1f.3.analog-stereo", "Audio/Source", &[]), InputKind::Internal);
        assert_eq!(k("bluez_input.AA:BB", "Audio/Source", &[]), InputKind::Headset);
        assert_eq!(k("alsa_input.usb-Blue_Yeti-00.analog-stereo", "Audio/Source", &[]), InputKind::External);
        assert_eq!(k("rnnoise_source", "Audio/Source/Virtual", &[]), InputKind::Virtual);
        assert_eq!(
            k("alsa_input.usb-Logi_H390-00.mono", "Audio/Source", &[("device.icon-name", "audio-headset")]),
            InputKind::Headset
        );
    }

    fn desk() -> Graph {
        let mut speakers = node(
            61,
            "Audio/Sink",
            "alsa_output.pci-0000_00_1f.3.analog-stereo",
            &[
                ("node.description", "Built-in Audio Analog Stereo"),
                ("node.nick", "ALC897 Analog"),
                ("device.api", "alsa"),
            ],
        );
        speakers.volume = Some(0.42);
        let hdmi =
            node(48, "Audio/Sink", "alsa_output.pci-0000_01_00.1.hdmi-stereo", &[("node.description", "HP Z27")]);
        let mic = node(
            59,
            "Audio/Source",
            "alsa_input.pci-0000_00_1f.3.analog-stereo",
            &[("node.description", "Built-in Mic")],
        );
        let monitor_src = node(70, "Audio/Source", "alsa_output.pci-0000_00_1f.3.analog-stereo.monitor", &[]);
        let firefox_play = node(
            80,
            "Stream/Output/Audio",
            "Firefox",
            &[("application.name", "Firefox"), ("media.name", "A video"), ("application.process.id", "100")],
        );
        let zoom_rec = node(
            81,
            "Stream/Input/Audio",
            "zoom",
            &[
                ("application.name", "Zoom"),
                ("application.process.binary", "zoom"),
                ("application.process.id", "200"),
                ("application.icon-name", "Zoom"),
            ],
        );
        let zoom_rec2 = node(82, "Stream/Input/Audio", "zoom", &[("client.id", "9")]);
        let obs_monitor =
            node(83, "Stream/Input/Audio", "obs", &[("application.name", "OBS"), ("application.process.id", "300")]);
        let paused = node(84, "Stream/Input/Audio", "chromium", &[("application.name", "Chromium")]);
        let cam = node(90, "Video/Source", "v4l2_input.pci-0000_00_14.0-usb-0_1_1.0", &[("device.api", "v4l2")]);
        let cam_user = node(
            91,
            "Stream/Input/Video",
            "Firefox",
            &[("application.name", "Firefox"), ("application.process.id", "100")],
        );
        let xdph = node(95, "Video/Source", "xdph-streaming-0", &[("application.name", "xdg-desktop-portal-hyprland")]);
        let obs_screen =
            node(96, "Stream/Input/Video", "obs", &[("application.name", "OBS"), ("application.process.id", "300")]);
        let mut g = graph(
            vec![
                speakers,
                hdmi,
                mic,
                monitor_src,
                firefox_play,
                zoom_rec,
                zoom_rec2,
                obs_monitor,
                paused,
                cam,
                cam_user,
                xdph,
                obs_screen,
            ],
            &[
                (1, 80, 61, Some("active")),
                (2, 80, 61, Some("active")),
                (3, 59, 81, Some("active")),
                (4, 59, 82, None),
                // OBS records what plays: the sink itself (its monitor ports), and the monitor source
                (5, 61, 83, Some("active")),
                (6, 70, 83, Some("active")),
                // a paused capture is not in use
                (7, 59, 84, Some("paused")),
                (8, 90, 91, Some("active")),
                (9, 95, 96, Some("active")),
            ],
        );
        g.clients.insert(
            9,
            [("application.name".to_string(), "Zoom".to_string()), ("application.process.id".into(), "200".into())]
                .into(),
        );
        g.default_sink = Some("alsa_output.pci-0000_00_1f.3.analog-stereo".into());
        g.default_source = Some("alsa_input.pci-0000_00_1f.3.analog-stereo".into());
        g
    }

    #[test]
    fn sound_model_from_the_graph() {
        let m = desk().sound();
        assert!(m.available);
        let out = m.output.clone().unwrap();
        assert_eq!(
            (out.node, out.name.as_str(), out.kind, out.volume, out.bluetooth),
            (61, "Built-in Audio Analog Stereo", OutputKind::Internal, 0.42, false)
        );
        assert_eq!(m.input.as_ref().unwrap().name, "Built-in Mic");
        assert_eq!(m.outputs.iter().map(|o| o.node).collect::<Vec<_>>(), [61, 48], "by name");
        assert_eq!(m.inputs.iter().map(|i| i.node).collect::<Vec<_>>(), [59], "never a monitor");
        let ff = m.streams.iter().find(|s| s.node == 80).unwrap();
        assert_eq!(
            (ff.app.as_str(), ff.direction, ff.device.as_deref()),
            ("Firefox", Direction::Playback, Some("alsa_output.pci-0000_00_1f.3.analog-stereo"))
        );
        // a browser renaming its stream (the page's title) is not a new model
        let mut g = desk();
        g.nodes.get_mut(&80).unwrap().props.insert("media.name".into(), "A video – 0:01".into());
        assert_eq!(g.sound(), m);
        let z = m.streams.iter().find(|s| s.node == 82).unwrap();
        assert_eq!(z.app, "Zoom", "the client's name when the node has none");
        // no default: no output, but the list is there
        let mut g = desk();
        g.default_sink = Some("gone".into());
        assert!(g.sound().output.is_none());
        assert_eq!(Graph::default().sound(), Model::default());
    }

    #[test]
    fn privacy_model_from_the_graph() {
        let p = desk().privacy();
        assert!(p.available && p.any());
        assert_eq!(p.microphone.len(), 1, "{:?}", p.microphone);
        let zoom = &p.microphone[0];
        assert_eq!(
            (zoom.name.as_str(), zoom.pid, zoom.binary.as_deref(), zoom.icon.as_deref()),
            ("Zoom", Some(200), Some("zoom"), Some("Zoom"))
        );
        assert_eq!(zoom.streams, [81, 82], "two streams of one app are one entry");
        // OBS records a monitor: not the microphone. Chromium's link is paused.
        assert!(!p.microphone.iter().any(|a| a.name == "OBS" || a.name == "Chromium"));
        assert_eq!(
            p.camera.iter().map(|a| (a.name.as_str(), a.streams.clone())).collect::<Vec<_>>(),
            [("Firefox", vec![91])]
        );
        assert_eq!(
            p.screen.iter().map(|a| (a.name.as_str(), a.streams.clone())).collect::<Vec<_>>(),
            [("OBS", vec![96])]
        );
        // nothing linked: nothing in use
        let mut g = desk();
        g.links.clear();
        assert!(!g.privacy().any());
    }

    #[test]
    fn pw_dump_arrays_apply_and_merge() {
        let mut g = Graph::default();
        g.apply_dump(&[
            json!({"id": 61, "type": "PipeWire:Interface:Node", "info": {"state": "suspended", "props": {
                "media.class": "Audio/Sink", "node.name": "alsa_output.a", "node.description": "Speakers", "object.serial": 2791},
                "params": {"Props": [{"volume": 1.0, "mute": false, "channelVolumes": [0.074087, 0.074087]}, {"device": "front:0"}]}}}),
            json!({"id": 40, "type": "PipeWire:Interface:Metadata", "props": {"metadata.name": "default"}, "metadata": [
                {"subject": 0, "key": "default.configured.audio.sink", "type": "Spa:String:JSON", "value": {"name": "bluez_output.x"}},
                {"subject": 0, "key": "default.audio.sink", "type": "Spa:String:JSON", "value": {"name": "alsa_output.a"}}]}),
            json!({"id": 31, "type": "PipeWire:Interface:Metadata", "props": {"metadata.name": "settings"}, "metadata": [
                {"subject": 0, "key": "default.audio.sink", "value": {"name": "not this one"}}]}),
            json!({"id": 90, "type": "PipeWire:Interface:Link", "info": {"output-node-id": 80, "input-node-id": 61, "state": "active"}}),
        ]);
        assert!(g.available);
        let n = &g.nodes[&61];
        assert_eq!((n.volume, n.muted, n.prop("object.serial")), (Some(0.42), Some(false), "2791"));
        assert_eq!(g.default_sink.as_deref(), Some("alsa_output.a"));
        assert_eq!(g.sound().output.unwrap().volume, 0.42);
        // an update without params keeps the volume; mute flips
        g.apply_dump(&[json!({"id": 61, "type": "PipeWire:Interface:Node", "info": {"state": "running", "params": {"Props": [{"mute": true}]}}})]);
        assert_eq!(
            (g.nodes[&61].volume, g.nodes[&61].muted, g.nodes[&61].state.as_deref()),
            (Some(0.42), Some(true), Some("running"))
        );
        assert_eq!(g.nodes[&61].name(), "alsa_output.a", "props kept");
        // metadata update: one key; a removal: no type
        g.apply_dump(&[json!({"id": 40, "type": "PipeWire:Interface:Metadata", "metadata": [{"subject": 0, "key": "default.audio.sink", "value": null}]})]);
        assert_eq!(g.default_sink, None);
        g.apply_dump(&[json!({"id": 90, "info": null}), json!({"id": 61, "info": null})]);
        assert!(g.links.is_empty() && g.nodes.is_empty());
        g.apply_dump(&[json!({"id": 40, "metadata": null})]);
        assert_eq!(g.default_meta, None);
    }

    #[test]
    fn native_metadata_values() {
        let mut g = Graph::default();
        g.set_default_meta("default.audio.source", Some(r#"{ "name": "alsa_input.x" }"#));
        g.set_default_meta("default.audio.sink", Some("plain_name"));
        assert_eq!(
            (g.default_source.as_deref(), g.default_sink.as_deref()),
            (Some("alsa_input.x"), Some("plain_name"))
        );
        g.set_default_meta("default.audio.sink", None);
        assert_eq!(g.default_sink, None);
    }

    #[test]
    fn the_splitter_finds_whole_arrays_across_reads() {
        let mut s = ArraySplitter::default();
        let text = "[\n  {\n    \"id\": 1, \"s\": \"a ] tricky [ \\\" string\"\n  }\n]\n[\n  { \"id\": 2 }\n]\n";
        let mut got = Vec::new();
        for chunk in text.as_bytes().chunks(5) {
            got.extend(s.feed(chunk));
        }
        assert_eq!(got.len(), 2);
        assert_eq!(got[0][0]["s"], "a ] tricky [ \" string");
        assert_eq!(got[1][0]["id"], 2);
        assert!(s.feed(b"\n").is_empty());
    }

    #[test]
    fn cubic_is_what_wpctl_prints() {
        assert_eq!(cubic(&[0.074087, 0.074087]), Some(0.42));
        assert_eq!(cubic(&[1.0]), Some(1.0));
        assert_eq!(cubic(&[]), None);
    }
}
