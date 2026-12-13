//! Heading anchors, for `[text](#some-heading)` links: GitHub's rules.

use crate::{Parsed, model::BlockKind};

/// GitHub's anchor for a heading text: lowercase, spaces to `-`, and only
/// letters, digits, `-` and `_` kept. (Repeated headings get `-1`, `-2`...:
/// see [`Parsed::find_anchor`].)
pub fn slug(heading: &str) -> String {
    heading
        .trim()
        .chars()
        .filter_map(|c| match c {
            ' ' => Some('-'),
            '-' | '_' => Some(c),
            c if c.is_alphanumeric() => Some(c),
            _ => None,
        })
        .flat_map(char::to_lowercase)
        .collect()
}

impl Parsed {
    /// The heading block `#anchor` points to (`anchor` without the `#`).
    pub fn find_anchor(&self, anchor: &str) -> Option<usize> {
        let anchor = anchor.to_lowercase();
        let mut seen: std::collections::HashMap<String, usize> = Default::default();
        for (ix, block) in self.blocks.iter().enumerate() {
            if !matches!(block.kind, BlockKind::Heading(_)) {
                continue;
            }
            let base = slug(&block.inlines.text);
            let n = seen.entry(base.clone()).or_insert(0);
            let id = if *n == 0 { base } else { format!("{base}-{n}") };
            *n += 1;
            if id == anchor {
                return Some(ix);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse;

    #[test]
    fn slugs() {
        assert_eq!(slug("Hello, World!"), "hello-world");
        assert_eq!(slug("  Step 3: the `list`  "), "step-3-the-list");
        assert_eq!(slug("Ünïcode_and-dash"), "ünïcode_and-dash");
    }

    #[test]
    fn finds_repeated_headings() {
        let doc = parse("# Intro\n\ntext\n\n## Intro\n\n## Other\n");
        assert_eq!(doc.find_anchor("intro"), Some(0));
        assert_eq!(doc.find_anchor("intro-1"), Some(2));
        assert_eq!(doc.find_anchor("Other"), Some(3));
        assert_eq!(doc.find_anchor("text"), None);
    }
}
