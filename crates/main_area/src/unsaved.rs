//! Closing tabs and saving: the unsaved-changes prompt, `Ctrl+S`.

use super::*;

/// Buttons of the unsaved-changes prompt, by index.
const PROMPT_SAVE: usize = 0;
const PROMPT_DISCARD: usize = 1;
const UNSAVED_DETAIL: &str = "Your changes will be lost if you don't save them.";
/// How long "Saved" stays visible after `Ctrl+S`.
const SAVED_FLASH: Duration = Duration::from_millis(1500);

impl MainArea {
    /// Closes the active tab, asking first if it has unsaved changes.
    pub fn close_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        if !tab.document.dirty {
            self.close_tab(self.active, window, cx);
            return;
        }
        let editor = tab.document.editor.clone();
        let message = format!("Save changes to {}?", tab.document.file_name());
        let Some(answer) = self.ask_to_save(&message, UNSAVED_DETAIL, "Save", window, cx) else {
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await;
            this.update_in(cx, |this, window, cx| {
                // Find the tab again: others may have been closed meanwhile.
                let Some(ix) = this.tab_of(&editor) else {
                    return;
                };
                match answer {
                    Some(PROMPT_SAVE) if this.save_tab(ix, cx) => this.close_tab(ix, window, cx),
                    Some(PROMPT_DISCARD) => this.close_tab(ix, window, cx),
                    _ => {}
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
        self.active = self.active.min(self.tabs.len().saturating_sub(1));
        self.focus_active(window, cx);
        self.emit_outline(cx);
        cx.notify();
    }

    /// Before quitting: resolves to `true` if it's fine to go on, after asking
    /// to save the unsaved files, if any. Saving them all, or choosing
    /// "Don't Save", gives `true`; "Cancel" or a failed save gives `false`.
    pub fn confirm_unsaved(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Task<bool> {
        let names: Vec<String> = self
            .tabs
            .iter()
            .filter(|t| t.document.dirty)
            .map(|t| t.document.file_name())
            .collect();
        if names.is_empty() {
            return Task::ready(true);
        }
        let (message, save) = match names.as_slice() {
            [one] => (format!("Save changes to {one}?"), "Save"),
            _ => (
                format!("Save changes to {} files?", names.len()),
                "Save All",
            ),
        };
        let detail = if names.len() > 1 {
            format!("{}\n\n{UNSAVED_DETAIL}", names.join("\n"))
        } else {
            UNSAVED_DETAIL.to_string()
        };
        let Some(answer) = self.ask_to_save(&message, &detail, save, window, cx) else {
            return Task::ready(false);
        };
        cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await;
            this.update_in(cx, |this, _, cx| match answer {
                Some(PROMPT_SAVE) => {
                    let dirty: Vec<usize> = (0..this.tabs.len())
                        .filter(|&ix| this.tabs[ix].document.dirty)
                        .collect();
                    dirty.into_iter().all(|ix| this.save_tab(ix, cx))
                }
                Some(PROMPT_DISCARD) => true,
                _ => false,
            })
            .unwrap_or(false)
        })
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

    /// Saves tab `ix` and shows "Saved" for a moment.
    pub(crate) fn save_and_flash(&mut self, ix: usize, cx: &mut Context<Self>) {
        if !self.save_tab(ix, cx) {
            self.saved_flash = None;
            return;
        }
        self.saved_flash = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVED_FLASH).await;
            this.update(cx, |this, cx| {
                this.saved_flash = None;
                cx.notify();
            })
            .ok();
        }));
    }

    /// Saves one tab; on failure shows the error and returns `false`.
    pub(crate) fn save_tab(&mut self, ix: usize, cx: &mut Context<Self>) -> bool {
        let Some(tab) = self.tabs.get_mut(ix) else {
            return false;
        };
        let result = tab.document.save(cx);
        self.error = result
            .as_ref()
            .err()
            .map(|err| format!("Save failed: {}: {err}", tab.document.path.display()).into());
        cx.notify();
        result.is_ok()
    }
}
