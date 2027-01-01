# Performance: how to measure, current figures, open fixes, fast code

What is still slow on big markdown files and what each open fix would
buy. Finished fixes and older figures: `docs/history/performance-fixes.md`.
Status: `[x]` done, `[ ]` open.

## How to measure

A small harness crate outside the repo, depending on `crates/markdown` by
path, timed with `Instant` (debug build, like the app's `cargo run`). It
must copy the `[profile.dev]` settings of the root `Cargo.toml`
(dependencies at `opt-level = 2`, `mdi_markdown` at 0), or pulldown-cmark
runs unoptimized and every figure doubles. Build it with
`CARGO_TARGET_DIR=<repo>/target` to reuse the compiled dependencies.
App-level CPU and memory: see [howto.md](howto.md#gotchas)
("Measuring RAM/CPU").

Test files: the step-4 `big.md` (6.5 MB, 240k blocks) and an 8.5 MB copy
grown from it; `dense.md`: a 12-column table whose cells hold bold, code
and a link (109 marks per row).

Memory of the running app: the process is `mdi`. Its RSS is mostly
shared GPU driver libraries; what the app itself uses is the private
memory (`Private_Dirty` summed from `/proc/<pid>/smaps`), close to what
system monitors show. On the dual-GPU laptop (2026-12-18, dev build,
README as `.txt`, RSS / private): every driver loaded 210 / 149 MB;
only the screen GPU's Vulkan driver and no OpenGL (what `app/src/gpu.rs`
does) **69 / 58 MB**. Our heap equals Kate's (~18 MB). `gpui-fast`
(Longbridge's engine fork, branch `exp/gpui-fast`) idles 9 MB lower, with
the same CPU, RAM and frame times on big files; not adopted.

## Where we are (2026-12-19)

Done: 6, 2, 1 (sum tree), parallel first parse, 4, 5, 7 (core redesign
stage 2, 2026-12-25), 9 (zoom in Source, gpui-kit 1.2, 2026-12-28).

P3 measured 2026-12-19 (dev build, 8.5 MB, headless window: `window.input`
of one character, median of 30, rendering not included): **~4.1 ms per
key, the same at the top and at the end** (was 33-50 ms near the top).
The parser's part is ~0.1 ms; the rest is the editor itself. Bench: a
throwaway `#[ignore]` UI test that opens the file, parks, then times
`window.input` after `ctrl-home` / `ctrl-end`.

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
| Lint, whole file (background), rules of then | 93 / 30 ms | 588 / 145 ms |

2026-12-31, a 9.0 MB book: parse 25 / 11 ms, one key 0.1 ms (dev), lint
**126 / 24 ms** (was 340 / 42: 53 rules, several reading every line or byte
for characters few lines have; now `memchr`, "In use" below). Our own docs
repeated to 8.3 MB: lint 326 / 54 ms (was 623 / 77). What is left in dev is
mostly MD013 on the book (47 ms, 35k long lines).

123k lint problems (book with trailing spaces): lint 154 / 56 ms.
MD034/MD051 (2026-12-25, release, 5 MB of dense markdown, a URL every
fourth line, 59k headings): 41 ms each (MD009: 18 ms). Both walk the
parse's marks once (912k marks: 3 ms); asking for each line's marks
instead cost ~10 us a line.
`lto = "fat"` vs `"thin"`: no difference beyond run-to-run noise; fat since
2026-12-31, for the size ([binary-size.md](binary-size.md)).

App, release, the book opened (Visual): 0.3 s CPU in total, two frames
(15 ms at most), peak RSS 142 MB.

File I/O (2026-12-19, dev build, 8.5 MB, warm cache, ext4 on the NVMe):
read + decode (`LoadedFile::read`) ~9 ms; save (`SaveJob::write`:
encode, write, flush, rename) ~19 ms, over one frame. Both run off
the UI thread since 2026-12-28.

## Lint against other linters

2026-12-26, release, all 53 of markdownlint's rules, our own docs repeated to
each size (medians):

| File | Ours: parse + lint | rumdl 0.4.4 | markdownlint 0.42 |
|---|---|---|---|
| 19 KB | 0.13 + 0.12 ms | 9 ms | 21 ms |
| 1 MB | 3.7 + 8.3 ms | 112 ms | 1.3 s |
| 8 MB | 17 + 71 ms | 0.93 s | 21 s |

rumdl's times include starting the program, reading the file and writing
JSON (no cache); markdownlint's are the library alone, in Node. With 37 rules
our lint took 48 ms on 8 MB. Measured before the `memchr` searches of
2026-12-31 (a third to half less since).

## Known slow spots on big files

- **Open and mode switch** (8.5 MB `.md`): no freeze since gpui-kit 1.1
  (the pause came from the Source wrap, below). The text is parsed once
  per document, off the UI thread; typing costs ~4 ms per key anywhere.
- **Source wrap runs in the background** (gpui-kit 1.1, our #4920): the
  rows near the screen wrap at once, the rest under a per-frame budget,
  so neither the first switch to Source nor a resize freezes. Until it
  finishes, rows off screen are estimates (scrollbar not exact). 9 MB
  book (`Super Supportive.md`, 123k lines, release, gpui-kit 1.2,
  2026-12-31): **~19 s** at ~15 % of a core as `.md`, ~9 s at ~35 % as
  `.txt` (was ~103 s with 1.1). Plain ASCII is faster still: ~1 s for
  9 MB of made-up prose, ~6 s with curly quotes.
  Memory: fix 8. The old freeze and 1.8 GB peak:
  `history/performance-fixes.md`.

## Open fixes

**Many headings, Visual** [ ]: each key lists all sections again
(`markdown_view/src/lib.rs`, `catch_up`). 8.5 MB with 22k headings: 18 ms a key
in dev, 3.3 if the folds were kept when no heading changed (~20 lines); a book
with 319 headings: 0.3 ms. Left: no real file needs it.


Many images (2026-12-26, dev, 1.4 MB file, 256 images, scrolled through):
156 MB private, was 370 MB before `M_MMAP_THRESHOLD` was fixed at startup
(`app/src/memory.rs`: glibc kept freed decode buffers). On an integrated GPU
its buffers come on top, in system memory: ~105 MB idle, 140-240 MB while
scrolling images.

### 8. Big-file memory: what holds it [x]

Measured 2027-01-01, 9 MB book (61k blocks, 123k lines). Real app, release,
private memory: README 16 MB, the book as `.txt` (Source) 47 MB, as `.md`
(Visual) 69 MB, of which 19 MB freed but kept by glibc. The trim after peaks
(`app/src/memory.rs`) missed a file opened at the start: its first look came
once the peak had passed. It now looks at the start too: the book in Visual
80 -> 64 MB (dev build). Nothing leaks: back from Source, memory is as it was
there (59 MB live).

In use for the book (a counting allocator in a throwaway UI test; the other
~4 MB is the empty app):

| What | MB | Whose |
|---|---|---|
| The text (rope) | 10 | editor |
| Visual's text and styles (`Inlines`) | 10 | `mdi_markdown` |
| The blocks, 112 bytes each | 7 | `mdi_markdown` |
| Row heights of Visual's list | 4.5 | GPUI |
| Once Source was shown: wrapped rows, ~120 bytes a line | 15 | gpui-kit |
| Source's other wrap data | ~2 | gpui-kit |

What could still shrink, none worth it now: the wrapped rows (smaller
summaries, upstream, perhaps 5 MB); dropping them on leaving Source would
mean wrapping again for ~19 s. UI tests use a fake font: the real
app's Source may hold a few MB more of measured widths (4 MB of text at most).

To measure again: run the app in `gamescope --backend headless` with
throwaway `XDG_*` folders and no `DISPLAY`/`WAYLAND_DISPLAY`; a preloaded
library calling `mallinfo2` tells memory in use from memory kept.

### Not planned

- Computing marks per frame instead of storing them: a mark's meaning
  depends on context (lists, link definitions); risky.
- Building the editor off the UI thread (P6): it is a GPUI entity; small
  next to the rest. The slow first switch to Source is the editor's first
  soft-wrap layout of every line, not its construction
  ([status.md](status.md#known-problems)).

## Fast code and its readable alternative

In the core crates (`mdi_text`, `mdi_markdown`, lint, the view) speed
and memory win over readability when we can't have both
([architecture.md](architecture.md#principles)). Each trick used is
listed here with the plain version it replaces, so a reader can see what
the code means, and a test can compare the two.

Rules for a trick:

- A comment at the code says why it is fast, and points here.
- It stays behind a small, clear API; callers never see it.
- A test compares it with the plain version (or a full re-run) on many
  inputs.
- It has a measurement in this file; no trick
  without a number.

Entry format: **where** - what it does / plain version / why faster /
the test.

### In use

**Panels keep their last frame** (`core/src/dock.rs`, `.cached`) - GPUI draws
the panel again only once it, or what it reads, changed. / Plain:
`.child(panel)`. / Every frame (a key, the cursor's blink) drew the file tree
and the outline again: 4.5 -> 1.3 ms a frame in Source, 5.0 -> 1.7 in Visual (dev,
headless, 9 MB book, 2027-01-01). / `a_panel_kept_from_the_last_frame_follows`.

**Plain words first** (`spell/src/text.rs` `plain`) - a word of small ASCII
letters skips the tests for addresses, hyphens, accents. / Plain: the rest of
`words`, which reads the others. / 9 MB book: 2.9 -> 1.2 s (dev), 178 -> 98 ms
(release). / `plain_words` compares both ways.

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

**Lint rules jump to their characters** (`lint/src/doc.rs` `lines_with`,
MD037 and MD052) - `memchr` finds the next tab, `@`, `*`... / Plain: every
line or byte, `text.contains(..)`. / SIMD, and optimized in dev builds too,
where our own loops are not (9 MB book, dev / release: MD037 127 / 10 ->
9 / 4 ms, MD034 28 / 5 -> 3 / 2 ms). / `lines_with_a_needle` compares with
the plain version; for MD037 and MD052, the rules' own tests (and 200k random
documents against the old code, once, 2026-12-31).
