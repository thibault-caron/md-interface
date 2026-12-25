//! The rules, following markdownlint's definitions and default options
//! (https://github.com/DavidAnson/markdownlint/blob/main/doc/Rules.md).
//! Ideas and definitions only, no code copied.

use std::ops::Range;

use super::{Detail, Fix, Insert, Rule, Sink, doc::Doc};

pub(super) static RULES: [Rule; 10] = [
    Rule {
        id: "MD001",
        alias: "heading-increment",
        tags: &["headings"],
        description: "Heading levels should only increment by one level at a time",
        check: md001,
    },
    Rule {
        id: "MD009",
        alias: "no-trailing-spaces",
        tags: &["whitespace"],
        description: "Trailing spaces",
        check: md009,
    },
    Rule {
        id: "MD010",
        alias: "no-hard-tabs",
        tags: &["whitespace", "hard_tab"],
        description: "Hard tabs",
        check: md010,
    },
    Rule {
        id: "MD012",
        alias: "no-multiple-blanks",
        tags: &["whitespace", "blank_lines"],
        description: "Multiple consecutive blank lines",
        check: md012,
    },
    Rule {
        id: "MD018",
        alias: "no-missing-space-atx",
        tags: &["headings", "atx", "spaces"],
        description: "No space after hash on atx style heading",
        check: md018,
    },
    Rule {
        id: "MD019",
        alias: "no-multiple-space-atx",
        tags: &["headings", "atx", "spaces"],
        description: "Multiple spaces after hash on atx style heading",
        check: md019,
    },
    Rule {
        id: "MD022",
        alias: "blanks-around-headings",
        tags: &["headings", "blank_lines"],
        description: "Headings should be surrounded by blank lines",
        check: md022,
    },
    Rule {
        id: "MD032",
        alias: "blanks-around-lists",
        tags: &["bullet", "ol", "blank_lines"],
        description: "Lists should be surrounded by blank lines",
        check: md032,
    },
    Rule {
        id: "MD040",
        alias: "fenced-code-language",
        tags: &["code", "language"],
        description: "Fenced code blocks should have a language specified",
        check: md040,
    },
    Rule {
        id: "MD047",
        alias: "single-trailing-newline",
        tags: &["blank_lines"],
        description: "Files should end with a single newline character",
        check: md047,
    },
];

/// markdownlint's MD009 `br_spaces` default: two trailing spaces are a
/// line break, not a mistake.
const BR_SPACES: usize = 2;
const BR_SPACES_EXPECTED: &str = "0 or 2";

/// MD022 / MD032: no blank line on `side` (`Above`, `Below`).
fn missing_blank(side: &'static str) -> Detail {
    Detail::Count {
        expected: "1",
        actual: 0,
        side: Some(side),
    }
}

fn md001(doc: &Doc, sink: &mut Sink) {
    let mut prev: Option<u8> = None;
    for h in &doc.headings {
        if let Some(p) = prev
            && h.level > p + 1
        {
            let detail = Detail::Level {
                expected: p + 1,
                actual: h.level,
            };
            sink.report(h.range.clone(), detail, None);
        }
        prev = Some(h.level);
    }
}

fn md009(doc: &Doc, sink: &mut Sink) {
    for line in doc.body..doc.line_count() {
        if doc.in_code[line] {
            continue;
        }
        let text = doc.line(line);
        let n = text.len() - text.trim_end_matches(' ').len();
        if n == 0 || (n == BR_SPACES && !text.trim().is_empty()) {
            continue;
        }
        let end = doc.line_range(line).end;
        let detail = Detail::Count {
            expected: BR_SPACES_EXPECTED,
            actual: n as u32,
            side: None,
        };
        sink.report(
            end - n..end,
            detail,
            Some(Fix::new(end - n..end, Insert::Nothing)),
        );
    }
}

