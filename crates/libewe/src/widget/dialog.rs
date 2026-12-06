//! Dialog, alert dialog and Sheet (`Dialog`, `Sheet` cards), and the layers
//! that show them: [`modal`] and [`with_sheet`].
//!
//! ```ignore
//! use ewe::widget::{dialog, alert_dialog, modal, sheet, with_sheet};
//! let confirm = self.confirm_restart.then(|| {
//!     dialog("Restart to finish updating?")
//!         .description("12 packages were updated, including the kernel.")
//!         .icon("rotate-cw")
//!         .secondary_action("Later", Msg::Later)
//!         .primary_action("Restart now", Msg::Restart)
//! });
//! modal(app_view, confirm)               // the whole window, under a scrim
//!
//! alert_dialog("Delete 3 files?")
//!     .description("They are deleted right away. You can't undo this.")
//!     .icon("trash-2")
//!     .secondary_action("Cancel", Msg::Keep)
//!     .primary_action("Delete", Msg::Delete)
//!
//! with_sheet(app_view, self.importing.then(|| sheet("Import scheme").push(form).on_close(Msg::CloseImport)))
//! ```
//!
//! **Dialog:** `surface-raised`, 1px `border-subtle`, `rounded`, `shadow-float`,
//! `space-md` padding and between sections; md 400px (confirmations), lg 560px
//! (short forms), sm 378px. An icon disc (32px, `accent-subtle`/`accent-text`,
//! or `danger-subtle`/`danger`) sits 12px before the `h3` title; the
//! description is 13px `text-secondary` `space-xs` below. The footer is right
//! aligned, `space-s` apart: the ghost secondary ("Cancel", "Later") left of the
//! primary, other answers (`action`) between them as default buttons; an extra
//! action ("Share network") sits on the left.
//!
//! **Modal:** the dialog is centred over a `scrim` covering the window. Nothing
//! under it gets the pointer or the keyboard; Tab stays inside (a
//! `focus::scope`); Esc sends `on_close` (or the secondary action); Enter runs
//! the primary action (not in an alert dialog, where Cancel has focus); a click
//! on the scrim does nothing unless `close_on_outside_click(true)`. Focus moves to the first field of the body, or to
//! the primary button (Cancel in an alert dialog) — and returns where it was
//! when the dialog goes, since nothing under it was touched.
//!
//! **Sheet:** 400px (`panel-md`), full height inside `window-gap`, the same
//! surface; a 48px header with a 15px title (after a back arrow when the sheet
//! is on a second step: `on_back`), actions and a close button; a
//! scrolling body with 12px padding; an optional footer. It slides in from the
//! edge over `durBase` (OutCubic; Reduce motion makes it instant), doesn't dim
//! the window, and closes with Esc, its close button or a click outside (every
//! overlay names these the same way: `close_button`, `close_on_outside_click`).
//! On a second step Esc steps back (`on_back`) and the close button still
//! closes.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Id, Operation, Tree, operation, tree};
use iced::advanced::{Clipboard, Shell, Widget, mouse, overlay, renderer};
use iced::keyboard::{self, key};
use iced::widget::{column, container, row, rule, scrollable, space};
use iced::{Alignment, Event, Length, Padding, Pixels, Rectangle, Size, Vector};

use crate::focus;
use crate::icon::icon;
use crate::motion::{Instant, Tween};
use crate::theme::{self, Container, Text as TextClass, Theme, Tone};
use crate::typography::{Type, styled};
use crate::widget::anchor::{self, FocusNth};
use crate::widget::button::{ControlSize, button, icon_button};
use crate::widget::ellipsis::ellipsis;
use crate::{Element, Renderer, font};

// ---------------------------------------------------------------------------
// Dialog
// ---------------------------------------------------------------------------

/// Dialog widths.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DialogSize {
    /// 378px — prompts in the shell (auth, pairing).
    Sm,
    /// 400px — confirmations. The default.
    #[default]
    Md,
    /// 560px — short forms.
    Lg,
}

