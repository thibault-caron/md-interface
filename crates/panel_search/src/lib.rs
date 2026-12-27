//! Search in the open folder: a field, and the matching lines by file. The
//! search itself is `mdi_search`; nothing runs unless the field has text
//! and was just typed in or focused.

use std::{
    collections::HashMap,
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
use mdi_core::{OpenMatch, Panel, actions::ToggleSearch};
use mdi_search::{Query, Results};

pub const PANEL_ID: &str = "search";
/// Set around the panel; its keys use `SearchPanel > Input` so they beat
/// the field's own Up/Down/Enter/Escape.
pub const KEY_CONTEXT: &str = "SearchPanel";
pub const INPUT_CONTEXT: &str = "SearchPanel > Input";

actions!(search_panel, [SelectPrev, SelectNext, Confirm, Dismiss]);

/// Quiet time after typing before searching.
const DEBOUNCE: Duration = Duration::from_millis(150);
/// Shorter searches would list nearly every file.
const MIN_CHARS: usize = 2;

/// The texts of the open files with unsaved changes.
type Unsaved = Box<dyn Fn(&App) -> Vec<(PathBuf, Rope)>>;

/// A row of the list, by index in the results.
#[derive(Clone, Copy)]
enum Row {
    File(usize),
    Line(usize, usize),
}

pub struct SearchPanel {
    root: PathBuf,
    input: Entity<InputState>,
    unsaved: Unsaved,
    /// `None`: nothing searched.
    results: Option<Results>,
    rows: Vec<Row>,
    selected: usize,
    scroll: UniformListScrollHandle,
    /// Dropping it stops the search.
    running: Option<Running>,
    /// Enter was pressed while searching: open the first match when done.
    open_when_done: bool,
    _input_events: Subscription,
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

impl SearchPanel {
    /// `unsaved` gives the open files' texts that differ from the disk.
    pub fn new(
        root: PathBuf,
        unsaved: impl Fn(&App) -> Vec<(PathBuf, Rope)> + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search in folder"));
        let events = cx.subscribe(&input, |this, _, event, cx| match event {
            InputEvent::Change => this.start(DEBOUNCE, true, cx),
            // Files may have changed since the last search.
            InputEvent::Focus => this.start(Duration::ZERO, false, cx),
            _ => {}
        });
        Self {
            root,
            input,
            unsaved: Box::new(unsaved),
            results: None,
            rows: Vec::new(),
            selected: 0,
            scroll: UniformListScrollHandle::new(),
            running: None,
            open_when_done: false,
            _input_events: events,
        }
    }

    /// Searches after `delay`, instead of any search still running. The
    /// last results stay until then. `typed`: another search, not the same
    /// again, so the selection goes back to the top.
    fn start(&mut self, delay: Duration, typed: bool, cx: &mut Context<Self>) {
        self.running = None;
        self.open_when_done = false;
        let text = self.input.read(cx).value();
        let query = Query::parse(&text);
        if text.trim().chars().count() < MIN_CHARS || query.is_empty() {
            self.show(None, true, cx);
            return;
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        let cancel = cancelled.clone();
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let Ok((root, unsaved)) =
                this.read_with(cx, |this, cx| (this.root.clone(), (this.unsaved)(cx)))
            else {
                return;
            };
            let search = cx.background_spawn(async move {
                let unsaved: HashMap<PathBuf, String> = unsaved
                    .into_iter()
                    .map(|(path, text)| (path, text.to_string()))
                    .collect();
                mdi_search::search(&root, &query, &unsaved, &cancel)
            });
            let results = search.await;
            this.update(cx, |this, cx| {
                this.show(Some(results), typed, cx);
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

    fn show(&mut self, results: Option<Results>, to_top: bool, cx: &mut Context<Self>) {
        self.rows.clear();
        for (ix, file) in results.iter().flat_map(|r| &r.files).enumerate() {
            self.rows.push(Row::File(ix));
            let lines = 0..file.lines.len();
            self.rows.extend(lines.map(|line| Row::Line(ix, line)));
        }
        self.results = results;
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

    fn confirm(&mut self, cx: &mut Context<Self>) {
        if self.running.is_some() {
            self.open_when_done = true;
        } else {
            self.open(self.selected, cx);
        }
    }

    /// Opens a row's file at its line; a file's row, at its first match.
    fn open(&mut self, row: usize, cx: &mut Context<Self>) {
        let (Some(results), Some(&row)) = (&self.results, self.rows.get(row)) else {
            return;
        };
        let (file, line) = match row {
            Row::File(file) => (file, 0),
            Row::Line(file, line) => (file, line),
        };
        let file = &results.files[file];
        cx.emit(OpenMatch {
            path: file.path.clone(),
            place: file.lines.get(line).map(|l| (l.line, l.range.clone())),
        });
    }

    fn render_rows(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let theme = cx.theme();
        let (hover, muted) = (theme.accent, theme.muted_foreground);
        let highlight = HighlightStyle {
            background_color: Some(theme.selection),
            ..Default::default()
        };
        let Some(results) = &self.results else {
            return Vec::new();
        };
        range
            .filter_map(|ix| {
                let row = *self.rows.get(ix)?;
                let content = match row {
                    Row::File(file) => {
                        let file = &results.files[file];
                        let relative = file.path.strip_prefix(&self.root).unwrap_or(&file.path);
                        let name = relative.file_name().unwrap_or_default().to_string_lossy();
                        let folder = relative.parent().unwrap_or(Path::new(""));
                        div()
                            .flex()
                            .w_full()
                            .gap_2()
                            .child(div().flex_shrink_0().child(name.into_owned()))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(muted)
                                    .child(folder.to_string_lossy().into_owned()),
                            )
                            .when(file.line_count > 0, |d| {
                                d.child(
                                    div()
                                        .flex_shrink_0()
                                        .text_color(muted)
                                        .child(file.line_count.to_string()),
                                )
                            })
                    }
                    Row::Line(file, line) => {
                        let line = &results.files[file].lines[line];
                        let marks = line.highlights.iter().map(|r| (r.clone(), highlight));
                        div().pl_3().min_w_0().truncate().text_color(muted).child(
                            StyledText::new(line.excerpt.clone())
                                .with_highlights(marks.collect::<Vec<_>>()),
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

    /// The line under the field.
    fn summary(&self) -> Option<String> {
        let results = self.results.as_ref()?;
        Some(match (results.file_count, results.files.len()) {
            (0, _) => "No results".into(),
            (1, _) => "1 file".into(),
            (all, shown) if shown < all => format!("{all} files, the best {shown} shown"),
            (all, _) => format!("{all} files"),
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
            .on_action(cx.listener(|this, _: &Confirm, _, cx| this.confirm(cx)))
            // The panel has the keyboard, so this hides it.
            .on_action(|_: &Dismiss, window, cx| window.dispatch_action(Box::new(ToggleSearch), cx))
            .size_full()
            .flex()
            .flex_col()
            .child(div().p_2().child(Input::new(&self.input)))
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
