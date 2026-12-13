# clipboard_wayland 0.2.2, patched for ewe

The crates.io release of clipboard_wayland (repo
`github.com/hecrj/window_clipboard`, Apache-2.0, `LICENSE`) — the Wayland
backend of window_clipboard, which is iced_winit's clipboard — with one
change, all of it in `src/lib.rs` (`ewe:` comments):

- **A process can serve the text clipboard itself.** `set_backend(connect)`,
  called once before the first window connects, makes every later
  `Clipboard::connect(display)` ask `connect` for a `Backend` (`load` /
  `store`, standard and primary); smithay-clipboard is created only when there
  is no backend or it declines. Without a backend the crate is upstream's.

## Why

On Hyprland (0.57.2) no drag from another app reached a libewe window, while
the same drag worked in cage. A libewe app had two `wl_data_device`s on its
connection: smithay-clipboard's (iced's text clipboard, made when the first
window opens) and the transfer worker's (`ewe::transfer`: drops, drags, the
files clipboard, made after it). Hyprland's `dataDeviceForClient`
(`src/protocols/core/DataDevice.cpp`) takes the **first** device of a client
— `std::ranges::find_if(m_devices, …)` — for a drag's `enter`/`data_offer`
(`updateDrag`) and for the selection (`setSelection`, `updateSelection`), so
every drag went to smithay-clipboard, which ignores drags, and files copied
in another app never reached `transfer::paste_files`. wlroots offers both to
every device of a client, which is why cage worked. `PrimarySelection.cpp`
looks a device up the same way.

libewe's runtime (`ewe::app::run`) calls `transfer::serve_text_clipboard`,
which sets a backend that hands iced's text clipboard to the transfer worker:
one data device (and one primary selection device) per app. The shell's
runtime does not set one (it keeps smithay-clipboard).

## Who patches

libewe depends on this crate directly and calls `set_backend`, so crates.io's
0.2.2 does not build with it. libewe's workspace and every app on libewe
patch crates.io with this copy, from the same source as libewe:

```toml
[patch.crates-io]
clipboard_wayland = { git = "https://github.com/prj786/libewe", rev = "…" }
```

`cargo ewe new` writes the line. The copy goes when window_clipboard (or
iced) lets an application replace the Wayland clipboard backend.

`cargo test --manifest-path third_party/clipboard_wayland/Cargo.toml`
(outside the workspace) runs the crate's one test: a backend serves every
connection and smithay-clipboard is never made.
