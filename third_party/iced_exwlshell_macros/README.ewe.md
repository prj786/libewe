# iced_exwlshell_macros 0.21.4, vendored for ewe

The crates.io release (repo `github.com/waycrate/exwlshelleventloop`, MIT):
`#[to_exwlshell_message]`, which adds iced_exwlshell's actions to an app's
message enum. Unchanged (`LICENSE` added: MIT, as the manifest says).

`ewe::shell` does not use it: its runtime wraps the app's messages in its own
type and turns surface changes into actions itself, so a libewe shell never
names a Wayland action. It is vendored with the rest of the release so the
`macros` feature of `../iced_exwlshell` resolves to this exact version. See
`../iced_exwlshell/README.ewe.md` for why the stack is vendored.
