# Agent notes

Markdown-first editor in Rust on GPUI (via `gpui-kit`). Read
`docs/status.md` first (next step, known problems; short). Then only the doc
your task needs; each answers its task alone, links in it are optional
depth. Don't re-read docs unless needed:

| Task | Read |
|---|---|
| What a feature does today, its limits, keys | `docs/features.md` |
| Crates, dependency rules, settings, Cargo features | `docs/architecture.md` |
| Documents, Source editor, `Transaction`, saving, Visual mode | `docs/editor.md` |
| Markdown parser, model, incremental re-parse, HTML, the view's speed | `docs/parser.md` |
| Commands (bold, lists, tables...), lint rules and fixes, key contexts | `docs/commands-and-lint.md` |
| Add a panel/setting/action, styling, gotchas | `docs/howto.md` |
| Toolchain, build/test commands, disk space, samples | `docs/development.md` |
| Read aloud, dictation | `docs/speech.md` |
| What comes after the next step | `docs/roadmap.md` |
| App logo, `.desktop` launcher, desktop icon, dual-GPU drivers | `docs/desktop-integration.md` |
| Touching `crates/markdown`/`text`/`lint`/`markdown_view` deps, API or licence | `docs/portability.md` |
| A review/refactor checkpoint is due (see status.md) | `docs/code-review.md` |
| Speed work: how to measure, current figures, open fixes | `docs/performance.md` |
| Size of the binary, release build settings, memory at rest | `docs/binary-size.md` |
| Core redesign plan (parse, render, lint, fixes) | `docs/core-redesign.md` |
| Writing a speed trick in the core crates | `docs/fast-code.md` |
| Whether gpui-kit already has a feature, kit features to switch on | `docs/kit-features.md` |
| gpui-kit bugs, upstream issues/PRs, contributing there | `docs/gpui-kit-upstream.md` |

Not for routine context: `docs/history/` (past reviews, finished fixes,
old figures; read only when a doc names a file there) and `docs/learn/`
(the user's learning notes; read only when asked).

## Layout & rules

- `app/` = binary `mdi` and the only place crates are wired together.
- `crates/{shared,text,core,markdown,lint,search,speech,markdown_view,main_area,panel_*}`. Folder `core` = crate `mdi_core`
  (a crate named `core` shadows Rust's `core`); `markdown` = `mdi_markdown`, `lint` = `mdi_lint`, `search` = `mdi_search`, `speech` = `mdi_speech`.
- Dependencies: `app` -> feature crates -> `mdi_core` -> `shared` -> `gpui-kit`.
  `mdi_markdown`, `mdi_core` -> `mdi_text` (no deps). Feature crates never
  depend on each other. `shared` knows nothing of the app.
- Import GPUI only through the facade: `use gpui_kit::*;`, components via
  `gpui_kit::component::...`. Never add `gpui` directly.
- `mdi_markdown`, `mdi_lint`, `mdi_text`, `mdi_search` and `mdi_speech` never depend on GPUI or `mdi_core`;
  `mdi_markdown_view` (the view) only on `gpui-kit` + `mdi_markdown` (+ `image`)
  (reusable outside the app; `docs/portability.md`).
- Panels are Cargo features of `app` (`file-tree`, `search`, `outline`, `git`, `terminal`);
  `#[cfg(feature = ...)]` only in `app/src/workspace.rs` and `keymap.rs`
  (and the panels' UI tests in `ui_tests.rs`). `speech` (reading aloud, dictation) too, off by default,
  its modules declared in `main.rs`: check it with `--features md-interface/speech`.

## Commands (keep output small)

- `cargo check -q --message-format=short` first; `cargo build -q` to link.
- `cargo test -q --workspace`, `cargo fmt --all`, `cargo clippy -q --workspace --all-targets -- -D warnings` (as CI).
- If `app/src/workspace.rs`/`keymap.rs` changed, also
  `cargo check -q --no-default-features`.
- Filter long output (`2>&1 | grep -E '^(error|warning)' -A8 | head`).
- zsh: a variable holding several cargo args must be expanded as `${=f}`.
- Builds can take 10 min: run long ones in the background.
- After editing docs: `python3 scripts/check-docs.py` (links, anchors,
  routing, status.md length).

## Don'ts

- Never `cargo clean` or delete `target/` while any cargo process runs
  (`pgrep -a cargo`); the user may have a build or editor check going.
- Don't run release builds or many feature combos without need: disk is tight.
- Don't change the git object format (SHA-1 on purpose).
- Zed's GPL-3.0-or-later code may be reused (we are GPL-3.0-or-later too):
  say where it came from in a comment. **Never in `mdi_text`,
  `mdi_markdown`, `mdi_lint`, `mdi_markdown_view`**: they are dual-licensed (GPL +
  commercial), so only our own or permissive code and deps go there
  (`docs/portability.md`). Port it, don't depend on Zed's app
  crates (`editor`, `git_ui`...: tied to Zed's workspace). GPUI itself
  comes through `gpui-kit` (Zed's published `gpui` 0.3 crates).

## GPUI APIs

Docs are thin: look up APIs in the downloaded source. Use the
`gpui-api-lookup` skill.

## Commits

Conventional prefixes (`feat:`, `fix:`, `docs:`, `chore:`...), short subject,
bullet body. Commit only when asked. Update `docs/features.md` when a feature
starts working or a limit goes away; `docs/status.md` when the next step or
a known problem changes.

## Docs rules

- One task per doc, complete for that task; a new doc gets a row above.
- `docs/status.md` stays under 350 words: one line per item, details in
  the doc it names.
- Finished work (done fixes, past reviews, old figures) moves to
  `docs/history/`; agent docs name history files in code spans, never
  link into `history/` or `learn/`.
- General lessons for the user go in `docs/learn/` (see its README).
