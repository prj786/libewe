//! One line of text that truncates with an ellipsis ("…") when it does not fit
//! — what the cards ask of titles, labels and values ("truncates with an
//! ellipsis"). iced 0.14 has no text-overflow; this widget measures with the
//! renderer and keeps the longest prefix, on grapheme boundaries, that fits
//! with the ellipsis.
//!
//! ```ignore
//! use ewe::widget::ellipsis;
//! ellipsis("A very long window title that will not fit").style(Type::H4).width(Length::Fill)
//! ellipsis(path).size(s.font_s).font(font::MONO).class(Text::Muted)
//! ```
//!
//! Same feel as iced's `text`: size, line height, font, alignment, a theme
//! class. One line (`Wrapping::None`) unless [`Ellipsis::lines`] allows more:
//! then it wraps at words and the last line ends in "…" (a two-line summary). With `Length::Shrink` (the
//! default) it is as wide as the text up to the space available; with
//! `Length::Fill` it takes the space and aligns the text in it.

use iced::advanced::layout::{self, Layout};
use iced::advanced::text::{self as core_text, Paragraph as _};
use iced::advanced::widget::operation::Operation;
use iced::advanced::widget::text as text_widget;
use iced::advanced::widget::{Tree, tree};
use iced::advanced::{Widget, renderer};
use iced::alignment::Vertical;
use iced::widget::text::{Catalog as _, LineHeight, Shaping, Wrapping};
use iced::{Font, Length, Pixels, Rectangle, Size, mouse};
use unicode_segmentation::UnicodeSegmentation;

use crate::theme::{Text as TextClass, Theme};
use crate::typography::Type;
use crate::{Element, Renderer};

/// The ellipsis character.
pub const ELLIPSIS: &str = "…";

/// A single line of text that truncates with "…". Build with [`ellipsis`].
pub struct Ellipsis {
    content: String,
    size: Option<Pixels>,
    line_height: LineHeight,
    font: Option<Font>,
    width: Length,
    height: Length,
    align_x: core_text::Alignment,
    align_y: Vertical,
    class: TextClass,
    lines: usize,
}

/// One line of `content`, truncated with "…" when it does not fit.
pub fn ellipsis(content: impl Into<String>) -> Ellipsis {
    Ellipsis {
        content: content.into(),
        size: None,
        line_height: LineHeight::default(),
        font: None,
        width: Length::Shrink,
        height: Length::Shrink,
        align_x: core_text::Alignment::Default,
        align_y: Vertical::Top,
        class: TextClass::Inherit,
        lines: 1,
    }
}

impl Ellipsis {
    pub fn size(mut self, size: impl Into<Pixels>) -> Self {
        self.size = Some(size.into());
        self
    }
    pub fn line_height(mut self, line_height: impl Into<LineHeight>) -> Self {
        self.line_height = line_height.into();
        self
    }
    pub fn font(mut self, font: impl Into<Font>) -> Self {
        self.font = Some(font.into());
        self
    }
    /// A design-system type style: size, line height and face in one.
    pub fn style(self, ty: Type) -> Self {
        let s = ty.style();
        self.size(s.size).line_height(Pixels(s.line_height)).font(crate::font::for_style(&s))
    }
    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }
    pub fn height(mut self, height: impl Into<Length>) -> Self {
        self.height = height.into();
        self
    }
    pub fn align_x(mut self, align: impl Into<core_text::Alignment>) -> Self {
        self.align_x = align.into();
        self
    }
    pub fn align_y(mut self, align: impl Into<Vertical>) -> Self {
        self.align_y = align.into();
        self
    }
    /// Centre the text in its box, both ways.
    pub fn center(self) -> Self {
        self.align_x(core_text::Alignment::Center).align_y(Vertical::Center)
    }
    /// Wrap at words onto at most `lines` lines, the last one ending in "…"
    /// when the text goes on (`-webkit-line-clamp`). 1 is the default.
    pub fn lines(mut self, lines: usize) -> Self {
        self.lines = lines.max(1);
        self
    }
    pub fn class(mut self, class: TextClass) -> Self {
        self.class = class;
        self
    }
}

/// The longest prefix of `content` (on grapheme boundaries, trailing spaces
/// dropped) that, followed by "…", measures at most `max_width` — or `content`
/// itself when it already fits. `measure` returns the width of a string.
///
/// Grapheme-safe: Georgian, CJK, combining marks and emoji sequences are never
/// split. Returns "" when not even "…" fits.
pub fn fit(content: &str, max_width: f32, measure: impl Fn(&str) -> f32) -> String {
    fit_with(content, |s| measure(s) <= max_width)
}

