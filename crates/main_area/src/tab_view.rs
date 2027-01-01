//! The drawn page of the active tab: made on first show, kept in sync with
//! the parse, styled from the theme: Visual mode, which adds the editor's
//! cursor when unlocked.

use super::*;

impl MainArea {
    /// Gives the active tab's view, if shown, the current theme, its
    /// file's folder (images; it changes on "Save As") and, unlocked,
    /// the editor's cursor.
    pub(crate) fn update_view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self
            .tabs
            .get(self.active)
            .filter(|t| t.mode == ViewMode::Visual)
        else {
            return;
        };
        let dir = tab.document.path.parent().map(Into::into);
        let spoken = tab.spoken.get();
        let view = self.tab_view(self.active, window, cx);
        let style = view_style(&self.code_colors.borrow(), cx);
        view.update(cx, |view, cx| {
            view.set_style(style, cx);
            view.set_base_dir(dir, cx);
            view.set_spoken(spoken, cx);
        });
        self.update_visual_cursor(self.active, cx);
        self.update_misspelled(self.active, cx);
    }

    /// The view of the active tab in Visual mode.
    pub fn shown_view(&self) -> Option<Entity<MarkdownView>> {
        let tab = self
            .tabs
            .get(self.active)
            .filter(|t| t.mode == ViewMode::Visual)?;
        Some(tab.view.as_ref()?.entity.clone())
    }

    /// The view of tab `ix`, made on first use.
    pub(crate) fn tab_view(
        &mut self,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<MarkdownView> {
        if let Some(view) = &self.tabs[ix].view {
            return view.entity.clone();
        }
        let style = view_style(&self.code_colors.borrow(), cx);
        let parse = self.tabs[ix].parse.clone();
        let view = cx.new(|cx| MarkdownView::new(parse, style, cx));
        let events = cx.subscribe_in(&view, window, |this, view, event, window, cx| match event {
            ViewEvent::LinkClicked(url) => this.open_link(url, window, cx),
            ViewEvent::ImagesFound => this.watch_folders(cx),
            ViewEvent::Moved => this.update_section(cx),
            ViewEvent::TableEdited(edit) => this.edit_table(*edit, window, cx),
            ViewEvent::ValuesWanted(key) => this.find_values(key.clone(), view, cx),
            ViewEvent::KeysWanted => this.find_keys(view, cx),
            ViewEvent::PropertyEdited(key, edit) => {
                // Maybe not the active one any more: a field left by going to
                // another tab.
                let of = |tab: &TabItem| tab.view.as_ref().is_some_and(|v| v.entity == *view);
                if let Some(ix) = this.tabs.iter().position(of) {
                    this.edit_front_matter(ix, key, edit, window, cx);
                }
            }
            ViewEvent::CursorPlaced(hidden) => {
                if let Some(editor) = this.active_editor() {
                    let text = editor.read(cx).text();
                    let before = hidden.start.checked_sub(1);
                    let before = before.and_then(|i| text.get_byte(i));
                    this.move_cursor(cursor_in(hidden.clone(), before), cx);
                }
            }
        });
        let changes = cx.observe(&view, |this, _, cx| this.sync_file_info(cx));
        self.tabs[ix].view = Some(TabView {
            entity: view.clone(),
            _events: events,
            _changes: changes,
            misspelled: None,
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

/// The view's colors and fonts, from the app theme.
fn view_style(code: &CodeColors, cx: &App) -> ViewStyle {
    let theme = cx.theme();
    let settings = cx.try_global::<mdi_core::Settings>();
    ViewStyle {
        text: theme.foreground,
        colors: crate::colors::visual_colors(cx),
        code_colors: crate::colors::shows_all(cx).then(|| code.clone()),
        muted_text: theme.muted_foreground,
        border: theme.border,
        code_background: theme.muted,
        popup_background: theme.popover,
        link: theme.link,
        selection: theme.selection,
        cursor: theme.caret,
        found: theme.yellow.opacity(0.25),
        found_current: theme.yellow.opacity(0.6),
        // As in Source.
        misspelled: theme.highlight_theme.style.status.info(cx),
        font_family: settings.map_or(theme.font_family.clone(), |s| {
            SharedString::from(s.text_font().to_string())
        }),
        mono_font_family: theme.mono_font_family.clone(),
        // The document's size, like Source; unset, a little larger than the
        // interface (Source's own, for monospace, is too small for prose).
        font_size: settings.map_or(theme.font_size, |s| {
            px(s.content_size(theme.font_size.as_f32() + 1.0))
        }),
        line_numbers: settings.is_some_and(|s| s.visual_line_numbers),
    }
}