impl DialogSize {
    /// The width in pixels under the active tokens (`.ewe-dialog--*`).
    pub fn width(self) -> f32 {
        let t = theme::tokens();
        let s = &t.size;
        match self {
            DialogSize::Sm => s.panel_sm + s.space_md + s.space_xxs,
            DialogSize::Md => 12.0 * s.control_lg + s.space_md,
            DialogSize::Lg => 17.0 * s.control_lg + s.space_md,
        }
    }
}

/// A dialog. Build with [`dialog`] or [`alert_dialog`]; show it with [`modal`].
/// As an element it is the card itself (previews).
pub struct Dialog<'a, Message> {
    title: String,
    description: Option<String>,
    icon: Option<&'a str>,
    danger: bool,
    size: DialogSize,
    body: Vec<Element<'a, Message>>,
    primary: Option<(String, Option<Message>)>,
    secondary: Option<(String, Message)>,
    actions: Vec<(String, Option<Message>)>,
    extra: Option<Element<'a, Message>>,
    on_close: Option<Message>,
    close_button: bool,
    close_on_outside_click: bool,
    body_id: Id,
}

/// A dialog with a title — a question or a clear statement.
pub fn dialog<'a, Message>(title: impl Into<String>) -> Dialog<'a, Message> {
    Dialog {
        title: title.into(),
        description: None,
        icon: None,
        danger: false,
        size: DialogSize::Md,
        body: Vec::new(),
        primary: None,
        secondary: None,
        actions: Vec::new(),
        extra: None,
        on_close: None,
        close_button: false,
        close_on_outside_click: false,
        body_id: Id::unique(),
    }
}

/// The destructive form (alert dialog): a danger icon disc and a danger
/// primary button; Cancel takes focus and Enter does not confirm. Say what
/// will be lost and that it can't be undone.
pub fn alert_dialog<'a, Message>(title: impl Into<String>) -> Dialog<'a, Message> {
    let mut d = dialog(title);
    d.danger = true;
    d.icon = Some("triangle-alert");
    d
}

