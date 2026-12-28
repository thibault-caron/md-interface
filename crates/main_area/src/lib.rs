//! Central area: a tab bar, a mode switcher (Preview / Source / Live), and the
//! view for the active tab. A tab owns one `Document` and its current
//! `ViewMode`; switching mode keeps the same tab and the same buffer.

mod colors;
mod links;
mod lint;
mod live;
mod markdown_commands;
mod markdownlint;
mod outline;
mod place;
mod preview;
mod problem_count;
mod problems;
mod rope_text;
mod unsaved;
mod views;

use std::{cell::Cell, ops::Range, path::PathBuf, rc::Rc, time::Duration};

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{EditorState, Rope, RopeExt as _};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, Selectable as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    input::InputEditsEvent,
    tab::{Tab, TabBar},
};
use gpui_kit::*;
use mdi_core::actions::ToggleLiveLock;
use mdi_core::{Document, OpenMatch, Transaction, TransactionExt as _, ViewMode};
use mdi_markdown::commands;
use mdi_markdown_view::{
    MarkdownView, MarkupColors, PreviewEvent, PreviewStyle, SharedParse, cursor_in,
};
use shared::FileKind;

/// Key context around the Source editor of a markdown file, for the
/// markdown command bindings (`Ctrl+B` = bold there, not the dock).
pub const MARKDOWN_CONTEXT: &str = "MarkdownEditor";

pub use colors::preview_colors;
pub use live::LiveInput;
/// The Preview's crate, for its actions and key context (keymap).
pub use mdi_markdown_view as markdown_view;
pub use problem_count::ProblemCount;

/// A markdown command: `(text, selection) -> Transaction`.
type Command = fn(&str, Range<usize>) -> Transaction;

pub struct TabItem {
    pub document: Document,
    pub mode: ViewMode,
    /// Live mode takes no edit: it is as the Preview, until unlocked.
    locked: bool,
    /// The markdown parse of the text (never synced for other files): the
    /// Source colors, the Preview and the outline all read it.
    parse: SharedParse,
    /// The text the parse, the lint and `document` were last told of.
    seen: Rope,
    /// Made the first time the Preview is shown.
    preview: Option<Preview>,
    /// The line Source must have at its top once laid out (`place.rs`).
    source_row: Option<usize>,
    lint: lint::Lint,
    outline: outline::Outline,
    /// The last save started, finished or not; the next one waits for it.
    save: Option<unsaved::Save>,
    _changes: Subscription,
    /// Markdown: when the cursor moves, closes the lint pop-up and tells
    /// the outline.
    _cursor: Option<Subscription>,
}

impl TabItem {
    /// In Preview or Live mode: the same view.
    fn shows_preview(&self) -> bool {
        matches!(self.mode, ViewMode::Preview | ViewMode::LivePreview)
    }

    /// In Live mode, locked: only looked at.
    fn is_locked(&self) -> bool {
        self.mode == ViewMode::LivePreview && self.locked
    }

    /// In Live mode, not locked: has a cursor and takes the keys.
    fn edits_live(&self) -> bool {
        self.mode == ViewMode::LivePreview && !self.locked
    }
}

struct Preview {
    view: Entity<MarkdownView>,
    _events: Subscription,
}

pub struct MainArea {
    /// Focused when the active view has no editor (no tab),
    /// so key bindings still reach the workspace.
    focus: FocusHandle,
    tabs: Vec<TabItem>,
    active: usize,
    /// Undo (`true`) and redo asked in Live mode of this editor, for the
    /// next frame.
    replays: Vec<(EntityId, bool)>,
    /// `Ctrl+S` came before they were done: the tab of this editor is saved
    /// after them.
    save_after: Option<EntityId>,
    /// The `Backspace`s or `Delete`s going on in Live mode: one undo step.
    deletes: Option<live::Deletes>,
    /// Last open/save error, shown above the content until the next open or
    /// save.
    error: Option<SharedString>,
    /// A save/discard prompt is open: ignore requests that would open another.
    prompting: bool,
    /// Shows "Saved" next to the mode switcher; dropping it cancels the timer.
    saved_flash: Option<Task<()>>,
    lint_configs: lint::ConfigCache,
    /// The status bar's problem count.
    problem_count: Entity<ProblemCount>,
    /// The outline panel is built in: list each tab's headings.
    outline_enabled: bool,
    /// The section last sent to it (`outline.rs`).
    section: Option<usize>,
    /// The markup's colors, for the Source highlighters; kept current on
    /// each render, so they follow the theme.
    colors: Rc<Cell<MarkupColors>>,
    /// Redraws when the settings change (content zoom): the Preview reads
    /// its text size from them while rendering.
    _settings: Subscription,
}

