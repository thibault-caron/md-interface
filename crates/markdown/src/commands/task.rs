//! Toggle task (`- [ ]` / `- [x]`) on the lines touched by the selection.
//!
//! - If every non-blank line is a task: checks them all, or unchecks them
//!   all when they are all checked already.
//! - Otherwise turns the other lines into unchecked tasks: a list item gets a
//!   box (`- a` -> `- [ ] a`), a plain line gets `- [ ] ` after its indent
//!   and `>` quote markers. Existing tasks and blank lines are left alone.
//! - A single blank line becomes `- [ ] `.

use std::ops::Range;

use mdi_text::{Edit, Transaction};

use super::{indent::prefix_len, list::Item};

enum Line {
    /// Only whitespace and quote markers; `at` is where content would go.
    Blank {
        at: usize,
    },
    Plain {
        at: usize,
    },
    /// A list item without a box: insert `text` at `at`.
    List {
        at: usize,
        text: &'static str,
    },
    /// `mark` is the byte between the brackets.
    Task {
        mark: usize,
        checked: bool,
    },
}

pub fn toggle_task(text: &str, selection: Range<usize>) -> Transaction {
    let lines: Vec<Line> = super::lines_touched(text, selection.clone())
        .into_iter()
        .map(|(offset, line)| parse_line(line, offset))
        .collect();

    let insert = |at: usize, s: &str| Edit::new(at..at, s);
    let tasks: Vec<(usize, bool)> = lines
        .iter()
        .filter_map(|l| match *l {
            Line::Task { mark, checked } => Some((mark, checked)),
            _ => None,
        })
        .collect();
    let non_blank = lines
        .iter()
        .filter(|l| !matches!(l, Line::Blank { .. }))
        .count();

    let edits: Vec<Edit> = if non_blank == 0 {
        lines
            .iter()
            .filter_map(|l| match *l {
                Line::Blank { at } => Some(insert(at, "- [ ] ")),
                _ => None,
            })
            .collect()
    } else if tasks.len() == non_blank {
        let check = !tasks.iter().all(|&(_, checked)| checked);
        tasks
            .into_iter()
            .filter(|&(_, checked)| checked != check)
            .map(|(mark, _)| Edit::new(mark..mark + 1, if check { "x" } else { " " }))
            .collect()
    } else {
        lines
            .iter()
            .filter_map(|l| match *l {
                Line::Plain { at } => Some(insert(at, "- [ ] ")),
                Line::List { at, text } => Some(insert(at, text)),
                Line::Blank { .. } | Line::Task { .. } => None,
            })
            .collect()
    };

    super::keep_selection(Transaction::new(edits), selection)
}

/// Classifies one line (without its `\n`) starting at byte `offset`.
fn parse_line(line: &str, offset: usize) -> Line {
    let Some(item) = Item::parse(line) else {
        let at = prefix_len(line);
        return match at == line.len() {
            true => Line::Blank { at: offset + at },
            false => Line::Plain { at: offset + at },
        };
    };
    let at = offset + item.after_marker;
    match item.task {
        true => Line::Task {
            mark: at + 1,
            checked: line.as_bytes()[item.after_marker + 1] != b' ',
        },
        // `-` alone has no space yet.
        false if item.after_marker == item.marker.end => Line::List { at, text: " [ ] " },
        false => Line::List { at, text: "[ ] " },
    }
}

#[cfg(test)]
mod tests {
    use super::toggle_task;
    use crate::commands::test_util::run;

    fn t(input: &str) -> String {
        run(toggle_task, input)
    }

    #[test]
    fn single_line() {
        assert_eq!(t("buy |milk"), "- [ ] buy |milk");
        assert_eq!(t("- buy |milk"), "- [ ] buy |milk");
        assert_eq!(t("- [ ] buy |milk"), "- [x] buy |milk");
        assert_eq!(t("- [X] |a"), "- [ ] |a");
        assert_eq!(t("|"), "- [ ] |");
        assert_eq!(t("-|"), "- [ ] |");
    }

    #[test]
    fn markers_indent_and_quotes() {
        assert_eq!(t("  * a|"), "  * [ ] a|");
        assert_eq!(t("1. a|"), "1. [ ] a|");
        assert_eq!(t("12) a|"), "12) [ ] a|");
        assert_eq!(t("> quote|"), "> - [ ] quote|");
        assert_eq!(t("**bold|**"), "- [ ] **bold|**");
        assert_eq!(t("-foo|"), "- [ ] -foo|");
        assert_eq!(t("- [x]done|"), "- [ ] [x]done|");
        // Several spaces after the marker.
        assert_eq!(t("-  [ ] a|"), "-  [x] a|");
        assert_eq!(t("-  a|"), "-  [ ] a|");
    }

    #[test]
    fn only_the_cursor_line() {
        assert_eq!(t("a\nb|\nc"), "a\n- [ ] b|\nc");
    }

    #[test]
    fn several_lines() {
        assert_eq!(t("«- [ ] a\n- [x] b»"), "«- [x] a\n- [x] b»");
        assert_eq!(t("«- [x] a\n- [x] b»"), "«- [ ] a\n- [ ] b»");
        assert_eq!(t("«a\n\n- [x] b\n- c»"), "«- [ ] a\n\n- [x] b\n- [ ] c»");
        // Ending at the start of a line leaves that line alone.
        assert_eq!(t("«a\n»b"), "«- [ ] a\n»b");
    }
}
