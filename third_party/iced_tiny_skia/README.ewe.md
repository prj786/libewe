# iced_tiny_skia 0.14.1, patched for ewe

The crates.io release of iced's software renderer with these changes:

- A quad's **shadow** is part of the damage (`layer.rs`) and is clipped to the
  damage when it is drawn (`engine.rs`). Unpatched, every partial redraw
  painted a shadow again over the pixels around the damage — toasts, menus and
  dialogs went darker frame by frame, and a quad just outside the damage lost
  its shadow inside it.
- The **clip mask is filled once per clip** (`engine::adjust_clip_mask`
  remembers the bounds it holds, per mask — two windows drawn in turn on one
  thread have two masks): consecutive primitives clipped by the same
  bounds — every row straddling a scrolling list's edge, each of its cells,
  glyph runs and icons — no longer clear a window-sized mask each.
- **Damage regions are capped at 8** (`window/compositor.rs`): every region
  walks every layer again, so a scrolling grid of tiles that damaged 47–89
  rectangles a frame spent 40 ms on them where their bounding rectangle takes 9.
  `EWE_TS_TRACE=1` prints one line per frame (`ts-frame regions= area= layers=
  quads= text= prims= images=`) to see what a frame redraws.

- **A quad's shadow is computed only inside the damage region** (`engine.rs`,
  `draw_quad`). Upstream computed the whole shadow (an SDF and a smoothstep per
  pixel) for every damage region of every frame and then masked all but the
  region away: a panel's ~1.4 MP shadow at 2× cost 12.8 ms a frame against
  2.1 ms without it (RFC-016 Phase 0). Each pixel depends on its own position
  alone, so the pixels drawn are the same; a slider moving in Quick settings
  now computes its ~900 shadow pixels, not 95 040. Measured with
  `ewe-shell-demo` (Quick settings open, its slider moving 10× a second, 10 s,
  release build, nested Hyprland): 2.5–3.0 % CPU → 0.8–1.1 % at scale 1,
  9.5–11.9 % → 1.4 % at scale 2. `EWE_TS_TRACE=1` prints `shadow_px=` (shadow
  pixels computed in the frame).

- **A frame that is the one on screen is not presented** (`window/compositor.rs`,
  `present`): when nothing differs from the last frame presented (the same
  layers, the same background), no buffer is taken, nothing is damaged or
  committed, and `on_pre_present` is not called — the caller (libewe's
  `iced_exwlshell`) then hands the present slot back. Upstream presented
  every redraw, damage or not: a shell redraws every surface after every
  update, so a system model that changed something no surface shows made
  each bar and dock commit a full-surface damage, and the compositor
  composite them again. `EWE_TS_TRACE=1` prints `ts-skip unchanged` per
  frame not presented, and each drawn frame's `ts-frame` line ends with its
  damage rectangles (`damage=[(x, y, w, h), …]`, logical pixels): what made
  a frame that should have been the same differ.

- **Raw text and live paths compare by what they draw** (`layer.rs`,
  `Layer::damage`). Upstream's `Text::Raw` never equals another ("no proper
  way to compare raw buffers") and a group of live primitives
  (`draw_primitive_group`, what every live `Geometry` comes to) never equals
  another, so any surface with one of either — libewe's `typeset` (a bar's
  clock and workspace numbers, a dock's labels), an icon's strokes, a
  spinner's arc — was damage on every redraw: the frame above was never "the
  one on screen", every update rasterised the text again and committed, and
  a spinner anywhere on a bar repainted the bar's clock 60 times a second
  with it. A raw text is the same text when it is the same buffer
  (`Weak::ptr_eq`: the widget keeps its `Arc` and shapes a new one only when
  its content or font changes — the buffer is never mutated) at the same
  place, colour and clip; a group of live primitives is the same when its
  clip, transformation and primitives (path, paint, stroke; they derive
  `PartialEq`) are. libewe's `crates/libewe/tests/damage.rs` pins both (this
  crate is outside the workspace, so its own tests would not run in CI);
  `Item` is exported for it.

- **A quad costs what the clip sees of it** (`engine.rs`, `Reach`, `split`,
  `fill_ground`). Upstream rasterised a quad's whole path through the clip
  mask, however little of it the damage region held: a pane's rounded
  background under a scrolling list was a window-sized anti-aliased fill for
  every frame. The path is now cut to the clip (with a margin past the
  corners and the border), and where the clip sees only ground — no corner, no
  edge — a solid colour is a plain fill of those pixels with no path and no
  mask. A large clip that sees an edge too is drawn in up to five pieces, cut
  at whole pixels: the ground, and thin strips around it. A gradient keeps
  upstream's way, and so does a quad (or a shadow) wholly inside the clip:
  upstream draws that without the mask, and a mask rounds the coverage of a
  corner's edge 1 or 2 levels of 255 differently. The pixels are the same,
  byte for byte: the gallery's goldens hold, and the crate's own tests draw
  random quads both ways and compare (run them here with `cargo test --lib`;
  the crate is outside the workspace, so CI doesn't).
- **A new clip wipes only the clip before it** (`engine::adjust_clip_mask`),
  not the window-sized mask.
- **A picture drawn bigger than it is sits in its bounds** (`raster.rs`).
  Upstream places an image in whole pixels of the IMAGE: a 16 px one standing
  in for a 64 px one landed up to 3 px left of and above its bounds, and those
  pixels stayed on screen when the sharp one came (nothing repaints outside
  the bounds). At its own size or smaller nothing changed.
- **A glyph with nothing to draw is cached as such** (`text.rs`): upstream
  asked the font for every space again, in every frame.

  Measured with ewe Safe's list (`window/tests/scroll.rs` there: 2880×1800 at
  1.8, one wheel step a frame): 97–119 ms a frame → 5.4–5.6 ms, under the
  8.3 ms of a 120 Hz screen.

Search for `ewe:` to see the changes. libewe's workspace and the apps built on
it patch crates.io with this copy (`[patch.crates-io]`) until iced ships the
fix. Licence: MIT, iced's (`LICENSE`).
