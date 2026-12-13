//! Markdown text -> flat list of [`Block`]s, using `pulldown-cmark` (fast,
//! CommonMark-compliant, gives source ranges).
//!
//! [`parse`] does the whole text; `Parsed::reparse` (in `incremental.rs`)
//! re-parses only a window of it after an edit, via [`parse_window`].

use std::{collections::HashMap, ops::Range};

use pulldown_cmark::{
    Alignment, BrokenLink, CodeBlockKind, CowStr, Event, LinkType, Options, Parser, Tag, TagEnd,
};

use crate::model::{Align, Block, BlockKind, Inlines, Link, ListMarker, Style, Table};

fn options() -> Options {
    #[allow(unused_mut)]
    let mut options = Options::empty();
    #[cfg(feature = "gfm")]
    {
        options |= Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS;
        options |= Options::ENABLE_STRIKETHROUGH;
    }
    options
}

/// A parsed document: its blocks, plus what an incremental re-parse needs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parsed {
    /// In document order.
    pub blocks: Vec<Block>,
    /// Link reference definitions (`[label]: url`), sorted by position.
    /// They are not blocks, but they decide which `[label]`s are links.
    pub(crate) defs: Vec<RefDef>,
    /// Length of the parsed text.
    pub(crate) len: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RefDef {
    pub(crate) range: Range<usize>,
    /// Normalized (see [`normalize_label`]).
    pub(crate) label: String,
    pub(crate) url: String,
}

/// Parses the whole `text`.
pub fn parse(text: &str) -> Parsed {
    parse_window(text, 0, &HashMap::new())
}

/// Parses `window`, a slice of a bigger text starting at byte `offset`;
/// the ranges in the result are in the bigger text. `known_labels` are the
/// reference definitions found outside the window (normalized label ->
/// url), so `[label]` inside it is still a link, to the right url.
pub(crate) fn parse_window(
    window: &str,
    offset: usize,
    known_labels: &HashMap<String, String>,
) -> Parsed {
    let callback = |link: BrokenLink| {
        known_labels
            .get(&normalize_label(&link.reference))
            .map(|url| (CowStr::Borrowed(url.as_str()), CowStr::Borrowed("")))
    };
    let parser = Parser::new_with_broken_link_callback(window, options(), Some(callback));
    let mut defs: Vec<RefDef> = parser
        .reference_definitions()
        .iter()
        .map(|(label, def)| RefDef {
            range: def.span.start + offset..def.span.end + offset,
            label: normalize_label(label),
            url: def.dest.to_string(),
        })
        .collect();
    defs.sort_by_key(|d| d.range.start);

    let mut b = Builder::default();
    for (event, range) in parser.into_offset_iter() {
        b.event(event, range.start + offset..range.end + offset);
    }
    b.flush();
    Parsed {
        blocks: b.blocks,
        defs,
        len: window.len(),
    }
}

