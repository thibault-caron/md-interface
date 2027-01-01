//! Builds the elements: one list row per block, styled texts with the
//! selection and clickable links, and mouse handling per row.

use std::{cell::Cell, collections::VecDeque, ops::Range, rc::Rc};

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, scroll::Scrollbar};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use mdi_markdown::model::{
    AlertKind, Align, Block, BlockKind, Image, Inlines, ListMarker, Property, PropertyKind, Style,
    Table,
};
use mdi_markdown::selection::{TextPos, selected_range};
use mdi_markdown::{Side, Undrawn, commands::TableEdit};

use crate::actions::{
    Copy as CopyText, PageDown, PageUp, ScrollDown, ScrollToBottom, ScrollToTop, ScrollUp,
    SelectAll,
};
use crate::cursor::{Caret, Drawn, closest};
use crate::images::{self, Shown};
use crate::line_numbers::LineNumbers;
use crate::{EDIT_KEY_CONTEXT, Found, KEY_CONTEXT, MarkdownView, Misspelled, Scroll, ViewStyle};

/// Max width of the text column, like a book page, in sizes of the text
/// ([`ViewStyle::font_size`]): as many words a line at any size. 820 px at
/// 17 px.
pub(crate) const COLUMN_WIDTH: f32 = 820. / 17.;
/// Left and right of the text in a narrow window; a wide one has larger
/// margins, around the column.
pub(crate) const PADDING: f32 = 16.;
const CURSOR_WIDTH: f32 = 2.;
/// Indent per list or quote level, in sizes of the text.
pub(crate) const INDENT: f32 = 24. / 17.;

/// Of a heading's arrow: fits in `PADDING`, and beside the line numbers.
const ARROW_WIDTH: f32 = 14.;
const HEADING_GROUP: &str = "heading";

