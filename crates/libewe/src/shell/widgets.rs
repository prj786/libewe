//! The shell's own wrappers: the input mask, popup anchors, and the root
//! every surface's view sits in.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Shell as WidgetShell, Widget, mouse, overlay, renderer};
use iced::{Event, Length, Rectangle, Size, Vector, keyboard, window};
use iced_exwlshell::{InputRegionActions, IntoRegionAction};

use crate::{Element, Renderer, Theme};

/// A widget that draws, lays out and handles events exactly as its content,
/// plus one thing ([`Pass::extra`]).
macro_rules! pass_through {
    ($name:ident) => {
        impl<'a, Message> Widget<Message, Theme, Renderer> for $name<'a, Message> {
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
                self.content.as_widget().size()
            }
            fn size_hint(&self) -> Size<Length> {
                self.content.as_widget().size_hint()
            }
            fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
                self.content.as_widget_mut().layout(tree, renderer, limits)
            }
            fn operate(
                &mut self,
                tree: &mut Tree,
                layout: Layout<'_>,
                renderer: &Renderer,
                operation: &mut dyn Operation,
            ) {
                self.before_operate(layout, operation);
                self.content.as_widget_mut().operate(tree, layout, renderer, operation);
            }
            fn update(
                &mut self,
                tree: &mut Tree,
                event: &Event,
                layout: Layout<'_>,
                cursor: mouse::Cursor,
                renderer: &Renderer,
                clipboard: &mut dyn Clipboard,
                shell: &mut WidgetShell<'_, Message>,
                viewport: &Rectangle,
            ) {
                self.content.as_widget_mut().update(tree, event, layout, cursor, renderer, clipboard, shell, viewport);
                self.after_update(event, layout, shell);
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
                self.content.as_widget().draw(tree, renderer, theme, style, layout, cursor, viewport);
            }
            fn mouse_interaction(
                &self,
                tree: &Tree,
                layout: Layout<'_>,
                cursor: mouse::Cursor,
                viewport: &Rectangle,
                renderer: &Renderer,
            ) -> mouse::Interaction {
                self.content.as_widget().mouse_interaction(tree, layout, cursor, viewport, renderer)
            }
            fn overlay<'b>(
                &'b mut self,
                tree: &'b mut Tree,
                layout: Layout<'b>,
                renderer: &Renderer,
                viewport: &Rectangle,
                translation: Vector,
            ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
                self.content.as_widget_mut().overlay(tree, layout, renderer, viewport, translation)
            }
        }

        impl<'a, Message: 'a> From<$name<'a, Message>> for Element<'a, Message> {
            fn from(w: $name<'a, Message>) -> Self {
                Element::new(w)
            }
        }
    };
}

// ---------------------------------------------------------------------------
// Input mask
// ---------------------------------------------------------------------------

/// The content's box is the surface's input region: clicks anywhere else on
/// the surface go to whatever is under it — QML's `mask: Region { item: box }`.
/// A panel that leaves room for its shadow, the desktop layer around its
/// widgets (several masks add up). Otherwise exactly its content.
///
/// ```ignore
/// container(input_mask(container(panel).class(Container::Popover))).padding(shadow_room)
/// ```
///
/// A surface that has a mask keeps one: the region is only replaced when the
/// view reports another (iced_exwlshell collects masks after every frame).
pub struct InputMask<'a, Message> {
    content: Element<'a, Message>,
}

/// See [`InputMask`].
pub fn input_mask<'a, Message>(content: impl Into<Element<'a, Message>>) -> InputMask<'a, Message> {
    InputMask { content: content.into() }
}

impl<Message> InputMask<'_, Message> {
    fn before_operate(&self, layout: Layout<'_>, operation: &mut dyn Operation) {
        let bounds = layout.bounds();
        if let Ok(add) = bounds.to_add() {
            operation.custom(None, bounds, &mut InputRegionActions(vec![add]));
        }
    }
    fn after_update(&self, _event: &Event, _layout: Layout<'_>, _shell: &mut WidgetShell<'_, Message>) {}
}

pass_through!(InputMask);

// ---------------------------------------------------------------------------
// Key area
// ---------------------------------------------------------------------------

