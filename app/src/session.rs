//! Saves the window's session, its folder's tabs and docks: soon after the
//! tabs or docks change, and when quitting (the places in the files too).

use std::{path::PathBuf, time::Duration};

use gpui_kit::*;
use mdi_core::{Session, UiState};

use crate::workspace::Workspace;

/// Changes are saved together, this long after the first.
const SAVE_AFTER: Duration = Duration::from_secs(1);

pub(crate) struct Keeper {
    pub(crate) folder: PathBuf,
    /// As last saved.
    saved: Option<Session>,
    /// Dropping it cancels a save not started.
    save: Option<Task<()>>,
}

impl Keeper {
    pub fn new(folder: PathBuf, cx: &App) -> Self {
        let last = UiState::save_recent(&folder, true, cx);
        cx.background_spawn(async move { last() }).detach();
        Self {
            saved: Session::load(&folder, cx),
            folder,
            save: None,
        }
    }

    /// What to put back in the window.
    pub fn restored(&self) -> Option<Session> {
        self.saved.clone()
    }
}

impl Workspace {
    /// The tabs or docks may have changed.
    pub(crate) fn session_changed(&mut self, cx: &mut Context<Self>) {
        // Without it (tests), nothing is remembered.
        if self.keeper.save.is_some() || !cx.has_global::<UiState>() {
            return;
        }
        self.keeper.save = Some(cx.spawn(async move |this, cx| {
            // Until nothing changed during a save.
            loop {
                cx.background_executor().timer(SAVE_AFTER).await;
                let save = this.update(cx, |this, cx| {
                    let now = this.session(cx);
                    let saved = this.keeper.saved.as_ref();
                    if saved.is_some_and(|saved| saved.same_layout(&now)) {
                        // Last: this drops the task that runs this code.
                        this.keeper.save = None;
                        return None;
                    }
                    this.keeper.saved = Some(now.clone());
                    Some(now.save(&this.keeper.folder, cx))
                });
                let Ok(Some(save)) = save else {
                    return;
                };
                cx.background_spawn(async move { save() }).await;
            }
        }));
    }

    /// When quitting: at once, places in the files included.
    pub(crate) fn save_session(&mut self, cx: &App) {
        self.keeper.save = None;
        self.session(cx).save(&self.keeper.folder, cx)();
        // The last one closed, not opened, is the one to open again.
        UiState::save_recent(&self.keeper.folder, true, cx)();
    }

    fn session(&self, cx: &App) -> Session {
        let (tabs, active) = self.main.read(cx).session(cx);
        Session {
            tabs,
            active,
            docks: [&self.left, &self.right, &self.bottom].map(|dock| dock.read(cx).state(cx)),
        }
    }
}
