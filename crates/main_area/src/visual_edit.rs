//! Editing in Visual mode. The Source editor owns the text, the cursor and
//! undo; here the keys act on what the view draws: the edits come from
//! `mdi_markdown` (`drawn_edit.rs`), and typed text and input methods go to
//! the editor, as if it had the focus ([`VisualInput`]).

use gpui_kit::component::input::{Redo, Undo};
use mdi_core::Edit;
use mdi_markdown::{DrawnEdit, Parsed, Side, Undrawn, selection::TextPos};

use super::*;
use crate::rope_text::RopeText;

/// What `Tab` writes in a code block.
const CODE_INDENT: &str = "    ";

/// The active tab in Visual mode, as a key finds it.
struct Visual {
    editor: Entity<EditorState>,
    source: RopeText,
    parsed: Rc<Parsed>,
    /// The editor's cursor, and its place in the drawn text.
    cursor: usize,
    pos: TextPos,
    undrawn: Undrawn,
    /// In reading order, not empty.
    selection: Option<(TextPos, TextPos)>,
}

/// A run of `Backspace` (or `Delete`), as its last one left the text.
#[derive(PartialEq)]
pub(crate) struct Deletes {
    editor: EntityId,
    forward: bool,
    cursor: usize,
    len: usize,
}

impl Visual {
    /// Deletes the selection, `text` in its place.
    fn replace_selection(&self, text: &str) -> Option<Transaction> {
        let (a, b) = self.selection?;
        let source = &self.source;
        let ranges = self
            .parsed
            .delete_between(a, b, !text.is_empty(), source)
            .into_iter();
        let mut edits: Vec<Edit> = ranges.map(|r| Edit::new(r, "")).collect();
        let first = edits.first_mut()?;
        let start = first.range.start;
        let written = self
            .parsed
            .write_drawn((a, start), Undrawn::None, text, source);
        let text = written.map_or(text.to_string(), |(text, _)| text);
        let cursor = start + text.len();
        first.text = text;
        Some(Transaction::new(edits).with_selection(cursor..cursor))
    }
}

fn insert(at: usize, text: String, cursor: usize) -> Transaction {
    let cursor = at + cursor;
    Transaction::new(vec![Edit::new(at..at, text)]).with_selection(cursor..cursor)
}

impl MainArea {
    /// The view of the active tab, if it is in Visual mode and takes text (no
    /// image is open over it).
    pub(crate) fn visual_view(&self, cx: &App) -> Option<Entity<MarkdownView>> {
        let tab = self.tabs.get(self.active)?;
        let view = &tab.view.as_ref()?.entity;
        let visual = tab.edits_visual() && view.read(cx).takes_text();
        visual.then(|| view.clone())
    }

    /// What takes the text typed in Visual mode, which is drawn in `bounds`;
    /// `None` if none is taken.
    pub fn visual_input(
        &self,
        bounds: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) -> Option<VisualInput> {
        let view = self.visual_view(cx)?;
        let editor = self.active_editor()?.clone();
        Some(VisualInput {
            inner: ElementInputHandler::new(bounds, editor.clone()),
            main: cx.entity(),
            view,
            editor,
        })
    }

    /// `None` too while the parse is behind the text (a whole parse runs):
    /// the places drawn are not those of the text.
    fn visual(&self, cx: &mut Context<Self>) -> Option<Visual> {
        let view = self.visual_view(cx)?;
        let tab = self.tabs.get(self.active)?;
        if !tab.parse.is_current() {
            return None;
        }
        // The markup at the cursor is text there: as drawn.
        self.update_visual_cursor(self.active, cx);
        let parsed = view.update(cx, |view, _| view.drawn());
        let editor = tab.document.editor.clone();
        let (cursor, source) = {
            let state = editor.read(cx);
            (state.cursor(), RopeText(state.text().clone()))
        };
        Some(Visual {
            pos: parsed
                .text_pos_at(cursor)
                .unwrap_or_else(|| parsed.end_pos()),
            undrawn: parsed.undrawn_at(cursor, &source),
            selection: view.update(cx, |view, _| view.selection()),
            editor,
            source,
            parsed,
            cursor,
        })
    }

