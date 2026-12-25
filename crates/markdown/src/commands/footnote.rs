//! Insert a footnote: `[^n]` after the selection (at the cursor), with the
//! next free number, and its `[^n]: ` definition at the end of the text,
//! where the cursor goes to write the note. One undo step.
//!
//! A definition follows the last one directly when the text ends with a
//! one-line definition (a list of notes), else after a blank line.

use std::ops::Range;

use mdi_text::{Edit, Transaction};

use crate::{footnotes::next_number, lines};

pub fn insert_footnote(text: &str, selection: Range<usize>) -> Transaction {
    let n = next_number(text);
    let reference = format!("[^{n}]");
    let definition = format!("[^{n}]: ");
    // The text's own trailing blank lines are replaced.
    let body_end = text.trim_end().len();
    let last_line = &text[lines::start(text, body_end)..body_end];
    let after_note = last_line.starts_with("[^") && last_line.contains("]:");
    let gap = if after_note { "\n" } else { "\n\n" };
    let tail = format!("{gap}{definition}\n");
    let at = selection.end.min(text.len());
    // Before the final `\n`.
    let cursor = body_end + reference.len() + tail.len() - 1;
    let edits = if at >= body_end {
        // In the trailing blank lines: after the last text.
        vec![Edit::new(
            body_end..text.len(),
            format!("{reference}{tail}"),
        )]
    } else {
        vec![
            Edit::new(at..at, reference),
            Edit::new(body_end..text.len(), tail),
        ]
    };
    Transaction::new(edits).with_selection(cursor..cursor)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::test_util;

    fn run(input: &str) -> String {
        test_util::run(insert_footnote, input)
    }

    #[test]
    fn first_footnote() {
        assert_eq!(run("Some| text.\n"), "Some[^1] text.\n\n[^1]: |\n");
        assert_eq!(run("No newline|"), "No newline[^1]\n\n[^1]: |\n");
        assert_eq!(run("|"), "[^1]\n\n[^1]: |\n");
    }

    #[test]
    fn next_number_after_the_notes() {
        assert_eq!(
            run("A[^1] b[^3]|.\n\n[^1]: one\n[^3]: three\n"),
            "A[^1] b[^3][^4].\n\n[^1]: one\n[^3]: three\n[^4]: |\n"
        );
    }

    #[test]
    fn blank_line_unless_after_a_one_line_note() {
        assert_eq!(
            run("A[^1]|.\n\n[^1]: one\n\n    more\n\n\n"),
            "A[^1][^2].\n\n[^1]: one\n\n    more\n\n[^2]: |\n"
        );
        assert_eq!(run("Text\n\n# End|\n\n"), "Text\n\n# End[^1]\n\n[^1]: |\n");
    }

    #[test]
    fn after_the_selection() {
        assert_eq!(run("a «word» here\n"), "a word[^1] here\n\n[^1]: |\n");
    }
}
