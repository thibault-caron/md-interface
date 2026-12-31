//! The image viewer: one image of the document over the whole window, at
//! its own resolution, to zoom and move. Opened from the view (a click
//! on an image, or its corner button); the arrows go through the
//! document's other images.
//!
//! The original is decoded when shown and freed when left: it is not part
//! of the views' budget (see `images`). Meanwhile the view's smaller
//! pixels are drawn at the same place.
//!
//! 100 % is one image pixel per logical pixel, as in Visual.

use std::{path::PathBuf, sync::Arc};

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::actions::{
    CloseImage, NextImage, PreviousImage, ZoomActualSize, ZoomFit, ZoomIn, ZoomOut,
};
use crate::images::{self, Known};

/// Key context of the viewer, inside [`crate::KEY_CONTEXT`].
pub const VIEWER_KEY_CONTEXT: &str = "MarkdownImageViewer";

/// Room left around a fitted image.
const MARGIN: f32 = 40.;
/// One step of the zoom keys.
const STEP: f32 = 1.25;
/// The image's own resolution: past it there is nothing more to see.
const MAX_ZOOM: f32 = 1.;

pub(crate) struct Closed;

/// An image of the document.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Item {
    pub(crate) src: String,
    pub(crate) alt: String,
}

pub(crate) struct ImageViewer {
    focus: FocusHandle,
    base: Option<PathBuf>,
    items: Vec<Item>,
    ix: usize,
    /// The image's size, or why it can't be shown.
    size: Option<Result<(u32, u32), SharedString>>,
    /// The view's pixels, until the original is there.
    small: Option<Arc<RenderImage>>,
    original: Option<Arc<RenderImage>>,
    /// `None`: fitted to the window.
    zoom: Option<f32>,
    /// From the window's center to the image's.
    offset: Point<Pixels>,
    /// While dragging: where the mouse was last, and whether it moved.
    drag: Option<(Point<Pixels>, bool)>,
    /// The first press of the clicks going on was here, not the one that
    /// opened the viewer.
    pressed: bool,
    /// An original is being fetched, or decoded.
    loading: Option<Task<()>>,
    /// It is being decoded: one at a time, each may take ~100 MB.
    decoding: bool,
}

impl EventEmitter<Closed> for ImageViewer {}

impl Focusable for ImageViewer {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl ImageViewer {
    /// Shows `items[ix]`; `known`: what the view has of it.
    pub(crate) fn new(
        items: Vec<Item>,
        ix: usize,
        base: Option<PathBuf>,
        known: Known,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.on_release(|this, cx| this.free_original(cx)).detach();
        let mut this = Self {
            focus: cx.focus_handle(),
            base,
            items,
            ix,
            size: None,
            small: None,
            original: None,
            zoom: None,
            offset: Point::default(),
            drag: None,
            pressed: false,
            loading: None,
            decoding: false,
        };
        this.show(ix, known, window, cx);
        this
    }

    fn free_original(&mut self, cx: &mut App) {
        if let Some(image) = self.original.take() {
            cx.drop_image(image, None);
        }
    }

    fn show(&mut self, ix: usize, known: Known, window: &Window, cx: &mut Context<Self>) {
        self.free_original(cx);
        self.ix = ix;
        self.size = known.size.map(Ok);
        self.small = known.pixels;
        self.zoom = None;
        self.offset = Point::default();
        self.load(window, cx);
        cx.notify();
    }

