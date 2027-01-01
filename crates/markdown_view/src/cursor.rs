//! Visual mode's cursor: where it is drawn, and moving it with the keys. Its
//! place is the host's, in source bytes; here it is a [`TextPos`], as it
//! moves through the drawn text. Up, down and pages need to know where the
//! texts are on screen: from the last frame's rows ([`Rows`]), or after the
//! next one if they first have to scroll into view.

use std::{cell::RefCell, collections::BTreeMap, ops::Range, rc::Rc};

use gpui_kit::*;
use mdi_markdown::{Parsed, Reveal, Side, Undrawn, commands::TableEdit, selection::TextPos};

use crate::doc::Source;
use crate::{MarkdownView, ViewEvent, actions::*};

/// A drawn text. GPUI's [`TextLayout`] finds places as if the text were
/// aligned left; this moves them to where a centered one, or one aligned
/// right, is drawn.
#[derive(Clone)]
pub(crate) struct Drawn {
    pub(crate) layout: TextLayout,
    pub(crate) align: TextAlign,
    /// Its bytes, without the spaces typed at its end.
    pub(crate) len: usize,
}

impl Drawn {
    pub(crate) fn bounds(&self) -> Bounds<Pixels> {
        self.layout.bounds()
    }

    pub(crate) fn line_height(&self) -> Pixels {
        self.layout.line_height()
    }

    /// Where the row at height `y` starts.
    fn row_left(&self, y: Pixels) -> Pixels {
        let bounds = self.bounds();
        if self.align == TextAlign::Left {
            return bounds.left();
        }
        let past_end = point(bounds.right() + px(1.), y);
        let end = match self.layout.index_for_position(past_end) {
            Ok(ix) | Err(ix) => self.layout.position_for_index(ix),
        };
        let space = end.map_or(px(0.), |end| bounds.right() - end.x);
        match self.align {
            TextAlign::Center => bounds.left() + space / 2.,
            _ => bounds.left() + space,
        }
    }

    fn position_for_index(&self, ix: usize) -> Option<Point<Pixels>> {
        let at = self.layout.position_for_index(ix)?;
        let left = self.row_left(at.y + self.line_height() / 2.);
        Some(point(at.x + left - self.bounds().left(), at.y))
    }

    fn index_for_position(&self, at: Point<Pixels>) -> Result<usize, usize> {
        let left = self.row_left(at.y);
        self.layout
            .index_for_position(point(at.x - left + self.bounds().left(), at.y))
    }
}

/// The texts of the rows on screen, by block; only those prepainted, so
/// they know where they are.
pub(crate) type Rows = Rc<RefCell<BTreeMap<usize, Rc<Vec<Drawn>>>>>;

/// Where typing goes in the `hidden` markup of a
/// [`ViewEvent::CursorPlaced`]: on with the style of the text before, but
/// after what starts a line (`> `, an indent). `before`: the source byte
/// before it, if any.
pub fn cursor_in(hidden: Range<usize>, before: Option<u8>) -> usize {
    match before {
        Some(b'\n' | b'\r') => hidden.end,
        _ => hidden.start,
    }
}

/// A cursor in the drawn text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Caret {
    pub(crate) pos: TextPos,
    /// Where a long line wraps, its place is both the end of a row and the
    /// start of the next: the end.
    pub(crate) row_end: bool,
}

impl Caret {
    pub(crate) fn at(pos: TextPos) -> Self {
        Self {
            pos,
            row_end: false,
        }
    }

    /// Its top on screen.
    pub(crate) fn origin(&self, layout: &Drawn) -> Option<Point<Pixels>> {
        // Where a line wraps, GPUI gives the end of the row.
        let end = layout.position_for_index(self.pos.offset)?;
        let height = layout.line_height();
        let left = layout.row_left(end.y + height * 1.5);
        let below = point(left, end.y + height);
        let wraps = below.y < layout.bounds().bottom() - px(1.)
            && end.x > layout.row_left(end.y + height / 2.)
            && offset_at(layout, below + point(px(0.), px(1.))) == self.pos.offset;
        Some(if wraps && !self.row_end { below } else { end })
    }
}

/// The byte of the text closest to `at`: before or after the character
/// there, by its middle.
fn offset_at(layout: &Drawn, at: Point<Pixels>) -> usize {
    drawn_offset_at(layout, at).min(layout.len)
}

fn drawn_offset_at(layout: &Drawn, at: Point<Pixels>) -> usize {
    let ix = match layout.index_for_position(at) {
        Ok(ix) => ix,
        Err(closest) => return closest,
    };
    let x_of = |ix| {
        let place = layout.position_for_index(ix)?;
        // The start of a wrapped row: given as the end of the one before.
        let above = place.y + layout.line_height() <= at.y;
        Some(if above {
            layout.row_left(at.y)
        } else {
            place.x
        })
    };
    match (x_of(ix), x_of(ix + 1)) {
        (Some(start), Some(end)) if end - at.x < at.x - start => layout
            .index_for_position(point(end + px(0.01), at.y))
            .unwrap_or_else(|closest| closest),
        _ => ix,
    }
}

/// The caret in text `cell` of `block` closest to `at`, in the row at its
/// height.
fn caret_at(block: usize, cell: usize, layout: &Drawn, at: Point<Pixels>) -> Caret {
    let mut caret = Caret::at(TextPos::new(block, cell, offset_at(layout, at)));
    caret.row_end = caret.origin(layout).is_some_and(|o| o.y > at.y);
    caret
}

