//! Rendered markdown, read-only, virtualized: the document is parsed into a
//! flat list of blocks (`mdi_markdown::model`), and GPUI's `list` lays out
//! and paints only the blocks in view.
//!
//! The parse is a [`SharedParse`], kept current by the host and shared with
//! its other views of the text. After an edit only a window around it is
//! parsed again (`Parsed::reparse`) and spliced into the list; a whole
//! parse runs off the UI thread, with the old blocks shown meanwhile.
//!
//! Selection: a mouse position maps to a [`TextPos`] (block, table cell,
//! byte) through the text layouts of the row under it; the selected part
//! of each text is drawn as one more highlight. A click on a link emits
//! [`PreviewEvent::LinkClicked`]; opening it is the host's job.
//!
//! Live mode: with [`MarkdownView::set_cursor`], a cursor is drawn at
//! a place of the source, and a click asks the host to move it
//! ([`PreviewEvent::CursorPlaced`]): the host's editor owns it, and the
//! text: the host handles the editing keys, for the selection it gets from
//! [`MarkdownView::selection`]. Links then open with Ctrl (Cmd) + click.
//!
//! Images (a paragraph of only images): see the `images` module; the host
//! gives the document's folder with [`MarkdownView::set_base_dir`].
//!
//! Knows nothing of the app (no documents, tabs, settings or theme): the
//! host keeps the [`SharedParse`] current, passes a [`PreviewStyle`], binds keys to
//! [`actions`] in the [`KEY_CONTEXT`] context, and handles the events.
//! See docs/portability.md.

mod cursor;
mod doc;
mod folds;
mod images;
mod render;
mod viewer;

use std::{
    cell::{Cell, RefCell},
    ops::Range,
    path::PathBuf,
    rc::Rc,
};

use gpui_kit::*;
use mdi_markdown::{Splice, Undrawn};
use mdi_markdown::{model::BlockKind, selection::TextPos};

pub use cursor::cursor_in;
pub use doc::SharedParse;
pub use viewer::VIEWER_KEY_CONTEXT;

use cursor::Caret;

/// Key context of the preview: bind [`actions`] in it.
pub const KEY_CONTEXT: &str = "MarkdownPreview";
/// The same with a cursor ([`MarkdownView::set_cursor`]), instead.
pub const LIVE_KEY_CONTEXT: &str = "MarkdownLive";
/// Scroll step of the arrow keys.
const LINE_SCROLL: f32 = 40.;

pub mod actions {
    //! What the preview does on keys; the host binds keys to them in
    //! [`KEY_CONTEXT`](crate::KEY_CONTEXT); from `MoveLeft` on, in
    //! [`LIVE_KEY_CONTEXT`](crate::LIVE_KEY_CONTEXT); from `CloseImage` on, in
    //! [`VIEWER_KEY_CONTEXT`](crate::VIEWER_KEY_CONTEXT).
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
            MoveLeft,
            MoveRight,
            MoveWordLeft,
            MoveWordRight,
            MoveUp,
            MoveDown,
            MovePageUp,
            MovePageDown,
            MoveToLineStart,
            MoveToLineEnd,
            MoveToStart,
            MoveToEnd,
            SelectLeft,
            SelectRight,
            SelectWordLeft,
            SelectWordRight,
            SelectUp,
            SelectDown,
            SelectPageUp,
            SelectPageDown,
            SelectToLineStart,
            SelectToLineEnd,
            SelectToStart,
            SelectToEnd,
            CloseImage,
            NextImage,
            PreviousImage,
            ZoomIn,
            ZoomOut,
            ZoomFit,
            ZoomActualSize,
        ]
    );
}

/// Colors and fonts of the preview, given by the host (mapped from its
/// own theme).
#[derive(Clone, PartialEq)]
pub struct PreviewStyle {
    pub text: Hsla,
    pub colors: MarkupColors,
    /// List markers, quotes.
    pub muted_text: Hsla,
    /// Rules, table and heading borders, quote bars.
    pub border: Hsla,
    /// Background of code blocks and inline code.
    pub code_background: Hsla,
    /// Background of the pop-ups (footnotes, image titles).
    pub popup_background: Hsla,
    pub link: Hsla,
    pub selection: Hsla,
    pub cursor: Hsla,
    pub font_family: SharedString,
    pub mono_font_family: SharedString,
    /// Body text size; headings and code are sized from it, so the host can
    /// size the document apart from its UI.
    pub font_size: Pixels,
}

/// A color per kind of markup, to tell them apart at a glance. `None`:
/// drawn without one (`text`, or the `PreviewStyle` color for it).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MarkupColors {
    pub heading: Option<Hsla>,
    pub bold: Option<Hsla>,
    pub italic: Option<Hsla>,
    pub strike: Option<Hsla>,
    /// Inline code.
    pub code: Option<Hsla>,
    pub link: Option<Hsla>,
    pub list_marker: Option<Hsla>,
    pub table_header: Option<Hsla>,
}

pub enum PreviewEvent {
    /// [`MarkdownView::current_offset`] may have changed. Sent once the
    /// view is laid out, so after scrolling past an end is undone.
    Moved,
    /// A link was clicked (and the click did not select text). The URL is
    /// as written in the source: `#anchor`, `other.md#anchor`, `https://...`.
    /// For `#anchor`, the host can call [`MarkdownView::scroll_to_anchor`].
    LinkClicked(String),
    /// The user put the cursor here, in source bytes: from right after the
    /// text before to right before the text after, with the markup hidden
    /// there between them; [`cursor_in`] picks one. Only with a cursor
    /// ([`MarkdownView::set_cursor`]), which the host then moves.
    CursorPlaced(Range<usize>),
}

/// The preview of one document: parsed blocks, scroll and selection.
pub struct MarkdownView {
    focus: FocusHandle,
    style: Rc<PreviewStyle>,
    doc: SharedParse,
    /// The version of `doc` the list rows match.
    shown: u64,
    /// One row per block shown ([`folds`]).
    list: ListState,
    folds: Rc<folds::Folds>,
    /// Where the selection started and where it ends now (either order).
    selection: Option<(TextPos, TextPos)>,
    /// The cursor, in source bytes. `None`: read-only.
    cursor: Option<usize>,
    revealed: Option<cursor::Revealed>,
    /// What the cursor is at, if not at a text.
    undrawn: Undrawn,
    placed: Option<cursor::Placed>,
    /// Source bytes to select once their parse is shown.
    to_select: Option<Range<usize>>,
    painted_cursor: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// The x that moves up and down keep to.
    goal_x: Option<Pixels>,
    unfinished: Option<cursor::Unfinished>,
    /// Frames left to scroll the cursor into view; 0: no need.
    reveal: u8,
    /// Where the word last clicked starts in the source (Live mode).
    clicked: Option<usize>,
    rows: cursor::Rows,
    /// The left button went down in the text and is still down.
    dragging: bool,
    /// Where to scroll once the first parse is done (a link from another
    /// file to `this.md#anchor`, a heading picked before it was parsed).
    pending_scroll: Option<PendingScroll>,
    /// The block last scrolled to ([`Self::current_offset`]).
    went_to: Option<usize>,
    /// The offset the host was last told of ([`PreviewEvent::Moved`]).
    told: Option<usize>,
    /// Shared with the list's row builder.
    images: Rc<RefCell<images::Images>>,
    /// An image opened over the window.
    viewer: Option<Entity<viewer::ImageViewer>>,
}

