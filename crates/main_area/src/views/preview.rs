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
//! of each text is drawn as one more highlight. Links open on click (see
//! `MainArea::open_link`).

use std::{ops::Range, rc::Rc};

use gpui_kit::component::{ActiveTheme as _, scroll::Scrollbar};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use mdi_core::actions::{
    Copy as CopyText, PageDown, PageUp, ScrollDown, ScrollToBottom, ScrollToTop, ScrollUp,
    SelectAll,
};
use mdi_markdown::model::{Align, Block, BlockKind, Inlines, ListMarker, Style, Table};
use mdi_markdown::selection::{TextPos, selected_range};
use mdi_markdown::{Change, Parsed};

use crate::{MainArea, PREVIEW_CONTEXT, TabItem};

/// Max width of the text column, like a book page.
const COLUMN_WIDTH: f32 = 820.;
/// Indent per list or quote level.
const INDENT: f32 = 24.;

/// Above this many bytes, a re-parse runs off the UI thread.
const MAX_SYNC_WINDOW: usize = 256 * 1024;
/// Scroll step of the arrow keys.
const LINE_SCROLL: f32 = 40.;

/// The preview of one tab: parsed blocks and the list's scroll state.
pub(crate) struct PreviewState {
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
    /// A heading to scroll to once the first parse is done (a link from
    /// another file to `this.md#anchor`).
    pending_anchor: Option<String>,
}

impl PreviewState {
    pub(crate) fn new() -> Self {
        Self {
            parsed: Rc::default(),
            ready: false,
            list: ListState::new(0, ListAlignment::Top, px(600.)),
            change: Change::NONE,
            parsing: None,
            selection: None,
            dragging: false,
            pending_anchor: None,
        }
    }

    pub(crate) fn note_edit(&mut self, start: usize, new_end: usize, len: usize) {
        self.change.note(start, new_end, len);
        // Positions are in the old blocks.
        self.selection = None;
        self.dragging = false;
    }

    /// The blocks are out of date and no parse is running.
    pub(crate) fn needs_update(&self) -> bool {
        self.parsing.is_none() && (!self.ready || !self.change.is_none())
    }

    /// A first parse is done: [`Self::reparse`] can work.
    pub(crate) fn is_ready(&self) -> bool {
        self.ready
    }

    /// Re-parses around the edits; `false` if the whole text must be
    /// parsed instead (then call [`Self::start_full_parse`]).
    pub(crate) fn reparse(&mut self, text: &str) -> bool {
        if !self.ready {
            return false;
        }
        let change = std::mem::replace(&mut self.change, Change::NONE);
        match Rc::make_mut(&mut self.parsed).reparse(text, change, MAX_SYNC_WINDOW) {
            Some(splice) => {
                self.list.splice(splice.old, splice.new_count);
                true
            }
            None => false,
        }
    }

    /// Edits from now on are relative to the text handed to `task`.
    pub(crate) fn start_full_parse(&mut self, task: Task<()>) {
        self.change = Change::NONE;
        self.parsing = Some(task);
    }

    /// Shows a whole-text parse, keeping the scroll position (by block index).
    pub(crate) fn finish_full_parse(&mut self, parsed: Parsed) {
        let top = self.list.logical_scroll_top();
        let count = parsed.blocks.len();
        self.parsed = Rc::new(parsed);
        self.ready = true;
        self.parsing = None;
        self.list.reset(count);
        if top != ListOffset::default() && top.item_ix < count {
            self.list.scroll_to(top);
        }
        if let Some(anchor) = self.pending_anchor.take() {
            self.scroll_to_anchor(&anchor);
        }
    }

    /// Scrolls to the heading `#anchor` points to; `false` if none.
    pub(crate) fn scroll_to_anchor(&mut self, anchor: &str) -> bool {
        if !self.ready {
            self.pending_anchor = Some(anchor.to_string());
            return true;
        }
        let Some(ix) = self.parsed.find_anchor(anchor) else {
            return false;
        };
        self.list.scroll_to(ListOffset {
            item_ix: ix,
            offset_in_item: px(0.),
        });
        true
    }