impl Render for MarkdownView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.catch_up();
        self.unfold_for_cursor();
        images::begin_render(&self.images, cx);
        let style = self.style.clone();
        let parsed = self.parsed();
        let list_state = self.list.clone();
        let selection = self.ordered_selection();
        let undrawn = self.undrawn;
        let with_cursor = self.cursor.is_some();
        let composed = self.composed.as_ref().and_then(|range| {
            Some((
                parsed.text_pos_at(range.start)?,
                parsed.text_pos_at(range.end)?,
            ))
        });
        let painted = self.painted_cursor.clone();
        painted.set(None);
        // On an empty line, that is drawn for it.
        let on_line = matches!(undrawn, Undrawn::Line { .. });
        let cursor = self.caret().filter(|_| !on_line);
        let numbers = style.line_numbers.then(|| {
            let source = self.doc.source();
            Rc::new(LineNumbers::new(parsed.clone(), source, &style))
        });
        let margin = numbers.as_ref().map(|n| n.margin);
        // Visual mode's empty lines, read from the text for the rows drawn.
        let lines = {
            let (parsed, source, at) = (parsed.clone(), self.cursor_source(), self.cursor);
            let (style, painted, this) = (style.clone(), painted.clone(), cx.entity().downgrade());
            let numbers = numbers.clone();
            move |gap: usize| {
                let source = source.as_ref()?;
                let lines = parsed.empty_lines(gap.checked_sub(1), at, &**source);
                let at = at.filter(|_| on_line);
                (!lines.is_empty()).then(|| {
                    empty_lines(
                        gap,
                        lines,
                        at,
                        style.cursor,
                        &painted,
                        &this,
                        numbers.as_ref(),
                    )
                })
            }
        };
        // Its places are those of the text shown.
        let over = self.over.filter(|_| self.cursor_source().is_some());
        let spoken = self.spoken.map(|at| parsed.block_ix_at(at));
        let version = self.doc.version();
        let found = self.found.clone().filter(|found| found.version == version);
        let misspelled = self.misspelled.clone().filter(|m| m.version == version);
        let no_block = (self.folds.rows() == 0).then(|| lines(0)).flatten();
        self.rows.borrow_mut().clear();
        let rows = self.rows.clone();
        let this = cx.entity().downgrade();
        let folds = self.folds.clone();
        let count = folds.rows();
        let images = self.images.clone();
        let items = list(list_state.clone(), move |row, window, cx| {
            // The list has `count` rows, one per block shown.
            let ix = folds.block_of(row);
            let block = parsed.block(ix).expect("row past the last block");
            let shown = match &block.kind {
                BlockKind::Image(list) => {
                    let mut images = images.borrow_mut();
                    let scale = window.scale_factor();
                    let column = (style.font_size * COLUMN_WIDTH).as_f32();
                    list.iter()
                        .map(|i| images.get(i, ix, column, scale, cx))
                        .collect()
                }
                _ => Vec::new(),
            };
            let mut texts = Texts {
                p: &style,
                this: &this,
                block: ix,
                cell: 0,
                selection,
                layouts: Vec::new(),
                align: TextAlign::Left,
                tail: match undrawn {
                    Undrawn::Spaces {
                        block,
                        lines,
                        count,
                    } if block == ix => (lines, count),
                    _ => (0, 0),
                },
                images: shown,
                with_cursor,
                over: over.filter(|o| o.block == ix).map(|o| o.cell),
                composed,
                section: folds.is_open(ix).filter(|_| !folds.is_heading(ix)),
                found: found
                    .as_ref()
                    .map_or(Vec::new(), |f| found_in(&block.range, f)),
                misspelled: misspelled
                    .as_ref()
                    .map_or(Vec::new(), |m| misspelled_in(&block.range, m)),
            };
            let body = block_element(&block, &mut texts);
            let layouts = Rc::new(texts.layouts);
            let row_layouts = layouts.clone();
            let cursor = cursor.filter(|c| c.pos.block == ix).map(|mut c| {
                if let Undrawn::Spaces { lines, count, .. } = undrawn {
                    c.pos.offset += lines + count;
                }
                cursor_element(c, layouts.clone(), style.cursor, painted.clone())
            });
            let numbers = numbers
                .as_ref()
                .and_then(|n| n.of_block(ix, &block, layouts.clone()));
            let arrow = match block.kind {
                BlockKind::Heading(level) if folds.is_heading(ix) => {
                    let open = folds.is_open(ix) == Some(true);
                    Some(fold_arrow(ix, level, open, &style, this.clone()))
                }
                _ => None,
            };
            let above = (row == 0).then(|| lines(0)).flatten();
            let below = (!folds.is_folded_heading(ix))
                .then(|| lines(ix + 1))
                .flatten();
            div()
                .id(ix)
                .when(arrow.is_some(), |d| d.group(HEADING_GROUP))
                .w_full()
                .flex()
                .justify_center()
                .px(px(PADDING))
                .when(row == 0, |d| d.pt_6())
                .when(row + 1 == count, |d| d.pb_16())
                .cursor(CursorStyle::IBeam)
                .on_mouse_down(MouseButton::Left, {
                    let (this, layouts) = (this.clone(), layouts.clone());
                    let is_title = folds.is_open(ix).is_some() && !folds.is_heading(ix);
                    move |event: &MouseDownEvent, window, cx| {
                        let pos = hit(ix, &layouts, event.position);
                        let mut event = event.clone();
                        if is_title {
                            // Each click folds: a second one selects no word.
                            event.click_count = 1;
                        }
                        this.update(cx, |this, cx| this.mouse_down(pos, &event, window, cx))
                            .ok();
                    }
                })
                .on_mouse_down(MouseButton::Right, {
                    let (this, layouts) = (this.clone(), layouts.clone());
                    move |event, window, cx| {
                        let caret = hit(ix, &layouts, event.position);
                        this.update(cx, |this, cx| {
                            this.right_mouse_down(caret, event, window, cx)
                        })
                        .ok();
                    }
                })
                .on_mouse_move({
                    let this = this.clone();
                    let is_table = matches!(block.kind, BlockKind::Table(_));
                    move |event, _, cx| {
                        let pressed = event.pressed_button == Some(MouseButton::Left);
                        let pos = hit(ix, &layouts, event.position);
                        this.update(cx, |this, cx| {
                            this.mouse_drag(pos, pressed, cx);
                            let over = is_table && with_cursor && !pressed;
                            this.mouse_over(over.then_some(pos.pos), cx);
                        })
                        .ok();
                    }
                })
                // The margins share the space left: the text moves only if
                // the left one is too small for the numbers.
                .children(margin.map(|margin| div().flex_1().min_w(margin - px(PADDING))))
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .max_w(style.font_size * COLUMN_WIDTH)
                        .when_some(
                            style.colors.spoken.filter(|_| spoken == Some(ix)),
                            |d, color| d.bg(color).rounded(px(4.)),
                        )
                        .children(above)
                        .child(
                            div()
                                .relative()
                                .child(body)
                                .children(numbers)
                                .children(arrow),
                        )
                        .children(below),
                )
                .children(margin.map(|_| div().flex_1().min_w_0()))
                .children(cursor)
                // Prepaints after the texts, which then know where they are.
                .child({
                    let (rows, layouts) = (rows.clone(), row_layouts);
                    canvas(
                        move |_, _, _| _ = rows.borrow_mut().insert(ix, layouts),
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .size_0()
                })
                .into_any_element()
        })
        .size_full();

        div()
            .relative()
            .size_full()
            .when(with_cursor, |d| Self::on_moves(d, cx))
            .track_focus(&self.focus)
            .key_context(if with_cursor {
                EDIT_KEY_CONTEXT
            } else {
                KEY_CONTEXT
            })
            .font_family(self.style.font_family.clone())
            .text_size(self.style.font_size)
            .text_color(self.style.text)
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.mouse_up(cx)),
            )
            .on_action(cx.listener(|this, _: &CopyText, _, cx| this.copy(cx)))
            .on_action(cx.listener(|this, _: &SelectAll, _, cx| this.select_all(cx)))
            .on_action(scroll::<ScrollUp>(Scroll::Line(-1.), cx))
            .on_action(scroll::<ScrollDown>(Scroll::Line(1.), cx))
            .on_action(scroll::<PageUp>(Scroll::Page(false), cx))
            .on_action(scroll::<PageDown>(Scroll::Page(true), cx))
            .on_action(scroll::<ScrollToTop>(Scroll::Top, cx))
            .on_action(scroll::<ScrollToBottom>(Scroll::Bottom, cx))
            .child(items)
            // No row to draw it in.
            .when_some(no_block, |d, lines| {
                let column = div()
                    .w_full()
                    .max_w(self.style.font_size * COLUMN_WIDTH)
                    .child(lines);
                let row = div()
                    .flex()
                    .justify_center()
                    .px(px(PADDING))
                    .pt_6()
                    .children(margin.map(|margin| div().flex_1().min_w(margin - px(PADDING))))
                    .child(column.min_w_0())
                    .children(margin.map(|_| div().flex_1().min_w_0()));
                d.child(row.absolute().inset_0())
            })
            // Prepaints after the list, which then knows where it is.
            .child(
                canvas(
                    {
                        let this = cx.entity();
                        move |_, _, cx| this.update(cx, |this, cx| this.settled(cx))
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_0(),
            )
            // Over the whole window, wherever the view is in it.
            .children(self.viewer.clone().map(|viewer| {
                deferred(anchored().position(Point::default()).child(viewer)).with_priority(1)
            }))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .child(Scrollbar::vertical(&list_state)),
            )
            .id("markdown")
            .on_hover(cx.listener(|this, inside: &bool, _, cx| {
                if !inside {
                    this.mouse_over(None, cx);
                }
            }))
    }
}

/// The action listener for one scroll action.
fn scroll<A: Action>(
    scroll: Scroll,
    cx: &mut Context<MarkdownView>,
) -> impl Fn(&A, &mut Window, &mut App) + 'static {
    cx.listener(move |this, _: &A, _, cx| this.scroll(scroll, cx))
}

#[cfg(test)]
thread_local! {
    /// Where the cursor was last painted.
    pub(crate) static PAINTED_CURSOR: std::cell::Cell<Option<Bounds<Pixels>>> =
        const { std::cell::Cell::new(None) };
}

/// The cursor at `caret`, a place in the row whose texts `layouts` are of;
/// painted after them, once they know where they are.
fn cursor_element(
    caret: Caret,
    layouts: Rc<Vec<Drawn>>,
    color: Hsla,
    painted: PaintedCursor,
) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            // None: a rule or an image, which has no text.
            if let Some(layout) = layouts.get(caret.pos.cell)
                && let Some(at) = caret.origin(layout)
            {
                paint_cursor(at, layout.line_height(), color, &painted, window);
            }
        },
    )
    .absolute()
    .size_0()
}

/// Where the cursor was painted, for the host.
type PaintedCursor = Rc<Cell<Option<Bounds<Pixels>>>>;

