//! What a shell asks for: [`Surface`], one per bar, dock, panel, overlay,
//! desktop layer or popup it wants on screen now.
//!
//! A surface is data. [`crate::shell::Shell::surfaces`] returns the whole set
//! after every update; the runtime opens what is new, changes what moved,
//! closes what is gone. Hiding a surface is leaving it out: it is destroyed,
//! not kept with an empty buffer (a 1080p CPU buffer costs ~9 MB).

use iced::{Padding, Size};

use super::output::OutputId;

/// Which surface: the name the shell gives it and, for one-per-output
/// surfaces, the output. `view` is called with it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SurfaceId {
    /// The shell's own name for it (`"bar"`, `"quick-settings"`, `"tray-menu"`).
    pub name: String,
    /// The output it belongs to, for per-output surfaces.
    pub output: Option<OutputId>,
}

impl SurfaceId {
    /// A surface known by its name alone (one in the whole session).
    pub fn new(name: impl Into<String>) -> SurfaceId {
        SurfaceId { name: name.into(), output: None }
    }

    /// One of a per-output family (`bar` on `DP-1`, `bar` on `HDMI-A-1`).
    pub fn on(name: impl Into<String>, output: OutputId) -> SurfaceId {
        SurfaceId { name: name.into(), output: Some(output) }
    }

    /// Whether it is the `name` surface (on any output).
    pub fn is(&self, name: &str) -> bool {
        self.name == name
    }
}

/// What a surface is for. It picks the defaults (layer, edges, size,
/// keyboard, exclusive zone); every one can be changed with a setter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Along an edge of every output, edge to edge, reserving its height
    /// (`Bar` card): layer Top, top edge, full width, height from its content,
    /// no keyboard.
    Bar,
    /// Centered on an edge, floating `window-gap` above it and reserving its
    /// strip (`Dock` card): layer Top, bottom edge, sized to its content.
    Dock,
    /// A panel that opens from the bar (Quick settings, the notification
    /// list, a plugin's panel): layer Top, top-right, sized to its content,
    /// kept clear of the bar, keyboard on demand.
    Panel,
    /// Over everything, taking no keyboard (OSD, toasts, banners): layer
    /// Overlay, bottom center, sized to its content.
    Overlay,
    /// The desktop under the windows (desktop widgets): layer Bottom, the
    /// whole output, never moved by the bar or the dock.
    Desktop,
    /// An xdg_popup on another surface, anchored to one of its widgets
    /// ([`crate::shell::anchor`]): menus and bar popups. It grabs the
    /// pointer; a click outside closes it.
    Popup,
}

/// The layer-shell layer, bottom to top.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Layer {
    /// Under everything (a wallpaper).
    Background,
    /// Under the windows (desktop widgets).
    Bottom,
    /// Over the windows (the bar, the dock, panels).
    Top,
    /// Over everything, fullscreen windows too (OSD, toasts, pinned widgets).
    Overlay,
}

/// The output edges a surface is anchored to. Combine with `|`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Edges(u8);

impl Edges {
    /// No edge: centered on the output.
    pub const NONE: Edges = Edges(0);
    /// The top edge.
    pub const TOP: Edges = Edges(1);
    /// The bottom edge.
    pub const BOTTOM: Edges = Edges(2);
    /// The left edge.
    pub const LEFT: Edges = Edges(4);
    /// The right edge.
    pub const RIGHT: Edges = Edges(8);
    /// All four.
    pub const ALL: Edges = Edges(15);

    /// Whether every edge of `other` is in this set.
    pub const fn contains(self, other: Edges) -> bool {
        self.0 & other.0 == other.0
    }

    /// The single edge a strip like a bar or dock hugs (top, bottom, left or
    /// right, with or without both edges across it); `None` otherwise.
    pub fn strip_edge(self) -> Option<Edges> {
        let (t, b, l, r) = (
            self.contains(Self::TOP),
            self.contains(Self::BOTTOM),
            self.contains(Self::LEFT),
            self.contains(Self::RIGHT),
        );
        match (t, b, l, r) {
            (true, false, _, _) if l == r => Some(Self::TOP),
            (false, true, _, _) if l == r => Some(Self::BOTTOM),
            (_, _, true, false) if t == b => Some(Self::LEFT),
            (_, _, false, true) if t == b => Some(Self::RIGHT),
            _ => None,
        }
    }
}

