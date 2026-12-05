//! Toolbar: a row of tools — icon buttons, buttons, a segmented choice, a
//! search field — with separators and a spacer, that folds the tools that do
//! not fit into a "More" menu. No card of its own: it is the FilePicker's
//! toolbar (`control-md` tall; ghost Icon buttons; Back/Forward/Up, the
//! breadcrumb, a 180px search, then the view toggles) and the Header bar's
//! actions row (4px apart); groups are split by a vertical Divider ("between
//! toolbar groups", `icon-lg` tall).
//!
//! ```ignore
//! use ewe::widget::{toolbar, tool, tool_choice, tool_element, search_field, Segment};
//! toolbar()
//!     .push(tool("arrow-left", "Back").on_press_maybe(self.can_back().then_some(Msg::Back)).keep())
//!     .push(tool("arrow-up", "Up").on_press(Msg::Up).keep())
//!     .separator()
//!     .push(tool_element(breadcrumb).grow())                      // takes the room left
//!     .push(tool_element(search_field("Search", &self.query).on_input(Msg::Query).width(180))
//!         .overflow(tool("search", "Search").on_press(Msg::FocusSearch)))
//!     .separator()
//!     .push(tool("folder-plus", "New folder").labelled().on_press(Msg::NewFolder))
//!     .push(tool("eye", "Show hidden files").selected(self.hidden).on_press(Msg::Hidden))
//!     .push(tool_choice([Segment::icon_only(View::List, "list", "List"),
//!                        Segment::icon_only(View::Grid, "layout-grid", "Grid")], self.view)
//!         .label("View").on_change(Msg::View))
//! ```
//!
//! **Overflow.** When the tools are wider than the toolbar, the last ones
//! that may fold go into a "More" menu (an `ellipsis` ghost Icon button) at
//! the end, in order: a tool becomes a menu item (its icon, label, shortcut;
//! a selected toggle is checked), a choice becomes a group of checked items,
//! a custom element its [`ToolElement::overflow`] tool. [`Tool::keep`] (and
//! every custom element without an overflow tool) never folds. Widths are
//! measured at layout, so the fold follows the window live, with no app code.
//! Separators that would end up with nothing on one side are hidden.
//!
//! **Keyboard.** Every tool is a Tab stop; Left/Right move between them (a
//! `focus::group`); the More menu opens with Enter or Space.

use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer;
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Shell, Widget, overlay};
use iced::widget::space;
use iced::{Event, Length, Point, Rectangle, Size, Vector, mouse};

use crate::focus;
use crate::theme::{self, Theme};
use crate::widget::button::{ControlSize, button, icon_button};
use crate::widget::divider::vertical_divider;
use crate::widget::menu::{Menu, menu, menu_button, menu_item};
use crate::widget::segmented::{Segment, segmented};
use crate::{Element, Renderer};

// ---------------------------------------------------------------------------
// Tools
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Look {
    Icon,
    Labelled,
    Primary,
}

/// One tool. Build with [`tool`].
#[derive(Debug, Clone)]
pub struct Tool<'a, Message> {
    icon: &'a str,
    label: String,
    look: Look,
    on_press: Option<Message>,
    selected: bool,
    shortcut: Vec<String>,
    keep: bool,
}

/// A tool: an icon button named `label` (its tooltip, and its menu item when
/// it folds into More).
pub fn tool<'a, Message>(icon: &'a str, label: impl Into<String>) -> Tool<'a, Message> {
    Tool {
        icon,
        label: label.into(),
        look: Look::Icon,
        on_press: None,
        selected: false,
        shortcut: Vec::new(),
        keep: false,
    }
}

impl<'a, Message> Tool<'a, Message> {
    /// Show the label too: a ghost button with the icon and the label.
    pub fn labelled(mut self) -> Self {
        self.look = Look::Labelled;
        self
    }
    /// The view's one main action: a primary button with the icon and label.
    pub fn primary(mut self) -> Self {
        self.look = Look::Primary;
        self
    }
    /// What the tool does. Without it the tool is disabled.
    pub fn on_press(mut self, message: Message) -> Self {
        self.on_press = Some(message);
        self
    }
    pub fn on_press_maybe(mut self, message: Option<Message>) -> Self {
        self.on_press = message;
        self
    }
    /// A toggle that is on (Show hidden files): `accent-subtle`, and checked
    /// in the More menu.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
    /// The shortcut, shown in the More menu ("Ctrl", "H").
    pub fn shortcut<S: Into<String>>(mut self, keys: impl IntoIterator<Item = S>) -> Self {
        self.shortcut = keys.into_iter().map(Into::into).collect();
        self
    }
    /// Never fold into More (Back, Up).
    pub fn keep(mut self) -> Self {
        self.keep = true;
        self
    }
}

