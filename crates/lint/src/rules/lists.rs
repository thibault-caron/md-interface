//! Where list items start.

use std::{ops::Range, sync::Arc};

use mdi_markdown::parse;

use crate::{
    Detail, Fix, Insert, Sink,
    doc::{Doc, Item},
};

/// Bytes between the start of the line and an item's marker.
fn column(doc: &Doc, item: &Item) -> usize {
    item.marker.start - doc.line_start(doc.line_of(item.marker.start))
}

/// An item in the wrong column: its index, the column wanted, its own.
struct Wrong {
    ix: usize,
    expected: usize,
    actual: usize,
}

/// The items of one list start in the same column, the first one's; or in
/// an ordered list, their numbers end in the same column. As in markdownlint,
/// bullets get no fix here: MD007's moves them.
pub(super) fn md005(doc: &Doc, sink: &mut Sink) {
    // Per list: its first item's column, where that marker ends, and
    // whether the numbers are aligned on their end.
    let lists = doc.items.iter().map(|i| i.list + 1).max().unwrap_or(0);
    let mut firsts: Vec<Option<(usize, usize, bool)>> = vec![None; lists];
    let mut wrong = Vec::new();
    for (ix, item) in doc.items.iter().enumerate() {
        let actual = column(doc, item);
        let len = item.marker.len();
        let (first, first_end, by_end) =
            firsts[item.list].get_or_insert((actual, actual + len, false));
        if actual == *first && !*by_end {
            continue;
        }
        if item.ordered && actual + len == *first_end {
            *by_end = true;
            continue;
        }
        let expected = match *by_end {
            true => first_end.saturating_sub(len),
            false => *first,
        };
        wrong.push(Wrong {
            ix,
            expected,
            actual,
        });
    }
    // (An item moves with the one it is in, and by itself if ordered.)
    let own = |ix: usize, with_parent: i64| {
        let w = wrong.binary_search_by_key(&ix, |w| w.ix).ok();
        let w = w.map(|i| &wrong[i]).filter(|_| doc.items[ix].ordered);
        with_parent + w.map_or(0, |w| w.expected as i64 - w.actual as i64)
    };
    report(doc, sink, &wrong, own, |item| item.ordered);
}

/// Bullets indented by `indent` (2) more at each level, from 0 (or from
/// `start_indent` with `start_indented`). Not in ordered lists, whose
/// numbers decide.
pub(super) fn md007(doc: &Doc, sink: &mut Sink) {
    let o = doc.opts;
    let base = match o.list_start_indented {
        true => o.list_start_indent.unwrap_or(o.list_indent) as usize,
        false => 0,
    };
    // Per item: the bullet lists around it, up to a quote; `None` if one of
    // them is ordered, or if it is.
    let mut levels: Vec<Option<usize>> = Vec::with_capacity(doc.items.len());
    // Per item: how far it is from its place.
    let mut off: Vec<Option<i64>> = Vec::with_capacity(doc.items.len());
    let mut wrong = Vec::new();
    for (ix, item) in doc.items.iter().enumerate() {
        let outer = item.parent.filter(|&p| doc.items[p].quote == item.quote);
        let level = match outer {
            _ if item.ordered => None,
            Some(p) => levels[p].map(|l| l + 1),
            None => Some(0),
        };
        levels.push(level);
        let Some(level) = level else {
            off.push(None);
            continue;
        };
        // Counted from the quote's `> `.
        let line = doc.line_start(doc.line_of(item.marker.start));
        let before = &doc.text[line..item.marker.start];
        let quote = before.rfind('>').map_or(0, |i| {
            i + 1 + usize::from(before[i + 1..].starts_with([' ', '\t']))
        });
        let actual = before.len() - quote;
        let footnote = if item.footnote { 4 } else { 0 };
        let expected = footnote + base + level * o.list_indent as usize;
        off.push(Some(expected as i64 - actual as i64));
        if actual != expected {
            wrong.push(Wrong {
                ix,
                expected,
                actual,
            });
        }
    }
    let to = |ix: usize, with_parent: i64| off[ix].unwrap_or(with_parent);
    report(doc, sink, &wrong, to, |_| true);
}

/// Reports `wrong` (by index). `to(item, d)`: how far an item has to move,
/// if the one it is in moves by `d`. All the problems of a list and those
/// nested in it (and of the lists right after it) share one fix, which
/// moves all of it: a line moved alone could leave its item, or join
/// another.
fn report(
    doc: &Doc,
    sink: &mut Sink,
    wrong: &[Wrong],
    to: impl Fn(usize, i64) -> i64,
    fixable: impl Fn(&Item) -> bool,
) {
    let mut wrong = wrong.iter().peekable();
    let mut start = 0;
    while start < doc.items.len() && wrong.peek().is_some() {
        // The outermost lists from `start` on, with nothing between them.
        let quote = doc.items[start].quote;
        let mut list = doc.items[start].list;
        let mut text_end = 0;
        let same = |i: &&Item| {
            let next_block = || {
                let block = |at| doc.parsed.block_ix_at(at);
                i.quote == quote && block(text_end) == block(i.marker.start)
            };
            let same = i.parent.is_some() || i.list == list || next_block();
            if i.parent.is_none() {
                list = i.list;
            }
            text_end = text_end.max(i.end);
            same
        };
        let len = doc.items[start..].iter().take_while(same).count().max(1);
        let items = start..start + len;
        start = items.end;
        if wrong.peek().is_none_or(|w| w.ix >= items.end) {
            continue;
        }
        let mut fix = None;
        while let Some(w) = wrong.next_if(|w| w.ix < items.end) {
            let item = &doc.items[w.ix];
            let fix = fixable(item)
                .then(|| fix.get_or_insert_with(|| reindent(doc, items.clone(), &to)))
                .and_then(|fix| fix.clone());
            let detail = Detail::Count {
                expected: w.expected as u32,
                actual: w.actual as u32,
                side: None,
            };
            sink.report(item.marker.clone(), detail, fix);
        }
    }
}