fn md010(doc: &Doc, sink: &mut Sink) {
    // Code blocks too (`code_blocks: true`); each tab becomes one space
    // (`spaces_per_tab: 1`). In code and HTML blocks: reported, not fixed
    // (unlike markdownlint): a Makefile needs its tabs, and a tab-indented
    // code block would become a paragraph.
    for line in doc.body..doc.line_count() {
        let fixable = !doc.in_code[line];
        let start = doc.line_start(line);
        let bytes = doc.line(line).as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] != b'\t' {
                i += 1;
                continue;
            }
            let run = bytes[i..].iter().take_while(|&&b| b == b'\t').count();
            let range = start + i..start + i + run;
            let detail = Detail::Column(i as u32 + 1);
            let fix = fixable.then(|| Fix::new(range.clone(), Insert::Spaces(run as u32)));
            sink.report(range, detail, fix);
            i += run;
        }
    }
}

fn md012(doc: &Doc, sink: &mut Sink) {
    // `maximum: 1`; blank lines inside code blocks are fine.
    let mut run = 0;
    for line in doc.body..doc.line_count() {
        if doc.in_code[line] || !doc.is_blank(line) {
            run = 0;
            continue;
        }
        run += 1;
        if run > 1 {
            let detail = Detail::Count {
                expected: "1",
                actual: run,
                side: None,
            };
            let fix = Fix::new(whole_line(doc, line), Insert::Nothing);
            sink.report(doc.line_range(line), detail, Some(fix));
        }
    }
}

fn md018(doc: &Doc, sink: &mut Sink) {
    for line in doc.body..doc.line_count() {
        if doc.in_code[line] {
            continue;
        }
        let text = doc.line(line);
        let hashes = text.len() - text.trim_start_matches('#').len();
        let next = text[hashes..].chars().next();
        if hashes == 0 || next.is_none_or(|c| c == ' ' || c == '\t') {
            continue;
        }
        let at = doc.line_start(line) + hashes;
        sink.report(
            doc.line_range(line),
            Detail::None,
            Some(Fix::new(at..at, Insert::Spaces(1))),
        );
    }
}

fn md019(doc: &Doc, sink: &mut Sink) {
    for h in doc.headings.iter().filter(|h| h.atx) {
        let text = &doc.text[h.range.clone()];
        let indent = text.len() - text.trim_start().len();
        let after = &text[indent..];
        let hashes = after.len() - after.trim_start_matches('#').len();
        let rest = &after[hashes..];
        let spaces = rest.len() - rest.trim_start_matches([' ', '\t']).len();
        if spaces > 1 && spaces < rest.len() {
            let start = h.range.start + indent + hashes;
            let range = start..start + spaces;
            let fix = Fix::new(range.clone(), Insert::Spaces(1));
            sink.report(range, Detail::None, Some(fix));
        }
    }
}

fn md022(doc: &Doc, sink: &mut Sink) {
    // `lines_above: 1`, `lines_below: 1`.
    for h in doc.headings.iter().filter(|h| !h.nested) {
        blank_around(doc, sink, &h.range);
    }
}

fn md032(doc: &Doc, sink: &mut Sink) {
    for list in &doc.lists {
        blank_around(doc, sink, list);
    }
}

/// MD022 / MD032: the lines just before and after `range` must be blank
/// (or the start / end of the text; the front matter counts as outside). The fix inserts a blank line.
fn blank_around(doc: &Doc, sink: &mut Sink, range: &Range<usize>) {
    let (first, last) = doc.lines_of(range);
    let underline = doc.line_range(first).start..doc.line_range(last).end;
    if first > doc.body && !doc.is_blank(first - 1) {
        let at = doc.line_start(first);
        let fix = Fix::new(at..at, Insert::Newline);
        sink.report(underline.clone(), missing_blank("Above"), Some(fix));
    }
    if last + 1 < doc.line_count() && !doc.is_blank(last + 1) {
        let at = doc.line_start(last + 1);
        let fix = Fix::new(at..at, Insert::Newline);
        sink.report(underline, missing_blank("Below"), Some(fix));
    }
}

fn md040(doc: &Doc, sink: &mut Sink) {
    for (range, has_lang) in &doc.fences {
        if !has_lang {
            let line_end = doc.line_range(doc.line_of(range.start)).end;
            sink.report(range.start..line_end, Detail::None, None);
        }
    }
}

fn md047(doc: &Doc, sink: &mut Sink) {
    let len = doc.text.len();
    if len > 0 && !doc.text.ends_with('\n') {
        let last = doc.line_range(doc.line_count() - 1);
        sink.report(
            last,
            Detail::None,
            Some(Fix::new(len..len, Insert::Newline)),
        );
    }
}