/// The caret closest to `at` in some texts (block, cell, layout): by height
/// first (the rows of a table), then sideways.
pub(crate) fn closest<'a>(
    texts: impl Iterator<Item = (usize, usize, &'a Drawn)>,
    at: Point<Pixels>,
) -> Option<Caret> {
    let away = |bounds: Bounds<Pixels>| {
        let y = (bounds.top() - at.y).max(at.y - bounds.bottom());
        let x = (bounds.left() - at.x).max(at.x - bounds.right());
        (y.max(px(0.)), x.max(px(0.)))
    };
    let (block, cell, layout) = texts.min_by(|(_, _, a), (_, _, b)| {
        let order = away(a.bounds()).partial_cmp(&away(b.bounds()));
        order.unwrap_or(std::cmp::Ordering::Equal)
    })?;
    Some(caret_at(block, cell, layout, at))
}

/// The texts of `rows`, one by one.
fn texts(rows: &BTreeMap<usize, Rc<Vec<Drawn>>>) -> impl Iterator<Item = (usize, usize, &Drawn)> {
    rows.iter().flat_map(|(block, layouts)| {
        let cells = layouts.iter().enumerate();
        cells.map(move |(cell, layout)| (*block, cell, layout))
    })
}

/// A side of the markup the cursor comes to.
#[derive(Clone, Copy, Debug)]
enum Outer {
    Start,
    End,
}

/// Block `ix` is a comment or a link definition, not drawn.
fn unseen(parsed: &Parsed, ix: usize) -> bool {
    parsed.block(ix).is_some_and(|b| b.block.is_unseen())
}

/// Whether the cursor can go to block `ix`. A selection (`extend`) goes over
/// what is not drawn: it does not show there.
fn reaches(folds: &crate::folds::Folds, parsed: &Parsed, extend: bool, ix: usize) -> bool {
    folds.is_shown(ix) && !(extend && unseen(parsed, ix))
}

/// The parse with the markup at the cursor shown.
pub(crate) struct Revealed {
    /// Of the parse it is made from.
    version: u64,
    what: Reveal,
    parsed: Rc<Parsed>,
}

impl Revealed {
    pub(crate) fn block(&self) -> usize {
        self.what.block
    }
}

impl MarkdownView {
    /// The parse drawn: with the markup at the cursor, if any.
    pub(crate) fn parsed(&self) -> Rc<Parsed> {
        match &self.revealed {
            Some(r) if r.version == self.doc.version() => r.parsed.clone(),
            _ => self.doc.parsed(),
        }
    }

    pub(crate) fn read<R>(&self, f: impl FnOnce(&Parsed) -> R) -> R {
        f(&self.parsed())
    }
}

/// Where a move goes.
#[derive(Debug)]
enum Place {
    Text(TextPos),
    /// An empty line, in this gap ([`MarkdownView::lines`]).
    Line(usize, Range<usize>),
}

/// The caret last placed here.
pub(crate) struct Placed {
    /// The source bytes it stands for: the host's cursor is one of them.
    hidden: Range<usize>,
    caret: Caret,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Motion {
    Char(bool),
    Word(bool),
    /// Up or down a row (`true`: down).
    Row(bool),
    Page(bool),
    /// The start or end (`true`) of the row.
    RowEdge(bool),
    /// The start or end (`true`) of the document.
    DocEdge(bool),
}

/// A move to finish once the rows it needs are laid out.
#[derive(Clone, Copy)]
pub(crate) enum Unfinished {
    Row {
        down: bool,
        extend: bool,
    },
    /// The document scrolled: to the text now at this place on screen.
    Page {
        at: Point<Pixels>,
        down: bool,
        extend: bool,
    },
}

/// Frames to wait for the cursor's row to show.
const TRIES: u8 = 3;

impl MarkdownView {
    /// Draws the cursor at byte `cursor` of the source (Visual mode); `None`:
    /// no cursor, read-only.
    pub fn set_cursor(&mut self, cursor: Option<usize>, cx: &mut Context<Self>) {
        if self.cursor.is_some() != cursor.is_some() {
            // The empty lines come or go.
            self.list.remeasure();
        }
        self.cursor_unmoved &= cursor.is_none_or(|at| at == 0);
        if self.cursor != cursor {
            self.cursor = cursor;
            cx.notify();
        }
        self.show_markup();
    }

    /// The source bytes of the text an input method is composing, to
    /// underline.
    pub fn set_composed(&mut self, range: Option<Range<usize>>, cx: &mut Context<Self>) {
        if self.composed != range {
            self.composed = range;
            cx.notify();
        }
    }

    /// The text being composed, if any.
    pub fn composed(&self) -> Option<Range<usize>> {
        self.composed.clone()
    }

    /// The cursor and the text it is in; `None` while the cursor is that of a
    /// newer text than the parse's.
    fn cursor_in_source(&self) -> Option<(usize, Source)> {
        let (cursor, source) = (self.cursor?, self.doc.source());
        let inside_char = source.byte(cursor).is_some_and(|b| b & 0xC0 == 0x80);
        (cursor <= source.len() && !inside_char).then_some((cursor, source))
    }

