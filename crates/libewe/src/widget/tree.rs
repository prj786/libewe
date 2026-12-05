//! Tree view: expandable rows (folders in a sidebar, an outline). No card of
//! its own; every row is a List row (`ListRow` card: `secondary` radius,
//! `surface-hover`, `accent-subtle` when selected, the ring inside the edge,
//! a 16px `text-secondary` lead icon that turns `accent-text` when selected),
//! dense by default like the FilePicker's places.
//!
//! ```ignore
//! use ewe::widget::{tree, tree_node};
//! tree([
//!     tree_node(Place::Home, "Home").icon("house").expanded(self.open(Place::Home)).children([
//!         tree_node(Place::Docs, "Documents").icon("folder").lazy().expanded(self.open(Place::Docs)),
//!         tree_node(Place::Music, "Music").icon("folder"),
//!     ]),
//! ])
//! .selected(Some(self.place))
//! .on_select(Msg::Go)                       // click, Enter, Space
//! .on_toggle(|place, open| Msg::Open(place, open))   // the chevron, Left/Right
//! ```
//!
//! - **Indent:** each level moves `icon-md` + `space-xs`, so a child's
//!   chevron sits under its parent's icon.
//! - **Lazy children:** [`TreeNode::lazy`] marks a node whose children are
//!   not known yet: it gets a chevron, and while it is expanded without
//!   children (or [`TreeNode::loading`]) a "Loading…" row with a small
//!   Spinner stands in for them. Load them when `on_toggle(key, true)`
//!   arrives. A node with an empty list of children has no chevron.
//! - **Keyboard:** rows are Tab stops in a `focus::group`: Up/Down/Home/End
//!   move between visible rows; Right expands a closed node, or moves to its
//!   first child; Left collapses an open node, or moves to its parent;
//!   Enter or Space selects. Selection does not follow the arrows (a sidebar
//!   would load a folder per key press); the app may select on Enter.
//! - The chevron turns over `durBase` (Reduce motion: at once).

use std::f32::consts::FRAC_PI_2;

use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer;
use iced::advanced::widget::{Operation, Tree as WidgetTree};
use iced::advanced::{Clipboard, Shell, Widget, overlay};
use iced::keyboard::{self, key::Named};
use iced::widget::canvas::{LineCap, LineJoin, Path, Stroke};
use iced::widget::{Column, Row, button as iced_button, container, space};
use iced::{Alignment, Event, Length, Padding, Point, Rectangle, Size, Vector, mouse};

use crate::focus::{self, Ring, focusable};
use crate::icon::icon;
use crate::motion::{self, Speed};
use crate::theme::{self, Button as BtnClass, Text as TextClass, Theme, color};
use crate::typography::{Type, caption};
use crate::widget::ellipsis::ellipsis;
use crate::widget::list::Density;
use crate::widget::roving;
use crate::widget::size::IconSize;
use crate::widget::spinner::spinner;
use crate::{Element, Renderer};

/// One node of a tree. Build with [`tree_node`].
pub struct TreeNode<'a, K> {
    key: K,
    label: String,
    icon: Option<&'a str>,
    children: Option<Vec<TreeNode<'a, K>>>,
    expanded: bool,
    loading: bool,
    disabled: bool,
    trailing: Option<String>,
}

/// A node: a leaf until it gets [`children`](TreeNode::children) or is
/// marked [`lazy`](TreeNode::lazy).
pub fn tree_node<'a, K>(key: K, label: impl Into<String>) -> TreeNode<'a, K> {
    TreeNode {
        key,
        label: label.into(),
        icon: None,
        children: Some(Vec::new()),
        expanded: false,
        loading: false,
        disabled: false,
        trailing: None,
    }
}

