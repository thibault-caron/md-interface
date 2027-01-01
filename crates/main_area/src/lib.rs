//! Central area: a tab bar, a mode switcher (Visual / Source), and the
//! view for the active tab. A tab owns one `Document` and its current
//! `ViewMode`; switching mode keeps the same tab and the same buffer.

mod close_button;
mod closed;
mod colors;
mod dictated;
mod disk;
mod dropped;
mod file_info;
mod find;
mod folding;
mod front_values;
mod guest;
mod insert_link;
mod links;
mod lint;
mod markdown_commands;
mod markdownlint;
mod menus;
mod opening;
mod outline;
mod place;
mod problem_count;
mod problems;
mod rope_text;
mod session;
mod spelling;
mod spoken;
mod tab_view;
mod unsaved;
mod views;
mod visual_edit;

use std::{
    cell::{Cell, RefCell},
    ops::Range,
    path::PathBuf,
    rc::Rc,
    time::Duration,
};

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{EditorState, InputHitArea, Rope, RopeExt as _};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, Selectable as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    input::InputEditsEvent,
    tab::{Tab, TabBar},
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use mdi_core::actions::{ShowSource, SwitchViewMode, ToggleLock};
use mdi_core::{
    Choice, Document, EditOpenFiles, OpenMatch, Transaction, TransactionExt as _, UiState,
    ViewMode, Writing,
};
use mdi_markdown::commands;
use mdi_markdown_view::{
    CodeColors, MarkdownView, MarkupColors, SharedParse, ViewEvent, ViewStyle, cursor_in,
};
use opening::Shown;
use shared::FileKind;

/// Key context around the Source editor of a markdown file, for the
/// markdown command bindings (`Ctrl+B` = bold there, not the dock).
pub const MARKDOWN_CONTEXT: &str = "MarkdownEditor";

pub use colors::visual_colors;
pub use file_info::{Counts, FileInfo};
/// The view's crate, for its actions and key context (keymap).
pub use mdi_markdown_view as markdown_view;
pub use problem_count::ProblemCount;
pub use spelling::Spelling;
pub use spoken::Spoken;
pub use views::highlight::text_colors;
pub use visual_edit::VisualInput;

/// A markdown command: `(text, selection) -> Transaction`.
type Command = fn(&str, Range<usize>) -> Transaction;

pub struct TabItem {
    /// Tabs are in the order of these: the order they were opened in, until
    /// one is moved.
    id: usize,
    pub document: Document,
    /// The file's canonical path when it was read.
    real_path: PathBuf,
    pub mode: ViewMode,
    /// Visual mode takes no edit, until unlocked. So it is at first.
    locked: bool,
    /// The markdown parse of the text (never synced for other files): the
    /// Source colors, the view and the outline all read it.
    parse: SharedParse,
    /// Where the block read aloud starts.
    spoken: Rc<Cell<Option<usize>>>,
    /// The text the parse, the lint and `document` were last told of.
    seen: Rope,
    /// Made the first time the view is shown.
    view: Option<TabView>,
    /// The line Source must have at its top once laid out (`place.rs`).
    source_row: Option<usize>,
    /// The cursor and the search's match last shown (`folding.rs`).
    unfolded_for: (usize, Option<usize>),
    folding: Option<Task<()>>,
    /// From a session and not shown yet: where to go then (`session.rs`).
    restored: Option<mdi_core::TabState>,
    lint: lint::Lint,
    outline: outline::Outline,
    word_count: file_info::WordCount,
    disk: disk::DiskCheck,
    /// The last save started, finished or not; the next one waits for it.
    save: Option<unsaved::Save>,
    _changes: Subscription,
    /// When the cursor moves: the status bar follows; for markdown, closes
    /// the lint pop-up and tells the outline.
    _cursor: Subscription,
}

impl TabItem {
    fn is_of(&self, path: &std::path::Path) -> bool {
        self.document.path == path || self.real_path == path
    }