fn paint_cursor(
    at: Point<Pixels>,
    height: Pixels,
    color: Hsla,
    painted: &PaintedCursor,
    window: &mut Window,
) {
    let bounds = Bounds::new(at, size(px(CURSOR_WIDTH), height));
    window.paint_quad(fill(bounds, color));
    painted.set(Some(bounds));
    #[cfg(test)]
    PAINTED_CURSOR.set(Some(bounds));
}

/// The empty lines of gap `gap`, for which there is no block; the cursor
/// if it is `at` one. A click puts it there.
fn empty_lines(
    gap: usize,
    lines: Vec<Range<usize>>,
    at: Option<usize>,
    color: Hsla,
    painted: &PaintedCursor,
    this: &WeakEntity<MarkdownView>,
    numbers: Option<&Rc<LineNumbers>>,
) -> Div {
    let lines = lines.into_iter().map(|line| {
        let here = at.is_some_and(|at| (line.start..=line.end).contains(&at));
        let cursor = here.then(|| {
            let painted = painted.clone();
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    paint_cursor(bounds.origin, bounds.size.height, color, &painted, window)
                },
            )
            .absolute()
            .inset_0()
        });
        let (this, start) = (this.clone(), line.start);
        let (right, there) = (this.clone(), line.clone());
        div()
            .debug_selector(move || format!("empty-line-{start}"))
            .relative()
            .child(" ")
            .children(numbers.map(|n| n.of_empty_line(start)))
            .children(cursor)
            .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                if event.modifiers.shift {
                    return; // Selects, up to the closest text.
                }
                cx.stop_propagation();
                this.update(cx, |this, cx| {
                    window.focus(&this.focus, cx);
                    this.goal_x = None;
                    this.go_to_line(gap, line.clone(), cx);
                })
                .ok();
            })
            // Goes on to the row, then to the app, which shows its menu.
            .on_mouse_down(MouseButton::Right, move |_, window, cx| {
                right
                    .update(cx, |this, cx| {
                        this.right_mouse_down_on_line(gap, there.clone(), window, cx)
                    })
                    .ok();
            })
    });
    div().pb_3().children(lines)
}

/// Which place of block `block` a mouse position points to: the closest
/// text of the row (`layouts`, one per cell), and the closest place in it.
fn hit(block: usize, layouts: &[Drawn], position: Point<Pixels>) -> Caret {
    let texts = layouts.iter().enumerate();
    closest(texts.map(|(cell, l)| (block, cell, l)), position)
        .unwrap_or_else(|| Caret::at(TextPos::new(block, 0, 0)))
}

/// Builds the texts of one block, in the order of `Block::texts()`, and
/// keeps their layouts for [`hit`].
struct Texts<'a> {
    p: &'a ViewStyle,
    this: &'a WeakEntity<MarkdownView>,
    block: usize,
    /// Index of the next text.
    cell: usize,
    selection: Option<(TextPos, TextPos)>,
    layouts: Vec<Drawn>,
    /// How the next texts are aligned, for their layouts.
    align: TextAlign,
    /// Line breaks and spaces typed at the end of the text, which the parse
    /// leaves out.
    tail: (usize, usize),
    /// For the title of a `<details>` section: whether that is open.
    section: Option<bool>,
    /// For an image block: what to show for each of its images.
    images: Vec<Shown>,
    /// With a cursor (Visual mode).
    with_cursor: bool,
    /// For a table in Visual mode: the cell under the mouse.
    over: Option<usize>,
    /// The text an input method is composing: underlined.
    composed: Option<(TextPos, TextPos)>,
    /// The matches of a search in this block, from its start in the source;
    /// whether it is the current one.
    found: Vec<(Range<usize>, bool)>,
    /// The words told wrong in it, the same.
    misspelled: Vec<Range<usize>>,
}

impl Texts<'_> {
    /// `drawn`, a block with no text (a rule, images). In Visual mode: with a
    /// place for the cursor, and colored when a selection goes over it.
    fn textless(&mut self, drawn: impl IntoElement) -> Div {
        let d = div().relative().child(drawn);
        if !self.with_cursor {
            return d;
        }
        let selected = self
            .selection
            .is_some_and(|(a, b)| a.block != b.block && (a.block..=b.block).contains(&self.block));
        // It takes no room: where clicks and arrows find the row.
        let place = div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .child(self.styled(&Inlines::default()));
        d.child(place).when(selected, |d| {
            d.child(div().absolute().inset_0().bg(self.p.selection.opacity(0.4)))
        })
    }

    /// What to mark in this text: the matches.
    fn found_marks(&self, inlines: &Inlines) -> Marks {
        let style = |current| HighlightStyle {
            background_color: Some(match current {
                true => self.p.found_current,
                false => self.p.found,
            }),
            ..Default::default()
        };
        let found = self.found.iter();
        drawn_in(
            inlines,
            found.map(|(range, current)| (range, style(*current))),
        )
    }

    /// And the words told wrong.
    fn misspelled_marks(&self, inlines: &Inlines) -> Marks {
        let style = HighlightStyle {
            underline: Some(UnderlineStyle {
                thickness: px(1.),
                color: Some(self.p.misspelled),
                wavy: true,
            }),
            ..Default::default()
        };
        drawn_in(inlines, self.misspelled.iter().map(|range| (range, style)))
    }

    /// Text with its inline styles (bold, italic, code, links...), the
    /// selection, and clickable links.
    fn styled(&mut self, inlines: &Inlines) -> AnyElement {
        self.colored(inlines, Vec::new())
    }

    /// The text of a block of code, with the colors of its language.
    fn code(&mut self, block: &Block) -> AnyElement {
        let colors = self.p.code_colors.as_ref().and_then(|c| c.of(block));
        let colors = colors.map_or(Vec::new(), |(code, runs)| {
            let place = |run: &Range<usize>| code.start + run.start..code.start + run.end;
            runs.iter().map(|(run, s)| (place(run), *s)).collect()
        });
        self.colored(&block.inlines, colors)
    }

    /// `colors`: styles of parts without a span, in order.
    fn colored(
        &mut self,
        inlines: &Inlines,
        mut colors: Vec<(Range<usize>, HighlightStyle)>,
    ) -> AnyElement {
        let p = self.p;
        let spans = inlines.spans.iter();
        let spans = spans.map(|span| (span.range.clone(), highlight(span.style, p)));
        let spans = match colors.is_empty() {
            true => spans.collect(),
            false => {
                colors.extend(spans);
                colors.sort_by_key(|(range, _)| range.start);
                colors
            }
        };
        let selected = self.selection.map_or(0..0, |(a, b)| {
            selected_range(a, b, self.block, self.cell, inlines.text.len())
        });
        let selected_style = HighlightStyle {
            background_color: Some(p.selection),
            ..Default::default()
        };
        let spans = with_marks(spans, self.found_marks(inlines));
        let spans = with_marks(spans, self.misspelled_marks(inlines));
        let highlights = with_selection(spans, selected, selected_style, |mut s| {
            s.background_color = Some(p.selection);
            s
        });
        let composed = self.composed.map_or(0..0, |(a, b)| {
            selected_range(a, b, self.block, self.cell, inlines.text.len())
        });
        let underline = Some(UnderlineStyle {
            thickness: px(1.),
            color: Some(p.text),
            wavy: false,
        });
        let plain = HighlightStyle {
            underline,
            ..Default::default()
        };
        let highlights = with_selection(highlights, composed, plain, |mut s| {
            s.underline = underline;
            s
        });
        self.cell += 1;
        let drawn = match self.tail {
            (0, 0) => inlines.text.clone(),
            (lines, spaces) => {
                let (lines, spaces) = ("\n".repeat(lines), " ".repeat(spaces));
                format!("{}{lines}{spaces}", inlines.text).into()
            }
        };
        let text = StyledText::new(drawn).with_highlights(highlights);
        self.layouts.push(Drawn {
            layout: text.layout().clone(),
            align: self.align,
            len: inlines.text.len(),
        });
        if inlines.links.is_empty() {
            return text.into_any_element();
        }
        let links: Rc<[(Box<str>, bool)]> = inlines
            .links
            .iter()
            .map(|l| (l.url.clone(), l.footnote))
            .collect();
        let ranges: Vec<Range<usize>> = inlines.links.iter().map(|l| l.range.clone()).collect();
        let this = self.this.clone();
        let notes =
            inlines.links.iter().any(|l| l.footnote).then(|| {
                footnote_tooltip(ranges.clone(), links.clone(), self.p.clone(), this.clone())
            });
        InteractiveText::new(self.cell - 1, text)
            .when_some(notes, |text, tooltip| text.tooltip(tooltip))
            .on_click(ranges, move |ix, window, cx| {
                let (url, footnote) = &links[ix];
                this.update(cx, |this, cx| match footnote {
                    _ if !this.follows_links(window, cx) => {}
                    true => this.footnote_clicked(url, true, cx),
                    false => this.link_clicked(url, cx),
                })
                .ok();
            })
            .into_any_element()
    }
}

