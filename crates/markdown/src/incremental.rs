//! Incremental re-parse: after an edit, parse again only a window of text
//! around it and splice the new blocks in; the blocks after the window are
//! kept as they are (their positions are relative: see `blocks.rs`).
//!
//! A window starts and ends at **safe points**: the start of a block at the
//! top level (no list, no quote), at column 0, right after a blank line.
//! Nothing before such a point can change how it is parsed (lists, quotes
//! and paragraphs all end at a blank line followed by an unindented line),
//! except an unclosed code fence or HTML block above it, which would then
//! run to the end of the window: when a block of the window reaches the
//! window's end, the window grows to the next safe point.
//!
//! Link reference definitions (`[x]: url`) draw nothing but change which
//! `[x]` are links anywhere in the text: the window is parsed knowing the
//! labels (and urls) defined outside it, and if the ones inside it changed,
//! the caller has to parse the whole text again.

use std::{borrow::Cow, collections::HashSet, ops::Range};

use crate::Parsed;
use crate::blocks::is_heading;
use crate::model::{Block, BlockKind};
use crate::parse::{Dest, Labels, parse_window};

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

    /// The line byte `pos` is in, from 0. This reads all the text before: a
    /// host whose text knows its lines should give its own.
    fn line_of(&self, pos: usize) -> usize {
        let before = self.slice(0..pos.min(self.len()));
        before.bytes().filter(|&b| b == b'\n').count()
    }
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
    /// A heading was among the replaced or the new blocks. When false, the
    /// headings' levels, texts and anchor ids are unchanged (only the
    /// offsets of those after the edit moved).
    pub headings: bool,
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
        let (old_len, new_len) = (self.len(), text.len());
        if change.is_none() && new_len == old_len {
            return Some(Splice {
                old: 0..0,
                new_count: 0,
                headings: false,
            });
        }
        let head = change.head.min(old_len).min(new_len);
        let tail = change.tail.min(old_len - head).min(new_len - head);
        let (old_end, new_end) = (old_len - tail, new_len - tail);
        // Old offset -> new offset, in the unchanged tail.
        let shift = |pos: usize| pos - old_end + new_end;

        // A text opening with `---` / `+++` but no front matter (yet): any
        // later such line may close it, anywhere. Rare (or just typed):
        // parse the whole text.
        let opens_front_matter = crate::front_matter::opens(text);
        if opens_front_matter
            && self
                .block(0)
                .is_none_or(|b| !matches!(b.kind, BlockKind::FrontMatter { .. }))
        {
            return None;
        }

        // Start: the last safe block starting at or before the change. Not
        // right after a list: the edit may turn the block into an item that
        // joins that list (items can be separated by blank lines). Nor after
        // indented code, which goes on after blank lines too.
        // A footnote definition is safe, whatever comes before, once its
        // first line is before the change: another block starts on a line
        // of its own between them (`below`).
        let mut below = false;
        let mut at = self.block_ix_before(head);
        while let Some(ix) = at {
            let b = self.block(ix).expect("an existing block");
            if head - b.range.start.min(head) > max_window {
                return None;
            }
            let own_line = blank_line_before(text, b.range.start).is_some();
            if below && own_line && top_level_note(&b) {
                break;
            }
            below |= own_line;
            let after_open = ix
                .checked_sub(1)
                .and_then(|p| self.block(p))
                .is_some_and(|p| {
                    p.depth > 0 || matches!(p.kind, BlockKind::CodeBlock { fenced: false, .. })
                });
            if own_line && top_level(&b) && !after_open {
                break;
            }
            at = ix.checked_sub(1);
        }
        // From the top when no block is safe.
        let (first, start) = match at {
            Some(ix) => (ix, self.block(ix).expect("an existing block").range.start),
            None => (0, 0),
        };

        // End: the next safe block after the change, grown while needed.
        let count = self.block_count();
        let mut from = self.block_ix_from(old_end);
        let mut grown = 0;
        loop {
            let end_ix = if grown == MAX_GROW {
                count
            } else {
                self.blocks_from(from)
                    .find(|b| {
                        // The blank line's first `\n` must be old text:
                        // a blank line the edit made does not make the
                        // block after it safe in the old parse.
                        (top_level(b) || top_level_note(b))
                            && blank_line_before(text, shift(b.range.start))
                                .is_some_and(|p| p > new_end)
                    })
                    .map_or(count, |b| b.ix)
            };
            let (old_window_end, end) = match self.block(end_ix) {
                Some(b) => (b.range.start, shift(b.range.start)),
                None => (old_len, new_len),
            };
            if end - start > max_window {
                return None;
            }

            // Definitions in the old window's text, and outside it.
            let old_window = start..old_window_end;
            let mut old_labels: HashSet<(&str, &Dest)> = HashSet::new();
            // The first definition of a label wins.
            let mut known = Labels::new();
            for (pos, d) in self.defs() {
                if old_window.contains(&pos) {
                    old_labels.insert((&d.label, &d.dest));
                } else {
                    known
                        .entry(d.label.clone())
                        .or_insert_with(|| d.dest.clone());
                }
            }

            let window = parse_window(&text.slice(start..end), &known, start == 0);
            // The edit broke the front matter's closing line: the next one
            // may be past the window.
            let front_matter_open = opens_front_matter
                && window
                    .blocks
                    .first()
                    .is_none_or(|b| !matches!(b.kind, BlockKind::FrontMatter { .. }));
            if start == 0 && front_matter_open && end < new_len {
                return None;
            }
            if window.open_at_end() && end < new_len {
                from = end_ix + 1;
                grown += 1;
                continue;
            }

            let new_labels: HashSet<(&str, &Dest)> = window
                .defs
                .iter()
                .map(|d| (d.label.as_str(), &d.dest))
                .collect();
            if old_labels != new_labels || window.footnote_unsure {
                return None;
            }
            // A footnote defined or undefined: no change outside the
            // window, except next to links (`footnote_unsure`) elsewhere.
            let footnotes = |kinds: &mut dyn Iterator<Item = &BlockKind>| -> Vec<Box<str>> {
                let mut labels: Vec<_> = kinds
                    .filter_map(|k| match k {
                        BlockKind::Footnote(l) => Some(l.to_lowercase().into()),
                        _ => None,
                    })
                    .collect();
                labels.sort();
                labels
            };
            let old_footnotes = footnotes(
                &mut self
                    .blocks_from(first)
                    .take(end_ix - first)
                    .map(|b| &b.block.kind),
            );
            if old_footnotes != footnotes(&mut window.blocks.iter().map(|b| &b.kind)) {
                return None;
            }

            let new_count = window.blocks.len();
            let headings = window.blocks.iter().any(is_heading)
                || self
                    .blocks_from(first)
                    .take(end_ix - first)
                    .any(|b| is_heading(&b));
            drop(old_labels); // It borrows the old tree.
            self.tree = self.spliced(first..end_ix, start..old_window_end, window.flat);
            return Some(Splice {
                old: first..end_ix,
                new_count,
                headings,
            });
        }
    }
}

