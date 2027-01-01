# Architecture

The big picture: goal, technology choice, crates and their rules. Which
doc covers what: the table in `AGENTS.md`.

## Goal

A markdown-first editor that keeps what VS Code does best for `.md` files and
what Zed does best as an app:

- **From VS Code:** two ways to view the same file, switched inside the same tab:
  - **Source**: the raw text.
  - **Visual**: polished rendered markdown you edit in place. The markup (`**`, `#`,
    `[]()`, ...) appears only when the cursor is next to it or while you
    edit it, like Obsidian. A lock (shortcut + small button), on when a
    file opens, makes it read-only, to read without accidental edits.
- **From Zed:** snappy, low RAM, small disk footprint, with toggleable side and
  bottom panels for the folder tree, git and terminals.
- Reads other text formats too: txt, yaml, json, toml, ...

## Principles

Decided 2026-12-19, in this order of weight:

1. **Efficient**, above all the markdown core: parsing, then rendering,
   then lint, then fixes. CPU, memory and latency are measured
   ([performance.md](performance.md)), not guessed.
2. **Modular:** features are crates behind small APIs; the core crates
   are portable ([portability.md](portability.md)); panels are Cargo
   features.
3. **Maintainable, one coherent design:** no patchwork of fixes over a
   poor base. When a design stops fitting, rewrite that part, aiming for
   less code (`docs/history/core-redesign.md`).
