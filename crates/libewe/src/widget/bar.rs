//! The bar's parts (`Bar` card): the strip, a module, the divider, a tray
//! icon, and the Quick settings button with the clock inside it.
//!
//! - [`bar_strip`]: the strip — `surface-base`, a 1px `border-subtle` line
//!   along its inner edge (below a top bar, above the merged bar at the
//!   bottom), `space-s` side padding. It has no height of its own: its
//!   modules plus `space-xs` above and below (36 / 40 / 48 for small /
//!   normal / large icons). Start, center (kept on the screen's centre) and
//!   end zones; the end zone's rhythm is `space-xs`.
//! - [`bar_module`]: a module — `control-lg` tall (`control-md` / `control-xl`
//!   in the small / large bar), `space-s` side padding (none for an
//!   icon-only module), `primary` radius; `text-secondary` at rest,
//!   `surface-hover` + `text-primary` hovered, `surface-pressed` +
//!   `text-primary` while its popup is open, the focus ring on its edge.
//! - [`bar_separator`]: 1px × `icon-md` of `border-subtle`, `space-xs` each side.
//! - [`tray_item`]: an app's tray icon, `icon-lg` wide; single-colour glyphs
//!   in `text-secondary`. Left click activates, right click asks for its menu
//!   (`on_menu`).
//! - [`quick_settings_button`]: one pill holding the status glyphs (`space-s`
//!   apart) and the clock at its end (13px weight 600 `text-primary`,
//!   tabular numbers), `space-s` + `space-xs` side padding. It opens Quick
//!   settings.

use iced::widget::{Space, button as iced_button, column, container, row, text};
use iced::{Alignment, Length, Padding};

use crate::focus::{Ring, focusable};
use crate::icon::{IconSize, icon};
use crate::theme::{self, Button as BtnClass, Container, Text as TextClass};
use crate::widget::size::ControlSize;
use crate::widget::status_glyph::StatusGlyph;
use crate::widget::tooltip::tooltip;
use crate::{Element, font};

/// The bar's icon size (`[desktop.bar] icon_size`; card: "Sizes").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BarSize {
    /// Modules `control-md`, glyphs `icon-md`: a 36px bar.
    Small,
    /// Modules `control-lg`, glyphs `icon-lg`: the 40px `bar-height`.
    #[default]
    Normal,
    /// Modules `control-xl`, glyphs `icon-xl`: the 48px `bar-height-lg`.
    Large,
}

impl BarSize {
    /// A module's height.
    pub fn module(self) -> f32 {
        let s = theme::tokens().size;
        match self {
            BarSize::Small => s.control_md,
            BarSize::Normal => s.control_lg,
            BarSize::Large => s.control_xl,
        }
    }

    /// The glyph size inside a module.
    pub fn glyph(self) -> IconSize {
        match self {
            BarSize::Small => IconSize::Md,
            BarSize::Normal => IconSize::Lg,
            BarSize::Large => IconSize::Xl,
        }
    }

    /// The bar's height: a module plus `space-xs` above and below.
    pub fn height(self) -> f32 {
        self.module() + 2.0 * theme::tokens().size.space_xs
    }
}

impl From<ControlSize> for BarSize {
    fn from(c: ControlSize) -> Self {
        match c {
            ControlSize::Sm | ControlSize::Md => BarSize::Small,
            ControlSize::Lg => BarSize::Normal,
            _ => BarSize::Large,
        }
    }
}

// ---------------------------------------------------------------------------
// Strip
// ---------------------------------------------------------------------------

/// The bar's strip. Build with [`bar_strip`].
pub struct BarStrip<'a, Message> {
    start: Element<'a, Message>,
    center: Option<Element<'a, Message>>,
    end: Element<'a, Message>,
    bottom: bool,
}

/// A strip with its start (workspace chip, focused app) and end (tray,
/// modules, the Quick settings button) zones.
pub fn bar_strip<'a, Message: 'a>(
    start: impl Into<Element<'a, Message>>,
    end: impl Into<Element<'a, Message>>,
) -> BarStrip<'a, Message> {
    BarStrip { start: start.into(), center: None, end: end.into(), bottom: false }
}

impl<'a, Message: 'a> BarStrip<'a, Message> {
    /// Something kept on the screen's centre (a plugin's slot; the merged
    /// bar's dock).
    pub fn center(mut self, center: impl Into<Element<'a, Message>>) -> Self {
        self.center = Some(center.into());
        self
    }

    /// The merged layout: the strip runs along the bottom edge, its line on top.
    pub fn bottom(mut self, bottom: bool) -> Self {
        self.bottom = bottom;
        self
    }
}