impl<'a, Message: Clone + 'a> Tool<'a, Message> {
    fn inline(self, size: ControlSize) -> Element<'a, Message> {
        match self.look {
            Look::Icon => icon_button(self.icon, self.label)
                .size(size)
                .selected(self.selected)
                .on_press_maybe(self.on_press)
                .into(),
            Look::Labelled => {
                let b = button(self.label).icon(self.icon).size(size).on_press_maybe(self.on_press);
                // a selected labelled toggle stands out as a secondary button
                if self.selected { b.into() } else { b.ghost().into() }
            }
            Look::Primary => {
                button(self.label).icon(self.icon).primary().size(size).on_press_maybe(self.on_press).into()
            }
        }
    }

    fn entries(&self) -> Vec<Entry<'a, Message>> {
        vec![Entry::Item {
            label: self.label.clone(),
            icon: Some(self.icon),
            message: self.on_press.clone(),
            checked: self.selected,
            shortcut: self.shortcut.clone(),
        }]
    }
}

/// A segmented choice in a toolbar. Build with [`tool_choice`].
pub struct ToolChoice<'a, V, Message> {
    segments: Vec<Segment<'a, V>>,
    selected: V,
    label: Option<String>,
    on_change: Option<Box<dyn Fn(V) -> Message + 'a>>,
    keep: bool,
}

/// A segmented control in the toolbar (List or Grid); in the More menu, a
/// group of checked items.
pub fn tool_choice<'a, V, Message>(
    segments: impl IntoIterator<Item = Segment<'a, V>>,
    selected: V,
) -> ToolChoice<'a, V, Message> {
    ToolChoice { segments: segments.into_iter().collect(), selected, label: None, on_change: None, keep: false }
}

impl<'a, V, Message> ToolChoice<'a, V, Message> {
    /// The group heading in the More menu ("View").
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
    /// The value picked.
    pub fn on_change(mut self, f: impl Fn(V) -> Message + 'a) -> Self {
        self.on_change = Some(Box::new(f));
        self
    }
    /// Never fold into More.
    pub fn keep(mut self) -> Self {
        self.keep = true;
        self
    }
}

/// Any element in a toolbar (a search field, a breadcrumb). Build with
/// [`tool_element`].
pub struct ToolElement<'a, Message> {
    element: Element<'a, Message>,
    overflow: Option<Tool<'a, Message>>,
    grow: bool,
}

/// An element as a tool. Give it a fixed width, or [`ToolElement::grow`]. It
/// never folds unless it has an [`overflow`](ToolElement::overflow) tool.
pub fn tool_element<'a, Message>(element: impl Into<Element<'a, Message>>) -> ToolElement<'a, Message> {
    ToolElement { element: element.into(), overflow: None, grow: false }
}

impl<'a, Message> ToolElement<'a, Message> {
    /// What it becomes in the More menu when there is no room (a search field
    /// becomes "Search", which focuses a search elsewhere).
    pub fn overflow(mut self, tool: Tool<'a, Message>) -> Self {
        self.overflow = Some(tool);
        self
    }
    /// Take the room the tools leave (a breadcrumb, a title). It is given
    /// that width at most.
    pub fn grow(mut self) -> Self {
        self.grow = true;
        self
    }
}

/// A menu entry kept as data, so every fold point gets its own menu.
#[derive(Clone)]
enum Entry<'a, Message> {
    Group(String),
    Item { label: String, icon: Option<&'a str>, message: Option<Message>, checked: bool, shortcut: Vec<String> },
}

/// Anything [`Toolbar::push`] takes: a [`Tool`], a [`ToolChoice`], a
/// [`ToolElement`] or a plain element (kept).
pub struct ToolItem<'a, Message> {
    inline: Box<dyn FnOnce(ControlSize) -> Element<'a, Message> + 'a>,
    entries: Vec<Entry<'a, Message>>,
    keep: bool,
    grow: bool,
}

impl<'a, Message: Clone + 'a> From<Tool<'a, Message>> for ToolItem<'a, Message> {
    fn from(t: Tool<'a, Message>) -> Self {
        let entries = t.entries();
        let keep = t.keep;
        ToolItem { inline: Box::new(move |size| t.inline(size)), entries, keep, grow: false }
    }
}

