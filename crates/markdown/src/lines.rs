//! Lines of a markdown text, for the commands and lint. A line ends at
//! `\n` or `\r\n` (text pasted into the editor can bring `\r\n`; saving
//! writes the file's own line ending). A lone `\r` is not a line break:
//! the editor does not treat it as one either.
//!
//! One place for this: each command used to find `\n` itself and kept
//! the `\r` of a CRLF line in the line's content (B14).

use crate::TextSource;

/// Start of the line holding byte `pos`.
pub fn start(text: &str, pos: usize) -> usize {
    text[..pos].rfind('\n').map_or(0, |i| i + 1)
}

/// End of the line holding byte `pos`: before its `\r\n` or `\n`.
pub fn end(text: &str, pos: usize) -> usize {
    match text[pos..].find('\n') {
        Some(i) if i > 0 && text.as_bytes()[pos + i - 1] == b'\r' => pos + i - 1,
        Some(i) => pos + i,
        None => text.len(),
    }
}

/// The line starting at `start`, without its line break.
pub fn at(text: &str, start: usize) -> &str {
    &text[start..end(text, start)]
}

/// Start of the line after the one holding `pos`, if there is a line
/// break (an empty last line after a final break counts).
pub fn next(text: &str, pos: usize) -> Option<usize> {
    text[pos..].find('\n').map(|i| pos + i + 1)
}

/// Start of the line before the one starting at `start`.
pub fn prev(text: &str, start: usize) -> Option<usize> {
    Some(self::start(text, start.checked_sub(1)?))
}

/// [`start`] in any [`TextSource`].
pub(crate) fn line_start(source: &(impl TextSource + ?Sized), at: usize) -> usize {
    (0..at)
        .rev()
        .find(|&i| source.byte(i) == Some(b'\n'))
        .map_or(0, |i| i + 1)
}

/// The `\n` that ends the line of byte `at`, or the end of the text.
pub(crate) fn line_end(source: &(impl TextSource + ?Sized), at: usize) -> usize {
    (at..source.len())
        .find(|&i| source.byte(i) == Some(b'\n'))
        .unwrap_or(source.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lf_and_crlf() {
        let text = "a\r\nbc\nd";
        assert_eq!(at(text, 0), "a");
        assert_eq!(next(text, 0), Some(3));
        assert_eq!(at(text, 3), "bc");
        assert_eq!(end(text, 4), 5);
        assert_eq!(prev(text, 6), Some(3));
        assert_eq!(prev(text, 3), Some(0));
        assert_eq!(prev(text, 0), None);
        assert_eq!(at(text, 6), "d");
        assert_eq!(next(text, 6), None);
        // A lone `\r`, or one at the very end, stays in the line.
        assert_eq!(at("a\rb\n", 0), "a\rb");
        assert_eq!(at("a\r", 0), "a\r");
    }
}
