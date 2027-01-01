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
//! [`ViewEvent::LinkClicked`]; opening it is the host's job.
//!
//! Visual mode: with [`MarkdownView::set_cursor`], a cursor is drawn at
//! a place of the source, and a click asks the host to move it
//! ([`ViewEvent::CursorPlaced`]): the host's editor owns it, and the
//! text: the host handles the editing keys, for the selection it gets from
//! [`MarkdownView::selection`]. Links then open with Ctrl (Cmd) + click.
//!
//! Images (a paragraph of only images): see the `images` module; the host
//! gives the document's folder with [`MarkdownView::set_base_dir`].
//!
//! Knows nothing of the app (no documents, tabs, settings or theme): the
//! host keeps the [`SharedParse`] current, passes a [`ViewStyle`], binds keys to
//! [`actions`] in the [`KEY_CONTEXT`] context, and handles the events.
//! See docs/portability.md.

mod code_colors;
mod cursor;
mod doc;
mod folds;
mod images;
pub use images::{WebImages, is_image};
mod line_numbers;
mod properties;
mod render;
mod suggestions;
mod viewer;

use std::{
    cell::{Cell, RefCell},
    ops::Range,
    path::PathBuf,
    rc::Rc,
};

use gpui_kit::*;
use mdi_markdown::{
    Splice, Undrawn,
    commands::{PropertyEdit, TableEdit},
};
use mdi_markdown::{
    model::{AlertKind, BlockKind},
    selection::TextPos,
};

pub use code_colors::CodeColors;
pub use cursor::cursor_in;
pub use doc::SharedParse;
pub use viewer::VIEWER_KEY_CONTEXT;

use cursor::Caret;

/// Key context of the view: bind [`actions`] in it.
pub const KEY_CONTEXT: &str = "MarkdownView";
/// The same with a cursor ([`MarkdownView::set_cursor`]), instead.
pub const EDIT_KEY_CONTEXT: &str = "MarkdownViewEdit";
/// Scroll step of the arrow keys.
const LINE_SCROLL: f32 = 40.;

pub mod actions {
    //! What the view does on keys; the host binds keys to them in
    //! [`KEY_CONTEXT`](crate::KEY_CONTEXT); from `MoveLeft` on, in
    //! [`EDIT_KEY_CONTEXT`](crate::EDIT_KEY_CONTEXT); from `CloseImage` on, in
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

/// Colors and fonts of the view, given by the host (mapped from its
/// own theme).
#[derive(Clone, PartialEq)]
pub struct ViewStyle {
    pub text: Hsla,
    pub colors: MarkupColors,
    /// Of the code in code blocks and front matter; `None`: as the text.
    pub code_colors: Option<CodeColors>,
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
    /// Behind the matches of a search ([`Found`]), and the current one.
    pub found: Hsla,
    pub found_current: Hsla,
    /// Under the words told wrong ([`Misspelled`]).
    pub misspelled: Hsla,
    pub font_family: SharedString,
    pub mono_font_family: SharedString,
    /// Body text size; headings and code are sized from it, so the host can
    /// size the document apart from its UI.
    pub font_size: Pixels,
    /// The source's line numbers, in the margin.
    pub line_numbers: bool,
}

/// A color per kind of alert.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AlertColors {
    pub note: Hsla,
    pub tip: Hsla,
    pub important: Hsla,
    pub warning: Hsla,
    pub caution: Hsla,
}

impl AlertColors {
    pub(crate) fn of(&self, kind: AlertKind) -> Hsla {
        match kind {
            AlertKind::Note => self.note,
            AlertKind::Tip => self.tip,
            AlertKind::Important => self.important,
            AlertKind::Warning => self.warning,
            AlertKind::Caution => self.caution,
        }
    }
}

/// A color per kind of markup, to tell them apart at a glance. `None`:
/// drawn without one (`text`, or the `ViewStyle` color for it).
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
    /// The bar and the title of alerts (`> [!NOTE]`).
    pub alerts: Option<AlertColors>,
    /// Behind the block read aloud ([`MarkdownView::set_spoken`]).
    pub spoken: Option<Hsla>,
}