impl<'a, Message: Clone + 'a> Dialog<'a, Message> {
    /// The consequence, in 13px `text-secondary` under the title.
    pub fn description(mut self, d: impl Into<String>) -> Self {
        self.description = Some(d.into());
        self
    }
    /// A Lucide icon in a 32px disc before the title.
    pub fn icon(mut self, name: &'a str) -> Self {
        self.icon = Some(name);
        self
    }
    /// The danger tone (what [`alert_dialog`] sets).
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
    pub fn size(mut self, size: DialogSize) -> Self {
        self.size = size;
        self
    }
    /// Shorthand for `.size(DialogSize::Lg)` (a form).
    pub fn lg(self) -> Self {
        self.size(DialogSize::Lg)
    }
    /// Body content (fields, checkboxes), 12px apart. The first field gets
    /// focus when the dialog opens.
    pub fn push(mut self, e: impl Into<Element<'a, Message>>) -> Self {
        self.body.push(e.into());
        self
    }
    /// The primary action: a specific verb ("Restart now", "Remove").
    pub fn primary_action(mut self, label: impl Into<String>, message: Message) -> Self {
        self.primary = Some((label.into(), Some(message)));
        self
    }
    /// The primary action, disabled while `None` (a form that isn't valid yet).
    pub fn primary_action_maybe(mut self, label: impl Into<String>, message: Option<Message>) -> Self {
        self.primary = Some((label.into(), message));
        self
    }
    /// The ghost action left of the primary: "Cancel", "Later". Esc sends it
    /// too when there is no `on_close`.
    pub fn secondary_action(mut self, label: impl Into<String>, message: Message) -> Self {
        self.secondary = Some((label.into(), message));
        self
    }
    /// Another answer to the decision, a default button between the secondary
    /// and the primary ("Run in a terminal", "Extract to…"); several go in the
    /// order they are added.
    pub fn action(mut self, label: impl Into<String>, message: Message) -> Self {
        self.actions.push((label.into(), Some(message)));
        self
    }
    /// The same, disabled while `None`.
    pub fn action_maybe(mut self, label: impl Into<String>, message: Option<Message>) -> Self {
        self.actions.push((label.into(), message));
        self
    }
    /// An action that is not about the decision, at the start of the footer
    /// (a ghost button with an icon: "Share network").
    pub fn extra_action(mut self, e: impl Into<Element<'a, Message>>) -> Self {
        self.extra = Some(e.into());
        self
    }
    /// What Esc and the close button send.
    pub fn on_close(mut self, message: Message) -> Self {
        self.on_close = Some(message);
        self
    }
    /// Show a ghost `x` in the top-right corner (default false; needs
    /// [`Dialog::on_close`]).
    pub fn close_button(mut self, show: bool) -> Self {
        self.close_button = show;
        self
    }
    /// Whether a click on the scrim closes it like Esc (default false: a
    /// dialog asks for a decision).
    pub fn close_on_outside_click(mut self, close: bool) -> Self {
        self.close_on_outside_click = close;
        self
    }

    fn escape(&self) -> Option<Message> {
        self.on_close.clone().or_else(|| self.secondary.as_ref().map(|(_, m)| m.clone()))
    }

    fn enter(&self) -> Option<Message> {
        if self.danger { None } else { self.primary.as_ref().and_then(|(_, m)| m.clone()) }
    }

    /// The card; `modal` gives the default button focus as it opens (a
    /// preview doesn't).
    fn card(self, modal: bool) -> Element<'a, Message> {
        let t = theme::tokens();
        let s = &t.size;
        let tone = if self.danger { Tone::Danger } else { Tone::Accent };
        let mut head = row![].spacing(s.space_s + s.space_xs).align_y(Alignment::Start);
        if let Some(name) = self.icon {
            head = head.push(container(icon(name).px(s.icon_md)).center(s.icon_2xl).class(Container::Disc(tone)));
        }
        let mut titles =
            column![styled(Type::H3, self.title).class(TextClass::Primary)].spacing(s.space_xs).width(Length::Fill);
        if let Some(d) = self.description {
            titles = titles.push(styled(Type::Body, d).class(TextClass::Secondary));
        }
        head = head.push(titles);
        if self.close_button
            && let Some(m) = self.on_close.clone()
        {
            head = head.push(icon_button("x", crate::tr!("libewe-close")).size(ControlSize::Sm).on_press(m));
        }

        let has_body = !self.body.is_empty();
        let mut col = column![head].spacing(s.space_md).width(Length::Fill);
        if has_body {
            col = col.push(
                container(column(self.body).spacing(s.space_s + s.space_xs).width(Length::Fill))
                    .id(self.body_id.clone())
                    .width(Length::Fill),
            );
        }
        let has_foot =
            self.extra.is_some() || self.secondary.is_some() || !self.actions.is_empty() || self.primary.is_some();
        let mut foot = row![].spacing(s.space_s).align_y(Alignment::Center).width(Length::Fill);
        if let Some(e) = self.extra {
            foot = foot.push(e);
        }
        foot = foot.push(space().width(Length::Fill));
        // focus: the first field when there is a body, else the primary
        // button — Cancel in a destructive dialog
        if let Some((label, m)) = self.secondary {
            foot = foot.push(button(label).ghost().on_press(m).autofocus(modal && !has_body && self.danger));
        }
        for (label, m) in self.actions {
            foot = foot.push(button(label).on_press_maybe(m));
        }
        if let Some((label, m)) = self.primary {
            let b = button(label).on_press_maybe(m).autofocus(modal && !has_body && !self.danger);
            foot = foot.push(if self.danger { b.danger() } else { b.primary() });
        }
        // a dialog whose only button is in its body (Bluetooth's "Type this
        // code": a full-width Cancel) has no footer row and no gap for one
        if has_foot {
            col = col.push(foot);
        }
        container(col).padding(s.space_md).width(self.size.width()).class(Container::Dialog).into()
    }
}

