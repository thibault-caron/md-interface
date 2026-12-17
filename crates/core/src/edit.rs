//! Applying a [`Transaction`] (from `mdi_text`, which has no UI) to the
//! Source editor.

use gpui_kit::component::input::EditorState;
use gpui_kit::*;

pub use mdi_text::{Edit, Transaction};

/// Adds [`TransactionExt::apply`] to [`Transaction`].
pub trait TransactionExt {
    /// Apply to an editor as a single undo step.
    fn apply(&self, editor: &Entity<EditorState>, window: &mut Window, cx: &mut App);
}

impl TransactionExt for Transaction {
    fn apply(&self, editor: &Entity<EditorState>, window: &mut Window, cx: &mut App) {
        editor.update(cx, |state, cx| {
            let Some(span) = self.span() else {
                return;
            };
            // Copy only the touched span, not the whole document.
            let old = state.text().slice(span.clone()).to_string();
            // Only the edits move with the slice: the selection is in the
            // new text and may lie before `span` (cursor above every fix).
            let edits = Transaction::new(self.edits.clone());
            let Some((_, text)) = edits.shifted(-(span.start as isize)).compose(&old) else {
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