impl EventEmitter<PreviewEvent> for MarkdownView {}

impl Focusable for MarkdownView {
    /// The open image's, which covers the document.
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match &self.viewer {
            Some(viewer) => viewer.focus_handle(cx),
            None => self.focus.clone(),
        }
    }
}

impl MarkdownView {
    /// A preview of `doc`, which the host keeps current.
    pub fn new(doc: SharedParse, style: PreviewStyle, cx: &mut Context<Self>) -> Self {
        // Frees the images on the GPU too.
        cx.on_release(|this, cx| this.images.borrow_mut().clear(cx))
            .detach();
        Self {
            focus: cx.focus_handle(),
            style: Rc::new(style),
            doc,
            shown: 0,
            list: ListState::new(0, ListAlignment::Top, px(600.)),
            folds: Rc::default(),
            selection: None,
            cursor: None,
            revealed: None,
            undrawn: Undrawn::None,
            placed: None,
            to_select: None,
            painted_cursor: Rc::default(),
            goal_x: None,
            unfinished: None,
            reveal: 0,
            clicked: None,
            rows: Default::default(),
            dragging: false,
            pending_scroll: None,
            went_to: None,
            told: None,
            images: images::Images::new(cx.weak_entity(), cx),
            viewer: None,
        }
    }

    /// The folder images with relative paths are found from: the
    /// document's. `None` (unsaved): only absolute paths show.
    pub fn set_base_dir(&mut self, dir: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.images.borrow_mut().set_base(dir, cx) {
            self.list.remeasure();
            cx.notify();
        }
    }

    fn base_dir(&self) -> Option<PathBuf> {
        self.images.borrow().base().map(Into::into)
    }

    /// Changes colors or fonts (e.g. after a theme switch).
    pub fn set_style(&mut self, style: PreviewStyle, cx: &mut Context<Self>) {
        if *self.style != style {
            self.style = Rc::new(style);
            cx.notify();
        }
    }

    /// Whether a click follows the link under it: with a cursor, it only
    /// places it, unless Ctrl (Cmd) is down.
    fn follows_links(&self, window: &Window, cx: &App) -> bool {
        self.cursor.is_none() || window.modifiers().secondary(cx)
    }

    /// Brings the list rows up to the parse: splices the blocks a re-parse
    /// changed, or starts over after a whole parse. Runs on each render
    /// and before scrolling.
    fn catch_up(&mut self) {
        let version = self.doc.version();
        if version == self.shown {
            self.select_asked();
            return;
        }
        // Positions are in the old blocks.
        self.selection = None;
        self.placed = None;
        self.unfinished = None;
        self.rows.borrow_mut().clear();
        self.went_to = None;
        self.dragging = false;
        let splices = self.doc.splices_from(self.shown);
        let folds = self.doc.read(|p| {
            self.folds
                .updated(p.sections(), p.block_count(), splices.as_deref())
        });
        let old = std::mem::replace(&mut self.folds, Rc::new(folds));
        // One place edited: only its rows change.
        let one = splices.and_then(|s| <[Splice; 1]>::try_from(s).ok());
        self.update_rows(&old, one.map(|[splice]| splice));
        let first = self.shown == 0;
        self.shown = version;
        self.show_markup();
        self.select_asked();
        if first {
            match self.pending_scroll.take() {
                Some(PendingScroll::Anchor(anchor)) => _ = self.scroll_to_anchor(&anchor),
                Some(PendingScroll::Offset(offset)) => self.scroll_to_offset(offset),
                Some(PendingScroll::Follow(offset, at_end)) => self.follow(offset, at_end),
                None => {}
            }
        }
    }

    /// Brings the rows from the blocks shown by `old` to those shown now.
    fn update_rows(&mut self, old: &folds::Folds, splice: Option<Splice>) {
        let new = &self.folds;
        if let Some(Splice {
            old: blocks,
            new_count,
            ..
        }) = splice
        {
            let new_end = blocks.start + new_count;
            let rows = old.row_of(blocks.start)..old.row_of(blocks.end);
            let new_rows = new.row_of(blocks.start)..new.row_of(new_end);
            // Else a tag in the edit folds or unfolds blocks elsewhere.
            if rows.start == new_rows.start && old.rows() - rows.end == new.rows() - new_rows.end {
                return self.list.splice(rows, new_rows.len());
            }
        }
        // All rows anew, keeping the scroll position (by block index).
        let top = self.list.logical_scroll_top();
        let block = old.block_of(top.item_ix);
        self.list.reset(new.rows());
        if top != ListOffset::default() && block < self.doc.read(|p| p.block_count()) {
            self.list.scroll_to(ListOffset {
                item_ix: new.row_of(block),
                ..top
            });
        }
    }

    /// Opens or closes the `<details>` section whose title is block `ix`.
    fn toggle_section(&mut self, ix: usize) {
        let old = self.folds.clone();
        if let Some(blocks) = Rc::make_mut(&mut self.folds).toggle(ix) {
            let new = &self.folds;
            let rows = old.row_of(blocks.start)..old.row_of(blocks.end);
            let count = new.row_of(blocks.end) - new.row_of(blocks.start);
            self.list.splice(rows, count);
        }
    }

    /// Scrolls to the heading or HTML id `anchor` (GitHub style, without `#`,
    /// already percent-decoded) points to; `false` if none. Before the first parse
    /// is done, remembers it and returns `true`.
    pub fn scroll_to_anchor(&mut self, anchor: &str) -> bool {
        self.catch_up();
        if self.shown == 0 {
            self.pending_scroll = Some(PendingScroll::Anchor(anchor.to_string()));
            return true;
        }
        let Some(ix) = self.doc.read(|p| p.find_anchor(anchor)) else {
            return false;
        };
        self.scroll_to_block(ix);
        true
    }

    /// Scrolls to the block at byte `offset` of the source (or the next
    /// one). Before the first parse is done, remembers it.
    pub fn scroll_to_offset(&mut self, offset: usize) {
        self.catch_up();
        if self.shown == 0 {
            self.pending_scroll = Some(PendingScroll::Offset(offset));
            return;
        }
        let (ix, count) = self.doc.read(|p| (p.block_ix_at(offset), p.block_count()));
        if ix < count {
            self.scroll_to_block(ix);
        }
    }

    /// Scrolled down to the end.
    fn at_end(&self) -> bool {
        let last = self.list.item_count().saturating_sub(1);
        let bottom = self.list.viewport_bounds().bottom() + px(1.);
        let bounds = self.list.bounds_for_item(last);
        bounds.is_some_and(|b| b.bottom() <= bottom)
    }

    /// The byte offset of the block being read: the one at the top, or the
    /// one last scrolled to if it is too near the end to get there. `None`
    /// before the first parse is shown.
    pub fn current_offset(&self) -> Option<usize> {
        let top = self.folds.block_of(self.list.logical_scroll_top().item_ix);
        let block = match self.went_to {
            Some(block) if block > top && self.at_end() => block,
            _ => top,
        };
        self.doc.read(|p| {
            // Asked to go to the end, not laid out yet: past the last block.
            let block = block.min(p.block_count().checked_sub(1)?);
            (self.shown > 0).then(|| p.block(block).map(|b| b.range.start))?
        })
    }

