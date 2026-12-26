//! Footnotes (GFM): `text[^1]` refers to a `[^1]: note` definition.
//!
//! References are links with `Link::footnote` set (their `url` is the
//! label), definitions are `BlockKind::Footnote` blocks. Labels match
//! case-insensitively, as in pulldown-cmark and GitHub.
//!
//! pulldown-cmark makes `[^x]` a reference only when the parse holds its
//! definition. The incremental re-parse reads a window of the text, so the
//! parser also takes the plain-text `[`, `^x`, `]` it emits otherwise
//! ([`label_of`]): a reference is one whether its definition is in the
//! window, elsewhere, or not written yet. A label with spaces is one only
//! with its definition: a window holding such text gives up
//! (`Window::footnote_unsure`).

use crate::{
    BlockRef, Parsed,
    model::{BlockKind, Inlines},
};

/// The label of `^label` (pulldown-cmark's text between `[` and `]` of an
/// undefined reference), if it can be one: not empty, no spaces or
/// brackets.
pub(crate) fn label_of(text: &str) -> Option<&str> {
    let label = text.strip_prefix('^')?;
    let ok =
        !label.is_empty() && !label.contains(|c: char| c.is_whitespace() || c == '[' || c == ']');
    ok.then_some(label)
}

/// What a reference shows: superscript digits for a number (`¹²`), else
/// the label in brackets (`[note]`).
pub fn display(label: &str) -> String {
    const SUPERSCRIPT: [char; 10] = ['⁰', '¹', '²', '³', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹'];
    if label.bytes().all(|b| b.is_ascii_digit()) {
        label
            .bytes()
            .map(|b| SUPERSCRIPT[(b - b'0') as usize])
            .collect()
    } else {
        format!("[{label}]")
    }
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

impl Parsed {
    /// The block of the definition of footnote `label` (the first one if
    /// written twice).
    pub fn footnote_definition(&self, label: &str) -> Option<BlockRef<'_>> {
        self.blocks()
            .find(|b| matches!(&b.kind, BlockKind::Footnote(l) if same(l, label)))
    }

    /// The blocks of the note `label`: its definition, then the blocks
    /// nested in it (more paragraphs, lists, code), up to `max`. Empty if
    /// the note isn't written. Searches the whole document: the note can
    /// be anywhere (usually the end).
    pub fn footnote_blocks(&self, label: &str, max: usize) -> Vec<BlockRef<'_>> {
        let Some(definition) = self.footnote_definition(label) else {
            return Vec::new();
        };
        let depth = definition.depth;
        // At the note's own depth: its next paragraphs, but also the items of
        // a list after it (an item of the note is one deeper).
        let rest = self.blocks_from(definition.ix + 1).take_while(|b| {
            let starts = matches!(b.kind, BlockKind::Footnote(_) | BlockKind::ListItem(_));
            b.depth > depth || b.depth == depth && !starts
        });
        std::iter::once(definition).chain(rest).take(max).collect()
    }

    /// The block holding the first reference to footnote `label`.
    pub fn footnote_reference(&self, label: &str) -> Option<BlockRef<'_>> {
        self.blocks().find(|b| {
            b.texts()
                .any(|t: &Inlines| t.links.iter().any(|l| l.footnote && same(&l.url, label)))
        })
    }
}

/// The next free number for a new footnote in `text`: one more than the
/// highest `[^n]` written (references and definitions), 1 if none.
pub(crate) fn next_number(text: &str) -> u64 {
    // `u32`: a longer number is no footnote count, and `+ 1` can't overflow.
    let mut highest = 0;
    let mut rest = text;
    while let Some(at) = rest.find("[^") {
        rest = &rest[at + 2..];
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0
            && rest.as_bytes().get(digits) == Some(&b']')
            && let Ok(n) = rest[..digits].parse::<u32>()
        {
            highest = highest.max(u64::from(n));
        }
    }
    highest + 1
}

/// The footnote reference `[^label]` in `line` covering byte `at`: its
/// byte range in the line and its label. Not a definition's `[^label]:`.
pub fn reference_at(line: &str, at: usize) -> Option<(std::ops::Range<usize>, &str)> {
    let mut from = 0;
    while let Some(found) = line[from..].find("[^") {
        let start = from + found;
        let close = start + line[start..].find(']')?;
        let label = label_of(&line[start + 1..close]);
        let end = close + 1;
        let definition = line[..start].trim().is_empty() && line[end..].starts_with(':');
        if let Some(label) = label
            && !definition
            && (start..end).contains(&at)
        {
            return Some((start..end, label));
        }
        if start > at {
            return None;
        }
        from = start + 2;
    }
    None
}

