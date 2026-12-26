//! Insert a footnote: `[^n]` after the selection (at the cursor), with the
//! next free number (in a new paragraph after a code block, a table...), and its `[^n]: ` definition at the end of the text,
//! where the cursor goes to write the note. One undo step.
//!
//! A definition follows the last one directly when the text ends with a
//! one-line definition (a list of notes), else after a blank line.

use std::ops::Range;

use mdi_text::{Edit, Transaction};

use crate::{footnotes::next_number, lines, model::BlockKind, parse};

pub fn insert_footnote(text: &str, selection: Range<usize>) -> Transaction {
    let n = next_number(text);
    let mut reference = format!("[^{n}]");
    let definition = format!("[^{n}]: ");
    // The text's own trailing blank lines are replaced.
    let body_end = text.trim_end().len();
    let last_line = &text[lines::start(text, body_end)..body_end];
    let at = selection.end.min(text.len());
    // A reference on a closing fence, a table row... would break that block.
    let new_paragraph = at >= body_end && !ends_with_text(text, body_end);
    if new_paragraph && body_end > 0 {
        reference.insert_str(0, "\n\n");
    }
    let after_note = !new_paragraph && last_line.starts_with("[^") && last_line.contains("]:");
    let gap = if after_note { "\n" } else { "\n\n" };
    let tail = format!("{gap}{definition}\n");
    // Before the final `\n`.
    let cursor = body_end + reference.len() + tail.len() - 1;
    let edits = if at >= body_end {
        // In the trailing blank lines: after the last text.
        vec![Edit::new(body_end..text.len(), reference + &tail)]
    } else {
        vec![
            Edit::new(at..at, reference),
            Edit::new(body_end..text.len(), tail),
        ]
    };
    Transaction::new(edits).with_selection(cursor..cursor)
}

/// Whether the text up to `body_end` ends with a line of text that a
/// reference can follow.
fn ends_with_text(text: &str, body_end: usize) -> bool {
    let parsed = parse(text);
    let Some(last) = parsed.block_count().checked_sub(1) else {
        return false;
    };
    // (Link definitions are not blocks: the last block ends before them.)
    parsed.block(last).is_some_and(|b| {
        let source = text[b.range.clone()].trim_end();
        let has_text = match b.kind {
            BlockKind::Paragraph | BlockKind::ListItem(_) | BlockKind::Footnote(_) => true,
            // Not on the underline of a `Title\n===`.
            BlockKind::Heading(_) => !source.contains('\n'),
            _ => false,
        };
        has_text && !b.inlines.text.is_empty() && b.range.start + source.len() >= body_end
    })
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
    fn new_paragraph_when_the_text_ends_with_another_block() {
        for block in [
            "```\nx\n```",
            "---\na: 1\n---",
            "a\n\n---",
            "<div>\n</div>",
            "Title\n===",
            "a [r]\n\n[r]: u",
            "- a\n-",
        ] {
            assert_eq!(
                run(&format!("{block}\n\n|")),
                format!("{block}\n\n[^1]\n\n[^1]: |\n")
            );
        }
        // (`run` takes the first `|` for the cursor.)
        let table = "| a |\n|---|\n| 1 |\n";
        let (_, new) = insert_footnote(table, table.len()..table.len())
            .compose(table)
            .unwrap();
        assert_eq!(new, "\n\n[^1]\n\n[^1]: \n");
        for line in ["text", "- item", "> quote", "**b**", "# T"] {
            assert_eq!(
                run(&format!("{line}\n|")),
                format!("{line}[^1]\n\n[^1]: |\n")
            );
        }
    }

    #[test]
    fn after_the_selection() {
        assert_eq!(run("a «word» here\n"), "a word[^1] here\n\n[^1]: |\n");
    }
}
