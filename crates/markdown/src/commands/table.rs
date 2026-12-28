//! GFM tables: format (align the pipes, pad the cells), move between cells
//! with `Tab` / `Shift+Tab`, add and delete rows and columns.
//!
//! A table is the run of non-blank lines containing `|` around the cursor
//! whose second line is a delimiter row (`| --- | :-: |`). Cells are split
//! on unescaped `|` (as GFM does, even inside code spans). CJK characters
//! and emoji count as two columns, as in the lint (MD060). Rows get
//! empty cells up to the header's count; extra cells are kept.
//! What its lines start with (`> `, the indent of a list item) stays; on the
//! line of a list marker, the next rows are indented as its text.

use crate::{drawn_edit::markers, lines, tables};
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

/// A change to the table's shape, from the cell at the cursor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableEdit {
    /// Not above the header, which has to stay first.
    RowAbove,
    RowBelow,
    ColumnLeft,
    ColumnRight,
    /// Not the header.
    DeleteRow,
    /// Not the only one.
    DeleteColumn,
}

/// Changes the table at the cursor, and formats it. The cursor goes to the
/// new cell, or to the one that takes the place of the deleted one. `text`
/// must hold the whole table: a column changes in all its rows. `None`
/// outside a table, or if the edit can't be done there.
pub fn edit_table(text: &str, selection: Range<usize>, edit: TableEdit) -> Option<Transaction> {
    let mut table = Table::find(text, selection.start)?;
    let mut at = table.cell_at(text, selection.start);
    let columns = table.aligns.len();
    // A cell past the header's is in no column.
    let col = at.col.min(columns - 1);
    match edit {
        TableEdit::RowAbove | TableEdit::RowBelow => {
            let row = match edit {
                TableEdit::RowAbove if at.row < 2 => return None,
                TableEdit::RowAbove => at.row,
                _ => (at.row + 1).max(2),
            };
            table.rows.insert(row, Vec::new());
            at.row = row;
            at.col = col;
        }
        TableEdit::ColumnLeft | TableEdit::ColumnRight => {
            let new = col + usize::from(edit == TableEdit::ColumnRight);
            table.aligns.insert(new, Align::None);
            for row in table.rows.iter_mut().filter(|row| row.len() >= new) {
                row.insert(new, String::new());
            }
            at.col = new;
        }
        TableEdit::DeleteRow => {
            if at.row < 2 {
                return None;
            }
            table.rows.remove(at.row);
            at.row = at.row.min(table.rows.len() - 1);
            at.col = col;
        }
        TableEdit::DeleteColumn => {
            if columns == 1 || at.col >= columns {
                return None;
            }
            table.aligns.remove(col);
            for row in table.rows.iter_mut().filter(|row| row.len() > col) {
                row.remove(col);
            }
            at.col = col.min(columns - 2);
        }
    }
    if at.row == 1 {
        at.row = 0; // From the delimiter row to the header.
    }
    at.offset = usize::MAX;
    Some(table.write(at, Target::Same))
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
    /// What is before the first row (`> - `), and before the others (`>   `).
    first: String,
    indent: String,
    /// The line break between rows: `\r\n` if the first row has one.
    eol: &'static str,
}

/// What a line starts with, before a table's row.
struct Prefix {
    len: usize,
    quotes: usize,
    /// A list marker or a footnote's label: nothing above goes on here.
    item: bool,
}

impl Prefix {
    fn of(line: &str) -> Prefix {
        let mut prefix = Prefix {
            len: line.len() - line.trim_start().len(),
            quotes: 0,
            item: false,
        };
        for marker in markers(line) {
            match &line[marker.clone()] {
                m if m.starts_with('>') => prefix.quotes += 1,
                // Text of the cell: a heading or a task holds no table.
                m if m.starts_with('#') || (m.starts_with('[') && !m.starts_with("[^")) => break,
                // `- | -`: the row under the header.
                _ if is_delimiters(&line[prefix.len..]) => break,
                _ => prefix.item = true,
            }
            prefix.len = marker.end;
        }
        prefix
    }
}

/// What starts the lines after the one that starts with `first`, in the same
/// quotes and items.
fn next_indent(first: &str) -> String {
    let mut out = String::new();
    let mut at = 0;
    for marker in markers(first) {
        let text = &first[marker.clone()];
        out.push_str(&first[at..marker.start]);
        match text.as_bytes()[0] {
            b'>' => out.push_str(text),
            b'[' => out.push_str("    "),
            // (A tab after it is as wide in the next lines, or wider.)
            _ => out.extend(text.chars().map(|c| if c == '\t' { c } else { ' ' })),
        }
        at = marker.end;
    }
    out + &first[at..]
}

