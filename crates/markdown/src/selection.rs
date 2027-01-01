//! Places in the *rendered* text of a [`Parsed`] document, for selecting
//! and copying in the view: a block, a table cell, a byte in its text.

use std::ops::Range;

use crate::{
    Parsed,
    model::{Block, BlockKind},
};

/// A place in the rendered text. Ordered in reading order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TextPos {
    /// Index in `Parsed::blocks`.
    pub block: usize,
    /// Index in `Block::texts()`: a table's cell, row by row; 0 elsewhere.
    pub cell: usize,
    /// Byte in that text.
    pub offset: usize,
}

impl TextPos {
    pub fn new(block: usize, cell: usize, offset: usize) -> Self {
        Self {
            block,
            cell,
            offset,
        }
    }
}

/// The part of text `cell` of `block` (of length `len`) that the selection
/// `start..end` (in order) covers, as a byte range in that text.
pub fn selected_range(
    start: TextPos,
    end: TextPos,
    block: usize,
    cell: usize,
    len: usize,
) -> Range<usize> {
    let here = (block, cell);
    if here < (start.block, start.cell) || here > (end.block, end.cell) {
        return 0..0;
    }
    let from = if here == (start.block, start.cell) {
        start.offset.min(len)
    } else {
        0
    };
    let to = if here == (end.block, end.cell) {
        end.offset.min(len)
    } else {
        len
    };
    from..to.max(from)
}

impl Parsed {
    /// After the last character of the document.
    pub fn end_pos(&self) -> TextPos {
        let Some(block) = self.last_block() else {
            return TextPos::default();
        };
        let cells = block.texts().count();
        let len = block.texts().last().map_or(0, |t| t.text.len());
        TextPos::new(block.ix, cells.saturating_sub(1), len)
    }

    /// The rendered text between two places, as plain text: blocks on their
    /// own lines (a blank line between paragraphs, not between list items),
    /// table cells separated by tabs. List markers are not included.
    /// Those of folded sections too.
    pub fn text_between(&self, a: TextPos, b: TextPos) -> String {
        let (start, end) = if a <= b { (a, b) } else { (b, a) };
        let mut out = String::new();
        let mut prev: Option<&Block> = None;
        for block in self.blocks_from(start.block) {
            if block.ix > end.block {
                break;
            }
            let ix = block.ix;
            let block = block.block;
            if block.is_blank() {
                continue;
            }
            if let Some(prev) = prev {
                let both_items = is_item(prev) && is_item(block);
                out.push_str(if both_items { "\n" } else { "\n\n" });
            }
            prev = Some(block);
            if let BlockKind::Alert(kind) = block.kind
                && block.is_textless()
                && start.block != end.block
            {
                out.push_str(kind.label());
            }
            let mut cell = 0;
            let rows: Vec<&[_]> = match &block.kind {
                BlockKind::Table(t) => t.rows.iter().map(Vec::as_slice).collect(),
                _ if !block.properties().is_empty() => {
                    let rows = block.properties().iter();
                    rows.map(|p| p.cells.as_slice()).collect()
                }
                _ => vec![std::slice::from_ref(&block.inlines)],
            };
            let mut first_row = true;
            for row in rows {
                let mut row_text = String::new();
                let mut any = false;
                for (col, inlines) in row.iter().enumerate() {
                    let range = selected_range(start, end, ix, cell, inlines.text.len());
                    let in_range = (ix, cell) >= (start.block, start.cell)
                        && (ix, cell) <= (end.block, end.cell);
                    cell += 1;
                    if !in_range {
                        continue;
                    }
                    if col > 0 && any {
                        row_text.push('\t');
                    }
                    any = true;
                    row_text.push_str(slice(&inlines.text, range));
                }
                if any {
                    if !first_row {
                        out.push('\n');
                    }
                    first_row = false;
                    out.push_str(&row_text);
                }
            }
        }
        out
    }

