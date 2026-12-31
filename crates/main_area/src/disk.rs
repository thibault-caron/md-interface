//! Open files changed by another program: read again, as an edit that can be
//! undone. Not those with unsaved changes: a notice says so, and the user
//! chooses.

use std::{collections::HashSet, path::Path, time::Instant};

use futures::StreamExt as _;
use mdi_core::{DiskState, Edit, FolderWatcher, LoadedFile, OnDisk};
use similar::{Algorithm, DiffOp, capture_diff_slices_deadline};

use super::*;

/// A program may write a file in several times.
const SETTLE: Duration = Duration::from_millis(100);
/// Past this, the texts are compared less finely.
const DIFF_TIME: Duration = Duration::from_millis(500);

/// What to tell of a tab's file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Notice {
    /// It changed, and so did the tab.
    Changed,
    Gone,
    /// Not text any more, or can't be read.
    Unreadable,
}

/// The checks of a tab's file.
#[derive(Default)]
pub(crate) struct DiskCheck {
    pub(crate) notice: Option<Notice>,
    /// Going on; `true`: the file changed again since it began.
    going: Option<(Task<()>, bool)>,
}

impl MainArea {
    /// Follows what other programs do to the open files from now on.
    pub fn watch_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((watcher, mut changes)) = FolderWatcher::new(cx) else {
            return;
        };
        let task = cx.spawn_in(window, async move |this, cx| {
            while let Some(change) = changes.next().await {
                let checked = this.update_in(cx, |this, window, cx| {
                    this.file_changed(change.path.as_deref(), window, cx)
                });
                if checked.is_err() {
                    return;
                }
            }
        });
        self.watcher = Some((watcher, task));
        self.watch_folders(cx);
    }

    /// The tabs or their images changed: watches the folders of their files.
    pub(crate) fn watch_folders(&self, cx: &App) {
        if let Some((watcher, _)) = &self.watcher {
            // A link's own folder, and the file's.
            let files = self
                .tabs
                .iter()
                .flat_map(|t| [&t.document.path, &t.real_path]);
            let folders = files.filter_map(|f| f.parent()).map(Path::to_path_buf);
            let mut folders: HashSet<_> = folders.collect();
            for view in self.tabs.iter().filter_map(|t| t.view.as_ref()) {
                folders.extend(view.entity.read(cx).image_folders());
            }
            watcher.watch(folders, cx);
        }
    }

    /// `path`, a file or its folder, may have changed; `None`: any.
    pub fn file_changed(
        &mut self,
        path: Option<&Path>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut folder = false;
        for ix in 0..self.tabs.len() {
            let tab = &self.tabs[ix];
            let files = [&tab.document.path, &tab.real_path];
            let is = |p: &Path| files.iter().any(|f| *f == p);
            let holds = |p: &Path| files.iter().any(|f| f.parent() == Some(p));
            let in_folder = path.is_none_or(holds);
            folder |= in_folder;
            if in_folder || path.is_some_and(is) {
                self.check_disk(ix, window, cx);
            }
        }
        for view in self.tabs.iter().filter_map(|t| t.view.as_ref()) {
            view.entity.update(cx, |view, cx| {
                folder |= path.is_some_and(|p| view.image_folders().contains(p));
                view.image_files_changed(path, cx);
            });
        }
        if folder {
            // It may be back: watched again.
            self.watch_folders(cx);
        }
    }

    /// The folder of the active tab's file.
    pub fn active_folder(&self) -> Option<PathBuf> {
        self.active_path()?.parent().map(Path::to_path_buf)
    }

    /// The app renamed a file, or a folder: the tabs follow. The active one,
    /// if it has another kind of text now and nothing to save, opens again.
    pub fn file_moved(
        &mut self,
        from: &Path,
        to: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let moved = |path: &Path| shared::path::moved(path, from, to);
        self.closed_moved(moved);
        for ix in 0..self.tabs.len() {
            let tab = &mut self.tabs[ix];
            if let Some(path) = moved(&tab.real_path) {
                tab.real_path = path;
            }
            if let Some(path) = moved(&tab.document.path) {
                tab.document.moved(path);
                // It may have been told as gone.
                self.check_disk(ix, window, cx);
            }
        }
        self.loading_moved(moved, window, cx);
        self.watch_folders(cx);
        if let Some(tab) = self.tabs.get(self.active)
            && FileKind::from_path(&tab.document.path) != tab.document.kind
            && !tab.document.dirty
            && !tab.document.is_saving()
        {
            self.open_active_again(window, cx);
        }
        cx.notify();
    }

    /// Looks at tab `ix`'s file in a moment.
    pub(crate) fn check_disk(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((_, again)) = &mut self.tabs[ix].disk.going {
            *again = true;
            return;
        }
        let editor = self.tabs[ix].document.editor.clone();
        let task = cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(SETTLE).await;
                let start = this.update(cx, |this, _| {
                    let ix = this.tab_of(&editor)?;
                    let tab = &mut this.tabs[ix];
                    if let Some((_, again)) = &mut tab.disk.going {
                        *again = false;
                    }
                    Some(tab.save.clone().filter(|_| tab.document.is_saving()))
                });
                let Ok(Some(save)) = start else { return };
                if let Some(save) = save {
                    save.await;
                }
                let done = Self::reload(&this, &editor, false, cx).await;
                let again = this.update(cx, |this, _| {
                    let ix = this.tab_of(&editor)?;
                    let tab = &mut this.tabs[ix];
                    let again = !done || tab.disk.going.as_ref().is_some_and(|(_, again)| *again);
                    if !again {
                        tab.disk.going = None;
                    }
                    Some(again)
                });
                if !matches!(again, Ok(Some(true))) {
                    return;
                }
            }
        });
        self.tabs[ix].disk.going = Some((task, false));
    }

    /// The notice's button: the file as it is now, in place of the unsaved
    /// changes (undo brings them back).
    fn reload_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.active_editor().cloned() else {
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            // Again if something was typed meanwhile.
            while !Self::reload(&this, &editor, true, cx).await {
                cx.background_executor().timer(SETTLE).await;
            }
        })
        .detach();
        self.focus_active(window, cx);
    }

    /// Brings the tab of `editor` up to date with its file, if it has no
    /// unsaved changes or is `forced` to. False if the tab changed meanwhile,
    /// or text is being composed in it: to do again.
    async fn reload(
        this: &WeakEntity<Self>,
        editor: &Entity<EditorState>,
        forced: bool,
        cx: &mut AsyncWindowContext,
    ) -> bool {
        let known = this.read_with(cx, |this, cx| {
            let document = &this.tabs[this.tab_of(editor)?].document;
            let text = document.editor.read(cx).text().clone();
            Some((document.on_disk(), document.version(), text))
        });
        let Ok(Some((known, version, text))) = known else {
            return true;
        };
        let read = cx.background_spawn(async move {
            let found = known.state();
            let edits = match &found {
                Ok(DiskState::Changed(file)) => edits_between(&text, &file.text),
                _ => Vec::new(),
            };
            (known, found, edits)
        });
        let (known, found, edits) = read.await;
        this.update_in(cx, |this, window, cx| {
            let Some(ix) = this.tab_of(editor) else {
                return true;
            };
            let document = &this.tabs[ix].document;
            if document.version() != version || document.is_saving() || this.has_replays() {
                return false;
            }
            // The editor says nothing of it (`version` is the same), and
            // would put any edit in its place.
            if editor.read(cx).is_composing() {
                return false;
            }
            this.found_on_disk(ix, known, found, edits, forced, window, cx);
            true
        })
        .unwrap_or(true)
    }

    #[expect(clippy::too_many_arguments)]
    fn found_on_disk(
        &mut self,
        ix: usize,
        known: OnDisk,
        found: std::io::Result<DiskState>,
        edits: Vec<Edit>,
        forced: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab = &mut self.tabs[ix];
        // Once told, the user chooses, even with the changes undone since:
        // the file as an edit would leave nothing to redo.
        let kept = tab.document.dirty || tab.disk.notice == Some(Notice::Changed);
        let notice = match found {
            Ok(DiskState::Same(stamp)) => {
                tab.document.restamp(&known, stamp);
                None
            }
            Ok(DiskState::Gone) => Some(Notice::Gone),
            Err(_) => Some(Notice::Unreadable),
            Ok(DiskState::Changed(file)) => {
                if kept && !forced && !edits.is_empty() {
                    Some(Notice::Changed)
                } else {
                    self.take_file(ix, file, edits, window, cx);
                    None
                }
            }
        };
        let tab = &mut self.tabs[ix];
        if std::mem::replace(&mut tab.disk.notice, notice) != notice {
            // Deleted: something to save again.
            self.settled = false;
            cx.notify();
        }
    }

    /// Tab `ix` becomes `file`, `edits` away: one undo step. The cursor and
    /// the scroll stay on their text.
    fn take_file(
        &mut self,
        ix: usize,
        file: LoadedFile,
        edits: Vec<Edit>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !edits.is_empty() {
            self.end_deletes(cx);
            let edits = Transaction::new(edits);
            let tab = &self.tabs[ix];
            let editor = tab.document.editor.clone();
            let state = editor.read(cx);
            let selected = state.selected_range();
            let selected = edits.map_offset(selected.start)..edits.map_offset(selected.end);
            let top = place::top_row(tab, cx).map(|row| match row {
                // What is added at the start shows.
                0 => 0,
                _ => edits.map_offset_after(state.text().line_start_offset(row)),
            });
            edits.with_selection(selected).apply(&editor, window, cx);
            let top = top.map(|at| editor.read(cx).text().offset_to_point(at).row);
            // The editor scrolls to its cursor after an edit.
            self.tabs[ix].source_row = top;
            if ix == self.active {
                self.visual_reselect(false, cx);
            }
        }
        self.tabs[ix].document.adopt(file, cx);
        cx.notify();
    }

    /// Above the active tab's text: what happened to its file.
    pub(crate) fn render_notice(&self, cx: &mut Context<Self>) -> Option<Div> {
        let tab = self.tabs.get(self.active)?;
        let name = tab.document.file_name();
        let (message, button) = match tab.disk.notice? {
            Notice::Changed if tab.document.dirty => (
                format!("{name} was changed by another program. Your unsaved changes are kept."),
                Some("Reload, dropping mine"),
            ),
            Notice::Changed => (
                format!("{name} was changed by another program."),
                Some("Reload"),
            ),
            Notice::Gone => (
                format!("{name} was deleted or moved. Ctrl+S writes it again."),
                None,
            ),
            Notice::Unreadable => (
                format!("{name} was changed by another program, and can't be read as text."),
                None,
            ),
        };
        let button = button.map(|label| {
            Button::new("reload-file")
                .xsmall()
                .label(label)
                .on_click(cx.listener(|this, _, window, cx| this.reload_active(window, cx)))
        });
        let notice = div()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .py_1()
            .text_sm()
            .text_color(cx.theme().warning)
            .child(message)
            .children(button);
        Some(notice)
    }

    /// The message shown above the text, for the UI tests.
    #[doc(hidden)]
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// What the active tab's notice says, for the UI tests.
    #[doc(hidden)]
    pub fn notice(&self) -> Option<String> {
        let notice = self.tabs.get(self.active)?.disk.notice?;
        Some(format!("{notice:?}"))
    }

    /// A click on its button, for the UI tests.
    #[doc(hidden)]
    pub fn click_reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reload_active(window, cx);
    }
}

