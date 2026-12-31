//! Links and their definitions.

use std::{collections::HashSet, ops::Range};

use mdi_markdown::{
    BlockRef,
    model::{BlockKind, Mark, MarkKind},
    normalize_label,
};

use super::whole_line;
use crate::{
    Detail, Fix, Insert, Sink,
    doc::{Doc, holds_text, merged, touches},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// `<url>`
    Auto,
    /// `[text](url)`
    Inline,
    /// `[text][label]`
    Full,
    /// `[text][]`
    Collapsed,
    /// `[text]`
    Shortcut,
}

/// A link or image, not a footnote's.
pub(super) struct Link<'a> {
    pub kind: Kind,
    /// All of it.
    pub range: Range<usize>,
    pub image: bool,
    /// Bytes of the text between the first `[` and its `]` (or `<>`).
    pub text: Range<usize>,
    /// Inline: `(url "title")`. Reference links: the label.
    pub to: &'a str,
}

/// Every link and image, by start.
pub(super) fn links<'a>(doc: &'a Doc) -> impl Iterator<Item = Link<'a>> {
    let marks = |kind| doc.marks.iter().filter(move |m: &&Mark| m.kind == kind);
    let mut urls = marks(MarkKind::LinkUrl).peekable();
    let mut urls_ahead: Vec<Range<usize>> = Vec::new();
    marks(MarkKind::Link).filter_map(move |mark| {
        let range = mark.range.clone();
        // The urls that may follow this link or those it holds.
        urls_ahead.retain(|u| u.start >= range.start);
        while let Some(u) = urls.next_if(|u| u.range.start <= range.end) {
            urls_ahead.push(u.range.clone());
        }
        let source = &doc.text[range.clone()];
        if source.starts_with('<') {
            return Some(Link {
                kind: Kind::Auto,
                image: false,
                text: range.start + 1..range.end - 1,
                to: &source[1..source.len() - 1],
                range,
            });
        }
        let image = source.starts_with('!');
        let from = range.start + 1 + usize::from(image);
        let inner = doc.text.get(from..range.end)?.strip_suffix(']')?;
        if let Some(url) = urls_ahead.iter().find(|u| u.start == range.end) {
            return Some(Link {
                kind: Kind::Inline,
                range: range.start..url.end,
                image,
                text: from..from + inner.len(),
                to: &doc.text[url.clone()],
            });
        }
        if inner.starts_with('^') {
            return None;
        }
        // (The mark of `[text][]` may stop before the `[]`.)
        let open = doc.text[range.end..].starts_with("[]");
        let (kind, text, to) = match split_label(inner) {
            _ if open => (Kind::Collapsed, inner, inner),
            Some((text, "")) => (Kind::Collapsed, text, text),
            Some((text, label)) => (Kind::Full, text, label),
            None => (Kind::Shortcut, inner, inner),
        };
        Some(Link {
            kind,
            range: range.start..range.end + if open { 2 } else { 0 },
            image,
            text: from..from + text.len(),
            to,
        })
    })
}

/// `text][label` in two.
fn split_label(inner: &str) -> Option<(&str, &str)> {
    let mut found = inner.rmatch_indices("][").map(|(i, _)| i);
    let at = found.find(|&i| !is_escaped(inner, i) && !is_escaped(inner, i + 1))?;
    Some((&inner[..at], &inner[at + 2..]))
}

/// The byte at `at` follows a `\` that is not itself escaped.
pub(super) fn is_escaped(text: &str, at: usize) -> bool {
    let before = &text[..at];
    (before.len() - before.trim_end_matches('\\').len()) % 2 == 1
}