/// Not inside a list or a quote.
fn top_level(b: &Block) -> bool {
    b.depth == 0 && b.quote == 0
}

/// A footnote definition not inside anything. At column 0 after a blank
/// line, it ends what comes before, notes and lists included.
fn top_level_note(b: &Block) -> bool {
    b.depth == 1 && b.quote == 0 && matches!(b.kind, BlockKind::Footnote(_))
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

    const DOC: &str = "# Title\n\nSome *em* and [ref] and [link](u).\nnext line\n\n- a\n- b\n\n  more b\n  - nested\n\n1. one\n2. two\n\n> quote\n> more\n\n```rust\nfn x() {}\n\nlet y;\n```\n\n    indented\n\npara\n\n![i](p.png) [![j][ref]](u)\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n<div>\nhtml\n</div>\n\n[ref]: https://x\n\n---\n\nSetext\n===\n\nlast *one*[^1] and[^n]\n\n[^1]: note *one*\n\n    more\n\n[^n]:\n";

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
        let heads = |p: &Parsed| -> Vec<(String, String)> {
            p.heading_ids()
                .map(|(b, id)| (b.inlines.text.to_string(), id))
                .collect()
        };
        let before = heads(&parsed);
        let splice = parsed.reparse(&new, change, usize::MAX);
        if let Some(splice) = &splice {
            assert_eq!(
                parsed, full,
                "edit {range:?} -> {insert:?}\n--- new text:\n{new}"
            );
            // Fix 5: the outline skips a rebuild on `headings: false`.
            assert!(
                splice.headings || heads(&full) == before,
                "headings changed but not flagged: {range:?} -> {insert:?}"
            );
        }
        splice.is_some()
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
            "!",
            "![a](b.png)",
            "[^1]",
            "[^",
            "[^2]: x\n",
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
        let doc = DOC
            .replace("[ref]: https://x\n\n", "")
            .replace("\n\n[^1]: note *one*\n\n    more\n\n[^n]:\n", "\n");
        for pos in boundaries(&doc) {
            for s in ["x", "\n\n", "```\n", "<!--", "- ", "[a]: b\n"] {
                let done = check(&doc, pos..pos, s);
                // (`[^- 1]`, `[^1<!--]`: a label with a space or markup.)
                let label = doc[..pos].rfind("[^").map(|i| &doc[i..pos]);
                let in_label =
                    matches!(s, "- " | "<!--") && label.is_some_and(|l| !l.contains(']'));
                assert!(done || s.contains("]:") || in_label, "gave up: {pos} {s:?}");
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

    /// The first definition of a label wins, also when the window holds a
    /// second one. A full parse keeps only the first (pulldown-cmark), the
    /// window's parse sees its own: the labels differ and it gives up.
    #[test]
    fn multibyte_character_across_byte_64() {
        // `front_matter::opens` reads the first 64 bytes, at each edit.
        for n in 58..66 {
            let doc = format!("{}é日🙂 and more\n\nend\n", "a".repeat(n));
            check(&doc, 0..0, "x");
            check(&doc, doc.len() - 1..doc.len() - 1, "x");
        }
    }

    #[test]
    fn label_defined_again_in_the_window_keeps_the_first() {
        let doc = "[a]: one\n\n# H\n\nz [a]\n\n[a]: two\n\nend\n";
        let at = doc.find("z [a]").unwrap();
        // `check` asserts a re-parse equals the full parse (giving up is fine).
        check(doc, at..at, "x");
    }

    #[test]
    fn new_item_joins_the_list_before() {
        let doc = "1. x\n\n1. y\n\nz\n\n- a\n\nw\n";
        for (pos, s) in [(12, "1. "), (12, "- "), (21, "- "), (21, "1. ")] {
            assert!(check(doc, pos..pos, s), "gave up: {pos} {s:?}");
        }
    }

    #[test]
    fn front_matter_edits_match_full_parse() {
        let text = format!("---\ntitle: A\n\ntags: b\n---\n{DOC}");
        for insert in ["x", "\n", "---\n", "\n---\n", "..."] {
            for at in boundaries(&text) {
                check(&text, at..at, insert);
            }
        }
        for at in boundaries(&text) {
            let end = text[at..].chars().next().map_or(at, |c| at + c.len_utf8());
            check(&text, at..end, "");
        }
    }

    /// A text opening with `---` but no closing line: any edit may close
    /// it far below, so the re-parse gives up (a full parse follows).
    #[test]
    fn unclosed_front_matter_gives_up() {
        // `***`: `DOC`'s `---` rule would close it.
        let text = format!("---\ntitle: A\n\n{}", DOC.replace("\n---\n", "\n***\n"));
        let at = text.len() - "last *one*\n".len();
        assert!(!check(&text, at..at, "---\n"));
        assert!(!check(&text, at..at, "x"));
    }

    /// The blank line before the block after the edit was typed just now:
    /// that block was not a safe point in the old text (review 2026-12-25).
    #[test]
    fn blank_line_made_by_the_edit_is_not_a_safe_end() {
        for item in ["- ", "* ", "1. "] {
            let text = format!("[r]: u\n{item}");
            check(&text, 6..6, "\n");
        }
    }

    /// Edits re-parsed one after the other: each splices a tree that an
    /// earlier one spliced (tests use 3-block chunks).
    #[test]
    fn chained_reparses_match_full_parse() {
        let text = format!("{DOC}- \n  ```\n  d\n  ```\n\np\n\n- \n\nq\n");
        for step in [1, 5] {
            let (mut parsed, mut text) = (parse(&text), text.clone());
            for (k, at) in boundaries(&text.clone())
                .into_iter()
                .step_by(step)
                .enumerate()
            {
                let at = at.min(text.len());
                if !text.is_char_boundary(at) {
                    continue;
                }
                let insert = ["x", "\n", "- ", "\n\n"][k % 4];
                text.insert_str(at, insert);
                let mut change = Change::NONE;
                change.note(at, at + insert.len(), text.len());
                if parsed.reparse(text.as_str(), change, usize::MAX).is_none() {
                    parsed = parse(&text);
                }
                assert_eq!(parsed, parse(&text), "insert {insert:?} at {at}\n{text}");
            }
        }
    }

    /// A reference edited to match a label with markup in it.
    #[test]
    fn footnote_labels_with_markup() {
        for (bang, add) in [("", "**"), ("", "</kbd>"), ("!", "</kbd>")] {
            let old = format!("{bang}[^n]\n\n[^n{add}]: note\n");
            let new = format!("{bang}[^n{add}]\n\n[^n{add}]: note\n");
            let mut change = Change::NONE;
            let at = bang.len() + 3;
            change.note(at, at + add.len(), new.len());
            let mut parsed = parse(&old);
            // Giving up is right too.
            if parsed.reparse(new.as_str(), change, usize::MAX).is_some() {
                assert_eq!(parsed, parse(&new), "{add}");
            }
        }
    }

    /// A paragraph after indented code that becomes more of it.
    #[test]
    fn indented_code_goes_on_after_blank_lines() {
        let old = "    e\n\nf\t)\n";
        let new = "    e\n\n\n\t)\n";
        let mut change = Change::NONE;
        change.note(7, 8, new.len());
        let mut parsed = parse(old);
        parsed.reparse(new, change, usize::MAX).expect("a re-parse");
        assert_eq!(parsed, parse(new));
    }

    /// Random edits of random texts, one after the other (xorshift, fixed
    /// seeds), built from what may depend on text far away.
    #[test]
    fn random_chained_edits_match_full_parse() {
        const PARTS: &[&str] = &[
            "para\n\n",
            "x",
            " ",
            "\n",
            "\n\n",
            "    ",
            "é日",
            "*",
            "`",
            "\\",
            "!",
            "[",
            "]",
            "^",
            "# H\n\n",
            "===\n",
            "---\n",
            "- a\n",
            "- \n",
            "* b\n\n",
            "1. one\n",
            "> q\n",
            "> [!NOTE]\n",
            "```\n",
            "| a |\n|---|\n| 1 |\n\n",
            "<div>\n",
            "</div>\n\n",
            "<details>\n<summary>S</summary>\n\n",
            "\n\n</details>\n\n",
            "<kbd>",
            "</kbd>",
            "<sup>2</sup>",
            "</sup>",
            "<a id=\"x\">",
            "</a>",
            "\n\n<a name=y></a>\n\n",
            "<details open>\n",
            "<!--",
            "-->",
            "a\r\n\r\nb\r\n",
            "[^1]",
            "[^n]",
            "![^1]",
            "[^a b]",
            "[^1](u)",
            "[^1]: ",
            "\n\n[^1]: note\n\n",
            "\n\n[^n]: long\n\n    more\n\n",
            "[^2]:\n",
            "[^1]: - li\n",
            "    - deep\n",
            "\n\n[^a b]: sp\n\n",
            "\n\n- [^1]: in list\n\n",
            "\n\n> [^n]: quoted\n\n",
            "[ref]",
            "![i][ref]",
            "\n\n![i][ref]\n\n",
            "\n\n[ref]: u\n\n",
            "\n\n[ref]: v 'T'\n\n",
        ];
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        let mut below = |n: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 11) as usize % n
        };
        let mut reparsed = 0;
        for _ in 0..400 {
            let mut text: String = (0..12).map(|_| PARTS[below(PARTS.len())]).collect();
            let mut parsed = parse(&text);
            for _ in 0..12 {
                let b = boundaries(&text);
                let from = below(b.len());
                let to = (from + [0, 0, 1, 6][below(4)]).min(b.len() - 1);
                let insert = PARTS[below(PARTS.len())];
                let before = text.clone();
                text.replace_range(b[from]..b[to], insert);
                let mut change = Change::NONE;
                change.note(b[from], b[from] + insert.len(), text.len());
                if parsed.reparse(text.as_str(), change, usize::MAX).is_some() {
                    reparsed += 1;
                } else {
                    parsed = parse(&text);
                }
                assert_eq!(parsed, parse(&text), "{before:?}\n-> {text:?}");
            }
        }
        assert!(reparsed > 2000, "{reparsed}");
    }

    #[test]
    fn definitions_far_away() {
        let doc =
            "a![^1] b\n\n![i][r]\n\nc[^a b] d\n\nend\n\n[^1]: n\n\n[^a b]: s\n\n[r]: u \"T\"\n";
        assert!(check(doc, 1..1, "x"));
        assert!(check(doc, 11..11, "x"));
        // A label with spaces: only the full parse knows.
        assert!(!check(
            doc,
            doc.find(" d").unwrap()..doc.find(" d").unwrap(),
            "x"
        ));
        // The title changes the image, far away.
        let title = doc.find("T\"").unwrap();
        assert!(!check(doc, title..title, "x"));
    }

    #[test]
    fn edit_among_footnotes_reparses_few_blocks() {
        let notes: String = (0..1000).map(|i| format!("[^{i}]: note {i}\n\n")).collect();
        let text = format!("Text[^1]\n\n{notes}");
        let mut parsed = parse(&text);
        let at = text.find("note 500").unwrap();
        let mut new = text.clone();
        new.insert_str(at, "zz");
        let mut change = Change::NONE;
        change.note(at, at + 2, new.len());
        let splice = parsed.reparse(&new, change, 1 << 20).unwrap();
        assert!(splice.old.len() <= 3, "{splice:?}");
        assert_eq!(parsed, parse(&new));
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

    /// Whether replacing `range` of `text` by `insert` flags headings.
    fn flags_headings(text: &str, range: Range<usize>, insert: &str) -> bool {
        let mut parsed = parse(text);
        let mut new = text.to_string();
        new.replace_range(range.clone(), insert);
        let mut change = Change::NONE;
        change.note(range.start, range.start + insert.len(), new.len());
        parsed.reparse(&new, change, usize::MAX).unwrap().headings
    }

    #[test]
    fn splice_flags_heading_changes_only() {
        let text = "# A\n\npara one\n\npara two\n\n## B\n";
        let at = |s: &str| text.find(s).unwrap();
        // Typing in a paragraph between headings: not flagged.
        assert!(!flags_headings(text, at("one")..at("one"), "x"));
        // A new heading between two blocks.
        let p2 = at("para two");
        assert!(flags_headings(text, p2..p2, "### C\n\n"));
        // Editing a heading's text.
        assert!(flags_headings(text, at("B")..at("B"), "x"));
        // `===` under a line turns the paragraph into a heading.
        let end = at("para one") + "para one".len();
        assert!(flags_headings(text, end..end, "\n==="));
        // Removing the space after `##` makes it a paragraph.
        assert!(flags_headings(text, at(" B")..at("B"), ""));
        // An unclosed fence swallows the heading below.
        assert!(flags_headings(text, p2..p2, "```\n"));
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
