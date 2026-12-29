use crate::Primitive;
use crate::core::renderer::Quad;
use crate::core::{
    Background, Color, Gradient, Rectangle, Size, Transformation, Vector,
};
use crate::graphics::{Image, Text};
use crate::text;

#[derive(Debug)]
pub struct Engine {
    text_pipeline: text::Pipeline,
    /// ewe (measuring): shadow pixels computed since the last frame trace.
    pub(crate) shadow_px: usize,

    #[cfg(feature = "image")]
    pub(crate) raster_pipeline: crate::raster::Pipeline,
    #[cfg(feature = "svg")]
    pub(crate) vector_pipeline: crate::vector::Pipeline,
}

impl Engine {
    pub fn new() -> Self {
        Self {
            text_pipeline: text::Pipeline::new(),
            shadow_px: 0,
            #[cfg(feature = "image")]
            raster_pipeline: crate::raster::Pipeline::new(),
            #[cfg(feature = "svg")]
            vector_pipeline: crate::vector::Pipeline::new(),
        }
    }

    pub fn draw_quad(
        &mut self,
        quad: &Quad,
        background: &Background,
        transformation: Transformation,
        pixels: &mut tiny_skia::PixmapMut<'_>,
        clip_mask: &mut tiny_skia::Mask,
        clip_bounds: Rectangle,
    ) {
        let physical_bounds = quad.bounds * transformation;

        // ewe: a shadow reaches past its quad. A quad outside the damage whose
        // shadow reaches into it still draws (its shadow), and the shadow is
        // clipped to the damage like everything else — unclipped, every partial
        // redraw painted it again over the pixels around the damage, and cards
        // with a shadow (toasts, menus, dialogs) went darker frame by frame.
        let shadow_extent = shadow_bounds(quad) * transformation;
        let drawn_bounds = if quad.shadow.color.a > 0.0 {
            physical_bounds.union(&shadow_extent)
        } else {
            physical_bounds
        };

        if !clip_bounds.intersects(&drawn_bounds) {
            return;
        }

        // ewe: a large clip that sees an edge of the quad and a lot of its
        // ground is drawn in up to five pieces: the ground on its own is a
        // plain fill, the strips around it are thin. Each pixel is in one
        // piece, so nothing is blended twice. Not for a quad (or a shadow)
        // that lies wholly in the clip: that is drawn without the mask, which
        // rounds an edge's coverage differently (by 1 or 2 of 255) than a
        // piece's mask would.
        let masked = !physical_bounds.is_within(&clip_bounds)
            && (quad.shadow.color.a <= 0.0
                || !shadow_extent.is_within(&clip_bounds));
        if let Some(pieces) = masked
            .then(|| split(quad, background, transformation, clip_bounds))
            .flatten()
        {
            for piece in pieces.into_iter().flatten() {
                adjust_clip_mask(clip_mask, piece);
                self.draw_quad(
                    quad,
                    background,
                    transformation,
                    pixels,
                    clip_mask,
                    piece,
                );
            }
            adjust_clip_mask(clip_mask, clip_bounds);
            return;
        }

        let mask: &tiny_skia::Mask = clip_mask;
        let clip_mask = (!physical_bounds.is_within(&clip_bounds)).then_some(mask);

        let transform = into_transform(transformation);

        // Make sure the border radius is not larger than the bounds
        let border_width = quad
            .border
            .width
            .min(quad.bounds.width / 2.0)
            .min(quad.bounds.height / 2.0);

        let mut fill_border_radius = <[f32; 4]>::from(quad.border.radius);

        for radius in &mut fill_border_radius {
            *radius = (*radius)
                .min(quad.bounds.width / 2.0)
                .min(quad.bounds.height / 2.0);
        }

        // ewe: only the part of the quad the clip can show. The path is cut
        // to the clip (the mask still draws the exact edge), because a fill
        // costs the pixels of its path, not of its mask: a window's ground, a
        // pane and a column behind a scrolling list were each filled over all
        // 5 million pixels of a 2880 × 1800 window for every damaged region,
        // 35–200 ms a frame.
        let scale = transformation.scale_factor();
        let reach = Reach {
            clip: Rectangle {
                x: (clip_bounds.x - transformation.translation().x) / scale,
                y: (clip_bounds.y - transformation.translation().y) / scale,
                width: clip_bounds.width / scale,
                height: clip_bounds.height / scale,
            },
            margin: border_width + 2.0 / scale,
        };
        let (fill_bounds, fill_radius, edges) =
            reach.cut(quad.bounds, fill_border_radius);
        let path = rounded_rectangle(fill_bounds, fill_radius);

        let shadow = quad.shadow;

        if shadow.color.a > 0.0 {
            let shadow_bounds = shadow_extent;
            let shadow_clip = (!shadow_bounds.is_within(&clip_bounds)).then_some(mask);

            let radii = fill_border_radius
                .into_iter()
                .map(|radius| radius * transformation.scale_factor())
                .collect::<Vec<_>>();
            let (x, y, width, height) = (
                shadow_bounds.x as u32,
                shadow_bounds.y as u32,
                shadow_bounds.width as u32,
                shadow_bounds.height as u32,
            );
            // ewe: only the shadow's pixels inside this damage region. Each
            // pixel's value depends on its own position alone, so the part
            // computed here is exactly the part the clip mask let through
            // before — upstream computed the whole shadow (a panel's is
            // ~1.4 MP at 2×) for every region of every frame, then masked
            // all but the region away: 12.8 ms to raster a Quick settings
            // panel where 2.1 ms drew it without its shadow.
            let (x, y, width, height) = {
                let (x1, y1) = (x + width, y + height);
                let cx0 = (clip_bounds.x.max(0.0).floor() as u32).max(x);
                let cy0 = (clip_bounds.y.max(0.0).floor() as u32).max(y);
                let cx1 = ((clip_bounds.x + clip_bounds.width).max(0.0).ceil() as u32).min(x1);
                let cy1 = ((clip_bounds.y + clip_bounds.height).max(0.0).ceil() as u32).min(y1);
                (cx0, cy0, cx1.saturating_sub(cx0), cy1.saturating_sub(cy0))
            };
            self.shadow_px += (width as usize) * (height as usize);
            let half_width = physical_bounds.width / 2.0;
            let half_height = physical_bounds.height / 2.0;

            let colors = (y..y + height)
                .flat_map(|y| (x..x + width).map(move |x| (x as f32, y as f32)))
                .filter_map(|(x, y)| {
                    tiny_skia::Size::from_wh(half_width, half_height).map(
                        |size| {
                            let shadow_distance = rounded_box_sdf(
                                Vector::new(
                                    x - physical_bounds.position().x
                                        - (shadow.offset.x
                                            * transformation.scale_factor())
                                        - half_width,
                                    y - physical_bounds.position().y
                                        - (shadow.offset.y
                                            * transformation.scale_factor())
                                        - half_height,
                                ),
                                size,
                                &radii,
                            )
                            .max(0.0);
                            let shadow_alpha = 1.0
                                - smoothstep(
                                    -shadow.blur_radius
                                        * transformation.scale_factor(),
                                    shadow.blur_radius
                                        * transformation.scale_factor(),
                                    shadow_distance,
                                );

                            let mut color = into_color(shadow.color);
                            color.apply_opacity(shadow_alpha);

                            color.to_color_u8().premultiply()
                        },
                    )
                })
                .collect();

            if let Some(pixmap) = tiny_skia::IntSize::from_wh(width, height)
                .and_then(|size| {
                    tiny_skia::Pixmap::from_vec(
                        bytemuck::cast_vec(colors),
                        size,
                    )
                })
            {
                pixels.draw_pixmap(
                    x as i32,
                    y as i32,
                    pixmap.as_ref(),
                    &tiny_skia::PixmapPaint::default(),
                    tiny_skia::Transform::default(),
                    shadow_clip,
                );
            }
        }

        // ewe: the clip sees neither an edge nor a corner, only the ground: it
        // is the clip's rectangle in one colour. No mask to blend through (an
        // opaque colour is a plain memory fill), and nothing of a border.
        if let (false, Background::Color(color)) = (edges, background) {
            if let Some(ground) = tiny_skia::Rect::from_xywh(
                clip_bounds.x,
                clip_bounds.y,
                clip_bounds.width,
                clip_bounds.height,
            ) {
                fill_ground(pixels, ground, into_color(*color));
            }
            return;
        }

        pixels.fill_path(
            &path,
            &tiny_skia::Paint {
                shader: match background {
                    Background::Color(color) => {
                        tiny_skia::Shader::SolidColor(into_color(*color))
                    }
                    Background::Gradient(Gradient::Linear(linear)) => {
                        let (start, end) =
                            linear.angle.to_distance(&quad.bounds);

                        let stops: Vec<tiny_skia::GradientStop> = linear
                            .stops
                            .into_iter()
                            .flatten()
                            .map(|stop| {
                                tiny_skia::GradientStop::new(
                                    stop.offset,
                                    tiny_skia::Color::from_rgba(
                                        stop.color.b,
                                        stop.color.g,
                                        stop.color.r,
                                        stop.color.a,
                                    )
                                    .expect("Create color"),
                                )
                            })
                            .collect();

                        tiny_skia::LinearGradient::new(
                            tiny_skia::Point {
                                x: start.x,
                                y: start.y,
                            },
                            tiny_skia::Point { x: end.x, y: end.y },
                            if stops.is_empty() {
                                vec![tiny_skia::GradientStop::new(
                                    0.0,
                                    tiny_skia::Color::BLACK,
                                )]
                            } else {
                                stops
                            },
                            tiny_skia::SpreadMode::Pad,
                            tiny_skia::Transform::identity(),
                        )
                        .expect("Create linear gradient")
                    }
                },
                anti_alias: true,
                ..tiny_skia::Paint::default()
            },
            tiny_skia::FillRule::EvenOdd,
            transform,
            clip_mask,
        );

        if border_width > 0.0 {
            // Border path is offset by half the border width
            let border_bounds = Rectangle {
                x: quad.bounds.x + border_width / 2.0,
                y: quad.bounds.y + border_width / 2.0,
                width: quad.bounds.width - border_width,
                height: quad.bounds.height - border_width,
            };

            // Make sure the border radius is correct
            let mut border_radius = <[f32; 4]>::from(quad.border.radius);
            let mut is_simple_border = true;

            for radius in &mut border_radius {
                *radius = if *radius == 0.0 {
                    // Path should handle this fine
                    0.0
                } else if *radius > border_width / 2.0 {
                    *radius - border_width / 2.0
                } else {
                    is_simple_border = false;
                    0.0
                }
                .min(border_bounds.width / 2.0)
                .min(border_bounds.height / 2.0);
            }

            // Stroking a path works well in this case
            if is_simple_border {
                // ewe: no edge of the border in sight, nothing to stroke
                let (border_bounds, border_radius, edges) =
                    reach.cut(border_bounds, border_radius);
                if !edges {
                    return;
                }
                let border_path =
                    rounded_rectangle(border_bounds, border_radius);

                pixels.stroke_path(
                    &border_path,
                    &tiny_skia::Paint {
                        shader: tiny_skia::Shader::SolidColor(into_color(
                            quad.border.color,
                        )),
                        anti_alias: true,
                        ..tiny_skia::Paint::default()
                    },
                    &tiny_skia::Stroke {
                        width: border_width,
                        ..tiny_skia::Stroke::default()
                    },
                    transform,
                    clip_mask,
                );
            } else {
                // Draw corners that have too small border radii as having no border radius,
                // but mask them with the rounded rectangle with the correct border radius.
                let mut temp_pixmap = tiny_skia::Pixmap::new(
                    quad.bounds.width as u32,
                    quad.bounds.height as u32,
                )
                .unwrap();

                let mut quad_mask = tiny_skia::Mask::new(
                    quad.bounds.width as u32,
                    quad.bounds.height as u32,
                )
                .unwrap();

                let zero_bounds = Rectangle {
                    x: 0.0,
                    y: 0.0,
                    width: quad.bounds.width,
                    height: quad.bounds.height,
                };
                let path = rounded_rectangle(zero_bounds, fill_border_radius);

                quad_mask.fill_path(
                    &path,
                    tiny_skia::FillRule::EvenOdd,
                    true,
                    transform,
                );
                let path_bounds = Rectangle {
                    x: border_width / 2.0,
                    y: border_width / 2.0,
                    width: quad.bounds.width - border_width,
                    height: quad.bounds.height - border_width,
                };

                let border_radius_path =
                    rounded_rectangle(path_bounds, border_radius);

                temp_pixmap.stroke_path(
                    &border_radius_path,
                    &tiny_skia::Paint {
                        shader: tiny_skia::Shader::SolidColor(into_color(
                            quad.border.color,
                        )),
                        anti_alias: true,
                        ..tiny_skia::Paint::default()
                    },
                    &tiny_skia::Stroke {
                        width: border_width,
                        ..tiny_skia::Stroke::default()
                    },
                    transform,
                    Some(&quad_mask),
                );

                pixels.draw_pixmap(
                    quad.bounds.x as i32,
                    quad.bounds.y as i32,
                    temp_pixmap.as_ref(),
                    &tiny_skia::PixmapPaint::default(),
                    transform,
                    clip_mask,
                );
            }
        }
    }