impl<'a, Message: Clone + 'a> From<Dialog<'a, Message>> for Element<'a, Message> {
    fn from(d: Dialog<'a, Message>) -> Self {
        d.card(false)
    }
}

/// `base` with `dialog` over it, modal: a scrim covers the window and nothing
/// under it gets input until the dialog goes (`None`).
pub fn modal<'a, Message: Clone + 'a>(
    base: impl Into<Element<'a, Message>>,
    dialog: Option<Dialog<'a, Message>>,
) -> Element<'a, Message> {
    let t = theme::tokens();
    let (top, on_escape, on_enter, on_outside, focus_in) = match dialog {
        Some(d) => {
            let (esc, enter) = (d.escape(), d.enter());
            let outside = esc.clone().filter(|_| d.close_on_outside_click);
            let focus_in = (!d.body.is_empty()).then(|| d.body_id.clone());
            let scrim = container(focus::scope(d.card(true)))
                .center(Length::Fill)
                .padding(t.size.space_lg)
                .class(Container::Scrim);
            (Some(Element::from(scrim)), esc, enter, outside, focus_in)
        }
        None => (None, None, None, None, None),
    };
    Element::new(Layer { base: base.into(), top, modal: true, slide: None, on_escape, on_enter, on_outside, focus_in })
}

// ---------------------------------------------------------------------------
// Sheet
// ---------------------------------------------------------------------------

/// Which edge a sheet slides in from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SheetSide {
    /// The side of the status module. The default.
    #[default]
    Right,
    Left,
}

/// A side sheet. Build with [`sheet`]; show it with [`with_sheet`]. As an
/// element it is the card itself.
pub struct Sheet<'a, Message> {
    title: String,
    actions: Vec<Element<'a, Message>>,
    body: Vec<Element<'a, Message>>,
    footer: Vec<Element<'a, Message>>,
    footer_start: Option<Element<'a, Message>>,
    on_close: Option<Message>,
    on_back: Option<Message>,
    close_button: bool,
    close_on_outside_click: bool,
    side: SheetSide,
}

/// A sheet with a title.
pub fn sheet<'a, Message>(title: impl Into<String>) -> Sheet<'a, Message> {
    Sheet {
        title: title.into(),
        actions: Vec::new(),
        body: Vec::new(),
        footer: Vec::new(),
        footer_start: None,
        on_close: None,
        on_back: None,
        close_button: true,
        close_on_outside_click: true,
        side: SheetSide::Right,
    }
}

