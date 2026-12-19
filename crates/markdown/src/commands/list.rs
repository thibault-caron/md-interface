//! List continuation on `Enter`, as in Markdown All in One.
//!
//! - In a list item, after its marker: starts a new item below with the same
//!   indent, quote markers and bullet (or the next number), plus `[ ] ` if
//!   the item is a task. Text after the cursor moves to the new item.
//! - On an empty item: ends the list instead. A nested item is outdented to
//!   its parent's level (taking the parent's next marker); a top-level one
//!   loses its marker. No line break is inserted.
//! - Anywhere else (not a list item, cursor in the marker, selection over
//!   several lines): `None`, the editor inserts a plain line break.
//!
//! Then the ordered list(s) around the cursor are renumbered
//! ([`super::renumber`]).

use crate::lines;
use std::ops::Range;

use mdi_text::{Edit, Transaction};

pub fn continue_list(text: &str, selection: Range<usize>) -> Option<Transaction> {
    let tx = continue_only(text, selection)?;
    Some(super::renumber::after(text, tx, |tx| {
        tx.selection.iter().map(|s| s.start).collect()
    }))
}

fn continue_only(text: &str, selection: Range<usize>) -> Option<Transaction> {
    let line_start = lines::start(text, selection.start);
    let line_end = lines::end(text, selection.start);
    if selection.end > line_end {
        return None;
    }
    let line = &text[line_start..line_end];
    let item = Item::parse(line)?;
    if selection.start < line_start + item.content {
        return None;
    }

    if line[item.content..].trim().is_empty() {
        // Empty item: outdent it, or end the list.
        let new = match parent(text, line_start, item.indent) {
            Some(parent) => {
                let p = lines::at(text, parent);
                let pi = Item::parse(p)?;
                let task = if item.task { "[ ] " } else { "" };
                format!(
                    "{}{}{}{task}",
                    &p[..pi.marker.start],
                    pi.next_marker(p),
                    &line[item.marker.end..item.after_marker],
                )
            }
            // Keep the quote markers only.
            None => match line[..item.marker.start].trim_end() {
                "" => String::new(),
                quote => format!("{quote} "),
            },
        };
        let cursor = line_start + new.len();
        let edit = Edit::new(line_start..line_end, new);
        return Some(Transaction::new(vec![edit]).with_selection(cursor..cursor));
    }

    let task = if item.task { "[ ] " } else { "" };
    let insert = format!(
        "\n{}{}{}{task}",
        &line[..item.marker.start],
        item.next_marker(line),
        &line[item.marker.end..item.after_marker],
    );
    let cursor = selection.start + insert.len();
    Some(Transaction::new(vec![Edit::new(selection, insert)]).with_selection(cursor..cursor))
}

/// A list item line, as byte positions in the line.
pub(super) struct Item {
    /// The bullet or the number with its `.`/`)`.
    pub marker: Range<usize>,
    /// End of the spaces after the marker (before a task box).
    pub after_marker: usize,
    /// Where the item's text starts (after the box of a task).
    pub content: usize,
    pub task: bool,
    /// Width of the indent and quote markers before the marker (a tab
    /// counts as 4).
    pub indent: usize,
}

impl Item {
    pub fn parse(line: &str) -> Option<Item> {
        let b = line.as_bytes();
        let blank = |c: u8| c == b' ' || c == b'\t';
        let mut i = 0;
        let mut indent = 0;
        while i < b.len() && (blank(b[i]) || b[i] == b'>') {
            indent += if b[i] == b'\t' { 4 } else { 1 };
            i += 1;
        }
        let digits = b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
        let len = match b.get(i)? {
            b'-' | b'*' | b'+' => 1,
            _ if (1..=9).contains(&digits) && matches!(b.get(i + digits), Some(b'.' | b')')) => {
                digits + 1
            }
            _ => return None,
        };
        let marker = i..i + len;
        let spaces = b[marker.end..].iter().take_while(|&&c| blank(c)).count();
        if spaces == 0 && marker.end < b.len() {
            return None;
        }
        // `---` and `* * *` are thematic breaks, not items.
        if len == 1 && is_thematic_break(&line[i..]) {
            return None;
        }
        let after_marker = marker.end + spaces;
        let rest = &line[after_marker..];
        let task = ["[ ]", "[x]", "[X]"].iter().any(|m| rest.starts_with(m))
            && b.get(after_marker + 3).is_none_or(|&c| blank(c));
        let content = if task {
            after_marker
                + 3
                + b[after_marker + 3..]
                    .iter()
                    .take_while(|&&c| blank(c))
                    .count()
        } else {
            after_marker
        };
        let after_marker = if spaces == 0 {
            // `-` alone at the end of the line: new items get one space.
            marker.end
        } else {
            after_marker
        };
        Some(Item {
            marker,
            after_marker,
            content,
            task,
            indent,
        })
    }

    /// The number of an ordered item.
    pub fn number(&self, line: &str) -> Option<u64> {
        line[self.marker.start..self.marker.end - 1].parse().ok()
    }

