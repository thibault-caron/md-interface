//! Insert a link or an image around the selection, or at the cursor.
//!
//! - The text selected is the link's text or the image's alternate text. The
//!   spaces around it, and a list's or heading's marker, stay outside; bold,
//!   code... it cuts through are taken whole.
//! - Over several blocks or cells, or on a link (one cannot hold another), the
//!   new one goes after, as with no selection: its text is the file's name.
//! - Without a file the address is empty, and the cursor goes there.

use std::ops::Range;

use mdi_text::{Edit, Transaction};

use crate::{Parsed, model::MarkKind, parse};

/// `file`: its name and its address, escaped ([`escape_name`]).
pub fn insert_link(
    text: &str,
    selection: Range<usize>,
    image: bool,
    file: Option<(String, String)>,
) -> Transaction {
    let end = selection.end.min(text.len());
    let label = label_at(text, selection.start.min(end)..end, image);
    let (name, address) = file.unwrap_or_default();
    let (at, label) = match label {
        Label::Around(at, label) => (at, label),
        Label::None(at) => (at..at, name),
    };
    let mark = if image { "!" } else { "" };
    let new = format!("{mark}[{label}]({address})");
    // In the parentheses if there is an address to write.
    let cursor = at.start + new.len() - usize::from(address.is_empty());
    Transaction::new(vec![Edit::new(at, new)]).with_selection(cursor..cursor)
}

/// A file's name as text: what means something in markdown escaped, `|` too,
/// for the cells of tables.
pub fn escape_name(name: &str) -> String {
    let mut out = String::new();
    let mut chars = name.chars().peekable();
    let mut in_word = false;
    while let Some(c) = chars.next() {
        let next = chars.peek().is_some_and(|c| c.is_alphanumeric());
        // Inside a word, `_` is only itself.
        if r"\[]*`<&|~".contains(c) || c == '_' && !(in_word && next) {
            out.push('\\');
        }
        out.push(c);
        in_word = c.is_alphanumeric();
    }
    out
}

enum Label {
    /// In place of these bytes, with this text.
    Around(Range<usize>, String),
    /// Nothing to put it around.
    None(usize),
}

fn label_at(text: &str, selection: Range<usize>, image: bool) -> Label {
    let parsed = parse(text);
    let end = selection.end;
    let is_link = |kind| matches!(kind, MarkKind::Link | MarkKind::LinkUrl);
    // After the links it touches: the end of the last one.
    let after = |at: Range<usize>| {
        let marks = parsed.marks_in(at.clone());
        let links = marks.filter(|m| is_link(m.kind) && touches(&m.range, &at));
        let end = links.map(|m| m.range.end).fold(at.end, usize::max);
        // `[text]` and its `(address)` are two marks.
        let mut next = parsed.marks_in(end..end.saturating_add(1).min(text.len()));
        let address = next.find(|m| m.kind == MarkKind::LinkUrl && m.range.start == end);
        address.map_or(end, |m| m.range.end)
    };
    let selected = &text[selection.clone()];
    if selected.trim().is_empty() {
        // Inside the text of a link: after it.
        let inside = |m: &crate::model::Mark| m.range.start < end && end < m.range.end;
        let marks = parsed.marks_in(end..end.saturating_add(1).min(text.len()));
        let links = marks.filter(|m| is_link(m.kind) && inside(m));
        let past = links.map(|m| m.range.end).max();
        return Label::None(past.map_or(end, |past| after(past.saturating_sub(1)..past + 1)));
    }
    let start = selection.start + selected.len() - selected.trim_start().len();
    let trimmed = start..start + selected.trim().len();
    let at = whole_marks(
        text,
        &parsed,
        without_marker(text, &parsed, trimmed.clone()),
    );
    let label = &text[at.clone()];
    let one_block = parsed.block_ix_at(at.start) == parsed.block_ix_at(at.end.max(1) - 1);
    let cells = text[crate::lines::start(text, at.start)..]
        .trim_start_matches([' ', '>'])
        .starts_with('|')
        && has_bare(label, '|');
    if label.is_empty() || !one_block || cells {
        return Label::None(trimmed.end);
    }
    let mut marks = parsed.marks_in(at.clone());
    let cannot_hold = marks.any(|m| {
        let whole = at.start <= m.range.start && m.range.end <= at.end;
        // A link around an image is fine.
        let picture = text[m.range.clone()].starts_with('!') || m.kind == MarkKind::LinkUrl;
        let around_picture = !image && whole && picture && label.starts_with('!');
        is_link(m.kind) && touches(&m.range, &at) && !around_picture
    });
    if cannot_hold {
        return Label::None(after(at));
    }
    let code = parsed.marks_in(at.clone());
    let code = code.filter(|m| m.kind == MarkKind::Code);
    let code: Vec<_> = code.map(|m| m.range).collect();
    let label = close_brackets(label, |i| code.iter().any(|c| c.contains(&(at.start + i))));
    Label::Around(at, label)
}