    pub fn draw_text(
        &mut self,
        text: &Text,
        transformation: Transformation,
        pixels: &mut tiny_skia::PixmapMut<'_>,
        clip_mask: &mut tiny_skia::Mask,
        clip_bounds: Rectangle,
    ) {
        match text {
            Text::Paragraph {
                paragraph,
                position,
                color,
                clip_bounds: local_clip_bounds,
                transformation: local_transformation,
            } => {
                let transformation = transformation * *local_transformation;
                let Some(clip_bounds) = clip_bounds
                    .intersection(&(*local_clip_bounds * transformation))
                else {
                    return;
                };

                let physical_bounds =
                    Rectangle::new(*position, paragraph.min_bounds)
                        * transformation;

                if !clip_bounds.intersects(&physical_bounds) {
                    return;
                }

                let clip_mask = match physical_bounds.is_within(&clip_bounds) {
                    true => None,
                    false => {
                        adjust_clip_mask(clip_mask, clip_bounds);
                        Some(clip_mask as &_)
                    }
                };

                self.text_pipeline.draw_paragraph(
                    paragraph,
                    *position,
                    *color,
                    pixels,
                    clip_mask,
                    transformation,
                );
            }
            Text::Editor {
                editor,
                position,
                color,
                clip_bounds: local_clip_bounds,
                transformation: local_transformation,
            } => {
                let transformation = transformation * *local_transformation;
                let Some(clip_bounds) = clip_bounds
                    .intersection(&(*local_clip_bounds * transformation))
                else {
                    return;
                };

                let physical_bounds =
                    Rectangle::new(*position, editor.bounds) * transformation;

                if !clip_bounds.intersects(&physical_bounds) {
                    return;
                }

                let clip_mask = match physical_bounds.is_within(&clip_bounds) {
                    true => None,
                    false => {
                        adjust_clip_mask(clip_mask, clip_bounds);
                        Some(clip_mask as &_)
                    }
                };

                self.text_pipeline.draw_editor(
                    editor,
                    *position,
                    *color,
                    pixels,
                    clip_mask,
                    transformation,
                );
            }
            Text::Cached {
                content,
                bounds,
                color,
                size,
                line_height,
                font,
                align_x,
                align_y,
                shaping,
                clip_bounds: local_clip_bounds,
            } => {
                let physical_bounds = *local_clip_bounds * transformation;

                if !clip_bounds.intersects(&physical_bounds) {
                    return;
                }

                let clip_mask = match physical_bounds.is_within(&clip_bounds) {
                    true => None,
                    false => {
                        adjust_clip_mask(clip_mask, clip_bounds);
                        Some(clip_mask as &_)
                    }
                };

                self.text_pipeline.draw_cached(
                    content,
                    *bounds,
                    *color,
                    *size,
                    *line_height,
                    *font,
                    *align_x,
                    *align_y,
                    *shaping,
                    pixels,
                    clip_mask,
                    transformation,
                );
            }
            Text::Raw {
                raw,
                transformation: local_transformation,
            } => {
                let Some(buffer) = raw.buffer.upgrade() else {
                    return;
                };

                let transformation = transformation * *local_transformation;
                let (width, height) = buffer.size();

                let physical_bounds = Rectangle::new(
                    raw.position,
                    Size::new(
                        width.unwrap_or(clip_bounds.width),
                        height.unwrap_or(clip_bounds.height),
                    ),
                ) * transformation;

                if !clip_bounds.intersects(&physical_bounds) {
                    return;
                }

                let clip_mask = (!physical_bounds.is_within(&clip_bounds))
                    .then_some(clip_mask as &_);

                self.text_pipeline.draw_raw(
                    &buffer,
                    raw.position,
                    raw.color,
                    pixels,
                    clip_mask,
                    transformation,
                );
            }
        }
    }

