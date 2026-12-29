//! The changes of one file, shown in the main area. Read again and again
//! while shown, as the panel's list.

use std::path::PathBuf;

use gpui_kit::component::{ActiveTheme as _, Sizable as _, button::Button};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use mdi_core::{OpenMatch, actions::CloseTab};

use crate::{
    counts, git,
    git::{Change, Kind},
    patch::{Line, Patch, Tag},
    read_again_and_again,
};

/// Its keys: scrolling, and `Escape`.
pub const DIFF_CONTEXT: &str = "GitDiff";

actions!(git_diff, [ScrollUp, ScrollDown, PageUp, PageDown, Close]);

pub struct DiffView {
    top: PathBuf,
    pub(crate) change: Change,
    pub(crate) staged: bool,
    /// `None`: not read yet.
    patch: Option<Result<Patch, String>>,
    list: ListState,
    focus: FocusHandle,
    /// Reads it, until dropped.
    following: Option<Task<()>>,
    _activation: Subscription,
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
        let mut this = Self {
            top,
            change,
            staged,
            patch: None,
            list: ListState::new(0, ListAlignment::Top, px(400.)),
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

    fn follow(&mut self, cx: &mut Context<Self>) {
        let (top, change, staged) = (self.top.clone(), self.change.clone(), self.staged);
        let read = move || git::diff(&top, &change, staged);
        self.following = Some(read_again_and_again(read, Self::set_patch, cx));
    }

    fn set_patch(&mut self, patch: Result<Patch, String>, cx: &mut Context<Self>) {
        let patch = Some(patch);
        if self.patch == patch {
            return;
        }
        let count = match &patch {
            Some(Ok(patch)) => patch.lines.len(),
            _ => 0,
        };
        // The same place, in the new lines.
        let place = self.list.logical_scroll_top();
        self.list.reset(count);
        if place.item_ix < count {
            self.list.scroll_to(place);
        }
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

    fn first_change(&self) -> usize {
        let Some(Ok(patch)) = &self.patch else {
            return 1;
        };
        let mut lines = patch.lines.iter();
        // Where lines are only removed: the next one.
        let changed = lines.position(|l| matches!(l.tag, Tag::Added | Tag::Removed));
        let after = &patch.lines[changed.unwrap_or(0)..];
        after.iter().find_map(|line| line.new).unwrap_or(1)
    }

    fn scroll(&mut self, by: impl Fn(Pixels) -> Pixels, cx: &mut Context<Self>) {
        let height = self.list.viewport_bounds().size.height;
        self.list.scroll_by(by(height));
        cx.notify();
    }

    fn render_line(&mut self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(line) = self.line(ix) else {
            return div().into_any_element();
        };
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        if line.tag == Tag::Gap {
            return div()
                .w_full()
                .px_3()
                .bg(theme.muted)
                .text_color(muted)
                .child("⋯")
                .into_any_element();
        }
        let color = match line.tag {
            Tag::Added => Some(theme.success),
            Tag::Removed => Some(theme.danger),
            _ => None,
        };
        let number = |number: Option<usize>| {
            div()
                .flex_shrink_0()
                .w(theme.mono_font_size * 3.2)
                .text_right()
                .text_color(muted)
                .child(number.map(|n| n.to_string()).unwrap_or_default())
        };
        let highlight = HighlightStyle {
            background_color: color.map(|color| color.opacity(0.3)),
            ..Default::default()
        };
        let marks = line.words.iter().map(|range| (range.clone(), highlight));
        // An empty text would have no height.
        let text = match line.text.is_empty() {
            true => " ".to_string(),
            false => line.text.clone(),
        };
        let text = StyledText::new(text).with_highlights(marks.collect::<Vec<_>>());
        let at = line.new;
        div()
            .id(ix)
            .flex()
            .w_full()
            .items_start()
            .gap_2()
            .pr_3()
            .when_some(color, |d, color| d.bg(color.opacity(0.12)))
            .child(number(line.old))
            .child(number(line.new))
            .child(
                div()
                    .flex_shrink_0()
                    .text_color(color.unwrap_or(muted))
                    .child(sign(line.tag)),
            )
            .child(div().flex_1().min_w_0().child(text))
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if let Some(at) = at.filter(|_| event.click_count() == 2) {
                    this.open(at, cx);
                }
            }))
            .into_any_element()
    }

    fn line(&self, ix: usize) -> Option<&Line> {
        self.patch.as_ref()?.as_ref().ok()?.lines.get(ix)
    }
}

fn sign(tag: Tag) -> &'static str {
    match tag {
        Tag::Added => "+",
        Tag::Removed => "-",
        Tag::Same | Tag::Gap => " ",
    }
}

impl Render for DiffView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (muted, border) = (theme.muted_foreground, theme.border);
        let (font, size) = (theme.mono_font_family.clone(), theme.mono_font_size);
        let patch = self.patch.as_ref();
        let (lines, note) = match patch {
            None => (None, None),
            Some(Err(said)) => (None, Some(SharedString::from(said.clone()))),
            Some(Ok(patch)) => {
                let lines = (patch.added, patch.removed);
                (Some(lines), patch.note.map(SharedString::from))
            }
        };
        let empty = self.list.item_count() == 0;
        let deleted = self.change.kind == Kind::Deleted;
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
        div()
            .id("git-diff")
            .key_context(DIFF_CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &ScrollUp, _, cx| this.scroll(|_| px(-40.), cx)))
            .on_action(cx.listener(|this, _: &ScrollDown, _, cx| this.scroll(|_| px(40.), cx)))
            .on_action(cx.listener(|this, _: &PageUp, _, cx| this.scroll(|h| h * -0.9, cx)))
            .on_action(cx.listener(|this, _: &PageDown, _, cx| this.scroll(|h| h * 0.9, cx)))
            .on_action(|_: &Close, window, cx| window.dispatch_action(Box::new(CloseTab), cx))
            .size_full()
            .flex()
            .flex_col()
            .child(header)
            .child(match empty {
                true => shared::ui::placeholder(note.unwrap_or_default(), cx).into_any_element(),
                false => div()
                    .flex_1()
                    .min_h_0()
                    .font_family(font)
                    .text_size(size)
                    .child(
                        list(
                            self.list.clone(),
                            cx.processor(|this, ix, _, cx| this.render_line(ix, cx)),
                        )
                        .size_full(),
                    )
                    .into_any_element(),
            })
    }
}
