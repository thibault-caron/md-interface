//! Central area: a tab bar, a mode switcher (Preview / Source / Live), and the
//! view for the active tab. A tab owns one `Document` and its current
//! `ViewMode`; switching mode keeps the same tab and the same buffer.

mod views;

use std::{ops::Range, path::PathBuf, time::Duration};

use gpui_kit::component::input::{EditorState, RopeExt as _};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Selectable as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    input::InputEditsEvent,
    tab::{Tab, TabBar},
};
use gpui_kit::*;
use mdi_core::{Document, Transaction, TransactionExt as _, ViewMode};
use mdi_markdown::{commands, selection::TextPos};
use shared::FileKind;

/// Key context around the Source editor of a markdown file, for the
/// markdown command bindings (`Ctrl+B` = bold there, not the dock).
pub const MARKDOWN_CONTEXT: &str = "MarkdownEditor";

/// Key context of the Preview: scrolling keys, copy, select all.
pub const PREVIEW_CONTEXT: &str = "MarkdownPreview";

/// A markdown command: `(text, selection) -> Transaction`.
type Command = fn(&str, Range<usize>) -> Transaction;

/// Lines above and below the cursor that list and table commands see:
/// enough to find a nested item's parent, renumber an ordered list or
/// format a table (longer ones are handled only that far).
const CONTEXT_LINES: usize = 200;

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
    /// Focused while the Preview is shown, for its own keys.
    preview_focus: FocusHandle,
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
            preview_focus: cx.focus_handle(),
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
        // Cloning the rope is cheap; the first parse copies it to a string
        // off the UI thread.
        let rope = tab.document.editor.read(cx).text().clone();
        let text = if preview.is_ready() {
            let text = rope.to_string();
            if preview.reparse(&text) {
                return;
            }
            Some(text)
        } else {
            None
        };
        let editor = tab.document.editor.clone();
        let parsed = cx.background_spawn(async move {
            mdi_markdown::parse(&text.unwrap_or_else(|| rope.to_string()))
        });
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
            Some(tab) if tab.mode == ViewMode::Preview => window.focus(&self.preview_focus, cx),
            _ => window.focus(&self.focus, cx),
        }
    }

    /// Runs `f` on the active tab's Preview state and redraws.
    fn with_preview(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut views::PreviewState)) {
        if let Some(preview) = self.active_tab().and_then(|t| t.preview.as_mut()) {
            f(preview);
            cx.notify();
        }
    }

    fn preview_mouse_down(
        &mut self,
        pos: TextPos,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.preview_focus, cx);
        let (clicks, shift) = (event.click_count, event.modifiers.shift);
        self.with_preview(cx, |p| p.mouse_down(pos, clicks, shift));
    }

    fn preview_mouse_drag(&mut self, pos: TextPos, pressed: bool, cx: &mut Context<Self>) {
        if let Some(preview) = self.active_tab().and_then(|t| t.preview.as_mut())
            && preview.mouse_drag(pos, pressed)
        {
            cx.notify();
        }
    }

    /// Ends a drag; on Linux the selection becomes the primary selection
    /// (middle-click paste).
    fn preview_mouse_up(&mut self, cx: &mut Context<Self>) {
        let Some(preview) = self.active_tab().and_then(|t| t.preview.as_mut()) else {
            return;
        };
        preview.mouse_up();
        if let Some(text) = preview.selected_text() {
            cx.write_to_primary(ClipboardItem::new_string(text));
        }
    }

    fn preview_copy(&mut self, cx: &mut Context<Self>) {
        let text = self
            .active_tab()
            .and_then(|t| t.preview.as_ref())
            .and_then(|p| p.selected_text());
        if let Some(text) = text {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    /// A click on a link: opens it, unless the click selected text.
    fn preview_link_clicked(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        let selecting = self
            .active_tab()
            .and_then(|t| t.preview.as_ref())
            .is_some_and(|p| p.has_selection());
        if !selecting {
            self.open_link(url, window, cx);
        }
    }

    /// Opens a link of the active document: `#heading` scrolls to it, web
    /// and mail links go to the system, and other links are files relative
    /// to the document, opened in a tab (`other.md#heading` also scrolls).
    fn open_link(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        if let Some(anchor) = url.strip_prefix('#') {
            let found = tab
                .preview
                .as_mut()
                .is_some_and(|p| p.scroll_to_anchor(&percent_decode(anchor)));
            if !found {
                self.error = Some(format!("No heading for the link {url}").into());
            }
            cx.notify();
            return;
        }
        let scheme = url.split_once(':').map(|(s, _)| s.to_ascii_lowercase());
        match scheme.as_deref() {
            Some("http" | "https" | "mailto") => return cx.open_url(url),
            // Not a Windows drive letter (`C:\...`): an unknown kind of link.
            Some(s)
                if s.len() > 1
                    && s.chars()
                        .all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c)) =>
            {
                self.error = Some(format!("Can't open this kind of link: {url}").into());
                cx.notify();
                return;
            }
            _ => {}
        }
        let (path, anchor) = match url.split_once('#') {
            Some((path, anchor)) => (path, Some(percent_decode(anchor))),
            None => (url, None),
        };
        let base = tab
            .document
            .path
            .parent()
            .unwrap_or(std::path::Path::new("."));
        let target = base.join(percent_decode(path));
        if !target.is_file() {
            self.error = Some(format!("Link target not found: {}", target.display()).into());
            cx.notify();
            return;
        }
        self.open(target, window, cx);
        if let Some(anchor) = anchor
            && let Some(tab) = self.tabs.get_mut(self.active)
            && tab.mode == ViewMode::Preview
        {
            let preview = tab.preview.get_or_insert_with(views::PreviewState::new);
            preview.scroll_to_anchor(&anchor);
        }
    }

    /// Runs a markdown command on the active tab's editor, as one undo step.
    fn run_command(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        self.run_command_with(0, |text, sel| Some(command(text, sel)), window, cx);
    }

    /// Whether the active editor has one cursor/selection (list continuation
    /// leaves multi-cursor `Enter` to the editor).
    fn single_cursor(&self, cx: &App) -> bool {
        self.tabs
            .get(self.active)
            .is_some_and(|tab| tab.document.editor.read(cx).selections().len() == 1)
    }

    /// List continuation on `Enter`. Returns false when it does not apply,
    /// so the editor inserts a plain line break.
    fn continue_list(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.run_command_with(CONTEXT_LINES, commands::continue_list, window, cx)
    }

    /// `Tab` / `Shift+Tab`: next/previous cell in a table, else indent or
    /// outdent list items. Returns false elsewhere, so the editor indents
    /// as usual.
    fn tab(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let list = if back {
            commands::outdent_list
        } else {
            commands::indent_list
        };
        let command = |text: &str, sel: Range<usize>| {
            commands::next_cell(text, sel.clone(), back).or_else(|| list(text, sel))
        };
        self.run_command_with(CONTEXT_LINES, command, window, cx)
    }

    fn format_table(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.run_command_with(CONTEXT_LINES, commands::format_table, window, cx);
    }

    /// Needs every heading: sees the whole document.
    fn insert_toc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let toc = |text: &str, sel| Some(commands::toc(text, sel));
        self.run_command_with(usize::MAX, toc, window, cx);
    }

    /// Runs `command` on the lines of the selection plus `around` lines
    /// above and below, so a command never copies the whole document.
    /// Commands only look at the lines they change (and the lines around).
    fn run_command_with(
        &mut self,
        around: usize,
        command: impl FnOnce(&str, Range<usize>) -> Option<Transaction>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(tab) = self.tabs.get(self.active) else {
            return false;
        };
        if tab.document.kind != FileKind::Markdown {
            return false;
        }
        let editor = tab.document.editor.clone();
        let (start, text, selection) = {
            let state = editor.read(cx);
            let rope = state.text();
            let selection = state.selected_range();
            let first = rope.offset_to_point(selection.start).row;
            let last = rope.offset_to_point(selection.end).row;
            let start = rope.line_start_offset(first.saturating_sub(around));
            let last = last
                .saturating_add(around)
                .min(rope.lines_len().saturating_sub(1));
            let end = rope.line_end_offset(last);
            let text = rope.slice(start..end).to_string();
            (start, text, selection.start - start..selection.end - start)
        };
        let Some(tx) = command(&text, selection) else {
            return false;
        };
        tx.shifted(start as isize).apply(&editor, window, cx);
        true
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
        let editor = tab.document.editor.clone();
        let message = format!("Save changes to {}?", tab.document.file_name());
        let Some(answer) = self.ask_to_save(&message, UNSAVED_DETAIL, "Save", window, cx) else {
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await;
            this.update_in(cx, |this, window, cx| {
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
    fn ask_to_save(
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

/// Decodes `%XX` escapes (e.g. `my%20notes.md`); leaves bad ones as is.
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        if bytes[i] == b'%'
            && let (Some(Some(hi)), Some(Some(lo))) = (
                bytes.get(i + 1).map(|&b| hex(b)),
                bytes.get(i + 2).map(|&b| hex(b)),
            )
        {
            out.push((hi * 16 + lo) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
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
            views::render(&self.tabs[self.active], &self.preview_focus, cx)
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

#[cfg(test)]
mod tests {
    use super::percent_decode;

    #[test]
    fn decodes_percent_escapes() {
        assert_eq!(
            percent_decode("my%20notes.md"),
            "my%20notes.md".replace("%20", " ")
        );
        assert_eq!(percent_decode("caf%C3%A9"), "café");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz%4"), "%zz%4");
    }
}
