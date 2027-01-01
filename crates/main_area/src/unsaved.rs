//! Closing tabs and saving: the unsaved-changes prompt, `Ctrl+S`.

use futures::{FutureExt as _, future::Shared};

use mdi_core::{SaveJob, Stamp};

use super::{disk::Notice, opening::Shown, *};

/// A save going on: resolves to whether it worked. Shared, so that the next
/// save, a close and a quit can all wait for it.
pub(crate) type Save = Shared<Task<bool>>;

/// Buttons of the unsaved-changes prompt, by index.
const PROMPT_SAVE: usize = 0;
const PROMPT_DISCARD: usize = 1;
const UNSAVED_DETAIL: &str = "Your changes will be lost if you don't save them.";
/// Button of the prompt about a file changed by another program.
const PROMPT_OVERWRITE: usize = 0;
const CHANGED_DETAIL: &str = "What it holds now will be lost if you overwrite it.";
/// A file gone while it is saved may have been renamed: its tab knows by then.
const MOVED: Duration = Duration::from_millis(100);
/// How long "Saved" stays visible after `Ctrl+S`.
const SAVED_FLASH: Duration = Duration::from_millis(1500);

impl MainArea {
    /// Closes the active tab, or the guest shown over it.
    pub fn close_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.leave_guest(window, cx) {
            return;
        }
        if let Some(shown) = self.shown() {
            self.close(shown, window, cx);
        }
    }

    /// Closes a tab, active or not, once its saves are done, asking first if
    /// it has unsaved changes or its file was deleted.
    pub(crate) fn close(&mut self, which: Shown, window: &mut Window, cx: &mut Context<Self>) {
        let ix = match which {
            Shown::Tab(editor) => self.tab_with(editor),
            Shown::Loading(id) => return self.close_loading(id, window, cx),
        };
        let Some(ix) = ix else {
            return;
        };
        let typed = self.add_typed(ix, window, cx);
        let tab = &self.tabs[ix];
        if !typed && !tab.is_unsaved() && !tab.document.is_saving() {
            return self.close_tabs(&[which], window, cx);
        }
        let editor = tab.document.editor.clone();
        self.settle(Some(vec![editor]), window, cx, move |this, window, cx| {
            this.close_tabs(&[which], window, cx)
        });
    }

    /// Every tab, in the bar's order; not the guest's.
    pub(crate) fn all_tabs(&self) -> Vec<Shown> {
        let tabs = self.tabs.iter();
        let tabs = tabs.map(|tab| Shown::Tab(tab.document.editor.entity_id()));
        let loading = self.loading.iter().map(|l| Shown::Loading(l.id));
        tabs.chain(loading).collect()
    }

    /// Closes these tabs, asking once for all those not saved: "Cancel"
    /// closes none.
    pub(crate) fn close_all(
        &mut self,
        which: &[Shown],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let which = which.to_vec();
        let editors = self.tabs.iter().map(|tab| &tab.document.editor);
        let editors = editors.filter(|editor| which.contains(&Shown::Tab(editor.entity_id())));
        let editors = editors.cloned().collect();
        self.settle(Some(editors), window, cx, move |this, window, cx| {
            for one in &which {
                if let Shown::Loading(id) = one {
                    this.close_loading(*id, window, cx);
                }
            }
            this.close_tabs(&which, window, cx);
        });
    }

    /// Those still there: some may have been closed meanwhile.
    fn close_tabs(&mut self, which: &[Shown], window: &mut Window, cx: &mut Context<Self>) {
        // The user may be in a panel by the time a save ends.
        let has_keyboard = self.has_keyboard(window, cx);
        let closes = |tab: &TabItem| which.contains(&Shown::Tab(tab.document.editor.entity_id()));
        let before = self.tabs.iter().take(self.active);
        let before = before.filter(|tab| closes(tab)).count();
        let (closed, kept) = std::mem::take(&mut self.tabs).into_iter().partition(closes);
        self.tabs = kept;
        let closed: Vec<TabItem> = closed;
        if closed.is_empty() {
            return;
        }
        for tab in &closed {
            self.remember_closed(tab.id, session::tab_state(tab, cx));
        }
        self.watch_folders(cx);
        self.active = (self.active - before).min(self.tab_count().saturating_sub(1));
        self.active_changed(has_keyboard, window, cx);
    }

    /// Whether a file has changes not saved, or was deleted.
    pub fn has_unsaved(&self) -> bool {
        self.tabs.iter().any(TabItem::is_unsaved)
    }

    /// Leaving waits for these files too.
    pub fn wait_for(&mut self, writing: Writing) {
        self.writing.retain(|Writing(other)| other.peek().is_none());
        self.writing.push(writing);
        self.settled = false;
    }

    /// Runs `then` after the saves going on and asking to save the unsaved
    /// files, if any. Not after "Cancel" or a failed save.
    pub fn before_leaving(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        self.settle(None, window, cx, then);
    }

    /// Runs `then` once the tabs of `only`, or all, have nothing left to save:
    /// saved, or given up by the user. Not if they cancel or a save fails.
    fn settle(
        &mut self,
        only: Option<Vec<Entity<EditorState>>>,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        for ix in 0..self.tabs.len() {
            let editor = &self.tabs[ix].document.editor;
            if only.as_ref().is_none_or(|only| only.contains(editor)) {
                self.add_typed(ix, window, cx);
            }
        }
        cx.spawn_in(window, async move |this, cx| {
            let mut then = Some(then);
            // The editors whose changes the user gave up.
            let mut discarded = Vec::new();
            // Again after each answer: the user may have typed meanwhile, in
            // other tabs too.
            loop {
                while let Ok(Some(save)) =
                    this.read_with(cx, |this, _| this.save_going_on(only.as_deref()))
                {
                    save.await;
                }
                // Not to close some tabs.
                if only.is_none()
                    && let Ok(Some(Writing(writing))) = this.read_with(cx, |t, _| {
                        let mut all = t.writing.iter();
                        all.find(|Writing(one)| one.peek().is_none()).cloned()
                    })
                {
                    writing.await;
                    // A save may have begun meanwhile.
                    continue;
                }
                let asked = this.update_in(cx, |this, window, cx| {
                    let (editors, names): (Vec<_>, Vec<_>) = this
                        .tabs_among(only.as_deref())
                        .filter(|t| t.is_unsaved() && !discarded.contains(&t.document.editor))
                        .map(|t| {
                            let mut name = t.document.file_name();
                            if t.is_deleted() {
                                name += " (deleted)";
                            }
                            (t.document.editor.clone(), name)
                        })
                        .unzip();
                    if names.is_empty() {
                        // In the same update: no key can come in between.
                        if let Some(then) = then.take() {
                            then(this, window, cx);
                        }
                        return None;
                    }
                    Some((editors, this.ask_about_files(&names, window, cx)?))
                });
                let Ok(Some((editors, answer))) = asked else {
                    return;
                };
                match answer.await {
                    Some(PROMPT_SAVE) => {}
                    Some(PROMPT_DISCARD) => {
                        discarded.extend(editors);
                        continue;
                    }
                    _ => return,
                }
                for editor in editors {
                    let save = this.update_in(cx, |this, window, cx| {
                        let ix = this.tab_of(&editor)?;
                        this.save_tab(ix, window, cx)
                    });
                    if let Ok(Some(save)) = save
                        && !save.await
                    {
                        return;
                    }
                }
            }
        })
        .detach();
    }

    /// The tabs of `only`, or all of them.
    fn tabs_among<'a>(
        &'a self,
        only: Option<&'a [Entity<EditorState>]>,
    ) -> impl Iterator<Item = &'a TabItem> {
        self.tabs
            .iter()
            .filter(move |t| only.is_none_or(|only| only.contains(&t.document.editor)))
    }

    fn save_going_on(&self, only: Option<&[Entity<EditorState>]>) -> Option<Save> {
        self.tabs_among(only)
            .find(|t| t.document.is_saving())
            .and_then(|t| t.save.clone())
    }

    /// Asks whether to save the files `names` (not empty): one of the
    /// `PROMPT_` buttons, or Cancel.
    fn ask_about_files(
        &mut self,
        names: &[String],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Task<Option<usize>>> {
        let (message, detail, save) = match names {
            [one] => (
                format!("Save changes to {one}?"),
                UNSAVED_DETAIL.to_string(),
                "Save",
            ),
            _ => (
                format!("Save changes to {} files?", names.len()),
                format!("{}\n\n{UNSAVED_DETAIL}", names.join("\n")),
                "Save All",
            ),
        };
        let buttons = [save, "Don't Save", "Cancel"];
        self.ask(&message, &detail, &buttons, window, cx)
    }

    /// Asks with these buttons; resolves to the index of the one chosen.
    /// `None` if a prompt is already open.
    pub fn ask(
        &mut self,
        message: &str,
        detail: &str,
        buttons: &[&str],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Task<Option<usize>>> {
        // Nor over a panel's: it would go, and the keyboard with it.
        if self.prompting || window.has_active_prompt() {
            return None;
        }
        self.prompting = true;
        let answer = window.prompt(PromptLevel::Warning, message, Some(detail), buttons, cx);
        Some(cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await.ok();
            this.update_in(cx, |this, window, cx| {
                this.prompting = false;
                this.focus_given_back(window, cx);
            })
            .ok();
            answer
        }))
    }

    /// `Ctrl+S`: saves the active tab, first fixing its lint problems with
    /// `"lint": { "fix_on_save": true }`.
    pub fn save_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.add_typed(self.active, window, cx) {
            // Once the document knows.
            cx.spawn_in(window, async move |this, cx| {
                this.update_in(cx, |this, window, cx| this.save_active(window, cx))
                    .ok();
            })
            .detach();
            return;
        }
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        if self.has_replays() {
            self.save_after = Some(tab.document.editor.entity_id());
            return;
        }
        if crate::lint::fixes_on_save(tab, cx) && !tab.is_locked() {
            self.fix_all(true, window, cx);
        } else {
            self.save_and_flash(self.active, window, cx);
        }
    }

    /// Saves tab `ix`, then shows "Saved" for a moment if it is still the
    /// active one and was not edited meanwhile.
    pub(crate) fn save_and_flash(
        &mut self,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.saved_flash = None;
        let Some(save) = self.save_tab(ix, window, cx) else {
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
    /// already going on. Asks first if another program changed the file. On
    /// failure shows the error. `None` without such a tab. The tab keeps the
    /// save alive: close it only once it is done.
    pub(crate) fn save_tab(
        &mut self,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Save> {
        let tab = self.tabs.get_mut(ix)?;
        let job = tab.document.start_save(cx);
        let editor = tab.document.editor.clone();
        let before = tab.save.take();
        let save = cx
            .spawn_in(window, async move |this, cx| {
                if let Some(before) = before {
                    before.await;
                }
                let result = Self::write(&this, &editor, job, cx).await;
                let stamp = result.as_ref().ok().copied().flatten();
                this.update(cx, |this, cx| {
                    let Some(ix) = this.tab_of(&editor) else {
                        return;
                    };
                    let document = &mut this.tabs[ix].document;
                    document.finish_save(stamp, cx);
                    if stamp.is_some() {
                        this.tabs[ix].disk.notice = None;
                    }
                    if let Err(err) = result {
                        let path = this.tabs[ix].document.path.display();
                        this.error = Some(format!("Save failed: {path}: {err}").into());
                    }
                    cx.notify();
                })
                .ok();
                stamp.is_some()
            })
            .shared();
        tab.save = Some(save.clone());
        self.error = None;
        cx.notify();
        Some(save)
    }

    /// Writes `job`, of `editor`'s tab; `None` if the user would rather keep
    /// the file as another program changed it.
    async fn write(
        this: &WeakEntity<Self>,
        editor: &Entity<EditorState>,
        mut job: SaveJob,
        cx: &mut AsyncWindowContext,
    ) -> std::io::Result<Option<Stamp>> {
        let mut waited = false;
        loop {
            // Now, not when the save was asked: the saves before it changed
            // it, and it may have another name.
            let known = this.read_with(cx, |this, _| {
                let tab = &this.tabs[this.tab_of(editor)?];
                job.follow(&tab.document);
                let gone = tab.disk.notice == Some(Notice::Gone);
                Some((tab.document.on_disk(), gone))
            });
            let Ok(Some((known, gone))) = known else {
                return Ok(None);
            };
            let write = cx.background_spawn(async move {
                // Its folder may be too. Only once the notice said so: a
                // drive taken out is no folder to make.
                if gone {
                    job.make_folder()?;
                }
                let written = match known.is_changed()? {
                    true => None,
                    false if gone || waited => Some(job.write()),
                    false => Some(job.write_over()),
                };
                Ok::<_, std::io::Error>((job, written))
            });
            let (back, written) = write.await?;
            job = back;
            match written {
                None => break,
                // Renamed in the tree a moment ago? Then the tab is told.
                Some(Err(err)) if err.kind() == std::io::ErrorKind::NotFound && !waited => {
                    waited = true;
                    cx.background_executor().timer(MOVED).await;
                }
                Some(written) => return written.map(Some),
            }
        }
        let answer = this.update_in(cx, |this, window, cx| {
            let ix = this.tab_of(editor)?;
            let name = this.tabs[ix].document.file_name();
            let message = format!("{name} was changed by another program. Overwrite it?");
            this.ask(
                &message,
                CHANGED_DETAIL,
                &["Overwrite", "Cancel"],
                window,
                cx,
            )
        });
        let Ok(Some(answer)) = answer else {
            return Err(std::io::Error::other(
                "the file was changed by another program",
            ));
        };
        if answer.await != Some(PROMPT_OVERWRITE) {
            return Ok(None);
        }
        let write = cx.background_spawn(async move { job.write() });
        write.await.map(Some)
    }
}
