//! How a [`Parsed`] document is stored, and the only way to read it: its
//! blocks (by index, by offset, in order, headings only) and its marks.
//!
//! Storage: a sum tree (`docs/learn/sum-tree.md`) of [`Chunk`]s of up to
//! [`CHUNK`] blocks each, in flat arrays: the blocks, then the marks and
//! the link definitions starting in the chunk. Every position inside a
//! chunk is relative to the chunk's start (in `u32`), so an edit rebuilds
//! only the chunks it touches: nothing after it is shifted. One allocation
//! per array per chunk instead of one per block: less memory, and walks
//! over the whole document (outline, lint) stay in cache.
//!
//! The text after a block, up to the next one, belongs to that block (its
//! "item"); the text before a chunk's first block follows the last block
//! of the chunk before (or starts the document). Tree nodes sum up their
//! chunks ([`Summary`]) to seek by offset or block index in O(log n), and
//! to skip the parts without headings or link definitions.

use std::{
    cmp::Ordering,
    ops::{Deref, Range},
    sync::Arc,
};

use sum_tree::{Bias, ContextLessSummary, Cursor, Dimension, SeekTarget, SumTree};

use crate::Parsed;
use crate::model::{Block, BlockKind, Mark, MarkKind};
use crate::parse::{Dest, RefDef};

/// Most blocks in a chunk. An edit copies the blocks of the (one or two)
/// chunks it touches, so this sets the cost of a key. Measured on 6.5 MB,
/// 240k blocks (release): 32 = 20 us per key, 0.34 ms to walk every block,
/// 58 MB; 128 = 30 us, 0.24 ms, 57 MB. Tiny in tests, so that every test
/// crosses chunk boundaries.
pub(crate) const CHUNK: usize = if cfg!(test) { 3 } else { 32 };

/// A block, where it is in the document.
#[derive(Clone, Debug)]
pub struct BlockRef<'a> {
    /// Index in reading order (the view's row).
    pub ix: usize,
    /// Bytes of the source text it comes from.
    pub range: Range<usize>,
    pub block: &'a Block,
}

/// A link reference definition: `[label]: url "title"`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Definition<'a> {
    /// Bytes of the source text.
    pub range: Range<usize>,
    /// As [`crate::normalize_label`] makes it.
    pub label: &'a str,
    pub url: &'a str,
}

impl Deref for BlockRef<'_> {
    type Target = Block;

    fn deref(&self) -> &Block {
        self.block
    }
}

/// Up to [`CHUNK`] blocks with their text, marks and link definitions.
/// Behind an `Arc`: slicing the tree clones the chunks next to the cut,
/// and a clone must not copy their arrays.
#[derive(Clone, Debug)]
pub(crate) struct Chunk(Arc<Content>);

#[derive(Clone, Debug)]
pub(crate) struct Content {
    /// Bytes covered.
    len: u32,
    /// Sorted; ranges relative to the chunk.
    blocks: Box<[Block]>,
    /// How many blocks are headings (for [`Summary`]).
    headings: u32,
    /// How many are `<details>` or `</details>`.
    details: u32,
    /// How many can be folded in the source ([`Parsed::folds`]).
    folds: u32,
    /// The marks starting in this chunk, sorted (see [`Mark`]).
    marks: Box<[ChunkMark]>,
    /// The link definitions starting in this chunk, ranges relative to it.
    defs: Box<[RefDef]>,
    /// The top-level lists (outside block quotes) starting in this chunk,
    /// relative to it.
    lists: Box<[Range<u32>]>,
    /// The HTML ids in this chunk, where their tags start.
    targets: Box<[(u32, Box<str>)]>,
}

impl Deref for Chunk {
    type Target = Content;

    fn deref(&self) -> &Content {
        &self.0
    }
}

/// A [`Mark`] in a chunk: offsets from the chunk's start, in `u32` to halve
/// its size (a chunk over 4 GiB is not expected).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ChunkMark {
    start: u32,
    end: u32,
    kind: MarkKind,
}