    /// Laid out: forgets the block scrolled to if the view has left it, and
    /// tells the host where it is now.
    fn settled(&mut self, cx: &mut Context<Self>) {
        let top = self.folds.block_of(self.list.logical_scroll_top().item_ix);
        let there = |block| block == top || (block > top && self.at_end());
        if !self.went_to.is_some_and(there) {
            self.went_to = None;
        }
        if self.is_moving() {
            // Once the frame is drawn: what it changes needs another.
            let this = cx.entity();
            cx.defer(move |cx| this.update(cx, |this, cx| this.finish_move(cx)));
        }
        let offset = self.current_offset();
        if self.told != offset {
            self.told = offset;
            cx.emit(PreviewEvent::Moved);
        }
    }

    /// Where another view of the text, with byte `current` at its top, should
    /// go to show the same place as this one: a block's start. `None`: it
    /// shows it already.
    pub fn place(&self, current: usize) -> Option<usize> {
        if self.shown == 0 {
            return None;
        }
        let top = self.folds.block_of(self.list.logical_scroll_top().item_ix);
        // At its end, this view cannot go down to where the other one is.
        let at_end = self.at_end();
        self.doc.read(|p| {
            // (After the last block, link definitions: that block.)
            let ix = p
                .block_ix_at(current)
                .min(p.block_count().saturating_sub(1));
            let same = top >= p.block_count() || ix == top || (at_end && ix > top);
            (!same).then(|| p.block(top).map(|b| b.range.start))?
        })
    }

    /// Shows the place another view of the text shows: the block at byte
    /// `offset`, its top, goes to the top, unless this view's is as good (the
    /// other is `at_end`: it cannot go down to where this one is). Closed
    /// sections stay closed.
    pub fn follow(&mut self, offset: usize, at_end: bool) {
        self.catch_up();
        if self.shown == 0 {
            self.pending_scroll = Some(PendingScroll::Follow(offset, at_end));
            return;
        }
        let top = self.folds.block_of(self.list.logical_scroll_top().item_ix);
        let (ix, count) = self.doc.read(|p| (p.block_ix_at(offset), p.block_count()));
        let ix = ix.min(count.saturating_sub(1));
        let ix = self.folds.hiding(ix).unwrap_or(ix);
        if ix < count && ix != top && !(at_end && top > ix) {
            self.told = None;
            self.list.scroll_to(ListOffset {
                item_ix: self.folds.row_of(ix),
                offset_in_item: px(0.),
            });
        }
    }

    /// Opens the sections block `ix` is in, if closed.
    fn scroll_to_block(&mut self, ix: usize) {
        while let Some(section) = self.folds.hiding(ix) {
            self.toggle_section(section);
        }
        self.went_to = Some(ix);
        self.told = None;
        self.list.scroll_to(ListOffset {
            item_ix: self.folds.row_of(ix),
            offset_in_item: px(0.),
        });
    }

    /// The selection in reading order, if it is not empty.
    fn ordered_selection(&self) -> Option<(TextPos, TextPos)> {
        let (a, b) = self.selection?;
        (a != b).then(|| if a <= b { (a, b) } else { (b, a) })
    }

    fn has_selection(&self) -> bool {
        self.ordered_selection().is_some()
    }

    /// The selection as plain text (tabs between table cells).
    pub fn selected_text(&self) -> Option<String> {
        let (a, b) = self.ordered_selection()?;
        let folds = &self.folds;
        let shown = |ix| folds.is_shown(ix);
        Some(self.parsed().text_between(a, b, shown))
    }

    /// What copying the selection gives: in Live mode, its markdown.
    pub fn text_to_copy(&self) -> Option<String> {
        let Some(source) = self.live_source() else {
            return self.selected_text();
        };
        let (a, b) = self.ordered_selection()?;
        Some(self.parsed().copy_between(a, b, &*source))
    }

    fn mouse_down(
        &mut self,
        caret: Caret,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        self.dragging = true;
        self.goal_x = None;
        let mut pos = caret.pos;
        let extend = event.modifiers.shift;
        let cursor = self.caret().map(|c| c.pos);
        // In Live mode, the first click of several may have shown markup,
        // which moved the text under the mouse.
        if event.click_count == 1 {
            self.clicked = cursor.and_then(|_| {
                let parsed = self.parsed();
                parsed.source_of(parsed.word_at(pos).0, mdi_markdown::Side::After)
            });
        } else if let Some(at) = self.clicked {
            pos = self.parsed().text_pos_at(at).unwrap_or(pos);
        }
        self.selection = Some(match (event.click_count, self.selection) {
            (1, Some((anchor, head))) if extend && cursor.is_none_or(|c| c == head) => {
                (anchor, pos)
            }
            (1, _) if extend => (cursor.unwrap_or(pos), pos),
            (1, _) => (pos, pos),
            (2, _) => self.parsed().word_at(pos),
            _ => self.parsed().text_around(pos),
        });
        self.cursor_to_selection(caret, cx);
        cx.notify();
    }