    pub fn draw_primitive(
        &mut self,
        primitive: &Primitive,
        transformation: Transformation,
        pixels: &mut tiny_skia::PixmapMut<'_>,
        clip_mask: &mut tiny_skia::Mask,
        clip_bounds: Rectangle,
    ) {
        match primitive {
            Primitive::Fill { path, paint, rule } => {
                let physical_bounds = {
                    let bounds = path.bounds();

                    Rectangle {
                        x: bounds.x(),
                        y: bounds.y(),
                        width: bounds.width(),
                        height: bounds.height(),
                    } * transformation
                };

                if !clip_bounds.intersects(&physical_bounds) {
                    return;
                }

                let clip_mask = (!physical_bounds.is_within(&clip_bounds))
                    .then_some(clip_mask as &_);

                pixels.fill_path(
                    path,
                    paint,
                    *rule,
                    into_transform(transformation),
                    clip_mask,
                );
            }
            Primitive::Stroke {
                path,
                paint,
                stroke,
            } => {
                let physical_bounds = {
                    let bounds = path.bounds();

                    Rectangle {
                        x: bounds.x() - stroke.width / 2.0,
                        y: bounds.y() - stroke.width / 2.0,
                        width: bounds.width() + stroke.width,
                        height: bounds.height() + stroke.width,
                    } * transformation
                };

                if !clip_bounds.intersects(&physical_bounds) {
                    return;
                }

                let clip_mask = (!physical_bounds.is_within(&clip_bounds))
                    .then_some(clip_mask as &_);

                pixels.stroke_path(
                    path,
                    paint,
                    stroke,
                    into_transform(transformation),
                    clip_mask,
                );
            }
        }
    }

