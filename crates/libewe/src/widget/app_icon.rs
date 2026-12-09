//! App icon (the `Icon` card's app-icon sizes; the fallback is the
//! `.ewe-appicon` tile of `bundle.css`): an app's full-colour icon from the
//! person's icon theme, by desktop entry or icon name.
//!
//! ```ignore
//! use ewe::widget::{app_icon, IconSize};
//! app_icon("org.gnome.Nautilus.desktop")     // by desktop file id: its Icon= key
//! app_icon("firefox").size(IconSize::Xxxl)  // an id without .desktop, or an icon name
//! app_icon(entry.icon().unwrap_or_default()).size(IconSize::Xxl).fallback("terminal")
//! ```
//!
//! Sizes are the `icon-*` steps the Icon card gives app icons: `icon-2xl`
//! (32, launcher rows and the window switcher — the default), `icon-3xl` (48,
//! the launcher grid), `icon-4xl` (64, the About page and app details);
//! [`AppIcon::px`] takes any other tile size. The file comes from
//! `ewe_desktop::icon` (the theme GTK uses, its parents, `hicolor`, the
//! pixmaps), asked at twice the size so HiDPI stays sharp; SVG and PNG are
//! drawn, anything else (XPM) and a missing icon show the fallback: a
//! `surface-hover` tile with a 1px `border-subtle` edge, a 22 % radius and a
//! Lucide glyph at 55 % (the `.ewe-appicon` proportions).
//!
//! Lookups `stat` a few files the first time and are cached for the process
//! (desktop entries here, icon files in `ewe_desktop::icon`); call
//! [`clear_cache`] when the icon theme changes.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use iced::widget::{container, image as iced_image, svg};
use iced::{ContentFit, Length};

use crate::Element;
use crate::icon::{IconSize, icon};
use crate::theme::{Container, Text as TextClass};

/// The fallback tile's corner radius, as a share of its side (`.ewe-appicon`: 22 %).
const TILE_RADIUS: f32 = 0.22;
/// The fallback glyph, as a share of the tile (`.ewe-appicon .ewe-icon`: 55 %).
const TILE_GLYPH: f32 = 0.55;
/// Icon files are asked for this many times the size (a 32px icon looks for
/// 64px art), as a plain size at scale 1 — what the QML shell asks
/// (`sourceSize: 2 × icon`), so a theme with both a 64 and a 32@2x folder
/// gives the same art in both shells.
const LOOKUP_SCALE: u32 = 2;

/// How an icon file is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconFile {
    Svg,
    Raster,
    /// XPM and anything else iced cannot draw: the fallback shows.
    Other,
}

impl IconFile {
    /// What a file is, by its extension.
    pub fn of(path: &Path) -> IconFile {
        match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
            Some("svg" | "svgz") => IconFile::Svg,
            Some("png" | "jpg" | "jpeg" | "webp") => IconFile::Raster,
            _ => IconFile::Other,
        }
    }
}

