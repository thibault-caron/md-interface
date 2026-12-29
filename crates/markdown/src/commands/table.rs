//! GFM tables: format (align the pipes, pad the cells), move between cells
//! with `Tab` / `Shift+Tab`, add and delete rows and columns.
//!
//! The parser tells which lines are a table's ([`Parsed::table_at`]). Cells
//! are split on unescaped `|` (as GFM does, even inside code spans). CJK
//! characters and emoji count as two columns, as in the lint (MD060). Rows
//! get empty cells up to the header's count; extra cells are kept.
//! What its lines start with (`> `, the indent of a list item) stays; on the
//! line of a list marker, the next rows are indented as its text.

use crate::{
    Parsed, TextSource,
    drawn_edit::markers,
    lines::{line_end, line_start},
    parse,
    selection::TextPos,
    tables,
};
use std::ops::Range;

use mdi_text::{Edit, Transaction};

use crate::model::{Align, BlockKind};

/// Formats the table at the cursor, keeping the cursor in its cell.
/// `None` outside a table. Parses `text`; with its parse at hand, use
/// [`TableAt::run`].
pub fn format_table(text: &str, selection: Range<usize>) -> Option<Transaction> {
    run(text, selection, TableCommand::Format)
}

/// Formats the table and moves to the next cell (`back`: the previous one),
/// with the cursor at the end of its text. `Tab` in the last cell adds a
/// row. `None` outside a table.
pub fn next_cell(text: &str, selection: Range<usize>, back: bool) -> Option<Transaction> {
    run(text, selection, TableCommand::NextCell { back })
}

/// Changes the table at the cursor, and formats it. The cursor goes to the
/// new cell, or to the one that takes the place of the deleted one. `None`
/// outside a table, or if the edit can't be done there.
pub fn edit_table(text: &str, selection: Range<usize>, edit: TableEdit) -> Option<Transaction> {
    run(text, selection, TableCommand::Edit(edit))
}

fn run(text: &str, selection: Range<usize>, command: TableCommand) -> Option<Transaction> {
    let at = parse(text).table_at(selection.start, text)?;
    at.run(&text[at.range.clone()], selection.start, command)
}

/// What to do with a table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableCommand {
    /// See [`format_table`].
    Format,
    /// See [`next_cell`].
    NextCell { back: bool },
    /// See [`edit_table`].
    Edit(TableEdit),
}

/// A table in the source, found by the parser.
#[derive(Clone, Debug)]
pub struct TableAt {
    /// Its lines, whole, without the last line break.
    pub range: Range<usize>,
    /// Where the header starts in them: after `> `, `- `...
    header: usize,
    /// The row (in lines: 1 is the delimiter row) and the column to act on,
    /// if not those of a byte of the source.
    cell: Option<(usize, usize)>,
}

impl Parsed {
    /// The table that has byte `cursor` in its lines.
    pub fn table_at(&self, cursor: usize, source: &(impl TextSource + ?Sized)) -> Option<TableAt> {
        // The header may start after the cursor: `¦> | a |`.
        let ix = self.block_ix_before(line_end(source, cursor))?;
        let table = self.table(ix, None, source)?;
        (table.range.start <= cursor && cursor <= line_end(source, table.range.end))
            .then_some(table)
    }

    /// The table of `pos`, to act on its cell: even one that its row does
    /// not have, which has no place of its own in the source.
    pub fn table_with_cell(
        &self,
        pos: TextPos,
        source: &(impl TextSource + ?Sized),
    ) -> Option<TableAt> {
        self.table(pos.block, Some(pos.cell), source)
    }

    fn table(
        &self,
        ix: usize,
        cell: Option<usize>,
        source: &(impl TextSource + ?Sized),
    ) -> Option<TableAt> {
        let block = self.block(ix)?;
        let BlockKind::Table(table) = &block.kind else {
            return None;
        };
        let columns = table.rows.first()?.len().max(1);
        let start = line_start(source, block.range.start);
        let mut end = line_end(source, self.written_end(ix, source)?);
        if end > start && source.byte(end - 1) == Some(b'\r') {
            end -= 1;
        }
        Some(TableAt {
            range: start..end,
            header: block.range.start - start,
            cell: cell.map(|cell| match cell / columns {
                0 => (0, cell),
                row => (row + 1, cell % columns),
            }),
        })
    }
}