/// A tooltip in the document's style (gpui-component's reads its own theme).
struct Popup {
    style: ViewStyle,
    content: Box<dyn Fn() -> AnyElement>,
}

impl Popup {
    fn build(
        style: ViewStyle,
        cx: &mut App,
        content: impl Fn() -> AnyElement + 'static,
    ) -> AnyView {
        let content = Box::new(content);
        cx.new(|_| Popup { style, content }).into()
    }
}

impl Render for Popup {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        // The outer box leaves room between the pointer and the card.
        div().child(
            div()
                .m_3()
                .px_2()
                .py_0p5()
                .bg(self.style.popup_background)
                .border_1()
                .border_color(self.style.border)
                .rounded_md()
                .shadow_md()
                .font_family(self.style.font_family.clone())
                .text_size(self.style.font_size * 0.875)
                .text_color(self.style.text)
                .child((self.content)()),
        )
    }
}

/// The note's blocks shown at most in a pop-up (a long note is cut).
const NOTE_BLOCKS: usize = 20;

/// Hovering a footnote reference: a card with its note, rendered like the
/// Visual. The note is read from the whole parse, wherever it is.
fn footnote_tooltip(
    ranges: Vec<Range<usize>>,
    links: Rc<[(Box<str>, bool)]>,
    style: ViewStyle,
    this: WeakEntity<MarkdownView>,
) -> impl Fn(usize, &mut Window, &mut App) -> Option<AnyView> + 'static {
    move |ix, _, cx| {
        let k = ranges.iter().position(|r| r.contains(&ix))?;
        let (label, true) = &links[k] else {
            return None;
        };
        let view = this.upgrade()?;
        let blocks: Rc<[Block]> = view.read(cx).doc.read(|p| {
            let note = p.footnote_blocks(label, NOTE_BLOCKS);
            let depth = note.first().map_or(0, |b| b.depth);
            note.iter().map(|b| note_block(b, depth)).collect()
        });
        let (style, this) = (style.clone(), this.clone());
        Some(Popup::build(style.clone(), cx, move || {
            note_card(&blocks, &style, &this).into_any_element()
        }))
    }
}

/// A block of a note, as drawn in its pop-up: its label left out (the
/// first block is a plain paragraph), unindented, images as their alt.
fn note_block(block: &Block, depth: u8) -> Block {
    let mut block = block.clone();
    block.depth = block.depth.saturating_sub(depth);
    if matches!(block.kind, BlockKind::Footnote(_) | BlockKind::Image(_)) {
        block.kind = BlockKind::Paragraph;
    }
    block
}

