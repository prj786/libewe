//! Tooltips on shell surfaces (`Tooltip` card, "In the bar, tooltips open
//! below a top bar and above a bottom bar, and never cover the target").
//!
//! An app's tooltip is an iced overlay inside its window. A shell surface is
//! only as tall as its content — a bar's tooltip drawn inside the bar covers
//! the module it names and is clipped at the strip's edge — so in a shell
//! runtime [`crate::widget::tooltip`] builds a [`ShellTip`] instead: the same
//! hover and delay, but what shows is a **popup surface of its own**, opened
//! by the runtime against the hovered widget (centred on it; under a top
//! strip, over a bottom one), with no grab (it takes no input from anything,
//! and only the shell closes it), gone when the pointer leaves or presses.
//! The card is the same [`Tip`] element an app's tooltip draws.
//!
//! One tooltip at a time: the widget the pointer rests on owns it. A widget
//! that goes away while hovered takes its tooltip with it (the runtime drops
//! a tip nothing claimed in a frame). While a grabbing popup (a menu) is
//! open no tooltip shows — a popup created beside a grabbing one would be
//! dismissed by the compositor.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Shell as WidgetShell, Widget, mouse, overlay, renderer};
use iced::{Event, Length, Rectangle, Size, Vector, window};

use crate::widget::tooltip::Tip;
use crate::{Element, Renderer, Theme};

/// The tooltip surface's name and its anchor key (no shell surface is
/// called this: the `@` keeps it out of the shells' names).
pub(crate) const SURFACE: &str = "@tooltip";

/// A shell runtime runs in this process ([`super::run`] sets it): tooltips
/// are popup surfaces, not in-window overlays.
static ACTIVE: AtomicBool = AtomicBool::new(false);

pub(crate) fn set_active() {
    ACTIVE.store(true, Ordering::Release);
}

/// Whether tooltips in this process are the shell's popup surfaces.
pub fn active() -> bool {
    ACTIVE.load(Ordering::Acquire)
}

/// The tooltip showing now.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Shown {
    /// The surface its widget is in.
    pub window: window::Id,
    /// The widget's box in that surface (the popup's anchor).
    pub bounds: Rectangle,
    /// What it says.
    pub tip: Tip,
    /// Its widget was seen in the current frame (else it went away).
    touched: bool,
}

static SHOWN: Mutex<Option<Shown>> = Mutex::new(None);
/// The shown tip changed since the runtime last looked.
static CHANGED: AtomicBool = AtomicBool::new(false);
/// A grabbing popup is live: no tooltip.
static SUPPRESSED: AtomicBool = AtomicBool::new(false);
/// When the last tooltip went: a neighbour's shows at once right after.
static RECENT: Mutex<Option<Instant>> = Mutex::new(None);

/// The tooltip to show now, if any.
pub(crate) fn shown() -> Option<Shown> {
    SHOWN.lock().ok()?.clone()
}

/// Whether the tooltip changed since the last call.
pub(crate) fn changed() -> bool {
    CHANGED.swap(false, Ordering::AcqRel)
}

fn set(shown: Option<Shown>) {
    if let Ok(mut s) = SHOWN.lock() {
        let same = match (&*s, &shown) {
            (Some(a), Some(b)) => a.window == b.window && a.bounds == b.bounds && a.tip == b.tip,
            (None, None) => true,
            _ => false,
        };
        if !same {
            if s.is_some()
                && let Ok(mut r) = RECENT.lock()
            {
                *r = Some(Instant::now());
            }
            *s = shown;
            CHANGED.store(true, Ordering::Release);
        } else if let (Some(a), Some(b)) = (s.as_mut(), shown) {
            a.touched = b.touched;
        }
    }
}

/// A surface closed: its tooltip goes.
pub(crate) fn clear_window(window: window::Id) {
    if shown().is_some_and(|s| s.window == window) {
        set(None);
    }
}

/// Menus (grabbing popups) are live, or not: no tooltip while they are.
pub(crate) fn set_suppressed(on: bool) {
    SUPPRESSED.store(on, Ordering::Release);
    if on && shown().is_some() {
        set(None);
    }
}

/// A frame of `window` begins: its tip has to be claimed again.
pub(crate) fn begin_frame(window: window::Id) {
    if let Ok(mut s) = SHOWN.lock()
        && let Some(t) = s.as_mut()
        && t.window == window
    {
        t.touched = false;
    }
}

/// A frame of `window` ended: a tip no widget claimed belongs to a widget
/// that is gone.
pub(crate) fn end_frame(window: window::Id) {
    if shown().is_some_and(|s| s.window == window && !s.touched) {
        set(None);
    }
}

/// A tooltip that went a moment ago: the next shows without the delay.
fn recent(delay: Duration) -> bool {
    RECENT.lock().ok().and_then(|r| *r).is_some_and(|at| at.elapsed() < delay)
}

/// Content with a tooltip, in a shell: hover for `delay` and the runtime
/// opens the tip as a popup surface against this widget. Built by
/// [`crate::widget::tooltip`] when [`active`].
pub struct ShellTip<'a, Message> {
    content: Element<'a, Message>,
    tip: Tip,
    delay: Duration,
    window: Option<window::Id>,
}

