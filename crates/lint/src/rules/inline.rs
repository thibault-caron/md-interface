//! Code spans, links, images, emphasis.

use std::{collections::HashMap, ops::Range};

use mdi_markdown::model::{BlockKind, MarkKind};

use crate::{
    Detail, Fix, Insert, Sink,
    doc::{Doc, touches},
    rules::links,
};

/// Spaces at the ends of a code span. One on each side is fine (both are
/// dropped when shown), and so are those that keep a backtick apart.
pub(super) fn md038(doc: &Doc, sink: &mut Sink) {
    for mark in doc.marks.iter().filter(|m| m.kind == MarkKind::Code) {
        let source = &doc.text[mark.range.clone()];
        let ticks = source.len() - source.trim_start_matches('`').len();
        if source.len() < 2 * ticks {
            continue;
        }
        let inner = &source[ticks..source.len() - ticks];
        let content = inner.trim_matches(' ');
        if content.is_empty() {
            continue;
        }
        let left = inner.len() - inner.trim_start_matches(' ').len();
        let right = inner.len() - inner.trim_end_matches(' ').len();
        let pad = left.min(right).min(1);
        let tick = content.starts_with('`') || content.ends_with('`');
        // Both sides too long: nothing left, without a backtick to keep apart.
        let keep = match left > pad && right > pad && !tick {
            true => 0,
            false => pad,
        };
        let from = mark.range.start + ticks;
        let to = mark.range.end - ticks;
        let sides = [
            (
                left > pad,
                content.starts_with('`'),
                from + keep..from + left,
            ),
            (right > pad, content.ends_with('`'), to - right..to - keep),
        ];
        for (long, touches, range) in sides {
            if long && !(touches && keep == 0) {
                let fix = Fix::new(range.clone(), Insert::Nothing);
                sink.report(range, Detail::None, Some(fix));
            }
        }
    }
}

/// `[ text ](url)`. Not images.
pub(super) fn md039(doc: &Doc, sink: &mut Sink) {
    for mark in doc.marks.iter().filter(|m| m.kind == MarkKind::Link) {
        let source = &doc.text[mark.range.clone()];
        let Some(text) = source.strip_prefix('[').and_then(|s| s.strip_suffix(']')) else {
            continue;
        };
        // `[text][label]`
        let text = text.rfind("][").map_or(text, |i| &text[..i]);
        let left = text.len() - text.trim_start_matches(' ').len();
        let right = text.len() - text.trim_end_matches(' ').len();
        if left == text.len() {
            continue;
        }
        let from = mark.range.start + 1;
        let to = from + text.len();
        // `[a\ ]`: without the space, the `]` would be escaped.
        let escapes = links::is_escaped(text, text.len() - right);
        for (range, safe) in [(from..from + left, true), (to - right..to, !escapes)] {
            if !range.is_empty() {
                let fix = safe.then(|| Fix::new(range.clone(), Insert::Nothing));
                sink.report(range, Detail::None, fix);
            }
        }
    }
}

/// `[text]()`, `[text](#)`, `[text](<>)`. No fix.
pub(super) fn md042(doc: &Doc, sink: &mut Sink) {
    // (An image in the link has its own marks.)
    let mut open: Vec<Range<usize>> = Vec::new();
    for mark in &doc.marks {
        match mark.kind {
            MarkKind::Link => open.push(mark.range.clone()),
            MarkKind::LinkUrl => {
                let mut before = std::iter::from_fn(|| open.pop());
                let Some(link) = before.find(|l| l.end == mark.range.start) else {
                    continue;
                };
                let url = &doc.text[mark.range.clone()];
                let url = url.trim_start_matches('(').trim_end_matches(')').trim();
                let image = doc.text[link.clone()].starts_with('!');
                if !image && matches!(url, "" | "#" | "<>" | "<#>") {
                    sink.report(link.start..mark.range.end, Detail::None, None);
                }
            }
            _ => {}
        }
    }
}

/// `![](a.png)`, or an `<img>` with no `alt` (an empty one says it is
/// decorative) that is not hidden from screen readers. No fix.
pub(super) fn md045(doc: &Doc, sink: &mut Sink) {
    for mark in &doc.marks {
        let source = &doc.text[mark.range.clone()];
        match mark.kind {
            MarkKind::Link if source.starts_with("![]") => {
                sink.report(mark.range.clone(), Detail::None, None);
            }
            MarkKind::Html => {
                for (range, tag) in mdi_markdown::tags(source) {
                    let hidden = tag.attribute("aria-hidden") == Some("true");
                    if tag.is("img") && !tag.has_attribute("alt") && !hidden {
                        let at = mark.range.start;
                        sink.report(at + range.start..at + range.end, Detail::None, None);
                    }
                }
            }
            _ => {}
        }
    }
}

