//! Markdown commands on the active editor, in Source and in Live (bold, lists, tables,
//! TOC): read the text and selection, run the command, apply its
//! `Transaction`.

use super::*;
use mdi_markdown::commands::TableEdit;

/// Lines above and below the cursor that list and table commands see:
/// enough to find a nested item's parent, renumber an ordered list or
/// format a table (longer ones are handled only that far).
const CONTEXT_LINES: usize = 200;

impl MainArea {
    /// Runs a markdown command on the active tab's editor, as one undo step.
    pub(crate) fn run_command(
        &mut self,
        command: Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.run_command_with(0, |text, sel| Some(command(text, sel)), window, cx);
    }

    /// Whether the active editor has one cursor/selection (list continuation
    /// leaves multi-cursor `Enter` to the editor).
    pub(crate) fn single_cursor(&self, cx: &App) -> bool {
        self.tabs
            .get(self.active)
            .is_some_and(|tab| tab.document.editor.read(cx).selections().len() == 1)
    }

    /// List continuation on `Enter`. Returns false when it does not apply,
    /// so the editor inserts a plain line break.
    pub(crate) fn continue_list(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.run_command_with(CONTEXT_LINES, commands::continue_list, window, cx)
    }

    /// `Tab` / `Shift+Tab`: next/previous cell in a table, else indent or
    /// outdent list items. Returns false elsewhere, so the editor indents
    /// as usual.
    pub(crate) fn tab(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let list = if back {
            commands::outdent_list
        } else {
            commands::indent_list
        };
        let command = |text: &str, sel: Range<usize>| {
            commands::next_cell(text, sel.clone(), back).or_else(|| list(text, sel))
        };
        self.run_command_with(CONTEXT_LINES, command, window, cx)
    }

    pub(crate) fn format_table(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.run_command_with(CONTEXT_LINES, commands::format_table, window, cx);
    }

    /// Adds or deletes a row or a column. Sees the whole document: a column
    /// changed in a part of a long table would break the rest.
    pub(crate) fn edit_table(
        &mut self,
        edit: TableEdit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let command = |text: &str, sel| commands::edit_table(text, sel, edit);
        self.run_command_with(usize::MAX, command, window, cx);
    }

    /// Needs every heading: sees the whole document.
    pub(crate) fn insert_toc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let toc = |text: &str, sel| Some(commands::toc(text, sel));
        self.run_command_with(usize::MAX, toc, window, cx);
    }

    /// Needs the highest note number and the end: sees the whole document.
    pub(crate) fn insert_footnote(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let footnote = |text: &str, sel| Some(commands::insert_footnote(text, sel));
        self.run_command_with(usize::MAX, footnote, window, cx);
    }

    /// Runs `command` on the lines of the selection plus `around` lines
    /// above and below, so a command never copies the whole document.
    /// Commands only look at the lines they change (and the lines around).
    pub(crate) fn run_command_with(
        &mut self,
        around: usize,
        command: impl FnOnce(&str, Range<usize>) -> Option<Transaction>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.end_deletes(cx);
        if !self.live_selection_to_editor(cx) {
            return false;
        }
        let Some(tab) = self.tabs.get(self.active) else {
            return false;
        };
        if tab.document.kind != FileKind::Markdown {
            return false;
        }
        let editor = tab.document.editor.clone();
        let (start, text, selection) = {
            let state = editor.read(cx);
            let rope = state.text();
            let selection = state.selected_range();
            let first = rope.offset_to_point(selection.start).row;
            let last = rope.offset_to_point(selection.end).row;
            let start = rope.line_start_offset(first.saturating_sub(around));
            let last = last
                .saturating_add(around)
                .min(rope.lines_len().saturating_sub(1));
            let end = rope.line_end_offset(last);
            let text = rope.slice(start..end).to_string();
            (start, text, selection.start - start..selection.end - start)
        };
        let Some(tx) = command(&text, selection) else {
            return false;
        };
        tx.shifted(start as isize).apply(&editor, window, cx);
        self.live_edited(cx);
        true
    }
}
