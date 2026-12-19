# Performance: measurements and planned fixes

What is still slow on big markdown files, what each fix would buy, and
its cost. Written 2026-12-18, after "one parse per document"
([checkpoint report](checkpoint-report-2026-12-18.md), plan step 2).
Status: `[x]` done, `[ ]` open.

## How to measure

A small harness crate outside the repo, depending on `crates/markdown` by
path, timed with `Instant` (debug build, like the app's `cargo run`). It
must copy the `[profile.dev]` settings of the root `Cargo.toml`
(dependencies at `opt-level = 2`, `mdi_markdown` at 0), or pulldown-cmark
runs unoptimized and every figure doubles. Build it with
`CARGO_TARGET_DIR=<repo>/target` to reuse the compiled dependencies.
App-level CPU and memory: see [development.md](development.md)
("Measuring RAM/CPU").

Test files: the step-4 `big.md` (6.5 MB, 240k blocks) and an 8.5 MB copy
grown from it; `dense.md`: a 12-column table whose cells hold bold, code
and a link (109 marks per row).

Memory of the running app: the process is `mdi`. Its RSS (~210 MB on a
README) is mostly shared GPU driver libraries (Mesa and NVIDIA both
loaded on a dual-GPU laptop, ~120 MB); what the app itself uses is the
private memory (`Private_Dirty` in `/proc/<pid>/smaps`, ~40 MB), which is
close to what system monitors show.

Compared 2026-12-18 (dev build, README as `.txt`, dual-GPU laptop; RSS /
private): full app 210 / 149 MB, `--no-default-features` 208 / 147 MB
(panels are still placeholders), Kate 143 / 49 MB. Our heap equals Kate's
(~18 MB each). The gap is the GPU stack: Kate draws with the CPU into
Wayland shared memory and loads no GPU driver; mdi maps NVIDIA + Mesa
(~150 MB RSS). Intel-only (`VK_LOADER_DRIVERS_SELECT='*intel*'` + Mesa EGL,
see [desktop-integration.md](desktop-integration.md)): 125 / 86 MB; the
~56 MB of drivers left is Mesa's GL (`libgallium` + `libLLVM`), loaded
although rendering uses Vulkan. Why: `gpui-pre-wgpu` (same code as Zed's) creates its wgpu
instance with `VULKAN | GL` and enumerates every adapter (the Vulkan loader
loads every installed driver, EGL every vendor), then picks the
compositor's GPU; the unused drivers stay mapped. Intel Vulkan only + EGL
off (`__EGL_VENDOR_LIBRARY_FILENAMES=/nonexistent.json`): **69 / 58 MB**,
renders fine (checked on a screenshot). The
binary's code is ~38 MB resident in the dev build; a release build is
smaller (not measured, disk).

`gpui-pre` (gpui-kit default, Zed's GPUI) vs `gpui-fast` (Longbridge's
fork), 2026-12-18, branch `exp/gpui-fast`, dev build, drivers trimmed as
above, 3 runs each: idle on a `.txt` 66 / 56 vs 57 / 47 MB (fast -9 MB);
8.5 MB `.md` open: same CPU (3.35 s) and RAM (~350 MB). Headless frames
(`bench_preview_and_typing` on the branch: Preview page down, Source
typing, ~6-7 ms each): no difference beyond run-to-run noise (+-1 ms).
Code +2.5 MB with fast, build +0.5 GB of `target/`. Not measured: real
GPU frames while scrolling (no input automation on Wayland here).

## Where we are (2026-12-19)

Done: 6, 2, 1 (sum tree), parallel first parse, 4. Next: 5 and 7.

P3 measured 2026-12-19 (dev build, 8.5 MB, headless window: `window.input`
of one character, median of 30, rendering not included): **~4.1 ms per
key, the same at the top and at the end** (was 33-50 ms near the top).
The parser's part is ~0.1 ms; the rest is the editor itself. Bench: a
throwaway `#[ignore]` UI test that opens the file, parks, then times
`window.input` after `ctrl-home` / `ctrl-end`. Binary: our crates are ~0.4 MB of the dev
build's 38 MB of code; the rest is GPUI (D-Bus ~5 MB, wgpu + shader
compiler ~2.3 MB, fonts ~2 MB, image decoders ~0.7 MB, kept: images are
planned in Preview).

## Stage 0: release figures (2026-12-19)

Harness (`mdi_markdown` only, median of 5-31 runs; dev = the app's
`[profile.dev]`, release = `lto = "thin"`, `codegen-units = 1`).
Book = a real 8.5 MB novel (long paragraphs); dense = 8.5 MB of short
headings, lists, quotes and tables (the old `big.md` kind).

| Measure | Book dev / release | Dense dev / release |
|---|---|---|
| Blocks | 61k | 329k |
| Full parse (parallel, off the UI thread) | 22 / 13 ms | 327 / 165-200 ms |
| Re-parse after one key (1%, 50%, 90%) | 0.1 / <0.05 ms | 0.1 / <0.05 ms |
| Outline heading scan | 0.3 / <0.05 ms | 15 / 2 ms |
| Lint, whole file (background) | 93 / 30 ms | 588 / 145 ms |

123k lint problems (book with trailing spaces): lint 154 / 56 ms.
`lto = "fat"` vs `"thin"`: no difference beyond run-to-run noise; kept
thin. Release build of the app: 3.5 min, binary 41 MB.

App, release, the book opened (Preview): 0.3 s CPU in total, two frames
(15 ms at most), peak RSS 142 MB.

## Baseline (2026-12-18, debug build)

| Measure | 6.5 MB | 8.5 MB |
|---|---|---|
| Blocks / marks | 240k / 915k | 313k / 1.19M |
| `Block` / `Mark` size | 144 / 24 B | |
| Block structs + marks in RAM | 35 + 22 MB | 45 + 29 MB |
| Full parse (off the UI thread) | 622 ms | 811 ms |
| **Per key:** rope -> `String` copy | 2.0 ms | 3.9 ms |
| **Per key:** reparse 1 char at 1% / 50% / 90% | 6.6 / 3.4 / 0.7 ms | 8.6 / 4.3 / 0.9 ms |
| of which: shift every block range | 2.8 ms | 3.6 ms |
| same shift if ranges were a `Vec<Range<u32>>` | 0.7 ms | 1.0 ms |
| **Per pause:** outline heading scan | 4.9 ms | 6.2 ms |
| **Per pause:** lint, whole file (background) | 355 ms | 464 ms |
| **Per frame:** highlight `flatten`, 60 lines | 0.13 ms | 0.12 ms |
| same, 60 lines of `dense.md` (6.5k marks) | | **232 ms** |

A key typed near the top of the 8.5 MB file costs ~12.5 ms (copy +
reparse) against ~5 ms near the end: the difference is work over
everything *after* the edit, not parsing.

## Fixes

### 6. Highlight merge: sweep instead of nested loop [x]

`views/highlight.rs` `flatten` compares each boundary point with each mark:
O(points x marks) per visible range, per frame. Harmless for prose
(0.13 ms) but 232 ms per frame on a dense table.
**Fix:** walk the boundary points in order, keeping the list of marks
open at each point (they join in `marks` order, so inner marks still win).
O(points x nesting depth).
**Pros:** removes a per-frame stall; local to one function.
**Cons:** less obvious than "filter the marks over this run": commented,
and a test compares it with the obvious version on many ranges.
**Done 2026-12-18:** dense table 233 -> 3.8 ms per 60 lines, prose
0.12 -> 0.05 ms.

### 2. No whole-text copy per key [x]

The reparse is handed `rope.to_string()` (3.9 ms and an 8.5 MB
allocation per key) but only reads the window, its length, and a few bytes
around the window ends. **Fix:** `Parsed::reparse` reads through a small
`TextSource` trait (length, one byte, a slice as `Cow<str>`), implemented
for `str` and, in the app, for the rope. Only the window is copied, and
not even that when the rope stores it in one piece.
**Pros:** O(window) instead of O(file) per key; `mdi_markdown` stays free
of ropes and GPUI. **Cons:** one more trait in the parser's API.
**Done 2026-12-18** (`TextSource`, `main_area/src/rope_text.rs`;
`SharedParse::sync` takes the text source). Per key on 8.5 MB, copy +
reparse before -> after: 12.1 -> 9.4 ms near the top, 7.0 -> 4.7 ms in
the middle, 3.25 -> 1.0 ms near the end. What is left near the top is
fix 1.

### 1. Work over everything after the edit [x]

`Parsed::reparse` shifts the range of every later block and mark (1.5M
ranges, ~75 MB of memory touched on 8.5 MB), and the mark array is moved
whenever the number of marks changes (typing `*`). Three ways:

- **A. Compact types.** Offsets as `u32`, block ranges in their own
  `Vec<Range<u32>>`, rarely used large variants (`Table`) boxed. Same
  algorithm, ~4x less memory to walk (measured: 3.6 -> 1.0 ms for the
  block shift), ~25-40 MB less RAM on 8.5 MB.
  Pros: simple, readable. Cons: still O(file) per key; `u32` caps a
  markdown file at 4 GB (see below); touches every reader of `Block`.
- **B. Deferred shift.** Remember "blocks from k on are off by d" and apply
  it when read; typing in one place then costs O(1) per key, moving to
  another place pays one full shift.
  Pros: big win for the common case. Cons: every reader must go through
  accessors; the mark array is still moved when its length changes;
  subtle (needs comments).
- **C. A sum tree (Zed's design), chosen.** See below. Makes the cost
  of a key independent of the file size.

A and B are not rivals: A shrinks the constant and the memory, B removes
the pass in the common case, and they combine. C replaces both.

#### The sum tree in detail

A B+ tree whose leaves hold the items (here: blocks) and whose inner
nodes each store a **summary** of their subtree: for us, total bytes,
number of blocks, number of headings. Items store their **length**, not
their position; a position is the sum of the lengths before it, found
while walking down from the root, O(log n). An edit takes the tree up to
the window (`cursor.slice`), pushes the window's new blocks, and appends
the rest (`cursor.suffix`): O(log n + window). Nothing after the edit is
touched, so there is nothing to shift or move.

Marks go inside their block, relative to its start, and each block also
owns the text before it (blank lines, list markers), so the blocks tile
the text exactly and lengths add up to the text length.

What it gives:

- **Typing costs the same at the top of a 100 MB file as in a 1 KB one**
  (expected ~1 ms per key in debug for 8.5 MB, against 12.5 ms now: the
  window parse, plus O(log n) tree work).
- **Find by offset or by index in O(log n):** block at the cursor, n-th
  block for the Preview list, n-th heading for the outline. The outline
  can list headings without visiting the other blocks (`filter` on the
  heading count), so its per-pause scan also stops depending on file
  size.
- **Free snapshots:** nodes are shared (`Arc`), so cloning the tree is
  O(1) and an edit copies only the path it changes. The `Rc::make_mut`
  trap of `SharedParse` (a held clone forces a full copy) goes away, and a
  snapshot can be sent to a background thread (lint, export) without
  copying.
- No 4 GB limit: positions are sums computed in `usize`.

What it costs:

- The crate: `gpui-pre-sum-tree` (Zed's `sum_tree`, Apache-2.0) is already
  compiled into the app through GPUI, so no new build cost, and it has no
  GPUI dependency, so `mdi_markdown` stays portable. Only its API (cursors,
  `Dimension`, `SeekTarget`) has a learning curve.
- **API churn:** `parsed.blocks[ix]` and `parsed.blocks.iter()` are used by
  the Preview, selection, anchors, outline. They become `parsed.block(ix)`
  and an iterator, and absolute ranges are computed on the way. Every
  user changes once.
- O(log n) instead of O(1) per block access: invisible for ~50 visible rows.
- A little more memory per block for tree nodes and summaries, more than
  won back by dropping absolute ranges.
- Opening is still O(file): one full parse, off the UI thread. Memory is
  still O(file): the blocks exist.

**Chosen (2026-12-18).** The tree is storage, not a parser: pulldown-cmark
still parses, our code still turns its events into blocks and marks and
picks the window to re-parse (the safe points). What changes:

- `Parsed` holds a `SumTree<Item>`: each item owns its block, the
  text after it (blank lines, markers, link definitions) and its marks,
  all relative to its start; summaries count bytes, blocks, headings and
  definitions. No absolute position is stored anywhere.
- `reparse` is rewritten around cursors: seek the window's ends, parse
  it, `slice` + new items + `suffix`. `apply` and every shift disappear.
- Readers use the final accessors (`crates/markdown/src/blocks.rs`):
  `block(ix)`, `blocks()`, `blocks_from(ix)`, `last_block()`,
  `block_count()`, `block_ix_at(offset)`, `headings()`, each giving a
  `BlockRef` (block + index + absolute range), and `marks_in(range)`
  (marks by value, absolute ranges).

No compatibility layer: nothing rebuilds a `Vec<Block>`, the old storage
and its shifting code are deleted. Two commits, both final code: (1)
readers move to the accessors, still over the `Vec` (behaviour
unchanged, easy to review) [x]; (2) the storage under the accessors
becomes the tree [x]. Outside `parse.rs`, `incremental.rs` and
`blocks.rs`, nothing can read the storage (`Parsed::blocks` and
`Block::range` are crate-private). The incremental tests stay: "a re-parse gives the same result as
a full parse" is the specification of any incremental parser, whatever
the storage; they are adapted to compare through the accessors.

**Done (2026-12-18).** Differences from the plan: an item is a block
plus the text **after** it (item 0: the text before the first block), so
a re-parse window, which starts and ends at a block's start, starts and
ends on item boundaries. Item data sits behind an `Arc` (slicing clones
the items beside each cut: without it, typing in a 100 KB table cost
3 ms). Marks are stored as `u32` offsets in their item (12 B, not 24).
The parser no longer emits a list item's marker block after a rule or
table that is the item's first content (blocks were out of order; the
`Vec` tolerated it, the tree cannot).

8.5 MB file, 313k blocks, `mdi_markdown` at opt-level 2 without debug
assertions (like a release build), public API only:

| | `Vec` | Sum tree |
|---|---|---|
| Key typed at 1 / 50 / 90 % | 6.4 / 3.0 / 0.47 ms | 0.02 ms anywhere |
| Clone of the parse | 81 ms | 0 |
| Full parse (open) | 197 ms | 294 ms |
| Memory after parse (RSS) | 120 MB | 149 MB |
| All 58k headings | 5 ms | 12-15 ms |
| `block(ix)` for 60 Preview rows | 0.001 ms | 0.01 ms |
| `marks_in`, 60 lines | 0.011 ms | 0.028 ms |

Dev build (our crates at opt-level 0): 0.1 ms per key instead of 1-10 ms.
Costs: a walk over the whole document pays ~60 ns per item (cursor
step), and the parse one allocation per block (open time, memory). The
parallel parse below and fix 7 win them back.

**Parallel first parse [x]** (`crates/markdown/src/parallel.rs`). Texts
over 512 KB are cut into one chunk per core (at least 256 KB) at lines
that start a top-level block whatever precedes them (a letter or `#`
after a blank line), parsed with `rayon`, and their items joined (no
shifting: positions are relative). A cut inside an unclosed code fence
or HTML block is found (a block runs to the chunk's end) and both chunks
are parsed again as one; a chunk that used a label defined in another is
parsed again knowing it; a label defined in two chunks falls back to one
core. Tests compare with the one-core parse for every chunk size.

8.5 MB, 6 cores / 12 threads: 294 -> ~90 ms (opt-level 2), 1046 ->
~220 ms (dev build), both faster than the old `Vec` (197 / 876 ms). The
chunk parse scales ~3x, not 12x (allocation-heavy work, hyperthreads); 4
chunks per thread gained 5 ms for 12 MB more, not kept. Memory after
parse: 149 -> 161 MB (per-thread allocator pools keep freed memory).

#### Files over 4 GB, and what git does

With fix A, a markdown file over 4 GB would overflow `u32` offsets. In
practice the parser only runs for markdown files: a 5 GB log is a `.log`
or `.txt`, never parsed, so the limit does not apply to it. The real
limit for such files is elsewhere: the editor reads the whole file into a
rope in memory, and a markdown parse needs ~3x the file size in RAM.

Git does not make big files fast either; it switches features off above
a threshold. `core.bigFileThreshold` (512 MiB by default): bigger files
are stored without delta compression and treated as binary by `git diff`.
Git LFS keeps them out of the repository altogether. VS Code does the same
("large file optimizations": no tokenizing, folding... above ~20 MB).
The lesson for us: above a size (to be measured, maybe 50-100 MB), open
markdown as plain text (no Preview parse, colors, lint or outline), and
say so in the status bar. Opening multi-GB logs fast would need a
different, paged read-only viewer that never loads the whole file: a
separate feature, not a parser change.

### 5. Outline: rebuild only when a heading changed [ ]

The heading list is rebuilt 300 ms after typing. `headings()` skips the
parts of the tree without headings, so it costs per heading, not per
block (12-15 ms for the 58k headings of the 8.5 MB test file). **Fix:** skip it when the reparse's old and new blocks hold no
heading (the click already maps stale offsets to the current heading).
**Pros:** O(window) per pause. **Cons:** one more condition.

### 4. Lint: less work on big files [x]

The whole file is linted 400 ms after each pause (464 ms CPU on 8.5 MB,
off the UI thread) with its own pulldown-cmark pass. Options: lint big
files (over ~1 MB) only on save or after a longer pause (simple); lint
only the changed lines for the line rules (MD009, MD010, MD012...)
(complex, the structural rules still need the whole text). Decide with
plan step 3 (Fix all off the UI thread).

Done (2026-12-19), the simple option: over 1 MB, lint after a 2 s pause
instead of 400 ms. Fix all no longer lints on the UI thread: it uses the
current diagnostics, or lints in the background first. The underlines no
longer blink while typing (the last run's move with each edit), so the
longer pause is barely visible. Only up to 1000 problems
(`FOLLOW_MAX`): re-adding them to the editor costs ~9 us each on the UI
thread (dev), so with 39k problems moving them cost 340 ms per key;
above the cap they are hidden until the next run, as before.

Fixed 2026-12-19 by core-redesign stage 1 (the editor only holds the
problems near the viewport; showing 123k costs ~4 ms). Before: showing a run's results cost ~330 ms on the UI
thread (dev, 39k problems): ~150 ms ours (building the editor's
diagnostics: positions, message and code strings), ~180 ms the editor's
`DiagnosticSet::push` (offset -> position -> offset and one tree insert
each). Ideas: build them in the background job (it has the rope); add
them in chunks across frames; or show only the problems near the
viewport.

**Later, only if a release build shows a need** (measure lint on 8.5 MB
in release first): lint per block over the shared parse
(`SharedParse`), not per line. Results cached per block; an edit
re-lints its blocks and their neighbours. One path for line and
structural rules alike (lines only would split the rules in two and
still lint the whole file for MD022, lists...), no second pulldown-cmark
pass, and the "which blocks did this edit touch" work is shared with P3.
Cost: the rules read our block model instead of pulldown-cmark events
(keep `mdi_markdown` portable). The whole-text `lint(text, config)` stays
as the interface, for rumdl. Do it together with P3.

### 7. Smaller blocks [ ]

`Block` is 144 B; 274k of 313k blocks have no spans and no links, yet
carry two empty `Vec`s (48 B). `BlockKind` is 48 B because of `Table`
(15k tables out of 313k blocks). Boxing `Table` and the code language,
and `Box<[T]>` for spans/links, would save ~15 MB on 8.5 MB. Also shrinks
each tree item (one allocation per block since fix 1).

### Not planned

- Computing marks per frame instead of storing them: a mark's meaning
  depends on context (lists, link definitions); risky.
- Building the editor off the UI thread (P6): it is a GPUI entity; small
  next to the rest. The slow first switch to Source is the editor's first
  soft-wrap layout of every line, not its construction
  ([status.md](status.md#known-problems)).
- Most of the remaining idle memory is probably the editor (soft wrap and
  layout caches), not our code: measure before acting.
