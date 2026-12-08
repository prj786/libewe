//! Image and thumbnail. No card of its own: the frame follows Card's media
//! band (`primary` or `rounded` corners, cropped to fill), the placeholder is
//! a Skeleton block, the thumbnail sizes follow the FilePicker grid ("a
//! picture shows its thumbnail at `icon-4xl`, decoded small").
//!
//! ```ignore
//! use ewe::widget::{image, Images, ImageSource, ImageLoaded, ThumbSize, Fit, Corner};
//! // state
//! images: Images,
//! // ask (a Task: the file is decoded on a worker thread, never the UI thread)
//! let src = ImageSource::thumbnail(path, ThumbSize::Normal);
//! self.images.load(src.clone()).map(Msg::Image)
//! // update
//! Msg::Image(loaded) => self.images.update(loaded),
//! // view: a skeleton while loading, the picture, or the error state
//! image(self.images.get(&src)).width(64).height(64).fit(Fit::Cover)
//! image(handle).width(Length::Fill).height(240).corner(Corner::Rounded)
//! ```
//!
//! - **States:** [`ImageState::Loading`] draws a Skeleton block of the same
//!   size and radius (shimmering; still under Reduce motion), `Ready` the
//!   picture, `Failed` a `surface-sunken` box with `image-off` in
//!   `text-muted` — so the layout never jumps when a picture arrives.
//! - **Loading:** [`Images`] is the app's small in-memory cache (64 MB of
//!   decoded pixels by default, least recently used first out). [`Images::load`]
//!   returns a `Task` that decodes on one of a few shared worker threads
//!   (at most four), so a folder of photos never blocks a frame. EXIF
//!   orientation is applied. SVG is not decoded here (draw it with
//!   [`crate::widget::app_icon()`] or iced's `svg`). [`Images::get`] says
//!   `Loading` for anything not ready, asked for or not; [`Images::state`]
//!   says `None` for a source nobody asked for, so a view can draw a glyph
//!   (not a skeleton) and ask only once.
//! - **Thumbnails:** [`ImageSource::thumbnail`] first reads the freedesktop
//!   thumbnail cache (`~/.cache/thumbnails/{normal,large}/<md5 of the URI>.png`,
//!   checked against the file's `Thumb::MTime`), **read only** — libewe never
//!   writes thumbnails; then falls back to decoding the file small.
//! - **Backdrops and round pictures:** [`ImageSource::cover`] decodes a
//!   picture cut to cover a box (centred, as the QML shell's
//!   `PreserveAspectCrop` + `Wallpaper.clipFor`), optionally blurred the way
//!   the lock screen and the Overview blur the wallpaper (Qt's `MultiEffect`,
//!   [`blur_backdrop`]) and rounded in its own pixels — so a photo is round
//!   on every renderer (tiny-skia ignores an image's `border_radius`).

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, mpsc};

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Tree, Widget};
use iced::advanced::{mouse, renderer};
use iced::widget::{container, image as iced_image};
use iced::{ContentFit, Length, Rectangle, Task};

pub use iced::widget::image::Handle;

use crate::icon::icon;
use crate::theme::{self, Container, Theme};
use crate::widget::skeleton::{SkeletonShape, skeleton};
use crate::{Element, Renderer};

// ---------------------------------------------------------------------------
// Sources and states
// ---------------------------------------------------------------------------

/// The two thumbnail sizes of the freedesktop cache.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ThumbSize {
    /// 128px (`normal/`): grid tiles, list rows. The default.
    #[default]
    Normal,
    /// 256px (`large/`): previews, big tiles.
    Large,
}

impl ThumbSize {
    /// The longest side in pixels.
    pub fn pixels(self) -> u32 {
        match self {
            ThumbSize::Normal => 128,
            ThumbSize::Large => 256,
        }
    }

    /// The size that covers `px` logical pixels at `scale`.
    pub fn for_px(px: f32, scale: f32) -> ThumbSize {
        if px * scale.max(1.0) <= 128.0 { ThumbSize::Normal } else { ThumbSize::Large }
    }

    /// The cache folders to look in, this size first, then larger ones (the
    /// spec allows a bigger thumbnail; it is drawn smaller).
    fn dirs(self) -> &'static [&'static str] {
        match self {
            ThumbSize::Normal => &["normal", "large", "x-large", "xx-large"],
            ThumbSize::Large => &["large", "x-large", "xx-large"],
        }
    }
}

/// What to load.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ImageSource {
    /// The whole picture, at full size (a viewer).
    File(PathBuf),
    /// A small picture: the cached thumbnail, else the file decoded small.
    Thumbnail(PathBuf, ThumbSize),
    /// The picture scaled to cover `width` × `height` pixels and cut to its
    /// centre, then blurred by `blur` pixels (0: sharp; [`blur_backdrop`])
    /// and its corners cut to `radius` pixels (0: square). A lock screen's or
    /// the Overview's backdrop (the screen's logical size), an avatar's photo.
    Cover {
        /// The file.
        path: PathBuf,
        /// The box's width in pixels.
        width: u32,
        /// Its height.
        height: u32,
        /// The blur radius (`MultiEffect`'s `blur × blurMax`), 0 for none.
        blur: u32,
        /// The corner radius, 0 for square.
        radius: u32,
    },
}