    /// The word around `pos` (letters, digits and `_`), or the single
    /// character there if it is not part of a word.
    pub fn word_at(&self, pos: TextPos) -> (TextPos, TextPos) {
        let Some(text) = self
            .block(pos.block)
            .and_then(|b| b.block.text(pos.cell))
            .map(|i| &*i.text)
        else {
            return (pos, pos);
        };
        let at = text.floor_char_boundary(pos.offset);
        let after = text[at..].chars().next();
        let before = text[..at].chars().next_back();
        let (start, end) = match (before, after) {
            (_, Some(c)) if is_word(c) => {
                (word_start(text, at, is_word), word_end(text, at, is_word))
            }
            (Some(c), _) if is_word(c) => (word_start(text, at, is_word), at),
            (_, Some(c)) => (at, at + c.len_utf8()),
            _ => (at, at),
        };
        (
            TextPos::new(pos.block, pos.cell, start),
            TextPos::new(pos.block, pos.cell, end),
        )
    }

    /// The whole text `pos` is in (a paragraph, a table cell...).
    pub fn text_around(&self, pos: TextPos) -> (TextPos, TextPos) {
        let len = self
            .block(pos.block)
            .and_then(|b| b.block.text(pos.cell))
            .map_or(0, |i| i.text.len());
        (
            TextPos::new(pos.block, pos.cell, 0),
            TextPos::new(pos.block, pos.cell, len),
        )
    }
}

/// Moving a cursor through the drawn text. `shown` tells the blocks (by
/// index) not in a folded section.
impl Parsed {
    /// The next place after `pos`, or before it: a character away, or a
    /// `word`; at the end of a text, the next one. `None` at the document's
    /// end.
    pub fn step(
        &self,
        pos: TextPos,
        forward: bool,
        word: bool,
        shown: impl Fn(usize) -> bool,
    ) -> Option<TextPos> {
        let block = self.block(pos.block)?;
        let text = &*block.block.text(pos.cell)?.text;
        let at = text.floor_char_boundary(pos.offset);
        let offset = match (forward, word) {
            (true, _) if at == text.len() => return self.next_text(pos, true, shown),
            (false, _) if at == 0 => return self.next_text(pos, false, shown),
            (true, false) => next_char(text, at),
            (false, false) => previous_char(text, at),
            (true, true) => word_end(text, word_end(text, at, |c| !is_word(c)), is_word),
            (false, true) => word_start(text, word_start(text, at, |c| !is_word(c)), is_word),
        };
        Some(TextPos { offset, ..pos })
    }

    /// The start of the text after the one `pos` is in, or the end of the
    /// one before.
    fn next_text(
        &self,
        pos: TextPos,
        forward: bool,
        shown: impl Fn(usize) -> bool,
    ) -> Option<TextPos> {
        let cells = self.block(pos.block)?.block.texts().count();
        if forward && pos.cell + 1 < cells {
            return Some(TextPos::new(pos.block, pos.cell + 1, 0));
        }
        if !forward && pos.cell > 0 {
            return Some(self.text_around(TextPos::new(pos.block, pos.cell - 1, 0)).1);
        }
        self.next_block(pos.block, forward, shown)
    }

    /// The start of the text of the block after `block`, or the end of the
    /// one before's.
    pub fn next_block(
        &self,
        block: usize,
        forward: bool,
        shown: impl Fn(usize) -> bool,
    ) -> Option<TextPos> {
        match forward {
            true => self.edge(block + 1, true, shown),
            false => self.edge(block.checked_sub(1)?, false, shown),
        }
    }

    /// The first place in the document, or the last.
    pub fn first_or_last(&self, first: bool, shown: impl Fn(usize) -> bool) -> Option<TextPos> {
        let from = if first {
            0
        } else {
            self.block_count().checked_sub(1)?
        };
        self.edge(from, first, shown)
    }

    /// The first place from block `ix` on; or the last one up to its end.
    fn edge(&self, mut ix: usize, first: bool, shown: impl Fn(usize) -> bool) -> Option<TextPos> {
        loop {
            let block = self.block(ix)?.block;
            let cells = block.texts().count();
            if shown(ix) && block.takes_cursor() && cells > 0 {
                return Some(match first {
                    true => TextPos::new(ix, 0, 0),
                    false => self.text_around(TextPos::new(ix, cells - 1, 0)).1,
                });
            }
            ix = if first { ix + 1 } else { ix.checked_sub(1)? };
        }
    }
}

