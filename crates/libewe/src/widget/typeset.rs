//! Typeset: one line of text set with OpenType features, tracking and the
//! font's own line box. No card of its own — it is how the cards' small
//! print is set: the Bar card's clock and battery figures ("tabular
//! numbers"), its keyboard letters (`tracking-wide`), and any type style's
//! `tracking` token. iced 0.14's `text` can do none of it: it has no font
//! features and no letter spacing, and it shapes ASCII without kerning.
//!
//! ```ignore
//! use ewe::widget::typeset;
//! typeset("04:21 PM").size(s.font_md).font(font::sans(font::weight(600))).tabular().class(Text::Primary)
//! typeset("US").size(s.font_s).font(font::sans(font::weight(600))).letter_spacing(0.06 * s.font_s)
//! typeset("Displays").style(Type::Overline)        // size, weight, family and tracking of the style
//! ```
//!
//! It shapes with cosmic-text directly (HarfBuzz shaping: kerning, the
//! features asked for, tracking added to every glyph's advance — the last
//! one too, as Qt and CSS do) and draws that buffer through iced's raw-text
//! path, so its glyphs come from the same cache and rasteriser as every
//! other label.
//!
//! **The line box** is, unless [`Typeset::line_height`] sets one, the font's
//! own: ascent plus descent rounded up to whole pixels, the baseline at the
//! ascent. It is what a Qt Quick `Text` reports (Geist 13px: 17px tall,
//! baseline 13), so a label beside a glyph centres on its letters the way
//! the QML shell's did. The tokens' line heights (`line-md` …) are for
//! running text.

use std::borrow::Cow;
use std::sync::Arc;

use iced::advanced::graphics::text::{Raw, Renderer as RawRenderer, cosmic_text, font_system, to_attributes};
use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Widget, mouse, renderer};
use iced::widget::text::Catalog as _;
use iced::{Font, Length, Rectangle, Size};

use crate::theme::{self, Text as TextClass};
use crate::typography::Type;
use crate::{Element, Renderer, Theme};

/// One line of typeset text. Build with [`typeset`].
pub struct Typeset<'a> {
    content: Cow<'a, str>,
    size: f32,
    font: Font,
    features: Vec<([u8; 4], u32)>,
    letter_spacing: f32,
    line_height: Option<f32>,
    max_width: Option<f32>,
    class: TextClass,
}

/// `content` on one line, at `font-size-md` in Geist; set its size, font,
/// features and tracking with the builders.
pub fn typeset<'a>(content: impl Into<Cow<'a, str>>) -> Typeset<'a> {
    Typeset {
        content: content.into(),
        size: theme::tokens().size.font_md,
        font: crate::font::SANS,
        features: Vec::new(),
        letter_spacing: 0.0,
        line_height: None,
        max_width: None,
        class: TextClass::Inherit,
    }
}

impl<'a> Typeset<'a> {
    /// The font size in pixels.
    pub fn size(mut self, px: f32) -> Self {
        self.size = px;
        self
    }

    /// The face: family, weight, italic.
    pub fn font(mut self, font: Font) -> Self {
        self.font = font;
        self
    }

    /// Another weight (100–900) than the font's.
    pub fn weight(mut self, weight: u16) -> Self {
        self.font.weight = crate::font::weight(weight);
        self
    }

    /// A type style: its size, family, weight, italic and tracking.
    pub fn style(mut self, ty: Type) -> Self {
        let st = ty.style();
        self.size = st.size;
        self.font = crate::font::for_style(&st);
        self.letter_spacing = st.tracking * st.size;
        self
    }

    /// Tabular figures (`tnum`): every digit as wide as every other, so a
    /// clock or a percentage does not move as it counts.
    pub fn tabular(self) -> Self {
        self.feature(*b"tnum", 1)
    }

    /// Any OpenType feature by its tag (`*b"ss01"`, `*b"zero"`), 1 to turn
    /// it on, 0 to turn a default one off.
    pub fn feature(mut self, tag: [u8; 4], value: u32) -> Self {
        self.features.retain(|(t, _)| *t != tag);
        self.features.push((tag, value));
        self
    }

    /// Tracking in em (a `tracking-*` token: `tracking-wide` is 0.06).
    pub fn tracking(mut self, em: f32) -> Self {
        self.letter_spacing = em * self.size;
        self
    }

    /// Tracking in pixels, added after every glyph (Qt's
    /// `font.letterSpacing`). Set it after [`Typeset::size`] when it comes
    /// from a token in em.
    pub fn letter_spacing(mut self, px: f32) -> Self {
        self.letter_spacing = px;
        self
    }