impl ChunkMark {
    /// With offsets in the document, for a chunk starting at `at`.
    fn mark(&self, at: usize) -> Mark {
        Mark {
            range: at + self.start as usize..at + self.end as usize,
            kind: self.kind,
        }
    }
}

pub(crate) fn small(n: usize) -> u32 {
    u32::try_from(n).expect("a parse window or chunk under 4 GiB")
}

pub(crate) fn is_heading(b: &Block) -> bool {
    matches!(b.kind, BlockKind::Heading(_))
}

fn is_details(b: &Block) -> bool {
    matches!(b.kind, BlockKind::Details { .. } | BlockKind::DetailsEnd)
}

/// A heading (not in a list or a quote, where it has no section), fenced code
/// or front matter.
fn is_fold(b: &Block) -> bool {
    match b.kind {
        BlockKind::Heading(_) => b.depth == 0 && b.quote == 0,
        BlockKind::CodeBlock { fenced, .. } => fenced,
        BlockKind::FrontMatter { .. } => true,
        _ => false,
    }
}

/// A part of the source that an editor can fold under its first line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fold {
    pub range: Range<usize>,
    /// A heading with all that is under it; else a block, its own last line
    /// included.
    pub section: bool,
}

/// Blocks, marks and definitions of a stretch of text, with positions
/// relative to its start (blocks in `u32`), before it is cut into chunks.
#[derive(Default)]
pub(crate) struct Flat {
    pub(crate) blocks: Vec<Block>,
    /// Sorted by start, outer first.
    pub(crate) marks: Vec<Mark>,
    /// Sorted by start.
    pub(crate) defs: Vec<RefDef>,
    /// Top-level lists outside block quotes, trailing whitespace trimmed;
    /// sorted. A list never crosses a parse window's or chunk's edge
    /// (both start at a top-level block after a blank line).
    pub(crate) lists: Vec<Range<usize>>,
    /// HTML ids (`<a id="x">`), where their tags start; sorted.
    pub(crate) targets: Vec<(usize, Box<str>)>,
    pub(crate) len: usize,
}

impl Flat {
    /// Adds what `chunk` holds from byte `from` (relative to it) up to byte
    /// `to` (at most the chunk's end; past it also takes the marks and
    /// definitions starting at the end): its `blocks` and the marks and
    /// definitions starting there.
    fn take(&mut self, chunk: &Chunk, from: usize, to: usize, blocks: Range<usize>) {
        let at = self.len;
        let shift = |p: u32| p as usize - from + at;
        self.blocks
            .extend(chunk.blocks[blocks].iter().map(|b| Block {
                range: small(shift(b.range.start))..small(shift(b.range.end)),
                ..b.clone()
            }));
        let inside = |p: u32| (from..to).contains(&(p as usize));
        self.marks.extend(
            chunk
                .marks
                .iter()
                .filter(|m| inside(m.start))
                .map(|m| Mark {
                    range: shift(m.start)..shift(m.end),
                    kind: m.kind,
                }),
        );
        self.defs.extend(
            chunk
                .defs
                .iter()
                .filter(|d| (from..to).contains(&d.range.start))
                .map(|d| RefDef {
                    range: d.range.start - from + at..d.range.end - from + at,
                    ..d.clone()
                }),
        );
        self.lists.extend(
            chunk
                .lists
                .iter()
                .filter(|l| inside(l.start))
                .map(|l| shift(l.start)..shift(l.end)),
        );
        let targets = chunk.targets.iter().filter(|(at, _)| inside(*at));
        self.targets
            .extend(targets.map(|(at, id)| (shift(*at), id.clone())));
        self.len += to.min(chunk.len as usize) - from;
    }

    /// A block runs to the end: something (a code fence, an HTML block)
    /// was still open there, so what follows may belong to it.
    pub(crate) fn open_at_end(&self) -> bool {
        self.blocks.iter().any(|b| b.range.end as usize >= self.len)
    }