impl<'a, K> TreeNode<'a, K> {
    /// A 16px Lucide icon before the label.
    pub fn icon(mut self, name: &'a str) -> Self {
        self.icon = Some(name);
        self
    }
    /// The node's children (an empty list: a leaf).
    pub fn children(mut self, children: impl IntoIterator<Item = TreeNode<'a, K>>) -> Self {
        self.children = Some(children.into_iter().collect());
        self
    }
    /// Children not known yet: a chevron, and a loading row while expanded.
    pub fn lazy(mut self) -> Self {
        self.children = None;
        self
    }
    /// Open: its children show below it.
    pub fn expanded(mut self, expanded: bool) -> Self {
        self.expanded = expanded;
        self
    }
    /// Its children are being (re)loaded: the loading row shows instead.
    pub fn loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self
    }
    /// Shown in `text-disabled`; cannot be selected (it can still be opened).
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    /// A value at the right, `caption` `text-muted` (a count, a size).
    pub fn trailing_value(mut self, value: impl Into<String>) -> Self {
        self.trailing = Some(value.into());
        self
    }

    fn expandable(&self) -> bool {
        self.children.as_ref().is_none_or(|c| !c.is_empty())
    }
}

/// A tree view. Build with [`tree`].
pub struct TreeView<'a, K, Message> {
    roots: Vec<TreeNode<'a, K>>,
    selected: Option<K>,
    on_select: Option<Box<dyn Fn(K) -> Message + 'a>>,
    on_toggle: Option<Box<dyn Fn(K, bool) -> Message + 'a>>,
    density: Density,
}

/// A tree of `roots`.
pub fn tree<'a, K, Message>(roots: impl IntoIterator<Item = TreeNode<'a, K>>) -> TreeView<'a, K, Message> {
    TreeView {
        roots: roots.into_iter().collect(),
        selected: None,
        on_select: None,
        on_toggle: None,
        density: Density::Dense,
    }
}

impl<'a, K, Message> TreeView<'a, K, Message> {
    /// The selected node (`accent-subtle`).
    pub fn selected(mut self, key: Option<K>) -> Self {
        self.selected = key;
        self
    }
    /// The node picked (click, Enter, Space). Without it no row is a Tab stop.
    pub fn on_select(mut self, f: impl Fn(K) -> Message + 'a) -> Self {
        self.on_select = Some(Box::new(f));
        self
    }
    /// A node opened (`true`) or closed: the chevron, Right and Left.
    pub fn on_toggle(mut self, f: impl Fn(K, bool) -> Message + 'a) -> Self {
        self.on_toggle = Some(Box::new(f));
        self
    }
    /// Row height: `Dense` (28, the default), `Default` (32) or `Tall` (48).
    pub fn density(mut self, density: Density) -> Self {
        self.density = density;
        self
    }
}

/// The keyboard facts of one focusable row, by focus order.
struct RowKeys<Message> {
    parent: Option<usize>,
    first_child: Option<usize>,
    expandable: bool,
    expanded: bool,
    open: Option<Message>,
    close: Option<Message>,
}

struct Build<'a, 'b, K, Message> {
    rows: Vec<Element<'a, Message>>,
    keys: Vec<RowKeys<Message>>,
    view: &'b TreeView<'a, K, Message>,
}

/// One level's indent: `icon-md` + `space-xs`.
pub fn indent() -> f32 {
    let t = theme::tokens();
    t.size.icon_md + t.size.space_xs
}

fn metrics(density: Density) -> (f32, f32) {
    let t = theme::tokens();
    let s = &t.size;
    match density {
        Density::Dense => (s.control_md, s.space_xxs),
        Density::Default => (s.control_lg, s.space_xs),
        Density::Tall => (s.control_2xl, s.space_xs),
    }
}

