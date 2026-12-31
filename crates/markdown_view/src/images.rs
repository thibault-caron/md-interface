//! Images of the view (`BlockKind::Image`): sources resolved against the
//! document's folder, read and decoded off the UI thread, a few at a time.
//! Sizes are kept until the view goes or its folder changes; pixels too,
//! within a budget shared by all views ([`Pool`]).
//!
//! Pixels are decoded **at no more than the widest size the image can be
//! shown**: the text column (or the image's own width if smaller), in device
//! pixels. A 4000x3000 photo then holds ~1640x1230 pixels on a 2x screen
//! (8 MB) instead of 48 MB. A narrower window does not decode it again.
//!
//! Web images are fetched by the host ([`WebImages`]), which gives a file.
//! The host also tells which files changed ([`MarkdownView::image_files_changed`]):
//! those are read again.
//!
//! The size comes first (the file header, before any decoding), so a row
//! gets its final height early and does not jump when the pixels arrive.

use std::{
    cell::RefCell,
    cmp::Reverse,
    collections::{HashMap, HashSet},
    fs::File,
    io::BufReader,
    path::{Path, PathBuf},
    rc::{Rc, Weak},
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};

use gpui_kit::*;
use image::{
    AnimationDecoder, DynamicImage, Frame, Frames, ImageDecoder, ImageFormat, ImageReader,
    codecs::{gif::GifDecoder, webp::WebPDecoder},
};

use mdi_markdown::{
    anchor::percent_decode,
    model::{HtmlImage, Image, Length},
};

use crate::{MarkdownView, ViewEvent};

/// Bigger files are not read: more likely a mistake than a picture.
const MAX_FILE_BYTES: u64 = 256 << 20;

/// Largest image decoded, in bytes (the `image` crate's own default, which
/// its decoders do not check by themselves): ~130 megapixels.
const MAX_DECODED: u64 = 512 << 20;

/// Decoded pixels kept, all views together. Images on screen stay even
/// past it; the ones drawn longest ago go first.
const BUDGET: usize = 128 << 20;

/// Images decoded at the same time: a big photo takes ~50-100 MB meanwhile.
const MAX_DECODING: usize = 3;

/// Decoded images are at most this long or wide: what any GPU draws.
const MAX_SIDE: u32 = 8192;

/// A web image that failed is not asked for again sooner.
const RETRY: Duration = Duration::from_secs(30);

/// A program may write a file in several times.
const SETTLE: Duration = Duration::from_millis(100);

type Fetch = dyn Fn(String, &mut App) -> Task<Result<PathBuf, String>>;

/// How to get web images: set by the host as a global. The view itself
/// never uses the network.
#[derive(Clone)]
pub enum WebImages {
    /// Not shown, and why.
    Off(SharedString),
    /// Gives the file an `http(s)` image was put in. The host limits how many
    /// it fetches at once.
    Fetched(Rc<Fetch>),
}

impl Default for WebImages {
    fn default() -> Self {
        Self::Off("web images are not shown".into())
    }
}

impl Global for WebImages {}

/// What a row shows for one image.
pub(crate) enum Shown {
    /// The size is not known yet.
    Loading,
    /// Width and height in logical pixels: the image's own (1:1, like a
    /// browser) or those its `<img>` asks for, and the pixels once decoded
    /// (again, after an eviction).
    Sized {
        width: f32,
        height: f32,
        pixels: Option<Arc<RenderImage>>,
    },
    Failed(SharedString),
}

/// The images of one view, by where they are.
pub(crate) struct Images {
    base: Option<PathBuf>,
    entries: HashMap<Source, Entry>,
    view: WeakEntity<MarkdownView>,
    /// [`Pool::clock`] when the view last rendered.
    rendered: u64,
}

#[derive(Default)]
struct Entry {
    /// The file it is read from, links followed; known with the size.
    file: Option<PathBuf>,
    /// The folder to watch for it: its own, or the nearest one there is.
    folder: Option<PathBuf>,
    /// Gets the file and reads its size. Dropped, it does not go on.
    loading: Option<Task<()>>,
    /// When the web image could not be shown.
    failed: Option<Instant>,
    /// Of `file` when its size was read. `None`: it was not there.
    stamp: Option<Stamp>,
    /// `file` changed since the pixels were decoded.
    changed: bool,
    /// `file` will be looked at in a moment.
    checking: bool,
    size: Option<Result<(u32, u32), SharedString>>,
    pixels: Option<Pixels>,
    job: Job,
    /// The screen scale factor and the largest width wanted, in logical
    /// pixels.
    scale: f32,
    width: f32,
    /// [`Images::rendered`] when last drawn, and in which blocks.
    drawn: u64,
    blocks: Vec<usize>,
}

/// Tells a changed file from the same one.
type Stamp = (u64, Option<SystemTime>);