    /// Adds `other`, which follows.
    pub(crate) fn append(&mut self, other: Flat) {
        let at = self.len;
        self.blocks.extend(other.blocks.into_iter().map(|b| Block {
            range: small(b.range.start as usize + at)..small(b.range.end as usize + at),
            ..b
        }));
        self.marks.extend(other.marks.into_iter().map(|m| Mark {
            range: m.range.start + at..m.range.end + at,
            ..m
        }));
        self.defs.extend(other.defs.into_iter().map(|d| RefDef {
            range: d.range.start + at..d.range.end + at,
            ..d
        }));
        let lists = other.lists.into_iter();
        self.lists.extend(lists.map(|l| l.start + at..l.end + at));
        let targets = other.targets.into_iter();
        self.targets.extend(targets.map(|(p, id)| (p + at, id)));
        self.len += other.len;
    }

    /// Cut into chunks of about the same size, about [`CHUNK`] blocks.
    /// Marks and definitions go to the chunk they start in. A chunk never
    /// ends on an empty block (`- ` before a code block) starting where the
    /// next chunk does: a seek to that byte lands on the next chunk, so
    /// the block goes there too.
    pub(crate) fn into_chunks(self) -> Vec<Chunk> {
        let n = self.blocks.len();
        if n == 0 && self.len == 0 {
            return Vec::new();
        }
        let count = n.div_ceil(CHUNK).max(1);
        let mut cuts: Vec<usize> = (1..=count).map(|k| n * k / count).collect();
        for k in 0..count - 1 {
            let first = if k == 0 { 0 } else { cuts[k - 1] };
            let starts = |i: usize| self.blocks[i].range.start;
            while cuts[k] > first + 1 && starts(cuts[k] - 1) == starts(cuts[k]) {
                cuts[k] -= 1;
            }
        }
        let mut blocks = self.blocks.into_iter();
        let mut marks = self.marks.into_iter().peekable();
        let mut defs = self.defs.into_iter().peekable();
        let mut lists = self.lists.into_iter().peekable();
        let mut targets = self.targets.into_iter().peekable();
        let mut start = 0;
        let mut out = Vec::with_capacity(count);
        for k in 0..count {
            let take = cuts[k] - if k == 0 { 0 } else { cuts[k - 1] };
            let mut own: Vec<Block> = blocks.by_ref().take(take).collect();
            // The next chunk's start: its first block's.
            let end = blocks
                .as_slice()
                .first()
                .map_or(self.len, |b| b.range.start as usize);
            let here = |pos: usize| k + 1 == count || pos < end;
            for b in &mut own {
                b.range = b.range.start - small(start)..b.range.end - small(start);
            }
            let marks = std::iter::from_fn(|| marks.next_if(|m| here(m.range.start)))
                .map(|m| ChunkMark {
                    start: small(m.range.start - start),
                    end: small(m.range.end - start),
                    kind: m.kind,
                })
                .collect();
            let defs = std::iter::from_fn(|| defs.next_if(|d| here(d.range.start)))
                .map(|d| RefDef {
                    range: d.range.start - start..d.range.end - start,
                    ..d
                })
                .collect();
            let targets = std::iter::from_fn(|| targets.next_if(|t| here(t.0)))
                .map(|(at, id)| (small(at - start), id))
                .collect();
            let lists = std::iter::from_fn(|| lists.next_if(|l| here(l.start)))
                .map(|l| small(l.start - start)..small(l.end - start))
                .collect();
            out.push(Chunk(Arc::new(Content {
                len: small(end - start),
                headings: small(own.iter().filter(|b| is_heading(b)).count()),
                details: small(own.iter().filter(|b| is_details(b)).count()),
                folds: small(own.iter().filter(|b| is_fold(b)).count()),
                blocks: own.into(),
                marks,
                defs,
                lists,
                targets,
            })));
            start = end;
        }
        out
    }
}

impl sum_tree::Item for Chunk {
    type Summary = Summary;

