//! How a [`Parsed`] document is stored, and the only way to read it: its
//! blocks (by index, by offset, in order, headings only) and its marks.
//!
//! Storage: a sum tree (`docs/learn/sum-tree.md`) of [`Item`]s. Item 0 is
//! the text before the first block; each other item is one block plus the
//! text after it, up to the next block. Every position inside an item is
//! relative to the item's start, so an edit rebuilds only the items it
//! touches: nothing after it is shifted. Tree nodes sum up their items
//! ([`Summary`]) to seek by offset or block index in O(log n), and to skip
//! the parts without headings or link definitions.

use std::{
    cmp::Ordering,
    ops::{Deref, Range},
    sync::Arc,
};

use sum_tree::{Bias, ContextLessSummary, Cursor, Dimension, SeekTarget, SumTree};

use crate::Parsed;
use crate::model::{Block, BlockKind, Mark, MarkKind};
use crate::parse::RefDef;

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

/// A block and the text after it (or, for item 0, the text before the
/// first block). Behind an `Arc`: slicing the tree clones the items next to
/// the cut, and a clone must not copy their text and marks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Item(Arc<Content>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Content {
    /// `None` for item 0. Its range is relative to the item, like all
    /// ranges here.
    pub(crate) block: Option<Block>,
    /// Bytes covered.
    pub(crate) len: usize,
    /// The marks starting in this item, sorted (see [`Mark`]).
    pub(crate) marks: Box<[ItemMark]>,
    /// The link definitions starting in this item.
    pub(crate) defs: Box<[RefDef]>,
}

/// A [`Mark`] in an item: offsets from the item's start, in `u32` to halve
/// its size (a single block over 4 GiB is not expected).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ItemMark {
    start: u32,
    end: u32,
    kind: MarkKind,
}

impl ItemMark {
    pub(crate) fn new(m: &Mark, item_start: usize) -> Self {
        Self {
            start: small(m.range.start - item_start),
            end: small(m.range.end - item_start),
            kind: m.kind,
        }
    }

    fn shifted(self, by: usize) -> Self {
        let by = small(by);
        Self {
            start: self.start + by,
            end: self.end + by,
            ..self
        }
    }

    /// With offsets in the document, for an item starting at `item_start`.
    fn mark(&self, item_start: usize) -> Mark {
        Mark {
            range: item_start + self.start as usize..item_start + self.end as usize,
            kind: self.kind,
        }
    }
}

fn small(n: usize) -> u32 {
    u32::try_from(n).expect("a block under 4 GiB")
}

impl From<Content> for Item {
    fn from(content: Content) -> Self {
        Item(Arc::new(content))
    }
}

impl Deref for Item {
    type Target = Content;

    fn deref(&self) -> &Content {
        &self.0
    }
}

impl Item {
    /// Adds the text (with its marks and definitions) of `next`, a
    /// block-less item that follows.
    pub(crate) fn append(&mut self, next: Item) {
        let this = Arc::make_mut(&mut self.0);
        let at = this.len;
        let marks = next.marks.iter().map(|m| m.shifted(at));
        this.marks = this.marks.iter().copied().chain(marks).collect();
        let defs = next.defs.iter().map(|d| RefDef {
            range: d.range.start + at..d.range.end + at,
            ..d.clone()
        });
        this.defs = this.defs.iter().cloned().chain(defs).collect();
        this.len += next.len;
    }
}

impl sum_tree::Item for Item {
    type Summary = Summary;

    fn summary(&self, _: ()) -> Summary {
        let heading = matches!(
            self.block,
            Some(Block {
                kind: BlockKind::Heading(_),
                ..
            })
        );
        Summary {
            bytes: self.len,
            blocks: usize::from(self.block.is_some()),
            headings: usize::from(heading),
            defs: self.defs.len(),
        }
    }
}

/// What a tree node holds, for all the items under it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Summary {
    bytes: usize,
    blocks: usize,
    headings: usize,
    defs: usize,
}

impl ContextLessSummary for Summary {
    fn zero() -> Self {
        Self::default()
    }

    fn add_summary(&mut self, other: &Self) {
        self.bytes += other.bytes;
        self.blocks += other.blocks;
        self.headings += other.headings;
        self.defs += other.defs;
    }
}

/// A cursor's position: bytes and blocks before its item.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Pos {
    pub(crate) bytes: usize,
    pub(crate) blocks: usize,
}

impl Dimension<'_, Summary> for Pos {
    fn zero(_: ()) -> Self {
        Self::default()
    }

    fn add_summary(&mut self, s: &Summary, _: ()) {
        self.bytes += s.bytes;
        self.blocks += s.blocks;
    }
}

// Seek targets. With `Bias::Right`, a cursor skips the items that end at or
// before the target: `Offset(n)` stops on the item holding byte `n`,
// `Index(i)` on block `i`'s item.

