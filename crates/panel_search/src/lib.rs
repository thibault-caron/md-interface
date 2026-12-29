//! Search and replace in the open folder: a field, and the matching lines by
//! file. The
//! search itself is `mdi_search`; nothing runs unless the field has text
//! and was just typed in or focused.

mod replace;

use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use gpui_kit::assets::IconName;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::input::{Input, InputEvent, InputState, Rope};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use mdi_core::{EditOpenFiles, OpenMatch, Panel, Writing, actions::ToggleSearch};
use mdi_search::{LineMatch, Matches, Query, Results};

use replace::{Replace, changed_line, files};

pub const PANEL_ID: &str = "search";
/// Set around the panel; its keys use `SearchPanel > Input` so they beat
/// the field's own Up/Down/Enter/Escape.
pub const KEY_CONTEXT: &str = "SearchPanel";
pub const INPUT_CONTEXT: &str = "SearchPanel > Input";

actions!(
    search_panel,
    [SelectPrev, SelectNext, Confirm, Dismiss, NextField]
);

/// Quiet time after typing before searching.
const DEBOUNCE: Duration = Duration::from_millis(150);
/// Shorter searches would list nearly every file.
const MIN_CHARS: usize = 2;

/// The texts of the open files.
type OpenTexts = Box<dyn Fn(&App) -> Vec<(PathBuf, Rope)>>;

/// What the list shows.
enum Found {
    ToOpen(Results),
    ToReplace(Matches),
}

impl Found {
    /// Each file with how many rows are under it.
    fn files(&self) -> Vec<usize> {
        match self {
            Self::ToOpen(found) => found.files.iter().map(|f| f.lines.len()).collect(),
            Self::ToReplace(found) => found.files.iter().map(|f| f.matches.len()).collect(),
        }
    }

    /// A file's path, and the number shown next to it.
    fn file(&self, ix: usize) -> (&Path, usize) {
        match self {
            Self::ToOpen(found) => (&found.files[ix].path, found.files[ix].line_count),
            Self::ToReplace(found) => (&found.files[ix].path, found.files[ix].matches.len()),
        }
    }

    /// `None` for a file found by its name only.
    fn line(&self, file: usize, line: usize) -> Option<&LineMatch> {
        match self {
            Self::ToOpen(found) => found.files[file].lines.get(line),
            Self::ToReplace(found) => found.files[file].matches.get(line).map(|m| &m.line),
        }
    }
}

/// A row of the list, by index in the results.
#[derive(Clone, Copy)]
enum Row {
    File(usize),
    Line(usize, usize),
}

pub struct SearchPanel {
    root: PathBuf,
    input: Entity<InputState>,
    open: OpenTexts,
    /// `None`: nothing searched.
    found: Option<Found>,
    replace: Replace,
    rows: Vec<Row>,
    selected: usize,
    scroll: UniformListScrollHandle,
    /// Dropping it stops the search.
    running: Option<Running>,
    /// Enter was pressed while searching: open the first match when done.
    open_when_done: bool,
    _input_events: [Subscription; 2],
}

struct Running {
    cancelled: Arc<AtomicBool>,
    _task: Task<()>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

impl EventEmitter<OpenMatch> for SearchPanel {}
impl EventEmitter<EditOpenFiles> for SearchPanel {}

impl EventEmitter<Writing> for SearchPanel {}

impl SearchPanel {
    /// `open` gives the open files' texts: those on disk may differ.
    pub fn new(
        root: PathBuf,
        open: impl Fn(&App) -> Vec<(PathBuf, Rope)> + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search in folder"));
        let events = cx.subscribe(&input, |this, _, event, cx| match event {
            InputEvent::Change => this.start(DEBOUNCE, true, cx),
            // Files may have changed since the last search.
            // But that would put back the matches left out.
            InputEvent::Focus if this.replace.left_out.is_empty() => {
                this.start(Duration::ZERO, false, cx)
            }
            _ => {}
        });
        let with = cx.new(|cx| InputState::new(window, cx).placeholder("Replace with"));
        // The list shows the new text.
        let with_events = cx.subscribe(&with, |_, _, event, cx| {
            if let InputEvent::Change = event {
                cx.notify();
            }
        });
        Self {
            root,
            input,
            open: Box::new(open),
            found: None,
            replace: Replace {
                shown: false,
                with,
                left_out: HashSet::new(),
                busy: false,
                done: None,
            },
            rows: Vec::new(),
            selected: 0,
            scroll: UniformListScrollHandle::new(),
            running: None,
            open_when_done: false,
            _input_events: [events, with_events],
        }
    }

