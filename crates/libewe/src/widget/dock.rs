//! The dock's parts (`Dock` card): its frame, a launcher (a glyph or an
//! app's icon), the divider and a window tile.
//!
//! - [`dock`]: `surface-raised`, 1px `border-subtle`, `shadow-float`,
//!   `space-s` padding and `space-s` between items; its radius is `primary` +
//!   `space-s`, concentric with the items inside.
//! - [`dock_item`]: a launcher, a square cell of the dock's size (40 / 48 /
//!   64px); a glyph (20 / 24 / 32px, `text-secondary`) or an app's icon.
//!   Hovered `surface-hover` + `text-primary`, pressed `surface-pressed`, its
//!   panel open `accent-subtle` + `accent-text`; `primary` radius; the focus
//!   ring on its edge. Named by its tooltip ("Apps", "Overview",
//!   "Downloads, 34%", an app's name).
//! - [`dock_separator`]: 1px `border-subtle`, `space-s` shorter than the items.
//! - [`dock_window`]: a window tile, 36 × 32 (normal size), the app's 20px
//!   icon, `secondary` radius; solid `accent` behind the icon for the focused
//!   window.
//! - [`dock_app_tile`]: a tile of the apps panel (`Launcher panel` card #4–5):
//!   the app's `control-xl` icon over its name in `caption`, `primary` radius,
//!   `surface-hover` under the pointer; its pin badge (a round `icon-lg +
//!   space-xxs` button at the top right) while hovered — always, in `accent`,
//!   for a pinned app while searching.
//!
//! A launcher and a window tile also answer a right click (`on_menu`: the
//! tile's menu) and a middle click (`on_middle`: a new window, or close the
//! window), as the `ewe.dock` plugin's tiles did.

use iced::widget::{button as iced_button, column, container, hover, mouse_area, row, stack};
use iced::{Alignment, Length, Padding, Size};

use crate::Element;
use crate::focus::{Ring, focusable};
use crate::icon::{IconSize, icon};
use crate::theme::{self, Button as BtnClass, Container, Text as TextClass};
use crate::typography::Type;
use crate::widget::app_icon::app_icon;
use crate::widget::bar::Cell;
use crate::widget::ellipsis::ellipsis;
use crate::widget::tooltip::tooltip;

/// The dock's size (`Dock` card, "Sizes").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DockSize {
    /// 40px items, 20px glyphs, 32 × 28 tiles, 16px app icons.
    Small,
    /// 48px items, 24px glyphs, 36 × 32 tiles, 20px app icons.
    #[default]
    Normal,
    /// 64px items, 32px glyphs, 48 × 40 tiles, 24px app icons.
    Large,
}

impl DockSize {
    /// An item's side.
    pub fn cell(self) -> f32 {
        let s = theme::tokens().size;
        match self {
            DockSize::Small => s.control_xl,
            DockSize::Normal => s.control_2xl,
            // the card's table: 64px (`control-2xl` + `space-md`)
            DockSize::Large => s.control_2xl + s.space_md,
        }
    }

    /// A launcher's glyph: `icon-lg` / `icon-xl` / `icon-2xl` (20 / 24 / 32px).
    pub fn glyph(self) -> IconSize {
        match self {
            DockSize::Small => IconSize::Lg,
            DockSize::Normal => IconSize::Xl,
            DockSize::Large => IconSize::Xxl,
        }
    }

    /// A window tile: width, height, the app icon's size.
    fn tile(self) -> (f32, f32, f32) {
        let s = theme::tokens().size;
        match self {
            DockSize::Small => (s.control_lg, s.control_md, s.icon_md),
            DockSize::Normal => (s.control_lg + s.space_xs, s.control_lg, s.icon_lg),
            DockSize::Large => (s.control_2xl, s.control_xl, s.icon_xl),
        }
    }
}

/// The dock's frame around its items.
pub fn dock<'a, Message: 'a>(items: impl IntoIterator<Item = Element<'a, Message>>) -> Element<'a, Message> {
    let s = theme::tokens().size;
    container(row(items).spacing(s.space_s).align_y(Alignment::Center)).padding(s.space_s).class(Container::Dock).into()
}

/// What a launcher shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DockIcon<'a> {
    /// A Lucide glyph (the launchers: `layers`, `store`, `folder`, `music`).
    Glyph(&'a str),
    /// An app's icon by its desktop entry's Icon name (a pinned app).
    App(String),
}

/// A launcher. Build with [`dock_item`] or [`dock_app`].
pub struct DockItem<'a, Message> {
    icon: DockIcon<'a>,
    label: String,
    open: bool,
    size: DockSize,
    on_press: Option<Message>,
    on_menu: Option<Message>,
    on_middle: Option<Message>,
}