impl std::ops::BitOr for Edges {
    type Output = Edges;
    fn bitor(self, rhs: Edges) -> Edges {
        Edges(self.0 | rhs.0)
    }
}

/// How big a surface is along one axis.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Extent {
    /// As big as its content: the runtime lays the view out before the
    /// surface opens and follows it when it changes. The view's root must be
    /// `Shrink` on this axis.
    #[default]
    Content,
    /// The output's whole width or height (needs both edges of the axis; the
    /// runtime adds them).
    Fill,
    /// Exactly this many logical pixels.
    Px(f32),
}

/// What a surface reserves along its edge, so windows keep clear of it.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Zone {
    /// Its own size along its edge plus the margin on that edge (a bar, a
    /// dock that does not auto-hide). Only for a surface on one edge; any
    /// other is `Respect`.
    Auto,
    /// Reserves nothing, and is moved clear of what others reserve (a panel
    /// under the bar).
    #[default]
    Respect,
    /// Reserves nothing and ignores what others reserve: it extends to the
    /// edges it is anchored to (the desktop layer, a full-output overlay).
    Ignore,
    /// Reserves exactly this many logical pixels from its edge.
    Px(f32),
}

/// Who gets the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Keyboard {
    /// Never (the bar, the dock, OSD): keys go to the windows.
    #[default]
    None,
    /// When the person clicks into it (panels, desktop widgets).
    OnDemand,
    /// Takes the keyboard from everything while it is open (a launcher, a
    /// polkit prompt). Hyprland focuses no window while it holds it.
    Exclusive,
}

/// Where a popup opens against its anchor, before the compositor flips or
/// slides it to stay on the output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Placement {
    /// Under the anchor, start-aligned (menus).
    #[default]
    Below,
    /// Under the anchor, end-aligned (a bar popup at the right end).
    BelowEnd,
    /// Above the anchor, start-aligned (the merged bar at the bottom).
    Above,
    /// Above the anchor, end-aligned.
    AboveEnd,
    /// Under the anchor, centred on it (a tray menu under its icon, a
    /// tooltip under a bar module).
    BelowCenter,
    /// Above the anchor, centred on it (the merged bar's menus, a tooltip
    /// over a dock item).
    AboveCenter,
    /// Beside the anchor, to its right (a submenu's flyout beside its row),
    /// the first row level with it; to the left when the right has no room,
    /// slid up to stay on the output, never flipped above.
    Beside,
}

/// A surface the shell wants on screen. Build one with [`Surface::bar`],
/// [`Surface::dock`], [`Surface::panel`], [`Surface::overlay`],
/// [`Surface::desktop`] or [`Surface::popup`], then change its defaults.
#[derive(Debug, Clone)]
pub struct Surface<Message> {
    pub(crate) id: SurfaceId,
    pub(crate) kind: Kind,
    pub(crate) output: Option<OutputId>,
    pub(crate) layer: Layer,
    pub(crate) edges: Edges,
    pub(crate) width: Extent,
    pub(crate) height: Extent,
    pub(crate) max: Option<Size>,
    pub(crate) zone: Zone,
    pub(crate) margin: Padding,
    pub(crate) keyboard: Keyboard,
    pub(crate) namespace: String,
    pub(crate) click_through: bool,
    pub(crate) on_close: Option<Message>,
    pub(crate) on_escape: Option<Message>,
    pub(crate) close_on_outside_click: bool,
    pub(crate) focus: Option<iced::widget::Id>,
    // popups
    pub(crate) parent: Option<SurfaceId>,
    pub(crate) anchor: Option<String>,
    pub(crate) placement: Placement,
    pub(crate) grab: bool,
}