    /// Mouse moved over the text.
    fn mouse_drag(&mut self, caret: Caret, pressed: bool, cx: &mut Context<Self>) {
        if !pressed {
            self.dragging = false;
        }
        match self.selection.as_mut() {
            Some((_, head)) if self.dragging && *head != caret.pos => {
                *head = caret.pos;
                self.cursor_to_selection(caret, cx);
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
        if std::mem::take(&mut self.dragging) {
            self.show_markup();
            cx.notify();
        }
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        if let Some(text) = self.text_to_copy() {
            cx.write_to_primary(ClipboardItem::new_string(text));
        }
    }

    /// A link or an image takes the click: the section whose title it is in
    /// does not get it (nor does the view, whose drag ends here).
    fn take_click(&mut self, cx: &mut Context<Self>) {
        self.dragging = false;
        cx.stop_propagation();
    }

    fn link_clicked(&mut self, url: &str, cx: &mut Context<Self>) {
        if !self.has_selection() {
            self.take_click(cx);
            cx.emit(PreviewEvent::LinkClicked(url.to_string()));
        }
    }

    /// Opens image `k` of block `block` over the window; the arrows go
    /// through all the document's images.
    fn open_image(&mut self, block: usize, k: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.take_click(cx);
        let (mut items, mut ix) = (Vec::new(), None);
        self.doc.read(|p| {
            for b in p.blocks() {
                let BlockKind::Image(images) = &b.kind else {
                    continue;
                };
                if b.ix == block {
                    ix = (k < images.len()).then_some(items.len() + k);
                }
                items.extend(images.iter().map(|i| viewer::Item {
                    src: i.src.to_string(),
                    alt: i.alt.to_string(),
                }));
            }
        });
        let Some(ix) = ix else {
            return;
        };
        let known = self.images.borrow().known(&items[ix].src);
        let base = self.base_dir();
        let viewer = cx.new(|cx| viewer::ImageViewer::new(items, ix, base, known, window, cx));
        cx.subscribe_in(
            &viewer,
            window,
            |this, _, _: &viewer::Closed, window, cx| {
                this.viewer = None;
                window.focus(&this.focus, cx);
                cx.notify();
            },
        )
        .detach();
        window.focus(&viewer.focus_handle(cx), cx);
        self.viewer = Some(viewer);
        cx.notify();
    }

    /// The title of the section at block `ix` was clicked.
    fn section_clicked(&mut self, ix: usize, cx: &mut Context<Self>) {
        if !self.has_selection() {
            self.toggle_section(ix);
            cx.notify();
        }
    }

    /// A footnote reference (`to_definition`) or a definition's label was
    /// clicked: scrolls to the other end. Nothing if it isn't written.
    fn footnote_clicked(&mut self, label: &str, to_definition: bool, cx: &mut Context<Self>) {
        if self.has_selection() {
            return;
        }
        self.take_click(cx);
        let ix = self.doc.read(|p| {
            let block = match to_definition {
                true => p.footnote_definition(label),
                false => p.footnote_reference(label),
            };
            block.map(|b| b.ix)
        });
        if let Some(ix) = ix {
            self.scroll_to_block(ix);
            cx.notify();
        }
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = self.text_to_copy() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn select_all(&mut self, cx: &mut Context<Self>) {
        let end = self.parsed().end_pos();
        self.selection = Some((TextPos::default(), end));
        // `Shift` and an arrow go on from its end.
        self.put_cursor(Caret::at(end), cx);
        cx.notify();
    }

    fn scroll(&mut self, action: Scroll, cx: &mut Context<Self>) {
        if self.viewer.is_some() {
            return; // The document is behind it.
        }
        // Even if it cannot scroll: all of it is shown.
        self.went_to = None;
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
    /// [`MarkdownView::follow`]'s arguments.
    Follow(usize, bool),
}

#[derive(Clone, Copy)]
enum Scroll {
    Line(f32),
    Page(f32),
    Top,
    Bottom,
}

/// A style for tests (all gray).
#[cfg(test)]
pub(crate) fn test_style() -> PreviewStyle {
    let gray = gpui_kit::hsla(0., 0., 0.5, 1.);
    PreviewStyle {
        text: gray,
        colors: MarkupColors::default(),
        muted_text: gray,
        border: gray,
        code_background: gray,
        popup_background: gray,
        link: gray,
        selection: gray,
        cursor: gray,
        font_family: "Arial".into(),
        mono_font_family: "Courier".into(),
        font_size: px(16.),
    }
}

#[cfg(test)]
mod footnote_tests {
    use gpui_kit::{TestAppContext, px, size};

    use crate::{MarkdownView, SharedParse, test_style};

    /// A reference scrolls to its definition, the definition's label back.
    #[gpui_kit::test]
    fn footnotes_go_to_each_other(cx: &mut TestAppContext) {
        let mut text = "Intro[^Note].\n\n".to_string();
        for i in 0..200 {
            text.push_str(&format!("Paragraph {i}.\n\n"));
        }
        text.push_str("[^note]: The note.\n");
        let parse = SharedParse::default();
        cx.update(|cx| assert!(parse.sync(text, cx, |_| {})));
        let (view, cx) =
            cx.add_window_view(|_, cx| MarkdownView::new(parse.clone(), test_style(), cx));
        cx.simulate_resize(size(px(800.), px(400.)));
        let draw = |cx: &mut gpui_kit::VisualTestContext| {
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
        };
        draw(cx);
        let top = |cx: &mut gpui_kit::VisualTestContext| {
            view.update(cx, |v, _| v.list.logical_scroll_top().item_ix)
        };
        assert_eq!(top(cx), 0);
        assert!(cx.debug_bounds("footnote-note").is_none(), "off screen");
        view.update(cx, |v, cx| v.footnote_clicked("Note", true, cx));
        draw(cx);
        // The last block: the list shows it at the bottom.
        assert!(top(cx) > 150);
        let label = cx.debug_bounds("footnote-note").expect("label drawn");
        cx.simulate_click(label.center(), gpui_kit::Modifiers::none());
        draw(cx);
        assert_eq!(top(cx), 0);
    }

    /// Hovering a reference shows its note, 200 paragraphs away.
    #[gpui_kit::test]
    fn hovering_a_reference_shows_its_note(cx: &mut TestAppContext) {
        let mut text = "[^Note] starts this line.\n\n".to_string();
        for i in 0..200 {
            text.push_str(&format!("Paragraph {i}.\n\n"));
        }
        text.push_str("[^note]: The **far** note.\n\n    Its second paragraph.\n");
        let parse = SharedParse::default();
        cx.update(|cx| {
            assert!(parse.sync(text, cx, |_| {}));
        });
        let (_view, cx) =
            cx.add_window_view(|_, cx| MarkdownView::new(parse.clone(), test_style(), cx));
        cx.simulate_resize(size(px(800.), px(400.)));
        let draw = |cx: &mut gpui_kit::VisualTestContext| {
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
        };
        draw(cx);
        assert!(cx.debug_bounds("footnote-popup").is_none());
        // `[Note]` starts the first row: 32 px padding, 24 px above.
        cx.simulate_mouse_move(
            gpui_kit::point(px(38.), px(34.)),
            None,
            gpui_kit::Modifiers::none(),
        );
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        draw(cx);
        assert!(cx.debug_bounds("footnote-popup").is_some(), "note shown");
    }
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
                ["gpui-kit", "mdi_markdown", "image"].contains(&name),
                "`{name}`: mdi_markdown_view must not depend on app crates (docs/portability.md)"
            );
        }
    }
}

#[cfg(test)]
mod section_tests {
    use gpui_kit::{Modifiers, TestAppContext, VisualTestContext, px, size};

    use crate::{MarkdownView, SharedParse, test_style};

    /// Following Source: a closed section stays closed, its title at the top;
    /// a view at its end stays there.
    #[gpui_kit::test]
    fn follows_another_view(cx: &mut TestAppContext) {
        let lines = "line\n\n".repeat(100);
        let text =
            format!("{lines}<details>\n<summary>More</summary>\n\ninside\n\n</details>\n\n{lines}");
        let inside = text.find("inside").unwrap();
        let parse = SharedParse::default();
        cx.update(|cx| assert!(parse.sync(text.clone(), cx, |_| {})));
        let (view, cx) = cx.add_window_view(|_, cx| MarkdownView::new(parse, test_style(), cx));
        cx.simulate_resize(size(px(800.), px(600.)));
        let mut follow = |offset: usize, at_end: bool| {
            view.update(cx, |view, cx| {
                view.follow(offset, at_end);
                cx.notify();
            });
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
            view.read_with(cx, |view, _| (view.list.item_count(), view.place(offset)))
        };
        let (rows, _) = follow(0, false);
        let (still, title) = follow(inside, false);
        assert_eq!(still, rows, "the section was opened");
        assert_eq!(title, text.find("<details>"));
        // At the end, any place further down is as good as shown.
        assert_eq!(follow(text.len() - 3, false).1, None);
        // The other view is at its end: this one, further down, stays.
        assert!(follow(0, true).1.is_some_and(|top| top > inside));
    }

