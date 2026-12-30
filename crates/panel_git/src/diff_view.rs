//! The changes of one file, shown in the main area. Read again and again
//! while shown, as the panel's list.

use std::{ops::Range, path::PathBuf, sync::Arc};

use gpui_kit::component::{
    ActiveTheme as _, Selectable as _, Sizable as _, Theme,
    button::Button,
    diff::{Diff, DiffFile, DiffHunkSeparator, DiffLinePosition, DiffMode, DiffSide, DiffState},
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use mdi_core::{Choice, OpenMatch, UiState, actions::CloseTab};

use crate::{
    counts, git,
    git::{Change, Kind},
    patch::{Patch, sign},
    read_again_and_again,
};

/// Its key: `Escape`. The kit's view has the others.
pub const DIFF_CONTEXT: &str = "GitDiff";

actions!(git_diff, [Close]);

pub struct DiffView {
    top: PathBuf,
    pub(crate) change: Change,
    pub(crate) staged: bool,
    /// `None`: not read yet.
    patch: Option<Result<Patch, String>>,
    shown: Entity<DiffState>,
    focus: FocusHandle,
    /// Reads it, until dropped.
    following: Option<Task<()>>,
    _activation: Subscription,
    _theme: Subscription,
}

/// To open the file at a line.
impl EventEmitter<OpenMatch> for DiffView {}

impl Focusable for DiffView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl DiffView {
    pub(crate) fn new(
        top: PathBuf,
        change: Change,
        staged: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            this.following = None;
            if window.is_window_active() {
                this.follow(cx);
            }
        });
        let (shown, theme) = new_diff(cx);
        let mut this = Self {
            top,
            change,
            staged,
            patch: None,
            shown,
            _theme: theme,
            focus: cx.focus_handle(),
            following: None,
            _activation: activation,
        };
        this.follow(cx);
        this
    }

    pub fn title(&self) -> SharedString {
        let list = if self.staged { "staged" } else { "diff" };
        format!("{} ({list})", self.change.name()).into()
    }

    /// The lines with their `+` or `-`, for the UI tests.
    #[doc(hidden)]
    pub fn text(&self) -> String {
        let Some(Ok(patch)) = &self.patch else {
            return String::new();
        };
        let lines = patch.lines.iter();
        lines
            .map(|line| format!("{}{}\n", sign(line.tag), line.text))
            .collect()
    }

    #[doc(hidden)]
    pub(crate) fn is_side_by_side(&self, cx: &App) -> bool {
        self.shown.read(cx).mode() == DiffMode::Split
    }

    /// The line at the top, for the UI tests.
    pub(crate) fn top(&self, cx: &App) -> Option<usize> {
        let line = self.shown.read(cx).top_visible_line(DiffSide::Modified)?;
        Some(line.line())
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        let (top, change, staged) = (self.top.clone(), self.change.clone(), self.staged);
        // Written for the kit there too: a big one takes time.
        let read = move || {
            let patch = git::diff(&top, &change, staged)?;
            let files = match patch.lines.is_empty() {
                true => Vec::new(),
                false => patch.files(change.kind, &change.path, None),
            };
            Ok((patch, files))
        };
        self.following = Some(read_again_and_again(read, Self::set_patch, true, cx));
    }

    fn set_patch(&mut self, read: Result<(Patch, Vec<DiffFile>), String>, cx: &mut Context<Self>) {
        let (patch, files) = match read {
            Ok((patch, files)) => (Some(Ok(patch)), files),
            Err(said) => (Some(Err(said)), Vec::new()),
        };
        if self.patch == patch {
            return;
        }
        self.shown.update(cx, |shown, cx| {
            // The same place, in the new lines.
            let top = [DiffSide::Modified, DiffSide::Original];
            let top = top.map(|side| shown.top_visible_line(side));
            shown.set_files(files, cx);
            if let Some(line) = top.into_iter().flatten().find(|line| shown.has_line(line)) {
                shown.scroll_to_line(line, cx);
            }
        });
        self.patch = patch;
        cx.notify();
    }

    /// Opens the file at a line, from 1.
    fn open(&mut self, line: usize, cx: &mut Context<Self>) {
        cx.emit(OpenMatch {
            path: self.top.join(&self.change.path),
            place: Some((line.saturating_sub(1), 0..0)),
        });
    }

    fn open_line(&mut self, line: &DiffLinePosition, cx: &mut Context<Self>) {
        if let Some(Ok(patch)) = self.patch.as_ref().filter(|_| !self.is_deleted())
            && let Some(line) = patch.line_to_open(line)
        {
            self.open(line, cx);
        }
    }

    /// It may be back since.
    fn is_deleted(&self) -> bool {
        let kind = self.change.kind;
        match &self.patch {
            Some(Ok(patch)) => patch.kind(kind) == Kind::Deleted,
            _ => kind == Kind::Deleted,
        }
    }

    fn first_change(&self) -> usize {
        match &self.patch {
            Some(Ok(patch)) => patch.first_change(),
            _ => 1,
        }
    }
}

