# Architecture & design decisions

## Goal

A markdown-first editor that keeps what VS Code does best for `.md` files and
what Zed does best as an app:

- **From VS Code:** three ways to view the same file, switched inside the same tab:
  - **Preview**: polished rendered markdown.
  - **Source**: the raw text.
  - **Live**: rendered markdown you edit in place. The markup (`**`, `#`,
    `[]()`, ...) appears only when the cursor is next to it, like Obsidian.
- **From Zed:** snappy, low RAM, small disk footprint, with toggleable side and
  bottom panels for the folder tree, git and terminals.
- Reads other text formats too: txt, yaml, json, toml, ...

## Why a standalone app, and not a Zed extension

Zed extensions run in a WASM sandbox with a narrow API: languages (tree-sitter
grammars), language servers, themes, icon themes, snippets, slash commands,
context servers, debug adapters. They **cannot** add custom editors, views,
panels or rendering. So an extension cannot replace Zed's markdown preview or
add a live-preview mode. This is a limit of the extension design, not of effort.

Changing it inside Zed would mean maintaining a fork of a large, fast-moving
codebase, or getting the change accepted upstream.

So: **a standalone Rust app built on GPUI**, the UI framework Zed is built on
(Apache-2.0, published on its own).

(The other route, Tauri + CodeMirror 6, would make the live mode nearly free,
since that is what Obsidian uses. But a webview works against the RAM and speed
goals.)

## Building blocks