struct Pixels {
    image: Arc<RenderImage>,
    /// Decoded for this screen scale factor and this width.
    scale: f32,
    width: f32,
    bytes: usize,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Job {
    #[default]
    None,
    /// Reading the size.
    Probing,
    /// Waits for its turn to be decoded.
    Waiting,
    Decoding,
}

/// What the views share: the memory budget and the decode queue.
struct Pool {
    views: Vec<Weak<RefCell<Images>>>,
    /// The view rendered last: its images are on screen, those of the
    /// others (hidden tabs) may not be.
    front: Weak<RefCell<Images>>,
    /// One more at each render of a view.
    clock: u64,
    decoding: usize,
    budget: usize,
}

impl Default for Pool {
    fn default() -> Self {
        Self {
            views: Vec::new(),
            front: Weak::new(),
            clock: 0,
            decoding: 0,
            budget: BUDGET,
        }
    }
}

impl Global for Pool {}

impl Pool {
    fn live_views(&mut self) -> Vec<Rc<RefCell<Images>>> {
        self.views.retain(|v| v.strong_count() > 0);
        self.views.iter().filter_map(Weak::upgrade).collect()
    }
}

/// `images`' view renders: the images it draws from here on are on screen.
pub(crate) fn begin_render(images: &Rc<RefCell<Images>>, cx: &mut App) {
    let pool = cx.default_global::<Pool>();
    pool.clock += 1;
    pool.front = Rc::downgrade(images);
    images.borrow_mut().rendered = pool.clock;
}

/// Starts decoding waiting images, those on screen first (drawn last), up
/// to [`MAX_DECODING`]. Those scrolled past meanwhile are dropped from the
/// queue: they wait again when drawn again.
fn decode_waiting(cx: &mut App) {
    while cx.default_global::<Pool>().decoding < MAX_DECODING {
        let views = cx.default_global::<Pool>().live_views();
        type Order = (Reverse<u64>, Option<usize>);
        let mut next: Option<(Order, Rc<RefCell<Images>>, Source)> = None;
        for images in &views {
            let mut images_mut = images.borrow_mut();
            let rendered = images_mut.rendered;
            for (source, entry) in &mut images_mut.entries {
                if entry.job != Job::Waiting {
                    continue;
                }
                if entry.drawn != rendered {
                    entry.job = Job::None;
                    continue;
                }
                let order = (Reverse(entry.drawn), entry.blocks.first().copied());
                if next.as_ref().is_none_or(|(o, ..)| order < *o) {
                    next = Some((order, images.clone(), source.clone()));
                }
            }
        }
        let Some((_, images, source)) = next else {
            return;
        };
        start_decoding(&images, source, cx);
    }
}

fn start_decoding(images: &Rc<RefCell<Images>>, source: Source, cx: &mut App) {
    let mut images_mut = images.borrow_mut();
    let view = images_mut.view.clone();
    let entry = images_mut
        .entries
        .get_mut(&source)
        .expect("a waiting image");
    let (Some(Ok(_)), Some(file)) = (&entry.size, entry.file.clone()) else {
        entry.job = Job::None;
        return;
    };
    entry.job = Job::Decoding;
    entry.changed = false;
    let (scale, width) = (entry.scale, entry.width);
    let target = (width * scale).ceil().max(1.) as u32;
    drop(images_mut);

    cx.default_global::<Pool>().decoding += 1;
    let svg = cx.svg_renderer();
    let images = Rc::downgrade(images);
    // Detached: it must give its place back, even if the view is gone.
    cx.spawn(async move |cx| {
        let decoded = cx
            .background_executor()
            .spawn(async move { decode(&file, target, &svg) })
            .await;
        cx.update(|cx| {
            cx.default_global::<Pool>().decoding -= 1;
            let decoded = decoded.map(|image| Pixels {
                bytes: byte_size(&image),
                image,
                scale,
                width,
            });
            if let Some(images) = images.upgrade() {
                let blocks = images.borrow_mut().decoded(&source, decoded, cx);
                view.update(cx, |view, cx| view.images_changed(blocks, cx))
                    .ok();
            }
            evict(cx);
            decode_waiting(cx);
        });
    })
    .detach();
}

/// Frees the images drawn longest ago until the rest fits the budget. Their
/// size is kept, so rows keep their height; drawn again, they are decoded
/// again. Those on screen stay.
fn evict(cx: &mut App) {
    let pool = cx.default_global::<Pool>();
    let (budget, front) = (pool.budget, pool.front.upgrade());
    let views = pool.live_views();
    let mut total = 0;
    let mut hidden = Vec::new();
    for images in &views {
        let is_front = front.as_ref().is_some_and(|f| Rc::ptr_eq(f, images));
        let images_ref = images.borrow();
        for (source, entry) in &images_ref.entries {
            let Some(pixels) = &entry.pixels else {
                continue;
            };
            total += pixels.bytes;
            if !(is_front && entry.drawn == images_ref.rendered) {
                hidden.push((entry.drawn, images.clone(), source.clone()));
            }
        }
    }
    if total <= budget {
        return;
    }
    hidden.sort_by_key(|(drawn, ..)| *drawn);
    for (_, images, source) in hidden {
        if total <= budget {
            return;
        }
        let mut images = images.borrow_mut();
        let pixels = images
            .entries
            .get_mut(&source)
            .and_then(|e| e.pixels.take());
        if let Some(pixels) = pixels {
            total -= pixels.bytes;
            cx.drop_image(pixels.image, None);
        }
    }
}

fn byte_size(image: &RenderImage) -> usize {
    (0..image.frame_count())
        .filter_map(|i| image.as_bytes(i))
        .map(<[u8]>::len)
        .sum()
}

impl Images {
    pub(crate) fn new(view: WeakEntity<MarkdownView>, cx: &mut App) -> Rc<RefCell<Self>> {
        let images = Rc::new(RefCell::new(Self {
            base: None,
            entries: HashMap::new(),
            view,
            rendered: 0,
        }));
        let pool = cx.default_global::<Pool>();
        pool.views.push(Rc::downgrade(&images));
        images
    }

    pub(crate) fn base(&self) -> Option<&Path> {
        self.base.as_deref()
    }

    /// Sets the folder relative sources start from; forgets every image
    /// if it changed.
    pub(crate) fn set_base(&mut self, base: Option<PathBuf>, cx: &mut App) -> bool {
        if self.base == base {
            return false;
        }
        self.base = base;
        self.clear(cx);
        true
    }

    /// Frees every image, on the GPU too.
    pub(crate) fn clear(&mut self, cx: &mut App) {
        for (_, entry) in self.entries.drain() {
            if let Some(pixels) = entry.pixels {
                cx.drop_image(pixels.image, None);
            }
        }
    }

    /// Forgets the web images: how to get them changed.
    fn clear_web(&mut self, cx: &mut App) {
        self.forget(cx, |source, _| matches!(source, Source::Web(_)));
    }