    fn summary(&self, _: ()) -> Summary {
        Summary {
            bytes: self.len as usize,
            blocks: self.blocks.len(),
            headings: self.headings as usize,
            details: self.details as usize,
            folds: self.folds as usize,
            defs: self.defs.len(),
            targets: self.targets.len(),
        }
    }
}

/// What a tree node holds, for all the chunks under it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Summary {
    bytes: usize,
    blocks: usize,
    headings: usize,
    details: usize,
    folds: usize,
    defs: usize,
    targets: usize,
}

impl ContextLessSummary for Summary {
    fn zero() -> Self {
        Self::default()
    }

    fn add_summary(&mut self, other: &Self) {
        self.bytes += other.bytes;
        self.blocks += other.blocks;
        self.headings += other.headings;
        self.details += other.details;
        self.folds += other.folds;
        self.defs += other.defs;
        self.targets += other.targets;
    }
}

/// A cursor's position: bytes, blocks and headings before its chunk.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Pos {
    pub(crate) bytes: usize,
    pub(crate) blocks: usize,
    headings: usize,
}

impl Dimension<'_, Summary> for Pos {
    fn zero(_: ()) -> Self {
        Self::default()
    }

    fn add_summary(&mut self, s: &Summary, _: ()) {
        self.bytes += s.bytes;
        self.blocks += s.blocks;
        self.headings += s.headings;
    }
}

// Seek targets. With `Bias::Right`, a cursor skips the chunks that end at
// or before the target: `Offset(n)` stops on the chunk holding byte `n`,
// `Index(i)` on the one holding block `i`.

