# Portability: reusing the markdown code elsewhere

Goal: once mdi is mostly feature-complete, another GPUI editor (Zed, for its
markdown preview) should be able to take our markdown code **without** the
rest of the app (docks, tabs, file tree, git, terminal, settings). The lint
can also serve any editor, GPUI or not ([as a language server](#the-lint-elsewhere)).

Each part stands alone: a host can take the view and keep its own editor
and linters, or take only the lint. `mdi_lint` and `mdi_markdown_view` don't
know each other.

## What is reusable, and how much

| Layer | Where | Reusable as is? |
|---|---|---|
| Edits: `Edit`, `Transaction`, offset mapping | `crates/text` (`mdi_text`) | Yes: no dependencies. |
| Parser, flat block model, incremental re-parse, commands | `crates/markdown` (`mdi_markdown`) | Yes: only `mdi_text` + `pulldown-cmark` + `sum_tree` + `rayon`. |
| Lint rules and fixes, on the parse | `crates/lint` (`mdi_lint`) | Yes: only `mdi_markdown` + `mdi_text` + `memchr`, and `saphyr-parser` for its `yaml` feature. |
| The view (virtualized list of blocks) | `crates/markdown_view` (`mdi_markdown_view`) | Yes, with GPUI through `gpui-kit` (see below). |
| Switching modes at the same place in the file | View half in `mdi_markdown_view` (`place`, `follow`, `scroll_to_offset`); editor half in `main_area/src/place.rs` | Half: ~50 lines to rewrite for the host's editor. |
| Lint shown in the editor (underlines, `F8`, `Ctrl+.`) | `main_area` (`lint.rs`, `problems.rs`) | No: tied to gpui-component's editor. The host has its own diagnostics. |
| Source mode | gpui-component's editor | Not needed: the host has an editor. |
| Visual mode | What a key edits: `mdi_markdown` (`drawn_edit.rs`), the markup shown (`reveal.rs`), what is copied (`copy.rs`); drawing and cursor: `mdi_markdown_view`; the rest: `main_area` (`visual_edit.rs`) | Partly: the host applies the edits to its own editor. See [Visual mode](#visual-mode). |
| Docks, tabs, panels, settings, app wiring | everything else | Not meant to be. |

## Licence: these four crates are dual-licensed

Decided 2026-12-21. `mdi_text`, `mdi_markdown`, `mdi_lint` (split out of
`mdi_markdown` on 2026-12-25) and `mdi_markdown_view`:
**GPL-3.0-or-later, or a paid commercial licence** from the copyright
holder (for closed-source users). Everything else (app, `mdi_core`,
`mdi_search`, `mdi_spell`, `shared`, `main_area`, `panel_*`) is GPL-3.0-or-later only, so it may
reuse Zed's GPL code. The whole app is usable by anyone under GPL-3.0.
`Cargo.toml` keeps `GPL-3.0-or-later` for all crates: the commercial
licence is granted separately, not through crates.io.

Dual licensing only works while we own every line of these four crates:

- **No GPL or other outside copyleft code**, ported or copied (not from
  Zed, not from anywhere). Write it ourselves, or take MIT/Apache/BSD code
  and keep its notice. Ports from Zed go in the GPL-only crates.
- **Dependencies: permissive only** (MIT, Apache-2.0, BSD, Zlib, ISC);
  today `pulldown-cmark` (MIT), `rayon`, `memchr`, `saphyr-parser`, `image`, `gpui_sum_tree`,
  `gpui-kit` (Apache-2.0). The dependency tests below must stay on purpose.
- **Outside contributions** to these crates need a contributor licence
  agreement (or copyright assignment) first; without one, merge nothing.
- AI-assisted code: what we design, choose and edit is ours; purely
  generated parts may have weaker copyright in some countries. Ask a
  lawyer before selling the first licence.

## Rules (keep these true)

1. **`mdi_text` has no dependencies.** A test (`has_no_dependencies`)
   fails if its `Cargo.toml` gets a `[dependencies]` section.
2. **`mdi_markdown` depends only on `mdi_text`, `pulldown-cmark`,
   `sum_tree` and `rayon`** (`sum_tree` is `gpui_sum_tree`, Zed's
   published crate, the same one gpui-kit's engine uses: a plain data structure, no UI; inside Zed, use
   Zed's own. `rayon`: the parallel first parse).
   No GPUI, no `mdi_core`, no `shared`. A test (`only_ui_free_dependencies`
   in `crates/markdown/src/lib.rs`) fails otherwise. Adding a pure library
   (e.g. `xxhash-rust`) is fine: add it to the test's allow list on purpose.
3. **APIs speak plain text and byte offsets** (`&str`, `Range<usize>`,
   `Change`), never our `Document` or the editor. Zed's buffer is a rope
   with its own edit type: it can produce offset changes, not our types.
4. **No app state in the model**: settings, theme, paths, and file I/O stay
   in the app crates. Pass what is needed as arguments (e.g. `mdi_lint::Config`).

Checked by the test `only_ui_free_dependencies` (`crates/markdown/src/lib.rs`).
By hand: `cargo tree -q -p mdi_markdown -e normal | grep -E 'gpui-kit|gpui v|mdi_core'`
must print nothing (`gpui_sum_tree` is allowed: a plain data structure).

## The view: `mdi_markdown_view`

Split out of `main_area` after roadmap step 4, before Visual mode reuses it.

5. **`mdi_markdown_view` depends only on `gpui-kit` and `mdi_markdown`**,
   plus `image` (MIT/Apache-2.0, already built by GPUI: decodes images at
   the size shown) (test `no_app_dependencies`). It never knows `MainArea`, `TabItem`,
   `Document` or the editor.
6. **No theme reads**, but by two widgets of gpui-component ([below](#left-to-do)): colors, fonts and the text size come in a
   `ViewStyle` (the app
   maps its theme to it in `main_area::view_style`). Those of code too, as
   `CodeColors`, made by the host from its `HighlightTheme`.
7. **Its own actions and key context** (`actions::*`, `KEY_CONTEXT`); the
   host binds the keys.

API: a `SharedParse` per text (`note_edit(start, new_end, len)` per edit,
then `sync(text, cx, done)` with any `mdi_markdown::TextSource` (`String`,
or a wrapper over the host's rope): re-parses around the edits reading
only that window, or the whole text in the background and calls `done`); other views of the text
can read it too. `set_base_dir(folder)` finds relative image paths. The view
never uses the network nor watches files: the host sets the global
`WebImages` (a function from a URL to a file), and calls
`image_files_changed(path)` for the folders of `image_folders()` (`None`
when the window is used again: web images that failed are asked for again), which
`ViewEvent::ImagesFound` tells to read again.
`MarkdownView::new(parse, style)` shows it and catches up
on render; `scroll_to_anchor`, `selected_text`;
it emits `ViewEvent::LinkClicked(url)` and the host opens the link, and
`Moved` when `current_offset()` (the block being read) changes.
To edit in it (Visual mode), the host gives the cursor (`set_cursor`, and
`set_composed` for an input method), moves it on `CursorPlaced`, and
changes the table on `TableEdited` and front matter's values on `PropertyEdited`
(`commands::edit_property`); the text stays the host's. While `is_in_field`, the host's editing keys must not run;
before it saves, closes or locks, it takes what is in that field (`take_typed`).
It may answer `ValuesWanted(key)` with values to suggest (`set_suggestions`),
and `KeysWanted` with keys (`set_key_suggestions`).
`set_misspelled` gives the words to underline.
Its image viewer covers the window by itself; the host only binds its keys
(`VIEWER_KEY_CONTEXT`).

### Left to do

The scrollbar and the field for a new item of a list (`properties.rs`) are gpui-component's
(they read its theme), and the column width, indents and text sizes are
constants, not in `ViewStyle`.

### What Zed would have to do

- Replace the scrollbar and the field for a new item, or init gpui-component.
- Map its theme to `ViewStyle`.
- Feed buffer edits to `SharedParse::note_edit` + `sync`, with a
  `TextSource` over its rope.
- Bundle the icons of alert titles (`alert_icon` in the view's `render.rs`)
  in the host's assets, or the titles show without them.
- Match the GPUI version: `gpui-kit` uses the published `gpui` 0.3 crates,
  Zed a git revision of `zed-industries/gpui`. To Rust these are different
  types, so the `use gpui_kit::*;` imports must become Zed's `gpui`.
- Rewrite the editor half of `place.rs` on its own `Editor`.

What it would gain (Zed's `main` read 2026-12-26): its preview waits 200 ms,
then parses the whole file again and walks all of it at each layout; ours
re-parses around the edit (~0.1 ms) and lays out only the blocks near the
screen. What it has and we don't: Mermaid, search in the preview,
per-language code colors.

Before proposing it: the constants above into `ViewStyle`, our own
scrollbar, and an example app using only `mdi_markdown_view`, as a proof.

## Visual mode

Editing, unlike drawing, can't be apart from the host's
editor: in Zed it would have to be built on `Editor`'s own folds and blocks.
What can be shared is the decision of what to show, edit and copy for a
given parse and cursor: it is in `mdi_markdown`, with no UI (plain ranges
in, plain ranges out). Keep the part tied to gpui-component's editor
(`main_area/src/visual_edit.rs`) thin.

## The lint elsewhere

Other editors could show our lint through a language server: planned, not
built ([roadmap.md](roadmap.md#a-language-server-for-the-lint)).