impl<'a, Message: Clone + 'a> Sheet<'a, Message> {
    /// A header action (an icon button) before the close button.
    pub fn action(mut self, e: impl Into<Element<'a, Message>>) -> Self {
        self.actions.push(e.into());
        self
    }
    /// Body content, 12px apart; the body scrolls on its own.
    pub fn push(mut self, e: impl Into<Element<'a, Message>>) -> Self {
        self.body.push(e.into());
        self
    }
    /// A footer button, aligned right (the primary one last).
    pub fn footer(mut self, e: impl Into<Element<'a, Message>>) -> Self {
        self.footer.push(e.into());
        self
    }
    /// Something at the footer's start, before the buttons (a note: "4.1 GB
    /// free"), as a dialog's `extra_action`.
    pub fn footer_start(mut self, e: impl Into<Element<'a, Message>>) -> Self {
        self.footer_start = Some(e.into());
        self
    }
    /// What Esc, the close button and a click outside send.
    pub fn on_close(mut self, message: Message) -> Self {
        self.on_close = Some(message);
        self
    }
    /// A second step inside the sheet (a picker opened from its form): a back
    /// arrow before the title sends `message`, and so does Esc; the close
    /// button still sends `on_close`.
    pub fn on_back(mut self, message: Message) -> Self {
        self.on_back = Some(message);
        self
    }
    pub fn on_back_maybe(mut self, message: Option<Message>) -> Self {
        self.on_back = message;
        self
    }
    /// Show the `x` at the end of the header (default true; needs
    /// [`Sheet::on_close`]).
    pub fn close_button(mut self, show: bool) -> Self {
        self.close_button = show;
        self
    }
    /// Whether a click outside the sheet closes it (default true; the window
    /// beside it stays usable either way).
    pub fn close_on_outside_click(mut self, close: bool) -> Self {
        self.close_on_outside_click = close;
        self
    }
    pub fn side(mut self, side: SheetSide) -> Self {
        self.side = side;
        self
    }

    fn card(self) -> Element<'a, Message> {
        let t = theme::tokens();
        let s = &t.size;
        let gap = s.space_s + s.space_xs;
        let back = self.on_back.clone().map(|m| {
            Element::from(icon_button("arrow-left", crate::tr!("libewe-back")).size(ControlSize::Md).on_press(m))
        });
        // the arrow button sits `space-xs` into the header's inset (the
        // apps' `.sheet-back`), so its glyph stays near the content's edge
        let lead = if back.is_some() { s.space_md - s.space_xs } else { s.space_md };
        let mut head = row![].spacing(s.space_s).align_y(Alignment::Center);
        if let Some(b) = back {
            head = head.push(b);
        }
        head = head.push(
            ellipsis(self.title)
                .size(s.font_lg)
                .line_height(Pixels(s.line_lg))
                .font(font::sans(iced::font::Weight::Semibold))
                .width(Length::Fill)
                .class(TextClass::Primary),
        );
        for a in self.actions {
            head = head.push(a);
        }
        if let Some(m) = self.on_close.filter(|_| self.close_button) {
            head = head.push(icon_button("x", crate::tr!("libewe-close")).size(ControlSize::Md).on_press(m));
        }
        let head = container(head)
            .padding(Padding { top: 0.0, right: gap, bottom: 0.0, left: lead })
            .height(s.control_2xl)
            .center_y(s.control_2xl)
            .width(Length::Fill);
        let body = scrollable(column(self.body).spacing(gap).padding(gap).width(Length::Fill))
            .direction(scrollable::Direction::Vertical(
                scrollable::Scrollbar::new().width(s.space_xs).scroller_width(s.space_xs).margin(s.space_xxs),
            ))
            .height(Length::Fill)
            .width(Length::Fill);
        let mut col = column![head, rule::horizontal(t.shape.border_1), body].width(Length::Fill).height(Length::Fill);
        if !self.footer.is_empty() || self.footer_start.is_some() {
            let mut foot = row![].spacing(s.space_s).align_y(Alignment::Center);
            if let Some(e) = self.footer_start {
                foot = foot.push(e);
            }
            foot = foot.push(space().width(Length::Fill));
            for f in self.footer {
                foot = foot.push(f);
            }
            col = col
                .push(rule::horizontal(t.shape.border_1))
                .push(container(foot).padding(Padding::from([gap, s.space_md])).width(Length::Fill));
        }
        container(col).width(s.panel_md).height(Length::Fill).class(Container::Popover).clip(true).into()
    }
}

impl<'a, Message: Clone + 'a> From<Sheet<'a, Message>> for Element<'a, Message> {
    fn from(s: Sheet<'a, Message>) -> Self {
        s.card()
    }
}

/// `base` with `sheet` at its edge (`None`: no sheet). The window isn't dimmed
/// and stays usable beside the sheet; Esc and a click outside send `on_close`.
pub fn with_sheet<'a, Message: Clone + 'a>(
    base: impl Into<Element<'a, Message>>,
    sheet: Option<Sheet<'a, Message>>,
) -> Element<'a, Message> {
    let t = theme::tokens();
    let (top, close, outside, side) = match sheet {
        Some(sh) => {
            // Esc steps back on a second step, else closes
            let close = sh.on_back.clone().or_else(|| sh.on_close.clone());
            let outside = sh.on_close.clone().filter(|_| sh.close_on_outside_click);
            let side = sh.side;
            let card =
                container(focus::scope(sh.card())).width(Length::Fill).height(Length::Fill).padding(t.size.window_gap);
            let card = match side {
                SheetSide::Right => card.align_right(Length::Fill),
                SheetSide::Left => card.align_left(Length::Fill),
            };
            (Some(Element::from(card)), close, outside, side)
        }
        None => (None, None, None, SheetSide::Right),
    };
    Element::new(Layer {
        base: base.into(),
        top,
        modal: false,
        slide: Some(side),
        on_escape: close,
        on_enter: None,
        on_outside: outside,
        focus_in: None,
    })
}

