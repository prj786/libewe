//! ewe: what a frame cost. After every draw of a surface — presented, found
//! unchanged, or failed — the runtime builds a [`FrameReport`] and hands it
//! to the hook in [`crate::settings::ExWlSettings::on_frame`]. Nothing is
//! measured while no hook is set. The consumer decides what to do with it:
//! libewe's shell runtime warns about frames over a threshold
//! (`Shell::SLOW_FRAME`) and prints the frame trace (`EWE_SHELL_TRACE=frames`).

use std::time::Duration;

/// Whether the frame went out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameOutcome {
    /// Committed to the compositor; a frame callback follows.
    Presented,
    /// The renderer found it the same as the frame on screen (libewe's
    /// software renderer): no buffer, no commit.
    Unchanged,
    /// The compositor refused the present (`SurfaceError`); the runtime
    /// reconfigured, recreated or reported, and will draw again.
    Failed,
}

/// One drawn frame.
#[derive(Debug, Clone)]
pub struct FrameReport {
    /// The iced window drawn.
    pub window: iced_core::window::Id,
    /// Its Wayland-side unit.
    pub unit: exwlshellev::id::Id,
    /// The surface's size in physical pixels.
    pub width: u32,
    /// See `width`.
    pub height: u32,
    /// How many events the draw handled with its redraw request.
    pub events: usize,
    /// `UserInterface::update`: the events of the draw, and the relayout
    /// they ask for.
    pub update: Duration,
    /// `UserInterface::draw`: the widget tree into the renderer's
    /// primitives, and the input method's preedit.
    pub draw: Duration,
    /// `Compositor::present`: on the software renderer the damage diff, the
    /// raster and the commit; on wgpu the command encoding, the submit and
    /// the swapchain present — never the GPU's own time.
    pub present: Duration,
    /// Whether the frame went out.
    pub outcome: FrameOutcome,
    /// How long before the draw the surface's earliest unanswered input
    /// arrived, when there was one.
    pub input_age: Option<Duration>,
}

impl FrameReport {
    /// What the frame cost the UI thread: update + draw + present.
    pub fn cost(&self) -> Duration {
        self.update + self.draw + self.present
    }

    /// Whether the frame was committed.
    pub fn presented(&self) -> bool {
        self.outcome == FrameOutcome::Presented
    }
}

/// Where the runtime reports every frame it draws.
pub struct FrameHook(pub Box<dyn FnMut(&FrameReport)>);

impl FrameHook {
    /// A hook from a closure.
    pub fn new(f: impl FnMut(&FrameReport) + 'static) -> Self {
        FrameHook(Box::new(f))
    }
}

impl std::fmt::Debug for FrameHook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FrameHook")
    }
}
