# Building ewe apps with libewe

libewe is ewe's toolkit: [iced](https://iced.rs) 0.14 with ewe's design system,
app shell and desktop integration. An app built on it looks like the rest of
ewe, follows the person's scheme, accent, text size and Reduce motion while it
runs, and keeps the house rules without extra work.

This guide goes from nothing to a packaged, tested app. It is plain on
purpose; the API reference is `cargo doc --open` (start at the `ewe` crate).

1. [Getting started](#1-getting-started)
2. [The App trait and Core](#2-the-app-trait-and-core)
3. [Theming and tokens](#3-theming-and-tokens)
4. [The components](#4-the-components)
5. [Layout](#5-layout)
6. [Focus and keyboard](#6-focus-and-keyboard)
7. [Motion](#7-motion)
8. [Words (i18n)](#8-words-i18n)
9. [The desktop around the app](#9-the-desktop-around-the-app)
10. [Testing](#10-testing)
11. [Packaging for Arch and ewe-repo](#11-packaging-for-arch-and-ewe-repo)
12. [Porting a Tauri ewe app](#12-porting-a-tauri-ewe-app)
13. [Shell surfaces](#13-shell-surfaces)

---

## 1. Getting started

You need Arch with `rust` (cargo, clippy and rustfmt come with it). Install
the tool once:

```sh
cargo install --git https://github.com/prj786/libewe cargo-ewe
```

Make an app:

```sh
cargo ewe new ewe-notes                 # an app shell: a rail and two pages
cargo ewe new ewe-viewer --single       # one window: a header bar and content
cargo ewe new ewe-notes --name "ewe Notes" --path ~/src/libewe   # a local libewe checkout
```

The id (`ewe-notes`) is the binary name, the Wayland app id and the desktop
file name all at once. The name is what people see. Without `--path`, libewe
comes from git (`github.com/prj786/libewe`; `--branch`, `--tag` or `--rev`
pin it). `--path` is for working on libewe and the app together; switch back
to git before you push the app.

Every app on libewe carries one `[patch.crates-io]` line, and `cargo ewe
new` writes it — from the same source as libewe, the same rev when libewe is
pinned:

```toml
[patch.crates-io]
clipboard_wayland = { git = "https://github.com/prj786/libewe", rev = "…" }
```

It is libewe's copy of iced's Wayland clipboard backend, through which libewe
serves the text clipboard itself, so the app has one Wayland data device —
on Hyprland a second one meant no drag from another app ever reached it
(see *Files between apps*). Without the line the app does not build
(`set_backend` is missing from crates.io's `clipboard_wayland`).

What you get:

```text
ewe-notes/
├── Cargo.toml              libewe from git; libewe + test-utils for tests; the clipboard patch
├── src/main.rs             starts it: ewe::app::run
├── src/lib.rs              the catalogues; the app is a library so tests can build its views
├── src/app.rs              the App: state, Message, update, view
├── src/prefs.rs            what is saved where (app state, ewe.conf)
├── i18n/en/ewe-notes.ftl   English words
├── i18n/ka/ewe-notes.ftl   Georgian words
├── tests/ui.rs             the views under ewe::test
├── examples/shots.rs       the view states cargo ewe shot draws
├── data/                   desktop entry, icon, font licences
├── packaging/PKGBUILD      the Arch package
└── .github/workflows/ci.yml
```

Then:

```sh
cd ewe-notes
cargo run                  # the app; ewe-notes --version prints JSON
cargo ewe check            # fmt, clippy -D warnings, tests, the token lint — in one
cargo ewe shot             # every view state, Ewe Dark and Ewe Light → target/shots/*.png
```

Like every ewe tool, `cargo ewe` prints one JSON object and exits 0; `ok`
says whether it went well, and a failed step carries its output. CI reads it
with `jq -e .ok`.

Two small examples live in this repository: `examples/hello` (about thirty
lines) and `examples/notes` (a rail, a list, an editor, a dialog, toasts,
search and settings). The gallery (`cargo run -p libewe-gallery --bin
ewe-gallery`) shows every component.

## 2. The App trait and Core

An app is one type that implements `ewe::app::App`:

```rust
impl App for Notes {
    type Message = Message;                       // everything that can happen
    const ID: &'static str = "ewe-notes";         // binary = app id = StartupWMClass
    const NAME: &'static str = "ewe Notes";       // what people see
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    fn init(core: &Core) -> (Self, Task<Message>) { … }          // read saved things, build the state
    fn update(&mut self, core: &Core, m: Message) -> Task<Message> { … }
    fn view<'a>(&'a self, core: &'a Core) -> Element<'a, Message> { … }
    fn subscription(&self) -> Subscription<Message> { … }        // optional: timers, files, keys
}

fn main() -> ewe::iced::Result {
    my_app::i18n();
    ewe::app::run::<Notes>()
}
```

`ewe::app::run` does the rest:

- `--version` prints `{"ok":true,"name","product","version","toolkit"}` and exits.
- **One instance**: a second launch hands its arguments to the first
  (`App::activate`) and exits.
- **The window**: the app id, no client decorations (Hyprland draws borders;
  the app draws its header), Geist and Lucide loaded.
- **The live theme**: when the person changes scheme, accent or text size in
  ewe Settings, every window repaints.
- **Tab, Shift+Tab and Escape** work in every view.

An app that must keep running with no window (a sync service, a tray-less
resident: `myapp --hidden` from a login unit) says so: `App::start_hidden(&args)`
returns true for that launch, `App::settings()` sets `exit_on_close: false`, and
`core.open_main_window()` brings the window back (a second launch does it by
itself). Closing the window then leaves the process, its subscriptions and its
tasks running.

`Core` is what the runtime knows: `core.args` (the launch arguments;
`args.paths()` gives files as absolute paths), `core.window_size`,
`core.compact()` (true below 720px, when the rail folds to icons),
`core.narrow()` (true below 480px: `page().narrow(true)` gives back the
page's side padding and wraps its title, settings rows say
`list_row(..).wrap(true).wrap_trailing(true)` to drop a wide trailing part
under their text; an alert's actions wrap by themselves).
`App::settings()` changes the window's first size or turns single instance
off.

**The Elm way.** `view` only reads the state; `update` only changes it.
Anything that touches the world — a file, `ewe-conf`, the network — runs in a
`Task` that `update` returns, and its answer comes back as a message. That is
what makes the app testable: tests and screenshots never run tasks.

```rust
Message::Save => ewe::desktop::blocking(move || book.save_to(&path)).map(Message::Saved),
Message::Saved(Err(e)) => { self.toasts.push(toast(tr!("notes-not-saved", reason = e.to_string())).danger()); Task::none() }
```

`ewe::desktop::blocking` runs blocking work on its own thread when the task
runs. Don't call `ewe::desktop::unblock` in `update`: it starts the work the
moment it is called, even in a test that never runs the task. The `Task`s
libewe hands out (`set_conf`, `open`, the dialogs, notifications) all wait to
be run.

## 3. Theming and tokens

Every colour, size, radius, type style and duration comes from the person's
tokens (`~/.config/quickshell/theme-tokens.json`, written by `ewe-theme`).
**Never write a raw value.** A raw number won't grow with Text size or
Density; a raw colour won't follow the scheme or Increase contrast.

| you want | write |
|---|---|
| spacing, padding | `let s = ewe::theme::tokens().size;` then `s.space_xs`, `s.space_s`, `s.space_md`, `s.space_lg` … |
| a control's size | the component's `.size(ControlSize::Lg)`; an icon's `.size(IconSize::Md)` |
| a pane's width | `s.panel_sm`, `s.panel_md`, `s.panel_lg` |
| a radius, a border | `t.shape.primary`, `t.shape.rounded`, `t.shape.border_1` |
| text | the type helpers: `heading`, `body`, `body_strong`, `label`, `caption`, `overline`, `mono`, or `styled(Type::H3, …)` |
| a colour | a theme class: `.class(theme::Text::Secondary)`, `Container::Pane` … (the components already use the right ones) |
| a duration | `t.motion.fast()`, `base()`, `slow()` (as ewe-theme wrote them: speed already applied; under Reduce motion `base`/`slow` equal `fast`) — a movement takes `t.motion.travel(d)`, zero under Reduce motion |

Arithmetic on tokens is fine (`s.space_s + s.space_xs`); zero is fine. A
component never branches on dark or light: it reads roles. For a fixed scheme
(a fullscreen player, a lock screen) use `Theme::ewe_dark()`.

`cargo ewe check` runs the **token lint** over `src/`. It finds a raw
`"#rrggbb"`, `Color::from_rgb(…)`, `color!(…)`, a number as the whole argument
of `.padding(` `.spacing(` `.size(` `.text_size(` `.line_height(`
`.radius(`, and `Duration::from_millis(<n>)`. `cargo ewe lint` runs it alone.
A deliberate exception (a fixed layout constant a card states in pixels)
gets `// ewe-lint: allow` on its line, or on a comment line above it.

## 4. The components

Each component follows one card of ewe's design system
(`github.com/prj786/ewe`, `design/system/components/<Name>/README.md`; the
picture is `view/<Name>.html`). Builders read the same everywhere
(`crates/libewe/API.md`): **data in the constructor, callbacks as builders,
no callback means disabled**.

```rust
switch(self.night).on_toggle(Message::Night)
slider(0.0..=100.0, self.volume).on_change(Message::Volume)
button(tr!("install")).primary().on_press(Message::Install)
text_field(tr!("name-placeholder"), &self.name).label(tr!("name")).on_input(Message::Name)
```

Run the gallery to see them all: `cargo run -p libewe-gallery --bin
ewe-gallery` (`--page=controls` opens a page).

| module (`ewe::widget::…`) | card | gallery page |
|---|---|---|
| `button` — `button`, `icon_button` | Button, Icon button | Buttons |
| `button_group` — `button_group`, `split_button` | Button group | Form controls |
| `link` | Link | Display, Feedback |
| `text_field` — `text_field`, `search_field` | Text field, Search field | Form controls, Inputs |
| `textarea` | Textarea | Form controls |
| `field` — `field`, `FieldProps` | Field (label, helper, error) | Form controls, Inputs |
| `select` — `select`, `combobox` | Select, Combobox | Form controls |
| `switch` — `switch`, `switch_row` | Switch | Form controls, Lists |
| `choice` — `checkbox`, `radio`, `radio_group` | Checkbox, Radio | Form controls, Inputs |
| `slider` | Slider | Form controls, Inputs |
| `segmented` | Segmented control | Form controls, Feedback |
| `stepper` — `number_stepper` | Number stepper | Form controls |
| `shortcut` — `shortcut_recorder` | Shortcut recorder | Form controls |
| `accent_picker` | Accent picker | Form controls |
| `calendar`, `datetime` — `date_picker`, `time_field` | Calendar, Date and time picker | Calendar and pickers |
| `drop_zone` — `file_drop_zone`, `file_row` | File drop zone | Calendar and pickers |
| `drag` — `drag_area`, `drag_source`, `drop_target`, `reorderable` | (Places, Files: drags inside the app and files with other apps) | Drag and drop, Transfer |
| `list` — `list`, `list_row`, `section_header` | List row, Section header | Lists and settings |
| `table` | Table | Layout |
| `tabs` | Tabs | Layout |
| `accordion` | Accordion | Layout |
| `card` | Card | every page |
| `key_value` | Key–value list | Layout |
| `divider` | Divider | Display |
| `badge`, `tag`, `avatar`, `kbd`, `breadcrumb` | Badge, Tag, Avatar, Kbd, Breadcrumb | Display |
| `rich` — `rich_text`, `rich_text!` | (spans of text; iced's, reporting its words to tests) | Display |
| `alert` — `inline_alert` | Inline alert | Feedback |
| `empty_state` | Empty state | Feedback |
| `progress`, `progress_ring`, `spinner`, `skeleton`, `meter`, `steps` | Progress bar, Progress ring, Spinner, Skeleton, Meter, Step indicator | Feedback |
| `menu` — `menu_button`, `context_menu`, `menu_at` | Menu | Menus and overlays |
| `popover` | Popover | Menus and overlays |
| `tooltip` | Tooltip | Menus and overlays |
| `dialog` — `dialog`, `alert_dialog`, `modal`, `sheet`, `with_sheet` | Dialog, Sheet | Menus and overlays |
| `toast` — `toast`, `Toasts`, `toaster` | Toast | Menus and overlays |
| `shell` — `app_shell`, `side_nav`, `header_bar`, `page`, `window` | App shell, Side nav, Header bar | (every app) |
| `ellipsis` | one line that truncates | Keyboard focus |

iced's own building blocks (`column!`, `row!`, `container`, `scrollable`,
`text`, `text_editor` …) are re-exported from `ewe::widget` and already drawn
with ewe's classes. Icons are Lucide names: `icon("folder-open")`; a name the
bundled font lacks draws a question mark, so look at your screenshots. The
font has one stroke that grows with the glyph (4px lines at 48px); the file
kinds also come as paths, with the Icon card's 2px line from 32px up or a
stroke and fill of your own: `vector_icon("folder").px(36.0).stroke_width(1.5)
.fill(Tone::Accent, 0.22)` (`ewe::icon::vector_names()` lists them).

## 5. Layout

**An app shell** — a rail on the left, the content in a pane:

```rust
app_shell(
    side_nav(&self.nav, self.page).on_select(Message::Go).brand(Self::NAME).compact(core.compact()),
    page().title(tr!("displays")).description(tr!("displays-help")).push(list([...])),
)
```

Keep the rail's `Vec<NavGroup<Page>>` in the app state (built once, with
translated labels) and subscribe to `nav_shortcuts(nav_order(&self.nav),
Message::Go)` for Ctrl+1 … Ctrl+9. Below 720px wide the rail shows icons only.

**A single window** — a header bar over the content (viewers, players,
wizards): `window(header_bar(Self::NAME).action(icon_button(...)), content)`.

**A page** is a reading column: a title header, blocks 8px apart, at most
720px wide, scrolling. For two panes (a list beside an editor) build a `row!`
yourself and give the list `width(Length::Fill).max_width(s.panel_md)`; see
`examples/notes`.

**Minimum and maximum sizes.** iced has no `min-width`; `bounded` is CSS's
`min-width` / `max-width` (and heights) for anything. A tab chip that is as
wide as its label, at least 96px and at most `panel-sm`, its label
truncating at the maximum:

```rust
let chip = button(row![icon("folder"), ellipsis(title).width(Length::Fill), close].width(Length::Fill))
    .width(Length::Fill);                    // Fill on every level down to the label
bounded(chip).min_width(2.0 * s.control_2xl).max_width(s.panel_sm)
```

**Window-level layers** wrap the whole view, outermost last:

```rust
let shell = app_shell(nav, content);
let shell = with_sheet(shell, self.settings_open.then(|| self.settings_sheet()));
let shell = toaster(shell, &self.toasts, Message::Toast);
modal(shell, self.confirm.then(|| alert_dialog(tr!("delete-title")).danger()...))
```

Hyprland draws no title bars, so every window draws its own header
(`header_bar`, or the page title inside an app shell).

## 6. Focus and keyboard

Every ewe component is a Tab stop with a focus ring that shows for the
keyboard only; Enter and Space activate; the arrows move inside groups (the
rail, radios, tabs, segmented controls). The runtime puts every view in a
focus scope, so Tab, Shift+Tab and Escape need no code.

- A custom clickable thing: `focus::focusable(content).on_activate(msg)`.
- A row of things the arrows should walk: `focus::group(content)`.
- Move focus from `update`: `focus::to(id)`, `focus::next()`, `focus::clear()`.
- Start with focus on a control: `.autofocus(true)` (buttons and `focusable`).

Test the keyboard path of anything you build (see [Testing](#10-testing)):
`ui.tab()`, `ui.press(Named::Enter)`, then look at `ui.messages()`.

## 7. Motion

Motion confirms; it never decorates. Nothing bounces or overshoots, and
Reduce motion cuts transitions to nothing. The components animate themselves;
most apps write no motion code.

When you do:

- A spinner-like loop, a small tween or a timer line: a self-driven canvas
  (`motion::looping`, `motion::tweened`, `motion::timeline`). It asks for
  frames only while visible and moving — no subscription, no message per frame.
- Layout that moves (a panel sliding): keep a `motion::Tween` in the state,
  `tween.go(1.0, now)` when the target changes, read `tween.value(now)` in
  `view`, and subscribe to `motion::frames(tween.is_animating(now))`.
- A timeout: one tick at its end (`iced::time::every(remaining)`), never a
  polling clock.

Durations come from `t.motion.fast()` / `base()` / `slow()`.

## 8. Words (i18n)

Every word on screen goes through `tr!`, from Fluent catalogues embedded in
the binary:

```rust
// src/lib.rs
pub fn i18n() {
    ewe::i18n::set_app(ewe::i18n::Catalogue::new("ewe-notes")
        .embed("en", include_str!("../i18n/en/ewe-notes.ftl"))
        .embed("ka", include_str!("../i18n/ka/ewe-notes.ftl")));
}
// in a view
button(tr!("notes-new"))
caption(tr!("notes-count", count = self.notes.len()))
```

```ftl
notes-new = New note
notes-count = { $count ->
    [one] One note
   *[other] { $count } notes
}
```

- English is the source. Georgian comes next; a line nobody native has
  checked carries `# TODO: native review`. The generated `lib.rs` test fails
  when a language lacks an id.
- Prefix ids with the app's name (`notes-…`); libewe's own are `libewe-…`
  and you may use them (`libewe-cancel`, `libewe-close`).
- US English, sentence case, verbs on buttons ("Save", not "OK").
- The language is the machine's (Settings → Language), never `ewe.conf`.
- Georgian draws in Noto Sans Georgian (Geist has no Georgian) and is never
  uppercased.
- Desktop entries can't use Fluent: add `Name[ka]=` lines by hand.

## 9. The desktop around the app

### What to save where

| what | where | how |
|---|---|---|
| a choice the person makes and wants on every computer (a name, "show previews") | `ewe.conf`, under `apps.<app-id>.*` | read `ewe::desktop::conf().get_or(key, default)`; write `ewe::desktop::set_conf(key, &value)` (a `Task`) |
| what this app remembers on this computer (window size, last page, sort order) | app state, `$XDG_STATE_HOME/<app-id>/<name>.json` | `ewe::desktop::app_state().load_or_default("view")` / `.save("view", &v)` (in a `Task`) |
| the person's documents | `$XDG_DATA_HOME/<app-id>/` or where they chose | `ewe::desktop::xdg::data_home()`, `ewe::desktop::state::write_atomic` |
| a password, a token | the keyring | never `ewe.conf`: it syncs to the cloud |

**`ewe.conf` is written only through `ewe-conf`** — house rule 1.
`set_conf` runs `ewe-conf set <key> <json>`, which checks, writes, applies
and syncs; it refuses a key or value that names a secret before `ewe-conf`
even runs. Follow the file while the app runs with
`ewe::desktop::conf_changes().map(Message::ConfChanged)` — the person may
change it from ewe Settings or another computer. `apps.<app-id>.*` keys go to
ewe-conf's `apps` domain, which stores them and applies nothing heavy.

### Opening things

- `ewe::desktop::open(path_or_uri)` — the default app (`mimeapps.list`), else
  ewe's own chooser.
- `ewe::desktop::open_with(path)` — ask which app, every time.
- `ewe::desktop::show_in_folder(paths)` — select them in ewe Files.
- `ewe::desktop::add_recent(path, mime)` — Recent in the file picker.

### Files: open and save

The portal shows ewe's own picker:

```rust
ewe::dialog::open_file(OpenRequest::new(tr!("open-image")).filter(FileFilter::new(tr!("images")).mime("image/*")))
    .map(Message::Picked) // Option<Vec<PathBuf>>; None = cancelled
ewe::dialog::save_file(SaveRequest::new(tr!("save-as"))).map(Message::SaveTo)
```

### Files between apps: drops, drags, the files clipboard

On Wayland iced has none of this (winit 0.30 has no data device there);
`ewe::transfer` adds it with a worker on the app's own connection — the
app's only data device: the worker also serves iced's text clipboard (text
fields' copy and paste, `iced::clipboard::*`), because Hyprland offers a
drag, and the selection, to the first data device of a client only. The
runtime arranges it (`transfer::serve_text_clipboard`, before the first
window, and `transfer::attach` / `detach` for each window; an app with a
runtime of its own calls the first in `main` and the others as its windows
open and close — the worker refuses drags over a window it was not told
about); never
create a `wl_data_device` of your own on the app's connection, or drops stop
on Hyprland. A file manager wires it like this:

```rust
// view: one area around the pane; rows are sources that carry files,
// folders are targets; a system drag lights the target under it
drag_area(pane)
    .window(core.window)                      // which window (multi-window apps)
    .on_drop_files(Message::FilesDropped)     // from any app, or our own rows
    .on_drop(Message::Moved)                  // in-app drags that carry no files (pins)
drag_source(file_row, Item::File(id)).preview("file-text", &name).files(selection.paths())
drop_target(folder_row, Item::Folder(dir)).accept(dir_is_writable)

// update
Message::FilesDropped(FilesDropped { target, paths, copy, .. }) => {
    let into = target.map_or(self.current.clone(), |Item::Folder(d)| d);
    if copy { self.copy(paths, into) } else { self.move_(paths, into) }
}
Message::Copy(cut) => transfer::copy_files(selection.paths(), cut).map(Message::Copied),   // Ctrl+C / Ctrl+X
Message::Paste => transfer::paste_files().map(Message::Pasted),                             // Ctrl+V
Message::Pasted(Some(FilesClip { paths, cut })) => if cut { self.move_(paths, here) } else { self.copy(paths, here) },
// subscription: how our drags out ended (refresh after a move)
transfer::events().map(Message::Transfer)
```

The area answers the compositor per position (accept over a writable
folder, "no drop" elsewhere; Ctrl held asks for a copy), and a drag that
starts on a row with `files(..)` is handed to the system at once with the
chip as its icon, so it can land in another app or back on one of the
area's folders — one drop path. `transfer::drops()` gives the raw events
(`Enter { position, mimes }`, `Motion`, `Leave`, `Drop { payload, action }`)
for an app without targets, answered with `transfer::respond(Response)`; a
`file_drop_zone` already works through it. `transfer::start_drag(window,
paths, Actions, icon)` starts a drag from app code while the button is held
(`transfer::scale_of(window)` is the scale an icon should be drawn at). The
clipboard goes through the seat selection (what every other app reads,
no privileged protocol); it offers GNOME's list, `text/uri-list`, KDE's cut
flag and plain text, and reads the same. On X11 drops still come from winit
and drags out do nothing. The gallery's Transfer page shows all of it.

### Notifications

```rust
ewe::notify::send(Notification::new(tr!("done")).body(name).action("open", tr!("open")))
// and the answers:
ewe::notify::events().map(Message::Notification)
```

### Command-line tools

Every CLI prints one JSON object and exits 0 (house rule 5) — `--version`
already does. An app that also answers flags (`--page=settings`) reads them
from `core.args` in `init` and in `activate`.

## 10. Testing

Add `test-utils` for tests only (the generated `Cargo.toml` does):

```toml
[dev-dependencies]
libewe = { git = "https://github.com/prj786/libewe", features = ["test-utils"] }
```

### Views under the simulator

`ewe::test` wraps iced's headless simulator with the ewe fonts, the runtime's
focus scope, the software renderer and a pinned scheme:

```rust
use ewe::test::{self, Named};

#[test]
fn enter_in_the_name_field_saves_it() {
    let pin = test::dark();                              // 1. pin the scheme (and English)
    let (app, core) = (demo(Page::Settings), test::core::<Demo>());   // 2. build the app
    let mut ui = pin.app(&app, &core);                   // 3. its view under test
    ui.click_id(NAME_FIELD);                             // focus a field by its id
    ui.type_text("Ana");
    ui.press(Named::Enter);
    assert!(matches!(ui.messages().last(), Some(Message::SaveName)));
}
```

- Pin first, then build: sizes, some colours and the language are read while
  the view is built. `test::light()` pins Ewe Light; both turn Reduce motion
  on. The pin also keeps parallel tests from switching the scheme under you.
- `click_text("Save")`, `click_id(id)`, `type_text`, `tab`, `shift_tab`,
  `press(Named::Escape)`, `press_with(key, Modifiers::CTRL)`, `has_text`
  (a text, a field's value, or `ewe::widget::rich_text` — its whole line or
  any one span: a bold name, a toast's `**bold**` part),
  `point_at`, `messages()`; `raw()` is the iced simulator for anything else
  (`ui.raw().find("Save")?.bounds()` for where something is drawn).
- Build the app with demo data (`Demo::new(prefs, view)`), never `App::init`,
  which reads the person's files.
- The simulator never runs `Task`s. Test what `update` does by calling it
  and looking at the view again:
  `let _ = app.update(&core, Message::NameSaved(Ok(())));`
- Another language: `test::language("ka")` while you hold a pin.

### Screenshots and goldens

`examples/shots.rs` lists the app's view states:

```rust
Shots::<Demo>::new()
    .golden_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden"))
    .state("home", || demo(Page::Home))
    .state("settings", || demo(Page::Settings))
    .push(State::new("narrow", || demo(Page::Home)).size(Size::new(600.0, 640.0)))
    .push(State::new("menu", || demo(Page::Home)).click("Options").key("ArrowDown"))
    .run()
```

```sh
cargo ewe shot                       # target/shots/<state>-<scheme>-tiny-skia.png
cargo ewe shot settings --scheme light
cargo ewe shot --update              # write tests/golden/<state>-<scheme>-tiny-skia.sha256
cargo ewe shot --check               # compare; CI does this
```

**Look at the PNGs** — in both schemes — before you write goldens. A golden
is the SHA-256 of a frame's pixels drawn by the software renderer
(`tiny-skia`, 2× scale), so it is the same on every machine with the same
fonts; the hashes are committed, the PNGs are not. When a check fails, the
report names the shot and the new PNG; if the change is meant, `--update`
and commit. A full `--update` also removes goldens of states that are gone.
Leave toasts out of goldens: their timer line moves.

In this repository, the gallery's goldens are in
`examples/gallery/tests/golden` (`ewe-shot --check examples/gallery/tests/golden`;
`ewe-shot --update` after a component changed on purpose).

## 11. Packaging for Arch and ewe-repo

`packaging/PKGBUILD` builds the tagged release with cargo (`--locked`, so
commit `Cargo.lock`) and installs the binary, the desktop entry
(`StartupWMClass` = the app id, so the dock and window rules match), the icon
and the licences of the faces libewe embeds (Geist: OFL, Lucide: ISC).

- The tag and the pkgver differ: tag `v0.2.0-beta` → pkgver `0.2.0beta`,
  which sorts below `0.2.0`. The archive follows the tag (`_tag`).
- `makepkg -si` in `packaging/` builds and installs it locally.
- Depends: `fontconfig`, `libxkbcommon`, `wayland`, `vulkan-icd-loader`;
  `noto-fonts` optional (Georgian). No webkit, no node.
- ewe's own apps are published through **ewe-repo** (the `[ewe]` pacman
  repository): tag the app, let its release workflow attach the package, then
  publish ewe-repo (see ewe's `ewe-release` checklist). New apps start in a
  private repository until the owner makes them public.
- Arch only. `pacman` for the system, eep for third-party apps; never a
  partial upgrade.

## 12. Porting a Tauri ewe app

The Tauri apps (ewe Settings, Komble, ewe Sync …) are Svelte + shadcn-svelte
in a WebKit window with a Rust back end. On libewe the whole app is Rust: the
back end stays, the front end becomes `view` + `update`.

### The checklist

1. `cargo ewe new <same app id>` (`--single` for a one-window app). Keep the
   id: the desktop file, window rules, the dock and app state all key on it.
2. Move the Rust back end in: the `#[tauri::command]` functions become plain
   functions (or a module) the app calls from `Task`s.
3. Write `Message` from the UI's events, the state struct from the Svelte
   stores, `view` from the components, page by page.
4. Move the words from the Svelte files into `i18n/en/<id>.ftl` (and `ka`).
5. Move `.dev-mock/` data into demo constructors; list the screens in
   `examples/shots.rs`; compare the PNGs with the old app's screenshots.
6. Write the keyboard tests the Svelte app never had.
7. Replace the PKGBUILD's npm/Tauri build with the generated cargo one; drop
   `webkit2gtk-4.1`, `gtk3`, `nodejs`, `npm` from the dependencies.
8. `cargo ewe check` green, goldens written, then release as before.

### Components

| Svelte / shadcn | libewe |
|---|---|
| `<Button>` (variant default/secondary/ghost/destructive) | `button(label).primary()` / default / `.ghost()` / `.danger()`, `.on_press(msg)` |
| icon-only button (`IconBtn`) | `icon_button("name", tr!("label"))` (the label is its tooltip and accessible name) |
| `<Input>`, `SearchField` | `text_field(placeholder, value).on_input(..)`, `search_field(..).on_clear(..)` |
| `<Textarea>` | `textarea(&content).on_action(..)` (the content lives in the state) |
| `<Switch>`, `ToggleRow` | `switch(on).on_toggle(..)`; a row: `list_row(..).trailing(switch(..))` or `switch_row` |
| `<Checkbox>`, `<RadioGroup>` | `checkbox`, `radio_group` |
| `<Select>`, `PickList`, `SelectRow` | `select(&options, selected).on_change(..)`, `combobox` |
| `<Slider>`, `SliderRow` | `slider(range, value).on_change(..)` |
| `Seg` (segmented) | `segmented([Segment::new(v, label), ..], selected).on_change(..)` |
| `<Card>`, `Group`, `Row` | `card()`, `list([...])` of `list_row(..)`, `section_header(..)` |
| `<Tabs>` | `tabs(selected).push(tab(..)).on_change(..)` |
| `<Dialog>`, `<AlertDialog>` | `modal(base, Some(dialog(..)))`, `alert_dialog(..).danger()` |
| `Sheet.svelte` | `with_sheet(base, Some(sheet(..)))` |
| `<DropdownMenu>`, `<ContextMenu>` | `menu_button(trigger, menu())`, `context_menu(content, menu())`; a menu in app state: `menu_at(base, Some((MenuAt::Pointer, menu()))).on_close(..)` |
| `<Popover>`, `<Tooltip>` | `popover`, `tooltip(content, "tip")` |
| toasts (sonner) | `Toasts` in the state, `toaster(..)`, `toast(..).action(..)` |
| `<Badge>`, `<Avatar>`, `<Separator>` | `badge`, `avatar`, `divider` |
| `<Skeleton>`, `<Progress>`, spinners | `skeleton`, `progress`, `spinner` |
| `<Table>` | `table(columns, rows)` with `table_column(..)` and `table_row(..)` |
| `KV` | `key_value` |
| `Alert.svelte` | `inline_alert` |
| `<ScrollArea>` | `scrollable` (a `page()` scrolls by itself) |
| `Page.svelte` | `page().title(..).description(..)` |
| `AccentPicker` | `accent_picker` |
| `Icon.svelte` (Lucide) | `icon("name")` |

### Patterns

| Tauri / Svelte | libewe |
|---|---|
| `invoke("cmd", args)` | `ewe::desktop::blocking(move || cmd(args)).map(Message::Done)` |
| `listen("event", …)` | a `Subscription` (`Subscription::run(stream)`) |
| Svelte stores (`writable`) | fields of the app's state |
| `$:` / `$effect` reacting to a store | the `update` arm that changes it |
| `tauri-plugin-store`, `localStorage` | app state (`ewe::desktop::app_state()`) — or `ewe.conf` if it should follow the person |
| `invoke("set_conf")` → `ewe-conf` | `ewe::desktop::set_conf(key, &value)` |
| theme-tokens.json watcher, `tokens.css`, Tailwind classes | nothing: the runtime follows the tokens; components carry the classes |
| `tauri-plugin-single-instance` | built in (`App::activate`) |
| `--version` handler | built in |
| `@tauri-apps/plugin-dialog` | `ewe::dialog::open_file` / `save_file` (ewe's own picker) |
| `@tauri-apps/plugin-opener` | `ewe::desktop::open` |
| WebKit drag and drop (`dragstart`, `drop`, `DataTransfer`), `navigator.clipboard` with files | `drag_area(..).on_drop_files(..)`, `drag_source(..).files(..)`, `ewe::transfer::{copy_files, paste_files}` |
| `decorations: false` + a drag region | nothing: Hyprland moves windows; draw a `header_bar` |
| `window.matchMedia` breakpoints | `core.compact()` (720px), `core.narrow()` (480px), `core.window_size` |
| `onkeydown` handlers | the focus layer, `nav_shortcuts`, or `iced::keyboard::listen()` in `subscription` |
| CSS transitions | the components' own motion; `motion::*` for anything new |
| `.dev-mock/` JSON | demo constructors used by tests and `examples/shots.rs` |

Things that do not port one to one: arbitrary CSS (a look that is not in a
card is a question for the design system first), HTML content (use `text`,
`rich_text`, `markdown`), and web views (an app that must show web pages keeps
a web view and is not a libewe app yet).

## 13. Shell surfaces

The desktop shell — the bar, the dock, Quick settings, notifications, the OSD,
the desktop widgets, the lock screen — is a libewe program too, on Wayland's
layer shell instead of windows: `ewe::shell`, behind the cargo feature
`shell` (an app that does not enable it never compiles any of it).

```toml
libewe = { git = "https://github.com/prj786/libewe", features = ["shell"] }

[patch.crates-io]
iced_tiny_skia = { git = "https://github.com/prj786/libewe" }
softbuffer = { git = "https://github.com/prj786/libewe" }
clipboard_wayland = { git = "https://github.com/prj786/libewe" }
```

The layer-shell runtime is iced_exwlshell 0.21.4 and its event loop,
vendored in `third_party/` (each with a `README.ewe.md`: origin, licence, our
changes); softbuffer is patched to ARGB8888 so software-rendered surfaces can
be see-through. The shell renders with tiny-skia unless `ICED_BACKEND` says
otherwise (CPU buffers, no GPU context per surface).

### The Shell trait

A shell answers what an app answers — `init`, `update`, `subscription` —
and two more questions, after every update: **which surfaces it wants now**
and **what each one shows**.

```rust
use ewe::prelude::*;
use ewe::shell::{self, Core, Shell, Surface, SurfaceId};

impl Shell for Desk {
    type Message = Msg;
    const ID: &'static str = "ewe-shell";
    const NAME: &'static str = "ewe";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    fn init(_: &Core) -> (Self, Task<Msg>) { (Desk::default(), Task::none()) }
    fn update(&mut self, _: &Core, msg: Msg) -> Task<Msg> { /* … */ Task::none() }

    fn surfaces(&self, core: &Core) -> Vec<Surface<Msg>> {
        let mut s: Vec<_> = core.outputs.iter().map(|o| Surface::bar(o.id)).collect();
        if let Some(out) = self.quick_settings {
            s.push(Surface::panel("quick-settings").on(out).on_close(Msg::CloseQs).close_on_outside_click(true));
        }
        s
    }

    fn view<'a>(&'a self, _: &'a Core, surface: &'a SurfaceId) -> Element<'a, Msg> {
        match surface.name.as_str() {
            "bar" => self.bar(surface.output.unwrap()),
            _ => shell::floating(self.quick_settings_panel()),
        }
    }
}

fn main() -> shell::Result { shell::run::<Desk>() }
```

The runtime reconciles: a surface that appears in the list opens, one that
changes moves, resizes or changes layer, one that disappears closes. Hidden
means **left out** — destroyed, not kept with an empty buffer. Per-output
surfaces follow hotplug by themselves: `core.outputs` gains and loses
outputs, `surfaces()` is asked again.

| constructor | defaults (each has a setter) |
|---|---|
| `Surface::bar(output)` | layer Top, top edge, full width, its content's height, reserves it, no keyboard |
| `Surface::dock(output)` | layer Top, bottom centre, content-sized, `window-gap` above the edge, reserves its height |
| `Surface::panel(name)` | layer Top, top right, content-sized, kept clear of the bar, keyboard on demand |
| `Surface::overlay(name)` | layer Overlay, bottom centre, content-sized, no keyboard |
| `Surface::desktop(name, output)` | layer Bottom, the whole output, ignores what others reserve |
| `Surface::popup(name, parent, anchor)` | an xdg_popup on `parent`, at the widget wrapped in `anchor(.., key)` |

Setters: `.on(output)`, `.layer(..)`, `.anchor(Edges::TOP | Edges::RIGHT)`,
`.size(Extent, Extent)` (`Content` · `Fill` · `Px`), `.max_size(..)`,
`.exclusive_zone(Zone::Auto | Respect | Ignore | Px)`, `.margin(Padding)`,
`.keyboard(Keyboard::None | OnDemand | Exclusive)`, `.namespace(..)`
(Hyprland's layer rules match it; `ewe:<name>` by default),
`.click_through(true)`, `.on_close(msg)`, `.close_on_outside_click(true)`,
`.placement(..)` for popups.

- **Sized to the content.** A `Content` axis is measured from the view
  before the surface opens (so its first frame is right) and again after
  every update — the text size or the theme changing resizes it. The view's
  root must be `Shrink` on that axis. Popups are measured, opened at their
  anchor `space-xs` off it, and moved when the anchor or the size changes.
- **Input.** `input_mask(box)` makes the box the surface's input region;
  everything else on the surface lets clicks through (QML's `mask: Region`).
  `floating(box)` pads the box by its shadow's reach (`shadow_room()`) and
  masks to it: a panel's shadow is never cut and never catches a click.
- **Closing.** `on_close` is sent by Esc (a key no control used), by the
  compositor dismissing a popup (a click outside), and — with
  `close_on_outside_click` — by a click anywhere else: the runtime holds a
  `hyprland-focus-grab-v1` grab on the panel and the bars (a click on a bar
  is not outside: the bar toggles its panels itself). On a compositor without
  it, losing the keyboard closes the panel. Then leave it out of `surfaces()`.
- **The lock.** `fn locked(&self) -> bool` says whether the session should be
  locked; the runtime locks (`ext-session-lock-v1`) and unlocks to match and
  draws `view_lock(core, output)` on every output, one plugged in while
  locked too. `core.lock` says where it stands; `lock_changed` hears the
  compositor (locked, denied, ended). A shell that exits or crashes while
  locked leaves the session locked — only an unlock opens it.
- **Comforts.** The ewe fonts with Geist as the default, the live theme, a
  focus scope per surface (Tab, Shift+Tab, Escape), motion, the catalogue,
  `--version`, input methods (the caret rectangle and the text around it are
  sent to the IM; a password field sends no text).

`EWE_SHELL_TRACE` set to anything prints one JSON line per surface opened,
mapped, changed and closed, with milliseconds since start (`ms`), the wall
clock (`t`) and, once mapped, the iced window (`win`). With `frames` in its
comma-separated list (`EWE_SHELL_TRACE=frames`) the **frame trace** is added:
one line per frame a surface drew (`"frame":"draw"`) and one per frame the
compositor took (`"frame":"shown"`), both keyed by `win`. A draw line's
`update_ms` is iced's `UserInterface::update` — the events of that draw and
the relayout they ask for; `draw_ms` is `UserInterface::draw` — the widget
tree into the renderer's primitives, plus the input method's preedit;
`present_ms` is `Compositor::present` — on the software renderer the damage
diff, the raster and the commit, on wgpu the command encoding, the submit
and the swapchain present, never the GPU's own time. `presented` says the
frame went out, `error` that the compositor refused it (the runtime draws
again); a frame that is neither was the one on screen already. `input_ms` is
how long before the draw the surface's earliest unanswered input arrived — a
motion that asked for no frame is forgotten once the update has decided. A
shown line's `commit_ms` and `input_ms` count from the commit and from that
input to the frame callback; a callback that never comes is overwritten by
the next commit's stamp. `surface` on a draw line is the surface's name once
it is mapped. ewe-shell's `tools/frames.py` reads a log into p50/p95/max per
surface. Two limits of `input_ms`: an input answered only by a `Task` that
completes later (a click that starts a command whose result redraws the
surface) is charged to no frame — the frame that shows the result reads
`null`; and an input on surface A answered by a NEW surface B (a click on
the dock that opens its popup) is not attributed to B's first frame — A's
own redraw, if any, carries it.

The same measurement feeds a shell's own **slow-frame warning**: set
[`Shell::SLOW_FRAME`] to a duration and [`Shell::slow_frame`] runs, on the UI
thread, for every frame whose update + draw + present is at or over it,
presented or not (`ewe::shell::FrameReport`: the surface once mapped, the
window, the physical size, the events, the three times, the outcome, the
input's age). Nothing is timed unless the threshold is set or the trace is
on.

`examples/shell-demo` is the whole thing in
400 lines: a bar per output, Quick settings, a tray menu, a dock, the merged
taskbar and the lock.

### The shell's parts

The cards the shell and its plugins draw are libewe components like any
other (`ewe::widget`), with goldens on the gallery's Shell page
(`ewe-gallery --page=shell`): `bar_strip`, `bar_module`, `bar_separator`,
`tray_item`, `quick_settings_button` with `status_glyph(Indicator::…)`,
`workspace_chip`, `quick_tile` / `quick_tile_small` / `quick_tiles` /
`quick_page_head`, `notification`, `osd`, `dock` / `dock_item` / `dock_app` /
`dock_window`, `desktop_widget`; a toast is `widget::toast` on an Overlay
surface.

### Trying it in a nested compositor

`ewe/.claude/skills/run-ewe/driver.sh` (with your own `HS_WORK` and
`HS_HEADLESS=1`) starts a nested Hyprland; stop the QML shell it starts (its
pid is in `$HS_WORK/state`) and run the shell with the nest's
`WAYLAND_DISPLAY` and `HYPRLAND_INSTANCE_SIGNATURE`. `tools/transfer-peer
pointer --extent W H click X Y` clicks in it (a virtual pointer), `wtype`
types into the surface that has the keyboard, and `tools/im-peer` is a
stand-in input method. Never point any of them at your own session.
