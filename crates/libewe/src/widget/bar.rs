//! The bar's parts (`Bar` card): the strip, a module, the divider, a tray
//! icon, and the Quick settings button with the clock inside it.
//!
//! - [`bar_strip`]: the strip — `surface-base` (Glass: at the bar opacity),
//!   `space-s` side padding (`space-s` + `space-xs` in the large bar). It
//!   has no height of its own: its modules plus `space-xs` above and below
//!   (36 / 40 / 48 for small / normal / large icons), and a 1px
//!   `border-subtle` line (Glass: `glass-border`) outside that height,
//!   along its inner edge — below a top bar, above the merged bar — as the
//!   shell draws it (`Bar.qml`: the window is the bar plus the line, the
//!   bar's height is what it reserves). Start, center (kept on the
//!   screen's centre) and end zones.
//! - [`bar_module`]: a module — `control-lg` tall and at least as wide
//!   (`control-md` / `control-xl` in the small / large bar), `space-s` side
//!   padding (`space-s` + `space-xs` in the large bar; none for an
//!   icon-only module), `primary` radius, its content centred on whole
//!   pixels; `text-secondary` at rest, `surface-hover` + `text-primary`
//!   hovered, `surface-pressed` + `text-primary` while its popup is open,
//!   the focus ring on its edge.
//! - [`bar_separator`]: 1px × `icon-md` (`icon-lg` in the large bar) of
//!   `border-subtle`, `space-xs` each side, on whole pixels.
//! - [`tray_item`]: an app's tray icon at the bar's glyph size in a
//!   module-sized cell; single-colour glyphs in `text-secondary`. Left click
//!   activates, right click asks for its menu (`on_menu`).
//! - [`quick_settings_button`]: one pill holding the status glyphs (`space-s`
//!   apart) and the clock at its end — the date and the time, `space-s`
//!   apart, 13px (15px in the large bar) weight 600 `text-primary` with
//!   tabular numbers — `space-s` + `space-xs` side padding. It opens Quick
//!   settings; the wheel changes the volume (`on_scroll`).
//!
//! Positions follow the shell's pixel rules (the QML bar is the reference):
//! a centred child lands on whole pixels the way Qt Quick centres
//! (`alignWhenCentered`), and the 1px divider is snapped to a whole pixel
//! column, never smeared over two.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Shell, Widget, mouse, overlay, renderer};
use iced::mouse::ScrollDelta;
use iced::widget::{Space, button as iced_button, column, container, row};
use iced::{Alignment, Event, Length, Padding, Point, Rectangle, Size, Vector};

use crate::focus::{Ring, focusable};
use crate::icon::{IconSize, icon};
use crate::theme::{self, Button as BtnClass, Container, Rgba, Text as TextClass};
use crate::widget::size::ControlSize;
use crate::widget::status_glyph::StatusGlyph;
use crate::widget::tooltip::tooltip;
use crate::widget::typeset::typeset;
use crate::{Element, Renderer, Theme, font};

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

    /// The bar's height: a module plus `space-xs` above and below (what it
    /// reserves; its line is drawn outside it).
    pub fn height(self) -> f32 {
        self.module() + 2.0 * theme::tokens().size.space_xs
    }

    /// A module's side padding, and the strip's: `space-s`, `space-s` +
    /// `space-xs` in the large bar (`.ewe-bar--lg`).
    pub fn padding(self) -> f32 {
        let s = theme::tokens().size;
        if self == BarSize::Large { s.space_s + s.space_xs } else { s.space_s }
    }

    /// The bar's text: 13px (15px in the large bar) — the clock, the
    /// workspace number, the focused app.
    pub fn text(self) -> f32 {
        let s = theme::tokens().size;
        if self == BarSize::Large { s.font_lg } else { s.font_md }
    }

    /// The bar's small text: 12px (13px in the large bar) — the keyboard
    /// layout's letters, the battery's %.
    pub fn small_text(self) -> f32 {
        let s = theme::tokens().size;
        if self == BarSize::Large { s.font_md } else { s.font_s }
    }

    /// The divider's height: `icon-md`, `icon-lg` in the large bar.
    pub fn rule(self) -> f32 {
        let s = theme::tokens().size;
        if self == BarSize::Large { s.icon_lg } else { s.icon_md }
    }
}

