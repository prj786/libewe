//! Drag and drop inside an app: drag sources, drop targets, a preview that
//! follows the pointer, and a reorderable list. No card of its own; the looks
//! come from Places ("dragging a row out: the row lifts (`surface-overlay`,
//! `shadow-float`)"), FileDropZone and Files ("dragging over: `accent-subtle`
//! … the outline"), and the Overview ("drop it on a workspace").
//!
//! ```ignore
//! use ewe::widget::{drag_area, drag_source, drop_target, reorderable, Dropped};
//! // one area around the view (or the region where things move)
//! drag_area(view).on_drop(|d: Dropped<Item>| Msg::Move(d.source, d.target, d.copy))
//! // anywhere inside it
//! drag_source(file_row, Item::File(id)).preview("file-text", "report.pdf")
//! drop_target(folder_row, Item::Folder(dir)).accept(dir_is_writable)
//! // a list whose rows move
//! reorderable(self.pins.iter().map(pin_row)).on_reorder(Msg::MovePin)   // (from, to)
//! ```
//!
//! **Sources and targets.** A press on a [`drag_source`] that moves more than
//! `space-s` starts a drag (a click stays a click). While dragging, a chip
//! with the source's icon and label follows the pointer (`surface-overlay`,
//! `border-subtle`, `rounded`, `shadow-float`; a count badge when several
//! things move); the [`drop_target`] under the pointer that accepts shows
//! `accent-subtle` with a 1px `accent` outline. Releasing over it sends
//! [`DragArea::on_drop`] with both keys (and `copy` while Ctrl is held);
//! releasing anywhere else, or Esc, cancels. A target never takes its own
//! source. Sources and targets are found through the widget tree (their
//! bounds, scrolled lists included), so they can sit at any depth inside the
//! area, in lists, grids or the sidebar.
//!
//! **Reorderable list.** Rows move by dragging them anywhere (not only a
//! handle): the row lifts and follows the pointer, the rows it passes make
//! room where it will land, and [`Reorderable::on_reorder`] sends `(from, to)` — the
//! index it ends at, as [`move_item`] applies it. From the keyboard, Alt+Up
//! and Alt+Down move the row that holds the focus, and focus moves with it.
//!
//! **Files, with other apps.** A source that carries files
//! ([`DragSource::files`]) can leave the window: the drag is handed to the
//! system ([`crate::transfer`]) with the chip drawn as its icon, so the files
//! can land in another app, and the outcome comes through
//! [`crate::transfer::events`]. When the area takes system drops
//! ([`DragArea::on_drop_files`]) the handover happens the moment the drag
//! starts — the chip under the pointer looks the same, and the drop lands
//! through the same path whether it ends in another app or on one of this
//! area's targets (a window floating over ours would otherwise swallow it:
//! the pointer never leaves our bounds). An area without `on_drop_files`
//! keeps the drag in-app and hands over only when the pointer leaves the
//! window while the button is held. Either way the in-app drag stays alive
//! until the compositor confirms it took the drag
//! ([`crate::transfer::Handover::Started`]); when it could not start (no
//! Wayland, the button already up) the drag goes on in-app, so a drag never
//! vanishes under the pointer. The other way round, a system drag
//! hovering the window — from Nautilus, a browser, another ewe window — lights
//! the [`drop_target`] under it exactly like an in-app drag, and the drop
//! reaches [`DragArea::on_drop_files`] with the target's key, the paths and
//! whether it is a copy. One drop code path for a file manager: its own rows
//! and anyone else's. A system drag is answered per position (accept over a
//! target that takes it, "no drop" elsewhere; Ctrl held asks for a copy).
//! An area knows the window it is drawn in — the runtime tells it while a
//! view is built — so a drag over another of the app's windows never lights
//! it or takes its drop; outside the runtime, say it ([`DragArea::window`]).

use std::any::Any;
use std::path::PathBuf;

use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer;
use iced::advanced::widget::{Id, Operation, Tree, operation::Scrollable, tree};
use iced::advanced::{Clipboard, Overlay, Shell, Widget, overlay};
use iced::keyboard::{self, Modifiers, key::Named};
use iced::widget::{container, row};
use iced::{Alignment, Event, Length, Padding, Point, Rectangle, Size, Vector, mouse, window};

use crate::icon::icon;
use crate::theme::{self, Container, Text as TextClass, Theme};
use crate::transfer::{self, Action, Actions, DragOutcome, Handover, Response};
use crate::typography::Type;
use crate::widget::badge::badge_count;
use crate::widget::ellipsis::ellipsis;
use crate::widget::roving;
use crate::{Element, Renderer};

/// What a drag-and-drop key must be: compared, cloned, sent across the
/// operations that find sources and targets.
pub trait DragKey: Clone + PartialEq + Send + 'static {}
impl<T: Clone + PartialEq + Send + 'static> DragKey for T {}

/// A drop: what was dragged onto what.
#[derive(Debug, Clone, PartialEq)]
pub struct Dropped<K> {
    pub source: K,
    pub target: K,
    /// Ctrl was held: copy instead of move.
    pub copy: bool,
}

/// Files dropped from a system drag (another app, or one of our windows):
/// what [`DragArea::on_drop_files`] gets.
#[derive(Debug, Clone, PartialEq)]
pub struct FilesDropped<K> {
    /// The accepting target under the drop, if any (none: empty space in the area).
    pub target: Option<K>,
    /// The files, in the source's order.
    pub paths: Vec<PathBuf>,
    /// Text, when the source offered no files.
    pub text: Option<String>,
    /// Where it landed, in the window's coordinates.
    pub position: Point,
    /// A copy was settled on (else a move: the destination moves the files).
    pub copy: bool,
}

/// How far (in pixels) a press must travel to become a drag: `space-s`.
fn threshold() -> f32 {
    theme::tokens().size.space_s
}

fn far(a: Point, b: Point) -> bool {
    a.distance(b) > threshold()
}

#[derive(Debug, Clone, Default, PartialEq)]
struct Preview {
    icon: Option<String>,
    label: String,
    count: u32,
}

// ---------------------------------------------------------------------------
// Sources and targets
// ---------------------------------------------------------------------------

struct SourceState<K> {
    key: K,
    preview: Preview,
    enabled: bool,
    files: Vec<PathBuf>,
}

/// Something that can be dragged. Build with [`drag_source`].
pub struct DragSource<'a, K, Message> {
    content: Element<'a, Message>,
    key: K,
    preview: Preview,
    enabled: bool,
    files: Vec<PathBuf>,
}

/// Make `content` draggable as `key` (inside a [`drag_area`]).
pub fn drag_source<'a, K: DragKey, Message>(
    content: impl Into<Element<'a, Message>>,
    key: K,
) -> DragSource<'a, K, Message> {
    DragSource { content: content.into(), key, preview: Preview::default(), enabled: true, files: Vec::new() }
}

