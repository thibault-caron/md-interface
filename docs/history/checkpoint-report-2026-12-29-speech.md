# Checkpoint review, 2026-12-29 (third): Visual mode, templates, speech

`2f9c353..3b207e5`, ~52,700 lines of Rust: one Visual mode, templates,
reading aloud. Three reviewers (correctness, structure, less code) and own
checks. (s): checked in the source by the main session; (r): only read by a
reviewer. Nothing was reproduced in the running app. Not run: Windows, macOS.

No crash, deadlock or risk to unsaved text found. The dependency rules hold.

## Plan

One commit each, in this order, each fix with its test:

1. Reading aloud, what the user meets: S1-S4. *(done)*
2. The engines: E1-E5. *(done; E2 not run on Windows)*
3. Less code: L1-L8, and the docs D1. *(done, but for L8, which saved no
   line; of L1 only what saved some)*
4. Optional, moves code only: split `lint/src/rules.rs` by topic (F1). *(not done)*

## Reading aloud (`main_area/src/spoken.rs`, `app/src/speech.rs`)

- **S1** (s) Closing the tab being read does not stop the voice; the keys
  then act on the closed file. Fix: `close_tab` ends the reading.
- **S2** (s) Read in tab A, go to B for a few paragraphs, come back: A no
  longer follows, as its last block is off screen. Fix: remember whether it
  was followed.
- **S3** (s) In Source, `visible_row_range` has one line more than the screen
  and counts whole wrapped lines: a paragraph just below the screen, or a long
  one with one row shown, is not scrolled to. Fix: compare display rows.
- **S4** (s) A selection in Visual is read with its code blocks and front
  matter (`selected_blocks`), against features.md; Source skips them. Fix:
  the filter of `mdi_markdown`'s `spoken`.

## Engines (`crates/speech`)

- **E1** (s) Started with plain `Command::new`: they keep the GPU variables
  the app set for itself. Harmless today; would hide the NVIDIA card from
  Whisper. Fix: the app gives `shared::process::vars_of_app()`.
- **E2** (s; the kill tried by a reviewer) Stop kills only the `sh` of a
  `tts` command: a pipeline's programs go on. Fix: a process group.
- **E3** (s) A program run per text that crashes after the WAV header counts
  as a success: silence, no message. Fix: its exit status, and no sound = an
  error.
- **E4** (s) When the last engine fails, the sound already made is dropped.
  Fix: play it, then tell.
- **E5** (s) Going to the text being made makes it twice. Fix: `push` keeps
  it if it is the one asked for.

## Less code (~150-200 lines, a reviewer's estimate)

- **L1** (r) UI tests: `open_file`, window setup, `press` written several
  times (~60-90).
- **L2** (r) `workspace.rs`: 18 handlers forward the same way; one helper
  (~30).
- **L3** (s) `lint.rs`: `fix_all_lint` and `fix_and_save` hold the same flow
  (~20).
- **L4** (r) `settings.rs`: `KNOWN_KEYS` repeats the match below it (~15).
- **L5** (r) `commands/table.rs`: `next_cell` and `edit_table` used only by
  tests (~10).
- **L6** (s) `go_to_problem` repeats `reveal` (~5).
- **L7** (r) `warn` written twice; the `Writing` subscription twice (~8).
- **L8** (r) Tabs looked up by hand where `tab_of` exists (~4).
- **D1** (s) Old words: "three view modes" and "preview, source, live
  preview" in two `Cargo.toml`, "the Preview's images" in the root one;
  `mdi_speech` missing from the `gpui-kit` row of architecture.md.

## Large files

- **F1** (r) `lint/src/rules.rs`: the older rules could join the topic files
  in `rules/`. Moves code, saves none.
- Leave: `drawn_edit.rs`, `parse.rs`, `render.rs`, `cursor.rs` (one job each);
  `git.rs` (a split gains little).

## Left as they are

- Preview tabs of an old session come back unlocked: once, and no
  compatibility code is wanted.
- Reading into a folded section opens it: to say in features.md (with S4).
- `MainArea` and `Workspace`: large, but one job per module.

## For dictation (not fixes)

- `MainArea::insert_text` and a text paste in the terminal, line breaks as
  spaces (a line break is Enter there).
- Microphone and server once per app, not per window as `Speech` is.
- Remember where the text goes when the phrase starts.

## Speed

8.5 MB, 222,702 blocks, release: parse 105 ms; the texts to say 26 ms, 11 MB
while reading; moving the places 0.05 ms per key.
