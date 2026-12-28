//! Opening files: read off the UI thread, so a slow drive doesn't freeze the
//! window. The tab shows at once, empty; it takes a `TabItem` (which needs
//! the text) only once the file is read.

use mdi_core::LoadedFile;

use super::*;

/// How long a file may take to be read before its tab says "Loading".
const SLOW: Duration = Duration::from_millis(200);

/// A file being read, shown as a tab. Dropping it forgets the file.
pub(crate) struct Loading {
    id: usize,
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
        let name = self.path.file_name().unwrap_or(self.path.as_os_str());
        name.to_string_lossy().into_owned()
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
    /// The `#anchor` of a link, for the Preview.
    Anchor(String),
}

/// What the active tab is, whatever its index becomes.
#[derive(Clone, Copy, PartialEq)]
enum Shown {
    Tab(EntityId),
    Loading(usize),
}

impl MainArea {
    /// Opens `path` in a new tab, or focuses its tab if already open.
    pub fn open(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.open_at(path, None, window, cx);
    }

    /// Opens a search result: selects it in Source, scrolls the Preview to
    /// it.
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
        // Paths compared as they are: resolving them reads the disk. Another
        // spelling of an open file is found once it is read.
        let open = |t: &TabItem| t.document.path == path || t.real_path == path;
        if let Some(ix) = self.tabs.iter().position(open) {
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
            self.loading.push(Loading {
                id,
                path,
                place,
                from,
                slow: false,
                _tasks: [load, slow],
            });
            self.active = self.tab_count() - 1;
        }
        self.active_changed(true, window, cx);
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
                let ix =
                    open.unwrap_or_else(|| self.add_tab(loading.path, real_path, file, window, cx));
                Some(Shown::Tab(self.tabs[ix].document.editor.entity_id()))
            }
            Err(err) => {
                self.error = Some(format!("{}: {err}", loading.path.display()).into());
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

    /// Adds the tab of a file read; returns its index.
    fn add_tab(
        &mut self,
        path: PathBuf,
        real_path: PathBuf,
        file: LoadedFile,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        let document = Document::new(path, file, window, cx);
        let parse = SharedParse::default();
        if document.kind == FileKind::Markdown {
            views::highlight::install(&document.editor, parse.clone(), self.colors.clone(), cx);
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
            real_path,
            parse,
            preview: None,
            source_row: None,
            lint: lint::Lint::default(),
            outline: outline::Outline::default(),
            save: None,
            _changes: changes,
            _cursor: cursor,
        });
        let ix = self.tabs.len() - 1;
        self.schedule_lint(ix, false, cx);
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
                self.reveal(start + range.start, window, cx);
                if self.tabs[self.active].mode == ViewMode::Source {
                    let range = start + range.start..start + range.end;
                    editor.update(cx, |state, cx| state.set_selected_range(range, cx));
                }
            }
            Some(Place::Anchor(anchor)) if tab.shows_preview() => {
                let view = self.preview(self.active, window, cx);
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

    /// Closes the active tab if its file is still being read.
    pub(crate) fn close_loading(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_loading().is_none() {
            return;
        }
        let loading = self.loading.remove(self.active - self.tabs.len());
        self.forget_loading(loading.id, loading.from);
        self.show(loading.from);
        self.active_changed(true, window, cx);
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
        // Undos wait for a frame of their tab in Live mode: it may not come.
        self.drop_replays(window, cx);
        self.saved_flash = None;
        if focus {
            self.focus_active(window, cx);
        }
        self.emit_outline(cx);
        cx.notify();
    }

    /// Whether the keyboard is in a tab, not in a panel or a prompt.
    pub(crate) fn has_keyboard(&self, window: &Window, cx: &App) -> bool {
        let Some(focused) = window.focused(cx) else {
            return true;
        };
        // A view not drawn yet is not known to be inside.
        let view = self.tabs.get(self.active).and_then(|tab| match tab.mode {
            ViewMode::Source => Some(tab.document.editor.read(cx).focus_handle(cx)),
            _ => Some(tab.preview.as_ref()?.view.read(cx).focus_handle(cx)),
        });
        self.focus.contains(&focused, window) || self.focus == focused || view == Some(focused)
    }

    /// The tabs, those of files being read included.
    pub(crate) fn tab_count(&self) -> usize {
        self.tabs.len() + self.loading.len()
    }

    pub(crate) fn active_loading(&self) -> Option<&Loading> {
        self.loading.get(self.active.checked_sub(self.tabs.len())?)
    }

    fn shown(&self) -> Option<Shown> {
        match self.tabs.get(self.active) {
            Some(tab) => Some(Shown::Tab(tab.document.editor.entity_id())),
            None => self.active_loading().map(|l| Shown::Loading(l.id)),
        }
    }

    /// Makes `shown` the active tab, or the nearest one if it is gone.
    fn show(&mut self, shown: Option<Shown>) {
        let ix = shown.and_then(|shown| match shown {
            Shown::Tab(editor) => self
                .tabs
                .iter()
                .position(|t| t.document.editor.entity_id() == editor),
            Shown::Loading(id) => {
                let l = self.loading.iter().position(|l| l.id == id)?;
                Some(self.tabs.len() + l)
            }
        });
        let last = self.tab_count().saturating_sub(1);
        self.active = ix.unwrap_or(self.active).min(last);
    }
}
