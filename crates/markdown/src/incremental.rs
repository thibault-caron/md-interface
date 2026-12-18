//! Incremental re-parse: after an edit, parse again only a window of text
//! around it and splice the new blocks in; the blocks after the window are
//! kept, their ranges shifted.
//!
//! A window starts and ends at **safe points**: the start of a block at the
//! top level (no list, no quote), at column 0, right after a blank line.
//! Nothing before such a point can change how it is parsed (lists, quotes
//! and paragraphs all end at a blank line followed by an unindented line),
//! except an unclosed code fence or HTML block above it, which would then
//! run to the end of the window: when a block of the window reaches the
//! window's end, the window grows to the next safe point.
//!
//! Link reference definitions (`[x]: url`) are not blocks but change which
//! `[x]` are links anywhere in the text: the window is parsed knowing the
//! labels (and urls) defined outside it, and if the ones inside it changed,
//! the caller has to parse the whole text again.

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    ops::Range,
};

use crate::Parsed;
use crate::model::Block;
use crate::parse::{RefDef, parse_window};

/// Read access to the text being re-parsed. [`Parsed::reparse`] reads only
/// its length, the window it parses and a few bytes around the window's
/// ends, so a host that keeps its text in a rope can pass the rope itself
/// instead of copying the whole text on each key (implemented for `str`
/// and `String`).
pub trait TextSource {
    fn len(&self) -> usize;

    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The byte at `pos`; `None` past the end.
    fn byte(&self, pos: usize) -> Option<u8>;

    /// The text in `range` (on char boundaries).
    fn slice(&self, range: Range<usize>) -> Cow<'_, str>;
}

impl TextSource for str {
    fn len(&self) -> usize {
        self.len()
    }

    fn byte(&self, pos: usize) -> Option<u8> {
        self.as_bytes().get(pos).copied()
    }

    fn slice(&self, range: Range<usize>) -> Cow<'_, str> {
        Cow::Borrowed(&self[range])
    }
}

impl TextSource for String {
    fn len(&self) -> usize {
        self.as_str().len()
    }

    fn byte(&self, pos: usize) -> Option<u8> {
        self.as_bytes().get(pos).copied()
    }

    fn slice(&self, range: Range<usize>) -> Cow<'_, str> {
        Cow::Borrowed(&self[range])
    }
}

/// What changed in the text since it was parsed: the first `head` bytes
/// and the last `tail` bytes are the same as before. Kept up to date edit
/// by edit with [`Change::note`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Change {
    head: usize,
    tail: usize,
}

impl Change {
    /// No change.
    pub const NONE: Change = Change {
        head: usize::MAX,
        tail: usize::MAX,
    };

    pub fn is_none(&self) -> bool {
        *self == Self::NONE
    }

    /// Records an edit that replaced the bytes from `start`, ending at
    /// `new_end` in the new text, which is `len` bytes long.
    pub fn note(&mut self, start: usize, new_end: usize, len: usize) {
        self.head = self.head.min(start);
        self.tail = self.tail.min(len.saturating_sub(new_end));
    }
}

/// Which blocks a re-parse replaced: `old` (indices before the re-parse)
/// became `new_count` blocks. For `ListState::splice`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Splice {
    pub old: Range<usize>,
    pub new_count: usize,
}

/// A window grows at most this many times before taking the rest of the text.
const MAX_GROW: usize = 16;

