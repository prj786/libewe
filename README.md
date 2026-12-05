# libewe

The ewe toolkit: [iced](https://iced.rs) with ewe's design system, app shell
and desktop integration. What libcosmic is to COSMIC, libewe is to ewe.

```rust
use ewe::prelude::*;
use ewe::app::{App, Core};
use ewe::widget::{app_shell, list, list_row, page, side_nav, switch};

impl App for Settings {
    type Message = Message;
    const ID: &'static str = "ewe-settings";
    const NAME: &'static str = "ewe Settings";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");
    fn init(core: &Core) -> (Self, Task<Message>) { … }
    fn update(&mut self, core: &Core, m: Message) -> Task<Message> { … }
    fn view<'a>(&'a self, core: &'a Core) -> Element<'a, Message> {
        app_shell(
            side_nav(&SECTIONS, self.section).on_select(Message::Go).brand("ewe Settings").compact(core.compact()),
            page().title("Displays").push(list([
                list_row("Night light").tile("moon").trailing(switch(self.night).on_toggle(Message::Night)).into(),
            ])),
        )
    }
}

fn main() -> iced::Result { ewe::app::run::<Settings>() }
```

## What you get

- **The look, live.** Every colour, size, radius, type style and duration comes
  from the person's `theme-tokens.json` (scheme, accent, look presets, Text
  size, Increase contrast, Reduce motion). Change it in ewe Settings and every
  libewe window repaints, like the shell.
- **The design system's components** as iced widgets, every iced widget drawn
  with ewe classes.
- **The app shell**: rail, pane, page, header bar; the rail folds below 720px.
- **The runtime**: `--version` JSON, one instance per app over D-Bus, the
  Wayland app id, Geist and Lucide embedded.

## Build an app

```sh
cargo install --git https://github.com/prj786/libewe cargo-ewe
cargo ewe new ewe-notes        # a complete app: shell, settings, words, tests, screenshots, PKGBUILD, CI
cd ewe-notes && cargo run
cargo ewe check                # fmt, clippy, tests and the token lint, in one
cargo ewe shot                 # every view state in Ewe Dark and Ewe Light
```

**[The guide](docs/GUIDE.md)** goes from there: the App trait, tokens, the
components, layout, keyboard, motion, words, the desktop (`ewe.conf`, app
state, portals), testing with `ewe::test` and golden screenshots, packaging
for Arch, and porting a Tauri ewe app. Examples: `examples/hello` (the
smallest app) and `examples/notes` (a small real one). The API reference is
`cargo doc --open`.

## Run

```sh
cargo run -p libewe-gallery --bin ewe-gallery            # every component
ICED_TEST_BACKEND=tiny-skia cargo run -p libewe-gallery --bin ewe-shot -- --out target/shots
```

## Licence

libewe is free software: **GPL-3.0-or-later** (see `LICENSE`). Apps built on
it are GPL too. The bundled fonts keep their own licences: Geist and Geist
Mono are under the SIL Open Font License, Lucide under ISC
(`assets/fonts/GEIST-LICENSE`, `assets/fonts/LUCIDE-LICENSE`).

## Contributing

See `CONTRIBUTING.md`. The design system in ewe's repository
(`design/system/`) is the spec for every component.

