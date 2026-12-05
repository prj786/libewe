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
| `on_toggle(f)` | `bool`, the state asked for | Switch, Switch row, Checkbox; Accordion gets `(index, open)` |
| `on_change(f)` | the new value | value controls: Slider, Segmented control, Radio, Radio group, Tabs, Select, Combobox, Number stepper, Date picker, Time field, Calendar, Accent picker, Shortcut recorder |
| `on_select(f)` | the item picked | a list that picks one of its items: Side nav (`Id`), Step indicator (`index`), Table row checkboxes (`index, checked`; header box: `on_select_all(checked)`), Virtual list and grid (a `selection::Pick`: the click or key with its modifiers, for `Selection::apply`) |
| `on_activate(f)` | the item opened (`index`) | a list whose items open: Virtual list and grid (Enter, a double click); `focus::focusable` (`msg`: Enter/Space on one control) |
| `on_input(f)` / `on_submit(msg)` | text / — | text entry, as in iced: Text field, Search field, Combobox (`on_input` only) |
| `on_close(msg)` | — | whatever has a close: Dialog, Sheet, Popover, Toast (preview), Inline alert; and Select/Combobox menus closing |
| `on_clear(msg)` | — | a clear (`x`) button: Text field, Search field (also its first Esc), Shortcut recorder |

Event-specific verbs, each for one thing: `on_open` (a menu opened),
`on_release` (a slider drag ended), `on_sort` (a table header), `on_menu` (a
split button's arrow), `on_remove` (a tag's or file row's `x`), `on_copy` (a
key-value copy button), `on_back` (a header bar's back arrow), `on_choose` (a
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
picker's Add picture).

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

Never: a callback hidden in an adjective (`copyable(msg)`, `clearable(msg)`),
a noun (`back(msg)`), or two closures in one setter.

### Deliberate exceptions

- **Adders take `(label, message)`**: an item and what it does belong together —
  `Dialog::primary_action` / `secondary_action`, `Toast::action`,
  `Breadcrumb::item`, `TextField::trailing_action(icon, label, msg)`,
  `Combobox::chosen(values, on_remove)`.
- **Tasks are functions**: `virtual_list::scroll_to(id, index)`,
  `focus::to(id)` / `focus::reveal()`, `app::exit()`, and
  `Core::open_window(spec)` / `Core::close_window(id)` (they need the core).
- **Layers and subscriptions are functions**, not builders:
  `toaster(content, &toasts, Msg::Toast)`, `Toasts::view(on_event)`,
  `nav_shortcuts(order, on_select)` (a `Subscription`), `modal(base, dialog)`,
  `with_sheet(base, sheet)`, `with_popover(anchor, popover)`.
- iced's own widgets keep iced's signatures (`ewe::widget::{text_input,
  pick_list, …}` are re-exports, themed); the ewe components above are the
  ones that follow this page.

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

- **`IconSize`** (`xs` 12 … `4xl` 64): icon-sized things — Icon, Spinner
  (`sm` … `2xl`), Progress ring (`xl` 24, `2xl` 32, `3xl` 48 default, `4xl`
  drawn at the card's 96px).
- Kept on their own because they are neither: `AvatarSize` (six steps, 24 …
  96px), `DialogSize` (widths). Row height is `Density` (List rows and the
  Virtual list — a row with a description is `Tall`; `row_height(px)` for the
  rest), not a size; a Virtual grid takes `cell(Size)` and `gap(px)`; Table
  says `dense()`; Card and Empty state say `compact()`.

`widget::size` documents the table in code; a new component adds its row there
and here.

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

## Overlays: how they close

`on_close(msg)` is what every way of closing sends; two switches say which ways
there are:

| overlay | `close_button` | `close_on_outside_click` | Esc |
|---|---|---|---|
| Dialog | off | off (a click on the scrim does nothing) | closes (or the secondary action) |
| Popover | on (needs `on_close`) | on (off for a popover with a form) | closes |
| Sheet | on | on | closes |
| Toast | on with an action, off when busy | — (toasts time out) | — |
| Menu, Select, Combobox, Date picker | — | always | closes |

## Tooltips

One: `tooltip(content, tip)`, where `tip` is a `&str`/`String` (a label) or
`tip("Title").description(..).shortcut([..])`. An Icon button carries one by
itself (its label is its accessible name and tooltip). There is no other
tooltip helper.

## The runtime's words

- **Windows**: `App::view` is the main window; `App::view_window(core, window)`
  (default: `view`) draws any other, matching on `window.kind`;
  `App::window_title`, `window_opened`, `window_closed` follow the same
  pattern. `Core::open_window(WindowSpec::new("properties"))` is the only way
  to open one (the runtime frames it); `core.windows` lists them, the main one
  first. Sizes are remembered per kind (`Settings::remember_windows`,
  `WindowSpec::remember`).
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
6. A Simulator test for its keyboard path, and shots in both schemes.