    /// The selection in reading order, if it is not empty.
    fn ordered_selection(&self) -> Option<(TextPos, TextPos)> {
        let (a, b) = self.selection?;
        (a != b).then(|| if a <= b { (a, b) } else { (b, a) })
    }

    pub(crate) fn has_selection(&self) -> bool {
        self.ordered_selection().is_some()
    }

    pub(crate) fn selected_text(&self) -> Option<String> {
        let (a, b) = self.ordered_selection()?;
        Some(self.parsed.text_between(a, b))
    }

    pub(crate) fn mouse_down(&mut self, pos: TextPos, clicks: usize, extend: bool) {
        self.dragging = true;
        self.selection = Some(match (clicks, self.selection) {
            (1, Some((anchor, _))) if extend => (anchor, pos),
            (1, _) => (pos, pos),
            (2, _) => self.parsed.word_at(pos),
            _ => self.parsed.text_around(pos),
        });
    }

    /// Mouse moved over the text; `false` if nothing changed.
    pub(crate) fn mouse_drag(&mut self, pos: TextPos, pressed: bool) -> bool {
        if !pressed {
            self.dragging = false;
        }
        match self.selection.as_mut() {
            Some((_, head)) if self.dragging && *head != pos => {
                *head = pos;
                true
            }
            _ => false,
        }
    }

    pub(crate) fn mouse_up(&mut self) {
        self.dragging = false;
    }

    pub(crate) fn select_all(&mut self) {
        self.selection = Some((TextPos::default(), self.parsed.end_pos()));
    }