impl<Message> Surface<Message> {
    fn new(id: SurfaceId, kind: Kind) -> Self {
        let namespace = format!("ewe:{}", id.name);
        let output = id.output;
        let (layer, edges, width, height, zone, keyboard) = match kind {
            Kind::Bar => (
                Layer::Top,
                Edges::TOP | Edges::LEFT | Edges::RIGHT,
                Extent::Fill,
                Extent::Content,
                Zone::Auto,
                Keyboard::None,
            ),
            Kind::Dock => (Layer::Top, Edges::BOTTOM, Extent::Content, Extent::Content, Zone::Auto, Keyboard::None),
            Kind::Panel => (
                Layer::Top,
                Edges::TOP | Edges::RIGHT,
                Extent::Content,
                Extent::Content,
                Zone::Respect,
                Keyboard::OnDemand,
            ),
            Kind::Overlay => {
                (Layer::Overlay, Edges::BOTTOM, Extent::Content, Extent::Content, Zone::Respect, Keyboard::None)
            }
            Kind::Desktop => (Layer::Bottom, Edges::ALL, Extent::Fill, Extent::Fill, Zone::Ignore, Keyboard::None),
            Kind::Popup => (Layer::Top, Edges::NONE, Extent::Content, Extent::Content, Zone::Respect, Keyboard::None),
        };
        let gap = crate::theme::tokens().size.window_gap;
        let margin = match kind {
            Kind::Dock | Kind::Overlay => Padding { bottom: gap, ..Padding::ZERO },
            Kind::Panel => Padding { top: crate::theme::tokens().size.space_xs, right: gap, ..Padding::ZERO },
            _ => Padding::ZERO,
        };
        Surface {
            id,
            kind,
            output,
            layer,
            edges,
            width,
            height,
            max: None,
            zone,
            margin,
            keyboard,
            namespace,
            click_through: false,
            on_close: None,
            on_escape: None,
            close_on_outside_click: false,
            focus: None,
            parent: None,
            anchor: None,
            placement: Placement::Below,
            grab: true,
        }
    }

    /// The bar of one output (`bar` on it): see [`Kind::Bar`].
    pub fn bar(output: OutputId) -> Self {
        Self::new(SurfaceId::on("bar", output), Kind::Bar)
    }

    /// The dock of one output (`dock` on it): see [`Kind::Dock`].
    pub fn dock(output: OutputId) -> Self {
        Self::new(SurfaceId::on("dock", output), Kind::Dock)
    }

    /// A panel (`Panel`): on the output the compositor picks (the focused
    /// one) unless [`Surface::on`] says which.
    pub fn panel(name: impl Into<String>) -> Self {
        Self::new(SurfaceId::new(name), Kind::Panel)
    }

    /// An overlay (`Overlay`): OSD, toasts, banners.
    pub fn overlay(name: impl Into<String>) -> Self {
        Self::new(SurfaceId::new(name), Kind::Overlay)
    }

    /// The desktop layer of one output (`Desktop`).
    pub fn desktop(name: impl Into<String>, output: OutputId) -> Self {
        Self::new(SurfaceId::on(name, output), Kind::Desktop)
    }

    /// A popup on `parent`, anchored to the widget its view wrapped in
    /// [`crate::shell::anchor`]`(.., anchor)`. The runtime measures it, opens
    /// it at the anchor and moves it when the anchor or its size changes; the
    /// compositor closes it on a click outside, which sends `on_close`.
    pub fn popup(name: impl Into<String>, parent: SurfaceId, anchor: impl Into<String>) -> Self {
        let mut s = Self::new(SurfaceId::new(name), Kind::Popup);
        s.output = parent.output;
        s.parent = Some(parent);
        s.anchor = Some(anchor.into());
        s
    }

    /// The output it opens on. A per-output surface already knows its own.
    pub fn on(mut self, output: OutputId) -> Self {
        self.output = Some(output);
        self.id.output = Some(output);
        self
    }

    /// The output, or the one the compositor picks (`None`).
    pub fn on_maybe(mut self, output: Option<OutputId>) -> Self {
        self.output = output;
        self.id.output = output;
        self
    }

    /// The layer.
    pub fn layer(mut self, layer: Layer) -> Self {
        self.layer = layer;
        self
    }

