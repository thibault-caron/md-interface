//! Editing commands: pure functions `(text, selection) -> Transaction`, so
//! they are tested on plain strings. Offsets are bytes; the text uses `\n`
//! line breaks (the editor never holds `\r\n`).

mod emphasis;
mod task;

pub use emphasis::{toggle_bold, toggle_italic};
pub use task::toggle_task;

#[cfg(test)]
pub(crate) mod test_util {
    use std::ops::Range;

    use mdi_text::Transaction;

    /// Runs `command` on `input`, where `|` marks the cursor or `«...»` the
    /// selection, and returns the new text in the same notation.
    pub fn run(command: fn(&str, Range<usize>) -> Transaction, input: &str) -> String {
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