fn note_card(blocks: &[Block], style: &ViewStyle, this: &WeakEntity<MarkdownView>) -> Div {
    let card = div()
        .debug_selector(|| "footnote-popup".into())
        .py_1()
        .max_w(style.font_size * 25.)
        .max_h(style.font_size * 19.)
        .overflow_hidden();
    if blocks.is_empty() {
        return card
            .text_color(style.muted_text)
            .child("No note written yet");
    }
    let mut texts = Texts {
        p: style,
        this,
        block: usize::MAX,
        cell: 0,
        found: Vec::new(),
        misspelled: Vec::new(),
        selection: None,
        layouts: Vec::new(),
        align: TextAlign::Left,
        tail: (0, 0),
        images: Vec::new(),
        with_cursor: false,
        over: None,
        composed: None,
        section: None,
    };
    card.children(blocks.iter().map(|b| block_element(b, &mut texts)))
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

/// The matches of a search in the block at `block`, from its start.
fn found_in(block: &Range<usize>, found: &Found) -> Vec<(Range<usize>, bool)> {
    let first = found.ranges.partition_point(|r| r.start < block.start);
    let inside = found.ranges[first..].iter().enumerate();
    inside
        .take_while(|(_, range)| range.start < block.end)
        .map(|(ix, range)| {
            let range = range.start - block.start..range.end - block.start;
            (range, found.current == Some(first + ix))
        })
        .collect()
}

/// The words told wrong in the block at `block`, from its start.
fn misspelled_in(block: &Range<usize>, misspelled: &Misspelled) -> Vec<Range<usize>> {
    let words = (misspelled.within)(block.clone()).into_iter();
    words
        .filter(|r| block.start <= r.start && r.end <= block.end)
        .map(|r| r.start - block.start..r.end - block.start)
        .collect()
}

/// Parts of a text and what to add to their style.
type Marks = Vec<(Range<usize>, HighlightStyle)>;

/// Those of `marks`, in the block's source, that are in this text, as drawn.
fn drawn_in<'a>(
    inlines: &Inlines,
    marks: impl ExactSizeIterator<Item = (&'a Range<usize>, HighlightStyle)>,
) -> Marks {
    if marks.len() == 0 {
        return Vec::new();
    }
    let start = inlines.source_at(0, Side::Before);
    let end = inlines.source_at(inlines.text.len(), Side::After);
    marks
        .filter(|(range, _)| start <= range.start && range.end <= end)
        .map(|(range, style)| {
            let range = inlines.text_at(range.start)..inlines.text_at(range.end);
            (range, style)
        })
        .collect()
}

/// Adds the marks (in order, apart) to sorted highlights.
fn with_marks(spans: Marks, marks: Marks) -> Marks {
    if marks.is_empty() {
        return spans;
    }
    let mut out = Vec::with_capacity(spans.len() + 2 * marks.len());
    let mut left = VecDeque::from(spans);
    for (range, mark) in marks.into_iter().filter(|(range, _)| !range.is_empty()) {
        // Only the spans it touches: a long block may have many of both.
        let mut touched = Vec::new();
        while let Some(span) = left.pop_front_if(|span| span.0.start < range.end) {
            match span.0.end <= range.start {
                true => out.push(span),
                false => touched.push(span),
            }
        }
        let mut marked = with_selection(touched, range.clone(), mark, |mut s| {
            s.background_color = mark.background_color.or(s.background_color);
            s.underline = mark.underline.or(s.underline);
            s
        });
        // What goes on after it, for the next one.
        if let Some(rest) = marked.pop_if(|span| span.0.start >= range.end) {
            left.push_front(rest);
        }
        out.extend(marked);
    }
    out.extend(left);
    out
}

fn block_element(block: &Block, t: &mut Texts) -> AnyElement {
    let p = t.p;
    // Comments, `<a id>` targets, link definitions, `</details>`: a row of no height.
    if block.is_blank() {
        return div().into_any_element();
    }
    let body: AnyElement = match &block.kind {
        BlockKind::Heading(level) => {
            let d = div()
                .pt_4()
                .pb_2()
                .font_weight(FontWeight::BOLD)
                .when_some(p.colors.heading, |d, color| d.text_color(color))
                .child(t.styled(&block.inlines));
            d.text_size(p.font_size * heading_ratio(*level))
                .when(*level <= 2, |d| {
                    d.border_b_1().border_color(p.border).mb_2()
                })
                .into_any_element()
        }
        BlockKind::Image(images) => images_element(images, block, t),
        BlockKind::Paragraph
        | BlockKind::Details { .. }
        | BlockKind::Summary
        // Its source, at the cursor.
        | BlockKind::Definition
        // (Blank: not drawn.)
        | BlockKind::DetailsEnd
        | BlockKind::SummaryEnd => div()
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
                        .w(p.font_size * INDENT)
                        .text_color(p.colors.list_marker.unwrap_or(p.muted_text))
                        .child(marker),
                )
                .child(div().flex_1().min_w_0().child(t.styled(&block.inlines)))
                .into_any_element()
        }
        BlockKind::Footnote(label) => {
            // Its label in the margin; a click goes back to the reference.
            let this = t.this.clone();
            let back = label.clone();
            div()
                .flex()
                .pb_1()
                .child(
                    div()
                        .id(("footnote", t.block))
                        .debug_selector(|| format!("footnote-{}", back))
                        .flex_none()
                        .w(p.font_size * INDENT)
                        .text_color(p.colors.link.unwrap_or(p.link))
                        .cursor_pointer()
                        .child(mdi_markdown::footnotes::display(label))
                        .on_click(move |_, _, cx| {
                            this.update(cx, |this, cx| this.footnote_clicked(&back, false, cx))
                                .ok();
                        }),
                )
                .child(div().flex_1().min_w_0().child(t.styled(&block.inlines)))
                .into_any_element()
        }
        // A comment, at the cursor.
        BlockKind::Html if block.shows_source() => div()
            .pb_3()
            .child(t.styled(&block.inlines))
            .into_any_element(),
        BlockKind::FrontMatter { properties, .. } if !properties.is_empty() => {
            properties_element(properties, t)
        }
        BlockKind::CodeBlock { .. } | BlockKind::Html | BlockKind::FrontMatter { .. } => div()
            .mb_3()
            .p_3()
            .rounded_md()
            .bg(p.code_background)
            .font_family(p.mono_font_family.clone())
            .text_size(p.font_size * 0.875)
            .child(t.code(block))
            .into_any_element(),
        // As high with its markup shown: what is below does not move.
        BlockKind::Rule if !block.inlines.text.is_empty() => div()
            .min_h(rems(2.0625))
            .flex()
            .items_center()
            .child(t.styled(&block.inlines))
            .into_any_element(),
        BlockKind::Rule => {
            let line = div().py_4().child(div().h(px(1.)).bg(p.border));
            t.textless(line).into_any_element()
        }
        // Its `[!NOTE]`, at the cursor.
        BlockKind::Alert(_) if !block.inlines.text.is_empty() => div()
            .pb_1()
            .child(t.styled(&block.inlines))
            .into_any_element(),
        BlockKind::Alert(kind) => {
            let color = p.colors.alerts.map_or(p.text, |c| c.of(*kind));
            let title = div()
                .pb_1()
                .flex()
                .items_center()
                .gap_2()
                .text_color(color)
                .font_weight(FontWeight::BOLD)
                .child(Icon::new(alert_icon(*kind)).size(p.font_size))
                .child(kind.label());
            t.textless(title).into_any_element()
        }
        BlockKind::Table(table) => table_element(table, t),
    };

    let body = match t.section {
        Some(open) => section_title(body, open, block, t),
        None => body,
    };

    // Lists: the item's marker sits in the parent level's indent column.
    let levels = match block.kind {
        BlockKind::ListItem(_) | BlockKind::Footnote(_) => block.depth.saturating_sub(1),
        _ => block.depth,
    };
    let mut el = div().pl(p.font_size * (INDENT * levels as f32)).child(body);
    // From the inside out.
    for quote in (1..=block.quote).rev() {
        let alert = block.alert.filter(|&(_, of)| of == quote);
        let bar = alert.and_then(|(kind, _)| Some(p.colors.alerts?.of(kind)));
        el = div()
            .border_l_2()
            .border_color(bar.unwrap_or(p.border))
            .pl_3()
            .text_color(match alert {
                Some(_) => p.text,
                None => p.muted_text,
            })
            .child(el);
    }
    el.into_any_element()
}

