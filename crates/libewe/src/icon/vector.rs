//! Lucide icons drawn as vector paths ([`VectorIcon`]): the widget, and a
//! small reader of SVG path data.

use std::cell::Cell;
use std::sync::OnceLock;

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Tree, Widget, tree};
use iced::advanced::{mouse, renderer};
use iced::widget::canvas::path::lyon_path::geom::{self as lyon, ArcFlags, SvgArc};
use iced::widget::canvas::{self, LineCap, LineJoin, Path as CanvasPath, Stroke};
use iced::widget::text;
use iced::{Color, Element, Length, Point, Rectangle, Size, Vector, border};

use super::{Icon, IconSize, icon, paths};
use crate::theme::{self, Text as TextClass, Theme, Tone};

/// Lucide's grid: every coordinate is in 0‥24 (Icon card).
pub(crate) const GRID: f32 = 24.0;
/// Lucide's stroke on that grid, and the line the Icon card keeps from
/// `icon-2xl` up: 2.
pub(crate) const STROKE: f32 = 2.0;

/// One SVG element of an icon, on the 24-unit grid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Shape {
    /// `<path d="…">`.
    Path(&'static str),
    /// `<circle cx cy r>`.
    Circle { cx: f32, cy: f32, r: f32 },
    /// `<rect x y width height rx>`.
    Rect { x: f32, y: f32, width: f32, height: f32, rx: f32 },
}

/// A Lucide icon drawn as paths, for the sizes where the font's one stroke
/// is too heavy: a file manager's big kind icons. Build with [`vector_icon`].
///
/// ```ignore
/// use ewe::icon::{vector_icon, IconSize};
/// use ewe::theme::{Text, Tone};
/// // a folder tile as ewe Files 0.7 drew it: 36px, 1.5 stroke, a 22 % accent fill
/// vector_icon("folder").px(36.0).stroke_width(1.5).fill(Tone::Accent, 0.22).class(Text::Accent)
/// // the Icon card's default: from 32px up the line stays 2px
/// vector_icon("file-text").size(IconSize::Xxxl).class(Text::Secondary)
/// ```
///
/// - **Stroke.** By default the Icon card's: up to 24px a 2-unit stroke on
///   Lucide's 24-unit grid that scales with the icon; from `icon-2xl` (32px)
///   up, 2px lines whatever the size (`bundle.css`, `.ewe-icon--2xl` and
///   larger: `vector-effect: non-scaling-stroke`). [`VectorIcon::stroke_width`]
///   sets Lucide's `stroke-width` instead, in grid units, scaling with the
///   icon like CSS `stroke-width` on the SVG (1.5 at 36px draws 2.25px lines).
///   Round caps and joins, as Lucide draws.
/// - **Fill.** None by default — the Icon card says never to fill Lucide
///   icons. [`VectorIcon::fill`] exists for ewe Files' grid, whose folders
///   were filled with `color-mix(in srgb, var(--accent) 22%, transparent)`
///   (`files.css`, `.fm-tile .fm-icon.folder .icon`): the tone's solid colour
///   at that share, inside each shape, painted before its stroke as SVG does.
/// - **Colour.** The stroke takes a text role, as [`icon`] does
///   (`Inherit`: the surrounding text colour).
/// - **Names.** The set is [`vector_names`] (the file kinds:
///   `folder`, `folder-open`, `file`, `file-text`, `file-code`,
///   `file-spreadsheet`, `file-question-mark`, `image`, `film`, `music`, `code`,
///   `archive`, `table`, `presentation`, `type`, `disc`, `terminal`,
///   `package`, `app-window`). Any other name draws the font's glyph at the
///   same size and colour (no stroke or fill control), so nothing goes blank.
/// - **Cost.** Paths are parsed once per process; each icon keeps its
///   geometry until its size or colours change.
#[derive(Debug, Clone, Copy)]
pub struct VectorIcon {
    /// The index into the path table; `None` draws `glyph`.
    index: Option<usize>,
    glyph: Icon,
    size: f32,
    stroke: Option<f32>,
    class: TextClass,
    fill: Option<(Tone, f32)>,
}

