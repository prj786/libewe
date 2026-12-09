# iced_exwlshell 0.21.4, vendored for ewe

The crates.io release of iced_exwlshell (repo
`github.com/waycrate/exwlshelleventloop`, crate `iced_exwlshell` 0.21.4, MIT):
iced 0.14's runtime on Wayland's "extra shells" — layer-shell surfaces,
xdg_popups on them, the session lock, input regions. It is what
`ewe::shell` (libewe, feature `shell`) runs on.

**Why vendored** (RFC-016 §4.1, §10): one main maintainer and an API that
moved 0.18 → 0.21 in seven months. libewe pins it here and owns it; an
upstream release is taken by diffing it against this copy, not by a version
bump.

The stack, all from the same upstream release, all in `third_party/`:

| crate | what | ewe's changes |
|---|---|---|
| `iced_exwlshell` | the iced runtime | one action: the text around the caret for the input method |
| `exwlshellev` | the Wayland event loop under it | a locker that exits keeps the session locked; the caret rectangle and the surrounding text reach the input method; `pace_refresh` (a redraw after a frame that was not presented waits a frame) (`ewe:` in `src/lib.rs`) |
| `iced_wayland_subscriber` | outputs, surfaces and lock state as a broadcast | none in the source |
| `iced_exwlshell_macros` | `#[to_exwlshell_message]` | none; `ewe::shell` does not use it (its runtime has its own message type), kept so the `macros` feature resolves to this release |

`waycrate_xkbkeycode` and `iced_exdevtools` (0.21.4, the same release) stay on
crates.io: small, and nothing to change in them.

What was changed in this crate:

- `ExWlShellCustomAction::SetSurroundingText { text, cursor, anchor }`
  (`src/actions.rs`, handled in `src/window.rs`): iced's `InputMethod`
  carries only the caret's rectangle, so `ewe::shell` sends the focused
  field's text and caret (libewe's text field reports them) through this
  action to text-input-v3's `set_surrounding_text`. The `#[to_exwlshell_message]`
  macro does not know it; only libewe's runtime sends it.
- `IcedNewPopupSettings::grab` (`src/actions.rs`, read in `src/window.rs`'s
  `NewPopUp`): whether the popup takes `xdg_popup.grab` — the default, as
  before. `ewe::shell` opens its tooltips as popups without one: a grab
  moves the pointer focus off the widget being hovered, and a tooltip must
  never take input or be dismissed by the compositor.
- **The frame report** (`src/frame.rs`, `src/window.rs`
  `handle_refresh_event`, `src/settings.rs` `on_frame`): with a hook in
  `ExWlSettings::on_frame` (a `FrameHook`), every draw ends in a
  `FrameReport` — the window and unit, the physical size, the events, the
  time of `update` (events + relayout), `draw` (the tree into primitives +
  the preedit) and `present` (software: damage diff, raster, commit; wgpu:
  encode, submit, swapchain present — never the GPU's time), the
  `outcome` (Presented, Unchanged, Failed) and the surface's earliest
  unanswered input's age. Without a hook no clock is read and nothing is
  looked up; with one, `exwlshellev::enable_frame_timing` is called at
  start, and each unit is named after its window (`set_frame_label`) so
  the trace's shown line keys like its draw line. The consumer (libewe's
  shell runtime) prints the trace's draw lines and warns about slow frames.
- A frame the renderer did not present (`src/window.rs`, `draw`: libewe's
  `iced_tiny_skia` skips a frame that is the one on screen and does not call
  `on_pre_present`): no frame callback is requested, the present slot is
  handed back as usual, and a "next frame" redraw a widget asked for during
  that draw is paced to 16 ms (`exwlshellev`'s `pace_refresh`) — without a
  commit no frame callback would pace it, and a widget asking for frames
  that do not change would otherwise draw in a loop.
- `Cargo.toml`: the three sibling crates are `path` dependencies (each with
  `# ewe:`), so an app that depends on libewe gets this stack without patch
  lines of its own; the macro test (`tests/`) and the dev-dependencies are
  gone (the crate is not a workspace member and is not tested here).
- `LICENSE`: the crate tarball ships none; its `Cargo.toml` says MIT. The
  text is the standard MIT licence with the authors the manifest names.

Search for `ewe:` to see every change. `Cargo.toml.orig` is upstream's own
manifest (workspace-inherited), kept for diffing.
