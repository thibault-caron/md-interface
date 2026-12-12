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
| Text buffer | `ropey` | planned |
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
2. **Basic features:** folder tree *(done)*, Source view *(read-only,
   virtualized)*. Next: rope buffer, editing, saving, syntax highlighting.
3. **Markdown preview:** create `crates/markdown` (CommonMark base, then the
   `gfm` group) and our own virtualized, incrementally parsed block renderer,
   replacing the temporary `TextView`.
4. **Terminal panel:** `alacritty_terminal`.
5. **Git panel:** `gix` status/diff, stage/unstage, commit.
6. **Live mode:** built on the block model from step 3.

Later: drag-to-resize docks, file watching, saved layout and open tabs, scroll
sync between modes, settings reload on save, low-priority markdown extensions
(`math`, `wikilinks`).
