//! Editing commands: pure functions `(text, selection) -> Transaction`, so
//! they are tested on plain strings. Offsets are bytes; the text uses `\n`
//! line breaks (the editor never holds `\r\n`).

mod emphasis;
mod footnote;
mod heading;
mod indent;
mod link;
mod list;
mod property;
mod renumber;
mod section;
mod table;
mod task;
mod template;
mod toc;

use crate::lines;
use std::ops::Range;

use mdi_text::Transaction;

pub use emphasis::{toggle_bold, toggle_code, toggle_italic, toggle_strikethrough};
pub use footnote::insert_footnote;
pub use heading::{heading_down, heading_up};
pub use indent::{indent_list, outdent_list};
pub use link::{escape_name, insert_link};
pub use list::continue_list;
pub use property::{PropertyEdit, edit_property, ensure_front_matter, front_matter_line};
pub use section::SectionEdit;
pub use table::{TableAt, TableCommand, TableEdit, format_table};
pub use task::toggle_task;
pub use template::{fill_template, insert_template};
pub use toc::toc;

/// The lines touched by `selection`, each with the offset of its start
/// (without its line break). A selection ending at the start of a line
/// does not include that line.
fn lines_touched(text: &str, selection: Range<usize>) -> Vec<(usize, &str)> {
    let mut last = selection.end;
    if selection.end > selection.start && text[..last].ends_with('\n') {
        last -= 1;
    }
    let last = lines::start(text, last);
    let mut line = lines::start(text, selection.start);
    let mut out = vec![(line, lines::at(text, line))];
    while line < last
        && let Some(next) = lines::next(text, line)
    {
        line = next;
        out.push((line, lines::at(text, line)));
    }
    out
}

/// `tx` with the selection moved through it (a cursor where text is
/// inserted ends up after it).
fn keep_selection(tx: Transaction, selection: Range<usize>) -> Transaction {
    let new_selection = if selection.is_empty() {
        let cursor = tx.map_offset_after(selection.start);
        cursor..cursor
    } else {
        tx.map_offset(selection.start)..tx.map_offset_after(selection.end)
    };
    tx.with_selection(new_selection)
}

#[cfg(test)]
pub(crate) mod test_util {
    use std::ops::Range;

    use mdi_text::Transaction;

    /// Runs `command` on `input`, where `|` marks the cursor or `«...»` the
    /// selection, and returns the new text in the same notation.
    pub fn run(command: impl Fn(&str, Range<usize>) -> Transaction, input: &str) -> String {
        let (text, selection) = if let Some(pos) = input.find('|') {
            (input.replacen('|', "", 1), pos..pos)
        } else {
            let start = input.find('«').expect("no cursor or selection");
            let end = input.find('»').expect("unclosed selection") - '«'.len_utf8();
            (input.replacen('«', "", 1).replacen('»', "", 1), start..end)
        };
        let tx = command(&text, selection.clone());
        let mut out = match tx.compose(&text) {
            Some((span, new)) => format!("{}{new}{}", &text[..span.start], &text[span.end..]),
            None => text,
        };
        let selection = tx.selection.unwrap_or(selection);
        if selection.is_empty() {
            out.insert(selection.start, '|');
        } else {
            out.insert(selection.end, '»');
            out.insert(selection.start, '«');
        }
        out
    }
}
