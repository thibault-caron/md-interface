//! The panel's History tab: the commits of the branch, read as the list is
//! scrolled. A click, or `Enter`, shows one in the main area.

use std::time::{SystemTime, UNIX_EPOCH};

use super::*;
use crate::{
    commit_view::ref_tag,
    log::{self, Entry},
};

/// Set around the list.
pub const HISTORY_CONTEXT: &str = "GitHistory";

actions!(git_history, [SelectPrev, SelectNext, OpenSelected]);

/// Commits read at a time.
const PAGE: usize = 200;
/// Rows before the last one that make the next ones be read.
const AHEAD: usize = 50;

pub(crate) struct History {
    /// The tab shown is this one.
    pub shown: bool,
    pub focus: FocusHandle,
    commits: Vec<Entry>,
    /// None is left to read.
    all: bool,
    failed: Option<SharedString>,
    /// What it was read for: another commit, branch, push or fetch.
    pub read_for: Option<(String, String, usize, usize, bool)>,
    reading: Option<Task<()>>,
    selected: usize,
    scroll: UniformListScrollHandle,
    /// The last commit shown.
    opened: WeakEntity<CommitView>,
}

impl History {
    pub fn new(cx: &mut App) -> Self {
        Self {
            shown: false,
            focus: cx.focus_handle(),
            commits: Vec::new(),
            all: false,
            failed: None,
            read_for: None,
            reading: None,
            selected: 0,
            scroll: UniformListScrollHandle::new(),
            opened: WeakEntity::new_invalid(),
        }
    }
}

impl GitPanel {
    /// Shows this tab or the other, with the keyboard.
    pub(crate) fn show_history(
        &mut self,
        shown: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.history.shown = shown;
        // The status does not tell of a tag or a branch made elsewhere.
        self.history.read_for = None;
        self.update_history(cx);
        if let Some(focus) = self.keyboard_focus(cx) {
            window.focus(&focus, cx);
        }
        cx.notify();
    }

    /// Reads the list again if it is shown and the status says it changed.
    pub(crate) fn update_history(&mut self, cx: &mut Context<Self>) {
        let Some(status) = self.status().filter(|_| self.history.shown) else {
            return;
        };
        let (head, branch) = (status.head.clone(), status.branch.clone());
        let (ahead, behind) = (status.ahead, status.behind);
        let read_for = Some((head, branch, ahead, behind, status.published));
        if self.history.read_for != read_for {
            self.history.read_for = read_for;
            self.read_commits(true, cx);
        }
    }

    /// Reads as many as there are again, or the next ones.
    fn read_commits(&mut self, again: bool, cx: &mut Context<Self>) {
        let Some(status) = self.status() else { return };
        let (top, before_first) = (status.top.clone(), status.head.is_empty());
        let history = &mut self.history;
        if before_first {
            // Git calls it an error.
            (history.commits, history.all) = (Vec::new(), true);
            (history.reading, history.failed) = (None, None);
            return cx.notify();
        }
        if !again && (history.all || history.reading.is_some()) {
            return;
        }
        let (skip, count) = match again {
            true => (0, history.commits.len().max(PAGE)),
            false => (history.commits.len(), PAGE),
        };
        let read = cx.background_spawn(async move { log::log(&top, skip, count) });
        history.reading = Some(cx.spawn(async move |this, cx| {
            let read = read.await;
            this.update(cx, |this, cx| {
                let history = &mut this.history;
                history.reading = None;
                history.failed = None;
                match read {
                    Ok(commits) => {
                        history.all = commits.len() < count;
                        history.add(commits, again);
                    }
                    Err(said) => {
                        // Not again at each draw, but the next time the tab
                        // is shown.
                        (history.all, history.read_for) = (true, None);
                        history.failed = Some(said.into());
                    }
                }
                cx.notify();
            })
            .ok();
        }));
    }

    pub(crate) fn select_commit(&mut self, delta: isize, cx: &mut Context<Self>) {
        let history = &mut self.history;
        let last = history.commits.len().saturating_sub(1);
        history.selected = history.selected.saturating_add_signed(delta).min(last);
        let scroll = &history.scroll;
        scroll.scroll_to_item(history.selected, ScrollStrategy::Center);
        cx.notify();
    }

    pub(crate) fn open_commit(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(status) = self.status() else { return };
        let top = status.top.clone();
        let Some(entry) = self.history.commits.get(ix).cloned() else {
            return;
        };
        self.history.selected = ix;
        let view = cx.new(|cx| CommitView::new(top, entry, cx));
        self.history.opened = view.downgrade();
        cx.emit(OpenCommit(view));
        cx.notify();
    }