    pub(crate) fn scroll(&mut self, action: Scroll) {
        let page = (self.list.viewport_bounds().size.height - px(LINE_SCROLL)).max(px(LINE_SCROLL));
        match action {
            Scroll::Line(n) => self.list.scroll_by(px(LINE_SCROLL) * n),
            Scroll::Page(n) => self.list.scroll_by(page * n),
            Scroll::Top => self.list.scroll_to(ListOffset::default()),
            Scroll::Bottom => self.list.scroll_to_end(),
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Scroll {
    Line(f32),
    Page(f32),
    Top,
    Bottom,
}

/// Colors and fonts the blocks need, read once per frame.
struct Palette {
    muted_fg: Hsla,
    border: Hsla,
    code_bg: Hsla,
    link: Hsla,
    selection: Hsla,
    mono: SharedString,
}

pub(super) fn render(tab: &TabItem, focus: &FocusHandle, cx: &mut Context<MainArea>) -> AnyElement {
    let theme = cx.theme();
    let palette = Rc::new(Palette {
        muted_fg: theme.muted_foreground,
        border: theme.border,
        code_bg: theme.muted,
        link: theme.link,
        selection: theme.selection,
        mono: theme.mono_font_family.clone(),
    });
    let ui_font = theme.font_family.clone();
    let Some(preview) = tab.preview.as_ref() else {
        return div().into_any_element();
    };
    let parsed = preview.parsed.clone();
    let list_state = preview.list.clone();
    let selection = preview.ordered_selection();
    let this = cx.entity().downgrade();
    let count = parsed.blocks.len();
    let items = list(list_state.clone(), move |ix, _, _| {
        let block = &parsed.blocks[ix];
        let mut texts = Texts {
            p: &palette,
            this: &this,
            block: ix,
            cell: 0,
            selection,
            layouts: Vec::new(),
        };
        let body = block_element(block, &mut texts);
        let layouts = Rc::new(texts.layouts);
        div()
            .id(ix)
            .w_full()
            .flex()
            .justify_center()
            .px_8()
            .when(ix == 0, |d| d.pt_6())
            .when(ix + 1 == count, |d| d.pb_16())
            .cursor(CursorStyle::IBeam)
            .on_mouse_down(MouseButton::Left, {
                let (this, layouts) = (this.clone(), layouts.clone());
                move |event, window, cx| {
                    let pos = hit(ix, &layouts, event.position);
                    this.update(cx, |this, cx| {
                        this.preview_mouse_down(pos, event, window, cx)
                    })
                    .ok();
                }
            })
            .on_mouse_move({
                let this = this.clone();
                move |event, _, cx| {
                    let pressed = event.pressed_button == Some(MouseButton::Left);
                    let pos = hit(ix, &layouts, event.position);
                    this.update(cx, |this, cx| this.preview_mouse_drag(pos, pressed, cx))
                        .ok();
                }
            })
            .child(div().w_full().max_w(px(COLUMN_WIDTH)).child(body))
            .into_any_element()
    })
    .size_full();

    div()
        .relative()
        .size_full()
        .track_focus(focus)
        .key_context(PREVIEW_CONTEXT)
        .font_family(ui_font)
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| this.preview_mouse_up(cx)),
        )
        .on_action(cx.listener(|this, _: &CopyText, _, cx| this.preview_copy(cx)))
        .on_action(
            cx.listener(|this, _: &SelectAll, _, cx| {
                this.with_preview(cx, PreviewState::select_all)
            }),
        )
        .on_action(scroll::<ScrollUp>(Scroll::Line(-1.), cx))
        .on_action(scroll::<ScrollDown>(Scroll::Line(1.), cx))
        .on_action(scroll::<PageUp>(Scroll::Page(-1.), cx))
        .on_action(scroll::<PageDown>(Scroll::Page(1.), cx))
        .on_action(scroll::<ScrollToTop>(Scroll::Top, cx))
        .on_action(scroll::<ScrollToBottom>(Scroll::Bottom, cx))
        .child(items)
        .child(
            div()
                .absolute()
                .inset_0()
                .child(Scrollbar::vertical(&list_state)),
        )
        .into_any_element()
}

/// The action listener for one scroll action.
fn scroll<A: Action>(
    scroll: Scroll,
    cx: &mut Context<MainArea>,
) -> impl Fn(&A, &mut Window, &mut App) + 'static {
    cx.listener(move |this, _: &A, _, cx| this.with_preview(cx, |p| p.scroll(scroll)))
}

/// Which place of block `block` a mouse position points to: the closest
/// text of the row (`layouts`, one per cell), and the closest byte in it.
fn hit(block: usize, layouts: &[TextLayout], position: Point<Pixels>) -> TextPos {
    let distance = |bounds: Bounds<Pixels>| {
        let dx = (bounds.left() - position.x)
            .max(position.x - bounds.right())
            .max(px(0.));
        let dy = (bounds.top() - position.y)
            .max(position.y - bounds.bottom())
            .max(px(0.));
        // Rows of a table first, then the column.
        (dy, dx)
    };
    let closest = layouts.iter().enumerate().min_by(|(_, a), (_, b)| {
        distance(a.bounds())
            .partial_cmp(&distance(b.bounds()))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    match closest {
        Some((cell, layout)) => {
            let offset = layout
                .index_for_position(position)
                .unwrap_or_else(|closest| closest);
            TextPos::new(block, cell, offset)
        }
        None => TextPos::new(block, 0, 0),
    }
}

/// Builds the texts of one block, in the order of `Block::texts()`, and
/// keeps their layouts for [`hit`].
struct Texts<'a> {
    p: &'a Palette,
    this: &'a WeakEntity<MainArea>,
    block: usize,
    /// Index of the next text.
    cell: usize,
    selection: Option<(TextPos, TextPos)>,
    layouts: Vec<TextLayout>,
}

impl Texts<'_> {
    /// Text with its inline styles (bold, italic, code, links...), the
    /// selection, and clickable links.
    fn styled(&mut self, inlines: &Inlines) -> AnyElement {
        let p = self.p;
        let spans: Vec<(Range<usize>, HighlightStyle)> = inlines
            .spans
            .iter()
            .map(|span| (span.range.clone(), highlight(span.style, p)))
            .collect();
        let selected = self.selection.map_or(0..0, |(a, b)| {
            selected_range(a, b, self.block, self.cell, inlines.text.len())
        });
        let selected_style = HighlightStyle {
            background_color: Some(p.selection),
            ..Default::default()
        };
        let highlights = with_selection(spans, selected, selected_style, |mut s| {
            s.background_color = Some(p.selection);
            s
        });
        self.cell += 1;
        let text = StyledText::new(inlines.text.clone()).with_highlights(highlights);
        self.layouts.push(text.layout().clone());
        if inlines.links.is_empty() {
            return text.into_any_element();
        }
        let urls: Rc<[String]> = inlines.links.iter().map(|l| l.url.clone()).collect();
        let ranges = inlines.links.iter().map(|l| l.range.clone()).collect();
        let this = self.this.clone();
        InteractiveText::new(self.cell - 1, text)
            .on_click(ranges, move |ix, window, cx| {
                this.update(cx, |this, cx| {
                    this.preview_link_clicked(&urls[ix], window, cx)
                })
                .ok();
            })
            .into_any_element()
    }
}

