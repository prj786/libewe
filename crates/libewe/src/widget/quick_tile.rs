//! Quick settings tiles and a detail page's head (`Quick settings tile` and
//! `Quick settings` cards).
//!
//! [`quick_tile`]: `control-2xl` + `space-s` (56) tall, `surface-overlay`,
//! 1px `border-subtle`, `rounded`. A `control-lg` icon circle
//! (`surface-hover` off; `accent` with an `on-accent` glyph on; a Spinner
//! while `busy`), the title (13px weight 500) over the status (`caption`,
//! `text-muted`; `accent-text` when on), and an optional details button: a
//! `control-md` zone with `chevron-right` behind a 1px line. On: an
//! `accent-subtle` fill, no outline. Details open: a 2px `accent-text` edge.
//! The part under the pointer fills with `surface-hover`. Disabled:
//! `text-disabled`, the reason as the status ("No adapter").
//!
//! Clicking the tile toggles (`on_toggle` gets the state asked for); the
//! details button — or a right click on the tile — opens its page
//! (`on_details`). Two tiles share a row of the panel's grid; `span(true)`
//! takes the whole row.
//!
//! [`quick_tile_small`]: 48px (`control-2xl`), icon only, for a page to open
//! rather than a feature to switch; its glyph is `accent-text` when on.
//!
//! [`quick_page_head`]: a detail page's head (the QML `QsPageHead`): back
//! (`chevron-left`, a ghost Icon button), the feature's name (body-strong)
//! over a quiet status (`caption`, `text-muted`), a Spinner while busy, and
//! the feature's Switch at the right edge.

use iced::widget::{button as iced_button, column, container, mouse_area, row};
use iced::{Alignment, Length, Padding};

use crate::focus::{Ring, focusable};
use crate::icon::{IconSize, icon};
use crate::theme::{self, Button as BtnClass, Container, Text as TextClass, TileZone};
use crate::widget::button::icon_button;
use crate::widget::ellipsis::ellipsis;
use crate::widget::spinner::{SpinnerTone, spinner};
use crate::widget::switch::switch;
use crate::widget::tooltip::tooltip;
use crate::{Element, font, tr};

/// A Quick settings tile. Build with [`quick_tile`].
pub struct QuickTile<'a, Message> {
    icon: &'a str,
    title: String,
    status: Option<String>,
    on: bool,
    busy: bool,
    disabled: bool,
    span: bool,
    details_open: bool,
    on_toggle: Option<Box<dyn Fn(bool) -> Message + 'a>>,
    on_details: Option<Message>,
}

/// A tile with a glyph and a title.
pub fn quick_tile<'a, Message>(icon: &'a str, title: impl Into<String>) -> QuickTile<'a, Message> {
    QuickTile {
        icon,
        title: title.into(),
        status: None,
        on: false,
        busy: false,
        disabled: false,
        span: false,
        details_open: false,
        on_toggle: None,
        on_details: None,
    }
}

impl<'a, Message: Clone + 'a> QuickTile<'a, Message> {
    /// The status line: the connected network, the device, "Off", "Until 07:00".
    pub fn status(mut self, status: impl Into<String>) -> Self {
        self.status = Some(status.into());
        self
    }

    /// The feature is on.
    pub fn on(mut self, on: bool) -> Self {
        self.on = on;
        self
    }

    /// A change is applying: a Spinner in the circle.
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }

    /// Can't be used now; give the reason as the status.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Take the grid's whole row.
    pub fn span(mut self, span: bool) -> Self {
        self.span = span;
        self
    }

    /// Its details page is open (the 2px `accent-text` edge).
    pub fn details_open(mut self, open: bool) -> Self {
        self.details_open = open;
        self
    }

    /// A click on the tile: the state asked for.
    pub fn on_toggle(mut self, f: impl Fn(bool) -> Message + 'a) -> Self {
        self.on_toggle = Some(Box::new(f));
        self
    }

    /// The details button (and a right click on the tile): open its page.
    pub fn on_details(mut self, message: Message) -> Self {
        self.on_details = Some(message);
        self
    }
}

impl<'a, Message: Clone + 'a> From<QuickTile<'a, Message>> for Element<'a, Message> {
    fn from(q: QuickTile<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let enabled = !q.disabled;
        let toggle = if enabled { q.on_toggle.as_ref().map(|f| f(!q.on)) } else { None };
        let details = if enabled { q.on_details.clone() } else { None };
        let has_details = q.on_details.is_some();
        let h = s.control_2xl + s.space_s;

        // the circle: accent when on, a spinner while the change applies
        let glyph: Element<'a, Message> = if q.busy {
            spinner().size(IconSize::Md).tone(SpinnerTone::Accent).into()
        } else {
            let ink = match (q.on, enabled) {
                (_, false) => TextClass::Disabled,
                (true, true) => TextClass::OnAccent,
                (false, true) => TextClass::Primary,
            };
            icon(q.icon).size(IconSize::Md).class(ink).into()
        };
        let disc = if q.on && !q.busy { t.color.accent } else { t.color.surface_hover };
        let circle = container(glyph).center(s.control_lg).class(Container::fill_rounded(disc, t.shape.full));

