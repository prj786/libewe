//! Every iced widget `Catalog`, implemented for the ewe [`Theme`] with ewe classes.
//!
//! Values follow `design/system/components/bundle.css` (the `ewe-*` rules) and
//! the component READMEs; each class names the component it draws. Sizes that
//! are layout (heights, padding) live in the widget constructors in
//! `crate::widget`; what is here is paint: fills, outlines, radii, text colour.

use iced::widget::overlay::menu;
use iced::widget::{
    button, checkbox, container, markdown, pane_grid, pick_list, progress_bar, qr_code, radio, rule, scrollable,
    slider, svg, table, text, text_editor, text_input, toggler,
};
use iced::{Background, Border, Color, Padding, Shadow, border};

use super::{Theme, bg, color, outline, rounded, shadow};
use ewe_tokens::Rgba;

/// A boxed style function: the escape hatch every class has.
pub type StyleFn<'a, S, St> = Box<dyn Fn(&Theme, St) -> S + 'a>;

/// Top corners rounded by `top`, bottom corners by `bottom` (rows inside a
/// rounded card).
fn corners(top: f32, bottom: f32) -> border::Radius {
    border::Radius { top_left: top, top_right: top, bottom_right: bottom, bottom_left: bottom }
}

fn mix_toward(base: Rgba, toward: Rgba, amount: f32) -> Rgba {
    // The CSS mixes in OKLab; an sRGB mix is close enough at 12–24 % and keeps
    // this crate free of a colour-science dependency.
    base.mix(toward, amount)
}

// ---------------------------------------------------------------------------
// Button
// ---------------------------------------------------------------------------

/// What an icon button looks like at rest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IconVariant {
    /// Transparent until hovered.
    #[default]
    Ghost,
    /// `surface-raised` with a `border-strong` outline.
    Secondary,
    /// The `accent` fill.
    Primary,
}

/// Button classes: the Button and Icon button components, and every other
/// pressable surface that is a button underneath (nav items, list rows, menu
/// items, segments, tabs, cards, links).
pub enum Button<'a> {
    /// The one main action (`accent` fill, `on-accent` label).
    Primary,
    /// Other actions of equal weight (`surface-raised`, `border-strong`).
    Secondary,
    /// Low emphasis: Cancel, toolbar buttons (transparent).
    Ghost,
    /// Destructive actions that were confirmed first (`danger` fill).
    Danger,
    /// Icon button. `selected` is the toggle-on state; `round` is the media variant.
    Icon {
        /// The look at rest.
        variant: IconVariant,
        /// The round media variant.
        round: bool,
        /// Toggled on.
        selected: bool,
    },
    /// A side navigation item.
    Nav {
        /// The current page.
        selected: bool,
    },
    /// An interactive list row.
    Row {
        /// The row is selected.
        selected: bool,
    },
    /// A menu item.
    MenuItem {
        /// A destructive item.
        danger: bool,
    },
    /// One segment of a segmented control (`accent` = the accent variant).
    Segment {
        /// The chosen segment.
        selected: bool,
        /// The accent variant.
        accent: bool,
    },
    /// A tab label (the underline is drawn by the Tabs widget).
    Tab {
        /// The open tab.
        selected: bool,
    },
    /// An interactive card (`selected`: `accent-subtle` with an `accent-text` outline).
    Card {
        /// The card is selected.
        selected: bool,
        /// At rest on `surface-overlay` (a card in an app shell's pane) instead
        /// of `surface-raised`.
        pane: bool,
    },
    /// A text link (`quiet` = secondary text, underlined by the widget).
    Link {
        /// Secondary text instead of `accent-text`.
        quiet: bool,
    },
    /// A tag chip (`selected` = filter on). A tag with nothing to press (a
    /// chosen value) still looks at rest; only `disabled` draws it disabled.
    Tag {
        /// The filter is on.
        selected: bool,
        /// Draw it disabled.
        disabled: bool,
    },
    /// The 18px round `x` that removes a tag (also inside an input).
    TagRemove {
        /// The tag it sits on is selected.
        selected: bool,
    },
    /// A breadcrumb item: `text-secondary`, `surface-hover` on hover.
    Crumb,
    /// An accordion trigger: `surface-hover` / `surface-pressed`, its corners
    /// following the card's (`first`: top; `last`: bottom, while closed).
    AccordionTrigger {
        /// The first item: round the top corners.
        first: bool,
        /// The last item: round the bottom corners.
        last: bool,
    },
    /// A sortable table header: `text-muted`, `text-primary` when hovered or sorted.
    TableHeader {
        /// The table is sorted by this column.
        sorted: bool,
    },
    /// A table row: `accent-subtle` when selected, `surface-hover` and
    /// `surface-pressed` when `clickable`; the `last` row rounds its bottom
    /// corners into the card's.
    TableRow {
        /// The row is selected.
        selected: bool,
        /// The row can be pressed.
        clickable: bool,
        /// The last row.
        last: bool,
    },
    /// No chrome at all: for custom content that only needs a click.
    Plain,
    /// The inverted button on an `accent` banner (App card's featured
    /// banner): `on-accent` fill with `accent` text.
    Inverse,
    /// A large selectable card (Install wizard choices): `surface-raised` with
    /// a `border-subtle` outline, `surface-hover` on hover; `selected` gets
    /// `accent-subtle` and a 2px `accent-text` edge.
    Choice {
        /// Picked.
        selected: bool,
    },
    /// A picker tile that keeps its fill when picked (Scheme card):
    /// `surface-raised`, `surface-hover` on hover; `selected` is a 2px
    /// `accent-text` edge (1px border plus 1px inset).
    Pick {
        /// Picked.
        selected: bool,
    },
    /// A thumbnail frame (Wallpaper picker): a `border-subtle` outline,
    /// `text-muted` on hover; `selected` is a 2px `accent` border. No fill:
    /// the picture inside is padded by the edge so it never covers it.
    Thumb {
        /// Picked.
        selected: bool,
    },
    /// A tile of an icon grid (files, apps): transparent at rest,
    /// `surface-hover` / `surface-pressed`, `accent-subtle` when `selected`;
    /// a `drop` target adds a 1px `accent` outline on `accent-subtle`
    /// (FilePicker grid; Files' `.fm-tile.drop`).
    GridItem {
        /// Picked.
        selected: bool,
        /// Something is being dragged over it.
        drop: bool,
    },
    /// A bar module (`Bar` card, "Module states"): glyphs `text-secondary`
    /// and no fill at rest, `surface-hover` + `text-primary` hovered,
    /// `surface-pressed` + `text-primary` while its popup is `open`;
    /// `primary` radius. The workspace chip is one too (its number is
    /// `text-primary` by its own class).
    BarModule {
        /// Its popup (or the Overview, for the workspace chip) is open.
        open: bool,
    },
    /// A dock launcher (`Dock` card, "States"): `text-secondary` at rest,
    /// `surface-hover` / `surface-pressed` + `text-primary`, `accent-subtle`
    /// + `accent-text` while its panel is `open`; `primary` radius.
    DockItem {
        /// Its panel is open.
        open: bool,
    },
    /// A dock window tile: `surface-hover` hovered, solid `accent` behind the
    /// app icon for the focused window; `secondary` radius.
    DockWindow {
        /// The focused window.
        focused: bool,
    },
    /// The pin badge on an apps-panel tile (`Launcher panel` card #5): a
    /// round `surface-overlay` button with a 1px `border-subtle` and a
    /// `text-secondary` glyph, `border-strong` + `text-primary` hovered;
    /// `pinned`: `accent` with an `on-accent` glyph.
    PinBadge {
        /// The app is pinned.
        pinned: bool,
    },
    /// A dock workspace box (`Dock` card): a 1px `border-subtle` outline,
    /// `surface-hover` hovered; the current workspace's `accent-subtle` with
    /// an `accent` outline; `primary` radius. Glass: `glass-hover`.
    DockBox {
        /// The workspace the dock stands for.
        focused: bool,
    },
    /// A part of a Quick settings tile (`Quick settings tile` card): the part
    /// under the pointer fills with `surface-hover` (on: `accent-subtle`
    /// toward `accent`); the tile's own fill and edge are its container's
    /// ([`Container::QuickTile`]). `zone` picks the corners it rounds.
    QuickTile {
        /// The feature is on.
        on: bool,
        /// Which part of the tile.
        zone: TileZone,
    },
    /// A chip (`Desktop widgets` card, arrange mode): `surface-overlay`, 1px
    /// `border-subtle`, fully rounded; `on`: `accent-subtle`, `accent`
    /// outline, `accent-text`; `name`: solid `accent`, `on-accent`.
    Chip {
        /// The chip's setting is on (Pinned, Lock).
        on: bool,
        /// The widget's name chip (not a control).
        name: bool,
    },
    /// A notification in a list (`Notification center` card: "flat cards"):
    /// `surface-overlay`, no shadow, `surface-hover` under the pointer; the
    /// edge `danger` when critical, `accent` from your phone, else
    /// `border-subtle`; `rounded`.
    NotificationFlat {
        /// Critical.
        critical: bool,
        /// From your phone.
        phone: bool,
    },
    /// A style function, for apps and paint that changes per frame.
    Custom(StyleFn<'a, button::Style, button::Status>),
}