    /// Link definitions fill the end of the file: they show no block, the
    /// view goes to its end.
    #[gpui_kit::test]
    fn follows_past_the_last_block(cx: &mut TestAppContext) {
        let text = "line\n\n".repeat(100) + &"[a]: b\n".repeat(100);
        let parse = SharedParse::default();
        cx.update(|cx| assert!(parse.sync(text.clone(), cx, |_| {})));
        let (view, cx) = cx.add_window_view(|_, cx| MarkdownView::new(parse, test_style(), cx));
        cx.simulate_resize(size(px(800.), px(600.)));
        let draw = |cx: &mut VisualTestContext| {
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
        };
        draw(cx);
        let at = text.len() - 100;
        view.update(cx, |view, cx| {
            view.follow(at, false);
            cx.notify();
        });
        draw(cx);
        view.read_with(cx, |view, _| {
            assert!(view.list.logical_scroll_top().item_ix > 50);
            assert_eq!(view.place(at), None, "Source stays where it is");
        });
    }

    /// Before the first parse is done: a closed section stays closed.
    #[gpui_kit::test]
    fn follows_before_the_first_parse(cx: &mut TestAppContext) {
        let text = "a\n\n<details>\n<summary>More</summary>\n\ninside\n\n</details>\n\nb\n";
        let parse = SharedParse::default();
        let (view, cx) =
            cx.add_window_view(|_, cx| MarkdownView::new(parse.clone(), test_style(), cx));
        view.update(cx, |view, _| {
            view.follow(text.find("inside").unwrap(), false)
        });
        cx.update(|_, cx| assert!(parse.sync(text.to_string(), cx, |_| {})));
        view.update(cx, |view, _| {
            view.catch_up();
            assert_eq!(view.list.item_count(), 3);
        });
    }

    /// A link in a title is followed; the section stays as it is.
    #[gpui_kit::test]
    fn links_in_a_title(cx: &mut TestAppContext) {
        let text = "<details>\n<summary>\n\n[wwwwwwwwwwwwwwwwwwww](u)\n\n</summary>\n\ninside\n\n</details>\n";
        let parse = SharedParse::default();
        cx.update(|cx| assert!(parse.sync(text.to_string(), cx, |_| {})));
        let (view, cx) = cx.add_window_view(|_, cx| MarkdownView::new(parse, test_style(), cx));
        cx.simulate_resize(size(px(800.), px(600.)));
        let clicked = std::rc::Rc::new(std::cell::Cell::new(0));
        let seen = clicked.clone();
        cx.update(|_, cx| {
            cx.subscribe(&view, move |_, _: &crate::PreviewEvent, _| {
                seen.set(seen.get() + 1)
            })
            .detach();
        });
        let draw = |cx: &mut VisualTestContext| {
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
        };
        draw(cx);
        let rows = view.read_with(cx, |v, _| v.list.item_count());
        let title = (0..4).find_map(|ix| {
            cx.debug_bounds(["details-0", "details-1", "details-2", "details-3"][ix])
        });
        let title = title.expect("title");
        let link = gpui_kit::point(
            title.left() + px(crate::render::INDENT + 20.),
            title.top() + px(12.),
        );
        cx.simulate_click(link, Modifiers::default());
        draw(cx);
        assert_eq!(clicked.get(), 1, "followed");
        assert_eq!(view.read_with(cx, |v, _| v.list.item_count()), rows);
        assert!(!view.read_with(cx, |v, _| v.dragging));
        // Next to the link: the section opens.
        cx.simulate_click(
            title.origin + gpui_kit::point(px(4.), px(12.)),
            Modifiers::default(),
        );
        draw(cx);
        assert!(view.read_with(cx, |v, _| v.list.item_count()) > rows);
    }

    /// A click on a `<details>` title shows its blocks and hides them
    /// again; copy leaves out what is hidden; a link into it opens it.
    #[gpui_kit::test]
    fn sections_fold(cx: &mut TestAppContext) {
        let text = "<!-- note -->\n\nbefore\n\n<details>\n<summary>More</summary>\n\n- in<a id=\"spot\"></a>side\n\n## Deep\n\n</details>\n\nafter\n";
        let parse = SharedParse::default();
        cx.update(|cx| assert!(parse.sync(text.to_string(), cx, |_| {})));
        let (view, cx) =
            cx.add_window_view(|_, cx| MarkdownView::new(parse.clone(), test_style(), cx));
        cx.simulate_resize(size(px(800.), px(600.)));
        let draw = |cx: &mut VisualTestContext| {
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
        };
        let copied = |cx: &mut VisualTestContext| {
            view.update(cx, |view, cx| {
                view.select_all(cx);
                let text = view.selected_text().unwrap();
                view.selection = None;
                text
            })
        };
        let rows = |cx: &mut VisualTestContext| view.read_with(cx, |v, _| v.list.item_count());
        draw(cx);
        assert_eq!(rows(cx), 4); // Comment, before, title, after.
        assert_eq!(copied(cx), "before\n\nMore\n\nafter");

        for open in [true, false] {
            let at = cx.debug_bounds("details-2").expect("title").center();
            cx.simulate_click(at, Modifiers::default());
            draw(cx);
            assert_eq!(rows(cx), if open { 7 } else { 4 });
            assert_eq!(copied(cx).contains("inside"), open);
        }
        // Two quick clicks: open, closed.
        let at = cx.debug_bounds("details-2").expect("title").center();
        for click_count in [1, 2] {
            let (button, modifiers) = (gpui_kit::MouseButton::Left, Modifiers::default());
            cx.simulate_event(gpui_kit::MouseDownEvent {
                position: at,
                modifiers,
                button,
                click_count,
                first_mouse: false,
            });
            cx.simulate_event(gpui_kit::MouseUpEvent {
                position: at,
                modifiers,
                button,
                click_count,
            });
            draw(cx);
            assert_eq!(rows(cx), if click_count == 1 { 7 } else { 4 });
        }
        assert!(view.update(cx, |view, _| view.scroll_to_anchor("deep")));
        draw(cx);
        assert_eq!(rows(cx), 7);
        // Same for an `<a id>` in it.
        view.update(cx, |view, _| view.toggle_section(2));
        assert_eq!(rows(cx), 4);
        assert!(view.update(cx, |view, _| view.scroll_to_anchor("spot")));
        assert_eq!(rows(cx), 7);

        // Typed above, the section stays open.
        let new = format!("typed\n\n{text}");
        parse.note_edit(0, 7, new.len());
        cx.update(|_, cx| assert!(parse.sync(new, cx, |_| {})));
        view.update(cx, |_, cx| cx.notify());
        draw(cx);
        assert_eq!(rows(cx), 8);
    }
}

#[cfg(test)]
mod cursor_tests {
    use std::{cell::RefCell, rc::Rc};

    use gpui_kit::{Entity, Modifiers, TestAppContext, VisualTestContext, point, px, size};

    use crate::cursor::Motion;
    use crate::render::PAINTED_CURSOR;
    use crate::{MarkdownView, PreviewEvent, SharedParse, cursor_in, test_style};