/// The strip's fill and line: `surface-base` and `border-subtle`, or — Glass
/// (bar opacity below 100) — `surface-base` at the bar opacity and
/// `glass-border` (`Theme.barGround`, `Theme.barOutline`).
pub fn bar_ground() -> (Rgba, Rgba) {
    let t = theme::tokens();
    if t.surface.glass {
        (t.color.surface_base.with_alpha(t.surface.bar_alpha), t.color.glass_border)
    } else {
        (t.color.surface_base, t.color.border_subtle)
    }
}

// ---------------------------------------------------------------------------
// Pixel rules
// ---------------------------------------------------------------------------

/// Half of `size` the way Qt Quick centres (`anchors.alignWhenCentered`, on by
/// default): a size that rounds to an odd number of pixels rounds its half
/// up, so a centred child lands on a whole pixel.
fn qt_half(size: f32) -> f32 {
    if (size.round() as i64) % 2 != 0 { (size + 1.0) / 2.0 } else { size / 2.0 }
}

/// Where a `child` px item starts when centred in a `parent` px one, as the
/// shell centres (Qt Quick's `anchors.centerIn` / `verticalCenter`).
pub fn center_offset(parent: f32, child: f32) -> f32 {
    qt_half(parent) - qt_half(child)
}

/// The width a Lucide glyph of `px` takes in the shell's rows: its one-em
/// advance as FreeType hands it to Qt (`Text.implicitWidth`) — the 16.16
/// scale rounded, the 26.6 advance rounded down — so 20px is 19 63/64 and
/// a pill of glyphs is as wide as the QML one, to the 64th.
pub fn glyph_advance(px: f32) -> f32 {
    // Lucide's em is 1000 units, every glyph one em wide
    crate::widget::typeset::freetype_advance(1000.0, px, 1000) / 64.0
}

/// A pixel range snapped the way an unsmoothed rectangle is filled: every
/// pixel whose centre is inside it.
fn snap(from: f32, len: f32) -> (f32, f32) {
    let a = (from - 0.5).ceil();
    let b = (from + len - 0.5).ceil();
    (a, (b - a).max(0.0))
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
    size: BarSize,
}

/// A strip with its start (workspace chip, focused app) and end (tray,
/// modules, the Quick settings button) zones.
pub fn bar_strip<'a, Message: 'a>(
    start: impl Into<Element<'a, Message>>,
    end: impl Into<Element<'a, Message>>,
) -> BarStrip<'a, Message> {
    BarStrip { start: start.into(), center: None, end: end.into(), bottom: false, size: BarSize::Normal }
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

    /// The bar's size: the large bar's edges are `space-s` + `space-xs`.
    pub fn size(mut self, size: impl Into<BarSize>) -> Self {
        self.size = size.into();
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
        // the strip is its content plus `space-xs` above and below; the line
        // is outside it (a 40px bar and its line: 41px)
        let edge = b.size.padding();
        let pad = Padding { top: s.space_xs, right: edge, bottom: s.space_xs, left: edge };
        let (fill, rule) = bar_ground();
        let strip = container(zones).padding(pad).width(Length::Fill).class(Container::fill(fill));
        let line = container(Space::new().width(Length::Fill).height(t.shape.border_1)).class(Container::fill(rule));
        let body = if b.bottom { column![line, strip] } else { column![strip, line] };
        body.width(Length::Fill).into()
    }
}

// ---------------------------------------------------------------------------
// Module
// ---------------------------------------------------------------------------

/// A bar module. Build with [`bar_module`].
pub struct BarModule<'a, Message> {
    content: Option<Element<'a, Message>>,
    glyph: Option<&'a str>,
    label: Option<String>,
    open: bool,
    size: BarSize,
    padding: Option<f32>,
    on_press: Option<Message>,
}

/// A module around `content` (a glyph, a glyph with a count, a word).
pub fn bar_module<'a, Message>(content: impl Into<Element<'a, Message>>) -> BarModule<'a, Message> {
    BarModule {
        content: Some(content.into()),
        glyph: None,
        label: None,
        open: false,
        size: BarSize::Normal,
        padding: None,
        on_press: None,
    }
}

