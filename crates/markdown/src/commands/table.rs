//! GFM tables: format (align the pipes, pad the cells), and move between
//! cells with `Tab` / `Shift+Tab`.
//!
//! A table is the run of non-blank lines containing `|` around the cursor
//! whose second line is a delimiter row (`| --- | :-: |`). Cells are split
//! on unescaped `|` (as GFM does, even inside code spans). Widths count
//! chars, so wide (CJK) chars and emoji don't line up exactly. Rows get
//! empty cells up to the header's count; extra cells are kept.
//! Tables inside block quotes or list items are not handled yet.

use crate::lines;
use std::ops::Range;

use mdi_text::{Edit, Transaction};

use crate::model::Align;

/// Formats the table at the cursor, keeping the cursor in its cell.
/// `None` outside a table.
pub fn format_table(text: &str, selection: Range<usize>) -> Option<Transaction> {
    let table = Table::find(text, selection.start)?;
    let at = table.cell_at(text, selection.start);
    Some(table.write(at, Target::Same))
}

/// Formats the table and moves to the next cell (`back`: the previous one),
/// with the cursor at the end of its text. `Tab` in the last cell adds a
/// row. `None` outside a table.
pub fn next_cell(text: &str, selection: Range<usize>, back: bool) -> Option<Transaction> {
    let table = Table::find(text, selection.start)?;
    let at = table.cell_at(text, selection.start);
    Some(table.write(at, if back { Target::Prev } else { Target::Next }))
}

/// Where the cursor goes after formatting.
enum Target {
    /// Same cell, same offset in its text.
    Same,
    Next,
    Prev,
}

/// A cursor position: row (0 = header, 1 = delimiter row), column, and byte
/// offset in the cell's trimmed text.
#[derive(Clone, Copy)]
struct CellPos {
    row: usize,
    col: usize,
    offset: usize,
}

struct Table {
    /// Bytes of the table lines (without the final `\n`).
    range: Range<usize>,
    /// Trimmed cell texts per line; the delimiter row is `rows[1]`.
    rows: Vec<Vec<String>>,
    aligns: Vec<Align>,
    /// For each line: its start, and the byte ranges of its cells (trimmed).
    cells: Vec<(usize, Vec<Range<usize>>)>,
    /// The line break between rows: `\r\n` if the first row has one.
    eol: &'static str,
}

impl Table {
    fn find(text: &str, pos: usize) -> Option<Table> {
        let is_row = |line: &str| !line.trim().is_empty() && line.contains('|');
        let line = |start: usize| start..lines::end(text, start);

        let mut start = lines::start(text, pos);
        if !is_row(lines::at(text, start)) {
            return None;
        }
        while let Some(prev) = lines::prev(text, start)
            && is_row(lines::at(text, prev))
        {
            start = prev;
        }
        let mut ranges = vec![line(start)];
        while let Some(next) = lines::next(text, ranges[ranges.len() - 1].start)
            && is_row(lines::at(text, next))
        {
            ranges.push(line(next));
        }
        let end = ranges[ranges.len() - 1].end;
        let eol = if text[ranges[0].end..].starts_with("\r\n") {
            "\r\n"
        } else {
            "\n"
        };

        let cells: Vec<(usize, Vec<Range<usize>>)> = ranges
            .iter()
            .map(|r| (r.start, split_cells(&text[r.clone()])))
            .collect();
        let rows: Vec<Vec<String>> = cells
            .iter()
            .map(|(s, cs)| {
                cs.iter()
                    .map(|c| text[s + c.start..s + c.end].to_string())
                    .collect()
            })
            .collect();
        let aligns = rows.get(1).and_then(|r| delimiter_row(r))?;
        if rows[0].len() != aligns.len() {
            return None;
        }
        // The cursor must be in the table (a later run of `|` lines that is
        // not a table, e.g. a paragraph after it, is not formatted).
        (pos <= end).then_some(Table {
            range: start..end,
            rows,
            aligns,
            cells,
            eol,
        })
    }

    /// The cell holding byte `pos` of the text.
    fn cell_at(&self, text: &str, pos: usize) -> CellPos {
        let row = self
            .cells
            .iter()
            .rposition(|(start, _)| *start <= pos)
            .unwrap_or(0);
        let (start, cells) = &self.cells[row];
        let rel = pos - start;
        let line = &text[*start..];
        let leading_pipe = line.trim_start().starts_with('|');
        let col = unescaped_pipes(&line[..rel])
            .count()
            .saturating_sub(leading_pipe as usize)
            .min(cells.len().saturating_sub(1));
        let offset = cells
            .get(col)
            .map_or(0, |c| rel.clamp(c.start, c.end) - c.start);
        CellPos { row, col, offset }
    }