/// The parts of a Quick settings tile ([`Button::QuickTile`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TileZone {
    /// The whole tile (no details button, or a small tile).
    Whole,
    /// The toggle part, left of the details button.
    Main,
    /// The details button (`chevron-right`) at the right end.
    Details,
}

impl<'a> Button<'a> {
    /// A [`Button::Custom`] from a closure.
    pub fn custom(f: impl Fn(&Theme, button::Status) -> button::Style + 'a) -> Self {
        Button::Custom(Box::new(f))
    }
}

impl button::Catalog for Theme {
    type Class<'a> = Button<'a>;

    fn default<'a>() -> Self::Class<'a> {
        Button::Secondary
    }

    fn style(&self, class: &Self::Class<'_>, status: button::Status) -> button::Style {
        use button::Status::*;
        let t = self.tokens();
        let c = &t.color;
        let s = &t.shape;
        let bw = s.border_1;
        let base = |fill: Option<Rgba>, border: Option<Rgba>, text: Rgba, radius: f32| button::Style {
            background: fill.map(bg),
            text_color: color(text),
            border: match border {
                Some(b) => outline(b, bw, radius),
                None => rounded(radius),
            },
            shadow: Shadow::default(),
            snap: true,
        };
        let disabled_filled = |radius| base(Some(c.surface_raised), Some(c.border_subtle), c.text_disabled, radius);
        match class {
            Button::Primary => match status {
                Disabled => disabled_filled(s.primary),
                Hovered => base(Some(c.accent_hover), None, c.on_accent, s.primary),
                Pressed => base(Some(c.accent_pressed), None, c.on_accent, s.primary),
                Active => base(Some(c.accent), None, c.on_accent, s.primary),
            },
            Button::Secondary => match status {
                Disabled => disabled_filled(s.primary),
                Hovered => base(Some(c.surface_hover), Some(c.border_strong), c.text_primary, s.primary),
                Pressed => base(Some(c.surface_pressed), Some(c.border_strong), c.text_primary, s.primary),
                Active => base(Some(c.surface_raised), Some(c.border_strong), c.text_primary, s.primary),
            },
            Button::Ghost => match status {
                Disabled => base(None, None, c.text_disabled, s.primary),
                Hovered => base(Some(c.surface_hover), None, c.text_primary, s.primary),
                Pressed => base(Some(c.surface_pressed), None, c.text_primary, s.primary),
                Active => base(None, None, c.text_primary, s.primary),
            },
            Button::Danger => match status {
                Disabled => disabled_filled(s.primary),
                Hovered => base(Some(mix_toward(c.danger, c.text_primary, 0.12)), None, c.on_status, s.primary),
                Pressed => base(Some(mix_toward(c.danger, c.text_primary, 0.24)), None, c.on_status, s.primary),
                Active => base(Some(c.danger), None, c.on_status, s.primary),
            },
            Button::Icon { variant, round, selected } => {
                let r = if *round { s.full } else { s.primary };
                if *selected && status != Disabled {
                    return base(Some(c.accent_subtle), None, c.accent_text, r);
                }
                match (variant, status) {
                    (IconVariant::Ghost, Disabled) => base(None, None, c.text_disabled, r),
                    (IconVariant::Ghost, Hovered) => base(Some(c.surface_hover), None, c.text_primary, r),
                    (IconVariant::Ghost, Pressed) => base(Some(c.surface_pressed), None, c.text_primary, r),
                    (IconVariant::Ghost, Active) => base(None, None, c.text_secondary, r),
                    (IconVariant::Secondary, Disabled) => disabled_filled(r),
                    (IconVariant::Secondary, Hovered) => {
                        base(Some(c.surface_hover), Some(c.border_strong), c.text_primary, r)
                    }
                    (IconVariant::Secondary, Pressed) => {
                        base(Some(c.surface_pressed), Some(c.border_strong), c.text_primary, r)
                    }
                    (IconVariant::Secondary, Active) => {
                        base(Some(c.surface_raised), Some(c.border_strong), c.text_primary, r)
                    }
                    (IconVariant::Primary, Disabled) => disabled_filled(r),
                    (IconVariant::Primary, Hovered) => base(Some(c.accent_hover), None, c.on_accent, r),
                    (IconVariant::Primary, Pressed) => base(Some(c.accent_pressed), None, c.on_accent, r),
                    (IconVariant::Primary, Active) => base(Some(c.accent), None, c.on_accent, r),
                }
            }
            Button::Nav { selected } => match (selected, status) {
                (_, Disabled) => base(None, None, c.text_disabled, s.secondary),
                (true, _) => base(Some(c.accent_subtle), None, c.text_primary, s.secondary),
                (false, Hovered) => base(Some(c.surface_hover), None, c.text_primary, s.secondary),
                (false, Pressed) => base(Some(c.surface_pressed), None, c.text_primary, s.secondary),
                (false, Active) => base(None, None, c.text_secondary, s.secondary),
            },
            Button::Row { selected } => match (selected, status) {
                // a selected row keeps its `accent-subtle` fill when it is not
                // itself a click target (a virtual list handles the clicks)
                (true, Disabled) => base(Some(c.accent_subtle), None, c.text_disabled, s.secondary),
                (false, Disabled) => base(None, None, c.text_disabled, s.secondary),
                (true, _) => base(Some(c.accent_subtle), None, c.text_primary, s.secondary),
                (false, Hovered) => base(Some(c.surface_hover), None, c.text_primary, s.secondary),
                (false, Pressed) => base(Some(c.surface_pressed), None, c.text_primary, s.secondary),
                (false, Active) => base(None, None, c.text_primary, s.secondary),
            },
            Button::MenuItem { danger } => match (danger, status) {
                (_, Disabled) => base(None, None, c.text_disabled, s.secondary),
                (true, Hovered | Pressed) => base(Some(c.danger_subtle), None, c.danger, s.secondary),
                (true, Active) => base(None, None, c.danger, s.secondary),
                (false, Hovered) => base(Some(c.surface_hover), None, c.text_primary, s.secondary),
                (false, Pressed) => base(Some(c.surface_pressed), None, c.text_primary, s.secondary),
                (false, Active) => base(None, None, c.text_primary, s.secondary),
            },
            Button::Segment { selected, accent } => match (selected, accent, status) {
                (_, _, Disabled) => base(None, None, c.text_disabled, s.secondary),
                (true, true, _) => base(Some(c.accent), None, c.on_accent, s.secondary),
                (true, false, _) => button::Style {
                    shadow: shadow(t.shadow.sm),
                    ..base(Some(c.surface_selected), Some(c.border_subtle), c.text_primary, s.secondary)
                },
                (false, _, Hovered | Pressed) => base(None, None, c.text_primary, s.secondary),
                (false, _, Active) => base(None, None, c.text_secondary, s.secondary),
            },
            Button::Tab { selected } => match (selected, status) {
                (_, Disabled) => base(None, None, c.text_disabled, s.slight),
                (true, _) | (false, Hovered | Pressed) => base(None, None, c.text_primary, s.slight),
                (false, Active) => base(None, None, c.text_secondary, s.slight),
            },
            Button::Card { selected, pane } => {
                let text = if status == Disabled { c.text_disabled } else { c.text_primary };
                let rest = if *pane { c.surface_overlay } else { c.surface_raised };
                let (fill, line) = match (selected, status) {
                    (true, _) => (c.accent_subtle, c.accent_text),
                    (false, Hovered) => (c.surface_hover, c.border_subtle),
                    (false, Pressed) => (c.surface_pressed, c.border_subtle),
                    (false, Active | Disabled) => (rest, c.border_subtle),
                };
                base(Some(fill), Some(line), text, s.rounded)
            }
            Button::Link { quiet } => {
                let text = match (quiet, status) {
                    (_, Disabled) => c.text_disabled,
                    (true, Hovered | Pressed) => c.text_primary,
                    (true, Active) => c.text_secondary,
                    (false, Hovered | Pressed) => c.accent_hover,
                    (false, Active) => c.accent_text,
                };
                base(None, None, text, s.border_2)
            }
            Button::Tag { selected, disabled } => {
                // iced calls a button without a message disabled; a tag is
                // disabled only when it says so
                let status = if status == Disabled && !disabled { Active } else { status };
                match (selected, status) {
                    (_, Disabled) => base(None, Some(c.border_subtle), c.text_disabled, s.full),
                    (true, _) => base(Some(c.accent_subtle), Some(c.accent_text), c.accent_text, s.full),
                    (false, Hovered) => base(Some(c.surface_hover), Some(c.border_strong), c.text_primary, s.full),
                    (false, Pressed) => base(Some(c.surface_pressed), Some(c.border_strong), c.text_primary, s.full),
                    (false, Active) => base(None, Some(c.border_strong), c.text_secondary, s.full),
                }
            }
            Button::TagRemove { selected } => match status {
                Disabled => base(None, None, c.text_disabled, s.full),
                Hovered | Pressed => base(Some(c.surface_pressed), None, c.text_primary, s.full),
                Active => base(None, None, if *selected { c.accent_text } else { c.text_secondary }, s.full),
            },
            Button::Crumb => match status {
                Hovered | Pressed => base(Some(c.surface_hover), None, c.text_primary, s.slight),
                Active | Disabled => base(None, None, c.text_secondary, s.slight),
            },
            Button::AccordionTrigger { first, last } => {
                let inner = s.rounded - bw;
                let (top, bottom) = (if *first { inner } else { 0.0 }, if *last { inner } else { 0.0 });
                let fill = match status {
                    Hovered => Some(c.surface_hover),
                    Pressed => Some(c.surface_pressed),
                    Active | Disabled => None,
                };
                button::Style {
                    border: Border { radius: corners(top, bottom), ..Border::default() },
                    ..base(fill, None, c.text_primary, 0.0)
                }
            }
            Button::TableHeader { sorted } => {
                let text = if *sorted || matches!(status, Hovered | Pressed) { c.text_primary } else { c.text_muted };
                button::Style { text_color: color(text), ..button::Style::default() }
            }
            Button::TableRow { selected, clickable, last } => {
                let fill = match status {
                    _ if *selected => Some(c.accent_subtle),
                    Hovered if *clickable => Some(c.surface_hover),
                    Pressed if *clickable => Some(c.surface_pressed),
                    _ => None,
                };
                let bottom = if *last { s.rounded - bw } else { 0.0 };
                button::Style {
                    border: Border { radius: corners(0.0, bottom), ..Border::default() },
                    ..base(fill, None, c.text_primary, 0.0)
                }
            }
            Button::Plain => button::Style {
                background: None,
                text_color: color(c.text_primary),
                border: Border::default(),
                shadow: Shadow::default(),
                snap: true,
            },
            Button::Inverse => match status {
                Disabled => disabled_filled(s.primary),
                Hovered => base(Some(mix_toward(c.on_accent, c.accent, 0.12)), None, c.accent, s.primary),
                Pressed => base(Some(mix_toward(c.on_accent, c.accent, 0.24)), None, c.accent, s.primary),
                Active => base(Some(c.on_accent), None, c.accent, s.primary),
            },
            Button::Choice { selected } => {
                let text = if status == Disabled { c.text_disabled } else { c.text_primary };
                if *selected {
                    return button::Style {
                        border: outline(c.accent_text, s.border_2, s.rounded),
                        ..base(Some(c.accent_subtle), None, text, s.rounded)
                    };
                }
                let fill = match status {
                    Hovered => c.surface_hover,
                    Pressed => c.surface_pressed,
                    Active | Disabled => c.surface_raised,
                };
                base(Some(fill), Some(c.border_subtle), text, s.rounded)
            }
            Button::Pick { selected } => {
                let text = if status == Disabled { c.text_disabled } else { c.text_primary };
                let fill = match status {
                    Hovered => c.surface_hover,
                    Pressed => c.surface_pressed,
                    Active | Disabled => c.surface_raised,
                };
                if *selected {
                    return button::Style {
                        border: outline(c.accent_text, s.border_2, s.rounded),
                        ..base(Some(fill), None, text, s.rounded)
                    };
                }
                base(Some(fill), Some(c.border_subtle), text, s.rounded)
            }
            Button::Thumb { selected } => {
                let (line, width) = match (selected, status) {
                    (true, _) => (c.accent, s.border_2),
                    (false, Hovered | Pressed) => (c.text_muted, bw),
                    (false, Active | Disabled) => (c.border_subtle, bw),
                };
                button::Style { border: outline(line, width, s.primary), ..base(None, None, c.text_primary, s.primary) }
            }
            Button::GridItem { selected, drop } => {
                if *drop {
                    return base(Some(c.accent_subtle), Some(c.accent), c.text_primary, s.primary);
                }
                match (selected, status) {
                    (_, Disabled) => base(None, None, c.text_disabled, s.primary),
                    (true, _) => base(Some(c.accent_subtle), None, c.text_primary, s.primary),
                    (false, Hovered) => base(Some(c.surface_hover), None, c.text_primary, s.primary),
                    (false, Pressed) => base(Some(c.surface_pressed), None, c.text_primary, s.primary),
                    (false, Active) => base(None, None, c.text_primary, s.primary),
                }
            }
            Button::BarModule { open } => match (open, status) {
                (_, Disabled) => base(None, None, c.text_disabled, s.primary),
                (true, _) | (false, Pressed) => base(Some(c.surface_pressed), None, c.text_primary, s.primary),
                (false, Hovered) => base(Some(c.surface_hover), None, c.text_primary, s.primary),
                (false, Active) => base(None, None, c.text_secondary, s.primary),
            },
            Button::DockItem { open } => match (open, status) {
                (_, Disabled) => base(None, None, c.text_disabled, s.primary),
                (true, _) => base(Some(c.accent_subtle), None, c.accent_text, s.primary),
                (false, Hovered) => base(Some(c.surface_hover), None, c.text_primary, s.primary),
                (false, Pressed) => base(Some(c.surface_pressed), None, c.text_primary, s.primary),
                (false, Active) => base(None, None, c.text_secondary, s.primary),
            },
            Button::DockBox { focused } => {
                let glass = t.surface.glass;
                let (hover, selected, line) = if glass {
                    (c.glass_hover, c.glass_hover, c.glass_border)
                } else {
                    (c.surface_hover, c.accent_subtle, c.border_subtle)
                };
                match (focused, status) {
                    (true, _) => base(Some(selected), Some(c.accent), c.text_primary, s.primary),
                    (false, Hovered | Pressed) => base(Some(hover), Some(line), c.text_primary, s.primary),
                    (false, Active | Disabled) => base(None, Some(line), c.text_secondary, s.primary),
                }
            }
            Button::DockWindow { focused } => match (focused, status) {
                (true, _) => base(Some(c.accent), None, c.on_accent, s.secondary),
                (false, Hovered) => base(Some(c.surface_hover), None, c.text_primary, s.secondary),
                (false, Pressed) => base(Some(c.surface_pressed), None, c.text_primary, s.secondary),
                (false, Active | Disabled) => base(None, None, c.text_primary, s.secondary),
            },
            Button::PinBadge { pinned } => match (pinned, status) {
                (true, _) => base(Some(c.accent), Some(c.accent), c.on_accent, s.full),
                (false, Hovered | Pressed) => {
                    base(Some(c.surface_overlay), Some(c.border_strong), c.text_primary, s.full)
                }
                (false, Active | Disabled) => {
                    base(Some(c.surface_overlay), Some(c.border_subtle), c.text_secondary, s.full)
                }
            },
            Button::QuickTile { on, zone } => {
                let r = s.rounded;
                let radius = match zone {
                    TileZone::Whole => border::Radius::from(r),
                    TileZone::Main => border::Radius { top_left: r, top_right: 0.0, bottom_right: 0.0, bottom_left: r },
                    TileZone::Details => {
                        border::Radius { top_left: 0.0, top_right: r, bottom_right: r, bottom_left: 0.0 }
                    }
                };
                // the part under the pointer fills with `surface-hover`, on or
                // off; the chevron is `text-secondary` (QML Tile.qml)
                let text = match (zone, status) {
                    (_, Disabled) => c.text_disabled,
                    (TileZone::Details, _) => c.text_secondary,
                    _ => c.text_primary,
                };
                let _ = on;
                let fill = match status {
                    Disabled | Active => None,
                    Hovered => Some(c.surface_hover),
                    Pressed => Some(c.surface_pressed),
                };
                button::Style {
                    background: fill.map(bg),
                    text_color: color(text),
                    border: Border { radius, ..Border::default() },
                    shadow: Shadow::default(),
                    snap: true,
                }
            }
            Button::Chip { on, name } => {
                let f = s.full;
                if *name {
                    return base(Some(c.accent), Some(c.accent), c.on_accent, f);
                }
                match (on, status) {
                    (_, Disabled) => base(Some(c.surface_overlay), Some(c.border_subtle), c.text_disabled, f),
                    (true, _) => base(Some(c.accent_subtle), Some(c.accent), c.accent_text, f),
                    (false, Hovered | Pressed) => base(Some(c.surface_hover), Some(c.border_subtle), c.text_primary, f),
                    (false, Active) => base(Some(c.surface_overlay), Some(c.border_subtle), c.text_primary, f),
                }
            }
            Button::NotificationFlat { critical, phone } => {
                let line = if *critical {
                    c.danger
                } else if *phone {
                    c.accent
                } else {
                    c.border_subtle
                };
                let fill = match status {
                    Hovered | Pressed => c.surface_hover,
                    Active | Disabled => c.surface_overlay,
                };
                base(Some(fill), Some(line), c.text_primary, s.rounded)
            }
            Button::Custom(f) => f(self, status),
        }
    }
}