    /// Searches after `delay`, instead of any search still running. The
    /// last results stay until then. `typed`: another search, not the same
    /// again, so the selection goes back to the top.
    fn start(&mut self, delay: Duration, typed: bool, cx: &mut Context<Self>) {
        self.running = None;
        self.open_when_done = false;
        let text = self.input.read(cx).value();
        let replace = self.replace.shown;
        let query = match replace {
            true => Query::exact(&text),
            false => Query::parse(&text),
        };
        self.replace.done = (replace && query.has_several())
            .then(|| "To replace several words, put them in \"quotes\"".into());
        if text.trim().chars().count() < MIN_CHARS
            || query.is_empty()
            || query.has_several() && replace
        {
            self.show(None, true, cx);
            return;
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        let cancel = cancelled.clone();
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let Ok((root, open)) =
                this.read_with(cx, |this, cx| (this.root.clone(), (this.open)(cx)))
            else {
                return;
            };
            let search = cx.background_spawn(async move {
                let open: HashMap<PathBuf, String> = open
                    .into_iter()
                    .map(|(path, text)| (path, text.to_string()))
                    .collect();
                match replace {
                    true => Found::ToReplace(mdi_search::find(&root, &query, &open, &cancel)),
                    false => Found::ToOpen(mdi_search::search(&root, &query, &open, &cancel)),
                }
            });
            let found = search.await;
            this.update(cx, |this, cx| {
                this.show(Some(found), typed, cx);
                // Last: this drops the task that runs this code.
                this.running = None;
            })
            .ok();
        });
        self.running = Some(Running {
            cancelled,
            _task: task,
        });
        cx.notify();
    }

    fn show(&mut self, found: Option<Found>, to_top: bool, cx: &mut Context<Self>) {
        self.rows.clear();
        self.replace.left_out.clear();
        for (ix, lines) in found.iter().flat_map(Found::files).enumerate() {
            self.rows.push(Row::File(ix));
            self.rows.extend((0..lines).map(|line| Row::Line(ix, line)));
        }
        self.found = found;
        if to_top {
            self.selected = 0;
            self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        } else {
            self.selected = self.selected.min(self.rows.len().saturating_sub(1));
        }
        if std::mem::take(&mut self.open_when_done) {
            self.open(self.selected, cx);
        }
        cx.notify();
    }

    fn select(&mut self, delta: isize, cx: &mut Context<Self>) {
        let count = self.rows.len() as isize;
        if count > 0 {
            self.selected = (self.selected as isize + delta).rem_euclid(count) as usize;
            self.scroll
                .scroll_to_item(self.selected, ScrollStrategy::Center);
            cx.notify();
        }
    }

    /// Whether one of its fields has the keyboard.
    pub fn has_keyboard(&self, window: &Window, cx: &App) -> bool {
        let fields = [&self.input, &self.replace.with];
        fields
            .iter()
            .any(|field| field.read(cx).focus_handle(cx).is_focused(window))
    }

    fn in_replace_field(&self, window: &Window, cx: &App) -> bool {
        let field = self.replace.with.read(cx);
        field.focus_handle(cx).is_focused(window)
    }

