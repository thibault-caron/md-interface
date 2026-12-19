# Checkpoint report: 2026-12-18

Review at 9,739 lines of Rust, after lint, settings/zoom, the help palette,
the outline panel, the right dock and the status bar (everything since
`d0bedb2`). Done as in [code-review.md](../code-review.md) with four agents:
structure & rules, less code, speed (measured), correctness. Findings were
checked against the code before being written here.

Status of each item: `[x]` fixed, `[ ]` open. Work through "Plan" in order.
Findings not in the plan are open: pick them up when touching that code.
Open items from [checkpoint-report-step4.md](checkpoint-report-step4.md):
B4-B7 unchanged, B3 worse (see B15).

## Plan

1. [x] Quick fixes: dead panel rows in the help palette (M1), F1 twice
   loses the keyboard (B9), outline click does not focus the Source editor
   (B12), `default` applied in file order (B8), lint config error banner on
   every pause + config re-read each run (B15). Config files are now
   cached per path, re-read when their mtime changes.
2. [x] One parse per document (P1, P2): the outline reads its headings
   from the Source highlighter's `Parsed` (kept current on each edit, which
   also fixes the stale offsets B11), the Preview reuses it. Outline work
   only when the outline panel is compiled in (M2). Done with
   `mdi_markdown_view::SharedParse`, driven by `MainArea`; B11 fixed by
   mapping a stale click to the same heading in the current parse (the
   list itself still waits 300 ms). Fixes L3, L4 too.
3. [x] Fix all lint off the UI thread (P4): reuses the current
   diagnostics, else lints in the background and fixes when done.
4. [x] Panels describe their own status bar button and toggle action (L1):
   one `#[cfg]` block per panel in `workspace.rs` instead of three.
5. [x] Cleanup L5-L9, split `main_area/src/lib.rs` (L8), docs R6-R13 and
   the perf figures in features.md.
6. [x] UI tests: outline, right dock, status bar, help palette (list below).

Later: P3 (keystroke cost on big files), B13 (front matter), B14, B16, B17.

## Modularity: help palette, outline, status bar

The question: can these three be compiled out, like the terminal and git
panels?

- **Outline: half.** The panel is its own crate and Cargo feature
  (`outline`). But the side that builds its data does not depend on it:
  `main_area/src/outline.rs` re-parses the whole document 300 ms after
  each edit and emits `OutlineChanged` even when the panel is not built.
  - **M2:** make it opt-in. `workspace.rs` calls something like
    `main.enable_outline()` in its `#[cfg(feature = "outline")]` block,
    so `main_area` needs no cfg. This costs almost nothing once step 2 of
    the plan is done.
  - `Heading`, `OutlineChanged` and `RevealOffset` in `mdi_core` are tiny
    contract types; keep them.
- **Help palette: well separated, not worth a feature.** It is one file
  (`app/src/help.rs`), depends only on gpui-kit, and is reached through
  `mod help`, one field, `toggle_help`, `ShowHelp` and four keymap lines.
  Gating it would save ~250 lines and no dependency (`Input` comes from
  gpui-component, which the editor needs anyway). It also documents every
  shortcut, which a light build wants too.
- **Status bar: not a module.** `render_status_bar` in `workspace.rs` only
  holds the panel buttons, which are already cfg-gated one by one. After
  L1 it is ~15 lines of layout. Not worth a feature.
- Most of the binary is GPUI: leaving these three out would not make the
  app noticeably lighter. Features pay off for panels that bring heavy
  dependencies (terminal emulator, git library).
- **M1 (bug):** with a panel compiled out, its shortcut is still bound
  (`keymap.rs`, no `#[cfg]`). The help palette lists it as enabled, because
  `help.rs` checks bindings, not handlers (`bindings_for_action_in`).
  Fix: gate those bindings in `keymap.rs`, and compute `enabled` with
  `window.is_action_available`, which checks handlers (also hides
  `ToggleRightDock` when the right dock is empty).

## Speed and memory (measured)

Debug build, generated 8.5 MB file (206k blocks, ~950k highlight marks),
machine busy with other builds (±30%). The harness lived outside the repo.

| Measure | Result |
|---|---|
| Full `parse` | 2.1-3.0 s |
| Outline `headings()` (= full parse) | 2.2-4.9 s |
| `lint::lint`, default rules | 1.0-1.8 s |
| `reparse` of 1 char at start / middle / 90% | 37-43 / 19-38 / 4-28 ms |
| One Source keystroke on the UI thread (copy + reparse) | 33-50 ms |
| CPU until idle after opening: small vs big file | 1.4 s vs 8.8 s |
| Memory: small vs big file | peak 102 vs 458 MB; idle 90 vs 217 MB |

features.md says ~0.2 s for a full parse of 6.5 MB and ~1 ms for a small
edit (same debug profile, but another machine and file, before the Source
highlight). The gap is not fully explained; re-measure on the original
machine before quoting new figures.

**Re-measured 2026-12-18 on the original (step-4) machine**, idle, debug
build, same 6.5 MB `big.md` as step 4 (240k blocks), plus an 8.5 MB file
made from it (312k blocks). Parser timed by a harness outside the repo; app
figures read from `/proc` 25 s after launch.