// ---------------------------------------------------------------------------
// Container
// ---------------------------------------------------------------------------

/// A status tone: badges, alerts, toasts, icon tints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tone {
    /// No status: secondary text, `surface-hover` wash.
    #[default]
    Neutral,
    /// The accent.
    Accent,
    /// Something went well (`success`).
    Success,
    /// Needs attention (`warning`).
    Warning,
    /// An error or a risk (`danger`).
    Danger,
    /// Something to know (`info`).
    Info,
}

impl Tone {
    /// The strong colour of the tone (text, icon).
    pub fn strong(self, c: &ewe_tokens::Colors) -> Rgba {
        match self {
            Tone::Neutral => c.text_secondary,
            Tone::Accent => c.accent_text,
            Tone::Success => c.success,
            Tone::Warning => c.warning,
            Tone::Danger => c.danger,
            Tone::Info => c.info,
        }
    }
    /// The subtle wash of the tone (badge and alert fills).
    pub fn subtle(self, c: &ewe_tokens::Colors) -> Rgba {
        match self {
            Tone::Neutral => c.surface_hover,
            Tone::Accent => c.accent_subtle,
            Tone::Success => c.success_subtle,
            Tone::Warning => c.warning_subtle,
            Tone::Danger => c.danger_subtle,
            Tone::Info => c.info_subtle,
        }
    }
    /// The solid fill of the tone and the text that goes on it.
    pub fn solid(self, c: &ewe_tokens::Colors) -> (Rgba, Rgba) {
        match self {
            Tone::Neutral => (c.text_muted, c.surface_base),
            Tone::Accent => (c.accent, c.on_accent),
            Tone::Success => (c.success, c.on_status),
            Tone::Warning => (c.warning, c.on_status),
            Tone::Danger => (c.danger, c.on_status),
            Tone::Info => (c.info, c.on_status),
        }
    }
}