    /// Shows the markup the cursor touches, and hides what it left; also
    /// finds what the cursor is at. Not while something is selected or being
    /// selected: the text would move under the mouse.
    pub(crate) fn show_markup(&mut self) {
        let version = self.doc.version();
        let stale = |r: &Revealed| r.version != version;
        if self.revealed.as_ref().is_some_and(stale) {
            self.revealed = None;
        } else if self.dragging || self.has_selection() {
            return;
        }
        let Some((cursor, source)) = self.cursor_in_source() else {
            self.undrawn = Undrawn::None;
            if self.revealed.take().is_some() {
                self.text_changed();
            }
            return;
        };
        let old = self.revealed.as_ref().map(|r| &r.what);
        let (undrawn, new) = self.doc.read(|p| {
            let undrawn = p.undrawn_at(cursor, &*source);
            let new = match undrawn {
                Undrawn::Line { .. } => None,
                _ if self.cursor_unmoved
                    && p.block(0).is_some_and(|b| !b.properties().is_empty()) =>
                {
                    None
                }
                _ => p.reveal_at(cursor, &*source),
            };
            (undrawn, new)
        });
        if old != new.as_ref() {
            let blocks = [old, new.as_ref()].map(|r| r.map(|r| r.block));
            for block in blocks.into_iter().flatten() {
                self.rows.borrow_mut().remove(&block);
            }
            self.revealed = new.map(|what| Revealed {
                version,
                parsed: Rc::new(self.doc.read(|p| p.revealed(&what, &*source))),
                what,
            });
            self.text_changed();
        }
        // The end of code is drawn with its fences.
        self.undrawn = match &self.revealed {
            Some(r) => r.parsed.undrawn_at(cursor, &*source),
            None => undrawn,
        };
    }

    /// Places in the block with the cursor are not what they were.
    fn text_changed(&mut self) {
        self.placed = None;
        self.selection = None;
    }

    /// The parse drawn, for the places in it ([`Self::selection`]).
    pub fn drawn(&mut self) -> Rc<Parsed> {
        self.catch_up();
        self.parsed()
    }

    /// The text of the parse shown, if there is a cursor.
    pub(crate) fn cursor_source(&self) -> Option<Source> {
        let current = self.cursor.is_some() && self.shown == self.doc.version();
        current.then(|| self.doc.source())
    }

    /// The empty lines drawn in gap `gap`: above block `gap`, below the one
    /// before.
    fn lines(&self, gap: usize) -> Vec<Range<usize>> {
        let below = gap.checked_sub(1);
        match self.cursor_source() {
            Some(source)
                if below.is_none_or(|ix| {
                    self.folds.is_shown(ix) && !self.folds.is_folded_heading(ix)
                }) =>
            {
                self.doc
                    .read(|p| p.empty_lines(below, self.cursor, &*source))
            }
            _ => Vec::new(),
        }
    }

    /// The closest place that way from the text of block `from`, out of it;
    /// `None`: from the empty line the cursor is on.
    fn place_beside(&self, from: Option<usize>, forward: bool) -> Option<Place> {
        let folds = self.folds.clone();
        let shown = |ix| folds.is_shown(ix);
        let gap = match (from, self.undrawn) {
            (Some(_), _) => None,
            (None, Undrawn::Line { below }) => Some(below.map_or(0, |ix| ix + 1)),
            _ => return None,
        };
        if let Some(gap) = gap {
            let cursor = self.cursor?;
            let lines = self.lines(gap);
            let here = lines.iter().position(|l| l.end >= cursor)?;
            let next = if forward {
                Some(here + 1)
            } else {
                here.checked_sub(1)
            };
            if let Some(line) = next.and_then(|i| lines.get(i)) {
                return Some(Place::Line(gap, line.clone()));
            }
        }
        // The next text, and the gaps on the way to it.
        let (text, first) = self.read(|p| match (from, gap) {
            (Some(ix), _) => {
                let first = if forward { ix + 1 } else { ix };
                (p.next_block(ix, forward, shown), Some(first))
            }
            (None, Some(0)) if forward => (p.first_or_last(true, shown), Some(1)),
            (None, Some(gap)) if forward => (p.next_block(gap - 1, true, shown), Some(gap + 1)),
            (None, Some(gap)) => (p.next_block(gap, false, shown), gap.checked_sub(1)),
            (None, None) => (None, None),
        });
        let line = first.and_then(|first| {
            if forward {
                let end = text.map_or_else(|| self.read(|p| p.block_count()), |t| t.block);
                (first..=end).find_map(|gap| Some((gap, self.lines(gap).into_iter().next()?)))
            } else {
                let end = text.map_or(0, |t| t.block + 1);
                (end..=first)
                    .rev()
                    .find_map(|gap| Some((gap, self.lines(gap).pop()?)))
            }
        });
        match line {
            Some((gap, line)) => Some(Place::Line(gap, line)),
            None => text.map(Place::Text),
        }
    }

    /// Puts the cursor on the empty line `line` of gap `gap`.
    pub(crate) fn go_to_line(&mut self, gap: usize, line: Range<usize>, cx: &mut Context<Self>) {
        let at = line.end;
        self.cursor = Some(at);
        self.undrawn = Undrawn::Line {
            below: gap.checked_sub(1),
        };
        self.placed = None;
        self.selection = None;
        self.dragging = false;
        self.show_markup();
        self.went_to = None;
        self.reveal_at = None;
        self.up_left = px(0.);
        self.reveal = TRIES;
        cx.emit(ViewEvent::CursorPlaced(at..at));
        cx.notify();
    }