/// `(text)[url]`. No fix right after a `]`: `[a](b)[c]` is a link already.
pub(super) fn md011(doc: &Doc, sink: &mut Sink) {
    let mut code: Option<Vec<Range<usize>>> = None;
    for line in doc.lines_with(&[")["]) {
        let text = doc.line(line);
        if doc.in_code[line] {
            continue;
        }
        let start = doc.line_start(line);
        let mut done = 0;
        for (close, _) in text.match_indices(")[") {
            // In the url of the last one: `(a)[g(b)[0]]`.
            if close < done {
                continue;
            }
            let Some(open) = text[done..close].rfind(['(', ')']).map(|i| done + i) else {
                continue;
            };
            let url = &text[close + 2..];
            let Some(len) = url.find(']') else {
                break;
            };
            let (label, url) = (&text[open + 1..close], &url[..len]);
            let end = close + 2 + len + 1;
            let reversed = text[open..].starts_with('(')
                && !text[..open].ends_with('\\')
                && !label.is_empty()
                && !label.ends_with('\\')
                && !url.is_empty()
                && !url.starts_with('^')
                && !url.ends_with('\\')
                && !text[end..].starts_with('(');
            if !reversed {
                continue;
            }
            done = end;
            let range = start + open..start + end;
            let code = code.get_or_insert_with(|| doc.covered(|m| m.kind == MarkKind::Code));
            if touches(code, &range) {
                continue;
            }
            let fix = (!text[..open].ends_with(']'))
                .then(|| Fix::new(range.clone(), Insert::Reversed((close - open) as u32)));
            sink.report(range, Detail::None, fix);
        }
    }
}

/// `[text][label]` (and `[label]` with `shortcut_syntax`) where nothing
/// defines the label: shown as written. No fix.
pub(super) fn md052(doc: &Doc, sink: &mut Sink) {
    let shortcuts = doc.opts.shortcut_syntax;
    let mut covered: Option<Vec<Range<usize>>> = None;
    let wanted = memchr::memmem::Finder::new(if shortcuts { "[" } else { "][" });
    for b in doc.parsed.blocks() {
        let source = &doc.text[b.range.clone()];
        if !holds_text(&b.kind) || wanted.find(source.as_bytes()).is_none() {
            continue;
        }
        let covered = covered.get_or_insert_with(|| not_undefined(doc));
        let mut hidden = covered[covered.partition_point(|r| r.end <= b.range.start)..].iter();
        let mut hide = hidden.next();
        let mut open: Vec<usize> = Vec::new();
        let bytes = doc.text.as_bytes();
        let mut at = b.range.start;
        while at < b.range.end {
            while hide.is_some_and(|h| h.end <= at) {
                hide = hidden.next();
            }
            if let Some(h) = hide.filter(|h| h.start <= at) {
                at = h.end;
                continue;
            }
            match bytes[at] {
                b'\\' => at += 1,
                b'[' => open.push(at),
                b']' => {
                    if let Some(from) = open.pop() {
                        let rest = &doc.text[at + 1..b.range.end];
                        let label = label_at(rest);
                        let own = &doc.text[from + 1..at];
                        let (label, len) = match label {
                            Some("") => (own, 2),
                            Some(label) => (label, label.len() + 2),
                            None if shortcuts && !rest.starts_with('(') => (own, 0),
                            None => ("", 0),
                        };
                        let name = normalize_label(label);
                        let ignored = doc.opts.ignored_labels.contains(&name);
                        // `[^1]`: alone, a footnote.
                        let note = name.strip_prefix('^');
                        let note = note.is_some_and(|n| {
                            len > 0 || doc.parsed.footnote_definition(n).is_some()
                        });
                        if !name.is_empty() && !note && !ignored {
                            let bang = doc.text[..from].ends_with('!');
                            let range = from - usize::from(bang)..at + 1 + len;
                            sink.report(range, Detail::None, None);
                        }
                        at += len;
                    }
                }
                _ => {}
            }
            at += 1;
        }
    }
}

/// Where brackets are no undefined reference: code, HTML, urls, task
/// boxes, and those of the links (what is between them can hold one).
fn not_undefined(doc: &Doc) -> Vec<Range<usize>> {
    let mut out = doc.covered(|m| match m.kind {
        MarkKind::LinkUrl | MarkKind::Code | MarkKind::Html | MarkKind::TaskMarker => true,
        // `[^1]:`
        MarkKind::Link => doc.text[m.range.clone()].ends_with(':'),
        _ => false,
    });
    for link in links(doc) {
        out.push(link.range.start..link.text.start);
        out.push(link.text.end..link.range.end);
    }
    out.sort_by_key(|r| r.start);
    merged(out)
}