    /// Gives tab `ix`'s view the editor's cursor; none if locked.
    pub(crate) fn update_visual_cursor(&self, ix: usize, cx: &mut Context<Self>) {
        let tab = &self.tabs[ix];
        let Some(view) = &tab.view else {
            return;
        };
        let visual = tab.edits_visual();
        let cursor = visual.then(|| tab.document.editor.read(cx).cursor());
        let composing = tab.document.editor.read(cx).is_composing();
        view.entity.update(cx, |view, cx| {
            view.set_cursor(cursor, cx);
            if !composing {
                view.set_composed(None, cx);
            }
        });
    }

    /// Before an edit of the editor's own: no selection but Visual's, which
    /// may differ (undo selects, Source has several cursors).
    fn drop_editor_selection(&self, cx: &mut Context<Self>) {
        if let Some(editor) = self.active_editor().cloned() {
            editor.update(cx, |state, cx| {
                let cursor = state.cursor();
                if !state.is_composing()
                    && (state.selections().len() > 1 || !state.selected_range().is_empty())
                {
                    state.set_selected_range(cursor..cursor, cx);
                }
            });
        }
    }

    /// Before a command on the source (bold, lists...): the editor selects
    /// what Visual does. False: the command must not run.
    pub(crate) fn visual_selection_to_editor(&self, cx: &mut Context<Self>) -> bool {
        let visual = |t: &TabItem| t.mode == ViewMode::Visual;
        if !self.tabs.get(self.active).is_some_and(visual) {
            return true;
        }
        if self.visual_view(cx).is_none() {
            return false;
        }
        self.drop_editor_selection(cx);
        if let Some(visual) = self.visual(cx)
            && let Some((a, b)) = visual.selection
            && let Some(start) = visual.parsed.source_of(a, Side::After)
            && let Some(end) = visual.parsed.source_of(b, Side::Before)
        {
            visual.editor.update(cx, |state, cx| {
                state.set_selected_range(start..end.max(start), cx)
            });
        }
        true
    }

    /// The cursor was moved from elsewhere: the next key must not replace
    /// what was selected.
    pub(crate) fn visual_unselect(&self, cx: &mut Context<Self>) {
        let tab = self.tabs.get(self.active);
        if let Some(view) = tab.and_then(|tab| tab.view.as_ref()) {
            view.entity.update(cx, |view, cx| view.unselect(cx));
        }
    }

    /// After an edit, Visual shows the cursor, and what the editor selects.
    pub(crate) fn visual_edited(&mut self, cx: &mut Context<Self>) {
        self.visual_reselect(true, cx);
    }

    /// The same, scrolling to the cursor only if `reveal`.
    pub(crate) fn visual_reselect(&mut self, reveal: bool, cx: &mut Context<Self>) {
        let Some(view) = self.visual_view(cx) else {
            return;
        };
        view.update(cx, |view, cx| view.unselect(cx));
        cx.notify();
        let Some(editor) = self.active_editor().cloned() else {
            return;
        };
        // Once the parse has followed (`on_editor_event`): the selection is
        // in the new text.
        cx.defer(move |cx| {
            let selected = editor.read(cx).selected_range();
            view.update(cx, |view, cx| {
                view.select(selected, cx);
                if reveal {
                    view.reveal_cursor(cx);
                }
            });
        });
    }

    fn visual_apply(
        &mut self,
        visual: &Visual,
        tx: &Transaction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.end_deletes(cx);
        tx.apply(&visual.editor, window, cx);
        self.visual_edited(cx);
    }

    /// Before an edit that is not one more delete: it is another undo step.
    pub(crate) fn end_deletes(&mut self, cx: &mut Context<Self>) {
        let Some(run) = self.deletes.take() else {
            return;
        };
        let mut editors = self.tabs.iter().map(|tab| &tab.document.editor);
        if let Some(editor) = editors.find(|e| e.entity_id() == run.editor).cloned() {
            editor.update(cx, |state, _| state.end_undo_group());
        }
    }

    /// One key's delete; those of characters, one after the other, are
    /// undone together, as in Source.
    fn apply_delete(
        &mut self,
        visual: &Visual,
        (range, text): (Range<usize>, String),
        cut: Option<Range<usize>>,
        (forward, word): (bool, bool),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = range.start + text.len();
        let run = |cursor, len| Deletes {
            editor: visual.editor.entity_id(),
            forward,
            cursor,
            len,
        };
        let len = visual.source.0.len();
        let joins = self.deletes == Some(run(visual.cursor, len));
        let removed = range.len() + cut.as_ref().map_or(0, |cut| cut.len());
        let after = run(at, len - removed + text.len());
        if word || !joins {
            self.end_deletes(cx);
        }
        let mut edits = vec![Edit::new(range, text)];
        edits.extend(cut.map(|cut| Edit::new(cut, "")));
        let tx = Transaction::new(edits).with_selection(at..at);
        if word {
            tx.apply(&visual.editor, window, cx);
        } else {
            tx.apply_open(joins, &visual.editor, window, cx);
            self.deletes = Some(after);
        }
        self.visual_edited(cx);
    }

