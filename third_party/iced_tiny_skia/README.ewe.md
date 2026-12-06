# iced_tiny_skia 0.14.1, patched for ewe

The crates.io release of iced's software renderer with three changes:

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

Search for `ewe:` to see the changes. libewe's workspace and the apps built on
it patch crates.io with this copy (`[patch.crates-io]`) until iced ships the
fix. Licence: MIT, iced's (`LICENSE`).