/// Drawn on top of the character before it: an accent, part of an emoji.
fn joins(before: char, c: char) -> bool {
    const JOINER: char = '\u{200d}';
    before == JOINER
        || matches!(c, JOINER | '\u{300}'..='\u{36f}' | '\u{1ab0}'..='\u{1aff}'
            | '\u{20d0}'..='\u{20ff}' | '\u{fe00}'..='\u{fe0f}' | '\u{1f3fb}'..='\u{1f3ff}')
}

/// After the character at `at`, with all that joins it.
fn next_char(text: &str, at: usize) -> usize {
    let mut chars = text[at..].char_indices();
    let Some((_, mut before)) = chars.next() else {
        return at;
    };
    for (i, c) in chars {
        if !joins(before, c) {
            return at + i;
        }
        before = c;
    }
    text.len()
}

/// Before the character that ends at `at`, with all that joins it.
fn previous_char(text: &str, at: usize) -> usize {
    let mut chars = text[..at].char_indices().rev().peekable();
    while let Some((i, c)) = chars.next() {
        if !chars.peek().is_some_and(|&(_, before)| joins(before, c)) {
            return i;
        }
    }
    0
}

fn is_item(block: &Block) -> bool {
    matches!(block.kind, BlockKind::ListItem(_))
}

/// Letters, digits and `_`: `snake_case` is one word.
pub(crate) fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

pub(crate) fn word_start(text: &str, at: usize, is_word: impl Fn(char) -> bool) -> usize {
    text[..at]
        .char_indices()
        .rev()
        .take_while(|&(_, c)| is_word(c))
        .last()
        .map_or(at, |(i, _)| i)
}

pub(crate) fn word_end(text: &str, at: usize, is_word: impl Fn(char) -> bool) -> usize {
    text[at..]
        .char_indices()
        .find(|&(_, c)| !is_word(c))
        .map_or(text.len(), |(i, _)| at + i)
}

