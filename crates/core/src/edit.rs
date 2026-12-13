//! The single way to change a document's text from code: a [`Transaction`].
//!
//! Typing goes through the editor component directly; everything else
//! (markdown commands, lint fixes) builds a transaction and calls
//! [`Transaction::apply`]. A transaction is applied as **one** replacement of
//! the span covering all its edits, so it is always a single undo step.

use std::ops::Range;

use gpui_kit::component::input::EditorState;
use gpui_kit::*;

/// Replace `range` (byte offsets in the text *before* the transaction) with
/// `text`. An empty range inserts, an empty `text` deletes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    pub range: Range<usize>,
    pub text: String,
}

impl Edit {
    pub fn new(range: Range<usize>, text: impl Into<String>) -> Self {
        Self {
            range,
            text: text.into(),
        }
    }
}

/// A group of edits applied together and undone together.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Transaction {
    /// Non-overlapping edits, in any order, with offsets in the old text.
    pub edits: Vec<Edit>,
    /// Selection to set afterwards, as byte offsets in the *new* text.
    /// `None` keeps the editor's own choice (cursor after the change).
    pub selection: Option<Range<usize>>,
}

impl Transaction {
    pub fn new(edits: Vec<Edit>) -> Self {
        Self {
            edits,
            selection: None,
        }
    }

    pub fn with_selection(mut self, selection: Range<usize>) -> Self {
        self.selection = Some(selection);
        self
    }

    /// The span of the old text touched by the edits, and the text that
    /// replaces it. `None` if there are no edits.
    ///
    /// Panics if two edits overlap or a range is not on a char boundary,
    /// since both are bugs in the code that built the transaction.
    pub fn compose(&self, old: &str) -> Option<(Range<usize>, String)> {
        let mut edits: Vec<&Edit> = self.edits.iter().collect();
        edits.sort_by_key(|e| (e.range.start, e.range.end));
        let start = edits.first()?.range.start;
        let end = edits.iter().map(|e| e.range.end).max()?;

        let mut out = String::new();
        let mut pos = start;
        for edit in edits {
            assert!(edit.range.start >= pos, "overlapping edits: {edit:?}");
            out.push_str(&old[pos..edit.range.start]);
            out.push_str(&edit.text);
            pos = edit.range.end;
        }
        out.push_str(&old[pos..end]);
        Some((start..end, out))
    }

    /// Where `offset` (in the old text) ends up after the transaction.
    /// Offsets inside a replaced range move to the end of its new text.
    pub fn map_offset(&self, offset: usize) -> usize {
        self.map(offset, false)
    }

    /// Like [`Self::map_offset`], but text inserted exactly at `offset` ends
    /// up before it: a cursor where `- [ ] ` is inserted moves after it.
    pub fn map_offset_after(&self, offset: usize) -> usize {
        self.map(offset, true)
    }

    fn map(&self, offset: usize, after_inserts: bool) -> usize {
        let mut edits: Vec<&Edit> = self.edits.iter().collect();
        edits.sort_by_key(|e| (e.range.start, e.range.end));
        let mut delta: isize = 0;
        for edit in edits {
            let insert_here = edit.range.is_empty() && edit.range.start == offset;
            if edit.range.end <= offset && (after_inserts || !insert_here) {
                delta += edit.text.len() as isize - edit.range.len() as isize;
            } else if edit.range.start < offset {
                // Inside the replaced range.
                return (edit.range.start as isize + delta) as usize + edit.text.len();
            }
        }
        (offset as isize + delta) as usize
    }

    /// Apply to an editor as a single undo step.
    pub fn apply(&self, editor: &Entity<EditorState>, window: &mut Window, cx: &mut App) {
        editor.update(cx, |state, cx| {
            let old = state.value();
            let Some((span, text)) = self.compose(&old) else {
                return;
            };
            state.set_selected_range(span, cx);
            state.replace(text, window, cx);
            if let Some(selection) = self.selection.clone() {
                state.set_selected_range(selection, cx);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{Edit, Transaction};

    fn run(old: &str, edits: Vec<Edit>) -> String {
        let (span, text) = Transaction::new(edits).compose(old).unwrap();
        format!("{}{}{}", &old[..span.start], text, &old[span.end..])
    }

    #[test]
    fn composes_unsorted_edits() {
        let edits = vec![Edit::new(6..11, "**world**"), Edit::new(0..0, "> ")];
        assert_eq!(run("hello world!", edits), "> hello **world**!");
    }

    #[test]
    fn compose_span_is_minimal() {
        let tx = Transaction::new(vec![Edit::new(2..3, "X"), Edit::new(5..5, "Y")]);
        assert_eq!(tx.compose("abcdefg"), Some((2..5, "XdeY".into())));
        assert_eq!(Transaction::default().compose("abc"), None);
    }

    #[test]
    #[should_panic(expected = "overlapping")]
    fn rejects_overlaps() {
        run("abcdef", vec![Edit::new(0..3, ""), Edit::new(2..4, "")]);
    }

    #[test]
    fn maps_offsets_through_edits() {
        // "hello world" -> "**hello** world"
        let tx = Transaction::new(vec![Edit::new(0..0, "**"), Edit::new(5..5, "**")]);
        assert_eq!(tx.map_offset(0), 0); // insert at offset: stays before
        assert_eq!(tx.map_offset(3), 5);
        assert_eq!(tx.map_offset(5), 7);
        assert_eq!(tx.map_offset(8), 12);
        // Offset inside a replaced range moves to the end of the new text.
        let tx = Transaction::new(vec![Edit::new(2..6, "xy")]);
        assert_eq!(tx.map_offset(4), 4);
        assert_eq!(tx.map_offset(7), 5);
    }

    #[test]
    fn map_offset_after_moves_past_inserts() {
        let tx = Transaction::new(vec![Edit::new(0..0, "- [ ] "), Edit::new(4..5, "")]);
        assert_eq!(tx.map_offset(0), 0);
        assert_eq!(tx.map_offset_after(0), 6);
        assert_eq!(tx.map_offset_after(3), 9);
        assert_eq!(tx.map_offset_after(6), 11);
    }
}