    fn write(&self, at: CellPos, target: Target) -> Transaction {
        let columns = self.rows.iter().map(Vec::len).max().unwrap_or(0);
        let mut widths = vec![3; columns];
        for (r, row) in self.rows.iter().enumerate() {
            if r == 1 {
                continue;
            }
            for (c, cell) in row.iter().enumerate() {
                widths[c] = widths[c].max(cell.chars().count());
            }
        }
        let header_cols = self.aligns.len();
        let mut rows = self.rows.clone();
        let mut at = at;
        match target {
            Target::Same => {}
            Target::Next => {
                at.col += 1;
                if at.col >= header_cols {
                    at.col = 0;
                    at.row += 1;
                }
                if at.row == 1 {
                    at.row = 2;
                }
                if at.row >= rows.len() {
                    rows.push(Vec::new());
                }
                at.offset = usize::MAX;
            }
            Target::Prev => {
                if at.col > 0 {
                    at.col -= 1;
                } else if at.row > 0 {
                    at.row -= if at.row == 2 { 2 } else { 1 };
                    at.col = header_cols - 1;
                }
                at.offset = usize::MAX;
            }
        }

        let mut out = String::new();
        let mut cursor = 0;
        for (r, row) in rows.iter().enumerate() {
            if r > 0 {
                out.push_str(self.eol);
            }
            out.push('|');
            for (c, &width) in widths.iter().enumerate() {
                if c >= header_cols && c >= row.len() {
                    break;
                }
                out.push(' ');
                if r == 1 {
                    out.push_str(&delimiter(self.aligns.get(c), width));
                } else {
                    let cell = row.get(c).map_or("", String::as_str);
                    let pad = width - cell.chars().count();
                    let align = self.aligns.get(c).copied().unwrap_or(Align::None);
                    let left = match align {
                        Align::Right => pad,
                        Align::Center => pad / 2,
                        Align::None | Align::Left => 0,
                    };
                    out.push_str(&" ".repeat(left));
                    if r == at.row && c == at.col {
                        cursor = out.len() + at.offset.min(cell.len());
                    }
                    out.push_str(cell);
                    out.push_str(&" ".repeat(pad - left));
                }
                if r == at.row && c == at.col && r == 1 {
                    cursor = out.len();
                }
                out.push_str(" |");
            }
        }
        let start = self.range.start;
        Transaction::new(vec![Edit::new(self.range.clone(), out)])
            .with_selection(start + cursor..start + cursor)
    }
}

/// Byte positions of the `|` not escaped with `\\`.
fn unescaped_pipes(line: &str) -> impl Iterator<Item = usize> + '_ {
    let mut escaped = false;
    line.bytes().enumerate().filter_map(move |(i, c)| {
        let pipe = c == b'|' && !escaped;
        escaped = c == b'\\' && !escaped;
        pipe.then_some(i)
    })
}

/// Trimmed cell ranges of a table line, split on unescaped `|`; the outer
/// pipes are optional.
fn split_cells(line: &str) -> Vec<Range<usize>> {
    let mut pipes: Vec<usize> = unescaped_pipes(line).collect();
    let first = line.len() - line.trim_start().len();
    let mut last = line.trim_end().len();
    let mut from = first;
    if pipes.first() == Some(&first) {
        from = first + 1;
        pipes.remove(0);
    }
    if pipes.last().is_some_and(|&p| p + 1 == last) {
        last -= 1;
        pipes.pop();
    }
    let mut bounds = Vec::new();
    for &p in &pipes {
        bounds.push(from..p);
        from = p + 1;
    }
    bounds.push(from..last.max(from));
    bounds
        .into_iter()
        .map(|r| {
            let s = &line[r.clone()];
            let start = r.start + s.len() - s.trim_start().len();
            start..start + s.trim().len()
        })
        .collect()
}

/// The alignments if `cells` is a delimiter row (`---`, `:--`, `:-:`, `--:`).
fn delimiter_row(cells: &[String]) -> Option<Vec<Align>> {
    cells
        .iter()
        .map(|c| {
            let left = c.starts_with(':');
            let right = c.ends_with(':') && c.len() > 1;
            let dashes = c.trim_start_matches(':').trim_end_matches(':');
            if dashes.is_empty() || !dashes.bytes().all(|b| b == b'-') {
                return None;
            }
            Some(match (left, right) {
                (true, true) => Align::Center,
                (true, false) => Align::Left,
                (false, true) => Align::Right,
                (false, false) => Align::None,
            })
        })
        .collect()
}

