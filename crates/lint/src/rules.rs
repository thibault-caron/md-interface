//! The rules, following markdownlint's definitions and default options
//! (https://github.com/DavidAnson/markdownlint/blob/main/doc/Rules.md).
//! Ideas and definitions only, no code copied.

use std::ops::Range;

use mdi_markdown::{anchor::percent_decode, model::MarkKind};

mod dates;
mod headings;
mod inline;
mod links;
mod lists;
mod names;
mod preferences;
#[cfg(test)]
mod structure_tests;
mod style;
#[cfg(test)]
mod style_tests;
mod tables;
#[cfg(feature = "yaml")]
mod yaml;

use super::{
    Detail, Fix, Insert, Rule, Sink,
    doc::{CodeBlock, Doc},
};

pub(super) static RULES: [Rule; 59] = [
    Rule {
        id: "MD001",
        aliases: &["heading-increment"],
        tags: &["headings"],
        description: "Heading levels should only increment by one level at a time",
        check: md001,
    },
    Rule {
        id: "MD003",
        aliases: &["heading-style"],
        tags: &["headings"],
        description: "Heading style",
        check: headings::md003,
    },
    Rule {
        id: "MD004",
        aliases: &["ul-style"],
        tags: &["bullet", "ul"],
        description: "Unordered list style",
        check: style::md004,
    },
    Rule {
        id: "MD005",
        aliases: &["list-indent"],
        tags: &["bullet", "ul", "indentation"],
        description: "Inconsistent indentation for list items at the same level",
        check: lists::md005,
    },
    Rule {
        id: "MD007",
        aliases: &["ul-indent"],
        tags: &["bullet", "ul", "indentation"],
        description: "Unordered list indentation",
        check: lists::md007,
    },
    Rule {
        id: "MD009",
        aliases: &["no-trailing-spaces"],
        tags: &["whitespace"],
        description: "Trailing spaces",
        check: md009,
    },
    Rule {
        id: "MD010",
        aliases: &["no-hard-tabs"],
        tags: &["whitespace", "hard_tab"],
        description: "Hard tabs",
        check: md010,
    },
    Rule {
        id: "MD011",
        aliases: &["no-reversed-links"],
        tags: &["links"],
        description: "Reversed link syntax",
        check: links::md011,
    },
    Rule {
        id: "MD012",
        aliases: &["no-multiple-blanks"],
        tags: &["whitespace", "blank_lines"],
        description: "Multiple consecutive blank lines",
        check: md012,
    },
    Rule {
        id: "MD013",
        aliases: &["line-length"],
        tags: &["line_length"],
        description: "Line length",
        check: md013,
    },
    Rule {
        id: "MD014",
        aliases: &["commands-show-output"],
        tags: &["code"],
        description: "Dollar signs used before commands without showing output",
        check: style::md014,
    },
    Rule {
        id: "MD018",
        aliases: &["no-missing-space-atx"],
        tags: &["headings", "atx", "spaces"],
        description: "No space after hash on atx style heading",
        check: md018,
    },
    Rule {
        id: "MD019",
        aliases: &["no-multiple-space-atx"],
        tags: &["headings", "atx", "spaces"],
        description: "Multiple spaces after hash on atx style heading",
        check: md019,
    },
    Rule {
        id: "MD020",
        aliases: &["no-missing-space-closed-atx"],
        tags: &["headings", "atx_closed", "spaces"],
        description: "No space inside hashes on closed atx style heading",
        check: headings::md020,
    },
    Rule {
        id: "MD021",
        aliases: &["no-multiple-space-closed-atx"],
        tags: &["headings", "atx_closed", "spaces"],
        description: "Multiple spaces inside hashes on closed atx style heading",
        check: headings::md021,
    },
    Rule {
        id: "MD022",
        aliases: &["blanks-around-headings"],
        tags: &["headings", "blank_lines"],
        description: "Headings should be surrounded by blank lines",
        check: md022,
    },
    Rule {
        id: "MD023",
        aliases: &["heading-start-left"],
        tags: &["headings", "spaces"],
        description: "Headings must start at the beginning of the line",
        check: headings::md023,
    },
    Rule {
        id: "MD024",
        aliases: &["no-duplicate-heading"],
        tags: &["headings"],
        description: "Multiple headings with the same content",
        check: md024,
    },
    Rule {
        id: "MD025",
        aliases: &["single-title", "single-h1"],
        tags: &["headings"],
        description: "Multiple top-level headings in the same document",
        check: md025,
    },
    Rule {
        id: "MD026",
        aliases: &["no-trailing-punctuation"],
        tags: &["headings"],
        description: "Trailing punctuation in heading",
        check: headings::md026,
    },
    Rule {
        id: "MD027",
        aliases: &["no-multiple-space-blockquote"],
        tags: &["blockquote", "whitespace", "indentation"],
        description: "Multiple spaces after blockquote symbol",
        check: style::md027,
    },
    Rule {
        id: "MD028",
        aliases: &["no-blanks-blockquote"],
        tags: &["blockquote", "whitespace"],
        description: "Blank line inside blockquote",
        check: style::md028,
    },
    Rule {
        id: "MD029",
        aliases: &["ol-prefix"],
        tags: &["ol"],
        description: "Ordered list item prefix",
        check: style::md029,
    },
    Rule {
        id: "MD030",
        aliases: &["list-marker-space"],
        tags: &["ol", "ul", "whitespace"],
        description: "Spaces after list markers",
        check: style::md030,
    },
    Rule {
        id: "MD031",
        aliases: &["blanks-around-fences"],
        tags: &["code", "blank_lines"],
        description: "Fenced code blocks should be surrounded by blank lines",
        check: md031,
    },
    Rule {
        id: "MD032",
        aliases: &["blanks-around-lists"],
        tags: &["bullet", "ul", "ol", "blank_lines"],
        description: "Lists should be surrounded by blank lines",
        check: md032,
    },
    Rule {
        id: "MD033",
        aliases: &["no-inline-html"],
        tags: &["html"],
        description: "Inline HTML",
        check: inline::md033,
    },
    Rule {
        id: "MD034",
        aliases: &["no-bare-urls"],
        tags: &["links", "url"],
        description: "Bare URL used",
        check: md034,
    },
    Rule {
        id: "MD035",
        aliases: &["hr-style"],
        tags: &["hr"],
        description: "Horizontal rule style",
        check: style::md035,
    },
    Rule {
        id: "MD036",
        aliases: &["no-emphasis-as-heading"],
        tags: &["headings", "emphasis"],
        description: "Emphasis used instead of a heading",
        check: headings::md036,
    },
    Rule {
        id: "MD037",
        aliases: &["no-space-in-emphasis"],
        tags: &["whitespace", "emphasis"],
        description: "Spaces inside emphasis markers",
        check: inline::md037,
    },
    Rule {
        id: "MD038",
        aliases: &["no-space-in-code"],
        tags: &["whitespace", "code"],
        description: "Spaces inside code span elements",
        check: inline::md038,
    },
    Rule {
        id: "MD039",
        aliases: &["no-space-in-links"],
        tags: &["whitespace", "links"],
        description: "Spaces inside link text",
        check: inline::md039,
    },
    Rule {
        id: "MD040",
        aliases: &["fenced-code-language"],
        tags: &["code", "language"],
        description: "Fenced code blocks should have a language specified",
        check: md040,
    },
    Rule {
        id: "MD041",
        aliases: &["first-line-heading", "first-line-h1"],
        tags: &["headings"],
        description: "First line in a file should be a top-level heading",
        check: headings::md041,
    },
    Rule {
        id: "MD042",
        aliases: &["no-empty-links"],
        tags: &["links"],
        description: "No empty links",
        check: inline::md042,
    },
    Rule {
        id: "MD043",
        aliases: &["required-headings"],
        tags: &["headings"],
        description: "Required heading structure",
        check: headings::md043,
    },
    Rule {
        id: "MD044",
        aliases: &["proper-names"],
        tags: &["spelling"],
        description: "Proper names should have the correct capitalization",
        check: names::md044,
    },
    Rule {
        id: "MD045",
        aliases: &["no-alt-text"],
        tags: &["accessibility", "images"],
        description: "Images should have alternate text (alt text)",
        check: inline::md045,
    },
    Rule {
        id: "MD046",
        aliases: &["code-block-style"],
        tags: &["code"],
        description: "Code block style",
        check: style::md046,
    },
    Rule {
        id: "MD047",
        aliases: &["single-trailing-newline"],
        tags: &["blank_lines"],
        description: "Files should end with a single newline character",
        check: md047,
    },
    Rule {
        id: "MD048",
        aliases: &["code-fence-style"],
        tags: &["code"],
        description: "Code fence style",
        check: style::md048,
    },
    Rule {
        id: "MD049",
        aliases: &["emphasis-style"],
        tags: &["emphasis"],
        description: "Emphasis style",
        check: inline::md049,
    },
    Rule {
        id: "MD050",
        aliases: &["strong-style"],
        tags: &["emphasis"],
        description: "Strong style",
        check: inline::md050,
    },
    Rule {
        id: "MD051",
        aliases: &["link-fragments"],
        tags: &["links"],
        description: "Link fragments should be valid",
        check: md051,
    },
    Rule {
        id: "MD052",
        aliases: &["reference-links-images"],
        tags: &["images", "links"],
        description: "Reference links and images should use a label that is defined",
        check: links::md052,
    },
    Rule {
        id: "MD053",
        aliases: &["link-image-reference-definitions"],
        tags: &["images", "links"],
        description: "Link and image reference definitions should be needed",
        check: links::md053,
    },
    Rule {
        id: "MD054",
        aliases: &["link-image-style"],
        tags: &["images", "links"],
        description: "Link and image style",
        check: links::md054,
    },
    Rule {
        id: "MD055",
        aliases: &["table-pipe-style"],
        tags: &["table"],
        description: "Table pipe style",
        check: tables::md055,
    },
    Rule {
        id: "MD056",
        aliases: &["table-column-count"],
        tags: &["table"],
        description: "Table column count",
        check: tables::md056,
    },
    Rule {
        id: "MD058",
        aliases: &["blanks-around-tables"],
        tags: &["table"],
        description: "Tables should be surrounded by blank lines",
        check: md058,
    },
    Rule {
        id: "MD059",
        aliases: &["descriptive-link-text"],
        tags: &["accessibility", "links"],
        description: "Link text should be descriptive",
        check: links::md059,
    },
    Rule {
        id: "MD060",
        aliases: &["table-column-style"],
        tags: &["table"],
        description: "Table column style",
        check: tables::md060,
    },
    Rule {
        id: "MDI001",
        aliases: &["front-matter-tags"],
        tags: &[crate::PREFERENCES],
        description: "Tags should have no spaces or special characters",
        check: preferences::mdi001,
    },
    Rule {
        id: "MDI002",
        aliases: &["front-matter-lists"],
        tags: &[crate::PREFERENCES],
        description: "Front matter lists should be on one line",
        check: preferences::mdi002,
    },
    Rule {
        id: "MDI003",
        aliases: &["front-matter-quotes"],
        tags: &[crate::PREFERENCES],
        description: "Front matter links and tags with # need quotes",
        check: preferences::mdi003,
    },
    Rule {
        id: "MDI004",
        aliases: &["link-target-brackets"],
        tags: &[crate::PREFERENCES],
        description: "Link targets with spaces should be in <>",
        check: preferences::mdi004,
    },
    Rule {
        id: "MDI005",
        aliases: &["front-matter-yaml"],
        tags: &["front_matter"],
        description: "Front matter should be valid YAML",
        #[cfg(feature = "yaml")]
        check: yaml::mdi005,
        #[cfg(not(feature = "yaml"))]
        check: |_, _| {},
    },
    Rule {
        id: "MDI006",
        aliases: &["front-matter-dates"],
        tags: &[crate::PREFERENCES],
        description: "Front matter dates should be YYYY-MM-DD",
        check: dates::mdi006,
    },
];