impl<'a, V: PartialEq + Clone + 'a, Message: Clone + 'a> From<ToolChoice<'a, V, Message>> for ToolItem<'a, Message> {
    fn from(c: ToolChoice<'a, V, Message>) -> Self {
        let mut entries = Vec::new();
        if let Some(l) = &c.label {
            entries.push(Entry::Group(l.clone()));
        }
        for seg in &c.segments {
            entries.push(Entry::Item {
                label: seg.label.clone().or_else(|| seg.name.clone()).unwrap_or_default(),
                icon: seg.icon,
                message: if seg.disabled { None } else { c.on_change.as_ref().map(|f| f(seg.value.clone())) },
                checked: seg.value == c.selected,
                shortcut: Vec::new(),
            });
        }
        let keep = c.keep;
        let ToolChoice { segments, selected, on_change, .. } = c;
        ToolItem {
            inline: Box::new(move |size| {
                let mut s = segmented(segments, selected).size(size);
                if let Some(f) = on_change {
                    s = s.on_change(f);
                }
                s.into()
            }),
            entries,
            keep,
            grow: false,
        }
    }
}

impl<'a, Message: Clone + 'a> From<ToolElement<'a, Message>> for ToolItem<'a, Message> {
    fn from(e: ToolElement<'a, Message>) -> Self {
        let keep = e.overflow.is_none();
        let entries = e.overflow.as_ref().map(Tool::entries).unwrap_or_default();
        let element = e.element;
        ToolItem { inline: Box::new(move |_| element), entries, keep, grow: e.grow }
    }
}

impl<'a, Message: Clone + 'a> From<Element<'a, Message>> for ToolItem<'a, Message> {
    fn from(element: Element<'a, Message>) -> Self {
        tool_element(element).into()
    }
}

// ---------------------------------------------------------------------------
// The toolbar
// ---------------------------------------------------------------------------

enum Slot<'a, Message> {
    Item(ToolItem<'a, Message>),
    Separator,
    Spacer,
}

/// A toolbar. Build with [`toolbar`].
pub struct Toolbar<'a, Message> {
    slots: Vec<Slot<'a, Message>>,
    size: ControlSize,
}

/// An empty toolbar.
pub fn toolbar<'a, Message>() -> Toolbar<'a, Message> {
    Toolbar { slots: Vec::new(), size: ControlSize::Md }
}

impl<'a, Message: Clone + 'a> Toolbar<'a, Message> {
    /// Add a tool, a choice or an element.
    pub fn push(mut self, item: impl Into<ToolItem<'a, Message>>) -> Self {
        self.slots.push(Slot::Item(item.into()));
        self
    }
    /// A vertical divider between groups of tools.
    pub fn separator(mut self) -> Self {
        self.slots.push(Slot::Separator);
        self
    }
    /// Push what follows to the end (shares the room left with nothing else
    /// unless a tool [`grow`](ToolElement::grow)s).
    pub fn spacer(mut self) -> Self {
        self.slots.push(Slot::Spacer);
        self
    }
    /// The control size of its buttons: `md` (28, the default) or `sm` (24)
    /// in dense panels.
    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = size;
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A tool; `rank` = its place among the tools that may fold.
    Item {
        rank: Option<usize>,
        grow: bool,
    },
    Separator,
    Spacer,
}

impl<'a, Message: Clone + 'a> From<Toolbar<'a, Message>> for Element<'a, Message> {
    fn from(tb: Toolbar<'a, Message>) -> Self {
        let size = tb.size;
        let mut children = Vec::new();
        let mut kinds = Vec::new();
        // each foldable tool's entries, and whether a separator came before it
        let mut folding: Vec<(bool, Vec<Entry<'a, Message>>)> = Vec::new();
        let mut separated = false;
        for slot in tb.slots {
            match slot {
                Slot::Item(item) => {
                    let rank = (!item.keep).then(|| {
                        folding.push((std::mem::take(&mut separated), item.entries.clone()));
                        folding.len() - 1
                    });
                    kinds.push(Kind::Item { rank, grow: item.grow });
                    children.push((item.inline)(size));
                }
                Slot::Separator => {
                    separated = true;
                    kinds.push(Kind::Separator);
                    children.push(vertical_divider().into());
                }
                Slot::Spacer => {
                    kinds.push(Kind::Spacer);
                    children.push(space().width(Length::Fill).into());
                }
            }
        }
        // one More menu per fold point: menu k holds the foldable tools k..
        let more_label = crate::tr!("libewe-more");
        for k in 0..folding.len() {
            let mut m: Menu<'a, Message> = menu();
            for (j, (after_separator, entries)) in folding[k..].iter().enumerate() {
                // a separator between two folded tools is a divider in the menu
                if j > 0 && *after_separator {
                    m = m.divider();
                }
                for e in entries.iter().cloned() {
                    m = match e {
                        Entry::Group(h) => m.group(h),
                        Entry::Item { label, icon, message, checked, shortcut } => {
                            let mut item = menu_item(label).on_press_maybe(message).checked(checked).shortcut(shortcut);
                            if let Some(i) = icon {
                                item = item.icon(i);
                            }
                            m.item(item)
                        }
                    };
                }
            }
            children.push(menu_button(icon_button("ellipsis", more_label.clone()).size(size), m).into());
        }
        let row = ToolbarRow { inline: kinds.len(), kinds, children, folding: folding.len() };
        focus::group(row).axis(focus::Axis::Horizontal).into()
    }
}

struct ToolbarRow<'a, Message> {
    /// The tools, separators and spacers, then one More button per fold point.
    children: Vec<Element<'a, Message>>,
    kinds: Vec<Kind>,
    inline: usize,
    folding: usize,
}

