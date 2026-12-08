# iced_wayland_subscriber 0.21.4, vendored for ewe

The crates.io release (repo `github.com/waycrate/exwlshelleventloop`, MIT):
the broadcast `iced_exwlshell` reports through — outputs added, changed and
removed, which output each surface is on, surfaces created, and the session
lock's state (locked, denied, finished). `ewe::shell` keeps its `Core`
(outputs, lock) from it. See `../iced_exwlshell/README.ewe.md` for why the
stack is vendored.

Changes: `Cargo.toml` takes `exwlshellev` from `../exwlshellev` (`# ewe:`);
`LICENSE` added (MIT, as the manifest says). The source is upstream's.