/// An icon-only module: the glyph at the bar's glyph size (`icon-md` /
/// `icon-lg` / `icon-xl`), `label` its tooltip and accessible name
/// ("Updates, 12 available"). A `control-*` square, no side padding.
pub fn bar_icon_module<'a, Message: 'a>(glyph: &'a str, label: impl Into<String>) -> BarModule<'a, Message> {
    BarModule {
        content: None,
        glyph: Some(glyph),
        label: Some(label.into()),
        open: false,
        size: BarSize::Normal,
        padding: Some(0.0),
        on_press: None,
    }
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

    /// Its side padding instead of the bar's (0 for content that is a glyph
    /// alone; the Quick settings button's `space-s` + `space-xs`).
    pub fn padding(mut self, px: f32) -> Self {
        self.padding = Some(px);
        self
    }
}

impl<'a, Message: Clone + 'a> From<BarModule<'a, Message>> for Element<'a, Message> {
    fn from(m: BarModule<'a, Message>) -> Self {
        let s = theme::tokens().size;
        let h = m.size.module();
        let content = match (m.content, m.glyph) {
            (Some(c), _) => c,
            (None, Some(g)) => icon(g).size(m.size.glyph()).typeset().into(),
            (None, None) => Space::new().into(),
        };
        // `.ewe-barmod`: at least `control-*` square, the content centred,
        // `space-xxs` above and below when it is taller than the module
        let cell = Cell {
            content,
            min: Size::new(h, h),
            pad: Size::new(m.padding.unwrap_or(m.size.padding()), s.space_xxs),
            mark: None,
            row: false,
        };
        let btn = iced_button(Element::from(cell))
            .padding(0)
            .on_press_maybe(m.on_press.clone())
            .class(BtnClass::BarModule { open: m.open });
        let btn = focusable(btn).on_activate_maybe(m.on_press).ring(Ring::Inside).radius(theme::tokens().shape.primary);
        match m.label {
            Some(l) => tooltip(btn, l).into(),
            None => btn.into(),
        }
    }
}

/// The divider. Build with [`bar_separator`].
#[derive(Debug, Clone, Copy)]
pub struct BarSeparator {
    size: BarSize,
}

/// The divider between groups of modules: 1px of `border-subtle` (Glass:
/// `glass-border`), `space-xs` each side.
pub fn bar_separator() -> BarSeparator {
    BarSeparator { size: BarSize::Normal }
}

impl BarSeparator {
    /// The bar's size: `icon-md` tall, `icon-lg` in the large bar.
    pub fn size(mut self, size: impl Into<BarSize>) -> Self {
        self.size = size.into();
        self
    }
}

impl<'a, Message: 'a> From<BarSeparator> for Element<'a, Message> {
    fn from(b: BarSeparator) -> Self {
        let t = theme::tokens();
        container(rule(Size::new(t.shape.border_1, b.size.rule()), bar_ground().1))
            .padding([0.0, t.size.space_xs])
            .into()
    }
}

/// A module's box: at least `min`, else its content plus `pad` on each side,
/// the content centred as the shell centres (whole pixels, Qt Quick's rule);
/// optionally a mark drawn over it (the workspace chip's underline). As a
/// row ([`center_row`]), it is the content itself — a `row` — with every
/// child centred across it by that rule.
pub(crate) struct Cell<'a, Message> {
    pub(crate) content: Element<'a, Message>,
    pub(crate) min: Size,
    pub(crate) pad: Size,
    pub(crate) mark: Option<Mark>,
    pub(crate) row: bool,
}

/// Children side by side, `spacing` apart, each centred across the row on
/// whole pixels the way the shell's rows centre theirs (Qt Quick's
/// `anchors.verticalCenter`): a 16px glyph beside 17px text sits 1px down,
/// not half a pixel. The bar's clusters and the pill are such rows.
pub fn center_row<'a, Message: 'a>(
    children: impl IntoIterator<Item = Element<'a, Message>>,
    spacing: f32,
) -> Element<'a, Message> {
    Cell {
        content: row(children).spacing(spacing).align_y(Alignment::Start).into(),
        min: Size::ZERO,
        pad: Size::ZERO,
        mark: None,
        row: true,
    }
    .into()
}

/// A bar of colour centred along a cell's bottom edge, `bottom` above it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Mark {
    pub(crate) size: Size,
    pub(crate) bottom: f32,
    pub(crate) radius: f32,
    pub(crate) color: Rgba,
}