/// A launcher with a glyph, named `label`.
pub fn dock_item<'a, Message>(glyph: &'a str, label: impl Into<String>) -> DockItem<'a, Message> {
    DockItem {
        icon: DockIcon::Glyph(glyph),
        label: label.into(),
        open: false,
        size: DockSize::Normal,
        on_press: None,
        on_menu: None,
        on_middle: None,
    }
}

/// A pinned app: its icon (an Icon name), named by the app.
pub fn dock_app<'a, Message>(icon_name: impl Into<String>, label: impl Into<String>) -> DockItem<'a, Message> {
    DockItem {
        icon: DockIcon::App(icon_name.into()),
        label: label.into(),
        open: false,
        size: DockSize::Normal,
        on_press: None,
        on_menu: None,
        on_middle: None,
    }
}

impl<'a, Message: Clone + 'a> DockItem<'a, Message> {
    /// Its panel is open (`accent-subtle`).
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// The dock's size.
    pub fn size(mut self, size: DockSize) -> Self {
        self.size = size;
        self
    }

    /// What a click sends.
    pub fn on_press(mut self, message: Message) -> Self {
        self.on_press = Some(message);
        self
    }

    /// [`DockItem::on_press`] from an `Option` (`None`: disabled).
    pub fn on_press_maybe(mut self, message: Option<Message>) -> Self {
        self.on_press = message;
        self
    }

    /// What a right click sends (its menu).
    pub fn on_menu(mut self, message: Message) -> Self {
        self.on_menu = Some(message);
        self
    }

    /// What a middle click sends (a new window).
    pub fn on_middle(mut self, message: Message) -> Self {
        self.on_middle = Some(message);
        self
    }
}

/// `content` answering a right and a middle click too, when asked.
fn with_buttons<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
    on_menu: Option<Message>,
    on_middle: Option<Message>,
) -> Element<'a, Message> {
    if on_menu.is_none() && on_middle.is_none() {
        return content.into();
    }
    let mut area = mouse_area(content);
    if let Some(m) = on_menu {
        area = area.on_right_press(m);
    }
    if let Some(m) = on_middle {
        area = area.on_middle_press(m);
    }
    area.into()
}

impl<'a, Message: Clone + 'a> From<DockItem<'a, Message>> for Element<'a, Message> {
    fn from(d: DockItem<'a, Message>) -> Self {
        let cell = d.size.cell();
        let picture: Element<'a, Message> = match d.icon {
            // set as the shell sets its glyphs (its box is its advance),
            // centred in the cell on whole pixels
            DockIcon::Glyph(g) => icon(g).size(d.size.glyph()).typeset().into(),
            // the card has launchers (glyphs) only; a pinned app's picture is
            // the glyph's box grown by `space-s` (32px in the 48px cell)
            DockIcon::App(name) => {
                app_icon(name).px(d.size.glyph().px() + theme::tokens().size.space_s).fallback("app-window").into()
            }
        };
        let cell = Cell { content: picture, min: Size::new(cell, cell), pad: Size::ZERO, mark: None, row: false };
        let btn = iced_button(Element::from(cell))
            .padding(0)
            .on_press_maybe(d.on_press.clone())
            .class(BtnClass::DockItem { open: d.open });
        let btn = focusable(btn).on_activate_maybe(d.on_press).ring(Ring::Inside).radius(theme::tokens().shape.primary);
        tooltip(with_buttons(btn, d.on_menu, d.on_middle), d.label).into()
    }
}

/// The divider between the launchers and the workspaces.
pub fn dock_separator<'a, Message: 'a>(size: DockSize) -> Element<'a, Message> {
    let t = theme::tokens();
    // on whole pixels, in the dock's outline (Glass: `glass-border`)
    crate::widget::bar::rule(
        Size::new(t.shape.border_1, size.cell() - t.size.space_s),
        crate::widget::bar::bar_ground().1,
    )
}

/// A window tile. Build with [`dock_window`].
pub struct DockWindow<Message> {
    icon: String,
    label: String,
    focused: bool,
    size: DockSize,
    on_press: Option<Message>,
    on_menu: Option<Message>,
    on_middle: Option<Message>,
}