/// Keys the surface receives that no control inside took — QML's
/// `Keys.onPressed` on a focused Item: arrange mode's Tab and arrows on the
/// desktop layer. `on_key` answers a key with a message or `None`; a key it
/// answers is captured, so the runtime's own Tab (the focus order) and the
/// shell's shortcuts stay out of it. Esc is not for this: it is the
/// surface's ([`crate::shell::Surface::on_escape`]).
///
/// ```ignore
/// key_area(layer, |key, mods| match key {
///     Key::Named(Named::Tab) => Some(Msg::Next),
///     Key::Named(Named::ArrowLeft) => Some(Msg::Nudge(-1.0, 0.0, mods.shift())),
///     _ => None,
/// })
/// ```
pub struct KeyArea<'a, Message> {
    content: Element<'a, Message>,
    on_key: OnKey<'a, Message>,
}

/// A [`KeyArea`]'s answer to a key: a message, or `None` to let it pass.
type OnKey<'a, Message> = Box<dyn Fn(&keyboard::Key, keyboard::Modifiers) -> Option<Message> + 'a>;

/// See [`KeyArea`].
pub fn key_area<'a, Message>(
    content: impl Into<Element<'a, Message>>,
    on_key: impl Fn(&keyboard::Key, keyboard::Modifiers) -> Option<Message> + 'a,
) -> KeyArea<'a, Message> {
    KeyArea { content: content.into(), on_key: Box::new(on_key) }
}

impl<Message> KeyArea<'_, Message> {
    fn before_operate(&self, _layout: Layout<'_>, _operation: &mut dyn Operation) {}
    fn after_update(&self, event: &Event, _layout: Layout<'_>, shell: &mut WidgetShell<'_, Message>) {
        if shell.is_event_captured() {
            return;
        }
        if let Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) = event
            && let Some(message) = (self.on_key)(key, *modifiers)
        {
            shell.publish(message);
            shell.capture_event();
        }
    }
}

pass_through!(KeyArea);

/// The room a floating surface keeps around its box so `shadow-float` is not
/// cut off at the surface's edge: the shadow's blur plus its offset, per side.
/// Pad the box by it and mask input to the box ([`floating`]).
pub fn shadow_room() -> iced::Padding {
    let t = crate::theme::tokens();
    match t.shadow.float {
        Some(sh) => {
            let blur = sh.blur.ceil();
            iced::Padding {
                top: (blur - sh.y).max(0.0),
                right: (blur + sh.x).max(0.0),
                bottom: (blur + sh.y).max(0.0),
                left: (blur - sh.x).max(0.0),
            }
        }
        None => iced::Padding::ZERO,
    }
}

/// A panel's box on a surface of its own: padded by [`shadow_room`], input
/// only in the box ([`input_mask`]) — the shadow's pixels let clicks through.
pub fn floating<'a, Message: 'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    iced::widget::container(input_mask(content)).padding(shadow_room()).into()
}

// ---------------------------------------------------------------------------
// Popup anchors
// ---------------------------------------------------------------------------

static ANCHORS: Mutex<Vec<(window::Id, String, Rectangle)>> = Mutex::new(Vec::new());
static MOVED: AtomicBool = AtomicBool::new(false);

thread_local! {
    static CURRENT: std::cell::Cell<Option<window::Id>> = const { std::cell::Cell::new(None) };
}

/// Build `f`'s view as the view of `window` (anchors made in it know their
/// surface).
pub(crate) fn as_surface<T>(window: window::Id, f: impl FnOnce() -> T) -> T {
    let before = CURRENT.with(|c| c.replace(Some(window)));
    let out = f();
    CURRENT.with(|c| c.set(before));
    out
}

/// Where `key`'s anchor sits in `window`, as it was last drawn.
pub(crate) fn anchor_bounds(window: window::Id, key: &str) -> Option<Rectangle> {
    ANCHORS.lock().ok()?.iter().find(|(w, k, _)| *w == window && k == key).map(|(_, _, b)| *b)
}

/// A surface closed: its anchors go.
pub(crate) fn forget_anchors(window: window::Id) {
    if let Ok(mut a) = ANCHORS.lock() {
        a.retain(|(w, _, _)| *w != window);
    }
}