// ---------------------------------------------------------------------------
// The layer
// ---------------------------------------------------------------------------

struct Layer<'a, Message> {
    base: Element<'a, Message>,
    top: Option<Element<'a, Message>>,
    /// A scrim over everything; nothing under it gets input.
    modal: bool,
    /// Slide in from this edge when it appears.
    slide: Option<SheetSide>,
    on_escape: Option<Message>,
    on_enter: Option<Message>,
    on_outside: Option<Message>,
    /// Focus the first control inside the container with this id on opening.
    focus_in: Option<Id>,
}

#[derive(Debug, Default)]
struct LayerState {
    /// The top layer was there last time.
    shown: bool,
    /// The widget has been seen without its top layer (so an opening is an
    /// opening, not the first frame).
    seen_closed: bool,
    /// Just opened: move focus in at the next layout.
    fresh: bool,
    /// Just opened: start the slide at the next frame.
    animate: bool,
    /// The slide, 1 (off the edge) → 0 (in place), at `durBase`.
    slide: Option<Tween>,
    /// How far the card still is from its place, in pixels.
    offset: f32,
}

impl LayerState {
    /// Advance the slide to `now` for a card `distance` pixels from its
    /// place; true while it still moves.
    fn step(&mut self, now: Instant, distance: f32, motion: &ewe_tokens::Motion) -> bool {
        if std::mem::take(&mut self.animate) {
            // timed when it starts: Reduce motion may have changed since
            let mut tween = Tween::new(1.0).timing(motion.travel(motion.base()), motion.ease_base);
            tween.go(0.0, now);
            self.slide = Some(tween);
        }
        let Some(tween) = self.slide else {
            self.offset = 0.0;
            return false;
        };
        self.offset = tween.value(now) * distance;
        let moving = tween.is_animating(now);
        if !moving {
            self.slide = None;
            self.offset = 0.0;
        }
        moving
    }
}

impl<Message> Layer<'_, Message> {
    /// The card inside the top layer (its only child), or the whole layer.
    fn card(top: Layout<'_>) -> Rectangle {
        top.children().next().map_or(top.bounds(), |l| {
            // container → scope → card
            l.children().next().map_or(l.bounds(), |c| c.bounds())
        })
    }
}