/// A byte offset in the document.
struct Offset(usize);
/// A block index.
struct Index(usize);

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
    fn cursor(&self) -> Cursor<'_, 'static, Chunk, Pos> {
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
        let start = *c.start();
        at(c.item()?, start, ix - start.blocks)
    }

    pub(crate) fn last_block(&self) -> Option<BlockRef<'_>> {
        self.block(self.block_count().checked_sub(1)?)
    }

    /// The block [`Self::block_ix_at`] gives.
    pub fn block_at(&self, offset: usize) -> Option<BlockRef<'_>> {
        self.block(self.block_ix_at(offset))
    }

    /// Every block, in order.
    pub fn blocks(&self) -> impl Iterator<Item = BlockRef<'_>> {
        self.blocks_from(0)
    }

    /// The blocks from index `ix` on.
    pub(crate) fn blocks_from(&self, ix: usize) -> impl Iterator<Item = BlockRef<'_>> {
        let mut c = self.cursor();
        c.seek(&Index(ix), Bias::Right);
        let mut i = ix.saturating_sub(c.start().blocks);
        std::iter::from_fn(move || {
            loop {
                let chunk = c.item()?;
                if let Some(block) = at(chunk, *c.start(), i) {
                    i += 1;
                    return Some(block);
                }
                c.next();
                i = 0;
            }
        })
    }

    /// The chunk holding byte `offset` (the last one at the end), where it
    /// starts, and how many of its blocks start at or before `offset`.
    fn chunk_at(&self, offset: usize) -> (Option<&Chunk>, Pos, usize) {
        let mut c = self.cursor();
        c.seek(&Offset(offset), Bias::Right);
        if c.item().is_none() {
            c.prev();
        }
        let start = *c.start();
        let Some(chunk) = c.item() else {
            return (None, Pos::default(), 0);
        };
        let local = offset.saturating_sub(start.bytes);
        let k = chunk
            .blocks
            .partition_point(|b| b.range.start as usize <= local);
        (Some(chunk), start, k)
    }

    /// The last block starting at or before `offset`: the one whose item
    /// holds it. `None` before the first block.
    pub(crate) fn block_ix_before(&self, offset: usize) -> Option<usize> {
        let (_, start, k) = self.chunk_at(offset);
        (start.blocks + k).checked_sub(1)
    }

    /// The first block starting at or after `offset`; `block_count()` if
    /// none.
    pub(crate) fn block_ix_from(&self, offset: usize) -> usize {
        let mut c = self.cursor();
        c.seek(&Offset(offset), Bias::Right);
        let Some(chunk) = c.item() else {
            return self.block_count();
        };
        let local = offset - c.start().bytes;
        c.start().blocks
            + chunk
                .blocks
                .partition_point(|b| (b.range.start as usize) < local)
    }

    /// The index of the first block that ends after byte `offset` (the
    /// block there, or the next one); `block_count()` if none.
    pub fn block_ix_at(&self, offset: usize) -> usize {
        if offset >= self.len() {
            return self.block_count();
        }
        let (chunk, start, k) = self.chunk_at(offset);
        let Some(last) = k.checked_sub(1) else {
            return start.blocks;
        };
        let b = &chunk.expect("offset inside the text").blocks[last];
        // In the text after the block: the next one.
        if offset - start.bytes >= b.range.end as usize {
            start.blocks + k
        } else {
            start.blocks + last
        }
    }

    /// The heading blocks, in order (also those in lists and quotes).
    pub fn headings(&self) -> impl Iterator<Item = BlockRef<'_>> {
        self.find_all(|s| s.headings, is_heading)
    }

    /// The document's title, which folding everything leaves open: its only
    /// heading of the highest level, if others follow. Not one in a list or
    /// a quote.
    pub fn title(&self) -> Option<BlockRef<'_>> {
        let level = |b: &BlockRef| match b.kind {
            BlockKind::Heading(level) if b.depth == 0 && b.quote == 0 => Some(level),
            _ => None,
        };
        let mut title: Option<(u8, BlockRef)> = None;
        let (mut alone, mut last) = (false, 0);
        for b in self.headings() {
            let Some(level) = level(&b) else {
                continue;
            };
            last = b.ix;
            match &title {
                Some((highest, _)) if level > *highest => {}
                Some((highest, _)) if level == *highest => alone = false,
                _ => (title, alone) = (Some((level, b)), true),
            }
        }
        let (_, title) = title.filter(|_| alone)?;
        (title.ix < last).then_some(title)
    }

    /// The heading whose section holds byte `offset`: the last one starting
    /// at or before it, by index in [`Self::headings`].
    pub fn heading_ix_at(&self, offset: usize) -> Option<usize> {
        let (chunk, start, k) = self.chunk_at(offset);
        let inside = chunk?.blocks[..k].iter().filter(|b| is_heading(b)).count();
        (start.headings + inside).checked_sub(1)
    }

    /// How long the source is, in bytes.
    pub fn source_len(&self) -> usize {
        self.tree.summary().bytes
    }

    /// What can be folded in the source, by start: each heading up to the
    /// next one of its level or above, fenced code, front matter.
    pub fn folds(&self) -> Vec<Fold> {
        let mut folds: Vec<Fold> = Vec::new();
        // The headings whose section goes on: level, index in `folds`.
        let mut open: Vec<(u8, usize)> = Vec::new();
        for b in self.find_all(|s| s.folds, is_fold) {
            let section = match b.kind {
                BlockKind::Heading(level) => {
                    while let Some((_, ix)) = open.pop_if(|(above, _)| *above >= level) {
                        folds[ix].range.end = b.range.start;
                    }
                    open.push((level, folds.len()));
                    true
                }
                _ => false,
            };
            folds.push(Fold {
                range: b.range.clone(),
                section,
            });
        }
        for (_, ix) in open {
            folds[ix].range.end = self.source_len();
        }
        folds
    }

    /// The `<details>` and `</details>` blocks, in order.
    pub(crate) fn details(&self) -> impl Iterator<Item = BlockRef<'_>> {
        self.find_all(|s| s.details, is_details)
    }

    /// The blocks that `is` tells, opening only the chunks that `count`
    /// some.
    fn find_all(
        &self,
        count: fn(&Summary) -> usize,
        is: fn(&Block) -> bool,
    ) -> impl Iterator<Item = BlockRef<'_>> {
        let mut c = self
            .tree
            .filter::<_, Pos>((), move |s: &Summary| count(s) > 0);
        c.next();
        let mut i = 0;
        std::iter::from_fn(move || {
            loop {
                let chunk = c.item()?;
                while let Some(b) = chunk.blocks.get(i) {
                    i += 1;
                    if is(b) {
                        return at(chunk, *c.start(), i - 1);
                    }
                }
                c.next();
                i = 0;
            }
        })
    }

    /// The marks that overlap `range`, sorted by start, outer first, with
    /// their source ranges.
    pub fn marks_in(&self, range: Range<usize>) -> impl Iterator<Item = Mark> {
        self.marks_from(self.marks_begin(range.start), range)
    }

    /// Where the first mark that holds `from` may start.
    pub(crate) fn marks_begin(&self, from: usize) -> usize {
        // Marks stay in their block's item, except a few that run on into
        // the next one (`- *a*`: a tight item's block is only `a`): start
        // from the item before the one holding `from`.
        self.block_ix_before(from)
            .and_then(|ix| ix.checked_sub(1))
            .and_then(|ix| self.block(ix))
            .map_or(0, |b| b.range.start)
    }

    /// The marks that overlap `range` and start at `begin` or after: faster
    /// in a big block, where it is known that none starts before.
    pub(crate) fn marks_from(
        &self,
        begin: usize,
        range: Range<usize>,
    ) -> impl Iterator<Item = Mark> {
        let (from, to) = (range.start, range.end);
        let mut c = self.cursor();
        c.seek(&Offset(begin), Bias::Right);
        let mut skip = c.item().map_or(0, |chunk| {
            let local = begin - c.start().bytes;
            chunk.marks.partition_point(|m| (m.start as usize) < local)
        });
        std::iter::from_fn(move || {
            let chunk = c.item()?;
            let start = c.start().bytes;
            c.next();
            let first = std::mem::take(&mut skip);
            (start < to).then_some((start, &chunk.marks[first..]))
        })
        .flat_map(|(start, marks)| marks.iter().map(move |m| m.mark(start)))
        .take_while(move |m| m.range.start < to)
        .filter(move |m| m.range.end > from)
    }

    /// The chunks that `has` tells (of them, or of several together), with
    /// the offset where each starts.
    fn chunks(&self, has: fn(&Summary) -> bool) -> impl Iterator<Item = (usize, &Chunk)> {
        let mut c = self.tree.filter::<_, Pos>((), has);
        c.next();
        std::iter::from_fn(move || {
            let found = (c.start().bytes, c.item()?);
            c.next();
            Some(found)
        })
    }

    /// The link definitions, in order, with the offset where each starts.
    pub(crate) fn defs(&self) -> impl Iterator<Item = (usize, &RefDef)> {
        self.chunks(|s| s.defs > 0)
            .flat_map(|(start, chunk)| chunk.defs.iter().map(move |d| (start + d.range.start, d)))
    }

    /// The link reference definitions (`[label]: url`), in order. One given
    /// twice is only here the first time (the others do nothing).
    pub fn definitions(&self) -> impl Iterator<Item = Definition<'_>> {
        self.defs().map(|(start, d)| Definition {
            range: start..start + d.range.len(),
            label: &d.label,
            url: &d.dest.url,
        })
    }

    /// The ids of HTML tags (`id`, or an `<a>`'s `name`), in order, with the
    /// offset where each tag starts. None without the `html` feature.
    pub fn targets(&self) -> impl Iterator<Item = (usize, &str)> {
        self.chunks(|s| s.targets > 0).flat_map(|(start, chunk)| {
            let targets = chunk.targets.iter();
            targets.map(move |(at, id)| (start + *at as usize, &**id))
        })
    }

    /// The top-level lists outside block quotes, in order: from the first
    /// item's marker to the end of the last item's text.
    pub fn lists(&self) -> impl Iterator<Item = Range<usize>> + '_ {
        self.chunks(|_| true).flat_map(|(at, chunk)| {
            let shift = move |p: u32| at + p as usize;
            chunk
                .lists
                .iter()
                .map(move |l| shift(l.start)..shift(l.end))
        })
    }

    /// Every mark, in order.
    pub(crate) fn all_marks(&self) -> impl Iterator<Item = Mark> {
        self.chunks(|_| true)
            .flat_map(|(start, chunk)| chunk.marks.iter().map(move |m| m.mark(start)))
    }

    /// A copy with `block` in place of block `ix`, from the same source.
    pub(crate) fn with_block(&self, ix: usize, block: Block) -> Self {
        let mut c = self.cursor();
        let mut tree = c.slice(&Index(ix), Bias::Right);
        let Some(chunk) = c.item() else {
            return self.clone();
        };
        let mut content = Content::clone(&chunk.0);
        let first = c.start().blocks;
        if let Some(old) = content.blocks.get_mut(ix - first) {
            *old = block;
        }
        tree.push(Chunk(Arc::new(content)), ());
        c.next();
        tree.append(c.suffix(), ());
        drop(c);
        Self { tree }
    }

    /// The tree with blocks `first..end` replaced by `window`, the new text
    /// from byte `from` (block `first`'s start, or 0) to byte `to` (block
    /// `end`'s start, or the end) of the old text. The cut chunks' kept
    /// parts and the window are joined and cut into chunks again.
    pub(crate) fn spliced(
        &self,
        blocks: Range<usize>,
        bytes: Range<usize>,
        window: Flat,
    ) -> SumTree<Chunk> {
        let mut c = self.cursor();
        // Block 0's chunk may start with text before it: keep it too.
        let bias = if blocks.start == 0 {
            Bias::Left
        } else {
            Bias::Right
        };
        let mut tree = c.slice(&Index(blocks.start), bias);
        let mut flat = Flat::default();
        if let Some(chunk) = c.item() {
            let Pos {
                bytes: at,
                blocks: ix,
                ..
            } = *c.start();
            flat.take(chunk, 0, bytes.start - at, 0..blocks.start - ix);
        }
        flat.append(window);
        c.seek_forward(&Index(blocks.end), Bias::Right);
        if let Some(chunk) = c.item() {
            let Pos {
                bytes: at,
                blocks: ix,
                ..
            } = *c.start();
            let n = chunk.blocks.len();
            flat.take(chunk, bytes.end - at, usize::MAX, blocks.end - ix..n);
            c.next();
        }
        tree.extend(flat.into_chunks(), ());
        tree.append(c.suffix(), ());
        tree
    }
}