        let title_ink = if enabled { TextClass::Primary } else { TextClass::Disabled };
        let title = ellipsis(q.title.clone()).size(s.font_md).font(font::sans(font::weight(500))).class(title_ink);
        let mut words = column![title].width(Length::Fill);
        if let Some(status) = q.status.clone() {
            let ink = match (q.on, enabled) {
                (_, false) => TextClass::Disabled,
                (true, true) => TextClass::Accent,
                (false, true) => TextClass::Muted,
            };
            words = words.push(ellipsis(status).size(s.font_xs).class(ink));
        }
        let main_body = row![circle, words].spacing(s.space_s).align_y(Alignment::Center);
        let zone = if has_details { TileZone::Main } else { TileZone::Whole };
        let main = iced_button(container(main_body).center_y(Length::Fill))
            .padding(Padding::from([0.0, s.space_s]))
            .width(Length::Fill)
            .height(Length::Fill)
            .on_press_maybe(toggle.clone())
            .class(BtnClass::QuickTile { on: q.on, zone });
        let main: Element<'a, Message> = match &details {
            Some(d) => mouse_area(main).on_right_press(d.clone()).into(),
            None => main.into(),
        };
        let main = focusable(main).on_activate_maybe(toggle).ring(Ring::Inside).radius(t.shape.rounded);

        let mut tile = row![main].height(Length::Fill).width(Length::Fill);
        if has_details {
            // the line is the details zone's own left edge: line and zone are
            // `control-md` together (QML Tile.qml)
            let line = container(crate::widget::space().width(t.shape.border_1).height(Length::Fill))
                .class(Container::fill(t.color.border_subtle));
            let more = iced_button(container(icon("chevron-right").size(IconSize::Md)).center(Length::Fill))
                .padding(0)
                .width(s.control_md - t.shape.border_1)
                .height(Length::Fill)
                .on_press_maybe(details.clone())
                .class(BtnClass::QuickTile { on: q.on, zone: TileZone::Details });
            let more = focusable(more).on_activate_maybe(details).ring(Ring::Inside).radius(t.shape.rounded);
            tile = tile.push(line).push(tooltip(more, tr!("libewe-tile-details", feature = q.title.as_str())));
        }
        // the edge is drawn over the parts (a 1px line under an `on` fill
        // would show): the tile's own container. The parts sit inside the
        // edge: 1px off, none on (no outline), 2px with its details open
        let edge = if q.details_open {
            t.shape.border_2
        } else if q.on {
            0.0
        } else {
            t.shape.border_1
        };
        container(tile)
            .padding(edge)
            .width(Length::Fill)
            .height(h)
            .class(Container::QuickTile { on: q.on, open: q.details_open })
            .into()
    }
}

impl<Message> QuickTile<'_, Message> {
    /// Whether it takes the whole row (for the panel's grid).
    pub fn spans(&self) -> bool {
        self.span
    }
}

/// The panel's grid: two tiles a row, `space-s` apart; a spanning tile takes
/// a row of its own, and so does the last tile of an odd run (before a
/// spanning tile, or at the end): no row is ever half empty (QML
/// `QuickSettings.fixRuns`).
pub fn quick_tiles<'a, Message: Clone + 'a>(tiles: Vec<QuickTile<'a, Message>>) -> Element<'a, Message> {
    let s = theme::tokens().size;
    // the last of each odd run spans
    let mut tiles = tiles;
    let mut run: Vec<usize> = Vec::new();
    let mut wide: Vec<usize> = Vec::new();
    for (i, tile) in tiles.iter().enumerate() {
        if tile.spans() {
            if run.len() % 2 == 1 {
                wide.extend(run.last());
            }
            run.clear();
        } else {
            run.push(i);
        }
    }
    if run.len() % 2 == 1 {
        wide.extend(run.last());
    }
    for i in wide {
        tiles[i].span = true;
    }
    let mut rows = column![].spacing(s.space_s);
    let mut pending: Option<Element<'a, Message>> = None;
    for tile in tiles {
        if tile.spans() {
            rows = rows.push(Element::from(tile));
        } else if let Some(p) = pending.take() {
            rows = rows.push(row![p, Element::from(tile)].spacing(s.space_s));
        } else {
            pending = Some(tile.into());
        }
    }
    rows.width(Length::Fill).into()
}

// ---------------------------------------------------------------------------
// Small tile
// ---------------------------------------------------------------------------

/// A small tile. Build with [`quick_tile_small`].
pub struct QuickTileSmall<'a, Message> {
    icon: &'a str,
    label: String,
    on: bool,
    on_press: Option<Message>,
}