    /// Its file was deleted: the tab has the only copy.
    fn is_deleted(&self) -> bool {
        self.disk.notice == Some(disk::Notice::Gone)
    }

    /// Closing it would lose something.
    fn is_unsaved(&self) -> bool {
        self.document.dirty || self.is_deleted()
    }

    /// In Visual mode, locked: only looked at.
    fn is_locked(&self) -> bool {
        self.mode == ViewMode::Visual && self.locked
    }

    /// In Visual mode, not locked: has a cursor and takes the keys.
    fn edits_visual(&self) -> bool {
        self.mode == ViewMode::Visual && !self.locked
    }
}

struct TabView {
    entity: Entity<MarkdownView>,
    _events: Subscription,
    /// When its selection may have changed: the status bar follows.
    _changes: Subscription,
    /// The mistakes it underlines, and of which parse.
    misspelled: Option<(std::sync::Arc<problems::Problems>, u64)>,
}

pub struct MainArea {
    /// A menu of corrections was just opened by the keyboard: its first item is to
    /// be chosen, once it is drawn.
    choose_first: bool,
    folder: PathBuf,
    /// Files dragged over the text, which it can take.
    dragged: Option<ExternalPaths>,
    /// A dialog asks for the file of a link.
    picking: bool,
    /// Focused when the active view has no editor (no tab, or its file is
    /// still being read),
    /// so key bindings still reach the workspace.
    focus: FocusHandle,
    tabs: Vec<TabItem>,
    /// Files being read: their tabs come after `tabs`.
    loading: Vec<opening::Loading>,
    /// Counts the files read, to tell them apart.
    loads: usize,
    /// The last one closed at the end.
    closed: Vec<closed::Closed>,
    /// The tab shown: an index in `tabs`, or past its end in `loading`, so
    /// `tabs.get(active)` is `None` while the file is read.
    active: usize,
    /// Shown over the active tab.
    guest: Option<guest::Guest>,
    /// The tab under the mouse (`close_button.rs`).
    hovered_tab: Option<Shown>,
    /// The block of the text's menu in Visual, where reading aloud starts.
    menu_block: Option<usize>,
    /// The matches shown in Visual (`find.rs`).
    marked: Option<find::Marked>,
    /// Undo (`true`) and redo asked in Visual mode of this editor, for the
    /// next frame.
    replays: Vec<(EntityId, bool)>,
    /// `Ctrl+S` came before they were done: the tab of this editor is saved
    /// after them.
    save_after: Option<EntityId>,
    /// The `Backspace`s or `Delete`s going on in Visual mode: one undo step.
    deletes: Option<visual_edit::Deletes>,
    /// Last open/save error, shown above the content until the next open or
    /// save.
    error: Option<SharedString>,
    /// A save/discard prompt is open: ignore requests that would open another.
    prompting: bool,
    /// Nothing was left to save when quitting began, and nothing was edited
    /// since: other windows may still ask.
    pub settled: bool,
    /// Files a panel writes, to wait for before leaving.
    writing: Vec<Writing>,
    /// Shows "Saved" next to the mode switcher; dropping it cancels the timer.
    saved_flash: Option<Task<()>>,
    /// Tells of the open files changed by other programs (`disk.rs`).
    watcher: Option<(mdi_core::FolderWatcher, Task<()>)>,
    lint_configs: lint::ConfigCache,
    /// What is read aloud (`spoken.rs`).
    reading: Option<spoken::Places>,
    /// The status bar's problem count.
    problem_count: Entity<ProblemCount>,
    /// Its word count and cursor position.
    file_info: Entity<FileInfo>,
    /// The outline panel is built in: list each tab's headings.
    outline_enabled: bool,
    /// The section last sent to it (`outline.rs`).
    section: Option<usize>,
    /// The markup's colors, for the Source highlighters; kept current on
    /// each render, so they follow the theme.
    colors: Rc<Cell<MarkupColors>>,
    /// Source shows spaces and tabs.
    whitespace: bool,
    /// Those of code, the same way.
    code_colors: Rc<RefCell<CodeColors>>,
    /// The lint's settings, to lint again when they change.
    linted_with: Option<mdi_core::LintSettings>,
    spelled_with: Option<mdi_core::SpellingSettings>,
    _spelling: Subscription,
    /// Redraws when the settings change (content zoom): the view reads
    /// its text size from them while rendering.
    _settings: Subscription,
}