/// Container classes: every surface of the design system.
pub enum Container<'a> {
    /// Nothing drawn (the default).
    Transparent,
    /// The window ground: `surface-base`, `text-primary`.
    Window,
    /// The app shell's content pane: `surface-raised`, `border-subtle`, `rounded`.
    Pane,
    /// A list well (List rows inside), in a pane: `surface-overlay`.
    List,
    /// A list well on the window ground (not in a pane): `surface-raised`.
    ListRaised,
    /// A card.
    Card,
    /// A card's surface in a state: `selected` (`accent-subtle`, `accent-text`
    /// outline) or `disabled` (`text-disabled`).
    CardState {
        /// The card is selected.
        selected: bool,
        /// The card is disabled.
        disabled: bool,
        /// On `surface-overlay` (a card in an app shell's pane) instead of
        /// `surface-raised`.
        pane: bool,
    },
    /// A table's header band: `surface-base`, its top corners following the card's.
    TableHead,
    /// A sunken well (code, previews).
    Sunken,
    /// Menus and dropdowns: `surface-overlay`, `rounded`, `shadow-float`.
    Menu,
    /// Popovers and sheets: `surface-raised`, `rounded`, `shadow-float`.
    Popover,
    /// A dialog (the popover surface; named for intent).
    Dialog,
    /// A tooltip: `surface-overlay`, `slight` radius, `shadow-sm`.
    Tooltip,
    /// A toast: `surface-overlay`, `rounded`, `shadow-float`.
    Toast,
    /// The dimming behind a modal.
    Scrim,
    /// An inline alert in a tone (neutral = raised with a subtle outline).
    Alert(Tone),
    /// A badge: subtle wash, or solid when `solid`.
    Badge {
        /// The badge's tone.
        tone: Tone,
        /// A solid fill instead of the subtle wash.
        solid: bool,
    },
    /// A keyboard key cap.
    Kbd,
    /// An icon tile (list row lead, card icon): `surface-hover` or the accent wash.
    Tile {
        /// The accent wash instead of `surface-hover`.
        accent: bool,
    },
    /// A round icon disc (empty state, dialog icon) in a tone.
    Disc(Tone),
    /// A header bar (app variant): `surface-base`; the line below is a divider.
    Header,
    /// The track of a progress bar or slider drawn by hand.
    Track,
    /// A solid fill in one colour, no outline, rounded by `radius` (lines,
    /// bars, indicators, dots, swatches). Build with [`Container::fill`].
    Fill {
        /// The fill color.
        color: Rgba,
        /// The corner radius.
        radius: border::Radius,
    },
    /// A design-system gradient, rounded by `radius`: the App card's featured
    /// banner and the Cover placeholder (`gradient-ewellow`, `on-accent` text).
    Gradient {
        /// Which design-system gradient.
        gradient: GradientRole,
        /// Corner radius in pixels.
        radius: f32,
    },
    /// An app icon placeholder (`.ewe-appicon`): `surface-hover` with a
    /// `border-subtle` outline; `on_accent` is the featured banner's
    /// (`surface-base`, no outline).
    AppIcon {
        /// Corner radius in pixels.
        radius: f32,
        /// On the accent banner: `surface-base`, no outline.
        on_accent: bool,
    },
    /// A sunken box without an outline (a dialog's device or account box):
    /// `surface-sunken`, `primary` radius, `text-secondary`.
    Inset,
    /// A code to compare or type (`.ewe-code`): `surface-sunken`, 1px
    /// `border-strong`, `primary` radius.
    Code,
    /// The install wizard's frame: `surface-base`, `border-subtle`, `rounded`.
    Wizard,
    /// An icon tile in the solid accent (a picked choice): `accent`, `on-accent`,
    /// `primary` radius.
    TileSolid,
    /// A 1px `border-subtle` outline with no fill, drawn over a picture
    /// (the Wallpaper picker's preview), rounded by `radius`.
    Outline {
        /// Corner radius in pixels.
        radius: f32,
    },
    /// A radio circle that is only a picture of the choice (the whole Install
    /// wizard choice card is the control): `surface-sunken` with a
    /// `border-strong` ring, or `accent` when `on`.
    RadioMark {
        /// Chosen.
        on: bool,
    },
    /// Paint that is data, not a role: a scheme's own palette in its preview.
    /// `fill` and the optional 1px `line` come from that palette.
    Swatch {
        /// The fill, from the scheme's own palette.
        fill: Rgba,
        /// An optional 1px outline.
        line: Option<Rgba>,
        /// Corner radius in pixels.
        radius: f32,
    },
    /// Where a picture could not be drawn: `surface-sunken`, 1px
    /// `border-subtle`, the picture's own radius; the glyph in `text-muted`.
    Placeholder {
        /// Corner radius in pixels.
        radius: f32,
    },
    /// A drop target while something is dragged over it: `accent-subtle`
    /// with a 1px `accent` outline, `primary` radius (Files, FileDropZone).
    DropTarget,
    /// Something lifted by a drag (the drag preview, a row being moved):
    /// `surface-overlay`, 1px `border-subtle`, `rounded`, `shadow-float`
    /// (Places: "the row lifts").
    Lifted,
    /// A split view's divider: `border-subtle`, `border-strong` while
    /// hovered or dragged (`active`).
    SplitDivider {
        /// Hovered or being dragged.
        active: bool,
    },
    /// A quotation in running text (Markdown): `text-secondary`, nothing drawn.
    Quote,
    /// A Quick settings tile (`Quick settings tile` card): `surface-overlay`,
    /// 1px `border-subtle`, `rounded`; `on`: `accent-subtle`, no outline;
    /// `open` (its details page is open): a 2px `accent-text` edge.
    QuickTile {
        /// The feature is on.
        on: bool,
        /// Its details page is open.
        open: bool,
    },
    /// A desktop notification (`Notification` card): `surface-raised`, 1px
    /// `border-subtle`, `rounded`, `shadow-float`; `critical`: a `danger`
    /// edge; `phone`: an `accent` edge (from your phone).
    Notification {
        /// Critical urgency.
        critical: bool,
        /// From the paired phone.
        phone: bool,
    },
    /// The launcher's panel (`Launcher` card #1): `surface-raised`, 1px
    /// `border-subtle`, `rounded` + `space-xs` (so the rows inside stay
    /// concentric; square when `rounded` is 0), `shadow-float`.
    Launcher,
    /// The launcher's footer of key hints: `surface-base` with a 1px
    /// `border-subtle` edge all round (its top edge is the divider above
    /// it), the panel's bottom corners.
    LauncherFoot,
    /// A pill (`OSD` card; the desktop widget's hover toolbar):
    /// `surface-overlay`, 1px `border-subtle`, fully rounded, with
    /// `shadow-float` when `float`.
    Pill {
        /// Floats over the desktop (the OSD): `shadow-float`.
        float: bool,
    },
    /// The dock (`Dock` card): `surface-raised`, 1px `border-subtle`,
    /// `shadow-float`, its radius `primary` + `space-s` (concentric with the
    /// items inside).
    Dock,
    /// A desktop widget's Glass card (`Desktop widgets` card): `glass-raised`,
    /// 1px `glass-border`, `rounded`.
    Glass,
    /// Arrange mode's outline around a desktop widget, `space-xs` outside it:
    /// 1px `accent`; the card lifts (`shadow-float`) while `dragging`. (The
    /// card's line is dashed; iced draws solid lines.)
    Arranging {
        /// Being dragged.
        dragging: bool,
    },
    /// A style function, for apps and paint that changes per frame.
    Custom(Box<dyn Fn(&Theme) -> container::Style + 'a>),
}