fn touches(a: &Range<usize>, b: &Range<usize>) -> bool {
    a.start < b.end && b.start < a.end
}

/// `at` without the `- `, `[ ] `, `> `, `## ` it starts with.
fn without_marker(text: &str, parsed: &Parsed, mut at: Range<usize>) -> Range<usize> {
    let marks: Vec<_> = parsed.marks_in(at.clone()).collect();
    for m in marks {
        if m.range.start > at.start || m.range.end <= at.start {
            continue;
        }
        let end = match m.kind {
            MarkKind::ListMarker | MarkKind::TaskMarker | MarkKind::QuoteMarker => m.range.end,
            MarkKind::Heading(level) if m.range.start == at.start => {
                let hashes = text[at.clone()].bytes().take_while(|b| *b == b'#').count();
                if hashes != usize::from(level) {
                    continue;
                }
                at.start + hashes
            }
            _ => continue,
        };
        let end = end.min(at.end);
        let rest = &text[end..at.end];
        at.start = end + rest.len() - rest.trim_start().len();
    }
    at
}

/// `at` with all of the bold, code... whose markers it would cut.
fn whole_marks(text: &str, parsed: &Parsed, mut at: Range<usize>) -> Range<usize> {
    let marks: Vec<_> = parsed.marks_in(at.clone()).collect();
    loop {
        let before = at.clone();
        for m in &marks {
            let run = |c: u8| {
                text[m.range.clone()]
                    .bytes()
                    .take_while(|b| *b == c)
                    .count()
            };
            let marker = match m.kind {
                MarkKind::Strong => 2,
                MarkKind::Emphasis => 1,
                MarkKind::Strike => run(b'~'),
                // Nothing in it is markdown.
                MarkKind::Code => m.range.len(),
                _ => continue,
            };
            let inside = m.range.start + marker <= at.start && at.end + marker <= m.range.end;
            if touches(&m.range, &at) && !inside {
                at = at.start.min(m.range.start)..at.end.max(m.range.end);
            }
        }
        if at == before {
            return at;
        }
    }
}

/// Whether `text` has a `what` without a `\` before.
fn has_bare(text: &str, what: char) -> bool {
    let mut escaped = false;
    text.chars().any(|c| {
        let bare = c == what && !escaped;
        escaped = c == '\\' && !escaped;
        bare
    })
}