    pub fn draw_image(
        &mut self,
        image: &Image,
        _transformation: Transformation,
        _pixels: &mut tiny_skia::PixmapMut<'_>,
        _clip_mask: &mut tiny_skia::Mask,
        _clip_bounds: Rectangle,
    ) {
        match image {
            #[cfg(feature = "image")]
            Image::Raster { image, bounds, .. } => {
                let physical_bounds = *bounds * _transformation;

                if !_clip_bounds.intersects(&physical_bounds) {
                    return;
                }

                let clip_mask = (!physical_bounds.is_within(&_clip_bounds))
                    .then_some(_clip_mask as &_);

                let center = physical_bounds.center();
                let radians = f32::from(image.rotation);

                let transform = into_transform(_transformation).post_rotate_at(
                    radians.to_degrees(),
                    center.x,
                    center.y,
                );

                self.raster_pipeline.draw(
                    &image.handle,
                    image.filter_method,
                    *bounds,
                    image.opacity,
                    _pixels,
                    transform,
                    clip_mask,
                );
            }
            #[cfg(feature = "svg")]
            Image::Vector { svg, bounds, .. } => {
                let physical_bounds = *bounds * _transformation;

                if !_clip_bounds.intersects(&physical_bounds) {
                    return;
                }

                let clip_mask = (!physical_bounds.is_within(&_clip_bounds))
                    .then_some(_clip_mask as &_);

                let center = physical_bounds.center();
                let radians = f32::from(svg.rotation);

                let transform = into_transform(_transformation).post_rotate_at(
                    radians.to_degrees(),
                    center.x,
                    center.y,
                );

                self.vector_pipeline.draw(
                    &svg.handle,
                    svg.color,
                    *bounds,
                    svg.opacity,
                    _pixels,
                    transform,
                    clip_mask,
                );
            }
            #[cfg(not(feature = "image"))]
            Image::Raster { .. } => {
                log::warn!(
                    "Unsupported primitive in `iced_tiny_skia`: {image:?}",
                );
            }
            #[cfg(not(feature = "svg"))]
            Image::Vector { .. } => {
                log::warn!(
                    "Unsupported primitive in `iced_tiny_skia`: {image:?}",
                );
            }
        }
    }

    pub fn trim(&mut self) {
        self.text_pipeline.trim_cache();

        #[cfg(feature = "image")]
        self.raster_pipeline.trim_cache();

        #[cfg(feature = "svg")]
        self.vector_pipeline.trim_cache();
    }
}

pub fn into_color(color: Color) -> tiny_skia::Color {
    tiny_skia::Color::from_rgba(color.b, color.g, color.r, color.a)
        .expect("Convert color from iced to tiny_skia")
}

fn into_transform(transformation: Transformation) -> tiny_skia::Transform {
    let translation = transformation.translation();

    tiny_skia::Transform {
        sx: transformation.scale_factor(),
        kx: 0.0,
        ky: 0.0,
        sy: transformation.scale_factor(),
        tx: translation.x,
        ty: translation.y,
    }
}

fn rounded_rectangle(
    bounds: Rectangle,
    border_radius: [f32; 4],
) -> tiny_skia::Path {
    let [top_left, top_right, bottom_right, bottom_left] = border_radius;

    if top_left == 0.0
        && top_right == 0.0
        && bottom_right == 0.0
        && bottom_left == 0.0
    {
        return tiny_skia::PathBuilder::from_rect(
            tiny_skia::Rect::from_xywh(
                bounds.x,
                bounds.y,
                bounds.width,
                bounds.height,
            )
            .expect("Build quad rectangle"),
        );
    }

    if top_left == top_right
        && top_left == bottom_right
        && top_left == bottom_left
        && top_left == bounds.width / 2.0
        && top_left == bounds.height / 2.0
    {
        return tiny_skia::PathBuilder::from_circle(
            bounds.x + bounds.width / 2.0,
            bounds.y + bounds.height / 2.0,
            top_left,
        )
        .expect("Build circle path");
    }

    let mut builder = tiny_skia::PathBuilder::new();

    builder.move_to(bounds.x + top_left, bounds.y);
    builder.line_to(bounds.x + bounds.width - top_right, bounds.y);

    if top_right > 0.0 {
        arc_to(
            &mut builder,
            bounds.x + bounds.width - top_right,
            bounds.y,
            bounds.x + bounds.width,
            bounds.y + top_right,
            top_right,
        );
    }

    maybe_line_to(
        &mut builder,
        bounds.x + bounds.width,
        bounds.y + bounds.height - bottom_right,
    );

    if bottom_right > 0.0 {
        arc_to(
            &mut builder,
            bounds.x + bounds.width,
            bounds.y + bounds.height - bottom_right,
            bounds.x + bounds.width - bottom_right,
            bounds.y + bounds.height,
            bottom_right,
        );
    }

    maybe_line_to(
        &mut builder,
        bounds.x + bottom_left,
        bounds.y + bounds.height,
    );

    if bottom_left > 0.0 {
        arc_to(
            &mut builder,
            bounds.x + bottom_left,
            bounds.y + bounds.height,
            bounds.x,
            bounds.y + bounds.height - bottom_left,
            bottom_left,
        );
    }

    maybe_line_to(&mut builder, bounds.x, bounds.y + top_left);

    if top_left > 0.0 {
        arc_to(
            &mut builder,
            bounds.x,
            bounds.y + top_left,
            bounds.x + top_left,
            bounds.y,
            top_left,
        );
    }

    builder.finish().expect("Build rounded rectangle path")
}