/// A 48px icon-only tile named `label` (its tooltip): a page to open.
pub fn quick_tile_small<'a, Message>(icon: &'a str, label: impl Into<String>) -> QuickTileSmall<'a, Message> {
    QuickTileSmall { icon, label: label.into(), on: false, on_press: None }
}

impl<'a, Message: Clone + 'a> QuickTileSmall<'a, Message> {
    /// On: the glyph in `accent-text` on the `accent-subtle` tile.
    pub fn on(mut self, on: bool) -> Self {
        self.on = on;
        self
    }

    /// What a click sends.
    pub fn on_press(mut self, message: Message) -> Self {
        self.on_press = Some(message);
        self
    }
}

impl<'a, Message: Clone + 'a> From<QuickTileSmall<'a, Message>> for Element<'a, Message> {
    fn from(q: QuickTileSmall<'a, Message>) -> Self {
        let t = theme::tokens();
        let s = &t.size;
        let ink = if q.on { TextClass::Accent } else { TextClass::Primary };
        let btn = iced_button(container(icon(q.icon).size(IconSize::Md).class(ink)).center(Length::Fill))
            .padding(0)
            .width(Length::Fill)
            .height(Length::Fill)
            .on_press_maybe(q.on_press.clone())
            .class(BtnClass::QuickTile { on: q.on, zone: TileZone::Whole });
        let btn = focusable(btn).on_activate_maybe(q.on_press).ring(Ring::Inside).radius(t.shape.rounded);
        let tile = container(tooltip(btn, q.label))
            .padding(t.shape.border_1)
            .width(Length::Fill)
            .height(s.control_2xl)
            .class(Container::QuickTile { on: q.on, open: false });
        tile.into()
    }
}

// ---------------------------------------------------------------------------
// Page head
// ---------------------------------------------------------------------------

/// A detail page's head. Build with [`quick_page_head`].
pub struct QuickPageHead<'a, Message> {
    title: String,
    status: Option<String>,
    busy: bool,
    switch: Option<bool>,
    on_toggle: Option<Box<dyn Fn(bool) -> Message + 'a>>,
    on_back: Option<Message>,
    actions: Vec<Element<'a, Message>>,
}

/// The head of the `title` page.
pub fn quick_page_head<'a, Message>(title: impl Into<String>) -> QuickPageHead<'a, Message> {
    QuickPageHead {
        title: title.into(),
        status: None,
        busy: false,
        switch: None,
        on_toggle: None,
        on_back: None,
        actions: Vec::new(),
    }
}

impl<'a, Message: Clone + 'a> QuickPageHead<'a, Message> {
    /// The quiet line under the name ("Connected to home-5G", "Searching…").
    pub fn status(mut self, status: impl Into<String>) -> Self {
        self.status = Some(status.into());
        self
    }

    /// A Spinner beside the name.
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }

    /// The feature's Switch, in this state.
    pub fn switch(mut self, on: bool) -> Self {
        self.switch = Some(on);
        self
    }

    /// The Switch was flipped (without it, the Switch is disabled).
    pub fn on_toggle(mut self, f: impl Fn(bool) -> Message + 'a) -> Self {
        self.on_toggle = Some(Box::new(f));
        self
    }

    /// Back to the home page (the arrow; Esc too, through the surface's `on_close` chain).
    pub fn on_back(mut self, message: Message) -> Self {
        self.on_back = Some(message);
        self
    }

    /// A page action before the Switch ("Clear all"), `space-xxs` apart.
    pub fn action(mut self, e: impl Into<Element<'a, Message>>) -> Self {
        self.actions.push(e.into());
        self
    }
}

impl<'a, Message: Clone + 'a> From<QuickPageHead<'a, Message>> for Element<'a, Message> {
    fn from(h: QuickPageHead<'a, Message>) -> Self {
        let s = theme::tokens().size;
        // back is an arrow (`arrow-left`, the shell's `icBack`), not a chevron
        let back = icon_button("arrow-left", tr!("libewe-back")).on_press_maybe(h.on_back);
        let mut name = row![crate::typography::body_strong(h.title)].spacing(s.space_xs).align_y(Alignment::Center);
        if h.busy {
            name = name.push(spinner().size(IconSize::Sm));
        }
        let mut words = column![name].width(Length::Fill);
        if let Some(st) = h.status {
            words = words.push(crate::typography::caption(st).class(TextClass::Muted));
        }
        // at least `control-lg` tall, whatever the words (QsPageHead)
        let mut r = row![back, words].spacing(s.space_s).align_y(Alignment::Center);
        if !h.actions.is_empty() {
            r = r.push(row(h.actions).spacing(s.space_xxs).align_y(Alignment::Center));
        }
        if let Some(on) = h.switch {
            let mut sw = switch(on);
            if let Some(f) = h.on_toggle {
                sw = sw.on_toggle(f);
            }
            r = r.push(sw);
        }
        row![crate::widget::space().height(s.control_lg), r.width(Length::Fill)].align_y(Alignment::Center).into()
    }
}
