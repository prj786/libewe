# softbuffer 0.4.8, patched for ewe

The crates.io release of softbuffer (repo `github.com/rust-windowing/softbuffer`,
MIT OR Apache-2.0, `LICENSE-MIT` / `LICENSE-APACHE`) with one change:

- **Wayland buffers are ARGB8888** (`src/backends/wayland/buffer.rs`, two
  places, `ewe:`). 0.4.8 hard-codes XRGB8888, so the compositor ignored the
  alpha tiny-skia writes: a layer surface drawn by iced's software renderer
  (`ewe::shell` — the bar, Quick settings with room for its shadow, a dock
  floating above the edge) was opaque black wherever nothing was painted.
  Upstream master has an `AlphaMode` for this (PR #321), not released yet.

App windows are not affected in practice: their background is opaque, so
every pixel's alpha is 255 either way. X11 is untouched.

libewe's workspace and the apps built on it patch crates.io with this copy
(`[patch.crates-io] softbuffer = { path = ".../third_party/softbuffer" }`)
until softbuffer releases AlphaMode; then this copy goes. Found by the
RFC-016 spike (`ewe-shell/spike`, shots `crop-argb-after.png` vs
`crop-tinyskia-argb.png`).