impl<'a, K: DragKey, Message> DragSource<'a, K, Message> {
    /// What the chip under the pointer shows: a Lucide icon and a label
    /// ("report.pdf").
    pub fn preview(mut self, icon: impl Into<String>, label: impl Into<String>) -> Self {
        self.preview.icon = Some(icon.into());
        self.preview.label = label.into();
        self
    }
    /// How many things move with it (a selection): a badge on the chip from 2.
    pub fn count(mut self, n: u32) -> Self {
        self.preview.count = n;
        self
    }
    /// A source that cannot be dragged now (a file being renamed).
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
    /// The files this source carries (the selection when it is part of one):
    /// the drag can leave the window and land in another app.
    pub fn files(mut self, paths: impl IntoIterator<Item = PathBuf>) -> Self {
        self.files = paths.into_iter().collect();
        if !self.files.is_empty() {
            // a drag out may follow: have the worker ready before it does
            transfer::mark_in_use();
        }
        self
    }
}

struct TargetState<K> {
    key: K,
    accept: bool,
    radius: f32,
    hovered: bool,
}

/// Somewhere things can be dropped. Build with [`drop_target`].
pub struct DropTarget<'a, K, Message> {
    content: Element<'a, Message>,
    key: K,
    accept: bool,
    radius: Option<f32>,
}

/// Make `content` a drop target named `key` (inside a [`drag_area`]).
pub fn drop_target<'a, K: DragKey, Message>(
    content: impl Into<Element<'a, Message>>,
    key: K,
) -> DropTarget<'a, K, Message> {
    DropTarget { content: content.into(), key, accept: true, radius: None }
}

impl<'a, K: DragKey, Message> DropTarget<'a, K, Message> {
    /// Whether it takes drops now (a read-only folder does not): it shows no
    /// drop look and the pointer says "no drop".
    pub fn accept(mut self, accept: bool) -> Self {
        self.accept = accept;
        self
    }
    /// The corner radius of what it wraps, so the drop look follows it (a
    /// card: `rounded`). Defaults to `primary`.
    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = Some(radius);
        self
    }
}

/// A widget that wraps one element and keeps `S` in its tree, reported to
/// operations as custom state.
macro_rules! passthrough {
    ($ty:ident, $state:ident, $init:expr, $refresh:expr, $paint:expr) => {
        impl<'a, K: DragKey, Message> Widget<Message, Theme, Renderer> for $ty<'a, K, Message> {
            fn tag(&self) -> tree::Tag {
                tree::Tag::of::<$state<K>>()
            }
            fn state(&self) -> tree::State {
                tree::State::new(($init)(self))
            }
            fn children(&self) -> Vec<Tree> {
                vec![Tree::new(&self.content)]
            }
            fn diff(&self, tree: &mut Tree) {
                ($refresh)(self, tree.state.downcast_mut::<$state<K>>());
                tree.diff_children(std::slice::from_ref(&self.content));
            }
            fn size(&self) -> Size<Length> {
                self.content.as_widget().size()
            }
            fn size_hint(&self) -> Size<Length> {
                self.content.as_widget().size_hint()
            }
            fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
                let child = self.content.as_widget_mut().layout(&mut tree.children[0], renderer, limits);
                layout::Node::with_children(child.size(), vec![child])
            }
            fn operate(
                &mut self,
                tree: &mut Tree,
                layout: Layout<'_>,
                renderer: &Renderer,
                operation: &mut dyn Operation,
            ) {
                let state = tree.state.downcast_mut::<$state<K>>();
                ($refresh)(self, state);
                operation.custom(None, layout.bounds(), state as &mut dyn Any);
                operation.traverse(&mut |op| {
                    self.content.as_widget_mut().operate(
                        &mut tree.children[0],
                        layout.children().next().expect("content"),
                        renderer,
                        op,
                    );
                });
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
                self.content.as_widget_mut().update(
                    &mut tree.children[0],
                    event,
                    layout.children().next().expect("content"),
                    cursor,
                    renderer,
                    clipboard,
                    shell,
                    viewport,
                );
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
                let state = tree.state.downcast_ref::<$state<K>>();
                ($paint)(state, renderer, theme, layout.bounds(), false);
                self.content.as_widget().draw(
                    &tree.children[0],
                    renderer,
                    theme,
                    style,
                    layout.children().next().expect("content"),
                    cursor,
                    viewport,
                );
                ($paint)(state, renderer, theme, layout.bounds(), true);
            }
            fn mouse_interaction(
                &self,
                tree: &Tree,
                layout: Layout<'_>,
                cursor: mouse::Cursor,
                viewport: &Rectangle,
                renderer: &Renderer,
            ) -> mouse::Interaction {
                self.content.as_widget().mouse_interaction(
                    &tree.children[0],
                    layout.children().next().expect("content"),
                    cursor,
                    viewport,
                    renderer,
                )
            }
            fn overlay<'b>(
                &'b mut self,
                tree: &'b mut Tree,
                layout: Layout<'b>,
                renderer: &Renderer,
                viewport: &Rectangle,
                translation: Vector,
            ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
                self.content.as_widget_mut().overlay(
                    &mut tree.children[0],
                    layout.children().next().expect("content"),
                    renderer,
                    viewport,
                    translation,
                )
            }
        }

        impl<'a, K: DragKey, Message: 'a> From<$ty<'a, K, Message>> for Element<'a, Message> {
            fn from(w: $ty<'a, K, Message>) -> Self {
                Element::new(w)
            }
        }
    };
}

passthrough!(
    DragSource,
    SourceState,
    |s: &DragSource<'_, K, Message>| SourceState {
        key: s.key.clone(),
        preview: s.preview.clone(),
        enabled: s.enabled,
        files: s.files.clone(),
    },
    |s: &DragSource<'_, K, Message>, st: &mut SourceState<K>| {
        st.key = s.key.clone();
        st.preview = s.preview.clone();
        st.enabled = s.enabled;
        st.files = s.files.clone();
    },
    |_st: &SourceState<K>, _r: &mut Renderer, _t: &Theme, _b: Rectangle, _after: bool| {}
);

passthrough!(
    DropTarget,
    TargetState,
    |s: &DropTarget<'_, K, Message>| TargetState {
        key: s.key.clone(),
        accept: s.accept,
        radius: s.radius.unwrap_or_else(|| theme::tokens().shape.primary),
        hovered: false,
    },
    |s: &DropTarget<'_, K, Message>, st: &mut TargetState<K>| {
        st.key = s.key.clone();
        st.accept = s.accept;
        st.radius = s.radius.unwrap_or_else(|| theme::tokens().shape.primary);
    },
    |st: &TargetState<K>, r: &mut Renderer, t: &Theme, b: Rectangle, after: bool| {
        if st.hovered && st.accept {
            // the wash under the content, the outline over it (content with
            // its own surface, a card, would hide an outline drawn first)
            drop_look(r, t, b, st.radius, after);
        }
    }
);

