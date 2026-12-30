//! The tabs a session keeps, and putting them back.

use mdi_core::TabState;

use super::{opening::Place, *};

impl MainArea {
    /// The tabs in order, and which one is active.
    pub fn session(&self, cx: &App) -> (Vec<TabState>, usize) {
        let tabs = self.tabs.iter().enumerate();
        let mut all: Vec<_> = tabs.map(|(ix, t)| (t.id, ix, tab_state(t, cx))).collect();
        let loading = self.loading.iter().enumerate();
        all.extend(loading.map(|(l, t)| (t.id, self.tabs.len() + l, t.state())));
        // Those being read take their place between the others.
        all.sort_by_key(|(id, ..)| *id);
        let active = all.iter().position(|(_, ix, _)| *ix == self.active);
        let tabs = all.into_iter().map(|(.., state)| state).collect();
        (tabs, active.unwrap_or(0))
    }

    /// Opens the tabs of a session, in a window with none.
    pub fn restore(
        &mut self,
        tabs: Vec<TabState>,
        active: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if tabs.is_empty() {
            return;
        }
        let active = active.min(tabs.len() - 1);
        let first = self.loads;
        self.loads += tabs.len();
        let tabs = tabs.into_iter().enumerate();
        let mut tabs: Vec<_> = tabs.map(|(n, tab)| (first + n, tab)).collect();
        // The one shown is read first.
        tabs.swap(0, active);
        for (id, tab) in tabs {
            let path = tab.path.clone();
            let place = Some(Place::Restored(tab));
            let loading = self.load(id, path, place, None, window, cx);
            self.loading.push(loading);
        }
        self.loading.sort_by_key(|l| l.id);
        self.active = self.tabs.len() + active;
        self.active_changed(true, window, cx);
    }

    /// The first time the active tab of a session is shown: goes to its
    /// place.
    pub(crate) fn go_to_restored(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let Some(state) = tab.restored.take() else {
            return;
        };
        let editor = tab.document.editor.clone();
        let text = editor.read(cx).text().clone();
        let place = |offset: usize| text.floor_char_boundary(offset.min(text.len()));
        let selection = place(state.selection.start)..place(state.selection.end);
        editor.update(cx, |state, cx| state.set_selected_range(selection, cx));
        let top = state.top.min(text.lines_len().saturating_sub(1));
        if tab.mode == ViewMode::Visual {
            let start = text.line_start_offset(top);
            let view = self.tab_view(self.active, window, cx);
            view.update(cx, |view, _| view.follow(start, false));
        } else {
            tab.source_row = Some(top);
        }
    }
}

pub(crate) fn tab_state(tab: &TabItem, cx: &App) -> TabState {
    // Never shown: as it was.
    let restored = tab.restored.as_ref();
    let (selection, top) = match restored {
        Some(state) => (state.selection.clone(), state.top),
        None => {
            let selection = tab.document.editor.read(cx).selected_range();
            (selection, place::top_row(tab, cx).unwrap_or(0))
        }
    };
    TabState {
        path: tab.document.path.clone(),
        mode: Some(tab.mode),
        locked: tab.locked,
        selection,
        top,
    }
}
