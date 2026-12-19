# Fast code and its readable alternative

In the core crates (`mdi_text`, `mdi_markdown`, lint, the Preview) speed
and memory win over readability when we can't have both
([architecture.md](architecture.md#principles)). Each trick used is
listed here with the plain version it replaces, so a reader can see what
the code means, and a test can compare the two.

Rules for a trick:

- A comment at the code says why it is fast, and points here.
- It stays behind a small, clear API; callers never see it.
- A test compares it with the plain version (or a full re-run) on many
  inputs.
- It has a measurement in [performance.md](performance.md); no trick
  without a number.

Entry format: **where** - what it does / plain version / why faster /
the test.

## In use

**Sum tree of parse items** (`markdown/src/blocks.rs`) - blocks stored
in a balanced tree whose items hold offsets relative to their own
start. / Plain: `Vec<Block>` with absolute byte offsets. / An edit
replaces only the items of its window; later items keep their relative
offsets, so nothing after the edit is shifted (8.5 MB: 6.4 ms -> 0.02 ms
per key near the top). / `incremental.rs` tests: thousands of random
edits compared with a full parse.

**Item = block + the text after it** (`blocks.rs`) - item 0 is the text
before the first block. / Plain: items are just blocks. / A re-parse
window starts and ends at a block's start, so it always cuts on item
boundaries: no item is split. / Same tests.

**Item data behind an `Arc`** (`blocks.rs`) - / Plain: items owned
directly. / Slicing the tree clones the items beside each cut; with
`Arc` that is a pointer copy (typing in a 100 KB table: 3 ms -> ~0). /
Same tests.

**Marks as `u32` offsets in their item** (`blocks.rs`) - 12 B per mark.
/ Plain: absolute `Range<usize>`, 24 B. / Half the memory, and they move
with their item. / Same tests.

**`TextSource` instead of a `String`** (`markdown/src/incremental.rs`,
`main_area/src/rope_text.rs`) - the re-parse reads length, single bytes
and the window's slice through a trait the rope implements. / Plain:
`rope.to_string()` and parse the `&str`. / O(window) instead of O(file)
per key (8.5 MB: 3.9 ms and an 8.5 MB allocation saved per key). /
Re-parse tests use `str`; **missing:** a test of `RopeText` against
`str` (todo, plan step 6).

**Parallel first parse** (`markdown/src/parallel.rs`) - big texts cut at
safe points, chunks parsed on all cores, items joined. / Plain: one
`parse(text)`. / Uses every core on open. / Tests compare with a
single-threaded parse.

**Highlight merge by sweep** (`main_area/src/views/highlight.rs`
`flatten`) - walks boundary points in order keeping the open marks. /
Plain: for each run, filter the marks over it. / O(points x depth)
instead of O(points x marks): dense table 233 -> 3.8 ms per 60 lines. /
A test compares it with the plain version on many ranges.

## Planned

See [core-redesign.md](core-redesign.md): flat chunked storage (plain:
one struct per block), our own diagnostics store (plain: the editor's
`DiagnosticSet`), per-block lint cache (plain: lint the whole text),
lazy inlines (plain: parse everything up front). Add each here when it
lands.