impl EventEmitter<mdi_core::OutlineChanged> for MainArea {}
impl EventEmitter<mdi_core::SectionChanged> for MainArea {}
impl EventEmitter<mdi_core::TemplateWanted> for MainArea {}

impl MainArea {
    /// `folder`: the one that is open.
    pub fn new(folder: PathBuf, cx: &mut Context<Self>) -> Self {
        let this = cx.weak_entity();
        Self {
            folder,
            choose_first: false,
            problem_count: cx.new(|_| ProblemCount::new(this)),
            file_info: cx.new(|_| FileInfo::default()),
            focus: cx.focus_handle(),
            tabs: Vec::new(),
            loading: Vec::new(),
            loads: 0,
            closed: Vec::new(),
            active: 0,
            guest: None,
            dragged: None,
            picking: false,
            hovered_tab: None,
            menu_block: None,
            marked: None,
            replays: Vec::new(),
            save_after: None,
            deletes: None,
            error: None,
            prompting: false,
            settled: false,
            writing: Vec::new(),
            saved_flash: None,
            watcher: None,
            lint_configs: Default::default(),
            reading: None,
            outline_enabled: false,
            section: None,
            colors: Rc::new(Cell::new(colors::markup_colors(cx))),
            whitespace: UiState::is_on(Choice::Whitespace, cx),
            code_colors: Rc::new(RefCell::new(CodeColors::new(
                cx.theme().highlight_theme.clone(),
            ))),
            linted_with: lint::lint_settings(cx).cloned(),
            spelled_with: spelling::spelling_settings(cx).cloned(),
            _spelling: cx.observe_global::<Spelling>(Self::spelling_changed),
            _settings: cx.observe_global::<mdi_core::Settings>(|this, cx| {
                this.lint_settings_changed(cx);
                cx.notify();
            }),
        }
    }

