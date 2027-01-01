//! What the rules need to know about a text: its lines, and its headings,
//! lists and code blocks, read from the shared parse (`Parsed`).

use std::{borrow::Cow, iter::Peekable, ops::Range};

use mdi_markdown::{
    BlockRef, Parsed,
    model::{BlockKind, Mark, MarkKind},
};

pub(super) struct Doc<'a> {
    pub text: &'a str,
    /// For what the fields below don't hold (ids).
    pub parsed: &'a Parsed,
    /// Every piece of syntax, by start, outer first.
    pub marks: Vec<Mark>,
    /// The rules' options.
    pub opts: &'a crate::Options,
    /// Byte where each line starts. The empty "line" after a final `\n`
    /// is not one.
    line_starts: Vec<usize>,
    /// Where the last line ends, without its line break.
    last_end: usize,
    /// Per line: inside a code block or an HTML block.
    pub in_code: Vec<bool>,
    pub code_blocks: Vec<CodeBlock>,
    pub tables: Vec<Table>,
    /// The first line after the front matter (0 if none). Rules skip the
    /// lines before it, like markdownlint.
    pub body: usize,
    pub headings: Vec<Heading>,
    /// Top-level lists outside block quotes, trailing blank lines trimmed.
    pub lists: Vec<Range<usize>>,
    /// Every list item, nested and quoted ones too.
    pub items: Vec<Item>,
    /// Blank lines between two block quotes (MD028).
    pub quote_gaps: Vec<usize>,
    /// The first content (HTML comments aside) is `headings[0]`.
    pub starts_with_heading: bool,
    /// The front matter has a `title:` (MD025 counts it as an h1).
    pub front_matter_title: bool,
    /// The most blank lines in a row MD012 lets, if it is on.
    pub max_blanks: Option<u32>,
    pub prefers: Prefers,
}

/// The preferences that are on and change the same values as others.
#[derive(Clone, Copy, Default)]
pub(super) struct Prefers {
    /// MDI001.
    pub tags: bool,
    /// MDI003.
    #[cfg_attr(not(feature = "yaml"), allow(dead_code))]
    pub quotes: bool,
    /// MDI004.
    pub brackets: bool,
}

pub(super) struct Heading {
    pub level: u8,
    /// Trailing newline trimmed; a setext heading includes its underline.
    pub range: Range<usize>,
    /// `# Title`, not a setext `Title\n===`.
    pub atx: bool,
    /// Inside a list item or a block quote, where a "blank line" around it
    /// is not a plain empty line.
    pub nested: bool,
    /// Its text, markup dropped (`# **A**` -> `A`).
    pub text: Box<str>,
}

pub(super) struct CodeBlock {
    pub range: Range<usize>,
    pub fenced: bool,
    /// The language its fence names.
    pub lang: Option<Box<str>>,
    /// In a block quote, where a blank line is not a plain empty line.
    pub quoted: bool,
    pub in_list: bool,
}

pub(super) struct Table {
    pub range: Range<usize>,
    /// As a [`CodeBlock`]'s.
    pub quoted: bool,
}

pub(super) struct Item {
    /// `-`, `1.`
    pub marker: Range<usize>,
    pub ordered: bool,
    /// The items of one list share a number.
    pub list: usize,
    /// The end of its last block, nested lists included.
    pub end: usize,
    /// The item it is in (its index).
    pub parent: Option<usize>,
    /// Block quotes around it.
    pub quote: u8,
    /// In a footnote definition.
    pub footnote: bool,
}

impl<'a> Doc<'a> {
    /// `parsed` must be the parse of `text`.
    pub fn new(text: &'a str, parsed: &'a Parsed, opts: &'a crate::Options) -> Self {
        let mut line_starts = vec![];
        if !text.is_empty() {
            line_starts.push(0);
        }
        line_starts.extend(
            text.match_indices('\n')
                .map(|(i, _)| i + 1)
                .filter(|&i| i < text.len()),
        );
        let mut doc = Doc {
            text,
            parsed,
            marks: parsed.marks_in(0..text.len()).collect(),
            opts,
            last_end: line_starts
                .last()
                .map_or(0, |&s| mdi_markdown::lines::end(text, s)),
            in_code: vec![false; line_starts.len()],
            code_blocks: vec![],
            tables: vec![],
            line_starts,
            body: 0,
            headings: vec![],
            lists: vec![],
            items: vec![],
            quote_gaps: vec![],
            starts_with_heading: false,
            front_matter_title: false,
            max_blanks: None,
            prefers: Prefers::default(),
        };
        doc.scan(parsed);
        doc
    }