    /// Moves to the next empty line that way, or from one to the text next to
    /// it. False: the move is another one.
    fn move_by_line(&mut self, caret: Caret, motion: Motion, cx: &mut Context<Self>) -> bool {
        let on_line = matches!(self.undrawn, Undrawn::Line { .. });
        let place = match motion {
            Motion::Char(forward) | Motion::Word(forward) | Motion::Row(forward) if on_line => {
                self.place_beside(None, forward)
            }
            Motion::RowEdge(_) if on_line => None,
            Motion::Char(forward) | Motion::Word(forward) => {
                let folds = self.folds.clone();
                let word = matches!(motion, Motion::Word(_));
                let shown = |ix| folds.is_shown(ix);
                let to = self.read(|p| p.step(caret.pos, forward, word, shown));
                if to.is_some_and(|to| to.block == caret.pos.block) {
                    return false;
                }
                match self.place_beside(Some(caret.pos.block), forward) {
                    Some(line @ Place::Line(..)) => Some(line),
                    _ => return false,
                }
            }
            Motion::DocEdge(end) => {
                let gap = if end {
                    self.read(|p| p.block_count())
                } else {
                    0
                };
                let lines = self.lines(gap);
                let line = if end { lines.last() } else { lines.first() };
                match line {
                    Some(line) => Some(Place::Line(gap, line.clone())),
                    None => return false,
                }
            }
            _ => return false,
        };
        if !matches!(motion, Motion::Row(_)) {
            self.goal_x = None;
        }
        match (place, motion) {
            (Some(Place::Line(gap, line)), _) => self.go_to_line(gap, line, cx),
            (Some(Place::Text(pos)), Motion::Row(down)) => {
                let caret = self.row_of(pos, down);
                self.moved(caret, false, cx);
            }
            (Some(Place::Text(pos)), _) => self.moved(Caret::at(pos), false, cx),
            (None, _) => {}
        }
        true
    }

    /// The place in the first row (last, if not `down`) of the block of
    /// `pos`, at the x the moves started from.
    fn row_of(&mut self, pos: TextPos, down: bool) -> Caret {
        let left = self.painted_cursor.get().map(|b| b.left());
        let x = match (self.goal_x, left) {
            (Some(x), _) | (None, Some(x)) => x,
            _ => return Caret::at(pos),
        };
        self.goal_x = Some(x);
        let rows = self.rows.borrow();
        let row = rows.get(&pos.block).and_then(|layouts| {
            let half = layouts.first()?.line_height() / 2.;
            let bounds = layouts.iter().map(|l| l.bounds());
            let y = if down {
                bounds.map(|b| b.top()).reduce(Pixels::min)? + half
            } else {
                bounds.map(|b| b.bottom()).reduce(Pixels::max)? - half
            };
            let texts = layouts.iter().enumerate();
            closest(texts.map(|(cell, l)| (pos.block, cell, l)), point(x, y))
        });
        row.unwrap_or(Caret::at(pos))
    }

    /// Scrolls the cursor into view, if it is not: after an edit.
    pub fn reveal_cursor(&mut self, cx: &mut Context<Self>) {
        self.went_to = None;
        self.goal_x = None;
        self.reveal_at = None;
        self.up_left = px(0.);
        self.reveal = TRIES;
        cx.notify();
    }

    /// Where the cursor is on screen, if it is drawn (for an input method's
    /// pop-up).
    pub fn cursor_bounds(&self) -> Option<Bounds<Pixels>> {
        self.painted_cursor.get()
    }

    /// Whether what is typed goes in the text: there is a cursor, and no
    /// image over it.
    pub fn takes_text(&self) -> bool {
        self.cursor.is_some() && self.viewer.is_none()
    }

    /// Selects the text drawn for these source bytes, once the parse of
    /// their text is shown (after an edit of the host's).
    pub fn select(&mut self, range: Range<usize>, cx: &mut Context<Self>) {
        self.to_select = (!range.is_empty()).then_some(range);
        cx.notify();
    }

    /// The selection, in reading order, if it is not empty.
    pub fn selection(&mut self) -> Option<(TextPos, TextPos)> {
        self.catch_up();
        self.ordered_selection()
    }

    /// Unselects: the host deletes or replaces the selected text.
    pub fn unselect(&mut self, cx: &mut Context<Self>) {
        self.selection = None;
        self.to_select = None;
        self.show_markup();
        cx.notify();
    }

    /// What [`Self::select`] asked, now that the parse is current.
    pub(crate) fn select_asked(&mut self) {
        if let Some(range) = self.to_select.take() {
            self.selection = self.read(|p| {
                let place = |at| p.text_pos_at(at).unwrap_or_else(|| p.end_pos());
                Some((place(range.start), place(range.end)))
            });
        }
    }

    /// The end of the last text of `block`.
    fn end_of(&self, block: usize) -> Option<TextPos> {
        self.read(|p| {
            let cells = p.block(block)?.block.texts().count();
            Some(
                p.text_around(TextPos::new(block, cells.checked_sub(1)?, 0))
                    .1,
            )
        })
    }

