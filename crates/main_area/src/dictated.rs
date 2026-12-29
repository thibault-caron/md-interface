//! Putting what is dictated in a file. The app has it from `mdi_speech`.

use mdi_core::{Edit, Transaction, TransactionExt as _};

use super::*;

impl MainArea {
    /// The file on screen, if it is a markdown one that takes edits.
    pub fn takes_dictation(&self) -> Option<EntityId> {
        let tab = self.tabs.get(self.active)?;
        let takes = tab.document.kind == FileKind::Markdown && !tab.is_locked();
        (takes && self.guest.is_none()).then(|| tab.document.editor.entity_id())
    }

    /// Puts `text` at the cursor of `editor`, in place of its selection, as
    /// one undo step. Nothing if its tab was closed or locked meanwhile.
    pub fn insert_dictated(
        &mut self,
        editor: EntityId,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shown = self.takes_dictation() == Some(editor);
        if shown && !self.visual_selection_to_editor(cx) {
            return;
        }
        // Another may be shown since.
        let tab = self.tab_with(editor).map(|ix| &self.tabs[ix]);
        let Some(tab) = tab.filter(|tab| !tab.is_locked()) else {
            return;
        };
        let (visual, editor) = (tab.edits_visual(), tab.document.editor.clone());
        let state = editor.read(cx);
        let (rope, at) = (state.text(), state.selected_range());
        let start = rope.line_start_offset(rope.offset_to_point(at.start).row);
        let end = rope.line_end_offset(rope.offset_to_point(at.end).row);
        let line = rope.slice(start..end).to_string();
        let tx = put(&line, at.start - start..at.end - start, text);
        if shown && visual {
            // As typed there: on an empty line, a paragraph of its own.
            editor.update(cx, |state, _| state.end_undo_group());
            self.visual_paste(&tx.edits[0].text, window, cx);
        } else {
            tx.shifted(start as isize).apply(&editor, window, cx);
        }
    }
}

/// `said` in place of `at` in `line`, with a space on the sides that need one.
fn put(line: &str, at: Range<usize>, said: &str) -> Transaction {
    let before = line[..at.start].chars().next_back();
    // Not after an opening bracket, quote or mark: `**`, `(`.
    let space = before.is_some_and(|c| c.is_alphanumeric() || ".,;:!?)]}»…%".contains(c));
    let before = if space { " " } else { "" };
    let after = line[at.end..].starts_with(char::is_alphanumeric);
    let after = if after { " " } else { "" };
    let text = format!("{before}{said}{after}");
    let cursor = at.start + before.len() + said.len();
    Transaction::new(vec![Edit::new(at, text)]).with_selection(cursor..cursor)
}

#[cfg(test)]
mod tests {
    use super::put;

    #[test]
    fn puts_the_spaces() {
        let put = |line: &str| {
            let at = line.find('^').unwrap();
            let line = line.replacen('^', "", 1);
            let tx = put(&line, at..at, "Said.");
            let mut out = line;
            out.insert_str(at, &tx.edits[0].text);
            out.insert(tx.selection.unwrap().start, '^');
            out
        };
        assert_eq!(put("^"), "Said.^");
        assert_eq!(put("One.^"), "One. Said.^");
        assert_eq!(put("One. ^two"), "One. Said.^ two");
        assert_eq!(put("- ^"), "- Said.^");
        assert_eq!(put("**^**"), "**Said.^**");
        assert_eq!(put("été^, oui"), "été Said.^, oui");
    }
}
