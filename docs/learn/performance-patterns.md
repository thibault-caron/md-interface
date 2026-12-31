# Performance patterns (and anti-patterns)

General forms of the problems found in this project, cheapest first to
spot.

## Work per event that grows with the document

Ask of every handler: "keystroke / pause / frame: is this O(change) or
O(document)?" Things that were O(document) per keystroke here: copying
the whole text to a `String`, shifting every later position. Per frame:
an O(n x m) merge. Per pause: re-parsing the whole text for an outline.
Per keystroke budget for a fluid editor: well under 8 ms (a 120 Hz
frame), all handlers together.

## Store lengths, not positions

Absolute positions make every edit an O(n) update of what follows.
Relative ones (offset within the parent, or a length, with totals kept
in a tree) make it O(log n). Same idea in a rope, a sum tree, a file
system's extents. If you must keep absolute positions, at least pack
them (next point).

## Struct of arrays for hot loops

A loop touching one field of big structs walks all their bytes through
the cache. Keeping that field in its own array (`Vec<Range<u32>>` next to
`Vec<Block>`) can make the loop several times faster. Smaller types
(`u32` over `usize` when 4 GB is a safe limit) halve it again.

## An enum is as big as its biggest variant

`BlockKind` was 48 bytes because one rare variant (`Table`, 5% of blocks)
holds two `Vec`s. `Box` the rare big variant: every other value shrinks.
Same for empty `Vec`s in every item (24 bytes each even when empty):
`Option<Box<[T]>>` is 8.

## Quadratic loops hiding in "small" inputs

"For each run, check every mark" is fine with 100 marks and a stall with
6,000. When the data is sorted, a **sweep** (walk the boundaries in order,
keep the set of currently open items) replaces the inner loop.

## Pass views, not copies

A function that only reads part of a big input should take a way to read
it, not a copy: `&str` instead of `String`, or a small trait (length,
byte at, slice as `Cow<str>`) that a rope can implement without
flattening itself. `Cow` returns a borrow when the data is contiguous,
and copies only when it must.

## Shared ownership can force copies

`Rc::make_mut` / `Arc::make_mut` mutate in place only when nobody else
holds a clone; otherwise they clone the whole value first. A view that
keeps an `Rc<Parsed>` "for later" turns the next edit into a full copy of
the parse. Either never hold clones across edits, or use a persistent
structure (sum tree) whose clones are cheap and whose edits copy only
what they change.

## Debounce or be incremental

Two ways to keep expensive work off the keystroke path: wait until typing
stops (debounce: simple, but stale meanwhile, and still O(document) each
time), or update only what changed (incremental: fresh and cheap, more
code). Debounce what is costly and rarely needed fresh (lint); make
incremental what every frame reads (colors, the outline click target).

## One source of truth per derived data

The same text was parsed three to four times (colors, Preview, outline,
lint) because each feature owned its parse. A shared, incrementally
updated parse that every view reads cut opening CPU by a third and peak
memory by ~190 MB on an 8.5 MB file.

## Thresholds for huge inputs

Nobody makes everything fast at any size. Git stores files over
`core.bigFileThreshold` (512 MiB) without delta compression and treats
them as binary in diffs; VS Code turns off tokenising and folding above
~20 MB. Decide a size above which features switch off, and tell the user.

## Use all cores for one-off big work

Work that runs once over a big input (opening a file) can be split at
points where the pieces are independent (for markdown: a top-level block
after a blank line) and run with `rayon`; the pieces then join cheaply
(`SumTree::from_par_iter`).

When the split points can only be guessed (is this blank line inside a
code fence?), **guess, then verify**: parse the pieces, check what would
reveal a wrong guess (a block running to the piece's end), and redo only
the pieces concerned. Test it against the sequential result, and break
each check on purpose once to see the test fail.

Expect less than "n cores = n times faster": work that allocates a lot
shares the allocator and memory bandwidth, and hyperthreads are not full
cores. Here 12 threads gave ~3x. Each thread's allocator pool also keeps
some freed memory (+12 MB on a 160 MB parse).

## Jump to what matters instead of looking at everything

Many checks only concern lines with a certain character (a tab, `@`, `*`).
Do not run the check on each line: search the whole text for the character
with `memchr`, which compares 16 or 32 bytes at once, and run it only
there. Linting a 9 MB book went from 42 to 24 ms in release.

It gained more in debug builds (340 to 126 ms): our own loops are not
optimised there, while dependencies can be (`[profile.dev.package."*"]
opt-level`), so work moved into a crate is fast in both.

The risk is missing a line. Keep the plain version in a test and compare the
two on many random texts.