    /// Drawn again, they are loaded again. What loads them stops.
    fn forget(&mut self, cx: &mut App, which: impl Fn(&Source, &Entry) -> bool) -> bool {
        let before = self.entries.len();
        for (_, entry) in self
            .entries
            .extract_if(|source, entry| which(source, entry))
        {
            if let Some(pixels) = entry.pixels {
                cx.drop_image(pixels.image, None);
            }
        }
        self.entries.len() < before
    }

    /// What to show for `image` in block `block`, on screen. Starts loading it
    /// (again, if evicted, changed, or if it is now to be drawn larger) at no
    /// more than the width it is shown at. `column`: that of the text.
    pub(crate) fn get(
        &mut self,
        image: &Image,
        block: usize,
        column: f32,
        scale: f32,
        cx: &mut App,
    ) -> Shown {
        let source = match resolve(&image.src, self.base.as_deref()) {
            Ok(source) => source,
            Err(why) => return Shown::Failed(why.into()),
        };
        let entry = self.entries.entry(source.clone()).or_default();
        if entry.drawn != self.rendered {
            entry.drawn = self.rendered;
            entry.blocks.clear();
            entry.width = 0.;
        }
        entry.blocks.push(block);
        entry.scale = scale;
        let size = match &entry.size {
            None => {
                if entry.job == Job::None {
                    entry.job = Job::Probing;
                    entry.loading = Some(load(source, self.view.clone(), cx));
                }
                return Shown::Loading;
            }
            Some(Err(why)) => return Shown::Failed(why.clone()),
            Some(Ok(size)) => *size,
        };
        let (width, height) = size_shown(size, &image.html, column);
        entry.width = entry.width.max(width.min(column));
        let ready = !entry.changed
            && (entry.pixels.as_ref()).is_some_and(|p| p.scale == scale && p.width >= entry.width);
        if !ready && entry.job == Job::None {
            entry.job = Job::Waiting;
            // After this frame: every image it draws is then in the queue.
            cx.defer(decode_waiting);
        }
        Shown::Sized {
            width,
            height,
            // Of another scale, or of before a change: still shown meanwhile.
            pixels: entry.pixels.as_ref().map(|p| p.image.clone()),
        }
    }

    pub(crate) fn known(&self, src: &str) -> Known {
        let entry = resolve(src, self.base.as_deref())
            .ok()
            .and_then(|source| self.entries.get(&source));
        entry.map_or(Known::default(), |e| Known {
            size: e.size.clone().and_then(Result::ok),
            pixels: e.pixels.as_ref().map(|p| p.image.clone()),
        })
    }

    /// Stores what was found out; returns the blocks whose height may have
    /// changed, and whether the image is in another file than thought.
    fn loaded(&mut self, source: &Source, found: Found, now: Instant) -> (Vec<usize>, bool) {
        let Some(entry) = self.entries.get_mut(source) else {
            return (Vec::new(), false);
        };
        entry.stamp = found.stamp;
        let failed = found.size.is_err() && matches!(source, Source::Web(_));
        entry.failed = failed.then_some(now);
        let moved = (&entry.file, &entry.folder) != (&found.file, &found.folder);
        (entry.file, entry.folder) = (found.file, found.folder);
        (self.sized(source, found.size), moved)
    }

    /// Stores a size; returns the blocks whose height may have changed.
    fn sized(&mut self, source: &Source, size: Result<(u32, u32), String>) -> Vec<usize> {
        let Some(entry) = self.entries.get_mut(source) else {
            return Vec::new();
        };
        entry.job = Job::None;
        entry.size = Some(size.map_err(Into::into));
        entry.blocks.clone()
    }

    /// Stores decoded pixels, or why there are none; same result.
    fn decoded(
        &mut self,
        source: &Source,
        decoded: Result<Pixels, String>,
        cx: &mut App,
    ) -> Vec<usize> {
        match decoded {
            Err(why) => self.sized(source, Err(why)),
            Ok(pixels) => {
                if let Some(entry) = self.entries.get_mut(source) {
                    entry.job = Job::None;
                    if let Some(old) = entry.pixels.replace(pixels) {
                        cx.drop_image(old.image, None);
                    }
                }
                Vec::new()
            }
        }
    }
}

/// What a view knows of an image already.
#[derive(Default)]
pub(crate) struct Known {
    pub(crate) size: Option<(u32, u32)>,
    pub(crate) pixels: Option<Arc<RenderImage>>,
}

impl MarkdownView {
    /// The folders of the images' files, for the host to watch. Not those of
    /// web images. They may change on [`ViewEvent::ImagesFound`].
    pub fn image_folders(&self) -> HashSet<PathBuf> {
        let images = self.images.borrow();
        let local = |(source, _): &(&Source, &Entry)| matches!(source, Source::File(_));
        let files = images.entries.iter().filter(local);
        files
            .filter_map(|(_, entry)| entry.folder.clone())
            .collect()
    }

