//! Images of the Preview (`BlockKind::Image`): sources resolved against the
//! document's folder, read and decoded off the UI thread, a few at a time.
//! Sizes are kept until the view goes or its folder changes; pixels too,
//! within a budget shared by all previews ([`Pool`]).
//!
//! Pixels are decoded **at no more than the widest size the image can be
//! shown**: the text column (or the image's own width if smaller), in device
//! pixels. A 4000x3000 photo then holds ~1640x1230 pixels on a 2x screen
//! (8 MB) instead of 48 MB. A narrower window does not decode it again.
//!
//! The size comes first (the file header, before any decoding), so a row
//! gets its final height early and does not jump when the pixels arrive.

use std::{
    cell::RefCell,
    cmp::Reverse,
    collections::HashMap,
    fs::File,
    io::{BufReader, Seek as _},
    path::{Path, PathBuf},
    rc::{Rc, Weak},
    sync::Arc,
};

use gpui_kit::*;
use image::{
    AnimationDecoder, DynamicImage, Frame, Frames, ImageDecoder, ImageFormat, ImageReader,
    codecs::{gif::GifDecoder, webp::WebPDecoder},
};

use mdi_markdown::anchor::percent_decode;

use crate::MarkdownView;

/// Bigger files are not read: more likely a mistake than a picture.
const MAX_FILE_BYTES: u64 = 256 << 20;

/// Largest image decoded, in bytes (the `image` crate's own default, which
/// its decoders do not check by themselves): ~130 megapixels.
const MAX_DECODED: u64 = 512 << 20;

/// Decoded pixels kept, all previews together. Images on screen stay even
/// past it; the ones drawn longest ago go first.
const BUDGET: usize = 128 << 20;

/// Images decoded at the same time: a big photo takes ~50-100 MB meanwhile.
const MAX_DECODING: usize = 3;

/// Decoded images are at most this long or wide: what any GPU draws.
const MAX_SIDE: u32 = 8192;

/// What a row shows for one image.
pub(crate) enum Shown {
    /// The size is not known yet.
    Loading,
    /// Width and height in image pixels (shown 1:1 in logical pixels, like
    /// a browser), and the pixels once decoded (again, after an eviction).
    Sized {
        width: u32,
        height: u32,
        pixels: Option<Arc<RenderImage>>,
    },
    Failed(SharedString),
}

/// The images of one view, by resolved path.
pub(crate) struct Images {
    base: Option<PathBuf>,
    entries: HashMap<PathBuf, Entry>,
    view: WeakEntity<MarkdownView>,
    /// [`Pool::clock`] when the view last rendered.
    rendered: u64,
}

#[derive(Default)]
struct Entry {
    size: Option<Result<(u32, u32), SharedString>>,
    pixels: Option<Pixels>,
    job: Job,
    /// The screen scale factor and the width wanted, in logical pixels.
    scale: f32,
    max_width: f32,
    /// [`Images::rendered`] when last drawn, and in which blocks.
    drawn: u64,
    blocks: Vec<usize>,
}

struct Pixels {
    image: Arc<RenderImage>,
    /// Decoded for this screen scale factor.
    scale: f32,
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

/// What the previews share: the memory budget and the decode queue.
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
        let mut next: Option<(Order, Rc<RefCell<Images>>, PathBuf)> = None;
        for images in &views {
            let mut images_mut = images.borrow_mut();
            let rendered = images_mut.rendered;
            for (path, entry) in &mut images_mut.entries {
                if entry.job != Job::Waiting {
                    continue;
                }
                if entry.drawn != rendered {
                    entry.job = Job::None;
                    continue;
                }
                let order = (Reverse(entry.drawn), entry.blocks.first().copied());
                if next.as_ref().is_none_or(|(o, ..)| order < *o) {
                    next = Some((order, images.clone(), path.clone()));
                }
            }
        }
        let Some((_, images, path)) = next else {
            return;
        };
        start_decoding(&images, path, cx);
    }
}