/// Lucide's `chevron-down`, turned to point right while `open` is 0.
fn chevron<'a, Message: 'a>(open: bool) -> Element<'a, Message> {
    let side = theme::tokens().size.icon_md;
    motion::tweened(if open { 1.0 } else { 0.0 }, Speed::Move, move |frame, th: &Theme, open| {
        let k = side / 24.0;
        let c = frame.center();
        frame.translate(Vector::new(c.x, c.y));
        frame.rotate((open - 1.0) * FRAC_PI_2);
        frame.translate(Vector::new(-c.x, -c.y));
        let path = Path::new(|b| {
            b.move_to(Point::new(6.0 * k, 9.0 * k));
            b.line_to(Point::new(12.0 * k, 15.0 * k));
            b.line_to(Point::new(18.0 * k, 9.0 * k));
        });
        frame.stroke(
            &path,
            Stroke {
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Stroke::default().with_width(2.0 * k).with_color(color(th.colors().text_secondary))
            },
        );
    })
    .square(side)
    .into()
}

impl<'a, K: Clone + PartialEq + 'a, Message: Clone + 'a> Build<'a, '_, K, Message> {
    fn line(&self, depth: usize) -> Row<'a, Message, Theme, Renderer> {
        let (min_h, pad_y) = metrics(self.view.density);
        // iced has no min-height: a strut of no width sets it. Leave its width
        // Shrink: Row::push drops children with a Fixed(0) side (iced 0.14.2)
        let mut line = Row::new().align_y(Alignment::Center).push(space().height(min_h - 2.0 * pad_y));
        if depth > 0 {
            line = line.push(space().width(depth as f32 * indent()));
        }
        line
    }

    fn padding(&self) -> Padding {
        let (_, pad_y) = metrics(self.view.density);
        Padding::from([pad_y, theme::tokens().size.space_xs])
    }

    fn walk(&mut self, nodes: Vec<TreeNode<'a, K>>, depth: usize, parent: Option<usize>) {
        let t = theme::tokens();
        let s = &t.size;
        for node in nodes {
            let expandable = node.expandable();
            let selected = self.view.selected.as_ref() == Some(&node.key);
            let select = if node.disabled { None } else { self.view.on_select.as_ref().map(|f| f(node.key.clone())) };
            let focus_index = select.as_ref().map(|_| self.keys.len());
            if focus_index.is_some() {
                let view = self.view;
                let toggle = |open| view.on_toggle.as_ref().map(|f| f(node.key.clone(), open));
                let (open, close) = (toggle(true), toggle(false));
                self.keys.push(RowKeys { parent, first_child: None, expandable, expanded: node.expanded, open, close });
            }

            let muted = |c: TextClass| if node.disabled { TextClass::Disabled } else { c };
            let mut line = self.line(depth);
            let chevron: Element<'a, Message> = if expandable {
                let msg = self.view.on_toggle.as_ref().map(|f| f(node.key.clone(), !node.expanded));
                iced_button(chevron(node.expanded)).padding(0).class(BtnClass::Plain).on_press_maybe(msg).into()
            } else {
                space().width(s.icon_md).height(s.icon_md).into()
            };
            line = line.push(chevron).push(space().width(s.space_xs));
            if let Some(name) = node.icon {
                let tone = if selected { TextClass::Accent } else { TextClass::Secondary };
                line = line.push(icon(name).class(muted(tone))).push(space().width(s.space_s));
            }
            line = line.push(
                ellipsis(node.label.clone()).style(Type::Body).class(muted(TextClass::Primary)).width(Length::Fill),
            );
            if let Some(v) = &node.trailing {
                line = line.push(space().width(s.space_s)).push(caption(v.clone()).class(TextClass::Muted));
            }
            let clickable = select.is_some();
            let row = iced_button(line)
                .padding(self.padding())
                .width(Length::Fill)
                .class(if clickable || selected { BtnClass::Row { selected } } else { BtnClass::Plain })
                .on_press_maybe(select.clone());
            self.rows
                .push(focusable(row).on_activate_maybe(select).ring(Ring::Inside).radius(t.shape.secondary).into());

            if node.expanded && expandable {
                match node.children {
                    Some(children) if !node.loading => {
                        let before = self.keys.len();
                        self.walk(children, depth + 1, focus_index.or(parent));
                        if let Some(i) = focus_index
                            && self.keys.len() > before
                        {
                            self.keys[i].first_child = Some(before);
                        }
                    }
                    _ => self.rows.push(self.loading_row(depth + 1)),
                }
            }
        }
    }

    fn loading_row(&self, depth: usize) -> Element<'a, Message> {
        let s = &theme::tokens().size;
        let line = self
            .line(depth)
            .push(spinner().size(IconSize::Sm))
            .push(space().width(s.space_s))
            .push(caption(crate::tr!("libewe-loading")).class(TextClass::Muted));
        container(line).padding(self.padding()).width(Length::Fill).into()
    }
}