    /// The view of `text`, a host that moves its cursor as asked, and the
    /// links followed.
    #[allow(clippy::type_complexity)]
    fn live<'a>(
        text: &str,
        cx: &'a mut TestAppContext,
    ) -> (
        Entity<MarkdownView>,
        Rc<RefCell<Vec<String>>>,
        &'a mut VisualTestContext,
    ) {
        let parse = SharedParse::default();
        cx.update(|cx| assert!(parse.sync(text.to_string(), cx, |_| {})));
        let (view, cx) = cx.add_window_view(|_, cx| MarkdownView::new(parse, test_style(), cx));
        cx.simulate_resize(size(px(800.), px(600.)));
        let source = text.to_string();
        let followed = Rc::<RefCell<Vec<String>>>::default();
        let links = followed.clone();
        cx.update(|_, cx| {
            cx.subscribe(&view, move |view, event: &PreviewEvent, cx| match event {
                PreviewEvent::CursorPlaced(hidden) => {
                    let before = hidden.start.checked_sub(1).map(|i| source.as_bytes()[i]);
                    let at = cursor_in(hidden.clone(), before);
                    view.update(cx, |view, cx| view.set_cursor(Some(at), cx))
                }
                PreviewEvent::LinkClicked(url) => links.borrow_mut().push(url.clone()),
                PreviewEvent::Moved => {}
            })
            .detach();
        });
        (view, followed, cx)
    }

