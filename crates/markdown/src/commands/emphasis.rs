//! Bold and italic toggles, as in Markdown All in One.
//!
//! - With a selection: wraps it (leading/trailing spaces stay outside), or
//!   unwraps it when it is already wrapped, whether the markers sit just
//!   outside the selection or are included in it.
//! - With a cursor in a word: the same, on that word.
//! - With a cursor elsewhere: inserts `****` (or `**`) with the cursor in the
//!   middle; between empty markers (`**|**`), removes them.
//!
//! A run of `n` markers around the text means: bold if `n >= 2`, italic if
//! `n` is odd. So italic on `**a**` gives `***a***`, and bold on `***a***`
//! gives `*a*`. New markers use `*`; existing `_` emphasis is kept.

use std::ops::Range;

use mdi_text::{Edit, Transaction};

#[derive(Clone, Copy)]
enum Style {
    Bold,
    Italic,
}

pub fn toggle_bold(text: &str, selection: Range<usize>) -> Transaction {
    toggle(text, selection, Style::Bold)
}

pub fn toggle_italic(text: &str, selection: Range<usize>) -> Transaction {
    toggle(text, selection, Style::Italic)
}

fn toggle(text: &str, selection: Range<usize>, style: Style) -> Transaction {
    let target = if selection.is_empty() {
        word_at(text, selection.start)
    } else {
        trim(text, selection.clone())
    };
    let (marker, content, n) = b"*_"
        .iter()
        .map(|&m| {
            let (content, n) = marker_run(text, target.clone(), m);
            (m, content, n)
        })
        .find(|(_, _, n)| *n > 0)
        .unwrap_or((b'*', target, 0));

    let n = n.min(3);
    let (present, k) = match style {
        Style::Bold => (n >= 2, 2),
        Style::Italic => (n % 2 == 1, 1),
    };
    let markers = (marker as char).to_string().repeat(k);
    let (edits, shift) = if present {
        let edits = vec![
            Edit::new(content.start - k..content.start, ""),
            Edit::new(content.end..content.end + k, ""),
        ];
        (edits, -(k as isize))
    } else if content.is_empty() {
        (
            vec![Edit::new(content.clone(), markers.repeat(2))],
            k as isize,
        )
    } else {
        let edits = vec![
            Edit::new(content.start..content.start, markers.clone()),
            Edit::new(content.end..content.end, markers),
        ];
        (edits, k as isize)
    };

    let shifted = |offset: usize| (offset as isize + shift) as usize;
    let new_selection = if selection.is_empty() {
        let cursor = shifted(selection.start.clamp(content.start, content.end));
        cursor..cursor
    } else {
        shifted(content.start)..shifted(content.end)
    };
    Transaction::new(edits).with_selection(new_selection)
}

/// Letters, digits and `_` (so `snake_case` is one word, and `_a_` is a
/// word whose own markers are found by [`marker_run`]).
fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The word touching `pos`, or the empty range `pos..pos`.
fn word_at(text: &str, pos: usize) -> Range<usize> {
    let back: usize = text[..pos]
        .chars()
        .rev()
        .take_while(|&c| is_word(c))
        .map(char::len_utf8)
        .sum();
    let fwd: usize = text[pos..]
        .chars()
        .take_while(|&c| is_word(c))
        .map(char::len_utf8)
        .sum();
    pos - back..pos + fwd
}

/// `range` without leading and trailing whitespace (unchanged if blank).
fn trim(text: &str, range: Range<usize>) -> Range<usize> {
    let s = &text[range.clone()];
    let trimmed = s.trim_start();
    if trimmed.is_empty() {
        return range;
    }
    let start = range.start + s.len() - trimmed.len();
    start..start + trimmed.trim_end().len()
}

/// Looks for a run of `m` around `target`: markers just outside it, plus
/// markers at its own edges. Returns the content between the runs and the
/// number of markers that pair up (0 if none).
fn marker_run(text: &str, target: Range<usize>, m: u8) -> (Range<usize>, usize) {
    let bytes = text.as_bytes();
    let back = |end: usize, floor: usize| {
        bytes[floor..end]
            .iter()
            .rev()
            .take_while(|&&c| c == m)
            .count()
    };
    let fwd =
        |start: usize, ceil: usize| bytes[start..ceil].iter().take_while(|&&c| c == m).count();

    let (a, b) = (target.start, target.end);
    let (left_out, right_out) = (back(a, 0), fwd(b, bytes.len()));
    let (mut left_in, mut right_in) = (0, 0);
    if a < b {
        left_in = fwd(a, b);
        right_in = back(b, a + left_in);
        // "**a** and **b**": the edge markers belong to two different spans.
        if bytes[a + left_in..b - right_in].contains(&m) {
            (left_in, right_in) = (0, 0);
        }
    }
    let content = a + left_in..b - right_in;
    let mut n = (left_out + left_in).min(right_out + right_in);

    // `_` inside a word (`foo_bar_`) is not emphasis.
    if m == b'_' && n > 0 {
        let before = text[..a - left_out].chars().next_back();
        let after = text[b + right_out..].chars().next();
        if before.is_some_and(char::is_alphanumeric) || after.is_some_and(char::is_alphanumeric) {
            n = 0;
        }
    }
    (content, n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::test_util::run;

    #[test]
    fn bold_word_at_cursor() {
        assert_eq!(run(toggle_bold, "hello wo|rld"), "hello **wo|rld**");
        assert_eq!(run(toggle_bold, "hello **wo|rld**"), "hello wo|rld");
        assert_eq!(run(toggle_bold, "hello world|"), "hello **world|**");
    }

    #[test]
    fn bold_empty_markers() {
        assert_eq!(run(toggle_bold, "a | b"), "a **|** b");
        assert_eq!(run(toggle_bold, "a **|** b"), "a | b");
        assert_eq!(run(toggle_italic, "|"), "*|*");
    }

    #[test]
    fn bold_selection_keeps_spaces_outside() {
        assert_eq!(
            run(toggle_bold, "say «hello »there"),
            "say **«hello»** there"
        );
        assert_eq!(
            run(toggle_bold, "say **«hello»** there"),
            "say «hello» there"
        );
        assert_eq!(
            run(toggle_bold, "say «**hello**» there"),
            "say «hello» there"
        );
    }

    #[test]
    fn separate_spans_are_not_unwrapped() {
        assert_eq!(
            run(toggle_bold, "«**a** and **b**»"),
            "**«**a** and **b**»**"
        );
    }

    #[test]
    fn bold_and_italic_combine() {
        assert_eq!(run(toggle_italic, "**h|i**"), "***h|i***");
        assert_eq!(run(toggle_bold, "***h|i***"), "*h|i*");
        assert_eq!(run(toggle_italic, "***h|i***"), "**h|i**");
        assert_eq!(run(toggle_bold, "*h|i*"), "***h|i***");
    }

    #[test]
    fn underscore_emphasis() {
        assert_eq!(run(toggle_italic, "an _it|alic_ word"), "an it|alic word");
        assert_eq!(run(toggle_bold, "__b|old__"), "b|old");
        // Intraword underscores are not markers.
        assert_eq!(run(toggle_italic, "foo_b|ar_baz"), "*foo_b|ar_baz*");
        assert_eq!(run(toggle_italic, "x«_y_»z"), "x*«_y_»*z");
    }

    #[test]
    fn multibyte_text() {
        assert_eq!(run(toggle_bold, "héllo wö|rld"), "héllo **wö|rld**");
        assert_eq!(run(toggle_italic, "é «ü» é"), "é *«ü»* é");
    }
}
