//! Code spans, links, images, emphasis.

use std::ops::Range;

use mdi_markdown::model::MarkKind;

use crate::{Detail, Fix, Insert, Sink, doc::Doc};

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
        for range in [from..from + left, to - right..to] {
            if !range.is_empty() {
                let fix = Fix::new(range.clone(), Insert::Nothing);
                sink.report(range, Detail::None, Some(fix));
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
        let safe = inner.matches(char::from(new)).count() == marked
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
