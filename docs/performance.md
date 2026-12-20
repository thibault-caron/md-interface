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

Done: 6, 2, 1 (sum tree), parallel first parse, 4, 5. Next: 7 (in core
redesign stage 2).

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


File I/O (2026-12-19, dev build, 8.5 MB, warm cache, ext4 on the NVMe):
read + decode (`LoadedFile::read`) ~9 ms; save (`SaveJob::write`:
encode, write, flush, rename) ~19 ms, over one frame. Both still run on
the UI thread; moving them off is the roadmap's "Background file load and
save" step.

## Known slow spots on big files

- **Open and mode switch** (8.5 MB `.md`): a pause when the file opens
  and on each Preview <-> Source switch; smooth once in a mode. The text
  is parsed once per document; typing costs ~4 ms per key anywhere.
- **The Source editor re-wraps the whole text on the UI thread**
  (gpui-base `TextWrapper::set_wrap_width`): 13.6 s on the first switch
  to Source (release, 8.5 MB), ~4.2 s on each wrap width change (window
  resize; lint pop-ups, fixed upstream, unreleased). The cost is text
  shaping per break probe, so it gets spread over frames. Fixed on
  gpui-kit `main` by our #4920 (merged 2026-12-20), not released yet:
  no freeze, the wrap runs under a per-frame budget (9 MB book, 123k
  lines: ~103 s at ~20 % of a core). Details:
  [gpui-kit-upstream.md](gpui-kit-upstream.md).
- **Peak memory 1.8 GB in Source came from the old wrap.** Release,
  9 MB book (`Super Supportive.md`), private memory, 2026-12-20: on
  gpui-kit 1.0, 107 MB in Preview, 1,748 MB after the first switch to
  Source (all of it during the ~17 s freeze, never freed), 1,850 MB
  after two resizes. On gpui-kit `main` (#4920): 108 MB in Preview,
  147 MB in Source, flat through the whole wrap. Goes away when we
  upgrade to the next release. What is left: fix 8 below.

## Open fixes

### 7. Smaller blocks [ ]

`Block` is 144 B; 274k of 313k blocks have no spans and no links, yet
carry two empty `Vec`s (48 B). `BlockKind` is 48 B because of `Table`
(15k tables out of 313k blocks). Boxing `Table` and the code language,
and `Box<[T]>` for spans/links, would save ~15 MB on 8.5 MB. Also shrinks
each tree item (one allocation per block since fix 1).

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

