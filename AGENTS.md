# Agent notes

Markdown-first editor in Rust on GPUI (via `gpui-kit`). Read
`docs/status.md` first (next step, known problems; short). Then only the doc
your task needs; don't re-read them unless needed:

| Task | Read |
|---|---|
| What a feature does today, its limits, keys | `docs/features.md` |
| Crates, dependency rules, settings, Cargo features | `docs/architecture.md` |
| Documents, Source editor, `Transaction`, saving, Live mode | `docs/editor.md` |
| Markdown parser, preview, commands (bold, tables...), lint | `docs/markdown.md` |
| What comes after the next step | `docs/roadmap.md` |
| Commands, add a panel/setting/action, gotchas | `docs/development.md` |
| App logo, `.desktop` launcher, desktop icon, dual-GPU tip | `docs/desktop-integration.md` |
| Touching `crates/markdown`/`text`/`markdown_view` deps or API | `docs/portability.md` |
| A review/refactor checkpoint is due (see status.md) | `docs/code-review.md` |
| Speed work: measurements, planned fixes | `docs/performance.md` |
| Core redesign plan (parse, render, lint, fixes) | `docs/core-redesign.md` |
| Writing a speed trick in the core crates | `docs/fast-code.md` |
| gpui-kit bugs, upstream issues/PRs, contributing there | `docs/gpui-kit-upstream.md` |

## Layout & rules

- `app/` = binary `mdi` and the only place crates are wired together.
- `crates/{shared,text,core,markdown,markdown_view,main_area,panel_*}`. Folder `core` = crate `mdi_core`
  (a crate named `core` shadows Rust's `core`); `markdown` = `mdi_markdown`.
- Dependencies: `app` -> feature crates -> `mdi_core` -> `shared` -> `gpui-kit`.
  `mdi_markdown`, `mdi_core` -> `mdi_text` (no deps). Feature crates never
  depend on each other. `shared` knows nothing of the app.
- Import GPUI only through the facade: `use gpui_kit::*;`, components via
  `gpui_kit::component::...`. Never add `gpui` directly.
- `mdi_markdown` and `mdi_text` never depend on GPUI or `mdi_core`;
  `mdi_markdown_view` (the Preview) only on `gpui-kit` + `mdi_markdown`
  (reusable outside the app; `docs/portability.md`).
- Panels are Cargo features of `app` (`file-tree`, `outline`, `git`, `terminal`);
  `#[cfg(feature = ...)]` only in `app/src/workspace.rs` and `keymap.rs`.

## Commands (keep output small)

- `cargo check -q --message-format=short` first; `cargo build -q` to link.
- `cargo test -q --workspace`, `cargo fmt --all`, `cargo clippy -q --workspace`.
- If `app/src/workspace.rs`/`keymap.rs` changed, also
  `cargo check -q --no-default-features`.
- Filter long output (`2>&1 | grep -E '^(error|warning)' -A8 | head`).
- zsh: a variable holding several cargo args must be expanded as `${=f}`.
- Builds can take 10 min: run long ones in the background.

## Don'ts

- Never `cargo clean` or delete `target/` while any cargo process runs
  (`pgrep -a cargo`); the user may have a build or editor check going.
- Don't run release builds or many feature combos without need: disk is tight.
- Don't change the git object format (SHA-1 on purpose).
- Zed's GPL-3.0-or-later code may be reused (we are GPL-3.0-or-later too):
  say where it came from in a comment. Port it, don't depend on Zed's git
  crates (they pull upstream `gpui`; we use `gpui-pre`, a crates.io
  snapshot of it, through `gpui-kit`).

## GPUI APIs

Docs are thin: look up APIs in the downloaded source. Use the
`gpui-api-lookup` skill.

## Commits

Conventional prefixes (`feat:`, `fix:`, `docs:`, `chore:`...), short subject,
bullet body. Commit only when asked. Update `docs/features.md` when a feature
starts working or a limit goes away; `docs/status.md` when the next step or
a known problem changes.