    /// The commits listed, for the UI tests.
    #[doc(hidden)]
    pub fn commits(&self) -> Vec<String> {
        let commits = self.history.commits.iter();
        commits.map(|commit| commit.subject.clone()).collect()
    }

    /// The branches and tags on the last one, for the UI tests.
    #[doc(hidden)]
    pub fn last_refs(&self) -> Vec<String> {
        let last = self.history.commits.first();
        last.map(|commit| commit.refs.clone()).unwrap_or_default()
    }

    /// The commit shown, for the UI tests.
    #[doc(hidden)]
    pub fn commit_shown(&self, cx: &App) -> Option<String> {
        let view = self.history.opened.upgrade()?;
        Some(view.read(cx).text())
    }

    /// Whether its whole message shows, for the UI tests.
    #[doc(hidden)]
    pub fn message_open(&self, cx: &App) -> bool {
        let view = self.history.opened.upgrade();
        view.is_some_and(|view| view.read(cx).message_open())
    }

    pub(crate) fn render_history(&self, cx: &mut Context<Self>) -> AnyElement {
        let history = &self.history;
        let count = history.commits.len();
        let list = div()
            .id("git-history")
            .key_context(HISTORY_CONTEXT)
            .track_focus(&history.focus)
            .on_action(cx.listener(|this, _: &SelectPrev, _, cx| this.select_commit(-1, cx)))
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.select_commit(1, cx)))
            .on_action(cx.listener(|this, _: &OpenSelected, _, cx| {
                this.open_commit(this.history.selected, cx)
            }))
            .flex_1()
            .min_h_0();
        let list = match (history.failed.clone(), count) {
            (Some(said), _) => list.child(shared::ui::placeholder(said, cx)),
            (None, 0) => {
                let said = if history.all { "No commits yet" } else { "" };
                list.child(shared::ui::placeholder(said, cx))
            }
            _ => list.child(
                uniform_list(
                    "git-commits",
                    count,
                    cx.processor(|this, range: Range<usize>, _, cx| {
                        if range.end + AHEAD >= this.history.commits.len() {
                            this.read_commits(false, cx);
                        }
                        this.render_commits(range, cx)
                    }),
                )
                .track_scroll(&history.scroll)
                .size_full(),
            ),
        };
        list.into_any_element()
    }

    fn render_commits(&self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let now = now.map_or(0, |now| now.as_secs());
        let theme = cx.theme();
        let (hover, muted) = (theme.accent, theme.muted_foreground);
        let rows = range.filter_map(|ix| {
            let commit = self.history.commits.get(ix)?;
            let about = div()
                .flex()
                .gap_2()
                .text_xs()
                .text_color(muted)
                .children(commit.refs.iter().take(2).map(|name| ref_tag(name, cx)))
                .child(div().min_w_0().truncate().child(commit.author.clone()))
                .child(div().flex_shrink_0().child(log::ago(commit, now)));
            let row = shared::ui::list_row(ix, cx)
                .debug_selector(|| format!("commit-{ix}"))
                .h(px(44.))
                .flex_col()
                .items_start()
                .justify_center()
                .px_2()
                .when(ix == self.history.selected, |d| d.bg(hover))
                .child(div().w_full().truncate().child(commit.subject.clone()))
                .child(about.w_full())
                .on_click(cx.listener(move |this, _, _, cx| this.open_commit(ix, cx)))
                .context_menu({
                    let (id, subject) = (commit.id.to_string(), commit.subject.to_string());
                    move |popup, _, _| {
                        popup
                            .item(menu::copy_item("Copy Commit Hash", id.clone()))
                            .item(menu::copy_item("Copy Subject", subject.clone()))
                    }
                });
            Some(row.into_any_element())
        });
        rows.collect()
    }
}

impl History {
    /// `commits` after the others, or in their place: the same one stays
    /// selected.
    fn add(&mut self, commits: Vec<Entry>, in_place: bool) {
        if !in_place {
            return self.commits.extend(commits);
        }
        let old = std::mem::replace(&mut self.commits, commits);
        let id = old.get(self.selected).map(|commit| &commit.id);
        let same = self.commits.iter().position(|c| Some(&c.id) == id);
        // The first one stays the first one.
        self.selected = same.filter(|_| self.selected > 0).unwrap_or(0);
    }
}
