//! Follow the device: put a headset on and the sound follows; take it off
//! and it goes back to where it was. `AudioState.qml`'s policy, moved here.
//!
//! WHY IT EXISTS. WirePlumber remembers the sink the person last picked
//! (`default.configured.audio.sink`) and keeps it for as long as it exists —
//! so once anyone chose "Speakers", a headset that connects later never
//! becomes the output, and one that disconnects can leave the default on a
//! node that is gone.
//!
//! - **Put on → follow.** A NEW sink that is worn (headset, headphones)
//!   becomes the default output; a new Bluetooth input, or one that is a
//!   headset's, becomes the default input. A new HDMI or USB box is not a
//!   request to hear through it: only wearables. Where the sound was before
//!   is remembered (once: a second headset does not overwrite it).
//! - **Taken off → back.** When the default device goes, wait 1.5 s — an
//!   A2DP ↔ HFP profile flip REPLACES a headset's nodes, and the new one
//!   arrives a moment later and simply takes over — then go back to where
//!   it was, else the built-in device, else any real one.
//! - **Nothing at startup.** The first graph (and the first after PipeWire
//!   comes back) is how things are, not something that just happened.
//!
//! An ACTOR, not a watcher: it changes the default device. Run it once, in
//! the shell.

use std::collections::BTreeMap;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use super::graph::{Graph, Node, output_kind};
use super::{Device, OutputKind};
use crate::Watch;

/// How long a vanished default waits for a replacement.
pub(crate) const GRACE: Duration = Duration::from_millis(1500);

/// What the policy decided: make this `node.name` the default.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Decision {
    Output(String),
    Input(String),
}

/// The policy's memory between graphs.
#[derive(Debug, Default)]
pub(crate) struct Follow {
    primed: bool,
    seen_sinks: BTreeMap<u32, String>,
    seen_sources: BTreeMap<u32, String>,
    default_sink: Option<u32>,
    default_source: Option<u32>,
    sink_before: String,
    source_before: String,
    restore_sink_at: Option<Instant>,
    restore_source_at: Option<Instant>,
}

fn wearable(n: &Node) -> bool {
    output_kind(n).wearable()
}

fn bt_input(n: &Node) -> bool {
    n.name().starts_with("bluez_input")
}

impl Follow {
    /// A new graph: what to do now.
    pub fn on_graph(&mut self, g: &Graph, now: Instant) -> Vec<Decision> {
        let mut out = Vec::new();
        if !g.available {
            // PipeWire went away: whatever comes back is "how things are"
            *self = Follow::default();
            return out;
        }
        let sinks: BTreeMap<u32, String> = g.sinks().map(|n| (n.id, n.name().to_owned())).collect();
        let sources: BTreeMap<u32, String> = g.sources().map(|n| (n.id, n.name().to_owned())).collect();
        let new_sinks: Vec<u32> = sinks.keys().filter(|id| !self.seen_sinks.contains_key(id)).copied().collect();
        let new_sources: Vec<u32> = sources.keys().filter(|id| !self.seen_sources.contains_key(id)).copied().collect();
        let mut sink_gone = self.default_sink.is_some_and(|id| !sinks.contains_key(&id));
        let mut source_gone = self.default_source.is_some_and(|id| !sources.contains_key(&id));
        self.seen_sinks = sinks;
        self.seen_sources = sources;
        let cur_sink = g.default_sink_node();
        let cur_source = g.default_source_node();
        if self.primed {
            for s in new_sinks.iter().filter_map(|id| g.nodes.get(id)) {
                if !wearable(s) {
                    continue;
                }
                if let Some(cur) = cur_sink
                    && cur.id != s.id
                    && self.sink_before.is_empty()
                    && !wearable(cur)
                {
                    self.sink_before = cur.name().to_owned();
                }
                out.push(Decision::Output(s.name().to_owned()));
                self.restore_sink_at = None;
                sink_gone = false;
                break;
            }
            for r in new_sources.iter().filter_map(|id| g.nodes.get(id)) {
                if !bt_input(r) && output_kind(r) != OutputKind::Headset {
                    continue;
                }
                if let Some(cur) = cur_source
                    && cur.id != r.id
                    && self.source_before.is_empty()
                    && !bt_input(cur)
                {
                    self.source_before = cur.name().to_owned();
                }
                out.push(Decision::Input(r.name().to_owned()));
                self.restore_source_at = None;
                source_gone = false;
                break;
            }
            if sink_gone {
                self.restore_sink_at = Some(now + GRACE);
            }
            if source_gone {
                self.restore_source_at = Some(now + GRACE);
            }
        }
        self.primed = true;
        if let Some(c) = cur_sink {
            self.default_sink = Some(c.id);
        }
        if let Some(c) = cur_source {
            self.default_source = Some(c.id);
        }
        out
    }

