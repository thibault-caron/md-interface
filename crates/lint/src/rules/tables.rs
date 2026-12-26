//! How tables are written. All read the source lines of each table: a cell
//! ends at a `|` without a `\` before it, even in code (GFM).

use std::ops::Range;

use crate::{Detail, Fix, Insert, Sink, doc::Doc};

/// A row, from its first pipe or cell to its last.
struct Row<'a> {
    /// Where the row starts in the text.
    at: usize,
    line_start: usize,
    source: &'a str,
}

impl Row<'_> {
    /// Its pipes, from `at`.
    fn pipes(&self) -> impl Iterator<Item = usize> + '_ {
        let bytes = self.source.as_bytes();
        let pipe = |&i: &usize| bytes[i] == b'|' && (i == 0 || bytes[i - 1] != b'\\');
        (0..bytes.len()).filter(pipe)
    }

    fn starts_with_pipe(&self) -> bool {
        self.source.starts_with('|')
    }

    fn ends_with_pipe(&self) -> bool {
        self.pipes()
            .last()
            .is_some_and(|i| i + 1 == self.source.len())
    }
}

fn rows<'a>(doc: &'a Doc, table: &Range<usize>) -> impl Iterator<Item = Row<'a>> {
    let (first, last) = doc.lines_of(table);
    let start = table.start;
    let quoted = {
        let block = doc.parsed.block(doc.parsed.block_ix_at(start));
        block.is_some_and(|b| b.quote > 0)
    };
    (first..=last).map(move |line| {
        let range = doc.line_range(line);
        let from = if line == first { start } else { range.start };
        let text = &doc.text[from..range.end];
        let blank = |c: char| c == ' ' || c == '\t' || (quoted && c == '>');
        let source = text.trim_start_matches(blank);
        Row {
            at: range.end - source.len(),
            line_start: range.start,
            source: source.trim_end(),
        }
    })
}

/// A pipe at each end of every row, or not: as in the first row of the
/// document (of each table with `per_table`), or `style`. No fix.
pub(super) fn md055(doc: &Doc, sink: &mut Sink) {
    let name = |leading: bool, trailing: bool| match (leading, trailing) {
        (true, true) => "leading_and_trailing",
        (true, false) => "leading_only",
        (false, true) => "trailing_only",
        (false, false) => "no_leading_or_trailing",
    };
    let per_table = doc.opts.pipe_style == "per_table";
    let mut wanted = match doc.opts.pipe_style {
        "" | "per_table" => None,
        "leading_and_trailing" => Some((true, true)),
        "leading_only" => Some((true, false)),
        "trailing_only" => Some((false, true)),
        _ => Some((false, false)),
    };
    for table in &doc.tables {
        if per_table {
            wanted = None;
        }
        for row in rows(doc, table).filter(|r| !r.source.is_empty()) {
            let actual = (row.starts_with_pipe(), row.ends_with_pipe());
            let expected = *wanted.get_or_insert(actual);
            let detail = Detail::Style {
                expected: name(expected.0, expected.1),
                actual: name(actual.0, actual.1),
            };
            let chars = |c: Option<char>| c.map_or(0, char::len_utf8);
            if actual.0 != expected.0 {
                let len = chars(row.source.chars().next());
                sink.report(row.at..row.at + len, detail.clone(), None);
            }
            if actual.1 != expected.1 {
                let end = row.at + row.source.len();
                let len = chars(row.source.chars().next_back());
                sink.report(end - len..end, detail, None);
            }
        }
    }
}

/// As many cells in each row as in the header: missing ones are shown
/// empty, extra ones not at all. No fix.
pub(super) fn md056(doc: &Doc, sink: &mut Sink) {
    for table in &doc.tables {
        let mut expected = None;
        for row in rows(doc, table).filter(|r| !r.source.is_empty()) {
            let ends = usize::from(row.starts_with_pipe()) + usize::from(row.ends_with_pipe());
            let actual = (row.pipes().count() + 1).saturating_sub(ends).max(1);
            let expected = *expected.get_or_insert(actual);
            if actual == expected {
                continue;
            }
            let end = row.at + row.source.len();
            let start = if actual < expected {
                end - row.source.chars().next_back().map_or(0, char::len_utf8)
            } else {
                // The first extra cell.
                let before = expected - 1 + usize::from(row.starts_with_pipe());
                row.at + row.pipes().nth(before).map_or(0, |i| i + 1)
            };
            let detail = Detail::Count {
                expected: expected as u32,
                actual: actual as u32,
                side: Some(match actual < expected {
                    true => "Too few cells",
                    false => "Too many cells, the last ones are not shown",
                }),
            };
            sink.report(start..end, detail, None);
        }
    }
}

