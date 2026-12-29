//! Git panel: the branch, the files changed (staged or not, a tick to go
//! from one to the other), a message and a commit.
//!
//! While it is shown and the window is used, the status is read again every
//! few seconds: the changes come from anywhere in the folder (an agent in
//! the terminal, another program), and watching every folder costs more.

mod git;

use std::{
    ops::Range,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    input::{InputEvent, Textarea, TextareaState},
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use mdi_core::{OpenFile, Panel, actions::ToggleGitPanel};

use git::{Change, Error, Kind, Status};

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

/// A row of the list. `staged` tells which of the two lists.
#[derive(Clone, Copy)]
enum Row {
    Title { staged: bool },
    File { staged: bool, ix: usize },
}

pub struct GitPanel {
    root: PathBuf,
    /// `None`: not read yet.
    status: Option<Result<Status, Error>>,
    rows: Vec<Row>,
    message: Entity<TextareaState>,
    /// Staging or committing.
    busy: bool,
    /// Why the last one failed.
    failed: Option<SharedString>,
    shown: bool,
    /// Reads the status, until dropped.
    following: Option<Task<()>>,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<OpenFile> for GitPanel {}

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
        // Known at once: the panel's key gives the keyboard to the field.
        let in_repository = root.ancestors().any(|dir| dir.join(".git").exists());
        Self {
            root,
            status: (!in_repository).then_some(Err(Error::NotARepository)),
            rows: Vec::new(),
            message,
            busy: false,
            failed: None,
            shown: false,
            following: None,
            _subscriptions: [typed, activated],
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
        self.following = Some(cx.spawn(async move |this, cx| {
            loop {
                let folder = root.clone();
                let read = cx.background_spawn(async move {
                    let start = Instant::now();
                    (git::status(&folder), start.elapsed())
                });
                let (status, took) = read.await;
                if this
                    .update(cx, |this, cx| this.set_status(status, cx))
                    .is_err()
                {
                    return;
                }
                let rest = EVERY.max(took * REST);
                cx.background_executor().timer(rest).await;
            }
        }));
    }

    fn set_status(&mut self, status: Result<Status, Error>, cx: &mut Context<Self>) {
        let status = Some(status);
        if self.status == status {
            return;
        }
        self.rows.clear();
        if let Some(Ok(status)) = &status {
            for (staged, list) in [(true, &status.staged), (false, &status.unstaged)] {
                if !list.is_empty() {
                    self.rows.push(Row::Title { staged });
                    let files = (0..list.len()).map(|ix| Row::File { staged, ix });
                    self.rows.extend(files);
                }
            }
        }
        self.status = status;
        cx.notify();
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

    #[doc(hidden)]
    pub fn message(&self, cx: &App) -> SharedString {
        self.message.read(cx).value()
    }

    /// Runs `work` off the UI thread, one at a time, then `done` if it went
    /// well.
    fn run(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        work: impl FnOnce(&Path) -> Result<(), String> + Send + 'static,
        done: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let Some(top) = self.status().map(|status| status.top.clone()) else {
            return;
        };
        if self.busy {
            return;
        }
        self.busy = true;
        self.failed = None;
        cx.notify();
        let work = cx.background_spawn(async move { work(&top) });
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            this.update_in(cx, |this, window, cx| {
                this.busy = false;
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
    }

    /// Moves a file, or a whole list (`None`), to the other list.
    fn move_over(
        &mut self,
        staged: bool,
        ix: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let list = self.list(staged);
        let changes: Vec<Change> = match ix {
            Some(ix) => list.get(ix).cloned().into_iter().collect(),
            // Staging a conflict says it is solved: only one at a time.
            None => (list.iter().filter(|c| c.kind != Kind::Conflict))
                .cloned()
                .collect(),
        };
        self.run(
            window,
            cx,
            move |top| git::stage(top, &changes, !staged),
            |_, _, _| {},
        );
    }

    fn can_commit(&self, cx: &App) -> bool {
        !self.busy && !self.list(true).is_empty() && !self.message(cx).trim().is_empty()
    }

    fn commit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_commit(cx) {
            return;
        }
        let message = self.message(cx);
        let sent = message.clone();
        self.run(
            window,
            cx,
            move |top| git::commit(top, &message),
            move |this, window, cx| {
                // Hooks can take long: the next message may be begun.
                if this.message(cx) == sent {
                    this.message
                        .update(cx, |field, cx| field.set_value("", window, cx));
                }
            },
        );
    }

    fn open(&mut self, staged: bool, ix: usize, cx: &mut Context<Self>) {
        let Some(status) = self.status() else { return };
        let Some(change) = self.list(staged).get(ix) else {
            return;
        };
        let path = status.top.join(&change.path);
        // Not one deleted, nor another repository inside this one.
        if path.is_file() {
            cx.emit(OpenFile(path));
        }
    }

    fn tick(
        &self,
        staged: bool,
        ix: Option<usize>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let list = if staged { "staged" } else { "changed" };
        div()
            .id((list, ix.map_or(0, |ix| ix + 1)))
            .debug_selector(|| format!("{list}-{ix:?}"))
            .flex_shrink_0()
            // Not a click on the row, which opens the file.
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                Checkbox::new("box")
                    .small()
                    .tab_stop(false)
                    .checked(staged)
                    .on_change(cx.listener(move |this, _: &bool, window, cx| {
                        this.move_over(staged, ix, window, cx)
                    })),
            )
    }

    fn render_rows(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        range
            .filter_map(|ix| {
                let row = div()
                    .id(ix)
                    .flex()
                    .w_full()
                    .h(px(22.))
                    .items_center()
                    .gap_2()
                    .px_2()
                    .text_sm();
                let theme = cx.theme();
                let (hover, muted) = (theme.accent, theme.muted_foreground);
                Some(match *self.rows.get(ix)? {
                    Row::Title { staged } => {
                        let name = if staged { "Staged" } else { "Not staged" };
                        let count = self.list(staged).len();
                        row.text_color(muted)
                            .child(self.tick(staged, None, cx))
                            .child(format!("{name} ({count})"))
                    }
                    Row::File { staged, ix } => {
                        let change = self.list(staged).get(ix)?;
                        let (letter, color) = match change.kind {
                            Kind::Modified => ("M", theme.warning),
                            Kind::Added => ("A", theme.success),
                            Kind::Deleted => ("D", theme.danger),
                            Kind::Renamed => ("R", theme.warning),
                            Kind::New => ("?", theme.success),
                            Kind::Conflict => ("!", theme.danger),
                        };
                        let path = Path::new(&change.path);
                        let name = path.file_name().unwrap_or(path.as_os_str());
                        let name = name.to_string_lossy().into_owned();
                        let folder = path.parent().unwrap_or(Path::new(""));
                        let folder = folder.to_string_lossy().into_owned();
                        let deleted = change.kind == Kind::Deleted;
                        row.cursor_pointer()
                            .hover(move |s| s.bg(hover))
                            .child(self.tick(staged, Some(ix), cx))
                            .child(div().w(px(12.)).text_color(color).child(letter))
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .when(deleted, |d| d.line_through())
                                    .child(name),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(muted)
                                    .child(folder),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| this.open(staged, ix, cx)))
                    }
                })
            })
            .collect()
    }

    /// The branch, and the commits to push and to pull.
    fn branch(&self) -> String {
        let Some(status) = self.status() else {
            return String::new();
        };
        let mut text = status.branch.clone();
        for (arrow, count) in [("↑", status.ahead), ("↓", status.behind)] {
            if count > 0 {
                text += &format!(" {arrow}{count}");
            }
        }
        text
    }

    fn commit_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let label = match (self.busy, self.list(true).len()) {
            (true, _) => "Working…".to_string(),
            (_, 0) => "Commit".to_string(),
            (_, 1) => "Commit 1 file".to_string(),
            (_, count) => format!("Commit {count} files"),
        };
        Button::new("commit")
            .small()
            .primary()
            .label(label)
            .disabled(!self.can_commit(cx))
            .tooltip_with_action("Commit what is staged", &Commit, Some(INPUT_CONTEXT))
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
    fn keyboard_focus(&self, cx: &App) -> Option<FocusHandle> {
        // The field is not there without a repository.
        (self.status != Some(Err(Error::NotARepository)))
            .then(|| self.message.read(cx).focus_handle(cx))
    }
}