/// The host's assets must have them.
fn alert_icon(kind: AlertKind) -> IconName {
    match kind {
        AlertKind::Note => IconName::Info,
        AlertKind::Tip => IconName::Lightbulb,
        AlertKind::Important => IconName::MessageSquareWarning,
        AlertKind::Warning => IconName::TriangleAlert,
        AlertKind::Caution => IconName::OctagonAlert,
    }
}

/// How much larger than the text a heading is: Tailwind's text-3xl ...
/// text-base.
fn heading_ratio(level: u8) -> f32 {
    match level {
        1 => 1.875,
        2 => 1.5,
        3 => 1.25,
        4 => 1.125,
        _ => 1.,
    }
}

/// Left of heading `ix`, in the margin (between the text and the line
/// numbers): folds its section or opens it. While the mouse is on the row,
/// or if it is folded.
fn fold_arrow(
    ix: usize,
    level: u8,
    open: bool,
    style: &ViewStyle,
    this: WeakEntity<MarkdownView>,
) -> impl IntoElement + use<> {
    // Of the heading's first line, at GPUI's line height.
    let height = style.font_size * heading_ratio(level) * 1.618;
    div()
        .id("fold")
        .debug_selector(move || format!("fold-{ix}"))
        .absolute()
        .top_4()
        .left(-px(ARROW_WIDTH))
        .w(px(ARROW_WIDTH))
        .h(height)
        .flex()
        .items_center()
        .text_color(style.muted_text)
        .cursor_pointer()
        .when(open, |d| {
            d.invisible().group_hover(HEADING_GROUP, |s| s.visible())
        })
        // The cursor stays.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, _, cx| {
            this.update(cx, |this, cx| this.fold_clicked(ix, cx)).ok();
        })
        .child(if open { "▾" } else { "▸" })
}

/// `body` as the title of a `<details>` section: after a chevron; a click
/// opens or closes it.
fn section_title(body: AnyElement, open: bool, block: &Block, t: &Texts) -> AnyElement {
    let (this, ix) = (t.this.clone(), t.block);
    div()
        .id(("details", ix))
        .debug_selector(move || format!("details-{ix}"))
        .flex()
        .cursor_pointer()
        .on_click(move |_, _, cx| {
            this.update(cx, |this, cx| this.section_clicked(ix, cx))
                .ok();
        })
        .child(
            div()
                .flex_none()
                .w(t.p.font_size * INDENT)
                // As above the text of a heading.
                .when(matches!(block.kind, BlockKind::Heading(_)), |d| d.pt_4())
                .text_color(t.p.muted_text)
                .child(if open { "▾" } else { "▸" }),
        )
        .child(div().flex_1().min_w_0().child(body))
        .into_any_element()
}

/// Images, their markup below when it shows and they have no caption.
fn images_element(images: &[Image], block: &Block, t: &mut Texts) -> AnyElement {
    if block.inlines.text.is_empty() {
        let drawn = images_only(images, block, t);
        return t.textless(drawn).into_any_element();
    }
    images_only(images, block, t)
}

/// A lone image with its alt text as caption below, centered on it; or a
/// row of images (badges), wrapped. Never wider than the column.
fn images_only(images: &[Image], block: &Block, t: &mut Texts) -> AnyElement {
    let p = t.p;
    let shown = std::mem::take(&mut t.images);
    if let ([image], [shown]) = (images, shown.as_slice()) {
        t.align = TextAlign::Center;
        let caption = (!block.inlines.text.is_empty()).then(|| {
            // The text's own box is centered, as in a table's cells: GPUI
            // draws no selection up to the end of a text centered in a wider
            // one.
            div()
                .flex()
                .justify_center()
                .w_full()
                .pt_1()
                .text_center()
                .text_size(p.font_size * 0.875)
                .text_color(p.muted_text)
                .child(div().min_w_0().child(t.styled(&block.inlines)))
        });
        let width = match shown {
            Shown::Sized { width, .. } => px(*width),
            _ => p.font_size * COLUMN_WIDTH,
        };
        let shown = div()
            .pb_3()
            .w_full()
            .max_w(width)
            .child(image_element(image, shown, 0, true, t))
            .children(caption);
        return match image.html.centered {
            true => div().w_full().flex().justify_center().child(shown),
            false => shown,
        }
        .into_any_element();
    }
    let centered = images.first().is_some_and(|image| image.html.centered);
    let row = div()
        .pb_3()
        .when(centered, |d| d.justify_center())
        .flex()
        .flex_wrap()
        .items_center()
        .gap_1()
        .children(
            images
                .iter()
                .zip(&shown)
                .enumerate()
                .map(|(k, (image, shown))| image_element(image, shown, k, false, t)),
        );
    if block.inlines.text.is_empty() {
        return row.into_any_element();
    }
    let markup = div()
        .pb_3()
        .text_size(p.font_size * 0.875)
        .child(t.styled(&block.inlines));
    div().child(row).child(markup).into_any_element()
}

