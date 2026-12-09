# AGENTS.md — libewe

libewe is ewe's UI toolkit: upstream **iced 0.14** (crates.io, MIT) with ewe's
design system, app shell and desktop integration — what libcosmic is to
COSMIC (RFC-014 in `ewe/docs/`). ewe apps will be rebuilt on it.

Read the workspace `../AGENTS.md` first (the ewe house rules). This file adds
what is specific to this repo.

## Layout

| path | what |
|---|---|
| `crates/ewe-theme/` | the theme engine (RFC-016 §7): scheme + accent → every v3 token, `theme-tokens.json`, `tokens.css`, and every toolkit's config (`ewe-theme toolkits`); the `ewe-theme` CLI, byte-identical to ewe's Python `bin/ewe-theme` (`tools/parity-ewe-theme.sh`); no UI toolkit |
| `crates/ewe-tokens/` | the v3 design tokens, typed; reads + watches `~/.config/quickshell/theme-tokens.json`, falls back to Ewe Dark/Light from `ewe-theme`; no UI toolkit |
| `crates/ewe-conf/` | `ewe.conf`'s one reader and writer (lib `ewe_conf` + the `ewe-conf` CLI, ported from ewe's Python tool and byte-identical to it): the schema as data (`ewe-conf schema` → JSON Schema), read, write, the key-by-key merge, sync (feature `sync`), the generated files; held to ewe's suites by `tools/parity-ewe-conf.sh` and to the Python tool by `tools/diff-ewe-conf.sh` |
| `crates/ewe-desktop/` | desktop integration, no UI toolkit: `ewe.conf` (read by dotted key, watched, written in process through the `ewe-conf` library), app state (`$XDG_STATE_HOME/<app-id>/`), XDG, desktop entries, icon theme, default apps (`mimeapps.list`, read only), open, `recently-used.xbel`, portals, notifications, Fluent i18n, panic → journal; libewe wraps it as `ewe::{desktop,dialog,notify,i18n}` |
| `crates/libewe/` (lib `ewe`) | the toolkit: `theme` (Theme + every iced Catalog), `font`, `icon`, `typography`, `widget/*` (components; `virtual_list` for data at scale), `focus` (Tab order, ring, scroll into view), `selection` (the selection model), `shortcuts` (the shortcut map), `app` (runtime: windows, remembered sizes, shortcuts); `API.md` is the builder vocabulary every component follows |
| `examples/gallery/` | `ewe-gallery` (every component, a real app) and `ewe-shot` (headless PNGs, golden hashes in `tests/golden/`); its `data` page is the 100 000-row list, the grid, the shortcut map and a second window |
| `examples/hello/`, `examples/notes/` | the smallest app, and a small real one (rail, list, editor, dialog, toast, search, settings, i18n) |
| `crates/cargo-ewe/` | `cargo ewe new / check / shot / lint`; the app templates are in `templates/` |
| `crates/libewe/src/test*` | `ewe::test` (feature `test-utils`): simulator helpers, pinned schemes, goldens, the shot runner |
| `crates/libewe/src/shell/` | `ewe::shell` (feature `shell`): layer-shell surfaces declared by the shell and reconciled by the runtime (`plan.rs`, pure and tested), measured before they open (`measure.rs`), input masks and popup anchors (`widgets.rs`), the focus grab (`grab.rs`, `protocols/`), the session lock, the redraw scope (`Shell::refresh`, `viewing.rs`: only the surfaces an update changed are measured, rebuilt and drawn); `examples/shell-demo` runs it |
| `third_party/` | vendored and patched crates, each with a `README.ewe.md`: `iced_tiny_skia` (damage, clip-mask cache, shadows inside the damage), `softbuffer` (ARGB8888), and iced_exwlshell 0.21.4's stack (`iced_exwlshell` — lazy user interfaces and the after-update redraw scope —, `exwlshellev`, `iced_wayland_subscriber`, `iced_exwlshell_macros`) |
| `tools/transfer-peer`, `tools/im-peer` | test peers for a nested compositor: drops, drags, a virtual pointer and keyboard; a stand-in input method |
| `docs/GUIDE.md` | the developer guide |
| `assets/fonts/` | Geist/Geist Mono static instances + Lucide.ttf (generated, see `tools/`) |
| `tools/` | `parity-ewe-theme.sh` (the Rust engine against ewe's Python one, byte for byte), `gen-lucide.py`, `font-instance.py` |

## The design system is the spec

The source of truth for every look is ewe's design system v3, in the ewe
repository (`github.com/prj786/ewe`, `design/system/`). Check ewe out beside
this repository (`../ewe`) and keep it on `origin/main`.

- `components/<Name>/README.md` — anatomy, sizes, states, behaviour, "What a build provides".
- `components/bundle.css` — the `ewe-*` rules: exact values, all in tokens.
- `view/<Name>.html` — the visual reference.
- `tokens.json`, `guidelines/40-implementation.md` — every token and its use.

When you need a value, look it up; never guess it. If a spec is silent, say
so in your report and pick the closest documented pattern.

## Rules

1. **Tokens only.** No raw colour, size or duration in a component. Paint
   comes from a theme class (`crate::theme::{Button, Container, Text, …}` —
   add a variant in `theme/catalog.rs` if a component needs a new paint, not a
   new `custom` closure — API.md lists the few left; a one-off solid fill is
   `Container::fill(_rounded)`);
   layout comes from `crate::theme::tokens()` (`t.size.control_md`,
   `t.shape.primary`, `t.motion.base()` …). Arithmetic on tokens is fine
   (`s.space_s + s.space_xs`), literals are not (exception: 0, 1.0 factors,
   and fixed layout constants a card states in px, like the 720px measure).
2. **One component, one card, one vocabulary.** Name the card in the module
   doc. Builders follow the existing pattern: a struct with chained setters +
   `impl From<X> for Element`. Match the card's "What a build provides" list
   using the words in [`crates/libewe/API.md`](crates/libewe/API.md): data in
   the constructor, callbacks as builders (`on_press`, `on_toggle`,
   `on_change`, `on_select`, `on_close`, `on_clear`; none = disabled),
   `size(ControlSize | IconSize)`, `FieldProps` for form controls,
   `close_button` / `close_on_outside_click` for overlays, one `tooltip`.
   Extend API.md before deviating from it.
3. **Both schemes, always.** Every component must read in Ewe Dark and Ewe
   Light. Components never branch on the scheme or mode — they read roles.
4. **No overshoot, no bounce.** Motion uses `t.motion.{fast,base,slow}()` and
   `ewe_tokens::Easing` (OutCubic / InOutCubic). The durations are as
   `ewe-theme` wrote them — the animation speed is already applied, never
   divide again. Under Reduce motion `base`/`slow` equal `fast` (fades keep
   their time) and anything that *moves* (a slide, a thumb, a zoom) takes
   `t.motion.travel(d)`, which is zero then. Stills use `Motion::still()`.
5. **Writing:** US English, sentence case, verbs on buttons
   (`design/system/guidelines/30-writing.md`).
6. Every CLI prints one JSON object and exits 0 (`ewe-shot` does).

## Verify before you report

```sh
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-features
# portals + notifications against a fake server on a PRIVATE bus (never your session):
EWE_DESKTOP_PRIVATE_BUS=1 dbus-run-session -- cargo test -p ewe-desktop --test bus -- --ignored
ICED_TEST_BACKEND=tiny-skia cargo run -q -p libewe-gallery --bin ewe-shot -- --out target/shots <page-slug>…
```

The gallery's pixels are checked against `examples/gallery/tests/golden`
(`ewe-shot --check examples/gallery/tests/golden`; CI does it). When a look
changes on purpose: `ewe-shot --update`, look at the PNGs, commit the hashes.
**CI's container is the reference** (Arch + the font packages an ewe install
has, `LANG=en_US.UTF-8`): a page with text in a script Geist lacks (the focus
page's Japanese line) takes its fallback face from the machine, and a dev box
with its own font setup can draw it a couple of pixels apart. When only such a
page differs locally, take the hash from CI's failing run (its
`golden-check-shots` artifact has the frames) rather than from your box.
A template change under `crates/cargo-ewe/templates/` is proven by generating
an app (`cargo run -p cargo-ewe -- new ewe-try --path . --dir /tmp/x`) and
running `cargo ewe check` and `cargo ewe shot` in it (CI does both layouts).

