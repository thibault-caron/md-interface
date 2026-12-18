//! Rendered markdown, read-only, virtualized: the document is parsed (off the
//! UI thread) into a flat list of blocks (`mdi_markdown::model`), and GPUI's
//! `list` lays out and paints only the blocks in view.
//!
//! After edits, only a window of text around them is parsed again, on the UI
//! thread (`Parsed::reparse`), and spliced into the list. When the window
//! would be big, the whole text is parsed off the UI thread instead, with
//! the old blocks shown meanwhile.
//!
//! Selection: a mouse position maps to a [`TextPos`] (block, table cell,
//! byte) through the text layouts of the row under it; the selected part
//! of each text is drawn as one more highlight. A click on a link emits
//! [`PreviewEvent::LinkClicked`]; opening it is the host's job.
//!
//! Knows nothing of the app (no documents, tabs, settings or theme): the
//! host feeds text and edits, passes a [`PreviewStyle`], binds keys to
//! [`actions`] in the [`KEY_CONTEXT`] context, and handles the events.
//! See docs/portability.md.

mod render;

use std::rc::Rc;

use gpui_kit::*;
use mdi_markdown::selection::TextPos;
use mdi_markdown::{Change, Parsed};

/// Key context of the preview: bind [`actions`] in it.
pub const KEY_CONTEXT: &str = "MarkdownPreview";

/// Above this many bytes, a re-parse runs off the UI thread.
const MAX_SYNC_WINDOW: usize = 256 * 1024;
/// Scroll step of the arrow keys.
const LINE_SCROLL: f32 = 40.;

pub mod actions {
    //! What the preview does on keys; the host binds keys to them in
    //! [`KEY_CONTEXT`](crate::KEY_CONTEXT).
    gpui_kit::actions!(
        markdown_view,
        [
            Copy,
            SelectAll,
            ScrollUp,
            ScrollDown,
            PageUp,
            PageDown,
            ScrollToTop,
            ScrollToBottom,
        ]
    );
}

/// Colors and fonts of the preview, given by the host (mapped from its
/// own theme).
#[derive(Clone, PartialEq)]
pub struct PreviewStyle {
    pub text: Hsla,
    /// List markers, quotes.
    pub muted_text: Hsla,
    /// Rules, table and heading borders, quote bars.
    pub border: Hsla,
    /// Background of code blocks and inline code.
    pub code_background: Hsla,
    pub link: Hsla,
    pub selection: Hsla,
    pub font_family: SharedString,
    pub mono_font_family: SharedString,
    /// Body text size; headings and code are sized from it, so the host can
    /// size the document apart from its UI.
    pub font_size: Pixels,
}

pub enum PreviewEvent {
    /// A link was clicked (and the click did not select text). The URL is
    /// as written in the source: `#anchor`, `other.md#anchor`, `https://...`.
    /// For `#anchor`, the host can call [`MarkdownView::scroll_to_anchor`].
    LinkClicked(String),
}

/// The preview of one document: parsed blocks, scroll and selection.
pub struct MarkdownView {
    focus: FocusHandle,
    style: Rc<PreviewStyle>,
    parsed: Rc<Parsed>,
    /// `parsed` matches some text: false until the first parse is done.
    ready: bool,
    list: ListState,
    /// Edits since the text `parsed` came from (or since the text handed to
    /// the running parse).
    change: Change,
    /// A whole-text parse is running; its result replaces `parsed`.
    parsing: Option<Task<()>>,
    /// Where the selection started and where it ends now (either order).
    selection: Option<(TextPos, TextPos)>,
    /// The left button went down in the text and is still down.
    dragging: bool,
    /// Where to scroll once the first parse is done (a link from another
    /// file to `this.md#anchor`, a heading picked before it was parsed).
    pending_scroll: Option<PendingScroll>,
}

impl EventEmitter<PreviewEvent> for MarkdownView {}