/// The gradients a [`Container::Gradient`] can paint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GradientRole {
    /// `gradient-ewellow`.
    Ewellow,
    /// `gradient-ember`.
    Ember,
    /// `gradient-night`.
    Night,
}

/// A token gradient as an iced background.
pub fn gradient(g: &ewe_tokens::Gradient) -> Background {
    let mut linear = iced::gradient::Linear::new(iced::Degrees(g.angle));
    for (at, c) in &g.stops {
        linear = linear.add_stop(*at, color(*c));
    }
    Background::Gradient(linear.into())
}

impl<'a> Container<'a> {
    /// A [`Container::Custom`] from a closure.
    pub fn custom(f: impl Fn(&Theme) -> container::Style + 'a) -> Self {
        Container::Custom(Box::new(f))
    }

    /// A square solid fill in `color` (read it from the tokens: a role,
    /// possibly with an alpha).
    pub fn fill(color: Rgba) -> Self {
        Container::Fill { color, radius: border::Radius::default() }
    }

    /// A solid fill rounded by `radius` (a token, or per-corner radii).
    pub fn fill_rounded(color: Rgba, radius: impl Into<border::Radius>) -> Self {
        Container::Fill { color, radius: radius.into() }
    }
}

/// The launcher panel's corner: `rounded` + `space-xs`, square when the
/// corner preset makes `rounded` 0 (`Theme.r` in the QML shell).
pub fn launcher_radius(t: &ewe_tokens::Tokens) -> f32 {
    if t.shape.rounded <= 0.0 { 0.0 } else { t.shape.rounded + t.size.space_xs }
}

impl container::Catalog for Theme {
    type Class<'a> = Container<'a>;

    fn default<'a>() -> Self::Class<'a> {
        Container::Transparent
    }