impl<'a, Message: 'a> From<BarStrip<'a, Message>> for Element<'a, Message> {
    fn from(b: BarStrip<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let zones: Element<'a, Message> = match b.center {
            // the centre is centred on the strip whatever the zones' widths:
            // two equal halves around it
            Some(c) => row![
                container(b.start).width(Length::Fill).align_left(Length::Fill),
                c,
                container(b.end).width(Length::Fill).align_right(Length::Fill),
            ]
            .align_y(Alignment::Center)
            .into(),
            None => row![b.start, Space::new().width(Length::Fill), b.end].align_y(Alignment::Center).into(),
        };
        // the line is inside the bar's height (`box-sizing: border-box`):
        // a 40px bar is 4 + 32 + 3 + the 1px line
        let line_side = s.space_xs - t.shape.border_1;
        let pad = if b.bottom {
            Padding { top: line_side, right: s.space_s, bottom: s.space_xs, left: s.space_s }
        } else {
            Padding { top: s.space_xs, right: s.space_s, bottom: line_side, left: s.space_s }
        };
        let strip = container(zones).padding(pad).width(Length::Fill).class(Container::Window);
        let line = container(Space::new().width(Length::Fill).height(t.shape.border_1))
            .class(Container::fill(t.color.border_subtle));
        let body = if b.bottom { column![line, strip] } else { column![strip, line] };
        body.width(Length::Fill).into()
    }
}

// ---------------------------------------------------------------------------
// Module
// ---------------------------------------------------------------------------

/// A bar module. Build with [`bar_module`].
pub struct BarModule<'a, Message> {
    content: Element<'a, Message>,
    label: Option<String>,
    open: bool,
    icon_only: bool,
    size: BarSize,
    padding: Option<f32>,
    on_press: Option<Message>,
}

/// A module around `content` (a glyph, a glyph with a count, a word).
pub fn bar_module<'a, Message>(content: impl Into<Element<'a, Message>>) -> BarModule<'a, Message> {
    BarModule {
        content: content.into(),
        label: None,
        open: false,
        icon_only: false,
        size: BarSize::Normal,
        padding: None,
        on_press: None,
    }
}

/// An icon-only module: the glyph at the bar's size, `label` its tooltip and
/// accessible name ("Updates, 12 available").
pub fn bar_icon_module<'a, Message: 'a>(glyph: &'a str, label: impl Into<String>) -> BarModule<'a, Message> {
    let mut m = bar_module(icon(glyph).size(IconSize::Lg));
    m.icon_only = true;
    m.label = Some(label.into());
    m
}

impl<'a, Message: Clone + 'a> BarModule<'a, Message> {
    /// Its popup is open (`surface-pressed`).
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// The bar's size.
    pub fn size(mut self, size: impl Into<BarSize>) -> Self {
        self.size = size.into();
        self
    }

    /// Its tooltip and accessible name.
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// What a click sends.
    pub fn on_press(mut self, message: Message) -> Self {
        self.on_press = Some(message);
        self
    }

    /// What a click sends, if anything.
    pub fn on_press_maybe(mut self, message: Option<Message>) -> Self {
        self.on_press = message;
        self
    }

    fn side_padding(mut self, px: f32) -> Self {
        self.padding = Some(px);
        self
    }
}

impl<'a, Message: Clone + 'a> From<BarModule<'a, Message>> for Element<'a, Message> {
    fn from(m: BarModule<'a, Message>) -> Self {
        let s = theme::tokens().size;
        let h = m.size.module();
        let pad = if m.icon_only { 0.0 } else { m.padding.unwrap_or(s.space_s) };
        let inner = container(m.content).center_y(Length::Fill);
        let inner = if m.icon_only { inner.center_x(h) } else { inner };
        let btn = iced_button(inner)
            .padding(Padding::from([0.0, pad]))
            .height(h)
            .on_press_maybe(m.on_press.clone())
            .class(BtnClass::BarModule { open: m.open });
        let btn = focusable(btn).on_activate_maybe(m.on_press).ring(Ring::Inside).radius(theme::tokens().shape.primary);
        match m.label {
            Some(l) => tooltip(btn, l).into(),
            None => btn.into(),
        }
    }
}

/// The divider between groups of modules.
pub fn bar_separator<'a, Message: 'a>() -> Element<'a, Message> {
    let t = theme::tokens();
    let s = &t.size;
    container(
        container(Space::new().width(t.shape.border_1).height(s.icon_md)).class(Container::fill(t.color.border_subtle)),
    )
    .padding([0.0, s.space_xs])
    .into()
}

// ---------------------------------------------------------------------------
// Tray
// ---------------------------------------------------------------------------

/// A tray icon. Build with [`tray_item`].
pub struct TrayItem<'a, Message> {
    icon: Element<'a, Message>,
    label: String,
    on_press: Option<Message>,
    on_menu: Option<Message>,
}

