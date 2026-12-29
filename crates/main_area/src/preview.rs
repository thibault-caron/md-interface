//! The Preview of the active tab: made on first show, kept in sync with
//! the parse, styled from the theme: Visual mode, which adds the editor's
//! cursor when unlocked.

use super::*;

impl MainArea {
    /// Gives the active tab's Preview, if shown, the current theme, its
    /// file's folder (images; it changes on "Save As") and, unlocked,
    /// the editor's cursor.
    pub(crate) fn update_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self
            .tabs
            .get(self.active)
            .filter(|t| t.mode == ViewMode::Visual)
        else {
            return;
        };
        let dir = tab.document.path.parent().map(Into::into);
        let view = self.preview(self.active, window, cx);
        let style = preview_style(cx);
        view.update(cx, |view, cx| {
            view.set_style(style, cx);
            view.set_base_dir(dir, cx);
        });
        self.update_live_cursor(self.active, cx);
    }

    /// The view of the active tab in Visual mode.
    pub fn shown_view(&self) -> Option<Entity<MarkdownView>> {
        let tab = self
            .tabs
            .get(self.active)
            .filter(|t| t.mode == ViewMode::Visual)?;
        Some(tab.preview.as_ref()?.view.clone())
    }

    /// The Preview of tab `ix`, made on first use.
    pub(crate) fn preview(
        &mut self,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<MarkdownView> {
        if let Some(preview) = &self.tabs[ix].preview {
            return preview.view.clone();
        }
        let style = preview_style(cx);
        let parse = self.tabs[ix].parse.clone();
        let view = cx.new(|cx| MarkdownView::new(parse, style, cx));
        let events = cx.subscribe_in(&view, window, |this, _, event, window, cx| match event {
            PreviewEvent::LinkClicked(url) => this.open_link(url, window, cx),
            PreviewEvent::Moved => this.update_section(cx),
            PreviewEvent::TableEdited(edit) => this.edit_table(*edit, window, cx),
            PreviewEvent::CursorPlaced(hidden) => {
                if let Some(editor) = this.active_editor() {
                    let text = editor.read(cx).text();
                    let before = hidden.start.checked_sub(1);
                    let before = before.and_then(|i| text.get_byte(i));
                    this.move_cursor(cursor_in(hidden.clone(), before), cx);
                }
            }
        });
        self.tabs[ix].preview = Some(Preview {
            view: view.clone(),
            _events: events,
        });
        view
    }

    /// Puts the active tab's editor cursor, which Visual mode shows, at byte
    /// `offset`.
    pub(crate) fn move_cursor(&mut self, offset: usize, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get(self.active) {
            tab.document.editor.update(cx, |state, cx| {
                let offset = offset.min(state.text().len());
                state.set_selected_range(offset..offset, cx);
            });
            cx.notify();
        }
    }
}

/// The Preview's colors and fonts, from the app theme.
fn preview_style(cx: &App) -> PreviewStyle {
    let theme = cx.theme();
    let settings = cx.try_global::<mdi_core::Settings>();
    PreviewStyle {
        text: theme.foreground,
        colors: crate::colors::preview_colors(cx),
        muted_text: theme.muted_foreground,
        border: theme.border,
        code_background: theme.muted,
        popup_background: theme.popover,
        link: theme.link,
        selection: theme.selection,
        cursor: theme.caret,
        font_family: settings.map_or(theme.font_family.clone(), |s| {
            SharedString::from(s.text_font().to_string())
        }),
        mono_font_family: theme.mono_font_family.clone(),
        // The document's size, like Source; unset, a little larger than the
        // interface (Source's own, for monospace, is too small for prose).
        font_size: settings.map_or(theme.font_size, |s| {
            px(s.content_size(theme.font_size.as_f32() + 1.0))
        }),
    }
}