/// Adds the selected range `sel` to sorted, non-overlapping highlights:
/// the parts of spans inside it get `merge`d, the gaps get `plain`.
fn with_selection<T: Copy>(
    spans: Vec<(Range<usize>, T)>,
    sel: Range<usize>,
    plain: T,
    merge: impl Fn(T) -> T,
) -> Vec<(Range<usize>, T)> {
    if sel.is_empty() {
        return spans;
    }
    let mut out = Vec::with_capacity(spans.len() + 3);
    // Start of the selected part not covered yet.
    let mut cursor = sel.start;
    for (range, style) in spans {
        let gap_end = range.start.min(sel.end);
        if cursor < gap_end {
            out.push((cursor..gap_end, plain));
        }
        let (start, end) = (range.start.max(sel.start), range.end.min(sel.end));
        if start < end {
            if range.start < start {
                out.push((range.start..start, style));
            }
            out.push((start..end, merge(style)));
            if end < range.end {
                out.push((end..range.end, style));
            }
        } else {
            out.push((range.clone(), style));
        }
        cursor = cursor.max(range.end.min(sel.end));
    }
    if cursor < sel.end {
        out.push((cursor..sel.end, plain));
    }
    out
}

fn block_element(block: &Block, t: &mut Texts) -> AnyElement {
    let p = t.p;
    let body: AnyElement = match &block.kind {
        BlockKind::Heading(level) => {
            let d = div()
                .pt_4()
                .pb_2()
                .font_weight(FontWeight::BOLD)
                .child(t.styled(&block.inlines));
            match level {
                1 => d.text_3xl().border_b_1().border_color(p.border).mb_2(),
                2 => d.text_2xl().border_b_1().border_color(p.border).mb_2(),
                3 => d.text_xl(),
                4 => d.text_lg(),
                _ => d.text_base(),
            }
            .into_any_element()
        }
        BlockKind::Paragraph => div()
            .pb_3()
            .child(t.styled(&block.inlines))
            .into_any_element(),
        BlockKind::ListItem(marker) => {
            let marker = match marker {
                ListMarker::Bullet => "•".to_string(),
                ListMarker::Number(n) => format!("{n}."),
                ListMarker::Task(true) => "☑".to_string(),
                ListMarker::Task(false) => "☐".to_string(),
            };
            div()
                .flex()
                .pb_1()
                .child(
                    div()
                        .flex_none()
                        .w(px(INDENT))
                        .text_color(p.muted_fg)
                        .child(marker),
                )
                .child(div().flex_1().min_w_0().child(t.styled(&block.inlines)))
                .into_any_element()
        }
        BlockKind::CodeBlock { .. } | BlockKind::Html => div()
            .mb_3()
            .p_3()
            .rounded_md()
            .bg(p.code_bg)
            .font_family(p.mono.clone())
            .text_sm()
            .child(t.styled(&block.inlines))
            .into_any_element(),
        BlockKind::Rule => div().my_4().h(px(1.)).bg(p.border).into_any_element(),
        BlockKind::Table(table) => table_element(table, t),
    };

    // Lists: the item's marker sits in the parent level's indent column.
    let levels = match block.kind {
        BlockKind::ListItem(_) => block.depth.saturating_sub(1),
        _ => block.depth,
    };
    let mut el = div().pl(px(INDENT * levels as f32)).child(body);
    for _ in 0..block.quote {
        el = div()
            .border_l_2()
            .border_color(p.border)
            .pl_3()
            .text_color(p.muted_fg)
            .child(el);
    }
    el.into_any_element()
}