impl<'a, K: Clone + PartialEq + 'a, Message: Clone + 'a> From<TreeView<'a, K, Message>> for Element<'a, Message> {
    fn from(mut view: TreeView<'a, K, Message>) -> Self {
        let roots = std::mem::take(&mut view.roots);
        let mut build = Build { rows: Vec::new(), keys: Vec::new(), view: &view };
        build.walk(roots, 0, None);
        let Build { rows, keys, .. } = build;
        let content = focus::group(Column::with_children(rows).width(Length::Fill)).axis(focus::Axis::Vertical);
        Element::new(TreeKeys { content: content.into(), keys })
    }
}

// ---------------------------------------------------------------------------
// Left and Right
// ---------------------------------------------------------------------------

struct TreeKeys<'a, Message> {
    content: Element<'a, Message>,
    keys: Vec<RowKeys<Message>>,
}

impl<'a, Message: Clone + 'a> Widget<Message, Theme, Renderer> for TreeKeys<'a, Message> {
    fn children(&self) -> Vec<WidgetTree> {
        vec![WidgetTree::new(&self.content)]
    }
    fn diff(&self, tree: &mut WidgetTree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }
    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }
    fn layout(&mut self, tree: &mut WidgetTree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let child = self.content.as_widget_mut().layout(&mut tree.children[0], renderer, limits);
        layout::Node::with_children(child.size(), vec![child])
    }
    fn operate(
        &mut self,
        tree: &mut WidgetTree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        operation.traverse(&mut |op| {
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                layout.children().next().expect("tree content"),
                renderer,
                op,
            );
        });
    }

    fn update(
        &mut self,
        tree: &mut WidgetTree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let inner = layout.children().next().expect("tree content");
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            inner,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        if shell.is_event_captured() {
            return;
        }
        let Event::Keyboard(keyboard::Event::KeyPressed { key: keyboard::Key::Named(named), .. }) = event else {
            return;
        };
        if !matches!(named, Named::ArrowLeft | Named::ArrowRight) {
            return;
        }
        let survey = roving::survey(&mut self.content, &mut tree.children[0], inner, renderer);
        let Some(row) = survey.focused.and_then(|i| self.keys.get(i)) else { return };
        enum Act<M> {
            Send(M),
            Focus(usize),
        }
        let act = match named {
            Named::ArrowRight if row.expandable && !row.expanded => row.open.clone().map(Act::Send),
            Named::ArrowRight if row.expanded => row.first_child.map(Act::Focus),
            Named::ArrowLeft if row.expanded => row.close.clone().map(Act::Send),
            Named::ArrowLeft => row.parent.map(Act::Focus),
            _ => None,
        };
        match act {
            Some(Act::Send(m)) => shell.publish(m),
            Some(Act::Focus(i)) => {
                roving::focus_nth(&mut self.content, &mut tree.children[0], inner, renderer, i);
                shell.request_redraw();
            }
            None => return,
        }
        shell.capture_event();
    }

    fn draw(
        &self,
        tree: &WidgetTree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout.children().next().expect("tree content"),
            cursor,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &WidgetTree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout.children().next().expect("tree content"),
            cursor,
            viewport,
            renderer,
        )
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut WidgetTree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout.children().next().expect("tree content"),
            renderer,
            viewport,
            translation,
        )
    }
}
