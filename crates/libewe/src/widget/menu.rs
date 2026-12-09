//! Menu, Menu button and Context menu (`Menu` card).
//!
//! ```ignore
//! use ewe::widget::{button, menu, menu_item, menu_button, context_menu};
//! let actions = menu()
//!     .item(menu_item("Open").icon("folder-open").shortcut(["Enter"]).on_press(Msg::Open))
//!     .item(menu_item("Open with").icon("app-window").submenu(
//!         menu().item(menu_item("Text editor").on_press(Msg::OpenWith("editor"))),
//!     ))
//!     .item(menu_item("Copy path").icon("copy").shortcut(["Ctrl", "C"]).on_press(Msg::CopyPath))
//!     .divider()
//!     .item(menu_item("Move to trash").icon("trash-2").shortcut(["Del"]).danger().on_press(Msg::Trash));
//!
//! menu_button(button("Options").trailing_icon("chevron-down"), actions)  // a dropdown
//! context_menu(file_tile, other_actions)                                 // right-click
//!
//! // a menu the app opens and closes: at the pointer (a row asked for it), at
//! // a point, or under a widget (the Menu key at the selection)
//! menu_at(window, self.menu.as_ref().map(|m| (MenuAt::Pointer, entry_menu(m))))
//!     .on_close(Msg::CloseMenu)
//! ```
//!
//! A menu is `surface-overlay` with a 1px `border-subtle`, `rounded` radius,
//! `space-xs` padding and `shadow-float`, 176–320px wide; items are 28px
//! (`control-md`) with `space-s` sides and a `secondary` radius. Open menus are
//! iced overlays: they escape scrollables, open `space-xs` from the trigger and
//! flip to stay in the window.
//!
//! Keyboard (the focus layer): the trigger is a Tab stop; Enter or Space opens
//! the menu with focus on its first item. Items are focusables in a
//! `focus::group` — Up/Down/Home/End move the ring (`Ring::Inside`),
//! Enter/Space choose, Right (or Enter) opens a submenu, Left or Esc closes it,
//! Esc closes the menu and focus stays on the trigger, Tab closes it and moves
//! on. A click outside closes it; choosing an item closes the whole menu.
//! Submenus also open after the pointer rests on their item for `durBase`.
//!
//! [`menu_at`] is a menu the app holds in its state: a file manager's menu of
//! a row (right-clicked anywhere in a long list, or the Menu key), a scene
//! opened by a script. Same card, keys and submenus; it stays inside the
//! window. Every way it closes — Esc, a press outside, choosing an item (after
//! the item's message) — sends `on_close`, so the app's state follows.

use std::time::Instant;

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Overlay, Shell, Widget, mouse, overlay, renderer};
use iced::keyboard::{self, key};
use iced::widget::{button as iced_button, container, row, rule, space, text};
use iced::{Alignment, Event, Length, Padding, Pixels, Point, Rectangle, Size};

use crate::focus::{self, Ring};
use crate::icon::icon;
use crate::theme::{self, Button as BtnClass, Container, Text as TextClass, Theme};
use crate::widget::anchor::{
    self, Anchored, Closer, Content, FocusNth, FocusOnOpen, Focused, MenuAt, Placement, State, Target, Trigger,
};
use crate::widget::ellipsis::ellipsis;
use crate::widget::fit::{FitColumn, Marks};
use crate::widget::kbd;
use crate::{Element, Renderer, font};

// ---------------------------------------------------------------------------
// Builders
// ---------------------------------------------------------------------------

/// A menu: items, group headings and dividers. Build with [`menu`]. As an
/// element it is the menu card itself (for previews and custom popups); open it
/// with [`menu_button`] or [`context_menu`].
pub struct Menu<'a, Message> {
    entries: Vec<Entry<'a, Message>>,
    width: Option<f32>,
    focused: Option<usize>,
}

enum Entry<'a, Message> {
    Item(MenuItem<'a, Message>),
    Group(String),
    Label(String),
    Divider,
}

/// An empty menu.
pub fn menu<'a, Message>() -> Menu<'a, Message> {
    Menu { entries: Vec::new(), width: None, focused: None }
}

impl<'a, Message> Menu<'a, Message> {
    /// Add an item.
    pub fn item(mut self, item: MenuItem<'a, Message>) -> Self {
        self.entries.push(Entry::Item(item));
        self
    }
    /// Add several items.
    pub fn items(mut self, items: impl IntoIterator<Item = MenuItem<'a, Message>>) -> Self {
        self.entries.extend(items.into_iter().map(Entry::Item));
        self
    }
    /// A group heading (overline, `text-muted`): "Sort by".
    pub fn group(mut self, heading: impl Into<String>) -> Self {
        self.entries.push(Entry::Group(heading.into()));
        self
    }
    /// What a context menu is about — its item's name on top ("Firefox"):
    /// the overline style in `text-muted` with the words as written, on a
    /// `control-sm` row (the shell's `ContextMenu.qml` header). A name keeps
    /// its case; Georgian is never uppercased.
    pub fn label(mut self, name: impl Into<String>) -> Self {
        self.entries.push(Entry::Label(name.into()));
        self
    }
    /// A divider between groups. Destructive items go last, after one.
    pub fn divider(mut self) -> Self {
        self.entries.push(Entry::Divider);
        self
    }
    /// A fixed width instead of fitting the longest item (176–320px).
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }
    /// Show the keyboard focus ring on item `index` — a static preview; open
    /// menus move focus themselves.
    pub fn focused(mut self, index: usize) -> Self {
        self.focused = Some(index);
        self
    }
}