/// `text` as a link's: each `[` has its `]`, or all are escaped. Those
/// `in_code` do not count.
fn close_brackets(text: &str, in_code: impl Fn(usize) -> bool) -> String {
    let (mut bare, mut open, mut closed, mut escaped) = (Vec::new(), 0usize, true, false);
    for (i, c) in text.char_indices() {
        if in_code(i) {
            escaped = false;
            continue;
        }
        if !escaped && (c == '[' || c == ']') {
            bare.push(i);
            match c {
                '[' => open += 1,
                _ if open == 0 => closed = false,
                _ => open -= 1,
            }
        }
        escaped = c == '\\' && !escaped;
    }
    let mut out = text.to_string();
    if escaped {
        out.push('\\'); // Or it would escape the `]` after it.
    }
    if !closed || open > 0 {
        for i in bare.into_iter().rev() {
            out.insert(i, '\\');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{super::test_util::run, *};

    fn link(input: &str) -> String {
        run(|text, at| insert_link(text, at, false, None), input)
    }

    fn image(input: &str) -> String {
        run(|text, at| insert_link(text, at, true, None), input)
    }

    fn to_file(input: &str) -> String {
        let file = || Some(("notes".into(), "n/notes.md".into()));
        run(move |text, at| insert_link(text, at, false, file()), input)
    }

    #[test]
    fn to_fill_in() {
        assert_eq!(link("a |"), "a [](|)");
        assert_eq!(image("a |"), "a ![](|)");
        assert_eq!(link("a «b c» d"), "a [b c](|) d");
        assert_eq!(image("a «b c» d"), "a ![b c](|) d");
        assert_eq!(link("a« b »c"), "a [b](|) c");
    }

    #[test]
    fn to_a_file() {
        assert_eq!(to_file("a |"), "a [notes](n/notes.md)|");
        assert_eq!(to_file("a «b» c"), "a [b](n/notes.md)| c");
    }

    #[test]
    fn blocks_stay() {
        assert_eq!(link("«- one»\n- two\n"), "- [one](|)\n- two\n");
        assert_eq!(link("«- [ ] one»\n"), "- [ ] [one](|)\n");
        assert_eq!(link("«## Title»\n"), "## [Title](|)\n");
        assert_eq!(link("«- one\n- two»\n"), "- one\n- two[](|)\n");
        assert_eq!(link("«a\n\nb»\n"), "a\n\nb[](|)\n");
        assert_eq!(link("«a\nb»\n"), "[a\nb](|)\n");
    }

    #[test]
    fn cells_stay() {
        let put = |text: &str, at| {
            let tx = insert_link(text, at, false, None);
            tx.edits[0].clone()
        };
        let edit = put("| a | b |", 2..7);
        assert_eq!((edit.range, &*edit.text), (7..7, "[]()"));
        let edit = put("| a | b |", 2..3);
        assert_eq!((edit.range, &*edit.text), (2..3, "[a]()"));
    }

    #[test]
    fn a_link_holds_no_link() {
        assert_eq!(
            to_file("[«docs»](a.md) b"),
            "[docs](a.md)[notes](n/notes.md)| b"
        );
        assert_eq!(link("«x [docs](a.md)» b"), "x [docs](a.md)[](|) b");
        assert_eq!(link("[do|cs](a.md) b"), "[docs](a.md)[](|) b");
        assert_eq!(link("«![a](a.png)» b"), "[![a](a.png)](|) b");
        assert_eq!(link("[docs](a.md)| b"), "[docs](a.md)[](|) b");
    }

    #[test]
    fn markup_is_not_cut() {
        assert_eq!(link("**big «cat** runs»"), "[**big cat** runs](|)");
        assert_eq!(link("**big «cat»**"), "**big [cat](|)**");
        assert_eq!(link("a «**b**» c"), "a [**b**](|) c");
        assert_eq!(link("`so«me» code` a"), "[`some code`](|) a");
        assert_eq!(link("*a «b* ~~c» d~~"), "[*a b* ~~c d~~](|)");
    }

    #[test]
    fn brackets() {
        assert_eq!(link(r"«a [b] \[»"), r"[a [b] \[](|)");
        assert_eq!(link("«a] b»"), r"[a\] b](|)");
        assert_eq!(link(r"«a\] b]»"), r"[a\] b\]](|)");
        assert_eq!(link("«`a[` b»"), "[`a[` b](|)");
    }

    #[test]
    fn names() {
        assert_eq!(escape_name("my_cat 1"), "my_cat 1");
        assert_eq!(escape_name("__init__"), r"\_\_init\_\_");
        assert_eq!(escape_name("a|b [c] *"), r"a\|b \[c\] \*");
    }
}