fn maybe_line_to(path: &mut tiny_skia::PathBuilder, x: f32, y: f32) {
    if path.last_point() != Some(tiny_skia::Point { x, y }) {
        path.line_to(x, y);
    }
}

fn arc_to(
    path: &mut tiny_skia::PathBuilder,
    x_from: f32,
    y_from: f32,
    x_to: f32,
    y_to: f32,
    radius: f32,
) {
    let svg_arc = kurbo::SvgArc {
        from: kurbo::Point::new(f64::from(x_from), f64::from(y_from)),
        to: kurbo::Point::new(f64::from(x_to), f64::from(y_to)),
        radii: kurbo::Vec2::new(f64::from(radius), f64::from(radius)),
        x_rotation: 0.0,
        large_arc: false,
        sweep: true,
    };

    match kurbo::Arc::from_svg_arc(&svg_arc) {
        Some(arc) => {
            arc.to_cubic_beziers(0.1, |p1, p2, p| {
                path.cubic_to(
                    p1.x as f32,
                    p1.y as f32,
                    p2.x as f32,
                    p2.y as f32,
                    p.x as f32,
                    p.y as f32,
                );
            });
        }
        None => {
            path.line_to(x_to, y_to);
        }
    }
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let x = ((x - a) / (b - a)).clamp(0.0, 1.0);

    x * x * (3.0 - 2.0 * x)
}

fn rounded_box_sdf(
    to_center: Vector,
    size: tiny_skia::Size,
    radii: &[f32],
) -> f32 {
    let radius = match (to_center.x > 0.0, to_center.y > 0.0) {
        (true, true) => radii[2],
        (true, false) => radii[1],
        (false, true) => radii[3],
        (false, false) => radii[0],
    };

    let x = (to_center.x.abs() - size.width() + radius).max(0.0);
    let y = (to_center.y.abs() - size.height() + radius).max(0.0);

    (x.powf(2.0) + y.powf(2.0)).sqrt() - radius
}

/// ewe: the rectangle a quad's shadow covers (offset, grown by its blur), in
/// the quad's own coordinates.
pub fn shadow_bounds(quad: &Quad) -> Rectangle {
    let shadow = quad.shadow;
    Rectangle {
        x: quad.bounds.x + shadow.offset.x - shadow.blur_radius,
        y: quad.bounds.y + shadow.offset.y - shadow.blur_radius,
        width: quad.bounds.width + shadow.blur_radius * 2.0,
        height: quad.bounds.height + shadow.blur_radius * 2.0,
    }
}

/// The clip a mask was last filled with, so consecutive primitives clipped
/// by the same bounds (every row that straddles a scrolling list's edge, each
/// of its cells, glyph runs and icons) fill it once, not once each: filling
/// a rectangle the size of the viewport into a mask the size of the window
/// costs about as much as drawing the viewport, and a scrolling grid did it
/// sixty times a frame. The memory is keyed by the mask it describes (its
/// pixel buffer): two windows drawn in turn on one thread have two masks,
/// and what was filled into one says nothing about the other. The generation
/// changes whenever a mask is (re)made ([`reset_clip_mask`]), since a fresh
/// mask is empty whatever this remembers — and a new mask may well get the
/// address an old one had.
static CLIP_GENERATION: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);

/// Generation, the mask (by its buffer's address and size), the bounds.
type LastClip = (u64, (usize, u32, u32), Rectangle);

thread_local! {
    static LAST_CLIP: std::cell::Cell<Option<LastClip>> =
        const { std::cell::Cell::new(None) };
}

/// What tells one live mask from another.
fn mask_key(mask: &tiny_skia::Mask) -> (usize, u32, u32) {
    (mask.data().as_ptr() as usize, mask.width(), mask.height())
}

/// A clip mask was created or resized: whatever was filled before is gone.
pub fn reset_clip_mask() {
    let _ = CLIP_GENERATION.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    LAST_CLIP.with(|last| last.set(None));
}

pub fn adjust_clip_mask(clip_mask: &mut tiny_skia::Mask, bounds: Rectangle) {
    let generation =
        CLIP_GENERATION.load(std::sync::atomic::Ordering::SeqCst);
    let mask = mask_key(clip_mask);
    let key = (generation, mask, bounds);
    let last = LAST_CLIP.with(|last| last.replace(Some(key)));
    if last == Some(key) {
        return;
    }
    match last {
        // ewe: this mask holds one rectangle and nothing else, so only that
        // is wiped. Every text and icon with a clip of its own (a list row's
        // cut-off title, its second line, its glyph) changes the clip, and
        // wiping the whole mask each time cost 5 MB of writes a piece on a
        // 2880 × 1800 window: 100 ms a frame for a scrolling list.
        Some((g, m, held)) if g == generation && m == mask => {
            wipe(clip_mask, held);
        }
        _ => clip_mask.clear(),
    }

    let path = {
        let mut builder = tiny_skia::PathBuilder::new();
        builder.push_rect(
            tiny_skia::Rect::from_xywh(
                bounds.x,
                bounds.y,
                bounds.width,
                bounds.height,
            )
            .unwrap(),
        );

        builder.finish().unwrap()
    };

    clip_mask.fill_path(
        &path,
        tiny_skia::FillRule::EvenOdd,
        false,
        tiny_skia::Transform::default(),
    );
}