impl<Message> Widget<Message, Theme, Renderer> for Cell<'_, Message> {
    fn tag(&self) -> tree::Tag {
        self.content.as_widget().tag()
    }

    fn state(&self) -> tree::State {
        self.content.as_widget().state()
    }

    fn children(&self) -> Vec<Tree> {
        self.content.as_widget().children()
    }

    fn diff(&self, tree: &mut Tree) {
        self.content.as_widget().diff(tree);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let loose = layout::Limits::new(Size::ZERO, limits.max());
        let node = self.content.as_widget_mut().layout(tree, renderer, &loose);
        if self.row {
            let h = node.size().height;
            let children = node
                .children()
                .iter()
                .map(|c| {
                    let b = c.bounds();
                    c.clone().move_to(Point::new(b.x, center_offset(h, b.height)))
                })
                .collect();
            return layout::Node::with_children(node.size(), vec![layout::Node::with_children(node.size(), children)]);
        }
        let c = node.size();
        let size = Size::new(
            self.min.width.max(c.width + 2.0 * self.pad.width),
            self.min.height.max(c.height + 2.0 * self.pad.height),
        );
        let at = Point::new(center_offset(size.width, c.width), center_offset(size.height, c.height));
        layout::Node::with_children(size, vec![node.move_to(at)])
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        if let Some(content) = layout.children().next() {
            self.content.as_widget_mut().operate(tree, content, renderer, operation);
        }
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        if let Some(content) = layout.children().next() {
            self.content.as_widget_mut().update(tree, event, content, cursor, renderer, clipboard, shell, viewport);
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        if let Some(content) = layout.children().next() {
            self.content.as_widget().draw(tree, renderer, theme, style, content, cursor, viewport);
        }
        if let Some(m) = self.mark {
            use iced::advanced::Renderer as _;
            let b = layout.bounds();
            let at = Point::new(b.x + center_offset(b.width, m.size.width), b.y + b.height - m.bottom - m.size.height);
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle::new(at, m.size),
                    border: iced::Border { radius: m.radius.into(), ..Default::default() },
                    ..Default::default()
                },
                theme::color(m.color),
            );
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        layout.children().next().map_or(mouse::Interaction::None, |content| {
            self.content.as_widget().mouse_interaction(tree, content, cursor, viewport, renderer)
        })
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        let content = layout.children().next()?;
        self.content.as_widget_mut().overlay(tree, content, renderer, viewport, translation)
    }
}

impl<'a, Message: 'a> From<Cell<'a, Message>> for Element<'a, Message> {
    fn from(c: Cell<'a, Message>) -> Self {
        Element::new(c)
    }
}

/// A bar glyph with its Badge (`Bar` card, "Badges"; `BarIcon.qml`): a
/// count `space-s` above the glyph and starting `space-s` before its right
/// edge (a dot 1px above, `space-xxs` before), ringed in the bar's colour
/// (no ring on Glass); the glyph's box grows by what the badge hangs over
/// it — on its right, or on both sides when the glyph is alone in its
/// module (`centered`: the updates button), so the count sits inside the
/// module. `px` is the glyph's size.
pub fn bar_badge<'a, Message: 'a>(
    glyph: impl Into<Element<'a, Message>>,
    px: f32,
    badge: crate::widget::badge::Badge<'a>,
    centered: bool,
) -> Element<'a, Message> {
    let t = theme::tokens();
    let dot = badge.is_dot();
    let ring = !t.surface.glass;
    let badge = if ring { badge.ring() } else { badge };
    let spec = crate::widget::paint::GlyphBadge {
        px,
        inset: if dot { t.size.space_xxs } else { t.size.space_s },
        rise: if dot { t.shape.border_1 } else { t.size.space_s },
        ring: if ring { t.shape.border_2 } else { 0.0 },
        centered,
    };
    crate::widget::paint::glyph_badged(glyph, badge, spec).into()
}

/// A solid rule of `size` on whole pixels (the bar's divider, the dock's).
pub(crate) fn rule<'a, Message: 'a>(size: Size, color: Rgba) -> Element<'a, Message> {
    Element::new(Rule { size, color })
}

/// A solid rule on whole pixels: the pixels whose centres it covers, filled
/// — never two half-lit columns where a layout lands it between pixels.
struct Rule {
    size: Size,
    color: Rgba,
}

impl<Message> Widget<Message, Theme, Renderer> for Rule {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(self.size.width), Length::Fixed(self.size.height))
    }

    fn layout(&mut self, _tree: &mut Tree, _renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.resolve(self.size.width, self.size.height, self.size))
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        let b = layout.bounds();
        let (x, w) = snap(b.x, b.width);
        let (y, h) = snap(b.y, b.height);
        renderer.fill_quad(
            renderer::Quad {
                bounds: Rectangle::new(Point::new(x, y), Size::new(w, h)),
                snap: true,
                ..Default::default()
            },
            theme::color(self.color),
        );
    }
}

// ---------------------------------------------------------------------------
// Tray
// ---------------------------------------------------------------------------