/// The drop look: `accent-subtle` under the content, the `accent` outline over it.
fn drop_look(renderer: &mut Renderer, theme: &Theme, bounds: Rectangle, radius: f32, outline_only: bool) {
    use iced::advanced::Renderer as _;
    let paint = <Theme as iced::widget::container::Catalog>::style(theme, &Container::DropTarget);
    let border = iced::Border { radius: radius.into(), ..paint.border };
    let fill = if outline_only { None } else { paint.background };
    renderer.fill_quad(
        renderer::Quad { bounds, border, shadow: Default::default(), snap: true },
        fill.unwrap_or(iced::Background::Color(iced::Color::TRANSPARENT)),
    );
}

/// Fill `bounds` with a container class's background and border.
fn draw_surface(renderer: &mut Renderer, theme: &Theme, class: &Container<'_>, bounds: Rectangle) {
    use iced::advanced::Renderer as _;
    let paint = <Theme as iced::widget::container::Catalog>::style(theme, class);
    if let Some(bg) = paint.background {
        renderer.fill_quad(renderer::Quad { bounds, border: paint.border, shadow: paint.shadow, snap: true }, bg);
    }
}

// ---------------------------------------------------------------------------
// Finding sources and targets: operations over the area's content
// ---------------------------------------------------------------------------

/// Scrolled content reports unscrolled bounds; the walk keeps the sum of
/// the scrollables' translations so a point can be compared with them.
#[derive(Default)]
struct Walk {
    offset: Vector,
    pending: Vector,
}

impl Walk {
    fn contains(&self, bounds: Rectangle, at: Point) -> bool {
        bounds.contains(at + self.offset)
    }
}

macro_rules! walking {
    () => {
        fn scrollable(
            &mut self,
            _id: Option<&Id>,
            _bounds: Rectangle,
            _content: Rectangle,
            translation: Vector,
            _state: &mut dyn Scrollable,
        ) {
            self.walk.pending = translation;
        }
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            let t = std::mem::take(&mut self.walk.pending);
            self.walk.offset += t;
            operate(self);
            self.walk.offset -= t;
        }
    };
}

/// The innermost enabled source under `at`.
struct FindSource<K> {
    at: Point,
    walk: Walk,
    found: Option<(K, Preview, Vec<PathBuf>)>,
}

impl<K: DragKey> Operation for FindSource<K> {
    walking!();
    fn custom(&mut self, _id: Option<&Id>, bounds: Rectangle, state: &mut dyn Any) {
        if let Some(s) = state.downcast_mut::<SourceState<K>>()
            && s.enabled
            && self.walk.contains(bounds, self.at)
        {
            self.found = Some((s.key.clone(), s.preview.clone(), s.files.clone()));
        }
    }
}

/// The innermost target under `at` (not the source itself, when there is
/// one), and whether it accepts.
struct FindTarget<K> {
    at: Point,
    source: Option<K>,
    walk: Walk,
    found: Option<(K, bool)>,
}

impl<K: DragKey> FindTarget<K> {
    fn at(at: Point, source: Option<K>) -> Self {
        FindTarget { at, source, walk: Walk::default(), found: None }
    }
    /// The accepting target under the point, if any.
    fn accepting(&self) -> Option<K> {
        self.found.as_ref().filter(|(_, ok)| *ok).map(|(k, _)| k.clone())
    }
}

impl<K: DragKey> Operation for FindTarget<K> {
    walking!();
    fn custom(&mut self, _id: Option<&Id>, bounds: Rectangle, state: &mut dyn Any) {
        if let Some(s) = state.downcast_mut::<TargetState<K>>()
            && self.walk.contains(bounds, self.at)
        {
            self.found = Some((s.key.clone(), s.accept && self.source.as_ref() != Some(&s.key)));
        }
    }
}

/// Mark the target named `over` as hovered, every other one not.
struct MarkTargets<K> {
    over: Option<K>,
}

impl<K: DragKey> Operation for MarkTargets<K> {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }
    fn custom(&mut self, _id: Option<&Id>, _bounds: Rectangle, state: &mut dyn Any) {
        if let Some(s) = state.downcast_mut::<TargetState<K>>() {
            s.hovered = self.over.as_ref() == Some(&s.key);
        }
    }
}

// ---------------------------------------------------------------------------
// The area
// ---------------------------------------------------------------------------

/// Where things can be dragged. Build with [`drag_area`].
pub struct DragArea<'a, K, Message> {
    content: Element<'a, Message>,
    on_drop: Option<Box<dyn Fn(Dropped<K>) -> Message + 'a>>,
    on_drag: Option<Box<dyn Fn(Option<K>) -> Message + 'a>>,
    on_drop_files: Option<Box<dyn Fn(FilesDropped<K>) -> Message + 'a>>,
    window: Option<window::Id>,
}

/// The region `content` covers takes drags from its [`drag_source`]s to its
/// [`drop_target`]s. One around the app's view is the usual pattern. Built
/// in a view the runtime asked for, it knows the window it is in.
pub fn drag_area<'a, K: DragKey, Message>(content: impl Into<Element<'a, Message>>) -> DragArea<'a, K, Message> {
    DragArea {
        content: content.into(),
        on_drop: None,
        on_drag: None,
        on_drop_files: None,
        window: crate::app::current_window(),
    }
}

impl<'a, K: DragKey, Message> DragArea<'a, K, Message> {
    /// Something was dropped on a target that accepts it.
    pub fn on_drop(mut self, f: impl Fn(Dropped<K>) -> Message + 'a) -> Self {
        self.on_drop = Some(Box::new(f));
        self
    }
    /// A drag began (`Some(source)`) or ended (`None`) — to dim what moves,
    /// or open a folder that is hovered long enough.
    pub fn on_drag(mut self, f: impl Fn(Option<K>) -> Message + 'a) -> Self {
        self.on_drag = Some(Box::new(f));
        self
    }
    /// Files from a system drag (another app, or one of our own windows
    /// after a handover) landed in the area: the accepting target under the
    /// drop, if any, the paths, and whether it is a copy. With it, the area
    /// lights its targets under a system drag and answers the compositor per
    /// position. Without it, system drags are not the area's business.
    pub fn on_drop_files(mut self, f: impl Fn(FilesDropped<K>) -> Message + 'a) -> Self {
        self.on_drop_files = Some(Box::new(f));
        // system drags will reach the window: have the worker's pointer and
        // data device bound before the window maps, or an enter is missed
        transfer::mark_in_use();
        self
    }
    /// The window this area is drawn in. Built in a view the runtime asked
    /// for, the area already knows it; this is for an area built elsewhere
    /// (`None` keeps what it knows). A drag over another of the app's windows
    /// then never lights this one or takes its drop.
    pub fn window(mut self, id: Option<window::Id>) -> Self {
        self.window = id.or(self.window);
        self
    }
}