/// ewe: the clip in pieces, cut at whole pixels: the part of it that sees only
/// the quad's ground, and what is above, below, left and right of that. None
/// when that is not worth it: a small clip, little ground, a gradient, or a
/// quad the clip cuts nowhere.
fn split(
    quad: &Quad,
    background: &Background,
    transformation: Transformation,
    clip: Rectangle,
) -> Option<[Option<Rectangle>; 5]> {
    /// Fewer pixels than this are drawn faster than they are split.
    const WORTH: f32 = 32.0 * 1024.0;

    if !matches!(background, Background::Color(_))
        || clip.width * clip.height < WORTH
    {
        return None;
    }
    let bounds = quad.bounds * transformation;
    let [tl, tr, br, bl] = <[f32; 4]>::from(quad.border.radius).map(|r| {
        r.min(quad.bounds.width / 2.0)
            .min(quad.bounds.height / 2.0)
            .max(0.0)
            * transformation.scale_factor()
    });
    // past the corners' curves, the border, and what [`Reach`] keeps clear
    let rim = quad.border.width * 2.0 * transformation.scale_factor() + 4.0;
    let x0 = (bounds.x + tl.max(bl) + rim).ceil().max(clip.x.ceil());
    let y0 = (bounds.y + tl.max(tr) + rim).ceil().max(clip.y.ceil());
    let (right, bottom) = (clip.x + clip.width, clip.y + clip.height);
    let x1 = (bounds.x + bounds.width - tr.max(br) - rim)
        .floor()
        .min(right.floor());
    let y1 = (bounds.y + bounds.height - bl.max(br) - rim)
        .floor()
        .min(bottom.floor());
    if x1 <= x0 || y1 <= y0 || (x1 - x0) * (y1 - y0) < WORTH {
        return None;
    }
    // all ground but a sliver of a pixel: there is no edge to keep apart
    if x0 - clip.x < 1.0
        && y0 - clip.y < 1.0
        && right - x1 < 1.0
        && bottom - y1 < 1.0
    {
        return None;
    }
    let piece = |x0: f32, y0: f32, x1: f32, y1: f32| {
        (x1 > x0 && y1 > y0).then(|| Rectangle {
            x: x0,
            y: y0,
            width: x1 - x0,
            height: y1 - y0,
        })
    };
    Some([
        piece(x0, y0, x1, y1),
        piece(clip.x, clip.y, right, y0),
        piece(clip.x, y1, right, bottom),
        piece(clip.x, y0, x0, y1),
        piece(x1, y0, right, y1),
    ])
}

/// ewe: `rect` (in pixels) in one colour, exactly the pixels a clip mask of
/// that rectangle lets through ([`adjust_clip_mask`]).
fn fill_ground(
    pixels: &mut tiny_skia::PixmapMut<'_>,
    rect: tiny_skia::Rect,
    color: tiny_skia::Color,
) {
    pixels.fill_path(
        &tiny_skia::PathBuilder::from_rect(rect),
        &tiny_skia::Paint {
            shader: tiny_skia::Shader::SolidColor(color),
            anti_alias: false,
            ..tiny_skia::Paint::default()
        },
        tiny_skia::FillRule::EvenOdd,
        tiny_skia::Transform::identity(),
        None,
    );
}

/// ewe: what a clip can show of a rounded rectangle.
struct Reach {
    /// The clip, in the rectangle's own coordinates.
    clip: Rectangle,
    /// How far outside the clip a cut side goes: further than the border and
    /// the antialiasing of an edge there reach back in.
    margin: f32,
}

impl Reach {
    /// The rectangle with the sides far outside the clip moved in to just
    /// outside it, and the corners those sides had squared; whether any side
    /// kept its place. Inside the clip the two look the same, pixel for
    /// pixel: a side moves only when the clip sees neither it nor the curve
    /// of a corner on it, and never into the curve of the corners opposite.
    fn cut(
        &self,
        bounds: Rectangle,
        radii: [f32; 4],
    ) -> (Rectangle, [f32; 4], bool) {
        let [tl, tr, br, bl] = radii;
        let (mut x0, mut y0) = (bounds.x, bounds.y);
        let (mut x1, mut y1) =
            (bounds.x + bounds.width, bounds.y + bounds.height);
        let (left, right) = (tl.max(bl), tr.max(br));
        let (top, bottom) = (tl.max(tr), bl.max(br));

        let min_x = self.clip.x - self.margin;
        let min_y = self.clip.y - self.margin;
        let max_x = self.clip.x + self.clip.width + self.margin;
        let max_y = self.clip.y + self.clip.height + self.margin;
        // where the straight run between two corners starts and ends
        let (run_x0, run_x1) = (x0 + left, x1 - right);
        let (run_y0, run_y1) = (y0 + top, y1 - bottom);

        let cut_left = min_x > x0 && run_x0 <= min_x && min_x < run_x1;
        let cut_right = max_x < x1 && max_x <= run_x1 && run_x0 < max_x;
        let cut_top = min_y > y0 && run_y0 <= min_y && min_y < run_y1;
        let cut_bottom = max_y < y1 && max_y <= run_y1 && run_y0 < max_y;
        if cut_left {
            x0 = min_x;
        }
        if cut_right {
            x1 = max_x;
        }
        if cut_top {
            y0 = min_y;
        }
        if cut_bottom {
            y1 = max_y;
        }
        let corner = |radius: f32, cut: bool| if cut { 0.0 } else { radius };
        let cut = Rectangle {
            x: x0,
            y: y0,
            width: if cut_left || cut_right {
                x1 - x0
            } else {
                bounds.width
            },
            height: if cut_top || cut_bottom {
                y1 - y0
            } else {
                bounds.height
            },
        };
        (
            cut,
            [
                corner(tl, cut_top || cut_left),
                corner(tr, cut_top || cut_right),
                corner(br, cut_bottom || cut_right),
                corner(bl, cut_bottom || cut_left),
            ],
            !(cut_left && cut_right && cut_top && cut_bottom),
        )
    }
}