impl Table {
    fn find(text: &str, pos: usize) -> Option<Table> {
        let is_row = |line: &str| !line.trim().is_empty() && line.contains('|');
        let prefix = |start: usize| Prefix::of(lines::at(text, start));
        let line = |start: usize| start..lines::end(text, start);

        let mut start = lines::start(text, pos);
        if !is_row(lines::at(text, start)) {
            return None;
        }
        let quotes = prefix(start).quotes;
        while !prefix(start).item
            && let Some(prev) = lines::prev(text, start)
            && is_row(lines::at(text, prev))
            && prefix(prev).quotes == quotes
        {
            start = prev;
        }
        let mut ranges = vec![line(start)];
        while let Some(next) = lines::next(text, ranges[ranges.len() - 1].start)
            && is_row(lines::at(text, next))
            && prefix(next).quotes == quotes
            && !prefix(next).item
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
            .map(|r| {
                let before = prefix(r.start).len;
                let cells = split_cells(&text[r.start + before..r.end]).into_iter();
                let cells = cells.map(|c| c.start + before..c.end + before);
                (r.start, cells.collect())
            })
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
        let first = text[start..start + prefix(start).len].to_string();
        let indent = next_indent(&first);
        // The cursor must be in the table (a later run of `|` lines that is
        // not a table, e.g. a paragraph after it, is not formatted).
        (pos <= end).then_some(Table {
            range: start..end,
            rows,
            aligns,
            cells,
            first,
            indent,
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
        let line = lines::at(text, *start);
        let leading_pipe = line[Prefix::of(line).len..].starts_with('|');
        let col = tables::pipes(&line[..rel])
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
                widths[c] = widths[c].max(tables::width(cell));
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
            out.push_str(if r == 0 { &self.first } else { &self.indent });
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
                    let pad = width - tables::width(cell);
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

/// Trimmed cell ranges of a table line, split on unescaped `|`; the outer
/// pipes are optional.
fn split_cells(line: &str) -> Vec<Range<usize>> {
    let mut pipes: Vec<usize> = tables::pipes(line).collect();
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

fn is_delimiters(row: &str) -> bool {
    let cells = split_cells(row).into_iter();
    let cells: Vec<String> = cells.map(|c| row[c].to_string()).collect();
    row.contains('|') && delimiter_row(&cells).is_some()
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

    /// Aligned as shown: 2 columns for CJK and emoji.
    #[test]
    fn formats_wide_characters() {
        assert_eq!(
            format("漢字漢^|b\n-|-\nabc|👍"),
            "| 漢字漢^ | b   |\n| ------ | --- |\n| abc    | 👍  |"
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
    fn adds_rows() {
        use TableEdit::*;
        let edit = |edit, input: &str| run(|t, s| edit_table(t, s, edit), input);
        let head = "| a   | b   |\n| --- | --- |\n";
        let text = "|a|b|\n|-|-|\n|1|2^|\n|3|4|\n\nx\n";
        assert_eq!(
            edit(RowAbove, text),
            format!("{head}|     | ^    |\n| 1   | 2   |\n| 3   | 4   |\n\nx\n")
        );
        assert_eq!(
            edit(RowBelow, text),
            format!("{head}| 1   | 2   |\n|     | ^    |\n| 3   | 4   |\n\nx\n")
        );
        // From the header: the first row under it, nothing above.
        let first = format!("{head}| ^    |     |\n| 1   | 2   |");
        assert_eq!(edit(RowBelow, "|a^|b|\n|-|-|\n|1|2|"), first);
        assert_eq!(edit(RowBelow, "|a|b|\n|-^|-|\n|1|2|"), first);
        assert_eq!(edit(RowAbove, "|a^|b|\n|-|-|\n|1|2|"), "none");
        assert_eq!(edit(RowAbove, "|a|b|\n|-^|-|\n|1|2|"), "none");
        // From a cell too many.
        assert_eq!(
            edit(RowBelow, "|a|\n|-|\n|1|2^|"),
            "| a   |\n| --- |\n| 1   | 2   |\n| ^    |"
        );
    }

    #[test]
    fn adds_columns() {
        use TableEdit::*;
        let edit = |edit, input: &str| run(|t, s| edit_table(t, s, edit), input);
        // The short row and the alignments follow.
        let text = "|a|b|\n|:-|-:|\n|1|2^|\n|3|";
        assert_eq!(
            edit(ColumnLeft, text),
            "| a   |     |   b |\n| :-- | --- | --: |\n| 1   | ^    |   2 |\n| 3   |     |     |"
        );
        assert_eq!(
            edit(ColumnRight, text),
            "| a   |   b |     |\n| :-- | --: | --- |\n| 1   |   2 | ^    |\n| 3   |     |     |"
        );
        assert_eq!(
            edit(ColumnLeft, "|a^|\r\n|-|\r\n|\\|1|"),
            "| ^    | a   |\r\n| --- | --- |\r\n|     | \\|1 |"
        );
    }

    #[test]
    fn deletes_rows_and_columns() {
        use TableEdit::*;
        let edit = |edit, input: &str| run(|t, s| edit_table(t, s, edit), input);
        let head = "| a   | b   |\n| --- | --- |\n";
        assert_eq!(
            edit(DeleteRow, "|a|b|\n|-|-|\n|1^|2|\n|3|4|"),
            format!("{head}| 3^   | 4   |")
        );
        assert_eq!(
            edit(DeleteRow, "|a|b|\n|-|-|\n|1|2|\n|3|4^|"),
            format!("{head}| 1   | 2^   |")
        );
        // The last one: to the header, which stays.
        assert_eq!(
            edit(DeleteRow, "|a|b|\n|-|-|\n|1^|2|\n\nx"),
            "| a^   | b   |\n| --- | --- |\n\nx"
        );
        assert_eq!(edit(DeleteRow, "|a^|b|\n|-|-|\n|1|2|"), "none");
        assert_eq!(
            edit(DeleteColumn, "|a|b|c|\n|-|:-:|-:|\n|1|2^|3|\n|4|"),
            "| a   |   c |\n| --- | --: |\n| 1   |   3^ |\n| 4   |     |"
        );
        assert_eq!(
            edit(DeleteColumn, "|a|b^|\n|-|-|\n|1|2|"),
            "| a^   |\n| --- |\n| 1   |"
        );
        assert_eq!(edit(DeleteColumn, "|a^|\n|-|\n|1|"), "none");
        assert_eq!(edit(DeleteColumn, "a^ b"), "none");
    }

    /// In a list item, the table stays in it.
    #[test]
    fn keeps_the_indent() {
        assert_eq!(
            format("- x\n\n  |a^|b|\n  |-|-|\n  |1|2|"),
            "- x\n\n  | a^   | b   |\n  | --- | --- |\n  | 1   | 2   |"
        );
    }

    #[test]
    fn in_quotes_and_items() {
        assert_eq!(
            format("> |a|b|\n>|-|-|\n> |lo^ng|2|\n> x"),
            "> | a    | b   |\n> | ---- | --- |\n> | lo^ng | 2   |\n> x"
        );
        assert_eq!(
            format("- a | b\n- |a|b|\n  |-|-|\n  |1^|2|\n- c | d"),
            "- a | b\n- | a   | b   |\n  | --- | --- |\n  | 1^   | 2   |\n- c | d"
        );
        assert_eq!(
            tab("> 1. |a^|\n>    |-|"),
            "> 1. | a   |\n>    | --- |\n>    | ^    |"
        );
        // A quote ends where its marks do; the cursor in them.
        assert_eq!(
            format("a | b\n>^ |c|\n> |-|\nd | e"),
            "a | b\n> | ^c   |\n> | --- |\nd | e"
        );
        let edit = |edit, input: &str| run(|t, s| edit_table(t, s, edit), input);
        assert_eq!(
            edit(TableEdit::ColumnLeft, "- > |a^|\n  > |-|\n  > |1|"),
            "- > | ^    | a   |\n  > | --- | --- |\n  > |     | 1   |"
        );
    }

    /// The command changes what the parser says is a table, and the cells
    /// stay as they are.
    #[test]
    fn the_parser_agrees() {
        use crate::{model::BlockKind, parse};
        let cells = |text: &str| -> Option<Vec<String>> {
            parse(text).blocks().find_map(|b| match &b.kind {
                BlockKind::Table(_) => Some(b.texts().map(|t| t.text.to_string()).collect()),
                _ => None,
            })
        };
        let starts = [
            "", "  ", "> ", ">", "> > ", "- ", "-   ", "-\t", "* ", "1. ", "10) ", "> - ", "- > ",
            "- - ", "[^1]: ", "> [^1]: ",
        ];
        let tables = [
            ["|a|b|", "|-|:-:|", "|`c`|d|"],
            ["a | b", "--|--", "c | d"],
            ["|a|b|", "|-|-|", "- c | d"],
            ["|a|b|", "|-|-|", "1. c | d"],
            ["|a|b|", "|-|-|", "> c | d"],
            ["|a|b|", "|-|-|", "-c | d"],
            ["a | b", "- | -", "c | d"],
        ];
        for start in starts {
            for [head, delimiters, row] in tables {
                let next = next_indent(start);
                let text = format!("{start}{head}\n{next}{delimiters}\n{next}{row}\n");
                let before = cells(&text).unwrap_or_else(|| panic!("no table: {text:?}"));
                let at = text.find('a').unwrap();
                let tx = format_table(&text, at..at).unwrap_or_else(|| panic!("{text:?}"));
                let (span, new) = tx.compose(&text).unwrap();
                let after = format!("{}{new}{}", &text[..span.start], &text[span.end..]);
                assert_eq!(cells(&after), Some(before), "{text:?} -> {after:?}");
                assert_eq!(
                    parse(&after).block_count(),
                    parse(&text).block_count(),
                    "{after:?}"
                );
            }
        }
    }

    /// Not an item, for the parser either.
    #[test]
    fn spaced_dashes() {
        for start in ["", "> "] {
            let text = format!("{start}a^ | b\n{start}- | -\n{start}c | d");
            let head = format!("{start}| a^   | b   |\n{start}| --- | --- |\n");
            assert_eq!(format(&text), format!("{head}{start}| c   | d   |"));
            assert_eq!(crate::parse(&text).block_count(), 1);
        }
    }

    #[test]
    fn not_a_table() {
        assert_eq!(format("a | b^\nc | d"), "none");
        assert_eq!(format("plain^"), "none");
    }
}
