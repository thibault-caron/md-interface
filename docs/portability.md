# Portability: reusing the markdown code elsewhere

Goal: once mdi is mostly feature-complete, another GPUI editor (Zed, for its
markdown preview) should be able to take our markdown code **without** the
rest of the app (docks, tabs, file tree, git, terminal, settings).

## What is reusable, and how much

| Layer | Where | Reusable as is? |
|---|---|---|
| Edits: `Edit`, `Transaction`, offset mapping | `crates/text` (`mdi_text`) | Yes: no dependencies. |
| Parser, flat block model, incremental re-parse, commands | `crates/markdown` (`mdi_markdown`) | Yes: only `mdi_text` + `pulldown-cmark`. |
| Preview renderer (virtualized list of blocks) | `crates/main_area/src/views/preview.rs` | No, not yet (see "Before Live mode"). |
| Docks, tabs, panels, settings, app wiring | everything else | Not meant to be. |

License: Apache-2.0, which may be included in Zed (GPL-3). The reverse is
not true: never copy code from Zed.

## Rules (keep these true)

1. **`mdi_text` has no dependencies.** A test (`has_no_dependencies`)
   fails if its `Cargo.toml` gets a `[dependencies]` section.
2. **`mdi_markdown` depends only on `mdi_text` and `pulldown-cmark`.**
   No GPUI, no `mdi_core`, no `shared`. A test (`only_ui_free_dependencies`
   in `crates/markdown/src/lib.rs`) fails otherwise. Adding a pure library
   (e.g. `xxhash-rust`) is fine: add it to the test's allow list on purpose.
3. **APIs speak plain text and byte offsets** (`&str`, `Range<usize>`,
   `Change`), never our `Document` or the editor. Zed's buffer is a rope
   with its own edit type: it can produce offset changes, not our types.
4. **No app state in the model**: settings, theme, paths, and file I/O stay
   in the app crates. Pass what is needed as arguments (e.g. `Extensions`).

Check by hand: `cargo tree -q -p mdi_markdown -e normal | grep gpui`
(must print nothing).

## Before Live mode (roadmap step 8): split out the preview

Live mode will reuse the preview renderer, so this is the right moment to
make it portable too:

- Move `views/preview.rs` into its own crate (e.g. `crates/markdown_view`,
  crate `mdi_markdown_view`), depending on `mdi_markdown` and GPUI only.
  `main_area` uses it; it must not know `MainArea`, `TabItem` or `Document`.
- Replace the reads of gpui-component's `ActiveTheme` with a small
  `PreviewStyle` struct (colors, fonts, sizes) passed in. Zed has its own
  theme and does not use gpui-component.
- Keep its input as "text + `Change`s", its output as a GPUI element, and
  scroll position as a source byte offset/line.

What Zed would still have to do: map its theme to `PreviewStyle`, feed
buffer edits as `Change`s, and match the GPUI version (`gpui-kit` pins one).
