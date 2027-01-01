# gpui-kit: its features and ours, bugs, contributing

What we built, what gpui-kit 1.2.0 has for the same need, and whether to
switch. Read it before building something the kit may have, or when updating
gpui-kit. Written 2026-12-30 from the kit's source; none of the swaps was tried.

**Rule:** use the kit's feature when it does about 80% of what is wanted.
Build our own only when what is missing matters: ours fits exactly, but is
more code, and more bugs to find ourselves.

## Text and Markdown

| Ours | The kit's | Verdict |
|---|---|---|
| Source editor: typing, undo, multi-cursor, wrap, line numbers | `Editor` | the kit's already |
| Find and replace in a file | its search panel | the kit's already |
| Visual page: rendering, alerts, footnotes, HTML, folds, line numbers | `TextView` | keep: theirs displays Markdown, ours is also edited in place |
| Editing in Visual, lock, Markdown copy and paste | none | keep |
| Markdown parser, Source colors | tree-sitter | keep: theirs misses tables, strikethrough, task boxes ([editor.md](editor.md#syntax-highlighting-our-parser-not-tree-sitter)) |
| Images and their full-window viewer | basic images | keep |
| Markdown commands | none | keep |
| Lint, fixes, `F8` | draws the underlines (used) | keep |
| Templates | none | keep |

## Files and window

| Ours | The kit's | Verdict |
|---|---|---|
| Opening, safe saving, reload, unsaved-changes questions | none | keep |
| Sessions, recent folders, several windows, one app | none | keep |
| Tabs | `TabBar` | the kit's already |
| Right-click menus, buttons, tooltips, notifications | same | the kit's already |
| Help palette, recent folders, template list | `Command` | keep for now: ours grays out what does not apply and has `Ctrl+Enter`; theirs has groups and keywords |
| Docks | `DockArea` | keep; only for split views or panels to drag |
| Status bar, word count, cursor position | `StatusBar` | keep: theirs is only a layout |
| Settings file, themes, fonts, zoom | `Settings` form | keep the file; a form could go on top |
| Linux GPU choice, portable mode | none | keep |

## Panels

| Ours | The kit's | Verdict |
|---|---|---|
| File tree | `Tree` | replaced *(done)*: see [below](#the-file-tree-on-the-kits-tree) |
| Outline | `Tree` | keep: less to gain |
| Search and replace in the folder | none | keep |
| Git: staging, commit, history, push, discard | none | keep |
| Git diff view | `Diff` | replaced *(done)* |
| Terminal | none | keep |
| Read aloud | none | keep |
| Dictation | `SpeechState` | keep: no recognizer on Linux |

Since 2026-12-30 the kit's `Diff` shows a file's changes and a commit. Gained: copying, colors, side by side, folding a commit's files, names
that stay at the top. Not used: showing more lines around
(needs both whole texts), resolving conflicts.

- Speed is no concern (dev build): 50,000 lines read in 20 ms, a frame in
  under 2 ms; 1,000 files take 2 s to color, in the background.
- We still read what git prints (`patch.rs`): the kit refuses names that are
  no UTF-8 and git's notes. It gets a patch written again from ours.
- `set_files` goes back to the top and drops the selection: we go back to
  the line.
- It has no Markdown grammar: `main_area::text_colors` colors, given by the
  app (`DiffColors`).

## The file tree on the kit's `Tree`

Since 2026-12-31. Gained: arrow keys, multiple selection, roles for screen
readers. Ours still: reading a folder only when it is opened, colors, menus,
names, the trash, watching. Not less code: the panel went from 633 to 947
lines, for what the kit leaves to do and the commands on several files.

- `set_items` forgets the selection: `show_rows` puts it back, by id.
- Ids are text: `id_of` makes one of any path, `path` finds it again.
- It emits `Expanded` / `Collapsed`; we read the folder then, and give all
  the rows again. A folder not read yet is `TreeItem::folder(true)`.
- The field for a new name is a disabled item: no selection, no click.
- `Enter` is not bound by the kit; `Confirm` opens and closes a folder.
- A right click would take the keyboard: `prevent_default` as it goes down.

## Kit features to switch on

1. The editor's line and occurrence commands: keys, and listed in the help
   palette *(done, in Source)*.
2. Drag tabs to reorder them: `TabBar::on_reorder` *(done)*. It takes the
   tabs' hover group for itself. Their menu: `TabBar::context_menu`.
3. Fold headings and code blocks in Source *(done)*: the editor folds, we say
   where (`main_area/src/folding.rs`) and open what is gone to.
4. Toggle comment *(done, in Source)*: the file's language is set on the
   editor (`shared::file_kind::language`), its automatic closing of brackets
   is off.
5. Colors for files *(done)*: JSON, TOML, YAML, HTML, CSS, JavaScript,
   Python, C, Rust, Bash. Each is a Cargo feature of the kit, and a line in
   `shared::file_kind::language`. All: 4.3 MB.
   In Markdown, for code blocks and front matter *(done)*:
   `markdown_view/src/code_colors.rs` keeps a highlighter per language and the
   colors of each block. A language more: its Cargo feature
   and, if the kit does not know a name used after a fence, a line there. The
   first block of a language costs 20 ms for JavaScript and Rust, 5 or less
   for the others (dev).
6. Show spaces and tabs *(done, in Source)*:
   `EditorState::set_show_whitespaces`, "Toggle whitespace" in the palette.
7. Lint marks beside the scrollbar *(done)*: the overview ruler decorations,
   at most 500 (`main_area/src/lint.rs`).
8. A settings form: the largest, so last.

Next: 8.

## Upstream: issues, fixes, how to contribute

What we know about [longbridge/gpui-kit](https://github.com/longbridge/gpui-kit)
(our UI kit: `gpui-base` = editor engine, `gpui-component` = widgets,
`gpui-kit` = facade). Checked 2026-12-28, at gpui-kit 1.2.0; we use 1.2.0.

### Releases

Weekly, on Mondays (0.9.1 2026-11-09 ... 0.13.0 2026-12-07, 1.0.0
2026-12-14, 1.1.0 2026-12-21,
1.2.0 2026-12-28). In the repo: `crates/base` = gpui-base, `crates/component` =
gpui-component, `crates/kit` = gpui-kit. The default engine is
Zed's published `gpui` 0.3 crates (crates.io, `zed-industries/gpui`;
earlier releases used the `gpui-pre` snapshot); `gpui-fast` is
Longbridge's fork, an opt-in feature, where most platform fixes land
first. Licence: Apache-2.0, so Zed's GPL code must not go into a PR.

### Our issues there

All fixed and released, details in `docs/history/gpui-kit-issues.md`:

- #4858 (1.1.0): a pop-up re-wrapped the whole text.
- #4911, our PR #4920 (1.1.0): a width change re-wrapped every line at once.
- #5224, our PR #5230 (1.2.0): the same for a font size change.

### Related issues worth knowing

- #1220 (closed 2025): edits only re-wrap the changed lines; 200k lines
  editable. Width changes were left out.
- #2566 (closed): huge memory on big files came from tree-sitter
  highlighting of plain text; fixed by skipping it for plain text.
- #4086 (closed, 1.0 has it): the editor's accessibility text copied the
  whole document (8.3 GB on 100 MB); now an excerpt around the caret.
  #4791 (closed): typing slowed with document size while an
  accessibility client was active. Our 1.8 GB on big files was the old wrap instead (gone in 1.1,
  performance.md fix 8 tracks what is left).
- #2710 (closed): diagnostic position conversion blocked the UI on long
  lines.
- #4883 (open): background work that changes row heights after the first
  layout makes a list skip rows. Same risk for a background re-wrap.
- #4897, #4181 (open): proposals in the same editor files
  (`element.rs`, `state.rs`, `input.rs`); no merged code yet.
- #4881: `EditorState::replace_ranges` (several ranges, one undo step) is
  in 1.2.0 (#4964). We could use it for Fix all.

In GPUI 0.3.0 itself (not reported; worked around here, not searched for
upstream):

- Files dragged from another window do not count as mouse input: after a
  key, `on_drop`, `drag_over` and `on_file_drop_exit` do nothing until the
  mouse moves (`crates/main_area/src/dropped.rs`).
- The selection of a centered text (`text_center`) is not drawn up to the
  end of the line: center the text's own box
  (`images_only` in `crates/markdown_view/src/render.rs`).

The full list of closed titles was saved during that check; search the
tracker again rather than trusting this list.

### How they want contributions

- Replies come the same day, mostly from an AI agent signing for
  @huacnlee; the human maintainer decides.
- Bug and speed fixes with no public API change go through normal
  review. New public API goes through an "API design review": two or
  more shapes, equivalents in Zed / VS Code / CodeMirror, at most one
  new public name.
- A regression test next to the existing ones, in every PR. Small PRs,
  one concern each.
- Usual path: a detailed issue first (template: Description,
  Environment, Steps to Reproduce, Expected, Actual), then the PR.
  Release-build measurements before and after.
- Platform and engine bugs belong to gpui-fast or Zed, not gpui-kit.
- `main` moves daily: work on a fresh clone of `main`, rebase before
  opening.

### How we work on a PR there

- Clone of our fork at `~/Projects/gpui-kit` (blobless clone; remotes
  `origin` = fork, `upstream` = longbridge). Branch from fresh
  `upstream/main`.
- A separate Claude Code session runs in that clone. Its context is
  `CLAUDE.local.md` there (task, agreed plan, rules; listed in
  `.git/info/exclude`, never committed); their `CLAUDE.md` loads their
  `AGENTS.md`.
- Loop: that session reads the code and proposes a design; the user
  brings it to a session here for review; the reviewed reply goes back.
  Design comment on the issue before code, so the maintainer can object
  early.
- Try the fix in mdi with a `[patch.crates-io]` entry, never committed.

### The graphics engine below: unused GPU drivers on Linux

Not gpui-kit's code: Zed's `gpui_renderer_wgpu` 0.3 (the
default engine's renderer) creates its wgpu instance with `VULKAN | GL`, which
loads every Vulkan driver and EGL/Mesa before picking the GPU (~150 MB
mapped on our dual-GPU laptop; numbers in
[performance.md](performance.md)). Already known upstream (checked
2026-12-19, nothing new to report):

- Zed: issue zed-industries/gpui#138 (open, 2026-08-27); PRs
  zed-industries/zed#65755 (Vulkan first, GL only if it fails; open,
  supersedes #65137), #63346 (skip software Vulkan drivers and GL on
  Linux; open), #64227 (`WGPU_BACKEND` to pick the backend; open).
- gpui-fast: already done on its `main` (`new_with_surface`: a
  Vulkan-only instance first, `VULKAN | GL` only when Vulkan finds no
  hardware adapter or not the compositor's GPU). Every installed Vulkan
  driver (NVIDIA too) is still loaded; only `VK_LOADER_DRIVERS_SELECT`
  avoids that ([desktop-integration.md](desktop-integration.md)).

#### What to remove in mdi once it is fixed

Check what a fixed engine (new gpui-kit release, or gpui-fast) loads: run
mdi with `"gpu_drivers": "all"` and count the unused drivers' libraries,
`grep -c -E 'nvidia|libgallium|libLLVM' /proc/$(pgrep -x mdi)/maps`
(Intel screen; for an NVIDIA screen look for `libvulkan_intel`/`iris`).

- **Only OpenGL fixed** (what zed#65755, zed#63346 and gpui-fast do;
  `libgallium`/`libLLVM` gone, `nvidia` still there): in
  `app/src/gpu.rs`, drop the OpenGL part: `USER_EGL`, `NO_EGL_VENDOR`,
  the `__EGL_VENDOR_LIBRARY_FILENAMES` push in `plan()`, its test
  expectations, and "turns OpenGL off" in `docs/features.md`. Keep the
  Vulkan driver choice, and everything that hides it from other programs
  (listed below): they would still see one Vulkan driver only.
- **Fully fixed** (only the screen GPU's Vulkan driver mapped): remove
  - `app/src/gpu.rs`, `mod gpu` and its two calls in `app/src/main.rs`
    (`keep_display_driver_only`, `retry_with_all_drivers`; the `match`
    on `opened.await` goes back to `opened.await?`);
  - the `gpu_drivers` setting: `GpuDrivers`, its field, `KNOWN_KEYS`
    entry, parse arm and tests in `crates/core/src/settings.rs`, the
    re-export in `crates/core/src/lib.rs`, the README example;
  - in `crates/shared/src/process.rs`, `set_by_app`, `vars_of_app` and
    `SET_BY_APP`; `command()` becomes a plain `Command::new` (keep it, or
    replace its callers);
  - what hides the variables from other programs: `open_with_system` in the
    same file (back to `cx.open_with_system` in
    `crates/panel_tree/src/lib.rs`); `user_shell`, `without` and their test
    in `crates/panel_terminal/src/shell.rs`; the `vars_of_app()` arguments
    in `app/src/speech.rs` and `app/src/dictation.rs`, with the parameter
    they fill in `crates/speech`;
  - the docs: the "Only the screen's GPU driver" item in
    `docs/features.md`, the dual-GPU paragraph in
    `docs/desktop-integration.md`, the "Starting another program" item in
    `docs/howto.md`, and this section (keep a line in the history).
- **Goes away by itself:** a browser started by a link clicked in mdi
  inherits the variables (`cx.open_url`; not when it already runs). Not
  worked around: starting it ourselves loses GPUI's Wayland token that
  brings the browser to the front.
- Users who set `"gpu_drivers"` then get an "unknown key" warning; keep
  the key as ignored for a release if that matters.