/// A check box or an option (radio) in the leading column — the toggle a
/// system tray's menu carries (`DBusMenu`'s `toggle-type`): `square` /
/// `square-check`, `circle` / `circle-dot`, the on state in `accent-text`
/// (a bare trailing tick on an option, or nothing on an off check, reads
/// wrong). [`MenuItem::checked`] stays the app menus' "selected option".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuToggle {
    /// A check box, on or off.
    Check(bool),
    /// One of a set of options, on or off.
    Radio(bool),
}

/// One menu item. Build with [`menu_item`].
pub struct MenuItem<'a, Message> {
    label: String,
    icon: Option<&'a str>,
    picture: Option<Element<'a, Message>>,
    toggle: Option<MenuToggle>,
    shortcut: Vec<String>,
    note: Option<String>,
    checked: bool,
    danger: bool,
    disabled: bool,
    opens: bool,
    open: bool,
    on_press: Option<Message>,
    on_hover: Option<Message>,
    key: Option<String>,
    submenu: Option<Menu<'a, Message>>,
}

/// A menu item: a verb for actions ("Copy path"), a noun for options ("Name").
pub fn menu_item<'a, Message>(label: impl Into<String>) -> MenuItem<'a, Message> {
    MenuItem {
        label: label.into(),
        icon: None,
        picture: None,
        toggle: None,
        shortcut: Vec::new(),
        note: None,
        checked: false,
        danger: false,
        disabled: false,
        opens: false,
        open: false,
        on_press: None,
        on_hover: None,
        key: None,
        submenu: None,
    }
}

impl<'a, Message> MenuItem<'a, Message> {
    /// A leading Lucide icon. Items without one keep the space when others have one.
    pub fn icon(mut self, name: &'a str) -> Self {
        self.icon = Some(name);
        self
    }
    /// A leading picture that is not a Lucide glyph (an app's own menu
    /// icon, `icon_md` square), in the icon's column.
    pub fn picture(mut self, picture: impl Into<Element<'a, Message>>) -> Self {
        self.picture = Some(picture.into());
        self
    }
    /// A check box or an option in the leading column ([`MenuToggle`]); on
    /// is weight 500 as a selected option is.
    pub fn toggle(mut self, toggle: MenuToggle) -> Self {
        self.toggle = Some(toggle);
        self
    }
    /// Opens a submenu drawn elsewhere — a shell's flyout on a surface of
    /// its own: the `chevron-right`, and `on_press` at once on a click (a
    /// hover for the pause sends `on_hover`; the Right arrow sends
    /// `on_press`).
    pub fn opens(mut self, opens: bool) -> Self {
        self.opens = opens;
        self
    }
    /// Its flyout is open: drawn in its hover fill while the pointer is in
    /// the flyout.
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }
    /// Sent once the pointer has rested on the row for `durBase` (a shell
    /// opens the row's flyout, or closes a sibling's). Not for a menu inside
    /// a window (`menu_button`, `context_menu`, `menu_at`): there every
    /// published message closes the menu.
    pub fn on_hover(mut self, message: Message) -> Self {
        self.on_hover = Some(message);
        self
    }
    /// A key for the row as a popup anchor (`ewe::shell::anchor`): a shell
    /// opens the row's flyout against it. Nothing without the `shell` feature.
    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = Some(key.into());
        self
    }
    /// The shortcut, as key names in order ("Ctrl", "C").
    pub fn shortcut<S: Into<String>>(mut self, keys: impl IntoIterator<Item = S>) -> Self {
        self.shortcut = keys.into_iter().map(Into::into).collect();
        self
    }
    /// A short note on the right, in `caption` `text-muted`.
    pub fn note(mut self, note: impl Into<String>) -> Self {
        self.note = Some(note.into());
        self
    }
    /// The selected option: a `check` in `accent-text` and weight 500.
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }
    /// Destructive: label and icon in `danger`, `danger-subtle` on hover.
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
    /// Shown, reachable with the keyboard, but cannot be chosen.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    /// The message to send when chosen.
    pub fn on_press(mut self, message: Message) -> Self {
        self.on_press = Some(message);
        self
    }
    pub fn on_press_maybe(mut self, message: Option<Message>) -> Self {
        self.on_press = message;
        self
    }
    /// A submenu (one level deep at most): a `chevron-right`, opens on hover or Right.
    pub fn submenu(mut self, menu: Menu<'a, Message>) -> Self {
        self.submenu = Some(menu);
        self
    }
}

