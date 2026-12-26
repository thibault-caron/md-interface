//! What the rules need to know about a text: its lines, and its headings,
//! lists and code blocks, read from the shared parse (`Parsed`).

use std::ops::Range;

use mdi_markdown::{Parsed, model::BlockKind};

pub(super) struct Doc<'a> {
    pub text: &'a str,
    /// For what the fields below don't hold (marks: links, code, HTML).
    pub parsed: &'a Parsed,
    /// The rules' options.
    pub opts: &'a crate::Options,
    /// Byte where each line starts. The empty "line" after a final `\n`
    /// is not one.
    line_starts: Vec<usize>,
    /// Per line: inside a code block or an HTML block.
    pub in_code: Vec<bool>,
    /// Code blocks and tables (quoted ones too), for MD013's limits.
    pub code_blocks: Vec<Range<usize>>,
    pub tables: Vec<Range<usize>>,
    /// The first line after the front matter (0 if none). Rules skip the
    /// lines before it, like markdownlint.
    pub body: usize,
    pub headings: Vec<Heading>,
    /// Top-level lists outside block quotes, trailing blank lines trimmed.
    pub lists: Vec<Range<usize>>,
    /// Fenced code blocks: their range, and the language they name.
    pub fences: Vec<(Range<usize>, Option<Box<str>>)>,
    /// Fenced code blocks and tables outside block quotes (where a blank
    /// line is a plain empty line): for MD031, MD058.
    /// With whether they are in a list item.
    pub unquoted_fences: Vec<(Range<usize>, bool)>,
    pub unquoted_tables: Vec<Range<usize>>,
    /// The first content (HTML comments aside) is `headings[0]`.
    pub starts_with_heading: bool,
    /// The front matter has a `title:` (MD025 counts it as an h1).
    pub front_matter_title: bool,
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
            opts,
            in_code: vec![false; line_starts.len()],
            code_blocks: vec![],
            tables: vec![],
            line_starts,
            body: 0,
            headings: vec![],
            lists: vec![],
            fences: vec![],
            unquoted_fences: vec![],
            unquoted_tables: vec![],
            starts_with_heading: false,
            front_matter_title: false,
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
        for b in parsed.blocks() {
            let comment =
                b.kind == BlockKind::Html && b.inlines.text.trim_start().starts_with("<!--");
            if first && !comment && b.kind != BlockKind::FrontMatter {
                first = false;
                self.starts_with_heading = matches!(b.kind, BlockKind::Heading(_));
            }
            match &b.kind {
                BlockKind::Heading(level) => self.headings.push(Heading {
                    level: *level,
                    atx: self.text[b.range.start..].trim_start().starts_with('#'),
                    range: self.trim_end(b.range.clone()),
                    nested: b.depth > 0 || b.quote > 0,
                    text: {
                        let text = b.inlines.written();
                        text.split_whitespace().collect::<Vec<_>>().join(" ").into()
                    },
                }),
                BlockKind::CodeBlock { lang, fenced } => {
                    let range = self.trim_end(b.range.clone());
                    self.mark_code(&range);
                    self.code_blocks.push(range.clone());
                    if *fenced {
                        if b.quote == 0 {
                            self.unquoted_fences.push((range.clone(), b.depth > 0));
                        }
                        self.fences.push((range, lang.clone()));
                    }
                }
                BlockKind::Html
                | BlockKind::Details { .. }
                | BlockKind::DetailsEnd
                | BlockKind::Summary
                | BlockKind::SummaryEnd => {
                    let range = self.trim_end(b.range.clone());
                    self.mark_code(&range);
                }
                BlockKind::Table(_) => {
                    let range = self.trim_end(b.range.clone());
                    if b.quote == 0 {
                        self.unquoted_tables.push(range.clone());
                    }
                    self.tables.push(range);
                }
                _ => {}
            }
        }
        self.lists = parsed.lists().collect();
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
    /// every line, several times).
    pub fn line_range(&self, line: usize) -> Range<usize> {
        let start = self.line_starts[line];
        let Some(&next) = self.line_starts.get(line + 1) else {
            return start..mdi_markdown::lines::end(self.text, start);
        };
        let crlf = next >= start + 2 && self.text.as_bytes()[next - 2] == b'\r';
        start..next - 1 - usize::from(crlf)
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
