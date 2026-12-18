//! The headings of each markdown tab, for the outline panel: built off the
//! UI thread once typing stops (like lint), and sent with `OutlineChanged`
//! whenever the active tab's list changes or another tab becomes active.

use std::{rc::Rc, time::Duration};

use gpui_kit::component::input::{EditorState, RopeExt as _};
use gpui_kit::*;
use mdi_core::{Heading, OutlineChanged, ViewMode};
use mdi_markdown::model::BlockKind;
use shared::FileKind;

use crate::MainArea;

/// Quiet time after the last edit before listing the headings again.
const DEBOUNCE: Duration = Duration::from_millis(300);

#[derive(Default)]
pub(crate) struct Outline {
    headings: Rc<[Heading]>,
    /// The pending run; replacing it cancels it.
    task: Option<Task<()>>,
}

/// Every heading of `text`, in order (also those in lists and quotes).
fn headings(text: &str) -> Vec<Heading> {
    mdi_markdown::parse(text)
        .blocks
        .into_iter()
        .filter_map(|block| match block.kind {
            BlockKind::Heading(level) => Some(Heading {
                level,
                text: block.inlines.text.into(),
                offset: block.range.start,
            }),
            _ => None,
        })
        .collect()
}

impl MainArea {
    /// Lists the headings of tab `ix` after `DEBOUNCE` (now if
    /// `!debounce`), replacing any pending run. Markdown files only.
    pub(crate) fn schedule_outline(&mut self, ix: usize, debounce: bool, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(ix) else {
            return;
        };
        if tab.document.kind != FileKind::Markdown {
            return;
        }
        let editor = tab.document.editor.clone();
        let rope = editor.read(cx).text().clone();
        tab.outline.task = Some(cx.spawn(async move |this, cx| {
            if debounce {
                cx.background_executor().timer(DEBOUNCE).await;
            }
            let headings = cx
                .background_spawn(async move { headings(&rope.to_string()) })
                .await;
            this.update(cx, |this, cx| this.show_outline(editor, headings, cx))
                .ok();
        }));
    }

    fn show_outline(
        &mut self,
        editor: Entity<EditorState>,
        headings: Vec<Heading>,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.tabs.iter().position(|t| t.document.editor == editor) else {
            return;
        };
        let outline = &mut self.tabs[ix].outline;
        outline.task = None;
        if *outline.headings != *headings {
            outline.headings = headings.into();
            if ix == self.active {
                self.emit_outline(cx);
            }
        }
    }

    /// Sends the active tab's headings (none without a tab).
    pub(crate) fn emit_outline(&mut self, cx: &mut Context<Self>) {
        let headings = self
            .tabs
            .get(self.active)
            .map(|t| t.outline.headings.clone())
            .unwrap_or_default();
        cx.emit(OutlineChanged(headings));
    }

    /// Shows byte `offset` of the active document: Source puts the cursor
    /// there, the Preview scrolls to its block.
    pub fn reveal(&mut self, offset: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        match tab.mode {
            ViewMode::Source => {
                let editor = tab.document.editor.clone();
                editor.update(cx, |state, cx| {
                    let offset = offset.min(state.text().len());
                    let position = state.text().offset_to_position(offset);
                    state.set_cursor_position(position, window, cx);
                    state.focus_handle(cx).focus(window, cx);
                });
            }
            ViewMode::Preview => {
                let view = self.preview(self.active, window, cx);
                view.update(cx, |view, cx| {
                    view.scroll_to_offset(offset);
                    cx.notify();
                });
                window.focus(&view.focus_handle(cx), cx);
            }
            ViewMode::LivePreview => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::headings;

    #[test]
    fn lists_headings_with_levels_and_offsets() {
        let text = "# Title\n\ntext\n\n## **Bold** part\n\n- item\n\nSetext\n---\n";
        let found: Vec<_> = headings(text)
            .into_iter()
            .map(|h| (h.level, h.text.to_string(), h.offset))
            .collect();
        assert_eq!(
            found,
            [
                (1, "Title".to_string(), 0),
                (2, "Bold part".to_string(), 15),
                (2, "Setext".to_string(), 41),
            ]
        );
    }
}
