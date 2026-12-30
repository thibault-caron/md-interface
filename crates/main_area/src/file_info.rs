//! The status bar's word count, and line and column of the cursor in Source,
//! for the active tab.
//!
//! Its own small view, as the problem count: a cursor move redraws neither
//! the main area nor the status bar.

use std::time::Duration;

use gpui_kit::component::input::{EditorState, Rope, RopeExt as _};
use gpui_kit::component::{ActiveTheme as _, tooltip::Tooltip};
use gpui_kit::*;
use mdi_core::ViewMode;
use shared::FileKind;

use crate::MainArea;

/// Quiet time after the last edit before counting again.
const DEBOUNCE: Duration = Duration::from_millis(300);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Counts {
    /// Between white space, with a letter or a digit: not `#`, `-` or `|`.
    pub words: usize,
    /// Without the line breaks.
    pub chars: usize,
}

impl Counts {
    fn of(text: impl Iterator<Item = char>) -> Self {
        let mut counts = Self::default();
        // The word being read is counted.
        let mut counted = false;
        for c in text {
            if c.is_whitespace() {
                counted = false;
            } else if !counted && c.is_alphanumeric() {
                counted = true;
                counts.words += 1;
            }
            counts.chars += usize::from(!matches!(c, '\n' | '\r'));
        }
        counts
    }
}

/// A tab's counts.
#[derive(Default)]
pub(crate) struct WordCount {
    /// `None`: not counted yet, or not prose.
    counts: Option<Counts>,
    /// The pending count; replacing it cancels it.
    task: Option<Task<()>>,
}

#[derive(Default)]
pub struct FileInfo {
    /// Line and column of the cursor, from 1. Only in Source.
    position: Option<(usize, usize)>,
    counts: Option<Counts>,
}

impl FileInfo {
    pub fn position(&self) -> Option<(usize, usize)> {
        self.position
    }

    pub fn counts(&self) -> Option<Counts> {
        self.counts
    }
}

impl Render for FileInfo {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let position = self
            .position
            .map(|(line, column)| div().child(format!("Ln {line}, Col {column}")));
        let counts = self.counts.map(|Counts { words, chars }| {
            let s = |n| if n == 1 { "" } else { "s" };
            let tooltip = format!("{} character{}", grouped(chars), s(chars));
            div()
                .id("word-count")
                .child(format!("{} word{}", grouped(words), s(words)))
                .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
        });
        div()
            .flex()
            .gap_3()
            .px_2()
            .text_xs()
            .text_color(cx.theme().muted_foreground)
            .children(position)
            .children(counts)
    }
}

/// `1234567` as `1,234,567`.
fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// Line and column (in characters) of the cursor, from 1.
fn position(editor: &EditorState) -> (usize, usize) {
    let (text, cursor) = (editor.text(), editor.cursor());
    let row = text.offset_to_point(cursor).row;
    let before = text.slice(text.line_start_offset(row)..cursor);
    (row + 1, before.chars().count() + 1)
}

impl MainArea {
    /// The status bar's word count and cursor position (the workspace places
    /// it).
    pub fn file_info(&self) -> Entity<FileInfo> {
        self.file_info.clone()
    }

    /// Brings it up to the active tab; nothing under a guest.
    pub(crate) fn sync_file_info(&self, cx: &mut App) {
        let tab = self.tabs.get(self.active);
        let tab = tab.filter(|_| self.guest.is_none());
        let position = tab
            .filter(|t| t.mode == ViewMode::Source)
            .map(|t| position(t.document.editor.read(cx)));
        let counts = tab.and_then(|t| t.word_count.counts);
        self.file_info.update(cx, |info, cx| {
            if (info.position, info.counts) != (position, counts) {
                (info.position, info.counts) = (position, counts);
                cx.notify();
            }
        });
    }

    /// Counts the words of tab `ix` off the UI thread, after `DEBOUNCE` if
    /// `debounce`, replacing any pending count. Prose only: markdown and
    /// plain text.
    pub(crate) fn schedule_word_count(
        &mut self,
        ix: usize,
        debounce: bool,
        cx: &mut Context<Self>,
    ) {
        let tab = &mut self.tabs[ix];
        if !matches!(tab.document.kind, FileKind::Markdown | FileKind::PlainText) {
            return;
        }
        let editor = tab.document.editor.clone();
        // An edit replaces this task: the text is still this one after it.
        let text: Rope = editor.read(cx).text().clone();
        tab.word_count.task = Some(cx.spawn(async move |this, cx| {
            if debounce {
                cx.background_executor().timer(DEBOUNCE).await;
            }
            let count = cx.background_spawn(async move { Counts::of(text.chars()) });
            let counts = count.await;
            this.update(cx, |this, cx| {
                if let Some(ix) = this.tab_of(&editor) {
                    this.tabs[ix].word_count.counts = Some(counts);
                    this.sync_file_info(cx);
                }
            })
            .ok();
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::{Counts, grouped};

    #[test]
    fn counts_words() {
        let count = |text: &str| {
            let c = Counts::of(text.chars());
            (c.words, c.chars)
        };
        assert_eq!(count(""), (0, 0));
        assert_eq!(count("# Été, 2 (big) dogs\n\n- it's **so**\n"), (6, 32));
        assert_eq!(count("| - | --- |"), (0, 11));
    }

    #[test]
    fn groups_digits() {
        assert_eq!(grouped(0), "0");
        assert_eq!(grouped(999), "999");
        assert_eq!(grouped(1234567), "1,234,567");
    }
}