fn delimiter(align: Option<&Align>, width: usize) -> String {
    match align.copied().unwrap_or(Align::None) {
        Align::None => "-".repeat(width),
        Align::Left => format!(":{}", "-".repeat(width - 1)),
        Align::Right => format!("{}:", "-".repeat(width - 1)),
        Align::Center => format!(":{}:", "-".repeat(width - 2)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs `command` on `input` where `^` is the cursor (`|` is a pipe).
    fn run(command: impl Fn(&str, Range<usize>) -> Option<Transaction>, input: &str) -> String {
        let pos = input.find('^').expect("no cursor");
        let text = input.replacen('^', "", 1);
        let Some(tx) = command(&text, pos..pos) else {
            return "none".into();
        };
        let (span, new) = tx.compose(&text).unwrap();
        let mut out = format!("{}{new}{}", &text[..span.start], &text[span.end..]);
        out.insert(tx.selection.unwrap().start, '^');
        out
    }
    fn format(input: &str) -> String {
        run(format_table, input)
    }
    fn tab(input: &str) -> String {
        run(|t, s| next_cell(t, s, false), input)
    }
    fn untab(input: &str) -> String {
        run(|t, s| next_cell(t, s, true), input)
    }

    #[test]
    fn formats() {
        assert_eq!(
            format("a^|b\n-|-\nlong|x"),
            "| a^    | b   |\n| ---- | --- |\n| long | x   |"
        );
        assert_eq!(
            format("|x^|y|z|\n|:-|:-:|-:|\n|1|2|3|\n\ntext| after"),
            "| x^   |  y  |   z |\n| :-- | :-: | --: |\n| 1   |  2  |   3 |\n\ntext| after"
        );
    }

    /// B14: CRLF rows are formatted like LF ones; their `\r\n` stays.
    #[test]
    fn formats_crlf_rows() {
        assert_eq!(
            format("a^|b\r\n-|-\r\nlong|x\r\n"),
            "| a^    | b   |\r\n| ---- | --- |\r\n| long | x   |\r\n"
        );
    }

    #[test]
    fn keeps_the_cursor_in_its_cell() {
        assert_eq!(format("ab^c | d\n--|--"), "| ab^c | d   |\n| --- | --- |");
        assert_eq!(
            format("a | d\n--|--\n1|  2^"),
            "| a   | d   |\n| --- | --- |\n| 1   | 2^   |"
        );
        // In the padding or on a pipe: the nearest end of the cell text.
        assert_eq!(format("a  ^ | d\n--|--"), "| a^   | d   |\n| --- | --- |");
        assert_eq!(format("a |^ d\n--|--"), "| a   | ^d   |\n| --- | --- |");
    }

    #[test]
    fn pads_short_rows_and_keeps_escaped_pipes() {
        assert_eq!(
            format("a | b^\n--|--\n\\|x"),
            "| a   | b^   |\n| --- | --- |\n| \\|x |     |"
        );
        assert_eq!(
            format("a | b^\n--|--\n1|2|3"),
            // The delimiter row only covers the header's columns.
            "| a   | b^   |\n| --- | --- |\n| 1   | 2   | 3   |"
        );
    }

    #[test]
    fn tab_moves_between_cells() {
        let table = |cursor: usize| {
            let mut t = String::from("| a   | b   |\n| --- | --- |\n| 1   | 2   |");
            t.insert(cursor, '^');
            t
        };
        // Cursor at the end of: a = 3, b = 9, 1 = 31, 2 = 37.
        assert_eq!(tab("|a^|b|\n|-|-|\n|1|2|"), table(9));
        assert_eq!(tab(&table(9)), table(31)); // skips the delimiter row
        assert_eq!(untab(&table(31)), table(9));
        assert_eq!(untab(&table(9)), table(3));
        assert_eq!(untab(&table(3)), table(3));
        // Tab in the last cell adds a row.
        assert_eq!(
            tab(&table(37)),
            "| a   | b   |\n| --- | --- |\n| 1   | 2   |\n| ^    |     |"
        );
    }

    #[test]
    fn not_a_table() {
        assert_eq!(format("a | b^\nc | d"), "none");
        assert_eq!(format("plain^"), "none");
    }
}