    /// When [`Follow::on_time`] wants to run next.
    pub fn deadline(&self) -> Option<Instant> {
        match (self.restore_sink_at, self.restore_source_at) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// Time passed: a default that is still gone goes back.
    pub fn on_time(&mut self, g: &Graph, now: Instant) -> Vec<Decision> {
        let mut out = Vec::new();
        if self.restore_sink_at.is_some_and(|t| t <= now) {
            self.restore_sink_at = None;
            out.extend(self.restore_sink(g));
        }
        if self.restore_source_at.is_some_and(|t| t <= now) {
            self.restore_source_at = None;
            out.extend(self.restore_source(g));
        }
        out
    }

    fn restore_sink(&mut self, g: &Graph) -> Option<Decision> {
        let before = std::mem::take(&mut self.sink_before);
        let cur = g.default_sink_node();
        if let Some(c) = cur
            && self.seen_sinks.contains_key(&c.id)
            && wearable(c)
        {
            return None; // a device took over meanwhile
        }
        let mut want = None;
        let mut internal = None;
        let mut any = None;
        for n in g.sinks() {
            if n.name() == before {
                want = Some(n);
            }
            let k = output_kind(n);
            if k == OutputKind::Virtual {
                continue;
            }
            if internal.is_none() && k == OutputKind::Internal {
                internal = Some(n);
            }
            any = any.or(Some(n));
        }
        let pick = want.or(internal).or(any)?;
        (cur.is_none_or(|c| c.id != pick.id)).then(|| Decision::Output(pick.name().to_owned()))
    }

    fn restore_source(&mut self, g: &Graph) -> Option<Decision> {
        let before = std::mem::take(&mut self.source_before);
        let cur = g.default_source_node();
        if let Some(c) = cur
            && self.seen_sources.contains_key(&c.id)
            && bt_input(c)
        {
            return None;
        }
        let mut want = None;
        let mut internal = None;
        let mut any = None;
        for n in g.sources() {
            let name = n.name();
            if name == before {
                want = Some(n);
            }
            if name.ends_with(".monitor") || name.starts_with("ewe_cast") {
                continue;
            }
            if internal.is_none() && !name.starts_with("bluez_input") {
                internal = Some(n);
            }
            any = any.or(Some(n));
        }
        let pick = want.or(internal).or(any)?;
        (cur.is_none_or(|c| c.id != pick.id)).then(|| Decision::Input(pick.name().to_owned()))
    }
}

/// Runs the follow-the-device policy until the returned watch is dropped.
/// It CHANGES the default output and input (through
/// [`super::set_default`]); run one, in the shell.
pub fn follow_devices() -> Watch {
    follow_with(|d| {
        let r = match d {
            Decision::Output(n) => super::set_default(Device::Output(n)),
            Decision::Input(n) => super::set_default(Device::Input(n)),
        };
        if let Err(e) = r {
            eprintln!("ewe-system: follow the device: {e}");
        }
    })
}

/// The actor around [`Follow`], with what it does as a parameter.
pub(crate) fn follow_with(apply: impl Fn(&Decision) + Send + 'static) -> Watch {
    let (tx, rx) = mpsc::channel::<Graph>();
    let tx = std::sync::Mutex::new(tx);
    let sub = super::hub::subscribe(move |g| {
        let _ = tx.lock().unwrap_or_else(|e| e.into_inner()).send(g.clone());
    });
    let _ = std::thread::Builder::new().name("ewe-sound-follow".into()).spawn(move || {
        let mut policy = Follow::default();
        let mut graph = Graph::default();
        loop {
            let next = match policy.deadline() {
                Some(t) => rx.recv_timeout(t.saturating_duration_since(Instant::now())),
                None => rx.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected),
            };
            let decisions = match next {
                Ok(g) => {
                    graph = g;
                    policy.on_graph(&graph, Instant::now())
                }
                Err(mpsc::RecvTimeoutError::Timeout) => policy.on_time(&graph, Instant::now()),
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            };
            for d in &decisions {
                apply(d);
            }
        }
    });
    sub
}

#[cfg(test)]
mod tests {
    use super::super::graph::tests::{graph, node};
    use super::*;

    const SPEAKERS: &str = "alsa_output.pci-0000_00_1f.3.analog-stereo";
    const MIC: &str = "alsa_input.pci-0000_00_1f.3.analog-stereo";
    const HP_A2DP: &str = "bluez_output.AA_BB.1";
    const HP_HFP: &str = "bluez_output.AA_BB.headset-head-unit";
    const HP_MIC: &str = "bluez_input.AA:BB";
    const HDMI: &str = "alsa_output.pci-0000_01_00.1.hdmi-stereo";

    fn g(ids: &[(u32, &str)], sink: &str, source: &str) -> Graph {
        let nodes = ids
            .iter()
            .map(|(id, name)| {
                let class = if name.contains("input") { "Audio/Source" } else { "Audio/Sink" };
                let extra: &[(&str, &str)] =
                    if name.contains("headset") { &[("api.bluez5.profile", "headset-head-unit")] } else { &[] };
                node(*id, class, name, extra)
            })
            .collect();
        let mut g = graph(nodes, &[]);
        g.default_sink = Some(sink.into());
        g.default_source = Some(source.into());
        g
    }