fn start_decoding(images: &Rc<RefCell<Images>>, path: PathBuf, cx: &mut App) {
    let mut images_mut = images.borrow_mut();
    let view = images_mut.view.clone();
    let entry = images_mut.entries.get_mut(&path).expect("a waiting image");
    let Some(Ok((width, _))) = entry.size else {
        entry.job = Job::None;
        return;
    };
    entry.job = Job::Decoding;
    let scale = entry.scale;
    let target = ((width as f32).min(entry.max_width) * scale).ceil().max(1.) as u32;
    drop(images_mut);

    cx.default_global::<Pool>().decoding += 1;
    let svg = cx.svg_renderer();
    let images = Rc::downgrade(images);
    // Detached: it must give its place back, even if the view is gone.
    cx.spawn(async move |cx| {
        let file = path.clone();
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
            });
            if let Some(images) = images.upgrade() {
                let blocks = images.borrow_mut().decoded(&path, decoded, cx);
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
        for (path, entry) in &images_ref.entries {
            let Some(pixels) = &entry.pixels else {
                continue;
            };
            total += pixels.bytes;
            if !(is_front && entry.drawn == images_ref.rendered) {
                hidden.push((entry.drawn, images.clone(), path.clone()));
            }
        }
    }
    if total <= budget {
        return;
    }
    hidden.sort_by_key(|(drawn, ..)| *drawn);
    for (_, images, path) in hidden {
        if total <= budget {
            return;
        }
        let mut images = images.borrow_mut();
        let pixels = images.entries.get_mut(&path).and_then(|e| e.pixels.take());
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

    /// What to show for `src` in block `block`, on screen. Starts loading it
    /// (again, if evicted or if the scale factor changed) at no more than
    /// `max_width` logical pixels.
    pub(crate) fn get(
        &mut self,
        src: &str,
        block: usize,
        max_width: f32,
        scale: f32,
        cx: &mut App,
    ) -> Shown {
        let path = match resolve(src, self.base.as_deref()) {
            Ok(path) => path,
            Err(why) => return Shown::Failed(why.into()),
        };
        let entry = self.entries.entry(path.clone()).or_default();
        if entry.drawn != self.rendered {
            entry.drawn = self.rendered;
            entry.blocks.clear();
        }
        entry.blocks.push(block);
        (entry.scale, entry.max_width) = (scale, max_width);
        let (width, height) = match &entry.size {
            None => {
                if entry.job == Job::None {
                    entry.job = Job::Probing;
                    read_size(path, self.view.clone(), cx);
                }
                return Shown::Loading;
            }
            Some(Err(why)) => return Shown::Failed(why.clone()),
            Some(Ok(size)) => *size,
        };
        let ready = entry.pixels.as_ref().is_some_and(|p| p.scale == scale);
        if !ready && entry.job == Job::None {
            entry.job = Job::Waiting;
            // After this frame: every image it draws is then in the queue.
            cx.defer(decode_waiting);
        }
        Shown::Sized {
            width,
            height,
            // Of another scale: still shown meanwhile.
            pixels: entry.pixels.as_ref().map(|p| p.image.clone()),
        }
    }

    pub(crate) fn known(&self, src: &str) -> Known {
        let entry = resolve(src, self.base.as_deref())
            .ok()
            .and_then(|path| self.entries.get(&path));
        entry.map_or(Known::default(), |e| Known {
            size: e.size.clone().and_then(Result::ok),
            pixels: e.pixels.as_ref().map(|p| p.image.clone()),
        })
    }

    /// Stores a size; returns the blocks whose height may have changed.
    fn sized(&mut self, path: &Path, size: Result<(u32, u32), String>) -> Vec<usize> {
        let Some(entry) = self.entries.get_mut(path) else {
            return Vec::new();
        };
        entry.job = Job::None;
        entry.size = Some(size.map_err(Into::into));
        entry.blocks.clone()
    }

    /// Stores decoded pixels, or why there are none; same result.
    fn decoded(
        &mut self,
        path: &Path,
        decoded: Result<Pixels, String>,
        cx: &mut App,
    ) -> Vec<usize> {
        match decoded {
            Err(why) => self.sized(path, Err(why)),
            Ok(pixels) => {
                if let Some(entry) = self.entries.get_mut(path) {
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

/// Reads the size of `path` in the background.
fn read_size(path: PathBuf, view: WeakEntity<MarkdownView>, cx: &mut App) {
    let svg = cx.svg_renderer();
    cx.spawn(async move |cx| {
        let file = path.clone();
        let size = cx
            .background_executor()
            .spawn(async move { probe(&file, &svg) })
            .await;
        view.update(cx, |view, cx| {
            let blocks = view.images.borrow_mut().sized(&path, size);
            view.images_changed(blocks, cx);
        })
        .ok();
    })
    .detach();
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

/// The image's size, oriented (a phone photo taken upright is taller than
/// wide even if stored sideways). Decodes nothing.
fn probe(path: &Path, svg: &SvgRenderer) -> Result<(u32, u32), String> {
    let reader = ImageReader::new(BufReader::new(open(path)?))
        .with_guessed_format()
        .map_err(|e| io_error(path, e))?;
    let (width, height) = if reader.format().is_some() {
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
    let mut file = BufReader::new(open(path)?);
    let format = ImageReader::new(&mut file)
        .with_guessed_format()
        .map_err(|e| io_error(path, e))?
        .format();
    let Some(format) = format else {
        let width = probe(path, svg)?.0;
        // Sharp at any scale factor: may be drawn past its own size.
        return render_svg(path, target as f32 / width as f32, svg);
    };
    file.rewind().map_err(|e| io_error(path, e))?;
    let frames = match format {
        ImageFormat::Gif => {
            let decoder = GifDecoder::new(file).map_err(err)?;
            check_size(&decoder)?;
            animation(decoder.into_frames(), target)?
        }
        ImageFormat::WebP => {
            let decoder = WebPDecoder::new(file).map_err(err)?;
            check_size(&decoder)?;
            match decoder.has_animation() {
                true => animation(decoder.into_frames(), target)?,
                false => vec![still(decoder, target)?],
            }
        }
        _ => {
            let reader = ImageReader::with_format(file, format);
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
    if !is_raster(path)? {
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

fn is_raster(path: &Path) -> Result<bool, String> {
    let reader = ImageReader::new(BufReader::new(open(path)?)).with_guessed_format();
    Ok(reader.map_err(|e| io_error(path, e))?.format().is_some())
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

/// The file `src` names: relative to `base` (the document's folder), an
/// absolute path, or a `file://` URL; `%20` and other escapes decoded.
/// Web and `data:` URLs are not shown yet.
pub(crate) fn resolve(src: &str, base: Option<&Path>) -> Result<PathBuf, &'static str> {
    let lower = src.get(..8).unwrap_or(src).to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https:/") {
        return Err("web images are not shown yet");
    }
    if lower.starts_with("data:") {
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
        return Ok(path);
    }
    match base {
        Some(base) => Ok(base.join(path)),
        None => Err("save the file first: relative to its folder"),
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::resolve;

    #[test]
    fn sources_resolve_against_the_folder() {
        let base = Path::new("/notes/sub");
        assert_eq!(
            resolve("img/my%20cat.png", Some(base)),
            Ok(PathBuf::from("/notes/sub/img/my cat.png"))
        );
        assert_eq!(
            resolve("../a b.png", Some(base)),
            Ok(PathBuf::from("/notes/sub/../a b.png"))
        );
        #[cfg(unix)]
        {
            assert_eq!(resolve("/x/y.png", None), Ok(PathBuf::from("/x/y.png")));
            assert_eq!(
                resolve("file:///x/%C3%A9t%C3%A9.png", None),
                Ok(PathBuf::from("/x/été.png"))
            );
        }
        assert!(resolve("a.png", None).is_err());
        assert!(resolve("https://x.io/a.png", Some(base)).is_err());
        assert!(resolve("HTTP://x.io/a.png", Some(base)).is_err());
        assert!(resolve("data:image/png;base64,xx", Some(base)).is_err());
        assert!(resolve("ftp://x.io/a.png", Some(base)).is_err());
    }

    /// A big image shrinks to the column, proportions kept, and is decoded
    /// at that size; a small one keeps its own size.
    #[gpui_kit::test]
    fn images_fit_the_column_and_decode_at_the_size_shown(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::{px, size};

        use crate::{MarkdownView, SharedParse, test_style};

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
                let entry = &images.entries[&dir.join(name)];
                entry.pixels.as_ref().expect("decoded").image.size(0)
            };
            assert_eq!(pixels("big pic.png").width.0, (820. * scale).ceil() as i32);
            assert_eq!(pixels("small.png").width.0, 100);
            assert!(matches!(
                images.entries[&dir.join("gone.png")].size,
                Some(Err(_))
            ));
        });
        std::fs::remove_dir_all(&dir).ok();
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
                let entry = images.entries.get(&dir.join(format!("{i}.png")));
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