type Found = (Range<usize>, &'static str, Option<Fix>);

/// Each table in one style: `aligned` (pipes under the header's), `compact`
/// (one space around the cells) or `tight` (none). Any of them by default:
/// the one that leaves the fewest problems. `aligned_delimiter`: in the last
/// two, the `|---|` row is aligned with the header. Fixes for these two;
/// "format table" aligns.
pub(super) fn md060(doc: &Doc, sink: &mut Sink) {
    let style = doc.opts.table_style;
    let allowed = |s: &str| style.is_empty() || style == s;
    for table in &doc.tables {
        let rows: Vec<Row> = rows(doc, table).collect();
        let mut best: Option<Vec<Found>> = None;
        let mut offer = |found: Vec<Found>| {
            if best.as_ref().is_none_or(|b| found.len() < b.len()) {
                best = Some(found);
            }
        };
        if allowed("aligned") {
            offer(misaligned(doc, &rows));
        }
        for (name, spaces) in [("compact", 1), ("tight", 0)] {
            if !allowed(name) {
                continue;
            }
            let mut found = Vec::new();
            if doc.opts.aligned_delimiter {
                found = misaligned(doc, &rows[..rows.len().min(2)]);
            }
            for row in &rows {
                spacing(doc, row, spaces, &mut found);
            }
            offer(found);
        }
        for (range, note, fix) in best.unwrap_or_default() {
            sink.report(range, Detail::Note(note), fix);
        }
    }
}

/// The pipes that are not under one of the header's.
fn misaligned(doc: &Doc, rows: &[Row]) -> Vec<Found> {
    // Each pipe with the columns before it.
    let columns = |row: &Row| {
        let mut width = Width::default();
        width.add(&doc.text[row.line_start..row.at]);
        let mut done = 0;
        let pipes = row.pipes().map(|i| {
            width.add(&row.source[done..i]);
            done = i;
            (row.at + i, width.columns)
        });
        pipes.collect::<Vec<_>>()
    };
    let Some((header, rows)) = rows.split_first() else {
        return Vec::new();
    };
    let header = columns(header);
    let mut out = Vec::new();
    for row in rows {
        // Both go up: one walk. A row with more pipes than the header may
        // have them anywhere once all of the header's are used.
        let row = columns(row);
        let mut next = header.iter().peekable();
        let mut used = 0;
        for (at, column) in row {
            if used == header.len() {
                break;
            }
            while next.next_if(|h| h.1 < column).is_some() {}
            if next.next_if(|h| h.1 == column).is_some() {
                used += 1;
            } else {
                out.push((at..at + 1, "Pipe not aligned with the header's", None));
            }
        }
    }
    out
}

/// The pipes of `row` without exactly `spaces` (0 or 1) next to them, inside
/// the row.
fn spacing(doc: &Doc, row: &Row, spaces: usize, out: &mut Vec<Found>) {
    let blank = [' ', '\t'];
    let mut side = |pipe: usize, at: Range<usize>| {
        let have = at.len();
        if have == spaces {
            return;
        }
        let note = match have < spaces {
            true => "No space next to the pipe",
            false if spaces == 0 => "Space next to the pipe",
            false => "More than one space next to the pipe",
        };
        let at = row.at + at.start..row.at + at.end;
        // `-|a|` with a space would become a list, `#|a|` a heading.
        let before = &doc.text[row.at..at.start];
        let marker = matches!(before, "-" | "+" | "*")
            || (!before.is_empty() && before.trim_start_matches('#').is_empty())
            || before
                .strip_suffix(['.', ')'])
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        // `\ |` without its space is an escaped pipe.
        let escapes = spaces == 0 && before.ends_with('\\');
        let fix = (!marker && !escapes).then(|| Fix::new(at, Insert::Spaces(spaces as u32)));
        let pipe = row.at + pipe;
        out.push((pipe..pipe + 1, note, fix));
    };
    for i in row.pipes() {
        let before = &row.source[..i];
        if !before.is_empty() {
            side(i, before.trim_end_matches(blank).len()..i);
        }
        let after = &row.source[i + 1..];
        if !after.is_empty() {
            let len = after.len() - after.trim_start_matches(blank).len();
            side(i, i + 1..i + 1 + len);
        }
    }
}

/// Columns a text takes in a fixed-width font: 2 for CJK and emoji, 0 for
/// marks on the letter before.
#[derive(Default)]
struct Width {
    columns: usize,
    last: usize,
    joined: bool,
}

impl Width {
    fn add(&mut self, text: &str) {
        for c in text.chars() {
            let width = match u32::from(c) {
                0x20..=0x7e => 1,
                // An emoji joined to the one before is part of it.
                0x200d => {
                    self.joined = true;
                    continue;
                }
                _ if self.joined => 0,
                // Shown as an emoji.
                0xfe0f => usize::from(self.last == 1),
                0..0x20
                | 0x7f..0xa0
                | 0xad
                | 0x300..=0x36f
                | 0x483..=0x489
                | 0x591..=0x5bd
                | 0x610..=0x61a
                | 0x64b..=0x65f
                | 0x200b..=0x200f
                | 0x20d0..=0x20ff
                | 0xfe00..=0xfe0e
                | 0x1f3fb..=0x1f3ff
                | 0xe0000..=0xe01ef => 0,
                0x1100..=0x115f
                | 0x231a..=0x231b
                | 0x23e9..=0x23ec
                | 0x23f0
                | 0x23f3
                | 0x25fd..=0x25fe
                | 0x2614..=0x2615
                | 0x2648..=0x2653
                | 0x267f
                | 0x2693
                | 0x26a1
                | 0x26aa..=0x26ab
                | 0x26bd..=0x26be
                | 0x26c4..=0x26c5
                | 0x26ce
                | 0x26d4
                | 0x26ea
                | 0x26f2..=0x26f3
                | 0x26f5
                | 0x26fa
                | 0x26fd
                | 0x2705
                | 0x270a..=0x270b
                | 0x2728
                | 0x274c
                | 0x274e
                | 0x2753..=0x2755
                | 0x2757
                | 0x2795..=0x2797
                | 0x27b0
                | 0x27bf
                | 0x2b1b..=0x2b1c
                | 0x2b50
                | 0x2b55
                | 0x2e80..=0x303e
                | 0x3041..=0xa4cf
                | 0xa960..=0xa97f
                | 0xac00..=0xd7a3
                | 0xf900..=0xfaff
                | 0xfe30..=0xfe6f
                | 0xff01..=0xff60
                | 0xffe0..=0xffe6
                | 0x1f004
                | 0x1f0cf
                | 0x1f18e
                | 0x1f191..=0x1f19a
                | 0x1f200..=0x1f320
                | 0x1f32d..=0x1f335
                | 0x1f337..=0x1f37c
                | 0x1f37e..=0x1f393
                | 0x1f3a0..=0x1f3ca
                | 0x1f3cf..=0x1f3d3
                | 0x1f3e0..=0x1f3f0
                | 0x1f3f4
                | 0x1f3f8..=0x1f43e
                | 0x1f440
                | 0x1f442..=0x1f4fc
                | 0x1f4ff..=0x1f53d
                | 0x1f54b..=0x1f567
                | 0x1f57a
                | 0x1f595..=0x1f596
                | 0x1f5a4
                | 0x1f5fb..=0x1f64f
                | 0x1f680..=0x1f6c5
                | 0x1f6cc
                | 0x1f6d0..=0x1f6df
                | 0x1f6eb..=0x1f6ec
                | 0x1f6f4..=0x1f6fc
                | 0x1f7e0..=0x1f7eb
                | 0x1f7f0
                | 0x1f90c..=0x1f9ff
                | 0x1fa70..=0x1faff
                | 0x20000..=0x3fffd => 2,
                _ => 1,
            };
            self.joined = false;
            self.columns += width;
            if width > 0 {
                self.last = width;
            }
        }
    }
}
