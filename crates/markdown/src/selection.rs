//! Places in the *rendered* text of a [`Parsed`] document, for selecting
//! and copying in the preview: a block, a table cell, a byte in its text.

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
    pub fn text_between(&self, a: TextPos, b: TextPos) -> String {
        self.text_between_shown(a, b, |_| true)
    }

    /// [`Self::text_between`] with only the blocks (by index) that `shown`
    /// tells: not those of folded sections.
    pub fn text_between_shown(
        &self,
        a: TextPos,
        b: TextPos,
        shown: impl Fn(usize) -> bool,
    ) -> String {
        let (start, end) = if a <= b { (a, b) } else { (b, a) };
        let mut out = String::new();
        let mut prev: Option<&Block> = None;
        for block in self.blocks_from(start.block) {
            if block.ix > end.block {
                break;
            }
            let ix = block.ix;
            let block = block.block;
            if !shown(ix) || block.is_comment() || block.kind == BlockKind::DetailsEnd {
                continue;
            }
            if let Some(prev) = prev {
                let both_items = is_item(prev) && is_item(block);
                out.push_str(if both_items { "\n" } else { "\n\n" });
            }
            prev = Some(block);
            let mut cell = 0;
            let rows: Vec<&[_]> = match &block.kind {
                BlockKind::Table(t) => t.rows.iter().map(Vec::as_slice).collect(),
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
            .and_then(|b| b.block.texts().nth(pos.cell))
            .map(|i| &*i.text)
        else {
            return (pos, pos);
        };
        let at = floor_char_boundary(text, pos.offset.min(text.len()));
        let is_word = |c: char| c.is_alphanumeric() || c == '_';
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
            .and_then(|b| b.block.texts().nth(pos.cell))
            .map_or(0, |i| i.text.len());
        (
            TextPos::new(pos.block, pos.cell, 0),
            TextPos::new(pos.block, pos.cell, len),
        )
    }
}

fn is_item(block: &Block) -> bool {
    matches!(block.kind, BlockKind::ListItem(_))
}

fn word_start(text: &str, at: usize, is_word: impl Fn(char) -> bool) -> usize {
    text[..at]
        .char_indices()
        .rev()
        .take_while(|&(_, c)| is_word(c))
        .last()
        .map_or(at, |(i, _)| i)
}

fn word_end(text: &str, at: usize, is_word: impl Fn(char) -> bool) -> usize {
    text[at..]
        .char_indices()
        .find(|&(_, c)| !is_word(c))
        .map_or(text.len(), |(i, _)| at + i)
}

fn floor_char_boundary(text: &str, mut at: usize) -> usize {
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// `text[range]`, with the ends moved back onto char boundaries.
fn slice(text: &str, range: Range<usize>) -> &str {
    let start = floor_char_boundary(text, range.start.min(text.len()));
    let end = floor_char_boundary(text, range.end.min(text.len()));
    &text[start..end.max(start)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse;

    fn p(block: usize, cell: usize, offset: usize) -> TextPos {
        TextPos::new(block, cell, offset)
    }

    #[test]
    fn copies_across_blocks() {
        let doc = parse("# Title\n\nSome **bold** text.\n\n- one\n- two\n");
        assert_eq!(doc.text_between(p(0, 0, 2), p(1, 0, 4)), "tle\n\nSome");
        assert_eq!(doc.text_between(p(2, 0, 0), p(3, 0, 3)), "one\ntwo");
        // Reversed ends give the same text.
        assert_eq!(doc.text_between(p(1, 0, 4), p(0, 0, 2)), "tle\n\nSome");
        let all = doc.text_between(TextPos::default(), doc.end_pos());
        assert_eq!(all, "Title\n\nSome bold text.\n\none\ntwo");
    }

    #[test]
    fn copies_table_cells() {
        let doc = parse("| a | b |\n|---|---|\n| c | d |\n");
        assert_eq!(doc.end_pos(), p(0, 3, 1));
        assert_eq!(doc.text_between(p(0, 0, 0), doc.end_pos()), "a\tb\nc\td");
        assert_eq!(doc.text_between(p(0, 1, 0), p(0, 2, 1)), "b\nc");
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
