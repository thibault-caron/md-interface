# Checkpoint review, 2027-01-01 (second): front matter fields, whole-app streamlining

`c0a7aad..4777fea` for bugs, all crates for less code and speed. ~71,300 lines
of Rust. Four reviewers (bugs; less code in the UI; less code elsewhere; speed,
measured). (t): reproduced by running; (s): checked in the source. Not run:
Windows, macOS.

## Bugs, all fixed

- **B1** (t) Opening and leaving the field of a value with a line break or a tab
  (`"a\nb"`) removed it: a one-line input drops them. No field for those now, and
  they are not suggested.
- **B2** (s) `+ key` with `"` or `\` in the name, or a key written twice: nothing
  was added, and a field never drawn kept the keyboard. They can't be typed; no
  field for a key written twice.
- **B3** (t) `title:` typed as a new key wrote `"title:":`.
- **B4** (t) MDI006 "fixed" versions: `version: 2024.12.1` -> `2024-12-01`. With
  dots, only under the keys for dates.
- **B5** (s) The search for suggestions went on after its field closed: through
  the whole home folder for a file there. It stops with the field.
- **B6** (s) `F7` skipped a misspelled word the cursor was right before.
- **B7** (s) "Toggle task" on `-  [ ] a` (two spaces) added a second box.

## Speed and memory

- Panels were drawn again on every frame: now kept (`performance.md`, "In use").
- Spelling 2.4 times faster in dev, 1.8 in release; each wrong word is kept once
  (1.2 MB less on the book, 40 instead of 84 MB with the wrong language).
- Words are counted after the lint's pause: 2 s above 1 MB instead of 0.3.
- No regression: parse 24 / 12 ms, one key 0.1 ms, lint 145 / 27 ms (the code of
  2026-12-31 gives the same today).

## Less code

80 lines less outside the UI tests, fixes included: one git runner for hooks (std's for what only reads), one
reader of list items, of closing HTML tags, of words; `MainArea::markdown_tab`;
one `+` button in the front matter.

## Left

- Folds listed again on each key: `performance.md`, "Open fixes".
- Rejected, 2-4 lines each for a helper more: a shared panel menu item,
  `Transaction::keeping`, one place for the BOM, generic listeners in `views/source.rs`.