/// A tray icon. Build with [`tray_item`].
pub struct TrayItem<'a, Message> {
    icon: TrayPicture<'a, Message>,
    label: String,
    size: BarSize,
    on_press: Option<Message>,
    on_menu: Option<Message>,
    on_middle: Option<Message>,
    on_scroll: Option<Box<dyn Fn(ScrollDelta) -> Message + 'a>>,
}

enum TrayPicture<'a, Message> {
    Glyph(&'a str),
    Element(Element<'a, Message>),
}

/// An app's tray icon: a Lucide glyph (single-colour, tinted
/// `text-secondary`) or any element (an app's own coloured icon), named
/// `label` (the app's title).
pub fn tray_item<'a, Message: 'a>(glyph: &'a str, label: impl Into<String>) -> TrayItem<'a, Message> {
    TrayItem {
        icon: TrayPicture::Glyph(glyph),
        label: label.into(),
        size: BarSize::Normal,
        on_press: None,
        on_menu: None,
        on_middle: None,
        on_scroll: None,
    }
}

/// A tray icon drawn by the app (a coloured picture, at the bar's glyph size).
pub fn tray_item_with<'a, Message: 'a>(
    picture: impl Into<Element<'a, Message>>,
    label: impl Into<String>,
) -> TrayItem<'a, Message> {
    TrayItem {
        icon: TrayPicture::Element(picture.into()),
        label: label.into(),
        size: BarSize::Normal,
        on_press: None,
        on_menu: None,
        on_middle: None,
        on_scroll: None,
    }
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

    /// A middle click: the item's own second action (`SecondaryActivate`).
    pub fn on_middle(mut self, message: Message) -> Self {
        self.on_middle = Some(message);
        self
    }

    /// The wheel over it (`Scroll`).
    pub fn on_scroll(mut self, f: impl Fn(ScrollDelta) -> Message + 'a) -> Self {
        self.on_scroll = Some(Box::new(f));
        self
    }

    /// The bar's size: the cell is a module, the icon the bar's glyph size.
    pub fn size(mut self, size: impl Into<BarSize>) -> Self {
        self.size = size.into();
        self
    }
}

impl<'a, Message: Clone + 'a> From<TrayItem<'a, Message>> for Element<'a, Message> {
    fn from(t: TrayItem<'a, Message>) -> Self {
        let px = t.size.glyph().px();
        let h = t.size.module();
        let picture = match t.icon {
            TrayPicture::Glyph(g) => icon(g).px(px).class(TextClass::Secondary).into(),
            TrayPicture::Element(e) => e,
        };
        // a module-sized cell, the icon centred: one rhythm with the modules
        let cell = Cell {
            content: container(picture).center(px).into(),
            min: Size::new(h, h),
            pad: Size::ZERO,
            mark: None,
            row: false,
        };
        let pressable = iced_button(Element::from(cell))
            .padding(0)
            .on_press_maybe(t.on_press.clone())
            .class(BtnClass::BarModule { open: false });
        let area = if t.on_menu.is_some() || t.on_middle.is_some() || t.on_scroll.is_some() {
            let mut a = iced::widget::mouse_area(pressable);
            if let Some(m) = t.on_menu {
                a = a.on_right_press(m);
            }
            if let Some(m) = t.on_middle {
                a = a.on_middle_press(m);
            }
            if let Some(f) = t.on_scroll {
                a = a.on_scroll(f);
            }
            Element::from(a)
        } else {
            Element::from(pressable)
        };
        let area =
            focusable(area).on_activate_maybe(t.on_press).ring(Ring::Inside).radius(theme::tokens().shape.primary);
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
    items: Vec<Element<'a, Message>>,
    date: String,
    time: String,
    open: bool,
    size: BarSize,
    label: Option<String>,
    on_press: Option<Message>,
    on_scroll: Option<Box<dyn Fn(ScrollDelta) -> Message + 'a>>,
}

/// The status glyphs that apply now, then the clock: "Thu 17 Sep  16:18" —
/// the date and the time, two spaces apart, which the button sets as two
/// fields `space-s` apart (the shell formats them: the locale's 12- or
/// 24-hour clock; [`QuickSettingsButton::clock`] takes them apart).
pub fn quick_settings_button<'a, Message>(
    glyphs: impl IntoIterator<Item = StatusGlyph>,
    clock: impl Into<String>,
) -> QuickSettingsButton<'a, Message> {
    let clock = clock.into();
    let (date, time) = match clock.split_once("  ") {
        Some((d, t)) => (d.trim().to_owned(), t.trim().to_owned()),
        None => (String::new(), clock.trim().to_owned()),
    };
    QuickSettingsButton {
        glyphs: glyphs.into_iter().collect(),
        items: Vec::new(),
        date,
        time,
        open: false,
        size: BarSize::Normal,
        label: None,
        on_press: None,
        on_scroll: None,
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

    /// Glyphs the shell draws itself (its own rows, plugins'), after the
    /// status glyphs and before the clock, `space-s` apart. A quiet one in
    /// `Text::Inherit` follows the pill: `text-secondary`, `text-primary`
    /// while it is hovered or open.
    pub fn items(mut self, items: impl IntoIterator<Item = Element<'a, Message>>) -> Self {
        self.items.extend(items);
        self
    }

    /// The date and the time, each its own field.
    pub fn clock(mut self, date: impl Into<String>, time: impl Into<String>) -> Self {
        self.date = date.into();
        self.time = time.into();
        self
    }

    /// Its tooltip and accessible name (default: the glyphs' words joined).
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// What a click sends (open or close Quick settings).
    pub fn on_press(mut self, message: Message) -> Self {
        self.on_press = Some(message);
        self
    }

    /// What the wheel sends (the volume, 3 % a notch).
    pub fn on_scroll(mut self, f: impl Fn(ScrollDelta) -> Message + 'a) -> Self {
        self.on_scroll = Some(Box::new(f));
        self
    }
}

impl<'a, Message: Clone + 'a> From<QuickSettingsButton<'a, Message>> for Element<'a, Message> {
    fn from(q: QuickSettingsButton<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let glyph = q.size.glyph();
        let words: Vec<String> = q.glyphs.iter().map(StatusGlyph::words).collect();
        // a quiet glyph takes the pill's ink: it follows hover and "open"
        let mut r: Vec<Element<'a, Message>> =
            q.glyphs.into_iter().map(|g| g.size(glyph).ink(TextClass::Inherit).into()).collect();
        r.extend(q.items);
        let field = |words: String| {
            typeset(words).size(q.size.text()).font(font::sans(font::weight(600))).tabular().class(TextClass::Primary)
        };
        if !q.date.is_empty() {
            r.push(field(q.date).into());
        }
        if !q.time.is_empty() {
            r.push(field(q.time).into());
        }
        let r = center_row(r, s.space_s);
        let label = q.label.or_else(|| (!words.is_empty()).then(|| words.join(", ")));
        // `.ewe-barmod--ctl`: `space-s` + `space-xs` each side at every size
        let mut m = bar_module(r).size(q.size).open(q.open).on_press_maybe(q.on_press).padding(s.space_s + s.space_xs);
        m.label = label;
        let m: Element<'a, Message> = m.into();
        match q.on_scroll {
            Some(f) => iced::widget::mouse_area(m).on_scroll(f).into(),
            None => m,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn centring_lands_on_whole_pixels_as_qt_quick_does() {
        // even in even, odd in odd: the plain half
        assert_eq!(center_offset(32.0, 20.0), 6.0);
        assert_eq!(center_offset(33.0, 17.0), 8.0);
        // odd in even: up a pixel (17 in 32: 7, not 7.5); even in odd: down
        assert_eq!(center_offset(32.0, 17.0), 7.0);
        assert_eq!(center_offset(33.0, 16.0), 9.0);
        // a fractional size centres by the parity of its rounded pixels
        assert_eq!(center_offset(32.0, 8.109375), 16.0 - 8.109375 / 2.0);
        assert!((center_offset(33.828125, 17.828125) - 8.0).abs() < 1e-6);
        // a 20px glyph's 19 63/64 box is an even 20 (QML: 6.008, not 5.508)
        assert!((center_offset(32.0, 19.984375) - 6.0078125).abs() < 1e-6);
    }

    #[test]
    fn a_rule_fills_the_pixels_whose_centres_it_covers() {
        assert_eq!(snap(1630.0 + 41.0 / 64.0, 1.0), (1631.0, 1.0));
        assert_eq!(snap(1630.5, 1.0), (1630.0, 1.0));
        assert_eq!(snap(1630.4, 1.0), (1630.0, 1.0));
        assert_eq!(snap(12.0, 16.0), (12.0, 16.0));
    }

    #[test]
    fn glyphs_advance_as_freetype_says() {
        assert_eq!(glyph_advance(20.0), 19.984375);
        assert_eq!(glyph_advance(16.0), 16.0);
        assert_eq!(glyph_advance(24.0), 23.984375);
    }
}
