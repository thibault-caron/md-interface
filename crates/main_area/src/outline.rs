//! The headings of each markdown tab, for the outline panel: read from the
//! tab's parse once typing stops, and sent with `OutlineChanged` whenever
//! the active tab's list changes or another tab becomes active. Only when
//! the panel is built in (`MainArea::enable_outline`).

use std::{rc::Rc, time::Duration};

use gpui_kit::component::input::RopeExt as _;
use gpui_kit::component::{WindowExt as _, notification::Notification};
use gpui_kit::*;
use mdi_core::TransactionExt as _;
use mdi_core::{Heading, OutlineChanged, SectionChanged, ViewMode};
use mdi_markdown::Parsed;
use mdi_markdown::commands::SectionEdit;
use mdi_markdown::model::BlockKind;

use crate::{MainArea, TabItem};

/// Quiet time after the last edit before listing the headings again.
const DEBOUNCE: Duration = Duration::from_millis(300);

#[derive(Default)]
pub(crate) struct Outline {
    headings: Rc<[Heading]>,
    /// The parse version `headings` come from.
    version: u64,
    /// The pending update; replacing it cancels it.
    task: Option<Task<()>>,
    /// Where the heading of the section just edited is now. The next list
    /// tells the panel, and does not wait: more keys may come.
    moved: Option<usize>,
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
        if !debounce || tab.outline.moved.is_some() {
            tab.outline.task = None;
            self.show_outline(ix, cx);
            return;
        }
        let editor = tab.document.editor.clone();
        tab.outline.task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DEBOUNCE).await;
            this.update(cx, |this, cx| {
                if let Some(ix) = this.tab_of(&editor) {
                    this.tabs[ix].outline.task = None;
                    this.show_outline(ix, cx);
                }
            })
            .ok();
        }));
    }

    /// Lists tab `ix`'s headings off the UI thread (95 ms in a dev build
    /// for 45k headings), from a copy of its parse (one shared tree: free).
    fn show_outline(&mut self, ix: usize, cx: &mut Context<Self>) {
        let tab = &mut self.tabs[ix];
        // No heading touched since the list was made: keep it. Its offsets
        // may be stale, which `reveal` handles (`version` stays the list's).
        if tab.outline.version > 0 && tab.parse.headings_version() <= tab.outline.version {
            return;
        }
        let parsed = tab.parse.read(Parsed::clone);
        let version = tab.parse.version();
        let editor = tab.document.editor.clone();
        let list = cx.background_spawn(async move { headings(&parsed) });
        tab.outline.task = Some(cx.spawn(async move |this, cx| {
            let headings = list.await;
            this.update(cx, |this, cx| {
                let Some(ix) = this.tab_of(&editor) else {
                    return;
                };
                let outline = &mut this.tabs[ix].outline;
                outline.task = None;
                outline.version = version;
                let moved = outline.moved.take();
                let moved = moved.and_then(|at| headings.iter().position(|h| h.offset == at));
                // Two sections alike may have traded places.
                if *outline.headings != *headings || moved.is_some() {
                    outline.headings = headings.into();
                    if ix == this.active {
                        return this.emit_outline(moved, cx);
                    }
                }
                // Held back while the list was behind.
                this.update_section(cx);
            })
            .ok();
        }));
    }

    /// Sends the active tab's headings (none without a tab), and the one of
    /// the section just edited.
    pub(crate) fn emit_outline(&mut self, moved: Option<usize>, cx: &mut Context<Self>) {
        self.section = self.current_section(cx);
        let tab = self.tabs.get(self.active);
        cx.emit(OutlineChanged {
            section: self.section,
            moved,
            path: tab.map(|t| t.document.path.clone()),
            headings: tab.map(|t| t.outline.headings.clone()).unwrap_or_default(),
        });
    }

    /// Tells the outline if the active tab is now in another section: not
    /// while its list of headings is behind the parse, which would point to
    /// the wrong one (told once it is made).
    pub(crate) fn update_section(&mut self, cx: &mut Context<Self>) {
        let behind = |t: &TabItem| t.parse.headings_version() > t.outline.version;
        if !self.outline_enabled || self.tabs.get(self.active).is_some_and(behind) {
            return;
        }
        let section = self.current_section(cx);
        if section != self.section {
            self.section = section;
            cx.emit(SectionChanged(section));
        }
    }

    /// The heading the cursor (Source) or the scroll position (Visual) of
    /// the active tab is under, by index.
    fn current_section(&self, cx: &App) -> Option<usize> {
        let tab = self.tabs.get(self.active)?;
        let offset = match tab.mode {
            ViewMode::Source => tab.document.editor.read(cx).cursor(),
            ViewMode::Visual => tab.view.as_ref()?.entity.read(cx).current_offset()?,
        };
        tab.parse.read(|p| p.heading_ix_at(offset))
    }

    /// Shows the heading that the outline has at `offset`.
    pub fn reveal_heading(
        &mut self,
        mut offset: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.leave_guest(window, cx);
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
        self.reveal(offset, window, cx);
    }

    /// `edit` on the section of heading `ix` of the outline, or of the one
    /// the cursor is in. Says why if it can't be.
    pub fn edit_section(
        &mut self,
        ix: Option<usize>,
        edit: SectionEdit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.leave_guest(window, cx);
        self.end_deletes(cx);
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let locked = tab.mode == ViewMode::Visual && !tab.edits_visual();
        // The place may be another heading's by now.
        let behind = ix.is_some() && tab.parse.headings_version() > tab.outline.version;
        let editor = tab.document.editor.clone();
        // `None` while a whole parse runs.
        let parsed = tab.parse.current().filter(|_| !behind);
        let edited = match parsed {
            _ if locked => Err("unlock the text to edit it"),
            None => return,
            Some(parsed) => {
                let state = editor.read(cx);
                let cursor = state.cursor();
                parsed.edit_section(ix, edit, &state.text().to_string(), cursor)
            }
        };
        match edited {
            Ok((tx, heading)) => {
                self.tabs[self.active].outline.moved = Some(heading);
                tx.apply(&editor, window, cx);
                self.visual_edited(cx);
            }
            Err(why) => {
                let note = Notification::warning(format!("Not done: {why}"));
                window.push_notification(note, cx);
            }
        }
    }

    /// Shows byte `offset` of the active document: Source puts the cursor
    /// there, Visual scrolls to its block, and does both if unlocked.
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
            ViewMode::Visual => {
                if tab.edits_visual() {
                    self.move_cursor(offset, cx);
                    self.visual_unselect(cx);
                }
                let view = self.tab_view(self.active, window, cx);
                view.update(cx, |view, cx| {
                    view.scroll_to_offset(offset);
                    cx.notify();
                });
                window.focus(&view.focus_handle(cx), cx);
            }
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
