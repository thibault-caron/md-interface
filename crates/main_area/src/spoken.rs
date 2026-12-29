//! What "read aloud" says of the active tab, and showing where it is.
//! Reading it is not done here: the app gives it to `mdi_speech`.

use super::*;

/// Texts to say, one after the other.
pub struct Spoken {
    pub texts: Vec<String>,
    /// Where to start in them; past the end if there is nothing to say.
    pub first: usize,
    pub places: Places,
    /// That of the front matter.
    pub language: Option<String>,
}

/// Where the blocks of a [`Spoken`] are.
pub struct Places {
    editor: EntityId,
    /// Each text's; they follow the edits.
    starts: Vec<usize>,
}

impl MainArea {
    /// The selection, else all, to start from the cursor, or from the top of
    /// the screen if no cursor is shown. `None`: not a markdown tab.
    pub fn spoken(&self, cx: &App) -> Option<Spoken> {
        let tab = self
            .tabs
            .get(self.active)
            .filter(|_| self.guest.is_none())?;
        if tab.document.kind != FileKind::Markdown {
            return None;
        }
        let editor = tab.document.editor.read(cx);
        let view = self.shown_view().map(|view| {
            let view = view.read(cx);
            (view.selected_blocks(), view.current_offset().unwrap_or(0))
        });
        let all = |from| {
            tab.parse.read(|p| {
                let from = p.block_at(from).map_or(from, |b| b.range.start);
                (p.spoken(), from)
            })
        };
        let (blocks, from) = match view {
            Some((Some(selected), _)) => (selected, 0),
            Some((None, top)) if tab.is_locked() => all(top),
            None if !editor.selected_range().is_empty() => {
                let range = editor.selected_range();
                let selected = editor.text().slice(range.clone()).to_string();
                let blocks = mdi_markdown::parse(&selected).spoken();
                let moved = blocks
                    .into_iter()
                    .map(|(at, text)| (range.start + at, text));
                (moved.collect(), 0)
            }
            _ => all(editor.cursor()),
        };
        let (starts, texts): (Vec<_>, _) = blocks.into_iter().unzip();
        let editor = tab.document.editor.entity_id();
        Some(Spoken {
            texts,
            first: starts.partition_point(|&at| at < from),
            places: Places { editor, starts },
            language: tab.parse.read(|p| p.language()),
        })
    }

    /// What is read aloud from now on; none: it has ended.
    pub fn set_reading(&mut self, places: Option<Places>, cx: &mut Context<Self>) {
        let before = std::mem::replace(&mut self.reading, places);
        if let Some(ix) = before.and_then(|p| self.tab_with(p.editor)) {
            self.show_spoken(ix, None, cx);
        }
    }

    /// The reading comes to text `text`: marks its block, and scrolls to it
    /// if the user was following, or `asked` for it.
    pub fn reads(&mut self, text: usize, asked: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(places) = &self.reading else {
            return;
        };
        let Some((ix, &at)) = self.tab_with(places.editor).zip(places.starts.get(text)) else {
            return;
        };
        if ix == self.active && self.guest.is_none() {
            match self.tabs[ix].mode {
                ViewMode::Visual => {
                    let view = self.tab_view(ix, window, cx);
                    view.update(cx, |view, cx| view.follow_spoken(at, asked, cx));
                }
                ViewMode::Source => self.follow_in_source(ix, at, asked, cx),
            }
        }
        self.show_spoken(ix, Some(at), cx);
    }

    fn show_spoken(&mut self, ix: usize, at: Option<usize>, cx: &mut Context<Self>) {
        let tab = &self.tabs[ix];
        tab.spoken.set(at);
        // Source's colors; Visual gets it with the next frame.
        tab.document.editor.update(cx, |_, cx| cx.notify());
        cx.notify();
    }

    /// As [`MarkdownView::follow_spoken`].
    fn follow_in_source(&self, ix: usize, at: usize, asked: bool, cx: &mut Context<Self>) {
        let tab = &self.tabs[ix];
        let range = |at| tab.parse.read(|p| Some(p.block_at(at)?.range));
        let (before, now) = (tab.spoken.get().and_then(range), range(at));
        tab.document.editor.update(cx, |state, cx| {
            let Some((now, screen)) = now.zip(state.visible_row_range()) else {
                return;
            };
            let rows = |block: Range<usize>| {
                let row = |at| state.text().offset_to_point(at).row;
                // Its end may be the start of the next line.
                row(block.start)..row(block.end.max(block.start + 1) - 1) + 1
            };
            let left = before.map(rows);
            let left =
                !asked && left.is_some_and(|r| r.end <= screen.start || r.start >= screen.end);
            let now = rows(now);
            if !left && (now.start < screen.start || now.end > screen.end) {
                place::scroll_to_row(state, now.start, cx);
            }
        });
    }

    /// Tab `ix` was edited: `start..old_end` became `start..new_end`.
    pub(crate) fn spoken_follow_edit(
        &mut self,
        ix: usize,
        start: usize,
        old_end: usize,
        new_end: usize,
    ) {
        let tab = &self.tabs[ix];
        let editor = tab.document.editor.entity_id();
        let Some(places) = self.reading.as_mut().filter(|p| p.editor == editor) else {
            return;
        };
        let moved = |at: usize| match at {
            _ if at >= old_end => at - old_end + new_end,
            _ => at.min(start),
        };
        for at in &mut places.starts {
            *at = moved(*at);
        }
        tab.spoken.set(tab.spoken.get().map(moved));
    }

    /// The text of the block marked as read aloud in the active tab.
    pub fn marked_as_read(&self, cx: &App) -> Option<String> {
        let tab = self.tabs.get(self.active)?;
        let at = tab.spoken.get()?;
        let range = tab.parse.read(|p| Some(p.block_at(at)?.range))?;
        Some(tab.document.editor.read(cx).text().slice(range).to_string())
    }
}