    /// From a place with no text, the text to go to: the closest that way.
    fn text_beside(&self, motion: Motion) -> Option<TextPos> {
        let forward = match motion {
            Motion::Char(forward) | Motion::Word(forward) | Motion::Row(forward) => forward,
            _ => return None,
        };
        let folds = self.folds.clone();
        let shown = |ix| folds.is_shown(ix);
        match self.undrawn {
            Undrawn::Line { below: Some(ix) } if forward => {
                self.read(|p| p.next_block(ix, true, shown))
            }
            Undrawn::Line { below: None } if forward => self.read(|p| p.first_or_last(true, shown)),
            Undrawn::Line { below: Some(ix) } => self.end_of(ix),
            Undrawn::Spaces { block, lines, .. }
                if motion == Motion::Char(false) || (lines > 0 && motion == Motion::Row(false)) =>
            {
                self.end_of(block)
            }
            _ => None,
        }
    }

    fn is_unseen(&self, block: usize) -> bool {
        self.read(|p| unseen(p, block))
    }

    /// Where the cursor is drawn: in hidden markup or between two blocks,
    /// the closest place; the end if past the last block.
    pub(crate) fn caret(&self) -> Option<Caret> {
        let cursor = self.cursor?;
        // The end of the text above, or that the spaces are after.
        let above = match self.undrawn {
            Undrawn::Line { below } => below,
            Undrawn::Spaces { block, .. } => Some(block),
            Undrawn::None => None,
        };
        if let Some(end) = above.and_then(|block| self.end_of(block)) {
            return Some(Caret::at(end));
        }
        if let Some(Placed { hidden, caret }) = &self.placed
            && (hidden.start..=hidden.end).contains(&cursor)
        {
            return Some(*caret);
        }
        let pos = self.read(|p| p.text_pos_at(cursor).unwrap_or_else(|| p.end_pos()));
        Some(Caret::at(pos))
    }

    /// Something was folded: a cursor in it goes to the end of its title.
    pub(crate) fn cursor_out_of_fold(&mut self, cx: &mut Context<Self>) {
        let Some(caret) = self.caret() else {
            return;
        };
        // On an empty line below, not drawn, `caret` is the title's end.
        let line = match self.undrawn {
            Undrawn::Line { below, .. } => below.filter(|&ix| self.folds.is_folded_heading(ix)),
            _ => None,
        };
        let title = self.folds.hiding(caret.pos.block).or(line);
        if let Some(end) = title.and_then(|title| self.end_of(title)) {
            self.selection = None;
            self.put_cursor(Caret::at(end), cx);
        }
    }

    /// The cursor went into the section of a folded heading (typed below it,
    /// undone, moved in Source): opens it. Not at the end of a selection,
    /// which may go over one.
    pub(crate) fn unfold_for_cursor(&mut self) {
        if !self.doc.is_current() || self.has_selection() {
            return;
        }
        if let Undrawn::Line { below: Some(ix) } = self.undrawn
            && self.folds.is_folded_heading(ix)
        {
            self.toggle_section(ix);
        }
        while let Some(caret) = self.caret()
            && let Some(title) = self.folds.hiding(caret.pos.block)
            && self.folds.is_heading(title)
        {
            self.toggle_section(title);
        }
    }

    /// Puts the cursor there, and asks the host to do the same.
    pub(crate) fn put_cursor(&mut self, caret: Caret, cx: &mut Context<Self>) {
        self.put_cursor_at(caret, None, cx);
    }

    /// `outer`: the markup there is not gone past, if it shows. `End`: the
    /// cursor goes after what follows `caret` (moves back, and to the end of
    /// a row); `Start`: before what starts its text.
    fn put_cursor_at(&mut self, caret: Caret, outer: Option<Outer>, cx: &mut Context<Self>) {
        if self.cursor.is_none() {
            return;
        }
        let hidden = self.read(|p| {
            let start = p.source_of(caret.pos, Side::Before)?;
            Some(start..p.source_of(caret.pos, Side::After)?.max(start))
        });
        if let Some(mut hidden) = hidden {
            let edge = match outer {
                Some(Outer::End) => self.end_of_markup(caret.pos, &hidden),
                Some(Outer::Start) => self.start_of_markup(caret.pos, &hidden),
                None => None,
            };
            if let Some(at) = edge {
                hidden = at..at;
            }
            // Right away: another key may come before the host's answer.
            self.cursor = Some(hidden.start);
            self.undrawn = Undrawn::None;
            self.placed = Some(Placed {
                hidden: hidden.clone(),
                caret,
            });
            self.show_markup();
            cx.emit(ViewEvent::CursorPlaced(hidden));
            cx.notify();
        }
    }

    /// The start of the markup hidden before `pos`, the start of a text, on
    /// its line, if a cursor there shows it.
    fn start_of_markup(&self, pos: TextPos, hidden: &Range<usize>) -> Option<usize> {
        let source = self.cursor_source().filter(|_| pos.offset == 0)?;
        self.doc.read(|p| {
            let new = p.revealed(&p.reveal_at(hidden.end, &*source)?, &*source);
            let start = new.source_of(pos, Side::Before)?;
            // Not to a code block's first fence: another line.
            let on_line = start < hidden.end && !source.slice(start..hidden.end).contains('\n');
            on_line.then_some(start)
        })
    }

