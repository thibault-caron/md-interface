# Performance: how to measure, current figures, open fixes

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
stage 2, 2026-12-25).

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
MD034/MD051 (2026-12-25, release, 5 MB of dense markdown, a URL every
fourth line, 59k headings): 41 ms each (MD009: 18 ms). Both walk the
parse's marks once (912k marks: 3 ms); asking for each line's marks
instead cost ~10 us a line.
`lto = "fat"` vs `"thin"`: no difference beyond run-to-run noise; kept
thin. Release build of the app: 3.5 min, binary 41 MB.

App, release, the book opened (Preview): 0.3 s CPU in total, two frames
(15 ms at most), peak RSS 142 MB.


File I/O (2026-12-19, dev build, 8.5 MB, warm cache, ext4 on the NVMe):
read + decode (`LoadedFile::read`) ~9 ms; save (`SaveJob::write`:
encode, write, flush, rename) ~19 ms, over one frame. Both still run on
the UI thread; moving them off is the roadmap's "Background file load and
save" step.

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
our lint took 48 ms on 8 MB. The slowest rule is MD037 (~14 ms: it
reads every byte for `*` and `_`), then MD034 (~5 ms).

## Known slow spots on big files

- **Open and mode switch** (8.5 MB `.md`): no freeze since gpui-kit 1.1
  (the pause came from the Source wrap, below). The text is parsed once
  per document, off the UI thread; typing costs ~4 ms per key anywhere.
- **Source wrap runs in the background** (gpui-kit 1.1, our #4920): the
  rows near the screen wrap at once, the rest under a per-frame budget,
  so neither the first switch to Source nor a resize freezes. Until it
  finishes, rows off screen are estimates (scrollbar not exact). 9 MB
  book (`Super Supportive.md`, 123k lines, release): ~103 s at ~20 % of
  a core. Private memory: 108 MB in Preview, 147 MB in Source, flat
  through the wrap (fix 8). The old freeze and 1.8 GB peak:
  `history/performance-fixes.md`.

## Open fixes

Many images (2026-12-26, dev, 1.4 MB file, 256 images, scrolled through):
156 MB private, was 370 MB before `M_MMAP_THRESHOLD` was fixed at startup
(`app/src/memory.rs`: glibc kept freed decode buffers). On an integrated GPU
its buffers come on top, in system memory: ~105 MB idle, 140-240 MB while
scrolling images.

### 9. A font size change in Source re-wraps every line at once [ ]

2026-12-26, dev, 1.4 MB file (14,880 lines, 245k words), invisible window:
each `Ctrl+=` / `Ctrl+-` in Source freezes ~3.2 s (Preview: 3-7 ms).
gpui-kit's `TextWrapper::set_font` wraps the whole text in the frame; our
#4920 made only width changes gradual
([gpui-kit-upstream.md](gpui-kit-upstream.md)). No way round it from the
app: turning soft wrap off and on wraps at once too.

Fixed upstream by our #5230 (merged 2026-12-27), after 1.1.0. Tried here
with a local patch: 14-20 ms per zoom step, no memory peak. To do: upgrade
to the first gpui-kit release that has it, measure again, tick this.

It also shapes everything in one frame: +300 MB of small blocks, freed
right after but kept by glibc. Now given back by `malloc_trim` once memory
has grown by 32 MB and settled, looked at every 5 s
(`app/src/memory.rs`): private memory 58 -> 360 -> 60-108 MB. mimalloc
gives it back by itself but starts at 194 MB instead of 51: not adopted.

### 8. Big-file memory: baseline and the Source uptick [ ]

Small files idle at 58 MB private (README, dev build); the 9 MB book
sits at 108 MB in Preview and 147 MB in Source (release, gpui-kit
`main`). To find: what the extra ~50 MB in Preview holds (parse model,
Preview layout), and what the +39 MB on switching to Source holds
(rope, wrap row tree, line layouts, highlight spans, our lint store).
Likely needs reading gpui-kit's editor (`crates/base/src/input/`) for
caches that could be dropped or shrunk; any fix there goes upstream
([gpui-kit-upstream.md](gpui-kit-upstream.md)).

### Not planned

- Computing marks per frame instead of storing them: a mark's meaning
  depends on context (lists, link definitions); risky.
- Building the editor off the UI thread (P6): it is a GPUI entity; small
  next to the rest. The slow first switch to Source is the editor's first
  soft-wrap layout of every line, not its construction
  ([status.md](status.md#known-problems)).
- Most of the remaining idle memory is probably the editor (soft wrap and
  layout caches), not our code: measure before acting.