    fn scan(&mut self, parsed: &Parsed) {
        // Rules skip the front matter, like markdownlint.
        let base = mdi_markdown::front_matter::end(self.text).unwrap_or(0);
        self.body = if base < self.text.len() {
            self.line_of(base)
        } else {
            self.line_count()
        };
        self.front_matter_title = self.text[..base].lines().any(is_title_key);
        let mut first = true;
        let marks = std::mem::take(&mut self.marks);
        let is_marker = |m: &&Mark| m.kind == MarkKind::ListMarker && !m.range.is_empty();
        let mut markers = marks.iter().filter(is_marker).peekable();
        let mut items = Items::default();
        // The end of the last block, if quoted.
        let mut quoted = None;
        for b in parsed.blocks() {
            if b.quote > 0 {
                if let Some(end) = quoted {
                    let (from, to) = (self.line_of(end), self.line_of(b.range.start));
                    for line in from + 1..to {
                        if self.is_blank(line) {
                            self.quote_gaps.push(line);
                            // Another quote: its lists are new ones.
                            items.close(u8::MAX, b.quote - 1);
                        }
                    }
                }
                quoted = Some(b.range.start + self.text[b.range.clone()].trim_end().len());
            } else {
                quoted = None;
            }
            items.add(&b, self.text, &mut markers);
            let unseen = b.kind == BlockKind::Definition
                || b.kind == BlockKind::Html && b.inlines.text.trim_start().starts_with("<!--");
            if first && !unseen && !matches!(b.kind, BlockKind::FrontMatter { .. }) {
                first = false;
                self.starts_with_heading = matches!(b.kind, BlockKind::Heading(_));
            }
            match &b.kind {
                BlockKind::Heading(level) => self.headings.push(Heading {
                    level: *level,
                    atx: self.text[b.range.start..].trim_start().starts_with('#'),
                    range: self.trim_end(b.range.clone()),
                    nested: !b.is_top_level(),
                    text: {
                        let text = b.inlines.written();
                        text.split_whitespace().collect::<Vec<_>>().join(" ").into()
                    },
                }),
                BlockKind::CodeBlock { lang, fenced } => {
                    let range = self.trim_end(b.range.clone());
                    self.mark_code(&range);
                    self.code_blocks.push(CodeBlock {
                        range,
                        fenced: *fenced,
                        lang: lang.clone(),
                        quoted: b.quote > 0,
                        in_list: b.depth > 0,
                    });
                }
                _ if b.is_html() => {
                    let range = self.trim_end(b.range.clone());
                    self.mark_code(&range);
                }
                BlockKind::Details { .. }
                | BlockKind::DetailsEnd
                | BlockKind::Summary
                | BlockKind::SummaryEnd => {
                    let range = self.trim_end(b.range.clone());
                    self.mark_code(&range);
                }
                BlockKind::Table(_) => {
                    self.tables.push(Table {
                        range: self.trim_end(b.range.clone()),
                        quoted: b.quote > 0,
                    });
                }
                _ => {}
            }
        }
        self.items = items.found;
        for item in &mut self.items {
            let source = &self.text[item.marker.start..item.end];
            item.end = item.marker.start + source.trim_end().len();
        }
        drop(markers);
        self.marks = marks;
        // (The parser's lists run on over link definitions after them.)
        let mut items = self.items.iter().peekable();
        for mut list in parsed.lists() {
            let mut end = list.start;
            while let Some(item) = items.next_if(|i| i.marker.start < list.end) {
                end = end.max(item.end);
            }
            list.end = end.clamp(list.start, list.end);
            self.lists.push(list);
        }
    }

    /// The marks `picks` wants, merged into disjoint ranges, by start.
    pub fn covered(&self, picks: impl Fn(&Mark) -> bool) -> Vec<Range<usize>> {
        let marks = self.marks.iter().filter(|m| picks(m));
        merged(marks.map(|m| m.range.clone()))
    }

    /// The fenced code blocks.
    pub fn fences(&self) -> impl Iterator<Item = &CodeBlock> {
        self.code_blocks.iter().filter(|c| c.fenced)
    }

    fn trim_end(&self, range: Range<usize>) -> Range<usize> {
        let end = range.start + self.text[range.clone()].trim_end().len();
        range.start..end.max(range.start)
    }