/// What a search of the host's has found, to mark.
#[derive(Clone)]
pub struct Found {
    /// Bytes of the source, in order.
    pub ranges: Rc<Vec<Range<usize>>>,
    /// Which of them is the current one.
    pub current: Option<usize>,
    /// The parse searched ([`SharedParse::version`]): nothing is marked in
    /// another one.
    pub version: u64,
}

/// The words the host tells wrong, to underline.
#[derive(Clone)]
pub struct Misspelled {
    /// Those in these bytes of the source, in order. Asked for the blocks
    /// drawn only.
    pub within: Rc<dyn Fn(Range<usize>) -> Vec<Range<usize>>>,
    /// The parse they are of, as in [`Found`].
    pub version: u64,
}

pub enum ViewEvent {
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
    /// A `+` next to a table was clicked: the host makes this change to the
    /// table at the cursor, just placed.
    TableEdited(TableEdit),
    /// The value of this front matter key was changed, or an item of its list:
    /// the host makes the change ([`mdi_markdown::commands::edit_property`]). The
    /// cursor stays where it is.
    PropertyEdited(SharedString, PropertyEdit),
    /// A field opened for this front matter key: the host looks for the values
    /// other files have for it, for [`MarkdownView::set_suggestions`].
    ValuesWanted(SharedString),
    /// The same for a new key: the host looks for those of other files, for
    /// [`MarkdownView::set_key_suggestions`].
    KeysWanted,
    /// [`MarkdownView::image_folders`] changed: images were found.
    ImagesFound,
}

/// The view of one document: parsed blocks, scroll and selection.
pub struct MarkdownView {
    focus: FocusHandle,
    style: Rc<ViewStyle>,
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
    /// The cursor has only been at the very start, where a file opens: front
    /// matter there stays drawn as rows.
    cursor_unmoved: bool,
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
    /// Pixels left to scroll up: see [`Self::scroll_page`].
    up_left: Pixels,
    /// Frames left to scroll the cursor into view; 0: no need.
    reveal: u8,
    /// See [`Self::set_composed`].
    composed: Option<Range<usize>>,
    /// The byte the block read aloud starts at.
    spoken: Option<usize>,
    found: Option<Found>,
    misspelled: Option<Misspelled>,
    /// The byte to scroll into view instead of the cursor.
    reveal_at: Option<usize>,
    /// The table cell under the mouse (Visual mode); its byte does not count.
    over: Option<TextPos>,
    /// Where the word last clicked starts in the source (Visual mode).
    clicked: Option<usize>,
    /// See [`Self::take_right_pressed`].
    right_pressed: Option<usize>,
    /// The address of the link there.
    right_link: Option<String>,
    /// The right button was just pressed on an empty line: not on the text
    /// closest to it.
    right_on_line: bool,
    /// See [`Self::take_right_image`].
    right_image: Option<String>,
    rows: cursor::Rows,
    open_field: Option<properties::OpenField>,
    /// The left button went down in the text and is still down.
    dragging: bool,
    /// Where to scroll once the first parse is done (a link from another
    /// file to `this.md#anchor`, a heading picked before it was parsed).
    pending_scroll: Option<PendingScroll>,
    /// The block last scrolled to ([`Self::current_offset`]).
    went_to: Option<usize>,
    /// The offset the host was last told of ([`ViewEvent::Moved`]).
    told: Option<usize>,
    /// Shared with the list's row builder.
    images: Rc<RefCell<images::Images>>,
    /// An image opened over the window.
    viewer: Option<Entity<viewer::ImageViewer>>,
}