    /// Writes `text` where the editor would not do it right: over a
    /// selection, on an empty line, in a table. False: it should.
    fn visual_type(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.drop_editor_selection(cx);
        let Some(visual) = self.visual(cx) else {
            return false;
        };
        let tx = visual.replace_selection(text).or_else(|| {
            let missing = visual
                .parsed
                .write_missing_cell(visual.pos, text, &visual.source);
            if let Some((at, text, cursor)) = missing {
                return Some(insert(at, text, cursor));
            }
            let place = (visual.pos, visual.cursor);
            let written = visual
                .parsed
                .write_drawn(place, visual.undrawn, text, &visual.source);
            written.map(|(text, at)| insert(visual.cursor, text, at))
        });
        let Some(tx) = tx else {
            return false;
        };
        self.visual_apply(&visual, &tx, window, cx);
        true
    }

    /// Writes `text` where it needs more around it than itself: on an empty
    /// line, in a cell not written yet. The cursor goes `at` bytes in it.
    /// False if it needs nothing more, or in place of a selection.
    pub(crate) fn visual_write_apart(
        &mut self,
        text: &str,
        at: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(visual) = self.visual(cx).filter(|v| v.selection.is_none()) else {
            return false;
        };
        let (parsed, source) = (&visual.parsed, &visual.source);
        let place = (visual.pos, visual.cursor);
        let written = match parsed.write_missing_cell(visual.pos, text, source) {
            Some(written) => Some(written),
            None if matches!(visual.undrawn, Undrawn::Line { .. }) => parsed
                .write_drawn(place, visual.undrawn, text, source)
                .map(|(text, end)| (visual.cursor, text, end)),
            None => None,
        };
        let Some((start, new, end)) = written else {
            return false;
        };
        let tx = insert(start, new, end - (text.len() - at));
        self.drop_editor_selection(cx);
        self.visual_apply(&visual, &tx, window, cx);
        true
    }

    pub(crate) fn visual_paste(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if text.is_empty() || self.visual_view(cx).is_none() {
            return;
        }
        self.end_deletes(cx);
        let text = text.replace("\r\n", "\n");
        let text = match self.visual(cx) {
            Some(visual) if visual.selection.is_none() => {
                mdi_markdown::pasted(&text, visual.cursor, &visual.source).to_string()
            }
            _ => text,
        };
        if !self.visual_type(&text, window, cx)
            && let Some(editor) = self.active_editor().cloned()
        {
            editor.update(cx, |state, cx| state.insert(text, window, cx));
            self.visual_edited(cx);
        }
    }

