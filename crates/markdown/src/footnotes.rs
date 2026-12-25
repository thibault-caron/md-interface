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
//! window, elsewhere, or not written yet.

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
pub fn next_number(text: &str) -> u64 {
    let mut highest = 0;
    let mut rest = text;
    while let Some(at) = rest.find("[^") {
        rest = &rest[at + 2..];
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0
            && rest.as_bytes().get(digits) == Some(&b']')
            && let Ok(n) = rest[..digits].parse::<u64>()
        {
            highest = highest.max(n);
        }
    }
    highest + 1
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
    fn next_number_after_the_highest() {
        assert_eq!(next_number("no notes"), 1);
        assert_eq!(next_number("a[^1] b[^7] c[^note]\n\n[^3]: x\n"), 8);
        assert_eq!(next_number("[^12x] [^"), 1);
    }

    #[test]
    fn references_and_definitions_find_each_other() {
        let doc = parse("A[^1] and[^Note].\n\n## Part\n\n[^1]: one\n\n[^note]: n\n");
        assert_eq!(doc.footnote_definition("1").map(|b| b.ix), Some(2));
        assert_eq!(doc.footnote_definition("NOTE").map(|b| b.ix), Some(3));
        assert_eq!(doc.footnote_reference("note").map(|b| b.ix), Some(0));
        assert!(doc.footnote_definition("2").is_none());
    }
}
