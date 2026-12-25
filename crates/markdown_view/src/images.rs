//! Images of the Preview (`BlockKind::Image`): sources resolved against the
//! document's folder, read and decoded off the UI thread, and kept until
//! the view goes or its folder changes.
//!
//! Pixels are decoded **at no more than the widest size the image can be
//! shown**: the text column (or the image's own width if smaller), in device
//! pixels. A 4000x3000 photo then holds ~1640x1230 pixels on a 2x screen
//! (8 MB) instead of 48 MB. A narrower window does not decode it again.
//!
//! The size comes first (the file header, before any decoding), so a row
//! gets its final height early and does not jump when the pixels arrive.

use std::{
    collections::HashMap,
    io::Cursor,
    path::{Path, PathBuf},
    sync::Arc,
};

use gpui_kit::*;
use image::{
    AnimationDecoder, DynamicImage, Frame, ImageDecoder, ImageFormat, ImageReader,
    codecs::{gif::GifDecoder, webp::WebPDecoder},
    imageops,
};

use crate::MarkdownView;

/// Bigger files are not read: more likely a mistake than a picture.
const MAX_FILE_BYTES: u64 = 256 << 20;

/// What a row shows for one image.
pub(crate) enum Shown {
    /// The size is not known yet.
    Loading,
    /// Width and height in image pixels (shown 1:1 in logical pixels, like
    /// a browser), and the pixels once decoded.
    Sized {
        width: u32,
        height: u32,
        pixels: Option<Arc<RenderImage>>,
    },
    Failed(SharedString),
}

/// The images of one view, by resolved path.
#[derive(Default)]
pub(crate) struct Images {
    base: Option<PathBuf>,
    entries: HashMap<PathBuf, Entry>,
}

struct Entry {
    size: Option<Result<(u32, u32), SharedString>>,
    pixels: Option<Arc<RenderImage>>,
    /// The screen scale factor the pixels are (being) decoded for.
    scale: f32,
    /// Reads and decodes; dropped (cancelled) with the entry.
    _task: Task<()>,
}

/// A result of the loading task.
enum Loaded {
    Size(Result<(u32, u32), SharedString>),
    Pixels(Arc<RenderImage>),
}

impl Images {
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
                cx.drop_image(pixels, None);
            }
        }
    }

    /// What to show for `src` in row `row`. Starts loading it (again, if the
    /// scale factor changed) at no more than `max_width` logical pixels.
    pub(crate) fn get(
        &mut self,
        src: &str,
        row: usize,
        max_width: f32,
        scale: f32,
        view: &WeakEntity<MarkdownView>,
        cx: &mut App,
    ) -> Shown {
        let path = match resolve(src, self.base.as_deref()) {
            Ok(path) => path,
            Err(why) => return Shown::Failed(why.into()),
        };
        if let Some(entry) = self.entries.get(&path)
            && (entry.scale == scale || entry.size.as_ref().is_some_and(|s| s.is_err()))
        {
            return match &entry.size {
                None => Shown::Loading,
                Some(Err(why)) => Shown::Failed(why.clone()),
                Some(Ok((width, height))) => Shown::Sized {
                    width: *width,
                    height: *height,
                    pixels: entry.pixels.clone(),
                },
            };
        }
        let task = load(path.clone(), row, max_width, scale, view.clone(), cx);
        let old = self.entries.insert(
            path,
            Entry {
                size: None,
                pixels: None,
                scale,
                _task: task,
            },
        );
        match old.and_then(|old| old.pixels.map(|p| (old.size, p))) {
            // Scale changed: keep showing the old pixels meanwhile.
            Some((Some(Ok((width, height))), pixels)) => Shown::Sized {
                width,
                height,
                pixels: Some(pixels),
            },
            _ => Shown::Loading,
        }
    }

    /// Stores a result; tells whether the row's height may have changed.
    fn loaded(&mut self, path: &Path, loaded: Loaded, cx: &mut App) -> bool {
        let Some(entry) = self.entries.get_mut(path) else {
            return false;
        };
        match loaded {
            Loaded::Size(size) => {
                let changed = entry.size.as_ref() != Some(&size);
                entry.size = Some(size);
                changed
            }
            Loaded::Pixels(pixels) => {
                if let Some(old) = entry.pixels.replace(pixels) {
                    cx.drop_image(old, None);
                }
                false
            }
        }
    }
}

