# Core redesign: parsing, rendering, lint, fixes

The plan for the core, in priority order: markdown parsing, rendering,
linting, fixing. Decided 2026-12-19. Rules for the code it produces:
[architecture.md](architecture.md#principles) and
[fast-code.md](fast-code.md).

It is done in stages **behind the current `Parsed` API**, so the app
(`main_area`, panels) does not change while the core does. Each stage has
a benchmark before and after ([performance.md](performance.md#how-to-measure)),
and replaces code rather than adding next to it.

## Kept

One parse per document (`SharedParse`), re-parsed in a window around each
edit; a sum tree with offsets relative to each item, so an edit does not
shift what follows; the virtualized Preview (lays out only what is
shown); one rope shared by every view; the portable crates
([portability.md](portability.md)).

## Stage 0: measure in release

Every figure so far is from dev builds. Profile, in a release build on
the 8.5 MB file: open (full parse), one key (re-parse), a Preview frame,
a lint run. Also compare `lto = "fat"` with the current `"thin"`
([crates-and-performance.md](learn/crates-and-performance.md)). The
results decide how far stages 3-4 go: if a full parse is
already well under 100 ms, lazy inlines may not pay for their code.

Done 2026-12-19 for the core ([performance.md](performance.md#stage-0-release-figures-2026-12-19)):
in release a full parse takes 13 ms on a real 8.5 MB book and
165-200 ms on a worst-case file of 329k short blocks, off the UI thread;
a re-parse per key is under 0.1 ms; lint 30-145 ms in the background.
So stage 4 (lazy inlines, own scanner) does not pay now: only the
worst case is over 100 ms, and only when a file opens. Stages 2-3 stay
for memory and lint. `lto = "fat"` gained nothing. The slow part is the
Source editor's first layout (status.md), measured on the real switch.

## Stage 1: our own diagnostics store

The editor's `DiagnosticSet` is the bottleneck (330 ms to show 39k
problems, ~9 us each; [performance.md](performance.md) fix 4). Keep
diagnostics in our own sum tree (byte ranges, moved by edits for free),
and give the editor only those near the viewport, again on scroll.
Removes `FOLLOW_MAX` and the freeze when results arrive.

Done 2026-12-19 (`main_area/src/problems.rs`, `lint.rs`): a sum tree
whose items hold their start relative to the previous one, so an edit
rewrites only the problems it touched and the first one after them
(O(log n)); a test checks it against a plain list over 300 edits. The
editor gets the problems of the rows on
screen plus twice their count on each side; a zero-size canvas after the
editor checks its rows in each frame and refills when they leave that
range. Showing a run: ~4 ms for 123k problems (was ~330 ms for 39k).

## Stage 2: flat chunked storage

Today one sum tree item per block, each with its own allocation. Target:
items of ~128 blocks stored as flat arrays (ranges as `u32`, kinds as
`u8`, depths...), inline marks in one buffer per chunk. Less memory,
fewer cache misses, fast walks over the whole document (outline, lint).
Absorbs fix 7 (smaller blocks).

## Stage 3: lint on the shared parse, in its own crate

Lint moves to `crates/lint` (`mdi_lint`, depends on `mdi_markdown` and
`mdi_text` only, portable). Rules read the shared parse (blocks + a line
index) instead of their own pulldown-cmark pass. Results cached per
block; an edit re-checks its blocks and their neighbours. Fixes are
built only when asked for (`Ctrl+.`, Fix all). Goal: every case rumdl
handles ([markdown.md](markdown.md#lint-own-rules-rumdl-when-installed)).

## Stage 4: lazy inline parsing, then our own block scanner

The expensive part of parsing is the inline content (emphasis, links,
code spans); block structure can be read line by line. Inlines are only
needed for what is shown (Preview, Source colors), headings (outline,
anchors) and a few lint rules. So:

1. Blocks parsed eagerly, inlines on demand per block, cached and
   dropped when the block changes.
2. If stage 0 still calls for it: our own block scanner, pulldown-cmark
   kept for inlines and as the reference. Only with the CommonMark spec
   examples and a fuzz test comparing with pulldown-cmark.

## Stage 5: Preview layout cache

Cache each block's laid-out text by its content hash (`xxhash-rust`,
already in the tree), so scrolling back and small edits skip re-layout.
Size it from stage 0's profile.

## Later: one view for Live and Preview

One custom text view draws the rendered markdown for both modes:
signifiers (`**`, `#`, `[]()`...) hidden unless the cursor is next to
them or the user edits them. A **lock** (shortcut + small button) makes
it read-only, to avoid accidental edits; locked, it is the Preview.
Brings editing in Preview and scroll sync for free. Costs a text editor
of our own (selection, IME, undo). Source mode keeps gpui-component's
editor. Decided with Live mode ([roadmap](roadmap.md) step 8).