impl TableAt {
    /// `lines`: the source of [`Self::range`]. The cursor and the transaction
    /// are in the whole source.
    pub fn run(&self, lines: &str, cursor: usize, command: TableCommand) -> Option<Transaction> {
        let table = Table::new(lines, self.header)?;
        let cursor = cursor.clamp(self.range.start, self.range.end) - self.range.start;
        let at = table.cell_at(lines, cursor, self.cell);
        let tx = match command {
            TableCommand::Format => table.write(at, Target::Same),
            TableCommand::NextCell { back: true } => table.write(at, Target::Prev),
            TableCommand::NextCell { back: false } => table.write(at, Target::Next),
            TableCommand::Edit(edit) => table.edit(at, edit)?,
        };
        Some(tx.shifted(self.range.start as isize))
    }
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
    /// Bytes of its lines (without the final `\n`).
    len: usize,
    /// Trimmed cell texts per line; the delimiter row is `rows[1]`.
    rows: Vec<Vec<String>>,
    aligns: Vec<Align>,
    cells: Vec<Line>,
    /// What is before the first row (`> - `), and before the others (`>   `).
    first: String,
    indent: String,
    /// The line break between rows: `\r\n` if the first row has one.
    eol: &'static str,
}

/// Where the row of `line` starts, after `quotes` quote markers.
fn row_start(line: &str, quotes: usize) -> usize {
    let mut row = line.trim_start();
    for _ in 0..quotes {
        row = row.strip_prefix('>').unwrap_or(row).trim_start();
    }
    line.len() - row.len()
}

struct Line {
    start: usize,
    /// Where the row starts in the line, after `> `.
    row: usize,
    /// The bytes of the cells in the line (trimmed).
    cells: Vec<Range<usize>>,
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
    /// The table of these lines, the first row starting at `header`.
    fn new(lines: &str, header: usize) -> Option<Table> {
        let first = &lines[..header];
        let quotes = markers(first)
            .into_iter()
            .filter(|m| first[m.clone()].starts_with('>'))
            .count();
        let mut start = 0;
        let mut cells = Vec::new();
        let mut rows = Vec::new();
        for (ix, line) in lines.split('\n').enumerate() {
            let before = match ix {
                0 => header,
                _ => row_start(line, quotes),
            };
            let row = &line[before..];
            let found = split_cells(row);
            rows.push(found.iter().map(|c| row[c.clone()].to_string()).collect());
            cells.push(Line {
                start,
                row: before,
                cells: found
                    .into_iter()
                    .map(|c| c.start + before..c.end + before)
                    .collect(),
            });
            start += line.len() + 1;
        }
        let aligns = rows.get(1).and_then(|r: &Vec<String>| delimiter_row(r))?;
        if rows[0].len() != aligns.len() {
            return None;
        }
        let crlf = lines.split('\n').next().is_some_and(|l| l.ends_with('\r'));
        Some(Table {
            len: lines.len(),
            rows,
            aligns,
            cells,
            first: first.to_string(),
            indent: next_indent(first),
            eol: if crlf { "\r\n" } else { "\n" },
        })
    }

    /// The cell holding byte `pos` of the lines, or `cell` (row and column).
    fn cell_at(&self, lines: &str, pos: usize, cell: Option<(usize, usize)>) -> CellPos {
        let row = cell.map(|(row, _)| row.min(self.cells.len() - 1));
        let row = row.unwrap_or_else(|| {
            let after = self.cells.partition_point(|line| line.start <= pos);
            after.saturating_sub(1)
        });
        let line = &self.cells[row];
        let rel = pos.saturating_sub(line.start);
        let col = cell.map(|(_, col)| col).unwrap_or_else(|| {
            let text = lines[line.start..].split('\n').next().unwrap_or_default();
            let text = &text[line.row..];
            let before = rel.saturating_sub(line.row).min(text.len());
            tables::pipes(&text[..before])
                .count()
                .saturating_sub(text.starts_with('|') as usize)
                .min(line.cells.len().saturating_sub(1))
        });
        let offset = line
            .cells
            .get(col)
            .map_or(0, |c| rel.clamp(c.start, c.end) - c.start);
        CellPos { row, col, offset }
    }