impl Parsed {
    /// Updates the blocks for the new `text`, re-parsing only around
    /// `change`. Returns `None`, leaving `self` as it was, when the window
    /// would exceed `max_window` bytes or the reference definitions changed:
    /// then parse the whole text again (e.g. off the UI thread).
    pub fn reparse(
        &mut self,
        text: &(impl TextSource + ?Sized),
        change: Change,
        max_window: usize,
    ) -> Option<Splice> {
        if change.is_none() && text.len() == self.len {
            return Some(Splice {
                old: 0..0,
                new_count: 0,
            });
        }
        let (old_len, new_len) = (self.len, text.len());
        let head = change.head.min(old_len).min(new_len);
        let tail = change.tail.min(old_len - head).min(new_len - head);
        let (old_end, new_end) = (old_len - tail, new_len - tail);
        let delta = new_len as isize - old_len as isize;
        let shift = |pos: usize| {
            pos.checked_add_signed(delta)
                .expect("in the unchanged tail")
        };

        // Start: the last safe block starting at or before the change. Not
        // right after a list: the edit may turn the block into an item that
        // joins that list (items can be separated by blank lines).
        let mut first = self.blocks.partition_point(|b| b.range.start <= head);
        let start = loop {
            if first == 0 {
                break 0;
            }
            first -= 1;
            let b = &self.blocks[first];
            let after_list = first > 0 && self.blocks[first - 1].depth > 0;
            if top_level(b) && !after_list && blank_line_before(text, b.range.start).is_some() {
                break b.range.start;
            }
        };

        // End: the next safe block after the change, grown while needed.
        let mut end_ix = self
            .blocks
            .partition_point(|b| b.range.start < old_end)
            .max(first);
        let mut grown = 0;
        loop {
            while end_ix < self.blocks.len() {
                let b = &self.blocks[end_ix];
                if b.range.start >= old_end
                    && top_level(b)
                    && blank_line_before(text, shift(b.range.start)).is_some_and(|p| p >= new_end)
                {
                    break;
                }
                end_ix += 1;
            }
            if grown == MAX_GROW {
                end_ix = self.blocks.len();
            }
            let end = match self.blocks.get(end_ix) {
                Some(b) => shift(b.range.start),
                None => new_len,
            };
            if end - start > max_window {
                return None;
            }

            // Definitions in the old window's text, and outside it.
            let old_window = start..self.blocks.get(end_ix).map_or(old_len, |b| b.range.start);
            let inside =
                |d: &&RefDef| d.range.start >= old_window.start && d.range.start < old_window.end;
            // The first definition of a label wins.
            let mut known: HashMap<String, String> = HashMap::new();
            for d in self.defs.iter().filter(|d| !inside(d)) {
                known
                    .entry(d.label.clone())
                    .or_insert_with(|| d.url.clone());
            }

            let window = parse_window(&text.slice(start..end), start, &known);
            let open_at_end = window.blocks.iter().any(|b| b.range.end >= end);
            if open_at_end && end < new_len {
                end_ix += 1;
                grown += 1;
                continue;
            }

            let old_labels: HashSet<(&str, &str)> = self
                .defs
                .iter()
                .filter(|d| inside(d))
                .map(|d| (d.label.as_str(), d.url.as_str()))
                .collect();
            let new_labels: HashSet<(&str, &str)> = window
                .defs
                .iter()
                .map(|d| (d.label.as_str(), d.url.as_str()))
                .collect();
            if old_labels != new_labels {
                return None;
            }

            let new_count = window.blocks.len();
            self.apply(first..end_ix, window, old_window, delta);
            self.len = new_len;
            return Some(Splice {
                old: first..end_ix,
                new_count,
            });
        }
    }

    /// Replaces `blocks` (and the definitions in `old_window`) with the
    /// window's, and shifts what follows by `delta` bytes.
    fn apply(
        &mut self,
        blocks: Range<usize>,
        window: Parsed,
        old_window: Range<usize>,
        delta: isize,
    ) {
        let shift = |r: &mut Range<usize>| {
            r.start = r.start.wrapping_add_signed(delta);
            r.end = r.end.wrapping_add_signed(delta);
        };
        for b in &mut self.blocks[blocks.end..] {
            shift(&mut b.range);
        }
        self.blocks.splice(blocks, window.blocks);

        let defs_from = self
            .defs
            .partition_point(|d| d.range.start < old_window.start);
        let defs_to = self
            .defs
            .partition_point(|d| d.range.start < old_window.end);
        for d in &mut self.defs[defs_to..] {
            shift(&mut d.range);
        }
        self.defs.splice(defs_from..defs_to, window.defs);

        // A block's marks start at or after the block's start, but before
        // the next block (a list marker comes before its item's text).
        let marks_from = self
            .marks
            .partition_point(|m| m.range.start < old_window.start);
        let marks_to = self
            .marks
            .partition_point(|m| m.range.start < old_window.end);
        for m in &mut self.marks[marks_to..] {
            shift(&mut m.range);
        }
        self.marks.splice(marks_from..marks_to, window.marks);
    }
}

/// Not inside a list or a quote.
fn top_level(b: &Block) -> bool {
    b.depth == 0 && b.quote == 0
}