impl<'a, Message> ShellTip<'a, Message> {
    pub(crate) fn new(content: Element<'a, Message>, tip: Tip, delay: Duration) -> Self {
        ShellTip { content, tip, delay, window: super::widgets::current_window() }
    }
}

#[derive(Debug, Default)]
struct TipState {
    /// The pointer came to rest on the content at this moment.
    since: Option<Instant>,
    /// This widget's tip is the one shown.
    showing: bool,
}

impl<Message> ShellTip<'_, Message> {
    fn hide(&self, state: &mut TipState) {
        state.since = None;
        if state.showing {
            state.showing = false;
            if let Some(w) = self.window
                && shown().is_some_and(|s| s.window == w && s.tip == self.tip)
            {
                set(None);
            }
        }
    }

    fn show(&self, state: &mut TipState, bounds: Rectangle) {
        let Some(window) = self.window else { return };
        state.since = None;
        state.showing = true;
        set(Some(Shown { window, bounds, tip: self.tip.clone(), touched: true }));
    }
}

impl<Message> Widget<Message, Theme, Renderer> for ShellTip<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<TipState>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(TipState::default())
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
        self.content.as_widget_mut().layout(&mut tree.children[0], renderer, limits)
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        self.content.as_widget_mut().operate(&mut tree.children[0], layout, renderer, operation);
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
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        if self.window.is_none() {
            return;
        }
        let state = tree.state.downcast_mut::<TipState>();
        let bounds = layout.bounds();
        let over = cursor.is_over(bounds);
        match event {
            Event::Mouse(mouse::Event::CursorMoved { .. } | mouse::Event::CursorEntered) => {
                if !over {
                    self.hide(state);
                } else if !state.showing && state.since.is_none() {
                    let now = Instant::now();
                    // a neighbour's tooltip just went: this one shows at once
                    let wait = if recent(self.delay) { Duration::ZERO } else { self.delay };
                    state.since = Some(now);
                    shell.request_redraw_at(now + wait);
                }
            }
            Event::Mouse(mouse::Event::CursorLeft) => self.hide(state),
            // a press means the person acted: the tooltip is in the way
            Event::Mouse(mouse::Event::ButtonPressed(_)) | Event::Mouse(mouse::Event::WheelScrolled { .. }) => {
                if over {
                    self.hide(state);
                }
            }
            Event::Window(window::Event::RedrawRequested(now)) => {
                // a frame drawn with no cursor position (the pointer is on
                // another of the shell's surfaces for a moment — the tooltip
                // itself, a popup mapping) says nothing about leaving: only a
                // move or a leave event hides the tip
                let over = over || cursor.position().is_none();
                if state.showing {
                    // still hovered: claim the tip for this frame (and follow a move)
                    if over && !SUPPRESSED.load(Ordering::Acquire) {
                        if let Some(w) = self.window {
                            set(Some(Shown { window: w, bounds, tip: self.tip.clone(), touched: true }));
                        }
                    } else {
                        self.hide(state);
                    }
                } else if let Some(since) = state.since {
                    let wait = if recent(self.delay) { Duration::ZERO } else { self.delay };
                    if !over {
                        state.since = None;
                    } else if *now >= since + wait {
                        if !SUPPRESSED.load(Ordering::Acquire) {
                            self.show(state, bounds);
                        }
                    } else {
                        shell.request_redraw_at(since + wait);
                    }
                }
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
        self.content.as_widget().draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport);
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(&mut tree.children[0], layout, renderer, viewport, translation)
    }
}

impl<'a, Message: 'a> From<ShellTip<'a, Message>> for Element<'a, Message> {
    fn from(w: ShellTip<'a, Message>) -> Self {
        Element::new(w)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shown_tip_is_one_and_changes_are_noticed() {
        let w = window::Id::unique();
        let b = Rectangle::new(iced::Point::new(10.0, 2.0), Size::new(32.0, 32.0));
        let _ = changed();
        set(Some(Shown { window: w, bounds: b, tip: crate::widget::tip("Wi-Fi"), touched: true }));
        assert!(changed(), "a new tip is a change");
        assert!(!changed(), "noticed once");
        // the same tip claimed again is not a change
        set(Some(Shown { window: w, bounds: b, tip: crate::widget::tip("Wi-Fi"), touched: true }));
        assert!(!changed());
        // a frame in which nothing claims it drops it
        begin_frame(w);
        end_frame(w);
        assert!(shown().is_none());
        assert!(changed());
        // a menu opening hides it
        set(Some(Shown { window: w, bounds: b, tip: crate::widget::tip("Slack"), touched: true }));
        set_suppressed(true);
        assert!(shown().is_none());
        set_suppressed(false);
        // a surface closing takes its tip
        set(Some(Shown { window: w, bounds: b, tip: crate::widget::tip("Slack"), touched: true }));
        clear_window(window::Id::unique());
        assert!(shown().is_some(), "another surface's close leaves it");
        clear_window(w);
        assert!(shown().is_none());
    }
}
