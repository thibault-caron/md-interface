//! Renumbering ordered lists after a list command, as in Markdown All in One.
//!
//! A list "run" is the items at one indent, from the first to the last,
//! skipping blank lines and anything more indented (children, continuation
//! lines). It ends at a bullet item of the same indent or at anything less
//! indented. A top-level run keeps its first number; a nested one (with a
//! parent item above) starts at 1. Each next item is the previous + 1.

use mdi_text::{Edit, Transaction};

use super::list::Item;

/// `tx`, followed by renumbering the runs at the lines of `positions` (and
/// at the line after each), as one transaction on `text`. `positions` gets
/// `tx` and returns offsets in the text after it.
pub(super) fn after(
    text: &str,
    tx: Transaction,
    positions: impl FnOnce(&Transaction) -> Vec<usize>,
) -> Transaction {
    let Some((span, new)) = tx.compose(text) else {
        return tx;
    };
    let mid = format!("{}{new}{}", &text[..span.start], &text[span.end..]);
    let edits = renumber_around(&mid, &positions(&tx));
    if edits.is_empty() {
        return tx;
    }
    let renumber = Transaction::new(edits);
    let selection = tx
        .selection
        .clone()
        .map(|s| renumber.map_offset(s.start)..renumber.map_offset(s.end));
    let (span2, new2) = renumber.compose(&mid).expect("edits are not empty");
    let end = format!("{}{new2}{}", &mid[..span2.start], &mid[span2.end..]);

    // One edit from `text` to `end`: everything between their common prefix
    // and common suffix.
    let prefix = common_len(text.bytes(), end.bytes(), text, true);
    let max_suffix = text.len().min(end.len()) - prefix;
    let suffix = common_len(text.bytes().rev(), end.bytes().rev(), text, false).min(max_suffix);
    let edit = Edit::new(
        prefix..text.len() - suffix,
        &end[prefix..end.len() - suffix],
    );
    let tx2 = Transaction::new(vec![edit]);
    match selection {
        Some(s) => tx2.with_selection(s),
        None => tx2,
    }
}

/// Length of the common prefix (or suffix) of two byte iterators, moved back
/// to a char boundary of `text`.
fn common_len(
    a: impl Iterator<Item = u8>,
    b: impl Iterator<Item = u8>,
    text: &str,
    prefix: bool,
) -> usize {
    let mut n = a.zip(b).take_while(|(x, y)| x == y).count();
    let at = |n: usize| if prefix { n } else { text.len() - n };
    while !text.is_char_boundary(at(n)) {
        n -= 1;
    }
    n
}

/// Edits renumbering the ordered runs at the lines of `positions` and at the
/// line after each.
fn renumber_around(text: &str, positions: &[usize]) -> Vec<Edit> {
    let mut firsts = Vec::new();
    let mut edits = Vec::new();
    for &pos in positions {
        let start = line_start(text, pos);
        for line in [Some(start), next_line(text, start)].into_iter().flatten() {
            if let Some((first, number)) = run_start(text, line)
                && !firsts.contains(&first)
            {
                firsts.push(first);
                renumber_run(text, first, number, &mut edits);
            }
        }
    }
    edits
}

/// The first item of the ordered run holding the line at `start`, and the
/// number it should have.
fn run_start(text: &str, start: usize) -> Option<(usize, u64)> {
    let l = line(text, start);
    let item = Item::parse(l)?;
    item.number(l)?;
    let indent = item.indent;
    let mut first = start;
    let mut nested = false;
    let mut cur = start;
    while let Some(prev) = prev_line(text, cur) {
        cur = prev;
        let l = line(text, cur);
        match Item::parse(l) {
            Some(it) if it.indent == indent => match it.number(l) {
                Some(_) => first = cur,
                None => break,
            },
            Some(it) if it.indent < indent => {
                nested = true;
                break;
            }
            Some(_) => {}
            None => match indent_of(l) {
                Some(i) if i <= indent => break,
                _ => {}
            },
        }
    }
    let l = line(text, first);
    let number = if nested {
        1
    } else {
        Item::parse(l)?.number(l)?
    };
    Some((first, number))
}

fn renumber_run(text: &str, first: usize, mut n: u64, edits: &mut Vec<Edit>) {
    let indent = Item::parse(line(text, first)).map_or(0, |it| it.indent);
    let mut cur = Some(first);
    while let Some(start) = cur {
        let l = line(text, start);
        match Item::parse(l) {
            Some(it) if it.indent == indent => {
                let Some(old) = it.number(l) else { break };
                if old != n {
                    let digits = start + it.marker.start..start + it.marker.end - 1;
                    edits.push(Edit::new(digits, n.to_string()));
                }
                n += 1;
            }
            Some(it) if it.indent < indent => break,
            Some(_) => {}
            None => match indent_of(l) {
                Some(i) if i <= indent => break,
                _ => {}
            },
        }
        cur = next_line(text, start);
    }
}

/// Width of the leading whitespace and quote markers (`None` if blank).
fn indent_of(line: &str) -> Option<usize> {
    let mut cols = 0;
    for c in line.bytes() {
        match c {
            b' ' | b'>' => cols += 1,
            b'\t' => cols += 4,
            _ => return Some(cols),
        }
    }
    None
}

fn line_start(text: &str, pos: usize) -> usize {
    text[..pos].rfind('\n').map_or(0, |i| i + 1)
}

fn line(text: &str, start: usize) -> &str {
    let rest = &text[start..];
    &rest[..rest.find('\n').unwrap_or(rest.len())]
}

fn next_line(text: &str, start: usize) -> Option<usize> {
    text[start..].find('\n').map(|i| start + i + 1)
}

fn prev_line(text: &str, start: usize) -> Option<usize> {
    let end = start.checked_sub(1)?;
    Some(line_start(text, end))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn renumber(text: &str, line: usize) -> String {
        let pos = text.split('\n').take(line).map(|l| l.len() + 1).sum();
        let tx = Transaction::new(renumber_around(text, &[pos]));
        match tx.compose(text) {
            Some((span, new)) => format!("{}{new}{}", &text[..span.start], &text[span.end..]),
            None => text.to_string(),
        }
    }

    #[test]
    fn top_level_keeps_its_start() {
        assert_eq!(renumber("1. a\n1. b\n1. c", 1), "1. a\n2. b\n3. c");
        assert_eq!(renumber("3. a\n3. b", 0), "3. a\n4. b");
        assert_eq!(renumber("1) a\n\n5) b", 2), "1) a\n\n2) b");
    }

    #[test]
    fn skips_children_and_stops_at_other_lists() {
        assert_eq!(
            renumber("1. a\n   - x\n   more\n5. b\n- c\n7. d", 0),
            "1. a\n   - x\n   more\n2. b\n- c\n7. d"
        );
        assert_eq!(renumber("1. a\ntext\n5. b", 0), "1. a\ntext\n5. b");
    }

    #[test]
    fn nested_runs_start_at_one() {
        assert_eq!(
            renumber("1. a\n   4. x\n   9. y\n2. b", 1),
            "1. a\n   1. x\n   2. y\n2. b"
        );
    }

    #[test]
    fn bullets_are_left_alone() {
        assert_eq!(renumber("- a\n- b", 0), "- a\n- b");
    }
}