    /// The end of the markup hidden after `pos`, on its line, if a cursor
    /// there shows it. `hidden`: what the source map knows of it, which is
    /// nothing at the end of a text.
    fn end_of_markup(&self, pos: TextPos, hidden: &Range<usize>) -> Option<usize> {
        let source = self.cursor_source()?;
        let at_end = self.read(|p| {
            let text = p.block(pos.block)?.block.text(pos.cell)?;
            Some(pos.offset == text.text.len())
        })?;
        let near = if at_end { hidden.start } else { hidden.end };
        self.doc.read(|p| {
            let new = p.revealed(&p.reveal_at(near, &*source)?, &*source);
            let mut to = new.text_pos_at(near)?;
            if at_end {
                to.offset = new.block(to.block)?.block.text(to.cell)?.text.len();
            }
            let end = new.source_of(to, Side::Before)?;
            // Not to a code block's last fence: another line.
            let on_line = !source
                .slice(hidden.start..end.max(hidden.start))
                .contains('\n');
            (end > hidden.start && (at_end || end == near) && on_line).then_some(end)
        })
    }

    /// A `+` next to the table's cell at `pos` was clicked.
    pub(crate) fn table_clicked(
        &mut self,
        pos: TextPos,
        edit: TableEdit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        self.unselect(cx);
        self.goal_x = None;
        self.put_cursor(Caret::at(pos), cx);
        cx.emit(ViewEvent::TableEdited(edit));
    }

    /// The cursor goes to the moving end of the selection the mouse made:
    /// `caret`, or the end of the word there.
    pub(crate) fn cursor_to_selection(&mut self, caret: Caret, cx: &mut Context<Self>) {
        if let Some((_, head)) = self.selection {
            let same = head == caret.pos;
            self.put_cursor(if same { caret } else { Caret::at(head) }, cx);
        }
    }

    pub(crate) fn move_cursor(&mut self, motion: Motion, extend: bool, cx: &mut Context<Self>) {
        // An edit may not be drawn yet.
        self.catch_up();
        // An image covers the document.
        let Some(caret) = self.caret().filter(|_| self.viewer.is_none()) else {
            return;
        };
        self.unfinished = None;
        let selects = extend || self.has_selection();
        if !selects && self.move_by_line(caret, motion, cx) {
            return;
        }
        if self.undrawn != Undrawn::None {
            if let Some(to) = self.text_beside(motion) {
                return self.moved(Caret::at(to), extend, cx);
            }
            // On an empty line, nothing further that way.
            let line = matches!(self.undrawn, Undrawn::Line { .. });
            if line && !matches!(motion, Motion::Page(_) | Motion::DocEdge(_)) {
                return;
            }
        }
        if !matches!(motion, Motion::Row(_) | Motion::Page(_)) {
            self.goal_x = None;
        }
        let selected = self.ordered_selection().filter(|_| !extend);
        let folds = self.folds.clone();
        let parsed = self.parsed();
        let shown = |ix| reaches(&folds, &parsed, extend, ix);
        let step = |forward, word| parsed.step(caret.pos, forward, word, shown);
        let to = match (motion, selected) {
            // Out of the selection, by its side.
            (Motion::Char(false), Some((start, _))) => Some(start),
            (Motion::Char(true), Some((_, end))) => Some(end),
            (Motion::Char(forward), None) => step(forward, false),
            (Motion::Word(forward), _) => step(forward, true),
            (Motion::DocEdge(end), _) => {
                let to = parsed.first_or_last(!end, shown);
                to.map(|to| {
                    if end && extend {
                        self.over_last_fold(to)
                    } else {
                        to
                    }
                })
            }
            (Motion::RowEdge(end), _) => return self.go_to_row_edge(caret, end, extend, cx),
            (Motion::Row(down), _) => return self.go_to_next_row(down, extend, false, cx),
            (Motion::Page(down), _) => return self.go_to_next_page(caret, down, extend, cx),
        };
        let outer = match motion {
            _ if selected.is_some() => None,
            Motion::Char(false) | Motion::Word(false) | Motion::DocEdge(true) => Some(Outer::End),
            Motion::Char(true) | Motion::DocEdge(false) => Some(Outer::Start),
            _ => None,
        };
        self.moved_to(to.map_or(caret, Caret::at), extend, outer, cx);
    }

    /// The cursor goes to `caret`, which is scrolled into view.
    fn moved(&mut self, caret: Caret, extend: bool, cx: &mut Context<Self>) {
        self.moved_to(caret, extend, None, cx);
    }

    fn moved_to(
        &mut self,
        caret: Caret,
        extend: bool,
        outer: Option<Outer>,
        cx: &mut Context<Self>,
    ) {
        let from = self.caret().map_or(caret.pos, |c| c.pos);
        let anchor = match self.selection {
            _ if !extend => caret.pos,
            Some((anchor, head)) if head == from => anchor,
            _ => from,
        };
        self.selection = Some((anchor, caret.pos));
        self.up_left = px(0.);
        self.went_to = None;
        self.reveal_at = None;
        self.reveal = TRIES;
        self.put_cursor_at(caret, outer.filter(|_| !extend), cx);
        cx.notify();
    }

