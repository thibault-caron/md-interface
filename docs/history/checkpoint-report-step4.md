# Checkpoint report: after roadmap step 4

Review of 2026-12-13, at ~6,700 lines of Rust, after the markdown commands
(roadmap step 4). Done as in [code-review.md](../code-review.md): one agent
on the correctness of the pure logic and of saving, one on the UI crates
(rules, less code, per-keystroke work). Speed was reasoned about, **not
measured** (no big-file timings or RSS this time).

Status of each item: `[x]` fixed, `[ ]` open. Work through "Plan" in order.
Findings not in the plan (B3-B7, S3-S4, P3-P5, nits, missing tests) are
open: pick them up when touching that code.

## Plan

1. [x] Ctrl+Q skipped the unsaved-changes prompt (commit `d3fc2c7`).
2. [x] Saving risks (S1-S2) and the incremental reparse bug (B1).
3. [x] Quick fixes: startup focus (B2), git panel I/O per frame (P1),
   whole-text copy before a Preview parse (P2).
4. [x] Cleanup (C1-C2; C3 dropped: the inline `get_mut` lets the borrow
   checker split `self.tabs` from `self.error`) and docs (D1-D3).
5. [x] Preview as its own entity (`MarkdownView`: owns its state and focus,
   emits `PreviewEvent::LinkClicked`), in its own crate `mdi_markdown_view`
   with a `PreviewStyle` and its own actions
   ([portability.md](../portability.md#the-preview-mdi_markdown_view)).
   Splitting `main_area/src/lib.rs` into modules is left for later.

## Findings

### Bugs

- **B1** `crates/markdown/src/incremental.rs` (start-of-window loop): the
  re-parse window may start at a top-level block whose first line the edit
  turned into a list item that joins the list before it. In
  `"1. x\n\n1. y\n\nz\n"`, inserting `"1. "` before `z` gives
  `ListItem(Number(1))` instead of `Number(3)`. Also changes the
  looseness of items outside the window.
- **B2** `app/src/workspace.rs`: a file given on the command line is opened
  (and focused), then the workspace takes the focus back: no keys reach
  the Preview or the editor until a click.
- **B3** `crates/main_area/src/lib.rs`: the error banner (e.g. a broken
  link) stays on every tab until the next open or save.
- **B4** `open_link`: absolute links and `../..` open any file on disk,
  read whole and synchronously (a link to a big binary is read just to
  fail UTF-8). Needs a policy (confirm outside the project? size limit?).
- **B5** `commands/task.rs`: several spaces after the marker add a second
  box: `"-   [ ] a"` -> `"- [ ]   [ ] a"`.
- **B6** `parse.rs`: a list item whose first block is a table or a rule
  loses its marker (`"- ***"` gives `Rule` then an empty `ListItem`).
- **B7** A link `other.md#anchor` does not scroll when `other.md` is
  already open in Source mode.
- Nits: Shift+Tab on a top-level item in a quote eats the quote's space
  (`"> - a"` -> `">- a"`); heading up on an indented code block; bold with
  the cursor right after `**bold**` nests instead of unwrapping; `Enter`
  continues lists in fenced code; anchors include inline HTML comments.

### Saving

- **S1** `write_atomic` uses a fixed temp name `.{name}.mdi-tmp`, written
  with `fs::write` (follows symlinks, truncates): a repo shipping that
  name as a symlink makes a save overwrite the link's target; two
  instances race on it.
- **S2** No `fsync` before the rename: a power loss can leave an empty file.
- **S3** (accepted for now) The rename makes a new inode: owner/group and
  hard links are not kept. **S4** (later, with file watching) Saving
  never checks if the file changed on disk.

### Speed

- **P1** `panel_git`: `render()` reads `.git/HEAD` from disk, on every
  frame while the panel is shown.
- **P2** `MainArea::update_preview` copies the whole text
  (`Document::text`) on the UI thread before choosing sync/async parse.
- **P3** Every edit notifies `MainArea`, and no view is `.cached()`: the
  whole window re-renders per keystroke. Fine at this size; revisit with
  measurements.
- **P4** `\r\n` or a lone `\r` in the editor text leaves the incremental
  re-parse no safe point (whole-rest re-parse or full parse).
- **P5** The dirty check's untouched head/tail only shrink until a save:
  after edits at both ends, an equal-length edit compares most of the file.

### Cleanup

- **C1** `dock.rs`: `Panel::default_position`, `Dock::position` unused;
  `Rc<dyn PanelHandle>` can be a `Box`; local `h_flex`/`v_flex` duplicate
  gpui-component's.
- **C2** `MainArea::close_active` and `confirm_unsaved` repeat the same
  prompt code.
- **C3** `active_tab()` vs inline `self.tabs.get_mut(self.active)`.

### Docs

- **D1** status.md: "links (styled, not clickable)"; "warnings go to the
  terminal, not to the window yet" (they go to both).
- **D2** architecture.md: claims scroll sync between modes (not built);
  building-blocks table is stale (parser "planned", gpui-component
  markdown viewer "in use"); `mdi_markdown` "parser, model later".
- **D3** editor.md: `TabItem` holds a "cached preview text" (now
  `PreviewState`); "overridable keys (to do)" is done, via
  `capture_action` in `views/source.rs`.

### Missing tests

Incremental reparse after a list and with `\r`; list items starting with a
table/rule; task toggle with several spaces; outdent in quotes; temp file
already present / dangling symlink in `write_atomic`; TOC with one marker
or markers in reverse order (both insert a second TOC).

## Architecture review

### Front-end / back-end

Not MVC: the line that matters is **GPUI or not**.

| Layer | Crates | GPUI |
|---|---|---|
| Domain, pure | `mdi_text` (edits), `mdi_markdown` (parser, model, commands) | no (tests enforce it) |
| App state & contracts | `mdi_core` (actions, Document, settings, file format, Dock) | yes, partly by accident |
| Views & wiring | `main_area`, `panel_*`, `app` | yes |

The pure layer is the strongest part: byte-offset APIs, no app state,
well tested, reusable as is.

Weak points:

- **The document model is a UI widget.** `Document` holds
  `Entity<EditorState>` (gpui-component): saving, dirty tracking and the
  Preview all read text through it, so none of it runs without GPUI. A
  deliberate trade (rope, undo, multi-cursor, search for free) and right
  for now. Owning the buffer is only worth it if Live mode demands it.
- **`mdi_core` mixes pure and UI code.** `file_format.rs`, `write_atomic`
  and settings parsing are pure; `Dock` is a full view; `TransactionExt`
  is editor glue. Saving should be testable without a window.
- **`MainArea` is the god object** (`main_area/src/lib.rs`, ~660 lines):
  tabs, prompts, saving, links, command dispatch, Preview events,
  rendering. The Preview's state lives in `TabItem`, so `MainArea`
  forwards every Preview event by hand.

### Crate split

- `mdi_text`, `mdi_markdown`: right.
- `panel_*`: tiny but justified (Cargo features; heavy deps later:
  `alacritty_terminal`, `gix`).
- `shared` vs `mdi_core`: fine rule, ~200 lines in `shared`. Cheap, keep;
  don't add a third such layer.
- `main_area`: the next split. Make the Preview an entity that owns its
  state and emits events (link clicked), then move it to
  `mdi_markdown_view` with a `PreviewStyle` instead of `ActiveTheme`.
  Inside `main_area`, split `lib.rs` into modules (tabs, commands, links),
  not crates.

### Maintainability and portability

~6,700 lines over 9 crates is proportionate. Little over-abstraction
(unused `Panel` methods, `Dock` in core); the risk is the opposite, one
view growing with every feature. Portability is good where it matters
(markdown + edits); blocking more reuse: the Preview (theme, `TabItem`)
and saving living in a GPUI crate for no technical reason.