    fn out(n: &str) -> Decision {
        Decision::Output(n.into())
    }

    #[test]
    fn nothing_happens_at_startup() {
        let mut f = Follow::default();
        let t = Instant::now();
        assert!(f.on_graph(&g(&[(1, SPEAKERS), (2, MIC), (3, HP_A2DP), (4, HP_MIC)], SPEAKERS, MIC), t).is_empty());
        assert_eq!(f.deadline(), None);
    }

    #[test]
    fn a_headset_put_on_is_followed_and_taken_off_goes_back() {
        let mut f = Follow::default();
        let t = Instant::now();
        f.on_graph(&g(&[(1, SPEAKERS), (2, MIC), (5, HDMI)], HDMI, MIC), t);
        // headphones come: output follows; the HDMI box is remembered
        let d = f.on_graph(&g(&[(1, SPEAKERS), (2, MIC), (5, HDMI), (3, HP_A2DP)], HDMI, MIC), t);
        assert_eq!(d, [out(HP_A2DP)]);
        // WirePlumber made it the default
        f.on_graph(&g(&[(1, SPEAKERS), (2, MIC), (5, HDMI), (3, HP_A2DP)], HP_A2DP, MIC), t);
        // A2DP → HFP: the node goes (WirePlumber falls back to the speakers),
        // the headset's HFP sink and its microphone come within the grace
        let d = f.on_graph(&g(&[(1, SPEAKERS), (2, MIC), (5, HDMI)], SPEAKERS, MIC), t);
        assert!(d.is_empty());
        assert_eq!(f.deadline(), Some(t + GRACE));
        let t2 = t + Duration::from_millis(400);
        let d = f.on_graph(&g(&[(1, SPEAKERS), (2, MIC), (5, HDMI), (6, HP_HFP), (7, HP_MIC)], SPEAKERS, MIC), t2);
        assert_eq!(d, [out(HP_HFP), Decision::Input(HP_MIC.into())]);
        assert_eq!(f.deadline(), None, "the new node took over: no restore");
        f.on_graph(&g(&[(1, SPEAKERS), (2, MIC), (5, HDMI), (6, HP_HFP), (7, HP_MIC)], HP_HFP, HP_MIC), t2);
        // taken off for good
        let d = f.on_graph(&g(&[(1, SPEAKERS), (2, MIC), (5, HDMI)], SPEAKERS, MIC), t2);
        assert!(d.is_empty());
        assert!(
            f.on_time(&g(&[(1, SPEAKERS), (2, MIC), (5, HDMI)], SPEAKERS, MIC), t2 + Duration::from_millis(100))
                .is_empty(),
            "not yet"
        );
        let d = f.on_time(&g(&[(1, SPEAKERS), (2, MIC), (5, HDMI)], SPEAKERS, MIC), t2 + GRACE);
        assert_eq!(d, [out(HDMI)], "back to where it was; the input is already the internal mic");
        assert_eq!(f.deadline(), None);
    }

    #[test]
    fn only_wearables_are_followed() {
        let mut f = Follow::default();
        let t = Instant::now();
        f.on_graph(&g(&[(1, SPEAKERS), (2, MIC)], SPEAKERS, MIC), t);
        assert!(f.on_graph(&g(&[(1, SPEAKERS), (2, MIC), (5, HDMI)], SPEAKERS, MIC), t).is_empty());
        let mut usb = g(&[(1, SPEAKERS), (2, MIC), (5, HDMI)], SPEAKERS, MIC);
        usb.nodes.insert(8, node(8, "Audio/Sink", "alsa_output.usb-FiiO-00.analog-stereo", &[]));
        assert!(f.on_graph(&usb, t).is_empty(), "a USB DAC is not worn");
    }

    #[test]
    fn a_vanished_default_with_nothing_remembered_goes_to_the_built_in_one() {
        let mut f = Follow::default();
        let t = Instant::now();
        // started with the headphones already the default: nothing remembered
        f.on_graph(&g(&[(1, SPEAKERS), (2, MIC), (5, HDMI), (3, HP_A2DP)], HP_A2DP, MIC), t);
        f.on_graph(&g(&[(5, HDMI), (1, SPEAKERS), (2, MIC)], HDMI, MIC), t);
        assert_eq!(f.on_time(&g(&[(5, HDMI), (1, SPEAKERS), (2, MIC)], HDMI, MIC), t + GRACE), [out(SPEAKERS)]);
    }

    #[test]
    fn pipewire_restarting_is_a_new_start() {
        let mut f = Follow::default();
        let t = Instant::now();
        f.on_graph(&g(&[(1, SPEAKERS), (2, MIC)], SPEAKERS, MIC), t);
        f.on_graph(&Graph::default(), t);
        // everything is "new" after the restart, but none of it is news
        assert!(f.on_graph(&g(&[(11, SPEAKERS), (12, MIC), (13, HP_A2DP)], SPEAKERS, MIC), t).is_empty());
    }
}