    /// The edges it is anchored to.
    pub fn anchor(mut self, edges: Edges) -> Self {
        self.edges = edges;
        self
    }

    /// Its width and height.
    pub fn size(mut self, width: Extent, height: Extent) -> Self {
        self.width = width;
        self.height = height;
        self
    }

    /// Its width.
    pub fn width(mut self, width: Extent) -> Self {
        self.width = width;
        self
    }

    /// Its height.
    pub fn height(mut self, height: Extent) -> Self {
        self.height = height;
        self
    }

    /// The most a content-sized surface may take (the output's size, less
    /// the margins, otherwise). Quick settings: 80% of the screen's height.
    pub fn max_size(mut self, max: Size) -> Self {
        self.max = Some(max);
        self
    }

    /// What it reserves along its edge.
    pub fn exclusive_zone(mut self, zone: Zone) -> Self {
        self.zone = zone;
        self
    }

    /// Space between it and the edges it is anchored to, in logical pixels.
    pub fn margin(mut self, margin: impl Into<Padding>) -> Self {
        self.margin = margin.into();
        self
    }

    /// Who gets the keyboard.
    pub fn keyboard(mut self, keyboard: Keyboard) -> Self {
        self.keyboard = keyboard;
        self
    }

    /// The layer-shell namespace Hyprland's layer rules match
    /// (`ewe:<name>` by default).
    pub fn namespace(mut self, namespace: impl Into<String>) -> Self {
        self.namespace = namespace.into();
        self
    }

    /// Takes no pointer input at all: clicks go to what is under it (an OSD
    /// that only shows, the desktop layer with no widgets). For part of a
    /// surface, wrap the part that takes input in [`crate::shell::input_mask`].
    pub fn click_through(mut self, click_through: bool) -> Self {
        self.click_through = click_through;
        self
    }

    /// What every way of closing it sends: Esc (a key no control used), a
    /// click outside (with [`Surface::close_on_outside_click`]), the
    /// compositor dismissing a popup. The shell then leaves it out of
    /// [`crate::shell::Shell::surfaces`].
    pub fn on_close(mut self, message: Message) -> Self {
        self.on_close = Some(message);
        self
    }

    /// What Esc sends instead of `on_close` (a key no control used): a
    /// panel with pages goes back one page on Esc and closes only from its
    /// first, while a click outside still closes it at once (`on_close`).
    pub fn on_escape(mut self, message: Message) -> Self {
        self.on_escape = Some(message);
        self
    }

    /// Closes on a click anywhere else — on a window, the desktop, another
    /// output — through `hyprland-focus-grab-v1` (a click on a bar is not
    /// "outside": the bar toggles its panels itself). Where the compositor
    /// has no focus grab, losing the keyboard closes it instead. Needs
    /// `on_close`. Popups always close on an outside click.
    pub fn close_on_outside_click(mut self, close: bool) -> Self {
        self.close_on_outside_click = close;
        self
    }

    /// The widget (a field's `id`) that takes the keyboard focus when the
    /// surface opens: the launcher's search, a prompt's password. The surface
    /// needs [`Keyboard::OnDemand`] or [`Keyboard::Exclusive`] for the keys
    /// to arrive.
    pub fn focus(mut self, id: impl Into<iced::widget::Id>) -> Self {
        self.focus = Some(id.into());
        self
    }

    /// Where a popup opens against its anchor.
    pub fn placement(mut self, placement: Placement) -> Self {
        self.placement = placement;
        self
    }

    /// Whether a popup grabs the pointer (the default: a menu closes on a
    /// click outside and sends `on_close`). Without one it takes no focus
    /// from what is under the pointer and only the shell closes it (a
    /// tooltip — the runtime's own tooltips are such popups).
    pub fn grab(mut self, grab: bool) -> Self {
        self.grab = grab;
        self
    }

    /// Which surface this is.
    pub fn id(&self) -> &SurfaceId {
        &self.id
    }

    /// What it is for.
    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// Who gets the keyboard ([`Surface::keyboard`]).
    pub fn keyboard_interactivity(&self) -> Keyboard {
        self.keyboard
    }
}
