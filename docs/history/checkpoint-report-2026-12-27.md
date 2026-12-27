# Checkpoint review, 2026-12-27: Live mode, folder search

`03b3dea..99ea2e1`, 32,771 lines of Rust (+8,000): Live mode, search in
the folder, dock sizes, table rows and columns. Three reviewers (text logic,
views, the rest) and own measurements. (r): reproduced with a test by the
reviewer; (R): reproduced again in a second, release build; (s): checked
again in the source; the others only read by the reviewer. `¦`: the cursor,
or the two ends of a selection.

## Plan

One commit each, in this order:

1. The crash and the edits that damage text: E1-E10, with the tests T1.
   *(done)*
2. Speed on big tables: P1, P2, and E11. *(done)*
3. Live view: V1-V9, T2. *(done)*
4. Search: S1-S7. *(done)*
5. Less code and docs: L1-L6, D1, D2. *(done)*

## Edits in Live mode (`crates/markdown/src`)

- **E1** [x] (R) **Crash**: selecting to the end and deleting or typing,
  when a table's last row is short and ends the file with no newline
  (`a|b\n-|-\nx **y**`, cursor at byte 10). The markup is shown in the
  missing cell (`reveal.rs:140`), `delete_between` gives `8..13` and
  `10..15`, and `Transaction::compose` asserts, in release too. Skip cells
  the source does not have; merge the ranges. `- [ ] </details>\n` also
  gives overlapping block ranges.
- **E2** [x] (R) `Delete` at a soft line break eats the next line's opening
  markup: `a¦\n**bold** c` -> `abold** c` (`drawn_edit.rs:598`). After the
  line break, skip only spaces and `>`. Copying has the same fault.
- **E3** [x] (R) `Delete` before a block starting with `*it*` eats its `*`,
  read as a bullet: `x¦\n\n*it* w` -> `xit* w` (`drawn_edit.rs:648`).
  `Enter` after that `*` adds a space, same cause.
- **E4** [x] (r) Joining lines in code over a blank line drops the indent:
  the code block breaks in two (`drawn_edit.rs:606`).
- **E5** [x] (r; first case R) Underlined headings and closing `#`s:
  `Title\n===\n\n¦next` + `Backspace` -> `Title\n===next`; `Enter` after
  `Title` loses the heading; `## T ##` leaves its `##` behind.
- **E6** [x] (R) Deleting an escaped character leaves the backslash:
  `a\*¦b` -> `a\b`. Copying from it loses the escape.
- **E7** [x] (r) A selection over part of inline HTML leaves half a tag:
  `x¦ <kbd>Ctrl</kbd>¦ z` -> `x</kbd> z` (`mark_text` leaves HTML out).
- **E8** [x] (r) Deleting the first or last word of hidden bold leaves
  literal asterisks: `**foo ¦bar¦**` -> `**foo **`. `marked()` in `copy.rs`
  already handles it for copies.
- **E9** [x] (r) A selection across paragraphs deletes the unseen link
  definitions and comments between them. `Backspace` refuses to: keep them.
- **E10** [x] (r) A copy starting at the end of bold, code or a link takes
  the closing markup: `**\n\nnext` (`copy.rs:143`).
- **E11** [x] (r, found while fixing) Typing in a cell its row does not have
  (`| x |` under two columns, not the last line): the text goes to the start
  of the next line.
- Left by the fixes: a selection from an underlined heading into a paragraph
  loses the underline (a paragraph is left); one that joins two lines of
  code over a blank line still drops the indent (E4 is fixed for the keys).
- **T1** [x] Tests: soft breaks followed by each markup; underlined
  headings; random: `delete_between` ranges sorted, without overlap, markup
  shown; random: delete one drawn character, re-parse, compare the text.

## Speed

- **P1** [x] (R) `reveal_at`, at every cursor move, is quadratic in a table
  with links: 3 ms at 1,000 rows, 27 ms at 3,000, **275 ms at 10,000**. It
  reads every mark of the block before asking which touch the cursor
  (`reveal.rs:236`).
- **P2** [x] (R) `delete_between` over a table: 49 ms at 1,000 rows,
  **442 ms at 3,000**: `marks_in` scans the table for each cell.

After (release): cells and marks are looked up by row. `reveal_at` 0.01 ms at
10,000 rows; `delete_between` 8 ms at 3,000 rows, 31 ms at 10,000; over a
55 KB paragraph 1 ms (was 80). Showing markup copies the table: 2 ms at
3,000 rows, 9 ms at 10,000, only when the markup shown changes. Same fuzz
results as before on 4,500 random documents.