/// The Lucide icon `name` as vector paths, at `icon-md`, in the surrounding
/// text colour, with the Icon card's stroke and no fill. A name outside the
/// set ([`vector_names`]) draws the font's glyph.
pub fn vector_icon(name: &str) -> VectorIcon {
    let index = paths::TABLE.binary_search_by(|(n, _)| (*n).cmp(name)).ok();
    VectorIcon {
        index,
        glyph: icon(name),
        size: IconSize::Md.px(),
        stroke: None,
        class: TextClass::Inherit,
        fill: None,
    }
}

/// The index of `name` in the path table.
pub(crate) fn vector_index(name: &str) -> Option<usize> {
    paths::TABLE.binary_search_by(|(n, _)| (*n).cmp(name)).ok()
}

/// Whether [`vector_icon`] draws `name` as paths (not the font's glyph).
pub fn has_vector(name: &str) -> bool {
    paths::TABLE.binary_search_by(|(n, _)| (*n).cmp(name)).is_ok()
}

/// Every icon [`vector_icon`] draws as paths, sorted.
pub fn vector_names() -> impl Iterator<Item = &'static str> {
    paths::TABLE.iter().map(|(n, _)| *n)
}

impl VectorIcon {
    /// One of the `icon-*` sizes.
    pub fn size(mut self, size: IconSize) -> Self {
        self.size = size.px();
        self
    }
    /// An exact pixel size (a tile whose spec ties the icon to its own size:
    /// Files' `0.375 × tile`).
    pub fn px(mut self, px: f32) -> Self {
        self.size = px.max(0.0);
        self
    }
    /// The stroke's colour, a text role (`Inherit` by default).
    pub fn class(mut self, class: TextClass) -> Self {
        self.class = class;
        self
    }
    /// Lucide's `stroke-width`, in units of the 24-unit grid: it scales with
    /// the icon (1.5 at 36px is a 2.25px line). Without it, the Icon card's
    /// stroke (see [`VectorIcon`]).
    pub fn stroke_width(mut self, units: f32) -> Self {
        self.stroke = Some(units.max(0.0));
        self
    }
    /// Fill each shape with `tone`'s solid colour (`accent`, `info`, …) at
    /// `amount` (0‥1) — CSS `color-mix(in srgb, <tone> <amount>, transparent)`.
    /// Not in the Icon card ("never fill Lucide icons"): ewe Files' folder
    /// tiles, `.fill(Tone::Accent, 0.22)`.
    pub fn fill(mut self, tone: Tone, amount: f32) -> Self {
        self.fill = Some((tone, amount.clamp(0.0, 1.0)));
        self
    }

    /// The line width in pixels at this size.
    fn stroke_px(&self) -> f32 {
        match self.stroke {
            Some(units) => units * self.size / GRID,
            None if self.size >= theme::tokens().size.icon_2xl => STROKE,
            None => STROKE * self.size / GRID,
        }
    }
}

impl<'a, Message: 'a> From<VectorIcon> for crate::Element<'a, Message> {
    fn from(v: VectorIcon) -> Self {
        match v.index {
            Some(index) => {
                Element::new(Drawn { index, size: v.size, stroke_px: v.stroke_px(), class: v.class, fill: v.fill })
            }
            None => v.glyph.px(v.size).class(v.class).into(),
        }
    }
}

// ---------------------------------------------------------------------------
// The widget
// ---------------------------------------------------------------------------

struct Drawn {
    index: usize,
    size: f32,
    stroke_px: f32,
    class: TextClass,
    fill: Option<(Tone, f32)>,
}

/// What the cached geometry was drawn with.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Key {
    size: f32,
    stroke_px: f32,
    stroke: Color,
    fill: Option<Color>,
}

#[derive(Default)]
struct State {
    cache: canvas::Cache<crate::Renderer>,
    key: Cell<Option<Key>>,
}