/// Block `i` of `chunk`, which starts at `start`.
fn at(chunk: &Chunk, start: Pos, i: usize) -> Option<BlockRef<'_>> {
    let block = chunk.blocks.get(i)?;
    Some(BlockRef {
        ix: start.blocks + i,
        range: start.bytes + block.range.start as usize..start.bytes + block.range.end as usize,
        block,
    })
}

/// Builds the tree from `chunks`, in order.
pub(crate) fn tree(chunks: Vec<Chunk>) -> SumTree<Chunk> {
    SumTree::from_par_iter(chunks, ())
}

type BlockFields<'a> = (
    Range<usize>,
    &'a BlockKind,
    u8,
    (u8, Option<(crate::model::AlertKind, u8)>),
    &'a crate::model::Inlines,
    // Not part of the texts' own equality.
    Vec<&'a [crate::source_map::Piece]>,
);

fn block_fields(p: &Parsed) -> Vec<BlockFields<'_>> {
    p.blocks()
        .map(|b| {
            let k = b.block;
            let pieces = k.texts().map(|t| &*t.pieces).collect();
            (
                b.range,
                &k.kind,
                k.depth,
                (k.quote, k.alert),
                &k.inlines,
                pieces,
            )
        })
        .collect()
}

fn def_fields(p: &Parsed) -> Vec<(usize, usize, &str, &Dest)> {
    p.defs()
        .map(|(at, d)| (at, d.range.len(), d.label.as_str(), &d.dest))
        .collect()
}