impl ImageSource {
    pub fn file(path: impl Into<PathBuf>) -> ImageSource {
        ImageSource::File(path.into())
    }
    pub fn thumbnail(path: impl Into<PathBuf>, size: ThumbSize) -> ImageSource {
        ImageSource::Thumbnail(path.into(), size)
    }
    /// The picture covering `width` × `height`, sharp and square (add
    /// [`ImageSource::blurred`], [`ImageSource::rounded`]).
    pub fn cover(path: impl Into<PathBuf>, width: u32, height: u32) -> ImageSource {
        ImageSource::Cover { path: path.into(), width, height, blur: 0, radius: 0 }
    }
    /// A [`ImageSource::Cover`] blurred by `px` (the other sources are left as they are).
    pub fn blurred(self, px: u32) -> ImageSource {
        match self {
            ImageSource::Cover { path, width, height, radius, .. } => {
                ImageSource::Cover { path, width, height, blur: px, radius }
            }
            other => other,
        }
    }
    /// A [`ImageSource::Cover`] with its corners cut to `px`.
    pub fn rounded(self, px: u32) -> ImageSource {
        match self {
            ImageSource::Cover { path, width, height, blur, .. } => {
                ImageSource::Cover { path, width, height, blur, radius: px }
            }
            other => other,
        }
    }
    /// The picture's file.
    pub fn path(&self) -> &Path {
        match self {
            ImageSource::File(p) | ImageSource::Thumbnail(p, _) | ImageSource::Cover { path: p, .. } => p,
        }
    }
}

impl From<PathBuf> for ImageSource {
    fn from(p: PathBuf) -> Self {
        ImageSource::File(p)
    }
}

impl From<&Path> for ImageSource {
    fn from(p: &Path) -> Self {
        ImageSource::File(p.to_path_buf())
    }
}

/// Why a picture could not be loaded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageError {
    /// The file is not there (or cannot be read).
    NotFound,
    /// Not a picture this build decodes.
    Unsupported,
    /// The file is damaged.
    Decode(String),
}

impl std::fmt::Display for ImageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ImageError::NotFound => f.write_str("not found"),
            ImageError::Unsupported => f.write_str("unsupported format"),
            ImageError::Decode(e) => write!(f, "decode: {e}"),
        }
    }
}

impl std::error::Error for ImageError {}

/// A decoded picture: RGBA pixels the renderer uploads as they are.
#[derive(Debug, Clone, PartialEq)]
pub struct Decoded {
    pub handle: Handle,
    pub width: u32,
    pub height: u32,
}

impl Decoded {
    fn bytes(&self) -> usize {
        self.width as usize * self.height as usize * 4
    }
}

/// What [`Images::load`]'s task resolves to: hand it to [`Images::update`].
#[derive(Debug, Clone)]
pub struct ImageLoaded {
    pub source: ImageSource,
    pub result: Result<Decoded, ImageError>,
}

/// What an image shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum ImageState {
    /// Not decoded yet: a skeleton of the same size.
    #[default]
    Loading,
    /// The picture.
    Ready(Handle),
    /// It could not be loaded: the error state.
    Failed,
}

impl ImageState {
    pub fn is_loading(&self) -> bool {
        matches!(self, ImageState::Loading)
    }
    pub fn is_ready(&self) -> bool {
        matches!(self, ImageState::Ready(_))
    }
    pub fn is_failed(&self) -> bool {
        matches!(self, ImageState::Failed)
    }
}

impl From<Handle> for ImageState {
    fn from(h: Handle) -> Self {
        ImageState::Ready(h)
    }
}

impl From<Option<Handle>> for ImageState {
    fn from(h: Option<Handle>) -> Self {
        h.map_or(ImageState::Loading, ImageState::Ready)
    }
}

// ---------------------------------------------------------------------------
// The cache
// ---------------------------------------------------------------------------

/// How many bytes of decoded pixels [`Images::new`] keeps.
pub const DEFAULT_BUDGET: usize = 64 * 1024 * 1024;

enum Entry {
    Loading,
    Ready(Decoded),
    Failed,
}

/// An app's decoded pictures, least recently used first out. Keep one in the
/// app state; the cache never runs a thread itself — [`Images::load`] hands
/// back a `Task`, [`Images::update`] takes its result.
pub struct Images {
    entries: HashMap<ImageSource, (Entry, u64)>,
    clock: u64,
    bytes: usize,
    budget: usize,
}

impl Default for Images {
    fn default() -> Self {
        Images::new()
    }
}

impl std::fmt::Debug for Images {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Images").field("entries", &self.entries.len()).field("bytes", &self.bytes).finish()
    }
}

impl Images {
    /// A cache of [`DEFAULT_BUDGET`] bytes.
    pub fn new() -> Images {
        Images::with_budget(DEFAULT_BUDGET)
    }

    /// A cache that keeps at most `bytes` of decoded pixels (the picture
    /// that just arrived always stays).
    pub fn with_budget(bytes: usize) -> Images {
        Images { entries: HashMap::new(), clock: 0, bytes: 0, budget: bytes }
    }

    fn tick(&mut self) -> u64 {
        self.clock += 1;
        self.clock
    }

    /// Ask for `source`. Already loaded or on its way: nothing to do (it
    /// counts as used). Otherwise it is marked loading and the returned task
    /// decodes it on a worker thread.
    pub fn load(&mut self, source: impl Into<ImageSource>) -> Task<ImageLoaded> {
        let source = source.into();
        if !self.begin(&source) {
            return Task::none();
        }
        Task::future(decode_on_worker(source))
    }

    /// The bookkeeping half of [`Images::load`]: `true` when `source` must be
    /// decoded (it is now marked loading). For apps with their own workers.
    pub fn begin(&mut self, source: &ImageSource) -> bool {
        let now = self.tick();
        if let Some((_, used)) = self.entries.get_mut(source) {
            *used = now;
            return false;
        }
        self.entries.insert(source.clone(), (Entry::Loading, now));
        true
    }