/// A window of the app whose Icon name is `icon`, named by its title.
pub fn dock_window<Message>(icon: impl Into<String>, label: impl Into<String>) -> DockWindow<Message> {
    DockWindow {
        icon: icon.into(),
        label: label.into(),
        focused: false,
        size: DockSize::Normal,
        on_press: None,
        on_menu: None,
        on_middle: None,
    }
}

impl<Message> DockWindow<Message> {
    /// The focused window (solid `accent` behind the icon).
    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }

    /// The dock's size.
    pub fn size(mut self, size: DockSize) -> Self {
        self.size = size;
        self
    }

    /// What a click sends (focus that window).
    pub fn on_press(mut self, message: Message) -> Self {
        self.on_press = Some(message);
        self
    }

    /// [`DockWindow::on_press`] from an `Option` (`None`: disabled).
    pub fn on_press_maybe(mut self, message: Option<Message>) -> Self {
        self.on_press = message;
        self
    }

    /// What a right click sends (the window's menu).
    pub fn on_menu(mut self, message: Message) -> Self {
        self.on_menu = Some(message);
        self
    }

    /// What a middle click sends (close the window).
    pub fn on_middle(mut self, message: Message) -> Self {
        self.on_middle = Some(message);
        self
    }
}

impl<'a, Message: Clone + 'a> From<DockWindow<Message>> for Element<'a, Message> {
    fn from(w: DockWindow<Message>) -> Self {
        let (tw, th, app) = w.size.tile();
        let btn = iced_button(container(app_icon(w.icon).px(app).fallback("app-window")).center(Length::Fill))
            .padding(0)
            .width(tw)
            .height(th)
            .on_press_maybe(w.on_press.clone())
            .class(BtnClass::DockWindow { focused: w.focused });
        let btn =
            focusable(btn).on_activate_maybe(w.on_press).ring(Ring::Inside).radius(theme::tokens().shape.secondary);
        tooltip(with_buttons(btn, w.on_menu, w.on_middle), w.label).into()
    }
}

/// A workspace's box in the dock. Build with [`dock_box`].
pub struct DockBox<'a, Message> {
    number: u32,
    focused: bool,
    size: DockSize,
    windows: Vec<Element<'a, Message>>,
    on_press: Option<Message>,
}

/// Workspace `number`'s box (`Dock` card): "3:" in the label style,
/// semibold with tabular numbers (`accent-text` for the workspace the dock
/// stands for, else `text-muted`), then its windows' tiles — or "empty" —
/// `space-xs` apart; a cell tall, at least a cell wide, `space-s` each side,
/// all centred on whole pixels. A click on the box (not a tile) switches to
/// the workspace.
pub fn dock_box<'a, Message>(number: u32) -> DockBox<'a, Message> {
    DockBox { number, focused: false, size: DockSize::Normal, windows: Vec::new(), on_press: None }
}

impl<'a, Message: Clone + 'a> DockBox<'a, Message> {
    /// The workspace the dock stands for (`accent-subtle`, an `accent` line).
    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }

    /// The dock's size.
    pub fn size(mut self, size: DockSize) -> Self {
        self.size = size;
        self
    }

    /// Its windows' tiles ([`dock_window`]); none: "empty".
    pub fn windows(mut self, windows: impl IntoIterator<Item = Element<'a, Message>>) -> Self {
        self.windows.extend(windows);
        self
    }

    /// What a click on the box sends (switch to the workspace).
    pub fn on_press(mut self, message: Message) -> Self {
        self.on_press = Some(message);
        self
    }
}

impl<'a, Message: Clone + 'a> From<DockBox<'a, Message>> for Element<'a, Message> {
    fn from(b: DockBox<'a, Message>) -> Self {
        use crate::theme::Text as TextClass;
        use crate::widget::typeset::typeset;
        let t = theme::tokens();
        let s = &t.size;
        let label = t.typography.styles.label;
        let mut items: Vec<Element<'a, Message>> = vec![
            typeset(format!("{}:", b.number))
                .size(label.size)
                .font(crate::font::sans(crate::font::weight(600)))
                .tabular()
                .class(if b.focused { TextClass::Accent } else { TextClass::Muted })
                .into(),
        ];
        if b.windows.is_empty() {
            items.push(typeset(crate::tr!("libewe-dock-empty")).size(label.size).class(TextClass::Secondary).into());
        }
        items.extend(b.windows);
        let cell = b.size.cell();
        let body = Cell {
            content: crate::widget::bar::center_row(items, s.space_xs),
            min: Size::new(cell, cell),
            pad: Size::new(s.space_s, 0.0),
            mark: None,
            row: false,
        };
        iced_button(Element::from(body))
            .padding(0)
            .on_press_maybe(b.on_press)
            .class(BtnClass::DockBox { focused: b.focused })
            .into()
    }
}