/// Same document: same blocks, marks and definitions, whatever the chunks.
impl PartialEq for Parsed {
    fn eq(&self, other: &Self) -> bool {
        self.len() == other.len()
            && block_fields(self) == block_fields(other)
            && self.all_marks().eq(other.all_marks())
            && def_fields(self) == def_fields(other)
            && self.lists().eq(other.lists())
            && self.targets().eq(other.targets())
    }
}

impl Eq for Parsed {}

#[cfg(test)]
mod tests {
    use crate::parse;

    /// Every reader, at every offset, against a plain scan of all blocks
    /// and marks (chunks are 3 blocks in tests, so this crosses many).
    #[test]
    fn readers_match_a_plain_scan() {
        let texts = [
            "intro\n\n# A\n\n- a *x*\n- b\n\n  more\n  - `c`\n\n> q **y**\n\n```\ncode\n```\n\n## B\n\n[l]: u\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n---\n\nend [l]\n\n",
            // Six blocks, two chunks: the third is the empty block of `- `,
            // starting where the code block after it does.
            "p\n\nq\n\n- \n  ```\n  d\n  ```\n\nr\n\ns\n",
        ];
        for text in texts {
            check_readers(text);
        }
    }

    #[test]
    fn folds() {
        let text =
            "---\na: 1\n---\n# A\n\n## B\n\n```\nx\n```\n\n> # no\n\n## C\n\n    code\n\n# D\nend";
        let folds = parse(text).folds();
        let of: Vec<_> = folds
            .iter()
            .map(|f| (&text[f.range.clone()], f.section))
            .map(|(t, section)| {
                (
                    t.lines().next().unwrap(),
                    t.lines().last().unwrap(),
                    section,
                )
            })
            .collect();
        let expected = [
            ("---", "---", false),
            ("# A", "", true),
            ("## B", "", true),
            ("```", "```", false),
            ("## C", "", true),
            ("# D", "end", true),
        ];
        assert_eq!(of, expected);
        assert_eq!(folds[1].range.end, text.find("# D").unwrap());
        assert_eq!(folds[2].range.end, text.find("## C").unwrap());
    }

