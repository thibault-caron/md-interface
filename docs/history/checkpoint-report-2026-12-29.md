# Checkpoint review, 2026-12-29: sessions, windows, terminal, git panel

`31244c9..733946b`, 45,649 lines of Rust (~+9,850): replace in the folder,
sessions, several windows, one app at a time, files followed on disk, the
terminal, the git panel. Four reviewers and own measurements. (R):
reproduced, on git or a pty, not in the app; (s): checked again in the
source by the main session; the others only read by the reviewer. Nothing
was run on Windows.

## Plan

One commit each, in this order, each fix with its test:

1. Text lost and crashes: F1, F2, F3, T1, T3. *(done)*
2. What git and pastes do that the user did not see: G1, G2, G3, G4, T2. *(done)*
3. Keyboard lost: G5, G6. *(done)*
4. The rest of the terminal and the git panel: T4-T7, G7-G13. *(done)*
5. The rest of files: F4-F7. *(done)*
6. Less code: L1-L7. *(done)* Docs, D1-D6: *(done)*

Decided (2026-12-29): F3 asks, as for any unsaved file. G8: programs named
in the repository's own config are blocked; the user's global settings
(LFS...) still work.

## Files and windows

- **F1** [x] (s) Source, a dead key or an IME word being composed, and
  another program writes the file: the reload puts the new text in place of
  the composed character only (`replace` prefers the marked range), and
  `adopt` calls the result saved. `a\nb\n^` with `A\nb\n` on disk gives
  `a\nb\nA\nb\n`; `Ctrl+S` then writes it. `disk.rs`, `reload`: try again
  later while `is_composing()`; `adopt` compares with the file's text.
- **F2** [x] (s) "Changed by another program", then `Ctrl+Z` back to the
  saved text: the file is reloaded and the redo is gone, with all that was
  typed. `notice_is_over`: keep the notice and its button instead. A test
  asserts the reload: change it.
- **F3** [x] A file deleted by another program: its tab holds the only copy,
  and `Ctrl+W` or `Ctrl+Q` closes it without a question. Count
  `Notice::Gone` as unsaved.
- **F4** [x] A folder deleted then back (another git branch, from our
  terminal) is not watched again until the window is activated: the tab
  stays on "deleted". `watch.rs`: try again on a timer while a folder
  wanted is not watched.
- **F5** [x] `Ctrl+Q` during "Replacing…" stops halfway, with no message:
  wait for it as for saves.
- **F6** [x] (s) A second app starts if a stranger's connection sends slowly
  (the time limit is by read, one thread serves all), or for a path that is
  not Unicode (tried again for 5 s). `instance.rs`.
- **F7** [x] (s) `state.json` not read for any reason is written again with
  one key: recent folders and sizes lost. `ui_state.rs`, `change`: empty
  only if there is no file.

## Terminal (`crates/panel_terminal/src`)

- **T1** [x] (R) A tab closed while its program prints a lot (`yes`): fish
  and zsh stay alive, for fish the program too. The pty is no longer read,
  so the shell blocks while ending, and our thread waits for it. Keep
  reading until it has gone. `shell.rs`, `Drop`.
- **T2** [x] (R, s) A paste with a `^C` in it runs what follows, in spite of
  the bracketed paste: only escapes are taken out. Take out every control
  character but `\n`, `\r`, `\t`. `keys.rs`, `pasted`.
- **T3** [x] (s) Crash: `Ctrl` held over a word near the right edge, and the
  terminal gets narrower: `link_at` checks the line, not the column.
- **T4** [x] (s) A click anywhere in the window copies the terminal's old
  selection to the primary one (middle click), over another app's.
- **T5** [x] (s) A drag begun in the editor extends the terminal's
  selection. T4 and T5: remember that a selection began here.
- **T6** [x] (s) The program is told of a resize before the grid has it.
- **T7** [x] (s) The end is taken from `ChildExit`, before the last output
  is read: use `Exit`.

## Git panel (`crates/panel_git/src`)

- **G1** [x] (R twice) Hooks inherit `GIT_LITERAL_PATHSPECS`: one that asks
  for `"*.md"` finds nothing and lets the commit through. Not for `commit`.