| Measure | 6.5 MB | 8.5 MB |
|---|---|---|
| Full `parse` (step-4 code, same file) | 0.25 s | - |
| Full `parse` (now) | 0.61 s | 0.81 s |
| `lint::lint`, default rules | 0.33 s | 0.43 s |
| `reparse` 1 char at start / middle / 90% | 7 / 3.4 / 0.7 ms | 9 / 4.4 / 0.9 ms |
| `reparse` same, step-4 code | 2.8 / 1.4 / 0.3 ms | - |
| Copy of the whole text | 1.1 ms | 1.2 ms |
| App CPU, first 25 s (small file: 0.3 s) | 5.7 s | 5.0 s |
| App memory, peak / idle (small file: 359 / 359 MB) | 839 / 769 MB | 959 / 868 MB |

So the work PC was ~3.5x slower, which explains most of the gap; the rest
is real: the Source highlight marks made `parse` and `reparse` ~2.5x
slower than at step 4. The ranking of P1-P6 does not change. Memory
baselines differ between machines (GPU driver), so compare the deltas:
+480 MB for 6.5 MB here.

**After plan step 2** (2026-12-18): old and new code built and measured
back to back on one machine, so compare the two columns, not with the
tables above. Debug build, app opened on the file (Preview), `/proc` read 25 s after
launch:

| File | CPU old / new | Peak memory old / new | Idle old / new |
|---|---|---|---|
| README.md | 0.2 / 0.4 s (noise) | 278 / 278 MB | 278 / 278 MB |
| 6.5 MB | 2.5 / 1.7 s | 626 / 501 MB | 442 / 435 MB |
| 8.5 MB | 3.3 / 2.1 s | 758 / 567 MB | 481 / 477 MB |

Not measured (no input tool on Wayland): the first switch to Source,
which used to parse the whole text again and now parses nothing; typing
(one re-parse per key as before, but no more full parse per 300 ms pause
for the outline).

- **P1** The same text is parsed three times on open, a fourth time for
  the Preview: `views/highlight.rs:82`, `outline.rs:27`,
  `markdown_view/src/lib.rs:174`, plus lint's own scan (`lint.rs:80`).
  ~7.4 s extra CPU and +356 MB peak on open. Fix: plan step 2.
- **P2** `main_area/src/outline.rs:52-60`: full parse after every 300 ms
  pause (off the UI thread, 2-5 s CPU each on this file). Fix: plan step 2.
- **P3** Each Source keystroke copies the whole text
  (`views/highlight.rs:67`, 4-7 ms) and `reparse` shifts every later block
  and mark (~1.2M ranges) and rebuilds the link definition map. 33-50 ms
  near the top of a big file. Fix later: parse the window from a rope
  slice, lazy shift, keep the definition map.
- **P4** `main_area/src/lint.rs:160-163`: Fix all lint copies the text and
  lints the whole file on the UI thread (1-1.8 s freeze here). Fix: reuse
  current diagnostics, else lint in the background and apply when done.
- **P5** Lint re-runs on the whole file after each 400 ms pause and
  re-reads `.markdownlint.json` each run. Fix: cache the config per folder;
  lint less often above ~1 MB.
- **P6** The Source editor is built on the UI thread (`document.rs:115`);
  ~0.25 s estimated for 8.5 MB, small next to P1.
- Status bar: no per-render work over the file.

## Bugs

IDs continue from the step-4 report.

- **B8** `markdown/src/lint/mod.rs:73`: config keys apply in file order,
  `default` included. `{"MD009": true, "default": false}` turns MD009 off;
  markdownlint applies `default` first. Minor: configs usually put
  `default` first.
- **B9** `app/src/workspace.rs:156`: F1 while the palette is open drops it
  without `HelpPalette::close`, so focus is not given back to the view
  that had it.
- **B11** Outline offsets are only refreshed 300 ms after typing stops.
  Delete text above a heading and click it at once: the cursor lands too
  far (maybe inside a multibyte char). Fixed by plan step 2.
- **B12** [fixed 2026-12-19] `main_area/src/outline.rs:101-107`: in Source, `reveal` moves the
  cursor but does not focus the editor (the Preview branch does).
- **B13** [fixed 2026-12-19: own detection at byte 0, as pulldown-cmark's
  option also matches mid-document] YAML front matter is not recognised: `title: A` above `---`
  becomes a setext heading (outline, MD022), and Fix all can edit the YAML.
  Fix: `ENABLE_YAML_STYLE_METADATA_BLOCKS`, skip those lines in lint.
- **B14** [fixed 2026-12-19: `lines` module, `\r\n` ends a line in commands and lint] `\r\n` pasted into the editor stays; `Doc::line` keeps the `\r`
  (MD009 misses `"a   \r"`). Fix: strip a trailing `\r` in `Doc::line_range`.
- **B15** `main_area/src/lint.rs:92-95`: an invalid `.markdownlint.json`
  sets the error banner on every lint run, on every tab, after each pause.
