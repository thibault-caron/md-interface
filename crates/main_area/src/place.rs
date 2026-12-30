//! Switching modes keeps the place in the file: leaving Source or Visual
//! puts the other at the same block. Nothing runs while scrolling.

use super::*;

impl MainArea {
    /// The active tab leaves its mode: its other view goes to the same place.
    pub(crate) fn carry_place(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        if tab.document.kind != FileKind::Markdown {
            return;
        }
        let editor = tab.document.editor.clone();
        let state = editor.read(cx);
        let text = state.text();
        // `None`: Source was never shown.
        let rows = state.visible_row_range();
        let start = rows.as_ref().map_or(0, |r| text.line_start_offset(r.start));
        match tab.mode {
            ViewMode::Source => {
                let Some(rows) = rows else { return };
                let at_end = rows.end >= text.lines_len();
                let view = self.tab_view(self.active, window, cx);
                view.update(cx, |view, _| view.follow(start, at_end));
            }
            ViewMode::Visual => {
                let Some(view) = &tab.view else { return };
                let place = view.entity.read(cx).place(start);
                let row = text.offset_to_point(place.unwrap_or(start)).row;
                // Checked even if it is there: a zoom moves the rows.
                self.tabs[self.active].source_row = Some(row);
                if place.is_some() {
                    editor.update(cx, |state, cx| scroll_to_row(state, row, cx));
                }
            }
        }
    }

    /// `editor` was laid out: scrolls again if the row asked for is not at
    /// the top: before its first layout, or after a zoom or a resize in the
    /// Visual.
    pub(crate) fn check_place(this: &WeakEntity<Self>, editor: &Entity<EditorState>, cx: &mut App) {
        let asked = |t: &&TabItem| t.source_row.is_some() && t.document.editor == *editor;
        if !this
            .upgrade()
            .is_some_and(|main| main.read(cx).tabs.iter().any(|t| asked(&t)))
        {
            return;
        }
        let (this, editor) = (this.clone(), editor.clone());
        cx.defer(move |cx| {
            this.update(cx, |this, cx| {
                let mut tabs = this.tabs.iter_mut();
                let row = tabs
                    .find(|t| t.document.editor == editor)
                    .and_then(|t| t.source_row.take());
                if let Some(row) = row {
                    editor.update(cx, |state, cx| {
                        if state.visible_row_range().is_some_and(|r| r.start != row) {
                            scroll_to_row(state, row, cx);
                        }
                    });
                }
            })
            .ok();
        });
    }
}

/// The line at the top of the tab's view. `None`: never laid out.
pub(crate) fn top_row(tab: &TabItem, cx: &App) -> Option<usize> {
    let state = tab.document.editor.read(cx);
    // What Source still has to go to, if it has.
    let source = tab
        .source_row
        .or(state.visible_row_range().map(|r| r.start));
    if tab.mode == ViewMode::Source {
        return source;
    }
    let text = state.text();
    let start = source.map_or(0, |row| text.line_start_offset(row));
    let place = tab.view.as_ref()?.entity.read(cx).place(start);
    Some(text.offset_to_point(place.unwrap_or(start)).row)
}

/// Puts line `row` at the top, the cursor left where it is. Nothing before
/// the first layout. Opens what hides it.
pub(crate) fn scroll_to_row(state: &mut EditorState, row: usize, cx: &mut Context<EditorState>) {
    let start = state.text().line_start_offset(row);
    folding::unfold(state, start, cx);
    if let Some(height) = state.line_height() {
        let row = state.display_map().buffer_line_to_display_row(row);
        // A little further: rounding must not show the row before.
        let y = (row as f64 + 0.01) * f64::from(height.as_f32());
        // Now, not `set_scroll_y_f64`, which waits for the next frame: that
        // one first wraps more of the lines above, whose heights were only
        // estimated, and `y` would be another line. Done now, the editor
        // keeps this line at the top while it wraps.
        state.scroll_by_y_f64(-y - state.scroll_y_f64(), cx);
    }
}