/// One image at its size (shrunk to the column, proportions kept), its
/// alt text while loading or on error; clickable when linked.
fn image_element(image: &Image, shown: &Shown, k: usize, lone: bool, t: &Texts) -> AnyElement {
    let p = t.p;
    let captioned = lone && image.html == Default::default();
    let id = ElementId::NamedInteger("image".into(), (t.block * 64 + k.min(63)) as u64);
    let el = match shown {
        Shown::Sized {
            width,
            height,
            pixels,
        } => {
            let ratio = *width / *height;
            div()
                .id(id)
                .debug_selector(move || format!("image-{}-{k}", t.block))
                .w_full()
                .max_w(px(*width))
                .aspect_ratio(ratio)
                .when(!lone, |d| d.w(px(*width)).max_w_full())
                // Not decoded (yet, or any more): an empty frame.
                .when(pixels.is_none(), |d| d.bg(p.code_background))
                // (GPUI animates only images with an id.)
                .children(
                    pixels
                        .clone()
                        // An `<img>` can ask for other proportions.
                        .map(|pixels| {
                            let pixels = img(pixels).id("pixels").size_full();
                            pixels.object_fit(ObjectFit::Fill)
                        }),
                )
        }
        // A lone image's alt text is already its caption, but not an `<img>`'s.
        Shown::Loading => div()
            .id(id)
            .text_color(p.muted_text)
            .when(!captioned, |d| d.child(alt_or_src(image))),
        Shown::Failed(why) => div()
            .id(id)
            .text_color(p.muted_text)
            .text_size(p.font_size * 0.875)
            .child(match lone {
                true => format!("Image not shown: {why}"),
                false => format!("{} ({why})", alt_or_src(image)),
            }),
    };
    let el = el.on_mouse_down(MouseButton::Right, {
        let (this, src) = (t.this.clone(), image.src.clone());
        move |_, _, cx| {
            let src = Some(src.to_string());
            this.update(cx, |this, _| this.right_image = src).ok();
        }
    });
    let el = match &image.link {
        Some(url) => {
            let (this, url) = (t.this.clone(), url.clone());
            el.cursor_pointer().on_click(move |_, _, cx| {
                this.update(cx, |this, cx| this.link_clicked(&url, cx)).ok();
            })
        }
        None if viewable(shown) => {
            let (this, block) = (t.this.clone(), t.block);
            el.cursor_pointer().on_click(move |_, window, cx| {
                this.update(cx, |this, cx| {
                    if !this.has_selection() {
                        this.open_image(block, k, window, cx);
                    }
                })
                .ok();
            })
        }
        None => el,
    };
    let el = match viewable(shown) {
        true => el.relative().group(IMAGE_GROUP).child(expand_button(k, t)),
        false => el,
    };
    if image.title.is_empty() {
        return el.into_any_element();
    }
    let title = SharedString::from(image.title.to_string());
    let style = t.p.clone();
    el.tooltip(move |_, cx| {
        let title = title.clone();
        Popup::build(style.clone(), cx, move || title.clone().into_any_element())
    })
    .into_any_element()
}

const IMAGE_GROUP: &str = "markdown-image";

/// Large enough to be worth opening (not a badge or an icon), and to hold
/// the button.
fn viewable(shown: &Shown) -> bool {
    matches!(shown, Shown::Sized { width, height, .. } if *width >= 120. && *height >= 80.)
}

/// Shown in the image's corner while the mouse is over it: opens it, also
/// when a click on the image follows its link.
fn expand_button(k: usize, t: &Texts) -> impl IntoElement {
    let (this, block) = (t.this.clone(), t.block);
    div()
        .id("expand")
        .debug_selector(move || format!("expand-{block}-{k}"))
        .absolute()
        .top_2()
        .right_2()
        .px_2()
        .rounded_md()
        .border_1()
        .border_color(t.p.border)
        .bg(t.p.popup_background)
        .text_color(t.p.text)
        .cursor_pointer()
        .invisible()
        .group_hover(IMAGE_GROUP, |s| s.visible())
        // Neither a text selection nor the image's link.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            this.update(cx, |this, cx| this.open_image(block, k, window, cx))
                .ok();
        })
        .child("⤢")
}

fn alt_or_src(image: &Image) -> String {
    match image.alt.is_empty() {
        true => image.src.to_string(),
        false => image.alt.to_string(),
    }
}

/// The front matter: a row per key, lists as chips.
fn properties_element(properties: &[Property], t: &mut Texts) -> AnyElement {
    let p = t.p;
    let rows = properties.iter().map(|property| {
        let mut cells = property.cells.iter();
        let key = cells.next().map(|key| t.styled(key));
        let first = t.cell;
        let values = cells.enumerate().map(|(i, value)| {
            let cell = first + i;
            let value = div().min_w_0().max_w_full().child(t.styled(value));
            match property.kind {
                PropertyKind::Text => value,
                PropertyKind::List => value
                    .debug_selector(move || format!("property-{cell}"))
                    .px_2()
                    .rounded(p.font_size * 0.6)
                    .bg(p.code_background),
                PropertyKind::Raw => value
                    .font_family(p.mono_font_family.clone())
                    .text_size(p.font_size * 0.875),
            }
        });
        let values: Vec<_> = values.collect();
        div()
            .flex()
            .gap_3()
            .py_0p5()
            .child(
                div()
                    .flex_none()
                    .w(p.font_size * 7.)
                    .text_color(p.muted_text)
                    .children(key),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .children(values),
            )
    });
    let rows: Vec<_> = rows.collect();
    div()
        .debug_selector(|| "properties".into())
        .mb_3()
        .px_3()
        .py_2()
        .rounded_md()
        .border_1()
        .border_color(p.border)
        .text_size(p.font_size * 0.9375)
        .children(rows)
        .into_any_element()
}

fn table_element(table: &Table, t: &mut Texts) -> AnyElement {
    let p = t.p;
    // The row and column under the mouse.
    let columns = table.rows.first().map_or(1, |row| row.len().max(1));
    let over = t.over.map(|cell| (cell / columns, cell % columns));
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
            t.align = match align(col) {
                Align::Center => TextAlign::Center,
                Align::Right => TextAlign::Right,
                Align::Left | Align::None => TextAlign::Left,
            };
            // The text's own box is moved too, or its links would be found
            // as if it were aligned left. If it wraps, it fills the cell.
            let d = match t.align {
                TextAlign::Center => d.flex().justify_center().text_center(),
                TextAlign::Right => d.flex().justify_end().text_right(),
                TextAlign::Left => d,
            };
            let add = (row_ix == 0 && over.is_some_and(|(_, c)| c == col))
                .then(|| add_button(t.cell, TableEdit::ColumnRight, t));
            let d = d.child(div().min_w_0().child(t.styled(cell)));
            cells.push(match add {
                Some(add) => d.relative().child(add),
                None => d,
            });
        }
        let add = over
            .is_some_and(|(r, _)| r == row_ix)
            .then(|| add_button(t.cell - row.len(), TableEdit::RowBelow, t));
        rows.push(
            div()
                .flex()
                .when_some(add, |d, add| d.relative().child(add))
                .when(row_ix > 0, |d| d.border_t_1().border_color(p.border))
                .when(row_ix == 0, |d| {
                    d.font_weight(FontWeight::BOLD)
                        .when_some(p.colors.table_header, |d, color| d.text_color(color))
                })
                .children(cells),
        );
    }
    let block = t.block;
    div()
        .debug_selector(move || format!("table-{block}"))
        .mb_3()
        .flex()
        .flex_col()
        .border_1()
        .border_color(p.border)
        .children(rows)
        .into_any_element()
}