fn names() -> &'static Mutex<HashMap<String, Option<String>>> {
    static NAMES: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();
    NAMES.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The `Icon=` value for `name`: a desktop file id (`firefox.desktop`, or
/// `firefox` when such an entry exists) gives its entry's icon; anything else
/// is taken as an icon name or an absolute path. Cached.
pub fn icon_name(name: &str) -> Option<String> {
    if name.is_empty() {
        return None;
    }
    if name.starts_with('/') {
        return Some(name.to_string());
    }
    if let Some(hit) = names().lock().unwrap_or_else(|e| e.into_inner()).get(name) {
        return hit.clone();
    }
    let from_entry = ewe_desktop::entry::find(name).and_then(|e| e.icon());
    let resolved = match from_entry {
        Some(icon) => Some(icon),
        None if name.ends_with(".desktop") => None,
        None => Some(name.to_string()),
    };
    names().lock().unwrap_or_else(|e| e.into_inner()).insert(name.to_string(), resolved.clone());
    resolved
}

/// The icon file for `name` (see [`icon_name`]) at `px` logical pixels.
pub fn icon_file(name: &str, px: f32) -> Option<PathBuf> {
    let icon = icon_name(name)?;
    ewe_desktop::icon::lookup(&icon, px.round().max(1.0) as u32 * LOOKUP_SCALE, 1)
}

/// Forget cached entries, icon files and rendered icons (the icon theme or
/// an app changed).
pub fn clear_cache() {
    names().lock().unwrap_or_else(|e| e.into_inner()).clear();
    rendered().lock().unwrap_or_else(|e| e.into_inner()).clear();
    ewe_desktop::icon::clear_cache();
}

/// How many rendered icons are kept before the cache starts over (16 KB
/// each at 64 px: 4 MB at most).
const RENDERED_MOST: usize = 256;

/// Rendered icons by file and side: `None` for one that would not render.
type Rendered = HashMap<(PathBuf, u32), Option<iced_image::Handle>>;

/// Icons as pixels, once per process: an SVG rasterised by resvg at the size
/// it is drawn, a PNG decoded, handed to iced as RGBA it blits as they are.
fn rendered() -> &'static Mutex<Rendered> {
    static RENDERED: OnceLock<Mutex<Rendered>> = OnceLock::new();
    RENDERED.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The pixels of the icon file `path` for an icon `px` logical pixels wide
/// (rendered at [`LOOKUP_SCALE`] times that, as the file was looked up),
/// cached for the process; `None` for a file iced cannot draw.
///
/// Every surface has a renderer of its own, and a surface is destroyed when
/// it closes, so a widget handed an SVG by path has the file parsed and
/// rendered again every time its surface opens: the launcher's rows cost it
/// 8–14 ms of layout and most of its first frame at every open. Rendered
/// once here, an icon is a blit wherever it is drawn next.
pub fn raster_handle(path: &Path, px: f32) -> Option<iced_image::Handle> {
    let side = (px.round().max(1.0) as u32) * LOOKUP_SCALE;
    let key = (path.to_path_buf(), side);
    if let Some(hit) = rendered().lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return hit.clone();
    }
    let handle = match IconFile::of(path) {
        IconFile::Svg => render_svg(path, side),
        IconFile::Raster => decode_raster(path),
        IconFile::Other => None,
    };
    let mut cache = rendered().lock().unwrap_or_else(|e| e.into_inner());
    if cache.len() >= RENDERED_MOST {
        cache.clear();
    }
    cache.insert(key, handle.clone());
    handle
}

/// Look `name` up and render it at `px` now (off the UI thread, before the
/// launcher first opens), so its first frame finds the pixels ready.
pub fn prepare(name: &str, px: f32) {
    if let Some(file) = icon_file(name, px) {
        let _ = raster_handle(&file, px);
    }
}

/// An SVG at `side` px (its longer side), straight RGBA.
fn render_svg(path: &Path, side: u32) -> Option<iced_image::Handle> {
    let data = std::fs::read(path).ok()?;
    let tree = resvg::usvg::Tree::from_data(&data, &resvg::usvg::Options::default()).ok()?;
    let size = tree.size();
    if size.width() <= 0.0 || size.height() <= 0.0 {
        return None;
    }
    let scale = (side as f32 / size.width()).min(side as f32 / size.height());
    let w = (size.width() * scale).round().max(1.0) as u32;
    let h = (size.height() * scale).round().max(1.0) as u32;
    let mut pixmap = tiny_skia::Pixmap::new(w, h)?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    let rgba: Vec<u8> = pixmap
        .pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect();
    Some(iced_image::Handle::from_rgba(w, h, rgba))
}

/// A PNG/JPEG/WebP as it is, straight RGBA.
fn decode_raster(path: &Path) -> Option<iced_image::Handle> {
    let img = image::open(path).ok()?.into_rgba8();
    let (w, h) = img.dimensions();
    Some(iced_image::Handle::from_rgba(w, h, img.into_raw()))
}

/// An app icon. Build with [`app_icon`].
#[derive(Debug, Clone)]
pub struct AppIcon<'a> {
    name: String,
    px: f32,
    fallback: &'a str,
    file: Option<Option<PathBuf>>,
}

/// The icon of an app: a desktop file id or an icon name, at `icon-2xl`.
pub fn app_icon<'a>(name: impl Into<String>) -> AppIcon<'a> {
    AppIcon { name: name.into(), px: IconSize::Xxl.px(), fallback: "app-window", file: None }
}

