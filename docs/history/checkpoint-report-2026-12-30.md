# Checkpoint review, 2026-12-30: folding, find, the kit's diff, dictation

`19f585a..27d7114`, ~57,600 lines of Rust. Three reviewers (editing; git,
speech and app; structure and less code) and own measures. (t): reproduced by
a throwaway test; (s): checked in the source by the main session; (r): only
read by a reviewer. Not run: Windows, macOS, a real microphone.

One case loses unsaved text (T1). The dependency rules hold.

**All done** the same day but F3 (see there), L6 (nothing gained: the tests
would be longer) and memory, not measured. S1: the kit ignores a click on a
button that is `loading`, the spinner is drawn in it instead.

## Plan

One commit each, in this order, each fix with its test:

1. T1, text lost.
2. Cutting and deleting in Visual: V1-V3.
3. Diffs: D1-D4.
4. Folding: F1-F3, and composing with a search open: V4.
5. Dictation: S1, S2.
6. Less code and docs: L1-L8.

## Text lost

- **T1** (t) Visual locked, search open, the file changed by another program:
  once read again, `Ctrl+Z` brings nothing back. "Reload, dropping mine" then
  loses the unsaved text for good, against features.md. The search makes the
  editor read-only (`find.rs`), and the kit drops the undo history when a
  read-only text is changed. Fix: `take_file` (`disk.rs`) makes it writable
  first.

## Visual (`markdown/src/drawn_edit.rs`, `markdown_view/src/cursor.rs`)

- **V1** (t) `intro\n# H\nbody` (no blank lines), the heading cut from its
  start to the next line's: `body` joins `intro` (or the list item above).
  From the whole-blocks case of `be2a24b`. Fix: keep a blank line between.
- **V2** (t) The last section, folded, then `Home`, `Shift+Down`, cut: only
  its heading goes, its text stays. `Ctrl+Shift+End` then `Delete` leaves it
  too. Fix: with nothing shown below, the selection goes to the end of the
  document.
- **V3** (t) An alert's title deleted from its start to the next line's:
  `> > a`, a quote in a quote. Fix: delete from the start of the line.
- **V4** (t) A search open, a dead key composed before a match: the marks are
  those of the text before. Dev builds panic; in release, wrong letters are
  marked until it ends (r). Fix: `update_found` waits while composing.

## Diffs (`panel_git`)

- **D1** (t) The diff of a new file, left open while it is committed then
  changed: counts, but no line. `Patch::files` still says "new file", which
  the kit refuses. Also added and deleted files (r). Fix: `/dev/null` only
  when no line is on that side.
- **D2** (s) Only the line endings or the last line break changed: the same
  lines, removed and added. The kit has labels for it, `patch.rs` drops what
  they need. Fix: keep them.
- **D3** (s) `.markdown`, `.mdown`, `.mkd`: no colors. Fix: `with_language`.
- **D4** (s) `Patch::files` runs on the UI thread. 16 ms for 50,000 short
  lines (dev); long lines not measured. Fix: with the reading of git.

## Folding

- **F1** (t) "Fold everything" leaves the only heading *with something in it*
  open, not the only title: with `# A`, `## x`, `# B`, A stays open. In
  Source a code block counts too (r). Fix: one rule in `mdi_markdown`, the
  outline's.
- **F2** (t) Visual, the cursor on an empty line under the heading: folding
  opens again at once. Fix: `cursor_out_of_fold` handles that line.
- **F3** Visual lists all the headings at each key: ~0.5 ms for 1,000 (dev).
  110,000 in 8 MB: 56-62 ms of the 65 ms a key takes; 149 ms once with all
  folded, not explained. Left as
  it is: optimised, listing 110,000 takes 5.6 ms (0.05 ms for 1,000), against
  37 ms for the same file in dev.

## Dictation

- **S1** (s) A `stt` command that hangs: the key and the button do nothing
  any more. Fix: again while it writes = cancel.
- **S2** (s) The microphone fails: the phrases not written yet are dropped.
  Fix: write them, then tell. Not known: whether unplugging one is told as an
  error.

## Less code (~60-70 lines, the reviewer's estimate)

- **L1** (s) `unsaved.rs`: `close_tab` repeats `close_tabs` (~17).
- **L2** (s) The tabs' menu: `TabBar::context_menu` of the kit (~10); check
  that the keyboard stays where it is.
- **L3** (r) `menus.rs`: the same items in the two text menus (~7).
- **L4** (s) `folding.rs`: `is_folded_at` of the kit (~6).
- **L5** (s) `file_info.rs`: `cursor_position` of the kit (~5); check how it
  counts characters.
- **L6** (r) The git panel's accessors for tests: one per view (~10).
- **L7** (s) `Parsed::sections` can be private; `shown_blocks` marked as for
  tests.
- **L8** (s) Docs: `similar`, `futures` and `OpenFile` in architecture.md,
  `OpenFile` in editor.md; "preview" in parser.md (r).

## Measured (dev build, headless, one key, median of 15, frame not included)

| File | Source | Visual |
|---|---|---|
| 10 KB, 300 headings | 7 ms | 12-14 ms |
| 8 MB book, 60 headings | 8 ms | 17-20 ms |
| 8 MB, 110,000 headings | 17-18 ms | 64-65 ms |

Not comparable with the 4.1 ms of performance.md: another file and setup.
Memory was not measured.

## Left alone

One folding code for Source and Visual: lines and blocks, about ten lines in
common.
