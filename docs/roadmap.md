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
   Visual mode (decided 2026-12-25) *(done:
   [features.md](features.md#images-visual))*: size from the file header
   first (the row gets its height before decoding), width capped at the
   text column, decoded off the UI thread at no more than the column
   width in device pixels (not again when the window narrows), alt text
   as caption, title as tooltip.
   Click to open at full resolution *(done)*; in Visual mode the same corner
   button, as a click there places the cursor.
   Later: URLs (HTTP client + disk cache), reload on file change,
   `![[pic.png]]` embeds, `<img>`. Formats: PNG, JPEG,
   GIF, WebP, SVG come with GPUI (the `image` crate with those features
   and `usvg` are already built). JPEG XL needs a decoder: `jxl-oxide`
   (pure Rust). AVIF (AV1) too: the `image` crate's `avif-native` feature
   uses the C library dav1d (a system dependency); a pure-Rust port
   (`rav1d`) may do. Check licenses and size before adding them.
   Then **footnotes** (`gfm`) *(done:
   [features.md](features.md#footnotes-visual))*: superscript references,
   notes drawn in place, click to go and come back, the note in a pop-up
   on hover (Visual and Source). Later from `gfm`: alerts
   (`> [!NOTE]`), each as a parser option, a model type and its own
   module like `footnotes.rs`.
4. **Markdown commands:** bold/italic/... shortcuts, list continuation, table
   insert/format, TOC. They need only the edit API. Bold, italic,
   strikethrough, inline code, toggle task, heading up/down, list
   continuation on `Enter`, `Tab`/`Shift+Tab` on list items, renumbering
   ordered lists, table format and cell navigation, add and delete rows and columns (also with `+` buttons on hover in Visual), TOC, insert a footnote (`Ctrl+Alt+F`) *(done)*. Then: code review checkpoint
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
   `<sub>`/`<sup>`, `<a id>` *(done)*. Visual mode must handle folded sections too.
   **Outline panel** (alongside step 5; like Obsidian's), crate
   `panel_outline`, feature `outline`:
   1. The headings of the active markdown file, indented by level, in the
      right dock (`Ctrl+Shift+O`), with a status bar button. Click: Source puts the cursor on the
      heading, Visual scrolls to it. Built off the UI thread after typing
      stops; switching tabs shows that tab's list. *(done)*
   2. Collapse/expand a heading's children (chevron) *(done)*,
      collapse/expand all, and highlight the section the cursor (Source) or the scroll position
      (Visual) is in, keeping it in view *(done)*.
   3. A filter field (search icon), keyboard navigation (`Up`/`Down`,
      `Enter`, `Left`/`Right` to fold).
   4. Later: drag a heading to move its section, promote/demote a section
      (`HeadingUp`/`HeadingDown` on the whole section), Visual mode.
   **Same place when switching modes**: done (`main_area/src/place.rs`),
   by block, only at the switch. No split view: switching (and Visual
   mode, which keeps the place too) serves that need with the whole
   width.
   **Resizable docks:** drag an edge, sizes kept between launches
   (`core/src/dock.rs`, `ui_state.rs`) *(done)*, the same for
   every folder. Our own handle, not gpui-component's `resizable`: that one owns
   the whole row's layout and rescales every panel with the window.
   **Markup colors in Visual** (`"visual_colors"`) *(done)*
   (`ViewStyle::colors`).
   **Search and replace** (decided 2026-12-27; Zed's is tied to its
   workspace, so not ported):
   1. In the file: gpui-kit's own panel in Source, `Ctrl+F` / `Ctrl+H`
      *(done)*. To propose upstream: regex, and case ignored on accented
      letters (`é`/`É`; ASCII only today).
   2. In the folder, read-only: engine `crates/search` (`mdi_search`, no
      GPUI), `panel_search` in the left dock, `Ctrl+Shift+F` *(done:
      [features.md](features.md#search))*. No index, unlike Obsidian's
      Omnisearch (its whole index is in memory and reloaded at startup).
   3. Replace in the folder, `Ctrl+Shift+H` *(done:
      [features.md](features.md#search))*. Exact text only, as closed files
      have no undo.
   4. In Visual, which needs the same map from drawn
      text to the source.
   5. If missed: typing mistakes accepted (`bugdet`), regex and match case,
      a file's results folded, the selected text as the search.
6. **Terminal panel:** shells in tabs, at the bottom or on the right *(done:
   [features.md](features.md#what-works))*, with what AI agents need: mouse,
   `Shift+Enter`, links, asking before a running program is ended.
   If missed: two panels stacked on the right (the terminal hides the outline),
   "Move terminal" in a right-click menu.
7. **Git panel:** status, stage/unstage, commit, tree, diff of a file, history,
   fetch/pull/push, discard
   *(done, with the `git` program)*. Then: stage some lines, branches.
   Set aside 2026-12-29, as the terminal is; branches: from the terminal.
8. **Visual mode** (was Live and Preview, one mode since 2026-12-29): markup hidden unless the
   cursor is next to it or it is being edited, a lock (shortcut + button)
   for read-only ([core-redesign.md](core-redesign.md#one-view-for-live-and-preview-done)).
   Built on the block model from step 3 ([portability.md](portability.md)).
   *(done, limits in [features.md](features.md))*

9. **Templates** (decided 2026-12-29): insert a `.md` file of a template
   folder, one for the whole app, given in `settings.json`. Plain Markdown,
   usable by Obsidian if the user has it, but mdi is not tied to it: it
   reads no Obsidian settings, knows no vaults and copies nothing between
   them. No wikilinks: Markdown links, in the front matter too.
   1. *(done)* A command lists the templates and inserts one. `{{title}}` (the
      file's name), `{{date}}`, `{{time}}` filled in, as Obsidian does: so
      `title: "{{title}}"` for pandoc and
      `title-link: "[{{title}}](<./{{title}}.md>)"` need no typing twice.
   2. *(done, YAML)* In a file with front matter: only the keys missing are added, the
      values there and their layout are kept; the rest goes at the cursor.
      One undo step. YAML first, then TOML.
   3. If missed: suggest keys and values used in the folder's files.
10. **Speech** (optional, asked 2026-12-27): read aloud, then dictation,
   with local engines run as separate programs (Calibre's voice works,
   tested): [speech.md](speech.md). *Read aloud and dictation (files,
   terminal): done.*

**Background file load and save**, and asking before overwriting a file
changed on disk: *done* ([editor.md](editor.md)).

**Sessions: one per folder, several windows** (decided 2026-12-25): *done*
([features.md](features.md#what-works)). A single instance too.

## Left, for later

Wanted fairly soon (the user, 2026-12-29): **Everyday use**, **Status bar**,
**Writing** (but the lint) and the **outline**. The rest: if missed. The order
to start with is in [status.md](status.md#next-step). More detail in the
steps above.

**Everyday use**
- Tabs: a `×` button on each (a `•` dot while modified, `×` on hover),
  middle-click, a menu (Close, Close Others, Close to the Right, Close
  Saved, Close All).
- Reopen the last closed tab. `Ctrl+Shift+T` already opens a terminal when
  the keyboard is there: one meaning per place, or another key.
- Right-click menus: panels (file tree, git, terminal), tab bar, editor
  (cut/copy/paste, markdown commands).
- Settings reload on save.
- Help palette: list commands without a shortcut (a hand-written list, the
  step to a full command palette).

**Status bar** (estimates; keep it its own entity, so cursor moves don't
redraw the whole workspace)
- Cursor `Ln:Col` in Source (~40 lines; updates on each cursor move).
- Word and character count (~40 lines), computed in the outline's
  off-thread pass after typing stops, not on the UI thread.
- Line ending (`LF`/`CRLF`) and `BOM` of the file (~20 lines; already
  known, kept when saving).

**Writing**
- Folding headings and code blocks in Source; multiple cursors.
- Alerts (`> [!NOTE]`); `math`. No wikilinks (step 9).
- Search and replace in Visual.
- Lint: the options left and rumdl's own rules
  ([commands-and-lint.md](commands-and-lint.md), "Not yet"), a language
  server ([portability.md](portability.md#the-lint-elsewhere-a-language-server)).

**Panels and features**
- Outline: filter, keyboard, moving or promoting a whole section (step 5).
- Git: stage some lines (step 7).
- Images: URLs, reload on file change, `<img>`, JPEG XL, AVIF (step 3).
- Templates: complete TOML front matter (step 9).
- Speech: choose the microphone, our own reading speed, mark the sentence
  read ([speech.md](speech.md)).

**Big files**
- Memory in Source and Visual, and the scrollbar in Source to measure again
  ([performance.md](performance.md)).

**Windows** (builds via CI, not yet run by hand)
- Run the app on Windows and review: window, IME, dialogs, DPI scaling.
- `main()` errors (e.g. a bad path argument) are invisible in Windows
  release builds (no console): show them in a message box.
- Terminal panel (step 6): check which shell starts by default. Speech: try it.
- Packaging: app icon and version info in the `.exe` (`embed-resource`),
  then an installer or a zip.

**Decided against** (2026-12-29): splitting `lint/src/rules.rs` (moves code,
saves none), and generating the panels' `cfg` lines in `workspace.rs` (harder
to read, for few lines).

Current state and the immediate next step: [status.md](status.md).