// ---------------------------------------------------------------------------
// Building the card
// ---------------------------------------------------------------------------

pub(crate) struct BuiltMenu<'a, Message> {
    /// `focus::group(FitColumn(rows))`: Up/Down/Home/End move focus among the
    /// items once one has it.
    pub element: Element<'a, Message>,
    pub items: Vec<Slot<'a, Message>>,
}

pub(crate) struct Slot<'a, Message> {
    /// The child index of this item in the card.
    pub row: usize,
    /// (index among this menu's submenus, the submenu)
    pub submenu: Option<(usize, BuiltMenu<'a, Message>)>,
}

impl<'a, Message> BuiltMenu<'a, Message> {
    fn subs(&self) -> impl Iterator<Item = &BuiltMenu<'a, Message>> {
        self.items.iter().filter_map(|s| s.submenu.as_ref().map(|(_, m)| m))
    }
}

/// A menu's state tree: the card, then each submenu's tree in order.
pub(crate) fn tree_of<Message>(m: &BuiltMenu<'_, Message>) -> Tree {
    let mut children = vec![Tree::new(&m.element)];
    children.extend(m.subs().map(tree_of));
    Tree { tag: tree::Tag::stateless(), state: tree::State::None, children }
}

pub(crate) fn diff_tree<Message>(tree: &mut Tree, m: &BuiltMenu<'_, Message>) {
    if tree.children.is_empty() {
        *tree = tree_of(m);
        return;
    }
    tree.children[0].diff(&m.element);
    let subs: Vec<_> = m.subs().collect();
    tree.children.truncate(1 + subs.len());
    for (i, s) in subs.into_iter().enumerate() {
        match tree.children.get_mut(1 + i) {
            Some(t) => diff_tree(t, s),
            None => tree.children.push(tree_of(s)),
        }
    }
}

/// The card's layout inside the focus group.
fn card_layout(layout: Layout<'_>) -> Layout<'_> {
    layout.children().next().unwrap_or(layout)
}

impl<'a, Message: Clone + 'a> Menu<'a, Message> {
    pub(crate) fn build(self) -> BuiltMenu<'a, Message> {
        let t = theme::tokens();
        let s = &t.size;
        let has_icons = self
            .entries
            .iter()
            .any(|e| matches!(e, Entry::Item(i) if i.icon.is_some() || i.picture.is_some() || i.toggle.is_some()));
        let mut children: Vec<Element<'a, Message>> = Vec::new();
        let mut items = Vec::new();
        let mut subs = 0;
        for entry in self.entries {
            match entry {
                Entry::Group(h) => children.push(
                    container(crate::typography::overline(&h).class(TextClass::Muted))
                        .padding(Padding { top: s.space_xs, right: s.space_s, bottom: s.space_xxs, left: s.space_s })
                        .width(Length::Fill)
                        .into(),
                ),
                Entry::Label(h) => children.push(
                    container(
                        crate::widget::ellipsis(h).style(crate::typography::Type::Overline).class(TextClass::Muted),
                    )
                    .padding(Padding::from([0.0, s.space_s]))
                    .height(s.control_sm)
                    .center_y(s.control_sm)
                    .width(Length::Fill)
                    .into(),
                ),
                Entry::Divider => children.push(
                    container(rule::horizontal(t.shape.border_1))
                        .padding(Padding::from([s.space_xs, 0.0]))
                        .width(Length::Fill)
                        .into(),
                ),
                Entry::Item(mut item) => {
                    let row = children.len();
                    let focused = self.focused == Some(items.len());
                    let submenu = item.submenu.take().map(|m| {
                        let k = subs;
                        subs += 1;
                        (k, m.build())
                    });
                    let message = if item.disabled || submenu.is_some() { None } else { item.on_press.clone() };
                    children.push(item_row(item, has_icons, submenu.is_some(), message, focused));
                    items.push(Slot { row, submenu });
                }
            }
        }
        let (min, max) = match self.width {
            Some(w) => (w, w),
            None => (6.0 * s.control_md + s.space_s, 10.0 * s.control_lg),
        };
        let card = FitColumn::new(children)
            .padding(s.space_xs)
            .width_range(min, max)
            .surface(Container::Menu)
            .marks(Marks::default(), t.shape.secondary);
        let element = focus::group(card).axis(focus::Axis::Vertical).into();
        BuiltMenu { element, items }
    }
}

