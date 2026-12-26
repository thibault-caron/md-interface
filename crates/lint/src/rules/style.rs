//! How lists, block quotes, code blocks and rules are written.

use mdi_markdown::model::{BlockKind, MarkKind};

use crate::{
    Detail, Fix, Insert, Sink,
    doc::{Doc, Item},
};

/// Every bullet the same: the first one's, or `style`.
pub(super) fn md004(doc: &Doc, sink: &mut Sink) {
    const SIGNS: [(u8, &str); 3] = [(b'*', "asterisk"), (b'-', "dash"), (b'+', "plus")];
    let mut wanted = doc.opts.bullet;
    for item in doc.items.iter().filter(|i| !i.ordered) {
        let sign = doc.text.as_bytes()[item.marker.start];
        let Some(&(_, actual)) = SIGNS.iter().find(|(s, _)| *s == sign) else {
            continue;
        };
        if wanted.is_empty() {
            wanted = actual;
        }
        if actual == wanted {
            continue;
        }
        let new = SIGNS
            .iter()
            .find(|(_, n)| *n == wanted)
            .map_or(sign, |s| s.0);
        // `+ --` would become a horizontal rule.
        let rest = &doc.text[item.marker.end..doc.line_range(doc.line_of(item.marker.end)).end];
        let rule = rest.trim_matches([' ', '\t', char::from(new)]).is_empty()
            && rest.contains(char::from(new));
        let fix = (!rule).then(|| Fix::new(item.marker.clone(), Insert::Char(new)));
        let detail = Detail::Style {
            expected: wanted,
            actual,
        };
        sink.report(item.marker.clone(), detail, fix);
    }
}

/// More than one space after `>`. In lists, only before an item's marker
/// (`list_items`). No fix there nor on a fenced code block: the lines around
/// would have to move too.
pub(super) fn md027(doc: &Doc, sink: &mut Sink) {
    let mut items = doc.items.iter().peekable();
    for mark in doc.marks.iter().filter(|m| m.kind == MarkKind::QuoteMarker) {
        let at = mark.range.end;
        let rest = &doc.text[at..doc.line_range(doc.line_of(mark.range.start)).end];
        let spaces = rest.len() - rest.trim_start_matches(' ').len();
        if spaces < 2 || spaces == rest.len() {
            continue;
        }
        let text_at = at + spaces;
        let Some(b) = doc.parsed.block(doc.parsed.block_ix_at(text_at)) else {
            continue;
        };
        while items.peek().is_some_and(|i| i.marker.start < text_at) {
            items.next();
        }
        let item = items.peek().filter(|i| i.marker.start == text_at);
        let fixable = match (&b.kind, item) {
            (_, Some(_)) if b.depth <= 1 => {
                if !doc.opts.quote_list_items {
                    continue;
                }
                // One item moved without those around it can change lists.
                false
            }
            _ if b.depth > 0 => continue,
            (BlockKind::CodeBlock { fenced: true, .. }, _) => {
                // Its first line only: the others' spaces may be code.
                if doc.line_of(b.range.start) != doc.line_of(text_at) {
                    continue;
                }
                false
            }
            (BlockKind::CodeBlock { .. } | BlockKind::Html, _) => continue,
            // Far enough to the right, `- a` or `# a` is only text.
            _ => {
                doc.line_of(b.range.start) == doc.line_of(text_at)
                    || rest[spaces..].starts_with(char::is_alphabetic)
            }
        };
        let range = at + 1..text_at;
        let fix = fixable.then(|| Fix::new(range.clone(), Insert::Nothing));
        sink.report(range, Detail::None, fix);
    }
}

/// A blank line between two block quotes: some parsers join them. No fix.
pub(super) fn md028(doc: &Doc, sink: &mut Sink) {
    for &line in &doc.quote_gaps {
        sink.report(doc.line_range(line), Detail::None, None);
    }
}