4. **Fast over readable in the core, readable everywhere else.** In the
   core crates, when both can't be had, the faster or lighter code wins:
   with a comment saying why, behind a clear API, tested against the
   plain version, listed in [performance.md](performance.md#fast-code-and-its-readable-alternative). Elsewhere
   (panels, workspace, settings) readability wins.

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
| Tabs, buttons, theme, virtual lists | `gpui-component` (via `gpui-kit`) | in use |
| Terminal | `alacritty_terminal` (Zed's terminal uses it too) | in use |
| Git | the `git` program for everything (`panel_git/src/git.rs`): a commit needs it for hooks and signing, and `gix` would add many crates | in use |
| Text editor (Source mode) | `gpui-component`'s `EditorState` / `Editor` (rope via `ropey`, undo, selections, search, diagnostics, code actions) | in use |
| Markdown parsing | `pulldown-cmark` (gives source ranges), re-parsed around edits by our own code | in use |
| Highlighting for txt/yaml/json/... | tree-sitter grammars (through `gpui-kit`) | in use |
| File watching | `notify` (`mdi_core::FolderWatcher`) | in use |
| Comparing texts by line | `similar` | in use |

**Caveats:**

- GPUI's documentation is thin and its API still changes. You learn it by
  reading Zed's source and the `gpui-component` source. Zed's own `editor`,
  `terminal_view` and `git_ui` crates are GPL-3.0-or-later like us, but tightly tied to Zed's
  workspace code: port code from them, don't depend on them. GPUI
  itself comes through `gpui-kit`, which runs on Zed's published `gpui`
  0.3 crates (Apache-2.0).
- `gpui-kit` (since 0.13) needs **Rust 1.100 or newer**.

## Two modes in one tab

Each tab holds one `Document` (path, file kind, editor state, dirty flag;
see [editor.md](editor.md)) and a
`ViewMode` (`Visual` | `Source`). Switching mode swaps the view
drawn over the same document, so unsaved edits, undo history and the tab itself
stay put. Only markdown files get Visual; other text files open in
Source. Visual's page is drawn by `mdi_markdown_view` ("the view"); what
edits in it when unlocked is `main_area/src/visual_edit.rs`.

Switching keeps your place, by block (`main_area/src/place.rs`): the view
gives and takes byte offsets in the source (`place`, `follow`).

## Crate layout

```
md-interface/
├── Cargo.toml              # workspace
├── app/                    # binary `mdi`: main(), keymap, Workspace view (wiring,
│                           # docks, status bar), help palette, icons
└── crates/
    ├── shared/             # app-agnostic helpers: file kinds, JSONC, UI helpers
    ├── core/               # crate `mdi_core`: actions, Dock + Panel trait,
    │                       # Document, ViewMode, events, Settings
    ├── main_area/          # tabs, mode switcher, views (source/visual), links,
    │                       # the tab's view, outline feed, lint + problems, commands
    ├── text/               # crate `mdi_text`: Edit, Transaction (no deps)
    ├── markdown/           # crate `mdi_markdown`: parser, block model,
    │                       # incremental re-parse, commands
    ├── lint/               # crate `mdi_lint`: lint rules + fixes on the parse
    ├── markdown_view/      # crate `mdi_markdown_view`: the view (GPUI)
    ├── search/             # crate `mdi_search`: folder search, no index (no UI)
    ├── spell/              # crate `mdi_spell`: spelling mistakes (no UI)
    ├── speech/             # crate `mdi_speech`: reading aloud, dictation (no UI)
    ├── panel_search/       # its panel
    ├── panel_tree/         # folder tree
    ├── panel_outline/      # headings of the active file
    ├── panel_git/          # git panel
    └── panel_terminal/     # terminal panel
```

### Dependency rules

```
app ──► main_area, panel_* ──► mdi_core ──► shared ──► gpui-kit
main_area ──► mdi_markdown_view ──► mdi_markdown ──► mdi_text
main_area ──► mdi_markdown   └──► gpui-kit
main_area ──► mdi_lint ──► mdi_markdown, mdi_text
main_area ──► mdi_spell ──► mdi_markdown
main_area ──► mdi_search
panel_outline ──► mdi_markdown
mdi_core ──► mdi_text
panel_search ──► mdi_search
app ──► mdi_speech
```

- **`shared`** knows nothing about the app. Generic, reusable code only: pure
  functions, small widgets, utilities.
- **`core`** (crate name `mdi_core`, because a crate called `core` would shadow
  Rust's built-in `core`) holds the app's contracts and state types: actions,
  the `Panel` trait, `Dock`, `Document`, `ViewMode`, events.
- **Feature crates** (`main_area`, `panel_*`) depend only on `core`,
  `shared` and library crates, **never on each other**.
- **`mdi_markdown`** (folder `crates/markdown`) is a library crate, not a
  feature: markdown logic with no UI (parser, block model, incremental
  re-parse, commands). Any feature crate may use it. It depends only on `mdi_text`,
  `pulldown-cmark`, `sum_tree` (Zed's, a plain data structure) and `rayon`, never on GPUI or `mdi_core`, so other editors can reuse
  it ([portability.md](portability.md)); a test enforces this.
- **`mdi_lint`** (folder `crates/lint`): markdownlint-compatible rules
  and fixes, reading `mdi_markdown`'s `Parsed`. Depends only on
  `mdi_markdown`, `mdi_text`, `memchr` and `saphyr-parser` (a test enforces this): portable too.
- **`mdi_markdown_view`** (folder `crates/markdown_view`): the view,
  a GPUI entity (`MarkdownView`) fed text + edits, styled by a
  `ViewStyle` (no theme reads), emitting `ViewEvent`s; its actions
  and key context are its own. Depends only on `gpui-kit`,
  `mdi_markdown` and `image`, never on `mdi_core`/`shared` (a test enforces this).
- **`mdi_search`** (folder `crates/search`): searches a folder's files
  (query, walk, ranking, excerpts) and makes the new text of a replace
  (`find`, then `replace` if the `fingerprint` is the same; the panel writes
  closed files, open ones go to `MainArea` as `EditOpenFiles`). Depends only on `ignore`, `regex` and
  `memchr`, never on GPUI. Time it with its example `time`.
  `front_values` gives the values the folder's files have for a front matter
  key (read by `mdi_markdown::front_matter::values`, passed in), most used
  first: `main_area` offers them in Visual.
- **`mdi_spell`** (folder `crates/spell`): the spelling mistakes of a `Parsed`,
  suggestions, finding and reading Hunspell dictionaries, the user's words.
  Depends only on `mdi_markdown`, `spellbook` and `whatlang` (a test enforces this). Time
  it with its example `time`.
- **`mdi_speech`** (folder `crates/speech`): runs the speech programs,
  plays what they make, gives them what the microphone hears
  ([speech.md](speech.md)). Knows nothing of the app or GPUI.
- **`mdi_text`** (folder `crates/text`): `Edit` and `Transaction` with no
  dependencies. `mdi_core` re-exports them and adds `TransactionExt::apply`
  (the GPUI part).
- **`app`** is the only place where feature crates meet. It builds the panels,
  puts them in docks, and routes events (for example, the tree emits
  `OpenMatch`, and the app forwards it to the main area).

### External crates

All declared once, in `[workspace.dependencies]` of the root `Cargo.toml`
(checked 2026-12-28, gpui-kit 1.2). Cargo builds each crate once per
version, so a crate gpui-kit already pulls costs nothing; only a crate we
alone use, or a second version of one, adds build time and size.

| Crate | Used by | Why | Also in gpui-kit's tree |
|---|---|---|---|
| `gpui-kit` | all but `mdi_markdown`, `mdi_lint`, `mdi_text`, `mdi_search`, `mdi_spell`, `mdi_speech` | UI | - |
| `pulldown-cmark` | `mdi_markdown` | markdown parser | no (only ours) |
| `sum_tree` (`gpui_sum_tree`) | `mdi_markdown`, `main_area` | block tree | yes, same crate |
| `rayon` | `mdi_markdown` | parallel first parse | yes |
| `image` | `mdi_markdown_view` | decodes the view's images at the size shown | yes |
| `ignore`, `regex`, `memchr` | `mdi_search` (`memchr`: `mdi_lint` too) | file walk with `.gitignore`, matching | yes (`ignore` only at build time) |
| `saphyr-parser` | `mdi_lint` (feature `yaml`) | whether front matter is valid YAML | no (only ours) |
| `spellbook` | `mdi_spell` | reads Hunspell dictionaries; alpha, seen only there; MPL-2.0 | no |
| `whatlang` 0.16 | `mdi_spell` | the language of a text | no (0.17 and later would add a copy of `hashbrown`) |
| `serde_json` | `app`, `mdi_core`, `main_area`, `mdi_speech`, `shared` (tests) | settings (`preserve_order`) | yes |
| `anyhow` | `app`, `main_area` | `main` errors; the editor's hover trait returns it | yes |
| `futures` | `app`, `mdi_core`, `main_area`, `panel_tree`, `panel_git`, `panel_search`, `panel_terminal` | channels to the UI thread; `Shared`: several waiters on one save | yes |
| `notify` | `mdi_core` | files changed by other programs | yes |
| `similar` | `main_area` | comparing texts by line | yes |
| `alacritty_terminal` | `panel_terminal` | the terminal: pty, escape codes, screen | no (only ours) |
| `lsp-types` | `main_area` | the editor's hover pop-up type (footnote notes in the Source) | yes |
| `cpal` | `mdi_speech` | the sound card, the microphone | no (four small crates on Linux) |
| `jiff` | `app` | the date and time in templates | yes |
| `dirs` 6 | `mdi_core`, `mdi_speech` | config folder | yes (7 exists: would add a copy) |
| `dunce` | `shared` | Windows path cleanup | yes |
| `windows-sys` 0.61 | `mdi_core` (Windows) | `ReplaceFileW` save | yes (0.101 exists: would add a copy) |
| `libc` | `app` (Linux, glibc), `panel_terminal`, `panel_git`, `mdi_speech` (Unix) | giving freed memory back (`memory.rs`); the programs running in the terminal; stopping a push, a pull or a voice | yes |
| `ureq`, `rustls` | `app` | the images on the web, only there; `ring` rather than `aws-lc-rs`, a long C build | no |
| `trash` | `shared` | the system's trash, for changes discarded and files deleted in the tree; no longer maintained, used in one place (`trash.rs`) | no |
| `embed-resource` | `app` (build) | Windows icon | yes |

Rules: prefer the version gpui-kit already uses (`cargo tree -d` lists
duplicates); don't reach into gpui-kit's hidden re-exports
(`gpui::private`); `mdi_markdown` and `mdi_text` keep their own short
list ([portability.md](portability.md)). Licences: all MIT and/or
Apache-2.0, but `spellbook` (MPL-2.0, only in `mdi_spell`) and, only in `app`, some under `ureq` (`ring`, `rustls-webpki`, `untrusted`: ISC;
`webpki-roots`: CDLA-Permissive-2.0); all compatible with our GPL-3.0-or-later and with the
markdown crates' dual licence ([portability.md](portability.md)).

### Settings

Zed-style, deliberately minimal until the core features exist:

- One hand-edited file, `~/.config/md-interface/settings.json`, located with
  the `dirs` crate (follows `XDG_CONFIG_HOME`; `%APPDATA%` on Windows).
- JSON with comments and trailing commas: `shared::jsonc::strip` turns it into
  strict JSON for `serde_json`.
- `mdi_core::Settings` holds the values and is stored as a GPUI global. Every
  key has a default. Keys are parsed one at a time, so a bad value only resets
  that key, and unknown keys produce warnings instead of errors.
- Warnings go to stderr and to window notifications (`app/src/main.rs`,
  after the window opens): release builds on Windows have no console.
- The `app` crate applies settings (`app/src/theme.rs` maps `theme` to
  gpui-component's light/dark themes).

What the app remembers by itself (the docks' sizes) is not a setting:
`mdi_core::UiState` (`ui_state.rs`) keeps it in `state.json`, next to the
user's `settings.json`. Without that global (tests), nothing is remembered.
A `state.json` that is not valid is put aside as `state.json.bad`.
Each folder's session (`mdi_core::Session`: tabs, docks) is a file in
`sessions/` next to it. `app/src/session.rs` saves it, `MainArea::session`
and `restore` give and take the tabs. A restored tab goes to its place only
when first shown (`TabItem::restored`). In
portable mode, paths on the program's drive are stored relative to it
(`stored_path.rs`). Changing folder
(`app/src/folder.rs`) saves the session, then puts a new `Workspace` in the
window: nothing of the old one is reused. `app/src/windows.rs` lists the windows,
opens and closes them, and quits: each is asked in turn, and one edited
meanwhile (`MainArea::settled`) is asked again. `app/src/instance.rs`: the app
running holds a lock and listens on a local port, with a secret, for what
other `mdi`s are asked to open. `TabItem::id` keeps tabs in the order
they were opened, whichever file is read first.

The file is read again when it is saved.

### Optional panels (Cargo features)

Each panel is a Cargo feature of the `app` crate: `file-tree`, `search`, `outline`,
`git`, `terminal` (all on by default). So are reading aloud and dictation, `speech`, off
by default: on Linux it needs ALSA's headers to build. `cargo build --no-default-features` builds core,
shared and the main area only. The panels' `#[cfg(feature = ...)]` lines
live only in `app/src/workspace.rs` (creating them) and `app/src/keymap.rs`
(their keys), plus `main.rs` for the modules of `speech` and the UI tests of the panels (`app/src/ui_tests.rs`), which is why feature crates must never depend on each other.
Library crates have their own features: `mdi_markdown`'s `gfm` (tables,
task lists, strikethrough, footnotes) and `html` (`<details>`, `<kbd>`,
`<a id>`..., comments hidden), `mdi_lint`'s `yaml` (MDI005), all on by default.

Leaving panels out saves little: most of the build time and binary size is
GPUI. Only the terminal brings a crate of its own (`alacritty_terminal`). Further markdown extensions will be
features of `mdi_markdown` too, like `gfm`.