    /// The marker of the item that follows this one.
    fn next_marker(&self, line: &str) -> String {
        let m = &line[self.marker.clone()];
        let (number, delim) = m.split_at(m.len() - 1);
        match number.parse::<u64>() {
            Ok(n) => format!("{}{delim}", n + 1),
            Err(_) => m.to_string(),
        }
    }
}

fn is_thematic_break(s: &str) -> bool {
    let c = s.as_bytes()[0];
    let marks = s.bytes().filter(|&b| b == c).count();
    marks >= 3 && s.bytes().all(|b| b == c || b == b' ' || b == b'\t')
}

/// Start of the closest line above `line_start` that is a list item less
/// indented than `indent`, if `indent > 0`. Stops at an unindented line that
/// is not an item.
pub(super) fn parent(text: &str, line_start: usize, indent: usize) -> Option<usize> {
    if indent == 0 {
        return None;
    }
    let mut start = lines::prev(text, line_start)?;
    loop {
        let line = lines::at(text, start);
        match Item::parse(line) {
            Some(item) if item.indent < indent => return Some(start),
            None if !line.trim().is_empty() && !line.starts_with([' ', '\t']) => return None,
            _ => {}
        }
        start = lines::prev(text, start)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Like `test_util::run`, with `None` shown as `"-"`.
    fn enter(input: &str) -> String {
        let pos = input.find('|').unwrap();
        let text = input.replacen('|', "", 1);
        let Some(tx) = continue_list(&text, pos..pos) else {
            return "-".into();
        };
        let (span, new) = tx.compose(&text).unwrap();
        let mut out = format!("{}{new}{}", &text[..span.start], &text[span.end..]);
        out.insert(tx.selection.unwrap().start, '|');
        out
    }

    #[test]
    fn continues_items() {
        assert_eq!(enter("- a|"), "- a\n- |");
        assert_eq!(enter("* a|\nb"), "* a\n* |\nb");
        assert_eq!(enter("  + a|"), "  + a\n  + |");
        assert_eq!(enter("1. a|"), "1. a\n2. |");
        assert_eq!(enter("9) a|"), "9) a\n10) |");
        assert_eq!(enter("-   a|"), "-   a\n-   |");
        assert_eq!(enter("> - a|"), "> - a\n> - |");
    }

    #[test]
    fn renumbers_ordered_lists() {
        assert_eq!(enter("1. a|\n2. b"), "1. a\n2. |\n3. b");
        assert_eq!(enter("1. ab|cd\n2. e"), "1. ab\n2. |cd\n3. e");
        assert_eq!(
            enter("1. a\n   1. x\n   2. |\n2. b"),
            "1. a\n   1. x\n2. |\n3. b"
        );
    }

    #[test]
    fn splits_the_item() {
        assert_eq!(enter("- ab|cd"), "- ab\n- |cd");
        assert_eq!(enter("- |cd"), "- \n- |cd");
    }

    #[test]
    fn tasks_get_an_empty_box() {
        assert_eq!(enter("- [x] done|"), "- [x] done\n- [ ] |");
        assert_eq!(enter("1. [ ] a|"), "1. [ ] a\n2. [ ] |");
    }

    /// B14: CRLF lines (pasted text) work like LF ones.
    #[test]
    fn crlf_lines() {
        assert_eq!(enter("- a|\r\nb"), "- a\n- |\r\nb");
        assert_eq!(enter("- a\r\n- |\r\n"), "- a\r\n|\r\n");
        assert_eq!(enter("- a\r\n  - |\r\n"), "- a\r\n- |\r\n");
    }

    #[test]
    fn empty_item_ends_the_list() {
        assert_eq!(enter("- a\n- |"), "- a\n|");
        assert_eq!(enter("- a\n- [ ] |"), "- a\n|");
        assert_eq!(enter("- a\n-|"), "- a\n|");
        assert_eq!(enter("> - a\n> - |"), "> - a\n> |");
    }

    #[test]
    fn empty_nested_item_outdents() {
        assert_eq!(enter("- a\n  - b\n  - |"), "- a\n  - b\n- |");
        assert_eq!(enter("1. a\n   - b\n   - |"), "1. a\n   - b\n2. |");
        assert_eq!(
            enter("- a\n  - b\n    - c\n    - [ ] |"),
            "- a\n  - b\n    - c\n  - [ ] |"
        );
        // No parent item: just loses its marker.
        assert_eq!(enter("text\n  - |"), "text\n|");
    }

    #[test]
    fn not_a_list() {
        assert_eq!(enter("plain|"), "-");
        assert_eq!(enter("|- a"), "-");
        assert_eq!(enter("-|- a"), "-");
        assert_eq!(enter("---|"), "-");
        assert_eq!(enter("* * *|"), "-");
        assert_eq!(enter("-a|"), "-");
        assert_eq!(enter("1.a|"), "-");
    }
}
