# Checkpoint report: 2026-12-26

Review at 16,218 lines of Rust (`049311b..03dd8ac`: `mdi_lint`, rule
options, images, footnotes, problem count). Done as in
[code-review.md](../code-review.md) with four agents: structure & docs,
less code, speed (measured), correctness (fuzzed).

Status: `[x]` fixed, `[ ]` open. **(v)** = reproduced again or read in the
code after the agent's report; the others are as reported.

## Plan

1. [x] Crashes: C1, C2, C7, C10.
2. [x] Fixes that damage text: C3, C4, C5, C6, with S2 (same code as C3-C4).
3. [x] Parser: C8 with S1 (both in the re-parse window), C9.
4. [x] Docs, names, less code: D1-D6, L1-L4.
5. [x] Image memory: S3.

## Correctness

- **C1** [x] (v) Any edit crashes the app when byte 64 of the text is
  inside a multibyte character: `front_matter::opens` slices `0..64`, at
  each re-parse. Older than this diff. Fix: end on a char boundary.
- **C2** [x] (v) A footnote starting with a list or table, or an item
  starting with a footnote (`[^1]: - item`, `- [^1]:`), gives blocks out of
  order; `into_chunks` (`blocks.rs`) then panics when a chunk is cut there
  (31 paragraphs + `- [^1]:` + 29 paragraphs). Fix: push the pending label
  or marker before the nested block.
- **C3** [x] (v) MD034 wraps an email again at each run when it is not a valid
  autolink: `a@b_c.org` -> `<a@b_c.org>` -> `<<a@b_c.org>>`.
- **C4** [x] (v) MD034's URL runs past `|`: `| 1 | http://a.com|` ->
  `| 1 | <http://a.com|>`, the cell is broken. Also past CJK
  punctuation, and it keeps the backslash of `\_`.
- **C5** [x] (v) MD010's fix flattens lists indented with tabs
  (`- a\n\t- b` -> `- a\n - b`): depth 2 becomes 1. Same as markdownlint,
  but silent with fix on save. Fix: no fix for leading tabs, or expand
  them to the tab stop.
- **C6** [x] (v) `Ctrl+Alt+F` in the blank lines after a code block, front
  matter, table, rule or HTML writes the reference on the closing line
  (`` ```[^1] ``: the fence no longer closes). Fix: a new paragraph unless the
  last block is text.
- **C7** [x] (v) `[^18446744073709551615]` overflows `next_number` (panics
  in dev builds).
- **C8** [x] (v) Re-parse and parallel parse differ from a full parse when
  the definition is outside the window: `Wow![^1]`, `[^a b]`, and the title
  of `![a][r]` (`RefDef` has none).
- **C9** [x] (v) The hover pop-up shows a list that follows the note: an
  item and a note both have depth 1 (`footnote_blocks`).
- **C10** [x] (v) MD022 `lines_above` / `lines_below` have no upper limit:
  4294967296 panics (dev), 100000000 inserts 100 MB of newlines.
- **C11** [ ] (v) Fix-all may need a second run (`text\n#x`: MD018, then
  MD022), and MD022 `lines_above: 2` fights MD012's default forever.
- Lower: MD051 reports percent-encoded fragments (v, fixed); `F8` from the
  Preview skips a problem at byte 0; MD012 takes a line with only a
  no-break space as blank; `image_loaded` remeasured a stale row (fixed with S3) after an
  edit (suspected).
- Left after the fixes (30,000 fuzzed texts, all settle in 4 runs at most),
  rare: MD031 splits an item starting with a fence on its next line
  (`-\n  ~~~`); MD009 drops the space in `\ ` at a line end, making a hard
  break; MD034 in odd emphasis (`_http://_-`).
- Still open from 2026-12-25: C3 (mode 0600), C4 (missing tests).

Tests to add: the cases above, a chained re-parse fuzz built from
fragments, parallel vs sequential with footnotes and titled images,
"fixing twice changes nothing".

## Speed and memory (medians, release / dev)

Same generated files on both versions; not comparable with older reports.

