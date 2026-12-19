//! What the rules need to know about a text: its lines, and its headings,
//! lists and code blocks from one pulldown-cmark pass. Its own pass, not
//! `Parsed`: the flat preview model drops list boundaries and fence info.

use std::ops::Range;

use pulldown_cmark::{CodeBlockKind, Event, Parser, Tag, TagEnd};

pub(super) struct Doc<'a> {
    pub text: &'a str,
    /// Byte where each line starts. The empty "line" after a final `\n`
    /// is not one.
    line_starts: Vec<usize>,
    /// Per line: inside a code block or an HTML block.
    pub in_code: Vec<bool>,
    /// The first line after the front matter (0 if none). Rules skip the
    /// lines before it, like markdownlint.
    pub body: usize,
    pub headings: Vec<Heading>,
    /// Top-level lists outside block quotes, trailing blank lines trimmed.
    pub lists: Vec<Range<usize>>,
    /// Fenced code blocks: their range, and whether they name a language.
    pub fences: Vec<(Range<usize>, bool)>,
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
}

impl<'a> Doc<'a> {
    pub fn new(text: &'a str) -> Self {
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
            in_code: vec![false; line_starts.len()],
            line_starts,
            body: 0,
            headings: vec![],
            lists: vec![],
            fences: vec![],
        };
        doc.scan();
        doc
    }

    fn scan(&mut self) {
        let (mut lists, mut quotes) = (0usize, 0usize);
        // The markdown starts after the front matter; ranges shifted back.
        let base = crate::front_matter::end(self.text).unwrap_or(0);
        self.body = if base < self.text.len() {
            self.line_of(base)
        } else {
            self.line_count()
        };
        let parser = Parser::new_ext(&self.text[base..], crate::parse::options());
        for (event, range) in parser.into_offset_iter() {
            let range = range.start + base..range.end + base;
            match event {
                Event::Start(Tag::Heading { level, .. }) => self.headings.push(Heading {
                    level: level as u8,
                    atx: self.text[range.start..].trim_start().starts_with('#'),
                    range: self.trim_end(range),
                    nested: lists > 0 || quotes > 0,
                }),
                Event::Start(Tag::CodeBlock(kind)) => {
                    let range = self.trim_end(range);
                    self.mark_code(&range);
                    if let CodeBlockKind::Fenced(info) = kind {
                        self.fences.push((range, !info.trim().is_empty()));
                    }
                }
                Event::Start(Tag::HtmlBlock) => {
                    let range = self.trim_end(range);
                    self.mark_code(&range);
                }
                Event::Start(Tag::List(_)) => {
                    if lists == 0 && quotes == 0 {
                        self.lists.push(self.trim_end(range));
                    }
                    lists += 1;
                }
                Event::End(TagEnd::List(_)) => lists -= 1,
                Event::Start(Tag::BlockQuote(_)) => quotes += 1,
                Event::End(TagEnd::BlockQuote(_)) => quotes -= 1,
                _ => {}
            }
        }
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

    /// Bytes of `line`, without its `\n`.
    pub fn line_range(&self, line: usize) -> Range<usize> {
        let start = self.line_starts[line];
        let end = match self.line_starts.get(line + 1) {
            Some(&next) => next - 1,
            None => self.text.strip_suffix('\n').unwrap_or(self.text).len(),
        };
        start..end.max(start)
    }

    pub fn line(&self, line: usize) -> &'a str {
        &self.text[self.line_range(line)]
    }

    pub fn is_blank(&self, line: usize) -> bool {
        self.line(line).trim().is_empty()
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