    fn check_readers(text: &str) {
        let p = parse(text);
        let blocks: Vec<_> = p.blocks().collect();
        let marks: Vec<_> = p.all_marks().collect();
        assert!(blocks.len() > 3, "spans several chunks: {}", blocks.len());
        assert_eq!(p.block_count(), blocks.len());
        for (ix, b) in blocks.iter().enumerate() {
            assert_eq!(b.ix, ix);
            assert_eq!(p.block(ix).unwrap().range, b.range);
            assert_eq!(p.blocks_from(ix).count(), blocks.len() - ix);
        }
        let heads: Vec<_> = p.headings().map(|b| b.ix).collect();
        let want: Vec<_> = blocks
            .iter()
            .filter(|b| matches!(b.kind, crate::model::BlockKind::Heading(_)))
            .map(|b| b.ix)
            .collect();
        assert_eq!(heads, want);
        for at in 0..=text.len() {
            let ends_after = blocks.iter().position(|b| b.range.end > at);
            assert_eq!(
                p.block_ix_at(at),
                ends_after.unwrap_or(blocks.len()),
                "at {at}"
            );
            let before = blocks.iter().rposition(|b| b.range.start <= at);
            assert_eq!(p.block_ix_before(at), before, "at {at}");
            let from = blocks.iter().position(|b| b.range.start >= at);
            assert_eq!(p.block_ix_from(at), from.unwrap_or(blocks.len()), "at {at}");
            for to in at..=text.len().min(at + 12) {
                let got: Vec<_> = p.marks_in(at..to).collect();
                let want: Vec<_> = marks
                    .iter()
                    .filter(|m| m.range.start < to && m.range.end > at)
                    .cloned()
                    .collect();
                assert_eq!(got, want, "marks in {at}..{to}");
            }
        }
    }
}