    fn layout_of(&self, pos: TextPos) -> Option<Drawn> {
        self.rows.borrow().get(&pos.block)?.get(pos.cell).cloned()
    }

    fn go_to_row_edge(&mut self, caret: Caret, end: bool, extend: bool, cx: &mut Context<Self>) {
        let pos = caret.pos;
        let to = self.layout_of(pos).and_then(|layout| {
            let y = caret.origin(&layout)?.y + layout.line_height() / 2.;
            let bounds = layout.bounds();
            let x = if end {
                bounds.right() + px(1.)
            } else {
                bounds.left()
            };
            Some(caret_at(pos.block, pos.cell, &layout, point(x, y)))
        });
        let outer = if end { Outer::End } else { Outer::Start };
        // Out of view: it comes back, for the next key.
        self.moved_to(to.unwrap_or(caret), extend, Some(outer), cx);
    }

    /// The caret a row further, at the x the moves started from; `None` if
    /// the rows on screen do not tell.
    fn next_row(&mut self, caret: Caret, down: bool) -> Option<Caret> {
        let layout = self.layout_of(caret.pos)?;
        let origin = caret.origin(&layout)?;
        let x = *self.goal_x.get_or_insert(origin.x);
        let (height, bounds) = (layout.line_height(), layout.bounds());
        let y = origin.y + height * if down { 1.5 } else { -0.5 };
        if (bounds.top()..bounds.bottom()).contains(&y) {
            let TextPos { block, cell, .. } = caret.pos;
            return Some(caret_at(block, cell, &layout, point(x, y)));
        }
        let rows = self.rows.borrow();
        // The next texts that way, all at the same height in a table's row;
        // then the closest one sideways.
        let key = |bounds: Bounds<Pixels>| {
            let away = if down {
                bounds.top() - origin.y
            } else {
                origin.y - bounds.top()
            };
            let aside = (bounds.left() - x).max(x - bounds.right()).max(px(0.));
            (away.round(), aside)
        };
        let (block, cell, layout) = texts(&rows)
            .filter(|(_, _, l)| match down {
                true => l.bounds().top() >= bounds.bottom() - px(1.),
                false => l.bounds().top() < bounds.top() - px(1.),
            })
            .min_by(|(_, _, a), (_, _, b)| {
                key(a.bounds())
                    .partial_cmp(&key(b.bounds()))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })?;
        let to = layout.bounds();
        let half = layout.line_height() / 2.;
        let y = if down {
            to.top() + half
        } else {
            to.bottom() - half
        };
        Some(caret_at(block, cell, layout, point(x, y)))
    }

    /// `laid_out`: what it needs was scrolled into view, if it could be.
    fn go_to_next_row(&mut self, down: bool, extend: bool, laid_out: bool, cx: &mut Context<Self>) {
        let Some(caret) = self.caret() else {
            return;
        };
        let to = self.next_row(caret, down);
        let leaves = match to {
            Some(to) => to.pos.block != caret.pos.block,
            None => self.layout_of(caret.pos).is_some(),
        };
        if leaves && !extend {
            match self.place_beside(Some(caret.pos.block), down) {
                Some(Place::Line(gap, line)) => return self.go_to_line(gap, line, cx),
                // It has no row until the cursor is there.
                Some(Place::Text(pos)) if self.is_unseen(pos.block) => {
                    let outer = if down { Outer::Start } else { Outer::End };
                    return self.moved_to(Caret::at(pos), false, Some(outer), cx);
                }
                _ => {}
            }
        }
        if let Some(to) = to {
            return self.moved(to, extend, cx);
        }
        let folds = self.folds.clone();
        let parsed = self.parsed();
        let shown = |ix| reaches(&folds, &parsed, extend, ix);
        // A block is laid out whole (a table too): the next row is in
        // another one.
        let next = parsed.next_block(caret.pos.block, down, shown);
        let on_screen = self.layout_of(caret.pos).is_some();
        match next {
            Some(next) if laid_out => self.moved(Caret::at(next), extend, cx),
            // No row that way: the start or the end of this one.
            None if on_screen || laid_out => {
                let (start, end) = parsed.text_around(caret.pos);
                let end = if extend {
                    self.over_last_fold(end)
                } else {
                    end
                };
                self.moved(Caret::at(if down { end } else { start }), extend, cx)
            }
            next => {
                let block = match next {
                    Some(next) if on_screen => next.block,
                    _ => caret.pos.block,
                };
                self.list.scroll_to_reveal_item(self.folds.row_of(block));
                self.unfinished = Some(Unfinished::Row { down, extend });
                cx.notify();
            }
        }
    }

    /// Where a selection to `end`, the end of the last block shown, goes: to
    /// that of the document if the block is a folded title.
    fn over_last_fold(&self, end: TextPos) -> TextPos {
        match self.folds.is_open(end.block) {
            Some(false) => self.parsed().end_pos(),
            _ => end,
        }
    }

    fn go_to_next_page(&mut self, caret: Caret, down: bool, extend: bool, cx: &mut Context<Self>) {
        let layout = self.layout_of(caret.pos);
        let Some((layout, origin)) = layout.and_then(|l| Some((l.clone(), caret.origin(&l)?)))
        else {
            // Out of view: it comes back first.
            return self.moved(caret, extend, cx);
        };
        let x = *self.goal_x.get_or_insert(origin.x);
        self.scroll_page(down);
        self.unfinished = Some(Unfinished::Page {
            at: point(x, origin.y + layout.line_height() / 2.),
            down,
            extend,
        });
        cx.notify();
    }