impl Render for GitPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let said = match &self.status {
            Some(Err(Error::NotARepository)) => {
                return shared::ui::placeholder("Not a git repository", cx).into_any_element();
            }
            Some(Err(Error::Failed(said))) => Some(said.clone().into()),
            _ => self.failed.clone(),
        };
        let theme = cx.theme();
        let (muted, danger) = (theme.muted_foreground, theme.danger);
        let clean = self.rows.is_empty() && self.status().is_some();
        div()
            .id("git-panel")
            .key_context(KEY_CONTEXT)
            .on_action(cx.listener(|this, _: &Commit, window, cx| this.commit(window, cx)))
            // The field has the keyboard, so this hides the panel.
            .on_action(|_: &Dismiss, window, cx| {
                window.dispatch_action(Box::new(ToggleGitPanel), cx)
            })
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_2()
                    .child(
                        div()
                            .truncate()
                            .text_sm()
                            .text_color(muted)
                            .child(self.branch()),
                    )
                    .child(Textarea::new(&self.message))
                    .child(self.commit_button(cx)),
            )
            // A hook can say a lot.
            .children(said.map(|said: SharedString| {
                div()
                    .id("git-failed")
                    .flex_shrink_0()
                    .max_h(px(160.))
                    .overflow_y_scroll()
                    .px_2()
                    .pb_2()
                    .text_xs()
                    .text_color(danger)
                    .child(said)
            }))
            .child(match clean {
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
