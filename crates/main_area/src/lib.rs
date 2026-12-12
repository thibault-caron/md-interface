//! Central area: a tab bar, a mode switcher (Preview / Source / Live), and the
//! view for the active tab. A tab owns one `Document` and its current
//! `ViewMode`; switching mode keeps the same tab and the same buffer.

mod views;

use std::path::PathBuf;

use gpui_kit::component::input::EditorState;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Selectable as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    input::InputEvent,
    tab::{Tab, TabBar},
};
use gpui_kit::*;
use mdi_core::{Document, ViewMode};

pub struct TabItem {
    pub document: Document,
    pub mode: ViewMode,
    /// Text handed to the (temporary) preview, rebuilt only after an edit.
    preview_text: Option<SharedString>,
    _changes: Subscription,
}

pub struct MainArea {
    tabs: Vec<TabItem>,
    active: usize,
    /// Last open/save error, shown above the content until the next success.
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
    pub fn open(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ix) = self.tabs.iter().position(|t| t.document.path == path) {
            self.active = ix;
        } else {
            match Document::load(path.clone(), window, cx) {
                Ok(document) => {
                    let changes = cx.subscribe(&document.editor, Self::on_editor_event);
                    self.tabs.push(TabItem {
                        mode: ViewMode::default_for(document.kind),
                        document,
                        preview_text: None,
                        _changes: changes,
                    });
                    self.active = self.tabs.len() - 1;
                    self.error = None;
                }
                Err(err) => self.error = Some(format!("{}: {err}", path.display()).into()),
            }
        }
        self.focus_active(window, cx);
        cx.notify();
    }

    fn on_editor_event(
        &mut self,
        editor: Entity<EditorState>,
        event: &InputEvent,
        cx: &mut Context<Self>,
    ) {
        if let InputEvent::Change = event
            && let Some(tab) = self.tabs.iter_mut().find(|t| t.document.editor == editor)
        {
            tab.document.dirty = true;
            tab.preview_text = None;
            cx.notify();
        }
    }

    fn active_tab(&mut self) -> Option<&mut TabItem> {
        self.tabs.get_mut(self.active)
    }

    /// Gives keyboard focus to the active tab's editor when it is shown.
    fn focus_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get(self.active)
            && tab.mode == ViewMode::Source
        {
            let editor = tab.document.editor.clone();
            editor.update(cx, |state, cx| state.focus(window, cx));
        }
    }

    pub fn set_mode(&mut self, mode: ViewMode, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.active_tab()
            && mode.available_for(tab.document.kind)
        {
            tab.mode = mode;
            self.focus_active(window, cx);
            cx.notify();
        }
    }

    pub fn cycle_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.active_tab() {
            tab.mode = tab.mode.next(tab.document.kind);
            self.focus_active(window, cx);
            cx.notify();
        }
    }

    pub fn activate(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if ix < self.tabs.len() {
            self.active = ix;
            self.focus_active(window, cx);
            cx.notify();
        }
    }

    pub fn activate_offset(&mut self, offset: isize, window: &mut Window, cx: &mut Context<Self>) {
        if !self.tabs.is_empty() {
            let len = self.tabs.len() as isize;
            let ix = (self.active as isize + offset).rem_euclid(len) as usize;
            self.activate(ix, window, cx);
        }
    }

    /// Closes the active tab. Unsaved changes are lost for now (no prompt yet).
    pub fn close_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.active < self.tabs.len() {
            self.tabs.remove(self.active);
            self.active = self.active.min(self.tabs.len().saturating_sub(1));
            self.focus_active(window, cx);
            cx.notify();
        }
    }

    pub fn save_active(&mut self, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        self.error = match tab.document.save(cx) {
            Ok(()) => None,
            Err(err) => Some(format!("Save failed: {}: {err}", tab.document.path.display()).into()),
        };
        cx.notify();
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
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.set_mode(mode, window, cx)),
                    )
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
        let theme = cx.theme();
        let (bg, danger) = (theme.background, theme.danger);

        if let Some(tab) = self.tabs.get_mut(self.active)
            && tab.mode == ViewMode::Preview
            && tab.preview_text.is_none()
        {
            tab.preview_text = Some(tab.document.text(cx));
        }

        let content: AnyElement = if self.tabs.is_empty() {
            let msg = self
                .error
                .clone()
                .unwrap_or_else(|| "Open a file from the tree (Ctrl+B)".into());
            shared::ui::placeholder(msg, cx).into_any_element()
        } else {
            views::render(&self.tabs[self.active], cx)
        };
        let banner = (!self.tabs.is_empty())
            .then(|| self.error.clone())
            .flatten()
            .map(|err| div().px_3().py_1().text_sm().text_color(danger).child(err));

        let tab_bar = TabBar::new("main-tabs")
            .selected_index(self.active)
            .children(self.tabs.iter().map(|t| {
                let dirty = if t.document.dirty { " •" } else { "" };
                Tab::new().label(format!("{}{dirty}", t.document.file_name()))
            }))
            .suffix(self.render_mode_switcher(cx))
            .on_click(cx.listener(|this, ix: &usize, window, cx| this.activate(*ix, window, cx)));

        div()
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .bg(bg)
            .child(tab_bar)
            .children(banner)
            .child(div().flex_1().min_h_0().overflow_hidden().child(content))
    }
}