impl EventEmitter<mdi_core::OutlineChanged> for MainArea {}
impl EventEmitter<mdi_core::SectionChanged> for MainArea {}

impl MainArea {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let this = cx.weak_entity();
        Self {
            problem_count: cx.new(|_| ProblemCount::new(this)),
            focus: cx.focus_handle(),
            tabs: Vec::new(),
            active: 0,
            replays: Vec::new(),
            save_after: None,
            deletes: None,
            error: None,
            prompting: false,
            saved_flash: None,
            lint_configs: Default::default(),
            outline_enabled: false,
            section: None,
            colors: Rc::new(Cell::new(colors::markup_colors(cx))),
            _settings: cx.observe_global::<mdi_core::Settings>(|_, cx| cx.notify()),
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
                    let parse = SharedParse::default();
                    if document.kind == FileKind::Markdown {
                        views::highlight::install(
                            &document.editor,
                            parse.clone(),
                            self.colors.clone(),
                            cx,
                        );
                        views::footnote_hover::install(&document.editor, parse.clone(), cx);
                    }
                    let changes = cx.subscribe(&document.editor, Self::on_editor_event);
                    let cursor = (document.kind == FileKind::Markdown).then(|| {
                        cx.observe(&document.editor, |this, editor, cx| {
                            this.lint_popup_follow_cursor(editor, cx);
                            this.update_section(cx);
                        })
                    });
                    self.tabs.push(TabItem {
                        mode: ViewMode::default_for(document.kind),
                        locked: false,
                        seen: document.editor.read(cx).text().clone(),
                        document,
                        parse,
                        preview: None,
                        source_row: None,
                        lint: lint::Lint::default(),
                        outline: outline::Outline::default(),
                        save: None,
                        _changes: changes,
                        _cursor: cursor,
                    });
                    self.active = self.tabs.len() - 1;
                    self.schedule_lint(self.active, false, cx);
                    self.sync_parse(self.active, false, cx);
                    self.error = None;
                }
                Err(err) => self.error = Some(format!("{}: {err}", path.display()).into()),
            }
        }
        self.focus_active(window, cx);
        self.emit_outline(cx);
        cx.notify();
    }

    /// Opens a search result: selects it in Source, scrolls the Preview to
    /// it.
    pub fn open_match(&mut self, found: OpenMatch, window: &mut Window, cx: &mut Context<Self>) {
        self.open(found.path.clone(), window, cx);
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        // Another file is still the active one if this one failed to open.
        if !shared::path::same_file(&tab.document.path, &found.path) {
            return;
        }
        let Some((line, range)) = found.place else {
            return;
        };
        let editor = tab.document.editor.clone();
        let start = editor.read(cx).text().line_start_offset(line);
        self.reveal(start + range.start, window, cx);
        if self.tabs[self.active].mode == ViewMode::Source {
            let range = start + range.start..start + range.end;
            editor.update(cx, |state, cx| state.set_selected_range(range, cx));
        }
    }

    /// The texts of the open files (cloning a rope is cheap). Not only those
    /// with unsaved changes: another program may have changed the file, and a
    /// search result opens in the text of the tab.
    pub fn open_texts(&self, cx: &App) -> Vec<(PathBuf, Rope)> {
        let tabs = self.tabs.iter();
        tabs.map(|t| {
            let text = t.document.editor.read(cx).text().clone();
            (t.document.path.clone(), text)
        })
        .collect()
    }

    /// The index of the tab whose editor is `editor`.
    pub(crate) fn tab_of(&self, editor: &Entity<EditorState>) -> Option<usize> {
        self.tabs.iter().position(|t| t.document.editor == *editor)
    }

    fn on_editor_event(
        &mut self,
        editor: Entity<EditorState>,
        event: &InputEditsEvent,
        cx: &mut Context<Self>,
    ) {
        if let Some(ix) = self.tab_of(&editor) {
            for (edit, after) in event.edits() {
                let (start, old_end) = (edit.start_byte, edit.old_end_byte);
                // Composed text, once done, comes as an edit of the whole
                // text.
                let whole = start == 0 && edit.new_end_byte == after.len();
                let edit = match whole {
                    true => rope_text::changed(&self.tabs[ix].seen, after),
                    false => Some((start, old_end, edit.new_end_byte)),
                };
                self.note_edit(ix, edit, after, cx);
            }
            self.edited(ix, cx);
        }
    }

    /// The editor of tab `ix` says nothing of a text being composed: follows
    /// it, for Live mode to draw it.
    pub(crate) fn follow_composed(&mut self, ix: usize, cx: &mut Context<Self>) {
        let text = self.tabs[ix].document.editor.read(cx).text().clone();
        let edit = rope_text::changed(&self.tabs[ix].seen, &text);
        if edit.is_some() {
            self.note_edit(ix, edit, &text, cx);
            self.edited(ix, cx);
        }
    }

    /// Tells what follows tab `ix`'s text of an edit: start, old end, new
    /// end; `after` is the text then.
    fn note_edit(
        &mut self,
        ix: usize,
        edit: Option<(usize, usize, usize)>,
        after: &Rope,
        cx: &mut Context<Self>,
    ) {
        let tab = &mut self.tabs[ix];
        tab.seen = after.clone();
        if let Some((start, old_end, new_end)) = edit {
            tab.document.note_edit(start, new_end, after);
            tab.parse.note_edit(start, new_end, after.len());
            self.lint_follow_edits(ix, [(start, old_end, new_end)], cx);
        }
    }

    /// After the edits noted.
    fn edited(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.saved_flash = None;
        self.schedule_lint(ix, true, cx);
        // Before the next frame, which asks the parse for the colors.
        self.sync_parse(ix, true, cx);
        // The next key may come before that frame.
        self.update_live_cursor(ix, cx);
        cx.notify();
    }

    /// Brings tab `ix`'s parse up to date with its text (markdown only):
    /// at once around the edits, or off the UI thread, then again for the
    /// edits made meanwhile. `edited`: the outline waits for typing to stop.
    fn sync_parse(&mut self, ix: usize, edited: bool, cx: &mut Context<Self>) {
        let tab = &self.tabs[ix];
        if tab.document.kind != FileKind::Markdown {
            return;
        }
        let editor = tab.document.editor.clone();
        // Cloning the rope is cheap: a re-parse reads only its window, a
        // whole parse copies it to a string off the UI thread.
        let text = rope_text::RopeText(editor.read(cx).text().clone());
        let this = cx.entity().downgrade();
        let done = move |cx: &mut App| {
            this.update(cx, |this, cx| {
                if let Some(ix) = this.tab_of(&editor) {
                    this.parsed(ix, false, cx);
                    this.sync_parse(ix, false, cx);
                }
            })
            .ok();
        };
        if tab.parse.sync(text, cx, done) {
            self.parsed(ix, edited, cx);
        }
    }

    /// Tab `ix`'s parse changed: recolor its Source, update the outline;
    /// the Preview catches up when it renders.
    fn parsed(&mut self, ix: usize, edited: bool, cx: &mut Context<Self>) {
        self.tabs[ix]
            .document
            .editor
            .update(cx, |_, cx| cx.notify());
        self.schedule_outline(ix, edited, cx);
        self.update_section(cx);
        cx.notify();
    }

    /// The active tab's editor.
    pub fn active_editor(&self) -> Option<&Entity<EditorState>> {
        self.tabs.get(self.active).map(|t| &t.document.editor)
    }

    fn active_tab(&mut self) -> Option<&mut TabItem> {
        self.tabs.get_mut(self.active)
    }

    /// Gives keyboard focus to the active tab's editor when it is shown,
    /// else to the main area itself: a hidden editor keeping the focus would
    /// leave no element to dispatch keys from.
    pub fn focus_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.tabs.get(self.active) {
            Some(tab) if tab.mode == ViewMode::Source => {
                let editor = tab.document.editor.clone();
                editor.update(cx, |state, cx| state.focus(window, cx));
            }
            Some(tab) if tab.shows_preview() => {
                let view = self.preview(self.active, window, cx);
                window.focus(&view.focus_handle(cx), cx);
            }
            _ => window.focus(&self.focus, cx),
        }
    }

    pub fn set_mode(&mut self, mode: ViewMode, window: &mut Window, cx: &mut Context<Self>) {
        self.end_deletes(cx);
        if let Some(tab) = self.tabs.get(self.active)
            && mode.available_for(tab.document.kind)
        {
            if mode != tab.mode {
                self.carry_place(window, cx);
                self.drop_replays(cx);
                // Selected before: the cursor may be elsewhere now.
                self.live_unselect(cx);
            }
            self.tabs[self.active].mode = mode;
            self.focus_active(window, cx);
            self.update_section(cx);
            cx.notify();
        }
    }

    /// Locks the active tab's Live mode against edits, or unlocks it; does
    /// nothing in another mode.
    pub fn toggle_live_lock(&mut self, cx: &mut Context<Self>) {
        self.end_deletes(cx);
        // An undo asked for just before must not wait for the unlocking.
        self.drop_replays(cx);
        let live = |tab: &&mut TabItem| tab.mode == ViewMode::LivePreview;
        if let Some(tab) = self.active_tab().filter(live) {
            tab.locked = !tab.locked;
            self.update_live_cursor(self.active, cx);
            self.update_section(cx);
            cx.notify();
        }
    }

    pub fn cycle_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.active_tab() {
            let mode = tab.mode.next(tab.document.kind);
            self.set_mode(mode, window, cx);
        }
    }

    pub fn activate(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if ix < self.tabs.len() {
            self.active = ix;
            self.drop_replays(cx);
            self.saved_flash = None;
            self.focus_active(window, cx);
            self.emit_outline(cx);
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

    fn render_mode_switcher(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = self.tabs.get(self.active);
        let saved = self.saved_flash.is_some().then(|| {
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child("Saved")
        });
        let live = tab.filter(|tab| tab.mode == ViewMode::LivePreview);
        let lock = live.map(|tab| {
            let (icon, tooltip) = match tab.locked {
                true => (IconName::Lock, "Locked: click to edit"),
                false => (IconName::LockOpen, "Lock against edits"),
            };
            Button::new("live-lock")
                .ghost()
                .xsmall()
                .icon(Icon::new(icon))
                .selected(tab.locked)
                .tooltip_with_action(tooltip, &ToggleLiveLock, None)
                .on_click(cx.listener(|this, _, _, cx| this.toggle_live_lock(cx)))
        });
        div()
            .flex()
            .items_center()
            .gap_1()
            .px_2()
            .children(saved)
            .children(lock)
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
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.colors.set(colors::markup_colors(cx));
        self.update_preview(window, cx);
        // Tab switches, closes, mode changes all redraw this.
        self.sync_problem_count(cx);
        let theme = cx.theme();
        let (bg, danger) = (theme.background, theme.danger);

        let content: AnyElement = if self.tabs.is_empty() {
            let msg = self
                .error
                .clone()
                .unwrap_or_else(|| "Open a file from the tree (Ctrl+B)".into());
            shared::ui::placeholder(msg, cx).into_any_element()
        } else {
            views::render(&self.tabs[self.active], self.has_replays(), cx)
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