/// Whether a files drag has been handed to the system.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Handing {
    /// Not asked (yet).
    No,
    /// Asked; the in-app drag goes on until the compositor confirms.
    Pending,
    /// The system could not take it: the drag stays in-app for good.
    Refused,
}

struct Active<K> {
    source: K,
    preview: Preview,
    files: Vec<PathBuf>,
    at: Point,
    /// The target under the pointer and whether it accepts.
    over: Option<(K, bool)>,
    /// `on_drag(Some(..))` was sent (so `on_drag(None)` must follow).
    announced: bool,
    handing: Handing,
}

/// A system drag hovering the area, as last seen.
#[derive(Debug, Clone, PartialEq)]
struct SystemHover<K> {
    at: Point,
    over: Option<(K, bool)>,
    copy: bool,
}

struct AreaState<K> {
    press: Option<(Point, K, Preview, Vec<PathBuf>)>,
    drag: Option<Active<K>>,
    system: Option<SystemHover<K>>,
    modifiers: Modifiers,
    /// The preview chip's widget state: it must outlive one `overlay` call,
    /// or its text is laid out in one and drawn empty from another.
    chip: Option<Tree>,
}

impl<K> Default for AreaState<K> {
    fn default() -> Self {
        AreaState { press: None, drag: None, system: None, modifiers: Modifiers::default(), chip: None }
    }
}

/// Whether an in-app drag that carries files has left the window: the
/// pointer is outside the area's bounds while the button is still held
/// (Wayland keeps sending motion to the pressed surface).
fn left_window(area: Rectangle, at: Point, carries_files: bool) -> bool {
    carries_files && !area.contains(at)
}

impl<'a, K: DragKey, Message> DragArea<'a, K, Message> {
    fn operate_content(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, op: &mut dyn Operation) {
        self.content.as_widget_mut().operate(
            &mut tree.children[0],
            layout.children().next().expect("content"),
            renderer,
            op,
        );
    }

    fn hover(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, at: Point) {
        let Some(source) = tree.state.downcast_ref::<AreaState<K>>().drag.as_ref().map(|d| d.source.clone()) else {
            return;
        };
        let mut find = FindTarget::at(at, Some(source));
        self.operate_content(tree, layout, renderer, &mut find);
        let over = find.accepting();
        self.operate_content(tree, layout, renderer, &mut MarkTargets { over });
        if let Some(d) = tree.state.downcast_mut::<AreaState<K>>().drag.as_mut() {
            d.at = at;
            d.over = find.found;
        }
    }

    /// A system drag over the window: light the target under it, answer the
    /// compositor, and deliver a drop with the target's key. Runs on every
    /// redraw (the runtime redraws after each transfer event).
    fn system_sync(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        shell: &mut Shell<'_, Message>,
    ) {
        if let Some((drag, payload, action)) = transfer::take_drop(self.window) {
            let mut find = FindTarget::<K>::at(drag.position, None);
            self.operate_content(tree, layout, renderer, &mut find);
            self.operate_content(tree, layout, renderer, &mut MarkTargets::<K> { over: None });
            tree.state.downcast_mut::<AreaState<K>>().system = None;
            if let Some(f) = &self.on_drop_files {
                shell.publish(f(FilesDropped {
                    target: find.accepting(),
                    paths: payload.paths,
                    text: payload.text,
                    position: drag.position,
                    copy: action == Action::Copy,
                }));
            }
            shell.request_redraw();
            return;
        }
        let copy = tree.state.downcast_ref::<AreaState<K>>().modifiers.control();
        match transfer::hovering(self.window) {
            Some(drag) => {
                let mut find = FindTarget::<K>::at(drag.position, None);
                self.operate_content(tree, layout, renderer, &mut find);
                let now = SystemHover { at: drag.position, over: find.found.clone(), copy };
                let state = tree.state.downcast_mut::<AreaState<K>>();
                if state.system.as_ref() == Some(&now) {
                    return;
                }
                let accept = find.accepting().is_some();
                state.system = Some(now);
                self.operate_content(tree, layout, renderer, &mut MarkTargets { over: find.accepting() });
                transfer::respond(Response { accept, preferred: if copy { Action::Copy } else { Action::Move } });
                shell.request_redraw();
            }
            None => {
                if tree.state.downcast_mut::<AreaState<K>>().system.take().is_some() {
                    self.operate_content(tree, layout, renderer, &mut MarkTargets::<K> { over: None });
                    shell.request_redraw();
                }
            }
        }
    }

    /// Ask the system to take the in-app drag, with the chip as its icon. The
    /// in-app drag goes on meanwhile: [`Self::settle_handover`] ends it when
    /// the compositor confirms, or keeps it when the system could not start.
    fn hand_over(&mut self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<AreaState<K>>();
        let Some(d) = state.drag.as_mut() else { return };
        if d.handing != Handing::No {
            return;
        }
        let scale = transfer::likely_scale(self.window).ceil() as u32;
        let off = theme::tokens().size.space_s;
        let icon = transfer::icon::render(chip::<()>(&d.preview), scale, (-off, -off));
        d.handing = if transfer::begin_drag(d.files.clone(), Actions::CopyOrMove, icon) {
            Handing::Pending
        } else {
            Handing::Refused
        };
    }