/// Link labels match case-insensitively, with runs of whitespace as one space.
pub(crate) fn normalize_label(label: &str) -> String {
    label
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// A block being filled.
struct Open {
    kind: BlockKind,
    range: Range<usize>,
    inlines: Inlines,
}

struct TableBuilder {
    table: Table,
    range: Range<usize>,
    cell: Option<Inlines>,
}

#[derive(Default)]
struct Builder {
    blocks: Vec<Block>,
    open: Option<Open>,
    table: Option<TableBuilder>,
    /// One entry per open list: next number for ordered lists.
    lists: Vec<Option<u64>>,
    quote: u8,
    /// Marker of a list item whose first block has not started yet.
    marker: Option<ListMarker>,
    /// Range of the item `marker` belongs to (for an empty item).
    marker_range: Range<usize>,
    /// Open inline styles (emphasis, links...), innermost last.
    styles: Vec<Style>,
    /// The open link: its url, and where its text starts in the inlines it
    /// goes to (set by the first text, as a tight list item's block only
    /// opens then).
    link: Option<(Option<usize>, String)>,
}

impl Builder {
    fn style(&self) -> Style {
        self.styles.iter().fold(Style::PLAIN, |a, &s| a | s)
    }

    fn depth(&self) -> u8 {
        self.lists.len().min(u8::MAX as usize) as u8
    }

    /// Starts a block, unless one is open already. The first block of a list
    /// item becomes a `ListItem` with the item's marker.
    fn start(&mut self, kind: BlockKind, range: Range<usize>) {
        if self.open.is_some() {
            return;
        }
        let kind = match (kind, self.marker.take()) {
            (BlockKind::Paragraph, Some(marker)) => BlockKind::ListItem(marker),
            (kind, Some(marker)) => {
                // e.g. a code block as the item's first content: keep the marker.
                self.push_block(
                    BlockKind::ListItem(marker),
                    range.start..range.start,
                    Inlines::default(),
                );
                kind
            }
            (kind, None) => kind,
        };
        self.open = Some(Open {
            kind,
            range,
            inlines: Inlines::default(),
        });
    }

    fn push_block(&mut self, kind: BlockKind, range: Range<usize>, inlines: Inlines) {
        self.blocks.push(Block {
            kind,
            range,
            depth: self.depth(),
            quote: self.quote,
            inlines,
        });
    }

    fn flush(&mut self) {
        if let Some(mut open) = self.open.take() {
            if matches!(open.kind, BlockKind::CodeBlock { .. } | BlockKind::Html) {
                let trimmed = open.inlines.text.trim_end_matches(['\n', '\r']).len();
                open.inlines.text.truncate(trimmed);
            }
            self.push_block(open.kind, open.range, open.inlines);
        }
    }

    /// Inline text goes to the open table cell, or else to the open block
    /// (opening a paragraph for tight list items, which have none).
    fn text(&mut self, s: &str, style: Style, range: Range<usize>) {
        let inlines = if let Some(cell) = self.table.as_mut().and_then(|t| t.cell.as_mut()) {
            cell
        } else {
            self.start(BlockKind::Paragraph, range.clone());
            let open = self.open.as_mut().expect("just started");
            open.range.start = open.range.start.min(range.start);
            open.range.end = open.range.end.max(range.end);
            &mut open.inlines
        };
        if let Some((start @ None, _)) = self.link.as_mut() {
            *start = Some(inlines.text.len());
        }
        inlines.push(s, style);
    }

    /// The inlines text currently goes to: the open table cell or block.
    fn inlines(&mut self) -> Option<&mut Inlines> {
        match self.table.as_mut().and_then(|t| t.cell.as_mut()) {
            Some(cell) => Some(cell),
            None => self.open.as_mut().map(|o| &mut o.inlines),
        }
    }

    fn end_link(&mut self) {
        let Some((Some(start), url)) = self.link.take() else {
            return;
        };
        if let Some(inlines) = self.inlines() {
            let end = inlines.text.len();
            if start < end {
                inlines.links.push(Link {
                    range: start..end,
                    url,
                });
            }
        }
    }

    fn event(&mut self, event: Event, range: Range<usize>) {
        match event {
            Event::Start(tag) => self.start_tag(tag, range),
            Event::End(tag) => self.end_tag(tag),
            Event::Text(s) => {
                let style = self.style();
                self.text(&s, style, range)
            }
            Event::Code(s) => {
                let style = self.style() | Style::CODE;
                self.text(&s, style, range)
            }
            Event::InlineMath(s) | Event::DisplayMath(s) => self.text(&s, Style::CODE, range),
            Event::Html(s) => {
                self.start(BlockKind::Html, range.clone());
                self.text(&s, Style::PLAIN, range)
            }
            Event::InlineHtml(s) => {
                let style = self.style() | Style::CODE;
                self.text(&s, style, range)
            }
            Event::FootnoteReference(s) => self.text(&format!("[^{s}]"), Style::LINK, range),
            Event::SoftBreak => self.text(" ", self.style(), range),
            Event::HardBreak => self.text("\n", Style::PLAIN, range),
            Event::Rule => {
                self.flush();
                self.push_block(BlockKind::Rule, range, Inlines::default());
            }
            Event::TaskListMarker(checked) => {
                let task = ListMarker::Task(checked);
                if self.marker.is_some() {
                    self.marker = Some(task);
                } else if let Some(Open {
                    kind: kind @ BlockKind::ListItem(_),
                    ..
                }) = self.open.as_mut()
                {
                    *kind = BlockKind::ListItem(task);
                }
            }
        }
    }

    fn start_tag(&mut self, tag: Tag, range: Range<usize>) {
        match tag {
            Tag::Paragraph => self.start(BlockKind::Paragraph, range),
            Tag::Heading { level, .. } => {
                self.flush();
                self.start(BlockKind::Heading(level as u8), range)
            }
            Tag::CodeBlock(kind) => {
                self.flush();
                let lang = match kind {
                    CodeBlockKind::Fenced(info) => {
                        info.split_whitespace().next().map(str::to_string)
                    }
                    CodeBlockKind::Indented => None,
                };
                self.start(BlockKind::CodeBlock { lang }, range)
            }
            Tag::HtmlBlock => {
                self.flush();
                self.start(BlockKind::Html, range)
            }
            Tag::BlockQuote(_) => {
                self.flush();
                self.quote = self.quote.saturating_add(1);
            }
            Tag::List(first) => {
                self.flush();
                self.lists.push(first);
            }
            Tag::Item => {
                self.flush();
                let marker = match self.lists.last_mut() {
                    Some(Some(n)) => {
                        *n += 1;
                        ListMarker::Number(*n - 1)
                    }
                    _ => ListMarker::Bullet,
                };
                self.marker = Some(marker);
                self.marker_range = range;
            }
            Tag::Table(aligns) => {
                self.flush();
                let aligns = aligns
                    .into_iter()
                    .map(|a| match a {
                        Alignment::None => Align::None,
                        Alignment::Left => Align::Left,
                        Alignment::Center => Align::Center,
                        Alignment::Right => Align::Right,
                    })
                    .collect();
                self.table = Some(TableBuilder {
                    table: Table {
                        aligns,
                        rows: Vec::new(),
                    },
                    range,
                    cell: None,
                });
            }
            Tag::TableHead | Tag::TableRow => {
                if let Some(t) = self.table.as_mut() {
                    t.table.rows.push(Vec::new());
                }
            }
            Tag::TableCell => {
                if let Some(t) = self.table.as_mut() {
                    t.cell = Some(Inlines::default());
                }
            }
            Tag::Emphasis => self.styles.push(Style::ITALIC),
            Tag::Strong => self.styles.push(Style::BOLD),
            Tag::Strikethrough => self.styles.push(Style::STRIKE),
            Tag::Link {
                link_type,
                dest_url,
                ..
            } => {
                self.styles.push(Style::LINK);
                let url = match link_type {
                    LinkType::Email => format!("mailto:{dest_url}"),
                    _ => dest_url.to_string(),
                };
                self.link = Some((None, url));
            }
            Tag::Image { .. } => self.styles.push(Style::LINK),
            Tag::Superscript | Tag::Subscript => self.styles.push(Style::PLAIN),
            Tag::FootnoteDefinition(_)
            | Tag::DefinitionList
            | Tag::DefinitionListTitle
            | Tag::DefinitionListDefinition
            | Tag::MetadataBlock(_) => self.flush(),
        }
    }

    fn end_tag(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph
            | TagEnd::Heading(_)
            | TagEnd::CodeBlock
            | TagEnd::HtmlBlock
            | TagEnd::FootnoteDefinition
            | TagEnd::DefinitionListTitle
            | TagEnd::DefinitionListDefinition
            | TagEnd::MetadataBlock(_) => self.flush(),
            TagEnd::BlockQuote(_) => {
                self.flush();
                self.quote = self.quote.saturating_sub(1);
            }
            TagEnd::List(_) => {
                self.flush();
                self.lists.pop();
            }
            TagEnd::Item => {
                self.flush();
                if let Some(marker) = self.marker.take() {
                    // Empty item: still show its marker.
                    let range = self.marker_range.clone();
                    self.push_block(BlockKind::ListItem(marker), range, Inlines::default());
                }
            }
            TagEnd::Table => {
                if let Some(t) = self.table.take() {
                    self.push_block(BlockKind::Table(t.table), t.range, Inlines::default());
                }
            }
            TagEnd::TableCell => {
                if let Some(t) = self.table.as_mut()
                    && let Some(cell) = t.cell.take()
                    && let Some(row) = t.table.rows.last_mut()
                {
                    row.push(cell);
                }
            }
            TagEnd::Link => {
                self.styles.pop();
                self.end_link();
            }
            TagEnd::Emphasis
            | TagEnd::Strong
            | TagEnd::Strikethrough
            | TagEnd::Image
            | TagEnd::Superscript
            | TagEnd::Subscript => {
                self.styles.pop();
            }
            TagEnd::TableHead | TagEnd::TableRow | TagEnd::DefinitionList => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(text: &str) -> Vec<(BlockKind, u8, u8, String)> {
        parse(text)
            .blocks
            .into_iter()
            .map(|b| (b.kind, b.depth, b.quote, b.inlines.text))
            .collect()
    }

    #[test]
    fn headings_and_paragraphs() {
        let blocks = parse("# Title\n\nSome *em* and **bold**.\n").blocks;
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].kind, BlockKind::Heading(1));
        assert_eq!(blocks[0].inlines.text, "Title");
        assert_eq!(blocks[0].range, 0..8);
        let p = &blocks[1];
        assert_eq!(p.inlines.text, "Some em and bold.");
        assert_eq!(p.inlines.spans.len(), 2);
        assert_eq!(p.inlines.spans[0].range, 5..7);
        assert_eq!(p.inlines.spans[0].style, Style::ITALIC);
        assert_eq!(p.inlines.spans[1].style, Style::BOLD);
        assert_eq!(
            &"# Title\n\nSome *em* and **bold**.\n"[p.range.clone()],
            "Some *em* and **bold**.\n"
        );
    }

    #[test]
    fn links_keep_their_url() {
        let text = "- See [the *docs*](a.md#x) and <me@x.org>.\n\n| [t](#y) |\n|---|\n\n[r]: https://r.io\n\n[ref][r]\n";
        let blocks = parse(text).blocks;
        let links = |ix: usize| -> Vec<(String, String)> {
            let inlines = blocks[ix].texts().next().unwrap();
            inlines
                .links
                .iter()
                .map(|l| (inlines.text[l.range.clone()].to_string(), l.url.clone()))
                .collect()
        };
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(
            links(0),
            vec![
                pair("the docs", "a.md#x"),
                pair("me@x.org", "mailto:me@x.org")
            ]
        );
        assert_eq!(links(1), vec![pair("t", "#y")]);
        assert_eq!(links(2), vec![pair("ref", "https://r.io")]);
    }

    #[test]
    fn nested_styles_make_separate_spans() {
        let b = &parse("***a*** `c`").blocks[0];
        assert_eq!(b.inlines.text, "a c");
        assert_eq!(b.inlines.spans[0].style, Style::BOLD | Style::ITALIC);
        assert_eq!(b.inlines.spans[1].style, Style::CODE);
    }

    #[test]
    fn tight_and_nested_lists_are_flat() {
        let got = kinds("- a\n  - b\n- [x] c\n\n1. one\n2. two\n");
        use BlockKind::ListItem as L;
        use ListMarker::*;
        assert_eq!(
            got,
            vec![
                (L(Bullet), 1, 0, "a".into()),
                (L(Bullet), 2, 0, "b".into()),
                (L(Task(true)), 1, 0, "c".into()),
                (L(Number(1)), 1, 0, "one".into()),
                (L(Number(2)), 1, 0, "two".into()),
            ]
        );
    }

    #[test]
    fn loose_item_second_paragraph_is_indented() {
        let got = kinds("- [ ] a\n\n  more\n");
        assert_eq!(
            got[0],
            (
                BlockKind::ListItem(ListMarker::Task(false)),
                1,
                0,
                "a".into()
            )
        );
        assert_eq!(got[1], (BlockKind::Paragraph, 1, 0, "more".into()));
    }

    #[test]
    fn empty_item_keeps_marker() {
        let got = kinds("-\n- b\n");
        assert_eq!(got[0].0, BlockKind::ListItem(ListMarker::Bullet));
        assert_eq!(got[0].3, "");
        assert_eq!(got[1].3, "b");
    }

    #[test]
    fn code_quote_rule() {
        let got = kinds("```rust\nfn x() {}\n```\n\n> quoted\n\n---\n");
        assert_eq!(
            got[0],
            (
                BlockKind::CodeBlock {
                    lang: Some("rust".into())
                },
                0,
                0,
                "fn x() {}".into()
            )
        );
        assert_eq!(got[1], (BlockKind::Paragraph, 0, 1, "quoted".into()));
        assert_eq!(got[2].0, BlockKind::Rule);
    }

    #[cfg(feature = "gfm")]
    #[test]
    fn table() {
        let blocks = parse("| a | **b** |\n|:--|--:|\n| 1 | 2 |\n").blocks;
        let BlockKind::Table(t) = &blocks[0].kind else {
            panic!("not a table: {:?}", blocks[0].kind)
        };
        assert_eq!(t.aligns, vec![Align::Left, Align::Right]);
        assert_eq!(t.rows.len(), 2);
        assert_eq!(t.rows[0][1].text, "b");
        assert_eq!(t.rows[0][1].spans[0].style, Style::BOLD);
        assert_eq!(t.rows[1][0].text, "1");
    }

    #[test]
    fn soft_break_is_space_hard_break_is_newline() {
        assert_eq!(parse("a\nb").blocks[0].inlines.text, "a b");
        assert_eq!(parse("a  \nb").blocks[0].inlines.text, "a\nb");
    }
}