/// If `pos` is at column 0 of a non-indented line, right after a blank line
/// (or at the start of the text), the position where that blank line starts.
fn blank_line_before(text: &(impl TextSource + ?Sized), pos: usize) -> Option<usize> {
    if pos == 0 {
        return Some(0);
    }
    if text.byte(pos - 1) != Some(b'\n') || matches!(text.byte(pos), Some(b' ' | b'\t')) {
        return None;
    }
    // Back over the spaces and tabs before that `\n` (a blank line may
    // hold some): the line is blank if a `\n` or the text start comes next.
    let mut start = pos - 1;
    while start > 0 && matches!(text.byte(start - 1), Some(b' ' | b'\t')) {
        start -= 1;
    }
    (start == 0 || text.byte(start - 1) == Some(b'\n')).then_some(start)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse;

    const DOC: &str = "# Title\n\nSome *em* and [ref] and [link](u).\nnext line\n\n- a\n- b\n\n  more b\n  - nested\n\n1. one\n2. two\n\n> quote\n> more\n\n```rust\nfn x() {}\n\nlet y;\n```\n\n    indented\n\npara\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n<div>\nhtml\n</div>\n\n[ref]: https://x\n\n---\n\nSetext\n===\n\nlast *one*\n";

    /// Replaces `range` of `text` by `insert`, re-parses incrementally, and
    /// checks the result against a full parse.
    /// Returns `false` if it gave up (a full parse is then needed: always
    /// correct). `DOC` is small with a definition in it, so giving up on
    /// ~10% of edits (those touching the definition) is expected.
    fn check(text: &str, range: Range<usize>, insert: &str) -> bool {
        let mut parsed = parse(text);
        let mut new = text.to_string();
        new.replace_range(range.clone(), insert);
        let mut change = Change::NONE;
        change.note(range.start, range.start + insert.len(), new.len());
        let full = parse(&new);
        let done = parsed.reparse(&new, change, usize::MAX).is_some();
        if done {
            assert_eq!(
                parsed, full,
                "edit {range:?} -> {insert:?}\n--- new text:\n{new}"
            );
        }
        done
    }

    fn boundaries(text: &str) -> Vec<usize> {
        (0..=text.len())
            .filter(|&i| text.is_char_boundary(i))
            .collect()
    }

    #[test]
    fn inserts_everywhere_match_full_parse() {
        let snippets = [
            "x",
            "\n",
            "\n\n",
            "- ",
            "> ",
            "# ",
            "```\n",
            "    ",
            "*",
            "[ref]",
            "[ref]: y\n",
            "<!--",
            "|",
            "===\n",
            "1. ",
        ];
        let (mut total, mut gave_up) = (0, 0);
        for pos in boundaries(DOC) {
            for s in snippets {
                total += 1;
                gave_up += usize::from(!check(DOC, pos..pos, s));
            }
        }
        assert!(
            gave_up * 5 < total,
            "gave up {gave_up} times out of {total}"
        );
    }

    #[test]
    fn without_definitions_only_new_definitions_give_up() {
        let doc = DOC.replace("[ref]: https://x\n\n", "");
        for pos in boundaries(&doc) {
            for s in ["x", "\n\n", "```\n", "<!--", "- ", "[a]: b\n"] {
                let done = check(&doc, pos..pos, s);
                assert!(done || s.contains("]:"), "gave up: {pos} {s:?}");
            }
        }
    }

    #[test]
    fn deletions_everywhere_match_full_parse() {
        let b = boundaries(DOC);
        let (mut total, mut gave_up) = (0, 0);
        for (i, &start) in b.iter().enumerate() {
            for len in [1, 2, 5, 20] {
                if let Some(&end) = b.get(i + len) {
                    total += 1;
                    gave_up += usize::from(!check(DOC, start..end, ""));
                }
            }
        }
        assert!(
            gave_up * 5 < total,
            "gave up {gave_up} times out of {total}"
        );
    }

    #[test]
    fn new_item_joins_the_list_before() {
        let doc = "1. x\n\n1. y\n\nz\n\n- a\n\nw\n";
        for (pos, s) in [(12, "1. "), (12, "- "), (21, "- "), (21, "1. ")] {
            assert!(check(doc, pos..pos, s), "gave up: {pos} {s:?}");
        }
    }

    #[test]
    fn several_edits_accumulate() {
        let mut parsed = parse(DOC);
        let mut text = DOC.to_string();
        let mut change = Change::NONE;
        for (pos, s) in [(10, "abc"), (100, "\n\n# h\n"), (3, "")] {
            text.insert_str(pos, s);
            change.note(pos, pos + s.len(), text.len());
        }
        parsed.reparse(&text, change, usize::MAX).unwrap();
        assert_eq!(parsed, parse(&text));
    }

    #[test]
    fn small_edit_reparses_few_blocks() {
        let text = "para one\n\n".repeat(1000);
        let mut parsed = parse(&text);
        let mut new = text.clone();
        new.insert_str(5005, "zz");
        let mut change = Change::NONE;
        change.note(5005, 5007, new.len());
        let splice = parsed.reparse(&new, change, 1 << 20).unwrap();
        assert!(splice.old.len() <= 2, "{splice:?}");
        assert_eq!(parsed, parse(&new));
    }

    #[test]
    fn window_too_big_gives_up() {
        let text = "a\n".repeat(1000);
        let mut parsed = parse(&text);
        let before = parsed.clone();
        let mut change = Change::NONE;
        change.note(0, 1, text.len());
        assert_eq!(parsed.reparse(&text, change, 100), None);
        assert_eq!(parsed, before);
    }
}
