# Core redesign: parsing, rendering, lint, fixes

History, moved here on 2026-12-31: stages 0 to 3 are done, the rest is on hold
([roadmap.md](../roadmap.md#on-hold)).

The plan for the core, in priority order: markdown parsing, rendering,
linting, fixing. Decided 2026-12-19. Rules for the code it produces:
[architecture.md](../architecture.md#principles) and
[fast-code.md](../performance.md#fast-code-and-its-readable-alternative).

It is done in stages **behind the current `Parsed` API**, so the app
(`main_area`, panels) does not change while the core does. Each stage has
a benchmark before and after ([performance.md](../performance.md#how-to-measure)),
and replaces code rather than adding next to it.

## Kept

One parse per document (`SharedParse`), re-parsed in a window around each
edit; a sum tree with offsets relative to each item, so an edit does not
shift what follows; the virtualized view (lays out only what is
shown); one rope shared by every view; the portable crates
([portability.md](../portability.md)).

## Stage 0: measure in release

Every figure so far is from dev builds. Profile, in a release build on
the 8.5 MB file: open (full parse), one key (re-parse), a Visual frame,
a lint run. Also compare `lto = "fat"` with the current `"thin"`
(`docs/learn/crates-and-performance.md`). The
results decide how far stages 3-4 go: if a full parse is
already well under 100 ms, lazy inlines may not pay for their code.

Done 2026-12-19 for the core ([performance.md](../performance.md#stage-0-release-figures-2026-12-19)):
in release a full parse takes 13 ms on a real 8.5 MB book and
165-200 ms on a worst-case file of 329k short blocks, off the UI thread;
a re-parse per key is under 0.1 ms; lint 30-145 ms in the background.
So stage 4 (lazy inlines, own scanner) does not pay now: only the
worst case is over 100 ms, and only when a file opens. Stages 2-3 stay
for memory and lint. `lto = "fat"` gained nothing. The slow part was the
Source editor's first layout, fixed upstream in gpui-kit 1.1 (#4920).

## Stage 1: our own diagnostics store

The editor's `DiagnosticSet` is the bottleneck (330 ms to show 39k
problems, ~9 us each; [performance.md](../performance.md) fix 4). Keep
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

Done 2026-12-25 (`blocks.rs`, `model.rs`): the tree holds chunks of up to
32 blocks; each chunk has one array of blocks (ranges `u32`, relative to
the chunk), one of marks, one of link definitions. An edit rebuilds the
one or two chunks it touches (their kept blocks + the window, cut again).
Fix 7 with it: `Table` and the code language boxed, inline text an
`Arc<str>` (the view shows it without copying), spans and links in
boxed slices. 6.5 MB / 240k blocks, release, before -> after: heap
98 -> 58 MB, walk over every block 2.9 -> 0.34 ms, full parse 75 -> 65 ms,
a key ~20 us (unchanged; 128-block chunks cost 30 us). Not done, as
`BlockRef` hands out `&Block`: kinds and depths in separate arrays,
inline text in one buffer per chunk, `u32` span ranges. Tests run with
3-block chunks, so every test crosses chunk boundaries.

## Stage 3: lint on the shared parse, in its own crate

**Done 2026-12-25** (steps 1-2; step 3, a per-block cache, on hold).
More rules continue in [commands-and-lint.md](../commands-and-lint.md).

Lint moves to `crates/lint` (`mdi_lint`, depends on `mdi_markdown` and
`mdi_text` only, portable). Rules read the shared parse (blocks + a line
index) instead of their own pulldown-cmark pass. Results cached per
block; an edit re-checks its blocks and their neighbours. Fixes are
built only when asked for (`Ctrl+.`, Fix all). Goal: every case rumdl
handles ([commands-and-lint.md](../commands-and-lint.md#lint-our-own-rules)).

Step 1 done 2026-12-25: `crates/lint`, rules on the shared parse (the
parse gained `Parsed::lists` and `CodeBlock::fenced`; a one-off test
compared the old and new scans field by field on the docs, the samples,
both big files and edge cases: identical). Lint run, 6.5 MB / 240k
blocks: 119 -> 37 ms release, 509 -> 324 ms dev.

Step 2 done 2026-12-25: a `Diagnostic` keeps a one-edit fix descriptor
and its message's numbers; `fix()` and `message()` build them when asked.
30k problems: 7.0 -> 2.9 MB held; `fix_all` linear (0.9 ms release). The
run time did not move (315 ms dev): it is the rules' passes over every
line.

Profiled per rule (dev, 6.5 MB, 495k lines): the scan 50 ms, each
per-line rule (MD009, MD010, MD012, MD018) 40-50 ms, as `Doc::line`
searched for each line's end again. Line ranges now come from the next
line's start: 308 -> 230 ms dev; 24 ms release (book: 5 ms), off the UI
thread after a 2 s pause.

Step 3 (results cached per block) **on hold** (decided 2026-12-25): it
would save ~20 ms of background CPU per pause in release, for a lot of
code (how far each rule must look around an edit, moving kept results
and their fixes with edits, merging). Revisit if a rule gets expensive
or files reach ~50 MB.

## Stage 4: lazy inline parsing, then our own block scanner

The expensive part of parsing is the inline content (emphasis, links,
code spans); block structure can be read line by line. Inlines are only
needed for what is shown (Visual, Source colors), headings (outline,
anchors) and a few lint rules. So:

1. Blocks parsed eagerly, inlines on demand per block, cached and
   dropped when the block changes.
2. If stage 0 still calls for it: our own block scanner, pulldown-cmark
   kept for inlines and as the reference. Only with the CommonMark spec
   examples and a fuzz test comparing with pulldown-cmark.

## Stage 5: layout cache of the view

Cache each block's laid-out text by its content hash (`xxhash-rust`,
already in the tree), so scrolling back and small edits skip re-layout.
Size it from stage 0's profile.

## One view for Live and Preview (done)

Built with roadmap step 8; since 2026-12-29 also one mode, **Visual**, with
the lock. As planned:

One custom text view draws the rendered markdown for both modes:
signifiers (`**`, `#`, `[]()`...) hidden unless the cursor is next to
them or the user edits them. A **lock** (shortcut + small button) makes
it read-only, to avoid accidental edits; locked, it is the Preview.
Brings editing in Preview and scroll sync for free. Costs a text editor
of our own (selection, IME, undo). Source mode keeps gpui-component's
editor. Decided with Live mode ([roadmap](roadmap-done.md) step 8).