impl MarkdownView {
    fn image_loaded(&mut self, path: &Path, row: usize, loaded: Loaded, cx: &mut Context<Self>) {
        if self.images.borrow_mut().loaded(path, loaded, cx) {
            self.list.remeasure_items(row..row + 1);
        }
        cx.notify();
    }
}

/// Reads `path`, sends its size, decodes it, sends the pixels.
fn load(
    path: PathBuf,
    row: usize,
    max_width: f32,
    scale: f32,
    view: WeakEntity<MarkdownView>,
    cx: &mut App,
) -> Task<()> {
    let svg = cx.svg_renderer();
    cx.spawn(async move |cx| {
        let send = |loaded: Loaded, cx: &mut AsyncApp| {
            view.update(cx, |view, cx| view.image_loaded(&path, row, loaded, cx))
                .ok();
        };
        let file = path.clone();
        let svg2 = svg.clone();
        let probed = cx
            .background_executor()
            .spawn(async move { probe(&file, &svg2) })
            .await;
        let probed = match probed {
            Ok(probed) => probed,
            Err(why) => return send(Loaded::Size(Err(why.into())), cx),
        };
        send(Loaded::Size(Ok((probed.width, probed.height))), cx);
        let width = (probed.width as f32).min(max_width);
        let target = (width * scale).ceil().max(1.) as u32;
        let pixels = cx
            .background_executor()
            .spawn(async move { decode(&probed, target, &svg) })
            .await;
        match pixels {
            Ok(pixels) => send(Loaded::Pixels(pixels), cx),
            Err(why) => send(Loaded::Size(Err(why.into())), cx),
        }
    })
}

/// A read image file and its size, oriented (a phone photo taken upright
/// is taller than wide even if stored sideways).
struct Probed {
    bytes: Vec<u8>,
    /// `None`: SVG.
    format: Option<ImageFormat>,
    width: u32,
    height: u32,
}

fn probe(path: &Path, svg: &SvgRenderer) -> Result<Probed, String> {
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
    let bytes = std::fs::read(path).map_err(|e| io_error(path, e))?;
    let (format, width, height) = match image::guess_format(&bytes) {
        Ok(format) => {
            let mut decoder = ImageReader::with_format(Cursor::new(&bytes), format)
                .into_decoder()
                .map_err(|e| e.to_string())?;
            let (w, h) = decoder.dimensions();
            let turned = matches!(
                decoder.orientation(),
                Ok(o) if matches!(
                    o,
                    image::metadata::Orientation::Rotate90
                        | image::metadata::Orientation::Rotate270
                        | image::metadata::Orientation::Rotate90FlipH
                        | image::metadata::Orientation::Rotate270FlipH
                )
            );
            if turned {
                (Some(format), h, w)
            } else {
                (Some(format), w, h)
            }
        }
        Err(_) => {
            // Not a raster format: SVG, or not an image. SVGs are small:
            // drawing one at its own size gives that size.
            let image = svg
                .render_single_frame(&bytes, 1.)
                .map_err(|_| "not an image (or an unsupported format)".to_string())?;
            let size = image.size(0);
            (None, size.width.0 as u32, size.height.0 as u32)
        }
    };
    if width == 0 || height == 0 {
        return Err("empty image".into());
    }
    Ok(Probed {
        bytes,
        format,
        width,
        height,
    })
}