    /// Draws; where the cursor was painted.
    fn painted(cx: &mut VisualTestContext) -> Option<gpui_kit::Bounds<gpui_kit::Pixels>> {
        cx.run_until_parked();
        PAINTED_CURSOR.take();
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx)
        });
        PAINTED_CURSOR.take()
    }

    /// The spaces typed at the end of a text, and the empty line under it,
    /// are not in the parse: the cursor shows there all the same.
    #[gpui_kit::test]
    fn the_cursor_where_no_text_is(cx: &mut TestAppContext) {
        let text = "# One  \n\nTwo\n\n\n";
        let (view, _, cx) = live(text, cx);
        let mut at = |cursor: usize| {
            view.update(cx, |v, cx| v.set_cursor(Some(cursor), cx));
            let at = painted(cx).expect("drawn");
            assert_eq!(view.read_with(cx, |v, _| v.cursor_bounds()), Some(at));
            at
        };
        let (end, one, two) = (at(5), at(6), at(7));
        assert!(end.left() < one.left() && one.left() < two.left());
        assert_eq!(end.top(), two.top());
        let (text, line) = (at(12), at(14));
        assert!(line.top() >= text.bottom());
        assert!(line.left() < text.left());
        // From there, the moves go to the texts around.
        let (up, _) = moved(&view, Motion::Row(false), false, cx);
        assert_eq!((up.pos.block, up.pos.offset), (1, 0), "straight up");
        // No block at all.
        let (view, _, cx) = live("", cx);
        view.update(cx, |v, cx| v.set_cursor(Some(0), cx));
        assert!(painted(cx).is_some());
    }

    /// Empty lines are drawn with a cursor, not in the Preview, each below the
    /// one before.
    #[gpui_kit::test]
    fn empty_lines_only_with_a_cursor(cx: &mut TestAppContext) {
        let text = "a\n\n\n\nb\n";
        let (view, _, cx) = live(text, cx);
        painted(cx);
        assert!(cx.debug_bounds("empty-line-3").is_none());
        view.update(cx, |v, cx| v.set_cursor(Some(0), cx));
        painted(cx);
        assert!(cx.debug_bounds("empty-line-2").is_none(), "only a space");
        let first = cx.debug_bounds("empty-line-3").expect("drawn");
        let second = cx.debug_bounds("empty-line-4").expect("drawn");
        assert_eq!(first.bottom(), second.top());
        view.update(cx, |v, cx| v.set_cursor(None, cx));
        painted(cx);
        assert!(cx.debug_bounds("empty-line-3").is_none());
    }

    /// Down through empty lines out of view: each scrolls in.
    #[gpui_kit::test]
    fn empty_lines_scroll_into_view(cx: &mut TestAppContext) {
        let text = format!("a{}b\n", "\n".repeat(100));
        let (view, _, cx) = live(&text, cx);
        view.update(cx, |v, cx| v.set_cursor(Some(0), cx));
        painted(cx);
        for line in 1..99 {
            view.update(cx, |v, cx| v.move_cursor(Motion::Row(true), false, cx));
            painted(cx);
            let at = painted(cx).expect("drawn");
            assert_eq!(view.read_with(cx, |v, _| v.cursor), Some(line + 2));
            assert!(
                at.top() >= px(0.) && at.bottom() <= px(600.),
                "{line}: {at:?}"
            );
        }
        view.update(cx, |v, cx| v.move_cursor(Motion::Row(true), false, cx));
        assert_eq!(view.read_with(cx, |v, _| v.cursor), Some(101));
    }

    fn drawn_text(view: &Entity<MarkdownView>, block: usize, cx: &mut VisualTestContext) -> String {
        view.update(cx, |v, _| {
            let block = v.drawn().block(block).unwrap().block.clone();
            block.inlines.text.to_string()
        })
    }

    /// Shown where the cursor is, not while something is selected.
    #[gpui_kit::test]
    fn markup_shows_at_the_cursor(cx: &mut TestAppContext) {
        let (view, _, cx) = live("a **b** c\n\n# T\n", cx);
        painted(cx);
        assert_eq!(drawn_text(&view, 0, cx), "a b c", "the Preview");
        view.update(cx, |v, cx| v.set_cursor(Some(0), cx));
        painted(cx);
        assert_eq!(drawn_text(&view, 0, cx), "a b c");
        moved(&view, Motion::Char(true), false, cx);
        moved(&view, Motion::Char(true), false, cx);
        assert_eq!(drawn_text(&view, 0, cx), "a **b** c");
        // Selecting on, the text stays as it is.
        moved(&view, Motion::DocEdge(true), true, cx);
        assert_eq!(drawn_text(&view, 0, cx), "a **b** c");
        assert_eq!(drawn_text(&view, 1, cx), "T");
        let selected = view.read_with(cx, |v, _| v.selected_text());
        assert_eq!(selected.unwrap().lines().next(), Some("**b** c"));
        moved(&view, Motion::Char(true), false, cx);
        assert_eq!(drawn_text(&view, 0, cx), "a b c");
        assert_eq!(drawn_text(&view, 1, cx), "# T");
        view.update(cx, |v, cx| v.set_cursor(None, cx));
        painted(cx);
        assert_eq!(drawn_text(&view, 1, cx), "T");
    }

    /// A cursor from a newer text than the parse's: nothing is looked up in
    /// the old one.
    #[gpui_kit::test]
    fn a_cursor_ahead_of_the_parse(cx: &mut TestAppContext) {
        let (view, _, cx) = live("é **b**\n", cx);
        for cursor in [1, 9, 500] {
            view.update(cx, |v, cx| v.set_cursor(Some(cursor), cx));
            painted(cx);
        }
    }

    /// A click where the cursor is drawn puts it at the same place.
    #[gpui_kit::test]
    fn a_click_on_the_cursor_leaves_it_there(cx: &mut TestAppContext) {
        let text = "# Title *it*\n\n- a **bold** &amp; c\n\n> q\n> r\n\n| a | bb |\n|---|---|\n| c | `d` |\n\n```\nx\nyy\n```\n\nend\n";
        let (view, _, cx) = live(text, cx);
        assert_eq!(painted(cx), None, "read-only");
        for at in [
            "itle", "t*", "a **", "old", "** &", " c\n", "r\n", "b |", "d`", "yy", "nd",
        ] {
            let at = text.find(at).unwrap();
            view.update(cx, |view, cx| view.set_cursor(Some(at), cx));
            let bounds = painted(cx).unwrap_or_else(|| panic!("not drawn at {at}"));
            // (Elsewhere, its markup would be hidden and the text not there.)
            let place = bounds.origin + point(px(0.5), bounds.size.height / 2.);
            cx.simulate_click(place, Modifiers::none());
            assert_eq!(painted(cx), Some(bounds), "at {at}");
            assert_eq!(view.read_with(cx, |v, _| v.cursor), Some(at));
        }
        // After the last line break: on a row of its own.
        let mut row = |at: usize| {
            view.update(cx, |view, cx| view.set_cursor(Some(at), cx));
            painted(cx).expect("drawn").top()
        };
        assert!(row(text.len()) > row(text.len() - 1));
    }

    /// With a cursor, a link needs Ctrl.
    #[gpui_kit::test]
    fn links_need_ctrl(cx: &mut TestAppContext) {
        let (view, followed, cx) = live("[wwwwwwww](u)\n", cx);
        painted(cx);
        // 32 px padding, 24 px above.
        let link = point(px(60.), px(34.));
        cx.simulate_click(link, Modifiers::none());
        assert_eq!(followed.take(), ["u"], "read-only");
        assert_eq!(view.read_with(cx, |v, _| v.cursor), None);
        view.update(cx, |view, cx| view.set_cursor(Some(0), cx));
        painted(cx);
        cx.simulate_click(link, Modifiers::none());
        assert!(followed.take().is_empty());
        assert!(view.read_with(cx, |v, _| v.cursor) > Some(1));
        painted(cx);
        let ctrl = cx.update(|_, cx| Modifiers::secondary_key(cx));
        cx.simulate_modifiers_change(ctrl);
        cx.simulate_click(link, ctrl);
        assert_eq!(followed.take(), ["u"]);
    }

    const LONG: &str = "# Title that is long enough to wrap in a narrow window, *twice* maybe\n\n---\n\nSome **bold** words, `code` and a [link](u) that go on for a good while, so that this wraps over a few rows.\nA soft break.  \nA hard one.\n\n![](a.png)\n\n- \n- one\n  - two &amp; three\n\n> quoted\n> more\n\n| a | bb | |\n|---|---|---|\n| cccc | `d` | e |\n\n```\nfn x() {\n\n    y\n}\n```\n\n<!-- c -->\n\n<details>\n<summary>More</summary>\n\nhidden\n\n</details>\n\n";

    fn long() -> String {
        LONG.repeat(6) + "The end.\n"
    }

    /// Moves; the caret, which must be drawn in view.
    fn moved(
        view: &Entity<MarkdownView>,
        motion: Motion,
        extend: bool,
        cx: &mut VisualTestContext,
    ) -> (crate::cursor::Caret, gpui_kit::Bounds<gpui_kit::Pixels>) {
        view.update(cx, |view, cx| view.move_cursor(motion, extend, cx));
        // A move out of view takes a few frames.
        for _ in 0..5 {
            painted(cx);
        }
        let bounds = painted(cx);
        view.read_with(cx, |view, _| {
            assert!(!view.is_moving(), "{motion:?} not done");
            let caret = view.caret().unwrap();
            let bounds = bounds.unwrap_or_else(|| panic!("{motion:?}: {caret:?} not drawn"));
            let screen = view.list.viewport_bounds();
            let inside = bounds.top() >= screen.top() - px(0.5)
                && bounds.bottom() <= screen.bottom() + px(0.5);
            assert!(inside, "{motion:?}: {caret:?} at {bounds:?}");
            (caret, bounds)
        })
    }

    /// Goes to the end with `motion`, then back; each move goes further.
    /// The number of moves each way.
    fn there_and_back(motion: fn(bool) -> Motion, cx: &mut TestAppContext) -> (usize, usize) {
        let (view, _, cx) = live(&long(), cx);
        cx.simulate_resize(size(px(420.), px(300.)));
        view.update(cx, |view, cx| view.set_cursor(Some(0), cx));
        painted(cx);
        let mut counts = [0, 0];
        for (count, forward) in counts.iter_mut().zip([true, false]) {
            let doc = view.read_with(cx, |view, _| view.parsed());
            let folds = view.read_with(cx, |view, _| view.folds.clone());
            let last = doc
                .first_or_last(!forward, |ix| folds.is_shown(ix))
                .unwrap();
            // By source bytes: the markup comes and goes in the text.
            let place = |cx: &mut VisualTestContext| {
                view.read_with(cx, |view, _| (view.cursor.unwrap(), view.caret().unwrap()))
            };
            let mut at = place(cx);
            loop {
                moved(&view, motion(forward), false, cx);
                let to = place(cx);
                if to.0 == at.0 && to.1.row_end == at.1.row_end {
                    break;
                }
                // The end of a row and the start of the next: one place.
                let further = if forward { to.0 >= at.0 } else { to.0 <= at.0 };
                assert!(further, "{at:?} -> {to:?}");
                (at, *count) = (to, *count + 1);
                assert!(*count < 5000, "stuck near {at:?}");
            }
            assert_eq!(at.1.pos, last, "forward: {forward}");
        }
        (counts[0], counts[1])
    }

    #[gpui_kit::test]
    fn char_by_char_and_back(cx: &mut TestAppContext) {
        let (there, back) = there_and_back(Motion::Char, cx);
        assert!(there > 1000 && back > 1000, "{there}, {back}");
    }

    /// Left stops where Right does, but for the fences and tags around a
    /// text: a move into it goes to the text itself.
    #[gpui_kit::test]
    fn the_same_places_both_ways(cx: &mut TestAppContext) {
        let text = LONG.to_string() + "The end.\n";
        let (view, _, cx) = live(&text, cx);
        view.update(cx, |view, cx| view.set_cursor(Some(0), cx));
        painted(cx);
        let mut seen = [true, false].map(|forward| {
            let mut seen = std::collections::BTreeSet::new();
            while seen.insert(view.read_with(cx, |v, _| v.cursor.unwrap())) {
                moved(&view, Motion::Char(forward), false, cx);
            }
            seen
        });
        // Where the cursor was put, not come to: before the `# `.
        seen[0].remove(&0);
        seen[1].remove(&0);
        for &at in seen[0].symmetric_difference(&seen[1]) {
            let line = text[..at].rfind('\n').map_or(0, |i| i + 1);
            let skipped = ["```", "<details>", "<summary>"];
            let known = skipped.iter().any(|m| text[line..].starts_with(m));
            assert!(known, "at {at}: {:?}", &text[line..at]);
        }
    }

    #[gpui_kit::test]
    fn row_by_row_and_back(cx: &mut TestAppContext) {
        let (there, back) = there_and_back(Motion::Row, cx);
        // A row can wrap or not with the markup of the place it is reached by.
        assert!(there > 90 && there.abs_diff(back) <= 6, "{there}, {back}");
    }

    #[gpui_kit::test]
    fn page_by_page_and_back(cx: &mut TestAppContext) {
        let (there, back) = there_and_back(Motion::Page, cx);
        assert!(
            (5..60).contains(&there) && there.abs_diff(back) <= 3,
            "{there}, {back}"
        );
    }

    /// The ends of each row of a wrapped line; up and down keep the column.
    #[gpui_kit::test]
    fn rows_of_a_wrapped_line(cx: &mut TestAppContext) {
        let text = "wide words ".repeat(20) + "\n\nab\n\n" + &"wide words ".repeat(20) + "\n";
        let (view, _, cx) = live(&text, cx);
        cx.simulate_resize(size(px(420.), px(600.)));
        view.update(cx, |view, cx| view.set_cursor(Some(3), cx));
        painted(cx);
        let mut go = |motion| moved(&view, motion, false, cx);
        let (_, start) = go(Motion::RowEdge(false));
        let (first_end, end) = go(Motion::RowEdge(true));
        assert!(end.top() == start.top() && end.left() > start.left() + px(200.));
        // Again: it stays on its row.
        assert_eq!(go(Motion::RowEdge(true)).1, end);
        assert_eq!(go(Motion::RowEdge(false)).1, start);
        let (below, second) = go(Motion::Row(true));
        assert_eq!(second.left(), start.left());
        assert_eq!(second.top(), start.top() + start.size.height);
        assert_eq!(below.pos, first_end.pos, "one place, two rows");
        assert_eq!(go(Motion::RowEdge(false)).1, second);
        // Over a short line, back to the same column.
        for _ in 0..4 {
            go(Motion::Char(true));
        }
        let column = go(Motion::Char(true)).1.left();
        let mut seen = Vec::new();
        loop {
            let (caret, bounds) = go(Motion::Row(true));
            seen.push(bounds.left());
            if caret.pos.block == 2 {
                break;
            }
        }
        assert!(seen[seen.len() - 2] < column, "the short line");
        assert!((*seen.last().unwrap() - column).abs() < px(0.1));
    }

    #[gpui_kit::test]
    fn shift_selects(cx: &mut TestAppContext) {
        let (view, _, cx) = live("one **two** three\n\nfour\n", cx);
        view.update(cx, |view, cx| view.set_cursor(Some(0), cx));
        painted(cx);
        let selected = |cx: &mut VisualTestContext| {
            view.read_with(cx, |view, _| view.selected_text().unwrap_or_default())
        };
        moved(&view, Motion::Word(true), false, cx);
        moved(&view, Motion::Word(true), true, cx);
        assert_eq!(selected(cx), " two");
        moved(&view, Motion::Row(true), true, cx);
        assert_eq!(selected(cx), " two three\n\nfour");
        moved(&view, Motion::Char(false), true, cx);
        assert_eq!(selected(cx), " two three\n\nfou");
        // Left: to its start, nothing selected.
        let (caret, _) = moved(&view, Motion::Char(false), false, cx);
        assert_eq!((caret.pos.block, caret.pos.offset), (0, 3));
        assert_eq!(selected(cx), "");
    }

    /// Two keys before the host answers: two moves.
    #[gpui_kit::test]
    fn quick_keys_all_count(cx: &mut TestAppContext) {
        let (view, _, cx) = live("a **b** c\n", cx);
        view.update(cx, |view, cx| {
            view.set_cursor(Some(0), cx);
            for _ in 0..4 {
                view.move_cursor(Motion::Char(true), false, cx);
            }
            assert_eq!(view.caret().unwrap().pos.offset, 4);
        });
    }

    /// Centered and right-aligned cells: the cursor is where the text is
    /// drawn, wrapped or not, and so are clicks and links.
    #[gpui_kit::test]
    fn aligned_cells(cx: &mut TestAppContext) {
        let long = "wide words ".repeat(12);
        let text = format!(
            "|test|yolo|help|\n|:---:|---:|---|\n|hello|testy|hehe|\n|{long}|{long}|x|\n|[wwww](u)|[wwww](v)||\n"
        );
        let (view, followed, cx) = live(&text, cx);
        view.update(cx, |view, cx| view.set_cursor(Some(0), cx));
        painted(cx);
        let at = |cell: usize, offset: usize, cx: &mut VisualTestContext| {
            let source = view.read_with(cx, |view, _| {
                let pos = mdi_markdown::selection::TextPos::new(0, cell, offset);
                view.parsed()
                    .source_of(pos, mdi_markdown::Side::After)
                    .unwrap()
            });
            view.update(cx, |view, cx| {
                view.placed = None;
                view.set_cursor(Some(source), cx);
                cx.notify();
            });
            painted(cx).expect("drawn")
        };
        // Three columns of the same width in the 736 px of the text.
        let column = px(736. / 3.);
        let near = |a: gpui_kit::Pixels, b: gpui_kit::Pixels| (a - b).abs() < px(3.);
        for row in [0, 1] {
            let len = [4, 5][row];
            let start = at(row * 3, 0, cx).left();
            let end = at(row * 3, len, cx).left();
            assert!(end - start > px(10.));
            assert!(near((start + end) / 2., px(32.) + column / 2.), "centered");
            let end = at(row * 3 + 1, len, cx).left();
            assert!(near(end, px(32.) + column * 2. - px(8.)), "right: {end:?}");
        }
        // Each place of the wrapped ones: a click on it finds it.
        for cell in [6, 7] {
            let mut tops = std::collections::BTreeSet::new();
            for offset in 0..long.trim_end().len() {
                let bounds = at(cell, offset, cx);
                tops.insert(bounds.top().as_f32() as i32);
                let place = bounds.origin + point(px(0.5), bounds.size.height / 2.);
                cx.simulate_click(place, Modifiers::none());
                let caret = view.read_with(cx, |view, _| view.caret().unwrap());
                assert_eq!((caret.pos.cell, caret.pos.offset), (cell, offset));
            }
            assert!(tops.len() > 2, "wraps");
        }
        // Links, clicked near both ends of their text.
        for (cell, url) in [(9, "u"), (10, "v")] {
            view.update(cx, |view, cx| view.set_cursor(None, cx));
            painted(cx);
            let place = |offset: usize, cx: &mut VisualTestContext| {
                view.read_with(cx, |view, _| {
                    let pos = mdi_markdown::selection::TextPos::new(0, cell, offset);
                    let rows = view.rows.borrow();
                    crate::cursor::Caret::at(pos)
                        .origin(&rows[&0][cell])
                        .unwrap()
                })
            };
            let (start, end) = (place(0, cx), place(4, cx));
            for x in [start.x + px(3.), end.x - px(3.)] {
                view.update(cx, |view, _| view.selection = None);
                cx.simulate_click(point(x, start.y + px(8.)), Modifiers::none());
                assert_eq!(followed.take(), [url]);
            }
            view.update(cx, |view, cx| view.set_cursor(Some(0), cx));
        }
    }
}