    /// What the worker says about a pending handover, on each redraw: the
    /// system took the drag (end ours, quietly — the drop comes back through
    /// `on_drop_files` or lands elsewhere), or it could not start (ours goes
    /// on; it is announced now if it was not).
    #[allow(clippy::too_many_arguments)]
    fn settle_handover(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<AreaState<K>>();
        let Some(d) = state.drag.as_mut().filter(|d| d.handing == Handing::Pending) else { return };
        match transfer::handover() {
            Some(Handover::Pending) => {}
            Some(Handover::Started) | Some(Handover::Ended(DragOutcome::Finished(_) | DragOutcome::Cancelled)) => {
                let announced = d.announced;
                self.finish_with(false, announced, tree, layout, renderer, clipboard, shell, viewport);
            }
            Some(Handover::Ended(DragOutcome::Unavailable)) | None => {
                d.handing = Handing::Refused;
                let (announced, key, at) = (d.announced, d.source.clone(), d.at);
                d.announced = true;
                if !announced && let Some(f) = &self.on_drag {
                    shell.publish(f(Some(key)));
                }
                self.hover(tree, layout, renderer, at);
                shell.request_redraw();
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn finish(
        &mut self,
        drop: bool,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        // `on_drag(None)` only after an `on_drag(Some(..))`
        let announced = tree.state.downcast_ref::<AreaState<K>>().drag.as_ref().is_some_and(|d| d.announced);
        self.finish_with(drop, announced, tree, layout, renderer, clipboard, shell, viewport);
    }

    /// End the in-app drag: a drop on the target under the pointer when
    /// `drop`, `on_drag(None)` when `notify` (not after a drag that never
    /// announced itself: one handed to the system as it began).
    #[allow(clippy::too_many_arguments)]
    fn finish_with(
        &mut self,
        drop: bool,
        notify: bool,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<AreaState<K>>();
        let copy = state.modifiers.control();
        if let Some(d) = state.drag.take()
            && drop
            && let Some((target, true)) = d.over
            && let Some(f) = &self.on_drop
        {
            shell.publish(f(Dropped { source: d.source, target, copy }));
        }
        self.operate_content(tree, layout, renderer, &mut MarkTargets::<K> { over: None });
        // the press that began the drag never got its release: let pressed
        // buttons go, away from any of them
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            &Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
            layout.children().next().expect("content"),
            mouse::Cursor::Unavailable,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        if notify && let Some(f) = &self.on_drag {
            shell.publish(f(None));
        }
        shell.request_redraw();
        shell.capture_event();
    }
}

impl<'a, K: DragKey, Message: 'a> Widget<Message, Theme, Renderer> for DragArea<'a, K, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<AreaState<K>>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(AreaState::<K>::default())
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }
    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }
    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let child = self.content.as_widget_mut().layout(&mut tree.children[0], renderer, limits);
        layout::Node::with_children(child.size(), vec![child])
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        operation.traverse(&mut |op| self.operate_content(tree, layout, renderer, op));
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
        if let Event::Keyboard(keyboard::Event::ModifiersChanged(m)) = event {
            let state = tree.state.downcast_mut::<AreaState<K>>();
            state.modifiers = *m;
            // Ctrl changes what a hovering system drag asks for
            if state.system.is_some() {
                state.system = None;
                self.system_sync(tree, layout, renderer, shell);
            }
        }
        if let Event::Window(window::Event::RedrawRequested(_)) = event {
            if self.on_drop_files.is_some() {
                self.system_sync(tree, layout, renderer, shell);
            }
            self.settle_handover(tree, layout, renderer, clipboard, shell, viewport);
        }
        if tree.state.downcast_ref::<AreaState<K>>().drag.is_some() {
            match event {
                Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                    if let Some(p) = cursor.position() {
                        self.hover(tree, layout, renderer, p);
                        let carries = tree
                            .state
                            .downcast_ref::<AreaState<K>>()
                            .drag
                            .as_ref()
                            .is_some_and(|d| !d.files.is_empty());
                        if left_window(layout.bounds(), p, carries) {
                            // the system takes it from here (once it confirms)
                            self.hand_over(tree);
                        }
                    }
                    shell.request_redraw();
                    shell.capture_event();
                    return;
                }
                Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                    if let Some(p) = cursor.position() {
                        self.hover(tree, layout, renderer, p);
                    }
                    self.finish(true, tree, layout, renderer, clipboard, shell, viewport);
                    return;
                }
                Event::Keyboard(keyboard::Event::KeyPressed { key: keyboard::Key::Named(Named::Escape), .. }) => {
                    // the Esc that cancels a drag reaches no shortcut
                    crate::shortcuts::spend();
                    self.finish(false, tree, layout, renderer, clipboard, shell, viewport);
                    return;
                }
                Event::Mouse(_) => {
                    shell.capture_event();
                    return;
                }
                _ => {}
            }
        }
        let dragging = tree.state.downcast_ref::<AreaState<K>>().drag.is_some();
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout.children().next().expect("content"),
            // while dragging nothing under the pointer is hovered
            if dragging { mouse::Cursor::Unavailable } else { cursor },
            renderer,
            clipboard,
            shell,
            viewport,
        );
        if dragging {
            return;
        }
        match event {
            // a press is noted even when a button under it took it
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let found = cursor.position().and_then(|at| {
                    let mut find = FindSource::<K> { at, walk: Walk::default(), found: None };
                    self.operate_content(tree, layout, renderer, &mut find);
                    find.found.map(|(k, p, files)| (at, k, p, files))
                });
                tree.state.downcast_mut::<AreaState<K>>().press = found;
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let state = tree.state.downcast_mut::<AreaState<K>>();
                let Some(p) = cursor.position() else { return };
                if let Some((origin, key, preview, files)) = state.press.take() {
                    if !far(origin, p) {
                        state.press = Some((origin, key, preview, files));
                        return;
                    }
                    let carries = !files.is_empty();
                    state.drag = Some(Active {
                        source: key.clone(),
                        preview,
                        files,
                        at: p,
                        over: None,
                        announced: false,
                        handing: Handing::No,
                    });
                    // an area that takes system drops sends a files drag to the
                    // system at once: the drop comes back through one path. The
                    // in-app drag goes on until the compositor confirms (a
                    // redraw settles it), and stays if the system cannot take it
                    if carries && self.on_drop_files.is_some() {
                        self.hand_over(tree);
                    }
                    let state = tree.state.downcast_mut::<AreaState<K>>();
                    if state.drag.as_ref().is_some_and(|d| d.handing == Handing::Pending) {
                        shell.request_redraw();
                        return;
                    }
                    if let Some(d) = state.drag.as_mut() {
                        d.announced = true;
                    }
                    if let Some(f) = &self.on_drag {
                        shell.publish(f(Some(key)));
                    }
                    self.hover(tree, layout, renderer, p);
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                tree.state.downcast_mut::<AreaState<K>>().press = None;
            }
            _ => {}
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
        // while dragging nothing under the pointer is hovered: the target's
        // drop look is the only answer
        let dragging = tree.state.downcast_ref::<AreaState<K>>().drag.is_some();
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout.children().next().expect("content"),
            if dragging { mouse::Cursor::Unavailable } else { cursor },
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let state = tree.state.downcast_ref::<AreaState<K>>();
        if let Some(d) = &state.drag {
            return match d.over {
                Some((_, false)) => mouse::Interaction::NoDrop,
                Some((_, true)) if state.modifiers.control() => mouse::Interaction::Copy,
                _ => mouse::Interaction::Grabbing,
            };
        }
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout.children().next().expect("content"),
            cursor,
            viewport,
            renderer,
        )
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        let Tree { state, children, .. } = tree;
        let state = state.downcast_mut::<AreaState<K>>();
        let preview = match &state.drag {
            Some(d) => {
                let element = chip(&d.preview);
                let at = d.at + translation;
                let tree = match &mut state.chip {
                    Some(t) => {
                        t.diff(&element);
                        t
                    }
                    slot => slot.insert(Tree::new(&element)),
                };
                Some(overlay::Element::new(Box::new(PreviewChip { element, tree, at })))
            }
            None => {
                state.chip = None;
                None
            }
        };
        let inner = self.content.as_widget_mut().overlay(
            &mut children[0],
            layout.children().next().expect("content"),
            renderer,
            viewport,
            translation,
        );
        match (inner, preview) {
            (Some(a), Some(b)) => Some(overlay::Group::with_children(vec![a, b]).overlay()),
            (a, b) => a.or(b),
        }
    }
}