#[derive(Debug, Default, Clone)]
struct RowState {
    visible: Vec<bool>,
}

/// Which slots show when the first `kept` foldable tools stay inline:
/// tools that keep, tools ranked below `kept`, spacers, and separators with
/// something visible on both sides.
fn shown(kinds: &[Kind], kept: usize) -> Vec<bool> {
    let mut show: Vec<bool> = kinds
        .iter()
        .map(|k| match k {
            Kind::Item { rank: Some(r), .. } => *r < kept,
            Kind::Item { rank: None, .. } | Kind::Spacer => true,
            Kind::Separator => false,
        })
        .collect();
    let is_tool = |i: usize, show: &[bool]| matches!(kinds[i], Kind::Item { .. }) && show[i];
    for i in 0..kinds.len() {
        if kinds[i] != Kind::Separator {
            continue;
        }
        let before = (0..i).rev().take_while(|&j| kinds[j] != Kind::Separator).any(|j| is_tool(j, &show));
        let after = (i + 1..kinds.len()).take_while(|&j| kinds[j] != Kind::Separator).any(|j| is_tool(j, &show));
        show[i] = before && after;
    }
    show
}

impl<'a, Message> ToolbarRow<'a, Message> {
    fn gap() -> f32 {
        theme::tokens().size.space_xs
    }
}

