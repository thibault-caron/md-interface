//! Applying a [`Transaction`] (from `mdi_text`, which has no UI) to the
//! Source editor.

use gpui_kit::component::input::EditorState;
use gpui_kit::*;

pub use mdi_text::{Edit, Transaction};

/// Adds [`TransactionExt::apply`] to [`Transaction`].
pub trait TransactionExt {
    /// Apply to an editor as a single undo step.
    fn apply(&self, editor: &Entity<EditorState>, window: &mut Window, cx: &mut App);

    /// Apply as a part of an undo step that stays open: a new one, or the
    /// open one if `joins`. The next [`Self::apply`] closes it, and so do
    /// undo and redo; before any other edit, `end_undo_group` must.
    fn apply_open(
        &self,
        joins: bool,
        editor: &Entity<EditorState>,
        window: &mut Window,
        cx: &mut App,
    );
}

impl TransactionExt for Transaction {
    fn apply(&self, editor: &Entity<EditorState>, window: &mut Window, cx: &mut App) {
        editor.update(cx, |state, cx| {
            // Read-only while a locked text is searched: the kit would forget
            // the undo history at this edit. The search panel sets it again.
            state.set_readonly(false, cx);
            // A composed text has a group of its own.
            if !state.is_composing() {
                state.end_undo_group();
            }
        });
        replace(self, editor, window, cx);
    }

    fn apply_open(
        &self,
        joins: bool,
        editor: &Entity<EditorState>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if !joins {
            editor.update(cx, |state, _| {
                state.end_undo_group();
                state.begin_undo_group();
            });
        }
        replace(self, editor, window, cx);
    }
}

fn replace(tx: &Transaction, editor: &Entity<EditorState>, window: &mut Window, cx: &mut App) {
    editor.update(cx, |state, cx| {
        let Some(span) = tx.span() else {
            return;
        };
        // Copy only the touched span, not the whole document.
        let old = state.text().slice(span.clone()).to_string();
        // Only the edits move with the slice: the selection is in the
        // new text and may lie before `span` (cursor above every fix).
        let edits = Transaction::new(tx.edits.clone());
        let Some((_, text)) = edits.shifted(-(span.start as isize)).compose(&old) else {
            return;
        };
        state.set_selected_range(span, cx);
        state.replace(text, window, cx);
        if let Some(selection) = tx.selection.clone() {
            state.set_selected_range(selection, cx);
        }
    });
}
