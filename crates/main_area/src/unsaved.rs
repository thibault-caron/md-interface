//! Closing tabs and saving: the unsaved-changes prompt, `Ctrl+S`.

use futures::{FutureExt as _, future::Shared};

use super::*;

/// A save going on: resolves to whether it worked. Shared, so that the next
/// save, a close and a quit can all wait for it.
pub(crate) type Save = Shared<Task<bool>>;

/// Buttons of the unsaved-changes prompt, by index.
const PROMPT_SAVE: usize = 0;
const PROMPT_DISCARD: usize = 1;
const UNSAVED_DETAIL: &str = "Your changes will be lost if you don't save them.";
/// How long "Saved" stays visible after `Ctrl+S`.
const SAVED_FLASH: Duration = Duration::from_millis(1500);

impl MainArea {
    /// Closes the active tab, once its saves are done, asking first if it
    /// has unsaved changes.
    pub fn close_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(self.active) else {
            return self.close_loading(window, cx);
        };
        if !tab.document.dirty && !tab.document.is_saving() {
            self.close_tab(self.active, window, cx);
            return;
        }
        let editor = tab.document.editor.clone();
        let settled = self.settle(Some(editor.clone()), window, cx);
        cx.spawn_in(window, async move |this, cx| {
            if !settled.await {
                return;
            }
            this.update_in(cx, |this, window, cx| {
                // Find the tab again: others may have been closed meanwhile.
                if let Some(ix) = this.tab_of(&editor) {
                    this.close_tab(ix, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn close_tab(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if ix >= self.tabs.len() {
            return;
        }
        self.tabs.remove(ix);
        self.saved_flash = None;
        if ix < self.active {
            self.active -= 1;
        }
        self.active = self.active.min(self.tab_count().saturating_sub(1));
        self.focus_active(window, cx);
        self.emit_outline(cx);
        cx.notify();
    }

    /// Before quitting: resolves to `true` if it's fine to go on, after the
    /// saves going on and asking to save the unsaved files, if any. Saving
    /// them all, or choosing "Don't Save", gives `true`; "Cancel" or a failed
    /// save gives `false`.
    pub fn confirm_unsaved(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Task<bool> {
        self.settle(None, window, cx)
    }

    /// [`Self::confirm_unsaved`] for the tab of `only`, or for all.
    fn settle(
        &mut self,
        only: Option<Entity<EditorState>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        cx.spawn_in(window, async move |this, cx| {
            let mut discard = false;
            // Again after each save: the user may have typed meanwhile.
            loop {
                while let Ok(Some(save)) =
                    this.read_with(cx, |this, _| this.save_going_on(only.as_ref()))
                {
                    save.await;
                }
                if discard {
                    return true;
                }
                let Ok(names) = this.read_with(cx, |this, _| {
                    let dirty = this.dirty_tabs(only.as_ref());
                    dirty.map(|t| t.document.file_name()).collect::<Vec<_>>()
                }) else {
                    return false;
                };
                if names.is_empty() {
                    return true;
                }
                let answer = this.update_in(cx, |this, window, cx| {
                    this.ask_about_files(&names, window, cx)
                });
                let Ok(Some(answer)) = answer else {
                    return false;
                };
                match answer.await {
                    Some(PROMPT_SAVE) => {}
                    Some(PROMPT_DISCARD) => {
                        discard = true;
                        continue;
                    }
                    _ => return false,
                }
                let Ok(editors) = this.read_with(cx, |this, _| {
                    let dirty = this.dirty_tabs(only.as_ref());
                    dirty.map(|t| t.document.editor.clone()).collect::<Vec<_>>()
                }) else {
                    return false;
                };
                for editor in editors {
                    let save = this.update(cx, |this, cx| {
                        let ix = this.tab_of(&editor)?;
                        this.save_tab(ix, cx)
                    });
                    if let Ok(Some(save)) = save
                        && !save.await
                    {
                        return false;
                    }
                }
            }
        })
    }

    /// The tab of `only`, or all of them.
    fn tabs_among<'a>(
        &'a self,
        only: Option<&'a Entity<EditorState>>,
    ) -> impl Iterator<Item = &'a TabItem> {
        self.tabs
            .iter()
            .filter(move |t| only.is_none_or(|editor| t.document.editor == *editor))
    }

    fn dirty_tabs<'a>(
        &'a self,
        only: Option<&'a Entity<EditorState>>,
    ) -> impl Iterator<Item = &'a TabItem> {
        self.tabs_among(only).filter(|t| t.document.dirty)
    }

    fn save_going_on(&self, only: Option<&Entity<EditorState>>) -> Option<Save> {
        self.tabs_among(only)
            .find(|t| t.document.is_saving())
            .and_then(|t| t.save.clone())
    }

    /// Asks whether to save the files `names` (not empty).
    fn ask_about_files(
        &mut self,
        names: &[String],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Task<Option<usize>>> {
        if let [one] = names {
            let message = format!("Save changes to {one}?");
            return self.ask_to_save(&message, UNSAVED_DETAIL, "Save", window, cx);
        }
        let message = format!("Save changes to {} files?", names.len());
        let detail = format!("{}\n\n{UNSAVED_DETAIL}", names.join("\n"));
        self.ask_to_save(&message, &detail, "Save All", window, cx)
    }

    /// Asks Save (`save` label) / Don't Save / Cancel; resolves to the
    /// button's index. `None` if a prompt is already open.
    pub(crate) fn ask_to_save(
        &mut self,
        message: &str,
        detail: &str,
        save: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Task<Option<usize>>> {
        if self.prompting {
            return None;
        }
        self.prompting = true;
        let answer = window.prompt(
            PromptLevel::Warning,
            message,
            Some(detail),
            &[save, "Don't Save", "Cancel"],
            cx,
        );
        Some(cx.spawn(async move |this, cx| {
            let answer = answer.await.ok();
            this.update(cx, |this, _| this.prompting = false).ok();
            answer
        }))
    }

    /// `Ctrl+S`: saves the active tab, first fixing its lint problems with
    /// `"lint": { "fix_on_save": true }`.
    pub fn save_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        if self.has_replays() {
            self.save_after = Some(tab.document.editor.entity_id());
            return;
        }
        if crate::lint::fixes_on_save(tab, cx) && !tab.is_locked() {
            self.fix_and_save(window, cx);
        } else {
            self.save_and_flash(self.active, cx);
        }
    }

    /// Saves tab `ix`, then shows "Saved" for a moment if it is still the
    /// active one and was not edited meanwhile.
    pub(crate) fn save_and_flash(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.saved_flash = None;
        let Some(save) = self.save_tab(ix, cx) else {
            return;
        };
        let editor = self.tabs[ix].document.editor.clone();
        cx.spawn(async move |this, cx| {
            if !save.await {
                return;
            }
            this.update(cx, |this, cx| {
                let active = this.tabs.get(this.active);
                if active.is_some_and(|t| t.document.editor == editor && !t.document.dirty) {
                    this.flash_saved(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn flash_saved(&mut self, cx: &mut Context<Self>) {
        self.saved_flash = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVED_FLASH).await;
            this.update(cx, |this, cx| {
                this.saved_flash = None;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// Saves the text tab `ix` has now, in the background, after its saves
    /// already going on. On failure shows the error. `None` without such a
    /// tab. The tab keeps the save alive: close it only once it is done.
    pub(crate) fn save_tab(&mut self, ix: usize, cx: &mut Context<Self>) -> Option<Save> {
        let tab = self.tabs.get_mut(ix)?;
        let job = tab.document.start_save(cx);
        let editor = tab.document.editor.clone();
        let before = tab.save.take();
        let save = cx
            .spawn(async move |this, cx| {
                if let Some(before) = before {
                    before.await;
                }
                let result = cx.background_spawn(async move { job.write() }).await;
                let written = result.is_ok();
                this.update(cx, |this, cx| {
                    let Some(ix) = this.tab_of(&editor) else {
                        return;
                    };
                    let document = &mut this.tabs[ix].document;
                    document.finish_save(written, cx);
                    if let Err(err) = result {
                        let path = document.path.display();
                        this.error = Some(format!("Save failed: {path}: {err}").into());
                    }
                    cx.notify();
                })
                .ok();
                written
            })
            .shared();
        tab.save = Some(save.clone());
        self.error = None;
        cx.notify();
        Some(save)
    }
}
