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
    let first = text[..selection.start].rfind('\n').map_or(0, |i| i + 1);
    // A selection ending at the start of a line does not include that line.
    let mut last = selection.end;
    if selection.end > selection.start && text[..last].ends_with('\n') {
        last -= 1;
    }
    let end = text[last..].find('\n').map_or(text.len(), |i| last + i);

    let mut lines = Vec::new();
    let mut offset = first;
    for line in text[first..end].split('\n') {
        lines.push(parse_line(line, offset));
        offset += line.len() + 1;
    }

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

    let tx = Transaction::new(edits);
    let new_selection = if selection.is_empty() {
        let cursor = tx.map_offset_after(selection.start);
        cursor..cursor
    } else {
        tx.map_offset(selection.start)..tx.map_offset_after(selection.end)
    };
    tx.with_selection(new_selection)
}

/// Classifies one line (without its `\n`) starting at byte `offset`.
fn parse_line(line: &str, offset: usize) -> Line {
    let b = line.as_bytes();
    let blank = |c: u8| c == b' ' || c == b'\t';
    let mut i = 0;
    while i < b.len() && (blank(b[i]) || b[i] == b'>') {
        i += 1;
    }
    if i == b.len() {
        return Line::Blank { at: offset + i };
    }

    let digits = b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
    let marker_len = match b[i] {
        b'-' | b'*' | b'+' => 1,
        _ if (1..=9).contains(&digits) && matches!(b.get(i + digits), Some(b'.' | b')')) => {
            digits + 1
        }
        _ => 0,
    };
    let after = i + marker_len;
    match (marker_len, b.get(after)) {
        (0, _) => Line::Plain { at: offset + i },
        (_, None) => Line::List {
            at: offset + after,
            text: " [ ] ",
        },
        (_, Some(&c)) if blank(c) => {
            let j = after + 1;
            let rest = &line[j..];
            let boxed = ["[ ]", "[x]", "[X]"].iter().any(|m| rest.starts_with(m))
                && b.get(j + 3).is_none_or(|&c| blank(c));
            if boxed {
                Line::Task {
                    mark: offset + j + 1,
                    checked: b[j + 1] != b' ',
                }
            } else {
                Line::List {
                    at: offset + j,
                    text: "[ ] ",
                }
            }
        }
        _ => Line::Plain { at: offset + i },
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