impl<'a, Message: Clone + 'a> Widget<Message, Theme, Renderer> for ToolbarRow<'a, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<RowState>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(RowState::default())
    }
    fn children(&self) -> Vec<Tree> {
        self.children.iter().map(Tree::new).collect()
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.children);
    }
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let gap = Self::gap();
        let limits = limits.width(Length::Fill).height(Length::Shrink);
        let max = limits.max();
        let width = max.width;
        let loose = layout::Limits::new(Size::ZERO, Size::new(width, max.height));
        // natural widths of everything but growing tools and spacers
        let mut nodes: Vec<Option<layout::Node>> = (0..self.children.len()).map(|_| None).collect();
        for (i, kind) in self.kinds.iter().enumerate() {
            if !matches!(kind, Kind::Item { grow: true, .. } | Kind::Spacer) {
                nodes[i] = Some(self.children[i].as_widget_mut().layout(&mut tree.children[i], renderer, &loose));
            }
        }
        let more_w = if self.folding > 0 {
            let i = self.inline;
            let n = self.children[i].as_widget_mut().layout(&mut tree.children[i], renderer, &loose);
            let w = n.size().width;
            nodes[i] = Some(n);
            w
        } else {
            0.0
        };
        let natural = |i: usize| nodes[i].as_ref().map_or(0.0, |n| n.size().width);
        let needed = |show: &[bool], more: bool| {
            let count = show.iter().filter(|s| **s).count() + usize::from(more);
            let widths: f32 = (0..self.inline).filter(|&i| show[i]).map(natural).sum();
            widths + if more { more_w } else { 0.0 } + gap * count.saturating_sub(1) as f32
        };
        let mut kept = self.folding;
        let mut show = shown(&self.kinds, kept);
        while kept > 0 && needed(&show, kept < self.folding) > width {
            kept -= 1;
            show = shown(&self.kinds, kept);
        }
        let more = kept < self.folding;
        let left = (width - needed(&show, more)).max(0.0);
        let growing: Vec<usize> =
            (0..self.inline).filter(|&i| show[i] && matches!(self.kinds[i], Kind::Item { grow: true, .. })).collect();
        let spacers: Vec<usize> = (0..self.inline).filter(|&i| show[i] && self.kinds[i] == Kind::Spacer).collect();
        // growing tools take the room left; spacers only when nothing grows
        let grow_share = if growing.is_empty() { 0.0 } else { left / growing.len() as f32 };
        let spacer_share = if growing.is_empty() && !spacers.is_empty() { left / spacers.len() as f32 } else { 0.0 };
        for &i in &growing {
            let l = layout::Limits::new(Size::ZERO, Size::new(grow_share, max.height));
            nodes[i] = Some(self.children[i].as_widget_mut().layout(&mut tree.children[i], renderer, &l));
        }
        for &i in &spacers {
            nodes[i] = Some(layout::Node::new(Size::new(spacer_share, 0.0)));
        }
        // place left to right, centred on the tallest
        let mut visible = vec![false; self.children.len()];
        visible[..self.inline].copy_from_slice(&show[..self.inline]);
        if more {
            visible[self.inline + kept] = true;
            if kept != 0 {
                let i = self.inline + kept;
                nodes[i] = Some(self.children[i].as_widget_mut().layout(&mut tree.children[i], renderer, &loose));
            }
        }
        let height = (0..self.children.len())
            .filter(|&i| visible[i])
            .map(|i| nodes[i].as_ref().map_or(0.0, |n| n.size().height))
            .fold(0.0, f32::max);
        let mut x = 0.0;
        let mut out = Vec::with_capacity(self.children.len());
        for (i, node) in nodes.into_iter().enumerate() {
            let node = node.unwrap_or_else(|| layout::Node::new(Size::ZERO));
            if !visible[i] {
                out.push(layout::Node::new(Size::ZERO));
                continue;
            }
            let s = node.size();
            out.push(node.move_to(Point::new(x, (height - s.height) / 2.0)));
            // a growing tool holds its whole share, even when its content is narrower
            let room = if growing.contains(&i) { s.width.max(grow_share) } else { s.width };
            x += room + gap;
        }
        tree.state.downcast_mut::<RowState>().visible = visible;
        layout::Node::with_children(Size::new(width, height), out)
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        let visible = tree.state.downcast_ref::<RowState>().visible.clone();
        operation.container(None, layout.bounds());
        operation.traverse(&mut |op| {
            for (((child, state), l), v) in
                self.children.iter_mut().zip(&mut tree.children).zip(layout.children()).zip(&visible)
            {
                if *v {
                    child.as_widget_mut().operate(state, l, renderer, op);
                }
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
        let visible = tree.state.downcast_ref::<RowState>().visible.clone();
        for (((child, state), l), v) in
            self.children.iter_mut().zip(&mut tree.children).zip(layout.children()).zip(&visible)
        {
            if *v {
                child.as_widget_mut().update(state, event, l, cursor, renderer, clipboard, shell, viewport);
            }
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
        let visible = &tree.state.downcast_ref::<RowState>().visible;
        for (((child, state), l), v) in self.children.iter().zip(&tree.children).zip(layout.children()).zip(visible) {
            if *v {
                child.as_widget().draw(state, renderer, theme, style, l, cursor, viewport);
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
        let visible = &tree.state.downcast_ref::<RowState>().visible;
        self.children
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .zip(visible)
            .filter(|(_, v)| **v)
            .map(|(((child, state), l), _)| child.as_widget().mouse_interaction(state, l, cursor, viewport, renderer))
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
        let visible = tree.state.downcast_ref::<RowState>().visible.clone();
        let overlays: Vec<_> = self
            .children
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
            .zip(visible)
            .filter(|(_, v)| *v)
            .filter_map(|(((child, state), l), _)| {
                child.as_widget_mut().overlay(state, l, renderer, viewport, translation)
            })
            .collect();
        (!overlays.is_empty()).then(|| overlay::Group::with_children(overlays).overlay())
    }
}

impl<'a, Message: Clone + 'a> From<ToolbarRow<'a, Message>> for Element<'a, Message> {
    fn from(r: ToolbarRow<'a, Message>) -> Self {
        Element::new(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separators_need_tools_on_both_sides() {
        let tool = |rank| Kind::Item { rank, grow: false };
        // [keep] | [0] [1] | [2]
        let kinds = [tool(None), Kind::Separator, tool(Some(0)), tool(Some(1)), Kind::Separator, tool(Some(2))];
        assert_eq!(shown(&kinds, 3), vec![true, true, true, true, true, true]);
        assert_eq!(shown(&kinds, 2), vec![true, true, true, true, false, false], "the last group folded");
        assert_eq!(shown(&kinds, 0), vec![true, false, false, false, false, false], "only the kept tool");
    }
}