    /// In every tab of the window, and at the next launch.
    fn toggle_whitespace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.whitespace = !self.whitespace;
        for tab in &self.tabs {
            tab.document.editor.update(cx, |state, cx| {
                state.set_show_whitespaces(self.whitespace, window, cx)
            });
        }
        UiState::save_choice(Choice::Whitespace, self.whitespace, cx);
    }

    /// Whether Source shows spaces and tabs, for the UI tests.
    #[doc(hidden)]
    pub fn shows_whitespace(&self) -> bool {
        self.whitespace
    }

    /// The active tab, if it is a markdown one.
    pub(crate) fn markdown_tab(&self) -> Option<&TabItem> {
        let tab = self.tabs.get(self.active)?;
        (tab.document.kind == FileKind::Markdown).then_some(tab)
    }

    /// The texts of the open files (cloning a rope is cheap). Not only those
    /// with unsaved changes: another program may have changed the file, and a
    /// search result opens in the text of the tab.
    pub fn open_texts(&self, cx: &App) -> Vec<(PathBuf, Rope)> {
        let tabs = self.tabs.iter();
        tabs.map(|t| {
            let text = t.document.editor.read(cx).text().clone();
            (t.real_path.clone(), text)
        })
        .collect()
    }

    /// Changes open files, one undo step each: they are left unsaved. The
    /// edits are for their present texts.
    pub fn edit_open(&mut self, files: EditOpenFiles, window: &mut Window, cx: &mut Context<Self>) {
        self.end_deletes(cx);
        for (path, edits) in files.0 {
            let Some(ix) = self.tabs.iter().position(|t| t.real_path == path) else {
                continue;
            };
            let editor = self.tabs[ix].document.editor.clone();
            let selected = editor.read(cx).selected_range();
            let selected = edits.map_offset(selected.start)..edits.map_offset(selected.end);
            edits.with_selection(selected).apply(&editor, window, cx);
            if ix == self.active {
                self.visual_edited(cx);
            }
        }
    }

    /// The index of the tab whose editor is `editor`.
    pub(crate) fn tab_of(&self, editor: &Entity<EditorState>) -> Option<usize> {
        self.tab_with(editor.entity_id())
    }

    pub(crate) fn tab_with(&self, editor: EntityId) -> Option<usize> {
        let mut tabs = self.tabs.iter();
        tabs.position(|t| t.document.editor.entity_id() == editor)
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
    /// it, for Visual mode to draw it.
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
        self.settled = false;
        let tab = &mut self.tabs[ix];
        tab.seen = after.clone();
        if let Some((start, old_end, new_end)) = edit {
            tab.document.note_edit(start, new_end, after);
            tab.parse.note_edit(start, new_end, after.len());
            self.lint_follow_edits(ix, [(start, old_end, new_end)], cx);
            self.spoken_follow_edit(ix, start, old_end, new_end);
        }
    }

    /// After the edits noted.
    fn edited(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.saved_flash = None;
        self.schedule_lint(ix, true, cx);
        self.schedule_word_count(ix, true, cx);
        // Before the next frame, which asks the parse for the colors.
        self.sync_parse(ix, true, cx);
        // The next key may come before that frame.
        self.update_visual_cursor(ix, cx);
        self.update_misspelled(ix, cx);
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
    /// the view catches up when it renders.
    fn parsed(&mut self, ix: usize, edited: bool, cx: &mut Context<Self>) {
        self.tabs[ix]
            .document
            .editor
            .update(cx, |_, cx| cx.notify());
        self.update_folds(ix, edited, cx);
        self.schedule_outline(ix, edited, cx);
        self.update_section(cx);
        cx.notify();
    }

    /// The active tab's editor.
    pub fn active_editor(&self) -> Option<&Entity<EditorState>> {
        self.tabs.get(self.active).map(|t| &t.document.editor)
    }

    /// Gives keyboard focus to the active tab's editor when it is shown,
    /// else to the main area itself: a hidden editor keeping the focus would
    /// leave no element to dispatch keys from.
    pub fn focus_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.focus_guest(window, cx) {
            return;
        }
        match self.tabs.get(self.active) {
            Some(tab) if tab.mode == ViewMode::Source => {
                let editor = tab.document.editor.clone();
                editor.update(cx, |state, cx| state.focus(window, cx));
            }
            Some(_) => {
                let view = self.tab_view(self.active, window, cx);
                window.focus(&view.focus_handle(cx), cx);
            }
            None => window.focus(&self.focus, cx),
        }
    }

    pub fn set_mode(&mut self, mode: ViewMode, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_guest(window, cx);
        self.end_deletes(cx);
        if let Some(tab) = self.tabs.get(self.active)
            && mode.available_for(tab.document.kind)
        {
            if mode != tab.mode {
                self.add_typed(self.active, window, cx);
                self.carry_place(window, cx);
                self.drop_replays(window, cx);
                // Selected before: the cursor may be elsewhere now.
                self.visual_unselect(cx);
            }
            self.tabs[self.active].mode = mode;
            self.focus_active(window, cx);
            self.update_section(cx);
            cx.notify();
        }
    }

    /// Visual mode, `locked` or not.
    pub fn show_visual(&mut self, locked: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.set_mode(ViewMode::Visual, window, cx);
        self.set_lock(locked, window, cx);
    }

    /// Locks the active tab's Visual mode against edits, or unlocks it; does
    /// nothing in Source, nor when a guest hides it.
    pub fn toggle_lock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.guest.is_none()
            && let Some(tab) = self.tabs.get(self.active)
        {
            self.set_lock(!tab.locked, window, cx);
        }
    }

    fn set_lock(&mut self, locked: bool, window: &mut Window, cx: &mut Context<Self>) {
        let changes = |tab: &TabItem| tab.mode == ViewMode::Visual && tab.locked != locked;
        if !self.tabs.get(self.active).is_some_and(changes) {
            return;
        }
        if self.add_typed(self.active, window, cx) {
            // The field goes.
            self.focus_active(window, cx);
        }
        self.end_deletes(cx);
        // An undo asked for just before must not wait for the unlocking.
        self.drop_replays(window, cx);
        if !locked {
            // Selected to read or copy: typing must not replace it.
            self.visual_unselect(cx);
        }
        self.tabs[self.active].locked = locked;
        // As the search panel set it.
        let editor = self.tabs[self.active].document.editor.clone();
        editor.update(cx, |state, cx| state.set_readonly(false, cx));
        self.update_visual_cursor(self.active, cx);
        self.update_section(cx);
        cx.notify();
    }

    /// From Visual to Source, or back; the lock stays as it is.
    pub fn switch_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get(self.active) {
            self.set_mode(tab.mode.other(), window, cx);
        }
    }

    pub fn activate(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if ix < self.tab_count() {
            self.leave_guest(window, cx);
            self.active = ix;
            self.active_changed(true, window, cx);
        } else {
            // The guest's own tab, which took the keyboard.
            self.focus_guest(window, cx);
        }
    }

    /// Puts a tab at another place and shows it, as Zed does. A file still
    /// being read and a guest keep theirs, after the others.
    fn move_tab(&mut self, from: usize, to: usize, window: &mut Window, cx: &mut Context<Self>) {
        if from >= self.tabs.len() {
            return;
        }
        let to = to.min(self.tabs.len() - 1);
        // The order is that of the ids: each place keeps its own.
        let ids: Vec<_> = self.tabs.iter().map(|tab| tab.id).collect();
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        for (tab, id) in self.tabs.iter_mut().zip(ids) {
            tab.id = id;
        }
        self.activate(to, window, cx);
    }

    pub fn activate_offset(&mut self, offset: isize, window: &mut Window, cx: &mut Context<Self>) {
        if self.tab_count() > 0 {
            let len = self.tab_count() as isize;
            // A guest is after the last tab.
            let from = match (&self.guest, offset > 0) {
                (None, _) => self.active as isize,
                (Some(_), true) => -1,
                (Some(_), false) => len,
            };
            let ix = (from + offset).rem_euclid(len) as usize;
            self.activate(ix, window, cx);
        }
    }

    fn render_mode_switcher(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = self.tabs.get(self.active);
        let shown = |_: &&TabItem| self.guest.is_none();
        let saved = self.saved_flash.is_some().then(|| {
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child("Saved")
        });
        let visual = tab.filter(shown).filter(|tab| tab.mode == ViewMode::Visual);
        let lock = visual.map(|tab| {
            let (icon, tooltip) = match tab.locked {
                true => (IconName::Lock, "Locked: click to edit"),
                false => (IconName::Pencil, "Editable: click to lock"),
            };
            Button::new("lock")
                .debug_selector(|| "lock".into())
                .ghost()
                .xsmall()
                .icon(Icon::new(icon))
                .selected(tab.locked)
                .tooltip_with_action(tooltip, &ToggleLock, None)
                .on_click(cx.listener(|this, _, window, cx| this.toggle_lock(window, cx)))
        });
        div()
            .flex()
            .items_center()
            .gap_1()
            .px_2()
            .children(saved)
            .children(ViewMode::ALL.into_iter().map(|mode| {
                let available = tab.is_some_and(|t| mode.available_for(t.document.kind));
                // The keys that do the same as a click.
                let (icon, action): (_, &dyn Action) = match mode {
                    ViewMode::Visual => (IconName::BookOpen, &SwitchViewMode),
                    ViewMode::Source => (IconName::Code, &ShowSource),
                };
                Button::new(mode.label())
                    .ghost()
                    .xsmall()
                    .icon(Icon::new(icon))
                    .tooltip_with_action(mode.label(), action, None)
                    .selected(tab.filter(shown).is_some_and(|t| t.mode == mode))
                    .disabled(!available)
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.set_mode(mode, window, cx)),
                    )
            }))
            // Its place is kept in Source: the others do not move.
            .child(div().size_5().children(lock))
    }
}