impl<'a, K: DragKey, Message: 'a> From<DragArea<'a, K, Message>> for Element<'a, Message> {
    fn from(a: DragArea<'a, K, Message>) -> Self {
        Element::new(a)
    }
}

/// The chip that follows the pointer.
struct PreviewChip<'a, 'b, Message> {
    element: Element<'a, Message>,
    tree: &'b mut Tree,
    at: Point,
}

/// The chip's content: the source's icon and label, a count from 2.
fn chip<'a, Message: 'a>(p: &Preview) -> Element<'a, Message> {
    let t = theme::tokens();
    let s = &t.size;
    let mut line = row![].spacing(s.space_s).align_y(Alignment::Center);
    if let Some(i) = &p.icon {
        line = line.push(icon(i).class(TextClass::Secondary));
    }
    line = line.push(container(ellipsis(p.label.clone()).style(Type::Body)).max_width(s.panel_sm / 2.0));
    if p.count > 1 {
        line = line.push(badge_count(p.count));
    }
    container(line).padding(Padding::from([s.space_xs, s.space_s])).class(Container::Lifted).into()
}

impl<'a, 'b, Message> Overlay<Message, Theme, Renderer> for PreviewChip<'a, 'b, Message> {
    fn layout(&mut self, renderer: &Renderer, bounds: Size) -> layout::Node {
        let node = self.element.as_widget_mut().layout(self.tree, renderer, &layout::Limits::new(Size::ZERO, bounds));
        let size = node.size();
        // below and to the right of the pointer, so the target stays visible
        let off = theme::tokens().size.space_s;
        let x = (self.at.x + off).min(bounds.width - size.width).max(0.0);
        let y = (self.at.y + off).min(bounds.height - size.height).max(0.0);
        node.move_to(Point::new(x, y))
    }

    fn draw(
        &self,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        self.element.as_widget().draw(self.tree, renderer, theme, style, layout, cursor, &layout.bounds());
    }
}

// ---------------------------------------------------------------------------
// Reorderable list
// ---------------------------------------------------------------------------

/// Move `items[from]` so it ends at index `to` (what [`Reorderable::on_reorder`] reports).
pub fn move_item<T>(items: &mut Vec<T>, from: usize, to: usize) {
    if from < items.len() && to < items.len() && from != to {
        let item = items.remove(from);
        items.insert(to, item);
    }
}

/// A list whose rows move. Build with [`reorderable`].
pub struct Reorderable<'a, Message> {
    rows: Vec<Element<'a, Message>>,
    on_reorder: Option<Box<dyn Fn(usize, usize) -> Message + 'a>>,
    spacing: f32,
}

/// A column of `rows` that can be put in another order by dragging, or with
/// Alt+Up and Alt+Down.
pub fn reorderable<'a, Message>(rows: impl IntoIterator<Item = Element<'a, Message>>) -> Reorderable<'a, Message> {
    Reorderable { rows: rows.into_iter().collect(), on_reorder: None, spacing: 0.0 }
}

impl<'a, Message> Reorderable<'a, Message> {
    /// A row moved: `(from, to)`, the index it ends at. Without it nothing moves.
    pub fn on_reorder(mut self, f: impl Fn(usize, usize) -> Message + 'a) -> Self {
        self.on_reorder = Some(Box::new(f));
        self
    }
    /// The gap between rows.
    pub fn spacing(mut self, px: f32) -> Self {
        self.spacing = px;
        self
    }
}

/// Where a row dropped at height `y` lands, as an insertion slot (0 = before
/// the first row, `n` = after the last): rows whose middle is above `y` come before it.
fn slot_at(rows: &[Rectangle], y: f32) -> usize {
    rows.iter().filter(|r| r.center_y() < y).count()
}

/// The final index of a row moved from `from` into `slot`, or `None` when it
/// lands where it was.
pub fn landing(from: usize, slot: usize) -> Option<usize> {
    if slot == from || slot == from + 1 {
        None
    } else if slot > from {
        Some(slot - 1)
    } else {
        Some(slot)
    }
}

/// How far row `i` moves (by `step`, a row and a gap) while row `from` is
/// lifted over insertion `slot`: the rows it passes make room.
fn shift(i: usize, from: usize, slot: usize, step: f32) -> f32 {
    match landing(from, slot) {
        Some(to) if to > from && i > from && i <= to => -step,
        Some(to) if to < from && i >= to && i < from => step,
        _ => 0.0,
    }
}

#[derive(Debug, Clone, Copy)]
struct ListDrag {
    from: usize,
    /// The pointer's height inside the row when it was lifted.
    grab: f32,
    at: Point,
    slot: usize,
}

#[derive(Debug, Default)]
struct ListState {
    press: Option<(usize, Point)>,
    drag: Option<ListDrag>,
}

impl<'a, Message> Reorderable<'a, Message> {
    fn bounds(layout: Layout<'_>) -> Vec<Rectangle> {
        layout.children().map(|l| l.bounds()).collect()
    }

    /// The row holding keyboard focus, and the focusable's index inside it.
    fn focused_row(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer) -> Option<(usize, usize)> {
        self.rows
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
            .enumerate()
            .find_map(|(i, ((r, t), l))| roving::survey(r, t, l, renderer).focused.map(|f| (i, f)))
    }
}