    /// A fixed line box instead of the font's own (the text is centred in
    /// it, as iced's `text` does with a line height).
    pub fn line_height(mut self, px: f32) -> Self {
        self.line_height = Some(px);
        self
    }

    /// At most this wide: a longer line ends in "…" (on a grapheme, never
    /// inside a letter).
    pub fn max_width(mut self, px: f32) -> Self {
        self.max_width = Some(px);
        self
    }

    /// Its colour: a text role.
    pub fn class(mut self, class: TextClass) -> Self {
        self.class = class;
        self
    }

    fn key(&self) -> Key {
        Key {
            content: self.content.to_string(),
            size: self.size,
            font: self.font,
            features: self.features.clone(),
            letter_spacing: self.letter_spacing,
            line_height: self.line_height,
            max_width: self.max_width,
        }
    }
}

/// What the shaped buffer depends on.
#[derive(Debug, Clone, PartialEq)]
struct Key {
    content: String,
    size: f32,
    font: Font,
    features: Vec<([u8; 4], u32)>,
    letter_spacing: f32,
    line_height: Option<f32>,
    max_width: Option<f32>,
}

#[derive(Default)]
struct State {
    key: Option<Key>,
    version: Option<iced::advanced::graphics::text::Version>,
    buffer: Option<Arc<cosmic_text::Buffer>>,
    size: Size,
}

