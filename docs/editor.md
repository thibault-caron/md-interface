# Editor: documents, Source mode, edit API, Visual mode

## Document and tabs

- `mdi_core::Document` (`crates/core/src/document.rs`): `path`, `kind`
  (`shared::FileKind`), `editor: Entity<EditorState>`, `dirty`, and a private
  `SavedText` (a cheap rope clone of the saved text, plus how many bytes at
  each end are untouched since). `note_edit` updates `dirty` from the
  editor's `InputEditsEvent`: different lengths means dirty; same length
  compares only the edited window. Undoing back to the saved text clears it.
  The editor's undo   manager is private, so there is no version number to
  compare instead.
- Files load in the background (`main_area/src/opening.rs`):
  `LoadedFile::read` (UTF-8 only) off the UI thread, then `Document::new`
  creates the editor state. Creating it **needs the `Window`**, which is
  why `MainArea::open` and the `OpenMatch` subscriptions take a window
  (`cx.subscribe_in`). Until then the tab is a `Loading`, not a `TabItem`:
  loading tabs come after the others and `active` counts them too, so
  `tabs.get(active)` is `None` while the active file loads. Never index
  `tabs[active]` without that check.
- Line endings and BOM: `mdi_core::FileFormat` (`file_format.rs`). Reading
  turns `\r\n` into `\n` and strips a UTF-8 BOM, so the editor, the dirty
  check and future commands only ever see `\n`. `SaveJob::write` puts the file's
  style back (the first line break decides; mixed files get unified). Text
  pasted with `\r\n` is normalized at save time, not in the buffer.
- Saves run in the background: `MainArea::save_tab` takes a snapshot
  (`Document::start_save`), writes it off the UI thread (`SaveJob::write`)
  after the tab's earlier saves, then calls `Document::finish_save`. Edits
  made meanwhile are noted against that snapshot too, so they leave the
  tab dirty. `TabItem::save` is the last one, which closing and quitting
  wait for (`MainArea::settle`).
