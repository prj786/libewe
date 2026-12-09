//! The software renderer's damage comparison (`third_party/iced_tiny_skia`,
//! `Layer::damage`): what `present` skips a frame on. The vendored crate is
//! outside the workspace, so its comparison is pinned here, where
//! `cargo test --workspace` runs.
//!
//! A `Text::Raw` (libewe's `typeset`: a bar's clock and workspace numbers,
//! a dock's labels) is the same text when it is the same buffer — the widget
//! keeps its `Arc` and never mutates it — at the same place, colour and
//! clip; a group of live primitives (every live `Geometry`: a spinner's arc,
//! an icon's strokes) is the same when its clip, transformation and
//! primitives are. Upstream, neither ever compared equal: every redraw of a
//! bar was damage.

#![cfg(feature = "shell")]

use std::sync::Arc;

use iced_tiny_skia::core::{Color, Point, Rectangle, Size, Transformation};
use iced_tiny_skia::graphics::text::{Raw, Text, cosmic_text};
use iced_tiny_skia::{Item, Layer, Primitive};

fn layer() -> Layer {
    Layer {
        bounds: Rectangle::with_size(Size::new(400.0, 40.0)),
        quads: Vec::new(),
        primitives: Vec::new(),
        images: Vec::new(),
        text: Vec::new(),
    }
}

fn buffer() -> Arc<cosmic_text::Buffer> {
    Arc::new(cosmic_text::Buffer::new_empty(cosmic_text::Metrics::new(13.0, 18.0)))
}

/// A raw text drawn from `buffer` at `position` in `color`, clipped to `clip`.
fn raw(buffer: &Arc<cosmic_text::Buffer>, position: Point, color: Color, clip: Rectangle) -> Item<Text> {
    Item::Live(Text::Raw {
        raw: Raw { buffer: Arc::downgrade(buffer), position, color, clip_bounds: clip },
        transformation: Transformation::IDENTITY,
    })
}

const AT: Point = Point::new(10.0, 5.0);
const CLIP: Rectangle = Rectangle { x: 0.0, y: 0.0, width: 100.0, height: 30.0 };

fn with_text(item: Item<Text>) -> Layer {
    let mut l = layer();
    l.text.push(item);
    l
}

#[test]
fn the_same_raw_text_is_no_damage() {
    let b = buffer();
    let a = with_text(raw(&b, AT, Color::WHITE, CLIP));
    let c = with_text(raw(&b, AT, Color::WHITE, CLIP));
    assert!(Layer::damage(&a, &c).is_empty());
}

#[test]
fn another_buffer_place_colour_or_clip_is_damage() {
    let b = buffer();
    let a = with_text(raw(&b, AT, Color::WHITE, CLIP));
    let cases = [
        ("another buffer", with_text(raw(&buffer(), AT, Color::WHITE, CLIP))),
        ("moved", with_text(raw(&b, Point::new(11.0, 5.0), Color::WHITE, CLIP))),
        ("another colour", with_text(raw(&b, AT, Color::BLACK, CLIP))),
        ("another clip", with_text(raw(&b, AT, Color::WHITE, Rectangle { width: 50.0, ..CLIP }))),
    ];
    for (what, other) in cases {
        assert!(!Layer::damage(&a, &other).is_empty(), "{what}");
    }
}

/// A filled 20×20 square at `x`, as `draw_primitive_group` pushes it.
fn group(x: f32, clip: Rectangle, transformation: Transformation) -> Item<Primitive> {
    let path = tiny_skia::PathBuilder::from_rect(tiny_skia::Rect::from_xywh(x, 0.0, 20.0, 20.0).unwrap());
    Item::Group(
        vec![Primitive::Fill { path, paint: tiny_skia::Paint::default(), rule: tiny_skia::FillRule::Winding }],
        clip,
        transformation,
    )
}

fn with_group(item: Item<Primitive>) -> Layer {
    let mut l = layer();
    l.primitives.push(item);
    l
}

#[test]
fn equal_live_paths_are_no_damage() {
    let clip = Rectangle::with_size(Size::new(400.0, 40.0));
    let a = with_group(group(5.0, clip, Transformation::IDENTITY));
    let c = with_group(group(5.0, clip, Transformation::IDENTITY));
    assert!(Layer::damage(&a, &c).is_empty());
}

#[test]
fn a_moved_reclipped_or_transformed_live_path_is_damage() {
    let clip = Rectangle::with_size(Size::new(400.0, 40.0));
    let a = with_group(group(5.0, clip, Transformation::IDENTITY));
    let cases = [
        ("moved", with_group(group(6.0, clip, Transformation::IDENTITY))),
        (
            "another clip",
            with_group(group(5.0, Rectangle::with_size(Size::new(200.0, 40.0)), Transformation::IDENTITY)),
        ),
        ("transformed", with_group(group(5.0, clip, Transformation::translate(1.0, 0.0)))),
    ];
    for (what, other) in cases {
        assert!(!Layer::damage(&a, &other).is_empty(), "{what}");
    }
}