fn item_row<'a, Message: Clone + 'a>(
    item: MenuItem<'a, Message>,
    has_icons: bool,
    has_submenu: bool,
    message: Option<Message>,
    focused: bool,
) -> Element<'a, Message> {
    let t = theme::tokens();
    let s = &t.size;
    let mut r = row![].spacing(s.space_s).align_y(Alignment::Center);
    let on = matches!(item.toggle, Some(MenuToggle::Check(true) | MenuToggle::Radio(true)));
    if let Some(toggle) = item.toggle {
        // the state in the leading column: `square` / `square-check`,
        // `circle` / `circle-dot`; on in `accent-text`
        let glyph = match toggle {
            MenuToggle::Check(true) => "square-check",
            MenuToggle::Check(false) => "square",
            MenuToggle::Radio(true) => "circle-dot",
            MenuToggle::Radio(false) => "circle",
        };
        let class = match (item.disabled, on) {
            (true, _) => TextClass::Disabled,
            (false, true) => TextClass::Accent,
            (false, false) => TextClass::Inherit,
        };
        r = r.push(icon(glyph).px(s.icon_md).class(class));
    } else if let Some(p) = item.picture {
        r = r.push(container(p).width(s.icon_md).height(s.icon_md).center(s.icon_md));
    } else if let Some(name) = item.icon {
        r = r.push(icon(name).px(s.icon_md));
    } else if has_icons {
        r = r.push(space().width(s.icon_md));
    }
    let weight = if item.checked || on { iced::font::Weight::Medium } else { iced::font::Weight::Normal };
    let label_class = if item.danger || item.disabled { TextClass::Inherit } else { TextClass::Primary };
    r = r.push(
        ellipsis(item.label)
            .size(s.font_md)
            .line_height(Pixels(s.line_md))
            .font(font::sans(weight))
            .width(Length::Fill)
            .class(label_class),
    );
    if let Some(n) = item.note {
        r = r.push(
            text(n)
                .size(s.font_xs)
                .line_height(Pixels(s.line_xs))
                .font(font::SANS)
                .wrapping(text::Wrapping::None)
                .class(if item.disabled { TextClass::Disabled } else { TextClass::Muted }),
        );
    }
    if !item.shortcut.is_empty() {
        r = r.push(
            container(kbd::kbd(item.shortcut.iter().cloned())).padding(Padding { left: s.space_md, ..Padding::ZERO }),
        );
    }
    if item.checked {
        r = r.push(icon("check").px(s.icon_md).class(if item.disabled {
            TextClass::Disabled
        } else {
            TextClass::Accent
        }));
    }
    if has_submenu || item.opens {
        r = r.push(icon("chevron-right").px(s.icon_md));
    }
    let row: Element<'a, Message> = Element::new(MenuRow {
        content: r.into(),
        on_press: message,
        on_hover: if item.disabled { None } else { item.on_hover },
        danger: item.danger,
        disabled: item.disabled,
        focused,
        open: item.open,
        height: s.control_md,
        padding: Padding::from([0.0, s.space_s]),
    });
    match item.key {
        #[cfg(feature = "shell")]
        Some(key) => crate::shell::anchor(row, key).into(),
        _ => row,
    }
}

impl<'a, Message: Clone + 'a> From<Menu<'a, Message>> for Element<'a, Message> {
    fn from(m: Menu<'a, Message>) -> Self {
        m.build().element
    }
}

// ---------------------------------------------------------------------------
// A menu row: a pressable surface that is not iced's button, so an item with a
// submenu looks enabled without a message, and the icon can be `text-secondary`
// at rest and `text-primary` on hover while the label stays `text-primary`.
// Every row — disabled ones too, so their reason can be read — is a focusable
// of the focus layer: Enter/Space choose it, the ring is `Ring::Inside`.
// ---------------------------------------------------------------------------

struct MenuRow<'a, Message> {
    content: Element<'a, Message>,
    on_press: Option<Message>,
    /// Sent once the pointer has rested on the row for `durBase`.
    on_hover: Option<Message>,
    danger: bool,
    disabled: bool,
    focused: bool,
    /// Its flyout is open elsewhere: drawn hovered.
    open: bool,
    height: f32,
    padding: Padding,
}

#[derive(Debug, Default)]
struct RowState {
    pressed: bool,
    hovered: bool,
    /// The pointer came to rest on the row at this moment (`on_hover` pending).
    rest: Option<Instant>,
    focus: focus::State,
}

