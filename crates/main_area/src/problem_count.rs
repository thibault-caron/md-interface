//! The status bar's problem count for the active markdown tab, and going
//! to the next or previous problem (click, `F8` / `Shift+F8`).
//!
//! Its own small view: the main area sets the count only when it changes,
//! so typing doesn't redraw the whole status bar.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::RopeExt as _;
use gpui_kit::component::{Icon, IconName, Sizable as _};
use gpui_kit::*;
use mdi_core::ViewMode;
use mdi_core::actions::NextProblem;
use shared::FileKind;

use crate::MainArea;

pub struct ProblemCount {
    /// `None`: not a markdown tab, or lint is off: nothing shown.
    count: Option<usize>,
    main: WeakEntity<MainArea>,
}

impl ProblemCount {
    pub(crate) fn new(main: WeakEntity<MainArea>) -> Self {
        Self { count: None, main }
    }

    /// What it shows: `None` when hidden.
    pub fn count(&self) -> Option<usize> {
        self.count
    }

    fn set(&mut self, count: Option<usize>, cx: &mut Context<Self>) {
        if self.count != count {
            self.count = count;
            cx.notify();
        }
    }
}

impl Render for ProblemCount {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let Some(count) = self.count else {
            return div().into_any_element();
        };
        let main = self.main.clone();
        let button = Button::new("problem-count").ghost().xsmall().compact();
        let button = match count {
            0 => button
                .icon(Icon::new(IconName::CircleCheck))
                .tooltip("No problems"),
            n => button
                .icon(Icon::new(IconName::TriangleAlert))
                .label(n.to_string())
                .tooltip_with_action(
                    format!(
                        "{n} problem{}: go to the next",
                        if n == 1 { "" } else { "s" }
                    ),
                    &NextProblem,
                    Some("Workspace"),
                ),
        };
        button
            .on_click(move |_, window, cx| {
                main.update(cx, |main, cx| main.go_to_problem(true, window, cx))
                    .ok();
            })
            .into_any_element()
    }
}

impl MainArea {
    /// The status bar's problem count (the workspace places it).
    pub fn problem_count(&self) -> Entity<ProblemCount> {
        self.problem_count.clone()
    }

    /// Brings the problem count up to the active tab's problems.
    pub(crate) fn sync_problem_count(&self, cx: &mut App) {
        let count = self
            .tabs
            .get(self.active)
            .filter(|t| t.document.kind == FileKind::Markdown && crate::lint::lint_enabled(cx))
            .map(|t| t.lint.shown.len());
        self.problem_count
            .update(cx, |view, cx| view.set(count, cx));
    }

    /// Puts the cursor on the next problem after it (`!forward`: the one
    /// before), wrapping around; from the Preview, switches to Source
    /// first and starts from the top.
    pub fn go_to_problem(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_guest(window, cx);
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        if tab.document.kind != FileKind::Markdown {
            return;
        }
        let editor = tab.document.editor.clone();
        let from = match tab.mode {
            ViewMode::Source | ViewMode::LivePreview => editor.read(cx).selected_range().start,
            ViewMode::Preview => 0,
        };
        let Some(target) = tab.lint.shown.next(from, forward) else {
            return;
        };
        if tab.mode != ViewMode::Source {
            self.set_mode(ViewMode::Source, window, cx);
            // The problem's line, not the Preview's place.
            self.tabs[self.active].source_row = None;
        }
        editor.update(cx, |state, cx| {
            let offset = target.start.min(state.text().len());
            let position = state.text().offset_to_position(offset);
            state.set_cursor_position(position, window, cx);
            state.focus_handle(cx).focus(window, cx);
        });
        // Its message, not the one a hover left.
        let tab = &mut self.tabs[self.active];
        tab.lint.present_at(&editor, target.start, cx);
    }
}