impl<Message: Clone> Widget<Message, Theme, Renderer> for Layer<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<LayerState>()
    }

    fn state(&self) -> tree::State {
        let shown = self.top.is_some();
        tree::State::new(LayerState { shown, seen_closed: !shown, fresh: shown, ..LayerState::default() })
    }

    fn children(&self) -> Vec<Tree> {
        let mut v = vec![Tree::new(&self.base)];
        if let Some(top) = &self.top {
            v.push(Tree::new(top));
        }
        v
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<LayerState>();
        match &self.top {
            None => {
                *state = LayerState { seen_closed: true, ..LayerState::default() };
            }
            Some(_) if !state.shown => {
                state.shown = true;
                state.fresh = true;
                state.animate = state.seen_closed && self.slide.is_some();
                state.slide = None;
            }
            Some(_) => {}
        }
        if tree.children.is_empty() {
            tree.children = self.children();
            return;
        }
        tree.children[0].diff(&self.base);
        match &self.top {
            None => tree.children.truncate(1),
            Some(top) if tree.children.len() < 2 => tree.children.push(Tree::new(top)),
            Some(top) => tree.children[1].diff(top),
        }
    }

    // A layer takes all the space it is given (it wraps a window's view): the
    // scrim and the sheet cover that, whatever size the base asks for.
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let base = self.base.as_widget_mut().layout(&mut tree.children[0], renderer, limits);
        let size = limits.resolve(Length::Fill, Length::Fill, base.size());
        let Some(top) = &mut self.top else {
            return layout::Node::with_children(size, vec![base]);
        };
        let top_node =
            top.as_widget_mut().layout(&mut tree.children[1], renderer, &layout::Limits::new(Size::ZERO, size));
        let state = tree.state.downcast_mut::<LayerState>();
        if state.fresh {
            state.fresh = false;
            if let Some(id) = &self.focus_in {
                let mut op = operation::scope(id.clone(), FocusNth { target: Some(0), current: 0 });
                top.as_widget_mut().operate(&mut tree.children[1], Layout::new(&top_node), renderer, &mut op);
            }
        }
        layout::Node::with_children(size, vec![base, top_node])
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        let mut layouts = layout.children();
        let base_layout = layouts.next().expect("a layer has its base");
        operation.traverse(&mut |op| {
            self.base.as_widget_mut().operate(&mut tree.children[0], base_layout, renderer, op);
        });
        if let (Some(top), Some(l)) = (&mut self.top, layouts.next()) {
            operation.traverse(&mut |op| top.as_widget_mut().operate(&mut tree.children[1], l, renderer, op));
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
        let mut layouts = layout.children();
        let base_layout = layouts.next().expect("a layer has its base");
        let Some(top) = &mut self.top else {
            self.base.as_widget_mut().update(
                &mut tree.children[0],
                event,
                base_layout,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
            return;
        };
        let top_layout = layouts.next().expect("a shown layer has its top");
        let card = Self::card(top_layout);

        // Esc closes, before anything inside can spend it on clearing focus;
        // and it reaches no shortcut, global or not
        if let Some(keyboard::Key::Named(key::Named::Escape)) = anchor::key_pressed(event)
            && let Some(m) = &self.on_escape
        {
            shell.publish(m.clone());
            crate::shortcuts::spend();
            shell.capture_event();
            return;
        }

        // the slide
        if let Event::Window(iced::window::Event::RedrawRequested(now)) = event {
            let t = theme::tokens();
            let state = tree.state.downcast_mut::<LayerState>();
            if state.step(*now, card.width + t.size.window_gap, &t.motion) {
                shell.request_redraw();
            }
        }

        top.as_widget_mut().update(
            &mut tree.children[1],
            event,
            top_layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );

        if !shell.is_event_captured()
            && let Some(keyboard::Key::Named(key::Named::Enter)) = anchor::key_pressed(event)
            && let Some(m) = &self.on_enter
        {
            shell.publish(m.clone());
            shell.capture_event();
        }

        let press = matches!(event, Event::Mouse(mouse::Event::ButtonPressed(_)));
        if press
            && let Some(m) = &self.on_outside
            && cursor.position().is_some_and(|p| !card.contains(p))
        {
            // closes, and the click goes on to what is under it
            shell.publish(m.clone());
        }

        if self.modal {
            // the scrim takes the pointer; the keyboard never reaches the base
            let to_base = match event {
                Event::Mouse(_) => Some(mouse::Cursor::Unavailable),
                Event::Window(_) => Some(mouse::Cursor::Unavailable),
                _ => None,
            };
            if let Some(c) = to_base {
                let mut ignored = Vec::new();
                let mut local = Shell::new(&mut ignored);
                self.base.as_widget_mut().update(
                    &mut tree.children[0],
                    event,
                    base_layout,
                    c,
                    renderer,
                    clipboard,
                    &mut local,
                    viewport,
                );
                anchor::forward(&local, shell);
                drop(local);
                for m in ignored {
                    shell.publish(m);
                }
            }
            if press {
                shell.capture_event();
            }
        } else if !shell.is_event_captured() {
            let c =
                if cursor.position().is_some_and(|p| card.contains(p)) { mouse::Cursor::Unavailable } else { cursor };
            self.base.as_widget_mut().update(
                &mut tree.children[0],
                event,
                base_layout,
                c,
                renderer,
                clipboard,
                shell,
                viewport,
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
        let mut layouts = layout.children();
        let base_layout = layouts.next().expect("a layer has its base");
        match (&self.top, layouts.next()) {
            (Some(top), Some(l)) => {
                let over_card = cursor.position().is_some_and(|p| Self::card(l).contains(p));
                if self.modal || over_card {
                    let i = top.as_widget().mouse_interaction(&tree.children[1], l, cursor, viewport, renderer);
                    if i == mouse::Interaction::None { mouse::Interaction::Idle } else { i }
                } else {
                    self.base.as_widget().mouse_interaction(&tree.children[0], base_layout, cursor, viewport, renderer)
                }
            }
            _ => self.base.as_widget().mouse_interaction(&tree.children[0], base_layout, cursor, viewport, renderer),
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
        use iced::advanced::Renderer as _;
        let mut layouts = layout.children();
        let base_layout = layouts.next().expect("a layer has its base");
        let top = self.top.as_ref().zip(layouts.next());
        let base_cursor = match top {
            Some(_) if self.modal => mouse::Cursor::Unavailable,
            Some((_, l)) if cursor.position().is_some_and(|p| Self::card(l).contains(p)) => mouse::Cursor::Unavailable,
            _ => cursor,
        };
        self.base.as_widget().draw(&tree.children[0], renderer, theme, style, base_layout, base_cursor, viewport);
        if let Some((top, l)) = top {
            let state = tree.state.downcast_ref::<LayerState>();
            let dx = match self.slide {
                Some(SheetSide::Right) => state.offset,
                Some(SheetSide::Left) => -state.offset,
                None => 0.0,
            };
            renderer.with_layer(layout.bounds(), |r| {
                r.with_translation(Vector::new(dx, 0.0), |r| {
                    top.as_widget().draw(&tree.children[1], r, theme, style, l, cursor, viewport);
                });
            });
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        let mut layouts = layout.children();
        let base_layout = layouts.next()?;
        let shown = self.top.is_some();
        let (base_tree, rest) = tree.children.split_at_mut(1);
        let top_overlay = match (&mut self.top, layouts.next(), rest.first_mut()) {
            (Some(top), Some(l), Some(t)) => top.as_widget_mut().overlay(t, l, renderer, viewport, translation),
            _ => None,
        };
        // a modal hides the base's own overlays (menus, tooltips) under the scrim
        if self.modal && shown {
            return top_overlay;
        }
        let base_overlay =
            self.base.as_widget_mut().overlay(&mut base_tree[0], base_layout, renderer, viewport, translation);
        let all: Vec<_> = base_overlay.into_iter().chain(top_overlay).collect();
        (!all.is_empty()).then(|| overlay::Group::with_children(all).overlay())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sheet_slides_in_on_a_tween_and_settles() {
        let motion = ewe_tokens::Tokens::ewe_dark().motion;
        let t0 = Instant::now();
        let mut s = LayerState { animate: true, ..LayerState::default() };
        assert!(s.step(t0, 400.0, &motion), "the first frame starts the slide");
        assert_eq!(s.offset, 400.0, "off the edge at first");
        assert!(s.step(t0 + motion.base() / 2, 400.0, &motion));
        assert!(s.offset > 0.0 && s.offset < 200.0, "ease-out: past halfway at half time ({})", s.offset);
        assert!(!s.step(t0 + motion.base(), 400.0, &motion), "settled");
        assert_eq!(s.offset, 0.0);
    }

    #[test]
    fn reduce_motion_puts_the_sheet_in_place_at_once() {
        let mut motion = ewe_tokens::Tokens::ewe_dark().motion;
        motion.reduce_motion = true;
        let mut s = LayerState { animate: true, ..LayerState::default() };
        assert!(!s.step(Instant::now(), 400.0, &motion));
        assert_eq!(s.offset, 0.0);
    }
}
