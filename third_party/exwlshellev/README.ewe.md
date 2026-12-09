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
- **A refused lock never kills the shell** (`src/lib.rs`,
  `ExWlShellState::role_unbound`, `Shell::forget`, `remove_lock_units`).
  Hyprland 0.57 (`protocols/SessionLock.cpp`) marks a lock it refuses inert
  (`finished` before `locked`: another locker, or a dead one without
  `misc.allow_session_lock_restore`) and answers `get_lock_surface` on it by
  binding nothing. Upstream sent those lock surfaces' `destroy` anyway —
  "invalid object" — and the connection died with the shell (ewe-shell
  restarting under logind's LockedHint, 3 of 3 times in a nest). Now the
  surfaces of a refused lock are dropped without a request; their
  `wl_surface`s, which do exist, are destroyed as before.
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
- `Cargo.toml`: the `simpleshell` example and its dev-dependency are gone.
- `LICENSE`: MIT, as the manifest says (the tarball ships no licence file).