| Need | Crate | Status |
|---|---|---|
| UI framework | `gpui`, through the `gpui-kit` facade crate | in use |
| Tabs, buttons, theme, markdown viewer, virtual lists | `gpui-component` (via `gpui-kit`) | in use |
| Terminal | `alacritty_terminal` (Zed's terminal uses it too) | planned |
| Git | `gix` for status/diff; `git` CLI for commit/push, so user hooks and config apply | planned |
| Text editor (Source mode) | `gpui-component`'s `EditorState` / `Editor` (rope via `ropey`, undo, selections, search, diagnostics, code actions) | in use |
| Markdown parsing | `tree-sitter-md` (re-parses only what changed) or `pulldown-cmark` (gives source ranges) | planned |
| Highlighting for txt/yaml/json/... | tree-sitter grammars | planned |
| File watching | `notify` | planned |

**Caveats:**

- GPUI's documentation is thin and its API still changes. You learn it by
  reading Zed's source and the `gpui-component` source. Zed's own `editor`,
  `terminal_view` and `git_ui` crates are GPL and tightly tied to Zed's
  workspace code: use them as a **reference**, not as dependencies.
- `gpui-kit` 0.13 needs **Rust 1.100 or newer**.

## Three modes in one tab

Each tab holds one `Document` (buffer, path, file kind, dirty flag) and a
`ViewMode` (`Preview` | `Source` | `LivePreview`). Switching mode swaps the view
drawn over the same document, so unsaved edits, undo history and the tab itself
stay put. Only markdown files get Preview and Live; other text files open in
Source.

To keep your place when switching, each view converts its scroll position to a
**source line** and back.

## Big files: staying fast

Zed's markdown preview lags on large files. Two design choices from day one
avoid that:

1. **Virtualization:** split the document into blocks (heading, paragraph,
   list, code block, table, ...) with known or estimated heights. Only lay out
   and paint the blocks in the viewport.
2. **Incremental parsing:** on each edit, re-parse only the affected region and
   update only the blocks that changed. Never re-parse the whole document.

The Source view is already virtualized (`uniform_list`, visible lines only). The
Preview currently uses `gpui-component`'s `TextView` as a **temporary**
renderer. It handles the whole document at once and will be replaced by the
block renderer described above.

## Live mode (the hard part)

Obsidian gets this from CodeMirror 6 decorations, inside a browser engine.
Natively it needs a custom text element that:

- draws headings, code blocks and quotes with their own fonts and sizes;
- hides markdown symbols except on the line or node where the cursor is;
- maps cursor and selection positions between the source text and the rendered
  layout.

It is built on the same block model as the Preview, so the Preview comes first.

## Markdown: base and extensions

Markdown comes in several flavors, but they overlap. GitHub Flavored Markdown
(GFM) is CommonMark plus a few extensions, and other flavors reuse some of
those (footnotes, for example) and add their own. So the code is split by
**extension**, not by flavor: a `github/` folder next to an `obsidian/` folder
would end up duplicating code.

### Planned crate (`crates/markdown`, created with the real Preview work)

```
crates/markdown/src/
├── lib.rs            # Flavor, Extensions, public API
├── model.rs          # blocks & inlines, each with its source byte range
├── parse.rs          # CommonMark base parser -> model
├── commands/         # bold, lists, tables, TOC: (text, selections) -> Transaction
├── lint/             # rules -> diagnostics + fixes (feature `lint`)
└── extensions/
    ├── gfm/          # GitHub group (see below)
    ├── math.rs       # low priority
    └── wikilinks.rs  # low priority
```

- **`model`** is the block/inline tree shared by Preview and Live. Every node
  keeps its **source range**. Live mode needs it to reveal the markup under the
  cursor, and mode switching needs it to keep the scroll position.
- **`parse`** handles CommonMark only. It must be able to re-parse a region
  after an edit (see "Big files"). Parser choice, `tree-sitter-md` (built for
  incremental re-parsing) or `pulldown-cmark` (fast, gives source ranges), is
  decided when this crate is created.
- **Extensions** hook into the parser and add node types. The views in
  `main_area` know how to draw them. A view never depends on which flavor is
  active, only on which node types it gets.
- **A flavor is just a named set of extensions**, e.g.
  `Flavor::CommonMark` (none) or `Flavor::Gfm` (the `gfm` group). It could later
  become a setting (`"markdown_flavor": "gfm"`).

### Extension groups

| Group | Contents | Priority |
|---|---|---|
| base (always on) | CommonMark: headings, paragraphs, emphasis, lists, links, images, code, quotes, HTML blocks shown as text | first |
| `gfm` | tables, task lists `- [ ]`, strikethrough `~~`, autolinks, footnotes, alerts `> [!NOTE]` | right after base |
| `frontmatter` | YAML block at the top of the file, shown folded | medium |
| `math` | `$inline$` and `$$block$$` | low |
| `wikilinks` | Obsidian-style `[[page]]` and `[[page\|label]]` | low |

Mermaid diagrams and similar ones are out of scope for now; they render as code
blocks.

### Compile-time options

Like the panels, each group except base is a Cargo feature of the `markdown`
crate (`gfm`, `frontmatter`, `math`, `wikilinks`). The `app` crate passes them
through (e.g. `app` feature `markdown-gfm = ["markdown/gfm"]`), so a build with
only CommonMark is possible. `gfm` will be on by default.

## Editing commands, lint and auto-fix

The long-term goal includes the markdown tooling of these VS Code extensions,
built in:

- [Markdown All in One](https://github.com/yzhang-gh/vscode-markdown):
  shortcuts and commands (bold, italic, strikethrough, inline code, heading
  level up/down, toggle task `- [ ]`, insert/format table, table of contents),
  list continuation on `Enter`, `Tab`/`Shift+Tab` to indent list items,
  renumbering ordered lists, pasting a URL over a selection to make a link.
- [markdownlint](https://github.com/DavidAnson/vscode-markdownlint): lint rules
  `MD001`...`MD0xx` shown as diagnostics (underline + gutter + list), with
  "fix this" and "fix all" for the rules that can be fixed automatically.
- [rumdl](https://github.com/rvben/rumdl): a fast markdownlint-compatible
  linter written in Rust. Candidate to use as a library instead of writing the
  rules ourselves (check its license, its dependency weight, and whether its
  library API is stable before deciding).

All three are MIT-style projects, but we still only reuse ideas and rule
definitions, not code, unless we take a crate as a dependency.

### Source editor: reuse, don't rewrite

Source mode uses `gpui-component`'s code editor rather than our own. It
already has the hard parts (IME, multi-cursor, undo grouping, soft wrap,
search, big files) and hooks we need later: diagnostics with hover popups,
code actions (for "fix this"), range decorations and a highlighter
interface. It comes with `gpui-kit`, so it costs no extra dependency.
`Document` owns the `Entity<EditorState>`; every view of the tab reads the
same one. Live mode still needs its own element (see below), built on the
same text.

Its public API has no "several edits, one undo step" call, so
`Transaction::apply` composes the edits into a single replacement of the span
they cover and sends that. For a "fix all" spread over a big file the span can
be most of the file; that is one string build per command, not per keystroke.

### What this requires from the editor (designed in from the first edit)

These features don't change the order of work, but they constrain how the
text buffer is built, so they are part of the first editing step:

1. **One edit API.** Every change, whether typed, pasted, a formatting
   command or a lint fix, goes through one call such as
   `Document::apply(Transaction)`, where a transaction is a list of
   `(byte range, new text)` edits plus the selection after it. Never mutate
   the rope from elsewhere.
2. **One transaction = one undo step.** "Fix all" or "format table" touches
   many places but must undo with a single `Ctrl+Z`.
3. **Selections as byte ranges** (several possible later for multi-cursor),
   so commands receive and return plain ranges.
4. **Positions that survive edits.** Diagnostics and selections are stored as
   offsets and shifted by each transaction, so they stay on the right text
   until the next lint run.
5. **Overridable keys in the editor.** `Enter`, `Tab` and `Shift+Tab` are
   actions bound in the editor's `Input` key context, so markdown commands can
   replace them with bindings in a more specific context (e.g.
   `"MarkdownEditor > Input"`): list continuation, list indent, moving between
   table cells.
6. **Edit notifications** with the changed range, used by the incremental
   parser, the preview and the linter.

### Where the code goes

- **Commands are pure functions** `(text, selections) -> Transaction`, in the
  planned `markdown` crate (`commands/`). They need no UI, so they are unit
  tested on strings.
- **Lint rules** run on the parsed model (or on rumdl's) and return
  diagnostics, each with an optional fix (a `Transaction`). They live in
  `markdown` (`lint/`) or a separate `lint` crate if rumdl is used, as a Cargo
  feature so a build can leave them out.
- **Lint runs off the UI thread**, debounced after typing stops, and on save.
  Results for an old version of the text are dropped.
- **Config:** read the project's `.markdownlint.json` / `.markdownlint.jsonc`
  (and `.rumdl.toml` if rumdl is used) so the rules match CI and other
  editors; a `"lint"` key in `settings.json` can turn linting off.
- `main_area` only draws diagnostics and maps keys to commands.

### Open decision: `Ctrl+B`

`Ctrl+B` toggles the left dock today (like Zed and VS Code), and is also the
usual "bold" shortcut. Planned answer, as in VS Code with Markdown All in One:
GPUI key contexts. Inside a markdown editor `Ctrl+B` means bold; elsewhere it
toggles the dock (still reachable with `Ctrl+Shift+E`). Same check for
`Ctrl+I`, `Ctrl+Shift+V` and the others when they are added.

## Crate layout

```
md-interface/
├── Cargo.toml              # workspace
├── app/                    # binary `mdi`: main(), keymap, Workspace view (wiring)
└── crates/
    ├── shared/             # app-agnostic helpers: file kinds, JSONC, UI helpers
    ├── core/               # crate `mdi_core`: actions, Dock + Panel trait,
    │                       # Document, ViewMode, events, Settings
    ├── main_area/          # tabs, mode switcher, views (preview/source/live)
    ├── markdown/           # (planned) parser + model + extensions (gfm, ...)
    ├── panel_tree/         # folder tree
    ├── panel_git/          # git panel
    └── panel_terminal/     # terminal panel
```

### Dependency rules

```
app ──► main_area, panel_* ──► mdi_core ──► shared ──► gpui-kit
```

- **`shared`** knows nothing about the app. Generic, reusable code only: pure
  functions, small widgets, utilities.
- **`core`** (crate name `mdi_core`, because a crate called `core` would shadow
  Rust's built-in `core`) holds the app's contracts and state types: actions,
  the `Panel` trait, `Dock`, `Document`, `ViewMode`, events.
- **Feature crates** (`main_area`, `panel_*`) depend only on `core` and
  `shared`, **never on each other**.
- **`app`** is the only place where feature crates meet. It builds the panels,
  puts them in docks, and routes events (for example, the tree emits
  `OpenFile`, and the app forwards it to the main area).

### Settings

Zed-style, deliberately minimal until the core features exist:

- One hand-edited file, `~/.config/md-interface/settings.json`, located with
  the `dirs` crate (follows `XDG_CONFIG_HOME`).
- JSON with comments and trailing commas: `shared::jsonc::strip` turns it into
  strict JSON for `serde_json`.
- `mdi_core::Settings` holds the values and is stored as a GPUI global. Every
  key has a default. Keys are parsed one at a time, so a bad value only resets
  that key, and unknown keys produce warnings instead of errors.
- To add a setting: add the field to `Settings` (with its default), its name
  to `KNOWN_KEYS`, and a line in the `match` in `Settings::parse`.
- The `app` crate applies settings (`app/src/theme.rs` maps `theme` to
  gpui-component's light/dark themes).

Later: reload when the file changes, a command to open the file, show warnings
in the window.

### Adding a panel

1. Create `crates/panel_xxx`, depending on `gpui-kit`, `shared`, `mdi_core`.
2. Implement `Render` and `mdi_core::Panel` (`panel_id`, `title`,
   `default_position`).
3. In `app/Cargo.toml`, add it as an **optional** dependency with a feature
   (`xxx = ["dep:panel_xxx"]`), and add the feature to `default`.
4. In `app/src/workspace.rs`, inside a `#[cfg(feature = "xxx")]` block, create
   it and `add_panel` it to a dock.
5. Optional: add a `ToggleXxx` action in `core/src/actions.rs`, a binding in
   `app/src/keymap.rs`, and its handler in `Workspace::render`, also behind
   `#[cfg(feature = "xxx")]`.

### Compiling only part of the app

Each panel is a Cargo feature of the `app` crate: `file-tree`, `git`,
`terminal` (all on by default). `cargo build --no-default-features` builds core,
shared and the main area only. The `#[cfg(feature = ...)]` lines live only in
`app/src/workspace.rs`, which is why feature crates must never depend on each
other.

Today the panels are tiny, so leaving them out saves little: most of the build
time and binary size is GPUI. That changes once the terminal (`alacritty_terminal`)
and git (`gix`) panels are real. Markdown extensions will work the same way, as
features of a future `markdown` crate (e.g. `gfm`).

## Roadmap

1. **Shell:** window, `core`, docks with toggleable panels, tabs, optional
   panels at build time, dark theme, minimal `settings.json`. *(done)*
2. **Basic features:** folder tree *(done)*, Source view editing and saving
   *(done)*. Next: unsaved-changes prompts, syntax highlighting, using the
   edit API described in
   [Editing commands, lint and auto-fix](#editing-commands-lint-and-auto-fix).
3. **Markdown preview:** create `crates/markdown` (CommonMark base, then the
   `gfm` group) and our own virtualized, incrementally parsed block renderer,
   replacing the temporary `TextView`.
4. **Markdown commands:** bold/italic/... shortcuts, list continuation, table
   insert/format, TOC. They need only the edit API, so the simple ones can
   start right after step 2.
5. **Lint and auto-fix:** decide rumdl vs own rules, diagnostics in Source
   view, fix one / fix all, `.markdownlint.json` support.
6. **Terminal panel:** `alacritty_terminal`.
7. **Git panel:** `gix` status/diff, stage/unstage, commit.
8. **Live mode:** built on the block model from step 3.

Later: drag-to-resize docks, file watching, saved layout and open tabs, scroll
sync between modes, settings reload on save, multiple cursors, find/replace,
low-priority markdown extensions (`math`, `wikilinks`).