    pub(crate) fn visual_cut(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.visual_view(cx) else {
            return;
        };
        if let Some(text) = view.read(cx).text_to_copy()
            && self.visual_delete_selection(window, cx)
        {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    /// False if nothing is selected.
    fn visual_delete_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(visual) = self.visual(cx).filter(|l| l.selection.is_some()) else {
            return false;
        };
        if let Some(tx) = visual.replace_selection("") {
            self.visual_apply(&visual, &tx, window, cx);
        }
        true
    }

    /// `Backspace`, or `Delete` if `forward`; `word`: with Ctrl.
    pub(crate) fn visual_delete(
        &mut self,
        forward: bool,
        word: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.visual_delete_selection(window, cx) {
            return;
        }
        let Some(visual) = self.visual(cx) else {
            return;
        };
        let place = (visual.pos, visual.cursor);
        let how = (forward, word);
        let edit = visual.parsed.delete_drawn(
            place,
            visual.undrawn,
            forward,
            word,
            &visual.source,
            |_| true,
        );
        let range = match edit {
            // Only the cursor moves.
            DrawnEdit::Replace(range, text) if range.is_empty() && text.is_empty() => {
                self.move_cursor(range.start, cx);
                return self.visual_edited(cx);
            }
            DrawnEdit::Replace(range, text) => {
                return self.apply_delete(&visual, (range, text), None, how, window, cx);
            }
            DrawnEdit::ReplaceAndCut(range, text, cut) => {
                return self.apply_delete(&visual, (range, text), Some(cut), how, window, cx);
            }
            // A space or a line break.
            DrawnEdit::AsSource if forward => {
                visual.cursor..(visual.cursor + 1).min(visual.source.0.len())
            }
            DrawnEdit::AsSource => visual.cursor.saturating_sub(1)..visual.cursor,
            DrawnEdit::Nothing | DrawnEdit::RowDown => return,
        };
        if !range.is_empty() {
            self.apply_delete(&visual, (range, String::new()), None, how, window, cx);
        }
    }

    pub(crate) fn visual_enter(
        &mut self,
        shift: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(visual) = self.visual(cx).filter(|l| l.selection.is_some()) {
            // One undo step for both edits, each of which ends a group.
            const GROUPS: usize = 3;
            self.end_deletes(cx);
            let editor = visual.editor;
            editor.update(cx, |state, _| {
                (0..GROUPS).for_each(|_| state.begin_undo_group())
            });
            self.visual_delete_selection(window, cx);
            // Once the parse has followed.
            let this = cx.entity();
            window.defer(cx, move |window, cx| {
                this.update(cx, |this, cx| this.visual_enter(shift, window, cx));
                editor.update(cx, |state, _| {
                    (0..GROUPS).for_each(|_| state.end_undo_group())
                });
            });
            return;
        }
        self.drop_editor_selection(cx);
        let Some(visual) = self.visual(cx) else {
            return;
        };
        let place = (visual.pos, visual.cursor);
        let edit = visual
            .parsed
            .enter_drawn(place, visual.undrawn, shift, &visual.source);
        let tx = match edit {
            DrawnEdit::RowDown => {
                let down = Box::new(markdown_view::actions::MoveDown);
                return window.dispatch_action(down, cx);
            }
            DrawnEdit::Nothing => return,
            DrawnEdit::Replace(range, text) => {
                let at = range.start + text.len();
                Transaction::new(vec![Edit::new(range, text)]).with_selection(at..at)
            }
            DrawnEdit::ReplaceAndCut(range, text, cut) => {
                let at = range.start + text.len();
                let edits = vec![Edit::new(range, text), Edit::new(cut, "")];
                Transaction::new(edits).with_selection(at..at)
            }
            DrawnEdit::AsSource => {
                if !shift && self.continue_list(window, cx) {
                    return;
                }
                // Code: the next line starts the same.
                let rope = &visual.source.0;
                let start = rope.line_start_offset(rope.offset_to_point(visual.cursor).row);
                let line = rope.slice(start..visual.cursor).to_string();
                let text = line.trim_start_matches([' ', '\t', '>']);
                let new = format!("\n{}", &line[..line.len() - text.len()]);
                let at = new.len();
                insert(visual.cursor, new, at)
            }
        };
        self.visual_apply(&visual, &tx, window, cx);
    }

    /// `Tab`, or `Shift+Tab` if `back`: the next cell, the list item's
    /// level; in code, spaces.
    pub(crate) fn visual_tab(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.visual_view(cx).is_none() || self.tab(back, window, cx) || back {
            return;
        }
        let in_code = self.visual(cx).is_some_and(|visual| {
            let block = visual.parsed.block(visual.pos.block);
            block
                .is_some_and(|b| matches!(b.kind, mdi_markdown::model::BlockKind::CodeBlock { .. }))
        });
        if in_code {
            self.visual_paste(CODE_INDENT, window, cx);
        }
    }

    /// Undo (redo if not `undo`). Only the editor's element listens to the
    /// actions that do it: it is laid out, unseen, for a frame
    /// (`views/visual.rs`), as large as in Source so that it wraps no line
    /// again.
    pub(crate) fn visual_replay(&mut self, undo: bool, cx: &mut Context<Self>) {
        if self.visual_view(cx).is_some()
            && let Some(editor) = self.active_editor()
        {
            self.replays.push((editor.entity_id(), undo));
            cx.notify();
        }
    }

    /// What was asked is not done; a save that waited for it is.
    pub(crate) fn drop_replays(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.replays.clear();
        if let Some(editor) = self.save_after.take()
            && let Some(ix) = self.tab_with(editor)
        {
            let _ = self.save_tab(ix, window, cx);
        }
    }

    pub(crate) fn has_replays(&self) -> bool {
        !self.replays.is_empty()
    }

    /// The editor is in the frame drawn: undo and redo what was asked.
    pub(crate) fn run_replays(this: &Entity<Self>, window: &mut Window, cx: &mut App) {
        let (replays, editor) = this.update(cx, |this, cx| {
            this.end_deletes(cx);
            (
                std::mem::take(&mut this.replays),
                this.active_editor().cloned(),
            )
        });
        let Some(editor) = editor.filter(|_| !replays.is_empty()) else {
            return;
        };
        let focus = editor.read(cx).focus_handle(cx);
        // Another tab may have come before the frame.
        let replays = replays.into_iter().filter(|r| r.0 == editor.entity_id());
        for (_, undo) in replays {
            match undo {
                true => focus.dispatch_action(&Undo, window, cx),
                false => focus.dispatch_action(&Redo, window, cx),
            }
        }
        this.update(cx, |this, cx| {
            this.visual_edited(cx);
            if this.save_after.take() == Some(editor.entity_id()) {
                this.save_active(window, cx);
            }
        });
    }
}

/// Gives the text typed in Visual mode, input methods included, to the editor.
pub struct VisualInput {
    main: Entity<MainArea>,
    view: Entity<MarkdownView>,
    editor: Entity<EditorState>,
    inner: ElementInputHandler<EditorState>,
}

impl VisualInput {
    /// Whether a text is being composed already.
    fn composing(&self, cx: &App) -> bool {
        self.editor.read(cx).is_composing()
    }