/// `text[range]`, with the ends moved back onto char boundaries.
fn slice(text: &str, range: Range<usize>) -> &str {
    let start = text.floor_char_boundary(range.start);
    let end = text.floor_char_boundary(range.end);
    &text[start..end.max(start)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse;

    fn copied(doc: &Parsed, a: TextPos, b: TextPos) -> String {
        doc.text_between(a, b)
    }

    fn p(block: usize, cell: usize, offset: usize) -> TextPos {
        TextPos::new(block, cell, offset)
    }

    /// Every place a cursor stops at, one way and the other.
    fn stops(doc: &Parsed, word: bool, shown: impl Fn(usize) -> bool) -> Vec<TextPos> {
        let mut all = vec![doc.first_or_last(true, &shown).unwrap()];
        while let Some(next) = doc.step(all[all.len() - 1], true, word, &shown) {
            all.push(next);
        }
        assert_eq!(all.last(), doc.first_or_last(false, &shown).as_ref());
        if !word {
            let mut back = vec![all[all.len() - 1]];
            while let Some(next) = doc.step(back[back.len() - 1], false, word, &shown) {
                back.push(next);
            }
            back.reverse();
            assert_eq!(back, all);
        }
        all
    }

    #[test]
    #[cfg(feature = "gfm")]
    fn a_cursor_steps_through_the_texts() {
        // One on the rule, the image and the definition: their source shows
        // then. The same for a comment.
        let doc = parse("---\n\né\n\n![](a.png)\n\n[r]: u\n\n- \n- b\n");
        let blocks: Vec<_> = stops(&doc, false, |_| true)
            .iter()
            .map(|p| (p.block, p.offset))
            .collect();
        assert_eq!(
            blocks,
            [
                (0, 0),
                (1, 0),
                (1, 2),
                (2, 0),
                (3, 0),
                (4, 0),
                (5, 0),
                (5, 1)
            ]
        );
        let comment = parse("a\n\n<!-- c -->\n\nb\n");
        let end = comment.text_around(p(1, 0, 0)).1;
        assert_eq!(
            comment.step(p(0, 0, 1), true, false, |_| true),
            Some(p(1, 0, 0))
        );
        assert_eq!(comment.step(p(2, 0, 0), false, false, |_| true), Some(end));
        let table = parse("| a | |\n|---|---|\n| c | d |\n");
        let cells: Vec<_> = stops(&table, false, |_| true)
            .iter()
            .map(|p| (p.cell, p.offset))
            .collect();
        assert_eq!(
            cells,
            [(0, 0), (0, 1), (1, 0), (2, 0), (2, 1), (3, 0), (3, 1)]
        );
        let folded = parse("a\n\nb\n\nc\n");
        assert_eq!(stops(&folded, false, |ix| ix != 1).len(), 4);
        let only = |text: &str| parse(text).first_or_last(true, |_| true);
        assert_eq!(only("<!-- c -->\n"), Some(p(0, 0, 0)));
        assert_eq!(only("</details>\n"), None);
    }

    #[test]
    fn a_cursor_steps_by_words_and_whole_emoji() {
        let doc = parse("one, *two*  é.\n");
        let words: Vec<_> = stops(&doc, true, |_| true)
            .iter()
            .map(|p| p.offset)
            .collect();
        let text = doc.block(0).unwrap().inlines.text.clone();
        assert_eq!(words, [0, 3, 8, text.len() - 1, text.len()]);
        // An accent apart, a family, a skin tone.
        let doc = parse("e\u{301}👨\u{200d}👩👍\u{1f3fd}\n");
        assert_eq!(stops(&doc, false, |_| true).len(), 4);
    }

    #[test]
    fn copies_across_blocks() {
        let doc = parse("# Title\n\nSome **bold** text.\n\n- one\n- two\n");
        assert_eq!(copied(&doc, p(0, 0, 2), p(1, 0, 4)), "tle\n\nSome");
        assert_eq!(copied(&doc, p(2, 0, 0), p(3, 0, 3)), "one\ntwo");
        // Reversed ends give the same text.
        assert_eq!(copied(&doc, p(1, 0, 4), p(0, 0, 2)), "tle\n\nSome");
        let all = copied(&doc, TextPos::default(), doc.end_pos());
        assert_eq!(all, "Title\n\nSome bold text.\n\none\ntwo");
    }

    #[test]
    fn copies_table_cells() {
        let doc = parse("| a | b |\n|---|---|\n| c | d |\n");
        assert_eq!(doc.end_pos(), p(0, 3, 1));
        assert_eq!(copied(&doc, p(0, 0, 0), doc.end_pos()), "a\tb\nc\td");
        assert_eq!(copied(&doc, p(0, 1, 0), p(0, 2, 1)), "b\nc");
    }

    #[test]
    fn selected_range_per_cell() {
        let (s, e) = (p(1, 1, 2), p(3, 0, 1));
        assert_eq!(selected_range(s, e, 0, 0, 5), 0..0);
        assert_eq!(selected_range(s, e, 1, 0, 5), 0..0);
        assert_eq!(selected_range(s, e, 1, 1, 5), 2..5);
        assert_eq!(selected_range(s, e, 2, 0, 5), 0..5);
        assert_eq!(selected_range(s, e, 3, 0, 5), 0..1);
        assert_eq!(selected_range(s, e, 4, 0, 5), 0..0);
        // Offsets past the text (stale positions) are clamped.
        assert_eq!(selected_range(s, e, 1, 1, 1), 1..1);
    }

    #[test]
    fn words() {
        let doc = parse("héllo, wörld_2 !\n");
        let word = |o| {
            let (a, b) = doc.word_at(p(0, 0, o));
            &doc.block(0).unwrap().block.inlines.text[a.offset..b.offset]
        };
        assert_eq!(word(0), "héllo");
        assert_eq!(word(2), "héllo"); // inside 'é': moved onto a boundary
        assert_eq!(word(6), "héllo"); // right after the word
        assert_eq!(word(7), " ");
        assert_eq!(word(9), "wörld_2");
        assert_eq!(word(1000), "");
    }
}