    fn style(&self, class: &Self::Class<'_>) -> container::Style {
        let t = self.tokens();
        let c = &t.color;
        let s = &t.shape;
        let bw = s.border_1;
        let surf = |fill: Rgba, line: Option<Rgba>, radius: f32, sh: Shadow| container::Style {
            text_color: Some(color(c.text_primary)),
            background: Some(bg(fill)),
            border: match line {
                Some(l) => outline(l, bw, radius),
                None => rounded(radius),
            },
            shadow: sh,
            snap: true,
        };
        let none = Shadow::default();
        match class {
            Container::Transparent => container::Style::default(),
            Container::Window => surf(c.surface_base, None, 0.0, none),
            Container::Pane => surf(c.surface_raised, Some(c.border_subtle), s.rounded, none),
            Container::List => surf(c.surface_overlay, Some(c.border_subtle), s.rounded, none),
            Container::ListRaised => surf(c.surface_raised, Some(c.border_subtle), s.rounded, none),
            Container::Card => surf(c.surface_raised, Some(c.border_subtle), s.rounded, none),
            Container::Sunken => surf(c.surface_sunken, Some(c.border_subtle), s.primary, none),
            Container::Menu => surf(c.surface_overlay, Some(c.border_subtle), s.rounded, shadow(t.shadow.float)),
            Container::Popover | Container::Dialog => {
                surf(c.surface_raised, Some(c.border_subtle), s.rounded, shadow(t.shadow.float))
            }
            Container::Tooltip => surf(c.surface_overlay, Some(c.border_subtle), s.slight, shadow(t.shadow.sm)),
            Container::Toast => surf(c.surface_overlay, Some(c.border_subtle), s.rounded, shadow(t.shadow.float)),
            Container::Scrim => container::Style { background: Some(bg(c.scrim)), ..container::Style::default() },
            Container::Alert(Tone::Neutral) => surf(c.surface_raised, Some(c.border_subtle), s.primary, none),
            Container::Alert(tone) => surf(tone.subtle(c), None, s.primary, none),
            Container::Badge { tone, solid } => {
                let (fill, text) = if *solid { tone.solid(c) } else { (tone.subtle(c), tone.strong(c)) };
                container::Style { text_color: Some(color(text)), ..surf(fill, None, s.full, none) }
            }
            Container::Kbd => container::Style {
                text_color: Some(color(c.text_secondary)),
                ..surf(c.surface_raised, Some(c.border_strong), s.slight, none)
            },
            Container::Tile { accent: false } => surf(c.surface_hover, None, s.primary, none),
            Container::Tile { accent: true } => container::Style {
                text_color: Some(color(c.accent_text)),
                ..surf(c.accent_subtle, None, s.primary, none)
            },
            Container::Disc(tone) => {
                let (fill, text) = match tone {
                    Tone::Neutral => (c.surface_hover, c.text_secondary),
                    t => (t.subtle(c), t.strong(c)),
                };
                container::Style { text_color: Some(color(text)), ..surf(fill, None, s.full, none) }
            }
            Container::Header => surf(c.surface_base, None, 0.0, none),
            Container::Track => surf(c.surface_hover, None, s.full, none),
            Container::CardState { selected, disabled, pane } => {
                let rest = if *pane { c.surface_overlay } else { c.surface_raised };
                let (fill, line) = if *selected { (c.accent_subtle, c.accent_text) } else { (rest, c.border_subtle) };
                container::Style {
                    background: Some(bg(fill)),
                    border: outline(line, bw, s.rounded),
                    text_color: Some(color(if *disabled { c.text_disabled } else { c.text_primary })),
                    ..container::Style::default()
                }
            }
            Container::TableHead => container::Style {
                background: Some(bg(c.surface_base)),
                border: Border { radius: corners(s.rounded - bw, 0.0), ..Border::default() },
                ..container::Style::default()
            },
            Container::Fill { color: fill, radius } => container::Style {
                background: Some(bg(*fill)),
                border: Border { radius: *radius, ..rounded(0.0) },
                ..container::Style::default()
            },
            Container::Gradient { gradient: g, radius } => {
                let g = match g {
                    GradientRole::Ewellow => &t.gradient.ewellow,
                    GradientRole::Ember => &t.gradient.ember,
                    GradientRole::Night => &t.gradient.night,
                };
                container::Style {
                    background: Some(gradient(g)),
                    text_color: Some(color(c.on_accent)),
                    border: rounded(*radius),
                    ..container::Style::default()
                }
            }
            Container::AppIcon { radius, on_accent: false } => {
                surf(c.surface_hover, Some(c.border_subtle), *radius, none)
            }
            Container::AppIcon { radius, on_accent: true } => surf(c.surface_base, None, *radius, none),
            Container::Inset => container::Style {
                text_color: Some(color(c.text_secondary)),
                ..surf(c.surface_sunken, None, s.primary, none)
            },
            Container::Code => surf(c.surface_sunken, Some(c.border_strong), s.primary, none),
            Container::Wizard => surf(c.surface_base, Some(c.border_subtle), s.rounded, none),
            Container::TileSolid => {
                container::Style { text_color: Some(color(c.on_accent)), ..surf(c.accent, None, s.primary, none) }
            }
            Container::Outline { radius } => {
                container::Style { border: outline(c.border_subtle, bw, *radius), ..container::Style::default() }
            }
            Container::RadioMark { on: false } => surf(c.surface_sunken, Some(c.border_strong), s.full, none),
            Container::RadioMark { on: true } => surf(c.accent, Some(c.accent), s.full, none),
            Container::Swatch { fill, line, radius } => container::Style {
                background: Some(bg(*fill)),
                border: match line {
                    Some(l) => outline(*l, bw, *radius),
                    None => rounded(*radius),
                },
                ..container::Style::default()
            },
            Container::Placeholder { radius } => container::Style {
                text_color: Some(color(c.text_muted)),
                ..surf(c.surface_sunken, Some(c.border_subtle), *radius, none)
            },
            Container::DropTarget => surf(c.accent_subtle, Some(c.accent), s.primary, none),
            Container::Lifted => surf(c.surface_overlay, Some(c.border_subtle), s.rounded, shadow(t.shadow.float)),
            Container::SplitDivider { active } => container::Style {
                background: Some(bg(if *active { c.border_strong } else { c.border_subtle })),
                ..container::Style::default()
            },
            Container::Quote => {
                container::Style { text_color: Some(color(c.text_secondary)), ..container::Style::default() }
            }
            Container::QuickTile { on, open } => {
                let mut st = if *on {
                    surf(c.accent_subtle, None, s.rounded, none)
                } else {
                    surf(c.surface_overlay, Some(c.border_subtle), s.rounded, none)
                };
                if *open {
                    st.border = outline(c.accent_text, s.border_2, s.rounded);
                }
                st
            }
            Container::Notification { critical, phone } => {
                let line = if *critical {
                    c.danger
                } else if *phone {
                    c.accent
                } else {
                    c.border_subtle
                };
                surf(c.surface_raised, Some(line), s.rounded, shadow(t.shadow.float))
            }
            Container::Launcher => {
                surf(c.surface_raised, Some(c.border_subtle), launcher_radius(t), shadow(t.shadow.float))
            }
            Container::LauncherFoot => {
                let r = launcher_radius(t);
                container::Style {
                    text_color: Some(color(c.text_primary)),
                    background: Some(bg(c.surface_base)),
                    border: Border { color: color(c.border_subtle), width: bw, radius: corners(0.0, r) },
                    shadow: none,
                    snap: true,
                }
            }
            Container::Pill { float } => {
                let sh = if *float { shadow(t.shadow.float) } else { none };
                surf(c.surface_overlay, Some(c.border_subtle), s.full, sh)
            }
            // Glass (bar opacity below 100): `surface-raised` at the bar
            // opacity, `glass-border`, and no shadow (under a see-through
            // pill it showed through: `Theme.dockGround`, the dock plugin)
            Container::Dock if t.surface.glass => surf(
                c.surface_raised.with_alpha(t.surface.bar_alpha),
                Some(c.glass_border),
                s.primary + t.size.space_s,
                none,
            ),
            Container::Dock => {
                surf(c.surface_raised, Some(c.border_subtle), s.primary + t.size.space_s, shadow(t.shadow.float))
            }
            Container::Glass => surf(c.glass_raised, Some(c.glass_border), s.rounded, none),
            Container::Arranging { dragging } => container::Style {
                border: outline(c.accent, bw, s.rounded + t.size.space_xs),
                shadow: if *dragging { shadow(t.shadow.float) } else { none },
                ..container::Style::default()
            },
            Container::Custom(f) => f(self),
        }
    }
}

// ---------------------------------------------------------------------------
// Text
// ---------------------------------------------------------------------------

/// Text colour roles. `Inherit` takes the colour of the surrounding container
/// or button (so a label inside a primary button is `on-accent`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Text {
    /// The surrounding container's or button's color (the default).
    #[default]
    Inherit,
    /// `text-primary`.
    Primary,
    /// `text-secondary`.
    Secondary,
    /// `text-muted`.
    Muted,
    /// `text-disabled`.
    Disabled,
    /// `accent-text`: links, selected icons, matches.
    Accent,
    /// `on-accent`: text on an accent fill.
    OnAccent,
    /// The tone's strong color.
    Tone(Tone),
    /// Any role, by value (swatch labels and the like).
    Role(Rgba),
    /// `on-accent` at an opacity the card states (the featured banner's
    /// kicker .72 and its reason .8).
    OnAccentFaded(f32),
}

impl text::Catalog for Theme {
    type Class<'a> = Text;

    fn default<'a>() -> Self::Class<'a> {
        Text::Inherit
    }

    fn style(&self, class: &Self::Class<'_>) -> text::Style {
        let c = self.colors();
        let pick = match class {
            Text::Inherit => return text::Style { color: None },
            Text::Primary => c.text_primary,
            Text::Secondary => c.text_secondary,
            Text::Muted => c.text_muted,
            Text::Disabled => c.text_disabled,
            Text::Accent => c.accent_text,
            Text::OnAccent => c.on_accent,
            Text::Tone(tone) => tone.strong(c),
            Text::Role(r) => *r,
            Text::OnAccentFaded(a) => c.on_accent.with_alpha(c.on_accent.a * a),
        };
        text::Style { color: Some(color(pick)) }
    }
}