impl Render for MainArea {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.colors.set(colors::markup_colors(cx));
        let theme = &cx.theme().highlight_theme;
        if !self.code_colors.borrow().are_of(theme) {
            self.code_colors.replace(CodeColors::new(theme.clone()));
            self.mark_problems(cx);
        }
        self.update_view(window, cx);
        self.update_found(window, cx);
        // Tab switches, closes, mode changes all redraw this.
        self.sync_problem_count(cx);
        self.sync_file_info(cx);
        let notice = match self.guest {
            Some(_) => None,
            None => self.render_notice(cx),
        };
        let theme = cx.theme();
        let (bg, danger, drop_target) = (theme.background, theme.danger, theme.drop_target);

        let content: AnyElement = if let Some(guest) = &self.guest {
            guest.view.clone().into_any_element()
        } else if let Some(tab) = self.tabs.get(self.active) {
            views::render(tab, self.has_replays(), window, cx)
        } else {
            let msg = match (self.active_loading(), &self.error) {
                (Some(loading), _) => loading.message(),
                (None, Some(err)) => err.clone(),
                (None, None) => "Open a file from the tree (Ctrl+B)".into(),
            };
            shared::ui::placeholder(msg, cx).into_any_element()
        };
        let banner = (self.tab_count() > 0)
            .then(|| self.error.clone())
            .flatten()
            .map(|err| {
                let close = cx.listener(|this, _, _, cx| {
                    this.error = None;
                    cx.notify();
                });
                let close = Button::new("close-error").ghost().xsmall().on_click(close);
                div()
                    .flex()
                    .items_start()
                    .gap_2()
                    .px_3()
                    .py_1()
                    .text_sm()
                    .text_color(danger)
                    .child(div().flex_1().min_w_0().child(err))
                    .child(
                        close
                            .icon(IconName::Close)
                            .debug_selector(|| "close-error".into()),
                    )
            });