impl<Message> Widget<Message, Theme, crate::Renderer> for Drawn {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(self.size), Length::Fixed(self.size))
    }

    fn layout(&mut self, _tree: &mut Tree, _renderer: &crate::Renderer, limits: &layout::Limits) -> layout::Node {
        layout::atomic(limits, self.size, self.size)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut crate::Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        use iced::advanced::graphics::geometry::Renderer as _;
        let bounds = layout.bounds();
        if bounds.width < 1.0 || bounds.height < 1.0 {
            return;
        }
        let stroke = <Theme as text::Catalog>::style(theme, &self.class).color.unwrap_or(style.text_color);
        let fill = self.fill.map(|(tone, amount)| {
            let c = tone.solid(&theme.tokens().color).0;
            theme::color(c.with_alpha(c.a * amount))
        });
        let key = Key { size: self.size, stroke_px: self.stroke_px, stroke, fill };
        let state = tree.state.downcast_ref::<State>();
        if state.key.get() != Some(key) {
            state.cache.clear();
            state.key.set(Some(key));
        }
        let (index, stroke_px) = (self.index, self.stroke_px);
        let scale = self.size / GRID;
        let geometry = state.cache.draw(renderer, bounds.size(), |frame| {
            frame.scale(scale);
            let line = Stroke {
                style: canvas::Style::Solid(stroke),
                width: stroke_px,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Stroke::default()
            };
            // SVG paints element by element: each shape's fill, then its stroke
            for path in unit_paths(index) {
                if let Some(color) = fill {
                    frame.fill(path, color);
                }
                frame.stroke(path, line);
            }
        });
        renderer.with_translation(Vector::new(bounds.x, bounds.y), |renderer| {
            renderer.draw_geometry(geometry);
        });
    }
}

// ---------------------------------------------------------------------------
// Paths
// ---------------------------------------------------------------------------

/// The shapes of icon `index` on the 24-unit grid, parsed once per process.
pub(crate) fn unit_paths(index: usize) -> &'static [CanvasPath] {
    static PARSED: OnceLock<Vec<Vec<CanvasPath>>> = OnceLock::new();
    let all = PARSED.get_or_init(|| {
        paths::TABLE.iter().map(|(_, shapes)| shapes.iter().map(|s| shape_path(s).0).collect()).collect()
    });
    all.get(index).map_or(&[], Vec::as_slice)
}

/// A shape as a canvas path, and whether its data parsed to the end.
fn shape_path(shape: &Shape) -> (CanvasPath, bool) {
    match *shape {
        Shape::Path(d) => {
            let mut ok = true;
            let path = CanvasPath::new(|b| ok = svg_path(d, b).is_some());
            (path, ok)
        }
        Shape::Circle { cx, cy, r } => (CanvasPath::circle(Point::new(cx, cy), r), true),
        Shape::Rect { x, y, width, height, rx } => {
            (CanvasPath::rounded_rectangle(Point::new(x, y), Size::new(width, height), border::Radius::from(rx)), true)
        }
    }
}

/// Reads SVG path data (`M L H V C S Q T A Z`, absolute and relative) into
/// `b`. `None` at the first thing it cannot read (what came before is kept).
fn svg_path(d: &str, b: &mut canvas::path::Builder) -> Option<()> {
    let mut r = Reader { s: d.as_bytes(), i: 0 };
    let (mut cur, mut start) = (Point::ORIGIN, Point::ORIGIN);
    // the previous segment's last control point, for S (after C/S) and T (after Q/T)
    let (mut cubic, mut quad): (Option<Point>, Option<Point>) = (None, None);
    let mut cmd: Option<u8> = None;
    loop {
        let c = match r.command() {
            Some(c) => c,
            None if r.at_number() => cmd?,
            None => return r.at_end().then_some(()),
        };
        let rel = c.is_ascii_lowercase();
        let at = |x: f32, y: f32| if rel { Point::new(cur.x + x, cur.y + y) } else { Point::new(x, y) };
        let (mut next_cubic, mut next_quad) = (None, None);
        match c.to_ascii_uppercase() {
            b'M' => {
                cur = at(r.number()?, r.number()?);
                start = cur;
                b.move_to(cur);
                // more pairs after a move are lines
                cmd = Some(if rel { b'l' } else { b'L' });
                cubic = None;
                quad = None;
                continue;
            }
            b'L' => {
                cur = at(r.number()?, r.number()?);
                b.line_to(cur);
            }
            b'H' => {
                let x = r.number()?;
                cur = Point::new(if rel { cur.x + x } else { x }, cur.y);
                b.line_to(cur);
            }
            b'V' => {
                let y = r.number()?;
                cur = Point::new(cur.x, if rel { cur.y + y } else { y });
                b.line_to(cur);
            }
            b'C' => {
                let c1 = at(r.number()?, r.number()?);
                let c2 = at(r.number()?, r.number()?);
                let to = at(r.number()?, r.number()?);
                b.bezier_curve_to(c1, c2, to);
                (cur, next_cubic) = (to, Some(c2));
            }
            b'S' => {
                let c1 = cubic.map_or(cur, |p| reflect(p, cur));
                let c2 = at(r.number()?, r.number()?);
                let to = at(r.number()?, r.number()?);
                b.bezier_curve_to(c1, c2, to);
                (cur, next_cubic) = (to, Some(c2));
            }
            b'Q' => {
                let q = at(r.number()?, r.number()?);
                let to = at(r.number()?, r.number()?);
                b.quadratic_curve_to(q, to);
                (cur, next_quad) = (to, Some(q));
            }
            b'T' => {
                let q = quad.map_or(cur, |p| reflect(p, cur));
                let to = at(r.number()?, r.number()?);
                b.quadratic_curve_to(q, to);
                (cur, next_quad) = (to, Some(q));
            }
            b'A' => {
                let (rx, ry, rotation) = (r.number()?, r.number()?, r.number()?);
                let (large_arc, sweep) = (r.flag()?, r.flag()?);
                let to = at(r.number()?, r.number()?);
                let arc = SvgArc {
                    from: lyon::point(cur.x, cur.y),
                    to: lyon::point(to.x, to.y),
                    radii: lyon::vector(rx.abs(), ry.abs()),
                    x_rotation: lyon::Angle::degrees(rotation),
                    flags: ArcFlags { large_arc, sweep },
                };
                if arc.is_straight_line() {
                    b.line_to(to);
                } else {
                    // cubic pieces keep one sub-path (the builder's own arcs
                    // start a new one, which would break a fill)
                    arc.for_each_cubic_bezier(&mut |s| {
                        let p = |v: lyon::Point<f32>| Point::new(v.x, v.y);
                        b.bezier_curve_to(p(s.ctrl1), p(s.ctrl2), p(s.to));
                    });
                }
                cur = to;
            }
            b'Z' => {
                b.close();
                cur = start;
            }
            _ => return None,
        }
        cmd = Some(c);
        (cubic, quad) = (next_cubic, next_quad);
    }
}