fn table_element(table: &Table, t: &mut Texts) -> AnyElement {
    let p = t.p;
    let align = |col: usize| table.aligns.get(col).copied().unwrap_or(Align::None);
    let mut rows = Vec::with_capacity(table.rows.len());
    for (row_ix, row) in table.rows.iter().enumerate() {
        let mut cells = Vec::with_capacity(row.len());
        for (col, cell) in row.iter().enumerate() {
            let d = div()
                .flex_1()
                .min_w_0()
                .px_2()
                .py_1()
                .when(col > 0, |d| d.border_l_1().border_color(p.border));
            let d = match align(col) {
                Align::Center => d.text_center(),
                Align::Right => d.text_right(),
                Align::Left | Align::None => d,
            };
            cells.push(d.child(t.styled(cell)));
        }
        rows.push(
            div()
                .flex()
                .when(row_ix > 0, |d| d.border_t_1().border_color(p.border))
                .when(row_ix == 0, |d| d.font_weight(FontWeight::BOLD))
                .children(cells),
        );
    }
    div()
        .mb_3()
        .flex()
        .flex_col()
        .border_1()
        .border_color(p.border)
        .children(rows)
        .into_any_element()
}

fn highlight(style: Style, p: &Palette) -> HighlightStyle {
    let mut h = HighlightStyle::default();
    if style.has(Style::BOLD) {
        h.font_weight = Some(FontWeight::BOLD);
    }
    if style.has(Style::ITALIC) {
        h.font_style = Some(FontStyle::Italic);
    }
    if style.has(Style::STRIKE) {
        h.strikethrough = Some(StrikethroughStyle {
            thickness: px(1.),
            color: None,
        });
    }
    if style.has(Style::CODE) {
        h.background_color = Some(p.code_bg);
    }
    if style.has(Style::LINK) {
        h.color = Some(p.link);
        h.underline = Some(UnderlineStyle {
            thickness: px(1.),
            color: Some(p.link),
            wavy: false,
        });
    }
    h
}

#[cfg(test)]
mod tests {
    use super::with_selection;

    #[test]
    fn selection_splits_spans_and_fills_gaps() {
        // Spans styled 1 and 2; selected parts get +10, gaps get 0.
        let spans = vec![(2..4, 1), (6..9, 2)];
        let got = with_selection(spans.clone(), 3..8, 0, |s| s + 10);
        assert_eq!(
            got,
            vec![(2..3, 1), (3..4, 11), (4..6, 0), (6..8, 12), (8..9, 2)]
        );
        assert_eq!(with_selection(spans.clone(), 5..5, 0, |s| s + 10), spans);
        assert_eq!(
            with_selection(spans, 0..12, 0, |s| s + 10),
            vec![(0..2, 0), (2..4, 11), (4..6, 0), (6..9, 12), (9..12, 0)]
        );
        assert_eq!(with_selection(vec![], 1..3, 0, |s| s), vec![(1..3, 0)]);
    }
}
