# Markdown: parsing, preview, commands, lint

## Parser and extensions

Markdown comes in several flavors, but they overlap. GitHub Flavored Markdown
(GFM) is CommonMark plus a few extensions, and other flavors reuse some of
those (footnotes, for example) and add their own. So the code is split by
**extension**, not by flavor: a `github/` folder next to an `obsidian/` folder
would end up duplicating code.

### Crate (`crates/markdown`, crate name `mdi_markdown`)

Has `commands/`, `model.rs`, `parse.rs` (pulldown-cmark),
`incremental.rs`, `selection.rs`, `anchor.rs` and `lint/`; `extensions/` is planned. The crate name
avoids a clash with the `markdown` crate already in the dependency tree.
Dependencies: only `mdi_text` (edits), `pulldown-cmark`, `sum_tree`
(the parse's storage) and `rayon` (big files parsed on all cores), no GPUI, so
other editors can reuse it ([portability.md](portability.md)).

```
crates/markdown/src/
├── lib.rs            # Flavor, Extensions, public API
├── model.rs          # flat blocks & inline spans, each block with its source range
├── parse.rs          # pulldown-cmark -> model (`Parsed`: blocks + link ref definitions)
├── parallel.rs       # big texts: parse chunks on all cores, join their items
├── blocks.rs         # how `Parsed` is stored (a sum tree) and read: `block`, `blocks`, `marks_in`...
├── incremental.rs    # re-parse a window after edits (`Change`, `Parsed::reparse`)
├── front_matter.rs   # YAML/TOML front matter, only at byte 0
├── lines.rs          # line start/end for commands and lint (`\n` or `\r\n`)
├── selection.rs      # `TextPos` in the rendered text, copy text, words
├── anchor.rs         # `#heading` links: GitHub slugs, `Parsed::find_anchor`
├── commands/         # bold, lists, tables, TOC: (text, selections) -> Transaction
├── lint/             # markdownlint rules -> diagnostics + fixes (feature `lint`)
└── extensions/
    ├── gfm/          # GitHub group (see below)
    ├── html.rs       # allowlisted HTML tags (see "HTML" below)
    ├── math.rs       # low priority
    └── wikilinks.rs  # low priority
```

- **`model`** is the block/inline tree shared by Preview and Live. Every node
  keeps its **source range**. Next to the blocks, `Parsed` keeps **marks**
  (`model::Mark`): each piece of syntax (`**`, a heading, a link url, a
  table pipe...) with its source range, for the Source editor's colors
  ([editor.md](editor.md#syntax-highlighting-our-parser-not-tree-sitter)).
  The incremental re-parse keeps them up to date like the blocks. Live mode needs it to reveal the markup under the
  cursor, and mode switching needs it to keep the scroll position.
- **`parse`** uses `pulldown-cmark` (fast, gives source ranges, no default
  features). The model is **flat** (list items and quoted paragraphs are
  separate blocks with `depth` / `quote` numbers) so the preview list can
  virtualize long lists. The GFM options (tables, task lists, strikethrough)
  are behind the `gfm` feature (default on).
- **Links** keep their url in `Inlines::links` (byte ranges of the
  inline text). Reference links (`[x][label]`) get the definition's url,
  also in a re-parsed window: the definitions outside it are passed in
  with their urls, and a changed url inside it forces a full parse.
- **Selection** in the preview is a pair of `selection::TextPos` (block,
  table cell, byte of the rendered text), so copying is a pure function
  (`Parsed::text_between`) tested on strings; the view only maps mouse
  positions to `TextPos` through GPUI's text layouts.
- **Extensions** hook into the parser and add node types. The views
  (`mdi_markdown_view`, later Live) know how to draw them. A view never depends on which flavor is
  active, only on which node types it gets.
- **A flavor is just a named set of extensions**, e.g.
  `Flavor::CommonMark` (none) or `Flavor::Gfm` (the `gfm` group). It could later
  become a setting (`"markdown_flavor": "gfm"`).

### Extension groups

| Group | Contents | Priority |
|---|---|---|
| base (always on) | CommonMark: headings, paragraphs, emphasis, lists, links, images, code, quotes, HTML shown as text | first |
| `gfm` | tables, task lists `- [ ]`, strikethrough `~~`, autolinks, footnotes, alerts `> [!NOTE]` | right after base |
| `html` | a short allowlist of tags rendered: `<details>`/`<summary>`, comments hidden, `<br>`, `<kbd>`, `<sub>`/`<sup>`, `<a id>` (see below) | right after lint (roadmap step 5) |
| `frontmatter` | YAML block at the top of the file, shown folded | medium |
| `math` | `$inline$` and `$$block$$` | low |
| `wikilinks` | Obsidian-style `[[page]]` and `[[page\|label]]` | low |

Mermaid diagrams and similar ones are out of scope for now; they render as code
blocks.

### HTML: a short allowlist, the rest shown as text

Rendering arbitrary HTML needs a browser engine: out of scope. GitHub also
keeps only an allowlist, so READMEs use few tags. Without the `html` group
(today), HTML blocks are drawn like code blocks and inline HTML like inline
code: nothing is lost, nothing is rendered.

With the `html` group, a small tag scanner of our own (no HTML parser
crate: disk) recognizes these tags inside pulldown-cmark's `Html` /
`InlineHtml` events:

| Tag | Rendering |
|---|---|
| `<details>`, `<summary>`, `<details open>` | foldable section; click the summary to toggle; closed by default (like GitHub), open with `open` |
| `<!-- ... -->` | hidden (TOC markers, `omit from toc`) |
| `<br>` | line break |
| `<kbd>`, `<sub>`, `<sup>` | inline styles (new `Style` bits) |
| `<a id="...">` / `<a name="...">` | a target for `#anchor` links |
| anything else | unchanged: dimmed text, like today |

Later, only when needed: `<img>` (with images), `<p align="center">`.
Nothing is ever executed: `<script>`, `<iframe>`, `<style>` stay text.

**`<details>` in the flat model.** CommonMark ends an HTML block at a blank
line, so a typical section arrives as an HTML block (`<details>` +
`<summary>...</summary>`), normal markdown blocks, then an HTML block
`</details>`. The markdown inside is already parsed; the parser only adds:

- a `details` nesting count on each block (like `quote`), and a
  `Summary` block kind carrying the title and the `open` default;
- unmatched tags (no `</details>`) end the section at the end of the
  document, as GitHub does.

The Preview keeps open/closed state per section (by the summary's source
offset, so it survives edits above it) and skips the blocks of closed
sections in its list. Selection and copy skip hidden blocks.

**Incremental re-parse:** a section crosses blank lines, so a "safe point"
(top-level block after a blank line) inside an open `<details>` is not
safe: its blocks' `details` count depends on what came before. Either
grow the window past the matching `</details>` (like unclosed code fences
today), or store the nesting count at each safe point and start the window
with it. Decide when building it; tests: an edit inside a section, adding
or removing `<details>` / `</details>`, nested sections.

**Live mode** shows the raw tags near the cursor, like other markup, and
renders the section elsewhere.

### Compile-time options

Like the panels, each group except base is a Cargo feature of the `markdown`
crate (`gfm`, `frontmatter`, `math`, `wikilinks`). The `app` crate passes them
through (e.g. `app` feature `markdown-gfm = ["markdown/gfm"]`), so a build with
only CommonMark is possible. `gfm` will be on by default.

## Preview: staying fast on big files

Zed's markdown preview lags on large files. Two design choices from day one
avoid that:

1. **Virtualization:** split the document into blocks (heading, paragraph,
   list, code block, table, ...) with known or estimated heights. Only lay out
   and paint the blocks in the viewport.
2. **Incremental parsing:** on each edit, re-parse only the affected region and
   update only the blocks that changed. Never re-parse the whole document.

The Source editor already lays out only visible lines (see
[editor.md](editor.md)). The Preview (`crates/markdown_view`, crate `mdi_markdown_view`)
does point 1: GPUI's `list` (variable heights, measures only what it
shows). Point 2 is `incremental.rs`:

- `Change` keeps the unchanged prefix/suffix since the last parse (the same
  trick as the dirty marker), updated from the editor's edit events.
- The window starts and ends at **safe points**: a top-level block (no list,
  no quote) at column 0 right after a blank line. Lists, quotes and
  paragraphs can't run past such a point, so its parse doesn't depend on
  what comes before. Unclosed code fences / HTML blocks can: if a block of
  the window reaches its end, the window grows to the next safe point.
- Link reference definitions (`[x]: url`) aren't blocks but affect links
  anywhere: the window is parsed knowing the labels defined outside it
  (pulldown-cmark's broken-link callback), and if the labels defined inside
  it change, it gives up and the caller parses the whole text.
- The new blocks replace the old window's; later blocks are not touched
  (stored in a sum tree, positions relative to their block: `blocks.rs`),
  and `ListState::splice` keeps the measured heights of the others.
- Tests apply thousands of inserts/deletions to a sample document and
  compare with a full parse.

## Commands, lint and auto-fix (goal)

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
  linter written in Rust. Used as an **external program** when installed
  (see [Lint](#lint-own-rules-rumdl-when-installed)), not as a library.

All three are MIT-style projects, but we still only reuse ideas and rule
definitions, not code, unless we take a crate as a dependency.


The editor-side requirements (one edit API, one undo step per command, ...)
are in [editor.md](editor.md#requirements-from-markdown-commands-and-lint).

### Where the code goes

- **Commands are pure functions** `(text, selections) -> Transaction`, in the
  planned `markdown` crate (`commands/`). They need no UI, so they are unit
  tested on strings.
- **Lint rules** return diagnostics, each with an optional fix (a
  `Transaction`). Ours live in `mdi_markdown` (`lint/`, Cargo feature
  `lint`); the rumdl engine (a process call) goes in `mdi_core`.
- **Lint runs off the UI thread**, debounced after typing stops, and on save.
  Results for an old version of the text are dropped.
- **Config:** read the project's `.markdownlint.json` / `.markdownlint.jsonc`
  so the rules match CI and other editors (rumdl reads it too, plus its
  `.rumdl.toml`); a `"lint"` key in `settings.json` can turn linting off.
- `main_area` only draws diagnostics and maps keys to commands.
- **Code blocks** (idea, after the markdown rules): check only blocks whose
  text changed (cache results by a hash of the block). JSON / TOML / YAML:
  a parse check with small Rust crates (JSONC is in `shared`). Code
  languages: optional external tools if installed (`ruff`, `biome`,
  `shellcheck`, set per language in `settings.json`), text on stdin, errors
  mapped back to the file. Not linters embedded as libraries (huge builds,
  no stable API), not language servers (too heavy for snippets). Blocks are
  fragments: keep syntax/style rules, drop "undefined name" kinds.

### Lint: own rules, rumdl when installed

**Updated 2026-12-19:** rumdl is the yardstick, not a dependency. Our
linter aims to handle, in time, every case rumdl does (markdownlint's
rules plus rumdl's own) and their fixes. It moves to its own crate,
`mdi_lint` ([core-redesign.md](core-redesign.md#stage-3-lint-on-the-shared-parse-in-its-own-crate)).
We keep markdownlint's IDs, aliases and config files (rumdl reads them
too), but drop compatibility with rumdl wherever it would constrain our
design. The rumdl engine below is optional and not planned for now.

Decided 2026-12-16. rumdl as a library was ruled out: ~420k lines, heavy
non-optional dependencies (`clap`, `oxc_parser`, `toml_edit`, `schemars`,
`ignore`...), a 0.x CLI-first API, and `mdi_markdown` must stay light.

- **Default engine: our rules**, markdownlint-compatible: same IDs, aliases
  and tags (`MD009` / `no-trailing-spaces` / `whitespace`), same default
  options and fixes, same config keys. Not all ~50 rules: a missing rule is
  just not checked.
- **rumdl engine** (to build), used when installed and enabled; our rules
  otherwise, and when it fails or its output can't be read. Setting:

  ```jsonc
  "lint": { "enabled": true, "rumdl": "auto" } // "auto" | "off" | "<path to rumdl>"
  ```

  It runs `rumdl check --stdin --stdin-filename <name> --output-format json`
  in the file's folder (so it finds the project's config). The JSON gives
  line, column, rule, message, and for fixable ones `fix.range`
  (`start`/`end` bytes of the text sent, BOM and CRLF included) +
  `replacement` + `additional_edits`: one `Transaction` per fix. On
  Windows, start it with no console window. A process per run costs a few
  ms, fine after the typing debounce; `rumdl server --stdio` (LSP) later
  if needed. The status bar names the engine in use.
- Both engines sit behind one interface (text in, diagnostics with fixes
  out), so the UI never knows which one ran.

**Done** (`mdi_markdown::lint`): `lint(text, &Config) -> Vec<Diagnostic>`,
`fix_all(&[Diagnostic]) -> Transaction` (one undo step; fixes touching the
same text as a wider one are left to the next run), `Config::set(key, on)`
for `.markdownlint.json` keys (`default`, ID, alias, tag;
case-insensitive). Rules: MD001, MD009 (2 spaces allowed: `br_spaces`),
MD010 (code blocks too, tab -> 1 space; no fix in code and HTML blocks, unlike markdownlint: B17), MD012, MD018, MD019, MD022,
MD032, MD040, MD047. The rules read their own pulldown-cmark pass
(`lint/doc.rs`), not `Parsed`, which drops list boundaries and fence info.

**Wired to the app** (`main_area/src/lint.rs`): debounced background run,
results pushed into the editor's built-in diagnostics (gpui-component
`DiagnosticSet`: squiggle + hover popover; the editor clears them on each
edit). A later edit cancels a pending run, so results always match the
text. Config keys come from `mdi_core::markdownlint` (nearest
`.markdownlint.jsonc`/`.json`, keys in file order: serde_json
`preserve_order`). Fix one captures the editor's `ToggleCodeActions`
(`Ctrl+.`); its code-action menu needs `lsp_types::CodeAction`, which
gpui-component does not re-export.

**Not yet:** rule options (`br_spaces`, `maximum`...; an options object
only turns the rule on), headings/lists inside block quotes and list items
for MD022/MD032, in-file comments (`<!-- markdownlint-disable MD033 -->`),
`.markdownlint.yaml` and `extends`. Front matter is skipped, as in
markdownlint (B13, 2026-12-19).

### Done so far

`commands::{toggle_bold, toggle_italic, toggle_task}`. Each takes the text
and one selection; tests use `|` / `«...»` notation
(`commands::test_util::run`). `MainArea::run_command` reads the active
editor's text and selection, runs the command and applies the transaction.

### Keys: `Ctrl+B` and key contexts

`Ctrl+B` toggles the left dock (like Zed and VS Code) and is also the usual
"bold" shortcut. As in VS Code with Markdown All in One, GPUI key contexts
decide: the Source view of a markdown file is wrapped in the
`MarkdownEditor` context (`main_area::MARKDOWN_CONTEXT`), and the bindings in
`app/src/keymap.rs` with that context win there, since GPUI prefers the
deepest matching context. App-wide bindings use the `Workspace` context, not
`None`: GPUI counts a context-less binding as matching at the deepest level,
so it would beat every context-specific one. Elsewhere `Ctrl+B` toggles the dock (also
`Ctrl+Shift+E`). Check new shortcuts against `Input`'s own bindings
(`gpui-base` `input/base/state.rs`). Preview and Live will need the same
context once they edit.
