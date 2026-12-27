# Roadmap

1. **Shell:** window, `core`, docks with toggleable panels, tabs, optional
   panels at build time, dark theme, minimal `settings.json`. *(done)*
2. **Basic features:** folder tree *(done)*, Source view editing and saving
   *(done)*. Unsaved-changes prompts, undo-aware dirty marker, "Saved"
   feedback *(done)*. Markdown syntax highlighting in Source, from our
   own parser *(done;
   [why not tree-sitter](editor.md#syntax-highlighting-our-parser-not-tree-sitter))*.
   Later: folding heading sections and code blocks (same hook).
3. **Markdown preview:** create `crates/markdown` (CommonMark base, then the
   `gfm` group) and our own virtualized, incrementally parsed block renderer,
   replacing the temporary `TextView`. Parser, flat block model,
   virtualized renderer, incremental re-parse, selection/copy, clickable
   links and keyboard scrolling *(done)*. Idea: a hash per block (`xxhash-rust`,
   already in the dependency tree) to reuse parsed/laid-out blocks across edits.
   Then **images** (`![alt](src)`, local paths first, then URLs) in
   Preview, later Live (decided 2026-12-25) *(done:
   [features.md](features.md#images-preview))*: size from the file header
   first (the row gets its height before decoding), width capped at the
   text column, decoded off the UI thread at no more than the column
   width in device pixels (not again when the window narrows), alt text
   as caption, title as tooltip.
   Click to open at full resolution *(done)*; in Live mode the same corner
   button, as a click there places the cursor.
   Later: URLs (HTTP client + disk cache), reload on file change,
   `![[pic.png]]` embeds, `<img>`. Formats: PNG, JPEG,
   GIF, WebP, SVG come with GPUI (the `image` crate with those features
   and `usvg` are already built). JPEG XL needs a decoder: `jxl-oxide`
   (pure Rust). AVIF (AV1) too: the `image` crate's `avif-native` feature
   uses the C library dav1d (a system dependency); a pure-Rust port
   (`rav1d`) may do. Check licenses and size before adding them.
   Then **footnotes** (`gfm`) *(done:
   [features.md](features.md#footnotes-preview))*: superscript references,
   notes drawn in place, click to go and come back, the note in a pop-up
   on hover (Preview and Source). Later from `gfm`: alerts
   (`> [!NOTE]`), each as a parser option, a model type and its own
   module like `footnotes.rs`.
4. **Markdown commands:** bold/italic/... shortcuts, list continuation, table
   insert/format, TOC. They need only the edit API. Bold, italic,
   strikethrough, inline code, toggle task, heading up/down, list
   continuation on `Enter`, `Tab`/`Shift+Tab` on list items, renumbering
   ordered lists, table format and cell navigation, add and delete rows and columns (`+` buttons on hover in Live: not yet), TOC, insert a footnote (`Ctrl+Alt+F`) *(done)*. Then: code review checkpoint
   ([code-review.md](code-review.md)).
5. **Lint and auto-fix:** own markdownlint-compatible rules by default,
   rumdl as an external program when installed and enabled
   ([decision](commands-and-lint.md#lint-own-rules-rumdl-when-installed)). First
   rules and fix-all, `.markdownlint.json` reading, lint off the UI thread
   with diagnostics in Source view, fix one / fix all, fix all off the
   UI thread *(done)*. Then: the **core redesign**
   ([core-redesign.md](core-redesign.md): own diagnostics store, flat
   storage, lint in `mdi_lint` on the shared parse, lazy inlines), lint user-level
   rule defaults and fix on save *(done)*, then more rules, aiming at every case rumdl handles
   ([decision](commands-and-lint.md#lint-own-rules-rumdl-when-installed)): first MD024/MD025 (duplicate headings, one H1) *(done)*, MD031/MD058
   (blank lines around fences and tables) *(done)*, MD034 (bare URLs), MD051
   (broken `#anchor` links, reusing `anchor.rs`) *(done)*, MD013 (line length,
   needs rule options) *(done)*, 20 style rules and `markdownlint-disable`
   comments *(done)*, the last 16 markdownlint rules *(done)*. Also: the problem count in the status bar (click:
   next problem) *(done)*. No problems panel (decided 2026-12-25): the
   count, `F8` and the fixes cover one file; only with a folder-wide
   lint (every file's problems listed), if wanted later.
   Then **HTML allowlist** (`html` extension group,
   [parser.md](parser.md#html-a-short-allowlist-the-rest-shown-as-text)):
   foldable `<details>`/`<summary>`, hidden comments, `<br>`, `<kbd>`,
   `<sub>`/`<sup>`, `<a id>` *(done)*. Live mode must handle folded sections too.
   **Outline panel** (alongside step 5; like Obsidian's), crate
   `panel_outline`, feature `outline`:
   1. The headings of the active markdown file, indented by level, in the
      right dock (`Ctrl+Shift+O`), with a status bar button. Click: Source puts the cursor on the
      heading, Preview scrolls to it. Built off the UI thread after typing
      stops; switching tabs shows that tab's list. *(done)*
   2. Collapse/expand a heading's children (chevron) *(done)*,
      collapse/expand all, and highlight the section the cursor (Source) or the scroll position
      (Preview) is in, keeping it in view *(done)*.
   3. A filter field (search icon), keyboard navigation (`Up`/`Down`,
      `Enter`, `Left`/`Right` to fold).
   4. Later: drag a heading to move its section, promote/demote a section
      (`HeadingUp`/`HeadingDown` on the whole section), Live mode.
   **Same place when switching modes**: done (`main_area/src/place.rs`),
   by block, only at the switch. No split view: switching (and later Live
   mode, which should keep the place too) serves that need with the whole
   width.
   **Resizable docks:** drag an edge, sizes kept between launches
   (`core/src/dock.rs`, `ui_state.rs`) *(done)*; per folder once sessions
   exist. Our own handle, not gpui-component's `resizable`: that one owns
   the whole row's layout and rescales every panel with the window.
   **Markup colors in the Preview** (`"preview_colors"`) *(done)*: Live
   mode must use them too (`PreviewStyle::colors`).
   **Search and replace** (decided 2026-12-27; Zed's is tied to its
   workspace, so not ported):
   1. In the file: gpui-kit's own panel in Source, `Ctrl+F` / `Ctrl+H`
      *(done)*. To propose upstream: regex, and case ignored on accented
      letters (`é`/`É`; ASCII only today).
   2. In the folder, read-only: engine `crates/search` (`mdi_search`, no
      GPUI), `panel_search` in the left dock, `Ctrl+Shift+F` *(done:
      [features.md](features.md#search))*. No index, unlike Obsidian's
      Omnisearch (its whole index is in memory and reloaded at startup).
   3. Replace in the folder: after "Background file load and save" below.
      Open files change through the editor (undo works); closed ones with
      our safe save, after a preview of the changes, as they have no undo.
   4. In the Preview: with Live mode, which needs the same map from drawn
      text to the source.
   5. If missed: typing mistakes accepted (`bugdet`), regex and match case,
      a file's results folded, the selected text as the search.
6. **Terminal panel:** `alacritty_terminal`. Let `F1`/`Ctrl+Shift+P` (help
   palette) and the dock keys through instead of sending them to the shell.
   **Bottom or right** (asked 2026-12-27; for AI agents such as Claude
   Code or OpenCode, which want height):
   - "Move terminal" action, also in its right-click menu: takes the
     panel out of one `Dock` and adds it to the other (`remove_panel`, new;
     `add_panel` exists). The view is the same entity, so the shell keeps
     running. The status bar button and toggle key follow by themselves:
     they are built from each dock's panels. Place kept in `state.json`.
   - The right dock's size becomes one per panel: 260 px suits the outline,
     an agent needs ~80 columns (~640 px). Its 40% limit (`fit`) must be
     raised for the terminal.
   - One panel shows per dock: a terminal on the right hides the outline.
     Accepted at first; two stacked panels if it is missed.
   - What agents need from the terminal itself: resize sent to the shell,
     full-screen mode, 24-bit colors, mouse, bracketed paste, links,
     `Shift+Enter` (kitty keyboard protocol), several terminals as tabs.
   - **File watching first or together** (below): an agent edits the open
     files, and today the tab would keep the old text and save over it.
   About 100-150 lines for the move, once the terminal exists.
7. **Git panel:** `gix` status/diff, stage/unstage, commit.
8. **Live mode:** one view with the Preview: markup hidden unless the
   cursor is next to it or it is being edited, a lock (shortcut + button)
   for read-only ([core-redesign.md](core-redesign.md#later-one-view-for-live-and-preview)).
   Built on the block model from step 3 ([portability.md](portability.md)).
   *(done, limits in [features.md](features.md))*

9. **Speech** (optional, asked 2026-12-27): read aloud, then dictation,
   with local engines run as separate programs (Calibre's voice works,
   tested): [speech.md](speech.md). After Live mode; dictating to an agent
   needs the terminal.

**Background file load and save** (before file watching and saved
tabs below; decided 2026-12-19). Today `Document::load`/`save` read,
decode, encode, write and flush on the UI thread: a few ms here, but
seconds on a slow USB stick, a network drive or a sleeping hard drive,
and a hang if a network drive goes away. Adds a loading tab state, a
pending-save state (saves in order, quit waits), and the saved snapshot
that the file watcher needs to ignore our own saves and to warn before
overwriting a file changed on disk. Also serves reopen-closed-tab and
autosave. UI tests: close a tab while it loads, type during a save. The
split into plain I/O and editor parts comes first.

**Sessions: one per folder, several windows** (decided 2026-12-25; after
background load/save). A session is a folder with its open tabs (order,
active one, view mode, cursor and scroll per tab) and its docks/panels.
Stored in the config folder next to `settings.json` (one small JSON file
per folder, keyed by its path; nothing written into the notes folders),
saved on tab open/close/switch and on quit; restored when the folder
opens, skipping files that are gone.

- `mdi` with no argument reopens the last session: every window open at
  the last quit, each with its folder's session. `mdi <folder>` or
  `mdi <file>` opens that folder's session (adding the file's tab);
  `mdi .` for the current directory.
- Several windows at once, one folder each, in one process (GPUI handles
  several windows). Opening a folder already open focuses its window.
  "Open Folder" and "Recent Folders" (a key and the help palette) open a
  new window, or switch the current one.
- A second `mdi` launch while the app runs: first its own process (each
  process writes only its windows' sessions); later, hand the folder to
  the running app (single instance), so "last session" stays one list.
- About 300-450 lines (app + `mdi_core`); no change to the parse, lint
  or editor code. Today's state is moved out of the `Workspace` into a
  per-window session first.

Later: more ways to close a tab (only `Ctrl+W` today): a `×` button on
each tab (a `•` dot while modified, `×` on hover), middle-click, a tab
context menu (Close, Close Others, Close to the Right, Close Saved, Close
All), and reopen the last closed tab (`Ctrl+Shift+T`); right-click
context menus on the panels (file tree, git, terminal), the tab bar and
the editor/preview (cut/copy/paste, markdown commands, ...);
file watching (size+mtime first, then an
xxh3 hash of the content to ignore same-content changes and our own saves), settings reload on save, multiple cursors,
low-priority markdown extensions (`math`, `wikilinks`); help palette:
list commands without a shortcut (a hand-written list, the step to a
full command palette).

Status bar, more items (estimates; keep the status bar its own entity so
cursor moves don't redraw the whole workspace):

- Cursor `Ln:Col` in Source (~40 lines; updates on each cursor move).
- Word and character count (~40 lines), computed in the outline's
  off-thread pass after typing stops, not on the UI thread.
- Line ending (`LF`/`CRLF`) and `BOM` of the file (~20 lines; already
  known, kept when saving).
- Remember which docks and panels were open (~80 lines; part of
  sessions, above).

Windows (builds via CI, not yet run by hand):
- Run the app on Windows and review: window, IME, dialogs, DPI scaling.
- `main()` errors (e.g. a bad path argument) are invisible in Windows
  release builds (no console): show them in a message box.
- Terminal panel (step 6): default shell `pwsh`/`cmd.exe`, not `$SHELL`.
- Packaging: app icon and version info in the `.exe` (`embed-resource`),
  then an installer or a zip.

Current state and the immediate next step: [status.md](status.md).