    /// Take a decoded picture (or its failure), then trim to the budget.
    pub fn update(&mut self, loaded: ImageLoaded) {
        let now = self.tick();
        let entry = match loaded.result {
            Ok(d) => {
                self.bytes += d.bytes();
                Entry::Ready(d)
            }
            Err(_) => Entry::Failed,
        };
        if let Some((Entry::Ready(old), _)) = self.entries.insert(loaded.source.clone(), (entry, now)) {
            self.bytes = self.bytes.saturating_sub(old.bytes());
        }
        self.trim(&loaded.source);
    }

    fn trim(&mut self, keep: &ImageSource) {
        while self.bytes > self.budget {
            let oldest = self
                .entries
                .iter()
                .filter(|(k, (e, _))| *k != keep && matches!(e, Entry::Ready(_)))
                .min_by_key(|(_, (_, used))| *used)
                .map(|(k, _)| k.clone());
            let Some(k) = oldest else { break };
            if let Some((Entry::Ready(d), _)) = self.entries.remove(&k) {
                self.bytes = self.bytes.saturating_sub(d.bytes());
            }
        }
    }

    /// What `source` shows now, for [`image()`]: `Loading` until it was asked
    /// for and arrived — also for a source nobody asked for ([`Images::state`]
    /// tells the two apart).
    pub fn get(&self, source: &ImageSource) -> ImageState {
        self.state(source).unwrap_or(ImageState::Loading)
    }

    /// Where `source` stands: `None` when nobody asked for it (or it was let
    /// go to stay in budget, or forgotten) — ask with [`Images::load`];
    /// `Some(Loading)` while it is on its way; `Some(Ready)` or
    /// `Some(Failed)` once it arrived. A list that draws a glyph until the
    /// thumbnail is ready asks only for `None` and never shows a skeleton.
    ///
    /// ```ignore
    /// match self.images.state(&src) {
    ///     Some(ImageState::Ready(h)) => image(h).into(),
    ///     None => { wanted.push(src); glyph.into() }   // ask once (in update)
    ///     Some(_) => glyph.into(),                      // on its way, or failed
    /// }
    /// ```
    pub fn state(&self, source: &ImageSource) -> Option<ImageState> {
        self.entries.get(source).map(|(entry, _)| match entry {
            Entry::Ready(d) => ImageState::Ready(d.handle.clone()),
            Entry::Failed => ImageState::Failed,
            Entry::Loading => ImageState::Loading,
        })
    }

    /// The decoded picture, with its size.
    pub fn decoded(&self, source: &ImageSource) -> Option<&Decoded> {
        match self.entries.get(source) {
            Some((Entry::Ready(d), _)) => Some(d),
            _ => None,
        }
    }

    /// Forget every entry of `path` (the file changed; load it again).
    pub fn forget(&mut self, path: &Path) {
        let gone: Vec<ImageSource> = self.entries.keys().filter(|k| k.path() == path).cloned().collect();
        for k in gone {
            if let Some((Entry::Ready(d), _)) = self.entries.remove(&k) {
                self.bytes = self.bytes.saturating_sub(d.bytes());
            }
        }
    }

    /// Forget everything.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.bytes = 0;
    }

    /// Decoded bytes held.
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// Entries held (loading, ready and failed).
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

// ---------------------------------------------------------------------------
// Decoding, on a few shared worker threads
// ---------------------------------------------------------------------------

type Job = Box<dyn FnOnce() + Send>;

/// At most this many decoder threads (fewer on small machines).
const MAX_WORKERS: usize = 4;

fn workers() -> &'static Mutex<mpsc::Sender<Job>> {
    static POOL: OnceLock<Mutex<mpsc::Sender<Job>>> = OnceLock::new();
    POOL.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Job>();
        let rx = Arc::new(Mutex::new(rx));
        let n = std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, MAX_WORKERS);
        for i in 0..n {
            let rx = rx.clone();
            let _ = std::thread::Builder::new().name(format!("libewe-image-{i}")).spawn(move || {
                loop {
                    let job = match rx.lock() {
                        Ok(r) => r.recv(),
                        Err(e) => e.into_inner().recv(),
                    };
                    match job {
                        Ok(job) => job(),
                        Err(_) => break,
                    }
                }
            });
        }
        Mutex::new(tx)
    })
}

async fn decode_on_worker(source: ImageSource) -> ImageLoaded {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let job_source = source.clone();
    let job: Job = Box::new(move || {
        let result = decode(&job_source);
        let _ = tx.send(ImageLoaded { source: job_source, result });
    });
    let sent = workers().lock().map(|w| w.send(job).is_ok()).unwrap_or(false);
    if !sent {
        return ImageLoaded { source, result: Err(ImageError::Decode("no decoder thread".into())) };
    }
    rx.await.unwrap_or(ImageLoaded { source, result: Err(ImageError::Decode("decoder thread stopped".into())) })
}

/// Decode `source` on this thread (the workers call it; so can tests and
/// apps with their own threads).
pub fn decode(source: &ImageSource) -> Result<Decoded, ImageError> {
    match source {
        ImageSource::File(p) => decode_file(p, None),
        ImageSource::Thumbnail(p, size) => {
            let cached = thumbnails_root().and_then(|root| cached_thumbnail_in(&root, p, *size));
            if let Some(thumb) = cached
                && let Ok(d) = decode_file(&thumb, Some(size.pixels()))
            {
                return Ok(d);
            }
            decode_file(p, Some(size.pixels()))
        }
        ImageSource::Cover { path, width, height, blur, radius } => decode_cover(path, *width, *height, *blur, *radius),
    }
}

/// The picture cut to cover `width` × `height` (centred), blurred and rounded.
fn decode_cover(path: &Path, width: u32, height: u32, blur: u32, radius: u32) -> Result<Decoded, ImageError> {
    let rgba = cover_rgba(path, width, height, blur, radius)?;
    let (width, height) = rgba.dimensions();
    Ok(Decoded { handle: Handle::from_rgba(width, height, rgba.into_raw()), width, height })
}

