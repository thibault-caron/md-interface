//! Reading the blocks of a [`Parsed`] document (by index, by offset, in
//! order, headings only) and its marks. Each comes as a [`BlockRef`], with its index and
//! source range. The only way in from outside the parser, so the storage
//! can change (docs/performance.md, fix 1: a sum tree) without readers
//! noticing.

use std::ops::{Deref, Range};

use crate::Parsed;
use crate::model::{Block, BlockKind, Mark};

/// A block, where it is in the document.
#[derive(Clone, Debug)]
pub struct BlockRef<'a> {
    /// Index in reading order (the Preview's row).
    pub ix: usize,
    /// Bytes of the source text it comes from.
    pub range: Range<usize>,
    pub block: &'a Block,
}

impl Deref for BlockRef<'_> {
    type Target = Block;

    fn deref(&self) -> &Block {
        self.block
    }
}

impl Parsed {
    pub fn block_count(&self) -> usize {
        self.blocks.len()
    }

    pub fn block(&self, ix: usize) -> Option<BlockRef<'_>> {
        self.blocks.get(ix).map(|block| at(ix, block))
    }

    pub fn last_block(&self) -> Option<BlockRef<'_>> {
        self.block(self.blocks.len().checked_sub(1)?)
    }

    /// Every block, in order.
    pub fn blocks(&self) -> impl Iterator<Item = BlockRef<'_>> {
        self.blocks_from(0)
    }

    /// The blocks from index `ix` on.
    pub fn blocks_from(&self, ix: usize) -> impl Iterator<Item = BlockRef<'_>> {
        let rest = self.blocks.get(ix..).unwrap_or_default();
        rest.iter().enumerate().map(move |(i, b)| at(ix + i, b))
    }

    /// The index of the first block that ends after byte `offset` (the
    /// block there, or the next one); `block_count()` if none.
    pub fn block_ix_at(&self, offset: usize) -> usize {
        self.blocks.partition_point(|b| b.range.end <= offset)
    }

    /// The heading blocks, in order (also those in lists and quotes).
    pub fn headings(&self) -> impl Iterator<Item = BlockRef<'_>> {
        self.blocks()
            .filter(|b| matches!(b.kind, BlockKind::Heading(_)))
    }

    /// The marks that overlap `range`, sorted by start, outer first, with
    /// their source ranges.
    pub fn marks_in(&self, range: Range<usize>) -> impl Iterator<Item = Mark> {
        // A block's marks start after the end of the block before it, and
        // end before the next block starts. They can stick out of the block's
        // own range (`- *a*`: a tight item's range is only its text `a`), so
        // with `first` the first block that ends after `range.start`, the
        // marks of blocks before `first - 1` end before `range`, and starting
        // at the end of `first - 2` is enough: long marks (a big code block)
        // are found without scanning from the top.
        let first = self.blocks.partition_point(|b| b.range.end <= range.start);
        let from = match first {
            0 | 1 => 0,
            i => self.blocks[i - 2].range.end.min(range.start),
        };
        let skip = self.marks.partition_point(|m| m.range.start < from);
        self.marks[skip..]
            .iter()
            .take_while(move |m| m.range.start < range.end)
            .filter(move |m| m.range.end > range.start)
            .cloned()
    }
}

fn at(ix: usize, block: &Block) -> BlockRef<'_> {
    BlockRef {
        ix,
        range: block.range.clone(),
        block,
    }
}