/// The fix moving each item of an outermost list with its lines. `None` if
/// what is shown would change (checked by parsing the result), or where
/// spaces are not enough: tabs, items on one line, a quote in an item.
fn reindent(doc: &Doc, items: Range<usize>, to: &impl Fn(usize, i64) -> i64) -> Option<Fix> {
    let base = items.start;
    let items = &doc.items[items];
    let line_of = |i: &Item| doc.line_of(i.marker.start);
    let mut moves: Vec<i64> = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        let outer = item.parent.map(|p| p - base);
        let with_parent = outer.map_or(0, |p| moves[p]);
        let by = to(base + i, with_parent);
        let stuck = item.quote != items[0].quote
            || outer.is_some_and(|p| line_of(&items[p]) == line_of(item));
        if by != with_parent && stuck {
            return None;
        }
        moves.push(by);
    }

    let first = line_of(&items[0]);
    let end = items.iter().map(|i| i.end.max(i.marker.end)).max()?;
    let last = doc.line_of(end - 1);
    let mut edits: Vec<(Range<usize>, u32)> = Vec::new();
    let mut next = 0;
    // The items the line is in.
    let mut open: Vec<usize> = Vec::new();
    for line in first..=last {
        let start = doc.line_start(line);
        let at = start + quote_prefix(doc.line(line), items[0].quote);
        let rest = &doc.text[at..doc.line_range(line).end];
        let indent = rest.len() - rest.trim_start_matches([' ', '\t']).len();
        if indent == rest.len() {
            continue;
        }
        let mut own = None;
        while next < items.len() && line_of(&items[next]) == line {
            let outer = items[next].parent.map(|p| p - base);
            while open.last().is_some_and(|&o| Some(o) != outer) {
                open.pop();
            }
            open.push(next);
            own = own.or(Some(next));
            next += 1;
        }
        if own.is_none() {
            // In the item's blocks, or as far right as its text.
            let holds = |&i: &usize| {
                let item = &items[i];
                start < item.end || at + indent - start > column(doc, item) + item.marker.len()
            };
            while open.last().is_some_and(|i| !holds(i)) {
                open.pop();
            }
        }
        let by = own.or(open.last().copied()).map_or(0, |i| moves[i]);
        if by == 0 {
            continue;
        }
        let too_far = by + (indent as i64) < 0;
        let marker_apart = own.is_some_and(|i| items[i].marker.start != at + indent);
        if rest[..indent].contains('\t') || (own.is_some() && too_far) || marker_apart {
            return None;
        }
        let removed = (-by).clamp(0, indent as i64) as usize;
        edits.push((at..at + removed, by.max(0) as u32));
    }

    // With the block after it: it could join the last item. And if the list
    // moves right, the one before: the list could join it.
    let start = doc.line_start(first);
    let mut after = doc.parsed.block(doc.parsed.block_ix_at(end));
    // (`end` is trimmed: this may still be the list's last block.)
    if after.as_ref().is_some_and(|b| b.range.start < end) {
        after = doc.parsed.block(doc.parsed.block_ix_at(end) + 1);
    }
    let to = after.map_or(end, |b| b.range.end);
    let to = doc.line_range(doc.line_of(to.max(end) - 1)).end;
    let before = doc.parsed.block_ix_at(items[0].marker.start);
    let from = match before.checked_sub(1) {
        Some(ix) if moves[0] > 0 => doc.parsed.block(ix).map_or(start, |b| b.range.start),
        _ => start,
    };
    let from = doc.line_start(doc.line_of(from.min(start)));
    let mut new = String::new();
    let mut done = from;
    for (range, spaces) in &edits {
        new.push_str(&doc.text[done..range.start]);
        new.extend(std::iter::repeat_n(' ', *spaces as usize));
        done = range.end;
    }
    new.push_str(&doc.text[done..to]);
    if !shown_alike(&doc.text[from..to], &new) {
        return None;
    }
    let range = start..doc.line_range(last).end;
    Some(Fix::new(range, Insert::Indent(Arc::from(edits))))
}

/// Bytes of the `> `s that start `line`, at most `quotes` of them.
fn quote_prefix(line: &str, quotes: u8) -> usize {
    let mut at = 0;
    for _ in 0..quotes {
        let Some(rest) = line[at..].trim_start_matches(' ').strip_prefix('>') else {
            break;
        };
        at = line.len() - rest.len() + usize::from(rest.starts_with(' '));
    }
    at
}

/// Both texts make the same blocks.
fn shown_alike(a: &str, b: &str) -> bool {
    let (a, b) = (parse(a), parse(b));
    a.block_count() == b.block_count()
        && a.definitions().count() == b.definitions().count()
        && a.blocks().zip(b.blocks()).all(|(a, b)| {
            (&a.kind, a.depth, a.quote, &a.inlines) == (&b.kind, b.depth, b.quote, &b.inlines)
        })
}
