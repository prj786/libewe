//! Measuring a view before its surface exists: a content-sized surface (a
//! panel, a dock, a popup) opens at its content's size, so its first frame is
//! already right ("measure, then open").
//!
//! Layout needs a renderer only for text, and text is laid out by iced's one
//! font system whichever renderer draws it, so a software renderer that never
//! draws measures exactly what the surface's own renderer (tiny-skia or wgpu)
//! will lay out. The ewe fonts are loaded into that font system at start
//! ([`load_fonts`]), before any surface exists.

use std::borrow::Cow;
use std::cell::RefCell;

use iced::advanced::layout::Limits;
use iced::advanced::widget::Tree;
use iced::{Pixels, Size};

use crate::{Element, Renderer, font};

thread_local! {
    static RENDERER: RefCell<Option<Renderer>> = const { RefCell::new(None) };
}

/// iced's default text size (the runtime sets no other).
const DEFAULT_TEXT_SIZE: f32 = 16.0;

/// Put the ewe faces in iced's font system now, so text measured before the
/// first surface opens is measured in Geist (the compositor loads them again
/// when it starts; the font system skips a face it already holds).
pub(crate) fn load_fonts() {
    let mut fs = iced_graphics::text::font_system().write().expect("font system");
    for face in font::FILES {
        fs.load_font(Cow::Borrowed(*face));
    }
}

/// The size `element` lays out at within `max` — its natural size when its
/// root is `Shrink`, `max` along a `Fill` axis. A shell measures with it too:
/// the desktop host keeps a dragged widget inside its output by the card's
/// size, which only a layout knows.
pub fn measure<M>(mut element: Element<'_, M>, max: Size) -> Size {
    RENDERER.with(|cell| {
        let mut slot = cell.borrow_mut();
        let renderer = slot.get_or_insert_with(|| {
            iced_renderer::fallback::Renderer::Secondary(iced_tiny_skia::Renderer::new(
                font::SANS,
                Pixels(DEFAULT_TEXT_SIZE),
            ))
        });
        let mut tree = Tree::new(element.as_widget());
        let node = element.as_widget_mut().layout(&mut tree, renderer, &Limits::new(Size::ZERO, max));
        node.size()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widget::{column, container, space};

    #[test]
    fn a_shrink_view_measures_its_content_and_a_fill_one_takes_the_room() {
        load_fonts();
        let s = crate::theme::tokens().size;
        let boxed: Element<'_, ()> =
            container(space().width(s.panel_sm).height(s.control_lg)).padding(s.space_s).into();
        let m = measure(boxed, Size::new(1920.0, 1080.0));
        assert_eq!(m, Size::new(s.panel_sm + 2.0 * s.space_s, s.control_lg + 2.0 * s.space_s));
        let fill: Element<'_, ()> = column![space().width(iced::Length::Fill).height(s.control_lg)].into();
        assert_eq!(measure(fill, Size::new(800.0, 600.0)).width, 800.0);
    }

    #[test]
    fn text_is_measured_in_geist() {
        load_fonts();
        let label: Element<'_, ()> = crate::typography::body("Quick settings").into();
        let m = measure(label, Size::new(1920.0, 1080.0));
        assert!(m.width > 0.0 && m.height > 0.0, "{m:?}");
    }
}
