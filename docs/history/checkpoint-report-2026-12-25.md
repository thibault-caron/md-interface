# Checkpoint report: 2026-12-25

Review at 12,593 lines of Rust, after core redesign stage 2 (chunked parse
storage, smaller blocks) and gpui-kit 1.1. Done as in
[code-review.md](../code-review.md) with four agents: structure & rules,
less code, speed (measured), correctness. Findings were checked against
the code before being written here.

Status of each item: `[x]` fixed, `[ ]` open. Findings not in the plan
are open: pick them up when touching that code.

## Plan

1. [x] Correctness (C1, C2), with tests.
2. [x] Docs and tests drifting from the code (D1-D7).
3. [x] Less code before stage 3 (L2, L5, L8, L9 in part).
4. [ ] Stage 3 takes S3 (lint on the shared parse, fixes built on demand).
5. [x] Outline and anchors off the UI thread or incremental (S1, S2).

## Correctness

- **C1** [x] `block_ix_from` returned the block after an empty one (`- `
  before a code block) that ended a chunk at its last byte. Fixed where
  chunks are cut: `Flat::into_chunks` never ends a chunk on such a block.
  Test: a second text in `readers_match_a_plain_scan`.
- **C2** [x] Re-parse kept a stale block after the window when the blank
  line before it was typed by the edit (`"[r]: u\n- "`, insert `\n` at 6:
  `- ` stayed a paragraph). Older than stage 2. Fix: the blank line must
  start after the edit (`p > new_end`). Test:
  `blank_line_made_by_the_edit_is_not_a_safe_end`; also a chained
  re-parse test (each edit splices a spliced tree).
- **C3** [ ] `write_atomic` (`core/src/document.rs`): a file that does not
  exist yet would be saved with mode 0600. No caller today; fix with
  save-as / new file.
- **C4** [ ] Missing tests: `Transaction::shifted`/`compose` with a
  selection before the span, `TransactionExt::apply`, `Document::note_edits`
  with several edits.

## Docs (all fixed)

D1 `portability.md` hand check grepped `gpui` (now matches
`gpui_sum_tree`); D2 panel `cfg` also in `ui_tests.rs` (AGENTS.md,
architecture.md); D3 `mdi_markdown_view` portability test allowed
`mdi_text`; D4 alias keys missing from features.md; D5 `serde_json` in
`shared` is tests only; D6 main_area layout comment; D7 parser.md called
the flat model a tree. Also the `SharedParse` comment that a kept
`Rc<Parsed>` makes the next re-parse copy every block (cloning is one
`Arc`: 0.02 us).

## Less code

- **L2** [x] `Window` holds a `Flat` (was a copy of its fields);
  "a block reaches the end" is one method, `Flat::open_at_end`.
- **L5** [x] `SharedParse`'s whole-parse bookkeeping in one
  `State::replace`.
- **L6** [ ] (from 2026-12-18) file tree and outline panels share their
  row and list rendering: `shared::ui` helpers, ~30 lines.
- **L8** [x] `MainArea::tab_of(&editor)` (was 4 copies).
- **L9** [x] in part: `is_heading` once, `ItemMark` -> `ChunkMark`.
  Left: `"HelpPalette > Input"` hardcoded in `keymap.rs` (needs a const
  concat).
- [ ] `TransactionExt` (mdi_core) has one user crate; `LoadedFile`,
  `SaveJob` unused until background load/save; `PartialEq for Parsed`
  only used by tests (kept: public, reusable crate).

## Speed and memory (measured, release / dev)

| Measure | book.md 8.5 MB | dense.md 6.5 MB (240k blocks, 45k headings) |
|---|---|---|
| Full parse | 4.5 / 7.4 ms | 67 / 161 ms |
| One-key re-parse | 16 / 97 us | 29 / 119 us |
| Outline list (`heading_ids` + `plain`) | 0.01 / 0.15 ms | 13 / 95 ms |
| `find_anchor` (last heading) | 0.01 / 0.11 ms | 10 / 68 ms |
| Lint whole file | 17 / 37 ms | 98 / 449 ms, 30k problems |
| Lint results kept | 0 | 7.0 MB (~233 B per problem) |

- **S1** [x] Outline list rebuilt in full on the UI thread on open and
  after a key touching a heading (95 ms dev on dense, ~5 allocations per
  heading, then the panel diffs and rebuilds rows). Build it in the
  background (cloning `Parsed` is free), or patch only the spliced
  headings. Done: built in the background; the compare with the old list
  and the panel's row rebuild stay on the UI thread (not measured).
- **S2** [x] `find_anchor` slugs every heading on each `#anchor` click
  (68 ms dev on dense). Compare slugs without allocating, or reuse the
  outline's ids. Done: slugs compared as produced, only the anchor's two
  possible slugs counted; test against `heading_ids`. Dense (15k headings
  with the same name) 10 -> 6 ms release, 68 -> 47 ms dev; the book's 54
  headings 0.1 ms.
- **S3** [ ] Lint keeps every fix and message (7 MB for 30k problems),
  copies the rope to a string and re-parses each run: stage 3.
- **S4** [ ] Lint diagnostics re-pushed to the editor on every key
  (~2 ms per key estimated at one problem per line). Keep the editor's
  diagnostics built and shift them.
- Parse heap still ~9x the file on dense (58 MB): the stage 2 "not done"
  list is the lever. Per frame and per key otherwise OK.