impl<Message: Clone> Widget<Message, Theme, Renderer> for MenuRow<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<RowState>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(RowState {
            focus: focus::State { focused: self.focused, visible: self.focused },
            ..RowState::default()
        })
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fixed(self.height))
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::positioned(
            limits,
            Length::Fill,
            self.height,
            self.padding,
            // loose: under the row's fixed height the content row would take
            // 28px as its minimum but centre its items only inside the
            // tallest of them (iced compresses a Shrink row), which left icon,
            // label and key caps 4px high; at its own height it is centred below
            |l| self.content.as_widget_mut().layout(&mut tree.children[0], renderer, &l.loose()),
            |node, size| node.align(Alignment::Start, Alignment::Center, size),
        )
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        let state = tree.state.downcast_mut::<RowState>();
        operation.focusable(None, layout.bounds(), &mut state.focus);
        operation.traverse(&mut |op| {
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                layout.children().next().expect("a menu row has its content"),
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
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<RowState>();
        let over = cursor.is_over(layout.bounds());
        match event {
            // the pause before `on_hover`: the Menu card's "after a short pause"
            Event::Mouse(mouse::Event::CursorMoved { .. }) if self.on_hover.is_some() => {
                if over {
                    if state.rest.is_none() && !state.hovered {
                        let now = Instant::now();
                        state.rest = Some(now);
                        shell.request_redraw_at(now + theme::tokens().motion.base());
                    }
                } else {
                    state.rest = None;
                }
            }
            Event::Window(iced::window::Event::RedrawRequested(now)) if self.on_hover.is_some() => {
                if let Some(at) = state.rest {
                    let due = at + theme::tokens().motion.base();
                    if !over {
                        state.rest = None;
                    } else if *now >= due {
                        state.rest = None;
                        if let Some(m) = self.on_hover.clone() {
                            shell.publish(m);
                        }
                    } else {
                        shell.request_redraw_at(due);
                    }
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) if over => {
                state.pressed = true;
                // a pointer press focuses silently, like every focusable
                state.focus = focus::State { focused: true, visible: false };
                shell.capture_event();
                shell.request_redraw();
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if state.pressed => {
                state.pressed = false;
                if over
                    && !self.disabled
                    && let Some(m) = self.on_press.clone()
                {
                    shell.publish(m);
                }
                shell.capture_event();
                shell.request_redraw();
            }
            Event::Keyboard(keyboard::Event::KeyPressed { key, .. })
                if state.focus.focused && !shell.is_event_captured() =>
            {
                let activate = matches!(key.as_ref(), keyboard::Key::Named(key::Named::Enter | key::Named::Space))
                    || matches!(key.as_ref(), keyboard::Key::Character(" "));
                if activate && let Some(m) = self.on_press.clone().filter(|_| !self.disabled) {
                    shell.publish(m);
                    shell.capture_event();
                }
            }
            _ => {}
        }
        if over != state.hovered {
            state.hovered = over;
            shell.request_redraw();
        }
    }

    fn mouse_interaction(
        &self,
        _tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        if cursor.is_over(layout.bounds()) && !self.disabled {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::None
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        use iced_button::Status;
        let state = tree.state.downcast_ref::<RowState>();
        let over = cursor.is_over(layout.bounds());
        let status = match (self.disabled, state.pressed && over, over || self.open) {
            (true, _, _) => Status::Disabled,
            (false, true, _) => Status::Pressed,
            (false, false, true) => Status::Hovered,
            _ => Status::Active,
        };
        let st = <Theme as iced_button::Catalog>::style(theme, &BtnClass::MenuItem { danger: self.danger }, status);
        if let Some(bg) = st.background {
            renderer.fill_quad(
                renderer::Quad { bounds: layout.bounds(), border: st.border, ..renderer::Quad::default() },
                bg,
            );
        }
        // icons inherit: `text-secondary` at rest, `text-primary` on hover
        let text_color = if status == Status::Active && !self.danger {
            theme::color(theme.colors().text_secondary)
        } else {
            st.text_color
        };
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            &renderer::Style { text_color },
            layout.children().next().expect("a menu row has its content"),
            cursor,
            viewport,
        );
        if state.focus.focused && state.focus.visible {
            focus::draw_ring(renderer, theme, layout.bounds(), Ring::Inside, theme.tokens().shape.secondary);
        }
    }
}

// ---------------------------------------------------------------------------
// The open menu
// ---------------------------------------------------------------------------

pub(crate) struct MenuOverlay<'a, 'b, Message> {
    menu: &'b mut BuiltMenu<'a, Message>,
    tree: &'b mut Tree,
    state: &'b mut State,
    closer: Closer<'b, Message>,
    depth: usize,
    anchor: Rectangle,
    placement: Placement,
    gap: f32,
}

impl<'a, 'b, Message: Clone> MenuOverlay<'a, 'b, Message> {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        menu: &'b mut BuiltMenu<'a, Message>,
        tree: &'b mut Tree,
        state: &'b mut State,
        closer: Closer<'b, Message>,
        depth: usize,
        anchor: Rectangle,
        placement: Placement,
        gap: f32,
    ) -> Self {
        while state.levels.len() <= depth {
            state.levels.push(anchor::Level::default());
        }
        let lvl = state.levels[depth];
        let open = lvl.sub.and_then(|i| menu.items.get(i)).map(|s| s.row);
        // tree: [group → [card], submenus…]
        if let Some(t) = tree.children.first_mut().and_then(|g| g.children.first_mut())
            && matches!(t.state, tree::State::Some(_))
        {
            t.state.downcast_mut::<Marks>().open = open;
        }
        MenuOverlay { menu, tree, state, closer, depth, anchor, placement, gap }
    }

    fn item_at(&self, rows: &[Rectangle], cursor: mouse::Cursor) -> Option<usize> {
        let p = cursor.position()?;
        self.menu.items.iter().position(|s| rows.get(s.row).is_some_and(|r| r.contains(p)))
    }

    fn level(&mut self) -> Option<&mut anchor::Level> {
        self.state.levels.get_mut(self.depth)
    }

    /// The focused item, if any (rows are the card's only focusables).
    fn focused(&mut self, layout: Layout<'_>, renderer: &Renderer) -> Option<usize> {
        let mut op = Focused::default();
        self.menu.element.as_widget_mut().operate(&mut self.tree.children[0], layout, renderer, &mut op);
        op.found
    }

    fn focus_item(&mut self, target: Option<usize>, layout: Layout<'_>, renderer: &Renderer) {
        let mut op = FocusNth { target, current: 0 };
        self.menu.element.as_widget_mut().operate(&mut self.tree.children[0], layout, renderer, &mut op);
    }

    fn open_sub(&mut self, i: usize, keyboard: bool, shell: &mut Shell<'_, Message>) {
        let depth = self.depth;
        let Some(lvl) = self.level() else { return };
        lvl.sub = Some(i);
        lvl.hover = None;
        self.state.levels.truncate(depth + 1);
        self.state.levels.push(anchor::Level { fresh: true, focus_first: keyboard, ..Default::default() });
        shell.invalidate_layout();
        shell.request_redraw();
    }

    fn close_sub(&mut self, shell: &mut Shell<'_, Message>) {
        let depth = self.depth;
        if let Some(lvl) = self.level() {
            lvl.sub = None;
        }
        self.state.levels.truncate(depth + 1);
        shell.invalidate_layout();
        shell.request_redraw();
    }

    /// Close this submenu; its parent item keeps focus.
    fn close_self(&mut self, shell: &mut Shell<'_, Message>) {
        let depth = self.depth;
        if let Some(parent) = self.state.levels.get_mut(depth.wrapping_sub(1)) {
            parent.sub = None;
        }
        self.state.levels.truncate(depth);
        shell.invalidate_layout();
        shell.request_redraw();
    }

    fn close_all(&mut self, shell: &mut Shell<'_, Message>) {
        self.closer.close(self.state, shell);
    }

    /// An item was chosen: a menu that holds its own state closes quietly; one
    /// the app holds (`menu_at`) says it closed, after the item's message.
    fn close_chosen(&mut self, shell: &mut Shell<'_, Message>) {
        let on_close = if self.closer.controlled { self.closer.on_close } else { None };
        Closer { controlled: self.closer.controlled, on_close }.close(self.state, shell);
    }

    /// Keys the rows and the focus group left alone.
    fn key(
        &mut self,
        key: &keyboard::Key,
        layout: Layout<'_>,
        renderer: &Renderer,
        shell: &mut Shell<'_, Message>,
    ) -> bool {
        use key::Named;
        let depth = self.depth;
        let n = self.menu.items.len();
        match key.as_ref() {
            keyboard::Key::Named(Named::Escape) => {
                // the Esc that closes a menu reaches no shortcut
                crate::shortcuts::spend();
                if depth == 0 { self.close_all(shell) } else { self.close_self(shell) }
            }
            keyboard::Key::Named(Named::ArrowLeft) if depth > 0 => self.close_self(shell),
            // nothing focused yet: Down enters at the top, Up at the bottom
            keyboard::Key::Named(Named::ArrowDown | Named::Home) if n > 0 => self.focus_item(Some(0), layout, renderer),
            keyboard::Key::Named(Named::ArrowUp | Named::End) if n > 0 => {
                self.focus_item(Some(n - 1), layout, renderer)
            }
            keyboard::Key::Named(Named::ArrowRight | Named::Enter | Named::Space) => {
                match self.focused(layout, renderer) {
                    Some(i) if self.menu.items[i].submenu.is_some() => self.open_sub(i, true, shell),
                    // a disabled (or inert) item swallows the key: it must not reach the
                    // trigger, which is still focused and would toggle the menu closed
                    Some(_) => {}
                    None => return false,
                }
            }
            // Tab leaves the menu: close it and let the scope move focus on
            keyboard::Key::Named(Named::Tab) => {
                self.close_all(shell);
                return false;
            }
            _ => return false,
        }
        shell.request_redraw();
        true
    }
}

impl<Message: Clone> Overlay<Message, Theme, Renderer> for MenuOverlay<'_, '_, Message> {
    fn layout(&mut self, renderer: &Renderer, bounds: Size) -> layout::Node {
        let margin = theme::tokens().size.space_xs;
        let max = Size::new((bounds.width - 2.0 * margin).max(0.0), (bounds.height - 2.0 * margin).max(0.0));
        let node = self.menu.element.as_widget_mut().layout(
            &mut self.tree.children[0],
            renderer,
            &layout::Limits::new(Size::ZERO, max),
        );
        let at = anchor::place(self.anchor, node.size(), bounds, self.placement, self.gap, margin);
        let node = node.move_to(at);
        if let Some(lvl) = self.level()
            && lvl.fresh
        {
            let first = lvl.focus_first;
            lvl.fresh = false;
            lvl.focus_first = false;
            // stale focus from the last time this menu was open goes
            self.focus_item(first.then_some(0), Layout::new(&node), renderer);
        }
        node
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
        self.menu.element.as_widget().draw(&self.tree.children[0], renderer, theme, style, layout, cursor, &bounds);
    }

    fn operate(&mut self, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        self.menu.element.as_widget_mut().operate(&mut self.tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
    ) {
        if self.level().is_none() {
            return;
        }
        let bounds = layout.bounds();
        let rows: Vec<Rectangle> = card_layout(layout).children().map(|l| l.bounds()).collect();
        let depth = self.depth;
        let pause = theme::tokens().motion.base();

        match event {
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if let Some(i) = self.item_at(&rows, cursor) {
                    let has_sub = self.menu.items[i].submenu.is_some();
                    let lvl = &mut self.state.levels[depth];
                    if has_sub {
                        if lvl.sub != Some(i) && lvl.hover.map(|(j, _)| j) != Some(i) {
                            let now = Instant::now();
                            lvl.hover = Some((i, now));
                            shell.request_redraw_at(now + pause);
                        }
                    } else {
                        lvl.hover = None;
                        if lvl.sub.is_some() {
                            self.close_sub(shell);
                        }
                    }
                }
            }
            Event::Window(iced::window::Event::RedrawRequested(now)) => {
                if let Some((i, at)) = self.state.levels[depth].hover {
                    if *now >= at + pause {
                        self.state.levels[depth].hover = None;
                        if self.item_at(&rows, cursor) == Some(i) {
                            self.open_sub(i, false, shell);
                        }
                    } else {
                        shell.request_redraw_at(at + pause);
                    }
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(button)) => {
                if !cursor.is_over(bounds) {
                    // a submenu leaves outside clicks to its parent
                    if depth == 0 {
                        self.close_all(shell);
                        if *button != mouse::Button::Right {
                            shell.capture_event();
                        }
                    }
                    return;
                }
                if let Some(i) = self.item_at(&rows, cursor)
                    && self.menu.items[i].submenu.is_some()
                {
                    self.open_sub(i, false, shell);
                    shell.capture_event();
                    return;
                }
            }
            _ => {}
        }

        // the rows (Enter/Space, clicks) and the focus group (Up/Down/Home/End)
        let mut messages = Vec::new();
        let (published, captured) = {
            let mut local = Shell::new(&mut messages);
            self.menu.element.as_widget_mut().update(
                &mut self.tree.children[0],
                event,
                layout,
                cursor,
                renderer,
                clipboard,
                &mut local,
                &bounds,
            );
            anchor::forward(&local, shell);
            (!local.is_empty(), local.is_event_captured())
        };
        for m in messages {
            shell.publish(m);
        }
        if published {
            self.close_chosen(shell);
            return;
        }
        if !captured
            && let Some(key) = anchor::key_pressed(event)
            && self.key(key, layout, renderer, shell)
        {
            shell.capture_event();
            return;
        }
        if matches!(event, Event::Mouse(mouse::Event::ButtonPressed(_))) && cursor.is_over(bounds) {
            shell.capture_event();
        }
    }

    fn mouse_interaction(&self, layout: Layout<'_>, cursor: mouse::Cursor, renderer: &Renderer) -> mouse::Interaction {
        let bounds = layout.bounds();
        let i =
            self.menu.element.as_widget().mouse_interaction(&self.tree.children[0], layout, cursor, &bounds, renderer);
        if i == mouse::Interaction::None && cursor.is_over(bounds) { mouse::Interaction::Idle } else { i }
    }

    fn overlay<'c>(
        &'c mut self,
        layout: Layout<'c>,
        _renderer: &Renderer,
    ) -> Option<overlay::Element<'c, Message, Theme, Renderer>> {
        let lvl = *self.state.levels.get(self.depth)?;
        let i = lvl.sub?;
        let row = card_layout(layout).children().nth(self.menu.items.get(i)?.row)?.bounds();
        let card = layout.bounds();
        let pad = theme::tokens().size.space_xs;
        // the submenu's first item lines up with its parent item
        let anchor = Rectangle::new(Point::new(card.x, row.y - pad), Size::new(card.width, row.height));
        let (k, sub) = self.menu.items[i].submenu.as_mut()?;
        let tree = self.tree.children.get_mut(1 + *k)?;
        Some(overlay::Element::new(Box::new(MenuOverlay::new(
            sub,
            tree,
            &mut *self.state,
            self.closer,
            self.depth + 1,
            anchor,
            Placement::Right,
            self.gap.max(pad),
        ))))
    }
}

