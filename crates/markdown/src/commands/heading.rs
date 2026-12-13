//! Heading level up/down on the lines touched by the selection, as in
//! Markdown All in One: up adds a `#` (a plain line becomes `# `, level 6
//! stays), down removes one (`# a` becomes `a`). Blank lines are skipped.

use std::ops::Range;

use mdi_text::{Edit, Transaction};

pub fn heading_up(text: &str, selection: Range<usize>) -> Transaction {
    let edits = lines(text, &selection)
        .filter_map(|(at, level)| match level {
            0 => Some(Edit::new(at..at, "# ")),
            6 => None,
            _ => Some(Edit::new(at..at, "#")),
        })
        .collect();
    super::keep_selection(Transaction::new(edits), selection)
}

pub fn heading_down(text: &str, selection: Range<usize>) -> Transaction {
    let edits = lines(text, &selection)
        .filter_map(|(at, level)| match level {
            0 => None,
            1 => {
                let spaces = text[at + 1..]
                    .bytes()
                    .take_while(|&c| c == b' ' || c == b'\t')
                    .count();
                Some(Edit::new(at..at + 1 + spaces, ""))
            }
            _ => Some(Edit::new(at..at + 1, "")),
        })
        .collect();
    super::keep_selection(Transaction::new(edits), selection)
}

/// For each non-blank line: where its `#` run starts (or its text, after up
/// to 3 spaces of indent) and its heading level (0: not a heading).
fn lines<'a>(text: &'a str, selection: &Range<usize>) -> impl Iterator<Item = (usize, usize)> + 'a {
    super::lines_touched(text, selection.clone())
        .into_iter()
        .filter(|(_, line)| !line.trim().is_empty())
        .map(|(offset, line)| {
            let indent = line.bytes().take(3).take_while(|&c| c == b' ').count();
            let rest = &line[indent..];
            let hashes = rest.bytes().take_while(|&c| c == b'#').count();
            let heading = (1..=6).contains(&hashes)
                && rest[hashes..]
                    .bytes()
                    .next()
                    .is_none_or(|c| c == b' ' || c == b'\t');
            (offset + indent, if heading { hashes } else { 0 })
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::test_util::run;

    #[test]
    fn up() {
        assert_eq!(run(heading_up, "ti|tle"), "# ti|tle");
        assert_eq!(run(heading_up, "# ti|tle"), "## ti|tle");
        assert_eq!(run(heading_up, "###### |a"), "###### |a");
        assert_eq!(run(heading_up, "  a|"), "  # a|");
        assert_eq!(run(heading_up, "#tag|"), "# #tag|");
        assert_eq!(run(heading_up, "|"), "|");
    }

    #[test]
    fn down() {
        assert_eq!(run(heading_down, "## ti|tle"), "# ti|tle");
        assert_eq!(run(heading_down, "# ti|tle"), "ti|tle");
        assert_eq!(run(heading_down, "|#  title"), "|title");
        assert_eq!(run(heading_down, "plain|"), "plain|");
    }

    #[test]
    fn several_lines() {
        assert_eq!(run(heading_up, "«a\n\n# b»"), "«# a\n\n## b»");
        assert_eq!(run(heading_down, "«# a\nb\n### c»"), "«a\nb\n## c»");
    }
}