pub(super) fn md049(doc: &Doc, sink: &mut Sink) {
    emphasis(doc, sink, MarkKind::Emphasis, 1, doc.opts.emphasis_style);
}

pub(super) fn md050(doc: &Doc, sink: &mut Sink) {
    emphasis(doc, sink, MarkKind::Strong, 2, doc.opts.strong_style);
}

/// Every `kind`, with `n` characters on each side, written with `*` or with
/// `_`: like the first one, or `wanted`. Inside a word only `*` works.
fn emphasis(doc: &Doc, sink: &mut Sink, kind: MarkKind, n: u8, mut wanted: &'static str) {
    for (i, mark) in doc.marks.iter().enumerate() {
        if mark.kind != kind {
            continue;
        }
        let range = &mark.range;
        let actual = match doc.text.as_bytes()[range.start] {
            b'*' => "asterisk",
            b'_' => "underscore",
            _ => continue,
        };
        if wanted.is_empty() {
            wanted = actual;
        }
        let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
        let in_word = word(doc.text[..range.start].chars().next_back())
            || word(doc.text[range.end..].chars().next());
        if actual == wanted || (in_word && actual == "asterisk") {
            continue;
        }
        let new = if wanted == "asterisk" { b'*' } else { b'_' };
        // The new character inside could close it early, or join another.
        let inner = &doc.text[range.start + usize::from(n)..range.end - usize::from(n)];
        let marked: usize = doc.marks[i + 1..]
            .iter()
            .take_while(|m| m.range.start < range.end)
            .filter(|m| m.kind == MarkKind::Delimiter)
            .map(|m| doc.text[m.range.clone()].matches(char::from(new)).count())
            .sum();
        // `***a***b`: the outer `*` works after a letter, not after a `_`.
        let joined = |c: Option<char>| new == b'_' && word(c);
        let safe = !joined(
            doc.text[..range.start]
                .trim_end_matches('*')
                .chars()
                .next_back(),
        ) && !joined(doc.text[range.end..].trim_start_matches('*').chars().next())
            && inner.matches(char::from(new)).count() == marked
            && !doc.text[..range.start].ends_with(char::from(new))
            && !doc.text[range.end..].starts_with(char::from(new));
        let fix = safe.then(|| Fix::new(range.clone(), Insert::Delimiters(new, n)));
        let detail = Detail::Style {
            expected: wanted,
            actual,
        };
        sink.report(range.clone(), detail, fix);
    }
}

/// HTML tags, unless in `allowed_elements` (`table_allowed_elements` in a
/// table). End tags and comments are not reported. No fix.
pub(super) fn md033(doc: &Doc, sink: &mut Sink) {
    let allowed = &doc.opts.allowed_html;
    let in_tables = doc.opts.allowed_table_html.as_ref().unwrap_or(allowed);
    let mut done = 0;
    for mark in doc.marks.iter().filter(|m| m.kind == MarkKind::Html) {
        // (A block's mark and those inside.)
        if mark.range.start < done {
            continue;
        }
        done = mark.range.end;
        let source = &doc.text[mark.range.clone()];
        for (range, tag) in mdi_markdown::tags(source) {
            let range = mark.range.start + range.start..mark.range.start + range.end;
            let allowed = match touches(&doc.tables, &range) {
                true => in_tables,
                false => allowed,
            };
            if tag.is_closing() || allowed.iter().any(|a| tag.is(a)) {
                continue;
            }
            let line_end = doc.line_range(doc.line_of(range.start)).end;
            sink.report(range.start..range.end.min(line_end), Detail::None, None);
        }
    }
}

