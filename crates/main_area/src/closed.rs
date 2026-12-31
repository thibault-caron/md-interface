//! Reopening the tabs closed, the last one first.

use mdi_core::TabState;

use super::{
    opening::{Place, Shown},
    *,
};

/// A tab closed, as it was. Its text is read again from the disk: what was
/// not saved, and its undo, are gone.
pub(crate) struct Closed {
    /// No other tab gets it: reopened, the tab goes back to its place.
    id: usize,
    state: TabState,
}

impl MainArea {
    pub(crate) fn remember_closed(&mut self, id: usize, state: TabState) {
        self.closed.push(Closed { id, state });
    }

    /// Opens the last tab closed, as it was. Those whose file was opened again
    /// since are passed over, and forgotten.
    pub fn reopen_closed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        while let Some(Closed { id, state }) = self.closed.pop() {
            if self.is_open(&state.path) {
                continue;
            }
            self.leave_guest(window, cx);
            self.error = None;
            let (path, from) = (state.path.clone(), self.shown());
            let loading = self.load(id, path, Some(Place::Reopened(state)), from, window, cx);
            let at = self.loading.partition_point(|l| l.id < id);
            self.loading.insert(at, loading);
            self.show(Some(Shown::Loading(id)));
            self.active_changed(true, window, cx);
            return;
        }
    }

    /// The active tab closed and opened: its file is of another kind now.
    pub(crate) fn open_active_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let closed = self.closed.len();
        self.close_active(window, cx);
        if self.closed.len() > closed
            && let Some(tab) = self.closed.last_mut()
        {
            // The one for this kind.
            tab.state.mode = None;
            self.reopen_closed(window, cx);
        }
    }

    /// Files closed have other paths now, those `moved` tells.
    pub(crate) fn closed_moved(
        &mut self,
        moved: impl Fn(&std::path::Path) -> Option<std::path::PathBuf>,
    ) {
        for closed in &mut self.closed {
            if let Some(path) = moved(&closed.state.path) {
                closed.state.path = path;
            }
        }
    }

    pub(crate) fn has_closed(&self) -> bool {
        self.closed.iter().any(|c| !self.is_open(&c.state.path))
    }
}
