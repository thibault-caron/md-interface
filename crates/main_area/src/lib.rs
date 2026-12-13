//! Central area: a tab bar, a mode switcher (Preview / Source / Live), and the
//! view for the active tab. A tab owns one `Document` and its current
//! `ViewMode`; switching mode keeps the same tab and the same buffer.

mod views;

use std::{ops::Range, path::PathBuf, time::Duration};

use gpui_kit::component::input::EditorState;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Selectable as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    input::InputEditsEvent,
    tab::{Tab, TabBar},
};
use gpui_kit::*;
use mdi_core::{Document, Transaction, TransactionExt as _, ViewMode};
use shared::FileKind;

/// Key context around the Source editor of a markdown file, for the
/// markdown command bindings (`Ctrl+B` = bold there, not the dock).
pub const MARKDOWN_CONTEXT: &str = "MarkdownEditor";

/// A markdown command: `(text, selection) -> Transaction`.
type Command = fn(&str, Range<usize>) -> Transaction;

pub struct TabItem {
    pub document: Document,
    pub mode: ViewMode,
    /// Parsed blocks for the Preview, made the first time it is shown.
    preview: Option<views::PreviewState>,
    _changes: Subscription,
}

pub struct MainArea {
    /// Focused when the active view has no editor (Preview, Live, no tab),
    /// so key bindings still reach the workspace.
    focus: FocusHandle,
    tabs: Vec<TabItem>,
    active: usize,
    /// Last open/save error, shown above the content until the next success.
    error: Option<SharedString>,
    /// A save/discard prompt is open: ignore requests that would open another.
    prompting: bool,
    /// Shows "Saved" next to the mode switcher; dropping it cancels the timer.
    saved_flash: Option<Task<()>>,
}

/// Buttons of the unsaved-changes prompt, by index.
const PROMPT_SAVE: usize = 0;
const PROMPT_DISCARD: usize = 1;
const UNSAVED_DETAIL: &str = "Your changes will be lost if you don't save them.";
/// How long "Saved" stays visible after `Ctrl+S`.
const SAVED_FLASH: Duration = Duration::from_millis(1500);