    /// Decodes the image shown, after the one being decoded if any.
    fn load(&mut self, window: &Window, cx: &mut Context<Self>) {
        let ix = self.ix;
        let source = match images::resolve(&self.items[ix].src, self.base.as_deref()) {
            Ok(source) => source,
            Err(why) => {
                self.size = Some(Err(why.into()));
                return;
            }
        };
        if self.decoding {
            return;
        }
        let svg = cx.svg_renderer();
        // An SVG has no resolution: drawn to fill the window.
        let window_size = window
            .viewport_size()
            .map(|v| v.as_f32() * window.scale_factor());
        let file = source.file(cx);
        self.loading = Some(cx.spawn_in(window, async move |this, cx| {
            let decoded = match file.await {
                Ok(file) => {
                    if this.update(cx, |this, _| this.decoding = true).is_err() {
                        return;
                    }
                    cx.background_executor()
                        .spawn(async move { images::decode_original(&file, window_size, &svg) })
                        .await
                }
                Err(why) => Err(why),
            };
            this.update_in(cx, |this, window, cx| {
                this.loading = None;
                this.decoding = false;
                if this.ix != ix {
                    // Left meanwhile: now the one shown.
                    this.load(window, cx);
                    return cx.notify();
                }
                match decoded {
                    Ok((size, image)) => {
                        this.size = Some(Ok(size));
                        this.original = Some(image);
                    }
                    Err(why) => this.size = Some(Err(why.into())),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// The next (`1`) or previous (`-1`) image, around the ends.
    fn step(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.items.len();
        if count > 1 {
            let ix = (self.ix as isize + by).rem_euclid(count as isize) as usize;
            self.show(ix, Known::default(), window, cx);
        }
    }

    /// The zoom drawn: the user's, or what fits the window.
    fn current_zoom(&self, window: Size<Pixels>) -> f32 {
        self.zoom.unwrap_or_else(|| self.fit(window))
    }

    fn fit(&self, window: Size<Pixels>) -> f32 {
        match self.size {
            Some(Ok(size)) => fit(size, window),
            _ => 1.,
        }
    }

    /// Zooms to `zoom`, keeping what is under `at` (window position) there.
    fn zoom_to(&mut self, zoom: f32, at: Point<Pixels>, window: &Window, cx: &mut Context<Self>) {
        let Some(Ok(size)) = self.size else {
            return;
        };
        let view = window.viewport_size();
        let old = self.current_zoom(view);
        let new = zoom.clamp(self.fit(view).min(0.1), MAX_ZOOM);
        let from_center = at - center(view);
        self.offset = zoomed_offset(self.offset, from_center, new / old);
        self.zoom = Some(new);
        self.keep_in_view(size, view);
        cx.notify();
    }

    fn zoom_by(&mut self, factor: f32, window: &Window, cx: &mut Context<Self>) {
        let view = window.viewport_size();
        let zoom = self.current_zoom(view) * factor;
        self.zoom_to(zoom, center(view), window, cx);
    }

    fn zoom_fit(&mut self, cx: &mut Context<Self>) {
        self.zoom = None;
        self.offset = Point::default();
        cx.notify();
    }

    fn keep_in_view(&mut self, size: (u32, u32), view: Size<Pixels>) {
        let zoom = self.current_zoom(view);
        self.offset = point(
            clamp_offset(self.offset.x, size.0 as f32 * zoom, view.width),
            clamp_offset(self.offset.y, size.1 as f32 * zoom, view.height),
        );
    }

    /// Where the image is drawn.
    fn bounds(&self, view: Size<Pixels>) -> Option<Bounds<Pixels>> {
        let Some(Ok((width, height))) = self.size else {
            return None;
        };
        let zoom = self.current_zoom(view);
        let drawn = size(px(width as f32 * zoom), px(height as f32 * zoom));
        let center = center(view) + self.offset;
        Some(Bounds::new(
            center - point(drawn.width / 2., drawn.height / 2.),
            drawn,
        ))
    }

    fn mouse_moved(&mut self, event: &MouseMoveEvent, window: &Window, cx: &mut Context<Self>) {
        let (Some((last, _)), Some(Ok(size))) = (self.drag, &self.size) else {
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
            return;
        }
        if event.position == last {
            return;
        }
        let size = *size;
        self.offset += event.position - last;
        self.drag = Some((event.position, true));
        self.keep_in_view(size, window.viewport_size());
        cx.notify();
    }

    /// A click outside the image closes; a double click on it switches
    /// between fitted and 100 %.
    fn mouse_up(&mut self, event: &MouseUpEvent, window: &Window, cx: &mut Context<Self>) {
        let Some((_, moved)) = self.drag.take() else {
            return;
        };
        if moved {
            return;
        }
        let inside = self
            .bounds(window.viewport_size())
            .is_some_and(|b| b.contains(&event.position));
        if !inside {
            cx.emit(Closed);
        } else if event.click_count == 2 {
            match self.zoom {
                None => self.zoom_to(1., event.position, window, cx),
                Some(_) => self.zoom_fit(cx),
            }
        }
    }

    /// `cat.png · 4000 × 3000 · 37 % · 2 / 5`
    fn caption(&self, view: Size<Pixels>) -> String {
        let item = &self.items[self.ix];
        let mut parts = vec![match item.alt.is_empty() {
            true => item.src.clone(),
            false => item.alt.clone(),
        }];
        if let Some(Ok((w, h))) = self.size {
            parts.push(format!("{w} × {h}"));
            parts.push(format!("{:.0} %", self.current_zoom(view) * 100.));
        }
        if self.items.len() > 1 {
            parts.push(format!("{} / {}", self.ix + 1, self.items.len()));
        }
        parts.join("  ·  ")
    }
}

/// The zoom at which `image` fits `window` with a margin; 1 if smaller.
fn fit(image: (u32, u32), window: Size<Pixels>) -> f32 {
    let room = |side: Pixels| (side.as_f32() - 2. * MARGIN).max(1.);
    (room(window.width) / image.0 as f32)
        .min(room(window.height) / image.1 as f32)
        .min(1.)
}

fn center(view: Size<Pixels>) -> Point<Pixels> {
    point(view.width / 2., view.height / 2.)
}

/// The image's offset after a zoom by `factor` that leaves the point `at`
/// (both from the window's center) in place.
fn zoomed_offset(offset: Point<Pixels>, at: Point<Pixels>, factor: f32) -> Point<Pixels> {
    at - (at - offset) * factor
}

/// No empty band beside an image larger than the window; a smaller one
/// stays centered.
fn clamp_offset(offset: Pixels, image: f32, window: Pixels) -> Pixels {
    let hidden = ((px(image) - window) / 2.).max(px(0.));
    offset.clamp(-hidden, hidden)
}

impl Render for ImageViewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = window.viewport_size();
        let white = hsla(0., 0., 1., 0.85);
        let pixels = self.original.clone().or(self.small.clone());
        let image = self.bounds(view).map(|b| {
            div()
                .absolute()
                .left(b.origin.x)
                .top(b.origin.y)
                .w(b.size.width)
                .h(b.size.height)
                .debug_selector(|| "viewer-image".into())
                .children(pixels.map(|p| img(p).id("pixels").size_full()))
        });
        let error = match &self.size {
            Some(Err(why)) => Some(format!("Image not shown: {why}")),
            _ => None,
        };
        let pill = || {
            div()
                .px_3()
                .py_1()
                .rounded_md()
                .bg(hsla(0., 0., 0., 0.6))
                .text_color(white)
        };
        div()
            .id("image-viewer")
            .track_focus(&self.focus)
            .key_context(VIEWER_KEY_CONTEXT)
            .debug_selector(|| "image-viewer".into())
            .relative()
            .w(view.width)
            .h(view.height)
            .overflow_hidden()
            .occlude()
            .bg(hsla(0., 0., 0., 0.85))
            .cursor(match self.drag {
                Some((_, true)) => CursorStyle::ClosedHand,
                _ => CursorStyle::Arrow,
            })
            .on_action(cx.listener(|_, _: &CloseImage, _, cx| cx.emit(Closed)))
            .on_action(cx.listener(|this, _: &NextImage, window, cx| this.step(1, window, cx)))
            .on_action(cx.listener(|this, _: &PreviousImage, window, cx| this.step(-1, window, cx)))
            .on_action(cx.listener(|this, _: &ZoomIn, window, cx| this.zoom_by(STEP, window, cx)))
            .on_action(
                cx.listener(|this, _: &ZoomOut, window, cx| this.zoom_by(1. / STEP, window, cx)),
            )
            .on_action(cx.listener(|this, _: &ZoomFit, _, cx| this.zoom_fit(cx)))
            .on_action(cx.listener(|this, _: &ZoomActualSize, window, cx| {
                this.zoom_to(1., center(window.viewport_size()), window, cx)
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    // Not to the view's text below.
                    cx.stop_propagation();
                    window.focus(&this.focus, cx);
                    // The second press of a double click on the view's
                    // image is not for the viewer it opened.
                    this.pressed |= event.click_count == 1;
                    this.drag = this.pressed.then_some((event.position, false));
                }),
            )
            .on_mouse_move(cx.listener(|this, event, window, cx| {
                this.mouse_moved(event, window, cx);
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, event, window, cx| this.mouse_up(event, window, cx)),
            )
            .on_scroll(cx.listener(|this, event: &ScrollEvent, window, cx| {
                cx.stop_propagation();
                let delta = event.delta.pixel_delta(px(40.)).y.as_f32();
                let zoom = this.current_zoom(window.viewport_size()) * (delta / 250.).exp();
                this.zoom_to(zoom, event.position, window, cx);
            }))
            .on_pinch(cx.listener(|this, event: &PinchEvent, window, cx| {
                cx.stop_propagation();
                let zoom = this.current_zoom(window.viewport_size()) * (1. + event.delta);
                this.zoom_to(zoom, event.position, window, cx);
            }))
            .children(image)
            .when_some(error, |d, error| {
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(pill().child(error)),
                )
            })
            .child(
                div()
                    .absolute()
                    .bottom_2()
                    .left_0()
                    .w_full()
                    .flex()
                    .justify_center()
                    .child(pill().text_sm().child(self.caption(view))),
            )
            .child(
                pill()
                    .id("close-image")
                    .debug_selector(|| "close-image".into())
                    .absolute()
                    .top_2()
                    .right_2()
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Closed)))
                    .child("✕"),
            )
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use gpui_kit::{
        Focusable, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, Point,
        TestAppContext, VisualTestContext, point, px, size,
    };

    use super::{clamp_offset, fit, zoomed_offset};
    use crate::{MarkdownView, SharedParse, ViewEvent, actions, test_style};

    /// A click on an image opens it and one beside it closes it; a linked
    /// image follows its link, its corner button opens it.
    #[gpui_kit::test]
    fn opens_from_the_view(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("mdi-viewer-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        image::RgbaImage::new(2000, 1000)
            .save(dir.join("a.png"))
            .unwrap();
        image::RgbaImage::new(400, 200)
            .save(dir.join("b.png"))
            .unwrap();
        let text = "![A](a.png)\n\n[![B](b.png)](https://x.io)\n";
        let parse = SharedParse::default();
        cx.update(|cx| assert!(parse.sync(text.to_string(), cx, |_| {})));
        let (view, cx) = cx.add_window_view(|_, cx| {
            let mut view = MarkdownView::new(parse.clone(), test_style(), cx);
            view.set_base_dir(Some(dir.clone()), cx);
            view
        });
        let clicked = Rc::new(RefCell::new(Vec::new()));
        let _sub = cx.update(|_, cx| {
            let clicked = clicked.clone();
            cx.subscribe(&view, move |_, event: &ViewEvent, _| {
                if let ViewEvent::LinkClicked(url) = event {
                    clicked.borrow_mut().push(url.clone());
                }
            })
        });
        cx.simulate_resize(size(px(1080.), px(880.)));
        let settle = |cx: &mut VisualTestContext| {
            for _ in 0..4 {
                cx.run_until_parked();
                cx.update(|window, cx| window.draw(cx).clear(cx));
            }
        };
        let click = |selector: &'static str, cx: &mut VisualTestContext| {
            let at = cx.debug_bounds(selector).expect(selector).center();
            cx.simulate_mouse_move(at, None, Modifiers::default());
            cx.simulate_click(at, Modifiers::default());
            settle(cx);
        };
        let open = |cx: &mut VisualTestContext| {
            view.read_with(cx, |view, cx| view.viewer.as_ref().map(|v| v.read(cx).ix))
        };
        settle(cx);
        click("image-0-0", cx);
        assert_eq!(open(cx), Some(0));
        // Over the whole window, fitted, at its own resolution.
        let bounds = cx.debug_bounds("viewer-image").expect("drawn");
        assert_eq!(bounds.size, size(px(1000.), px(500.)));
        view.read_with(cx, |view, cx| {
            let viewer = view.viewer.as_ref().unwrap().read(cx);
            assert_eq!(viewer.original.as_ref().unwrap().size(0).width.0, 2000);
        });
        cx.dispatch_action(actions::ZoomActualSize);
        settle(cx);
        let bounds = cx.debug_bounds("viewer-image").expect("drawn");
        assert_eq!(bounds.size, size(px(2000.), px(1000.)));
        // No further than 100 %.
        cx.dispatch_action(actions::ZoomIn);
        settle(cx);
        let bounds = cx.debug_bounds("viewer-image").expect("drawn");
        assert_eq!(bounds.size, size(px(2000.), px(1000.)));
        cx.dispatch_action(actions::NextImage);
        settle(cx);
        assert_eq!(open(cx), Some(1));
        cx.dispatch_action(actions::CloseImage);
        settle(cx);
        assert_eq!(open(cx), None);

        click("image-1-0", cx);
        assert_eq!((open(cx), clicked.borrow().len()), (None, 1), "link only");
        click("expand-1-0", cx);
        assert_eq!(
            (open(cx), clicked.borrow().len()),
            (Some(1), 1),
            "viewer only"
        );
        // Beside the image.
        cx.simulate_click(point(px(5.), px(5.)), Modifiers::default());
        settle(cx);
        assert_eq!(open(cx), None);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A double click on an image opens it, no more. With the viewer open,
    /// the view's focus is the viewer's; quick steps decode the last image.
    #[gpui_kit::test]
    fn double_click_focus_and_quick_steps(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("mdi-viewer2-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut text = String::new();
        for (i, w) in [300, 310, 320, 330].into_iter().enumerate() {
            let image = image::RgbaImage::new(w, 200);
            image.save(dir.join(format!("{i}.png"))).unwrap();
            text += &format!("![]({i}.png)\n\n");
        }
        let parse = SharedParse::default();
        cx.update(|cx| assert!(parse.sync(text, cx, |_| {})));
        let (view, cx) = cx.add_window_view(|_, cx| {
            let mut view = MarkdownView::new(parse.clone(), test_style(), cx);
            view.set_base_dir(Some(dir.clone()), cx);
            view
        });
        cx.simulate_resize(size(px(1080.), px(1200.)));
        let settle = |cx: &mut VisualTestContext| {
            for _ in 0..4 {
                cx.run_until_parked();
                cx.update(|window, cx| window.draw(cx).clear(cx));
            }
        };
        let press = |at: Point<Pixels>, click_count: usize, cx: &mut VisualTestContext| {
            let (button, modifiers) = (MouseButton::Left, Modifiers::default());
            cx.simulate_event(MouseDownEvent {
                position: at,
                modifiers,
                button,
                click_count,
                first_mouse: false,
            });
            cx.simulate_event(MouseUpEvent {
                position: at,
                modifiers,
                button,
                click_count,
            });
            settle(cx);
        };
        settle(cx);
        // The first image is far from the window's center: outside of it
        // once in the viewer.
        let at = cx.debug_bounds("image-0-0").expect("drawn").center();
        cx.simulate_mouse_move(at, None, Modifiers::default());
        press(at, 1, cx);
        press(at, 2, cx);
        let viewer = view.read_with(cx, |view, _| view.viewer.clone());
        let viewer = viewer.expect("still open");
        cx.update(|window, cx| {
            window.blur(cx);
            let focus = view.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
            assert!(viewer.read(cx).focus.is_focused(window));
        });

        viewer.update_in(cx, |viewer, window, cx| {
            for _ in 0..3 {
                viewer.step(1, window, cx);
            }
        });
        settle(cx);
        viewer.read_with(cx, |viewer, _| {
            assert_eq!(viewer.ix, 3);
            assert!(viewer.loading.is_none());
            let original = viewer.original.as_ref().expect("decoded");
            assert_eq!(original.size(0).width.0, 330);
        });
        // A click of its own beside the image closes.
        press(point(px(5.), px(5.)), 1, cx);
        assert!(view.read_with(cx, |view, _| view.viewer.is_none()));
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A web image that does not come keeps no other one from being shown.
    #[gpui_kit::test]
    fn past_a_slow_one(cx: &mut gpui_kit::TestAppContext) {
        use std::rc::Rc;

        use super::{ImageViewer, Item, Known};
        use crate::WebImages;

        let dir = std::env::temp_dir().join(format!("mdi-viewer-slow-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        image::RgbaImage::new(30, 10)
            .save(dir.join("a.png"))
            .unwrap();
        cx.update(|cx| {
            cx.set_global(WebImages::Fetched(Rc::new(|_, cx| {
                cx.background_executor().spawn(std::future::pending())
            })))
        });
        let items = ["https://x.io/a.png", "a.png"].map(|src| Item {
            src: src.into(),
            alt: String::new(),
        });
        let base = Some(dir.clone());
        let (viewer, cx) = cx.add_window_view(|window, cx| {
            ImageViewer::new(items.into(), 0, base, Known::default(), window, cx)
        });
        cx.run_until_parked();
        viewer.update_in(cx, |viewer, window, cx| viewer.step(1, window, cx));
        cx.run_until_parked();
        viewer.read_with(cx, |viewer, _| assert!(viewer.original.is_some()));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn fits_the_window_but_never_enlarges() {
        let window = size(px(1080.), px(880.)); // 1000 x 800 inside the margin
        assert_eq!(fit((2000, 800), window), 0.5);
        assert_eq!(fit((1000, 1600), window), 0.5);
        assert_eq!(fit((100, 50), window), 1.);
    }

    #[test]
    fn zoom_keeps_the_point_under_the_mouse() {
        let (offset, at) = (point(px(10.), px(-20.)), point(px(100.), px(40.)));
        let after = zoomed_offset(offset, at, 2.);
        // The image point there was 90, 60 from its center: now twice that.
        assert_eq!(at - after, point(px(180.), px(120.)));
        assert_eq!(zoomed_offset(offset, at, 1.), offset);
    }

    #[test]
    fn moving_leaves_no_empty_band() {
        assert_eq!(clamp_offset(px(500.), 1400., px(1000.)), px(200.));
        assert_eq!(clamp_offset(px(-500.), 1400., px(1000.)), px(-200.));
        assert_eq!(clamp_offset(px(50.), 1400., px(1000.)), px(50.));
        assert_eq!(clamp_offset(px(50.), 800., px(1000.)), px(0.));
    }
}