fn md001(doc: &Doc, sink: &mut Sink) {
    // A front matter `title:` is the h1.
    let title = doc.front_matter_title && doc.opts.increment_front_matter_title;
    let mut prev: Option<u8> = title.then_some(1);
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

/// A heading repeating an earlier one's text: any earlier one, or with
/// `siblings_only` one under the same parent heading. No fix (the user
/// picks a name).
fn md024(doc: &Doc, sink: &mut Sink) {
    use std::collections::HashSet;
    if !doc.opts.siblings_only {
        let mut seen = HashSet::new();
        for h in &doc.headings {
            if !seen.insert(&*h.text) {
                sink.report(h.range.clone(), Detail::None, None);
            }
        }
        return;
    }
    // The open sections, each with its children's texts; the first is the
    // document (level 0).
    let mut open: Vec<(u8, HashSet<&str>)> = vec![(0, HashSet::new())];
    for h in &doc.headings {
        while open.last().is_some_and(|(level, _)| *level >= h.level) {
            open.pop();
        }
        let (_, siblings) = open.last_mut().expect("the document stays open");
        if !siblings.insert(&*h.text) {
            sink.report(h.range.clone(), Detail::None, None);
        }
        open.push((h.level, HashSet::new()));
    }
}

/// The document has a title when its first content is a heading of
/// `level` (1; HTML comments aside) or its front matter has `title:`; any
/// other heading of that level is then reported. No fix.
fn md025(doc: &Doc, sink: &mut Sink) {
    let level = doc.opts.title_level;
    let front_title = doc.front_matter_title && doc.opts.front_matter_title;
    let first_is_title = doc.starts_with_heading && doc.headings[0].level == level;
    if !first_is_title && !front_title {
        return;
    }
    let skip = usize::from(first_is_title && !front_title);
    for h in doc.headings.iter().skip(skip).filter(|h| h.level == level) {
        sink.report(h.range.clone(), Detail::None, None);
    }
}

/// `br_spaces` (2) trailing spaces are a line break, not a mistake (none
/// under 2). With `strict`, only where they make one: a text line follows.
fn md009(doc: &Doc, sink: &mut Sink) {
    let br = doc.opts.br_spaces as usize;
    for line in doc.body..doc.line_count() {
        if doc.in_code[line] {
            continue;
        }
        let text = doc.line(line);
        let n = text.len() - text.trim_end_matches(' ').len();
        let breaks = || {
            !doc.opts.br_strict
                || (line + 1 < doc.line_count()
                    && !doc.is_blank(line + 1)
                    && !doc.in_code[line + 1])
        };
        if n == 0 || (br >= 2 && n == br && !text.trim().is_empty() && breaks()) {
            continue;
        }
        let end = doc.line_range(line).end;
        let detail = Detail::BrSpaces {
            br: br as u32,
            actual: n as u32,
        };
        // `a\ `: a `\` at the end of the line would be a line break.
        let fix = (!links::is_escaped(text, text.len() - n))
            .then(|| Fix::new(end - n..end, Insert::Nothing));
        sink.report(end - n..end, detail, fix);
    }
}

fn md010(doc: &Doc, sink: &mut Sink) {
    // Code blocks too (`code_blocks`, default on); each tab becomes
    // `spaces_per_tab` (1) spaces. In code and HTML blocks: reported, not fixed
    // (unlike markdownlint): a Makefile needs its tabs, and a tab-indented
    // code block would become a paragraph.
    // Tabs in a line's indentation, quote or list markers go to the next
    // multiple of 4 columns instead (what a tab means there): fewer spaces
    // would move an item or a paragraph out of its list.
    // At the end of a line, all the spaces there go: two would be a line
    // break (so would a `\` left at the end: no fix).
    let spaces = doc.opts.spaces_per_tab;
    for line in doc.lines_with(&["\t"]) {
        if doc.in_code[line] && !doc.opts.tabs_in_code {
            continue;
        }
        let fixable = !doc.in_code[line];
        let start = doc.line_start(line);
        let text = doc.line(line);
        let bytes = text.as_bytes();
        let content = text.trim_end_matches([' ', '\t']).len();
        let mut i = 0;
        while let Some(skip) = memchr::memchr(b'\t', &bytes[i..]) {
            i += skip;
            let run = bytes[i..].iter().take_while(|&&b| b == b'\t').count();
            let range = start + i..start + i + run;
            let detail = Detail::Column(i as u32 + 1);
            let fix = match block_column(&bytes[..i]) {
                _ if !fixable => None,
                Some(column) => {
                    let width = run as u32 * 4 - column % 4;
                    Some(Fix::new(range.clone(), Insert::Spaces(width)))
                }
                None if i >= content => (!links::is_escaped(text, content))
                    .then(|| Fix::new(start + content..start + text.len(), Insert::Nothing)),
                None => Some(Fix::new(range.clone(), Insert::Spaces(run as u32 * spaces))),
            };
            sink.report(range, detail, fix);
            i += run;
        }
    }
}

/// The column after `prefix`, the start of a line, if it holds only what
/// can place a block: indentation, `>`, list markers.
fn block_column(prefix: &[u8]) -> Option<u32> {
    prefix.iter().try_fold(0, |column, b| match b {
        b'\t' => Some(column + 4 - column % 4),
        b' ' | b'>' | b'-' | b'+' | b'*' | b'.' | b')' | b'0'..=b'9' => Some(column + 1),
        _ => None,
    })
}

fn md012(doc: &Doc, sink: &mut Sink) {
    // `maximum` (1); blank lines inside code blocks are fine.
    let max = doc.opts.max_blanks;
    let mut run = 0;
    for line in doc.body..doc.line_count() {
        if doc.in_code[line] || !doc.is_blank(line) {
            run = 0;
            continue;
        }
        run += 1;
        if run > max {
            let detail = Detail::Count {
                expected: max,
                actual: run,
                side: None,
            };
            let fix = Fix::new(whole_line(doc, line), Insert::Nothing);
            sink.report(doc.line_range(line), detail, Some(fix));
        }
    }
    // The empty line after the last line break counts too, as in
    // markdownlint; it cannot be deleted, a blank line above it can.
    if run >= max && doc.text.ends_with('\n') {
        let line = doc.line_count() - 1 - (run - max) as usize;
        let detail = Detail::Count {
            expected: max,
            actual: run + 1,
            side: None,
        };
        let fix = Fix::new(whole_line(doc, line), Insert::Nothing);
        sink.report(doc.line_range(line), detail, Some(fix));
    }
}

/// Lines longer than `line_length` (80) characters; headings and code
/// blocks have their own limits and can be left out (`headings`,
/// `code_blocks`, `tables`). Unless `strict`, a line with no space past
/// the limit is fine (a long URL can't be broken). Reference definitions,
/// lines that are only a link or an image, and headings or
/// table rows with one never count. No fix.
fn md013(doc: &Doc, sink: &mut Sink) {
    let o = &doc.opts.line_length;
    // Per line: 0 text, 1 heading, 2 code block, 3 table.
    let mut kind = vec![0u8; doc.line_count()];
    let mut mark = |ranges: &mut dyn Iterator<Item = &Range<usize>>, k: u8| {
        for r in ranges {
            let (first, last) = doc.lines_of(r);
            kind[first..=last].fill(k);
        }
    };
    mark(&mut doc.headings.iter().map(|h| &h.range), 1);
    mark(&mut doc.code_blocks.iter().map(|c| &c.range), 2);
    mark(&mut doc.tables.iter().map(|t| &t.range), 3);
    let links = link_lines(doc, &kind);
    for (line, &kind) in kind.iter().enumerate().skip(doc.body) {
        let (limit, checked) = match kind {
            1 => (o.heading_limit.unwrap_or(o.limit), o.headings),
            2 => (o.code_limit.unwrap_or(o.limit), o.code_blocks),
            3 => (o.limit, o.tables),
            _ => (o.limit, true),
        };
        let text = doc.line(line);
        // Bytes >= chars: most lines stop here without counting.
        if !checked || limit == 0 || text.len() <= limit as usize {
            continue;
        }
        let Some((cut, _)) = text.char_indices().nth(limit as usize) else {
            continue;
        };
        // (With the last character allowed: a space there is a place to cut.)
        let last = text[..cut].chars().next_back().map_or(0, char::len_utf8);
        let cuttable = text[cut - last..].contains([' ', '\t']);
        if (!o.strict && !cuttable)
            || is_reference_definition(text)
            || links.binary_search(&line).is_ok()
            // (A bare URL is a link too.)
            || (matches!(kind, 1 | 3) && !bare_urls(text, kind == 3).is_empty())
        {
            continue;
        }
        let start = doc.line_start(line);
        let detail = Detail::Count {
            expected: limit,
            actual: text.chars().count() as u32,
            side: None,
        };
        sink.report(start + cut..start + text.len(), detail, None);
    }
}

/// The lines MD013 leaves alone for their links: headings and table rows
/// with one, and lines with nothing else. `kind`: as in [`md013`].
fn link_lines(doc: &Doc, kind: &[u8]) -> Vec<usize> {
    let mut lines = Vec::new();
    for (i, mark) in doc.marks.iter().enumerate() {
        if mark.kind != MarkKind::Link {
            continue;
        }
        let line = doc.line_of(mark.range.start);
        let url = doc.marks[i + 1..]
            .iter()
            .take_while(|m| m.range.start <= mark.range.end)
            .find(|m| m.kind == MarkKind::LinkUrl && m.range.start == mark.range.end);
        let end = url.map_or(mark.range.end, |m| m.range.end);
        let range = doc.line_range(line);
        let alone = || {
            let marker = |c: char| " \t>-+*_.)".contains(c) || c.is_ascii_digit();
            let before = &doc.text[range.start..mark.range.start];
            end <= range.end
                && before.chars().all(marker)
                && doc.text[end..range.end]
                    .trim_matches([' ', '\t', '*', '_'])
                    .is_empty()
        };
        if lines.last() != Some(&line) && (matches!(kind[line], 1 | 3) || alone()) {
            lines.push(line);
        }
    }
    lines
}

/// `[label]: url`, up to 3 spaces in.
fn is_reference_definition(line: &str) -> bool {
    let t = line.trim_start_matches(' ');
    line.len() - t.len() <= 3 && t.starts_with('[') && t.find("]:").is_some_and(|i| i > 1)
}

fn md018(doc: &Doc, sink: &mut Sink) {
    for line in doc.body..doc.line_count() {
        let text = doc.line(line);
        if !text.starts_with('#') || doc.in_code[line] {
            continue;
        }
        let hashes = text.len() - text.trim_start_matches('#').len();
        let next = text[hashes..].chars().next();
        // (`##B##`: MD020.)
        let closed = text.trim_end().ends_with('#');
        // (A `#` in a keycap emoji: these two characters follow it.)
        let other = |c| matches!(c, ' ' | '\t' | '\u{fe0f}' | '\u{20e3}');
        if closed || next.is_none_or(other) {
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
    // (Closed ones, `# A #`: MD021.)
    let open = |h: &&super::doc::Heading| headings::style(doc, h) == "atx";
    for h in doc.headings.iter().filter(open) {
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
    // `lines_above`, `lines_below` (1; -1: any).
    let (above, below) = (doc.opts.heading_lines_above, doc.opts.heading_lines_below);
    for h in doc.headings.iter().filter(|h| !h.nested) {
        blank_around(doc, sink, &h.range, above, below);
    }
}

fn md032(doc: &Doc, sink: &mut Sink) {
    for list in &doc.lists {
        blank_around(doc, sink, list, 1, 1);
    }
}

/// MD022 / MD031 / MD032 / MD058: `above` blank lines just before `range`
/// and `below` after it (-1: any), unless it is at the start / end of the
/// text (the front matter counts as outside). The fix inserts the missing
/// ones. A line with only a comment is as good as blank. Reported on the first line, or the last one if below (not for
/// a heading).
fn blank_around(doc: &Doc, sink: &mut Sink, range: &Range<usize>, above: i64, below: i64) {
    let (first, last) = doc.lines_of(range);
    let headings = &doc.headings;
    let heading = headings
        .binary_search_by_key(&range.start, |h| h.range.start)
        .is_ok();
    let count = |lines: &mut dyn Iterator<Item = usize>, want: i64| -> Option<u32> {
        let blanks = lines
            .take(want.max(0) as usize)
            .take_while(|&l| doc.is_empty(l))
            .count();
        (want >= 0 && (blanks as i64) < want).then_some(blanks as u32)
    };
    let mut report = |at: usize, have: u32, want: i64, side: &'static str| {
        let detail = Detail::Count {
            expected: want as u32,
            actual: have,
            side: Some(side),
        };
        // (No more than MD012 lets: their fixes would undo each other.)
        let most = doc.max_blanks.map_or(want as u32, |m| m.min(want as u32));
        let fix = (most > have).then(|| Fix::new(at..at, Insert::Newlines(most - have)));
        let below = side == "Below" && !heading;
        let line = if below { last } else { first };
        sink.report(doc.line_range(line), detail, fix);
    };
    if first > doc.body
        && let Some(have) = count(&mut (doc.body..first).rev(), above)
    {
        // Stopped at the start of the text: nothing above to separate.
        if have as usize != first - doc.body {
            report(doc.line_start(first), have, above, "Above");
        }
    }
    if last + 1 < doc.line_count()
        && let Some(have) = count(&mut (last + 1..doc.line_count()), below)
        && have as usize != doc.line_count() - last - 1
    {
        report(doc.line_start(last + 1), have, below, "Below");
    }
}

/// `list_items` (on): fences in list items too. Not in block quotes yet
/// (a blank line there is a `>` line), like MD022/MD032.
fn md031(doc: &Doc, sink: &mut Sink) {
    for fence in doc.fences().filter(|f| !f.quoted) {
        if fence.in_list && !doc.opts.fence_list_items {
            continue;
        }
        blank_around(doc, sink, &fence.range, 1, 1);
    }
}

fn md058(doc: &Doc, sink: &mut Sink) {
    for table in doc.tables.iter().filter(|t| !t.quoted) {
        blank_around(doc, sink, &table.range, 1, 1);
    }
}

/// URLs (`http://`, `https://`, `www.`) and emails in plain text, as GFM
/// would autolink them; not in links, code or HTML. The fix wraps them in
/// `<>`, except `www.` ones (`<www.x>` is no autolink in CommonMark).
fn md034(doc: &Doc, sink: &mut Sink) {
    // Candidates first (most lines have none), then one walk over the
    // marks, both in text order: asking the parse for each line's marks
    // cost ~10 us a line.
    let mut urls = Vec::new();
    let mut tables = doc.tables.iter().map(|t| &t.range).peekable();
    for line in doc.lines_with(&["://", "www.", "@"]) {
        let text = doc.line(line);
        // (A definition given twice has no mark.)
        let titled = |s: &str| s.trim_start().starts_with(['"', '\'', '(']);
        let definition = is_reference_definition(text)
            && !text.trim_start().starts_with("[^")
            && text.split_once("]:").is_some_and(|(_, url)| {
                let after = url.trim().split_once(' ');
                after.is_none_or(|(_, title)| titled(title))
            });
        if doc.in_code[line] || definition {
            continue;
        }
        let start = doc.line_start(line);
        while tables.peek().is_some_and(|t| t.end <= start) {
            tables.next();
        }
        // (A quoted or nested table's range starts after its line does.)
        let in_table = tables.peek().is_some_and(|t| t.start < start + text.len());
        urls.extend(
            bare_urls(text, in_table)
                .into_iter()
                .map(|u| start + u.start..start + u.end),
        );
    }
    if urls.is_empty() {
        return;
    }
    // Where URLs are not bare, merged into disjoint ranges.
    let covered = doc.covered(|m| {
        matches!(
            m.kind,
            MarkKind::Link | MarkKind::LinkUrl | MarkKind::Code | MarkKind::Html
        )
    });
    let mut c = covered.iter().peekable();
    for url in urls {
        while c.peek().is_some_and(|r| r.end <= url.start) {
            c.next();
        }
        if c.peek().is_some_and(|r| r.start <= url.start) {
            continue;
        }
        // (After a `\`, the `<` would be plain text.)
        let escaped = doc.text[..url.start].ends_with('\\');
        let fixable = !escaped && is_autolink(&doc.text[url.clone()]);
        let fix = fixable.then(|| Fix::new(url.clone(), Insert::Around(b'<', b'>')));
        sink.report(url, Detail::None, fix);
    }
}

/// Byte ranges of GFM "autolink literals" in `line`: `http://`, `https://`,
/// `www.` URLs and emails, trailing punctuation left out. In a table, a `|`
/// ends them (the cell).
fn bare_urls(line: &str, in_table: bool) -> Vec<Range<usize>> {
    let bytes = line.as_bytes();
    let mut out: Vec<Range<usize>> = Vec::new();
    let mut i = 0;
    // Jumps to the bytes a URL or an email can start at; all ASCII, so
    // every slice below is at a character boundary.
    while let Some(skip) = bytes[i..]
        .iter()
        .position(|b| matches!(b, b'h' | b'H' | b'w' | b'W' | b'@'))
    {
        i += skip;
        if bytes[i] == b'@' {
            if let Some(email) = email_at(line, i) {
                // Not again from inside it.
                while out.last().is_some_and(|u| u.end > email.start) {
                    out.pop();
                }
                i = email.end;
                out.push(email);
            } else {
                i += 1;
            }
            continue;
        }
        // `http` follows anything but a letter (`"`, `|`, `见`...); `www.`
        // starts a word or a quote's text, or follows one of these.
        let before = i.checked_sub(1).map(|p| bytes[p]);
        let starts = match bytes[i] {
            b'h' | b'H' => before.is_none_or(|b| !b.is_ascii_alphabetic()),
            _ => {
                before.is_none_or(|b| b" \t*_~([]".contains(&b))
                    || line[..i].trim_matches([' ', '>']).is_empty()
            }
        };
        let scheme = [&b"https://"[..], b"http://", b"www."]
            .into_iter()
            .find(|p| bytes.len() > i + p.len() && bytes[i..i + p.len()].eq_ignore_ascii_case(p));
        if let (true, Some(scheme)) = (starts, scheme) {
            let after = i + scheme.len();
            let end = after + url_end(&line[after..], in_table);
            if end > after {
                out.push(i..end);
                i = end;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// Whether `<url>` is an autolink that goes to `url`: a scheme and no `>`
/// or `\` (kept as is between `<>`, an escape outside), or an email whose
/// domain is made of letters, digits and inner `-`.
fn is_autolink(url: &str) -> bool {
    if url.contains("://") {
        return !url.contains(['>', '\\']);
    }
    url.split_once('@').is_some_and(|(_, host)| {
        host.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.contains('_')
                && !label.starts_with('-')
                && !label.ends_with('-')
        })
    })
}

/// Length of a URL's part after its scheme: up to a space or `<`, minus
/// trailing punctuation and unbalanced `)` (GFM's rules).
fn url_end(s: &str, in_table: bool) -> usize {
    let mut end = s.find([' ', '\t', '<']).unwrap_or(s.len());
    if in_table {
        let cell = s[..end]
            .match_indices('|')
            .find(|&(i, _)| !s[..i].ends_with('\\'));
        end = cell.map_or(end, |(i, _)| i);
    }
    // `)` without a `(`, counted once: a line can hold thousands.
    let count = |c| s[..end].matches(c).count();
    let mut extra = count(')').saturating_sub(count('('));
    loop {
        let t = &s[..end];
        let punct = t.ends_with(['?', '!', '.', ',', ':', '*', '_', '~', '\'', '"']);
        let unbalanced = extra > 0 && t.ends_with(')');
        if !(punct || unbalanced) {
            return end;
        }
        extra -= usize::from(unbalanced);
        end -= 1;
    }
}

/// The email around the `@` at byte `at`: letters, digits, `.+-_` before,
/// a domain with a dot after.
fn email_at(line: &str, at: usize) -> Option<Range<usize>> {
    let bytes = line.as_bytes();
    let local = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'+' | b'-' | b'_');
    let mut start = at;
    while start > 0 && local(bytes[start - 1]) {
        start -= 1;
    }
    let domain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_');
    let mut end = at + 1;
    while end < bytes.len() && domain(bytes[end]) {
        end += 1;
    }
    while end > at + 1 && bytes[end - 1] == b'.' {
        end -= 1;
    }
    let host = &line[at + 1..end];
    let ok = start < at
        && (start == 0 || !bytes[start - 1].is_ascii_alphanumeric() && bytes[start - 1] != b'/')
        && host.contains('.')
        && !host.ends_with(['-', '_']);
    ok.then_some(start..end)
}

/// `[t](#part)` links (and `[r]: #part` definitions) must name a heading
/// (GitHub's anchors), an HTML `id`/`name`, `#top` or a `#L12` line. Case
/// counts (`ignore_case: false`). No fix.
fn md051(doc: &Doc, sink: &mut Sink) {
    let marks = doc.marks.iter();
    let links: Vec<_> = marks
        .filter(|mark| mark.kind == MarkKind::LinkUrl)
        .filter_map(|mark| fragment_link(doc.text, mark.range.clone()))
        .collect();
    if links.is_empty() {
        return;
    }
    let fold = doc.opts.fragment_ignore_case;
    // (Heading ids are lowercase: `#Intro` is reported.)
    let headings = doc.parsed.heading_ids().map(|(_, id)| id);
    let targets = doc.parsed.targets().map(|(_, id)| match fold {
        true => id.to_lowercase(),
        false => id.to_string(),
    });
    let ids: std::collections::HashSet<String> = headings.chain(targets).collect();
    for range in links {
        let fragment = percent_decode(&doc.text[range.start + 1..range.end]);
        let found = match fold {
            true => ids.contains(&fragment.to_lowercase()),
            false => ids.contains(&*fragment),
        };
        if !found {
            sink.report(range, Detail::None, None);
        }
    }
}

/// The `#fragment` (its bytes, `#` included) of a link's `(#x "title")` or
/// a `[r]: #x` definition, unless it always works: empty, `#top`, a `#L12`
/// line.
fn fragment_link(text: &str, mark: Range<usize>) -> Option<Range<usize>> {
    let src = &text[mark.clone()];
    let dest_at = match src.strip_prefix('(') {
        Some(_) => 1,
        None => src.find("]:")? + 2,
    };
    let dest = src[dest_at..].trim_start();
    let dest = dest.strip_prefix('<').unwrap_or(dest);
    let fragment = dest.strip_prefix('#')?;
    let len = fragment
        .find(|c: char| c.is_whitespace() || matches!(c, ')' | '>'))
        .unwrap_or(fragment.len());
    let fragment = &fragment[..len];
    if fragment.is_empty() || fragment == "top" || is_line_fragment(fragment) {
        return None;
    }
    let at = mark.start + (src.len() - dest.len());
    Some(at..at + 1 + len)
}

/// `L12`, `L12-L20`, `L12C3-L20C1`: GitHub's line links.
fn is_line_fragment(f: &str) -> bool {
    f.split('-').all(|part| {
        let Some(rest) = part.strip_prefix('L') else {
            return false;
        };
        let (line, col) = rest.split_once('C').unwrap_or((rest, "1"));
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        digits(line) && digits(col)
    })
}

/// A fence names a language; with `allowed_languages`, one of them; with
/// `language_only`, nothing after it in the info string. No fix.
fn md040(doc: &Doc, sink: &mut Sink) {
    let allowed = &doc.opts.allowed_languages;
    for CodeBlock { range, lang, .. } in doc.fences() {
        let line_end = doc.line_range(doc.line_of(range.start)).end;
        let ok = match lang {
            None => false,
            Some(lang) => {
                let info = doc.text[range.start..line_end]
                    .trim_start()
                    .trim_start_matches(['`', '~'])
                    .trim();
                (allowed.is_empty() || allowed.iter().any(|a| **a == **lang))
                    && (!doc.opts.language_only || info == &**lang)
            }
        };
        if !ok {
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
            Some(Fix::new(len..len, Insert::Newlines(1))),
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
        // Not after a front matter title.
        let titled = "---\ntitle: T\n---\n\n### A\n";
        assert_eq!(found(titled), [("MD001", 5)]);
        let mut off = crate::Config::from_keys([("default", false), ("MD001", true)]);
        let none = crate::OptionValue::Str(String::new());
        off.set_option("MD001", "front_matter_title", &none)
            .unwrap();
        assert!(crate::lint(titled, &off).is_empty());
    }

    #[test]
    fn md024_duplicate_headings() {
        // Any level, any section; markup and closing hashes don't count.
        assert_eq!(
            found("# A\n\n## B\n\n### A\n\n## **B** ##\n\nB\n-\n"),
            [
                ("MD024", 5),
                ("MD003", 7),
                ("MD024", 7),
                ("MD003", 9),
                ("MD024", 9)
            ]
        );
        assert_eq!(found("# A\n\n## a\n"), [], "case matters");
    }

    #[test]
    fn md025_single_h1() {
        assert_eq!(
            found("# A\n\n## B\n\n# C\n\nC2\n==\n"),
            [("MD025", 5), ("MD003", 7), ("MD025", 7)]
        );
        // A comment before the title is fine.
        assert_eq!(found("<!-- x -->\n\n# A\n\n# C\n"), [("MD025", 5)]);
        // Not starting with an h1: no title, so h1s are sections.
        assert_eq!(found("Intro\n\n# A\n\n# B\n"), []);
        assert_eq!(found("## A\n\n# B\n\n# C\n"), []);
        // A front matter title counts as the h1.
        assert_eq!(found("---\nTitle: T\n---\n\n# A\n"), [("MD025", 5)]);
        assert_eq!(found("+++\n\"title\" = T\n+++\n\n# A\n"), [("MD025", 5)]);
        assert_eq!(found("---\nsubtitle: T\n---\n\n# A\n"), []);
    }

    #[test]
    fn md031_blanks_around_fences() {
        let text = "a\n```rs\nx\n```\nb\n";
        assert_eq!(found(text), [("MD031", 2), ("MD031", 4)]);
        assert_eq!(fixed(text), "a\n\n```rs\nx\n```\n\nb\n");
        // Start and end of the text need none; a list item's fence does.
        assert_eq!(found("```rs\nx\n```\n"), []);
        assert_eq!(
            found("- a\n  ```rs\n  x\n  ```\n- b\n"),
            [("MD031", 2), ("MD031", 4)]
        );
        // In a block quote: not checked yet.
        assert_eq!(found("> a\n> ```rs\n> x\n> ```\n"), []);
    }

    #[test]
    fn md058_blanks_around_tables() {
        let text = "a\n| h |\n|---|\n| 1 |\n# B\n";
        let got = found(text);
        assert!(got.contains(&("MD058", 2)), "{got:?}");
        assert_eq!(got.iter().filter(|f| f.0 == "MD058").count(), 2);
        assert_eq!(
            fixed("| h |\n|---|\n| 1 |\n```rs\nx\n```\n"),
            "| h |\n|---|\n| 1 |\n\n```rs\nx\n```\n"
        );
        assert_eq!(found("| h |\n|---|\n"), []);
    }

    #[test]
    fn md034_bare_urls() {
        let text = "See https://x.io/a_(b). Mail me@x.org, or www.x.io!\n";
        assert_eq!(found(text), [("MD034", 1), ("MD034", 1), ("MD034", 1)]);
        assert_eq!(
            fixed(text),
            "See <https://x.io/a_(b)>. Mail <me@x.org>, or www.x.io!\n"
        );
        // Links, autolinks, code, HTML, definitions: not bare.
        let ok = "[https://x.io](https://x.io) <https://y.io> `https://z.io`\n\n[r]: https://r.io\n\n```txt\nhttps://c.io\n```\n";
        assert_eq!(found(ok), []);
        let html = "<a href=\"https://h.io\">h</a>\n";
        assert_eq!(found(html), [("MD033", 1)]);
        // After anything but a letter.
        assert_eq!(
            fixed("\"http://a.io\" 见http://b.io [x]:http://c.io\n"),
            "\"<http://a.io>\" 见<http://b.io> [x]:<http://c.io>\n"
        );
        assert_eq!(found("\"www.a.io\"\n"), []);
        assert_eq!(found(">www.a.io\n"), [("MD034", 1)]);
        // Inside a word or a path: not a URL start.
        assert_eq!(found("xhttps://x.io and a/b@c.io\n"), []);
        // Non-ASCII text around: no slicing inside a character.
        assert_eq!(found("Été é https://x.io/é ü ünï@x.org\n"), [("MD034", 1)]);
        // Reported, not fixed: `<...>` would not be the same link.
        for t in [
            "a@b_c.org\n",
            "a@.d.org\n",
            "http://x.io/\\_a\n",
            "http://x.io>a\n",
            "\\a@b.org\n",
        ] {
            assert_eq!(found(t), [("MD034", 1)], "{t}");
            assert_eq!(fixed(t), t);
        }
    }

    #[test]
    fn md034_stops_at_the_table_cell() {
        assert_eq!(
            fixed("| x | y |\n|---|---|\n| http://a.com|2|\n"),
            "| x | y |\n|---|---|\n| <http://a.com>|2|\n"
        );
        assert_eq!(
            fixed("> | x | http://a.com|\n> |---|---|\n"),
            "> | x | <http://a.com>|\n> |---|---|\n"
        );
        assert_eq!(
            fixed("|x|y|\n|-|-|\n|http://a.com|2|\n"),
            "|x|y|\n|-|-|\n|<http://a.com>|2|\n"
        );
        // An escaped `|` is part of the URL; elsewhere any `|` is.
        let escaped = "| x |\n|---|\n| http://a.com/\\|b |\n";
        assert_eq!(fixed(escaped), escaped);
        assert_eq!(fixed("http://a.com/a|b\n"), "<http://a.com/a|b>\n");
    }

    #[test]
    fn md034_unbalanced_parentheses() {
        let end = |s| super::url_end(s, false);
        assert_eq!(end("x.io/a_(b)"), 10);
        assert_eq!(end("x.io/a_(b))."), 10);
        assert_eq!(end("x.io/a)b)"), 8);
        assert_eq!(end(&format!("x.io{}", ")".repeat(200_000))), 4);
    }

    /// The parser's ids: any case of `ID`, not in comments; tags in a
    /// heading are not part of its id nor of its text.
    #[test]
    fn html_ids_and_headings() {
        let found = |text: &str, rule: &str| {
            let all = crate::lint(text, &crate::Config::default());
            all.iter().filter(|d| d.rule.id == rule).count()
        };
        let links = "[a](#q) [b](#w) [c](#the-x-option)\n";
        let ids = "<A ID = 'q'></A> <i id=w>x</i>\n\n## The <code>x</code> option\n";
        assert_eq!(found(&format!("{links}\n{ids}"), "MD051"), 0);
        assert_eq!(found("[a](#q)\n\n<!-- <a id=\"q\"> -->\n", "MD051"), 1);
        assert_eq!(found("# x<sup>2</sup>\n\n## x²\n", "MD024"), 0);
        assert_eq!(found("# x<sup>2</sup>\n\n## x<sup>2</sup>\n", "MD024"), 1);
    }

    #[test]
    fn md051_link_fragments() {
        let text = "# Intro\n\n## Intro\n\n<a id=\"here\"></a>\n\n[a](#intro) [b](#intro-1) [c](#here) [d](#top) [e](#L12-L20)\n[f](#nope) [g](#Intro) [h](other.md#nope)\n\n[r]: #gone\n";
        let got: Vec<_> = crate::lint(text, &crate::Config::default())
            .into_iter()
            .filter(|d| d.rule.id == "MD051")
            .map(|d| &text[d.range])
            .collect();
        assert_eq!(got, ["#nope", "#Intro", "#gone"]);
        // Percent-encoded: the same heading, as when clicked.
        assert_eq!(found("# Été\n\n[a](#%C3%A9t%C3%A9)\n"), []);
    }

    #[test]
    fn md013_line_length() {
        let long = "word ".repeat(18).trim_end().to_string(); // 89 characters
        let text = format!("{long}\n");
        assert_eq!(found(&text), [("MD013", 1)]);
        // No space past 80: a long URL is fine, unless `strict`.
        let url = format!("See {}\n", "x".repeat(90));
        assert_eq!(found(&url), []);
        let mut strict = crate::Config::from_keys([("default", false), ("MD013", true)]);
        strict
            .set_option("MD013", "strict", &crate::OptionValue::Bool(true))
            .unwrap();
        assert_eq!(crate::lint(&url, &strict).len(), 1);
        // Characters, not bytes.
        assert_eq!(found(&format!("{}\n", "é ".repeat(40).trim_end())), []);
        // Reference definitions never; code blocks with their own limit.
        assert_eq!(
            found(&format!("[r]: https://x.io/{} \"t t\"\n", "a".repeat(90))),
            []
        );
        let code = format!("```txt\n{long}\n```\n");
        assert_eq!(found(&code), [("MD013", 2)]);
        let mut config = crate::Config::from_keys([("default", false), ("MD013", true)]);
        config
            .set_option(
                "line-length",
                "code_blocks",
                &crate::OptionValue::Bool(false),
            )
            .unwrap();
        config
            .set_option("MD013", "line_length", &crate::OptionValue::Int(100))
            .unwrap();
        assert!(crate::lint(&code, &config).is_empty());
        assert!(crate::lint(&text, &config).is_empty());
        // Headings and code too, unless they have their own; 0: off.
        let limits = |options: &[(&str, i64)], text: &str| {
            let mut config = crate::Config::from_keys([("default", false), ("MD013", true)]);
            for (name, n) in options {
                let n = crate::OptionValue::Int(*n);
                config.set_option("MD013", name, &n).unwrap();
            }
            crate::lint(text, &config).len()
        };
        let all = format!("# {long}\n\n{long}\n\n```txt\n{long}\n```\n");
        assert_eq!(limits(&[], &all), 3);
        assert_eq!(limits(&[], &format!("# http://a.io {long}\n")), 0);
        assert_eq!(limits(&[("line_length", 100)], &all), 0);
        assert_eq!(limits(&[("line_length", 0)], &all), 0);
        assert_eq!(
            limits(&[("line_length", 0), ("heading_line_length", 80)], &all),
            1
        );
    }

    /// Footnotes (references, one- and multi-paragraph definitions, one
    /// starting with a list or code) are clean markdown: no rule fires.
    #[test]
    fn footnotes_are_clean() {
        let text = "# Notes\n\nText[^1] and[^long] and[^c].\n\n[^1]: One.\n[^2]: Two.\n\n[^long]: First.\n\n    Second.\n\n    - item\n\n[^c]: ```rust\n    let x;\n    ```\n";
        assert_eq!(found(text), []);
    }

    #[test]
    fn options_change_the_rules() {
        use crate::OptionValue::{Bool, Int, List, Str};
        let with = |opts: &[(&str, &str, crate::OptionValue)], text: &str| -> Vec<&'static str> {
            let mut config = crate::Config::from_keys([("MD041", false)]);
            for (rule, name, value) in opts {
                config.set_option(rule, name, value).unwrap();
            }
            crate::lint(text, &config)
                .iter()
                .map(|d| d.rule.id)
                .collect()
        };
        // MD009 br_spaces: 3 spaces are now the break.
        assert_eq!(
            with(&[("MD009", "br_spaces", Int(3))], "a   \nb\n"),
            [] as [&str; 0]
        );
        assert_eq!(
            with(&[("MD009", "br_spaces", Int(3))], "a  \nb\n"),
            ["MD009"]
        );
        // MD009 strict: a break before a blank line breaks nothing.
        assert_eq!(
            with(&[("MD009", "strict", Bool(true))], "a  \n\nb\n"),
            ["MD009"]
        );
        // MD010 spaces_per_tab and code_blocks.
        let mut c = crate::Config::default();
        c.set_option("MD010", "spaces_per_tab", &Int(4)).unwrap();
        assert_eq!(
            crate::fix_all(&crate::lint("a\tb\n", &c))
                .compose("a\tb\n")
                .unwrap()
                .1,
            "    "
        );
        assert_eq!(
            with(
                &[("MD010", "code_blocks", Bool(false))],
                "```txt\n\tx\n```\n"
            ),
            [] as [&str; 0]
        );
        // MD012 maximum.
        assert_eq!(
            with(&[("MD012", "maximum", Int(2))], "a\n\n\nb\n"),
            [] as [&str; 0]
        );
        // MD022 lines_above: 2.
        assert_eq!(
            with(&[("MD022", "lines_above", Int(2))], "a\n\n# H\n"),
            ["MD022"]
        );
        assert_eq!(
            with(&[("MD022", "lines_above", Int(-1))], "a\n# H\n\nb\n"),
            [] as [&str; 0]
        );
        // MD024 siblings_only: the same name under different parents is fine.
        let text = "# A\n\n## Notes\n\n# B\n\n## Notes\n\n## Notes\n";
        assert_eq!(
            with(&[("MD024", "siblings_only", Bool(true))], text),
            ["MD025", "MD024"]
        );
        // MD025 level 2; front_matter_title off.
        assert_eq!(
            with(&[("MD025", "level", Int(2))], "## A\n\n## B\n"),
            ["MD025"]
        );
        let fm = "---\ntitle: T\n---\n\n# A\n";
        assert_eq!(
            with(&[("MD025", "front_matter_title", Str(String::new()))], fm),
            [] as [&str; 0]
        );
        // MD031 list_items off.
        assert_eq!(
            with(
                &[("MD031", "list_items", Bool(false))],
                "- a\n  ```rs\n  x\n  ```\n- b\n"
            ),
            [] as [&str; 0]
        );
        // MD040 allowed_languages, language_only.
        let langs = List(vec!["rust".into()]);
        assert_eq!(
            with(&[("MD040", "allowed_languages", langs)], "```py\nx\n```\n"),
            ["MD040"]
        );
        assert_eq!(
            with(
                &[("MD040", "language_only", Bool(true))],
                "```rs title\nx\n```\n"
            ),
            ["MD040"]
        );
        // MD051 ignore_case.
        assert_eq!(
            with(
                &[("MD051", "ignore_case", Bool(true))],
                "# Intro\n\n[a](#Intro)\n"
            ),
            [] as [&str; 0]
        );
        // Errors say why.
        let mut c = crate::Config::default();
        assert!(c.set_option("MD999", "x", &Int(1)).is_err());
        assert!(c.set_option("MD013", "nope", &Int(1)).is_err());
        // No limit: the fix would insert that many newlines.
        assert!(c.set_option("MD022", "lines_above", &Int(1 << 32)).is_err());
        assert!(c.set_option("MD022", "lines_below", &Int(1001)).is_err());
        assert!(c.set_option("MD013", "line_length", &Bool(true)).is_err());
    }

    #[test]
    fn md009_trailing_spaces() {
        // Two spaces are a line break; one or three are not.
        assert_eq!(found("a  \nb\n"), []);
        assert_eq!(
            found("a \nb   \n  \nc\n"),
            [("MD009", 1), ("MD009", 2), ("MD009", 3)]
        );
        assert_eq!(fixed("a \nb   \n"), "a\nb\n");
        // A `\\` at the end would be a line break.
        assert_eq!(found("a\\ \nb\n"), [("MD009", 1)]);
        assert_eq!(fixed("a\\ \nb\n"), "a\\ \nb\n");
        assert_eq!(fixed("a\\\\ \nb\n"), "a\\\\\nb\n");
        // Not in code blocks.
        assert_eq!(found("```rs\nx   \n```\n"), []);
    }

    #[test]
    fn md010_hard_tabs() {
        assert_eq!(
            found("a\tb\n\n```rs\n\t\tx\n```\n"),
            [("MD010", 1), ("MD010", 4)]
        );
        assert_eq!(fixed("a\tb\n"), "a b\n");
        // At the end of a line, spaces could make a line break.
        assert_eq!(fixed("a\t\t\nb \t \t\nc\n"), "a\nb\nc\n");
        assert_eq!(fixed("a\\\t\nb\n"), "a\\\t\nb\n");
        // Indentation and markers: same columns, so the same lists.
        assert_eq!(
            fixed("- a\n\t- b\n\t\t- c\td\n"),
            "- a\n    - b\n        - c d\n"
        );
        assert_eq!(fixed("1. a\n\n\tpara\n"), "1. a\n\n    para\n");
        assert_eq!(fixed("-\ta\n\n  \tb\n"), "-   a\n\n    b\n");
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
        assert_eq!(fixed("a\n\n \nb\n"), "a\n\nb\n");
        // At the end, none: the last line break starts one more.
        assert_eq!(found("a\n\n"), [("MD012", 2)]);
        assert_eq!(fixed("a\n\n \n"), "a\n");
    }

    #[test]
    fn md018_md019_space_after_hash() {
        assert_eq!(found("#Title\n"), [("MD018", 1)]);
        assert_eq!(fixed("##Title\n"), "## Title\n");
        // A keycap emoji.
        assert_eq!(found("#\u{fe0f}\u{20e3} text\n"), []);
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