/// A tile of the apps panel. Build with [`dock_app_tile`].
pub struct DockAppTile<Message> {
    icon: String,
    name: String,
    pinned: bool,
    badge: bool,
    on_press: Option<Message>,
    on_middle: Option<Message>,
    on_menu: Option<Message>,
    on_pin: Option<Message>,
}

/// An app in the dock's apps panel (`Launcher panel` card): its icon (an Icon
/// name) over its name; the pin badge at its top right while the pointer is
/// over it.
pub fn dock_app_tile<Message>(icon: impl Into<String>, name: impl Into<String>) -> DockAppTile<Message> {
    DockAppTile {
        icon: icon.into(),
        name: name.into(),
        pinned: false,
        badge: false,
        on_press: None,
        on_middle: None,
        on_menu: None,
        on_pin: None,
    }
}

impl<Message> DockAppTile<Message> {
    /// The app is pinned (the badge is `accent`, its glyph `on-accent`).
    pub fn pinned(mut self, pinned: bool) -> Self {
        self.pinned = pinned;
        self
    }

    /// Show the badge whether hovered or not (a pinned app while searching).
    pub fn badge(mut self, always: bool) -> Self {
        self.badge = always;
        self
    }

    /// What a click sends (open the app, or bring it forward).
    pub fn on_press(mut self, message: Message) -> Self {
        self.on_press = Some(message);
        self
    }

    /// [`DockAppTile::on_press`] from an `Option` (`None`: disabled).
    pub fn on_press_maybe(mut self, message: Option<Message>) -> Self {
        self.on_press = message;
        self
    }

    /// What a middle click sends (a new window).
    pub fn on_middle(mut self, message: Message) -> Self {
        self.on_middle = Some(message);
        self
    }

    /// What a right click sends (its menu).
    pub fn on_menu(mut self, message: Message) -> Self {
        self.on_menu = Some(message);
        self
    }

    /// What the pin badge sends (pin or unpin); without it there is no badge.
    pub fn on_pin(mut self, message: Message) -> Self {
        self.on_pin = Some(message);
        self
    }
}

/// A tile's height: the icon, its caption's line height, `space-s` above
/// and below and `space-xs` between (`PinnedApps.qml`'s `tileH`).
pub fn dock_app_tile_height() -> f32 {
    let t = theme::tokens();
    let s = &t.size;
    s.control_xl + t.typography.styles.caption.line_height + 2.0 * s.space_s + s.space_xs
}

impl<'a, Message: Clone + 'a> From<DockAppTile<Message>> for Element<'a, Message> {
    fn from(a: DockAppTile<Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let body = column![
            app_icon(a.icon).px(s.control_xl).fallback("app-window"),
            ellipsis(a.name.clone())
                .style(Type::Caption)
                .class(TextClass::Secondary)
                .width(Length::Fill)
                .align_x(iced::alignment::Horizontal::Center),
        ]
        .spacing(s.space_xs)
        .align_x(Alignment::Center);
        let tile = iced_button(container(body).center_x(Length::Fill).center_y(Length::Fill))
            .padding(Padding::from([s.space_s, s.space_xs]))
            .width(Length::Fill)
            .height(dock_app_tile_height())
            .on_press_maybe(a.on_press.clone())
            .class(BtnClass::GridItem { selected: false, drop: false });
        let tile = focusable(tile).on_activate_maybe(a.on_press).ring(Ring::Inside).radius(t.shape.primary);
        let tile: Element<'a, Message> = match a.on_pin {
            None => tile.into(),
            Some(pin) => {
                let d = s.icon_lg + s.space_xxs;
                let badge = iced_button(container(icon("pin").px(s.icon_xs)).center(Length::Fill))
                    .padding(0)
                    .width(d)
                    .height(d)
                    .on_press(pin)
                    .class(BtnClass::PinBadge { pinned: a.pinned });
                let badge = tooltip(badge, if a.pinned { "Unpin" } else { "Pin" });
                let corner = container(badge)
                    .padding(Padding { top: s.space_xxs, right: s.space_s, ..Padding::ZERO })
                    .align_right(Length::Fill)
                    .width(Length::Fill);
                if a.badge { stack![tile, corner].into() } else { hover(tile, corner) }
            }
        };
        with_buttons(tile, a.on_menu, a.on_middle)
    }
}
