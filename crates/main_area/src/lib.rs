//! Central area: a tab bar, a mode switcher (Preview / Source / Live), and the
//! view for the active tab. A tab owns one `Document` and its current
//! `ViewMode`; switching mode keeps the same tab and the same buffer.

mod views;

use std::path::PathBuf;

use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Selectable as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    tab::{Tab, TabBar},
};
use gpui_kit::*;
use mdi_core::{Document, ViewMode};

pub struct TabItem {
    pub document: Document,
    pub mode: ViewMode,
    source_scroll: UniformListScrollHandle,
}

pub struct MainArea {
    tabs: Vec<TabItem>,
    active: usize,
    error: Option<SharedString>,
}

impl MainArea {
    pub fn new() -> Self {
        Self {
            tabs: Vec::new(),
            active: 0,
            error: None,
        }
    }

    /// Opens `path` in a new tab, or focuses its tab if already open.
    pub fn open(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if let Some(ix) = self.tabs.iter().position(|t| t.document.path == path) {
            self.active = ix;
        } else {
            match Document::load(path.clone()) {
                Ok(document) => {
                    self.tabs.push(TabItem {
                        mode: ViewMode::default_for(document.kind),
                        document,
                        source_scroll: UniformListScrollHandle::new(),
                    });
                    self.active = self.tabs.len() - 1;
                    self.error = None;
                }
                Err(err) => self.error = Some(format!("{}: {err}", path.display()).into()),
            }
        }
        cx.notify();
    }

    fn active_tab(&mut self) -> Option<&mut TabItem> {
        self.tabs.get_mut(self.active)
    }

    pub fn set_mode(&mut self, mode: ViewMode, cx: &mut Context<Self>) {
        if let Some(tab) = self.active_tab()
            && mode.available_for(tab.document.kind)
        {
            tab.mode = mode;
            cx.notify();
        }
    }

    pub fn cycle_mode(&mut self, cx: &mut Context<Self>) {
        if let Some(tab) = self.active_tab() {
            tab.mode = tab.mode.next(tab.document.kind);
            cx.notify();
        }
    }

    pub fn activate_offset(&mut self, offset: isize, cx: &mut Context<Self>) {
        if !self.tabs.is_empty() {
            let len = self.tabs.len() as isize;
            self.active = (self.active as isize + offset).rem_euclid(len) as usize;
            cx.notify();
        }
    }

    pub fn close_active(&mut self, cx: &mut Context<Self>) {
        if self.active < self.tabs.len() {
            self.tabs.remove(self.active);
            self.active = self.active.min(self.tabs.len().saturating_sub(1));
            cx.notify();
        }
    }

    fn render_mode_switcher(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = self.tabs.get(self.active);
        div()
            .flex()
            .gap_1()
            .px_2()
            .children(ViewMode::ALL.into_iter().map(|mode| {
                let available = tab.is_some_and(|t| mode.available_for(t.document.kind));
                Button::new(mode.label())
                    .ghost()
                    .xsmall()
                    .label(mode.label())
                    .selected(tab.is_some_and(|t| t.mode == mode))
                    .disabled(!available)
                    .on_click(cx.listener(move |this, _, _, cx| this.set_mode(mode, cx)))
            }))
    }
}

impl Default for MainArea {
    fn default() -> Self {
        Self::new()
    }
}

impl Render for MainArea {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bg = cx.theme().background;

        let content: AnyElement = if let Some(err) = &self.error {
            shared::ui::placeholder(err.clone(), cx).into_any_element()
        } else if self.tabs.is_empty() {
            shared::ui::placeholder("Open a file from the tree (Ctrl+B)", cx).into_any_element()
        } else {
            let tab = &self.tabs[self.active];
            views::render(tab, cx)
        };

        let tab_bar = TabBar::new("main-tabs")
            .selected_index(self.active)
            .children(self.tabs.iter().map(|t| {
                let dirty = if t.document.dirty { " •" } else { "" };
                Tab::new().label(format!("{}{dirty}", t.document.file_name()))
            }))
            .suffix(self.render_mode_switcher(cx))
            .on_click(cx.listener(|this, ix: &usize, _, cx| {
                this.active = *ix;
                cx.notify();
            }));

        div()
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .bg(bg)
            .child(tab_bar)
            .child(div().flex_1().min_h_0().overflow_hidden().child(content))
    }
}
