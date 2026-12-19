//! The headings of each markdown tab, for the outline panel: read from the
//! tab's parse once typing stops, and sent with `OutlineChanged` whenever
//! the active tab's list changes or another tab becomes active. Only when
//! the panel is built in (`MainArea::enable_outline`).

use std::{rc::Rc, time::Duration};

use gpui_kit::component::input::RopeExt as _;
use gpui_kit::*;
use mdi_core::{Heading, OutlineChanged, ViewMode};
use mdi_markdown::Parsed;
use mdi_markdown::model::BlockKind;

use crate::MainArea;

/// Quiet time after the last edit before listing the headings again.
const DEBOUNCE: Duration = Duration::from_millis(300);

#[derive(Default)]
pub(crate) struct Outline {
    headings: Rc<[Heading]>,
    /// The parse version `headings` come from.
    version: u64,
    /// The pending update; replacing it cancels it.
    task: Option<Task<()>>,
}

fn headings(parsed: &Parsed) -> Vec<Heading> {
    parsed
        .heading_ids()
        .filter_map(|(block, id)| match block.kind {
            BlockKind::Heading(level) => Some(Heading {
                level,
                text: block.inlines.plain().into(),
                offset: block.range.start,
                id: id.into(),
            }),
            _ => None,
        })
        .collect()
}

impl MainArea {
    /// Lists the outline panel's headings (call before the first file
    /// opens). Without it, no work is done for an outline.
    pub fn enable_outline(&mut self) {
        self.outline_enabled = true;
    }

    /// Lists the headings of tab `ix` from its parse, after `DEBOUNCE` if
    /// `debounce`, replacing any pending update.
    pub(crate) fn schedule_outline(&mut self, ix: usize, debounce: bool, cx: &mut Context<Self>) {
        if !self.outline_enabled {
            return;
        }
        let Some(tab) = self.tabs.get_mut(ix) else {
            return;
        };
        if !debounce {
            tab.outline.task = None;
            self.show_outline(ix, cx);
            return;
        }
        let editor = tab.document.editor.clone();
        tab.outline.task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DEBOUNCE).await;
            this.update(cx, |this, cx| {
                if let Some(ix) = this.tabs.iter().position(|t| t.document.editor == editor) {
                    this.tabs[ix].outline.task = None;
                    this.show_outline(ix, cx);
                }
            })
            .ok();
        }));
    }

    fn show_outline(&mut self, ix: usize, cx: &mut Context<Self>) {
        let tab = &mut self.tabs[ix];
        // No heading touched since the list was made: keep it. Its offsets
        // may be stale, which `reveal` handles (`version` stays the list's).
        if tab.outline.version > 0 && tab.parse.headings_version() <= tab.outline.version {
            return;
        }
        let headings = tab.parse.read(headings);
        let outline = &mut tab.outline;
        outline.version = tab.parse.version();
        if *outline.headings != *headings {
            outline.headings = headings.into();
            if ix == self.active {
                self.emit_outline(cx);
            }
        }
    }

    /// Sends the active tab's headings (none without a tab).
    pub(crate) fn emit_outline(&mut self, cx: &mut Context<Self>) {
        let tab = self.tabs.get(self.active);
        cx.emit(OutlineChanged {
            path: tab.map(|t| t.document.path.clone()),
            headings: tab.map(|t| t.outline.headings.clone()).unwrap_or_default(),
        });
    }

    /// Shows byte `offset` of the active document: Source puts the cursor
    /// there, the Preview scrolls to its block.
    pub fn reveal(&mut self, mut offset: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        // Typed since the list was made: same heading, current offset.
        if tab.outline.version != tab.parse.version()
            && let Some(n) = tab.outline.headings.iter().position(|h| h.offset == offset)
            && let Some(start) = tab
                .parse
                .read(|p| p.headings().nth(n).map(|block| block.range.start))
        {
            offset = start;
        }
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
        let found: Vec<_> = headings(&mdi_markdown::parse(text))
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