    /// `path`, a file or a folder of [`Self::image_folders`], may have
    /// changed (`None`: any): the images there that did are read again.
    pub fn image_files_changed(&mut self, path: Option<&Path>, cx: &mut Context<Self>) {
        if path.is_none() {
            self.retry_web_images(cx);
        }
        let mut looked = Vec::new();
        for (source, entry) in &mut self.images.borrow_mut().entries {
            let (Some(file), Source::File(_)) = (&entry.file, source) else {
                continue;
            };
            // Its folder is not there (yet): any on the way to it.
            let far = entry.folder.as_deref() != file.parent();
            let here =
                |p: &Path| file == p || file.parent() == Some(p) || far && file.starts_with(p);
            if path.is_none_or(here) && !entry.checking {
                entry.checking = true;
                looked.push((source.clone(), file.clone(), far));
            }
        }
        for (source, file, far) in looked {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(SETTLE).await;
                // One more change from here on is another check.
                let checked = this.update(cx, |this, cx| {
                    let mut images = this.images.borrow_mut();
                    let entry = images.entries.get_mut(&source)?;
                    entry.checking = false;
                    Some((entry.stamp, cx.svg_renderer()))
                });
                let Ok(Some((before, svg))) = checked else {
                    return;
                };
                let found = cx
                    .background_executor()
                    .spawn(
                        async move { (far || stamp(&file) != before).then(|| find(&file, &svg)) },
                    )
                    .await;
                let Some(found) = found else { return };
                this.update(cx, |this, cx| {
                    if let Some(entry) = this.images.borrow_mut().entries.get_mut(&source) {
                        entry.changed = true;
                    }
                    this.image_found(&source, found, cx);
                })
                .ok();
            })
            .detach();
        }
    }

    /// Asks again for the web images that failed, not too soon.
    fn retry_web_images(&mut self, cx: &mut Context<Self>) {
        if !matches!(cx.try_global(), Some(WebImages::Fetched(_))) {
            return;
        }
        let now = cx.background_executor().now();
        let old = |_: &Source, e: &Entry| e.failed.is_some_and(|at| now - at >= RETRY);
        if self.images.borrow_mut().forget(cx, old) {
            cx.notify();
        }
    }

    /// How to get web images changed.
    pub(crate) fn web_images_changed(&mut self, cx: &mut Context<Self>) {
        self.images.borrow_mut().clear_web(cx);
        self.list.remeasure();
        cx.notify();
    }

    fn image_found(&mut self, source: &Source, found: Found, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let (blocks, moved) = self.images.borrow_mut().loaded(source, found, now);
        self.images_changed(blocks, cx);
        if moved {
            cx.emit(ViewEvent::ImagesFound);
        }
    }

    /// Images got their size or pixels: redraws, measuring the rows of
    /// `blocks` again.
    fn images_changed(&mut self, blocks: Vec<usize>, cx: &mut Context<Self>) {
        for block in blocks {
            let row = self.folds.row_of(block);
            // Folded, or removed by an edit, since.
            if self.folds.is_shown(block) && row < self.list.item_count() {
                self.list.remeasure_items(row..row + 1);
            }
        }
        cx.notify();
    }
}

/// What reading an image's header tells.
struct Found {
    file: Option<PathBuf>,
    folder: Option<PathBuf>,
    stamp: Option<Stamp>,
    size: Result<(u32, u32), String>,
}

fn find(path: &Path, svg: &SvgRenderer) -> Found {
    // If it is not there (yet): in the nearest folder that is.
    let real = path.ancestors().find_map(|there| {
        let real = there.canonicalize().ok()?;
        let rest = path.strip_prefix(there).ok()?;
        Some(match rest.as_os_str().is_empty() {
            true => (real.parent().map(Path::to_path_buf), real),
            false => (Some(real.clone()), real.join(rest)),
        })
    });
    let (folder, file) = real.unzip();
    Found {
        file,
        folder: folder.flatten(),
        // Before it is read: a change meanwhile is seen.
        stamp: stamp(path),
        size: probe(path, svg),
    }
}

/// Whether `bytes` start as an image does, of a kind shown or not: not what
/// a server may answer in its place, such as a page to log in.
pub fn is_image(bytes: &[u8]) -> bool {
    let gzip = bytes.starts_with(&[0x1f, 0x8b]);
    if gzip || image::guess_format(bytes).is_ok() {
        return true;
    }
    let start = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]).to_lowercase();
    let html = start.find("<html").unwrap_or(start.len());
    start
        .trim_start_matches('\u{feff}')
        .trim_start()
        .starts_with('<')
        && start[..html].contains("<svg")
        && !start.contains("<!doctype html")
}

fn stamp(path: &Path) -> Option<Stamp> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.len(), meta.modified().ok()))
}

/// Gets the image, if it is on the web, and reads its size in the background.
fn load(source: Source, view: WeakEntity<MarkdownView>, cx: &mut App) -> Task<()> {
    let svg = cx.svg_renderer();
    let file = source.clone().file(cx);
    cx.spawn(async move |cx| {
        let found = match file.await {
            Ok(file) => {
                cx.background_executor()
                    .spawn(async move { find(&file, &svg) })
                    .await
            }
            Err(why) => Found {
                file: None,
                folder: None,
                stamp: None,
                size: Err(why),
            },
        };
        view.update(cx, |view, cx| view.image_found(&source, found, cx))
            .ok();
    })
}

/// The size an image of `width` x `height` pixels is shown at, in logical
/// pixels, if the text is `column` wide.
fn size_shown((width, height): (u32, u32), html: &HtmlImage, column: f32) -> (f32, f32) {
    let ratio = width as f32 / height as f32;
    let wanted = html.width.map(|width| match width {
        Length::Px(width) => width as f32,
        Length::Percent(part) => column * part as f32 / 100.,
    });
    match (wanted, html.height.map(|h| h as f32)) {
        (Some(width), Some(height)) => (width, height),
        (Some(width), None) => (width, width / ratio),
        (None, Some(height)) => (height * ratio, height),
        (None, None) => (width as f32, height as f32),
    }
}

/// A readable image file, not too big.
fn open(path: &Path) -> Result<File, String> {
    // A named pipe would block forever: check the file type first.
    let meta = std::fs::metadata(path).map_err(|e| io_error(path, e))?;
    if !meta.is_file() {
        return Err(format!("{}: not a file", path.display()));
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(format!(
            "{}: over {} MB",
            path.display(),
            MAX_FILE_BYTES >> 20
        ));
    }
    File::open(path).map_err(|e| io_error(path, e))
}

/// The file's reader (at its start) and format; `None`: not a raster image.
type Raster = (ImageReader<BufReader<File>>, ImageFormat);
fn raster(path: &Path) -> Result<Option<Raster>, String> {
    let reader = ImageReader::new(BufReader::new(open(path)?))
        .with_guessed_format()
        .map_err(|e| io_error(path, e))?;
    Ok(reader.format().map(|format| (reader, format)))
}