/// Colors a text (the second), given its language. Off the UI thread.
pub type TextColors = Arc<dyn Fn(&str, &str) -> Vec<(Range<usize>, HighlightStyle)> + Send + Sync>;

/// Makes it for the theme used: given by the app, which knows the editor's.
#[derive(Clone, Copy)]
pub struct DiffColors(pub fn(&App) -> TextColors);

impl Global for DiffColors {}

/// The kit's view of a diff, empty, with the colors of the theme.
pub(crate) fn new_diff<V: 'static>(cx: &mut Context<V>) -> (Entity<DiffState>, Subscription) {
    fn color(shown: &Entity<DiffState>, cx: &mut App) {
        if let Some(DiffColors(make)) = cx.try_global::<DiffColors>().copied() {
            let colors = make(cx);
            shown.update(cx, |shown, cx| {
                shown.set_syntax_highlighter(move |language, text| colors(language, text), cx)
            });
        }
    }
    let mode = match UiState::is_on(Choice::DiffSideBySide, cx) {
        true => DiffMode::Split,
        false => DiffMode::Unified,
    };
    let shown = cx.new(|cx| DiffState::new([], cx).with_mode(mode));
    color(&shown, cx);
    let theme = cx.observe_global::<Theme>({
        let shown = shown.clone();
        move |_, cx| color(&shown, cx)
    });
    (shown, theme)
}

/// Before and after next to each other, or one under the other: for this diff
/// and the next ones.
pub(crate) fn side_by_side_button(shown: &Entity<DiffState>, cx: &App) -> Button {
    let is_split = shown.read(cx).mode() == DiffMode::Split;
    let shown = shown.clone();
    Button::new("side-by-side")
        .debug_selector(|| "side-by-side".into())
        .xsmall()
        .label("Side by side")
        .selected(is_split)
        .on_click(move |_, _, cx| {
            let mode = match is_split {
                true => DiffMode::Unified,
                false => DiffMode::Split,
            };
            shown.update(cx, |shown, cx| shown.set_mode(mode, cx));
            let save = UiState::save_choice(Choice::DiffSideBySide, !is_split, cx);
            cx.background_spawn(async move { save() }).detach();
        })
}

/// How diffs look here.
pub(crate) fn kit_diff(shown: &Entity<DiffState>) -> Diff {
    Diff::new(shown)
        .soft_wrap(true)
        .hunk_separator(DiffHunkSeparator::LineInfo)
        .size_full()
}

/// A view of the main area made of a diff. `Escape` closes it; the diff has
/// the keyboard, if there is something in it (`focus` else).
pub(crate) fn page(
    id: &'static str,
    focus: &FocusHandle,
    shown: &Entity<DiffState>,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let diff = shown.read(cx);
    let (empty, inner) = (diff.files().is_empty(), diff.focus_handle(cx));
    let (from, to) = if empty {
        (&inner, focus)
    } else {
        (focus, &inner)
    };
    if from.is_focused(window) {
        window.focus(to, cx);
    }
    div()
        .id(id)
        .key_context(DIFF_CONTEXT)
        .track_focus(focus)
        .on_action(|_: &Close, window, cx| window.dispatch_action(Box::new(CloseTab), cx))
        .size_full()
        .flex()
        .flex_col()
}

impl Render for DiffView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (muted, border) = (theme.muted_foreground, theme.border);
        let patch = self.patch.as_ref();
        let (lines, note) = match patch {
            None => (None, None),
            Some(Err(said)) => (None, Some(SharedString::from(said.clone()))),
            Some(Ok(patch)) => {
                let lines = (patch.added, patch.removed);
                (Some(lines), patch.note.map(SharedString::from))
            }
        };
        let empty = self.shown.read(cx).files().is_empty();
        let deleted = self.is_deleted();
        let header = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap_3()
            .px_3()
            .py_1()
            .border_b_1()
            .border_color(border)
            .text_sm()
            .child(div().min_w_0().truncate().child(self.change.path.clone()))
            .child(counts(lines, cx))
            .children(
                note.clone()
                    .filter(|_| !empty)
                    .map(|note| div().text_color(muted).child(note)),
            )
            .child(div().flex_1())
            .children((!empty).then(|| side_by_side_button(&self.shown, cx)))
            .when(!deleted, |d| {
                d.child(
                    Button::new("open-file")
                        .xsmall()
                        .label("Open file")
                        .on_click(cx.listener(|this, _, _, cx| {
                            let line = this.first_change();
                            this.open(line, cx)
                        })),
                )
            });
        page("git-diff", &self.focus, &self.shown, window, cx)
            .child(header)
            .child(match empty {
                true => shared::ui::placeholder(note.unwrap_or_default(), cx).into_any_element(),
                false => {
                    let this = cx.entity().downgrade();
                    let diff = kit_diff(&self.shown).header_visible(false).on_line_click(
                        move |line, event, _, cx| {
                            if event.click_count() == 2 {
                                this.update(cx, |this, cx| this.open_line(line, cx)).ok();
                            }
                        },
                    );
                    div().flex_1().min_h_0().child(diff).into_any_element()
                }
            })
    }
}