impl Focusable for MarkdownView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl MarkdownView {
    /// An empty preview: call [`Self::sync`] to parse the text.
    pub fn new(style: PreviewStyle, cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            style: Rc::new(style),
            parsed: Rc::default(),
            ready: false,
            list: ListState::new(0, ListAlignment::Top, px(600.)),
            change: Change::NONE,
            parsing: None,
            selection: None,
            dragging: false,
            pending_scroll: None,
        }
    }

    /// Changes colors or fonts (e.g. after a theme switch).
    pub fn set_style(&mut self, style: PreviewStyle, cx: &mut Context<Self>) {
        if *self.style != style {
            self.style = Rc::new(style);
            cx.notify();
        }
    }

    /// The text changed: bytes `start..old end` became `start..new_end`,
    /// and the text is now `len` bytes long. Call [`Self::sync`] before the
    /// next render.
    pub fn note_edit(&mut self, start: usize, new_end: usize, len: usize) {
        self.change.note(start, new_end, len);
        // Positions are in the old blocks.
        self.selection = None;
        self.dragging = false;
    }

    /// Brings the blocks up to date with the text, if needed: re-parses
    /// around the edits on the UI thread, or else parses the whole text off
    /// it (old blocks stay shown meanwhile). `text` returns the current
    /// text; it runs on the UI thread for a re-parse, else on a background
    /// thread (so it can hold a cheap snapshot, like a rope, and copy it
    /// there). Edits made during a whole parse are re-parsed by the next
    /// call once it is done.
    ///
    /// Meant to be called by the host's `render`, before this view renders:
    /// the view redraws itself after a background parse, which (unless the
    /// host's view is `.cached()`) renders the host again.
    pub fn sync(&mut self, text: impl FnOnce() -> String + Send + 'static, cx: &mut Context<Self>) {
        if self.parsing.is_some() || (self.ready && self.change.is_none()) {
            return;
        }
        let text: Box<dyn FnOnce() -> String + Send> = if self.ready {
            let text = text();
            let change = std::mem::replace(&mut self.change, Change::NONE);
            if let Some(splice) =
                Rc::make_mut(&mut self.parsed).reparse(&text, change, MAX_SYNC_WINDOW)
            {
                self.list.splice(splice.old, splice.new_count);
                return;
            }
            Box::new(move || text)
        } else {
            Box::new(text)
        };
        let parsed = cx.background_spawn(async move { mdi_markdown::parse(&text()) });
        self.change = Change::NONE;
        self.parsing = Some(cx.spawn(async move |this, cx| {
            let parsed = parsed.await;
            this.update(cx, |this, cx| {
                this.finish_full_parse(parsed);
                cx.notify();
            })
            .ok();
        }));
    }

    /// Shows a whole-text parse, keeping the scroll position (by block index).
    fn finish_full_parse(&mut self, parsed: Parsed) {
        let top = self.list.logical_scroll_top();
        let count = parsed.blocks.len();
        self.parsed = Rc::new(parsed);
        self.ready = true;
        self.parsing = None;
        self.list.reset(count);
        if top != ListOffset::default() && top.item_ix < count {
            self.list.scroll_to(top);
        }
        match self.pending_scroll.take() {
            Some(PendingScroll::Anchor(anchor)) => _ = self.scroll_to_anchor(&anchor),
            Some(PendingScroll::Offset(offset)) => self.scroll_to_offset(offset),
            None => {}
        }
    }

    /// Scrolls to the heading `anchor` (GitHub style, without `#`, already
    /// percent-decoded) points to; `false` if none. Before the first parse
    /// is done, remembers it and returns `true`.
    pub fn scroll_to_anchor(&mut self, anchor: &str) -> bool {
        if !self.ready {
            self.pending_scroll = Some(PendingScroll::Anchor(anchor.to_string()));
            return true;
        }
        let Some(ix) = self.parsed.find_anchor(anchor) else {
            return false;
        };
        self.scroll_to_block(ix);
        true
    }

    /// Scrolls to the block at byte `offset` of the source (or the next
    /// one). Before the first parse is done, remembers it.
    pub fn scroll_to_offset(&mut self, offset: usize) {
        if !self.ready {
            self.pending_scroll = Some(PendingScroll::Offset(offset));
            return;
        }
        let blocks = &self.parsed.blocks;
        let ix = blocks.partition_point(|b| b.range.end <= offset);
        if ix < blocks.len() {
            self.scroll_to_block(ix);
        }
    }

    fn scroll_to_block(&mut self, ix: usize) {
        self.list.scroll_to(ListOffset {
            item_ix: ix,
            offset_in_item: px(0.),
        });
    }

    /// The selection in reading order, if it is not empty.
    fn ordered_selection(&self) -> Option<(TextPos, TextPos)> {
        let (a, b) = self.selection?;
        (a != b).then(|| if a <= b { (a, b) } else { (b, a) })
    }

    pub fn has_selection(&self) -> bool {
        self.ordered_selection().is_some()
    }

    /// The selection as plain text (tabs between table cells).
    pub fn selected_text(&self) -> Option<String> {
        let (a, b) = self.ordered_selection()?;
        Some(self.parsed.text_between(a, b))
    }

    fn mouse_down(
        &mut self,
        pos: TextPos,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        self.dragging = true;
        let extend = event.modifiers.shift;
        self.selection = Some(match (event.click_count, self.selection) {
            (1, Some((anchor, _))) if extend => (anchor, pos),
            (1, _) => (pos, pos),
            (2, _) => self.parsed.word_at(pos),
            _ => self.parsed.text_around(pos),
        });
        cx.notify();
    }

    /// Mouse moved over the text.
    fn mouse_drag(&mut self, pos: TextPos, pressed: bool, cx: &mut Context<Self>) {
        if !pressed {
            self.dragging = false;
        }
        match self.selection.as_mut() {
            Some((_, head)) if self.dragging && *head != pos => {
                *head = pos;
                cx.notify();
            }
            _ => {}
        }
    }

    /// Ends a drag; on Linux the selection becomes the primary selection
    /// (middle-click paste).
    #[cfg_attr(
        not(any(target_os = "linux", target_os = "freebsd")),
        allow(unused_variables)
    )]
    fn mouse_up(&mut self, cx: &mut Context<Self>) {
        self.dragging = false;
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        if let Some(text) = self.selected_text() {
            cx.write_to_primary(ClipboardItem::new_string(text));
        }
    }

    fn link_clicked(&mut self, url: &str, cx: &mut Context<Self>) {
        if !self.has_selection() {
            cx.emit(PreviewEvent::LinkClicked(url.to_string()));
        }
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = self.selected_text() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn select_all(&mut self, cx: &mut Context<Self>) {
        self.selection = Some((TextPos::default(), self.parsed.end_pos()));
        cx.notify();
    }

    fn scroll(&mut self, action: Scroll, cx: &mut Context<Self>) {
        let page = (self.list.viewport_bounds().size.height - px(LINE_SCROLL)).max(px(LINE_SCROLL));
        match action {
            Scroll::Line(n) => self.list.scroll_by(px(LINE_SCROLL) * n),
            Scroll::Page(n) => self.list.scroll_by(page * n),
            Scroll::Top => self.list.scroll_to(ListOffset::default()),
            Scroll::Bottom => self.list.scroll_to_end(),
        }
        cx.notify();
    }
}

enum PendingScroll {
    Anchor(String),
    Offset(usize),
}

#[derive(Clone, Copy)]
enum Scroll {
    Line(f32),
    Page(f32),
    Top,
    Bottom,
}

#[cfg(test)]
mod tests {
    /// Keeps the crate reusable outside the app (docs/portability.md).
    #[test]
    fn no_app_dependencies() {
        let manifest = include_str!("../Cargo.toml");
        let deps = manifest
            .split("[dependencies]")
            .nth(1)
            .and_then(|rest| rest.split("\n[").next())
            .unwrap_or("");
        for line in deps.lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let name = line.split(['.', ' ', '=']).next().unwrap();
            assert!(
                ["gpui-kit", "mdi_markdown", "mdi_text"].contains(&name),
                "`{name}`: mdi_markdown_view must not depend on app crates (docs/portability.md)"
            );
        }
    }
}