## Live view

- **V1** [x] (s) Composed text (input methods, dead keys: `^` + `e`): not
  drawn while composing; then the editor reports one edit of the whole file
  (gpui-base `emit_change`), so all of it is re-parsed, and by reading the
  view loses its scroll place and the lint its problems. Trim the common
  start and end before `note_edits`; follow marked text too.
- **V2** [x] (s) An old selection stays when the cursor is moved from
  elsewhere (outline or search click, mode switch): the next key replaces it,
  maybe off screen. `unselect` in `reveal` and on entering Live.
- **V3** [x] (s) `Shift`+click after markup was shown or hidden, or after an
  edit, moves the cursor and selects nothing (`markdown_view/src/lib.rs:527`).
- **V4** [x] A double click whose first click shows markup selects the wrong
  text: the text moved under the mouse.
- **V5** [x] (s) The lock: `Ctrl+S` with `fix_on_save` still changes a
  locked tab, and so does a "fix all" whose lint ends after locking.
- **V6** [x] A character typed after locking or a mode switch, before the
  next frame, is inserted.
- **V7** [x] (s) An undo waiting for the next frame can run on another tab.
- **V8** [x] `Enter` over a selection takes two undo steps.
- **V9** [x] (s) `Ctrl+A` then `Shift`+arrow starts a new selection.
- **T2** [x] UI tests for V1-V5; `live_lock` draws a frame after each key
  and never saves, so it misses V5 and V6.

Done as follows. V1: what changed is found by comparing with the text last
seen (7 ms on 8 MB in a debug build), at each key composed in Live. V5: a
locked tab is saved without fixes; the Preview still fixes on save. V7: an
undo not done before a tab or mode switch is dropped. Left: `Ctrl+Z` then
`Ctrl+S` before the next frame saves the text from before the undo (fixed since:
the save waits for it); `Enter`
over a selection only deletes it when that starts a whole parse (over 256 KB).

## Folder search

- **S1** [x] (r) A `.gitignore` above the opened folder applies even outside
  a git repository: with `*` in `~/.gitignore`, nothing is found.
- **S2** [x] (s) An open, unchanged tab whose file changed on disk: the
  result opens at the wrong place. Search the text of every open tab.
- **S3** [x] (r) Past 10,000 hits of one word, the line with all the words
  is missed, and the count is of lines with only one.
- **S4** [x] (r) `İstanbul` does not find itself.
- **S5** [x] (r) A word of only combining accents matches every file.
- **S6** [x] A result whose offset equals an old heading's goes to that
  heading (`reveal`): keep that correction for the outline only.
- **S7** [x] (r) Symlinked files are skipped: say so in `features.md`.

## Less code, rules

- **L1** [x] `markdown_view/src/lib.rs`: over half is tests, to `src/tests/`.
- **L2** [x] `ui_tests.rs`: the Live tests to `ui_tests/live.rs`.
- **L3** [x] `selection.rs:308` rewrites std's `floor_char_boundary`.
- **L4** [x] `line_start` (`copy.rs`) and `line_end` (`drawn_edit.rs`): both
  to `lines.rs`.
- **L5** [x] `mdi_search` ranks headings only in `.md` and `.markdown`: add
  `.mdown` and `.mkd`.
- **L6** [x] No test checks that `mdi_search` is free of GPUI.

## Docs

- **D1** [x] (s for README, features, editor:170, portability) False now:
  `README.md:18`; `features.md:49,202,370`; `development.md:107`;
  `editor.md:22,170`; `portability.md:122`; `parser.md:94`;
  `roadmap.md:18,80`.
- **D2** [x] Missing: `copy.rs`, `drawn_edit.rs`, `reveal.rs` in `parser.md`;
  `UiState` in `architecture.md`; `Panel::keyboard_focus` in `howto.md`; a
  search result in Live in `features.md`; the licence of `mdi_search` in
  `portability.md`.

## Measured (release, generated files: 6.9 MB dense, 8.1 MB of paragraphs)

Parse 92 / 27 ms; one-key re-parse 14-32 us; lint 442 / 62 ms; finding,
showing and editing at the cursor 13 us at most each, the same at the top
and the end (small blocks; big tables: P1). Copy nearly everything 2 ms,
delete it 46-55 ms. Search in both files: 7-15 ms. Memory not measured.

## Fine

All tests, clippy, the build without panels. Re-parse equals a full parse,
source maps included (240,000 random edits); no panic in the text functions
on 60,000 random documents. Search: 6,000 random texts and queries, old
results never shown. Saved sizes with two windows, dependency rules, no
leaked subscriptions found.
