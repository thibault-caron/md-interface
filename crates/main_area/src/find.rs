//! Find and replace in the active file: the editor's own panel and search,
//! in Visual too, where the panel is shown above the page and the matches
//! are marked in it. They are those of the source.

use gpui_kit::component::input::Editor;
use mdi_markdown::Side;
use mdi_markdown_view::Found;

use super::*;

/// The panel's height: its fields, in one row or two. Below it in the same
/// element is the text, which must not show.
const HEIGHT: f32 = 41.;
const HEIGHT_REPLACE: f32 = 69.;

/// What was last marked in a view.
#[derive(PartialEq)]
pub(crate) struct Marked {
    editor: EntityId,
    version: u64,
    query: String,
    ranges: Rc<Vec<Range<usize>>>,
    current: Option<usize>,
}

impl MainArea {
    /// Opens the panel, or gives it the keyboard.
    pub fn find(&mut self, replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.tabs.get(self.active).filter(|_| self.guest.is_none());
        let Some(tab) = shown else {
            return;
        };
        let editor = tab.document.editor.clone();
        if tab.mode == ViewMode::Visual {
            self.end_deletes(cx);
            self.place_to_editor(cx);
        }
        let locked = self.tabs[self.active].is_locked();
        editor.update(cx, |state, cx| {
            state.set_readonly(locked, cx);
            state.open_search(replace, cx);
        });
        window.refresh();
        cx.notify();
    }

    /// The search begins with what is selected in the view, or from the top
    /// of the screen if no cursor is shown.
    fn place_to_editor(&self, cx: &mut Context<Self>) {
        let tab = &self.tabs[self.active];
        let Some(view) = tab.view.as_ref().map(|view| view.entity.clone()) else {
            return;
        };
        let selected = view.update(cx, |view, _| view.selection());
        let parsed = view.update(cx, |view, _| view.drawn());
        let selected = selected
            .filter(|_| tab.parse.is_current())
            .and_then(|(a, b)| {
                let start = parsed.source_of(a, Side::After)?;
                Some(start..parsed.source_of(b, Side::Before)?.max(start))
            });
        let top = tab.is_locked().then(|| view.read(cx).current_offset());
        let editor = tab.document.editor.clone();
        editor.update(cx, |state, cx| {
            let cursor = top.flatten().unwrap_or(state.cursor());
            let len = state.text().len();
            let range = selected.unwrap_or(cursor..cursor);
            state.set_selected_range(range.start.min(len)..range.end.min(len), cx);
        });
    }

    /// Marks the matches in the view, and scrolls to the current one when it
    /// is another one; not while the user types in the page.
    pub(crate) fn update_found(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((tab, view)) = self.tabs.get(self.active).zip(self.shown_view()) else {
            return;
        };
        let editor = tab.document.editor.clone();
        let state = editor.read(cx);
        let session = state.search_session();
        if !session.open {
            if self.marked.take().is_some() {
                let focus = state.focus_handle(cx);
                view.update(cx, |view, cx| view.set_found(None, cx));
                editor.update(cx, |state, cx| state.set_readonly(false, cx));
                // The panel gave the keyboard to the editor, not shown.
                if focus.is_focused(window) {
                    window.focus(&view.focus_handle(cx), cx);
                }
            }
            return;
        }
        if state.is_composing() {
            // The kit searches again at the end only.
            if self.marked.is_some() {
                view.update(cx, |view, cx| view.set_found(None, cx));
            }
            return;
        }
        if !tab.parse.is_current() {
            return; // The matches are of a newer text.
        }
        let marked = Marked {
            editor: editor.entity_id(),
            version: tab.parse.version(),
            query: session.query.clone(),
            ranges: session.matcher.matched_ranges(),
            current: session.matcher.current(),
        };
        if self.marked.as_ref() == Some(&marked) {
            return;
        }
        let at = |marked: &Marked| marked.current.map(|ix| marked.ranges[ix].start);
        let to = at(&marked);
        let before = self.marked.as_ref().filter(|m| m.editor == marked.editor);
        let same = before.is_some_and(|m| at(m) == to && m.query == marked.query);
        let typing = view.focus_handle(cx).is_focused(window);
        let found = Found {
            ranges: marked.ranges.clone(),
            current: marked.current,
            version: marked.version,
        };
        view.update(cx, |view, cx| {
            view.set_found(Some(found), cx);
            if let Some(to) = to.filter(|_| !same && !typing) {
                view.reveal_offset(to, cx);
            }
        });
        self.marked = Some(marked);
    }
}

/// The panel alone, for Visual, if it is open.
pub(crate) fn panel(tab: &TabItem, cx: &App) -> Option<Div> {
    let session = tab.document.editor.read(cx).search_session();
    if !session.open {
        return None;
    }
    let replaces = session.replace_mode && !tab.is_locked();
    let height = if replaces { HEIGHT_REPLACE } else { HEIGHT };
    // It grows with the interface's text, as the panel does.
    let height = rems(height / 16.);
    let editor = Editor::new(&tab.document.editor)
        .appearance(false)
        // Locked: only to find.
        .readonly(tab.is_locked())
        .h(height);
    Some(
        div()
            .flex_shrink_0()
            .h(height)
            .overflow_hidden()
            .child(editor),
    )
}
