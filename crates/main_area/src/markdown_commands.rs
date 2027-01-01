//! Markdown commands on the active editor, in Source and in Visual (bold, lists, tables,
//! TOC): read the text and selection, run the command, apply its
//! `Transaction`.

use super::*;
use mdi_markdown::commands::{PropertyEdit, TableCommand, TableEdit};

/// Lines above and below the cursor that list commands see: enough to find
/// a nested item's parent or renumber an ordered list (longer ones are
/// handled only that far).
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
        self.run_table(TableCommand::NextCell { back }, window, cx)
            || self.run_command_with(CONTEXT_LINES, list, window, cx)
    }

    /// Runs `command` on the table at the cursor, however long: reads and
    /// writes its lines only. False if there is none.
    pub(crate) fn run_table(
        &mut self,
        command: TableCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.end_deletes(cx);
        if !self.visual_selection_to_editor(cx) {
            return false;
        }
        let Some(tab) = self.tabs.get(self.active) else {
            return false;
        };
        let editor = tab.document.editor.clone();
        let tx = {
            let state = editor.read(cx);
            // `None` while a whole parse runs.
            let parsed = tab
                .parse
                .current()
                .filter(|_| tab.seen.len() == state.text().len());
            let source = rope_text::RopeText(state.text().clone());
            let selection = state.selected_range();
            parsed.and_then(|parsed| {
                // Visual's cursor may be in a cell that its row does not have.
                let pos = (tab.edits_visual() && selection.is_empty())
                    .then(|| parsed.text_pos_at(selection.start))
                    .flatten();
                let table = pos
                    .and_then(|pos| parsed.table_with_cell(pos, &source))
                    .or_else(|| parsed.table_at(selection.start, &source))?;
                let lines = state.text().slice(table.range.clone()).to_string();
                table.run(&lines, selection.start, command)
            })
        };
        let Some(tx) = tx else {
            return false;
        };
        tx.apply(&editor, window, cx);
        self.visual_edited(cx);
        true
    }

    pub(crate) fn format_table(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.run_table(TableCommand::Format, window, cx);
    }

    /// Adds or deletes a row or a column.
    pub(crate) fn edit_table(
        &mut self,
        edit: TableEdit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.run_table(TableCommand::Edit(edit), window, cx);
    }

    /// Changes a value of the front matter in tab `ix`, in Visual.
    /// The cursor and the page stay where they are.
    pub(crate) fn edit_front_matter(
        &mut self,
        ix: usize,
        key: &str,
        edit: &PropertyEdit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.end_deletes(cx);
        let tab = &self.tabs[ix];
        let editor = tab.document.editor.clone();
        let tx = {
            let state = editor.read(cx);
            let text = state.text();
            // All of the text while a whole parse runs.
            let parsed = tab.parse.current();
            let parsed = parsed.filter(|_| tab.seen.len() == text.len());
            let front = parsed.and_then(|p| Some(p.block(0)?.range.end));
            let front = text.slice(0..front.unwrap_or(text.len())).to_string();
            let Some(tx) = commands::edit_property(&front, key, edit) else {
                return;
            };
            let cursor = state.selected_range();
            let cursor = tx.map_offset(cursor.start)..tx.map_offset(cursor.end);
            tx.with_selection(cursor)
        };
        tx.apply(&editor, window, cx);
        if ix == self.active {
            self.visual_reselect(false, cx);
        }
    }

    /// Adds what is typed in the field of tab `ix`'s front matter, if any: it
    /// is not in the text yet. True if so; the document knows once this update
    /// ends.
    pub(crate) fn add_typed(
        &mut self,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let view = self.tabs.get(ix).and_then(|tab| tab.view.as_ref());
        let view = view.map(|view| view.entity.clone());
        let typed = view.and_then(|v| v.update(cx, |v, cx| v.take_typed(window, cx)));
        if let Some((key, edit)) = &typed {
            self.edit_front_matter(ix, key, edit, window, cx);
        }
        typed.is_some()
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

    /// Puts a template's text in the active file. The error says why not.
    pub fn insert_template(
        &mut self,
        template: &str,
        date: &str,
        time: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        let Some(tab) = self.tabs.get(self.active) else {
            return Ok(());
        };
        let title = tab.document.path.file_stem().unwrap_or_default();
        let template = commands::fill_template(template, &title.to_string_lossy(), date, time);
        let mut failed = Ok(());
        let insert = |text: &str, sel| {
            let tx = commands::insert_template(text, sel, &template);
            tx.map_err(|why| failed = Err(why)).ok()
        };
        self.run_command_with(usize::MAX, insert, window, cx);
        failed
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
        if !self.visual_selection_to_editor(cx) {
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
        self.visual_edited(cx);
        true
    }
}
