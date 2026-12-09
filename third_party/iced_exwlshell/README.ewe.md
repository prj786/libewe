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
| `iced_exwlshell` | the iced runtime | one action: the text around the caret for the input method; lazy user interfaces and a redraw scope asked after the update (`src/redraw.rs`, `src/user_interface.rs`); the frame trace |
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
- **The frame trace** (`src/window.rs`, `handle_refresh_event`): with
  `frames` in `EWE_SHELL_TRACE` one JSON line per draw (`"frame":"draw"`:
  the unit and iced window, the physical size, `update_ms`, `draw_ms`,
  `present_ms`, `presented`, and `input_ms` since the unit's earliest
  unanswered input — `exwlshellev` keeps it); a draw that was not presented
  and asked for no other frame clears that input.
- **Lazy user interfaces and the after-update redraw scope** (`src/redraw.rs`,
  `src/user_interface.rs`, `src/window.rs`). Upstream rebuilt every window's
  view (`UserInterfaces::extract_all` → `update` → `build` for each) and
  asked the compositor to redraw every window after every batch of
  messages; its `redraw_scope` read each message before the update and
  nobody set it. Now each window's user interface is a slot — built, or
  its cache —; `update_application` puts every built one back to its cache
  (a view borrows the state, so none may outlive an update) and `ui_mut`
  builds a view only when something reaches its window: a refresh, an
  input event, an operation. `Daemon::redraw_scope(Fn() -> Scope)` is asked
  once after the batch was applied and names the windows to refresh (`All`
  without it); a window outside the scope keeps its frame and its widget
  state. `redraw::current_window()` publishes the window being built,
  updated or drawn on this thread, with a generation, so a shell can
  attribute what a view reads. With `frames` traced a `"frame":"build"`
  line records every view built and its cost.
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
