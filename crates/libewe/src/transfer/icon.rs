//! Drawing a drag icon from a widget: the preview chip of
//! [`crate::widget::drag_area`] rendered off screen with iced's software
//! renderer, at the window's scale, so the picture under the pointer is the
//! same chip the person saw before the drag left the window.

use std::time::Instant;

use iced::advanced::renderer::{Headless, Style};
use iced::advanced::widget::Tree;
use iced::advanced::{Clipboard, Renderer as _, Shell, layout};
use iced::{Color, Event, Pixels, Point, Rectangle, Size, mouse, window};

use super::DragIcon;
use crate::theme;
use crate::{Element, Renderer, font};

/// The largest icon drawn, in logical pixels.
const MAX: f32 = 512.0;

struct NoClipboard;

impl Clipboard for NoClipboard {
    fn read(&self, _: iced::advanced::clipboard::Kind) -> Option<String> {
        None
    }
    fn write(&mut self, _: iced::advanced::clipboard::Kind, _: String) {}
}

/// Render `element` at its natural size with `scale` device pixels per
/// logical pixel. `hotspot` is where the pointer sits, in logical pixels from
/// the icon's top-left (negative puts the icon beside the pointer).
pub(crate) fn render<'a, M: 'a>(element: Element<'a, M>, scale: u32, hotspot: (f32, f32)) -> Option<DragIcon> {
    let scale = scale.max(1);
    let t = theme::tokens();
    let mut renderer = iced::futures::executor::block_on(<Renderer as Headless>::new(
        font::SANS,
        Pixels(t.size.font_md),
        Some("tiny-skia"),
    ))?;
    let theme = theme::current();
    let mut element = element;
    let mut tree = Tree::new(&element);
    let limits = layout::Limits::new(Size::ZERO, Size::new(MAX, MAX));
    let node = element.as_widget_mut().layout(&mut tree, &renderer, &limits);
    let size = Size::new(node.size().width.ceil(), node.size().height.ceil());
    if size.width < 1.0 || size.height < 1.0 {
        return None;
    }
    let viewport = Rectangle::with_size(size);
    let layout = layout::Layout::new(&node);
    // widgets settle their look on RedrawRequested
    let mut messages: Vec<M> = Vec::new();
    let mut shell = Shell::new(&mut messages);
    element.as_widget_mut().update(
        &mut tree,
        &Event::Window(window::Event::RedrawRequested(Instant::now())),
        layout,
        mouse::Cursor::Unavailable,
        &renderer,
        &mut NoClipboard,
        &mut shell,
        &viewport,
    );
    renderer.reset(viewport);
    let style = Style { text_color: theme::color(theme.tokens().color.text_primary) };
    element.as_widget().draw(&tree, &mut renderer, &theme, &style, layout, mouse::Cursor::Unavailable, &viewport);
    let physical = Size::new((size.width * scale as f32) as u32, (size.height * scale as f32) as u32);
    let mut rgba = renderer.screenshot(physical, scale as f32, Color::TRANSPARENT);
    if rgba.len() != (physical.width * physical.height * 4) as usize {
        return None;
    }
    // the software renderer's pixels are premultiplied; the icon is straight
    for px in rgba.as_chunks_mut::<4>().0 {
        let a = px[3] as u32;
        if a > 0 && a < 255 {
            for c in &mut px[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    let Point { x, y } = Point::new(hotspot.0 * scale as f32, hotspot.1 * scale as f32);
    Some(DragIcon { width: physical.width, height: physical.height, rgba, hotspot: (x as i32, y as i32), scale })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widget::{container, text};

    fn load_fonts() {
        let mut fs = iced::advanced::graphics::text::font_system().write().expect("font system");
        for f in font::FILES {
            fs.load_font(std::borrow::Cow::Borrowed(*f));
        }
    }

    #[test]
    fn a_chip_renders_at_scale_with_a_transparent_margin() {
        load_fonts();
        let t = theme::tokens();
        let element: Element<'_, ()> =
            container(text("report.pdf")).padding(t.size.space_s).class(crate::theme::Container::Lifted).into();
        let icon = render(element, 2, (-4.0, -4.0)).expect("an icon");
        assert_eq!(icon.scale, 2);
        assert!(icon.width > 40 && icon.height > 20, "{}x{}", icon.width, icon.height);
        assert_eq!(icon.rgba.len(), (icon.width * icon.height * 4) as usize);
        assert_eq!(icon.hotspot, (-8, -8));
        // the rounded corner stays see-through, the middle is painted
        assert_eq!(icon.rgba[3], 0, "the corner pixel is transparent");
        let mid = ((icon.height / 2) * icon.width + icon.width / 2) as usize * 4;
        assert_eq!(icon.rgba[mid + 3], 255, "the middle is opaque");
    }
}