- **G2** [x] The commit takes the index as it is then, not as shown: a file
  staged elsewhere just before goes with it. Read again before committing;
  refuse if the list is another one.
- **G3** [x] (R twice) A file replaced by a folder of the same name: ticking
  the file stages the folder's files too. `update-index`, or refuse.
- **G4** [x] (R) The box of the title or of a folder adds a repository
  inside this one as a bare link. Leave them out, as conflicts are.
- **G5** [x] (s) A click on the diff's own tab, then `Ctrl+W`: no key works
  until a click. `leave_guest` must ask `has_keyboard`; `activate` on that
  tab gives the diff the keyboard.
- **G6** [x] Same when the folder turns out to be in no repository while the
  message has the keyboard: the field goes away.
- **G7** [x] (R) A hook that starts a program in the background: "Working…"
  until that one ends. Wait for git, not for its pipes to close.
- **G8** [x] (R) Showing the panel can run programs named in the
  repository's own `.git/config` (`filter.*.clean`; `core.sshCommand` in a
  partial clone). `GIT_NO_LAZY_FETCH=1` for the second; the first: override
  the local filters, or say that the panel trusts the repository.
- **G9** [x] (R) A merge solved with our own text shows "No changes" and
  can't be committed: look for `MERGE_HEAD`.
- **G10** [x] (s) `Ctrl+Shift+L` unlocks the tab hidden by a diff.
- **G11** [x] (s) The diff of a new file still shows it all as added once
  staged or committed.
- **G12** [x] (R) A conflict with a file deleted on one side: "No changed
  lines". `status.renames=false`: no counts. `diff.submodule`: no diff.
- **G13** [x] Tests: each of these.

## Less code (~120 lines)

- **L1** [x] (~35) `OpenFile` is `OpenMatch` without a place; one handler is
  written four times in `workspace.rs`.
- **L2** [x] (~25) `UiState`: two functions redo `save`; two booleans, the
  same pair twice.
- **L3** [x] (~20) The list row and its box, in four panels: to `shared::ui`.
- **L4** [x] `Panel::has_keyboard`, instead of the search's own observer.
- **L5** [x] (~15) `with_main` costs more than it saves.
- **L6** [x] (~10) `keymap.rs`: one `#[cfg]` by panel, not by key.
- **L7** [x] (~10) `app_set_vars`; the terminal tests' own `keys`.

`Workspace::new` is long but read from top to bottom: left as it is.

## Docs

- **D1** [x] `README.md`: the git panel and the terminal "are placeholders";
  keys missing.
- **D2** [x] `features.md`: open panels "not kept"; who takes the keyboard;
  the help's scopes, and the keys it leaves out.
- **D3** [x] `editor.md`: `MainArea::quit`, `Workspace::quit` are gone.
- **D4** [x] `architecture.md`: `alacritty_terminal`, `notify`, `similar`
  missing from the table of crates.
- **D5** [x] `roadmap.md`: docks remembered (done), `$SHELL` on Windows.
- **D6** [x] `features.md`: `Ctrl+S` with a diff shown saves the tab under it.

## Rules

They hold: no feature crate depends on another, the four crates without
GPUI have none, `#[cfg(feature)]` only where allowed, no dependency unused.
No comment says that code comes from Zed; not compared with its source.

## Measured (dev build)

| What | Time |
|---|---|
| Open 9.3 MB of markdown (headless) | 169 ms |
| One key in it, Source, start / end | 5.0 / 4.7 ms, then 1.4 ms to draw |
| One key in it, Live, start / end | 5.2 / 5.0 ms, then 1.6 ms to draw |
| Terminal, 2 million lines | 0.95 s |
| Git status, this repository, nothing changed | 1.9 ms |
| Git status, 20,000 notes, 800 changed | 82 ms |
| Git status, one 9.3 MB file changed | 50 ms |
| Diff of that file (9,000 lines changed) | 1.3 s |

A key took ~4.1 ms on 8.5 MB on 2026-12-19: another file, so not known to
be slower. Git's work is off the UI thread, and the next read waits 20
times what the last one took. Not measured: memory, and frames while the
terminal prints (the bench drew none).