        let tab_bar = TabBar::new("main-tabs")
            .small()
            .selected_index(match self.guest {
                Some(_) => self.tab_count(),
                None => self.active,
            })
            .children(self.tabs.iter().map(|t| {
                let which = Shown::Tab(t.document.editor.entity_id());
                close_button::tab(
                    t.document.file_name(),
                    t.document.dirty,
                    Some(which),
                    self,
                    cx,
                )
            }))
            .children(self.loading.iter().map(|l| {
                close_button::tab(l.file_name(), false, Some(Shown::Loading(l.id)), self, cx)
            }))
            .children(self.guest.iter().map(|g| {
                close_button::tab(g.title.clone(), false, None, self, cx)
                    .debug_selector(|| "guest-tab".into())
            }))
            .suffix(self.render_mode_switcher(cx))
            .on_click(cx.listener(|this, ix: &usize, window, cx| this.activate(*ix, window, cx)))
            .context_menu({
                let this = cx.weak_entity();
                move |ix, menu, _, cx| Self::tab_menu(&this, ix, menu, cx)
            })
            .on_reorder({
                let this = cx.weak_entity();
                move |from, to, window, cx| {
                    this.update(cx, |this, cx| this.move_tab(from, to, window, cx))
                        .ok();
                }
            });

        div()
            .track_focus(&self.focus)
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .bg(bg)
            .child(tab_bar)
            .children(banner)
            .children(notice)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(content)
                    .relative()
                    .when(self.drop_shown(cx), |d| d.bg(drop_target))
                    .on_drag_move(cx.listener(Self::files_dragged))
                    .child(dropped::catcher(cx.weak_entity())),
            )
            .when(std::mem::take(&mut self.choose_first), |d| {
                d.child(spelling::choose_first())
            })
    }
}