Then **look at the PNGs** (`target/shots/<page>-{dark,light}-tiny-skia.png`)
and compare with `view/<Name>.html` and the card. Overlays (menus, popovers,
dialogs, sheets, toasts) open with steps before the shot: `ewe-shot --tag menu
--click Options --key ArrowDown overlays` (`--click TEXT`, `--key NAME`,
`--point X,Y`; buttons further down a long page need a tall `--height`).
Shots render with Reduce motion, so nothing is caught mid-fade. Tooltips need
a hover delay and don't show — test behaviour with `iced_test::Simulator`
(`crates/libewe/tests/overlays.rs`); `find` cannot see a tooltip (iced's
tooltip overlay has no `operate`), so compare hovered frames with and without
it (`one_tooltip_takes_a_plain_label_or_a_rich_tip`).

## iced 0.14 facts that bite

- No min-height (or min-width): put a `space().height(h)` strut in a row (see
  `widget/list.rs`), or wrap the content in `widget::bounded(..)` with
  `.min_width` / `.max_width` / `.min_height` / `.max_height` (CSS's four).
  Never give a spacer a `Fixed(0)` side (`.width(0)`, `.height(0)`):
  `Row`/`Column::push` silently drop such children (`Size::is_void`,
  iced_widget 0.14.2) — leave the unused side `Shrink`.
- No text ellipsis in `text` (use `widget::ellipsis` for one-line labels) and
  no letter spacing (tracking).
- tiny-skia ignores an image's own clip bounds and border radius: a
  `ContentFit::Cover` picture spills out of its box unless drawn inside
  `renderer.with_layer(bounds)` (`widget::image` does it; wgpu clips anyway).
- `overlay()` is called again between layout and draw: an overlay that builds
  its own element must keep that element's `Tree` in the widget's state
  (`widget::drag`'s preview chip), or its text is laid out and drawn empty.
- iced 0.14 buttons cache their hover status on `RedrawRequested`: while a
  drag captures the pointer, update children with `mouse::Cursor::Unavailable`
  or the row under the pointer stays hovered.
- Only `text_input` / `text_editor` take keyboard focus upstream. libewe's
  `focus` layer adds the rest: wrap a control in `focus::focusable(..)
  .on_activate(msg)` and it is a Tab stop with the ring; the runtime's
  `focus::scope` handles Tab / Shift+Tab / Escape; `focus::group` the arrows.
  `iced_test::Simulator` never runs `Task`s, so keep focus logic in the tree
  (operations run from `update`), not in subscriptions, or it cannot be tested.
- `Font::with_name` needs a `&'static str`; the embedded faces are "Geist",
  "Geist Mono", "lucide".
- cosmic-text maps "sans-serif" to Open Sans: the runtime sets Geist as the
  default font explicitly; never rely on generic families.
- Hyprland draws no title bars (it answers server-side and draws only
  borders): apps draw their own header (`widget::shell::header_bar`).
- The bundled Lucide font mixes old and new names; `icon::codepoint` resolves
  both through `ALIASES`. A missing name draws `circle-help` and logs in debug.
- Animate with `crate::motion`. Loops, small tweens and timers are
  self-driven canvases (`motion::looping`, `motion::tweened`,
  `motion::timeline`): they ask for frames only while visible and moving,
  with no subscription and no message per frame. A timeout is one tick at its
  end (`iced::time::every(remaining)`, re-planned after each update — see
  `Toasts::subscription`), never a polling clock.
  Layout that changes over time keeps a `motion::Tween` in app state and
  subscribes to `motion::frames(animating)`. Reduce motion: tweens cut; working
  loops (spinner) run 3× slower; decorative ones (shimmer) stop.
- iced draws a layer's quads before its text, so a fill that must cover text
  (a badge on an icon) is drawn in `renderer.with_layer` — use
  `widget::paint::anchored`, which also lets it overflow like CSS `absolute`.
- A container's `clip(true)` only narrows the viewport its children get; an
  `image` ignores it, and the software renderer (tiny-skia, what `ewe-shot`
  draws with) ignores an image's own clip bounds and `border_radius` too. A
  covering picture (`ContentFit::Cover`) goes in `widget::paint::clipped`, a
  layer cut to its box; the rounded corners show on wgpu only.
- Most iced widgets settle their look (`status`) on `RedrawRequested`, not in
  `draw`: a widget that keeps events from its children (a picture of
  controls, `look_preview`) must still pass window events down, or buttons
  and fields draw disabled.
- `theme::scoped(tokens, || …)` builds a subtree under other tokens (layout),
  `theme::with_theme` paints it with them: previews of a look preset.
- A `Column`/`Row` takes on a `Fill` child's width when it is pushed; set
  `.width(Length::Shrink)` *after* the pushes for a max-content column (see
  `widget::key_value`). No negative margins: `Row::spacing` may be negative
  (avatar stacks).
- zbus's default `RequestName` flags are `AllowReplacement | ReplaceExisting |
  DoNotQueue`: a `connection::Builder::name()` that does not clear the first
  two lets every new process steal the name (`app/single.rs` clears them).
- The regular sheep mark's strokes vanish below ~48px; use the bold cut
  (`widget::shell::mark(size, true, …)`) for brand marks in rails and headers.
- **A shell redraws only what changed (`ewe::shell`, 2026-12-09).** iced's
  runtime rebuilds every window's view and redraws every window after every
  message; a shell with a bar per output, a dock and a 4K desktop layer paid
  that for every animation frame of a banner. The vendored `iced_exwlshell`
  now keeps each window's user interface in a slot that is either built or
  its cache, puts every built one back to its cache before an update (a view
  borrows the state), and rebuilds a view only when something reaches its
  window: a refresh, an input event, an operation. Which windows are
  refreshed after a batch of messages is the shell's answer to
  `Shell::refresh` (`Refresh::All` by default — always right —, or
  `Refresh::Only(ids)`), handed over as `Daemon::redraw_scope`; the runtime
  also re-measures a content-sized surface only when it is in the answer, and
  refreshes everything itself on a theme, output or lock change. A shell that
  answers less than everything must know what each view read:
  `ewe::shell::viewing::surface()` names the surface being measured, built,
  laid out, updated or drawn on this thread (iced_exwlshell publishes the
  current window, `redraw::current_window`), so a recorder can attribute a
  read to it — reads happen in `view`, in layout (`responsive`) and in draw
  (a canvas), and the marker covers all three. ewe-shell's `Ctx` is such a
  recorder (`ewe_shell_api::reads`). `EWE_SHELL_TRACE=1` prints a
  `"shell":"refresh"` line per update with the surfaces named (`"*"` for
  all) and a `"shell":"measure"` line per measurement; `=frames` adds a
  `"frame":"build"` line per view built, with its cost.
- **Widget operations never relayout or redraw.** After `widget::operate(..)`
  (a `scroll_to`, a focus task) iced draws with the layout it has. A widget
  whose layout depends on state an operation changed (the virtual list's
  offset) checks for the difference on `Event::Window(RedrawRequested)` and
  calls `shell.invalidate_layout()` there — `UserInterface::update` relayouts
  before the draw. Operations also run in order with `Outcome::Chain` (two
  passes: find, then act — `focus::reveal`).
- **A `scrollable` reports its children unscrolled** to operations: the
  content layout sits at the scrollable's origin and `translation` is the
  scroll; focusables inside report bounds in that space. `iced_selector`
  subtracts the translation for everything after a scrollable (and never adds
  it back). A widget that lays its children out already scrolled (the virtual
  list builds rows at their drawn position) must report `Vector::ZERO` as its
  translation or `Simulator::click` lands on the wrong row.
- **Building children in `layout`** (a virtual list, iced's `responsive`):
  `Widget::layout` takes `&mut self`, so rows can be built there and kept in
  the widget; their trees live in `tree.children`, kept by index so a row that
  stays visible keeps its state; `diff` must then be a no-op and `children()`
  empty. `overlay::from_children` needs the rows and the layout children 1:1.
- **An iced `button` without `on_press` has `Status::Disabled`** whatever the
  class says: a row that is selected but not itself clickable (its list
  handles clicks) must have a `(selected, Disabled)` arm in the catalog, or
  the fill disappears.
- **`keyboard::listen` / `on_key_press` only see keys no widget captured**;
  `text_input` captures what it uses (characters, its own Ctrl+A/C/V/X,
  arrows, Delete) and lets the rest through — so Ctrl+F reaches the shortcut
  map while typing, Delete does not. `event::listen_with` gets both with the
  `Status`, which is how `Shortcut::global` works.
- **`iced::daemon`** has no window of its own: the runtime opens the main
  window in `boot` with `window::open`, learns every window from
  `window::events()` (`Opened`, `Closed`, `Resized`) and quits with
  `iced::exit()` when the last closes. `window::is_maximized(id)` is a `Task`,
  so the remembered size is written only once that answer says "not
  maximized".