    fn next_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.replace.shown {
            return cx.propagate();
        }
        let field = match self.in_replace_field(window, cx) {
            true => &self.input,
            false => &self.replace.with,
        };
        let focus = field.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
    }

    fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.replace.shown {
            true => self.hide_replace(window, cx),
            // The panel has the keyboard, so this hides it.
            false => window.dispatch_action(Box::new(ToggleSearch), cx),
        }
    }

    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.in_replace_field(window, cx) {
            self.replace_all(window, cx);
        } else if self.running.is_some() {
            self.open_when_done = true;
        } else {
            self.open(self.selected, cx);
        }
    }

    /// Opens a row's file at its line; a file's row, at its first match.
    fn open(&mut self, row: usize, cx: &mut Context<Self>) {
        let (Some(found), Some(&row)) = (&self.found, self.rows.get(row)) else {
            return;
        };
        let (file, line) = match row {
            Row::File(file) => (file, 0),
            Row::Line(file, line) => (file, line),
        };
        let place = found.line(file, line);
        cx.emit(OpenMatch {
            path: found.file(file).0.to_path_buf(),
            place: place.map(|l| (l.line, l.range.clone())),
        });
    }

    fn render_rows(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let with = self.replace.with.read(cx).value();
        let theme = cx.theme();
        let changed = (theme.danger, theme.success);
        let (hover, muted) = (theme.accent, theme.muted_foreground);
        let highlight = HighlightStyle {
            background_color: Some(theme.selection),
            ..Default::default()
        };
        let Some(found) = &self.found else {
            return Vec::new();
        };
        range
            .filter_map(|ix| {
                let row = *self.rows.get(ix)?;
                let content = match row {
                    Row::File(file) => {
                        let (path, count) = found.file(file);
                        let relative = path.strip_prefix(&self.root).unwrap_or(path);
                        let name = relative.file_name().unwrap_or_default().to_string_lossy();
                        let folder = relative.parent().unwrap_or(Path::new(""));
                        div()
                            .flex()
                            .w_full()
                            .gap_2()
                            .children(self.include_box(file, None, cx))
                            .child(div().flex_shrink_0().child(name.into_owned()))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(muted)
                                    .child(folder.to_string_lossy().into_owned()),
                            )
                            .when(count > 0, |d| {
                                d.child(
                                    div()
                                        .flex_shrink_0()
                                        .text_color(muted)
                                        .child(count.to_string()),
                                )
                            })
                    }
                    Row::Line(file, ix) => {
                        let line = found.line(file, ix)?;
                        let replaced = matches!(found, Found::ToReplace(_))
                            && !self.replace.left_out.contains(&(file, ix));
                        let text = match line.highlights.first() {
                            Some(one) if replaced => {
                                changed_line(&line.excerpt, one.clone(), &with, changed)
                            }
                            _ => {
                                let marks = line.highlights.iter().map(|r| (r.clone(), highlight));
                                StyledText::new(line.excerpt.clone())
                                    .with_highlights(marks.collect::<Vec<_>>())
                            }
                        };
                        div()
                            .flex()
                            .w_full()
                            .pl_3()
                            .gap_2()
                            .children(self.include_box(file, Some(ix), cx))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(muted)
                                    .child(text),
                            )
                    }
                };
                Some(
                    div()
                        .id(ix)
                        .flex()
                        .w_full()
                        .h(px(22.))
                        .items_center()
                        .px_2()
                        .text_sm()
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover))
                        .when(ix == self.selected, |d| d.bg(hover))
                        .child(content)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.selected = ix;
                            this.open(ix, cx);
                            cx.notify();
                        })),
                )
            })
            .collect()
    }

    /// The line under the fields.
    fn summary(&self) -> Option<String> {
        if let Some(text) = &self.replace.done {
            return Some(text.clone());
        }
        let results = match self.found.as_ref()? {
            Found::ToOpen(results) => results,
            Found::ToReplace(found) => return Some(self.replace_summary(found)),
        };
        Some(match (results.file_count, results.files.len()) {
            (0, _) => "No results".into(),
            (all, shown) if shown < all => format!("{all} files, the best {shown} shown"),
            (all, _) => files(all),
        })
    }
}

impl Panel for SearchPanel {
    fn panel_id(&self) -> &'static str {
        PANEL_ID
    }
    fn title(&self) -> SharedString {
        "Search".into()
    }
    fn icon(&self) -> IconName {
        IconName::Search
    }
    fn toggle_action(&self) -> Box<dyn Action> {
        Box::new(ToggleSearch)
    }
    fn keyboard_focus(&self, cx: &App) -> Option<FocusHandle> {
        Some(self.input.read(cx).focus_handle(cx))
    }
}

impl Render for SearchPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        div()
            .id("search-panel")
            .key_context(KEY_CONTEXT)
            .on_action(cx.listener(|this, _: &SelectPrev, _, cx| this.select(-1, cx)))
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.select(1, cx)))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| this.confirm(window, cx)))
            .on_action(cx.listener(|this, _: &Dismiss, window, cx| this.dismiss(window, cx)))
            .on_action(cx.listener(|this, _: &NextField, window, cx| this.next_field(window, cx)))
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .p_2()
                    .child(div().flex_1().min_w_0().child(Input::new(&self.input)))
                    .child(self.replace_toggle(cx)),
            )
            .children(self.replace.shown.then(|| self.replace_row(cx)))
            .children(
                self.summary()
                    .map(|text| div().px_2().pb_1().text_xs().text_color(muted).child(text)),
            )
            .child(
                div().flex_1().min_h_0().child(
                    uniform_list(
                        "search-rows",
                        self.rows.len(),
                        cx.processor(|this, range: Range<usize>, _, cx| {
                            this.render_rows(range, cx)
                        }),
                    )
                    .track_scroll(&self.scroll)
                    .size_full(),
                ),
            )
    }
}
