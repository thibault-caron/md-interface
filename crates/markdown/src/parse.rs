//! Markdown text -> flat list of [`Block`]s, using `pulldown-cmark` (fast,
//! CommonMark-compliant, gives source ranges).
//!
//! [`parse`] does the whole text; `Parsed::reparse` (in `incremental.rs`)
//! re-parses only a window of it after an edit, via [`parse_window`].

use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};

use sum_tree::SumTree;

use pulldown_cmark::{
    Alignment, BrokenLink, CodeBlockKind, CowStr, Event, LinkType, Options, Parser, Tag, TagEnd,
};

use crate::blocks::{Content, Item, ItemMark, tree};
use crate::model::{
    Align, Block, BlockKind, Inlines, Link, ListMarker, Mark, MarkKind, Style, Table,
};

pub(crate) fn options() -> Options {
    #[allow(unused_mut)]
    let mut options = Options::empty();
    #[cfg(feature = "gfm")]
    {
        options |= Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS;
        options |= Options::ENABLE_STRIKETHROUGH;
    }
    options
}

/// A parsed document: its blocks and marks, plus what an incremental
/// re-parse needs. Stored as a sum tree; read through `blocks.rs`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parsed {
    pub(crate) tree: SumTree<Item>,
}

impl Default for Parsed {
    fn default() -> Self {
        parse("")
    }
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
    let items = crate::parallel::items(text)
        .unwrap_or_else(|| parse_window(text, &HashMap::new(), true).into_items());
    Parsed { tree: tree(items) }
}

/// A parsed slice of the text, before it is cut into [`Item`]s. Ranges are
/// in the slice.
pub(crate) struct Window {
    pub(crate) blocks: Vec<Block>,
    /// Sorted by start, outer first.
    pub(crate) marks: Vec<Mark>,
    /// Sorted by start.
    pub(crate) defs: Vec<RefDef>,
    pub(crate) len: usize,
    /// The `[labels]` used but not defined in the slice (normalized).
    pub(crate) asked: HashSet<String>,
}

impl Window {
    /// Item 0 (the text before the first block), then one item per block
    /// with the text after it. Marks and definitions go to the item they
    /// start in; every range becomes relative to its item.
    pub(crate) fn into_items(self) -> Vec<Item> {
        let starts: Vec<usize> = std::iter::once(0)
            .chain(self.blocks.iter().map(|b| b.range.start))
            .collect();
        let len = self.len;
        let mut marks = self.marks.into_iter().peekable();
        let mut defs = self.defs.into_iter().peekable();
        std::iter::once(None)
            .chain(self.blocks.into_iter().map(Some))
            .enumerate()
            .map(|(k, mut block)| {
                let (start, next) = (starts[k], starts.get(k + 1).copied());
                // Starts here, not in the next item. With an empty block
                // (`- ` before a code block) the next item gets it.
                let here = |pos: usize| next.is_none_or(|n| pos < n);
                if let Some(b) = &mut block {
                    b.range = b.range.start - start..b.range.end - start;
                }
                let marks = std::iter::from_fn(|| marks.next_if(|m| here(m.range.start)))
                    .map(|m| ItemMark::new(&m, start))
                    .collect();
                let defs = std::iter::from_fn(|| defs.next_if(|d| here(d.range.start)))
                    .map(|mut d| {
                        d.range = d.range.start - start..d.range.end - start;
                        d
                    })
                    .collect();
                Item::from(Content {
                    block,
                    len: next.unwrap_or(len) - start,
                    marks,
                    defs,
                })
            })
            .collect()
    }
}