/// A one-line item whose text can move left: what follows it would not
/// become part of it.
fn is_free(doc: &Doc, item: &Item) -> bool {
    let line = doc.line_of(item.marker.start);
    let column = item.marker.start - doc.line_start(line);
    // The next line with text (quoted or not), and where the text starts.
    let next = (line + 1..doc.line_count())
        .map(|l| doc.line(l))
        .map(|l| (l, l.trim_start_matches([' ', '\t', '>'])))
        .find(|(_, text)| !text.is_empty());
    is_one_line(doc, item) && next.is_none_or(|(line, text)| line.len() - text.len() <= column)
}

fn is_one_line(doc: &Doc, item: &Item) -> bool {
    doc.line_of(item.marker.start) == doc.line_of(item.end.max(item.marker.end) - 1)
}

/// The doc's items, list by list (nested lists apart).
fn by_list<'a>(doc: &'a Doc) -> Vec<Vec<&'a Item>> {
    let mut lists: Vec<Vec<&Item>> = Vec::new();
    let mut index = std::collections::HashMap::new();
    for item in &doc.items {
        let i = *index.entry(item.list).or_insert_with(|| {
            lists.push(Vec::new());
            lists.len() - 1
        });
        lists[i].push(item);
    }
    lists
}

/// Numbers all `1.` (`one`), all `0.` (`zero`), or going up from 0 or 1
/// (`ordered`); the default takes any of these. The fixes keep what is
/// shown, unlike markdownlint's: none for a list that starts at another
/// number (`1988.`), nor where a longer number would move an item's text.
pub(super) fn md029(doc: &Doc, sink: &mut Sink) {
    for list in by_list(doc).iter().filter(|l| l[0].ordered) {
        let number = |item: &Item| {
            let digits = &doc.text[item.marker.start..item.marker.end - 1];
            digits.parse::<u32>().unwrap_or(u32::MAX)
        };
        let first = number(list[0]);
        let second = list.get(1).map(|i| number(i));
        let counted = first.min(1);
        // The first number, and the step to the next one.
        let (from, step) = match doc.opts.numbering {
            "one" => (1, 0),
            "zero" => (0, 0),
            "ordered" => (counted, 1),
            _ => match (first, second) {
                (1, Some(1)) => (1, 0),
                (0, Some(_)) => (0, 1),
                _ => (1, 1),
            },
        };
        for (i, item) in list.iter().enumerate() {
            let (actual, expected) = (number(item), from + step * i as u32);
            if actual == expected {
                continue;
            }
            let digits = item.marker.start..item.marker.end - 1;
            let same_width = digits.len() == expected.to_string().len();
            let shown_alike = i > 0 && first == from;
            let fix = (shown_alike && (same_width || is_free(doc, item)))
                .then(|| Fix::new(digits, Insert::Number(expected)));
            let detail = Detail::Count {
                expected,
                actual,
                side: None,
            };
            sink.report(item.marker.clone(), detail, fix);
        }
    }
}

/// Spaces after `-` or `1.`: one, or by the options, which tell lists of
/// one-line items from others. The fix is for one-line items: other lines
/// would have to move too.
pub(super) fn md030(doc: &Doc, sink: &mut Sink) {
    let o = &doc.opts.marker_spaces;
    for list in by_list(doc) {
        // One line each, and none between them.
        let line = |i: &Item| doc.line_of(i.marker.start);
        let lines = line(list[list.len() - 1]) - line(list[0]) + 1;
        let single = lines == list.len() && list.iter().all(|i| is_one_line(doc, i));
        let expected = match (list[0].ordered, single) {
            (false, true) => o.ul_single,
            (false, false) => o.ul_multi,
            (true, true) => o.ol_single,
            (true, false) => o.ol_multi,
        };
        for item in list {
            let at = item.marker.end;
            let rest = &doc.text[at..doc.line_range(doc.line_of(item.marker.start)).end];
            let spaces = rest.len() - rest.trim_start_matches(' ').len();
            // Nothing after it, a tab (MD010), or 5 and more: one space,
            // then indented code.
            let skip = rest[spaces..].is_empty() || rest[spaces..].starts_with('\t') || spaces > 4;
            if skip || spaces as u32 == expected {
                continue;
            }
            let detail = Detail::Count {
                expected,
                actual: spaces as u32,
                side: None,
            };
            let range = at..at + spaces;
            let fix = is_free(doc, item).then(|| Fix::new(range.clone(), Insert::Spaces(expected)));
            sink.report(item.marker.start..range.end, detail, fix);
        }
    }
}