fn cover_rgba(path: &Path, width: u32, height: u32, blur: u32, radius: u32) -> Result<::image::RgbaImage, ImageError> {
    use ::image::imageops::FilterType;
    let (w, h) = (width.max(1), height.max(1));
    let picture = open_oriented(path)?;
    // scaled to cover the box, the centred window kept: Qt's
    // PreserveAspectCrop with Wallpaper.clipFor's screen-sized clip
    let mut rgba = picture.resize_to_fill(w, h, FilterType::Triangle).into_rgba8();
    if blur > 0 {
        blur_backdrop(&mut rgba, blur as f32);
    }
    if radius > 0 {
        round_corners(&mut rgba, radius as f32);
    }
    Ok(rgba)
}

/// Blurs `img` in place the way the QML shell's `MultiEffect { blurMax:
/// 2 × blur-glass; blur: 0.75 }` blurs the wallpaper behind the lock card
/// and the Overview — `radius` is `blur × blurMax` (36px there). Qt mixes
/// progressively downscaled blur levels: measured against it in the nest
/// (an edge's profile), the result is a sharp core and a long tail, 0.6 of a
/// Gaussian of σ = radius / 7.2 plus 0.4 of one of σ = radius / 2. Outside
/// the picture is transparent (`autoPaddingEnabled`), so the edges fade into
/// whatever is drawn under the backdrop, as they do in Qt.
pub fn blur_backdrop(img: &mut ::image::RgbaImage, radius: f32) {
    let (w, h) = (img.width() as usize, img.height() as usize);
    if w == 0 || h == 0 || radius <= 0.0 {
        return;
    }
    // each Gaussian on a downscaled copy, as Qt blurs downscaled levels: the
    // core at half the size, the tail at a quarter — a 1920 × 1200 backdrop
    // needs ~20 MB of floats at the peak, not ~200
    let core = Level::blurred(img, 2, radius / 7.2);
    let tail = Level::blurred(img, 4, radius / 2.0);
    for (x, y, p) in img.enumerate_pixels_mut() {
        let (c, t) = (core.sample(x as usize, y as usize), tail.sample(x as usize, y as usize));
        let mix = |i: usize| 0.6 * c[i] + 0.4 * t[i];
        let a = mix(3);
        if a <= 0.0 {
            *p = ::image::Rgba([0, 0, 0, 0]);
            continue;
        }
        let un = |i: usize| (mix(i) * 255.0 / a).round().clamp(0.0, 255.0) as u8;
        *p = ::image::Rgba([un(0), un(1), un(2), a.round().clamp(0.0, 255.0) as u8]);
    }
}

/// A picture `f` times smaller, premultiplied RGBA floats, blurred.
struct Level {
    w: usize,
    h: usize,
    f: usize,
    px: Vec<f32>,
}

impl Level {
    /// `img` averaged over `f` × `f` blocks, then a Gaussian of σ (in the
    /// picture's pixels), transparent outside.
    fn blurred(img: &::image::RgbaImage, f: usize, sigma: f32) -> Level {
        let (w, h) = (img.width() as usize, img.height() as usize);
        let (lw, lh) = (w.div_ceil(f), h.div_ceil(f));
        let mut px = vec![0f32; lw * lh * 4];
        let mut n = vec![0f32; lw * lh];
        for (x, y, p) in img.enumerate_pixels() {
            let i = (y as usize / f) * lw + x as usize / f;
            let a = f32::from(p[3]) / 255.0;
            px[i * 4] += f32::from(p[0]) * a;
            px[i * 4 + 1] += f32::from(p[1]) * a;
            px[i * 4 + 2] += f32::from(p[2]) * a;
            px[i * 4 + 3] += a * 255.0;
            n[i] += 1.0;
        }
        for (i, k) in n.iter().enumerate() {
            for c in 0..4 {
                px[i * 4 + c] /= k.max(1.0);
            }
        }
        Level { w: lw, h: lh, f, px: gaussian(px, lw, lh, sigma / f as f32) }
    }