impl EventEmitter<ViewEvent> for MarkdownView {}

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
    /// A view of `doc`, which the host keeps current.
    pub fn new(doc: SharedParse, style: ViewStyle, cx: &mut Context<Self>) -> Self {
        // Frees the images on the GPU too.
        cx.on_release(|this, cx| this.images.borrow_mut().clear(cx))
            .detach();
        cx.observe_global::<WebImages>(|this, cx| this.web_images_changed(cx))
            .detach();
        Self {
            focus: cx.focus_handle(),
            style: Rc::new(style),
            doc,
            shown: 0,
            list: ListState::new(0, ListAlignment::Top, px(OVERDRAW)),
            folds: Rc::default(),
            selection: None,
            cursor: None,
            cursor_unmoved: true,
            revealed: None,
            undrawn: Undrawn::None,
            placed: None,
            to_select: None,
            painted_cursor: Rc::default(),
            goal_x: None,
            unfinished: None,
            up_left: px(0.),
            reveal: 0,
            found: None,
            misspelled: None,
            reveal_at: None,
            composed: None,
            spoken: None,
            over: None,
            clicked: None,
            right_pressed: None,
            right_link: None,
            right_image: None,
            right_on_line: false,
            rows: Default::default(),
            open_field: None,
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
    pub fn set_style(&mut self, style: ViewStyle, cx: &mut Context<Self>) {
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
                .updated(p.all_sections(), p.block_count(), splices.as_deref())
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

    /// Folds the innermost section the cursor is in, or opens it; without a
    /// cursor, that at the top of the view.
    pub fn toggle_fold(&mut self, cx: &mut Context<Self>) {
        self.catch_up();
        let top = self.folds.block_of(self.list.logical_scroll_top().item_ix);
        let at = self.caret().map_or(top, |c| c.pos.block);
        if self.viewer.is_none()
            && let Some(title) = self.folds.around(at)
        {
            self.fold_clicked(title, cx);
        }
    }

    /// Folds all sections (not a lone title's), or opens all.
    pub fn fold_all(&mut self, open: bool, cx: &mut Context<Self>) {
        self.catch_up();
        if self.viewer.is_some() {
            return;
        }
        let old = self.folds.clone();
        let top = self.list.logical_scroll_top();
        let title = self.doc.read(|p| p.title().map(|b| b.ix));
        Rc::make_mut(&mut self.folds).set_all(open, title);
        self.update_rows(&old, None);
        self.scroll_out_of_fold(old.block_of(top.item_ix));
        self.cursor_out_of_fold(cx);
        cx.notify();
    }

    /// Where the blocks shown start in the source, for the UI tests.
    #[doc(hidden)]
    pub fn shown_blocks(&mut self) -> Vec<usize> {
        self.catch_up();
        let rows = 0..self.folds.rows();
        self.doc.read(|p| {
            let blocks = rows.filter_map(|row| p.block(self.folds.block_of(row)));
            blocks.map(|b| b.range.start).collect()
        })
    }

    /// The arrow of the section whose title is block `ix` was clicked.
    fn fold_clicked(&mut self, ix: usize, cx: &mut Context<Self>) {
        let top = self.folds.block_of(self.list.logical_scroll_top().item_ix);
        self.toggle_section(ix);
        self.scroll_out_of_fold(top);
        self.cursor_out_of_fold(cx);
        cx.notify();
    }

    /// Block `top` was at the top: if it is hidden now, what hides it is.
    fn scroll_out_of_fold(&mut self, top: usize) {
        if let Some(title) = self.folds.hiding(top) {
            self.list.scroll_to(ListOffset {
                item_ix: self.folds.row_of(title),
                offset_in_item: px(0.),
            });
        }
    }

    /// Opens or closes the section whose title is block `ix`.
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
        self.up_left = px(0.);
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
        self.up_left = px(0.);
        if self.shown == 0 {
            self.pending_scroll = Some(PendingScroll::Offset(offset));
            return;
        }
        let (ix, count) = self.doc.read(|p| (p.block_ix_at(offset), p.block_count()));
        if ix < count {
            self.scroll_to_block(ix);
        }
    }

    pub fn set_found(&mut self, found: Option<Found>, cx: &mut Context<Self>) {
        if self.found.is_none() && found.is_none() {
            return;
        }
        self.found = found;
        cx.notify();
    }

    pub fn set_misspelled(&mut self, misspelled: Option<Misspelled>, cx: &mut Context<Self>) {
        if self.misspelled.is_none() && misspelled.is_none() {
            return;
        }
        self.misspelled = misspelled;
        cx.notify();
    }

    /// What is underlined, for the UI tests.
    #[doc(hidden)]
    pub fn misspelled(&self) -> Vec<Range<usize>> {
        let current = |m: &&Misspelled| m.version == self.doc.version();
        let all = self.misspelled.as_ref().filter(current);
        all.map_or(Vec::new(), |m| (m.within)(0..usize::MAX))
    }

    /// Scrolls byte `offset` of the source into view, if it is not; opens
    /// the sections it is in. The cursor stays.
    pub fn reveal_offset(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.catch_up();
        let block = self.doc.read(|p| p.block_ix_at(offset));
        while let Some(section) = self.folds.hiding(block) {
            self.toggle_section(section);
        }
        self.reveal_cursor(cx);
        self.reveal_at = Some(offset);
    }

    /// Marks the block at byte `offset` as the one read aloud, or none.
    pub fn set_spoken(&mut self, offset: Option<usize>, cx: &mut Context<Self>) {
        if self.spoken != offset {
            self.spoken = offset;
            cx.notify();
        }
    }

    /// The same as the reading goes on to `offset`: scrolls there if the
    /// block is not all on screen, unless the user has scrolled away from
    /// the one at `before`.
    pub fn follow_spoken(&mut self, before: Option<usize>, offset: usize, cx: &mut Context<Self>) {
        self.catch_up();
        let block = |offset| self.doc.read(|p| p.block_ix_at(offset));
        let screen = self.list.viewport_bounds();
        let bounds = |ix| {
            let shown = self.folds.is_shown(ix);
            let row = shown.then(|| self.folds.row_of(ix))?;
            self.list.bounds_for_item(row)
        };
        let (before, now) = (before.map(block), block(offset));
        let left = before.is_some_and(|ix| !bounds(ix).is_some_and(|b| b.intersects(&screen)));
        let all_shown =
            bounds(now).is_some_and(|b| b.top() >= screen.top() && b.bottom() <= screen.bottom());
        if !left && !all_shown {
            self.scroll_to_offset(offset);
        }
        self.set_spoken(Some(offset), cx);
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
            cx.emit(ViewEvent::Moved);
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
        self.up_left = px(0.);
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

    /// The selection as plain text (tabs between table cells), with what is
    /// folded in it.
    pub fn selected_text(&self) -> Option<String> {
        let (a, b) = self.ordered_selection()?;
        Some(self.parsed().text_between(a, b))
    }

    /// What to say of the selection ([`Parsed::spoken`]).
    pub fn spoken_selection(&self) -> Option<Vec<(usize, String)>> {
        let (a, b) = self.ordered_selection()?;
        let shown = |ix| self.folds.is_shown(ix);
        Some(self.parsed().spoken_between(a, b, shown))
    }

    /// What copying the selection gives: in Visual mode, its markdown.
    pub fn text_to_copy(&self) -> Option<String> {
        let Some(source) = self.cursor_source() else {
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
        // In Visual mode, the first click of several may have shown markup,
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

    /// Where the block just pressed with the right button starts in the
    /// source, once. `None`: on the selection, or beside the text.
    pub fn take_right_pressed(&mut self) -> Option<usize> {
        self.right_on_line = false;
        self.right_pressed.take()
    }

    /// The address of the link just pressed with the right button, once.
    pub fn take_right_link(&mut self) -> Option<String> {
        self.right_link.take()
    }

    /// The address, as written, of the image just pressed with the right
    /// button, or whose caption was, once.
    pub fn take_right_image(&mut self) -> Option<String> {
        self.right_image.take()
    }

    /// Where a block dropped at `at` (in the window) goes in the source: after
    /// the one there, and all of the list or quote that is in; before the
    /// first one from above its text. `None`: nothing is drawn.
    pub fn place_for_block(&self, at: Point<Pixels>) -> Option<usize> {
        let parsed = self.doc.parsed();
        let (mut ix, above) = self.block_near(at)?;
        // Nothing goes before front matter; the text of an image is below it.
        let below = matches!(
            parsed.block(ix)?.kind,
            BlockKind::FrontMatter { .. } | BlockKind::Image(_)
        );
        if above && ix == 0 && !below {
            return Some(0);
        }
        let nested = |ix| {
            let block = parsed.block(ix);
            block.is_some_and(|b| b.depth > 0 || b.quote > 0)
        };
        while nested(ix) && nested(ix + 1) {
            ix += 1;
        }
        Some(parsed.block(ix)?.range.end)
    }

    /// The bytes of the source that the selection is from.
    pub fn selected_source(&self) -> Option<Range<usize>> {
        let (a, b) = self.ordered_selection()?;
        let parsed = self.parsed();
        let start = parsed.source_of(a, mdi_markdown::Side::After)?;
        Some(start..parsed.source_of(b, mdi_markdown::Side::Before)?.max(start))
    }

    /// [`Self::right_mouse_down`] on the empty line `line`, before its row
    /// gets it.
    fn right_mouse_down_on_line(
        &mut self,
        gap: usize,
        line: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let selected = self.selected_source();
        if selected.is_some_and(|selected| selected.contains(&line.start)) {
            return;
        }
        self.right_on_line = true;
        self.right_pressed = Some(line.start);
        window.focus(&self.focus, cx);
        self.goal_x = None;
        self.go_to_line(gap, line, cx);
    }

    /// Before a menu the app may show: the cursor goes there, unless it is on
    /// the text selected.
    fn right_mouse_down(
        &mut self,
        caret: Caret,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.right_on_line {
            return;
        }
        window.focus(&self.focus, cx);
        let mut selection = self.ordered_selection().into_iter();
        let selected = selection.any(|(a, b)| a <= caret.pos && caret.pos <= b);
        let block = caret.pos.block;
        let at = self.parsed().block(block).map(|b| b.range.start);
        self.right_pressed = at.filter(|_| !selected);
        // On its markup shown at the cursor too, which has no link.
        let at = self
            .parsed()
            .source_of(caret.pos, mdi_markdown::Side::After);
        self.right_link = at.and_then(|at| self.doc.read(|p| p.link_at(p.text_pos_at(at)?)));
        // Its caption, or its markup; on the image, it told already.
        if self.right_image.is_none()
            && let Some(block) = self.parsed().block(block)
            && let BlockKind::Image(images) = &block.kind
            && let [image] = &images[..]
        {
            self.right_image = Some(image.src.to_string());
        }
        if self.caret().is_none() || selected {
            return;
        }
        let event = MouseDownEvent {
            click_count: 1,
            modifiers: Modifiers::none(),
            ..event.clone()
        };
        self.mouse_down(caret, &event, window, cx);
        self.dragging = false;
        self.show_markup();
    }

    /// The mouse is over this table cell, or no table: for the `+` buttons.
    fn mouse_over(&mut self, cell: Option<TextPos>, cx: &mut Context<Self>) {
        let cell = cell.map(|pos| TextPos { offset: 0, ..pos });
        if self.over != cell {
            self.over = cell;
            cx.notify();
        }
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
            cx.emit(ViewEvent::LinkClicked(url.to_string()));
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

    fn scroll_page(&mut self, down: bool) {
        let page = (self.list.viewport_bounds().size.height - px(LINE_SCROLL)).max(px(LINE_SCROLL));
        if down {
            self.up_left = px(0.);
            self.list.scroll_by(page);
        } else {
            // Two in a row: what is left of the first one too.
            self.up_left += page;
            self.scroll_up_left();
        }
    }

    /// Scrolls up by what is left, [`OVERDRAW`] at most in one frame: a row
    /// never drawn counts for nothing in the list's heights, so going
    /// further would skip all those there.
    fn scroll_up_left(&mut self) {
        let step = self.up_left.min(px(OVERDRAW));
        self.up_left -= step;
        self.list.scroll_by(-step);
    }

    fn scroll(&mut self, action: Scroll, cx: &mut Context<Self>) {
        if self.viewer.is_some() {
            return; // The document is behind it.
        }
        // Even if it cannot scroll: all of it is shown.
        self.went_to = None;
        if !matches!(action, Scroll::Page(false)) {
            self.up_left = px(0.);
        }
        match action {
            Scroll::Line(n) => self.list.scroll_by(px(LINE_SCROLL) * n),
            Scroll::Page(down) => self.scroll_page(down),
            Scroll::Top => self.list.scroll_to(ListOffset::default()),
            Scroll::Bottom => self.list.scroll_to_end(),
        }
        cx.notify();
    }
}

/// How far above and below the screen the list knows the height of its rows.
const OVERDRAW: f32 = 600.;

enum PendingScroll {
    Anchor(String),
    Offset(usize),
    /// [`MarkdownView::follow`]'s arguments.
    Follow(usize, bool),
}

#[derive(Clone, Copy)]
enum Scroll {
    Line(f32),
    /// Down, or up.
    Page(bool),
    Top,
    Bottom,
}

#[cfg(test)]
mod tests;
#[cfg(test)]
use tests::test_style;