// ---------------------------------------------------------------------------
// Ways to open a menu
// ---------------------------------------------------------------------------

/// A trigger that opens a menu under it. Build with [`menu_button`].
pub struct MenuButton<'a, Message> {
    trigger: Element<'a, ()>,
    menu: Menu<'a, Message>,
    placement: Placement,
}

/// A dropdown: `trigger` (a [`button`](crate::widget::button()) — usually with a
/// `chevron-down` — or an `ellipsis` [`icon_button`](crate::widget::icon_button))
/// opens `menu` `space-xs` below it; it flips above near the bottom of the window.
pub fn menu_button<'a, Message>(trigger: impl Into<Trigger<'a>>, menu: Menu<'a, Message>) -> MenuButton<'a, Message> {
    MenuButton { trigger: trigger.into().0, menu, placement: Placement::Below }
}

impl<'a, Message> MenuButton<'a, Message> {
    /// Open above (a menu from a bottom bar) or to a side instead of below.
    pub fn placement(mut self, placement: Placement) -> Self {
        self.placement = placement;
        self
    }
}

impl<'a, Message: Clone + 'a> From<MenuButton<'a, Message>> for Element<'a, Message> {
    fn from(b: MenuButton<'a, Message>) -> Self {
        let mut a = Anchored::new(Target::Toggle(b.trigger), Some(Content::Menu(b.menu.build())));
        a.placement = b.placement;
        a.close_on_message = true;
        a.into()
    }
}

