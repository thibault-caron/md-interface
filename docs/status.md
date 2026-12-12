# Project status

_Last updated: 2026-12-12_

## State of the build

- The workspace builds with no errors or warnings (`cargo build`).
- The tests pass (`cargo test --workspace`).
- The app launches and runs (`cargo run -- README.md`) with no errors logged.
  How the window looks has not been reviewed yet.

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
- **Source mode:** read-only, with line numbers. Only the visible lines are
  drawn, so big files stay fast.
- **Theme & settings:** dark theme by default. An optional
  `~/.config/md-interface/settings.json` (comments and trailing commas allowed)
  has one key so far, `"theme": "dark" | "light" | "system"`. `system` follows
  the desktop and switches live. Unknown keys and bad values print a warning
  in the terminal and fall back to the default; the app never fails to start
  because of the file.
- **Preview mode:** uses `gpui-component`'s markdown viewer **for now**. It
  processes the whole file at once, so it will be replaced by the fast block
  renderer described in [architecture.md](architecture.md#big-files-staying-fast).

## Placeholders (not built yet)

- **Live mode:** shows a "not implemented yet" message.
- **Terminal panel:** shows a "not implemented yet" message.
- **Git panel:** only shows the current branch (read from `.git/HEAD`).
- **Editing and saving:** files are read-only in every mode.

## Things to know

- **Panels are optional at build time:** features `file-tree`, `git`,
  `terminal` (all on by default). `cargo build --no-default-features` builds
  core + main area only.
- **Folder name vs crate name:** the folder is `crates/core`, but the crate is
  named `mdi_core`. A crate called `core` would clash with Rust's own built-in
  `core`.
- **Rust version:** `gpui-kit` 0.13 needs Rust 1.100 or newer. The workspace
  declares `rust-version = "1.100"`, so an older compiler gives a clear error.
  Update with `rustup update stable`.
- **Settings are read at startup only**: restart after editing the file.
  Warnings go to the terminal, not to the window yet.
- **Dock sizes are fixed** (left 260 px, bottom 240 px). Drag-to-resize comes
  later.
- **The project folder** is the folder given on the command line, the parent
  folder of a file given on the command line, or else the current folder.

## Next step

A real text buffer (`ropey`) so Source mode can **edit and save**: cursor,
selection, undo/redo, `Ctrl+S`, and the dirty marker on tabs (the `•` is
already wired to `Document::dirty`).

Build it around a single transaction-based edit API (one undo step per
transaction, selections as byte ranges, `Enter`/`Tab` as overridable actions),
so markdown commands and lint auto-fix can plug in later without a rewrite. See
[Editing commands, lint and auto-fix](architecture.md#editing-commands-lint-and-auto-fix).

After that, following the [roadmap](architecture.md#roadmap): the fast markdown
preview, markdown commands, lint and auto-fix, then the terminal, the git
panel, and Live mode.