/// A `+` outside the table: at the left of a row, on its lower border, or
/// above a column, on its right border. `cell`: the first one there. Only for
/// the row and column under the mouse: on all, a big table draws slower.
fn add_button(cell: usize, edit: TableEdit, t: &Texts) -> impl IntoElement + use<> {
    let (this, block, p) = (t.this.clone(), t.block, t.p);
    let row = edit == TableEdit::RowBelow;
    let name = if row { "add-row" } else { "add-column" };
    let size = px(14.);
    // It touches the table: the mouse goes from one to the other.
    let place = match row {
        // Within the padding of a narrow window.
        true => div()
            .left(px(-PADDING))
            .bottom(px(-8.))
            .w(px(PADDING))
            .h(px(16.)),
        false => div().top(px(-16.)).right(px(-9.)).w(px(18.)).h(px(16.)),
    };
    place
        .id((name, cell))
        .debug_selector(move || format!("{name}-{block}-{cell}"))
        .absolute()
        .flex()
        .cursor_pointer()
        // Still on the table, not on what is beside it.
        .on_mouse_move(|_, _, cx| cx.stop_propagation())
        // The cursor stays where it is until the click.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            this.update(cx, |this, cx| {
                this.table_clicked(TextPos::new(block, cell, 0), edit, window, cx)
            })
            .ok();
        })
        .child(
            div()
                .size(size)
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(p.border)
                .text_color(p.text)
                .text_size(px(12.))
                .line_height(size)
                .font_weight(FontWeight::NORMAL)
                .child("+"),
        )
}

fn highlight(style: Style, p: &ViewStyle) -> HighlightStyle {
    let link = p.colors.link.unwrap_or(p.link);
    // The innermost markup's, as in Source.
    let color = match style.innermost() {
        Style::CODE => p.colors.code,
        Style::LINK => Some(link),
        Style::BOLD => p.colors.bold,
        Style::ITALIC => p.colors.italic,
        Style::STRIKE => p.colors.strike,
        _ => None,
    };
    let mut h = HighlightStyle {
        color: color.or(style.has(Style::LINK).then_some(link)),
        ..Default::default()
    };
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
        h.background_color = Some(p.code_background);
    }
    if style.has(Style::KBD) {
        h.background_color = Some(p.border);
        h.font_weight = Some(FontWeight::BOLD);
    }
    if style.has(Style::SMALL) || style.has(Style::MARKUP) {
        h.color = Some(p.muted_text);
    }
    if style.has(Style::LINK) {
        h.underline = Some(UnderlineStyle {
            thickness: px(1.),
            color: Some(link),
            wavy: false,
        });
    }
    h
}

#[cfg(test)]
mod tests {
    use super::{highlight, with_selection};
    use crate::{MarkupColors, test_style};
    use gpui_kit::{Hsla, hsla};

    /// The color of each piece of `text`, by the markup it stands for.
    fn colors_of(text: &str, colors: MarkupColors) -> Vec<(String, Option<Hsla>)> {
        let mut style = test_style();
        style.colors = colors;
        let parsed = mdi_markdown::parse(text);
        let inlines = &parsed.block(0).unwrap().inlines;
        let piece = |s: &mdi_markdown::model::Span| {
            let color = highlight(s.style, &style).color;
            (inlines.text[s.range.clone()].to_string(), color)
        };
        inlines.spans.iter().map(piece).collect()
    }

    #[test]
    fn the_innermost_markup_gives_the_color() {
        let color = |n: f32| Some(hsla(n, 0.5, 0.5, 1.));
        let (bold, italic, strike, code, link) =
            (color(0.1), color(0.2), color(0.3), color(0.4), color(0.5));
        let colors = MarkupColors {
            bold,
            italic,
            strike,
            code,
            link,
            ..Default::default()
        };
        for (text, expected) in [
            ("**a *b***", vec![("a ", bold), ("b", italic)]),
            ("*a **b***", vec![("a ", italic), ("b", bold)]),
            ("~~a **b**~~", vec![("a ", strike), ("b", bold)]),
            ("**~~b~~**", vec![("b", strike)]),
            (
                "[a `c` **b**](u)",
                vec![("a ", link), ("c", code), (" ", link), ("b", bold)],
            ),
            ("**[a](u)**", vec![("a", link)]),
            ("***[a](u)***", vec![("a", link)]),
        ] {
            let got = colors_of(text, colors);
            let got: Vec<_> = got.iter().map(|(t, c)| (t.as_str(), *c)).collect();
            assert_eq!(got, expected, "{text}");
        }
    }

    /// Without colors: the text's, but links keep theirs.
    #[test]
    fn no_markup_colors() {
        let link = Some(test_style().link);
        let got = colors_of("**a** `c` [**b**](u)", MarkupColors::default());
        let got: Vec<_> = got.into_iter().map(|(_, c)| c).collect();
        assert_eq!(got, [None, None, link]);
    }

    #[test]
    fn matches_are_marked_over_the_spans() {
        let found = gpui_kit::HighlightStyle {
            background_color: Some(hsla(0., 0., 0.5, 1.)),
            ..Default::default()
        };
        let bold = gpui_kit::HighlightStyle {
            font_weight: Some(gpui_kit::FontWeight::BOLD),
            ..Default::default()
        };
        // Two matches in one span, the second one going on after it.
        let found = [0..2, 4..5, 7..12].map(|range| (range, found));
        let got = super::with_marks(vec![(3..10, bold)], found.into());
        let got: Vec<_> = got
            .into_iter()
            .map(|(range, s)| (range, s.background_color.is_some(), s.font_weight.is_some()))
            .collect();
        let expected = [
            (0..2, true, false),
            (3..4, false, true),
            (4..5, true, true),
            (5..7, false, true),
            (7..10, true, true),
            (10..12, true, false),
        ];
        assert_eq!(got, expected);
    }

    /// `source`'s words, from its one block, as they are drawn.
    #[test]
    fn marks_are_where_the_text_is_drawn() {
        for (source, word, drawn) in [
            ("a **b**old x", "b**old", "bold"),
            ("> [wrod](u) x", "wrod", "wrod"),
            ("# a &amp; wrod", "wrod", "wrod"),
        ] {
            let parsed = mdi_markdown::parse(source);
            let block = parsed.block(0).unwrap();
            let at = source.find(word).unwrap() - block.range.start;
            let range = at..at + word.len();
            let marks = super::drawn_in(&block.inlines, [(&range, Default::default())].into_iter());
            let text = marks.into_iter().map(|(r, _)| &block.inlines.text[r]);
            assert_eq!(text.collect::<Vec<_>>(), [drawn]);
        }
    }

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