/// Content with a right-click menu. Build with [`context_menu`].
pub struct ContextMenu<'a, Message> {
    content: Element<'a, Message>,
    menu: Menu<'a, Message>,
}

/// A right-click (context) menu over `content`, opening at the pointer.
pub fn context_menu<'a, Message>(
    content: impl Into<Element<'a, Message>>,
    menu: Menu<'a, Message>,
) -> ContextMenu<'a, Message> {
    ContextMenu { content: content.into(), menu }
}

impl<'a, Message: Clone + 'a> From<ContextMenu<'a, Message>> for Element<'a, Message> {
    fn from(c: ContextMenu<'a, Message>) -> Self {
        let mut a = Anchored::new(Target::Context(c.content), Some(Content::Menu(c.menu.build())));
        a.close_on_message = true;
        a.into()
    }
}

/// A menu the app opens and closes. Build with [`menu_at`].
pub struct MenuLayer<'a, Message> {
    base: Element<'a, Message>,
    open: Option<(MenuAt, Menu<'a, Message>)>,
    on_close: Option<Message>,
    from_keyboard: bool,
    placement: Placement,
}

/// `base` with a menu the app holds in its state: `Some((at, menu))` shows
/// `menu` at the pointer, at a point or under a widget ([`MenuAt`]); `None`
/// hides it. Wrap the window (or the part of it the menu may cover) once; the
/// menu is the same card as [`menu_button`]'s, inside the window, with the
/// same keys and submenus.
pub fn menu_at<'a, Message>(
    base: impl Into<Element<'a, Message>>,
    open: Option<(MenuAt, Menu<'a, Message>)>,
) -> MenuLayer<'a, Message> {
    MenuLayer { base: base.into(), open, on_close: None, from_keyboard: false, placement: Placement::Below }
}