| Measure | dense 6.5 MB | book 8.5 MB | footnotes 6 MB (40k notes) |
|---|---|---|---|
| Full parse, before | 38 / 92 ms | 8 / 8 ms | 43 / 139 ms |
| Full parse, now | 39 / 99 ms | 8 / 8-10 ms | 34-50 / 87 ms |
| One-key re-parse, now | ~10 / ~100 us | ~6 / ~57 us | ~9 / ~90 us; in the notes 9 / ~100 ms |
| Lint, before (10 rules) | 97 / 349 ms | 26 / 77 ms | 43 / 143 ms |
| Lint, now (17 rules) | 76 / 546 ms | 20 / 127 ms | 17 / 123 ms |
| Lint, now, the same 10 rules | 28 / 204 ms | 16 / 52 ms | 9 / 72 ms |

No regression on ordinary text.

- **S1** [x] Typing among footnote definitions re-parses the whole run of
  notes on the UI thread: `top_level` (`incremental.rs`) (v) refuses blocks
  at depth 1. Dev: 100 notes 0.3 ms, 1,000 2.2-2.7 ms, 3,000 7-9 ms (was
  ~0.05 ms). Fix: accept a note at column 0 after a blank line, and start
  one note earlier.
  Done: ~0.05 ms at any number of notes (dev; 3,000 notes were 6.7 ms,
  20,000 gave up); other texts unchanged. 645,000 fuzzed edits match a
  full parse. A label with spaces (`[^a b]`) makes the window give up.
- **S2** [x] MD034 is quadratic on one long line: a URL followed by 16 KB
  of `)` takes 418 ms / 2.4 s (background). `url_end` recounts the
  parentheses at each step (v).
- **S3** [x] Preview images are only freed all at once (v): ~8 MB per photo
  at 2x (100 photos ~810 MB, estimate). Animations are decoded in full
  before shrinking (v); no limit on decodes at once. Fix: a byte budget,
  2-3 decodes at once, a cap on animations.
- **S4** [ ] `Problems::new` runs on the UI thread: 39k problems 0.4 /
  5.9 ms. Build it in the lint job.
- Accepted: one `[^1](url)` turns the parallel parse off (rare).
- From 2026-12-25: S3 done (80 B per problem, was ~233); S4 open but
  bounded (~1 ms per key in dev for ~100 problems near the screen).

## Structure and docs

Dependency and licence rules hold.

- **D1** [x] (v) Footnote card and image title use gpui-component's
  `Tooltip`, which reads the app theme: against `portability.md` rule 6.
  Draw our own card from `PreviewStyle`, or list it in "Left to do".
- **D2** [x] (v) MD025 lacks the `single-title` alias, MD032 the `ul` tag:
  config entries using them do nothing.
- **D3** [x] (v) README's licence section omits `crates/lint`.
- **D4** [x] README stale: panels, Preview "temporary", settings, keys, layout.
- **D5** [x] `image` missing from `architecture.md` and one list of
  `portability.md`.
- **D6** [x] Stale: `parser.md` (`lint/` (v), `Flavor`/`Extensions` (v),
  `<br>`), `commands-and-lint.md` (lint's "own crate", code-action menu).

## Less code (~100 lines in all)

- **L1** [x] (v) `fix_all_lint` and `fix_and_save` (`main_area/src/lint.rs`)
  share lint-then-fix (~20 lines). They cancel differently: keep that.
- **L2** [x] `percent_decode` in `main_area/src/links.rs` and
  `markdown_view/src/images.rs` (~20): one in `mdi_markdown`; the MD051
  case needs it too.
- **L3** [x] `impl Default for Settings` equals the derive (~12).
- **L4** [x] UI tests bypass their `workspace()` helper (~12).
- Smaller (open, but rule lookup by name and L9's rest are done): chunk walks in `blocks.rs`, parallel lists in lint's `Doc`, two
  image-shrinking paths, rule lookup by name, `main_area`'s `anyhow`.
- Still open from 2026-12-25: L6 (~10-15 lines, not 30), L9's rest,
  one-user items.
