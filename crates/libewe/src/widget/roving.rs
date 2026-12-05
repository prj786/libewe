//! Focus helpers shared by the collection widgets (tree view, reorderable
//! list): find which focusable inside a subtree has keyboard focus, and move
//! focus to the nth one — the same operations `crate::focus` runs for Tab and
//! the arrow keys, kept here so the collection widgets can answer keys the
//! focus layer does not know (Left/Right in a tree, Alt+Up/Down in a list).

use iced::Rectangle;
use iced::advanced::layout::Layout;
use iced::advanced::widget::operation::{Focusable as FocusableState, Operation};
use iced::advanced::widget::{Id, Tree};

use crate::{Element, Renderer};

/// Counts the focusables under a widget and finds the focused one.
#[derive(Debug, Default)]
pub(crate) struct Survey {
    pub total: usize,
    pub focused: Option<usize>,
}

impl Operation for Survey {
    fn focusable(&mut self, _id: Option<&Id>, _bounds: Rectangle, state: &mut dyn FocusableState) {
        if state.is_focused() {
            self.focused = Some(self.total);
        }
        self.total += 1;
    }
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }
}

/// Focuses the `target`th focusable (ring shown) and unfocuses the others.
struct FocusIndex {
    target: usize,
    current: usize,
}

impl Operation for FocusIndex {
    fn focusable(&mut self, _id: Option<&Id>, _bounds: Rectangle, state: &mut dyn FocusableState) {
        if self.current == self.target {
            state.focus();
        } else if state.is_focused() {
            state.unfocus();
        }
        self.current += 1;
    }
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }
}

/// Survey the focusables of `element` (laid out at `layout`, its tree `tree`).
pub(crate) fn survey<Message>(
    element: &mut Element<'_, Message>,
    tree: &mut Tree,
    layout: Layout<'_>,
    renderer: &Renderer,
) -> Survey {
    let mut s = Survey::default();
    element.as_widget_mut().operate(tree, layout, renderer, &mut s);
    s
}

/// Focus the `target`th focusable of `element`, with the ring.
pub(crate) fn focus_nth<Message>(
    element: &mut Element<'_, Message>,
    tree: &mut Tree,
    layout: Layout<'_>,
    renderer: &Renderer,
    target: usize,
) {
    element.as_widget_mut().operate(tree, layout, renderer, &mut FocusIndex { target, current: 0 });
}