    /// The level at the full picture's pixel (`x`, `y`), bilinear.
    fn sample(&self, x: usize, y: usize) -> [f32; 4] {
        let f = self.f as f32;
        let fx = ((x as f32 + 0.5) / f - 0.5).clamp(0.0, (self.w - 1) as f32);
        let fy = ((y as f32 + 0.5) / f - 0.5).clamp(0.0, (self.h - 1) as f32);
        let (x0, y0) = (fx.floor() as usize, fy.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
        let at = |x: usize, y: usize, c: usize| self.px[(y * self.w + x) * 4 + c];
        let mut out = [0f32; 4];
        for (c, o) in out.iter_mut().enumerate() {
            let top = at(x0, y0, c) * (1.0 - tx) + at(x1, y0, c) * tx;
            let bottom = at(x0, y1, c) * (1.0 - tx) + at(x1, y1, c) * tx;
            *o = top * (1.0 - ty) + bottom * ty;
        }
        out
    }
}

/// A Gaussian blur of σ `sigma` over RGBA floats, transparent outside: three
/// box blurs each way (running sums, so its cost does not grow with σ).
fn gaussian(mut a: Vec<f32>, w: usize, h: usize, sigma: f32) -> Vec<f32> {
    let mut b = vec![0f32; a.len()];
    for r in box_radii(sigma) {
        box_pass(&a, &mut b, w, h, r, true);
        box_pass(&b, &mut a, w, h, r, false);
    }
    a
}

/// The three box radii whose blurs together approximate a Gaussian of σ
/// (Kovesi's "fast almost-Gaussian filtering").
fn box_radii(sigma: f32) -> [usize; 3] {
    let n = 3.0f32;
    let ideal = (12.0 * sigma * sigma / n + 1.0).sqrt();
    let mut wl = ideal.floor() as i64;
    if wl % 2 == 0 {
        wl -= 1;
    }
    let wl = wl.max(1);
    let wu = wl + 2;
    let wl_f = wl as f32;
    let m = ((12.0 * sigma * sigma - n * wl_f * wl_f - 4.0 * n * wl_f - 3.0 * n) / (-4.0 * wl_f - 4.0)).round();
    let mut out = [0usize; 3];
    for (i, r) in out.iter_mut().enumerate() {
        let size = if (i as f32) < m { wl } else { wu };
        *r = ((size - 1) / 2) as usize;
    }
    out
}

/// One box blur of radius `r` along rows (`horizontal`) or columns, zero
/// outside the picture.
fn box_pass(src: &[f32], dst: &mut [f32], w: usize, h: usize, r: usize, horizontal: bool) {
    let (lines, len) = if horizontal { (h, w) } else { (w, h) };
    let at = |line: usize, k: usize| if horizontal { (line * w + k) * 4 } else { (k * w + line) * 4 };
    let norm = 1.0 / (2 * r + 1) as f32;
    for line in 0..lines {
        let mut acc = [0f32; 4];
        // the window [k - r, k + r] for k = 0: indices 0..=r
        for k in 0..=r.min(len - 1) {
            let i = at(line, k);
            for c in 0..4 {
                acc[c] += src[i + c];
            }
        }
        for k in 0..len {
            let o = at(line, k);
            for c in 0..4 {
                dst[o + c] = acc[c] * norm;
            }
            // slide: add k + r + 1, drop k - r
            let add = k + r + 1;
            if add < len {
                let i = at(line, add);
                for c in 0..4 {
                    acc[c] += src[i + c];
                }
            }
            if k >= r {
                let i = at(line, k - r);
                for c in 0..4 {
                    acc[c] -= src[i + c];
                }
            }
        }
    }
}

/// Cuts `img`'s corners to `radius`, antialiased (alpha only).
fn round_corners(img: &mut ::image::RgbaImage, radius: f32) {
    let (w, h) = (img.width() as f32, img.height() as f32);
    let r = radius.min(w / 2.0).min(h / 2.0);
    for (x, y, p) in img.enumerate_pixels_mut() {
        let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
        let cx = if px < r {
            r
        } else if px > w - r {
            w - r
        } else {
            continue;
        };
        let cy = if py < r {
            r
        } else if py > h - r {
            h - r
        } else {
            continue;
        };
        let d = ((px - cx).powi(2) + (py - cy).powi(2)).sqrt();
        let cover = (r - d + 0.5).clamp(0.0, 1.0);
        p[3] = (f32::from(p[3]) * cover).round() as u8;
    }
}

/// A picture file, decoded and turned upright (EXIF).
fn open_oriented(path: &Path) -> Result<::image::DynamicImage, ImageError> {
    use ::image::{DynamicImage, ImageDecoder, ImageReader};
    let reader = ImageReader::open(path).map_err(|_| ImageError::NotFound)?;
    let reader = reader.with_guessed_format().map_err(|_| ImageError::NotFound)?;
    if reader.format().is_none() {
        return Err(ImageError::Unsupported);
    }
    let mut decoder = reader.into_decoder().map_err(decode_error)?;
    let orientation = decoder.orientation().unwrap_or(::image::metadata::Orientation::NoTransforms);
    let mut picture = DynamicImage::from_decoder(decoder).map_err(decode_error)?;
    picture.apply_orientation(orientation);
    Ok(picture)
}

fn decode_file(path: &Path, max: Option<u32>) -> Result<Decoded, ImageError> {
    let mut picture = open_oriented(path)?;
    if let Some(max) = max
        && (picture.width() > max || picture.height() > max)
    {
        picture = picture.thumbnail(max, max);
    }
    let rgba = picture.into_rgba8();
    let (width, height) = rgba.dimensions();
    Ok(Decoded { handle: Handle::from_rgba(width, height, rgba.into_raw()), width, height })
}

fn decode_error(e: ::image::ImageError) -> ImageError {
    match e {
        ::image::ImageError::Unsupported(_) => ImageError::Unsupported,
        ::image::ImageError::IoError(_) => ImageError::NotFound,
        other => ImageError::Decode(other.to_string()),
    }
}

// ---------------------------------------------------------------------------
// The freedesktop thumbnail cache (read only)
// ---------------------------------------------------------------------------

/// `$XDG_CACHE_HOME/thumbnails`, when it exists.
pub fn thumbnails_root() -> Option<PathBuf> {
    let root = ewe_desktop::xdg::cache_home().join("thumbnails");
    root.is_dir().then_some(root)
}

/// The thumbnail file name of a URI: the MD5 of the URI in lower-case hex,
/// `.png` (Thumbnail Managing Standard 0.9).
pub fn thumbnail_name(uri: &str) -> String {
    use md5::{Digest, Md5};
    let digest = Md5::digest(uri.as_bytes());
    let mut name = String::with_capacity(36);
    for b in digest {
        name.push_str(&format!("{b:02x}"));
    }
    name.push_str(".png");
    name
}

/// The cached thumbnail of `file` under `root` (a `thumbnails` folder), this
/// size or larger, when it exists and is not older than the file.
pub fn cached_thumbnail_in(root: &Path, file: &Path, size: ThumbSize) -> Option<PathBuf> {
    let absolute = if file.is_absolute() { file.to_path_buf() } else { std::env::current_dir().ok()?.join(file) };
    let name = thumbnail_name(&ewe_desktop::xdg::file_uri(&absolute));
    let mtime =
        std::fs::metadata(&absolute).ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    size.dirs().iter().map(|d| root.join(d).join(&name)).find(|thumb| {
        // a thumbnail without `Thumb::MTime` cannot be checked; trust it
        thumb.is_file() && png_text(thumb, "Thumb::MTime").is_none_or(|v| v.trim().parse::<u64>().ok() == Some(mtime))
    })
}

/// A `tEXt` value of a PNG file (chunks are read up to the first `IDAT`;
/// thumbnailers write their keys before the pixels).
pub fn png_text(path: &Path, key: &str) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    let mut signature = [0u8; 8];
    file.read_exact(&mut signature).ok()?;
    if signature != *b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    loop {
        let mut head = [0u8; 8];
        file.read_exact(&mut head).ok()?;
        let len = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        let kind = &head[4..8];
        if kind == b"IDAT" || kind == b"IEND" || len > 1 << 20 {
            return None;
        }
        let mut data = vec![0u8; len + 4];
        file.read_exact(&mut data).ok()?;
        if kind == b"tEXt"
            && let Some(nul) = data[..len].iter().position(|b| *b == 0)
            && &data[..nul] == key.as_bytes()
        {
            // tEXt is Latin-1; the values thumbnailers write are ASCII
            return Some(data[nul + 1..len].iter().map(|b| *b as char).collect());
        }
    }
}