- Files changed by another program: `Document::on_disk` is the file as we
  last read or wrote it, a `Stamp` (date, size) and its text (the dirty
  check's rope, so no copy or hash). `OnDisk::is_changed` compares the
  stamp, then the content if it differs. `save_tab` checks it just before
  writing and asks to overwrite.
- Reading them again (`crates/main_area/src/disk.rs`): `FolderWatcher`
  (`crates/core/src/watch.rs`) watches the folders of the open files, one
  level deep, and each tab told of is checked 100 ms later, off the UI
  thread. `OnDisk::state` tells our own saves (same stamp or text). The
  difference is applied as a `Transaction`, unless the tab is dirty: then a
  `Notice`. `Document::version` tells an edit or a save made meanwhile: the
  check starts over. UI tests have no watcher (no `InApp` global): they
  call `MainArea::file_changed`.
- `SaveJob::write` goes through a temporary file `.<name>.<process id>-<n>.mdi-tmp` renamed
  over the original; follows symlinks and keeps permissions. Refuses
  read-only files. On Windows the rename is retried for ~150 ms, since
  antivirus/indexers briefly lock files, and uses `ReplaceFileW` (keeps the
  creation date, ACLs and attributes) instead of a plain rename.
- `MainArea::open` matches already-open tabs by path as given, then, once
  the file is read, by `TabItem::real_path`
  (canonical paths: symlinks, `..`, and letter case on Windows).
- `text().to_string()` on the editor's state copies the whole text: not per
  keystroke, nor on the UI thread for a big file.
- `main_area::TabItem` = `Document` + `ViewMode` + the tab's
  `mdi_markdown_view::SharedParse` (markdown only) + the view, an
  `Entity<MarkdownView>` (list scroll state, selection; made the first
  time the view is shown) + the subscription to the editor's
  `InputEditsEvent`. On each edit `MainArea` calls `note_edit`, notes the
  edit in the parse and syncs it (`MainArea::sync_parse`): re-parse a
  window around it on the UI thread, or the whole text off it (then sync
  again for the edits made meanwhile). The Source colors, the view and
  the outline all read that one parse; the view catches up on render
  (splices the changed blocks, or starts over after a whole parse).
  `MainArea` opens the links the view emits (`ViewEvent::LinkClicked`).
  Text being composed (input methods, dead keys) sends no event until it is
  done, then one edit of the whole text: `rope_text::changed` finds what
  really changed, and `follow_composed` does it at each key in Visual mode.
- Whatever changes the active tab ends with `MainArea::active_changed`. What
  ends late (a load, a close after a save) gives the tab the keyboard only
  if `has_keyboard`: the user may be typing in a panel.
- Unsaved changes: `MainArea::close_active` for a tab;
  `Workspace::before_leaving` (`app/src/leaving.rs`: the programs running,
  then `MainArea::before_leaving`) for the window's close button, another
  folder, and `Ctrl+Q` (`windows::quit`, every window). They ask through
  `window.prompt`. On Linux GPUI draws that dialog itself.

## Source mode: gpui-component's editor

Source mode uses `gpui-component`'s code editor rather than our own. It
already has the hard parts (IME, multi-cursor, undo grouping, soft wrap,
search, big files) and hooks we need later: diagnostics with hover popups,
code actions (for "fix this"), range decorations and a highlighter
interface. It comes with `gpui-kit`, so it costs no extra dependency.
`Document` owns the `Entity<EditorState>`; every view of the tab reads the
same one, Visual mode too (see below).

Its public API has no "several edits, one undo step" call, so
`TransactionExt::apply` composes the edits into a single replacement of the span
they cover and sends that. For a "fix all" spread over a big file the span can
be most of the file; that is one string build per command, not per keystroke.

API entry points (in `$R/gpui-base-1.2.0/src/input/`, see the
`gpui-api-lookup` skill): `EditorState` builder methods (`line_number`,
`soft_wrap`, `language`, `searchable`, `tab_size`) and `value`, `text`
(rope), `selected_range`, `set_selected_range`, `replace`, `insert`,
`selections`, `diagnostics_mut`; the `Editor` element (`appearance`, `h`,
`readonly`). Key bindings live in the `Input` key context.

### Syntax highlighting: our parser, not tree-sitter

Markdown files get colors in Source mode from `main_area/src/views/highlight.rs`,
an `InputHighlighter` (the editor's parser-independent hook) installed
with `EditorState::set_highlighter_factory` when a markdown tab opens.
Its colors come from `mdi_markdown`: the parser records **marks**
(`model::Mark`: heading, bold, `**` delimiter, link url, list marker,
table pipe... in *source* bytes, sorted, nested) next to the blocks, and
`Parsed::marks_in(range)` returns those over the visible lines. The
highlighter merges nested marks into runs and takes each style from the
theme's syntax styles by name (`title`, `emphasis.strong`, `link_uri`...),
so it follows the light/dark theme. Bold, italic, strikethrough and table
headers, which the default themes leave uncolored, take theirs from
`main_area/src/colors.rs`, as the view does. It does not parse: it reads the tab's
`SharedParse`, which `MainArea` re-parses around each edit (in its
`InputEditsEvent` handler, before the next frame asks for styles) or
whole off the UI thread when the window (or the file, on open) is over
256 KB. Its `update` hooks do nothing.

**Why not the editor's tree-sitter highlighting** (decided 2026-12-14,
after trying it on a branch): `gpui-kit`'s `tree-sitter-markdown` feature
works with two lines of code, but

- its queries skip tables, strikethrough, task boxes and inline HTML;
- it is a second parser next to pulldown-cmark, so Source colors and
  the view could disagree on edge cases, and lint would parse again;
- cost (measured, debug, Windows): the first build after enabling it took
  6 min (rebuilds `gpui-component` and dependents), `target/debug` grew
  by ~290 MB (part of it stale artifacts); later builds are unaffected.
  The markdown grammar alone is 4.3 MB of generated C.

What tree-sitter would give that we don't have: colors *inside* fenced
code blocks, by language (one grammar feature per language, ~seconds to
tens of seconds of one-time build each, by `parser.c` size), and folding
from the syntax tree. If wanted later, enable tree-sitter only for code
block contents (their ranges are in the marks) and keep our marks for the
markdown itself. Folding comes from our blocks too:
`Parsed::folds` lists heading sections, fenced code and front matter, and
`main_area/src/folding.rs` gives them to the editor as line ranges, after each
edit (the editor forgets those around it).

### Measured cost (debug build, 2026-12-12)

Text files opened in Source mode, memory after load:

| File | RSS | Above the 1 KB case |
|---|---|---|
| 1 KB | 193 MB | (GPUI baseline: GPU, fonts, window) |
| 10 MB | 231 MB | +39 MB |
| 50 MB | 403 MB | +211 MB |

About **4× the file size**, vs ~1.2× for a bare rope: line and wrap layout,
undo history, maybe a second copy of the text. Fine for normal markdown
files. If huge files matter: turn soft wrap off above a size threshold, or
look for the duplicate copy. Loading 50 MB costs ~1.4 s of CPU; idle CPU is
~1% (probably the cursor blink).

## Requirements from markdown commands and lint

Markdown commands and lint auto-fix (see [commands-and-lint.md](commands-and-lint.md)) need
these from the editor. Status in brackets.

1. **One edit API** *(done)*. Every change made by code (formatting command,
   lint fix) goes through `TransactionExt::apply`; typing goes through the editor
   itself. Never change the text another way.
2. **One transaction = one undo step** *(done)*. "Fix all" or "format
   table" touches many places but must undo with a single `Ctrl+Z`.
3. **Selections as byte ranges** *(one range today)*, so commands receive
   and return plain ranges. Multi-cursor commands later can read
   `EditorState::selections()`.
4. **Positions that survive edits** *(`Transaction::map_offset` done)*.
   Diagnostics and selections are stored as offsets and shifted by each
   transaction, so they stay on the right text until the next lint run. The
   editor's own `DiagnosticSet` may already do this; check before duplicating.
5. **Overridable keys in the editor** *(done)*. `Enter`, `Tab` and
   `Shift+Tab` are the editor's own actions; `views/source.rs` intercepts
   them with `capture_action` and runs list continuation, list indent or
   table-cell moves, falling back to the editor's action when the command
   does not apply.
6. **Edit notifications** with the changed range *(used by the dirty
   flag)*: `InputEditsEvent` on the editor
   entity gives each `InputEdit` and the rope after it.

## Edit API: `Transaction`

`mdi_text` (`crates/text`, no dependencies, so `mdi_markdown` stays free
of GPUI: see [portability.md](portability.md)), re-exported by `mdi_core`:

- `Edit { range, text }`: byte range in the text *before* the transaction.
- `Transaction { edits, selection }`: non-overlapping edits in any order,
  optional selection (byte range in the *new* text) to set afterwards.
- `compose(old)` returns the covering span and its replacement (pure, tested).
- `map_offset(offset)` moves a position through the transaction (pure, tested).
  `map_offset_after` is the same, except text inserted exactly at the
  offset ends up before it (a cursor where `- [ ] ` is inserted moves
  after it).
- `apply(&editor, window, cx)`, from the `mdi_core::TransactionExt` trait
  (`crates/core/src/edit.rs`, the only part that needs GPUI), selects the covering span and calls
  `EditorState::replace`, an atomic edit, so it is one undo step.

## Visual mode

The view, with a cursor when unlocked: it draws the blocks, hides the markup
except at the cursor, and maps places between the source and the drawn text.
Its parts:

- The parser's part of the mapping: `Parsed::source_of` and `text_pos_at`
  ([parser.md](parser.md#crate-cratesmarkdown-crate-name-mdi_markdown)).
- The cursor. Unlocked, the tab's `MarkdownView` has
  `set_cursor(Some(byte))`; the `EditorState` owns the cursor. A click emits
  `ViewEvent::CursorPlaced` with the hidden markup at that place,
  `cursor_in` picks the side (with the text before, but after a line's
  `> ` or indent), `MainArea::move_cursor` moves the editor's, and the next
  render draws it.

- The keys (`markdown_view/src/cursor.rs`). The cursor moves through the
  drawn text (`TextPos`; steps in `mdi_markdown`'s `selection.rs`), then is
  mapped to the source. `placed` remembers the drawn place, as two may share
  a source byte. `Caret::row_end` tells the end of a wrapped row from the
  start of the next (GPUI only knows the first). Up, down and pages read the
  text layouts of the rows on screen (`rows`); what is not on screen is
  scrolled there and the move finished after that frame (`finish_move`).

- Typing. The view knows nothing of the editor: the host
  (`main_area/src/visual_edit.rs`, keys in `views/visual.rs`) turns keys into edits of
  the `EditorState`. What to edit is decided by pure functions on the parse
  (`mdi_markdown`'s `drawn_edit.rs`): `delete_drawn`, `delete_between` (a
  selection), `enter_drawn`, `write_drawn` (an empty line, a table's cell).
  They need a parse that matches the text (`SharedParse::current`); while a
  whole parse runs, typed text goes in as in Source and the other keys wait.
  - Typed text goes through `VisualInput`, an `InputHandler` that hands it to
    the editor's own (undo groups, input methods), though the view has the
    focus.
  - Undo and redo are not public in gpui-kit: only the editor's element
    listens to them. `visual_replay` has it laid out for one frame, unseen and
    as large as in Source (else every line wraps again), then sends it the
    action.
  - A run of `Backspace` is one undo group of the editor, left open
    (`apply_open`, `Deletes`). `Transaction::apply` closes it; an edit made
    another way must call `end_deletes` first, or it is undone with it.
  - The parse has no trailing spaces nor empty lines (nor code's last ones).
    `SharedParse` keeps the text its parse is of (`source`), so the two
    always match. `Parsed::undrawn_at` tells
    the cursor is at such a place (`Undrawn`).
  - Empty lines: `Parsed::empty_lines` reads those of one gap between blocks
    from the text, for the rows on screen only: kept in the parse, an edit in
    a gap would change a block the re-parse leaves alone. In the view, gap
    `n` is above block `n`; `place_beside` finds the next place over gaps and
    folded blocks. At most 1,000 lines of a gap are looked at.
  - The view's selection is given to the editor before a command
    (`visual_selection_to_editor`) and taken back after the edit
    (`visual_edited`, once the parse has followed).

- The markup at the cursor (`mdi_markdown`'s `reveal.rs`). `reveal_at` tells
  what to show, `revealed` gives a parse whose block at the cursor has that
  markup as text (`Style::MARKUP`, source map included), so moves, clicks and
  edits work on it as on any text. Each view has its own (`Revealed`);
  `SharedParse` never does. Code that reads places of a view
  uses its `parsed()`/`drawn()`, not the shared parse.
  - A `TextPos` in that block changes meaning when the reveal does:
    `show_markup` drops `placed` and the selection, and does nothing while
    something is selected or the mouse drags. Compare source bytes instead.
  - Moves stop at the outer side of markup they come to (`Outer`), except a
    code block's fences: another line, reached once in the block.
  - Blocks with no text (`Block::is_textless`: rules, images) or not drawn
    (`Block::is_unseen`: comments, link definitions) show all their source.
    The latter have no row before that: moves find them by block
    (`place_beside`), and a selection skips them.

- The `+` buttons of a table are made only for the cell under the mouse
  (`MarkdownView::over`): on each row, 1000 rows drew 50% slower. A click
  places the cursor, then sends `ViewEvent::TableEdited` for the host's
  `edit_table`.

- Copy and cut (`mdi_markdown`'s `copy.rs`): `copy_between` gives the source
  of a selection, with the delimiters, fence or table header it cuts off;
  `pasted` drops a marker the line already has.

- The lock (`TabItem::locked`): the view gets no cursor and no editing keys.
  Ask `TabItem::edits_visual`, not the mode, for what
  needs a cursor. The editor's own read-only mode (it keeps the undo steps) is
  only set while its search panel is open in a locked view (`find.rs`).

Its limits: [features.md](features.md).

Visual mode works on the same `EditorState` text as Source, so undo and the dirty flag stay shared.