/// An app's tray icon: a Lucide glyph (single-colour, tinted
/// `text-secondary`) or any element (an app's own coloured icon), named
/// `label` (the app's title).
pub fn tray_item<'a, Message: 'a>(glyph: &'a str, label: impl Into<String>) -> TrayItem<'a, Message> {
    let s = theme::tokens().size;
    // the glyph is 80% of the icon box (`.ewe-trayicon .ewe-icon`)
    TrayItem {
        icon: icon(glyph).px(s.icon_lg * 0.8).class(TextClass::Secondary).into(),
        label: label.into(),
        on_press: None,
        on_menu: None,
    }
}

/// A tray icon drawn by the app (a coloured picture).
pub fn tray_item_with<'a, Message: 'a>(
    picture: impl Into<Element<'a, Message>>,
    label: impl Into<String>,
) -> TrayItem<'a, Message> {
    TrayItem { icon: picture.into(), label: label.into(), on_press: None, on_menu: None }
}

impl<'a, Message: Clone + 'a> TrayItem<'a, Message> {
    /// A left click: activate the app.
    pub fn on_press(mut self, message: Message) -> Self {
        self.on_press = Some(message);
        self
    }

    /// A right click: its menu.
    pub fn on_menu(mut self, message: Message) -> Self {
        self.on_menu = Some(message);
        self
    }
}

impl<'a, Message: Clone + 'a> From<TrayItem<'a, Message>> for Element<'a, Message> {
    fn from(t: TrayItem<'a, Message>) -> Self {
        let s = theme::tokens().size;
        let boxed = container(t.icon).center(s.icon_lg);
        let pressable = iced_button(boxed).padding(0).on_press_maybe(t.on_press.clone()).class(BtnClass::Plain);
        let area = match t.on_menu {
            Some(m) => iced::widget::mouse_area(pressable).on_right_press(m).into(),
            None => Element::from(pressable),
        };
        let area =
            focusable(area).on_activate_maybe(t.on_press).ring(Ring::Outside).radius(theme::tokens().shape.slight);
        tooltip(area, t.label).into()
    }
}

/// The tray: icons `space-xs` apart.
pub fn tray<'a, Message: 'a>(items: impl IntoIterator<Item = Element<'a, Message>>) -> Element<'a, Message> {
    row(items).spacing(theme::tokens().size.space_xs).align_y(Alignment::Center).into()
}

// ---------------------------------------------------------------------------
// Quick settings button
// ---------------------------------------------------------------------------

/// The Quick settings button. Build with [`quick_settings_button`].
pub struct QuickSettingsButton<'a, Message> {
    glyphs: Vec<StatusGlyph>,
    clock: String,
    open: bool,
    size: BarSize,
    on_press: Option<Message>,
    _content: std::marker::PhantomData<&'a ()>,
}

/// The status glyphs that apply now, then the clock ("Thu 17 Sep  16:18";
/// the shell formats it — the locale's 12- or 24-hour clock).
pub fn quick_settings_button<'a, Message>(
    glyphs: impl IntoIterator<Item = StatusGlyph>,
    clock: impl Into<String>,
) -> QuickSettingsButton<'a, Message> {
    QuickSettingsButton {
        glyphs: glyphs.into_iter().collect(),
        clock: clock.into(),
        open: false,
        size: BarSize::Normal,
        on_press: None,
        _content: std::marker::PhantomData,
    }
}

impl<'a, Message: Clone + 'a> QuickSettingsButton<'a, Message> {
    /// Quick settings is open.
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// The bar's size.
    pub fn size(mut self, size: impl Into<BarSize>) -> Self {
        self.size = size.into();
        self
    }

    /// What a click sends (open or close Quick settings).
    pub fn on_press(mut self, message: Message) -> Self {
        self.on_press = Some(message);
        self
    }
}

impl<'a, Message: Clone + 'a> From<QuickSettingsButton<'a, Message>> for Element<'a, Message> {
    fn from(q: QuickSettingsButton<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let glyph = q.size.glyph();
        let ink = if q.open { TextClass::Primary } else { TextClass::Secondary };
        let words: Vec<String> = q.glyphs.iter().map(StatusGlyph::words).collect();
        let mut r = row(q.glyphs.into_iter().map(|g| g.size(glyph).ink(ink).into()))
            .spacing(s.space_s)
            .align_y(Alignment::Center);
        r = r.push(
            text(q.clock)
                .size(s.font_md)
                .line_height(iced::widget::text::LineHeight::Absolute(s.line_md.into()))
                .font(font::sans(font::weight(600)))
                .class(TextClass::Primary),
        );
        let label = if words.is_empty() { None } else { Some(words.join(", ")) };
        let mut m =
            bar_module(r).size(q.size).open(q.open).on_press_maybe(q.on_press).side_padding(s.space_s + s.space_xs);
        m.label = label;
        m.into()
    }
}
