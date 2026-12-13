//! `Tab` / `Shift+Tab` on list items, as in Markdown All in One.
//!
//! When the first non-blank line touched by the selection is a list item,
//! every non-blank touched line moves by one level, wherever the cursor is
//! in the line:
//! - `Tab` indents by the marker width of the item above at the same level
//!   (`- ` = 2, `1. ` = 3), so the item nests under it; with no such item,
//!   by its own marker width.
//! - `Shift+Tab` outdents to the parent item's level (or removes the
//!   leading whitespace when there is no parent).
//!
//! Then the ordered lists around are renumbered. Elsewhere: `None`, the
//! editor's own `Tab` / `Shift+Tab`.

use std::ops::Range;

use mdi_text::{Edit, Transaction};

use super::list::{Item, parent};

pub fn indent_list(text: &str, selection: Range<usize>) -> Option<Transaction> {
    let lines = super::lines_touched(text, selection.clone());
    let (start, line) = first_item(&lines)?;
    let item = Item::parse(line)?;
    let width = sibling_above(text, start, item.indent)
        .unwrap_or(item.after_marker - item.marker.start)
        .max(item.marker.len() + 1);
    let spaces = " ".repeat(width);
    let edits = non_blank(&lines)
        .map(|(start, line)| {
            let at = start + prefix_len(line);
            Edit::new(at..at, spaces.clone())
        })
        .collect();
    Some(finish(text, edits, selection, &lines))
}

pub fn outdent_list(text: &str, selection: Range<usize>) -> Option<Transaction> {
    let lines = super::lines_touched(text, selection.clone());
    let (start, line) = first_item(&lines)?;
    let item = Item::parse(line)?;
    let target = match parent(text, start, item.indent) {
        Some(p) => Item::parse(line_at(text, p))?.indent,
        // No parent: drop the whitespace before the marker.
        None => item.indent - whitespace_before(line, item.marker.start).1,
    };
    let amount = item.indent.checked_sub(target).filter(|&a| a > 0)?;
    let edits = non_blank(&lines)
        .filter_map(|(start, line)| {
            let end = prefix_len(line);
            let (bytes, _) = whitespace_before_cols(line, end, amount);
            (bytes > 0).then(|| Edit::new(start + end - bytes..start + end, ""))
        })
        .collect();
    Some(finish(text, edits, selection, &lines))
}

fn finish(
    text: &str,
    edits: Vec<Edit>,
    selection: Range<usize>,
    lines: &[(usize, &str)],
) -> Transaction {
    let tx = super::keep_selection(Transaction::new(edits), selection);
    let starts: Vec<usize> = lines.iter().map(|&(start, _)| start).collect();
    super::renumber::after(text, tx, |tx| {
        starts.iter().map(|&s| tx.map_offset(s)).collect()
    })
}

fn non_blank<'a>(lines: &'a [(usize, &'a str)]) -> impl Iterator<Item = (usize, &'a str)> {
    lines
        .iter()
        .copied()
        .filter(|(_, line)| !line.trim().is_empty())
}

fn first_item<'a>(lines: &'a [(usize, &'a str)]) -> Option<(usize, &'a str)> {
    let (start, line) = non_blank(lines).next()?;
    Item::parse(line).map(|_| (start, line))
}

fn line_at(text: &str, start: usize) -> &str {
    let rest = &text[start..];
    &rest[..rest.find('\n').unwrap_or(rest.len())]
}

/// Length of the leading whitespace and quote markers.
fn prefix_len(line: &str) -> usize {
    line.bytes()
        .take_while(|&c| matches!(c, b' ' | b'\t' | b'>'))
        .count()
}

/// The whitespace right before byte `end`: (bytes, columns).
fn whitespace_before(line: &str, end: usize) -> (usize, usize) {
    whitespace_before_cols(line, end, usize::MAX)
}

/// Up to `max` columns of whitespace right before byte `end`, as (bytes,
/// columns). A tab is 4 columns.
fn whitespace_before_cols(line: &str, end: usize, max: usize) -> (usize, usize) {
    let (mut bytes, mut cols) = (0, 0);
    for c in line[..end].bytes().rev() {
        let w = match c {
            b' ' => 1,
            b'\t' => 4,
            _ => break,
        };
        if cols >= max {
            break;
        }
        bytes += 1;
        cols += w;
    }
    (bytes, cols)
}

/// Marker width (marker + spaces) of the closest item above at `indent`,
/// before reaching anything less indented.
fn sibling_above(text: &str, line_start: usize, indent: usize) -> Option<usize> {
    let mut end = line_start.checked_sub(1)?;
    loop {
        let start = text[..end].rfind('\n').map_or(0, |i| i + 1);
        let line = &text[start..end];
        match Item::parse(line) {
            Some(it) if it.indent == indent => return Some(it.after_marker - it.marker.start),
            Some(it) if it.indent < indent => return None,
            None if !line.trim().is_empty() && prefix_len(line) <= indent => return None,
            _ => {}
        }
        end = start.checked_sub(1)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::test_util::run;

    fn tab(input: &str) -> String {
        run(|t, s| indent_list(t, s).unwrap_or_default(), input)
    }
    fn untab(input: &str) -> String {
        run(|t, s| outdent_list(t, s).unwrap_or_default(), input)
    }

    #[test]
    fn indents_under_the_item_above() {
        assert_eq!(tab("- a\n- b|"), "- a\n  - b|");
        assert_eq!(tab("- a\n- |b"), "- a\n  - |b");
        assert_eq!(tab("-   a\n- b|"), "-   a\n    - b|");
        assert_eq!(tab("> - a\n> - b|"), "> - a\n>   - b|");
        // First item: by its own marker width.
        assert_eq!(tab("- a|"), "  - a|");
    }

    #[test]
    fn ordered_items_are_renumbered() {
        assert_eq!(tab("1. a\n2. b|\n3. c"), "1. a\n   1. b|\n2. c");
        assert_eq!(
            tab("1. a\n   1. x\n2. b|\n3. c"),
            "1. a\n   1. x\n   2. b|\n2. c"
        );
        assert_eq!(untab("1. a\n   1. b|\n2. c"), "1. a\n2. b|\n3. c");
    }

    #[test]
    fn outdents_to_the_parent() {
        assert_eq!(untab("- a\n  - b|"), "- a\n- b|");
        assert_eq!(untab("- a\n  - b\n    - c|"), "- a\n  - b\n  - c|");
        assert_eq!(untab("  - a|"), "- a|");
        assert_eq!(untab("> - a\n>   - b|"), "> - a\n> - b|");
    }

    #[test]
    fn several_lines() {
        assert_eq!(
            tab("- a\n«- b\n  more\n- c»"),
            "- a\n«  - b\n    more\n  - c»"
        );
        assert_eq!(untab("- a\n«  - b\n\n  - c»"), "- a\n«- b\n\n- c»");
    }

    #[test]
    fn not_a_list() {
        assert!(indent_list("plain", 0..0).is_none());
        assert!(outdent_list("- top", 0..0).is_none());
    }
}
