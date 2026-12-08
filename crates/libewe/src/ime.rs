//! What an input method is told about the focused field besides its caret:
//! the text around the caret (text-input-v3 `set_surrounding_text`), so an
//! engine can complete and correct with context. iced's `InputMethod` carries
//! only the caret's rectangle, so the field reports the rest here and the
//! shell runtime (`ewe::shell`) passes it on. (App windows on winit have no
//! way to send it yet; the report is then unused.)
//!
//! A secure field (a password) reports nothing.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Shell, Widget, mouse, overlay, renderer};
use iced::widget::text_input;
use iced::{Event, Length, Rectangle, Size, Vector};
use unicode_segmentation::UnicodeSegmentation;

use crate::{Element, Renderer, Theme};

/// The focused field's text, its caret and the selection's other end, in
/// bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Surrounding {
    pub text: String,
    pub cursor: usize,
    pub anchor: usize,
}

static LAST: Mutex<Option<Surrounding>> = Mutex::new(None);
static CHANGED: AtomicBool = AtomicBool::new(false);

/// Whether a report is waiting for [`take_changed`].
#[cfg_attr(not(feature = "shell"), allow(dead_code))]
pub(crate) fn pending() -> bool {
    CHANGED.load(Ordering::Acquire)
}

/// The report since the last call, if it changed.
#[cfg_attr(not(feature = "shell"), allow(dead_code))]
pub(crate) fn take_changed() -> Option<Surrounding> {
    if !CHANGED.swap(false, Ordering::AcqRel) {
        return None;
    }
    LAST.lock().ok()?.clone()
}

fn report(s: Surrounding) {
    let Ok(mut last) = LAST.lock() else { return };
    if last.as_ref() != Some(&s) {
        *last = Some(s);
        CHANGED.store(true, Ordering::Release);
    }
}

/// The byte offset of grapheme `i` in `text` (its end past the last).
fn byte_of(text: &str, i: usize) -> usize {
    text.grapheme_indices(true).nth(i).map(|(b, _)| b).unwrap_or(text.len())
}

/// Wraps an iced `text_input` (its tree is this widget's tree) and reports
/// its value and caret while it is focused.
pub(crate) struct Report<'a, Message> {
    content: Element<'a, Message>,
    value: String,
}

pub(crate) fn report_surrounding<'a, Message: 'a>(
    content: Element<'a, Message>,
    value: String,
) -> Element<'a, Message> {
    Element::new(Report { content, value })
}

type Paragraph = <Renderer as iced::advanced::text::Renderer>::Paragraph;

impl<Message> Widget<Message, Theme, Renderer> for Report<'_, Message> {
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
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        self.content.as_widget_mut().update(tree, event, layout, cursor, renderer, clipboard, shell, viewport);
        if tree.tag != tree::Tag::of::<text_input::State<Paragraph>>() {
            return;
        }
        let state = tree.state.downcast_ref::<text_input::State<Paragraph>>();
        if !state.is_focused() {
            return;
        }
        let value = text_input::Value::new(&self.value);
        let (caret, other) = match state.cursor().state(&value) {
            text_input::cursor::State::Index(i) => (i, i),
            text_input::cursor::State::Selection { start, end } => (end, start),
        };
        report(Surrounding {
            text: self.value.clone(),
            cursor: byte_of(&self.value, caret),
            anchor: byte_of(&self.value, other),
        });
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grapheme_indices_become_byte_offsets() {
        assert_eq!(byte_of("ქართული", 0), 0);
        assert_eq!(byte_of("ქართული", 2), 6); // three bytes a letter
        assert_eq!(byte_of("ab", 5), 2);
    }
}