// ---------------------------------------------------------------------------
// The widget
// ---------------------------------------------------------------------------

/// How a picture fills its box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Fit {
    /// All of it, letterboxed inside the box. The default.
    #[default]
    Contain,
    /// The whole box, cropped (card media, wallpapers, square thumbnails).
    Cover,
}

/// The corners of an image.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Corner {
    /// `primary`: thumbnails, previews. The default.
    #[default]
    Primary,
    /// `rounded`: a picture that is a surface of its own (a wallpaper card).
    Rounded,
    /// Square: a picture that fills a pane (a viewer).
    Square,
}

impl Corner {
    fn radius(self) -> f32 {
        let t = theme::tokens();
        match self {
            Corner::Primary => t.shape.primary,
            Corner::Rounded => t.shape.rounded,
            Corner::Square => 0.0,
        }
    }
}

/// An image. Build with [`image()`].
#[derive(Debug, Clone)]
pub struct Image {
    state: ImageState,
    width: Length,
    height: Length,
    fit: Fit,
    corner: Corner,
}

/// An image showing `state` (an [`ImageState`] from [`Images::get`], or a
/// [`Handle`] already decoded). Give it a size: while it loads, the skeleton
/// takes the same box.
pub fn image(state: impl Into<ImageState>) -> Image {
    Image {
        state: state.into(),
        width: Length::Shrink,
        height: Length::Shrink,
        fit: Fit::Contain,
        corner: Corner::Primary,
    }
}

impl Image {
    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }
    pub fn height(mut self, height: impl Into<Length>) -> Self {
        self.height = height.into();
        self
    }
    /// A square box of `side` pixels.
    pub fn square(self, side: f32) -> Self {
        self.width(side).height(side)
    }
    pub fn fit(mut self, fit: Fit) -> Self {
        self.fit = fit;
        self
    }
    pub fn corner(mut self, corner: Corner) -> Self {
        self.corner = corner;
        self
    }
}

/// The placeholder's side when the image has no fixed size: the card media
/// height (3 × `control-2xl`).
fn fallback_side() -> f32 {
    3.0 * theme::tokens().size.control_2xl
}

/// The error glyph for a box of `side`: `icon-md` in small thumbnails,
/// `icon-xl` from two `control-2xl` up (the size an empty state uses).
fn glyph_for(side: f32) -> f32 {
    let t = theme::tokens();
    if side >= 2.0 * t.size.control_2xl { t.size.icon_xl } else { t.size.icon_md }
}

impl<'a, Message: 'a> From<Image> for Element<'a, Message> {
    fn from(i: Image) -> Self {
        let radius = i.corner.radius();
        let side = |l: Length| match l {
            Length::Fixed(px) => Some(px),
            _ => None,
        };
        match i.state {
            ImageState::Ready(handle) => {
                let picture: Element<'a, Message> = iced_image(handle)
                    .width(i.width)
                    .height(i.height)
                    .content_fit(match i.fit {
                        Fit::Contain => ContentFit::Contain,
                        Fit::Cover => ContentFit::Cover,
                    })
                    .filter_method(iced_image::FilterMethod::Linear)
                    .border_radius(radius)
                    .into();
                // a covering picture is larger than its box; wgpu clips it to
                // the box, tiny-skia only clips to a layer
                if i.fit == Fit::Cover { Element::new(Clip { content: picture }) } else { picture }
            }
            ImageState::Loading => {
                let mut sk = skeleton(SkeletonShape::Block).radius(radius);
                sk = sk.width(match i.width {
                    Length::Shrink => Length::Fixed(fallback_side()),
                    w => w,
                });
                match i.height {
                    Length::Fixed(h) => sk.height(h).into(),
                    Length::Shrink => sk.height(fallback_side()).into(),
                    h => container(sk.fill()).height(h).into(),
                }
            }
            ImageState::Failed => {
                let w = match i.width {
                    Length::Shrink => Length::Fixed(fallback_side()),
                    w => w,
                };
                let h = match i.height {
                    Length::Shrink => Length::Fixed(fallback_side()),
                    h => h,
                };
                let smallest = match (side(w), side(h)) {
                    (Some(a), Some(b)) => a.min(b),
                    (Some(a), None) | (None, Some(a)) => a,
                    (None, None) => fallback_side(),
                };
                container(icon("image-off").px(glyph_for(smallest)))
                    .center_x(w)
                    .center_y(h)
                    .class(Container::Placeholder { radius })
                    .into()
            }
        }
    }
}

