//! Rich text that says what it shows: iced's `Rich` (spans of text in their
//! own weight, colour or link), drawn exactly as iced draws it, that also
//! reports its words to widget operations — the whole line and each span —
//! so `ewe::test`'s `has_text` / `click_text` and anything else that reads a
//! view's text (`operation.text`) find "Sam" in "**Sam** · 4 min ago" and a
//! toast's bold part. iced's own `Rich` reports nothing.
//!
//! ```ignore
//! use ewe::widget::{rich_text, span};
//! rich_text([span("4.1 GB free").font(font::sans(Weight::Medium)), span(" of 5.4 GB")])
//!     .size(s.font_xs)
//! ewe::widget::rich_text![span("Your data syncs through "), link_span("your own Nextcloud", Msg::Providers)]
//!     .on_link_click(|m| m)
//! ```
//!
//! The builder is iced's (`size`, `line_height`, `font`, `width`, `height`,
//! `center`, `align_x`, `align_y`, `wrapping`, `on_link_click`, `class`);
//! `style` / `color` are not, as with every libewe text: paint is a class.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Shell, Widget, mouse, overlay, renderer};
use iced::alignment;
use iced::widget::text::{Alignment, LineHeight, Rich as IcedRich, Span, Wrapping};
use iced::{Event, Font, Length, Pixels, Rectangle, Size, Vector};

use crate::theme::{Text as TextClass, Theme};
use crate::{Element, Renderer};

/// Rich text. Build with [`rich_text`] or [`rich_text!`](crate::rich_text!).
pub struct Rich<'a, Link, Message>
where
    Link: Clone + 'static,
{
    inner: IcedRich<'a, Link, Message, Theme, Renderer>,
    /// What it reports: the whole line, then each span's words (trimmed).
    words: Vec<String>,
}

/// Rich text from spans (`span("…")`, `link_span(..)`).
pub fn rich_text<'a, Link, Message>(spans: impl AsRef<[Span<'a, Link, Font>]> + 'a) -> Rich<'a, Link, Message>
where
    Link: Clone + 'static,
{
    let words = words_of(spans.as_ref());
    Rich { inner: IcedRich::with_spans(spans), words }
}

/// The whole line first, then every span that says something on its own.
fn words_of<Link>(spans: &[Span<'_, Link, Font>]) -> Vec<String> {
    let whole: String = spans.iter().map(|s| s.text.as_ref()).collect();
    let mut words = vec![whole];
    for s in spans {
        let part = s.text.trim();
        if !part.is_empty() && !words.iter().any(|w| w == part) {
            words.push(part.to_string());
        }
    }
    words
}

impl<'a, Link, Message> Rich<'a, Link, Message>
where
    Link: Clone + 'static,
{
    pub fn size(mut self, size: impl Into<Pixels>) -> Self {
        self.inner = self.inner.size(size);
        self
    }
    pub fn line_height(mut self, line_height: impl Into<LineHeight>) -> Self {
        self.inner = self.inner.line_height(line_height);
        self
    }
    /// The font of every span that sets none.
    pub fn font(mut self, font: impl Into<Font>) -> Self {
        self.inner = self.inner.font(font);
        self
    }
    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.inner = self.inner.width(width);
        self
    }
    pub fn height(mut self, height: impl Into<Length>) -> Self {
        self.inner = self.inner.height(height);
        self
    }
    /// Centred both ways in its bounds.
    pub fn center(mut self) -> Self {
        self.inner = self.inner.center();
        self
    }
    pub fn align_x(mut self, alignment: impl Into<Alignment>) -> Self {
        self.inner = self.inner.align_x(alignment);
        self
    }
    pub fn align_y(mut self, alignment: impl Into<alignment::Vertical>) -> Self {
        self.inner = self.inner.align_y(alignment);
        self
    }
    pub fn wrapping(mut self, wrapping: Wrapping) -> Self {
        self.inner = self.inner.wrapping(wrapping);
        self
    }
    /// What a click on a link span sends (`|m| m` when the links carry messages).
    pub fn on_link_click(mut self, on_link_click: impl Fn(Link) -> Message + 'a) -> Self {
        self.inner = self.inner.on_link_click(on_link_click);
        self
    }
    /// The colour of every span that sets none.
    pub fn class(mut self, class: impl Into<TextClass>) -> Self {
        self.inner = self.inner.class(class.into());
        self
    }
}

impl<'a, Link, Message> FromIterator<Span<'a, Link, Font>> for Rich<'a, Link, Message>
where
    Link: Clone + 'static,
{
    fn from_iter<T: IntoIterator<Item = Span<'a, Link, Font>>>(spans: T) -> Self {
        rich_text(spans.into_iter().collect::<Vec<_>>())
    }
}

impl<'a, Link, Message> Rich<'a, Link, Message>
where
    Link: Clone + 'static,
{
    // iced's builder has a `size` too: reach the widget's methods through the trait
    fn widget(&self) -> &dyn Widget<Message, Theme, Renderer> {
        &self.inner
    }
    fn widget_mut(&mut self) -> &mut dyn Widget<Message, Theme, Renderer> {
        &mut self.inner
    }
}

impl<Link, Message> Widget<Message, Theme, Renderer> for Rich<'_, Link, Message>
where
    Link: Clone + 'static,
{
    fn size(&self) -> Size<Length> {
        self.widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.widget().size_hint()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        self.widget_mut().layout(tree, renderer, limits)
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
        self.widget().draw(tree, renderer, theme, style, layout, cursor, viewport);
    }

    fn tag(&self) -> tree::Tag {
        self.widget().tag()
    }

    fn state(&self) -> tree::State {
        self.widget().state()
    }

    fn children(&self) -> Vec<Tree> {
        self.widget().children()
    }

    fn diff(&self, tree: &mut Tree) {
        self.widget().diff(tree);
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        let bounds = layout.bounds();
        for w in &self.words {
            operation.text(None, bounds, w);
        }
        self.widget_mut().operate(tree, layout, renderer, operation);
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
        self.widget_mut().update(tree, event, layout, cursor, renderer, clipboard, shell, viewport);
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.widget().mouse_interaction(tree, layout, cursor, viewport, renderer)
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.widget_mut().overlay(tree, layout, renderer, viewport, translation)
    }
}

impl<'a, Link, Message: 'a> From<Rich<'a, Link, Message>> for Element<'a, Message>
where
    Link: Clone + 'static,
{
    fn from(r: Rich<'a, Link, Message>) -> Self {
        Element::new(r)
    }
}

/// `rich_text![span("…"), link_span(..)]`: [`Rich`] text from spans (or
/// anything a `Span` comes from, as iced's macro takes).
#[macro_export]
macro_rules! rich_text {
    () => (
        $crate::widget::rich_text(::std::vec::Vec::<$crate::iced::widget::text::Span<_, $crate::iced::Font>>::new())
    );
    ($($x:expr),+ $(,)?) => (
        $crate::widget::Rich::from_iter([$($crate::iced::widget::text::Span::from($x)),+])
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::widget::span;

    #[test]
    fn the_whole_line_comes_first_then_each_span() {
        let spans: [Span<'_, (), Font>; 3] = [span("Sam"), span(" · "), span("4 min ago")];
        assert_eq!(words_of(&spans), ["Sam · 4 min ago", "Sam", "·", "4 min ago"]);
        let one: [Span<'_, (), Font>; 1] = [span("Saved")];
        assert_eq!(words_of(&one), ["Saved"], "a single span is the whole line, once");
    }
}
