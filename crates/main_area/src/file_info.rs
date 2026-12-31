//! The status bar's word count, and line and column of the cursor in Source,
//! for the active tab.
//!
//! Its own small view, as the problem count: a cursor move redraws neither
//! the main area nor the status bar.

use std::{ops::Range, time::Duration};

use gpui_kit::component::input::{EditorState, Rope, RopeExt as _};
use gpui_kit::component::{ActiveTheme as _, tooltip::Tooltip};
use gpui_kit::*;
use mdi_core::{FileFormat, ViewMode};
use shared::FileKind;
use sum_tree::Bias;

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

/// The text selected in a tab.
#[derive(Default)]
struct Selected {
    /// Its bytes, one range per cursor.
    ranges: Vec<Range<usize>>,
    /// `None`: nothing, or not counted yet.
    counts: Option<Counts>,
    task: Option<Task<()>>,
}

/// Bytes counted at once; more are off the UI thread.
const AT_ONCE: usize = 1 << 16;

/// A tab's counts.
#[derive(Default)]
pub(crate) struct WordCount {
    selected: Selected,
    /// `None`: not counted yet, or not prose.
    counts: Option<Counts>,
    /// The pending count; replacing it cancels it.
    task: Option<Task<()>>,
}

#[derive(Default, PartialEq)]
pub struct FileInfo {
    /// Line and column of the cursor, from 1. Only in Source.
    position: Option<(usize, usize)>,
    counts: Option<Counts>,
    selected: Option<Counts>,
    format: Option<FileFormat>,
}

impl FileInfo {
    /// The counts of what is selected.
    pub fn selected(&self) -> Option<Counts> {
        self.selected
    }

    /// Line endings and BOM of the file.
    pub fn format(&self) -> Option<FileFormat> {
        self.format
    }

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
            let of = |n: fn(Counts) -> usize| match self.selected {
                Some(selected) => format!("{} of ", grouped(n(selected))),
                None => String::new(),
            };
            let tooltip = format!(
                "{}{} character{}",
                of(|c| c.chars),
                grouped(chars),
                s(chars)
            );
            div()
                .id("word-count")
                .child(format!(
                    "{}{} word{}",
                    of(|c| c.words),
                    grouped(words),
                    s(words)
                ))
                .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
        });
        let format = self.format.map(|FileFormat { crlf, bom }| {
            let (name, ends) = match crlf {
                true => ("CRLF", "\\r\\n (Windows)"),
                false => ("LF", "\\n (Linux, macOS)"),
            };
            let (bom, starts) = match bom {
                true => (" BOM", ", the file starts with a byte order mark"),
                false => ("", ""),
            };
            let tooltip = format!("Lines end with {ends}{starts}");
            div()
                .id("file-format")
                .child(format!("{name}{bom}"))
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
            .children(format)
    }
}

/// Whether its words are worth counting.
fn is_prose(kind: FileKind) -> bool {
    matches!(kind, FileKind::Markdown | FileKind::PlainText)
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
    let at = editor.cursor_position();
    (at.line as usize + 1, at.character as usize + 1)
}

impl MainArea {
    /// The status bar's word count and cursor position (the workspace places
    /// it).
    pub fn file_info(&self) -> Entity<FileInfo> {
        self.file_info.clone()
    }

    /// Brings it up to the active tab; nothing under a guest.
    pub(crate) fn sync_file_info(&mut self, cx: &mut Context<Self>) {
        self.count_selected(cx);
        let tab = self.tabs.get(self.active);
        let tab = tab.filter(|_| self.guest.is_none());
        let position = tab
            .filter(|t| t.mode == ViewMode::Source)
            .map(|t| position(t.document.editor.read(cx)));
        let counts = tab.and_then(|t| t.word_count.counts);
        let selected = tab.and_then(|t| t.word_count.selected.counts);
        let format = tab.map(|t| t.document.format);
        self.file_info.update(cx, |info, cx| {
            let new = FileInfo {
                position,
                counts,
                selected,
                format,
            };
            if *info != new {
                *info = new;
                cx.notify();
            }
        });
    }

    /// Counts what is selected in the active tab, if that changed.
    fn count_selected(&mut self, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        if !is_prose(tab.document.kind) {
            return;
        }
        let state = tab.document.editor.read(cx);
        let mut ranges = match (tab.mode, &tab.view) {
            (ViewMode::Source, _) => state.selections().into_iter().map(|(r, _)| r).collect(),
            (_, Some(view)) => Vec::from_iter(view.entity.read(cx).selected_source()),
            _ => Vec::new(),
        };
        ranges.retain(|r| !r.is_empty());
        let selected = &mut tab.word_count.selected;
        if selected.ranges == ranges {
            return;
        }
        selected.ranges = ranges.clone();
        (selected.counts, selected.task) = (None, None);
        if ranges.is_empty() {
            return;
        }
        let text: Rope = state.text().clone();
        let bytes: usize = ranges.iter().map(Range::len).sum();
        let count = move || {
            ranges.iter().fold(Counts::default(), |all, r| {
                // The view may be behind the text.
                let start = text.clip_offset(r.start, Bias::Left);
                let end = text.clip_offset(r.end, Bias::Right).max(start);
                let one = Counts::of(text.slice(start..end).chars());
                Counts {
                    words: all.words + one.words,
                    chars: all.chars + one.chars,
                }
            })
        };
        if bytes <= AT_ONCE {
            selected.counts = Some(count());
            return;
        }
        let editor = tab.document.editor.clone();
        selected.task = Some(cx.spawn(async move |this, cx| {
            let counts = cx.background_spawn(async move { count() }).await;
            this.update(cx, |this, cx| {
                if let Some(ix) = this.tab_of(&editor) {
                    this.tabs[ix].word_count.selected.counts = Some(counts);
                    this.sync_file_info(cx);
                }
            })
            .ok();
        }));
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
        if !is_prose(tab.document.kind) {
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
