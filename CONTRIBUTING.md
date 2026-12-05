# Contributing to libewe

libewe is ewe's UI toolkit: iced with ewe's design system built in. Thank
you for helping.

## Before you write code

- **The design system is the spec.** Every component follows one card in
  ewe's repository: `design/system/components/<Name>/README.md` (anatomy,
  sizes, states, "What a build provides"), its `ewe-*` rules in
  `design/system/components/bundle.css`, and `view/<Name>.html` (the
  picture). Check ewe out beside this repository (`../ewe`). Look values up;
  never guess them.
- **Read `AGENTS.md`** (the rules, the verify loop, the iced facts that
  bite) and **`crates/libewe/API.md`** (the naming every builder follows:
  `on_press`, `on_toggle`, `on_change`, `on_select`, `on_close`;
  `ControlSize` / `IconSize`; field props).

## The rules in short

1. Tokens only: no raw colour, size or duration in a component. Paint from a
   theme class, layout from `theme::tokens()`.
2. Every component reads in Ewe Dark and Ewe Light; none branches on the
   scheme.
3. Keyboard first: every control is a Tab stop (`ewe::focus`), the ring
   shows for keyboard focus only.
4. Motion on the token durations, no overshoot; Reduce motion is honoured.
5. US English, sentence case; user-facing words go through `ewe::tr!`.
6. Every command-line tool prints one JSON object and exits 0.

## Check before you open a pull request

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
ICED_TEST_BACKEND=tiny-skia cargo run -q -p libewe-gallery --bin ewe-shot -- --out target/shots <page>…
```

Look at the screenshots of the pages you touched, in both schemes, and
attach them to the pull request. CI compares every gallery page with the
golden hashes in `examples/gallery/tests/golden`; when you change a look on
purpose, run `ewe-shot --update` and commit the new hashes with the change. A new component gets a gallery section and
tests (`iced_test::Simulator`: keyboard, clicks, the messages it sends).

## Licence

By contributing you agree that your work is released under
GPL-3.0-or-later, the licence of this repository.
