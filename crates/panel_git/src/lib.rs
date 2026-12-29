//! Git panel: the branch, the files changed (staged or not, a tick to go
//! from one to the other), a message and a commit. A click on a file shows
//! its changes in the main area. Another tab lists the commits.
//!
//! While it is shown and the window is used, the status is read again every
//! few seconds: the changes come from anywhere in the folder (an agent in
//! the terminal, another program), and watching every folder costs more.

mod commit_view;
mod diff_view;
mod discard;
mod git;
mod history;
mod log;
mod patch;
mod remote;
mod running;
mod tree;

use std::{
    collections::HashSet,
    ops::Range,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use futures::{FutureExt as _, future::Shared};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Selectable as _, Sizable as _, Theme,
    button::{Button, ButtonVariants as _},
    input::{InputEvent, Textarea, TextareaState},
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use mdi_core::{Choice, Panel, UiState, Writing, actions::ToggleGitPanel};

use discard::{ToTrash, can_discard};
use git::{Change, Error, Kind, Status};
use history::History;
use remote::Action as Remote;
use running::Running;
use tree::Node;

pub use commit_view::CommitView;
pub use diff_view::{Close, DIFF_CONTEXT, DiffView, PageDown, PageUp, ScrollDown, ScrollUp};
pub use history::{HISTORY_CONTEXT, OpenSelected, SelectNext, SelectPrev};

pub const PANEL_ID: &str = "git";
/// Set around the panel; its keys use `GitPanel > Input` so they beat the
/// field's own `Ctrl+Enter` and `Escape`.
pub const KEY_CONTEXT: &str = "GitPanel";
pub const INPUT_CONTEXT: &str = "GitPanel > Input";

actions!(git_panel, [Commit, Dismiss]);

/// Between two reads of the status.
const EVERY: Duration = Duration::from_secs(2);
/// Longer in a big repository: this many times what a read takes.
const REST: u32 = 20;

/// Each row, for what only shows with the mouse on it.
const ROW_GROUP: &str = "git-row";

/// A row of the list. `staged` tells which of the two lists.
enum Row {
    Title { staged: bool },
    Node { staged: bool, node: Node },
}

/// What a tick is for. By name: the lists may change before the click.
#[derive(Clone)]
enum Ticked {
    All,
    /// Its path, with a `/` at the end.
    Folder(String),
    File(String),
}

impl Ticked {
    fn has(&self, change: &Change) -> bool {
        // Only one at a time: a conflict, as staging it says it is solved,
        // and a repository inside this one, of which git would keep a bare
        // link and no file.
        let inner = change.kind == Kind::New && change.path.ends_with('/');
        let plain = change.kind != Kind::Conflict && !inner;
        match self {
            Self::All => plain,
            Self::Folder(folder) => plain && change.path.starts_with(folder),
            Self::File(path) => change.path == *path,
        }
    }

    fn name(&self) -> &str {
        match self {
            Self::All => "all",
            Self::Folder(path) | Self::File(path) => path,
        }
    }
}

/// Emitted to show a file's changes in the main area.
pub struct OpenDiff(pub Entity<DiffView>);

/// Emitted to show a commit there.
pub struct OpenCommit(pub Entity<CommitView>);

/// Calls `read` off the UI thread and gives `show` the result, now and then
/// every few seconds, until dropped.
fn read_again_and_again<V: 'static, T: Send + 'static>(
    read: impl Fn() -> T + Send + Sync + 'static,
    show: impl Fn(&mut V, T, &mut Context<V>) + 'static,
    cx: &mut Context<V>,
) -> Task<()> {
    let read = Arc::new(read);
    cx.spawn(async move |this, cx| {
        loop {
            let read = read.clone();
            let reading = cx.background_spawn(async move {
                let start = Instant::now();
                (read(), start.elapsed())
            });
            let (result, took) = reading.await;
            if this.update(cx, |this, cx| show(this, result, cx)).is_err() {
                return;
            }
            let rest = EVERY.max(took * REST);
            cx.background_executor().timer(rest).await;
        }
    })
}

/// What stands for a kind of change, and its color.
fn kind_letter(kind: Kind, theme: &Theme) -> (&'static str, Hsla) {
    match kind {
        Kind::Modified => ("M", theme.warning),
        Kind::Added => ("A", theme.success),
        Kind::Deleted => ("D", theme.danger),
        Kind::Renamed => ("R", theme.warning),
        Kind::New => ("?", theme.success),
        Kind::Conflict => ("!", theme.danger),
    }
}

/// `+3 −1`, in their colors.
fn counts(lines: Option<(usize, usize)>, cx: &App) -> Div {
    let (added, removed) = lines.unwrap_or_default();
    let (green, red) = (cx.theme().success, cx.theme().danger);
    let one = |sign, count: usize, color| {
        (count > 0).then(|| div().text_color(color).child(format!("{sign}{count}")))
    };
    div()
        .flex()
        .flex_shrink_0()
        .gap_1()
        .text_xs()
        .children(one("+", added, green))
        .children(one("−", removed, red))
}

pub struct GitPanel {
    root: PathBuf,
    /// `None`: not read yet.
    status: Option<Result<Status, Error>>,
    rows: Vec<Row>,
    /// A flat list, not a tree.
    as_list: bool,
    /// The folders closed in the tree, by list (staged or not).
    closed: HashSet<(bool, String)>,
    /// The last diff opened: its file is highlighted while it is shown.
    diff: WeakEntity<DiffView>,
    message: Entity<TextareaState>,
    history: History,
    /// Staging or committing.
    busy: bool,
    /// The UI tests don't fill the user's.
    #[doc(hidden)]
    pub to_trash: ToTrash,
    /// The question about discarding is shown.
    asking: bool,
    /// Pushing, pulling or fetching.
    doing: Option<Doing>,
    /// Its hooks can take long. May go on with a push.
    committing: Option<Doing>,
    /// What the last one did.
    done: Option<SharedString>,
    /// Why the last one failed.
    failed: Option<SharedString>,
    shown: bool,
    /// Reads the status, until dropped.
    following: Option<Task<()>>,
    _subscriptions: [Subscription; 3],
}

/// A program that can take long, shown with a button to stop it.
struct Doing {
    label: &'static str,
    /// To ask before the window ends it, if that matters.
    program: Option<&'static str>,
    can_stop: bool,
    running: Arc<Running>,
}

/// The panel goes away: so does the program.
impl Drop for Doing {
    fn drop(&mut self) {
        self.running.stop();
    }
}

impl EventEmitter<OpenDiff> for GitPanel {}

/// Leaving waits.
impl EventEmitter<Writing> for GitPanel {}

impl EventEmitter<OpenCommit> for GitPanel {}

impl GitPanel {
    pub fn new(root: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let message = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(2, 8)
                .placeholder("Commit message")
        });
        // The button depends on it.
        let typed = cx.subscribe(&message, |_, _, event, cx| {
            if let InputEvent::Change = event {
                cx.notify();
            }
        });
        let activated = cx.observe_window_activation(window, |this, window, cx| {
            this.following = None;
            if window.is_window_active() {
                this.follow(cx);
            }
        });
        let quit = cx.on_app_quit(|this, _| {
            (this.doing, this.committing) = (None, None);
            async {}
        });
        // Known at once: no field to show for a moment.
        let in_repository = root.ancestors().any(|dir| dir.join(".git").exists());
        Self {
            root,
            status: (!in_repository).then_some(Err(Error::NotARepository)),
            rows: Vec::new(),
            as_list: UiState::is_on(Choice::GitAsAList, cx),
            closed: HashSet::new(),
            diff: WeakEntity::new_invalid(),
            message,
            history: History::new(cx),
            busy: false,
            to_trash: discard::to_trash,
            asking: false,
            doing: None,
            committing: None,
            done: None,
            failed: None,
            shown: false,
            following: None,
            _subscriptions: [typed, activated, quit],
        }
    }

    /// Told when the panel is shown or hidden: hidden, it costs nothing.
    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        if self.shown != shown {
            self.shown = shown;
            self.following = None;
            self.follow(cx);
        }
    }

    /// Reads the status now, then again and again.
    fn follow(&mut self, cx: &mut Context<Self>) {
        if !self.shown {
            return;
        }
        let root = self.root.clone();
        let read = move || git::status(&root);
        self.following = Some(read_again_and_again(read, Self::set_status, cx));
    }

    fn set_status(&mut self, status: Result<Status, Error>, cx: &mut Context<Self>) {
        let status = Some(status);
        if self.status == status {
            return;
        }
        self.status = status;
        self.update_history(cx);
        self.list_rows(cx);
    }

    fn list_rows(&mut self, cx: &mut Context<Self>) {
        let mut rows = Vec::new();
        for staged in [true, false] {
            let list = self.list(staged);
            if list.is_empty() {
                continue;
            }
            rows.push(Row::Title { staged });
            let nodes = match self.as_list {
                true => (0..list.len())
                    .map(|ix| Node::File { ix, depth: 0 })
                    .collect(),
                false => {
                    let paths: Vec<_> = list.iter().map(|c| &*c.path).collect();
                    tree::tree(&paths, |folder| {
                        self.closed.contains(&(staged, folder.to_string()))
                    })
                }
            };
            rows.extend(nodes.into_iter().map(|node| Row::Node { staged, node }));
        }
        self.rows = rows;
        cx.notify();
    }

    fn set_as_list(&mut self, as_list: bool, cx: &mut Context<Self>) {
        self.as_list = as_list;
        let save = UiState::save_choice(Choice::GitAsAList, as_list, cx);
        cx.background_spawn(async move { save() }).detach();
        self.list_rows(cx);
    }

    fn toggle_folder(&mut self, staged: bool, path: String, cx: &mut Context<Self>) {
        let folder = (staged, path);
        if !self.closed.remove(&folder) {
            self.closed.insert(folder);
        }
        self.list_rows(cx);
    }

    fn status(&self) -> Option<&Status> {
        self.status.as_ref()?.as_ref().ok()
    }

    fn list(&self, staged: bool) -> &[Change] {
        self.status().map_or(&[], |status| match staged {
            true => &status.staged,
            false => &status.unstaged,
        })
    }

    /// The staged files, then the others, for the UI tests.
    #[doc(hidden)]
    pub fn files(&self) -> [Vec<String>; 2] {
        [true, false].map(|staged| self.list(staged).iter().map(|c| c.path.clone()).collect())
    }

    /// The diff shown, for the UI tests.
    #[doc(hidden)]
    pub fn diff(&self, cx: &App) -> Option<String> {
        self.diff.upgrade().map(|diff| diff.read(cx).text())
    }

    /// What the last action did, or why not, for the UI tests.
    #[doc(hidden)]
    pub fn said(&self) -> Option<SharedString> {
        self.failed.clone().or_else(|| self.done.clone())
    }

    #[doc(hidden)]
    pub fn message(&self, cx: &App) -> SharedString {
        self.message.read(cx).value()
    }

    /// Begins `work`, that changes files: leaving waits for its end.
    fn write<T: Clone + Send + Sync + 'static>(
        &mut self,
        work: impl Future<Output = T> + Send + 'static,
        cx: &mut Context<Self>,
    ) -> Shared<Task<T>> {
        let work = cx.background_spawn(work).shared();
        let ended = work.clone().map(drop);
        cx.emit(Writing(cx.background_spawn(ended).shared()));
        work
    }

    /// Runs `work` off the UI thread, one at a time, then `done` if it went
    /// well. Returns whether it began.
    fn run(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        work: impl FnOnce(&Path) -> Result<(), String> + Send + 'static,
        done: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> bool {
        let Some(top) = self.status().map(|status| status.top.clone()) else {
            return false;
        };
        if self.busy {
            return false;
        }
        self.busy = true;
        (self.failed, self.done) = (None, None);
        cx.notify();
        let work = async move { work(&top) };
        // A commit can be stopped: leaving asks instead of waiting.
        let work = match self.committing {
            Some(_) => cx.background_spawn(work).shared(),
            None => self.write(work, cx),
        };
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            this.update_in(cx, |this, window, cx| {
                this.busy = false;
                this.committing = None;
                match result {
                    Ok(()) => done(this, window, cx),
                    Err(said) => this.failed = Some(said.into()),
                }
                this.follow(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        true
    }

    /// Pushes, pulls or fetches. Files can be staged and committed meanwhile,
    /// but not while pulling, which changes them.
    fn act(&mut self, what: Remote, cx: &mut Context<Self>) {
        let Some(shown) = self.status().cloned() else {
            return;
        };
        if self.busy || self.doing.is_some() {
            return;
        }
        let running = Arc::new(Running::default());
        self.busy = what == Remote::Pull;
        (self.failed, self.done) = (None, None);
        self.doing = Some(Doing {
            label: what.going_on(),
            program: match what {
                Remote::Fetch => None, // Nothing is lost.
                Remote::Pull => Some("git pull"),
                Remote::Push => Some("git push"),
            },
            can_stop: true,
            running: running.clone(),
        });
        cx.notify();
        let work = cx.background_spawn({
            let shown = shown.clone();
            async move { remote::act(what, &shown, &running) }
        });
        cx.spawn(async move |this, cx| {
            let mut result = work.await;
            if what == Remote::Pull && result.is_ok() {
                let going_on = this.update(cx, |this, cx| {
                    let doing = this.doing.as_mut()?;
                    // Stopped after git had ended.
                    if doing.running.is_stopped() {
                        return None;
                    }
                    doing.can_stop = false;
                    cx.notify();
                    Some(this.write(async move { remote::join(&shown) }, cx))
                });
                result = match going_on {
                    Err(_) => return,
                    Ok(None) => Err("Stopped".into()),
                    Ok(Some(join)) => join.await,
                };
            }
            this.update(cx, |this, cx| {
                this.doing = None;
                if what == Remote::Pull {
                    this.busy = false;
                }
                match result {
                    Ok(said) => this.done = Some(said.into()),
                    Err(said) => this.failed = Some(said.into()),
                }
                // The branches of the remote moved.
                this.history.read_for = None;
                this.update_history(cx);
                this.follow(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// What is shown as going on.
    fn stoppable(&self) -> Option<&Doing> {
        self.doing.as_ref().or(self.committing.as_ref())
    }

    /// Asks the push, pull, fetch or commit to end; it then says so.
    #[doc(hidden)]
    pub fn stop(&self) {
        if let Some(doing) = self.stoppable() {
            doing.running.stop();
        }
    }

    /// For the UI tests, which can't click while it goes on.
    #[doc(hidden)]
    pub fn push(&mut self, cx: &mut Context<Self>) {
        self.act(Remote::Push, cx);
    }

    /// Moves files to the other list.
    fn move_over(
        &mut self,
        staged: bool,
        ticked: &Ticked,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let list = self.list(staged).iter();
        let changes: Vec<Change> = list.filter(|c| ticked.has(c)).cloned().collect();
        self.run(
            window,
            cx,
            move |top| git::stage(top, &changes, !staged),
            |_, _, _| {},
        );
    }

    /// Asks, then discards changes that are not staged.
    fn discard(&mut self, ticked: &Ticked, window: &mut Window, cx: &mut Context<Self>) {
        let list = self.list(false).iter();
        let changes = list.filter(|c| ticked.has(c) && can_discard(c));
        let changes: Vec<Change> = changes.cloned().collect();
        let Some(shown) = self.status().cloned() else {
            return;
        };
        if self.asking || self.busy || changes.is_empty() || window.has_active_prompt() {
            return;
        }
        self.asking = true;
        let new = changes.iter().filter(|c| c.kind == Kind::New).count();
        let question = match &changes[..] {
            [one] if new == 1 => format!("Delete the new file “{}”?", one.name()),
            [one] => format!("Discard the changes to “{}”?", one.name()),
            all if new == all.len() => format!("Delete {new} new files?"),
            all => format!("Discard the changes to {} files?", all.len()),
        };
        let trashed = changes.iter().any(|c| c.kind != Kind::Deleted);
        let mut detail = Vec::new();
        if new > 0 && new < changes.len() {
            detail.push(match new {
                1 => "1 of them is new and will be deleted.".to_string(),
                _ => format!("{new} of them are new and will be deleted."),
            });
        }
        if new < changes.len() {
            detail.push("They go back to what is staged, or else to the last commit.".into());
        }
        if trashed {
            detail.push("What is on disk now goes to the trash.".into());
        }
        let answer = window.prompt(
            PromptLevel::Warning,
            &question,
            Some(&detail.join(" ")),
            &["Discard", "Cancel"],
            cx,
        );
        let to_trash = self.to_trash;
        cx.spawn_in(window, async move |this, cx| {
            let yes = answer.await == Ok(0);
            this.update_in(cx, |this, window, cx| {
                this.asking = false;
                if !yes {
                    return;
                }
                let began = this.run(
                    window,
                    cx,
                    move |_| discard::discard(&shown, &changes, to_trash),
                    move |this, _, _| {
                        let said = match trashed {
                            true => "Discarded: what was on disk is in the trash",
                            false => "Put back",
                        };
                        this.done = Some(said.into());
                    },
                );
                if !began {
                    let said = "Nothing discarded: git was busy. Try again.";
                    this.failed = Some(said.into());
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn can_commit(&self, cx: &App) -> bool {
        let there = !self.list(true).is_empty() || self.only_a_merge();
        !self.busy && there && !self.message(cx).trim().is_empty()
    }

    /// A merge to commit that changes no file, solved with our own text.
    fn only_a_merge(&self) -> bool {
        let solved = |status: &Status| {
            let mut unstaged = status.unstaged.iter();
            status.merging && !unstaged.any(|c| c.kind == Kind::Conflict)
        };
        self.list(true).is_empty() && self.status().is_some_and(solved)
    }

    #[doc(hidden)]
    pub fn commit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_commit(cx) {
            return;
        }
        let Some(shown) = self.status().cloned() else {
            return;
        };
        let message = self.message(cx);
        let sent = message.clone();
        let running = Arc::new(Running::default());
        self.committing = Some(Doing {
            label: "Committing…",
            program: Some("git commit"),
            can_stop: true,
            running: running.clone(),
        });
        self.run(
            window,
            cx,
            move |_| git::commit(&shown, &message, &running),
            move |this, window, cx| {
                // Hooks can take long: the next message may be begun.
                if this.message(cx) == sent {
                    this.message
                        .update(cx, |field, cx| field.set_value("", window, cx));
                }
            },
        );
    }

    /// Shows the changes of a file.
    fn open(&mut self, staged: bool, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(status) = self.status() else { return };
        let mut list = self.list(staged).iter();
        let Some(change) = list.find(|c| c.path == path).cloned() else {
            return;
        };
        let top = status.top.clone();
        let diff = cx.new(|cx| DiffView::new(top, change, staged, window, cx));
        self.diff = diff.downgrade();
        cx.emit(OpenDiff(diff));
        cx.notify();
    }

    fn tick(
        &self,
        staged: bool,
        ticked: Ticked,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let list = if staged { "staged" } else { "changed" };
        let name = format!("{list}-{}", ticked.name());
        let id = SharedString::from(name.clone());
        let change = cx.listener(move |this, _: &bool, window, cx| {
            this.move_over(staged, &ticked, window, cx)
        });
        shared::ui::row_box(id, name, staged, change)
    }

    /// Shown when the mouse is on the row.
    fn discard_button(&self, ticked: Ticked, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let mut list = self.list(false).iter();
        list.find(|c| ticked.has(c) && can_discard(c))?;
        let name = format!("discard-{}", ticked.name());
        let button = Button::new("discard")
            .ghost()
            .xsmall()
            .icon(IconName::Undo2)
            .tooltip("Discard the changes")
            .on_click(cx.listener(move |this, _, window, cx| this.discard(&ticked, window, cx)));
        let around = div()
            .id(SharedString::from(name.clone()))
            .debug_selector(|| name)
            .flex_shrink_0()
            .invisible()
            .group_hover(ROW_GROUP, |s| s.visible())
            // Not a click on the row.
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(button);
        Some(around)
    }

    fn render_rows(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let shown = self.diff.upgrade().map(|diff| {
            let diff = diff.read(cx);
            (diff.staged, diff.change.path.clone())
        });
        range
            .filter_map(|ix| {
                let row = match self.rows.get(ix)? {
                    Row::Title { .. } => shared::ui::list_title(ix),
                    Row::Node { .. } => shared::ui::list_row(ix, cx),
                };
                let row = row.group(ROW_GROUP).gap_2().px_2();
                let discard = |ticked: Ticked, staged: bool, cx: &mut Context<Self>| {
                    let button = (!staged).then(|| self.discard_button(ticked, cx));
                    button.flatten()
                };
                let theme = cx.theme();
                let (hover, muted) = (theme.accent, theme.muted_foreground);
                let indent = |depth: usize| px(8. + depth as f32 * 12.);
                Some(match self.rows.get(ix)? {
                    &Row::Title { staged } => {
                        let name = if staged { "Staged" } else { "Not staged" };
                        let list = self.list(staged);
                        let lines = list.iter().filter_map(|c| c.lines);
                        let all = lines.fold((0, 0), |all, one| (all.0 + one.0, all.1 + one.1));
                        row.text_color(muted)
                            .child(self.tick(staged, Ticked::All, cx))
                            .child(div().flex_1().child(format!("{name} ({})", list.len())))
                            .children(discard(Ticked::All, staged, cx))
                            .child(counts(Some(all), cx))
                    }
                    Row::Node {
                        staged,
                        node:
                            Node::Folder {
                                path,
                                name,
                                depth,
                                open,
                            },
                    } => {
                        let (staged, path) = (*staged, path.clone());
                        row.pl(indent(*depth))
                            .child(self.tick(staged, Ticked::Folder(path.clone()), cx))
                            .child(div().w(px(12.)).text_color(muted).child(if *open {
                                "▾"
                            } else {
                                "▸"
                            }))
                            .child(div().flex_1().min_w_0().truncate().child(name.clone()))
                            .children(discard(Ticked::Folder(path.clone()), staged, cx))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toggle_folder(staged, path.clone(), cx)
                            }))
                    }
                    &Row::Node {
                        staged,
                        node: Node::File { ix, depth },
                    } => {
                        let change = self.list(staged).get(ix)?;
                        let (letter, color) = kind_letter(change.kind, theme);
                        let path = change.path.clone();
                        let folder = path.strip_suffix(change.name()).filter(|_| self.as_list);
                        let folder = folder.unwrap_or_default().trim_end_matches('/').to_string();
                        let deleted = change.kind == Kind::Deleted;
                        let selected =
                            (shown.as_ref()).is_some_and(|(s, p)| *s == staged && *p == path);
                        let selector = format!("open-{path}");
                        row.pl(indent(depth))
                            .debug_selector(|| selector)
                            .when(selected, |d| d.bg(hover))
                            .child(self.tick(staged, Ticked::File(path.clone()), cx))
                            .child(div().w(px(12.)).text_color(color).child(letter))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .when(deleted, |d| d.line_through())
                                    .child(change.name().to_string()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(muted)
                                    .child(folder),
                            )
                            .children(discard(Ticked::File(path.clone()), staged, cx))
                            .child(counts(change.lines, cx))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open(staged, &path, window, cx)
                            }))
                    }
                })
            })
            .collect()
    }

    /// The branch, then what goes to and comes from the remote repository,
    /// with the count of commits.
    fn render_branch(&self, cx: &mut Context<Self>) -> Div {
        let row = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap_1()
            .px_2()
            .pb_2()
            .text_sm()
            .text_color(cx.theme().muted_foreground);
        let Some(status) = self.status() else {
            return row;
        };
        let name = |text: String| div().flex_1().min_w_0().pl_1().truncate().child(text);
        if let Some(doing) = self.stoppable() {
            let stop = Button::new("git-stop")
                .debug_selector(|| "git-stop".into())
                .xsmall()
                .label("Stop")
                .on_click(cx.listener(|this, _, _, _| this.stop()));
            return row
                .child(name(doing.label.into()))
                .when(doing.can_stop, |row| row.child(stop));
        }
        let on_a_branch = !status.detached && !status.head.is_empty();
        let count = |arrow: &str, count: usize| match count {
            0 => arrow.to_string(),
            _ => format!("{arrow}{count}"),
        };
        let button = |what: Remote, id: &'static str, label: String, tooltip, enabled: bool| {
            Button::new(id)
                .debug_selector(move || id.into())
                .ghost()
                .xsmall()
                .label(label)
                .tooltip(tooltip)
                .disabled(!enabled || self.busy)
                .on_click(cx.listener(move |this, _, _, cx| this.act(what, cx)))
        };
        let push = match status.published {
            true => (count("↑", status.ahead), "Push the commits"),
            false => ("Publish".into(), "Push this branch for the first time"),
        };
        let can_push = on_a_branch && (status.ahead > 0 || !status.published);
        let there = status.remote.is_some();
        row.child(name(status.branch.clone()))
            .when(there, |row| {
                let look = "Fetch: look for new commits, without taking them";
                let take = "Pull: take the new commits";
                let down = count("↓", status.behind);
                row.child(button(
                    Remote::Fetch,
                    "git-fetch",
                    "Fetch".into(),
                    look,
                    true,
                ))
                .child(button(
                    Remote::Pull,
                    "git-pull",
                    down,
                    take,
                    status.published,
                ))
            })
            .child(button(Remote::Push, "git-push", push.0, push.1, can_push))
    }

    /// Why the last action failed, or what it did.
    fn render_said(&self, cx: &App) -> Option<Stateful<Div>> {
        let (muted, danger) = (cx.theme().muted_foreground, cx.theme().danger);
        let failed = match &self.status {
            Some(Err(Error::Failed(said))) => Some(said.clone().into()),
            _ => self.failed.clone(),
        };
        let color = if failed.is_some() { danger } else { muted };
        let said = failed.or_else(|| self.done.clone())?;
        // A hook can say a lot.
        let said = div()
            .id("git-said")
            .flex_shrink_0()
            .max_h(px(160.))
            .overflow_y_scroll()
            .px_3()
            .pb_2()
            .text_xs()
            .text_color(color)
            .child(said);
        Some(said)
    }

    /// The two tabs.
    fn render_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tab = |label: &'static str, history: bool| {
            Button::new(label)
                .debug_selector(move || label.into())
                .ghost()
                .xsmall()
                .label(label)
                .selected(self.history.shown == history)
                .on_click(
                    cx.listener(move |this, _, window, cx| this.show_history(history, window, cx)),
                )
        };
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap_1()
            .p_2()
            .child(tab("Changes", false))
            .child(tab("History", true))
    }

    fn commit_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let working = self.committing.is_some() || (self.busy && self.doing.is_none());
        let label = match (working, self.list(true).len()) {
            (true, _) => "Working…".to_string(),
            (_, 0) if self.only_a_merge() => "Commit the merge".to_string(),
            (_, 0) => "Commit".to_string(),
            (_, 1) => "Commit 1 file".to_string(),
            (_, count) => format!("Commit {count} files"),
        };
        Button::new("commit")
            .small()
            .primary()
            .label(label)
            .disabled(!self.can_commit(cx))
            // Not `INPUT_CONTEXT`: GPUI never ends reading a `>` there.
            .tooltip_with_action("Commit what is staged", &Commit, None)
            .on_click(cx.listener(|this, _, window, cx| this.commit(window, cx)))
    }
}

impl Panel for GitPanel {
    fn panel_id(&self) -> &'static str {
        PANEL_ID
    }
    fn title(&self) -> SharedString {
        "Git".into()
    }
    fn icon(&self) -> IconName {
        IconName::GitBranch
    }
    fn toggle_action(&self) -> Box<dyn Action> {
        Box::new(ToggleGitPanel)
    }
    /// The button for a tree or a list.
    fn header(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.status().filter(|_| !self.history.shown)?;
        let button = Button::new("git-tree")
            .ghost()
            .xsmall()
            .icon(IconName::ListTree)
            .selected(!self.as_list)
            .tooltip("Show as a tree")
            .on_click(cx.listener(|this, _, _, cx| this.set_as_list(!this.as_list, cx)));
        Some(button.into_any_element())
    }
    /// Not what leaving waits for.
    fn running(&self, _: &App) -> Vec<String> {
        let all = [&self.doing, &self.committing].into_iter().flatten();
        let all = all.filter(|doing| doing.can_stop);
        all.filter_map(|doing| Some(doing.program?.into()))
            .collect()
    }
    fn keyboard_focus(&self, cx: &App) -> Option<FocusHandle> {
        Some(match self.history.shown {
            true => self.history.focus.clone(),
            false => self.message.read(cx).focus_handle(cx),
        })
    }
}

impl Render for GitPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // It has the keyboard, so this hides it.
        let hide = |_: &Dismiss, window: &mut Window, cx: &mut App| {
            window.dispatch_action(Box::new(ToggleGitPanel), cx)
        };
        if self.status == Some(Err(Error::NotARepository)) {
            // In place of the field, which may have the keyboard: with
            // nothing there to have it, no key would work.
            let focus = self.keyboard_focus(cx).unwrap_or_else(|| cx.focus_handle());
            return shared::ui::placeholder("Not a git repository", cx)
                .key_context(KEY_CONTEXT)
                .track_focus(&focus)
                .on_action(hide)
                .into_any_element();
        }
        let top = div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .child(self.render_tabs(cx))
            .child(self.render_branch(cx))
            .children(self.render_said(cx));
        if self.history.shown {
            return div()
                .key_context(KEY_CONTEXT)
                .on_action(hide)
                .size_full()
                .flex()
                .flex_col()
                .child(top)
                .child(self.render_history(cx))
                .into_any_element();
        }
        let clean = self.rows.is_empty() && self.status().is_some();
        div()
            .id("git-panel")
            .key_context(KEY_CONTEXT)
            .on_action(cx.listener(|this, _: &Commit, window, cx| this.commit(window, cx)))
            .on_action(hide)
            .size_full()
            .flex()
            .flex_col()
            .child(top)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .px_2()
                    .pb_2()
                    .child(Textarea::new(&self.message))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .debug_selector(|| "git-commit".into())
                            .child(self.commit_button(cx)),
                    ),
            )
            .child(match clean {
                true if self.only_a_merge() => {
                    shared::ui::placeholder("A merge to commit, without changes", cx)
                }
                true => shared::ui::placeholder("No changes", cx),
                false => div().flex_1().min_h_0().child(
                    uniform_list(
                        "git-rows",
                        self.rows.len(),
                        cx.processor(|this, range: Range<usize>, _, cx| {
                            this.render_rows(range, cx)
                        }),
                    )
                    .size_full(),
                ),
            })
            .into_any_element()
    }
}