    fn edited(&self, cx: &mut App) {
        self.main.update(cx, |main, cx| main.visual_edited(cx));
    }

    /// Not once the tab is locked, or another one or mode shown: this is of
    /// the last frame.
    fn takes_text(&self, cx: &App) -> bool {
        let main = self.main.read(cx);
        main.visual_view(cx).is_some() && main.active_editor() == Some(&self.editor)
    }
}

impl InputHandler for VisualInput {
    fn selected_text_range(
        &mut self,
        ignore_disabled_input: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<UTF16Selection> {
        self.inner
            .selected_text_range(ignore_disabled_input, window, cx)
    }

    fn marked_text_range(&mut self, window: &mut Window, cx: &mut App) -> Option<Range<usize>> {
        self.inner.marked_text_range(window, cx)
    }

    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<String> {
        self.inner.text_for_range(range, adjusted, window, cx)
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut App,
    ) {
        if !self.takes_text(cx) {
            return;
        }
        let plain = range.is_none() && !text.is_empty() && !self.composing(cx);
        let main = self.main.clone();
        main.update(cx, |main, cx| main.end_deletes(cx));
        if plain && main.update(cx, |main, cx| main.visual_type(text, window, cx)) {
            return;
        }
        self.inner.replace_text_in_range(range, text, window, cx);
        self.edited(cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if !self.takes_text(cx) {
            return;
        }
        self.main.update(cx, |main, cx| main.end_deletes(cx));
        if range.is_none() && !text.is_empty() && !self.composing(cx) {
            // Room for it first.
            self.main.update(cx, |main, cx| {
                main.visual_delete_selection(window, cx) || main.visual_type("", window, cx)
            });
        }
        self.inner
            .replace_and_mark_text_in_range(range, text, selected, window, cx);
        self.main.update(cx, |main, cx| {
            if let Some(ix) = main.tab_of(&self.editor) {
                main.follow_composed(ix, cx);
            }
        });
        let marked = self.inner.marked_text_range(window, cx).map(|r| {
            let text = self.editor.read(cx).text();
            text.offset_utf16_to_offset(r.start)..text.offset_utf16_to_offset(r.end)
        });
        self.view
            .update(cx, |view, cx| view.set_composed(marked, cx));
        self.edited(cx);
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut App) {
        self.inner.unmark_text(window, cx);
        self.view.update(cx, |view, cx| view.set_composed(None, cx));
    }

    fn paste(&mut self, item: ClipboardItem, window: &mut Window, cx: &mut App) {
        if let Some(text) = item.text() {
            self.main
                .update(cx, |main, cx| main.visual_paste(&text, window, cx));
        }
    }

    /// The cursor's: what is composed is next to it.
    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        _: &mut Window,
        cx: &mut App,
    ) -> Option<Bounds<Pixels>> {
        self.view.read(cx).cursor_bounds()
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut App,
    ) -> Option<usize> {
        None
    }
}