/// A byte offset in the document.
pub(crate) struct Offset(pub(crate) usize);
/// A block index.
pub(crate) struct Index(pub(crate) usize);

impl SeekTarget<'_, Summary, Pos> for Offset {
    fn cmp(&self, pos: &Pos, _: ()) -> Ordering {
        self.0.cmp(&pos.bytes)
    }
}

impl SeekTarget<'_, Summary, Pos> for Index {
    fn cmp(&self, pos: &Pos, _: ()) -> Ordering {
        self.0.cmp(&pos.blocks)
    }
}

impl Parsed {
    pub(crate) fn cursor(&self) -> Cursor<'_, 'static, Item, Pos> {
        self.tree.cursor(())
    }

    /// Length of the parsed text.
    pub(crate) fn len(&self) -> usize {
        self.tree.summary().bytes
    }

    pub fn block_count(&self) -> usize {
        self.tree.summary().blocks
    }

    pub fn block(&self, ix: usize) -> Option<BlockRef<'_>> {
        let mut c = self.cursor();
        c.seek(&Index(ix), Bias::Right);
        at(c.item()?, c.start())
    }

    pub fn last_block(&self) -> Option<BlockRef<'_>> {
        self.block(self.block_count().checked_sub(1)?)
    }

    /// Every block, in order.
    pub fn blocks(&self) -> impl Iterator<Item = BlockRef<'_>> {
        self.blocks_from(0)
    }

    /// The blocks from index `ix` on.
    pub fn blocks_from(&self, ix: usize) -> impl Iterator<Item = BlockRef<'_>> {
        let mut c = self.cursor();
        c.seek(&Index(ix), Bias::Right);
        std::iter::from_fn(move || {
            let block = at(c.item()?, c.start())?;
            c.next();
            Some(block)
        })
    }

    /// The index of the first block that ends after byte `offset` (the
    /// block there, or the next one); `block_count()` if none.
    pub fn block_ix_at(&self, offset: usize) -> usize {
        let mut c = self.cursor();
        c.seek(&Offset(offset), Bias::Right);
        let Some(item) = c.item() else {
            return self.block_count();
        };
        let Pos { bytes, blocks } = *c.start();
        match &item.block {
            // In the text after the block: the next one.
            Some(b) if offset - bytes >= b.range.end => blocks + 1,
            _ => blocks,
        }
    }

    /// The heading blocks, in order (also those in lists and quotes).
    pub fn headings(&self) -> impl Iterator<Item = BlockRef<'_>> {
        // Only opens the items holding a heading.
        let mut c = self.tree.filter::<_, Pos>((), |s: &Summary| s.headings > 0);
        c.next();
        std::iter::from_fn(move || {
            let block = at(c.item()?, c.start());
            c.next();
            block
        })
    }

    /// The marks that overlap `range`, sorted by start, outer first, with
    /// their source ranges.
    pub fn marks_in(&self, range: Range<usize>) -> impl Iterator<Item = Mark> {
        let (from, to) = (range.start, range.end);
        let mut c = self.cursor();
        c.seek(&Offset(from), Bias::Right);
        // Marks stay in their item, except a few that run on into the next
        // one (`- *a*`: a tight item's block is only `a`): start one back.
        if c.prev_item().is_some() {
            c.prev();
        }
        std::iter::from_fn(move || {
            let item = c.item()?;
            let start = c.start().bytes;
            c.next();
            (start < to).then_some((start, item))
        })
        .flat_map(|(start, item)| item.marks.iter().map(move |m| m.mark(start)))
        .take_while(move |m| m.range.start < to)
        .filter(move |m| m.range.end > from)
    }

    /// The link definitions, in order, with the offset where each starts.
    pub(crate) fn defs(&self) -> impl Iterator<Item = (usize, &RefDef)> {
        let mut c = self.tree.filter::<_, Pos>((), |s: &Summary| s.defs > 0);
        c.next();
        std::iter::from_fn(move || {
            let found = (c.start().bytes, c.item()?);
            c.next();
            Some(found)
        })
        .flat_map(|(start, item)| item.defs.iter().map(move |d| (start + d.range.start, d)))
    }

    /// Every mark, for tests.
    #[cfg(test)]
    pub(crate) fn all_marks(&self) -> Vec<Mark> {
        let (mut marks, mut start) = (Vec::new(), 0);
        for item in self.tree.iter() {
            marks.extend(item.marks.iter().map(|m| m.mark(start)));
            start += item.len;
        }
        marks
    }
}

fn at<'a>(item: &'a Item, start: &Pos) -> Option<BlockRef<'a>> {
    let block = item.block.as_ref()?;
    Some(BlockRef {
        ix: start.blocks,
        range: start.bytes + block.range.start..start.bytes + block.range.end,
        block,
    })
}

/// Builds the tree from `items` (item 0 first).
pub(crate) fn tree(items: Vec<Item>) -> SumTree<Item> {
    SumTree::from_par_iter(items, ())
}
