//! Rendered markdown, read-only, virtualized: the document is parsed (off the
//! UI thread) into a flat list of blocks (`mdi_markdown::model`), and GPUI's
//! `list` lays out and paints only the blocks in view.
//!
//! After an edit, the old blocks stay on screen until the new parse is done.
//! The parse is still whole-document; incremental re-parse comes later.

use std::{ops::Range, rc::Rc};

use gpui_kit::component::{ActiveTheme as _, scroll::Scrollbar};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use mdi_markdown::model::{Align, Block, BlockKind, Inlines, ListMarker, Style, Table};

use crate::{MainArea, TabItem};

/// Max width of the text column, like a book page.
const COLUMN_WIDTH: f32 = 820.;
/// Indent per list or quote level.
const INDENT: f32 = 24.;

/// The preview of one tab: parsed blocks and the list's scroll state.
pub(crate) struct PreviewState {
    blocks: Rc<Vec<Block>>,
    list: ListState,
    /// The text changed since `blocks` were parsed.
    pub(crate) stale: bool,
    /// A parse is running; its result replaces `blocks`.
    pub(crate) parsing: Option<Task<()>>,
}

impl PreviewState {
    pub(crate) fn new() -> Self {
        Self {
            blocks: Rc::new(Vec::new()),
            list: ListState::new(0, ListAlignment::Top, px(600.)),
            stale: true,
            parsing: None,
        }
    }

    /// Shows newly parsed blocks, keeping the scroll position (by block index).
    pub(crate) fn set_blocks(&mut self, blocks: Vec<Block>) {
        let top = self.list.logical_scroll_top();
        let count = blocks.len();
        self.blocks = Rc::new(blocks);
        self.list.reset(count);
        if top != ListOffset::default() && top.item_ix < count {
            self.list.scroll_to(top);
        }
    }
}

/// Colors and fonts the blocks need, read once per frame.
struct Palette {
    muted_fg: Hsla,
    border: Hsla,
    code_bg: Hsla,
    link: Hsla,
    mono: SharedString,
}

pub(super) fn render(tab: &TabItem, cx: &mut Context<MainArea>) -> AnyElement {
    let theme = cx.theme();
    let palette = Rc::new(Palette {
        muted_fg: theme.muted_foreground,
        border: theme.border,
        code_bg: theme.muted,
        link: theme.link,
        mono: theme.mono_font_family.clone(),
    });
    let ui_font = theme.font_family.clone();
    let Some(preview) = tab.preview.as_ref() else {
        return div().into_any_element();
    };
    let blocks = preview.blocks.clone();
    let list_state = preview.list.clone();
    let count = blocks.len();
    let items = list(list_state.clone(), move |ix, _, _| {
        let block = &blocks[ix];
        div()
            .w_full()
            .flex()
            .justify_center()
            .px_8()
            .when(ix == 0, |d| d.pt_6())
            .when(ix + 1 == count, |d| d.pb_16())
            .child(
                div()
                    .w_full()
                    .max_w(px(COLUMN_WIDTH))
                    .child(block_element(block, &palette)),
            )
            .into_any_element()
    })
    .size_full();

    div()
        .relative()
        .size_full()
        .font_family(ui_font)
        .child(items)
        .child(
            div()
                .absolute()
                .inset_0()
                .child(Scrollbar::vertical(&list_state)),
        )
        .into_any_element()
}

fn block_element(block: &Block, p: &Palette) -> AnyElement {
    let body: AnyElement = match &block.kind {
        BlockKind::Heading(level) => {
            let d = div()
                .pt_4()
                .pb_2()
                .font_weight(FontWeight::BOLD)
                .child(styled(&block.inlines, p));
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
            .child(styled(&block.inlines, p))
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
                .child(div().flex_1().min_w_0().child(styled(&block.inlines, p)))
                .into_any_element()
        }
        BlockKind::CodeBlock { .. } | BlockKind::Html => div()
            .mb_3()
            .p_3()
            .rounded_md()
            .bg(p.code_bg)
            .font_family(p.mono.clone())
            .text_sm()
            .child(block.inlines.text.clone())
            .into_any_element(),
        BlockKind::Rule => div().my_4().h(px(1.)).bg(p.border).into_any_element(),
        BlockKind::Table(table) => table_element(table, p),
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

fn table_element(table: &Table, p: &Palette) -> AnyElement {
    let align = |col: usize| table.aligns.get(col).copied().unwrap_or(Align::None);
    div()
        .mb_3()
        .flex()
        .flex_col()
        .border_1()
        .border_color(p.border)
        .children(table.rows.iter().enumerate().map(|(row_ix, row)| {
            div()
                .flex()
                .when(row_ix > 0, |d| d.border_t_1().border_color(p.border))
                .when(row_ix == 0, |d| d.font_weight(FontWeight::BOLD))
                .children(row.iter().enumerate().map(|(col, cell)| {
                    let d = div()
                        .flex_1()
                        .min_w_0()
                        .px_2()
                        .py_1()
                        .when(col > 0, |d| d.border_l_1().border_color(p.border));
                    match align(col) {
                        Align::Center => d.text_center(),
                        Align::Right => d.text_right(),
                        Align::Left | Align::None => d,
                    }
                    .child(styled(cell, p))
                }))
        }))
        .into_any_element()
}

/// Text with its inline styles (bold, italic, code, links...).
fn styled(inlines: &Inlines, p: &Palette) -> StyledText {
    let highlights: Vec<(Range<usize>, HighlightStyle)> = inlines
        .spans
        .iter()
        .map(|span| (span.range.clone(), highlight(span.style, p)))
        .collect();
    StyledText::new(inlines.text.clone()).with_highlights(highlights)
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