/// `line` with its line break (`\n` or `\r\n`), to delete it. For the
/// last line (no break after it), the break before it.
fn whole_line(doc: &Doc, line: usize) -> Range<usize> {
    let range = doc.line_range(line);
    if let Some(next) = mdi_markdown::lines::next(doc.text, range.start) {
        range.start..next
    } else {
        let before = if doc.text[..range.start].ends_with("\r\n") {
            2
        } else {
            1
        };
        range.start.saturating_sub(before)..range.end
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{fixed, found};

    #[test]
    fn md001_heading_increment() {
        assert_eq!(
            found("# A\n\n### B\n\n## C\n\n#### D\n"),
            [("MD001", 3), ("MD001", 7)]
        );
        // The first heading may be any level.
        assert_eq!(found("## A\n\n### B\n"), []);
    }

    #[test]
    fn md009_trailing_spaces() {
        // Two spaces are a line break; one or three are not.
        assert_eq!(found("a  \nb\n"), []);
        assert_eq!(
            found("a \nb   \n  \n"),
            [("MD009", 1), ("MD009", 2), ("MD009", 3)]
        );
        assert_eq!(fixed("a \nb   \n"), "a\nb\n");
        // Not in code blocks.
        assert_eq!(found("```rs\nx   \n```\n"), []);
    }

    #[test]
    fn md010_hard_tabs() {
        assert_eq!(
            found("a\tb\n```rs\n\t\tx\n```\n"),
            [("MD010", 1), ("MD010", 3)]
        );
        assert_eq!(fixed("a\tb\n"), "a b\n");
        // B17: reported in code blocks, but not fixed there.
        let make = "```make\nall:\n\tcc x.c\n```\n";
        assert_eq!(found(make), [("MD010", 3)]);
        assert_eq!(fixed(make), make);
        assert_eq!(fixed("a\tb\n\n    \tx\n"), "a b\n\n    \tx\n");
    }

    #[test]
    fn md012_multiple_blanks() {
        assert_eq!(found("a\n\n\n\nb\n"), [("MD012", 3), ("MD012", 4)]);
        assert_eq!(fixed("a\n\n\n\nb\n"), "a\n\nb\n");
        assert_eq!(found("```rs\nx\n\n\ny\n```\n"), []);
        // A blank line holding spaces: deleted, not just trimmed (MD009).
        assert_eq!(fixed("a\n\n \n"), "a\n\n");
    }

    #[test]
    fn md018_md019_space_after_hash() {
        assert_eq!(found("#Title\n"), [("MD018", 1)]);
        assert_eq!(fixed("##Title\n"), "## Title\n");
        assert_eq!(found("#\n\n```sh\n#comment\n```\n"), []);
        assert_eq!(found("#  Title\n"), [("MD019", 1)]);
        assert_eq!(fixed("##   Title\n"), "## Title\n");
    }

    #[test]
    fn md022_blanks_around_headings() {
        assert_eq!(found("text\n# A\ntext\n"), [("MD022", 2), ("MD022", 2)]);
        assert_eq!(fixed("text\n# A\ntext\n"), "text\n\n# A\n\ntext\n");
        // Setext: the underline is part of the heading.
        assert_eq!(fixed("A\n===\ntext\n"), "A\n===\n\ntext\n");
        // Start and end of the text count as blank.
        assert_eq!(found("# A\n"), []);
    }

    #[test]
    fn md032_blanks_around_lists() {
        assert_eq!(found("text\n- a\n- b\n\ntext\n"), [("MD032", 2)]);
        assert_eq!(
            fixed("1. a\n2. b\n```rs\nx\n```\n"),
            "1. a\n2. b\n\n```rs\nx\n```\n"
        );
        // Nested lists are part of their parent.
        assert_eq!(found("- a\n  - b\n- c\n"), []);
    }

    #[test]
    fn md040_fence_language() {
        assert_eq!(found("```\nx\n```\n\n```rs\ny\n```\n"), [("MD040", 1)]);
        assert_eq!(found("    indented code\n"), []);
    }

    #[test]
    fn md047_final_newline() {
        assert_eq!(found("text"), [("MD047", 1)]);
        assert_eq!(fixed("text"), "text\n");
        assert_eq!(found(""), []);
    }
}