/// The label in `[label]`, at the start of `rest`.
fn label_at(rest: &str) -> Option<&str> {
    let inner = rest.strip_prefix('[')?;
    let mut brackets = inner.match_indices(['[', ']']).map(|(i, _)| i);
    let end = brackets.find(|&i| !is_escaped(inner, i))?;
    let label = &inner[..end];
    (inner[end..].starts_with(']') && (label.is_empty() || !label.trim().is_empty()))
        .then_some(label)
}

/// Without the definition on `line`, the block after it could join the list,
/// footnote or indented code before it. (This looks past the definitions next
/// to it, as they may be deleted too.) `last`: the answer for the last run of
/// definitions, and the blocks it is for.
fn separates(doc: &Doc, line: usize, last: &mut (Range<usize>, bool)) -> bool {
    let start = doc.line_start(line);
    let ix = doc.parsed.block_ix_at(start);
    let block = |ix| doc.parsed.block(ix);
    let starts_before = block(ix).is_some_and(|b| b.range.start < start);
    let next = if starts_before { ix + 1 } else { ix };
    if last.0.contains(&next) {
        return last.1;
    }
    let text = |ix: &usize| block(*ix).is_some_and(|b| b.kind != BlockKind::Definition);
    let count = doc.parsed.block_count();
    let before = (0..next).rev().find(text);
    let after = (next..count).find(text);
    let run = before.map_or(0, |ix| ix + 1)..after.unwrap_or(count) + 1;
    let joins = match (before.and_then(block), after.and_then(block)) {
        (Some(before), Some(after)) => could_join(doc, &before, &after),
        _ => false,
    };
    *last = (run, joins);
    joins
}

/// Whether `after` could go in the list, footnote or indented code `before`.
fn could_join(doc: &Doc, before: &BlockRef, after: &BlockRef) -> bool {
    let indented = |b: &BlockKind| matches!(b, BlockKind::CodeBlock { fenced: false, .. });
    let open = before.depth > 0
        || matches!(before.kind, BlockKind::ListItem(_) | BlockKind::Footnote(_))
        || indented(&before.kind);
    let first = doc.line(doc.line_of(after.range.start));
    open && (after.depth > 0
        || matches!(after.kind, BlockKind::ListItem(_))
        || indented(&after.kind)
        || first.starts_with([' ', '\t']))
}

/// Definitions no link uses (footnotes too), and those given again, which
/// do nothing. The fix deletes the line; none for a footnote, for a
/// comment written as a definition (`[note]: # (text)`), or where it keeps
/// a list from what follows ([`separates`]).
pub(super) fn md053(doc: &Doc, sink: &mut Sink) {
    let ignored = |label: &str| doc.opts.ignored_definitions.iter().any(|i| i == label);
    let mut last = (0..0, false);
    let mut line_fix = |line: usize| {
        let text = doc.line(line);
        let alone = text.trim_start_matches(' ').starts_with('[');
        let url = text.split_once("]:").map_or("", |(_, url)| url.trim());
        let url = url.split_whitespace().next().unwrap_or("");
        // Right after it, `    code` or `2. a` are only text: not without it.
        let next = (line + 1 < doc.line_count()).then(|| doc.line(line + 1));
        let next = next.and_then(|l| l.chars().next());
        let safe = next.is_none_or(|c| c == '[' || c.is_alphabetic()) || doc.is_blank(line + 1);
        (alone
            && safe
            && !matches!(url, "" | "#" | "<>" | "<#>")
            && !separates(doc, line, &mut last))
        .then(|| Fix::new(whole_line(doc, line), Insert::Nothing))
    };

    let mut defined: HashSet<&str> = HashSet::new();
    let mut lines: Vec<usize> = Vec::new();
    let definitions: Vec<_> = doc.parsed.definitions().collect();
    if !definitions.is_empty() {
        let used: HashSet<String> = links(doc)
            .filter(|l| !matches!(l.kind, Kind::Auto | Kind::Inline))
            .map(|l| normalize_label(l.to))
            .collect();
        for d in &definitions {
            defined.insert(d.label);
            let (first, last) = doc.lines_of(&d.range);
            lines.push(first);
            if !used.contains(d.label) && !ignored(d.label) {
                let fix = (first == last).then(|| line_fix(first)).flatten();
                sink.report(doc.line_range(first), Detail::Note("Unused"), fix);
            }
        }
        // One given again is in no block, nor in the definitions.
        for line in doc.body..doc.line_count() {
            let text = doc.line(line);
            let inner = text.trim_start_matches([' ', '>']);
            if doc.in_code[line] || !inner.starts_with('[') || lines.binary_search(&line).is_ok() {
                continue;
            }
            let Some((label, _)) = inner[1..].split_once("]:") else {
                continue;
            };
            let label = normalize_label(label);
            let at = doc.line_start(line) + text.len() - inner.len();
            let block = doc.parsed.block(doc.parsed.block_ix_at(at));
            let in_block = block.is_some_and(|b| b.range.start <= at);
            if !in_block && defined.contains(&*label) && !ignored(&label) {
                sink.report(
                    doc.line_range(line),
                    Detail::Note("Duplicate"),
                    line_fix(line),
                );
            }
        }
    }

    let notes = doc.marks.iter().filter(|m| m.kind == MarkKind::Link);
    let notes = notes.filter_map(|m| {
        let label = doc.text[m.range.clone()].strip_prefix('[')?;
        let (label, defines) = match label.strip_suffix("]:") {
            Some(label) => (label, true),
            None => (label.strip_suffix(']')?, false),
        };
        let label = label.starts_with('^').then(|| normalize_label(label))?;
        Some((m.range.start, label, defines))
    });
    let (definitions, references): (Vec<_>, Vec<_>) = notes.partition(|n| n.2);
    let used: HashSet<String> = references.into_iter().map(|n| n.1).collect();
    let mut seen: HashSet<String> = HashSet::new();
    for (at, label, _) in definitions {
        let note = match (seen.contains(&label), used.contains(&label)) {
            (true, _) => "Duplicate",
            (false, false) => "Unused",
            (false, true) => "",
        };
        if !note.is_empty() && !ignored(&label) {
            sink.report(doc.line_range(doc.line_of(at)), Detail::Note(note), None);
        }
        seen.insert(label);
    }
}