impl<'a> AppIcon<'a> {
    /// One of the `icon-*` sizes (`icon-2xl` … `icon-4xl` for app icons).
    pub fn size(mut self, size: IconSize) -> Self {
        self.px = size.px();
        self
    }
    /// A tile size in pixels that is not an icon step (a 96px hero).
    pub fn px(mut self, px: f32) -> Self {
        self.px = px;
        self
    }
    /// The Lucide glyph of the fallback tile (`app-window` by default).
    pub fn fallback(mut self, glyph: &'a str) -> Self {
        self.fallback = glyph;
        self
    }
    /// Draw this file instead of looking the name up (a file an app already
    /// resolved; `None` shows the fallback).
    pub fn file(mut self, file: Option<PathBuf>) -> Self {
        self.file = Some(file);
        self
    }
}

impl<'a, Message: 'a> From<AppIcon<'a>> for Element<'a, Message> {
    fn from(a: AppIcon<'a>) -> Self {
        let px = a.px;
        let file = a.file.unwrap_or_else(|| icon_file(&a.name, px));
        // the pixels once per process (`raster_handle`); an SVG that would not
        // render is handed to iced's own svg widget, which may yet draw it
        match file.as_deref().map(|f| (f, IconFile::of(f), raster_handle(f, px))) {
            Some((_, IconFile::Svg | IconFile::Raster, Some(pixels))) => iced_image(pixels)
                .width(px)
                .height(px)
                .content_fit(ContentFit::Contain)
                .filter_method(iced_image::FilterMethod::Linear)
                .into(),
            Some((f, IconFile::Svg, None)) => {
                svg(svg::Handle::from_path(f)).width(px).height(px).content_fit(ContentFit::Contain).into()
            }
            _ => fallback_tile(a.fallback, px),
        }
    }
}

/// The `.ewe-appicon` tile: a glyph on `surface-hover`.
fn fallback_tile<'a, Message: 'a>(glyph: &str, px: f32) -> Element<'a, Message> {
    container(icon(glyph).px(px * TILE_GLYPH).class(TextClass::Primary))
        .center(Length::Fixed(px))
        .class(Container::AppIcon { radius: px * TILE_RADIUS, on_accent: false })
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_drawn_by_kind() {
        assert_eq!(IconFile::of(Path::new("/i/firefox.svg")), IconFile::Svg);
        assert_eq!(IconFile::of(Path::new("/i/firefox.SVGZ")), IconFile::Svg);
        assert_eq!(IconFile::of(Path::new("/i/firefox.png")), IconFile::Raster);
        assert_eq!(IconFile::of(Path::new("/i/legacy.xpm")), IconFile::Other);
    }

    #[test]
    fn names_resolve_to_paths_or_themselves() {
        assert_eq!(icon_name("/opt/app/icon.png").as_deref(), Some("/opt/app/icon.png"));
        assert_eq!(icon_name(""), None);
        // not an installed entry: the name is an icon name
        assert_eq!(icon_name("libewe-test-no-such-app").as_deref(), Some("libewe-test-no-such-app"));
        assert_eq!(icon_name("libewe-test-no-such-app.desktop"), None);
    }

    #[test]
    fn raster_handle_renders_svg_and_raster_and_clears_cache() {
        let dir = tempfile::tempdir().unwrap();
        let svg_path = dir.path().join("dot.svg");
        std::fs::write(&svg_path, r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect width="16" height="16" fill="red"/></svg>"#).unwrap();
        assert!(raster_handle(&svg_path, 32.0).is_some(), "SVG rasterises to RGBA");

        let png_path = dir.path().join("dot.png");
        let img = image::RgbaImage::from_pixel(4, 4, image::Rgba([0, 255, 0, 255]));
        img.save(&png_path).unwrap();
        assert!(raster_handle(&png_path, 32.0).is_some(), "PNG decodes to RGBA");

        let bad_svg = dir.path().join("bad.svg");
        std::fs::write(&bad_svg, b"<not-svg").unwrap();
        assert!(raster_handle(&bad_svg, 32.0).is_none());

        // removing the file after caching still hits the cache until clear_cache
        std::fs::remove_file(&svg_path).unwrap();
        assert!(raster_handle(&svg_path, 32.0).is_some());
        clear_cache();
        assert!(raster_handle(&svg_path, 32.0).is_none());
    }
}