impl<'a, Message> MenuLayer<'a, Message> {
    /// What every way of closing sends: Esc, a press outside the menu, and an
    /// item chosen (after the item's own message).
    pub fn on_close(mut self, message: Message) -> Self {
        self.on_close = Some(message);
        self
    }
    /// Opened from the keyboard (the Menu key, Shift+F10): focus moves to the
    /// first item, as in a menu button opened with Enter.
    pub fn from_keyboard(mut self, keyboard: bool) -> Self {
        self.from_keyboard = keyboard;
        self
    }
    /// Where a menu under a widget ([`MenuAt::Widget`]) opens:
    /// [`Placement::Below`] (the default) or [`Placement::BelowEnd`] for a
    /// row's ⋯ button.
    pub fn placement(mut self, placement: Placement) -> Self {
        self.placement = placement;
        self
    }
}

impl<'a, Message: Clone + 'a> From<MenuLayer<'a, Message>> for Element<'a, Message> {
    fn from(l: MenuLayer<'a, Message>) -> Self {
        let open = l.open.is_some();
        let (at, content) = match l.open {
            Some((at, menu)) => (at, Some(Content::Menu(menu.build()))),
            None => (MenuAt::Pointer, None),
        };
        let mut a = Anchored::new(Target::Layer(l.base), content);
        a.controlled = Some(open);
        a.on_close = l.on_close;
        a.at = at;
        a.placement = l.placement;
        a.close_on_message = true;
        if l.from_keyboard {
            a.focus_on_open = FocusOnOpen::Always;
        }
        a.into()
    }
}
