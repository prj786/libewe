# libewe API vocabulary

How every component's builder reads, so the next one reads the same. When a
card's "What a build provides" list names something, map it onto these words;
when a word here doesn't fit, add it here first (with the reason), then use it.

## Constructors take data, builders take callbacks

```rust
slider(0.0..=100.0, self.volume).on_change(Msg::Volume)
select(&LAYOUTS[..], self.layout.as_ref()).on_change(Msg::Layout).label("Keyboard layout")
switch(self.night).on_toggle(Msg::Night)
button("Install").primary().on_press(Msg::Install)
```

- A constructor takes what the control **shows** (its value, options, label),
  never what it **does**.
- **No callback means disabled.** A value control without `on_change`, a
  switch without `on_toggle`, a button without `on_press` is drawn disabled
  and takes no input. `disabled(bool)` exists where an app keeps the callback
  but needs the control inert.
- Every `on_press` and `on_toggle` has an `_maybe` twin taking an `Option`.

## Callback verbs

| verb | gets | used by |
|---|---|---|
| `on_press(msg)` | — | things that act: Button, Icon button, Group item, Split button (main part), Card, List row, Table row, Link, Tag, Menu item |
| `on_toggle(f)` | `bool`, the state asked for | Switch, Switch row, Checkbox; Accordion gets `(index, open)`, Tree view `(key, open)` |
| `on_change(f)` | the new value | value controls: Slider, Segmented control, Radio, Radio group, Tabs, Select, Combobox, Number stepper, Date picker, Time field, Calendar, Accent picker, Shortcut recorder; Split view (the side pane's size), Toolbar choice |
| `on_select(f)` | the item picked | a list that picks one of its items: Side nav (`Id`), Step indicator (`index`), Tree view (`key`), Table row checkboxes (`index, checked`; header box: `on_select_all(checked)`); Icon grid gets `(index, Modifiers)` — see Collections |
| `on_activate(f)` | the item opened (`index`) | a list whose items open: Virtual list and grid, Icon grid (Enter, a double click); `focus::focusable` (`msg`: Enter/Space on one control) |
| `on_input(f)` / `on_submit(msg)` | text / — | text entry, as in iced: Text field, Search field, Combobox (`on_input` only) |
| `on_close(msg)` | — | whatever has a close: Dialog, Sheet, Popover, Toast (preview), Inline alert; and Select/Combobox menus closing |
| `on_clear(msg)` | — | a clear (`x`) button: Text field, Search field (also its first Esc), Shortcut recorder |

Event-specific verbs, each for one thing: `on_open` (a menu opened),
`on_release` (a slider drag ended), `on_sort` (a table header), `on_menu` (a
split button's arrow), `on_remove` (a tag's or file row's `x`), `on_copy` (a
key-value copy button), `on_back` (a header bar's back arrow; a sheet's second step: its arrow and Esc), `on_choose` (a
drop zone's choose button), `on_custom` (the accent picker's custom swatch),
`on_month_change` (a calendar page), `on_start` / `on_held` / `on_cancel` /
`on_reset` (the shortcut recorder's recording), `on_paste` / `on_escape` (a
text field), `on_action` (a textarea, as iced's text editor; an App card's
button, with the `AppAction` it asks for — install, open, update, remove,
cancel), `on_command` (a Media player's controls: `PlayerCommand`),
`on_continue` (an Install wizard's Continue; its Back is `on_back`),
`on_join` (a Wi-Fi network: `(ssid, Option<password>)`), `on_reveal` (a
password's show/hide eye: `bool`), `on_enable` (Wi-Fi's "Turn on Wi-Fi"),
`on_accept` / `on_reject` (a Bluetooth pairing request's Pair or Allow / Cancel
or Deny, and Enter / Esc), `on_duplicate` / `on_export` (a Scheme card's menu;
its Remove is `on_remove`), `on_add` (a picker's "add" tile: Wallpaper
picker's Add picture), `on_details` (a Quick settings tile's chevron, and a
right click on the tile: open its page), `on_menu` also names a tray icon's
right click (its menu), `on_pin` / `on_lock` (a desktop widget's pin and lock,
each with the state asked for) and `on_hide` (its "Hide" chip).

### How the app-side cards map their "What a build provides"

- A card that *is a link* takes `on_press`: the App card's `onOpen` (the app's
  page), the Scheme card's `onSelect` (apply it). `on_open` stays "a menu
  opened".
- A block of settings whose parts change together takes **one value and one
  `on_change`** with the whole value: `wallpaper_picker(.., WallpaperSettings)`
  (picture, fit, follow the scheme, interval), `look_presets(Look)`,
  `accessibility_modes(AccessibilitySettings)`, `date_time_picker(DateTime)`.
  The widget sends the new whole value; the app writes what changed.
- The Settings page's Advanced accordion is `advanced_open(bool)` +
  `on_toggle(Fn(bool))`, as an accordion.
- A state the card names with several fields is one enum in the constructor or
  a `state(..)` setter: `AppState`, `WifiState`, `PairingRequest`.
- The widgets never read `ewe.conf` or the system: the app passes the data
  (schemes, wallpapers, networks, devices) and does the work.

A virtual list draws its rows itself from `|index| -> Element` and reports
picks with the modifiers held; rows get no `on_press` (see
`widget::virtual_list`). The **selection model** is `ewe::selection::Selection`
— anchor, cursor (`focus()`), `apply(Pick)` — the one place Ctrl/Shift
semantics live; a table's checkbox column feeds it `set(i, checked)`.

The content widgets add: `on_activate` (an icon grid tile opened: a double
click, Enter), `on_reorder` (a reorderable
list: `(from, to)`, the index the row ends at), `on_drop` / `on_drag` (a drag
area: a `Dropped { source, target, copy }`; a drag began `Some(key)` or ended
`None`), `on_drop_files` (a drag area: files from a system drag — another
app's, or one of ours after a handover — as `FilesDropped { target:
Option<key>, paths, text, position, copy }`; with it the area answers the
compositor per target and hands a files drag to the system at once),
`on_retry` (a status page's "Try again"), `on_link` (a Markdown
link: its URL). `on_copy` also names About's "Copy debug info" (it gets the
text to copy). A drag source that carries files says so with
`drag_source(..).files(paths)`; a drag area in a multi-window app says
`.window(Some(id))`.

Never: a callback hidden in an adjective (`copyable(msg)`, `clearable(msg)`),
a noun (`back(msg)`), or two closures in one setter.

### Deliberate exceptions

- **Adders take `(label, message)`**: an item and what it does belong together —
  `Dialog::primary_action` / `secondary_action` / `action` (another answer,
  a default button between them), `Toast::action`,
  `Breadcrumb::item`, `TextField::trailing_action(icon, label, msg)`,
  `Combobox::chosen(values, on_remove)`.
- **Tasks are functions**: `virtual_list::scroll_to(id, index)`,
  `focus::to(id)` / `focus::reveal()`, `app::exit()`, and
  `Core::open_window(spec)` / `Core::close_window(id)` / `Core::open_main_window()` (they need the core).
  `Combobox::chosen(values, on_remove)`, `About::link(label, msg)` /
  `license(spdx, msg)` (and `credit(role, names)`, data only).
- **Toolbars take tools**: `toolbar().push(tool(icon, label).on_press(..))`,
  `push(tool_choice(segments, value).on_change(..))`,
  `push(tool_element(element).overflow(tool(..)))`, `.separator()`,
  `.spacer()` — a tool is data, so it can be drawn inline or as a menu item.
- **Layers and subscriptions are functions**, not builders:
  `toaster(content, &toasts, Msg::Toast)`, `Toasts::view(on_event)`,
  `nav_shortcuts(order, on_select)` (a `Subscription`), `modal(base, dialog)`,
  `with_sheet(base, sheet)`, `with_popover(anchor, popover)`. `drag_area`
  is a layer too, but a builder (`drag_area(content).on_drop(..)`), and its
  sources and targets are wrappers: `drag_source(content, key)`,
  `drop_target(content, key)`. So is `menu_at(base, Some((MenuAt::Pointer,
  menu)))` — a menu the app holds in its state, opened at the pointer (the
  last right press inside `base`: a row asked for it), at a `Point`, or under
  a `Widget(id)` (the Menu key at the selection) — because a `Menu` has no
  close of its own: `.on_close(msg)`, `.from_keyboard(bool)` and
  `.placement(Placement::BelowEnd)` (a row's ⋯: end-aligned under it) are on
  the layer.
- **Transfers are functions in `ewe::transfer`**, not builders: `drops()` /
  `events()` (subscriptions: `DropEvent::{Enter, Motion, Leave, Drop}`,
  `DragOutcome`), `respond(Response)` (synchronous, cheap: the answer to the
  hovering drag), `start_drag(window, paths, Actions, Option<DragIcon>) ->
  Task<DragOutcome>`, `copy_files(paths, cut) -> Task<bool>`, `paste_files()
  -> Task<Option<FilesClip { paths, cut }>>`. The nouns are `Action` (what a
  drop does: `Copy` | `Move`), `Actions` (what a source allows: `Copy` |
  `Move` | `CopyOrMove`), `Payload { paths, text }` (what arrived).
- **Caches are app state with a `Task`**, like `Toasts`: `Images::load(source)`
  returns the `Task` that decodes off the UI thread, `Images::update(loaded)`
  takes its result, `Images::get(&source)` is what `image(..)` shows
  (`ImageState::{Loading, Ready, Failed}`); `Images::state(&source)` answers
  `None` for a source nobody asked for (or that was let go), so a list that
  draws a glyph until the picture is ready asks only for those.
- iced's own widgets keep iced's signatures (`ewe::widget::{text_input,
  pick_list, …}` are re-exports, themed); the ewe components above are the
  ones that follow this page. One is libewe's own under iced's name:
  `rich_text(spans)` / `rich_text![..]` (`ewe::widget::Rich`) draws exactly
  as iced's and keeps its builder (`size`, `line_height`, `font`, `width`,
  `height`, `center`, `align_x`, `align_y`, `wrapping`, `on_link_click`,
  `class` — paint is a class, so no `style` / `color`), and reports its words
  to operations (the whole line and each span), so `ewe::test`'s `has_text`
  finds them.

## The narrow tier

Below `NARROW_BELOW` (480px of window, `core.narrow()`) ewe's settings pages
give back room the way their `@media (max-width: 480px)` did. Each part says
so with a `bool`, as `compact(..)` does for the rail:

- `page().narrow(bool)`: 16px sides (`space-md`) instead of 24, a title that
  wraps instead of ending in an ellipsis.
- `list_row(..).wrap_trailing(bool)`: the trailing part (a value, badges, a
  meter) drops to a line of its own under the text, at the row's start, when
  the text would be narrower than `list::text_basis()` (`6 × control-md`)
  beside it — CSS `flex-wrap: wrap` with the text's `flex: 1 1 basis`. Wide
  enough, the row is drawn as without it. Usually with `wrap(true)` (title
  and description wrap).
- An inline alert's actions run on to another line when they don't fit, at
  any width (no setter).

## Sizes: `.size(..)` with one of two scales

- **`ControlSize`** (`sm`, `md`, `lg`, `xl`, `2xl`): for Button, Icon button
  and the input box it is the height (24 … 48px). Other cards use the same
  steps for *their* sizes and map them to their own table; a step a card
  doesn't have falls to the nearest one. Steps per component, default first:

  | component | steps |
  |---|---|
  | Button, Icon button, Button group, Split button | md, sm, lg, xl, 2xl |
  | Text field, Search field, Select, Combobox | md, sm, lg, xl, 2xl |
  | Segmented control | md, sm, lg |
  | Switch, Slider, Accent picker, Progress bar | md, lg |
  | Tabs | md, sm |
  | Tag, Kbd | sm, md (Tag) / sm, lg (Kbd) |

  The shell's parts have scales of their own, from their cards' "Sizes"
  tables: `BarSize` (`Small` 36 · `Normal` 40 · `Large` 48: bar modules,
  the workspace chip, the Quick settings button; `From<ControlSize>` maps
  md / lg / xl onto them) and `DockSize` (`Small` 40 · `Normal` 48 ·
  `Large` 64: launchers, window tiles).

- **`IconSize`** (`xs` 12 … `4xl` 64): icon-sized things — Icon, Vector icon
  (`vector_icon(name)`, the file kinds as paths: `.size(..)` or `.px(..)`,
  `.class(Text)` for the stroke, `.stroke_width(units)` on Lucide's 24-unit
  grid, `.fill(Tone, amount)` — data in setters, it has no callbacks), Spinner
  (`sm` … `2xl`), Progress ring (`xl` 24, `2xl` 32, `3xl` 48 default, `4xl`
  drawn at the card's 96px), App icon (`2xl` 32 default, `3xl` 48, `4xl` 64;
  `.px(..)` for another tile size).
- Kept on their own because they are neither: `AvatarSize` (six steps, 24 …
  96px; `Avatar::px(side)` for a side between them; the wash is
  `accent-subtle` for initials and `surface-hover` for an icon, and
  `neutral()` / `accent()` say otherwise), `DialogSize` (widths). Row height is `Density` (List rows and the
  Virtual list — a row with a description is `Tall`; `row_height(px)` for the
  rest), not a size; a Virtual grid takes `cell(Size)` and `gap(px)` — the
  cell's width is the least a column takes, and the columns stretch to share
  the width like CSS `repeat(auto-fill, minmax(w, 1fr))` (`stretch(false)`:
  exact cells, the block centred); Table says `dense()`; Card and Empty state
  say `compact()`. A card inside an app shell's pane says `in_pane(true)`:
  `surface-overlay` at rest, as the pane's lists are.

`widget::size` documents the table in code; a new component adds its row there
and here.

## Collections: selection is the app's

Tree view, Icon grid and the Reorderable list draw what they are given and
report what happened; none keeps a selection.

- `selected(..)` per item (or `Tree::selected(key)`) is drawn as given;
  `IconGrid::cursor(index)` says where the keyboard cursor starts.
- Icon grid: `on_select(index, Modifiers)` for a click, Space or an arrow
  (Ctrl + arrow only moves the cursor); the app's selection model turns
  Ctrl into toggle and Shift into extend. `on_activate(index)` opens.
- A grid of many items is a window of a virtual list: `first_index(n)` offsets
  every index it reports; `icon_grid::columns_for(width, cell, gap)` is the
  column count the virtual list must agree on.
- One Tab stop per collection (the cursor tile, the focused row); arrows move
  inside it.

## Field props: one set, one meaning

Every form control with the Field anatomy — Text field, Search field,
Textarea, Select, Combobox, Number stepper, Date picker, Time field, Radio
group, Shortcut recorder — carries a `FieldProps` and gets the same setters
from one macro (`field_props!(props, invalid)`):

| setter | meaning |
|---|---|
| `label(..)` / `label_maybe(..)` | the name above the box: 12px 500, sentence case, no colon |
| `optional(bool)` | "Optional" (italic, `text-muted`) at the right of the label |
| `helper(..)` / `helper_maybe(..)` | caption below the box; an error replaces it |
| `error(..)` / `error_maybe(..)` | what to do, in `danger` below the box, **and** the `danger` outline |
| `invalid(bool)` | the `danger` outline **alone** (the message is elsewhere) |

`error` is always a message; a flag is `invalid`. Checkbox and Radio have no
field anatomy (a group's message goes below the group) and take `invalid(bool)`.
Anything else goes in `field(control)`, which has the same setters.

The box's looks are adjectives taking a `bool`, not field props:
`read_only`, `secure`, `mono` (Text field) and `borderless` (Text field,
Search field: `surface-sunken` with no outline until focused or in error —
not in the card, it is ewe Files' filter and path field, `files.css`
`.fm-filter`).
A card that holds a Text field with other side padding than its size's says
so in pixels: `padding_x(px)` (the Notification card's reply field,
`space-s + space-xs`).

## Overlays: how they close

`on_close(msg)` is what every way of closing sends; two switches say which ways
there are:

| overlay | `close_button` | `close_on_outside_click` | Esc |
|---|---|---|---|
| Dialog | off | off (a click on the scrim does nothing) | closes (or the secondary action) |
| Popover | on (needs `on_close`) | on (off for a popover with a form) | closes |
| Sheet | on | on | closes (steps back with `on_back`) |
| Toast | on with an action, off when busy | — (toasts time out) | — |
| Menu, Select, Combobox, Date picker | — | always | closes |
| Menu the app holds (`menu_at`) | — | always | closes; choosing an item sends its message, then `on_close` |

## Tooltips

One: `tooltip(content, tip)`, where `tip` is a `&str`/`String` (a label) or
`tip("Title").description(..).shortcut([..])`. An Icon button carries one by
itself (its label is its accessible name and tooltip). There is no other
tooltip helper. In a shell runtime the same call is a popup surface of its
own against the hovered widget (`ewe::shell::tooltip`): a bar's tooltip
opens under the bar, a dock's over the dock, never inside a surface that
is only as tall as its content; `position` is the runtime's choice there.

## Working glyphs

A glyph that turns while something works is `icon::turning(name)`
(`refresh-cw`, `loader-circle`): the icon's Lucide paths on a self-driven
canvas, one turn per `motion::TURN`, frames only while it is on screen,
`.turning(false)` for the glyph at rest. The ring is the Spinner
(`spinner()`); a glyph is a glyph — never spin a font glyph by hand.

## Minimum and maximum sizes

iced has no `min-width` / `min-height`, and a container's `max_width` cannot
say "as wide as the content, but at least". `bounded(content)` is the CSS
pair for anything: `.min_width(px)`, `.max_width(px)`, `.min_height(px)`,
`.max_height(px)` (from tokens). The content is measured shrunk, clamped
(`min` wins, as in CSS), then laid out at that size; narrower than `min` it
stays packed at the start, at `max` its `Fill` parts share what is left (a
tab chip's `ellipsis` label truncates, its close button keeps its room —
`Fill` on every level down to the label).

## The runtime's words

- **Windows**: `App::view` is the main window; `App::view_window(core, window)`
  (default: `view`) draws any other, matching on `window.kind`;
  `App::window_title`, `window_opened`, `window_closed` follow the same
  pattern. `Core::open_window(WindowSpec::new("properties"))` is the only way
  to open one (the runtime frames it); `core.windows` lists them, the main one
  first. Sizes are remembered per kind (`Settings::remember_windows`,
  `WindowSpec::remember`).
- **Resident apps** (ewe Sync: a folder runner and the bar's feed for the
  whole session): `App::start_hidden(&Args)` starts with no window,
  `Settings::exit_on_close = false` keeps the process when the last window
  closes, `Core::open_main_window()` opens the main window again (or raises
  it); a second launch does that by itself before `App::activate`.
- **Shortcuts**: `App::shortcuts()` returns `Shortcuts::new([Shortcut::new("Ctrl+F",
  Msg::Find).label(..)])`; `.global()` fires while a field has the key; the
  map's `keys_for(&msg)` feeds `menu_item(..).shortcut(..)` and
  `tip(..).shortcut(..)`; `Shortcut::kbd()` is the caps. Super is refused.
  The combination type is `shortcuts::Keys` (= `widget::Shortcut`, the
  recorder's value).

## Paint and words

- **No painters in components.** A look is a class in `theme/catalog.rs`
  (`Button::TableRow { .. }`, `Container::CardState { .. }`); a one-off solid
  fill is `Container::fill(color)` / `fill_rounded(color, radius)` with the
  colour from the tokens. `Class::custom` is for apps and for paint that
  changes per frame (a toast fading). Still to move into the catalog: the
  button group's joined corners (`group_style`), the accent swatch ring, the
  date field's box, a loading button's rest look, and a few text-colour-only
  and outlined containers (steps, kbd, alert, segmented well, select error
  ring).
- **No message per frame.** Loops, small tweens and timers draw themselves
  (`motion::looping`, `tweened`, `timeline`); layout that moves keeps a
  `motion::Tween` (in app state with `motion::frames`, or in widget state like
  the sheet); a timeout is one tick at its end, not a polling clock.
- **No English in widgets.** Every label or accessible name a widget shows by
  itself is a `tr!("libewe-…")` id in `crates/libewe/i18n/{en,ka}/libewe.ftl`;
  new Georgian lines carry `# TODO: native review` until a native speaker
  checks them. The calendar's month and weekday names come from the catalogue
  too (`DateText::localized()`, the date widgets' default), and the Kbd caps
  print the named keys through it (`keycap_label`): nothing is left in code.

## Checklist for a new component

1. Name its card in the module doc; map "What a build provides" onto the verbs,
   sizes and field props above.
2. Data in the constructor, callbacks as builders, no callback = disabled.
3. `size(ControlSize | IconSize)`; add its steps to the size table.
4. A form control: `props: FieldProps` + `field_props!(props, invalid)`, and
   `props.wrap(..)` / `props.field(..)` to draw the anatomy.
5. Paint from catalog classes; words from the catalogue.
   (Content widgets added: `Button::GridItem`, `Container::{AppIcon,
   Placeholder, DropTarget, Lifted, SplitDivider, Quote}`.)
6. A Simulator test for its keyboard path, and shots in both schemes.

## The shell (`ewe::shell`, feature `shell`)

The same rules, for surfaces instead of windows:

- **A surface is data.** `Shell::surfaces(&self, &Core) -> Vec<Surface<M>>`
  returns every surface wanted now; the runtime opens, changes and closes to
  match (as `view` returns the widgets and iced diffs them). Hidden is left
  out. Constructors take what a surface *is* (`Surface::bar(output)`,
  `Surface::panel(name)`, `Surface::popup(name, parent, anchor)`); setters
  change its defaults (`layer`, `anchor`, `size`, `max_size`,
  `exclusive_zone`, `margin`, `keyboard`, `namespace`, `click_through`,
  `placement`).
- **Closing is the overlay vocabulary:** `on_close(msg)` is what every way of
  closing sends (Esc, the compositor dismissing a popup, an outside click),
  `close_on_outside_click(bool)` turns the outside click on for a panel.
- **The lock is a state, not a call:** `Shell::locked(&self) -> bool`,
  answered by `Shell::view_lock`, reported by `Core::lock` and
  `Shell::lock_changed`.
- **Wrappers are functions**, as layers are: `input_mask(content)`,
  `floating(content)` (padded by `shadow_room()`, masked to the content),
  `anchor(content, key)` (what a popup opens against).
- `SurfaceId { name, output }` is how `view` is told which surface it draws.
- **Popups**: `Placement` says where against the anchor — `Below`,
  `BelowEnd`, `BelowCenter` (a tray menu under its icon), `Above*` for a
  bottom strip, `Beside` (a submenu's flyout beside its row: to the right,
  the first row level with it, to the left when the right has no room).
  A popup's parent may be another popup (a flyout of a flyout). `grab(false)`
  makes one that takes no pointer grab (the runtime's tooltips): no focus
  change, no dismissal by the compositor, only the shell closes it.
- **Menus on surfaces of their own**: a `menu_item` that opens a flyout
  elsewhere says `.opens(true)` (the chevron), `.key(anchor)` (the row is a
  popup anchor), `.on_hover(msg)` (the pointer rested on it for `durBase`)
  and `.open(bool)` while its flyout shows; `.toggle(MenuToggle::Check(on) |
  Radio(on))` is a system menu's check box or option in the leading column,
  `.picture(element)` a leading picture that is not a Lucide glyph.
  `on_hover` is for such menus only — inside a window every published
  message closes the menu.
- **Tray items** take `on_press` (left), `on_menu` (right), `on_middle`
  (middle) and `on_scroll` (the wheel), as the SNI spec has four ways to
  poke an item.