/// A note's markdown as written (`[^1]: text` and its indented lines),
/// without the `[^1]:` label and the 4-space indent of the lines after:
/// the note as markdown of its own (for a hover pop-up).
pub fn note_markdown(source: &str) -> String {
    let body = match source.find("]:") {
        Some(end) if source.starts_with("[^") => &source[end + 2..],
        _ => source,
    };
    let mut out = String::with_capacity(body.len());
    for (i, line) in body.trim_start_matches([' ', '\t']).split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
            let indent = line.len() - line.trim_start_matches(' ').len();
            out.push_str(&line[indent.min(4)..]);
        } else {
            out.push_str(line);
        }
    }
    out.trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse;

    #[test]
    fn labels_and_display() {
        assert_eq!(label_of("^1"), Some("1"));
        assert_eq!(label_of("^note"), Some("note"));
        assert_eq!(label_of("^"), None);
        assert_eq!(label_of("^a b"), None);
        assert_eq!(label_of("x"), None);
        assert_eq!(display("12"), "¹²");
        assert_eq!(display("note"), "[note]");
    }

    #[test]
    fn reference_under_the_pointer() {
        let line = "See[^1] and [^note] here";
        assert_eq!(reference_at(line, 3), Some((3..7, "1")));
        assert_eq!(reference_at(line, 6), Some((3..7, "1")));
        assert_eq!(reference_at(line, 7), None);
        assert_eq!(reference_at(line, 15), Some((12..19, "note")));
        assert_eq!(reference_at(line, 0), None);
        // A definition's label is not a reference; one in its text is.
        assert_eq!(reference_at("[^1]: see [^2]", 1), None);
        assert_eq!(reference_at("[^1]: see [^2]", 11), Some((10..14, "2")));
        assert_eq!(reference_at("[^a b] [x]", 2), None);
    }

    #[test]
    fn note_as_its_own_markdown() {
        assert_eq!(note_markdown("[^1]: One *two*.\n"), "One *two*.");
        assert_eq!(
            note_markdown("[^n]: First.\n\n    Second.\n\n    - item\n      more\n"),
            "First.\n\nSecond.\n\n- item\n  more"
        );
        assert_eq!(note_markdown("[^e]:"), "");
    }

    #[test]
    fn next_number_after_the_highest() {
        assert_eq!(next_number("no notes"), 1);
        assert_eq!(next_number("a[^1] b[^7] c[^note]\n\n[^3]: x\n"), 8);
        assert_eq!(next_number("[^12x] [^"), 1);
        assert_eq!(next_number("[^2] [^18446744073709551615]"), 3);
    }

    #[test]
    fn references_and_definitions_find_each_other() {
        let doc = parse("A[^1] and[^Note].\n\n## Part\n\n[^1]: one\n\n[^note]: n\n");
        assert_eq!(doc.footnote_definition("1").map(|b| b.ix), Some(2));
        assert_eq!(doc.footnote_definition("NOTE").map(|b| b.ix), Some(3));
        assert_eq!(doc.footnote_reference("note").map(|b| b.ix), Some(0));
        assert!(doc.footnote_definition("2").is_none());
    }

    #[test]
    fn a_note_is_its_definition_and_nested_blocks() {
        let mut text = "A[^1].\n\n".to_string();
        for i in 0..200 {
            text.push_str(&format!("Far {i}.\n\n"));
        }
        text.push_str("[^1]: one\n\n    two\n\n    - three\n\n[^2]: next\n\nafter\n");
        let doc = parse(&text);
        let note: Vec<_> = doc
            .footnote_blocks("1", 10)
            .iter()
            .map(|b| b.inlines.text.to_string())
            .collect();
        assert_eq!(note, ["one", "two", "three"]);
        assert_eq!(doc.footnote_blocks("1", 2).len(), 2);
        assert_eq!(doc.footnote_blocks("2", 10).len(), 1);
        assert!(doc.footnote_blocks("3", 10).is_empty());
        // A list after the note is not part of it.
        let note = |text: &str| parse(text).footnote_blocks("1", 10).len();
        assert_eq!(note("[^1]: note\n\n- item\n\n  more\n"), 1);
        assert_eq!(note("[^1]: note\n\n    - item\n\n- after\n"), 2);
        assert_eq!(note("- [^1]: note\n- after\n"), 1);
    }
}
