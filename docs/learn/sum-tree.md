# Zed's sum tree

The data structure behind Zed's text buffer, its display map, and GPUI's
`ListState`. Available here as the crate `gpui-pre-sum-tree` (Apache-2.0,
already compiled into any app built on `gpui-kit`).

## The problem it solves

A sorted sequence of items that each cover some *length* of a document:
lines, blocks, fragments, list rows. You need to:

1. find the item at byte offset X (or line Y, or index Z),
2. replace a few items in the middle (an edit),
3. know totals (how many bytes, lines, headings) before any point.

With a `Vec` of items holding **absolute** positions, 1 is a binary search
(fast) but 2 must rewrite the position of every item after the edit:
O(n) per edit. With 300k items that is milliseconds per keystroke, and it
grows with the file.

## The idea

A B+ tree (here up to 12 items per node) where:

- each **item** stores its own length, not its position;
- each **node** stores a **summary** of everything below it: the sum of
  lengths, plus any other totals you define (count of items, count of
  headings, max line width...). A summary must be *addable*: the summary
  of two neighbours is a combination of their summaries.

A position is never stored: it is the sum of the lengths before the item,
added up while walking down from the root, O(log n). An edit replaces a
few items and recomputes the summaries on the path to the root,
O(log n). Nothing after the edit is touched.

Example: blocks of 10, 4 and 7 bytes. The root says "21 bytes, 3
blocks". To find byte 12: skip the first child (10 bytes), now at 10;
the next item is 4 bytes long, 12 falls inside it, so it is block 1, which
starts at byte 10.

## Vocabulary of the crate

- `Item`: your element; `fn summary(&self) -> Self::Summary`.
- `Summary`: the totals (`add_summary` combines two).
- `Dimension`: one way to measure position, extracted from summaries:
  bytes, item count, heading count. A cursor can track several at once.
- `SeekTarget`: what to look for ("byte 12", "item 1000").
- `Cursor`: walks the tree. `seek(target, bias)` jumps, `next()` steps,
  `slice(target)` returns a new tree of everything up to the target,
  `suffix()` the rest. An edit is: `let mut new = cursor.slice(start);
  new.extend(new_items); cursor.seek(end); new.append(cursor.suffix())`.
- `filter`: iterate only items whose summary passes a test, skipping whole
  subtrees (e.g. "headings only": subtrees with 0 headings are skipped).

## Costs

| | `Vec` with absolute positions | Sum tree |
|---|---|---|
| Item by index | O(1) | O(log n) |
| Item by position | O(log n) | O(log n) |
| Edit in the middle | O(n) (shift + move) | O(log n + edit) |
| Iterate all | O(n), cache-friendly | O(n), a bit slower |
| Clone | O(n) | O(1): nodes are shared (`Arc`) |
| Memory | items | items + nodes (small) |

The O(1) clone is a big deal: a snapshot can go to a background thread,
and keeping an old version around costs nothing until the next edit, which
copies only the O(log n) nodes it changes ("persistent" data structure).

## When to use it

- Long sequences edited in the middle, read by position: text, parsed
  blocks, line layouts, list rows. Yes.
- Mostly appended, read by index: a `Vec`.
- Small (under a few thousand items): a `Vec`; the shift is cheaper than
  the tree's bookkeeping.

A rope (`ropey`, the editor's text) is the same idea specialised for text:
chunks of bytes with byte/char/line counts as summaries.

## Where it shows up in this project

`docs/performance.md`, fix 1: parsed markdown blocks stored with absolute
positions made each keystroke near the top of an 8.5 MB file cost ~9 ms,
almost all of it shifting the 1.5M positions after the edit.
Since the switch: one key costs ~0.02 ms wherever it is typed (release-like
build), and a clone of the parse is free.

## Lessons from using it

- **Cut items where edits start and end.** Our re-parse windows begin and
  end at a block's start, so an item is "a block plus the text after it":
  a window then replaces whole items and never touches its neighbours.
  Cutting at the other side ("the text before a block") would make every
  edit also rewrite the item after the window.
- **Keep items cheap to clone.** `slice` and `suffix` clone the items in
  the leaf at each cut (up to ~12). Heavy items (text, hundreds of marks)
  go behind an `Arc`, so a clone is a counter increment; edit one in place
  with `Arc::make_mut`.
- **Relative positions can be small.** An offset inside one item fits a
  `u32` even when the file does not, which halves the size of each mark.
- **Walking everything is slower than a `Vec`.** A cursor step costs tens
  of nanoseconds (a stack of nodes, one allocation per item to visit),
  against ~1 ns for the next element of a `Vec`. Use the summaries to skip
  (`filter` with "this subtree has a heading") instead of scanning.
- **Items must be in order.** Positions are computed by adding up item
  lengths, so an out-of-order item underflows (a panic in debug). A `Vec`
  with absolute positions would hide that bug.