/// The image's size, oriented (a phone photo taken upright is taller than
/// wide even if stored sideways). Decodes nothing.
fn probe(path: &Path, svg: &SvgRenderer) -> Result<(u32, u32), String> {
    let (width, height) = if let Some((reader, _)) = raster(path)? {
        let mut decoder = reader.into_decoder().map_err(|e| e.to_string())?;
        let (w, h) = decoder.dimensions();
        use image::metadata::Orientation::*;
        match decoder.orientation() {
            Ok(Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH) => (h, w),
            _ => (w, h),
        }
    } else {
        // Not a raster format: SVG, or not an image. SVGs are small:
        // drawing one at its own size gives that size.
        let size = render_svg(path, 1., svg)?.size(0);
        (size.width.0 as u32, size.height.0 as u32)
    };
    match width == 0 || height == 0 {
        true => Err("empty image".into()),
        false => Ok((width, height)),
    }
}

/// Drawn at `scale` times its own size.
fn render_svg(path: &Path, scale: f32, svg: &SvgRenderer) -> Result<Arc<RenderImage>, String> {
    let bytes = std::fs::read(path).map_err(|e| io_error(path, e))?;
    // GPUI draws twice as big as asked (to shrink it, smoother).
    svg.render_single_frame(&bytes, scale / SMOOTH_SVG_SCALE_FACTOR)
        .map_err(|_| "not an image (or an unsupported format)".to_string())
}

fn io_error(path: &Path, e: std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::NotFound => format!("{}: not found", path.display()),
        _ => format!("{}: {e}", path.display()),
    }
}

/// Decodes at `target` device pixels wide at most (never wider than the
/// image), in GPUI's BGRA order; every frame of an animated GIF or WebP
/// (only the first if they would not fit the budget).
fn decode(path: &Path, target: u32, svg: &SvgRenderer) -> Result<Arc<RenderImage>, String> {
    let err = |e: image::ImageError| e.to_string();
    let Some((reader, format)) = raster(path)? else {
        let width = probe(path, svg)?.0;
        // Sharp at any scale factor: may be drawn past its own size.
        return render_svg(path, target as f32 / width as f32, svg);
    };
    let frames = match format {
        ImageFormat::Gif => {
            let decoder = GifDecoder::new(reader.into_inner()).map_err(err)?;
            check_size(&decoder)?;
            animation(decoder.into_frames(), target)?
        }
        ImageFormat::WebP => {
            let decoder = WebPDecoder::new(reader.into_inner()).map_err(err)?;
            check_size(&decoder)?;
            match decoder.has_animation() {
                true => animation(decoder.into_frames(), target)?,
                false => vec![still(decoder, target)?],
            }
        }
        _ => {
            vec![still(reader.into_decoder().map_err(err)?, target)?]
        }
    };
    Ok(Arc::new(RenderImage::new(frames)))
}

/// The image at its own resolution (within [`MAX_SIDE`]) and its size, for
/// the viewer. An SVG is drawn to fill `window` (device pixels), and that
/// is its size.
pub(crate) fn decode_original(
    path: &Path,
    window: Size<f32>,
    svg: &SvgRenderer,
) -> Result<((u32, u32), Arc<RenderImage>), String> {
    let (width, height) = probe(path, svg)?;
    if raster(path)?.is_none() {
        let fill = (window.width / width as f32).min(window.height / height as f32);
        let image = render_svg(
            path,
            fill.max(1.).min(MAX_SIDE as f32 / width.max(height) as f32),
            svg,
        )?;
        let size = image.size(0);
        return Ok(((size.width.0 as u32, size.height.0 as u32), image));
    }
    Ok(((width, height), decode(path, width, svg)?))
}

/// Refuses an image that would take more than [`MAX_DECODED`]: a small file
/// can hold a huge one.
fn check_size(decoder: &impl ImageDecoder) -> Result<(), String> {
    let (w, h) = decoder.dimensions();
    match decoder.total_bytes() > MAX_DECODED {
        true => Err(format!("too large ({w} x {h})")),
        false => Ok(()),
    }
}

fn still(mut decoder: impl ImageDecoder, target: u32) -> Result<Frame, String> {
    check_size(&decoder)?;
    let orientation = decoder.orientation().ok();
    let mut image = DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
    if let Some(o) = orientation {
        image.apply_orientation(o);
    }
    Ok(Frame::new(shrunk(image, target)))
}

/// The frames, each shrunk before the next one is decoded.
fn animation(frames: Frames, target: u32) -> Result<Vec<Frame>, String> {
    let mut out: Vec<Frame> = Vec::new();
    let mut bytes = 0;
    for frame in frames {
        let frame = frame.map_err(|e| e.to_string())?;
        let (left, top, delay) = (frame.left(), frame.top(), frame.delay());
        let buffer = shrunk(frame.into_buffer().into(), target);
        bytes += buffer.len();
        out.push(Frame::from_parts(buffer, left, top, delay));
        if bytes > BUDGET {
            out.truncate(1);
            break;
        }
    }
    match out.is_empty() {
        true => Err("no frame in the animation".into()),
        false => Ok(out),
    }
}

/// At most `target` wide, as BGRA.
fn shrunk(mut image: DynamicImage, target: u32) -> image::RgbaImage {
    let target = target.min(MAX_SIDE);
    if image.width() > target || image.height() > MAX_SIDE {
        // Fast box-filter downscale; good for shrinking.
        image = image.thumbnail(target, MAX_SIDE);
    }
    bgra(image.into_rgba8())
}

/// RGBA -> BGRA, which GPUI draws.
fn bgra(mut buffer: image::RgbaImage) -> image::RgbaImage {
    for pixel in buffer.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    buffer
}

/// Where an image is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Source {
    File(PathBuf),
    Web(String),
}

impl Source {
    /// The file to read it from.
    pub(crate) fn file(self, cx: &mut App) -> Task<Result<PathBuf, String>> {
        let url = match self {
            Self::File(path) => return Task::ready(Ok(path)),
            Self::Web(url) => url,
        };
        match cx.try_global::<WebImages>().cloned().unwrap_or_default() {
            WebImages::Off(why) => Task::ready(Err(why.into())),
            WebImages::Fetched(fetch) => fetch(url, cx),
        }
    }
}

