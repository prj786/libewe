//! Small stroked marks drawn as paths, for marks the cards give a fixed stroke
//! that a font glyph cannot have: the checkbox check (2px at 12px), the switch
//! thumb's `x` and `check` (1.5px at 8px), dashed rings. Lucide's own path data
//! on its 24-unit grid, scaled to the box.

use iced::widget::canvas::{Frame, LineCap, LineDash, LineJoin, Path, Stroke};
use iced::{Color, Point, Rectangle, Vector};

type Renderer = iced::Renderer;

/// A Lucide mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mark {
    Check,
    Minus,
    X,
}

/// Draw `mark` filling `bounds` (a square) with a fixed `stroke` width.
pub(crate) fn draw_mark(renderer: &mut Renderer, mark: Mark, bounds: Rectangle, stroke: f32, color: Color) {
    use iced::advanced::Renderer as _;
    use iced::advanced::graphics::geometry::Renderer as _;
    let k = bounds.width / 24.0;
    let p = |x: f32, y: f32| Point::new(x * k, y * k);
    let path = Path::new(|b| match mark {
        Mark::Check => {
            b.move_to(p(20.0, 6.0));
            b.line_to(p(9.0, 17.0));
            b.line_to(p(4.0, 12.0));
        }
        Mark::Minus => {
            b.move_to(p(5.0, 12.0));
            b.line_to(p(19.0, 12.0));
        }
        Mark::X => {
            b.move_to(p(18.0, 6.0));
            b.line_to(p(6.0, 18.0));
            b.move_to(p(6.0, 6.0));
            b.line_to(p(18.0, 18.0));
        }
    });
    let mut frame = Frame::new(renderer, bounds.size());
    frame.stroke(
        &path,
        Stroke::default()
            .with_color(color)
            .with_width(stroke)
            .with_line_cap(LineCap::Round)
            .with_line_join(LineJoin::Round),
    );
    let geometry = frame.into_geometry();
    renderer.with_translation(Vector::new(bounds.x, bounds.y), |r| r.draw_geometry(geometry));
}

/// A dashed circle inside `frame`'s square of side `size`.
pub(crate) fn dashed_circle(frame: &mut Frame, size: f32, width: f32, dash: f32, color: Color) {
    let r = (size - width) / 2.0;
    let circle = Path::circle(Point::new(size / 2.0, size / 2.0), r);
    let segments = [dash, dash];
    frame.stroke(
        &circle,
        Stroke {
            line_dash: LineDash { segments: &segments, offset: 0 },
            ..Stroke::default().with_color(color).with_width(width)
        },
    );
}
