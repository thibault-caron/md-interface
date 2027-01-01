//! Opening files: read off the UI thread, so a slow drive doesn't freeze the
//! window. The tab shows at once, empty; it takes a `TabItem` (which needs
//! the text) only once the file is read.

use mdi_core::{DefaultMode, LoadedFile, Settings, TabState};

use super::*;

/// How long a file may take to be read before its tab says "Loading".
const SLOW: Duration = Duration::from_millis(200);

/// A file being read, shown as a tab. Dropping it forgets the file.
pub(crate) struct Loading {
    pub(crate) id: usize,
    path: PathBuf,
    /// Where to go once it is read.
    place: Option<Place>,
    /// The tab shown before, to go back to if the file can't be read.
    from: Option<Shown>,
    /// Reading takes long enough to say so.
    slow: bool,
    _tasks: [Task<()>; 2],
}

impl Loading {
    pub(crate) fn file_name(&self) -> String {
        shared::path::name(&self.path)
    }

    /// For a session saved before it is read.
    pub(crate) fn state(&self) -> TabState {
        let state = self.place.as_ref().and_then(Place::state);
        state.cloned().unwrap_or_else(|| TabState {
            path: self.path.clone(),
            selection: 0..0,
            top: 0,
        })
    }

    pub(crate) fn message(&self) -> SharedString {
        match self.slow {
            true => format!("Loading {}...", self.file_name()).into(),
            false => "".into(),
        }
    }
}

/// A place in a file to open.
pub(crate) enum Place {
    /// A line (from 0) and the bytes to select in it.
    Match(usize, Range<usize>),
    /// The `#anchor` of a link, for Visual.
    Anchor(String),
    /// Where it was in a session.
    Restored(TabState),
    /// The same for a tab closed: says so if the file is gone.
    Reopened(TabState),
}

impl Place {
    fn state(&self) -> Option<&TabState> {
        match self {
            Self::Restored(state) | Self::Reopened(state) => Some(state),
            _ => None,
        }
    }
}

/// What the active tab is, whatever its index becomes.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Shown {
    Tab(EntityId),
    Loading(usize),
}

impl MainArea {
    /// Opens `path` in a new tab, or focuses its tab if already open.
    pub fn open(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.open_at(path, None, window, cx);
    }

    /// Opens a file; at a place in it, if any: selects it in Source, scrolls
    /// the view to it.
    pub fn open_match(&mut self, found: OpenMatch, window: &mut Window, cx: &mut Context<Self>) {
        let place = found.place.map(|(line, range)| Place::Match(line, range));
        self.open_at(found.path, place, window, cx);
    }

    pub(crate) fn open_at(
        &mut self,
        path: PathBuf,
        place: Option<Place>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.leave_guest(window, cx);
        // Paths compared as they are: resolving them reads the disk. Another
        // spelling of an open file is found once it is read.
        if let Some(ix) = self.tabs.iter().position(|t| t.is_of(&path)) {
            self.active = ix;
            self.active_changed(true, window, cx);
            self.go_to(place, window, cx);
            return;
        }
        if let Some(l) = self.loading.iter().position(|l| l.path == path) {
            self.loading[l].place = place.or(self.loading[l].place.take());
            self.active = self.tabs.len() + l;
        } else {
            self.error = None;
            let from = self.shown();
            let id = self.loads;
            self.loads += 1;
            let loading = self.load(id, path, place, from, window, cx);
            self.loading.push(loading);
            self.active = self.tab_count() - 1;
        }
        self.active_changed(true, window, cx);
    }