/// The shaped line and its box; past [`Typeset::max_width`], the longest
/// start of it that fits with "…".
fn shape(key: &Key) -> (cosmic_text::Buffer, Size, iced::advanced::graphics::text::Version) {
    let mut fs = font_system().write().expect("font system");
    let version = fs.version();
    let raw = fs.raw();
    let (mut buffer, mut width, mut glyph_height) = shape_line(raw, key, &key.content);
    if let Some(max) = key.max_width.filter(|m| width > *m) {
        use unicode_segmentation::UnicodeSegmentation as _;
        let graphemes: Vec<&str> = key.content.graphemes(true).collect();
        let candidate = |n: usize| format!("{}{}", graphemes[..n].concat().trim_end(), super::ellipsis::ELLIPSIS);
        // the width grows with the prefix: the longest that fits, by halves
        let (mut lo, mut hi) = (0usize, graphemes.len());
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            if shape_line(raw, key, &candidate(mid)).1 <= max {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        (buffer, width, glyph_height) = shape_line(raw, key, &candidate(lo));
        width = width.min(max);
    }
    let size = key.size.max(1.0);
    // the font's own box, whole pixels (Qt: ascent + descent, rounded up)
    let height = key.line_height.unwrap_or(glyph_height.ceil());
    if key.line_height.is_none() {
        buffer.set_metrics(raw, cosmic_text::Metrics::new(size, height));
    }
    buffer.set_size(raw, Some(width), Some(height));
    (buffer, Size::new(width, height), version)
}

/// `content` shaped on one line: the buffer, its width (with what its last
/// glyph hangs over) and its glyphs' height.
fn shape_line(raw: &mut cosmic_text::FontSystem, key: &Key, content: &str) -> (cosmic_text::Buffer, f32, f32) {
    let size = key.size.max(1.0);
    let mut buffer = cosmic_text::Buffer::new(raw, cosmic_text::Metrics::new(size, key.line_height.unwrap_or(size)));
    buffer.set_size(raw, None, None);
    buffer.set_wrap(raw, cosmic_text::Wrap::None);
    let mut features = cosmic_text::FontFeatures::new();
    for (tag, value) in &key.features {
        features.set(cosmic_text::FeatureTag::new(tag), *value);
    }
    // unhinted, as Qt Quick draws the QML shell's text (its glyphs keep the
    // outline's own shape instead of snapping to the pixel grid)
    let mut attrs =
        to_attributes(key.font).font_features(features).cache_key_flags(cosmic_text::CacheKeyFlags::DISABLE_HINTING);
    if key.letter_spacing != 0.0 {
        attrs = attrs.letter_spacing(key.letter_spacing / size);
    }
    buffer.set_text(raw, content, &attrs, cosmic_text::Shaping::Advanced, None);
    buffer.shape_until_scroll(raw, false);
    let line = buffer.lines.first().and_then(|l| l.layout_opt()).and_then(|l| l.first());
    // The width in 64ths of a pixel, as Qt adds it up: each glyph's own
    // advance as FreeType hands it over (26.6 fixed point, rounded down),
    // the kerning HarfBuzz adds and the tracking each rounded to the
    // nearest 64th — the line is as wide as the QML shell's, to the 64th.
    let spacing = (key.letter_spacing * 64.0).round();
    let width = line.map_or(0.0, |l| {
        l.glyphs
            .iter()
            .map(|g| {
                let (own, own64) = raw.get_font(g.font_id, g.font_weight).map_or_else(
                    || {
                        let own = g.w - key.letter_spacing;
                        (own, (own * 64.0 + 1e-3).floor())
                    },
                    |f| {
                        let sw = f.as_swash();
                        let upem = sw.metrics(&[]).units_per_em.max(1);
                        let units = sw.glyph_metrics(&[]).advance_width(g.glyph_id);
                        (units * g.font_size / f32::from(upem), freetype_advance(units, g.font_size, upem))
                    },
                );
                let kern64 = ((g.w - key.letter_spacing - own) * 64.0).round();
                own64 + kern64 + spacing
            })
            .sum::<f32>()
            / 64.0
    });
    let glyph_height = line.map_or(size, |l| l.max_ascent + l.max_descent);
    // A last glyph whose pixel box passes its advance widens the line, as
    // Qt's text layout does with a negative right bearing — measured as
    // FreeType gives it to Qt: the outline's control box rounded out to
    // whole pixels, the advance rounded ("y", "Y": a pixel; "v": none).
    let last = line.and_then(|l| l.glyphs.iter().max_by(|a, b| (a.x + a.w).total_cmp(&(b.x + b.w)))).map(|g| {
        let (glyph, _, _) = cosmic_text::CacheKey::new(
            g.font_id,
            g.glyph_id,
            g.font_size,
            (0.0, 0.0),
            g.font_weight,
            cosmic_text::CacheKeyFlags::DISABLE_HINTING,
        );
        // the glyph's own advance, without the tracking added to it
        (glyph, g.w - key.letter_spacing)
    });
    let overhang = last.map_or(0.0, |(glyph, advance)| {
        cosmic_text::SwashCache::new()
            .get_outline_commands_uncached(raw, glyph)
            .map(|path| path.iter().flat_map(xs).fold(f32::MIN, f32::max))
            .filter(|r| r.is_finite())
            .map_or(0.0, |reach| (reach.ceil() - advance.round()).max(0.0))
    });
    (buffer, width + overhang, glyph_height)
}

/// A glyph's advance of `units` (font units of an `upem` em) at `px`, in
/// 64ths of a pixel, as FreeType computes it for Qt: the 16.16 scale
/// rounded, the linear advance rounded, its 26.6 value rounded down (a
/// 1000-unit glyph at 20px: 1279/64, not 1280).
pub(crate) fn freetype_advance(units: f32, px: f32, upem: u16) -> f32 {
    let upem = f64::from(upem);
    let x_scale = (f64::from(px) * 64.0 * 65536.0 / upem).round();
    let linear = (f64::from(units) * x_scale / 64.0).round();
    (linear / 1024.0).floor() as f32
}

/// The x of every point of an outline command (the control box is what
/// FreeType, and so Qt, measures a glyph by).
fn xs(c: &cosmic_text::Command) -> Vec<f32> {
    match *c {
        cosmic_text::Command::MoveTo(p) | cosmic_text::Command::LineTo(p) => vec![p.x],
        cosmic_text::Command::QuadTo(a, b) => vec![a.x, b.x],
        cosmic_text::Command::CurveTo(a, b, c) => vec![a.x, b.x, c.x],
        cosmic_text::Command::Close => vec![],
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Typeset<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(&mut self, tree: &mut Tree, _renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let state = tree.state.downcast_mut::<State>();
        let key = self.key();
        let version = font_system().read().expect("font system").version();
        if state.key.as_ref() != Some(&key) || state.version != Some(version) {
            let (buffer, size, version) = shape(&key);
            // the renderer knows this buffer by its pointer (`Layer::damage`
            // in iced_tiny_skia: the same `Arc` at the same place is the
            // same text, no repaint): never mutate it — a change is a new
            // `Arc`, as here
            state.buffer = Some(Arc::new(buffer));
            state.size = size;
            state.version = Some(version);
            state.key = Some(key);
        }
        layout::Node::new(limits.resolve(Length::Shrink, Length::Shrink, state.size))
    }

    fn operate(&mut self, _tree: &mut Tree, layout: Layout<'_>, _renderer: &Renderer, operation: &mut dyn Operation) {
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
        let state = tree.state.downcast_ref::<State>();
        let Some(buffer) = &state.buffer else { return };
        let bounds = layout.bounds();
        // glyphs may hang a little past the box (side bearings, accents)
        let reach = bounds.expand(self.size / 2.0);
        let Some(clip) = reach.intersection(viewport) else { return };
        let color = theme.style(&self.class).color.unwrap_or(style.text_color);
        renderer.fill_raw(Raw {
            buffer: Arc::downgrade(buffer),
            position: bounds.position(),
            color,
            clip_bounds: clip,
        });
    }
}

impl<'a, Message: 'a> From<Typeset<'a>> for Element<'a, Message> {
    fn from(t: Typeset<'a>) -> Self {
        Element::new(t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font;

    /// The box `t` lays out at (the ewe faces loaded, as the runtime does).
    fn measure(t: Typeset<'_>) -> Size {
        {
            let mut fs = font_system().write().expect("font system");
            for face in font::FILES {
                fs.load_font(Cow::Borrowed(*face));
            }
        }
        shape(&t.key()).1
    }

    #[test]
    fn tabular_figures_are_one_width() {
        let s = theme::tokens().size;
        let f = font::sans(font::weight(600));
        let one = measure(typeset("11:11").size(s.font_md).font(f).tabular());
        let eight = measure(typeset("88:88").size(s.font_md).font(f).tabular());
        assert!((one.width - eight.width).abs() < 0.01, "{one:?} {eight:?}");
        let prop = measure(typeset("11:11").size(s.font_md).font(f));
        assert!(prop.width < one.width - 1.0, "proportional ones are narrower: {prop:?} {one:?}");
    }

    #[test]
    fn tracking_adds_to_every_glyph() {
        let s = theme::tokens().size;
        let f = font::sans(font::weight(600));
        let plain = measure(typeset("US").size(s.font_s).font(f));
        let wide = measure(typeset("US").size(s.font_s).font(f).letter_spacing(0.72));
        assert!((wide.width - plain.width - 1.44).abs() < 0.01, "{plain:?} {wide:?}");
    }

    /// Widths Qt Quick 6.12 reports for the same lines (`Text.implicitWidth`,
    /// the variable Geist at 600 from fontconfig; measured 2026-12-08), to
    /// the 64th of a pixel.
    #[test]
    fn lines_measure_as_qt_sets_them() {
        let f = font::sans(font::weight(600));
        for (t, qt) in [
            (typeset("04:21 PM").size(13.0).font(f).tabular(), 59.546875),
            (typeset("04:21 PM").size(13.0).font(f), 57.796875),
            (typeset("Tue 08 Dec").size(13.0).font(f).tabular(), 68.875),
            (typeset("Tue 08 Dec").size(13.0).font(f), 69.890625),
            (typeset("US").size(12.0).font(f).letter_spacing(0.72), 17.828125),
            (typeset("2").size(13.0).font(f).tabular(), 8.109375),
            // a last glyph that hangs past its advance: a pixel more
            (typeset("kitty").size(13.0).font(f), 28.84375),
            (typeset("y").size(13.0).font(f), 8.40625),
            (typeset("v").size(13.0).font(f), 7.578125),
        ] {
            let text = t.content.to_string();
            let w = measure(t).width;
            // the static Geist 600 libewe embeds and Qt's variable Geist at
            // 600 differ by a 64th in a few advances ("Tue 08 Dec")
            assert!((w - qt).abs() <= 1.0 / 64.0 + 0.001, "{text:?}: {w} against Qt's {qt}");
        }
    }

    #[test]
    fn a_long_line_ends_in_an_ellipsis() {
        let long = "GNU Image Manipulation Program";
        let full = measure(typeset(long));
        let cut = measure(typeset(long).max_width(80.0));
        assert!(full.width > 80.0 && cut.width <= 80.0 && cut.width > 60.0, "{full:?} {cut:?}");
        assert_eq!(measure(typeset("GIMP").max_width(80.0)), measure(typeset("GIMP")));
    }

    #[test]
    fn the_line_box_is_the_fonts_own() {
        let s = theme::tokens().size;
        // Geist: ascent 1.005 em + descent 0.295 em, rounded up
        assert_eq!(measure(typeset("Tue").size(13.0)).height, 17.0);
        assert_eq!(measure(typeset("US").size(12.0)).height, 16.0);
        assert_eq!(measure(typeset("Tue").size(15.0)).height, 20.0);
        assert_eq!(measure(typeset("Tue").size(13.0).line_height(s.line_md)).height, s.line_md);
    }
}