/// Every pixel `bounds` touches, and one around it, back to nothing.
fn wipe(mask: &mut tiny_skia::Mask, bounds: Rectangle) {
    let (width, height) = (mask.width() as usize, mask.height() as usize);
    let span = |from: f32, length: f32, most: usize| {
        let start = (from.floor() - 1.0).max(0.0) as usize;
        let end = ((from + length).ceil() + 1.0).max(0.0) as usize;
        (start.min(most), end.min(most))
    };
    let (x0, x1) = span(bounds.x, bounds.width, width);
    let (y0, y1) = span(bounds.y, bounds.height, height);
    if x0 >= x1 {
        return;
    }
    for row in mask.data_mut()[y0 * width..y1 * width].chunks_exact_mut(width) {
        row[x0..x1].fill(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ewe: a quad drawn region by region is the quad drawn at once, as
    /// upstream draws it (the whole path through the mask).
    #[test]
    fn a_quad_drawn_in_pieces_looks_the_same() {
        const EDGE: u32 = 420;
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = |most: f32| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % 10_000) as f32 / 10_000.0 * most
        };
        let (mut in_pieces, mut wholly) = (0, 0);
        for case in 0..240 {
            let scale = [1.0, 1.25, 1.5, 1.8, 2.0][case % 5];
            let transformation = Transformation::scale(scale);
            let logical = EDGE as f32 / scale;
            let bounds = Rectangle {
                x: next(60.0) - 30.0,
                y: next(60.0) - 30.0,
                width: logical * (0.7 + next(0.6)),
                height: logical * (0.7 + next(0.6)),
            };
            let mut quad = Quad {
                bounds,
                ..Quad::default()
            };
            quad.border.radius = next(24.0).into();
            quad.border.width = [0.0, 1.0, 2.0][case % 3];
            quad.border.color = Color::from_rgba(0.9, 0.9, 0.9, 0.3);
            let ground = Color::from_rgba(
                0.2,
                0.5,
                0.9,
                if case % 2 == 0 { 1.0 } else { 0.6 },
            );
            let background = Background::Color(ground);
            let mut clip = Rectangle {
                x: next(80.0),
                y: next(80.0),
                width: 200.0 + next(140.0),
                height: 200.0 + next(140.0),
            };
            if case % 4 == 3 {
                // the whole quad in sight: upstream draws it without the mask
                clip = Rectangle::with_size(Size::new(EDGE as f32, EDGE as f32));
                quad.bounds.x = 4.0 + next(6.0);
                quad.bounds.y = 4.0 + next(6.0);
                quad.bounds.width = logical * (0.6 + next(0.3));
                quad.bounds.height = logical * (0.6 + next(0.3));
            }
            let bounds = quad.bounds;
            let inside = (bounds * transformation).is_within(&clip);
            wholly += usize::from(inside);
            let mut mask = tiny_skia::Mask::new(EDGE, EDGE).unwrap();
            let base = tiny_skia::Color::from_rgba8(40, 90, 13, 255);

            reset_clip_mask();
            adjust_clip_mask(&mut mask, clip);
            let mut whole = tiny_skia::Pixmap::new(EDGE, EDGE).unwrap();
            whole.fill(base);
            let transform = into_transform(transformation);
            whole.fill_path(
                &rounded_rectangle(bounds, quad.border.radius.into()),
                &tiny_skia::Paint {
                    shader: tiny_skia::Shader::SolidColor(into_color(ground)),
                    anti_alias: true,
                    ..tiny_skia::Paint::default()
                },
                tiny_skia::FillRule::EvenOdd,
                transform,
                (!inside).then_some(&mask),
            );
            let w = quad.border.width;
            let radius = quad.border.radius.top_left;
            if w > 0.0 {
                if radius <= w / 2.0 && radius > 0.0 {
                    continue;
                }
                whole.stroke_path(
                    &rounded_rectangle(
                        Rectangle {
                            x: bounds.x + w / 2.0,
                            y: bounds.y + w / 2.0,
                            width: bounds.width - w,
                            height: bounds.height - w,
                        },
                        [(radius - w / 2.0).max(0.0); 4],
                    ),
                    &tiny_skia::Paint {
                        shader: tiny_skia::Shader::SolidColor(into_color(
                            quad.border.color,
                        )),
                        anti_alias: true,
                        ..tiny_skia::Paint::default()
                    },
                    &tiny_skia::Stroke {
                        width: w,
                        ..tiny_skia::Stroke::default()
                    },
                    transform,
                    (!inside).then_some(&mask),
                );
            }

            reset_clip_mask();
            adjust_clip_mask(&mut mask, clip);
            let mut pieces = tiny_skia::Pixmap::new(EDGE, EDGE).unwrap();
            pieces.fill(base);
            Engine::new().draw_quad(
                &quad,
                &background,
                transformation,
                &mut pieces.as_mut(),
                &mut mask,
                clip,
            );
            in_pieces += usize::from(
                split(&quad, &background, transformation, clip).is_some(),
            );
            let off = whole
                .data()
                .iter()
                .zip(pieces.data())
                .map(|(a, b)| a.abs_diff(*b))
                .max()
                .unwrap_or(0);
            assert!(off == 0, "case {case}: off by {off}: {quad:?} {clip:?} at {scale}");
        }
        assert!(in_pieces > 60, "only {in_pieces} cases were split");
        assert!(wholly > 40, "only {wholly} quads were wholly in sight");
    }

    /// ewe: a quad cut to its clip is the quad, pixel for pixel: grounds
    /// larger than the clip, cards across its edge, pills and circles, with
    /// and without a border, at whole and broken scales.
    #[test]
    fn a_quad_cut_to_its_clip_looks_the_same() {
        const EDGE: u32 = 160;
        // a small generator of its own: the same cases on every run
        let mut state = 0x2545_f491_4f6c_dd1du64;
        let mut next = |most: f32| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % 10_000) as f32 / 10_000.0 * most
        };
        let colour = |r, g, b, a| tiny_skia::Paint {
            shader: tiny_skia::Shader::SolidColor(
                tiny_skia::Color::from_rgba(r, g, b, a).unwrap(),
            ),
            anti_alias: true,
            ..tiny_skia::Paint::default()
        };
        let (mut cut_sides, mut grounds) = (0, 0);
        for case in 0..1500 {
            let scale = [1.0, 1.25, 1.5, 1.8, 2.0][case % 5];
            let logical = EDGE as f32 / scale;
            let bounds = Rectangle {
                x: next(logical) - logical / 2.0,
                y: next(logical) - logical / 2.0,
                width: 1.0 + next(logical * 1.6),
                height: 1.0 + next(logical * 1.6),
            };
            let most = (bounds.width / 2.0).min(bounds.height / 2.0);
            let radii = match case % 4 {
                0 => [0.0; 4],
                1 => [next(16.0).min(most); 4],
                2 => [most; 4],
                _ => [
                    next(most),
                    next(most),
                    next(most),
                    next(most),
                ],
            };
            let border = [0.0f32, 1.0, 2.5][case % 3].min(most);
            let clip = Rectangle {
                x: next(110.0),
                y: next(110.0),
                width: 1.0 + next(50.0),
                height: 1.0 + next(50.0),
            };
            let reach = Reach {
                clip: Rectangle {
                    x: clip.x / scale,
                    y: clip.y / scale,
                    width: clip.width / scale,
                    height: clip.height / scale,
                },
                margin: border + 2.0 / scale,
            };
            if !clip.intersects(&(bounds * Transformation::scale(scale))) {
                continue;
            }
            let transform = tiny_skia::Transform::from_scale(scale, scale);
            let mut mask = tiny_skia::Mask::new(EDGE, EDGE).unwrap();
            reset_clip_mask();
            adjust_clip_mask(&mut mask, clip);

            let alpha = if case % 7 < 4 { 1.0 } else { 0.7 };
            let mut draw = |cut: bool| {
                let mut pixels = tiny_skia::Pixmap::new(EDGE, EDGE).unwrap();
                // something below it, so a blend shows
                pixels.fill(tiny_skia::Color::from_rgba8(40, 90, 13, 255));
                let (b, r, edges) = if cut {
                    reach.cut(bounds, radii)
                } else {
                    (bounds, radii, true)
                };
                if edges {
                    pixels.fill_path(
                        &rounded_rectangle(b, r),
                        &colour(0.2, 0.5, 0.9, alpha),
                        tiny_skia::FillRule::EvenOdd,
                        transform,
                        Some(&mask),
                    );
                } else {
                    grounds += 1;
                    fill_ground(
                        &mut pixels.as_mut(),
                        tiny_skia::Rect::from_xywh(
                            clip.x,
                            clip.y,
                            clip.width,
                            clip.height,
                        )
                        .unwrap(),
                        tiny_skia::Color::from_rgba(0.2, 0.5, 0.9, alpha)
                            .unwrap(),
                    );
                }
                if border > 0.0 {
                    let inner = Rectangle {
                        x: bounds.x + border / 2.0,
                        y: bounds.y + border / 2.0,
                        width: bounds.width - border,
                        height: bounds.height - border,
                    };
                    let radii = radii.map(|r| (r - border / 2.0).max(0.0));
                    let (b, r, edges) = if cut {
                        reach.cut(inner, radii)
                    } else {
                        (inner, radii, true)
                    };
                    if edges {
                        pixels.stroke_path(
                            &rounded_rectangle(b, r),
                            &colour(0.9, 0.9, 0.9, 0.4),
                            &tiny_skia::Stroke {
                                width: border,
                                ..tiny_skia::Stroke::default()
                            },
                            transform,
                            Some(&mask),
                        );
                    }
                }
                pixels
            };
            let (whole, part) = (draw(false), draw(true));
            let off = whole
                .data()
                .iter()
                .zip(part.data())
                .map(|(a, b)| a.abs_diff(*b))
                .max()
                .unwrap_or(0);
            assert!(
                off == 0,
                "case {case}: off by {off}: {bounds:?} {radii:?} border {border} clip {clip:?} at {scale}"
            );
            let (b, _, _) = reach.cut(bounds, radii);
            cut_sides += usize::from(b != bounds);
        }
        assert!(cut_sides > 200, "only {cut_sides} cases were cut");
        assert!(grounds > 50, "only {grounds} cases were all ground");
    }

    /// ewe: only the last clip is wiped, and that is all there was to wipe.
    #[test]
    fn a_new_clip_leaves_nothing_of_the_one_before() {
        let mut m = tiny_skia::Mask::new(120, 90).unwrap();
        reset_clip_mask();
        let clip = |x: f32, y: f32, width: f32, height: f32| Rectangle {
            x,
            y,
            width,
            height,
        };
        for bounds in [
            clip(0.0, 0.0, 120.0, 90.0),
            clip(10.4, 7.6, 33.3, 20.5),
            clip(80.5, 60.5, 60.0, 60.0),
            clip(-5.0, -5.0, 20.2, 20.2),
            clip(50.0, 40.0, 0.4, 0.4),
            clip(0.5, 88.5, 119.0, 1.5),
        ] {
            adjust_clip_mask(&mut m, bounds);
            let mut fresh = tiny_skia::Mask::new(120, 90).unwrap();
            fresh.fill_path(
                &tiny_skia::PathBuilder::from_rect(
                    tiny_skia::Rect::from_xywh(
                        bounds.x,
                        bounds.y,
                        bounds.width,
                        bounds.height,
                    )
                    .unwrap(),
                ),
                tiny_skia::FillRule::EvenOdd,
                false,
                tiny_skia::Transform::default(),
            );
            assert!(m.data() == fresh.data(), "{bounds:?}");
        }
    }

    fn covered(m: &tiny_skia::Mask) -> usize {
        m.data().iter().filter(|&&v| v > 0).count()
    }

    /// ewe: two windows drawn in turn on one thread have two masks; filling
    /// one must never count as filling the other.
    #[test]
    fn the_clip_cache_is_per_mask() {
        let mut a = tiny_skia::Mask::new(100, 100).unwrap();
        let mut b = tiny_skia::Mask::new(100, 100).unwrap();
        reset_clip_mask();
        let full = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 100.0,
            height: 100.0,
        };
        let small = Rectangle {
            x: 10.0,
            y: 10.0,
            width: 20.0,
            height: 20.0,
        };
        // window B's last frame ended on a small clip
        adjust_clip_mask(&mut b, small);
        assert_eq!(covered(&b), 400);
        // window A draws a layer clipped to the whole window
        adjust_clip_mask(&mut a, full);
        assert_eq!(covered(&a), 10_000);
        // window B asks for the whole window: its own mask is still the
        // small clip, so it is filled (10 000), not skipped (400)
        adjust_clip_mask(&mut b, full);
        assert_eq!(covered(&b), 10_000);
        // the same mask, the same bounds again: skipped (the pixels stay)
        adjust_clip_mask(&mut b, full);
        assert_eq!(covered(&b), 10_000);
        // a remade mask is empty whatever was remembered about its address
        reset_clip_mask();
        let mut c = tiny_skia::Mask::new(100, 100).unwrap();
        adjust_clip_mask(&mut c, full);
        assert_eq!(covered(&c), 10_000);
    }
}
