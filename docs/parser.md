# Markdown parser and Preview

The `mdi_markdown` crate (parse, model, incremental re-parse,
extensions, HTML) and how the Preview stays fast. Commands and lint:
[commands-and-lint.md](commands-and-lint.md).

## Parser and extensions

Markdown comes in several flavors, but they overlap. GitHub Flavored Markdown
(GFM) is CommonMark plus a few extensions, and other flavors reuse some of
those (footnotes, for example) and add their own. So the code is split by
**extension**, not by flavor: a `github/` folder next to an `obsidian/` folder
would end up duplicating code.

### Crate (`crates/markdown`, crate name `mdi_markdown`)

Has `commands/`, `model.rs`, `parse.rs` (pulldown-cmark),
`incremental.rs`, `selection.rs`, `anchor.rs` and `footnotes.rs`; `extensions/` is planned (lint is its own
crate, `mdi_lint`). The crate name
avoids a clash with the `markdown` crate already in the dependency tree.
Dependencies: only `mdi_text` (edits), `pulldown-cmark`, `sum_tree`
(the parse's storage) and `rayon` (big files parsed on all cores), no GPUI, so
other editors can reuse it ([portability.md](portability.md)).

```
crates/markdown/src/
├── lib.rs            # public API
├── model.rs          # flat blocks & inline spans, each block with its source range
├── parse.rs          # pulldown-cmark -> model (`Parsed`: blocks + link ref definitions)
├── parallel.rs       # big texts: parse parts on all cores, join their chunks
├── blocks.rs         # how `Parsed` is stored (sum tree of 32-block chunks) and read: `block`, `blocks`, `marks_in`...
├── html.rs           # `<details>` tags, comments
├── inline_tags.rs    # `<kbd>`, `<sub>`, `<sup>`, `<a id>`
├── incremental.rs    # re-parse a window after edits (`Change`, `Parsed::reparse`)
├── front_matter.rs   # YAML/TOML front matter, only at byte 0
├── lines.rs          # line start/end for commands and lint (`\n` or `\r\n`)
├── selection.rs      # `TextPos` in the rendered text, copy text, words
├── anchor.rs         # `#heading` links: GitHub slugs, `Parsed::find_anchor`
├── footnotes.rs      # find notes and references, next number
├── commands/         # bold, lists, tables, TOC: (text, selections) -> Transaction
└── extensions/
    ├── gfm/          # GitHub group (see below)
    ├── html.rs       # allowlisted HTML tags (see "HTML" below)
    ├── math.rs       # low priority
    └── wikilinks.rs  # low priority
```

- **`model`** is the flat block list (each block with its inlines) shared
  by Preview and Live. Every block keeps its **source range**. Next to the blocks, `Parsed` keeps **marks**
  (`model::Mark`): each piece of syntax (`**`, a heading, a link url, a
  table pipe...) with its source range, for the Source editor's colors
  ([editor.md](editor.md#syntax-highlighting-our-parser-not-tree-sitter)).
  The incremental re-parse keeps them up to date like the blocks. Live mode needs it to reveal the markup under the
  cursor, and mode switching needs it to keep the scroll position.
- **`parse`** uses `pulldown-cmark` (fast, gives source ranges, no default
  features). The model is **flat** (list items and quoted paragraphs are
  separate blocks with `depth` / `quote` numbers) so the preview list can
  virtualize long lists. The GFM options (tables, task lists, strikethrough, footnotes)
  are behind the `gfm` feature (default on).
- **Links** keep their url in `Inlines::links` (byte ranges of the
  inline text). Reference links (`[x][label]`) get the definition's url,
  also in a re-parsed window: the definitions outside it are passed in
  with their urls, and a changed url inside it forces a full parse.
- **Images**: a paragraph holding only images (and spaces) becomes a
  `BlockKind::Image` block with each image's `src`, `alt`, `title` and
  the link around it (`[![ci](b.svg)](url)`). One image keeps its alt text
  in `inlines`, shown as its caption (pandoc's implicit figures); a row of
  them (badges) has none. Images inside text, headings, list items' first
  line and table cells stay alt text.
- **Footnotes** (`gfm`; `footnotes.rs`): a reference `[^1]` is a `Link`
  with `footnote` set (`url` = the label), its text shown as `¹` (or
  `[label]`); a definition is a `BlockKind::Footnote(label)` block (its
  first paragraph) with its other blocks at `depth` + 1, in place.
  pulldown-cmark only makes `[^x]` a reference when the parse holds its
  definition, so the parser also turns the plain `[`, `^x`, `]` it emits
  otherwise into one: a window re-parse and a full parse agree. Next to a
  link's brackets (`[[^1] x](u)`, `[^1](u)`) the definition changes how
  brackets pair: the window is marked `footnote_unsure` and the
  incremental and parallel parses fall back to a full one; so does a
  window whose footnote definitions changed. `Parsed::footnote_blocks`
  gives a note's blocks (both views' hover pop-ups);
  `footnotes::{reference_at, note_markdown}` serve the Source's.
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
keeps only an allowlist, so READMEs use few tags. Without the `html` group,
HTML blocks are drawn like code blocks and inline HTML like inline
code (but `<br>` breaks the line): nothing is lost, nothing is rendered.

With the `html` group, a small tag scanner of our own (no HTML parser
crate: disk) recognizes these tags inside pulldown-cmark's `Html` /
`InlineHtml` events:

| Tag | Rendering |
|---|---|
| `<details>`, `<summary>`, `<details open>` | foldable section; click the summary to toggle; closed by default (like GitHub), open with `open` |
| `<!-- ... -->` | hidden (TOC markers, `omit from toc`) |
| `<br>` | line break |
| `<kbd>`, `<sub>`, `<sup>` | inline styles (`Style::KBD`, `SCRIPT`, `SMALL`) |
| `<a id="...">` / `<a name="...">` | a target for `#anchor` links |
| anything else | unchanged: dimmed text, like today |

Later, only when needed: `<img>` (with images), `<p align="center">`.
Nothing is ever executed: `<script>`, `<iframe>`, `<style>` stay text.

**`<details>` in the flat model** (done, `html.rs`). CommonMark ends an HTML
block at a blank line, so a typical section arrives as an HTML block
(`<details>` + `<summary>...</summary>`), normal markdown blocks, then an
HTML block `</details>`. The markdown inside is already parsed; the parser
only cuts HTML blocks at these tags, into `BlockKind::Details { open }`
(title in its `inlines`), `DetailsEnd`, and `Html` for the text between; a
`<summary>` apart from its `<details>` is `Summary` / `SummaryEnd`. An end
tag after text on its line ends that block.

They are **brackets, with no nesting count on the blocks**: a block does not
know its section, so a parse depends on nothing far above and the
incremental re-parse needs no special case. `Parsed::sections` pairs them
(reads only the chunks that hold some, and the rest of a list item or quote
around one) and finds titles further down. Not closed: to the end of the
list item, quote or document.

The Preview (`markdown_view/src/folds.rs`) has one list row per *shown*
block and maps rows to blocks; what the user opened follows its section
through edits. Copy skips hidden blocks; links and the outline open the
sections around their target.

**Inline tags** (`inline_tags.rs`): an opening tag is added as text; its
closing tag removes it and styles what is between, so an unclosed one stays
text. GPUI cannot shift the baseline or change the size inside a text, so
`<sub>`/`<sup>` become Unicode characters (x², H₂O: `SCRIPT`) when every
character has one and there are at most 12; else the text is dimmed
(`SMALL`). Heading ids use the characters as written (`#h2o`).

**Anchor targets**: any tag's `id`, or `<a name>`, kept with its offset in
the chunks like link definitions. `Parsed::find_anchor` tries headings
first. `<a id>` without `href` is not shown.

**Comments** stay `Html` blocks (`Block::is_blank`: lint and the TOC read
them), drawn with no height; in a text they are dropped.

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
- A footnote definition at column 0 after a blank line is a safe point too
  (as a start, only when another block starts between it and the edit), so
  a long list of notes is not one window. Its block's range starts at
  `[^label]:`.
- Link reference definitions (`[x]: url`) aren't blocks but affect links
  anywhere: the window is parsed knowing the labels defined outside it
  (pulldown-cmark's broken-link callback), and if the labels defined inside
  it change, it gives up and the caller parses the whole text.
- The new blocks replace the old window's; later blocks are not touched
  (stored in a sum tree of chunks, positions relative to their chunk:
  `blocks.rs`; the one or two chunks the window touches are rebuilt),
  and `ListState::splice` keeps the measured heights of the others.
- Tests apply thousands of inserts/deletions to a sample document and
  compare with a full parse.