    /// Starts reading a file, for the tab `id`.
    pub(crate) fn load(
        &self,
        id: usize,
        path: PathBuf,
        place: Option<Place>,
        from: Option<Shown>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Loading {
        let read = cx.background_spawn({
            let path = path.clone();
            async move { LoadedFile::read(&path).map(|f| (f, shared::path::canonical(&path))) }
        });
        let load = cx.spawn_in(window, async move |this, cx| {
            let file = read.await;
            this.update_in(cx, |this, window, cx| this.loaded(id, file, window, cx))
                .ok();
        });
        let slow = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SLOW).await;
            this.update(cx, |this, cx| {
                if let Some(loading) = this.loading.iter_mut().find(|l| l.id == id) {
                    loading.slow = true;
                    cx.notify();
                }
            })
            .ok();
        });
        Loading {
            id,
            path,
            place,
            from,
            slow: false,
            _tasks: [load, slow],
        }
    }

    /// Files have another path now: those being read are read there.
    pub(crate) fn loading_moved(
        &mut self,
        moved: impl Fn(&std::path::Path) -> Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for l in 0..self.loading.len() {
            let loading = &mut self.loading[l];
            if let Some(path) = moved(&loading.path) {
                let (id, place, from) = (loading.id, loading.place.take(), loading.from);
                self.loading[l] = self.load(id, path, place, from, window, cx);
            }
        }
    }

    /// The file of the loading tab `id` is read, or can't be.
    fn loaded(
        &mut self,
        id: usize,
        file: std::io::Result<(LoadedFile, PathBuf)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(l) = self.loading.iter().position(|l| l.id == id) else {
            return;
        };
        let shown = self.shown();
        let is_shown = shown == Some(Shown::Loading(id));
        // The keyboard may have gone to a panel meanwhile: it stays there.
        let has_keyboard = self.focus.is_focused(window);
        let loading = self.loading.remove(l);
        let read = file.is_ok();
        let tab = match file {
            Ok((file, real_path)) => {
                let open = self.tabs.iter().position(|t| t.real_path == real_path);
                let ix = open.unwrap_or_else(|| {
                    let ix = self.add_tab(id, loading.path, real_path, file, window, cx);
                    if let Some(state) = loading.place.as_ref().and_then(Place::state) {
                        self.tabs[ix].restored = Some(state.clone());
                    }
                    // Only Visual goes to an anchor.
                    if let Some(Place::Anchor(_)) = loading.place
                        && ViewMode::Visual.available_for(self.tabs[ix].document.kind)
                    {
                        self.tabs[ix].mode = ViewMode::Visual;
                    }
                    ix
                });
                Some(Shown::Tab(self.tabs[ix].document.editor.entity_id()))
            }
            // A file gone since the session.
            Err(err)
                if err.kind() == std::io::ErrorKind::NotFound
                    && matches!(loading.place, Some(Place::Restored(_))) =>
            {
                loading.from
            }
            Err(err) => {
                shared::ui::warn(format!("{}: {err}", loading.path.display()), window, cx);
                loading.from
            }
        };
        self.forget_loading(id, tab);
        self.show(if is_shown { tab } else { shown });
        if is_shown {
            let focused = window.focused(cx);
            self.active_changed(has_keyboard, window, cx);
            if read {
                self.go_to(loading.place, window, cx);
            }
            // Going to a place takes the keyboard.
            if !has_keyboard && let Some(focused) = focused {
                window.focus(&focused, cx);
            }
        }
        cx.notify();
    }

    /// Adds the tab of a file read, in the order they were opened; returns
    /// its index.
    fn add_tab(
        &mut self,
        id: usize,
        path: PathBuf,
        real_path: PathBuf,
        file: LoadedFile,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        let document = Document::new(path, file, window, cx);
        if self.whitespace {
            let editor = document.editor.clone();
            editor.update(cx, |state, cx| state.set_show_whitespaces(true, window, cx));
        }
        let parse = SharedParse::default();
        let spoken = Rc::<Cell<_>>::default();
        if document.kind == FileKind::Markdown {
            let colors = (self.colors.clone(), self.code_colors.clone());
            let (from, spoken) = (parse.clone(), spoken.clone());
            views::highlight::install(&document.editor, from, colors, spoken, cx);
            views::footnote_hover::install(&document.editor, parse.clone(), cx);
        }
        let changes = cx.subscribe(&document.editor, Self::on_editor_event);
        let markdown = document.kind == FileKind::Markdown;
        let cursor = cx.observe(&document.editor, move |this, editor, cx| {
            this.sync_file_info(cx);
            if markdown {
                this.unfold_for_cursor(&editor, cx);
                this.lint_popup_follow_cursor(editor, cx);
                this.update_section(cx);
            }
        });
        let default = cx.try_global::<Settings>().map(|s| s.default_mode);
        let default = default.unwrap_or_default();
        let source =
            default == DefaultMode::Source || !ViewMode::Visual.available_for(document.kind);
        let shown = self.shown();
        let ix = self.tabs.partition_point(|t| t.id < id);
        let tab = TabItem {
            id,
            mode: match source {
                true => ViewMode::Source,
                false => ViewMode::Visual,
            },
            locked: default != DefaultMode::Visual,
            seen: document.editor.read(cx).text().clone(),
            document,
            real_path,
            parse,
            spoken,
            view: None,
            source_row: None,
            unfolded_for: Default::default(),
            folding: None,
            restored: None,
            lint: lint::Lint::default(),
            outline: outline::Outline::default(),
            word_count: Default::default(),
            disk: Default::default(),
            save: None,
            _changes: changes,
            _cursor: cursor,
        };
        self.tabs.insert(ix, tab);
        self.watch_folders(cx);
        self.show(shown);
        self.schedule_lint(ix, false, cx);
        self.schedule_word_count(ix, false, cx);
        self.sync_parse(ix, false, cx);
        ix
    }

    /// Goes to `place` in the active tab.
    fn go_to(&mut self, place: Option<Place>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        match place {
            Some(Place::Match(line, range)) => {
                let editor = tab.document.editor.clone();
                let start = editor.read(cx).text().line_start_offset(line);
                // Not where a session or Visual was.
                self.tabs[self.active].source_row = None;
                self.reveal(start + range.start, window, cx);
                if self.tabs[self.active].mode == ViewMode::Source {
                    let range = start + range.start..start + range.end;
                    editor.update(cx, |state, cx| state.set_selected_range(range, cx));
                }
            }
            // Only Visual goes there.
            Some(Place::Anchor(anchor)) if ViewMode::Visual.available_for(tab.document.kind) => {
                if tab.mode != ViewMode::Visual {
                    self.set_mode(ViewMode::Visual, window, cx);
                }
                let view = self.tab_view(self.active, window, cx);
                view.update(cx, |view, _| view.scroll_to_anchor(&anchor));
            }
            _ => {}
        }
    }

    /// The keyboard was given back to what had it. If that was a tab with its
    /// file still being read, and it is read now, gives it to its view.
    pub fn focus_given_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.get(self.active).is_some() && self.focus.is_focused(window) {
            self.focus_active(window, cx);
        }
    }

    /// Closes the tab of a file still being read.
    pub(crate) fn close_loading(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = self.loading.iter().position(|l| l.id == id) else {
            return;
        };
        let has_keyboard = self.has_keyboard(window, cx);
        let shown = self.shown();
        let loading = self.loading.remove(at);
        self.remember_closed(id, loading.state());
        self.forget_loading(id, loading.from);
        if shown == Some(Shown::Loading(id)) {
            self.show(loading.from);
            self.active_changed(has_keyboard, window, cx);
        } else {
            self.show(shown);
            cx.notify();
        }
    }

    /// The loading tab `id` is now `tab`: those opened over it go back there.
    fn forget_loading(&mut self, id: usize, tab: Option<Shown>) {
        for loading in &mut self.loading {
            if loading.from == Some(Shown::Loading(id)) {
                loading.from = tab;
            }
        }
    }

    /// After another tab became the active one. `focus`: give it the
    /// keyboard.
    pub(crate) fn active_changed(
        &mut self,
        focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Undos wait for a frame of their tab in Visual mode: it may not come.
        self.drop_replays(window, cx);
        self.saved_flash = None;
        self.go_to_restored(window, cx);
        if focus {
            self.focus_active(window, cx);
        }
        self.emit_outline(None, cx);
        cx.notify();
    }

    /// Whether the keyboard is in a tab, not in a panel or a prompt.
    pub(crate) fn has_keyboard(&self, window: &Window, cx: &App) -> bool {
        let Some(focused) = window.focused(cx) else {
            return true;
        };
        if self.guest_has_keyboard(window, cx) {
            return true;
        }
        // A view not drawn yet is not known to be inside.
        let view = self.tabs.get(self.active).and_then(|tab| match tab.mode {
            ViewMode::Source => Some(tab.document.editor.read(cx).focus_handle(cx)),
            _ => Some(tab.view.as_ref()?.entity.read(cx).focus_handle(cx)),
        });
        self.focus.contains(&focused, window) || self.focus == focused || view == Some(focused)
    }

    pub(crate) fn is_open(&self, path: &std::path::Path) -> bool {
        let loading = self.loading.iter().any(|l| l.path == path);
        loading || self.tabs.iter().any(|t| t.is_of(path))
    }

    /// The tabs, those of files being read included.
    pub(crate) fn tab_count(&self) -> usize {
        self.tabs.len() + self.loading.len()
    }

    pub(crate) fn active_loading(&self) -> Option<&Loading> {
        self.loading.get(self.active.checked_sub(self.tabs.len())?)
    }

    pub(crate) fn shown(&self) -> Option<Shown> {
        match self.tabs.get(self.active) {
            Some(tab) => Some(Shown::Tab(tab.document.editor.entity_id())),
            None => self.active_loading().map(|l| Shown::Loading(l.id)),
        }
    }

    /// Makes `shown` the active tab, or the nearest one if it is gone.
    pub(crate) fn show(&mut self, shown: Option<Shown>) {
        let ix = shown.and_then(|shown| match shown {
            Shown::Tab(editor) => self.tab_with(editor),
            Shown::Loading(id) => {
                let l = self.loading.iter().position(|l| l.id == id)?;
                Some(self.tabs.len() + l)
            }
        });
        let last = self.tab_count().saturating_sub(1);
        self.active = ix.unwrap_or(self.active).min(last);
    }
}