/// [`fit`] with any test of "fits" (a wrapped height for [`Ellipsis::lines`]).
fn fit_with(content: &str, fits: impl Fn(&str) -> bool) -> String {
    if fits(content) {
        return content.to_string();
    }
    let graphemes: Vec<&str> = content.graphemes(true).collect();
    let candidate = |n: usize| -> String {
        let prefix: String = graphemes[..n].concat();
        format!("{}{ELLIPSIS}", prefix.trim_end())
    };
    // Width grows with the prefix, so the largest fitting prefix is a binary search.
    let (mut lo, mut hi) = (0usize, graphemes.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if fits(&candidate(mid)) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let best = candidate(lo);
    if fits(&best) { best } else { String::new() }
}

struct State<P: core_text::Paragraph> {
    paragraph: P,
    key: Option<Key<P::Font>>,
}

#[derive(PartialEq)]
struct Key<F> {
    content: String,
    max_width: u32,
    size: u32,
    line_height: LineHeight,
    align_x: core_text::Alignment,
    align_y: iced::alignment::Vertical,
    font: F,
    lines: usize,
}

impl<P: core_text::Paragraph> Default for State<P> {
    fn default() -> Self {
        State { paragraph: P::default(), key: None }
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Ellipsis {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State<<Renderer as core_text::Renderer>::Paragraph>>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::<<Renderer as core_text::Renderer>::Paragraph>::default())
    }

    fn size(&self) -> Size<Length> {
        Size { width: self.width, height: self.height }
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        use core_text::Renderer as _;
        let state = tree.state.downcast_mut::<State<<Renderer as core_text::Renderer>::Paragraph>>();
        layout::sized(limits, self.width, self.height, |limits| {
            let max = limits.max();
            let size = self.size.unwrap_or_else(|| renderer.default_size());
            let font = self.font.unwrap_or_else(|| renderer.default_font());
            let wrap = self.lines > 1;
            let make = |content: &str| {
                <Renderer as core_text::Renderer>::Paragraph::with_text(core_text::Text {
                    content,
                    bounds: if wrap {
                        Size::new(max.width, f32::INFINITY)
                    } else {
                        Size::new(f32::INFINITY, max.height)
                    },
                    size,
                    line_height: self.line_height,
                    font,
                    align_x: self.align_x,
                    align_y: self.align_y,
                    shaping: Shaping::Advanced,
                    wrapping: if wrap { Wrapping::WordOrGlyph } else { Wrapping::None },
                })
            };
            let key = Key {
                content: self.content.clone(),
                max_width: max.width.to_bits(),
                size: size.0.to_bits(),
                line_height: self.line_height,
                align_x: self.align_x,
                align_y: self.align_y,
                font,
                lines: self.lines,
            };
            if state.key.as_ref() != Some(&key) {
                let shown = if wrap {
                    // the most lines' worth of height, with a little slack for rounding
                    let tall = self.line_height.to_absolute(size).0 * self.lines as f32 + 0.5;
                    fit_with(&self.content, |s| make(s).min_bounds().height <= tall)
                } else {
                    fit(&self.content, max.width, |s| make(s).min_width())
                };
                state.paragraph = make(&shown);
                state.key = Some(key);
            }
            let min = state.paragraph.min_bounds();
            Size::new(min.width.min(max.width), min.height)
        })
    }

    fn operate(&mut self, _tree: &mut Tree, layout: Layout<'_>, _renderer: &Renderer, operation: &mut dyn Operation) {
        // Report the full text, so selectors find the label by what it means.
        operation.text(None, layout.bounds(), &self.content);
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State<<Renderer as core_text::Renderer>::Paragraph>>();
        let appearance = theme.style(&self.class);
        text_widget::draw(renderer, style, layout.bounds(), &state.paragraph, appearance, viewport);
    }
}

impl<'a, Message: 'a> From<Ellipsis> for Element<'a, Message> {
    fn from(e: Ellipsis) -> Self {
        Element::new(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ten units per grapheme, whatever the script.
    fn ten_per_grapheme(s: &str) -> f32 {
        s.graphemes(true).count() as f32 * 10.0
    }

    #[test]
    fn fits_untouched() {
        assert_eq!(fit("Displays", 80.0, ten_per_grapheme), "Displays");
        assert_eq!(fit("", 0.0, ten_per_grapheme), "");
    }

    #[test]
    fn truncates_to_the_longest_prefix_plus_ellipsis() {
        // 5 units fit: 4 graphemes + "…"
        assert_eq!(fit("Resolution", 50.0, ten_per_grapheme), "Reso…");
        assert_eq!(fit("Resolution", 10.0, ten_per_grapheme), "…");
        assert_eq!(fit("Resolution", 5.0, ten_per_grapheme), "");
    }

    #[test]
    fn drops_trailing_spaces_before_the_ellipsis() {
        assert_eq!(fit("Night light", 60.0, ten_per_grapheme), "Night…");
    }

    #[test]
    fn never_splits_graphemes() {
        // Georgian, CJK, a combining mark and a ZWJ emoji family
        let georgian = "საქართველო";
        let out = fit(georgian, 40.0, ten_per_grapheme);
        assert_eq!(out, "საქ…");
        assert!(georgian.starts_with(out.trim_end_matches(ELLIPSIS)));
        assert_eq!(fit("日本語のテキスト", 40.0, ten_per_grapheme), "日本語…");
        assert_eq!(fit("e\u{301}e\u{301}e\u{301}", 20.0, ten_per_grapheme), "e\u{301}…");
        let family = "👨‍👩‍👧‍👦👨‍👩‍👧‍👦👨‍👩‍👧‍👦";
        assert_eq!(fit(family, 20.0, ten_per_grapheme), "👨‍👩‍👧‍👦…");
    }

    #[test]
    fn a_line_limit_fits_by_any_test() {
        // two "lines" of 50 units: a wrapped height stands in as the measure
        let lines = |s: &str| (ten_per_grapheme(s) / 50.0).ceil();
        assert_eq!(fit_with("A private and flexible app", |s| lines(s) <= 2.0), "A private…");
        assert_eq!(fit_with("Short", |s| lines(s) <= 2.0), "Short");
    }
}