/// Draws its content inside a layer clipped to its bounds.
struct Clip<'a, Message> {
    content: Element<'a, Message>,
}

impl<'a, Message> Widget<Message, Theme, Renderer> for Clip<'a, Message> {
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }
    fn size(&self) -> iced::Size<Length> {
        self.content.as_widget().size()
    }
    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let child = self.content.as_widget_mut().layout(&mut tree.children[0], renderer, limits);
        layout::Node::with_children(child.size(), vec![child])
    }
    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        let Some(clip) = layout.bounds().intersection(viewport) else { return };
        let inner = layout.children().next().expect("picture");
        renderer.with_layer(clip, |r| {
            self.content.as_widget().draw(&tree.children[0], r, theme, style, inner, cursor, &clip);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(path: &Path, w: u32, h: u32) {
        let img = ::image::RgbaImage::from_pixel(w, h, ::image::Rgba([10, 20, 30, 255]));
        img.save(path).unwrap();
    }

    #[test]
    fn thumbnail_names_follow_the_spec() {
        // the example from the Thumbnail Managing Standard
        assert_eq!(thumbnail_name("file:///home/jens/photos/me.png"), "c6ee772d9e49320e97ec29a7eb5b1697.png");
    }

    #[test]
    fn the_cache_loads_once_and_trims_to_its_budget() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a.png"), dir.path().join("b.png"));
        png(&a, 8, 8);
        png(&b, 8, 8);
        let mut images = Images::with_budget(8 * 8 * 4);
        let (sa, sb) = (ImageSource::file(&a), ImageSource::file(&b));
        assert!(images.begin(&sa), "first ask decodes");
        assert!(!images.begin(&sa), "a second ask waits for the first");
        assert!(images.get(&sa).is_loading());
        images.update(ImageLoaded { source: sa.clone(), result: decode(&sa) });
        assert!(images.get(&sa).is_ready());
        assert_eq!(images.bytes(), 256);
        assert!(images.begin(&sb));
        images.update(ImageLoaded { source: sb.clone(), result: decode(&sb) });
        // two 256-byte pictures in a 256-byte budget: the older one goes
        assert!(images.get(&sb).is_ready());
        assert!(images.get(&sa).is_loading(), "evicted: asking again would decode again");
        assert_eq!(images.bytes(), 256);
    }

    #[test]
    fn state_tells_never_asked_from_on_its_way() {
        let dir = tempfile::tempdir().unwrap();
        let (a, gone) = (dir.path().join("a.png"), dir.path().join("gone.png"));
        png(&a, 4, 4);
        let mut images = Images::new();
        let (sa, sg) = (ImageSource::thumbnail(&a, ThumbSize::Normal), ImageSource::file(&gone));
        assert_eq!(images.state(&sa), None, "nobody asked");
        assert!(images.get(&sa).is_loading(), "`get` still draws a skeleton for it");
        assert!(images.begin(&sa));
        assert_eq!(images.state(&sa), Some(ImageState::Loading), "asked, on its way");
        images.update(ImageLoaded { source: sa.clone(), result: decode(&sa) });
        assert!(images.state(&sa).is_some_and(|s| s.is_ready()));
        assert!(images.begin(&sg));
        images.update(ImageLoaded { source: sg.clone(), result: decode(&sg) });
        assert_eq!(images.state(&sg), Some(ImageState::Failed), "asked, and it failed: don't ask again");
        images.forget(&a);
        assert_eq!(images.state(&sa), None, "forgotten: ask again");
    }

    #[test]
    fn the_workers_decode_off_the_calling_thread() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("w.png");
        png(&p, 3, 2);
        // the future only waits: the pool's threads decode
        let loaded = iced::futures::executor::block_on(decode_on_worker(ImageSource::file(&p)));
        assert_eq!(loaded.source, ImageSource::file(&p));
        let d = loaded.result.expect("decoded");
        assert_eq!((d.width, d.height), (3, 2));
        let mut images = Images::new();
        assert!(images.begin(&ImageSource::file(&p)));
        images.update(ImageLoaded { source: ImageSource::file(&p), result: Ok(d) });
        assert!(images.get(&ImageSource::file(&p)).is_ready());
    }

    #[test]
    fn thumbnails_decode_small_and_failures_are_reported() {
        let dir = tempfile::tempdir().unwrap();
        let big = dir.path().join("big.png");
        png(&big, 600, 300);
        let d = decode(&ImageSource::thumbnail(&big, ThumbSize::Normal)).unwrap();
        assert_eq!((d.width, d.height), (128, 64), "the long side fits 128, the ratio stays");
        assert_eq!(decode(&ImageSource::file(dir.path().join("none.png"))), Err(ImageError::NotFound));
        let text = dir.path().join("notes.png");
        std::fs::write(&text, b"not a picture").unwrap();
        assert!(decode(&ImageSource::file(&text)).is_err());
    }

    #[test]
    fn cached_thumbnails_are_found_by_uri_and_checked_against_mtime() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("photo one.png");
        png(&file, 4, 4);
        let root = dir.path().join("thumbnails");
        std::fs::create_dir_all(root.join("normal")).unwrap();
        let name = thumbnail_name(&ewe_desktop::xdg::file_uri(&file));
        let thumb = root.join("normal").join(&name);
        // a thumbnail with no MTime is trusted
        png(&thumb, 2, 2);
        assert_eq!(cached_thumbnail_in(&root, &file, ThumbSize::Normal), Some(thumb.clone()));
        assert_eq!(cached_thumbnail_in(&root, &file, ThumbSize::Large), None, "never a smaller one");
        // a stale MTime is not: write a PNG with a tEXt chunk before IDAT
        let mut bytes = std::fs::read(&thumb).unwrap();
        let chunk = {
            let data = b"Thumb::MTime\x001".to_vec();
            let mut c = (data.len() as u32).to_be_bytes().to_vec();
            c.extend_from_slice(b"tEXt");
            c.extend_from_slice(&data);
            c.extend_from_slice(&[0, 0, 0, 0]); // CRC (not checked)
            c
        };
        // after the signature and IHDR (8 + 25 bytes)
        bytes.splice(33..33, chunk);
        std::fs::write(&thumb, &bytes).unwrap();
        assert_eq!(png_text(&thumb, "Thumb::MTime").as_deref(), Some("1"));
        assert_eq!(cached_thumbnail_in(&root, &file, ThumbSize::Normal), None, "stale");
    }

    #[test]
    fn a_cover_fills_its_box_from_the_centre() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("wide.png");
        // 400 × 100: left half red, right half blue, a green stripe in the middle
        let img = ::image::RgbaImage::from_fn(400, 100, |x, _| {
            if (190..210).contains(&x) {
                ::image::Rgba([0, 255, 0, 255])
            } else if x < 200 {
                ::image::Rgba([255, 0, 0, 255])
            } else {
                ::image::Rgba([0, 0, 255, 255])
            }
        });
        img.save(&path).unwrap();
        let d = decode(&ImageSource::cover(&path, 100, 100)).unwrap();
        assert_eq!((d.width, d.height), (100, 100));
        // scaled to cover 100 high (400 × 100 already), the centred 100 kept:
        // x 150..250 of the original — red, the stripe at 40..60, blue
        let rgba = cover_rgba(&path, 100, 100, 0, 0).unwrap();
        assert_eq!(rgba.get_pixel(10, 50).0, [255, 0, 0, 255]);
        assert_eq!(rgba.get_pixel(50, 50).0, [0, 255, 0, 255]);
        assert_eq!(rgba.get_pixel(90, 50).0, [0, 0, 255, 255]);
        // a box taller than the picture: scaled up to its height first
        let tall = cover_rgba(&path, 50, 200, 0, 0).unwrap();
        assert_eq!(tall.dimensions(), (50, 200));
        assert_eq!(tall.get_pixel(25, 100).0, [0, 255, 0, 255], "the centre stays the centre");
        assert_eq!(ImageSource::cover(&path, 100, 100).blurred(36).rounded(8).path(), path.as_path());
        assert_eq!(
            ImageSource::cover(&path, 10, 20).blurred(36).rounded(8),
            ImageSource::Cover { path: path.clone(), width: 10, height: 20, blur: 36, radius: 8 }
        );
        assert_eq!(ImageSource::file(&path).blurred(36), ImageSource::file(&path), "only a cover blurs");
    }

    #[test]
    fn the_backdrop_blur_keeps_flat_colour_and_fades_at_the_edges() {
        // a flat picture stays flat inside, and fades to transparent at the
        // edges (outside is transparent, as Qt's autoPadding)
        let mut img = ::image::RgbaImage::from_pixel(300, 200, ::image::Rgba([200, 100, 50, 255]));
        blur_backdrop(&mut img, 36.0);
        let mid = img.get_pixel(150, 100);
        assert_eq!(mid[3], 255, "opaque in the middle: {mid:?}");
        assert!((i32::from(mid[0]) - 200).abs() <= 1 && (i32::from(mid[1]) - 100).abs() <= 1, "{mid:?}");
        let edge = img.get_pixel(0, 100);
        assert!(edge[3] > 90 && edge[3] < 170, "about half at the edge: {edge:?}");
        assert!((i32::from(edge[0]) - 200).abs() <= 2, "the colour itself stays (straight alpha): {edge:?}");
        // an edge between two colours spreads both ways, symmetric
        let mut img = ::image::RgbaImage::from_fn(400, 50, |x, _| {
            if x < 200 { ::image::Rgba([255, 255, 255, 255]) } else { ::image::Rgba([0, 0, 0, 255]) }
        });
        blur_backdrop(&mut img, 36.0);
        let at = |x: u32| i32::from(img.get_pixel(x, 25)[0]);
        assert!((at(199) + at(200) - 255).abs() <= 4, "{} {}", at(199), at(200));
        assert!(at(190) > at(199) && at(210) < at(200));
        assert!(at(150) > 240 && at(250) < 15, "the core is sharp: {} {}", at(150), at(250));
        // and the long tail (the 0.4 at σ = 18): still moving 25px out
        assert!(at(175) < 250 && at(225) > 5, "{} {}", at(175), at(225));
    }

    #[test]
    fn three_boxes_approximate_the_gaussian() {
        // Σ of the boxes' variances ≈ σ² (Kovesi)
        for sigma in [2.0f32, 5.0, 18.0] {
            let v: f32 = box_radii(sigma).iter().map(|&r| ((2 * r + 1) as f32).powi(2) - 1.0).sum::<f32>() / 12.0;
            assert!((v.sqrt() - sigma).abs() < 0.6, "σ {sigma}: {}", v.sqrt());
        }
    }

    #[test]
    fn rounded_corners_are_cut_in_the_pixels() {
        let mut img = ::image::RgbaImage::from_pixel(64, 64, ::image::Rgba([9, 9, 9, 255]));
        round_corners(&mut img, 16.0);
        assert_eq!(img.get_pixel(0, 0)[3], 0);
        assert_eq!(img.get_pixel(63, 63)[3], 0);
        assert_eq!(img.get_pixel(32, 32)[3], 255);
        assert_eq!(img.get_pixel(0, 32)[3], 255, "a straight edge is whole");
        let mid = img.get_pixel(4, 4)[3];
        assert!(mid > 0 && mid < 255, "antialiased on the arc: {mid}");
    }
}
