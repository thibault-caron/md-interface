//! Git panel: the branch, the files changed (staged or not, a tick to go
//! from one to the other), a message and a commit. A click on a file shows
//! its changes in the main area. Another tab lists the commits.
//!
//! While it is shown and the window is used, the status is read again every
//! few seconds: the changes come from anywhere in the folder (an agent in
//! the terminal, another program), and watching every folder costs more.

mod actions;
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
mod view;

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
    menu::{ContextMenuExt as _, PopupMenu},
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use mdi_core::{Choice, Panel, UiState, Writing, actions::ToggleGitPanel};
use shared::menu;

use actions::Doing;
use discard::can_discard;
use git::{Change, Error, Kind, Status};
use history::History;
use remote::Action as Remote;
use running::Running;
use tree::Node;

pub use commit_view::CommitView;
pub use diff_view::{Close, DIFF_CONTEXT, DiffColors, DiffView, TextColors};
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
/// every few seconds if `again`, until dropped.
fn read_again_and_again<V: 'static, T: Send + 'static>(
    read: impl Fn() -> T + Send + Sync + 'static,
    show: impl Fn(&mut V, T, &mut Context<V>) + 'static,
    again: bool,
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
            if !again {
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
    /// Its window is the one used.
    used: bool,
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
    pub to_trash: shared::trash::ToTrash,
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
            this.used = window.is_window_active();
            if this.used {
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
            used: true,
            root,
            status: (!in_repository).then_some(Err(Error::NotARepository)),
            rows: Vec::new(),
            as_list: UiState::is_on(Choice::GitAsAList, cx),
            closed: HashSet::new(),
            diff: WeakEntity::new_invalid(),
            message,
            history: History::new(cx),
            busy: false,
            to_trash: shared::trash::to_trash,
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

    /// Reads the status now, then again and again while the window is used.
    fn follow(&mut self, cx: &mut Context<Self>) {
        if !self.shown {
            return;
        }
        let root = self.root.clone();
        let read = move || git::status(&root);
        self.following = Some(read_again_and_again(read, Self::set_status, self.used, cx));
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

    #[doc(hidden)]
    pub fn is_diff_side_by_side(&self, cx: &App) -> bool {
        let diff = self.diff.upgrade();
        diff.is_some_and(|diff| diff.read(cx).is_side_by_side(cx))
    }

    /// The line at its top, for the UI tests.
    #[doc(hidden)]
    pub fn diff_top(&self, cx: &App) -> Option<usize> {
        self.diff.upgrade()?.read(cx).top(cx)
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