    /// See [`edit_table`].
    fn edit(mut self, mut at: CellPos, edit: TableEdit) -> Option<Transaction> {
        let columns = self.aligns.len();
        // A cell past the header's is in no column.
        let col = at.col.min(columns - 1);
        match edit {
            TableEdit::RowAbove | TableEdit::RowBelow => {
                let row = match edit {
                    TableEdit::RowAbove if at.row < 2 => return None,
                    TableEdit::RowAbove => at.row,
                    _ => (at.row + 1).max(2),
                };
                self.rows.insert(row, Vec::new());
                at.row = row;
                at.col = col;
            }
            TableEdit::ColumnLeft | TableEdit::ColumnRight => {
                let new = col + usize::from(edit == TableEdit::ColumnRight);
                self.aligns.insert(new, Align::None);
                for row in self.rows.iter_mut().filter(|row| row.len() >= new) {
                    row.insert(new, String::new());
                }
                at.col = new;
            }
            TableEdit::DeleteRow => {
                if at.row < 2 {
                    return None;
                }
                self.rows.remove(at.row);
                at.row = at.row.min(self.rows.len() - 1);
                at.col = col;
            }
            TableEdit::DeleteColumn => {
                if columns == 1 || at.col >= columns {
                    return None;
                }
                self.aligns.remove(col);
                for row in self.rows.iter_mut().filter(|row| row.len() > col) {
                    row.remove(col);
                }
                at.col = col.min(columns - 2);
            }
        }
        if at.row == 1 {
            at.row = 0; // From the delimiter row to the header.
        }
        at.offset = usize::MAX;
        Some(self.write(at, Target::Same))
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
        Transaction::new(vec![Edit::new(0..self.len, out)]).with_selection(cursor..cursor)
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

    /// What is around a table for the parser is not in it for the commands,
    /// and a row needs no pipe.
    #[test]
    fn the_lines_of_the_parser() {
        let edit = |edit, input: &str| run(|t, s| edit_table(t, s, edit), input);
        let head = "| a   | b   |\n| --- | --- |\n";
        for next in [
            "# x | y",
            "```sh | x\n```",
            "<div>|",
            "- x | y",
            "> x | y",
            "***",
        ] {
            assert_eq!(
                edit(
                    TableEdit::RowBelow,
                    &format!("|a|b|\n|-|-|\n|1^|2|\n{next}\n")
                ),
                format!("{head}| 1   | 2   |\n| ^    |     |\n{next}\n")
            );
        }
        // Out of the item.
        assert_eq!(
            format("- |a^|\n  |-|\n  |1|\n|2|\n"),
            "- | a^   |\n  | --- |\n  | 1   |\n|2|\n"
        );
        // Text right above: not the header.
        assert_eq!(
            format("x | y\n|a|b|\n|-|-|\n|1^|2|"),
            format!("x | y\n{head}| 1^   | 2   |")
        );
        assert_eq!(format("x^ | y\n|a|b|\n|-|-|\n|1|2|"), "none");
        let rows = "| a   | b   |     |\n| --- | --- | --- |\n";
        assert_eq!(
            edit(
                TableEdit::ColumnRight,
                "|a|b|\n|-|-|\nfoo\n|3|4^|\n[^1] | [x]: y\n"
            ),
            format!("{rows}| foo |     |     |\n| 3   | 4   | ^    |\n| [^1] | [x]: y |     |\n")
                .replace("| a   | b   |     |", "| a    | b      |     |")
                .replace("| --- | --- | --- |", "| ---- | ------ | --- |")
                .replace("| foo |     |", "| foo  |        |")
                .replace("| 3   | 4   |", "| 3    | 4      |")
        );
    }

    /// Visual mode's cursor in a cell that its row does not have: that cell,
    /// not the next line's.
    #[test]
    fn acts_on_a_missing_cell() {
        use TableCommand::*;
        let run = |text: &str, cell, command| {
            let at = parse(text).table_with_cell(TextPos::new(0, cell, 0), text);
            let at = at.unwrap();
            // Where the parser puts it.
            let cursor = text.find("|1|").unwrap() + 4;
            let tx = at.run(&text[at.range.clone()], cursor.min(text.len()), command);
            let tx = tx.unwrap();
            let (span, new) = tx.compose(text).unwrap();
            let mut out = format!("{}{new}{}", &text[..span.start], &text[span.end..]);
            out.insert(tx.selection.unwrap().start, '^');
            out
        };
        let text = "|a|b|\n|-|-|\n|1|\n|3|4|\n";
        let head = "| a   | b   |\n| --- | --- |\n";
        assert_eq!(
            run(text, 3, Edit(TableEdit::DeleteRow)),
            format!("{head}| 3   | 4^   |\n")
        );
        assert_eq!(
            run(text, 3, Edit(TableEdit::DeleteColumn)),
            "| a   |\n| --- |\n| 1^   |\n| 3   |\n"
        );
        assert_eq!(
            run(text, 3, NextCell { back: false }),
            format!("{head}| 1   |     |\n| 3^   | 4   |\n")
        );
        assert_eq!(
            run("|a|b|\n|-|-|\n|1|", 3, Format),
            format!("{head}| 1   | ^    |")
        );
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
            format("> |a|b|\n>|-|-|\n> |lo^ng|2|\n>\n> x"),
            "> | a    | b   |\n> | ---- | --- |\n> | lo^ng | 2   |\n>\n> x"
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

    /// Random blocks around a table, in quotes and items: adding a row or a
    /// column changes nothing else for the parser.
    #[test]
    fn random_neighbours() {
        let mut seed = 7u64;
        let mut pick = |n: usize| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        let lines = [
            "x | y",
            "foo",
            "|1|2|",
            "|1|",
            "# x | y",
            "```",
            "<div>|",
            "- a | b",
            "2. x|y",
            "> q | r",
            "[^1] | [x]: y",
            "",
            "  |3|4|",
            "    a | b",
            "---",
            "|-|-|",
            "\\| z",
            "[r]: u",
            "漢|👍|",
        ];
        let mut found = 0;
        for _ in 0..20_000 {
            let start = ["", "> ", "- ", "1. ", "> - ", "  "][pick(6)];
            let next = next_indent(start);
            let mut text = String::new();
            for _ in 0..pick(3) {
                text += &format!("{next}{}\n", lines[pick(lines.len())]);
            }
            text += &format!("{start}|a|b|\n{next}|-|-|\n");
            for _ in 0..pick(5) {
                let indent = if pick(5) == 0 { "" } else { &next };
                text += &format!("{indent}{}\n", lines[pick(lines.len())]);
            }
            let before = parse(&text);
            let tables = |p: &Parsed| -> Vec<(usize, Vec<Vec<String>>)> {
                p.blocks()
                    .enumerate()
                    .filter_map(|(ix, b)| match &b.kind {
                        BlockKind::Table(t) => {
                            let cells =
                                |r: &Vec<_>| r.iter().map(crate::model::Inlines::plain).collect();
                            Some((ix, t.rows.iter().map(cells).collect()))
                        }
                        _ => None,
                    })
                    .collect()
            };
            let old = tables(&before);
            for (n, (ix, rows)) in old.iter().enumerate() {
                found += 1;
                let (row, col) = (pick(rows.len()), pick(rows[0].len()));
                let pos = TextPos::new(*ix, row * rows[0].len() + col, 0);
                let at = before.table_with_cell(pos, &*text).unwrap();
                let lines = &text[at.range.clone()];
                let column = pick(2) == 0;
                let edit = if column {
                    TableEdit::ColumnLeft
                } else {
                    TableEdit::RowBelow
                };
                let tx = at.run(lines, at.range.start, TableCommand::Edit(edit));
                let (span, new) = tx.unwrap().compose(&text).unwrap();
                let after = format!("{}{new}{}", &text[..span.start], &text[span.end..]);
                let mut expected = rows.clone();
                if column {
                    expected
                        .iter_mut()
                        .for_each(|r| r.insert(col, String::new()));
                } else {
                    expected.insert(row + 1, vec![String::new(); rows[0].len()]);
                }
                let parsed = parse(&after);
                assert_eq!(
                    parsed.block_count(),
                    before.block_count(),
                    "{text:?}\n{after:?}"
                );
                assert_eq!(tables(&parsed)[n].1, expected, "{text:?}\n{after:?}");
            }
        }
        assert!(found > 10_000, "{found}");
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