// ---------------------------------------------------------------------------
// Text input and text editor
// ---------------------------------------------------------------------------

/// Text field classes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextField {
    /// The usual field.
    #[default]
    Default,
    /// Validation failed: `danger` outline.
    Error,
    /// Read-only: transparent with a subtle outline.
    ReadOnly,
    /// Borderless, for fields drawn inside another frame (a menu's search row).
    Bare,
}

struct FieldPaint {
    background: Background,
    border: Border,
    value: Rgba,
    placeholder: Rgba,
    selection: Rgba,
}

fn field_paint(t: &Theme, class: TextField, hovered: bool, focused: bool, disabled: bool) -> FieldPaint {
    let tk = t.tokens();
    let c = &tk.color;
    let s = &tk.shape;
    let (fill, line, value) = if disabled {
        (Some(c.surface_raised), Some(c.border_subtle), c.text_disabled)
    } else {
        let line = match class {
            TextField::Bare => None,
            _ if focused => Some(c.focus_ring),
            TextField::Error => Some(c.danger),
            TextField::ReadOnly => Some(c.border_subtle),
            TextField::Default if hovered => Some(c.text_muted),
            TextField::Default => Some(c.border_strong),
        };
        let fill = match class {
            TextField::ReadOnly | TextField::Bare => None,
            _ => Some(c.surface_sunken),
        };
        (fill, line, c.text_primary)
    };
    FieldPaint {
        background: fill.map(bg).unwrap_or(Background::Color(Color::TRANSPARENT)),
        border: match line {
            Some(l) => outline(l, s.field_border_width, s.primary),
            None => rounded(s.primary),
        },
        value,
        placeholder: if disabled { c.text_disabled } else { c.text_muted },
        selection: c.accent_subtle,
    }
}

impl text_input::Catalog for Theme {
    type Class<'a> = TextField;

    fn default<'a>() -> Self::Class<'a> {
        TextField::Default
    }

    fn style(&self, class: &Self::Class<'_>, status: text_input::Status) -> text_input::Style {
        use text_input::Status::*;
        let (hovered, focused, disabled) = match status {
            Active => (false, false, false),
            Hovered => (true, false, false),
            Focused { is_hovered } => (is_hovered, true, false),
            Disabled => (false, false, true),
        };
        let p = field_paint(self, *class, hovered, focused, disabled);
        text_input::Style {
            background: p.background,
            border: p.border,
            icon: color(p.placeholder),
            placeholder: color(p.placeholder),
            value: color(p.value),
            selection: color(p.selection),
        }
    }
}

impl text_editor::Catalog for Theme {
    type Class<'a> = TextField;

    fn default<'a>() -> Self::Class<'a> {
        TextField::Default
    }

    fn style(&self, class: &Self::Class<'_>, status: text_editor::Status) -> text_editor::Style {
        use text_editor::Status::*;
        let (hovered, focused, disabled) = match status {
            Active => (false, false, false),
            Hovered => (true, false, false),
            Focused { is_hovered } => (is_hovered, true, false),
            Disabled => (false, false, true),
        };
        let p = field_paint(self, *class, hovered, focused, disabled);
        text_editor::Style {
            background: p.background,
            border: p.border,
            placeholder: color(p.placeholder),
            value: color(p.value),
            selection: color(p.selection),
        }
    }
}

// ---------------------------------------------------------------------------
// Checkbox, radio, switch
// ---------------------------------------------------------------------------

/// Checkbox classes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Checkbox {
    /// The usual checkbox.
    #[default]
    Default,
    /// Validation failed: `danger` outline.
    Error,
}

impl checkbox::Catalog for Theme {
    type Class<'a> = Checkbox;

    fn default<'a>() -> Self::Class<'a> {
        Checkbox::Default
    }

    fn style(&self, class: &Self::Class<'_>, status: checkbox::Status) -> checkbox::Style {
        use checkbox::Status::*;
        let t = self.tokens();
        let c = &t.color;
        let (fill, line, label) = match status {
            Disabled { .. } => (c.surface_raised, c.border_subtle, c.text_disabled),
            Active { is_checked: true } => (c.accent, c.accent, c.text_primary),
            Hovered { is_checked: true } => (c.accent_hover, c.accent_hover, c.text_primary),
            Active { is_checked: false } => (c.surface_sunken, c.border_strong, c.text_primary),
            Hovered { is_checked: false } => (c.surface_sunken, c.text_secondary, c.text_primary),
        };
        let disabled = matches!(status, Disabled { .. });
        let line = if *class == Checkbox::Error && !disabled { c.danger } else { line };
        checkbox::Style {
            background: bg(fill),
            icon_color: color(if disabled { c.text_disabled } else { c.on_accent }),
            border: outline(line, t.shape.border_1, t.shape.slight),
            text_color: Some(color(label)),
        }
    }
}

impl radio::Catalog for Theme {
    type Class<'a> = ();

    fn default<'a>() -> Self::Class<'a> {}

    fn style(&self, _class: &Self::Class<'_>, status: radio::Status) -> radio::Style {
        use radio::Status::*;
        let t = self.tokens();
        let c = &t.color;
        let (fill, line) = match status {
            Active { is_selected: true } => (c.accent, c.accent),
            Hovered { is_selected: true } => (c.accent_hover, c.accent_hover),
            Active { is_selected: false } => (c.surface_sunken, c.border_strong),
            Hovered { is_selected: false } => (c.surface_sunken, c.text_secondary),
        };
        radio::Style {
            background: bg(fill),
            dot_color: color(c.on_accent),
            border_width: t.shape.border_1,
            border_color: color(line),
            text_color: Some(color(c.text_primary)),
        }
    }
}

impl toggler::Catalog for Theme {
    type Class<'a> = ();

    fn default<'a>() -> Self::Class<'a> {}

    fn style(&self, _class: &Self::Class<'_>, status: toggler::Status) -> toggler::Style {
        use toggler::Status::*;
        let t = self.tokens();
        let c = &t.color;
        let (track, line, thumb) = match status {
            Disabled { .. } => (c.surface_raised, c.border_subtle, c.text_disabled),
            Active { is_toggled: true } => (c.accent, c.accent, c.on_accent),
            Hovered { is_toggled: true } => (c.accent_hover, c.accent_hover, c.on_accent),
            Active { is_toggled: false } => (c.surface_sunken, c.border_strong, c.text_secondary),
            Hovered { is_toggled: false } => (c.surface_sunken, c.text_secondary, c.text_secondary),
        };
        toggler::Style {
            background: bg(track),
            background_border_width: t.shape.border_1,
            background_border_color: color(line),
            foreground: bg(thumb),
            foreground_border_width: 0.0,
            foreground_border_color: Color::TRANSPARENT,
            text_color: Some(color(c.text_primary)),
            border_radius: None,
            // a 12px thumb (icon-xs) in an 18px track (line-height-md)
            padding_ratio: ((t.size.line_md - t.size.icon_xs) / 2.0 / t.size.line_md).max(0.0),
        }
    }
}

// ---------------------------------------------------------------------------
// Slider, progress bar, rule
// ---------------------------------------------------------------------------

impl slider::Catalog for Theme {
    type Class<'a> = ();

    fn default<'a>() -> Self::Class<'a> {}

    fn style(&self, _class: &Self::Class<'_>, status: slider::Status) -> slider::Style {
        let t = self.tokens();
        let c = &t.color;
        let fill = match status {
            slider::Status::Active => c.accent,
            slider::Status::Hovered | slider::Status::Dragged => c.accent_hover,
        };
        slider::Style {
            rail: slider::Rail {
                backgrounds: (bg(fill), bg(c.surface_hover)),
                width: t.size.space_xs,
                border: rounded(t.shape.full),
            },
            handle: slider::Handle {
                shape: slider::HandleShape::Circle { radius: t.size.icon_xs / 2.0 },
                background: bg(c.text_primary),
                border_width: 0.0,
                border_color: Color::TRANSPARENT,
            },
        }
    }
}

