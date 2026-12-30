//! Folding headings and fenced code in Source. The editor folds; here: where,
//! from the tab's parse, the commands, and opening what is gone to.

use gpui_kit::component::input::{EditorState, FoldRange, Rope, RopeExt as _};
use mdi_markdown::Parsed;

use super::*;

/// Over this many ranges, they are listed once typing stops (~1 ms for each
/// thousand in a dev build).
const MANY: usize = 3000;
const PAUSE: Duration = Duration::from_millis(300);

/// The editor keeps the last line of a range in view: a section goes up to
/// the blank line before the next heading, or else that heading.
pub(crate) fn ranges(parsed: &Parsed, text: &Rope) -> Vec<FoldRange> {
    // A parse still behind the text: it comes later.
    if parsed.source_len() != text.len() {
        return Vec::new();
    }
    let row = |at: usize| text.offset_to_point(at).row;
    let folds = parsed.folds();
    let starts: Vec<_> = folds
        .iter()
        .map(|f| (f.range.start, row(f.range.start)))
        .collect();
    let folds = folds.iter().zip(&starts).filter_map(|(fold, &(_, start))| {
        let at = fold.range.end;
        // A section ends where another begins: looking up a row is what costs.
        let next = starts.binary_search_by_key(&at, |(at, _)| *at);
        let mut end = next.map_or_else(|_| row(at), |ix| starts[ix].1);
        let after_line = at > 0 && text.char_at(at - 1) == Some('\n');
        let cut = match fold.section {
            // The blank line, if there is one (without spaces in it).
            true => next.is_ok() && at > 1 && text.char_at(at - 2) == Some('\n'),
            // The end of its last line is the start of the next one.
            false => after_line,
        };
        if cut {
            end -= 1;
        }
        (end > start + 1).then(|| FoldRange::new(start, end))
    });
    folds.collect()
}

/// Opens what hides `offset`. Whether something did.
pub(crate) fn unfold(
    state: &mut EditorState,
    offset: usize,
    cx: &mut Context<EditorState>,
) -> bool {
    let position = state.text().offset_to_position(offset);
    state.unfold_at(position, cx)
}

impl MainArea {
    /// The parse of tab `ix` changed. Before the next frame: the editor
    /// forgot the ranges around the edit.
    pub(crate) fn update_folds(&mut self, ix: usize, edited: bool, cx: &mut Context<Self>) {
        let tab = &mut self.tabs[ix];
        tab.folding = None;
        if !tab.parse.is_current() {
            return;
        }
        if edited && tab.document.editor.read(cx).fold_candidates().len() > MANY {
            let editor = tab.document.editor.clone();
            tab.folding = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(PAUSE).await;
                this.update(cx, |this, cx| {
                    if let Some(ix) = this.tab_of(&editor) {
                        this.update_folds(ix, false, cx);
                    }
                })
                .ok();
            }));
            return;
        }
        let parse = tab.parse.clone();
        tab.document.editor.update(cx, |state, cx| {
            let folds = parse.read(|parsed| ranges(parsed, state.text()));
            state.apply_highlighter_fold_candidates(folds, cx);
        });
    }

    /// The cursor of `editor`, or the match its search is at, went somewhere:
    /// shows it if it is folded. Not when a section is folded around it.
    pub(crate) fn unfold_for_cursor(
        &mut self,
        editor: &Entity<EditorState>,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.tab_of(editor) else {
            return;
        };
        let tab = &mut self.tabs[ix];
        if tab.mode != ViewMode::Source {
            return;
        }
        let state = editor.read(cx);
        let session = state.search_session();
        let found = session.matcher.current().filter(|_| session.open);
        let found = found.and_then(|ix| Some(session.matcher.matched_ranges().get(ix)?.start));
        let at = (state.cursor(), found);
        let before = std::mem::replace(&mut tab.unfolded_for, at);
        if at.0 != before.0 {
            editor.update(cx, |state, cx| {
                let selection = state.selected_range();
                if unfold(state, at.0, cx) {
                    // Again: it scrolls to it.
                    let reversed = selection.start == at.0;
                    state.set_selected_range_with_direction(selection, reversed, cx);
                }
            });
        }
        if let Some(found) = found.filter(|_| found != before.1) {
            editor.update(cx, |state, cx| {
                if unfold(state, found, cx) {
                    let row = state.text().offset_to_point(found).row;
                    // Not under the search panel.
                    place::scroll_to_row(state, row.saturating_sub(5), cx);
                }
            });
        }
    }

    /// Folds the section or the code the cursor is in, or opens it.
    pub(crate) fn toggle_fold(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = self.shown_view() {
            return view.update(cx, |view, cx| view.toggle_fold(cx));
        }
        let Some(editor) = self.active_editor().cloned() else {
            return;
        };
        editor.update(cx, |state, cx| {
            let row = state.text().offset_to_point(state.cursor()).row;
            let is_folded = |state: &EditorState, start: usize| {
                let folded = state.display_map().folded_ranges();
                folded.iter().any(|fold| fold.start_line == start)
            };
            let around = state.fold_candidates().iter();
            let around = around.filter(|fold| (fold.start_line..fold.end_line).contains(&row));
            let Some(start) = around.map(|fold| fold.start_line).next_back() else {
                return;
            };
            let folds = !is_folded(state, start);
            state.set_folded(start, folds, cx);
            if folds && row != start {
                let end = state.text().line_end_offset(start);
                state.set_selected_range(end..end, cx);
            }
        });
    }

    /// Folds everything; not a heading that holds all the others, the title.
    pub(crate) fn fold_all(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = self.shown_view() {
            return view.update(cx, |view, cx| view.fold_all(false, cx));
        }
        let Some(editor) = self.active_editor().cloned() else {
            return;
        };
        editor.update(cx, |state, cx| {
            let mut titles = Vec::new();
            let mut end = 0;
            let mut last: Option<FoldRange> = None;
            for fold in state.fold_candidates() {
                if fold.start_line >= end {
                    last = Some(*fold);
                    end = fold.end_line;
                } else if let Some(outer) = last.take() {
                    titles.push(outer.start_line);
                }
            }
            state.fold_all(cx);
            if let [title] = titles[..] {
                state.set_folded(title, false, cx);
            }
            // The cursor may be hidden now: to the line that hides it.
            let row = state.text().offset_to_point(state.cursor()).row;
            let hides = |fold: &&FoldRange| fold.start_line < row && row < fold.end_line;
            let folded = state.display_map().folded_ranges();
            if let Some(start) = folded.iter().find(hides).map(|fold| fold.start_line) {
                let end = state.text().line_end_offset(start);
                state.set_selected_range(end..end, cx);
            }
        });
    }

    pub(crate) fn unfold_all(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = self.shown_view() {
            return view.update(cx, |view, cx| view.fold_all(true, cx));
        }
        if let Some(editor) = self.active_editor().cloned() {
            editor.update(cx, |state, cx| state.unfold_all(cx));
        }
    }
}