    fn mark_code(&mut self, range: &Range<usize>) {
        if range.is_empty() {
            return;
        }
        for line in self.line_of(range.start)..=self.line_of(range.end - 1) {
            self.in_code[line] = true;
        }
    }

    pub fn line_count(&self) -> usize {
        self.line_starts.len()
    }

    /// The line holding byte `offset`.
    pub fn line_of(&self, offset: usize) -> usize {
        self.line_starts
            .partition_point(|&s| s <= offset)
            .saturating_sub(1)
    }

    pub fn line_start(&self, line: usize) -> usize {
        self.line_starts[line]
    }

    /// Bytes of `line`, without its `\n` or `\r\n` ([`mdi_markdown::lines`]).
    /// O(1): the next line's start gives the end (rules call this for
    /// every line, and for each mark in it).
    pub fn line_range(&self, line: usize) -> Range<usize> {
        let start = self.line_starts[line];
        let Some(&next) = self.line_starts.get(line + 1) else {
            return start..self.last_end;
        };
        let crlf = next >= start + 2 && self.text.as_bytes()[next - 2] == b'\r';
        start..next - 1 - usize::from(crlf)
    }

    pub fn line(&self, line: usize) -> &'a str {
        &self.text[self.line_range(line)]
    }

    pub fn is_blank(&self, line: usize) -> bool {
        // (Stops at the first character of most lines; `trim` reads both ends.)
        self.line(line).chars().all(char::is_whitespace)
    }

    /// The lines from `body` on that hold one of `needles`, in order. For
    /// what few lines have: one fast search of the text per needle, not a
    /// look at every line (`docs/performance.md`, "In use").
    pub fn lines_with(&self, needles: &[&str]) -> Vec<usize> {
        let mut lines = Vec::new();
        for needle in needles {
            let finder = memchr::memmem::Finder::new(needle);
            let mut line = self.body;
            while let Some(&start) = self.line_starts.get(line) {
                let Some(i) = finder.find(&self.text.as_bytes()[start..]) else {
                    break;
                };
                line = self.line_of(start + i);
                lines.push(line);
                line += 1;
            }
        }
        lines.sort_unstable();
        lines.dedup();
        lines
    }

    /// Blank, also but for `>`s and comments (or parts of one).
    pub fn is_empty(&self, line: usize) -> bool {
        let blank = |c: char| c.is_whitespace() || c == '>';
        without_comments(self.line(line))
            .trim_matches(blank)
            .is_empty()
    }

    /// The lines from the one holding `range.start` to the one holding its
    /// last byte.
    pub fn lines_of(&self, range: &Range<usize>) -> (usize, usize) {
        let first = self.line_of(range.start);
        (
            first,
            self.line_of(range.end.max(range.start + 1) - 1).max(first),
        )
    }
}

/// `ranges` (by start) as disjoint ones.
pub(super) fn merged(ranges: impl IntoIterator<Item = Range<usize>>) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    for range in ranges {
        match out.last_mut() {
            Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
            _ => out.push(range),
        }
    }
    out
}

/// A block whose text can hold links, emphasis...
pub(super) fn holds_text(kind: &BlockKind) -> bool {
    matches!(
        kind,
        BlockKind::Heading(_)
            | BlockKind::Paragraph
            | BlockKind::ListItem(_)
            | BlockKind::Table(_)
            | BlockKind::Footnote(_)
    )
}

/// Whether `range` touches one of `ranges` (disjoint, by start).
pub(super) fn touches(ranges: &[Range<usize>], range: &Range<usize>) -> bool {
    let next = ranges.partition_point(|r| r.end <= range.start);
    ranges.get(next).is_some_and(|r| r.start < range.end)
}

/// `line` without its comments, nor what continues on another line.
pub(super) fn without_comments(line: &str) -> Cow<'_, str> {
    let start = match (line.find("-->"), line.find("<!--")) {
        (Some(end), open) if open.is_none_or(|open| end < open) => end + 3,
        (_, None) => return Cow::Borrowed(line),
        _ => 0,
    };
    let mut out = String::new();
    let mut rest = &line[start..];
    while let Some(open) = rest.find("<!--") {
        out.push_str(&rest[..open]);
        let end = rest[open..].find("-->");
        rest = end.map_or("", |end| &rest[open + end + 3..]);
    }
    out.push_str(rest);
    Cow::Owned(out)
}

