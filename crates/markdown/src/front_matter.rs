//! Front matter: a YAML (`---`) or TOML (`+++`) block at the very start of
//! the text, as Jekyll, Hugo, Obsidian... write. It is not markdown: the
//! parser makes it one `FrontMatter` block. markdownlint's rules skip it, our
//! own read it.
//!
//! Only at byte 0, like markdownlint: pulldown-cmark's own option also
//! takes `---` / text / `---` in the middle of a document, so it stays off.
//!
//! [`fields`] reads the keys and values of a YAML one.

mod drawn;
mod fields;
mod values;

pub(crate) use drawn::properties;
pub use drawn::{can_be_key, is_list, is_tags};
pub use fields::{Field, List, Quotes, Scalar, Value, fields, written};
pub(crate) use fields::{key, retyped};
pub use values::{keys, values};

use std::ops::Range;

use crate::incremental::TextSource;

/// Where the front matter at the start of `text` ends: after its closing
/// line and that line's break. `None` if `text` has none.
///
/// It opens with a line `---` (YAML) or `+++` (TOML) and closes with the
/// next line `---` or `...` (YAML) or `+++` (TOML); trailing spaces allowed.
/// Unclosed, it is not front matter. Cost: the front matter's length, or
/// the whole text when only the opening line is there (rare).
pub fn end(text: &str) -> Option<usize> {
    let mut lines = text.split_inclusive('\n');
    let open = lines.next().map(delimiter)?;
    let closes: &[&str] = match open {
        Some("---") => &["---", "..."],
        Some("+++") => &["+++"],
        _ => return None,
    };
    let mut pos = text.find('\n')? + 1;
    for line in lines {
        pos += line.len();
        if delimiter(line).is_some_and(|d| closes.contains(&d)) {
            return Some(pos);
        }
    }
    None
}

/// Between the opening and closing lines of `front`, which is all of it.
pub fn body(front: &str) -> Range<usize> {
    let start = front.find('\n').map_or(front.len(), |i| i + 1);
    let close = front.trim_end().rfind('\n').map_or(start, |i| i + 1);
    start..close.max(start)
}

/// Whether `text` starts with a front matter's opening line, closed or not.
/// Reads only that line.
pub(crate) fn opens(text: &(impl TextSource + ?Sized)) -> bool {
    // An opening line longer than this is not worth reading.
    let mut end = text.len().min(64);
    // Not inside a multibyte character: slicing there panics.
    while matches!(text.byte(end), Some(0x80..=0xBF)) {
        end -= 1;
    }
    let head = text.slice(0..end);
    let line = head.split_inclusive('\n').next().unwrap_or("");
    matches!(delimiter(line), Some("---" | "+++"))
}

/// `line` (its break included) if it is `---`, `...` or `+++` with only
/// spaces or tabs after.
fn delimiter(line: &str) -> Option<&str> {
    let d = line.get(..3)?;
    let rest = &line[3..];
    let only_space = rest
        .trim_end_matches(['\n', '\r'])
        .trim_matches([' ', '\t'])
        .is_empty();
    (matches!(d, "---" | "..." | "+++") && only_space).then_some(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yaml_and_toml_at_the_start() {
        assert_eq!(end("---\ntitle: A\n---\n# H\n"), Some(17));
        assert_eq!(end("---\ntitle: A\n...\nx"), Some(17));
        assert_eq!(end("+++\ntitle = 'A'\n+++\n"), Some(20));
        assert_eq!(end("---  \r\na: 1\r\n---\r\n"), Some(18));
        // Empty, with blank lines, at the end of the text.
        assert_eq!(end("---\n---\n"), Some(8));
        assert_eq!(end("---\na: 1\n\nb: 2\n---"), Some(18));
    }

    #[test]
    fn not_front_matter() {
        assert_eq!(end("---\ntitle: A\n"), None); // unclosed
        assert_eq!(end("x\n---\na\n---\n"), None); // not at the start
        assert_eq!(end("----\na\n----\n"), None);
        assert_eq!(end("+++\na\n---\n"), None); // mixed delimiters
        assert_eq!(end("--- x\na\n---\n"), None);
        assert_eq!(end(""), None);
    }

    #[test]
    fn opens_reads_the_first_line() {
        assert!(opens("---\na: 1\n"));
        assert!(opens("+++"));
        assert!(!opens("...\n"));
        assert!(!opens("# x\n---\n"));
    }
}