/// Whether an anchor moved since the last call.
pub(crate) fn anchors_moved() -> bool {
    MOVED.swap(false, Ordering::AcqRel)
}

/// Marks the widget a popup opens from: [`crate::shell::Surface::popup`]
/// names the same `key`. Draws its content unchanged; the runtime reads where
/// it was drawn, opens the popup against it and moves the popup when it moves.
///
/// ```ignore
/// anchor(tray_item("network").on_press(Msg::TrayMenu), "tray-network")
/// // surfaces():
/// Surface::popup("tray-menu", SurfaceId::on("bar", out), "tray-network").on_close(Msg::CloseMenu)
/// ```
pub struct Anchor<'a, Message> {
    content: Element<'a, Message>,
    key: String,
    window: Option<window::Id>,
}

/// See [`Anchor`].
pub fn anchor<'a, Message>(content: impl Into<Element<'a, Message>>, key: impl Into<String>) -> Anchor<'a, Message> {
    Anchor { content: content.into(), key: key.into(), window: CURRENT.with(|c| c.get()) }
}

impl<Message> Anchor<'_, Message> {
    fn before_operate(&self, _layout: Layout<'_>, _operation: &mut dyn Operation) {}
    fn after_update(&self, event: &Event, layout: Layout<'_>, _shell: &mut WidgetShell<'_, Message>) {
        let (Event::Window(window::Event::RedrawRequested(_)), Some(window)) = (event, self.window) else { return };
        let bounds = layout.bounds();
        let Ok(mut all) = ANCHORS.lock() else { return };
        match all.iter_mut().find(|(w, k, _)| *w == window && *k == self.key) {
            Some((_, _, b)) if *b == bounds => {}
            Some((_, _, b)) => {
                *b = bounds;
                MOVED.store(true, Ordering::Release);
            }
            None => {
                all.push((window, self.key.clone(), bounds));
                MOVED.store(true, Ordering::Release);
            }
        }
    }
}

pass_through!(Anchor);

// ---------------------------------------------------------------------------
// Root
// ---------------------------------------------------------------------------

/// Every surface's view sits in one: after a frame in which an anchor moved,
/// it sends `moved` so the runtime can move the popups on it; after one in
/// which the focused field's text or caret changed, `ime`.
pub(crate) struct Root<'a, Message> {
    content: Element<'a, Message>,
    moved: Message,
    ime: Message,
}

/// `moved`: an anchor moved; `ime`: the focused field's surrounding text
/// changed (`crate::ime`).
pub(crate) fn root<'a, Message>(
    content: impl Into<Element<'a, Message>>,
    moved: Message,
    ime: Message,
) -> Root<'a, Message> {
    Root { content: content.into(), moved, ime }
}

impl<Message: Clone> Root<'_, Message> {
    fn after_update(&self, event: &Event, _layout: Layout<'_>, shell: &mut WidgetShell<'_, Message>) {
        if matches!(event, Event::Window(window::Event::RedrawRequested(_))) {
            if anchors_moved() {
                shell.publish(self.moved.clone());
            }
            if crate::ime::pending() {
                shell.publish(self.ime.clone());
            }
        }
    }
}

impl<'a, Message: Clone> Widget<Message, Theme, Renderer> for Root<'a, Message> {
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
        self.content.as_widget().size()
    }
    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }
    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        self.content.as_widget_mut().layout(tree, renderer, limits)
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        self.content.as_widget_mut().operate(tree, layout, renderer, operation);
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut WidgetShell<'_, Message>,
        viewport: &Rectangle,
    ) {
        self.content.as_widget_mut().update(tree, event, layout, cursor, renderer, clipboard, shell, viewport);
        self.after_update(event, layout, shell);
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
        self.content.as_widget().draw(tree, renderer, theme, style, layout, cursor, viewport);
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(tree, layout, cursor, viewport, renderer)
    }
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(tree, layout, renderer, viewport, translation)
    }
}

impl<'a, Message: Clone + 'a> From<Root<'a, Message>> for Element<'a, Message> {
    fn from(w: Root<'a, Message>) -> Self {
        Element::new(w)
    }
}