/// `p` mirrored through `about` (the implied control point of S and T).
fn reflect(p: Point, about: Point) -> Point {
    Point::new(2.0 * about.x - p.x, 2.0 * about.y - p.y)
}

/// Numbers, flags and commands of SVG path data.
struct Reader<'a> {
    s: &'a [u8],
    i: usize,
}

impl Reader<'_> {
    fn skip(&mut self) {
        while self.i < self.s.len() && (self.s[self.i].is_ascii_whitespace() || self.s[self.i] == b',') {
            self.i += 1;
        }
    }

    fn at_end(&mut self) -> bool {
        self.skip();
        self.i >= self.s.len()
    }

    fn command(&mut self) -> Option<u8> {
        self.skip();
        let c = *self.s.get(self.i)?;
        (c.is_ascii_alphabetic() && c != b'e' && c != b'E').then(|| {
            self.i += 1;
            c
        })
    }

    fn at_number(&mut self) -> bool {
        self.skip();
        self.s.get(self.i).is_some_and(|c| c.is_ascii_digit() || matches!(c, b'-' | b'+' | b'.'))
    }

    /// A number: `1`, `-2.5`, `.706` (so `1.704.706` is two), `1e-3`.
    fn number(&mut self) -> Option<f32> {
        self.skip();
        let start = self.i;
        let digits = |r: &mut Self| {
            let from = r.i;
            while r.s.get(r.i).is_some_and(u8::is_ascii_digit) {
                r.i += 1;
            }
            r.i > from
        };
        if matches!(self.s.get(self.i), Some(b'-' | b'+')) {
            self.i += 1;
        }
        let whole = digits(self);
        let fraction = self.s.get(self.i) == Some(&b'.') && {
            self.i += 1;
            digits(self)
        };
        if !whole && !fraction {
            self.i = start;
            return None;
        }
        if matches!(self.s.get(self.i), Some(b'e' | b'E')) {
            let mark = self.i;
            self.i += 1;
            if matches!(self.s.get(self.i), Some(b'-' | b'+')) {
                self.i += 1;
            }
            if !digits(self) {
                self.i = mark;
            }
        }
        std::str::from_utf8(&self.s[start..self.i]).ok()?.parse().ok()
    }

    /// An arc flag: one `0` or `1`, which may touch what follows (`a2 2 0 012 2`).
    fn flag(&mut self) -> Option<bool> {
        self.skip();
        let f = match self.s.get(self.i)? {
            b'0' => false,
            b'1' => true,
            _ => return None,
        };
        self.i += 1;
        Some(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbers(s: &str) -> Vec<f32> {
        let mut r = Reader { s: s.as_bytes(), i: 0 };
        std::iter::from_fn(|| r.number()).collect()
    }

    #[test]
    fn numbers_read_the_way_svg_writes_them() {
        assert_eq!(numbers("1.704.706"), [1.704, 0.706]);
        assert_eq!(numbers("2-2"), [2.0, -2.0]);
        assert_eq!(numbers("-.9L"), [-0.9]);
        assert_eq!(numbers(" 3, 4 1e2 5E-1"), [3.0, 4.0, 100.0, 0.5]);
        let mut r = Reader { s: b"0 012 2", i: 0 };
        assert_eq!((r.flag(), r.flag(), r.number(), r.number()), (Some(false), Some(false), Some(12.0), Some(2.0)));
    }

    #[test]
    fn every_path_in_the_table_parses_to_its_end() {
        let table = paths::TABLE;
        assert!(table.windows(2).all(|w| w[0].0 < w[1].0), "sorted by name, no duplicates");
        for (name, shapes) in table {
            assert!(!shapes.is_empty(), "{name}");
            for shape in shapes.iter() {
                assert!(shape_path(shape).1, "{name}: {shape:?}");
            }
            assert!(super::super::exists(name), "{name} is in the font too");
        }
    }

    #[test]
    fn relative_and_absolute_commands_land_where_svg_puts_them() {
        use iced::widget::canvas::path::lyon_path::Event;
        let pt = |x: f32, y: f32| lyon::point(x, y);
        let mut ok = false;
        let path = CanvasPath::new(|b| {
            ok = svg_path("M2 2h4l1 1v2a2 2 0 0 1-2 2H3Z m10 10c1 1 2 1 3 0s2-1 3 0q1 1 2 0t2 0", b).is_some();
        });
        assert!(ok, "read to the end");
        let events: Vec<_> = path.raw().iter().collect();
        // the first sub-path: closed back at its start, its arc kept inside it
        let ends: Vec<_> = events
            .iter()
            .filter_map(
                |e| if let Event::End { last, first, close } = e { Some((*last, *first, *close)) } else { None },
            )
            .collect();
        assert_eq!(ends.len(), 2, "two sub-paths, the arc did not start a third: {events:?}");
        assert_eq!(ends[0], (pt(3.0, 7.0), pt(2.0, 2.0), true));
        // `m` after `Z` moves from the sub-path's start
        assert!(events.iter().any(|e| matches!(e, Event::Begin { at } if *at == pt(12.0, 12.0))));
        // `s` reflects the previous control point, `t` the previous quadratic one
        assert!(
            events.iter().any(
                |e| matches!(e, Event::Cubic { ctrl1, to, .. } if *ctrl1 == pt(16.0, 11.0) && *to == pt(18.0, 12.0))
            )
        );
        assert!(events.iter().any(
            |e| matches!(e, Event::Quadratic { ctrl, to, .. } if *ctrl == pt(21.0, 11.0) && *to == pt(22.0, 12.0))
        ));
        assert_eq!(ends[1].0, pt(22.0, 12.0));
        // and data it cannot read stops it
        let _ = CanvasPath::new(|b| assert!(svg_path("M1 1 L2", b).is_none()));
        let _ = CanvasPath::new(|b| assert!(svg_path("M1 1 X 3 3", b).is_none()));
    }

    #[test]
    fn the_icon_cards_stroke_scales_to_24_then_stays_2px() {
        theme::set(ewe_tokens::Tokens::ewe_dark().clone());
        let px = |size: f32| vector_icon("folder").px(size).stroke_px();
        assert_eq!(px(12.0), 1.0);
        assert_eq!(px(24.0), 2.0);
        assert_eq!(px(48.0), 2.0, "icon-3xl: 2px lines, not 4");
        assert_eq!(vector_icon("folder").px(36.0).stroke_width(1.5).stroke_px(), 2.25, "files.css");
        assert!(has_vector("film") && !has_vector("video"), "the camera is the font's");
        assert!(vector_icon("not-a-vector").index.is_none());
    }
}