/// Progress bar fills.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Progress {
    /// `accent`.
    #[default]
    Accent,
    /// `success`.
    Success,
    /// `danger`.
    Danger,
    /// `text-secondary`.
    Neutral,
}

impl progress_bar::Catalog for Theme {
    type Class<'a> = Progress;

    fn default<'a>() -> Self::Class<'a> {
        Progress::Accent
    }

    fn style(&self, class: &Self::Class<'_>) -> progress_bar::Style {
        let t = self.tokens();
        let c = &t.color;
        let fill = match class {
            Progress::Accent => c.accent,
            Progress::Success => c.success,
            Progress::Danger => c.danger,
            Progress::Neutral => c.text_secondary,
        };
        progress_bar::Style { background: bg(c.surface_hover), bar: bg(fill), border: rounded(t.shape.full) }
    }
}

/// Divider classes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Divider {
    /// `border-subtle`.
    #[default]
    Subtle,
    /// `border-strong`.
    Strong,
}

impl rule::Catalog for Theme {
    type Class<'a> = Divider;

    fn default<'a>() -> Self::Class<'a> {
        Divider::Subtle
    }

    fn style(&self, class: &Self::Class<'_>) -> rule::Style {
        let c = self.colors();
        rule::Style {
            color: color(match class {
                Divider::Subtle => c.border_subtle,
                Divider::Strong => c.border_strong,
            }),
            radius: border::Radius::default(),
            fill_mode: rule::FillMode::Full,
            snap: true,
        }
    }
}

// ---------------------------------------------------------------------------
// Scrollable
// ---------------------------------------------------------------------------

impl scrollable::Catalog for Theme {
    type Class<'a> = ();

    fn default<'a>() -> Self::Class<'a> {}

    fn style(&self, _class: &Self::Class<'_>, status: scrollable::Status) -> scrollable::Style {
        let t = self.tokens();
        let c = &t.color;
        // `.ewe-scrollbar__thumb`: border-strong at 60 %; full strength while used.
        let (v_on, h_on) = match status {
            scrollable::Status::Active { .. } => (false, false),
            scrollable::Status::Hovered { is_vertical_scrollbar_hovered, is_horizontal_scrollbar_hovered, .. } => {
                (is_vertical_scrollbar_hovered, is_horizontal_scrollbar_hovered)
            }
            scrollable::Status::Dragged { is_vertical_scrollbar_dragged, is_horizontal_scrollbar_dragged, .. } => {
                (is_vertical_scrollbar_dragged, is_horizontal_scrollbar_dragged)
            }
        };
        let thumb = |on: bool| if on { c.border_strong } else { c.border_strong.with_alpha(c.border_strong.a * 0.6) };
        let rail = |on: bool| scrollable::Rail {
            background: None,
            border: rounded(t.shape.full),
            scroller: scrollable::Scroller { background: bg(thumb(on)), border: rounded(t.shape.full) },
        };
        scrollable::Style {
            container: container::Style::default(),
            vertical_rail: rail(v_on),
            horizontal_rail: rail(h_on),
            gap: None,
            auto_scroll: scrollable::AutoScroll {
                background: bg(c.surface_overlay),
                border: outline(c.border_subtle, t.shape.border_1, t.shape.full),
                shadow: shadow(t.shadow.sm),
                icon: color(c.text_secondary),
            },
        }
    }
}

// ---------------------------------------------------------------------------
// Select (pick list), menu, combo box
// ---------------------------------------------------------------------------

impl menu::Catalog for Theme {
    type Class<'a> = ();

    fn default<'a>() -> <Self as menu::Catalog>::Class<'a> {}

    fn style(&self, _class: &<Self as menu::Catalog>::Class<'_>) -> menu::Style {
        let t = self.tokens();
        let c = &t.color;
        menu::Style {
            background: bg(c.surface_overlay),
            border: outline(c.border_subtle, t.shape.border_1, t.shape.rounded),
            text_color: color(c.text_primary),
            selected_text_color: color(c.text_primary),
            selected_background: bg(c.surface_hover),
            shadow: shadow(t.shadow.float),
        }
    }
}

impl pick_list::Catalog for Theme {
    type Class<'a> = ();

    fn default<'a>() -> <Self as pick_list::Catalog>::Class<'a> {}

    fn style(&self, _class: &<Self as pick_list::Catalog>::Class<'_>, status: pick_list::Status) -> pick_list::Style {
        let t = self.tokens();
        let c = &t.color;
        let line = match status {
            pick_list::Status::Active => c.border_strong,
            pick_list::Status::Hovered => c.text_muted,
            pick_list::Status::Opened { .. } => c.focus_ring,
        };
        pick_list::Style {
            text_color: color(c.text_primary),
            placeholder_color: color(c.text_muted),
            handle_color: color(c.text_secondary),
            background: bg(c.surface_sunken),
            border: outline(line, t.shape.field_border_width, t.shape.primary),
        }
    }
}

impl iced::widget::combo_box::Catalog for Theme {}

// ---------------------------------------------------------------------------
// Svg, QR code, table, pane grid, markdown
// ---------------------------------------------------------------------------

/// Svg tints. `Original` keeps the file's colours (logos, illustrations).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Svg {
    /// The file's own colors.
    #[default]
    Original,
    /// Tint with a text role (line icons drawn as SVG).
    Tint(Text),
}

impl svg::Catalog for Theme {
    type Class<'a> = Svg;

    fn default<'a>() -> Self::Class<'a> {
        Svg::Original
    }

    fn style(&self, class: &Self::Class<'_>, _status: svg::Status) -> svg::Style {
        match class {
            Svg::Original => svg::Style { color: None },
            Svg::Tint(text) => svg::Style { color: <Theme as text::Catalog>::style(self, text).color },
        }
    }
}

impl qr_code::Catalog for Theme {
    type Class<'a> = ();

    fn default<'a>() -> Self::Class<'a> {}

    fn style(&self, _class: &Self::Class<'_>) -> qr_code::Style {
        // Dark on light in every scheme: cameras read it best.
        let c = self.colors();
        qr_code::Style { cell: color(c.black), background: color(c.neutral_0) }
    }
}

impl table::Catalog for Theme {
    type Class<'a> = ();

    fn default<'a>() -> Self::Class<'a> {}

    fn style(&self, _class: &Self::Class<'_>) -> table::Style {
        let c = self.colors();
        table::Style { separator_x: bg(c.border_subtle), separator_y: bg(c.border_subtle) }
    }
}

impl pane_grid::Catalog for Theme {
    type Class<'a> = ();

    fn default<'a>() -> <Self as pane_grid::Catalog>::Class<'a> {}

    fn style(&self, _class: &<Self as pane_grid::Catalog>::Class<'_>) -> pane_grid::Style {
        let t = self.tokens();
        let c = &t.color;
        pane_grid::Style {
            hovered_region: pane_grid::Highlight {
                background: bg(c.accent_subtle.with_alpha(0.5)),
                border: outline(c.accent, t.shape.border_2, t.shape.rounded),
            },
            picked_split: pane_grid::Line { color: color(c.accent), width: t.shape.border_2 },
            hovered_split: pane_grid::Line { color: color(c.accent_hover), width: t.shape.border_2 },
        }
    }
}

impl markdown::Catalog for Theme {
    fn code_block<'a>() -> <Self as container::Catalog>::Class<'a> {
        Container::Sunken
    }
}

/// The markdown style for a theme: Geist body, Geist Mono code, `accent-text`
/// links, sunken inline code.
pub fn markdown_style(theme: &Theme) -> markdown::Style {
    let t = theme.tokens();
    let c = &t.color;
    markdown::Style {
        font: crate::font::SANS,
        inline_code_highlight: markdown::Highlight {
            background: bg(c.surface_sunken),
            border: outline(c.border_subtle, t.shape.border_1, t.shape.slight),
        },
        inline_code_padding: Padding::from([0.0, t.size.space_xxs]),
        inline_code_color: color(c.text_primary),
        inline_code_font: crate::font::MONO,
        code_block_font: crate::font::MONO,
        link_color: color(c.accent_text),
    }
}