fn io_error(path: &Path, e: std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::NotFound => format!("{}: not found", path.display()),
        _ => format!("{}: {e}", path.display()),
    }
}

/// Decodes at `target` device pixels wide at most (never wider than the
/// image), in GPUI's BGRA order; every frame of an animated GIF or WebP.
fn decode(p: &Probed, target: u32, svg: &SvgRenderer) -> Result<Arc<RenderImage>, String> {
    let err = |e: image::ImageError| e.to_string();
    let Some(format) = p.format else {
        let scale = (target as f32 / p.width as f32).min(1.);
        return svg
            .render_single_frame(&p.bytes, scale)
            .map_err(|e| e.to_string());
    };
    let reader = || Cursor::new(&p.bytes);
    let animation = match format {
        ImageFormat::Gif => Some(GifDecoder::new(reader()).map_err(err)?.into_frames()),
        ImageFormat::WebP => {
            let decoder = WebPDecoder::new(reader()).map_err(err)?;
            decoder.has_animation().then(|| decoder.into_frames())
        }
        _ => None,
    };
    let frames = match animation {
        Some(frames) => {
            let frames = frames.collect_frames().map_err(err)?;
            frames
                .into_iter()
                .map(|f| {
                    let (left, top, delay) = (f.left(), f.top(), f.delay());
                    let mut buffer = f.into_buffer();
                    if buffer.width() > target {
                        buffer = imageops::thumbnail(&buffer, target, height_for(&buffer, target));
                    }
                    Frame::from_parts(bgra(buffer), left, top, delay)
                })
                .collect()
        }
        None => {
            let mut decoder = ImageReader::with_format(reader(), format)
                .into_decoder()
                .map_err(err)?;
            let orientation = decoder.orientation().ok();
            let mut image = DynamicImage::from_decoder(decoder).map_err(err)?;
            if let Some(o) = orientation {
                image.apply_orientation(o);
            }
            if image.width() > target {
                // Fast box-filter downscale; good for shrinking.
                image = image.thumbnail(target, u32::MAX);
            }
            vec![Frame::new(bgra(image.into_rgba8()))]
        }
    };
    Ok(Arc::new(RenderImage::new(frames)))
}

fn height_for(buffer: &image::RgbaImage, width: u32) -> u32 {
    ((buffer.height() as u64 * width as u64) / buffer.width().max(1) as u64).max(1) as u32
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
    let path = PathBuf::from(percent_decode(path));
    if path.is_absolute() {
        return Ok(path);
    }
    match base {
        Some(base) => Ok(base.join(path)),
        None => Err("save the file first: relative to its folder"),
    }
}

/// `my%20pic.png` -> `my pic.png`; a `%` not followed by two hex digits
/// stays.
fn percent_decode(s: &str) -> String {
    if !s.contains('%') {
        return s.to_string();
    }
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        match (bytes[i], bytes.get(i + 1), bytes.get(i + 2)) {
            (b'%', Some(&h), Some(&l)) if hex(h).is_some() && hex(l).is_some() => {
                out.push((hex(h).unwrap() * 16 + hex(l).unwrap()) as u8);
                i += 3;
            }
            (b, _, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{percent_decode, resolve};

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
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz%41"), "%zzA");
    }

    /// A big image shrinks to the column, proportions kept, and is decoded
    /// at that size; a small one keeps its own size.
    #[gpui_kit::test]
    fn images_fit_the_column_and_decode_at_the_size_shown(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::{px, size};

        use crate::{MarkdownView, PreviewStyle, SharedParse};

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
        let gray = gpui_kit::hsla(0., 0., 0.5, 1.);
        let style = PreviewStyle {
            text: gray,
            muted_text: gray,
            border: gray,
            code_background: gray,
            link: gray,
            selection: gray,
            font_family: "Arial".into(),
            mono_font_family: "Courier".into(),
            font_size: px(16.),
        };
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
                entry.pixels.as_ref().expect("decoded").size(0)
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
}
