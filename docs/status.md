# Project status

Start here. Design: [architecture.md](architecture.md) (and the topic files it
lists). Commands: [development.md](development.md).

_Last updated: 2026-12-13_

## State of the build

- The workspace builds with no errors or warnings (`cargo build`).
- The tests pass (`cargo test --workspace`), including UI tests that press
  the markdown shortcuts in a headless window (`app/src/ui_tests.rs`).
- The app launches and runs (`cargo run -- README.md`) with no errors logged.
  The Preview was checked on screenshots (dark theme); the rest of the
  window has not been reviewed yet.

## What works

- **Docks:** the left dock (Files and Git) and the bottom dock (Terminal) open
  and close.
  - `Ctrl+B`: left dock. `Ctrl+J`: bottom dock.
  - `Ctrl+Shift+E` / `Ctrl+Shift+G` / `` Ctrl+` ``: file tree / git / terminal.
    Pressing the shortcut of the panel already shown hides its dock, like Zed.
- **Folder tree:** expands folders when clicked, reading each folder from disk
  only when opened. Clicking a file opens it in a tab, or switches to its tab if
  it's already open. Hides `.git`, `target` and `node_modules`.
- **Tabs:** one per open file. `Ctrl+Tab` / `Ctrl+Shift+Tab` switch tabs,
  `Ctrl+W` closes one.
- **View modes:** the Preview / Source / Live switcher changes the view inside
  the same tab (`Ctrl+1/2/3`, or `Ctrl+Shift+V` to cycle). Non-markdown files
  only offer Source.
- **Source mode: editing and saving.** Uses `gpui-component`'s code editor
  (`EditorState`): typing, selection, multi-cursor, copy/paste, undo/redo,
  search, soft wrap, line numbers; only the visible lines are laid out.
  `Ctrl+S` saves (temporary file + rename, keeps symlinks and permissions;
  refuses read-only files). CRLF line endings and a UTF-8 BOM are kept as
  the file had them (the editor works on `\n` text internally).
  The tab shows `•` while the text differs from the file on disk (undoing
  back to the saved text removes it). After `Ctrl+S`, "Saved" shows next to
  the mode switcher for 1.5 s. Save errors show in red above the editor.
- **Unsaved changes are never lost silently:** `Ctrl+W` on a modified tab asks
  Save / Don't Save / Cancel. `Ctrl+Q` and the window's close button ask once
  for all modified files (Save All / Don't Save / Cancel). A failed save
  cancels the close or quit.
- **Edit API:** `mdi_text::Transaction` (a list of `Edit`s, re-exported by
  `mdi_core`) applied as one
  undo step, plus `map_offset` / `map_offset_after` to move positions
  through it.
- **Markdown commands** (Source mode, markdown files, one undo step each):
  `Ctrl+B` bold, `Ctrl+I` italic, `Alt+S` strikethrough, `Ctrl+E` inline
  code, `Alt+C` toggle task, `Ctrl+Shift+]` / `Ctrl+Shift+[` heading level
  up/down. The wrapping ones wrap the selection or the word at the cursor,
  or unwrap it if already wrapped (`*`, `**`, `***`, `_`, `~~`/`~`, any
  backtick run; inline code uses a longer run if the text has backticks).
  Toggle task checks/unchecks tasks, or turns list items and plain lines
  into `- [ ]` tasks. Heading up adds a `#` (plain line -> `# `), down
  removes one. **`Enter` in a list item** continues the list (same indent,
  quote markers, bullet or next number, `[ ] ` for tasks); on an empty item
  it outdents to the parent's level, or ends the list. **`Tab` /
  `Shift+Tab` in a list item** (anywhere in the line, or on all selected
  lines) nests it under the item above / moves it to its parent's level.
  After `Enter`, `Tab` and `Shift+Tab`, ordered lists around are
  **renumbered** (a nested list starts at 1, a top-level one keeps its
  first number). **Tables:** `Alt+Shift+F` formats the GFM table at the
  cursor (pipes aligned, cells padded, `:---:` alignment kept, cursor
  stays in its cell); `Tab` / `Shift+Tab` in a table format it and move
  to the next/previous cell, `Tab` in the last cell adds a row. **Table of
  contents:** `Alt+Shift+T` inserts a linked list of the headings between
  `<!-- toc -->` and `<!-- tocstop -->` at the cursor's line, or updates
  it where those markers already are (`<!-- omit from toc -->` on a heading
  leaves it out). Outside lists and tables, `Tab` / `Shift+Tab` work as
  before. They live in
  `crates/markdown` (crate `mdi_markdown`) as pure functions, and only see
  the lines they touch (plus 200 lines around for list commands, so a
  longer ordered list is renumbered only that far), so they don't
  copy big documents. These shortcuts only apply inside a markdown editor
  (key context `MarkdownEditor`); elsewhere `Ctrl+B` still toggles the
  left dock.
- **App icon (Linux):** the window's app id is `md-interface`; once
  `app/assets/md-interface.{svg,desktop}` are installed (see
  icon.md), Wayland shows the MI logo instead of the generic one.
- **Theme & settings:** dark theme by default. An optional
  `~/.config/md-interface/settings.json` (Windows:
  `%APPDATA%\md-interface\settings.json`; comments and trailing commas allowed)
  has one key so far, `"theme": "dark" | "light" | "system"`. `system` follows
  the desktop and switches live. Unknown keys and bad values show a warning
  in the window (and the terminal) and fall back to the default; the app never fails to start
  because of the file.
- **Preview mode (our own renderer):** `mdi_markdown::parse` (pulldown-cmark,
  CommonMark + GFM tables, task lists, strikethrough) turns the text into a
  **flat** list of blocks with source ranges; GPUI's `list` lays out and
  paints only the blocks in view. Headings, paragraphs, bold/italic/strike,
  inline code, links, nested lists, tasks, ordered
  lists, quotes, code blocks, tables (with alignment), rules. The first
  parse runs off the UI thread (6.5 MB / 240k blocks: ~0.2 s, debug build).
  After edits, only a window around them is re-parsed (`Parsed::reparse`,
  ~1 ms for a small edit in that file) and spliced into the list; a window
  over 256 KB, or a changed link reference definition, falls back to a full
  parse off the UI thread, with the old blocks shown meanwhile.
- **Preview: selection, links, keys.** Drag to select across blocks and
  table cells (double-click: word, triple-click: paragraph/cell,
  `Shift`+click: extend); `Ctrl+C` copies it as plain text (tabs between
  cells), `Ctrl+A` selects all; on Linux the selection is also the primary
  selection. Links open on click: `#heading` scrolls to it (GitHub anchors),
  `http(s)`/`mailto` go to the system, relative files open in a tab
  (`other.md#heading` too). Keys: arrows, `PageUp`/`PageDown`,
  `Space`/`Shift+Space`, `Home`/`End`.
- **Bold with variable UI fonts:** GPUI on Linux ignores the weight axis of
  variable fonts, so with Adwaita Sans (one file for all weights) bold drew
  as regular. `app/src/theme.rs` switches the UI font to an installed family
  with a real bold face (Noto Sans, DejaVu Sans, ...) when needed.

## Known problems

- **Big markdown files are slow to open and to switch modes** (seen
  2026-12-13 on an 8.5 MB `.md`, debug build): a noticeable pause when the
  file opens and on each Preview <-> Source switch; smooth once in a mode.
  The Preview part is now parsed off the UI thread; the Source editor still
  sets itself up for the whole file. Measure again on that file.
- **Preview limits:** images show their alt text, no syntax colors in code
  blocks, a huge code block is one block (laid out whole). Selecting does
  not auto-scroll when dragging past the edge (scroll with the wheel while
  dragging), and an edit in Source clears the Preview's selection. Updating after
  edits still copies the whole text once and shifts the ranges of every
  block after the edit (O(n), ~1 ms on 240k blocks).

## Placeholders (not built yet)

- **Live mode:** shows a "not implemented yet" message.
- **Terminal panel:** shows a "not implemented yet" message.
- **Git panel:** only shows the current branch (read from `.git/HEAD`).
- **Editing in Preview and Live:** only Source mode edits.

## Things to know

- **Panels are optional at build time:** features `file-tree`, `git`,
  `terminal` (all on by default). `cargo build --no-default-features` builds
  core + main area only.
- **Portable markdown code:** `mdi_markdown` and `mdi_text` don't depend on
  GPUI (tests enforce it), so other editors could reuse them; see
  [portability.md](portability.md).
- **Folder name vs crate name:** the folder is `crates/core`, but the crate is
  named `mdi_core`. A crate called `core` would clash with Rust's own built-in
  `core`. Same for `crates/markdown` = `mdi_markdown`: a `markdown` crate is
  already in the dependency tree.
- **Markdown commands use one selection:** with several cursors, only the
  active one is used (`Enter` with several cursors is a plain line break).
  Not done yet: skipping list commands inside fenced code blocks,
  re-aligning children when a number gets wider (`9.` -> `10.`), tables
  inside quotes or list items, column widths for wide (CJK) chars and
  emoji, updating the TOC on save, and an "insert table" command (type a
  header row and `-|-`, then `Alt+Shift+F`). `Ctrl+Shift+[`/`]` need those keys on the
  layout (`Ctrl+{`/`}` are also bound).
- **Rust version:** `gpui-kit` 0.13 needs Rust 1.100 or newer. The workspace
  declares `rust-version = "1.100"`, so an older compiler gives a clear error.
  Update with `rustup update stable`.
- **Settings are read at startup only**: restart after editing the file.
- **Dock sizes are fixed** (left 260 px, bottom 240 px). Drag-to-resize comes
  later.
- **Dirty marker:** after each edit, compares with a snapshot of the saved
  text: O(1) when the length differs, otherwise only the span between the
  first and last edited bytes since the save.
- **No syntax highlighting yet** in Source mode: the editor supports it
  through `gpui-component`'s `tree-sitter` features, not enabled yet (disk).
- **The project folder** is the folder given on the command line, the parent
  folder of a file given on the command line, or else the current folder.

## Next review

Broader code review ([code-review.md](code-review.md)): before roadmap
step 8 (Live mode), or at ~9,700 lines of Rust, whichever comes first.
Last one: [checkpoint-report-step4.md](checkpoint-report-step4.md).

## Next step

**To resume:** do step 5 of docs/checkpoint-report-step4.md

Finish the step-4 checkpoint: make the Preview its own entity and split
it into `mdi_markdown_view` (plan step 5 in
[checkpoint-report-step4.md](checkpoint-report-step4.md)). Then lint and
auto-fix ([roadmap](roadmap.md) step 5).

After that: the terminal, the git panel, and Live mode.