impl<'a, Message: 'a> Widget<Message, Theme, Renderer> for Reorderable<'a, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<ListState>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(ListState::default())
    }
    fn children(&self) -> Vec<Tree> {
        self.rows.iter().map(Tree::new).collect()
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.rows);
    }
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let width = limits.width(Length::Fill).max().width;
        let row_limits = layout::Limits::new(Size::new(width, 0.0), Size::new(width, f32::INFINITY));
        let mut y = 0.0;
        let mut nodes = Vec::with_capacity(self.rows.len());
        for (r, t) in self.rows.iter_mut().zip(&mut tree.children) {
            let n = r.as_widget_mut().layout(t, renderer, &row_limits).move_to(Point::new(0.0, y));
            y += n.size().height + self.spacing;
            nodes.push(n);
        }
        let height = (y - self.spacing).max(0.0);
        layout::Node::with_children(Size::new(width, height), nodes)
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        operation.container(None, layout.bounds());
        operation.traverse(&mut |op| {
            for ((r, t), l) in self.rows.iter_mut().zip(&mut tree.children).zip(layout.children()) {
                r.as_widget_mut().operate(t, l, renderer, op);
            }
        });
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
        let rows = Self::bounds(layout);
        let release_all =
            |this: &mut Self, tree: &mut Tree, shell: &mut Shell<'_, Message>, clipboard: &mut dyn Clipboard| {
                // let the press that began the drag go, away from every button
                for ((r, t), l) in this.rows.iter_mut().zip(&mut tree.children).zip(layout.children()) {
                    r.as_widget_mut().update(
                        t,
                        &Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
                        l,
                        mouse::Cursor::Unavailable,
                        renderer,
                        clipboard,
                        shell,
                        viewport,
                    );
                }
            };
        if let Some(d) = tree.state.downcast_ref::<ListState>().drag {
            match event {
                Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                    if let Some(p) = cursor.position() {
                        let state = tree.state.downcast_mut::<ListState>();
                        state.drag = Some(ListDrag { at: p, slot: slot_at(&rows, p.y), ..d });
                    }
                    shell.request_redraw();
                    shell.capture_event();
                    return;
                }
                Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                    let slot = cursor.position().map_or(d.slot, |p| slot_at(&rows, p.y));
                    tree.state.downcast_mut::<ListState>().drag = None;
                    if let (Some(to), Some(f)) = (landing(d.from, slot), &self.on_reorder) {
                        shell.publish(f(d.from, to));
                    }
                    release_all(self, tree, shell, clipboard);
                    shell.request_redraw();
                    shell.capture_event();
                    return;
                }
                Event::Keyboard(keyboard::Event::KeyPressed { key: keyboard::Key::Named(Named::Escape), .. }) => {
                    tree.state.downcast_mut::<ListState>().drag = None;
                    release_all(self, tree, shell, clipboard);
                    shell.request_redraw();
                    shell.capture_event();
                    return;
                }
                Event::Mouse(_) => {
                    shell.capture_event();
                    return;
                }
                _ => {}
            }
        }
        // while a row is lifted the others get no pointer (no hover look)
        let dragging = tree.state.downcast_ref::<ListState>().drag.is_some();
        let inner = if dragging { mouse::Cursor::Unavailable } else { cursor };
        for ((r, t), l) in self.rows.iter_mut().zip(&mut tree.children).zip(layout.children()) {
            r.as_widget_mut().update(t, event, l, inner, renderer, clipboard, shell, viewport);
        }
        if self.on_reorder.is_none() || dragging {
            return;
        }
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let press = cursor.position().and_then(|p| rows.iter().position(|r| r.contains(p)).map(|i| (i, p)));
                tree.state.downcast_mut::<ListState>().press = press;
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let state = tree.state.downcast_mut::<ListState>();
                if let (Some((i, origin)), Some(p)) = (state.press, cursor.position())
                    && far(origin, p)
                {
                    state.press = None;
                    state.drag =
                        Some(ListDrag { from: i, grab: origin.y - rows[i].y, at: p, slot: slot_at(&rows, p.y) });
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                tree.state.downcast_mut::<ListState>().press = None;
            }
            Event::Keyboard(keyboard::Event::KeyPressed { key: keyboard::Key::Named(k), modifiers, .. })
                if modifiers.alt() && matches!(k, Named::ArrowUp | Named::ArrowDown) && !shell.is_event_captured() =>
            {
                let Some((from, inner)) = self.focused_row(tree, layout, renderer) else { return };
                let to = match k {
                    Named::ArrowUp => from.checked_sub(1),
                    _ => (from + 1 < self.rows.len()).then_some(from + 1),
                };
                if let Some(to) = to {
                    if let Some(f) = &self.on_reorder {
                        shell.publish(f(from, to));
                    }
                    // focus follows the row: unfocus here, focus the same control there
                    let ls: Vec<Layout<'_>> = layout.children().collect();
                    roving::focus_nth(&mut self.rows[from], &mut tree.children[from], ls[from], renderer, usize::MAX);
                    roving::focus_nth(&mut self.rows[to], &mut tree.children[to], ls[to], renderer, inner);
                    shell.request_redraw();
                }
                shell.capture_event();
            }
            _ => {}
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
        let drag = tree.state.downcast_ref::<ListState>().drag;
        // the lifted row is drawn in the overlay; the rows between its place
        // and where it lands move over to open the gap it will drop into
        let step = drag.and_then(|d| layout.children().nth(d.from)).map_or(0.0, |l| l.bounds().height + self.spacing);
        let cursor = if drag.is_some() { mouse::Cursor::Unavailable } else { cursor };
        for (i, ((r, t), l)) in self.rows.iter().zip(&tree.children).zip(layout.children()).enumerate() {
            let dy = drag.map_or(0.0, |d| shift(i, d.from, d.slot, step));
            if drag.is_some_and(|d| d.from == i) || !(l.bounds() + Vector::new(0.0, dy)).intersects(viewport) {
                continue;
            }
            if dy == 0.0 {
                r.as_widget().draw(t, renderer, theme, style, l, cursor, viewport);
            } else {
                renderer.with_translation(Vector::new(0.0, dy), |renderer| {
                    r.as_widget().draw(t, renderer, theme, style, l, cursor, viewport);
                });
            }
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
        if tree.state.downcast_ref::<ListState>().drag.is_some() {
            return mouse::Interaction::Grabbing;
        }
        self.rows
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .map(|((r, t), l)| r.as_widget().mouse_interaction(t, l, cursor, viewport, renderer))
            .max()
            .unwrap_or_default()
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        let Some(d) = tree.state.downcast_ref::<ListState>().drag else {
            return overlay::from_children(&mut self.rows, tree, layout, renderer, viewport, translation);
        };
        let row = layout.children().nth(d.from)?.bounds();
        let at = Point::new(row.x, d.at.y - d.grab) + translation;
        let element = self.rows.get_mut(d.from)?;
        let state = tree.children.get_mut(d.from)?;
        Some(overlay::Element::new(Box::new(LiftedRow { element, tree: state, width: row.width, at })))
    }
}

impl<'a, Message: 'a> From<Reorderable<'a, Message>> for Element<'a, Message> {
    fn from(r: Reorderable<'a, Message>) -> Self {
        Element::new(r)
    }
}

/// The row being moved, drawn lifted under the pointer.
struct LiftedRow<'a, 'b, Message> {
    element: &'b mut Element<'a, Message>,
    tree: &'b mut Tree,
    width: f32,
    at: Point,
}