/// Parses `window`, a slice of the text. `known_labels` are the reference
/// definitions found outside it (normalized label -> url), so `[label]`
/// inside it is still a link, to the right url. `at_start`: the slice
/// starts the text, so it may begin with front matter.
pub(crate) fn parse_window(
    window: &str,
    known_labels: &HashMap<String, String>,
    at_start: bool,
) -> Window {
    // pulldown-cmark reads the markdown after the front matter; its ranges
    // are shifted back by `base`.
    let base = if at_start {
        crate::front_matter::end(window).unwrap_or(0)
    } else {
        0
    };
    let shifted = |r: Range<usize>| r.start + base..r.end + base;
    let mut asked = HashSet::new();
    let callback = |link: BrokenLink| {
        let label = normalize_label(&link.reference);
        let url = known_labels.get(&label);
        asked.insert(label);
        url.map(|url| (CowStr::Borrowed(url.as_str()), CowStr::Borrowed("")))
    };
    let parser = Parser::new_with_broken_link_callback(&window[base..], options(), Some(callback));
    let mut defs: Vec<RefDef> = parser
        .reference_definitions()
        .iter()
        .map(|(label, def)| RefDef {
            range: shifted(def.span.clone()),
            label: normalize_label(label),
            url: def.dest.to_string(),
        })
        .collect();
    defs.sort_by_key(|d| d.range.start);

    let mut b = Builder {
        src: window,
        ..Builder::default()
    };
    if base > 0 {
        b.front_matter(base);
    }
    for (event, range) in parser.into_offset_iter() {
        b.event(event, shifted(range));
    }
    b.flush();
    for d in &defs {
        let range = b.trim_end(d.range.clone());
        b.mark(range, MarkKind::LinkUrl);
    }
    // Stable: marks starting at the same byte keep their order, outer first.
    b.marks.sort_by_key(|m| m.range.start);
    Window {
        blocks: b.blocks,
        defs,
        marks: b.marks,
        len: window.len(),
        asked,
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
struct Builder<'a> {
    /// The text being parsed.
    src: &'a str,
    blocks: Vec<Block>,
    marks: Vec<Mark>,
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

impl<'a> Builder<'a> {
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
                self.push_marker(marker, range.start);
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

    /// A list item whose first content is not a paragraph (code block,
    /// rule, table): its marker becomes an empty block at `at`, before it.
    fn push_marker(&mut self, marker: ListMarker, at: usize) {
        self.push_block(BlockKind::ListItem(marker), at..at, Inlines::default());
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

    /// The source text of `range`.
    fn src(&self, range: &Range<usize>) -> &'a str {
        &self.src[range.clone()]
    }

    /// `range` without its line break(s) at the end.
    fn trim_end(&self, range: Range<usize>) -> Range<usize> {
        let len = self.src(&range).trim_end_matches(['\n', '\r']).len();
        range.start..range.start + len
    }

    fn mark(&mut self, range: Range<usize>, kind: MarkKind) {
        if range.start < range.end {
            self.marks.push(Mark { range, kind });
        }
    }

    /// `kind` over `range`, with its first and last `n` bytes as delimiters
    /// (`**bold**`, `` `code` ``).
    fn mark_delimited(&mut self, range: Range<usize>, kind: MarkKind, n: usize) {
        self.mark(range.clone(), kind);
        if n > 0 && range.len() >= 2 * n {
            self.mark(range.start..range.start + n, MarkKind::Delimiter);
            self.mark(range.end - n..range.end, MarkKind::Delimiter);
        }
    }

    /// The heading, then its `#`s or setext underline as delimiters.
    fn mark_heading(&mut self, range: Range<usize>, level: u8) {
        let range = self.trim_end(range);
        let s = self.src(&range);
        self.mark(range.clone(), MarkKind::Heading(level));
        let indent = s.len() - s.trim_start_matches(' ').len();
        let hashes = s[indent..].len() - s[indent..].trim_start_matches('#').len();
        if hashes > 0 {
            let start = range.start + indent;
            self.mark(start..start + hashes, MarkKind::Delimiter);
        } else if let Some(nl) = s.rfind('\n') {
            self.mark(range.start + nl + 1..range.end, MarkKind::Delimiter);
        }
    }

    /// A fenced code block's opening and closing fence lines as delimiters.
    /// The front matter, bytes `0..end`: one block holding the lines
    /// between its delimiters, colored as a code block.
    fn front_matter(&mut self, end: usize) {
        let block = self.trim_end(0..end);
        self.mark(block.clone(), MarkKind::CodeBlock);
        let s = self.src(&block);
        let open = s.find('\n').unwrap_or(s.len());
        let close = s.rfind('\n').map_or(s.len(), |nl| nl + 1);
        self.mark(self.trim_end(0..open), MarkKind::Delimiter);
        self.mark(close..block.end, MarkKind::Delimiter);
        let content = (open + 1).min(close)..close;
        let text = self.src(&content).trim_end_matches(['\n', '\r']);
        self.start(BlockKind::FrontMatter, 0..end);
        self.text(text, Style::PLAIN, 0..end);
        self.flush();
    }

    fn mark_fences(&mut self, range: Range<usize>) {
        let s = self.src(&range);
        let first = s.find('\n').unwrap_or(s.len());
        self.mark(range.start..range.start + first, MarkKind::Delimiter);
        if let Some(nl) = s.rfind('\n') {
            let last = &s[nl + 1..];
            let fence = last.trim_start_matches([' ', '\t', '>']);
            if fence.starts_with("```") || fence.starts_with("~~~") {
                let start = range.start + nl + 1 + (last.len() - fence.len());
                self.mark(start..range.end, MarkKind::Delimiter);
            }
        }
    }

    /// `[text](url)`: the text as a link, `(url)` apart. Other links whole.
    fn mark_link(&mut self, range: Range<usize>, inline: bool) {
        let s = self.src(&range);
        if inline
            && s.ends_with(')')
            && let Some(i) = s.rfind("](")
        {
            self.mark(range.start..range.start + i + 1, MarkKind::Link);
            self.mark(range.start + i + 1..range.end, MarkKind::LinkUrl);
        } else {
            self.mark(range, MarkKind::Link);
        }
    }

    /// The `-` / `1.` that starts a list item.
    fn mark_list_marker(&mut self, range: &Range<usize>) {
        let s = self.src(range);
        let indent = s.len() - s.trim_start_matches([' ', '\t']).len();
        let rest = &s.as_bytes()[indent..];
        let len = match rest.first() {
            Some(b'-' | b'*' | b'+') => 1,
            _ => {
                let digits = rest.iter().take_while(|b| b.is_ascii_digit()).count();
                match rest.get(digits) {
                    Some(b'.' | b')') if digits > 0 => digits + 1,
                    _ => 0,
                }
            }
        };
        let start = range.start + indent;
        self.mark(start..start + len, MarkKind::ListMarker);
    }

    /// The `>` of a quote at nesting `depth`: the first one in its range,
    /// then on each next line the `depth`-th one of the leading `> > `.
    fn mark_quote(&mut self, range: &Range<usize>, depth: u8) {
        let mut line_start = range.start;
        for (n, line) in self.src(range).split_inclusive('\n').enumerate() {
            let depth = if n == 0 { 1 } else { depth };
            let mut seen = 0;
            for (i, b) in line.bytes().enumerate() {
                match b {
                    b' ' | b'\t' => {}
                    b'>' => {
                        seen += 1;
                        if seen == depth {
                            let at = line_start + i;
                            self.mark(at..at + 1, MarkKind::QuoteMarker);
                            break;
                        }
                    }
                    _ => break,
                }
            }
            line_start += line.len();
        }
    }

    /// The header row, the pipes, and the `|---|` row.
    fn mark_table(&mut self, range: Range<usize>) {
        let range = self.trim_end(range);
        let s = self.src(&range);
        let head = s.find('\n').unwrap_or(s.len());
        self.mark(range.start..range.start + head, MarkKind::TableHeader);
        let mut prev = 0;
        for (i, b) in s.bytes().enumerate() {
            if b == b'|' && prev != b'\\' {
                self.mark(range.start + i..range.start + i + 1, MarkKind::Delimiter);
            }
            prev = b;
        }
        if head < s.len() {
            let row = &s[head + 1..];
            let row_len = row.find('\n').unwrap_or(row.len());
            let start = range.start + head + 1;
            self.mark(start..start + row_len, MarkKind::Delimiter);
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
                let ticks = self.src(&range).bytes().take_while(|&b| b == b'`').count();
                self.mark_delimited(range.clone(), MarkKind::Code, ticks);
                let style = self.style() | Style::CODE;
                self.text(&s, style, range)
            }
            Event::InlineMath(s) | Event::DisplayMath(s) => self.text(&s, Style::CODE, range),
            Event::Html(s) => {
                self.start(BlockKind::Html, range.clone());
                self.text(&s, Style::PLAIN, range)
            }
            Event::InlineHtml(s) => {
                self.mark(range.clone(), MarkKind::Html);
                if is_line_break(&s) {
                    return self.text("\n", Style::PLAIN, range);
                }
                let style = self.style() | Style::CODE | Style::HTML;
                self.text(&s, style, range)
            }
            Event::FootnoteReference(s) => self.text(&format!("[^{s}]"), Style::LINK, range),
            Event::SoftBreak => self.text(" ", self.style(), range),
            Event::HardBreak => self.text("\n", Style::PLAIN, range),
            Event::Rule => {
                let rule = self.trim_end(range.clone());
                self.mark(rule, MarkKind::Rule);
                self.flush();
                if let Some(marker) = self.marker.take() {
                    self.push_marker(marker, range.start);
                }
                self.push_block(BlockKind::Rule, range, Inlines::default());
            }
            Event::TaskListMarker(checked) => {
                let marker = self.trim_end(range.clone());
                self.mark(marker, MarkKind::TaskMarker);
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
                self.mark_heading(range.clone(), level as u8);
                self.flush();
                self.start(BlockKind::Heading(level as u8), range)
            }
            Tag::CodeBlock(kind) => {
                let block = self.trim_end(range.clone());
                self.mark(block.clone(), MarkKind::CodeBlock);
                if matches!(kind, CodeBlockKind::Fenced(_)) {
                    self.mark_fences(block);
                }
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
                let block = self.trim_end(range.clone());
                self.mark(block, MarkKind::Html);
                self.flush();
                self.start(BlockKind::Html, range)
            }
            Tag::BlockQuote(_) => {
                self.flush();
                self.quote = self.quote.saturating_add(1);
                self.mark_quote(&range, self.quote);
            }
            Tag::List(first) => {
                self.flush();
                self.lists.push(first);
            }
            Tag::Item => {
                self.mark_list_marker(&range);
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
                self.mark_table(range.clone());
                self.flush();
                if let Some(marker) = self.marker.take() {
                    self.push_marker(marker, range.start);
                }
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
            Tag::Emphasis => {
                self.mark_delimited(range, MarkKind::Emphasis, 1);
                self.styles.push(Style::ITALIC)
            }
            Tag::Strong => {
                self.mark_delimited(range, MarkKind::Strong, 2);
                self.styles.push(Style::BOLD)
            }
            Tag::Strikethrough => {
                let tildes = self.src(&range).bytes().take_while(|&b| b == b'~').count();
                self.mark_delimited(range, MarkKind::Strike, tildes);
                self.styles.push(Style::STRIKE)
            }
            Tag::Link {
                link_type,
                dest_url,
                ..
            } => {
                self.mark_link(range, link_type == LinkType::Inline);
                self.styles.push(Style::LINK);
                let url = match link_type {
                    LinkType::Email => format!("mailto:{dest_url}"),
                    _ => dest_url.to_string(),
                };
                self.link = Some((None, url));
            }
            Tag::Image { link_type, .. } => {
                self.mark_link(range, link_type == LinkType::Inline);
                self.styles.push(Style::LINK)
            }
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

/// `<br>`, `<br/>`, `<br />` (any case): shown as a line break.
fn is_line_break(html: &str) -> bool {
    let Some(rest) = html.get(..3).filter(|t| t.eq_ignore_ascii_case("<br")) else {
        return false;
    };
    let rest = html[rest.len()..].trim_start();
    matches!(rest.strip_suffix('>').map(str::trim_end), Some("" | "/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(text: &str) -> Vec<(BlockKind, u8, u8, String)> {
        parse(text)
            .blocks()
            .map(|b| (b.kind.clone(), b.depth, b.quote, b.inlines.text.clone()))
            .collect()
    }

    #[test]
    fn headings_and_paragraphs() {
        let doc = parse("# Title\n\nSome *em* and **bold**.\n");
        let blocks: Vec<_> = doc.blocks().collect();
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
    fn br_is_a_line_break_and_titles_drop_tags() {
        let doc = parse("## 001 <br/>ONE: <span class=\"x\">The</span> Boy<BR >x <br />\n");
        let heading = doc.blocks().next().unwrap();
        assert_eq!(
            heading.inlines.text,
            "001 \nONE: <span class=\"x\">The</span> Boy\nx \n"
        );
        assert_eq!(heading.inlines.plain(), "001 ONE: The Boy x");
        assert!(!is_line_break("<brx>"));
        assert!(!is_line_break("<b>"));
    }

    #[test]
    fn links_keep_their_url() {
        let text = "- See [the *docs*](a.md#x) and <me@x.org>.\n\n| [t](#y) |\n|---|\n\n[r]: https://r.io\n\n[ref][r]\n";
        let doc = parse(text);
        let blocks: Vec<_> = doc.blocks().collect();
        let links = |ix: usize| -> Vec<(String, String)> {
            let inlines = blocks[ix].block.texts().next().unwrap();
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
        let doc = parse("***a*** `c`");
        let b = doc.block(0).unwrap();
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
        let doc = parse("| a | **b** |\n|:--|--:|\n| 1 | 2 |\n");
        let blocks: Vec<_> = doc.blocks().collect();
        let BlockKind::Table(t) = &blocks[0].kind else {
            panic!("not a table: {:?}", blocks[0].kind)
        };
        assert_eq!(t.aligns, vec![Align::Left, Align::Right]);
        assert_eq!(t.rows.len(), 2);
        assert_eq!(t.rows[0][1].text, "b");
        assert_eq!(t.rows[0][1].spans[0].style, Style::BOLD);
        assert_eq!(t.rows[1][0].text, "1");
    }

    /// The marks of `text` as `(kind, marked text)`.
    fn marks(text: &str) -> Vec<(MarkKind, &str)> {
        parse(text)
            .all_marks()
            .into_iter()
            .map(|m| (m.kind, &text[m.range]))
            .collect()
    }

    #[test]
    fn marks_inline_syntax() {
        use MarkKind::*;
        assert_eq!(
            marks("# Ti *t*\n"),
            vec![
                (Heading(1), "# Ti *t*"),
                (Delimiter, "#"),
                (Emphasis, "*t*"),
                (Delimiter, "*"),
                (Delimiter, "*"),
            ]
        );
        assert_eq!(
            marks("a **b** `c` <span>d</span> [e](f \"g\") <h@i.j>\n"),
            vec![
                (Strong, "**b**"),
                (Delimiter, "**"),
                (Delimiter, "**"),
                (Code, "`c`"),
                (Delimiter, "`"),
                (Delimiter, "`"),
                (Html, "<span>"),
                (Html, "</span>"),
                (Link, "[e]"),
                (LinkUrl, "(f \"g\")"),
                (Link, "<h@i.j>"),
            ]
        );
        assert_eq!(
            marks("Set\n===\n\n[r]: https://x\n"),
            vec![
                (Heading(1), "Set\n==="),
                (Delimiter, "==="),
                (LinkUrl, "[r]: https://x")
            ]
        );
    }

    #[test]
    fn front_matter_at_the_start_only() {
        use BlockKind::*;
        let blocks = kinds("---\ntitle: A\n---\n# H\n");
        assert_eq!(blocks[0], (FrontMatter, 0, 0, "title: A".into()));
        assert_eq!(blocks[1].0, Heading(1));
        assert_eq!(blocks.len(), 2);
        // Elsewhere, `---` / text / `---` is a rule and a setext heading.
        let blocks = kinds("x\n\n---\ntitle: A\n---\n");
        assert_eq!(blocks[1].0, Rule);
        assert_eq!(blocks[2].0, Heading(2));
        // Unclosed: markdown.
        assert_eq!(kinds("---\ntitle: A\n")[0].0, Rule);
        use MarkKind::{CodeBlock, Delimiter};
        assert_eq!(
            marks("+++\na = 1\n+++\n"),
            vec![
                (CodeBlock, "+++\na = 1\n+++"),
                (Delimiter, "+++"),
                (Delimiter, "+++")
            ]
        );
    }

    #[test]
    fn marks_block_syntax() {
        use MarkKind::*;
        assert_eq!(
            marks("- [x] a\n  1. b\n\n> q\n> > r\n\n---\n\n<div>\n\n```rs\nx\n```\n"),
            vec![
                (ListMarker, "-"),
                (TaskMarker, "[x]"),
                (ListMarker, "1."),
                (QuoteMarker, ">"),
                (QuoteMarker, ">"),
                (QuoteMarker, ">"),
                (Rule, "---"),
                (Html, "<div>"),
                (CodeBlock, "```rs\nx\n```"),
                (Delimiter, "```rs"),
                (Delimiter, "```"),
            ]
        );
    }

    #[cfg(feature = "gfm")]
    #[test]
    fn marks_gfm_syntax() {
        use MarkKind::*;
        assert_eq!(
            marks("| a | b |\n|---|---|\n| ~~c~~ | d |\n"),
            vec![
                (TableHeader, "| a | b |"),
                (Delimiter, "|"),
                (Delimiter, "|"),
                (Delimiter, "|"),
                (Delimiter, "|"),
                (Delimiter, "|---|---|"),
                (Delimiter, "|"),
                (Delimiter, "|"),
                (Delimiter, "|"),
                (Strike, "~~c~~"),
                (Delimiter, "~~"),
                (Delimiter, "~~"),
                (Delimiter, "|"),
                (Delimiter, "|"),
            ]
        );
    }

    #[test]
    fn marks_in_finds_what_overlaps() {
        let text = "# H\n\n- *a*\n- **b**\n\n```\ncode\n\nmore\n```\n\n> q **r**\n> > s\n\n| t | `u` |\n|---|---|\n\npara [l](u)\n";
        let parsed = parse(text);
        for start in 0..=text.len() {
            for end in start..=text.len() {
                let got: Vec<_> = parsed.marks_in(start..end).collect();
                let want: Vec<_> = parsed
                    .all_marks()
                    .into_iter()
                    .filter(|m| m.range.start < end && m.range.end > start)
                    .collect();
                assert_eq!(got, want, "{start}..{end}");
            }
        }
    }

    #[test]
    fn item_starting_with_a_rule_or_table_keeps_block_order() {
        for text in ["1. ---\n", "- | a |\n  |---|\n"] {
            let doc = parse(text);
            let blocks: Vec<_> = doc.blocks().collect();
            assert!(matches!(blocks[0].kind, BlockKind::ListItem(_)), "{text:?}");
            assert_eq!(
                blocks[0].range,
                blocks[1].range.start..blocks[1].range.start
            );
        }
    }

    #[test]
    fn soft_break_is_space_hard_break_is_newline() {
        assert_eq!(parse("a\nb").block(0).unwrap().inlines.text, "a b");
        assert_eq!(parse("a  \nb").block(0).unwrap().inlines.text, "a\nb");
    }
}
