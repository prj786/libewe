# exwlshellev 0.21.4, vendored for ewe

The crates.io release of exwlshellev (repo
`github.com/waycrate/exwlshelleventloop`, crate `exwlshellev` 0.21.4, MIT):
the calloop + wayland-client event loop under `iced_exwlshell` — layer
shell, xdg_popup, ext-session-lock-v1, fractional scale + viewporter,
text input, xdg-activation. See `../iced_exwlshell/README.ewe.md` for why the
stack is vendored.

Changes (search for `ewe:`):

- **A locker that exits keeps the session locked** (`src/lib.rs`,
  `Request::Exit`). Upstream answered an exit while locked with
  `unlock_and_destroy` (and let a pending lock land only to unlock it), so a
  shell that quit or restarted while the screen was locked opened the
  session. Now the lock is left alone and the connection closes: what
  ext-session-lock-v1 calls a dead locker, which the compositor keeps locked
  until a new locker takes over (Hyprland: `misc.allow_session_lock_restore`;
  ewe's `Lock.qml` retakes it today). A crash was already safe (the process
  dies without unlocking). Unlocking is only ever an explicit request.
- **The input method gets the caret and the text around it** (`src/lib.rs`,
  `ime_cursor_rect`, `ime_surrounding`, `resend_ime_state`,
  `set_ime_surrounding_text`). Hyprland sends text-input-v3 `enter` only once
  an input method binds, and upstream sent `set_cursor_rectangle` only when
  the caret moved — so the first rectangle was lost and the candidate list
  opened at the panel's left edge (RFC-016 Phase 0 IME spike). The last
  rectangle is now kept and sent again on `enter` and on every `enable`
  (which resets the text input's state); `set_surrounding_text` (never sent
  upstream) is sent the same way, at most 4000 bytes around the caret.
  Checked in a nested Hyprland with `tools/im-peer`: the candidate box lands
  under the caret, the IM reads `"abc" cursor 3`, then `"abcქართული" cursor 24`.
- **A redraw after a frame that was not presented waits a frame**
  (`src/lib.rs`, `ExWlGlobalShellState::pace_refresh`). libewe's software
  renderer does not present a frame that is the one on screen, so no commit
  and no frame callback follow it; a "next frame" refresh a widget asked for
  during that draw becomes a refresh 16 ms later (`iced_exwlshell` calls
  this) instead of drawing again at once in a loop.
- **Frame timing** (`src/lib.rs`): `enable_frame_timing` / `frame_timing`
  (an atomic the runtime sets at start when a frame report has a consumer —
  `iced_exwlshell`'s `ExWlSettings::on_frame`, which libewe registers for a
  `Shell::SLOW_FRAME` handler or the trace); while on, a unit keeps the
  earliest pointer/keyboard/touch message it has not presented yet
  (`input_at`, stamped in the event loop's `Targeted` arm of `run`, and
  forgotten right after `call_normal_dispatch` when the update asked for no
  frame — the arm only queues the event), stamps the commit
  (`request_next_present`), and answers `input_age` / `clear_input` (an
  unpresented draw that asked for no other frame) / `set_frame_label` (the
  runtime's window id, so the trace's shown line is keyed like its draw
  line). A frame callback that never comes is overwritten by the next
  commit's stamp. Off, none of it runs and nothing is kept.
- **The frame trace** (`frames_traced`, `EWE_SHELL_TRACE=frames` in the
  comma list): the `WlCallback` handler prints one JSON line per frame the
  compositor took (`"frame":"shown"`: `unit`, `win`, ms since the commit and
  since that input) — through `trace_line`, one `write(2)` per line from a
  thread-local buffer, a failed write ignored, `Ms` formatting a field as
  `null` or two decimals. The draw lines come from the report's consumer.
- `Cargo.toml`: the `simpleshell` example and its dev-dependency are gone.
- `LICENSE`: MIT, as the manifest says (the tarball ships no licence file).