    /// The block whose row is at the height of `at`, else the one drawn
    /// closest, and whether `at` is above its text.
    pub(crate) fn block_near(&self, at: Point<Pixels>) -> Option<(usize, bool)> {
        let rows = self.rows.borrow();
        // An image's text is only below it: the row counts, not the text.
        let over = |ix: &usize| {
            let row = self.list.bounds_for_item(self.folds.row_of(*ix));
            row.is_some_and(|row| row.top() <= at.y && at.y < row.bottom())
        };
        let shown = rows.keys().copied().filter(|ix| self.folds.is_shown(*ix));
        let block = match shown.into_iter().find(over) {
            Some(block) => block,
            None => closest(texts(&rows), at)?.pos.block,
        };
        let text = rows.get(&block)?.first()?;
        Some((block, at.y < text.bounds().top()))
    }

    /// Whether [`Self::finish_move`] has something to do.
    pub(crate) fn is_moving(&self) -> bool {
        self.unfinished.is_some() || self.reveal > 0 || self.up_left > px(0.)
    }

    /// After a frame: finishes the move that waited for it, and scrolls the
    /// cursor into view.
    pub(crate) fn finish_move(&mut self, cx: &mut Context<Self>) {
        if self.up_left > px(0.) {
            self.scroll_up_left();
            return cx.notify();
        }
        match self.unfinished.take() {
            Some(Unfinished::Row { down, extend }) => {
                return self.go_to_next_row(down, extend, true, cx);
            }
            Some(Unfinished::Page { at, down, extend }) => {
                let from = self.caret();
                let folds = self.folds.clone();
                let to = closest(texts(&self.rows.borrow()), at);
                let further = |to: &Caret| {
                    from.is_none_or(|from| match down {
                        true => to.pos > from.pos,
                        false => to.pos < from.pos,
                    })
                };
                let to = to.filter(further).or_else(|| {
                    // It did not scroll: to the very end.
                    let parsed = self.parsed();
                    let shown = |ix| reaches(&folds, &parsed, extend, ix);
                    parsed.first_or_last(!down, shown).map(Caret::at)
                });
                if let Some(to) = to {
                    self.moved(to, extend, cx);
                }
                return;
            }
            None => {}
        }
        let caret = match self.reveal_at {
            Some(at) => self.read(|p| p.text_pos_at(at)).map(Caret::at),
            None => self.caret(),
        };
        let Some(caret) = caret.filter(|_| self.reveal > 0) else {
            self.reveal = 0;
            self.reveal_at = None;
            return;
        };
        let view = self.list.viewport_bounds();
        let placed = match self.undrawn {
            // It has no layout.
            Undrawn::Line { .. } if self.reveal_at.is_none() => {
                let painted = self.painted_cursor.get();
                painted.map(|b| (b.top(), b.size.height))
            }
            _ => self
                .layout_of(caret.pos)
                .and_then(|l| Some((caret.origin(&l)?.y, l.line_height()))),
        };
        if let Some((top, height)) = placed {
            self.reveal = 0;
            self.reveal_at = None;
            let above = view.top() - top;
            let below = top + height - view.bottom();
            if above > px(0.) {
                self.list.scroll_by(-above);
            } else if below > px(0.) {
                self.list.scroll_by(below);
            } else {
                return;
            }
        } else {
            let row = self.folds.row_of(caret.pos.block);
            match self.reveal {
                TRIES => self.list.scroll_to_reveal_item(row),
                _ => self.list.scroll_to(ListOffset {
                    item_ix: row,
                    offset_in_item: px(0.),
                }),
            }
            self.reveal -= 1;
        }
        cx.notify();
    }

    /// Listens to the actions that move the cursor.
    pub(crate) fn on_moves(el: Div, cx: &mut Context<Self>) -> Div {
        macro_rules! on {
            ($el:expr, $($motion:expr => $move:ident, $select:ident;)*) => {
                $el$(
                    .on_action(cx.listener(|this, _: &$move, _, cx| {
                        this.move_cursor($motion, false, cx)
                    }))
                    .on_action(cx.listener(|this, _: &$select, _, cx| {
                        this.move_cursor($motion, true, cx)
                    }))
                )*
            };
        }
        on!(el,
            Motion::Char(false) => MoveLeft, SelectLeft;
            Motion::Char(true) => MoveRight, SelectRight;
            Motion::Word(false) => MoveWordLeft, SelectWordLeft;
            Motion::Word(true) => MoveWordRight, SelectWordRight;
            Motion::Row(false) => MoveUp, SelectUp;
            Motion::Row(true) => MoveDown, SelectDown;
            Motion::Page(false) => MovePageUp, SelectPageUp;
            Motion::Page(true) => MovePageDown, SelectPageDown;
            Motion::RowEdge(false) => MoveToLineStart, SelectToLineStart;
            Motion::RowEdge(true) => MoveToLineEnd, SelectToLineEnd;
            Motion::DocEdge(false) => MoveToStart, SelectToStart;
            Motion::DocEdge(true) => MoveToEnd, SelectToEnd;
        )
    }
}
