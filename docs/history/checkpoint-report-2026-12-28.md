# Checkpoint review, 2026-12-28: background load and save, tables in Live

`98dab6d..82db0b9`, 35,765 lines of Rust (~+1,700): rules, images,
comments and definitions edited in Live mode, table `+` buttons, table
commands in quotes and lists, files loaded and saved in the background,
asking before overwriting a file changed on disk. Three reviewers and own
measurements. (R): reproduced with a test by the reviewer or the main
session; (s): checked again in the source; the others only read by the
reviewer. (new): came with this range. `¦`: the cursor.

## Plan

One commit each, in this order:

1. Opening and saving: F1-F8, L1, with the tests T1. *(done)*
2. Edits that damage tables and lists: E1-E5, with the tests T2. *(done)*
3. Less code and docs: L2-L8, D1.

## Opening and saving (`crates/main_area/src`)

- **F1** [x] (s, new) A link to a device or a pipe (`[x](/dev/zero)`): read
  until the memory is full, or for ever. `LoadedFile::read` must refuse
  what is not a regular file.
- **F2** [x] (R, new) A search result that loads late takes the keyboard
  from the field typed in, with the match selected: the next key replaces
  it. `reveal` always focuses; only if the main area has the keyboard.
- **F3** [x] (R, new) Same with `Ctrl+W` during a save: once closed, the
  typing goes in the next tab. Same rule in `close_tab`.
- **F4** [x] (s, new) A file read behind a prompt: after the answer, the
  keyboard is nowhere until a click. `focus_given_back` after `ask`. Test
  prompts don't take the focus, so no test shows it.
- **F5** [x] (R) Live: `Ctrl+Z`, then another file opens or the tab closes
  before the next frame: `Ctrl+S` does nothing until a tab or mode switch.
  `drop_replays` whenever the active tab changes.
- **F6** [x] "Don't Save" on quit also drops what was typed in another tab
  while the prompt was open (the mouse goes through it on Linux). Ask again
  if other tabs are unsaved. Also a key typed between the last check and
  the close (new).
- **F7** [x] (new) "Changed by another program" for our own text: a CRLF
  file saved with one line, or with pasted `\r\n`, then touched. Compare
  what saving would write.
- **F8** [x] (new) A slow file, then a missing one: back to the tab before
  both, not to the slow one. Saving through a link whose target is gone
  replaces the link (not new).
- **T1** [x] Tests: F1-F3, F5, two files changed on disk at once, "Save All"
  with one that fails, `fix_on_save` then `Ctrl+W`.

## Edits (`crates/markdown/src`)

- **E1** [x] (R) Table commands from a cell its row does not have act on the
  next row or another column: `|a|b|`, `|-|-|`, `|1|¦`, `|3|4|`:
  `Alt+T Backspace` deletes `3 | 4` (`table.rs`, `cell_at`).
- **E2** [x] (R) They take the block right under the table as a row if it
  has a `|`: `# x | y`, a fence, `<div>|`; also a line outside the list item.
- **E3** [x] (R) They stop at a row with no `|`, the parser does not: a new
  column is missing from the rows below, which shift under other headers.
  E2 and E3: take the table's range from the parser.
- **E4** [x] (R) `Backspace` joining to an empty item or heading eats the
  space after its marker: `- a\n- \n\n¦z` -> `- a\n-z`, no longer an item.
- **E5** [x] (R, new) A row like `[^1] | [x]: y` is not seen as a row: its
  footnote label runs across cells (`drawn_edit.rs:140`).
- Harmless: `Parsed::lists()` can differ from a full parse for a list
  followed by a definition (new); its only user trims it. Trim it in the parser.
- **T2** [x] Tests: E1-E5; random: table commands against the parser's cells.

## Less code and docs

- **L1** [x] One `active_changed` for focus + outline + redraw, five copies
  (with F5).
- **L2** [ ] `ask_to_save` only forwards to `ask`: merge (~20 lines).
- **L3** [ ] Test helpers: `press`, `steps`, the main area, typing one
  character at a time (~30 lines).
- **L4** [ ] `tab_of` by `EntityId`, searched by hand twice.
- **L5** [ ] `SaveJob::would_lose` only forwards to `OnDisk::is_changed`.
- **L6** [ ] `shared::path::same_file` has no user left.
- **L7** [ ] `cursor.rs`: "a selection skips what is not drawn", three times.
- **L8** [ ] `render.rs:784`: two doc comments run together.
- **D1** [ ] `editor.md`: `Document::text` and `save` are gone, its "Next"
  is outdated; `portability.md`: events and calls Live needs are missing.

## Speed

Against `98dab6d` on the same machine and files (8.5 MB, dev build): no
change beyond noise, except ~4% more memory on the dense file (it has 12%
more blocks: definitions are blocks now).

| Measure | Plain, before / now | Dense, before / now |
|---|---|---|
| Full parse | 94 / 95 ms | 534 / 509 ms |
| Re-parse after one key | 0.2-0.7 / 0.2-0.6 ms | 43-49 / 40-52 ms |
| Show the markup at the cursor | < 0.1 ms | < 0.1 ms |
| Lint, whole file | 789 / 776 ms | 4.2-4.3 / 4.2-4.6 s |
| Peak memory (harness) | 199-202 / 198-200 MB | 534-554 / 549-583 MB |

Dense was written for this test: 50,000 link definitions, comments and
rules (450k blocks), so not comparable with the "dense" of
`performance.md`. Its 45 ms per key is not new; not worth a fix. The
running app was not measured.

## Found sound

Dependency, portability and `#[cfg(feature)]` rules; order of saves and the
unsaved mark; the active tab whatever order files load in; incremental parse
equal to a full one on ~780,000 random edits; no panic on ~230,000 random
documents; no load, save or lint I/O on the UI thread (the file tree still
lists folders there).