fn is_web(src: &str) -> bool {
    let starts = |with: &str| {
        let start = src.get(..with.len());
        start.is_some_and(|s| s.eq_ignore_ascii_case(with))
    };
    starts("http://") || starts("https://")
}

/// What `src` names: a web URL, a file relative to `base` (the document's
/// folder), an absolute path, or a `file://` URL; `%20` and other escapes
/// decoded. `data:` URLs are not shown yet.
pub(crate) fn resolve(src: &str, base: Option<&Path>) -> Result<Source, &'static str> {
    if is_web(src) {
        return Ok(Source::Web(src.into()));
    }
    if src
        .get(..5)
        .is_some_and(|s| s.eq_ignore_ascii_case("data:"))
    {
        return Err("data: URLs are not shown yet");
    }
    let path = match src.strip_prefix("file://") {
        // `file:///C:/x` on Windows: drop the `/` before the drive.
        Some(rest) => match rest.as_bytes() {
            [b'/', _, b':', ..] if cfg!(windows) => &rest[1..],
            _ => rest,
        },
        None if src.contains("://") => return Err("unsupported URL"),
        None => src,
    };
    let path = PathBuf::from(&*percent_decode(path));
    if path.is_absolute() {
        return Ok(Source::File(path));
    }
    match base {
        Some(base) => Ok(Source::File(base.join(path))),
        None => Err("save the file first: relative to its folder"),
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{Source, resolve};

    #[test]
    fn sources_resolve_against_the_folder() {
        let base = Path::new("/notes/sub");
        assert_eq!(
            resolve("img/my%20cat.png", Some(base)),
            Ok(Source::File(PathBuf::from("/notes/sub/img/my cat.png")))
        );
        assert_eq!(
            resolve("../a b.png", Some(base)),
            Ok(Source::File(PathBuf::from("/notes/sub/../a b.png")))
        );
        #[cfg(unix)]
        {
            assert_eq!(
                resolve("/x/y.png", None),
                Ok(Source::File(PathBuf::from("/x/y.png")))
            );
            assert_eq!(
                resolve("file:///x/%C3%A9t%C3%A9.png", None),
                Ok(Source::File(PathBuf::from("/x/été.png")))
            );
        }
        assert!(resolve("a.png", None).is_err());
        for url in ["https://x.io/a%20b.png?c", "HTTP://x.io/a.png"] {
            assert_eq!(resolve(url, None), Ok(Source::Web(url.into())));
        }
        assert!(resolve("data:image/png;base64,xx", Some(base)).is_err());
        assert!(resolve("ftp://x.io/a.png", Some(base)).is_err());
    }

    /// A big image shrinks to the column, proportions kept, and is decoded
    /// at that size; a small one keeps its own size.
    #[gpui_kit::test]
    fn images_fit_the_column_and_decode_at_the_size_shown(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::{px, size};

        use crate::{MarkdownView, SharedParse, ViewStyle, test_style};

        let dir = std::env::temp_dir().join(format!("mdi-images-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        image::RgbaImage::new(2000, 1000)
            .save(dir.join("big pic.png"))
            .unwrap();
        image::RgbaImage::new(100, 50)
            .save(dir.join("small.png"))
            .unwrap();
        let text = "![Big](<big pic.png>)\n\n![small](small.png)\n\n![gone](gone.png)\n";
        let parse = SharedParse::default();
        cx.update(|cx| assert!(parse.sync(text.to_string(), cx, |_| {})));
        let style = test_style();
        let (view, cx) = cx.add_window_view(|_, cx| {
            let mut view = MarkdownView::new(parse.clone(), style, cx);
            view.set_base_dir(Some(dir.clone()), cx);
            view
        });
        cx.simulate_resize(size(px(1200.), px(2000.)));
        // Draw (starts loading), let the loads finish, draw with sizes.
        for _ in 0..3 {
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let big = cx.debug_bounds("image-0-0").expect("big image drawn");
        assert_eq!((big.size.width, big.size.height), (px(820.), px(410.)));
        let small = cx.debug_bounds("image-1-0").expect("small image drawn");
        assert_eq!((small.size.width, small.size.height), (px(100.), px(50.)));
        assert!(
            cx.debug_bounds("image-2-0").is_none(),
            "missing file: no image"
        );
        let scale = cx.update(|window, _| window.scale_factor());
        view.read_with(cx, |view, _| {
            let images = view.images.borrow();
            let pixels = |name: &str| {
                let entry = &images.entries[&Source::File(dir.join(name))];
                entry.pixels.as_ref().expect("decoded").image.size(0)
            };
            assert_eq!(pixels("big pic.png").width.0, (820. * scale).ceil() as i32);
            assert_eq!(pixels("small.png").width.0, 100);
            assert!(matches!(
                images.entries[&Source::File(dir.join("gone.png"))].size,
                Some(Err(_))
            ));
        });
        // The column follows the size of the text.
        let small = ViewStyle {
            font_size: px(8.5),
            ..test_style()
        };
        view.update(cx, |view, cx| view.set_style(small, cx));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let big = cx.debug_bounds("image-0-0").unwrap();
        assert_eq!((big.size.width, big.size.height), (px(410.), px(205.)));
        std::fs::remove_dir_all(&dir).ok();
    }

    /// An `<img>`'s size; web images through the host; a file changed, gone
    /// and back.
    #[gpui_kit::test]
    fn sizes_web_and_changes(cx: &mut gpui_kit::TestAppContext) {
        use std::{cell::Cell, rc::Rc};

        use gpui_kit::{Task, px, size};

        use super::{SETTLE, WebImages};
        use crate::{MarkdownView, SharedParse, test_style};

        let dir = std::env::temp_dir().join(format!("mdi-img-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let save = |name: &str, w, h| image::RgbaImage::new(w, h).save(dir.join(name)).unwrap();
        save("a.png", 400, 200);
        save("web.png", 60, 30);
        let text = "<p align=\"center\"><img src=\"a.png\" width=\"200\"></p>\n\n\
                    <img src=\"a.png\" height=\"50\"> <img src=\"a.png\" width=\"50%\">\n\n\
                    ![w](https://x.io/w.png)\n\n![no](https://x.io/no.png)\n";
        let asked = Rc::new(Cell::new(0));
        let (count, file) = (asked.clone(), dir.join("web.png"));
        let fetch = move |url: String, _: &mut gpui_kit::App| {
            count.set(count.get() + 1);
            Task::ready(match url.ends_with("/w.png") {
                true => Ok(file.clone()),
                false => Err("no such page".into()),
            })
        };
        let parse = SharedParse::default();
        cx.update(|cx| assert!(parse.sync(text.to_string(), cx, |_| {})));
        let (view, cx) = cx.add_window_view(|_, cx| {
            let mut view = MarkdownView::new(parse.clone(), test_style(), cx);
            view.set_base_dir(Some(dir.clone()), cx);
            view
        });
        cx.simulate_resize(size(px(1200.), px(2000.)));
        let settle = |cx: &mut gpui_kit::VisualTestContext| {
            for _ in 0..4 {
                cx.run_until_parked();
                cx.update(|window, cx| window.draw(cx).clear(cx));
            }
        };
        let drawn = |cx: &mut gpui_kit::VisualTestContext, name| {
            let bounds = cx.debug_bounds(name)?;
            Some((bounds.size.width.as_f32(), bounds.size.height.as_f32()))
        };
        settle(cx);
        assert_eq!(drawn(cx, "image-0-0"), Some((200., 100.)));
        assert_eq!(drawn(cx, "image-1-0"), Some((100., 50.)));
        assert_eq!(drawn(cx, "image-1-1"), Some((410., 205.)));
        let middle = |cx: &mut gpui_kit::VisualTestContext, name| {
            cx.debug_bounds(name).unwrap().center().x.as_f32()
        };
        let row = cx.debug_bounds("image-1-0").unwrap().left().as_f32();
        assert_eq!(middle(cx, "image-0-0"), row + 410., "centered");
        // No way to get it, then one: asked once per image.
        assert_eq!(drawn(cx, "image-2-0"), None);
        cx.update(|_, cx| cx.set_global(WebImages::Fetched(Rc::new(fetch))));
        settle(cx);
        assert_eq!(drawn(cx, "image-2-0"), Some((60., 30.)));
        assert_eq!(drawn(cx, "image-3-0"), None);
        assert_eq!(asked.get(), 2);
        let folders = view.read_with(cx, |view, _| view.image_folders());
        assert_eq!(folders, [dir.clone()].into());

        let changed = |cx: &mut gpui_kit::VisualTestContext| {
            let path = dir.join("a.png");
            view.update(cx, |view, cx| view.image_files_changed(Some(&path), cx));
            cx.executor().advance_clock(SETTLE * 2);
            settle(cx);
        };
        let pixels = |cx: &mut gpui_kit::VisualTestContext| {
            view.read_with(cx, |view, _| {
                let images = view.images.borrow();
                let pixels = &images.entries[&Source::File(dir.join("a.png"))].pixels;
                pixels.as_ref().map(|p| p.image.id)
            })
        };
        let before = pixels(cx);
        changed(cx);
        assert_eq!(pixels(cx), before, "the same file: not read again");
        save("a.png", 300, 300);
        changed(cx);
        assert_eq!(drawn(cx, "image-0-0"), Some((200., 200.)));
        assert_ne!(pixels(cx), before);
        std::fs::remove_file(dir.join("a.png")).unwrap();
        changed(cx);
        assert_eq!(drawn(cx, "image-0-0"), None);
        save("a.png", 400, 100);
        changed(cx);
        assert_eq!(drawn(cx, "image-0-0"), Some((200., 50.)));

        // One that failed is asked for again, but not at once.
        let back = |cx: &mut gpui_kit::VisualTestContext| {
            view.update(cx, |view, cx| view.image_files_changed(None, cx));
            settle(cx);
        };
        back(cx);
        assert_eq!(asked.get(), 2);
        cx.executor().advance_clock(super::RETRY);
        back(cx);
        assert_eq!(asked.get(), 3, "the other one is there");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Written before its folder, which then comes with it in two steps.
    #[gpui_kit::test]
    fn a_folder_made_later(cx: &mut gpui_kit::TestAppContext) {
        use super::SETTLE;
        use crate::{MarkdownView, SharedParse, test_style};

        let dir = std::env::temp_dir().join(format!("mdi-img-late-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let parse = SharedParse::default();
        cx.update(|cx| assert!(parse.sync("![](in/it/a.png)\n".to_string(), cx, |_| {})));
        let (view, cx) = cx.add_window_view(|_, cx| {
            let mut view = MarkdownView::new(parse.clone(), test_style(), cx);
            view.set_base_dir(Some(dir.clone()), cx);
            view
        });
        let look = |changed: Option<&Path>, cx: &mut gpui_kit::VisualTestContext| {
            if changed.is_some() {
                view.update(cx, |view, cx| view.image_files_changed(changed, cx));
                cx.executor().advance_clock(SETTLE * 2);
            }
            for _ in 0..4 {
                cx.run_until_parked();
                cx.update(|window, cx| window.draw(cx).clear(cx));
            }
            let folders = view.read_with(cx, |view, _| view.image_folders());
            (folders, cx.debug_bounds("image-0-0").is_some())
        };
        assert_eq!(look(None, cx), ([dir.clone()].into(), false));
        let folder = dir.join("in/it");
        std::fs::create_dir_all(&folder).unwrap();
        assert_eq!(
            look(Some(&dir.join("in")), cx),
            ([folder.clone()].into(), false)
        );
        let file = folder.join("a.png");
        image::RgbaImage::new(20, 10).save(&file).unwrap();
        assert_eq!(look(Some(&file), cx), ([folder].into(), true));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn images_and_what_is_not() {
        use super::is_image;
        for image in [
            "\u{89}PNG",
            "GIF89a",
            "<svg>",
            "\u{feff}<?xml version='1.0'?>\n<!-- x -->\n<SVG>",
        ] {
            let bytes = match image.strip_prefix('\u{89}') {
                Some(_) => b"\x89PNG\r\n\x1a\n".to_vec(),
                None => image.as_bytes().to_vec(),
            };
            assert!(is_image(&bytes), "{image}");
        }
        for page in [
            "",
            "one",
            "<!DOCTYPE html><svg>",
            "<!-- x --><html><svg>",
            "see <svg>",
            "{}",
        ] {
            assert!(!is_image(page.as_bytes()), "{page}");
        }
    }

    /// A document of `count` images, 820 px wide, 100 high (328 KB each at
    /// scale 1), in a window showing a few.
    fn many_images(name: &str, count: usize) -> (PathBuf, String) {
        let dir = std::env::temp_dir().join(format!("mdi-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut text = String::new();
        for i in 0..count {
            image::RgbaImage::new(820, 100)
                .save(dir.join(format!("{i}.png")))
                .unwrap();
            text += &format!("![]({i}.png)\n\n");
        }
        (dir, text)
    }

    /// Past the budget, the images drawn longest ago are freed, never those
    /// on screen; rows keep their height, and scrolling back decodes again.
    #[gpui_kit::test]
    fn images_past_the_budget_are_freed_and_come_back(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::{px, size};

        use super::Pool;
        use crate::{MarkdownView, SharedParse, test_style};

        let (dir, text) = many_images("budget", 60);
        let offset = |i: usize| text.find(&format!("({i}.png)")).unwrap();
        cx.update(|cx| cx.default_global::<Pool>().budget = 1 << 20);
        let parse = SharedParse::default();
        cx.update(|cx| assert!(parse.sync(text.clone(), cx, |_| {})));
        let (view, cx) = cx.add_window_view(|_, cx| {
            let mut view = MarkdownView::new(parse.clone(), test_style(), cx);
            view.set_base_dir(Some(dir.clone()), cx);
            view
        });
        cx.simulate_resize(size(px(1000.), px(400.)));
        let settle = |cx: &mut gpui_kit::VisualTestContext| {
            for _ in 0..4 {
                cx.run_until_parked();
                cx.update(|window, cx| window.draw(cx).clear(cx));
            }
        };
        let has_pixels = |i: usize, cx: &mut gpui_kit::VisualTestContext| {
            view.read_with(cx, |view, _| {
                let images = view.images.borrow();
                let entry = images
                    .entries
                    .get(&Source::File(dir.join(format!("{i}.png"))));
                entry.is_some_and(|e| e.pixels.is_some())
            })
        };
        settle(cx);
        let height = cx.debug_bounds("image-1-0").expect("drawn").size.height;
        assert_eq!(height, px(100.));
        assert!(has_pixels(0, cx) && has_pixels(1, cx), "on screen: kept");

        view.update(cx, |view, cx| {
            view.scroll_to_offset(offset(40));
            cx.notify();
        });
        settle(cx);
        assert!(has_pixels(40, cx) && has_pixels(41, cx));
        assert!(!has_pixels(0, cx), "off screen: freed");
        assert!(!has_pixels(20, cx), "jumped over: never decoded");

        view.update(cx, |view, cx| {
            view.scroll_to_offset(offset(0));
            cx.notify();
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        // Before it is decoded again: the row has its height already.
        let height = cx.debug_bounds("image-0-0").expect("drawn").size.height;
        assert_eq!(height, px(100.));
        settle(cx);
        assert!(has_pixels(0, cx), "decoded again");
        assert_eq!(cx.update(|_, cx| cx.default_global::<Pool>().decoding), 0);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// An SVG is as big as it says, and sharp on a dense screen.
    #[gpui_kit::test]
    fn svgs_have_their_own_size(cx: &mut gpui_kit::TestAppContext) {
        let path = std::env::temp_dir().join(format!("mdi-{}.svg", std::process::id()));
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="88" height="20"><rect width="88" height="20" fill="red"/></svg>"#;
        std::fs::write(&path, svg).unwrap();
        let renderer = cx.update(|cx| cx.svg_renderer());
        assert_eq!(super::probe(&path, &renderer), Ok((88, 20)));
        let width = |target| {
            let image = super::decode(&path, target, &renderer).ok().unwrap();
            image.size(0).width.0
        };
        assert_eq!((width(88), width(176)), (88, 176));
        std::fs::remove_file(&path).ok();
    }

    /// A few KB that would take 2.7 GB.
    #[test]
    fn huge_images_are_refused() {
        struct Huge;
        impl image::ImageDecoder for Huge {
            fn dimensions(&self) -> (u32, u32) {
                (30_000, 30_000)
            }
            fn color_type(&self) -> image::ColorType {
                image::ColorType::Rgb8
            }
            fn read_image(self, _: &mut [u8]) -> image::ImageResult<()> {
                unreachable!("not decoded")
            }
            fn read_image_boxed(self: Box<Self>, _: &mut [u8]) -> image::ImageResult<()> {
                unreachable!("not decoded")
            }
        }
        let why = super::still(Huge, 820).err().unwrap();
        assert_eq!(why, "too large (30000 x 30000)");
    }

    #[test]
    fn animations_too_big_show_their_first_frame() {
        let frames = |n: usize| {
            let frame = || image::Frame::new(image::RgbaImage::new(2048, 2048)); // 16 MB
            image::Frames::new(Box::new((0..n).map(move |_| Ok(frame()))))
        };
        assert_eq!(super::animation(frames(3), 4096).unwrap().len(), 3);
        assert_eq!(super::animation(frames(12), 4096).unwrap().len(), 1);
        // Shrunk first: they fit.
        assert_eq!(super::animation(frames(12), 512).unwrap().len(), 12);
        assert!(super::animation(frames(0), 512).is_err());
    }
}