- **B16** [fixed 2026-12-19] `panel_outline/src/lib.rs:29`: fold state is global, keyed by
  (level, text, n): folding "## Notes" in a.md folds it in b.md too.
- **B17** [fixed 2026-12-19: reported, no fix in code blocks] `lint/rules.rs:122`: the MD010 fix replaces tabs inside code
  blocks (breaks a Makefile snippet). markdownlint does too; consider
  reporting without a fix there.

Checked and sound: `fix_all` overlap handling, `jsonc::strip` edge cases,
settings (never written, bad file gives a warning plus defaults), dock
toggles for compiled-out panels, saving (unchanged).

## Less code

- **L1** [fixed 2026-12-19] `workspace.rs`: each panel is wired in three `#[cfg]` blocks (new,
  status bar, toggle handler), plus three `allow(dead_code)`. Add `icon()`
  and `toggle_action()` to `Panel`; the status bar loops over the dock's
  panels, toggles go through `on_boxed_action`. ~-60 lines.
- **L3** Lint and outline schedule work the same way (debounce, copy,
  background, find the tab). Merged by plan step 2.
- **L4** Source highlight and Preview hold the same incremental-parse state
  machine (`views/highlight.rs:36-100`, `markdown_view/src/lib.rs:84-180`);
  shared by plan step 2 if the Preview reuses the highlighter's `Parsed`.
- **L5** [fixed 2026-12-19] Outline fold keys recount duplicate headings, as
  `Parsed::heading_ids` already does. Fold by heading id (also helps B16).
- **L6** File tree and outline draw the same tree row: a
  `shared::ui::tree_row` helper. ~-20 lines.
- **L7** [fixed 2026-12-19] `core/src/settings.rs:136-166` rebuilds JSON per key to
  deserialize it; read the three keys from the `Value` directly and drop
  `serde` from `mdi_core`. ~-15 lines.
- **L8** [fixed 2026-12-19] `main_area/src/lib.rs` is 674 lines. Split: `links.rs` (open_link,
  percent_decode), `commands.rs` (run_command, list/table/toc),
  `unsaved.rs` (close, confirm, save), `preview.rs`. Leaves ~280 lines.
- **L9** [fixed 2026-12-19] Dead: `Document::text` (no callers); `GitPanel` implements
  `EventEmitter<OpenFile>` but never emits it, yet `workspace.rs` subscribes.
- Dependencies: all used; `cargo tree -d` duplicates all come from gpui.

## Structure and docs

Dependency rules hold (no direct `gpui`, no feature crate depends on
another, portable crates stay portable).

- **R5** [fixed 2026-12-19] `core/src/markdownlint.rs` (lint config file I/O) has one user,
  `main_area/src/lint.rs`. Move it there, or say in architecture.md why it
  is in `mdi_core`.
- **R6** [fixed 2026-12-19] architecture.md says cfg lines live only in `workspace.rs`;
  AGENTS.md and development.md also allow `keymap.rs`. None mention the
  library features `gfm`/`lint` in `mdi_markdown`.
- **R7/R8** [fixed 2026-12-19] architecture.md: "lint later", "a future `markdown` crate":
  both exist now.
- **R9** [fixed 2026-12-19] The dependency diagram leaves out `main_area -> mdi_markdown`.
- **R10** [fixed 2026-12-19] development.md:143 says bindings with context `None` work
  everywhere; app-wide bindings must use `Workspace` (keymap.rs comment).
- **R11** [fixed 2026-12-19] markdown.md "Done so far" lists only three commands.
- **R12** [fixed 2026-12-19] features.md: `Ctrl+.` (fix one lint issue) is the editor's own
  binding, so the help palette does not list it.
- **R13** [fixed 2026-12-19] features.md "Build options": update after M1/M2.

## Missing tests

Pure logic:

- `default` applies first (B8); front matter is neither linted nor
  outlined (B13); `"a   \r\n"` reported by MD009 (B14).
- `fix_all` with MD012 + MD047 on `"a\n\n\n "`; `"a   "` -> `"a\n"`.
- jsonc: unterminated `/*` is an error, not a panic; `"a\\"`.
- markdownlint: `.jsonc` wins over `.json`; BOM in the config.
- Outline: duplicate heading keys; last heading folded; level skips.

UI tests (`app/src/ui_tests.rs`; need test accessors for the docks):

- `outline_lists_active_tab_headings`: `# A\n\n## B` -> [A, B]; a `.txt`
  tab -> empty; back -> [A, B].
- `outline_updates_after_edit`: type `\n# C`, advance the clock -> C listed.
- `outline_click_moves_cursor`: reveal "## B" in Source, type `^`, save ->
  `^` at the heading; keys reach the editor (B12).
- `ctrl_shift_o_toggles_outline`; Ctrl+Shift+G switches the right dock to
  Git; Ctrl+Alt+B hides it.
- `status_bar_button_reflects_dock`: button not selected after hiding; a
  click reopens the panel.
- `f1_twice_keeps_keyboard`: F1, F1, type `x`, save -> `x` in the file (B9).