impl<'a, 'b, Message> Overlay<Message, Theme, Renderer> for LiftedRow<'a, 'b, Message> {
    fn layout(&mut self, renderer: &Renderer, _bounds: Size) -> layout::Node {
        let limits = layout::Limits::new(Size::new(self.width, 0.0), Size::new(self.width, f32::INFINITY));
        let child = self.element.as_widget_mut().layout(self.tree, renderer, &limits);
        layout::Node::with_children(child.size(), vec![child]).move_to(self.at)
    }

    fn draw(
        &self,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        let bounds = layout.bounds();
        draw_surface(renderer, theme, &Container::Lifted, bounds);
        if let Some(child) = layout.children().next() {
            self.element.as_widget().draw(self.tree, renderer, theme, style, child, cursor, &bounds);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_land_where_the_line_is() {
        assert_eq!(landing(0, 0), None);
        assert_eq!(landing(0, 1), None, "just below itself: no move");
        assert_eq!(landing(0, 3), Some(2), "below the third row: third place");
        assert_eq!(landing(3, 0), Some(0));
        assert_eq!(landing(3, 4), None);
        let mut v = vec!['a', 'b', 'c', 'd'];
        move_item(&mut v, 0, 2);
        assert_eq!(v, ['b', 'c', 'a', 'd']);
        move_item(&mut v, 3, 0);
        assert_eq!(v, ['d', 'b', 'c', 'a']);
    }

    #[test]
    fn passed_rows_make_room() {
        // row 0 lifted over slot 3 (lands third): rows 1 and 2 move up
        let moved: Vec<f32> = (0..4).map(|i| shift(i, 0, 3, 36.0)).collect();
        assert_eq!(moved, [0.0, -36.0, -36.0, 0.0]);
        // row 3 lifted over slot 1: rows 1 and 2 move down
        let moved: Vec<f32> = (0..4).map(|i| shift(i, 3, 1, 36.0)).collect();
        assert_eq!(moved, [0.0, 36.0, 36.0, 0.0]);
        assert!((0..4).all(|i| shift(i, 2, 3, 36.0) == 0.0), "over its own place: nothing moves");
    }

    #[test]
    fn a_file_drag_leaves_the_window_only_outside_the_area_while_carrying_files() {
        let area = Rectangle { x: 0.0, y: 0.0, width: 800.0, height: 600.0 };
        assert!(!left_window(area, Point::new(10.0, 10.0), true), "inside: stays an in-app drag");
        assert!(left_window(area, Point::new(-5.0, 10.0), true), "left of the window");
        assert!(left_window(area, Point::new(10.0, 650.0), true), "below the window");
        assert!(!left_window(area, Point::new(-5.0, 10.0), false), "no files: never handed over");
    }

    /// The operation protocol as a scrollable runs it: `scrollable` announces
    /// its translation, `traverse` applies it to what is inside.
    fn run_scrolled<K: DragKey>(
        find: &mut FindTarget<K>,
        translation: Vector,
        inner: &mut [(Rectangle, TargetState<K>)],
    ) {
        let outer = Rectangle { x: 0.0, y: 0.0, width: 300.0, height: 200.0 };
        find.scrollable(None, outer, outer, translation, &mut Scroll);
        find.traverse(&mut |op| {
            for (b, st) in inner.iter_mut() {
                op.custom(None, *b, st as &mut dyn Any);
            }
        });
    }

    struct Scroll;
    impl Scrollable for Scroll {
        fn snap_to(&mut self, _: iced::widget::scrollable::RelativeOffset<Option<f32>>) {}
        fn scroll_to(&mut self, _: iced::widget::scrollable::AbsoluteOffset<Option<f32>>) {}
        fn scroll_by(&mut self, _: iced::widget::scrollable::AbsoluteOffset, _: Rectangle, _: Rectangle) {}
    }

    fn target(key: &'static str, y: f32, accept: bool) -> (Rectangle, TargetState<&'static str>) {
        (Rectangle { x: 0.0, y, width: 300.0, height: 40.0 }, TargetState { key, accept, radius: 4.0, hovered: false })
    }

    #[test]
    fn the_hit_test_adds_the_scroll_offset() {
        // rows at 0, 40, 80 … inside a list scrolled down by 100px: the row
        // drawn at y=10 is the third one (its unscrolled bounds start at 80)
        let mut rows =
            vec![target("a", 0.0, true), target("b", 40.0, true), target("c", 80.0, true), target("d", 120.0, false)];
        let mut find = FindTarget::<&str>::at(Point::new(10.0, 10.0), None);
        run_scrolled(&mut find, Vector::new(0.0, 100.0), &mut rows);
        assert_eq!(find.found, Some(("c", true)));
        assert_eq!(find.accepting(), Some("c"));
        // the same point unscrolled is the first row
        let mut find = FindTarget::<&str>::at(Point::new(10.0, 10.0), None);
        run_scrolled(&mut find, Vector::ZERO, &mut rows);
        assert_eq!(find.found, Some(("a", true)));
        // a target that does not accept is found but not accepting
        let mut find = FindTarget::<&str>::at(Point::new(10.0, 25.0), None);
        run_scrolled(&mut find, Vector::new(0.0, 100.0), &mut rows);
        assert_eq!(find.found, Some(("d", false)));
        assert_eq!(find.accepting(), None);
        // an in-app drag never lands on its own source
        let mut find = FindTarget::at(Point::new(10.0, 10.0), Some("a"));
        run_scrolled(&mut find, Vector::ZERO, &mut rows);
        assert_eq!(find.found, Some(("a", false)));
        // outside every row: nothing
        let mut find = FindTarget::<&str>::at(Point::new(10.0, 190.0), None);
        run_scrolled(&mut find, Vector::ZERO, &mut rows);
        assert_eq!(find.found, None);
    }

    #[test]
    fn an_area_built_in_a_view_knows_its_window_and_wants_the_worker() {
        let id = window::Id::unique();
        let other = window::Id::unique();
        let make = || drag_area::<&'static str, ()>(iced::widget::text("x"));
        let a = crate::app::with_current_window(Some(id), make);
        assert_eq!(a.window, Some(id), "the runtime's window");
        assert_eq!(a.window(None).window, Some(id), "None keeps what it knows");
        let a = crate::app::with_current_window(Some(id), make);
        assert_eq!(a.window(Some(other)).window, Some(other), "said outright: that one");
        assert_eq!(make().window, None, "outside a view: unknown");
        // taking system drops means the worker must be up before the window maps
        let _ = make().on_drop_files(|_| ());
        assert!(transfer::in_use());
    }

    #[test]
    fn slots_follow_row_middles() {
        let rows: Vec<Rectangle> =
            (0..3).map(|i| Rectangle { x: 0.0, y: i as f32 * 32.0, width: 100.0, height: 32.0 }).collect();
        assert_eq!(slot_at(&rows, 5.0), 0);
        assert_eq!(slot_at(&rows, 20.0), 1);
        assert_eq!(slot_at(&rows, 90.0), 3);
    }
}