/// `** bold **`: with a space inside, the markers are shown as written.
/// Markers left over in a text are taken two by two, as in markdownlint, so
/// `2 * 3 * 4` is reported too, but without a fix; so is `x ** 2 + y ** 2`.
pub(super) fn md037(doc: &Doc, sink: &mut Sink) {
    let text = doc.text;
    let bytes = text.as_bytes();
    let counts = |b: u8| (b == b'*') | (b == b'_') | (b == b'\\') | (b == b'|') | (b == b'\n');
    let dollars: Vec<usize> = text.match_indices('$').map(|(i, _)| i).collect();
    let mut marks = doc.marks.iter().peekable();
    // The end of the syntax so far that is not emphasis (code, urls...), or
    // is emphasis that works.
    let mut covered = 0;
    // The links and emphasis we are in: both markers must be in the same.
    let mut inside: Vec<(Range<usize>, MarkKind)> = Vec::new();
    // The marker waiting for its pair: by cell, holder, character, length.
    let mut open: HashMap<(usize, usize, u8, usize), Range<usize>> = HashMap::new();
    for b in doc.parsed.blocks() {
        let table = matches!(b.kind, BlockKind::Table(_));
        let is_text = matches!(
            b.kind,
            BlockKind::Heading(_)
                | BlockKind::Paragraph
                | BlockKind::ListItem(_)
                | BlockKind::Footnote(_)
        );
        if !table && !is_text {
            continue;
        }
        open.clear();
        let mut cell = 0;
        let mut at = b.range.start;
        while at < b.range.end {
            // Most of a text is none of these: skipped 16 bytes at a time (with
            // no early exit, so the compiler can compare them at once).
            let next = bytes.get(at..at + 16);
            if next.is_some_and(|n| !n.iter().fold(false, |found, &b| found | counts(b))) {
                at += 16;
                continue;
            }
            let c = bytes[at];
            if !counts(c) {
                at += 1;
                continue;
            }
            if table && matches!(c, b'|' | b'\n') {
                cell += 1;
            }
            while let Some(m) = marks.next_if(|m| m.range.start <= at) {
                match m.kind {
                    MarkKind::Heading(_) | MarkKind::TableHeader => {}
                    MarkKind::Strong | MarkKind::Emphasis | MarkKind::Strike => {
                        inside.push((m.range.clone(), m.kind))
                    }
                    MarkKind::Link if bytes[m.range.start] != b'<' => {
                        inside.push((m.range.clone(), m.kind))
                    }
                    _ => covered = covered.max(m.range.end),
                }
            }
            if at < covered {
                at = covered;
                continue;
            }
            if c == b'\\' {
                at += 2;
                continue;
            }
            if !matches!(c, b'*' | b'_') {
                at += 1;
                continue;
            }
            let end = marks.peek().map_or(b.range.end, |m| m.range.start);
            let run = &bytes[at..end.min(b.range.end)];
            let len = run.iter().take_while(|&&b| b == c).count();
            let marker = at..at + len;
            at = marker.end;
            inside.retain(|(r, _)| r.end > marker.start);
            // (Like markdownlint: not in a text that is emphasized.)
            let emphasized = inside.iter().any(|(_, kind)| *kind != MarkKind::Link);
            if len > 3 || emphasized || in_formula(doc, &dollars, &marker) {
                continue;
            }
            let holder = inside.last().map_or(0, |(r, _)| r.start + 1);
            let key = (cell, holder, c, len);
            match open.remove(&key) {
                Some(first) => spaces_inside(doc, sink, first, marker),
                None => _ = open.insert(key, marker),
            }
        }
    }
}

/// Reports the spaces after `open` and before `close`, on their lines.
fn spaces_inside(doc: &Doc, sink: &mut Sink, open: Range<usize>, close: Range<usize>) {
    let around = |marker: &Range<usize>| {
        let line = doc.line_range(doc.line_of(marker.start));
        let before = &doc.text[line.start..marker.start];
        let after = &doc.text[marker.end..line.end];
        // None at the start or the end of the line.
        let left = match before.trim_end() {
            "" => 0,
            text => before.len() - text.len(),
        };
        let right = match after.trim_start() {
            "" => 0,
            text => after.len() - text.len(),
        };
        (left, right)
    };
    let ((open_left, after), (before, close_right)) = (around(&open), around(&close));
    // `2 * 3 * 4`, not `* it *` alone. For `**`, only next to a number or a
    // name of one letter: `some ** bold ** text` is a mistake.
    let sign = match &doc.text[open.clone()] {
        "*" => true,
        "**" => by_operand(doc, &open) && by_operand(doc, &close),
        _ => false,
    };
    let sign = sign && open_left > 0 && after > 0 && before > 0 && close_right > 0;
    for range in [
        open.end..open.end + after,
        close.start - before..close.start,
    ] {
        if !range.is_empty() {
            let fix = (!sign).then(|| Fix::new(range.clone(), Insert::Nothing));
            sink.report(range, Detail::None, fix);
        }
    }
}

/// The word before or after `marker` is a number or one letter.
fn by_operand(doc: &Doc, marker: &Range<usize>) -> bool {
    let word = |c: &char| c.is_alphanumeric() || *c == '_';
    // (Two characters are enough to tell.)
    let before = doc.text[..marker.start].trim_end_matches(' ').chars().rev();
    let after = doc.text[marker.end..].trim_start_matches(' ').chars();
    let before: Vec<char> = before.take_while(word).take(2).collect();
    let after: Vec<char> = after.take_while(word).take(2).collect();
    [before, after]
        .iter()
        .any(|w| w.len() == 1 || w.first().is_some_and(char::is_ascii_digit))
}

/// Between two `$` of its line: math, where `*` and `_` are signs.
/// `dollars`: where each `$` of the text is.
fn in_formula(doc: &Doc, dollars: &[usize], marker: &Range<usize>) -> bool {
    if dollars.is_empty() {
        return false;
    }
    let line = doc.line_range(doc.line_of(marker.start));
    let before = |at: usize| dollars.partition_point(|&d| d < at);
    let here = before(marker.start);
    (here - before(line.start)) % 2 == 1 && dollars.get(here).is_some_and(|&d| d < line.end)
}
