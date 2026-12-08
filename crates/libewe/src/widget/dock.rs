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

use iced::widget::{button as iced_button, container, row};
use iced::{Alignment, Length};

use crate::Element;
use crate::focus::{Ring, focusable};
use crate::icon::{IconSize, icon};
use crate::theme::{self, Button as BtnClass, Container};
use crate::widget::app_icon::app_icon;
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

    fn glyph(self) -> IconSize {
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
}

/// A launcher with a glyph, named `label`.
pub fn dock_item<'a, Message>(glyph: &'a str, label: impl Into<String>) -> DockItem<'a, Message> {
    DockItem { icon: DockIcon::Glyph(glyph), label: label.into(), open: false, size: DockSize::Normal, on_press: None }
}

/// A pinned app: its icon (an Icon name), named by the app.
pub fn dock_app<'a, Message>(icon_name: impl Into<String>, label: impl Into<String>) -> DockItem<'a, Message> {
    DockItem {
        icon: DockIcon::App(icon_name.into()),
        label: label.into(),
        open: false,
        size: DockSize::Normal,
        on_press: None,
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
}

impl<'a, Message: Clone + 'a> From<DockItem<'a, Message>> for Element<'a, Message> {
    fn from(d: DockItem<'a, Message>) -> Self {
        let cell = d.size.cell();
        let picture: Element<'a, Message> = match d.icon {
            DockIcon::Glyph(g) => icon(g).size(d.size.glyph()).into(),
            // the card has launchers (glyphs) only; a pinned app's picture is
            // the glyph's box grown by `space-s` (32px in the 48px cell)
            DockIcon::App(name) => {
                app_icon(name).px(d.size.glyph().px() + theme::tokens().size.space_s).fallback("app-window").into()
            }
        };
        let btn = iced_button(container(picture).center(Length::Fill))
            .padding(0)
            .width(cell)
            .height(cell)
            .on_press_maybe(d.on_press.clone())
            .class(BtnClass::DockItem { open: d.open });
        let btn = focusable(btn).on_activate_maybe(d.on_press).ring(Ring::Inside).radius(theme::tokens().shape.primary);
        tooltip(btn, d.label).into()
    }
}

/// The divider between the launchers and the workspaces.
pub fn dock_separator<'a, Message: 'a>(size: DockSize) -> Element<'a, Message> {
    let t = theme::tokens();
    container(crate::widget::space().width(t.shape.border_1).height(size.cell() - t.size.space_s))
        .class(Container::fill(t.color.border_subtle))
        .into()
}

/// A window tile. Build with [`dock_window`].
pub struct DockWindow<Message> {
    icon: String,
    label: String,
    focused: bool,
    size: DockSize,
    on_press: Option<Message>,
}

/// A window of the app whose Icon name is `icon`, named "App: window title".
pub fn dock_window<Message>(icon: impl Into<String>, label: impl Into<String>) -> DockWindow<Message> {
    DockWindow { icon: icon.into(), label: label.into(), focused: false, size: DockSize::Normal, on_press: None }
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
        tooltip(btn, w.label).into()
    }
}
