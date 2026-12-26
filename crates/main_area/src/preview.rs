//! The Preview of the active tab: made on first show, kept in sync with
//! the parse, styled from the theme.

use super::*;

impl MainArea {
    /// Gives the active tab's Preview, if shown, the current theme and its
    /// file's folder (images; it changes on "Save As").
    pub(crate) fn update_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dir = match self.tabs.get(self.active) {
            Some(tab) if tab.mode == ViewMode::Preview => {
                tab.document.path.parent().map(Into::into)
            }
            _ => return,
        };
        let view = self.preview(self.active, window, cx);
        let style = preview_style(cx);
        view.update(cx, |view, cx| {
            view.set_style(style, cx);
            view.set_base_dir(dir, cx);
        });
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
        });
        // It scrolled, maybe to another section.
        let scroll = cx.observe(&view, |this, _, cx| this.update_section(cx));
        self.tabs[ix].preview = Some(Preview {
            view: view.clone(),
            _events: [events, scroll],
        });
        view
    }
}

/// The Preview's colors and fonts, from the app theme.
fn preview_style(cx: &App) -> PreviewStyle {
    let theme = cx.theme();
    PreviewStyle {
        text: theme.foreground,
        colors: crate::colors::preview_colors(cx),
        muted_text: theme.muted_foreground,
        border: theme.border,
        code_background: theme.muted,
        popup_background: theme.popover,
        link: theme.link,
        selection: theme.selection,
        font_family: theme.font_family.clone(),
        mono_font_family: theme.mono_font_family.clone(),
        // The document's size, like Source; unset, the UI size as before
        // (the Source default, 13 px monospace, is too small for prose).
        font_size: cx
            .try_global::<mdi_core::Settings>()
            .map_or(theme.font_size, |s| {
                px(s.content_size(theme.font_size.as_f32()))
            }),
    }
}
