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
4. **Markdown commands:** bold/italic/... shortcuts, list continuation, table
   insert/format, TOC. They need only the edit API. Bold, italic,
   strikethrough, inline code, toggle task, heading up/down, list
   continuation on `Enter`, `Tab`/`Shift+Tab` on list items, renumbering
   ordered lists, table format and cell navigation, TOC *(done)*. Then: code review checkpoint
   ([code-review.md](code-review.md)).
5. **Lint and auto-fix:** own markdownlint-compatible rules by default,
   rumdl as an external program when installed and enabled
   ([decision](markdown.md#lint-own-rules-rumdl-when-installed)). First
   rules and fix-all, `.markdownlint.json` reading, lint off the UI thread
   with diagnostics in Source view, fix one / fix all *(done)*. Then: the
   `"lint"` setting, the rumdl engine, more rules.
   Then **HTML allowlist** (`html` extension group,
   [markdown.md](markdown.md#html-a-short-allowlist-the-rest-shown-as-text)):
   foldable `<details>`/`<summary>` and hidden comments first, then
   `<br>`, `<kbd>`, `<sub>`/`<sup>`, `<a id>`. Before Live mode, which
   must handle folded sections too.
   **Outline panel** (alongside step 5; like Obsidian's), crate
   `panel_outline`, feature `outline`:
   1. The headings of the active markdown file, indented by level, in the
      left dock (`Ctrl+Shift+O`). Click: Source puts the cursor on the
      heading, Preview scrolls to it. Built off the UI thread after typing
      stops; switching tabs shows that tab's list. *(done)*
   2. Collapse/expand a heading's children (chevron), collapse/expand all,
      and highlight the section the cursor (Source) or the scroll position
      (Preview) is in, keeping it in view.
   3. A filter field (search icon), keyboard navigation (`Up`/`Down`,
      `Enter`, `Left`/`Right` to fold), and a right dock so it can sit on
      the right as in Obsidian.
   4. Later: drag a heading to move its section, promote/demote a section
      (`HeadingUp`/`HeadingDown` on the whole section), Live mode.
6. **Terminal panel:** `alacritty_terminal`. Let `F1`/`Ctrl+Shift+P` (help
   palette) and the dock keys through instead of sending them to the shell.
7. **Git panel:** `gix` status/diff, stage/unstage, commit.
8. **Live mode:** built on the block model from step 3, reusing the
   preview crate `mdi_markdown_view` ([portability.md](portability.md)).
   First: code review checkpoint.

Later: more ways to close a tab (only `Ctrl+W` today): a `×` button on
each tab (a `•` dot while modified, `×` on hover), middle-click, a tab
context menu (Close, Close Others, Close to the Right, Close Saved, Close
All), and reopen the last closed tab (`Ctrl+Shift+T`); right-click
context menus on the panels (file tree, git, terminal), the tab bar and
the editor/preview (cut/copy/paste, markdown commands, ...);
drag-to-resize docks, file watching (size+mtime first, then an
xxh3 hash of the content to ignore same-content changes and our own saves), saved layout and open tabs, scroll
sync between modes, settings reload on save, multiple cursors, find/replace,
low-priority markdown extensions (`math`, `wikilinks`); help palette:
list commands without a shortcut (a hand-written list, the step to a
full command palette).

Windows (builds via CI, not yet run by hand):
- Run the app on Windows and review: window, IME, dialogs, DPI scaling.
- `main()` errors (e.g. a bad path argument) are invisible in Windows
  release builds (no console): show them in a message box.
- Terminal panel (step 6): default shell `pwsh`/`cmd.exe`, not `$SHELL`.
- Packaging: app icon and version info in the `.exe` (`embed-resource`),
  then an installer or a zip.

Current state and the immediate next step: [status.md](status.md).