/// What makes `new` of `old`, by lines, then by the characters alike at both
/// ends of those that changed: a cursor elsewhere stays on its text.
fn edits_between(old: &Rope, new: &str) -> Vec<Edit> {
    let new_rope = Rope::from(new);
    let Some((start, old_end, new_end)) = rope_text::changed(old, &new_rope) else {
        return Vec::new();
    };
    let old = old.slice(start..old_end).to_string();
    let new = &new[start..new_end];
    let lines = |text: &str| -> Vec<usize> {
        let ends = text.split_inclusive('\n').scan(0, |at, line| {
            *at += line.len();
            Some(*at)
        });
        std::iter::once(0).chain(ends).collect()
    };
    let (old_at, new_at) = (lines(&old), lines(new));
    let old_lines: Vec<_> = old.split_inclusive('\n').collect();
    let new_lines: Vec<_> = new.split_inclusive('\n').collect();
    let end = Some(Instant::now() + DIFF_TIME);
    capture_diff_slices_deadline(Algorithm::Myers, &old_lines, &new_lines, end)
        .into_iter()
        .filter(|op| !matches!(op, DiffOp::Equal { .. }))
        .map(|op| {
            let (o, n) = (op.old_range(), op.new_range());
            let (from, to) = (
                old_at[o.start]..old_at[o.end],
                new_at[n.start]..new_at[n.end],
            );
            let (a, b) = (&old[from.clone()], &new[to]);
            let alike = a.chars().zip(b.chars()).take_while(|(x, y)| x == y);
            let head: usize = alike.map(|(c, _)| c.len_utf8()).sum();
            let (a, b) = (&a[head..], &b[head..]);
            let alike = a.chars().rev().zip(b.chars().rev());
            let alike = alike.take_while(|(x, y)| x == y);
            let tail: usize = alike.map(|(c, _)| c.len_utf8()).sum();
            let from = start + from.start + head..start + from.end - tail;
            Edit::new(from, &b[..b.len() - tail])
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{Edit, Rope, edits_between};

    #[test]
    fn edits_make_the_new_text() {
        let texts = [
            "",
            "a\n",
            "a\nb\nc\nd\n",
            "a\nx\nb\nc\né\n",
            "a\nb\nc\nè",
            "b\nc\nd\na\n",
            "\n\na\n\nb\nc\nd é\nd\n",
        ];
        for old in texts {
            for new in texts {
                let edits = edits_between(&Rope::from(old), new);
                assert_eq!(edits.is_empty(), old == new);
                let mut text = old.to_string();
                for edit in edits.iter().rev() {
                    text.replace_range(edit.range.clone(), &edit.text);
                }
                assert_eq!(text, new, "from {old:?}");
            }
        }
        // Two changes, not all that is between them.
        let edits = edits_between(&Rope::from("one\ntwo\nthree\n"), "One\ntwo\nthree!\n");
        assert_eq!(edits, [Edit::new(0..1, "O"), Edit::new(13..13, "!")]);
    }
}