impl MainArea {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            tabs: Vec::new(),
            active: 0,
            error: None,
            prompting: false,
            saved_flash: None,
        }
    }

    /// Opens `path` in a new tab, or focuses its tab if already open.
    pub fn open(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let open_ix = self
            .tabs
            .iter()
            .position(|t| shared::path::same_file(&t.document.path, &path));
        if let Some(ix) = open_ix {
            self.active = ix;
        } else {
            match Document::load(path.clone(), window, cx) {
                Ok(document) => {
                    let changes = cx.subscribe(&document.editor, Self::on_editor_event);
                    self.tabs.push(TabItem {
                        mode: ViewMode::default_for(document.kind),
                        document,
                        preview: None,
                        _changes: changes,
                    });
                    self.active = self.tabs.len() - 1;
                    self.error = None;
                }
                Err(err) => self.error = Some(format!("{}: {err}", path.display()).into()),
            }
        }
        self.focus_active(window, cx);
        cx.notify();
    }

    fn on_editor_event(
        &mut self,
        editor: Entity<EditorState>,
        event: &InputEditsEvent,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.document.editor == editor) {
            tab.document.note_edits(event.edits());
            if let Some(preview) = tab.preview.as_mut() {
                for (edit, after) in event.edits() {
                    preview.note_edit(edit.start_byte, edit.new_end_byte, after.len());
                }
            }
            self.saved_flash = None;
            cx.notify();
        }
    }

    /// Brings the active tab's Preview up to date if it is shown: re-parses
    /// around the edits, or else parses the whole text off the UI thread.
    /// Edits made during that parse are re-parsed once it is done.
    fn update_preview(&mut self, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        if tab.mode != ViewMode::Preview {
            return;
        }
        let preview = tab.preview.get_or_insert_with(views::PreviewState::new);
        if !preview.needs_update() {
            return;
        }
        let text = tab.document.text(cx);
        if preview.reparse(&text) {
            return;
        }
        let editor = tab.document.editor.clone();
        let parsed = cx.background_spawn(async move { mdi_markdown::parse(&text) });
        let task = cx.spawn(async move |this, cx| {
            let parsed = parsed.await;
            this.update(cx, |this, cx| {
                let Some(tab) = this.tabs.iter_mut().find(|t| t.document.editor == editor) else {
                    return;
                };
                if let Some(preview) = tab.preview.as_mut() {
                    preview.finish_full_parse(parsed);
                }
                cx.notify();
            })
            .ok();
        });
        preview.start_full_parse(task);
    }

    fn active_tab(&mut self) -> Option<&mut TabItem> {
        self.tabs.get_mut(self.active)
    }

    /// Gives keyboard focus to the active tab's editor when it is shown,
    /// else to the main area itself: a hidden editor keeping the focus would
    /// leave no element to dispatch keys from.
    fn focus_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.tabs.get(self.active) {
            Some(tab) if tab.mode == ViewMode::Source => {
                let editor = tab.document.editor.clone();
                editor.update(cx, |state, cx| state.focus(window, cx));
            }
            _ => window.focus(&self.focus, cx),
        }
    }

    /// Runs a markdown command on the active tab's editor, as one undo step.
    fn run_command(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        if tab.document.kind != FileKind::Markdown {
            return;
        }
        let editor = tab.document.editor.clone();
        let (text, selection) = {
            let state = editor.read(cx);
            (state.value(), state.selected_range())
        };
        command(&text, selection).apply(&editor, window, cx);
    }

    pub fn set_mode(&mut self, mode: ViewMode, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.active_tab()
            && mode.available_for(tab.document.kind)
        {
            tab.mode = mode;
            self.focus_active(window, cx);
            cx.notify();
        }
    }

    pub fn cycle_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.active_tab() {
            tab.mode = tab.mode.next(tab.document.kind);
            self.focus_active(window, cx);
            cx.notify();
        }
    }

    pub fn activate(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if ix < self.tabs.len() {
            self.active = ix;
            self.saved_flash = None;
            self.focus_active(window, cx);
            cx.notify();
        }
    }

    pub fn activate_offset(&mut self, offset: isize, window: &mut Window, cx: &mut Context<Self>) {
        if !self.tabs.is_empty() {
            let len = self.tabs.len() as isize;
            let ix = (self.active as isize + offset).rem_euclid(len) as usize;
            self.activate(ix, window, cx);
        }
    }

    /// Closes the active tab, asking first if it has unsaved changes.
    pub fn close_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        if !tab.document.dirty {
            self.close_tab(self.active, window, cx);
            return;
        }
        if self.prompting {
            return;
        }
        self.prompting = true;
        let editor = tab.document.editor.clone();
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!("Save changes to {}?", tab.document.file_name()),
            Some(UNSAVED_DETAIL),
            &["Save", "Don't Save", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await.ok();
            this.update_in(cx, |this, window, cx| {
                this.prompting = false;
                // Find the tab again: others may have been closed meanwhile.
                let Some(ix) = this.tabs.iter().position(|t| t.document.editor == editor) else {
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

    fn close_tab(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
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
        if self.prompting {
            return Task::ready(false);
        }
        self.prompting = true;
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
        let answer = window.prompt(
            PromptLevel::Warning,
            &message,
            Some(&detail),
            &[save, "Don't Save", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await.ok();
            this.update_in(cx, |this, _, cx| {
                this.prompting = false;
                match answer {
                    Some(PROMPT_SAVE) => {
                        let dirty: Vec<usize> = (0..this.tabs.len())
                            .filter(|&ix| this.tabs[ix].document.dirty)
                            .collect();
                        dirty.into_iter().all(|ix| this.save_tab(ix, cx))
                    }
                    Some(PROMPT_DISCARD) => true,
                    _ => false,
                }
            })
            .unwrap_or(false)
        })
    }

    pub fn save_active(&mut self, cx: &mut Context<Self>) {
        if !self.save_tab(self.active, cx) {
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
    fn save_tab(&mut self, ix: usize, cx: &mut Context<Self>) -> bool {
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

    fn render_mode_switcher(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = self.tabs.get(self.active);
        let saved = self.saved_flash.is_some().then(|| {
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child("Saved")
        });
        div()
            .flex()
            .items_center()
            .gap_1()
            .px_2()
            .children(saved)
            .children(ViewMode::ALL.into_iter().map(|mode| {
                let available = tab.is_some_and(|t| mode.available_for(t.document.kind));
                Button::new(mode.label())
                    .ghost()
                    .xsmall()
                    .label(mode.label())
                    .selected(tab.is_some_and(|t| t.mode == mode))
                    .disabled(!available)
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.set_mode(mode, window, cx)),
                    )
            }))
    }
}

impl Render for MainArea {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (bg, danger) = (theme.background, theme.danger);

        self.update_preview(cx);

        let content: AnyElement = if self.tabs.is_empty() {
            let msg = self
                .error
                .clone()
                .unwrap_or_else(|| "Open a file from the tree (Ctrl+B)".into());
            shared::ui::placeholder(msg, cx).into_any_element()
        } else {
            views::render(&self.tabs[self.active], cx)
        };
        let banner = (!self.tabs.is_empty())
            .then(|| self.error.clone())
            .flatten()
            .map(|err| div().px_3().py_1().text_sm().text_color(danger).child(err));

        let tab_bar = TabBar::new("main-tabs")
            .selected_index(self.active)
            .children(self.tabs.iter().map(|t| {
                let dirty = if t.document.dirty { " •" } else { "" };
                Tab::new().label(format!("{}{dirty}", t.document.file_name()))
            }))
            .suffix(self.render_mode_switcher(cx))
            .on_click(cx.listener(|this, ix: &usize, window, cx| this.activate(*ix, window, cx)));

        div()
            .track_focus(&self.focus)
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .bg(bg)
            .child(tab_bar)
            .children(banner)
            .child(div().flex_1().min_h_0().overflow_hidden().child(content))
    }
}