/// Links written in a way the options turn off (all are allowed by
/// default). No fix yet.
pub(super) fn md054(doc: &Doc, sink: &mut Sink) {
    let o = &doc.opts.link_styles;
    if o.autolink && o.inline && o.full && o.collapsed && o.shortcut && o.url_inline {
        return;
    }
    for link in links(doc) {
        let allowed = match link.kind {
            Kind::Auto => o.autolink,
            Kind::Full => o.full,
            Kind::Collapsed => o.collapsed,
            Kind::Shortcut => o.shortcut,
            Kind::Inline => {
                let url = link.to.trim_start_matches('(').trim_end_matches(')');
                let could_be_auto = o.autolink
                    && !link.image
                    && url == &doc.text[link.text.clone()]
                    && url.contains("://")
                    && !url.contains([' ', '<', '>']);
                o.inline && (o.url_inline || !could_be_auto)
            }
        };
        if !allowed {
            sink.report(link.range, Detail::None, None);
        }
    }
}

/// `[here](url)`: the text says nothing to who hears it alone. No fix.
pub(super) fn md059(doc: &Doc, sink: &mut Sink) {
    let plain = |s: &str| {
        let words = s.split(|c: char| !c.is_alphanumeric());
        let words: Vec<_> = words.filter(|w| !w.is_empty()).collect();
        words.join(" ").to_lowercase()
    };
    let prohibited: Vec<String> = doc.opts.prohibited_texts.iter().map(|t| plain(t)).collect();
    // (Longer texts can't match: most links stop here. With room for
    // punctuation and markup.)
    let longest = prohibited.iter().map(|t| t.len()).max().unwrap_or(0) * 2 + 16;
    let mut code: Option<Vec<Range<usize>>> = None;
    for link in links(doc) {
        if link.image || link.kind == Kind::Auto || link.text.len() > longest {
            continue;
        }
        if !prohibited.contains(&plain(&doc.text[link.text.clone()])) {
            continue;
        }
        let code = code.get_or_insert_with(|| {
            doc.covered(|m| matches!(m.kind, MarkKind::Code | MarkKind::Html))
        });
        if !touches(code, &link.text) {
            sink.report(link.text, Detail::None, None);
        }
    }
}
