use crate::core::image as raster;
use crate::core::{Rectangle, Size};
use crate::graphics;

use rustc_hash::{FxHashMap, FxHashSet};
use std::cell::RefCell;
use std::collections::hash_map;

#[derive(Debug)]
pub struct Pipeline {
    cache: RefCell<Cache>,
}

impl Pipeline {
    pub fn new() -> Self {
        Self {
            cache: RefCell::new(Cache::default()),
        }
    }

    pub fn load(
        &self,
        handle: &raster::Handle,
    ) -> Result<raster::Allocation, raster::Error> {
        let mut cache = self.cache.borrow_mut();
        let image = cache.allocate(handle)?;

        #[allow(unsafe_code)]
        Ok(unsafe {
            raster::allocate(handle, Size::new(image.width(), image.height()))
        })
    }

    pub fn dimensions(&self, handle: &raster::Handle) -> Option<Size<u32>> {
        let mut cache = self.cache.borrow_mut();
        let image = cache.allocate(handle).ok()?;

        Some(Size::new(image.width(), image.height()))
    }

    pub fn draw(
        &mut self,
        handle: &raster::Handle,
        filter_method: raster::FilterMethod,
        bounds: Rectangle,
        opacity: f32,
        pixels: &mut tiny_skia::PixmapMut<'_>,
        transform: tiny_skia::Transform,
        clip_mask: Option<&tiny_skia::Mask>,
    ) {
        let mut cache = self.cache.borrow_mut();

        let Ok(image) = cache.allocate(handle) else {
            return;
        };

        let width_scale = bounds.width / image.width() as f32;
        let height_scale = bounds.height / image.height() as f32;

        // ewe: `draw_pixmap` takes its place in whole pixels of the IMAGE. For
        // a picture drawn bigger than it is those are several pixels of the
        // screen: it sat that far off its bounds, and what lay outside them was
        // never repainted. The place goes into the transform there.
        let place = |at: f32, scale: f32| {
            if scale > 1.0 {
                (0, at)
            } else {
                ((at / scale) as i32, 0.0)
            }
        };
        let (x, dx) = place(bounds.x, width_scale);
        let (y, dy) = place(bounds.y, height_scale);

        let transform = transform
            .pre_translate(dx, dy)
            .pre_scale(width_scale, height_scale);

        let quality = match filter_method {
            raster::FilterMethod::Linear => tiny_skia::FilterQuality::Bilinear,
            raster::FilterMethod::Nearest => tiny_skia::FilterQuality::Nearest,
        };

        pixels.draw_pixmap(
            x,
            y,
            image,
            &tiny_skia::PixmapPaint {
                quality,
                opacity,
                ..Default::default()
            },
            transform,
            clip_mask,
        );
    }

    pub fn trim_cache(&mut self) {
        self.cache.borrow_mut().trim();
    }
}

#[derive(Debug, Default)]
struct Cache {
    entries: FxHashMap<raster::Id, Option<Entry>>,
    hits: FxHashSet<raster::Id>,
}

impl Cache {
    pub fn allocate(
        &mut self,
        handle: &raster::Handle,
    ) -> Result<tiny_skia::PixmapRef<'_>, raster::Error> {
        let id = handle.id();

        if let hash_map::Entry::Vacant(entry) = self.entries.entry(id) {
            let image = match graphics::image::load(handle) {
                Ok(image) => image,
                Err(error) => {
                    let _ = entry.insert(None);

                    return Err(error);
                }
            };

            if image.width() == 0 || image.height() == 0 {
                return Err(raster::Error::Empty);
            }

            let mut buffer =
                vec![0u32; image.width() as usize * image.height() as usize];

            for (i, pixel) in image.pixels().enumerate() {
                let [r, g, b, a] = pixel.0;

                buffer[i] = bytemuck::cast(
                    tiny_skia::ColorU8::from_rgba(b, g, r, a).premultiply(),
                );
            }

            let _ = entry.insert(Some(Entry {
                width: image.width(),
                height: image.height(),
                pixels: buffer,
            }));
        }

        let _ = self.hits.insert(id);

        Ok(self
            .entries
            .get(&id)
            .unwrap()
            .as_ref()
            .map(|entry| {
                tiny_skia::PixmapRef::from_bytes(
                    bytemuck::cast_slice(&entry.pixels),
                    entry.width,
                    entry.height,
                )
                .expect("Build pixmap from image bytes")
            })
            .expect("Image should be allocated"))
    }

    fn trim(&mut self) {
        self.entries.retain(|key, _| self.hits.contains(key));
        self.hits.clear();
    }
}

#[derive(Debug)]
struct Entry {
    width: u32,
    height: u32,
    pixels: Vec<u32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The columns of a 32 × 32 page a red picture of `side` pixels touches
    /// when it is drawn in `bounds`.
    fn columns(side: u32, bounds: Rectangle) -> Vec<u32> {
        let red = [255, 0, 0, 255].repeat((side * side) as usize);
        let handle = raster::Handle::from_rgba(side, side, red);
        let mut page = tiny_skia::Pixmap::new(32, 32).expect("a page");
        Pipeline::new().draw(
            &handle,
            raster::FilterMethod::Linear,
            bounds,
            1.0,
            &mut page.as_mut(),
            tiny_skia::Transform::identity(),
            None,
        );
        let y = bounds.center().y as u32;
        (0..32)
            .filter(|x| page.pixel(*x, y).is_some_and(|p| p.alpha() > 0))
            .collect()
    }

    fn square(at: f32, side: f32) -> Rectangle {
        Rectangle::new(crate::core::Point::new(at, at), Size::new(side, side))
    }

    #[test]
    fn a_picture_drawn_bigger_than_it_is_stays_in_its_bounds() {
        assert_eq!(columns(2, square(7.0, 16.0)), (7..23).collect::<Vec<_>>());
    }

    #[test]
    fn a_picture_at_its_own_size_or_smaller_sits_on_whole_pixels() {
        assert_eq!(columns(8, square(7.4, 8.0)), (7..15).collect::<Vec<_>>());
        assert_eq!(columns(16, square(7.0, 8.0)), (7..15).collect::<Vec<_>>());
    }
}