/// Finds which list each item is in: blocks come flat, with their depth.
#[derive(Default)]
struct Items {
    found: Vec<Item>,
    /// The items open at this point, outer first: depth, quote level, index
    /// in `found`.
    open: Vec<(u8, u8, usize)>,
    /// How many lists so far.
    lists: usize,
    /// The depth of the footnote definition we are in.
    footnote: Option<u8>,
}

impl Items {
    /// `markers`: those not used yet.
    fn add<'m>(
        &mut self,
        b: &BlockRef,
        text: &str,
        markers: &mut Peekable<impl Iterator<Item = &'m Mark>>,
    ) {
        let is_item = matches!(b.kind, BlockKind::ListItem(_));
        if matches!(b.kind, BlockKind::Footnote(_)) {
            self.close(b.depth, b.quote);
            self.footnote = Some(b.depth);
        } else if (self.footnote).is_some_and(|d| b.depth < d) {
            self.footnote = None;
        }
        self.close(b.depth.saturating_add(1), b.quote);
        if is_item {
            // (An empty item's range has the indentation too.)
            let source = &text[b.range.clone()];
            let start = b.range.start + source.len() - source.trim_start().len();
            let mut own = Vec::new();
            while let Some(m) = markers.next_if(|m| m.range.start <= start) {
                own.push(m.range.clone());
            }
            // Several: `- 1. a`, where only the innermost item has a block.
            for (i, marker) in own.iter().enumerate() {
                let outer = (own.len() - 1 - i).min(255) as u8;
                let depth = b.depth.saturating_sub(outer);
                self.open(marker.clone(), (depth, b.quote), text);
            }
        }
        for &(_, _, i) in &self.open {
            self.found[i].end = self.found[i].end.max(b.range.end);
        }
    }

    fn open(&mut self, marker: Range<usize>, (depth, quote): (u8, u8), text: &str) {
        self.close(depth.saturating_add(1), quote);
        // (In the footnote it would be deeper.)
        self.footnote = self.footnote.filter(|&d| depth > d);
        // A list also ends where the marker changes (`-` to `*`, `1.` to `1)`).
        let sign = |m: &Range<usize>| text.as_bytes()[m.end - 1];
        let before = self.open.last().filter(|o| (o.0, o.1) == (depth, quote));
        let before = before.map(|&(_, _, i)| &self.found[i]);
        let list = match before.filter(|i| sign(&i.marker) == sign(&marker)) {
            Some(item) => item.list,
            None => {
                self.lists += 1;
                self.lists
            }
        };
        self.close(depth, quote);
        let parent = self.open.last().map(|o| o.2);
        self.open.push((depth, quote, self.found.len()));
        self.found.push(Item {
            ordered: marker.len() > 1,
            end: marker.end,
            marker,
            list,
            parent,
            quote,
            footnote: self.footnote.is_some(),
        });
    }

    /// Closes the items at `depth` and deeper, and those in deeper quotes
    /// than `quote`.
    fn close(&mut self, depth: u8, quote: u8) {
        let ended = |&(d, q, _): &(u8, u8, usize)| d >= depth || q > quote;
        while self.open.last().is_some_and(ended) {
            self.open.pop();
        }
    }
}

/// markdownlint's MD025 `front_matter_title` default, `^\s*"?title"?\s*[:=]`
/// (any case).
fn is_title_key(line: &str) -> bool {
    let line = line.trim_start();
    let line = line.strip_prefix('"').unwrap_or(line);
    let Some(key) = line.get(..5) else {
        return false;
    };
    let rest = line[5..].strip_prefix('"').unwrap_or(&line[5..]);
    key.eq_ignore_ascii_case("title") && rest.trim_start().starts_with([':', '='])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Same as looking at every line.
    #[test]
    fn lines_with_a_needle() {
        let options = crate::Options::default();
        let pieces = ["a", "\t", "@", "://", ")[", "\n", "\n\n", "\r\n", "é"];
        let mut seed = 7usize;
        for n in 0..2000 {
            let mut text = String::from(if n % 4 == 0 { "---\na: @\n---\n" } else { "" });
            for _ in 0..n % 23 {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                text += pieces[(seed >> 33) % pieces.len()];
            }
            let parsed = mdi_markdown::parse(&text);
            let doc = Doc::new(&text, &parsed, &options);
            for needles in [&["\t"][..], &["://", "@"], &[")["]] {
                let plain: Vec<_> = (doc.body..doc.line_count())
                    .filter(|&l| needles.iter().any(|n| doc.line(l).contains(n)))
                    .collect();
                assert_eq!(doc.lines_with(needles), plain, "{text:?}");
            }
        }
    }
}