/// Every horizontal rule like the first one, or `style`. No fix.
pub(super) fn md035(doc: &Doc, sink: &mut Sink) {
    let mut wanted = doc.opts.rule_style.as_str();
    for mark in doc.marks.iter().filter(|m| m.kind == MarkKind::Rule) {
        let rule = doc.text[mark.range.clone()].trim();
        if wanted.is_empty() {
            wanted = rule;
        }
        if rule != wanted {
            sink.report(mark.range.clone(), Detail::None, None);
        }
    }
}

/// Code blocks all fenced or all indented: the first one's way, or `style`.
/// No fix.
pub(super) fn md046(doc: &Doc, sink: &mut Sink) {
    let mut wanted = doc.opts.code_style;
    let mut fences = doc.fences.iter().peekable();
    for block in &doc.code_blocks {
        let fenced = fences.next_if(|(range, _)| range == block).is_some();
        let actual = if fenced { "fenced" } else { "indented" };
        if wanted.is_empty() {
            wanted = actual;
        }
        if actual != wanted {
            let detail = Detail::Style {
                expected: wanted,
                actual,
            };
            let line_end = doc.line_range(doc.line_of(block.start)).end;
            sink.report(block.start..line_end, detail, None);
        }
    }
}

/// Fences all of backticks or all of tildes: the first one's, or `style`.
/// No fix.
pub(super) fn md048(doc: &Doc, sink: &mut Sink) {
    let mut wanted = doc.opts.fence_style;
    for (range, _) in &doc.fences {
        let actual = match doc.text[range.clone()].trim_start().starts_with('~') {
            true => "tilde",
            false => "backtick",
        };
        if wanted.is_empty() {
            wanted = actual;
        }
        if actual != wanted {
            let detail = Detail::Style {
                expected: wanted,
                actual,
            };
            let line_end = doc.line_range(doc.line_of(range.start)).end;
            sink.report(range.start..line_end, detail, None);
        }
    }
}

/// Every line of a code block is a command (`$ ls`), none an output: the
/// `$`s are in the way of a copy.
pub(super) fn md014(doc: &Doc, sink: &mut Sink) {
    let mut fences = doc.fences.iter().peekable();
    for block in &doc.code_blocks {
        let fenced = fences.next_if(|(range, _)| range == block).is_some();
        let (first, last) = doc.lines_of(block);
        let quoted = || {
            let block = doc.parsed.block(doc.parsed.block_ix_at(block.start));
            block.is_some_and(|b| b.quote > 0)
        };
        let closes = |line: usize| {
            let line = doc
                .line(line)
                .trim_start_matches([' ', '\t', '>'])
                .trim_end();
            line.len() >= 3
                && (line.trim_matches('`').is_empty() || line.trim_matches('~').is_empty())
        };
        let lines = match fenced {
            true => first + 1..last + usize::from(last > first && !closes(last)),
            false => first..last + 1,
        };
        // Per line: the bytes of its `$ `.
        let mut dollars = Vec::new();
        let commands = lines.filter(|&l| !doc.line(l).is_empty()).all(|line| {
            let text = doc.line(line);
            let mut rest = text.trim_start_matches([' ', '\t']);
            if rest.starts_with('>') && quoted() {
                rest = rest.trim_start_matches([' ', '\t', '>']);
                if rest.is_empty() {
                    return true;
                }
            }
            let after = rest.strip_prefix('$').unwrap_or("");
            let spaces = after.len() - after.trim_start_matches([' ', '\t']).len();
            let start = doc.line_range(line).end - rest.len();
            dollars.push(start..start + 1 + spaces);
            spaces > 0
        });
        if commands {
            for range in dollars {
                let fix = Fix::new(range.clone(), Insert::Nothing);
                sink.report(range, Detail::None, Some(fix));
            }
        }
    }
}
