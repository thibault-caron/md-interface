# Portability: reusing the markdown code elsewhere

Goal: once mdi is mostly feature-complete, another GPUI editor (Zed, for its
markdown preview) should be able to take our markdown code **without** the
rest of the app (docks, tabs, file tree, git, terminal, settings).

## What is reusable, and how much

| Layer | Where | Reusable as is? |
|---|---|---|
| Edits: `Edit`, `Transaction`, offset mapping | `crates/text` (`mdi_text`) | Yes: no dependencies. |
| Parser, flat block model, incremental re-parse, commands | `crates/markdown` (`mdi_markdown`) | Yes: only `mdi_text` + `pulldown-cmark` + `sum_tree` + `rayon`. |
| Lint rules and fixes, on the parse | `crates/lint` (`mdi_lint`) | Yes: only `mdi_markdown` + `mdi_text`. |
| Preview renderer (virtualized list of blocks) | `crates/markdown_view` (`mdi_markdown_view`) | Yes, with GPUI through `gpui-kit` (see below). |
| Docks, tabs, panels, settings, app wiring | everything else | Not meant to be. |

## Licence: these four crates are dual-licensed

Decided 2026-12-21. `mdi_text`, `mdi_markdown`, `mdi_lint` (split out of
`mdi_markdown` on 2026-12-25) and `mdi_markdown_view`:
**GPL-3.0-or-later, or a paid commercial licence** from the copyright
holder (for closed-source users). Everything else (app, `mdi_core`,
`shared`, `main_area`, `panel_*`) is GPL-3.0-or-later only, so it may
reuse Zed's GPL code. The whole app is usable by anyone under GPL-3.0.
`Cargo.toml` keeps `GPL-3.0-or-later` for all crates: the commercial
licence is granted separately, not through crates.io.

Dual licensing only works while we own every line of these four crates:

- **No GPL or other outside copyleft code**, ported or copied (not from
  Zed, not from anywhere). Write it ourselves, or take MIT/Apache/BSD code
  and keep its notice. Ports from Zed go in the GPL-only crates.
- **Dependencies: permissive only** (MIT, Apache-2.0, BSD, Zlib, ISC);
  today `pulldown-cmark` (MIT), `rayon`, `image`, `gpui_sum_tree`,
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

## The preview: `mdi_markdown_view`

Split out of `main_area` after roadmap step 4, before Live mode reuses it.

5. **`mdi_markdown_view` depends only on `gpui-kit` and `mdi_markdown`**,
   plus `image` (MIT/Apache-2.0, already built by GPUI: decodes images at
   the size shown) (test `no_app_dependencies`). It never knows `MainArea`, `TabItem`,
   `Document` or the editor.
6. **No theme reads:** colors, fonts and the text size come in a
   `PreviewStyle` (the app
   maps its theme to it in `main_area::preview_style`).
7. **Its own actions and key context** (`actions::*`, `KEY_CONTEXT`); the
   host binds the keys.

API: a `SharedParse` per text (`note_edit(start, new_end, len)` per edit,
then `sync(text, cx, done)` with any `mdi_markdown::TextSource` (`String`,
or a wrapper over the host's rope): re-parses around the edits reading
only that window, or the whole text in the background and calls `done`); other views of the text
can read it too. `set_base_dir(folder)` finds relative image paths.
`MarkdownView::new(parse, style)` shows it and catches up
on render; `scroll_to_anchor`, `selected_text`;
it emits `PreviewEvent::LinkClicked(url)` and the host opens the link.
Its image viewer covers the window by itself; the host only binds its keys
(`VIEWER_KEY_CONTEXT`).

Left to do: the scrollbar is gpui-component's (`Scrollbar` reads
gpui-component's theme), and the column width, indents and text sizes are
constants, not in `PreviewStyle`. Scroll position is a block index, not a
source offset yet.

What Zed would still have to do: replace the scrollbar (or init
gpui-component), map its theme to `PreviewStyle`, feed buffer edits to
`SharedParse::note_edit`, and match the GPUI version (`gpui-kit` pins one).
