# Our features and gpui-kit's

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
| File tree | `Tree` | possible, for its features, not for less code: see [below](#the-file-tree-on-the-kits-tree) |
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

The "Files" panel on the left. Checked in the kit's source on 2026-12-31, not
tried; not decided.

- **Gained:** arrow keys, multiple selection (`TreeState::multiple`),
  `Shift+F10` for a row's menu, roles for screen readers.
- **Kept:** colors by type, as we draw each row (`render_item`); the
  right-click menus (`Tree::context_menu`); reading a folder only when it is
  opened (`TreeItem::folder(true)`, then `TreeEvent::Expanded`).
- **Code:** about the same. Of the panel's 633 lines, the kit replaces some
  40-60 (list, click, open and close); names, files on disk, menus and
  watching stay (~500). What is below adds about as many.
- **To write:** `set_items` drops the selection, so put it back after each
  reload; its ids are text, so keep a map to the paths (names that are no
  UTF-8); a row for the name being typed; a click on a file opens it.
- Without the kit: arrow keys alone are perhaps 50 lines in our panel.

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
7. Lint marks beside the scrollbar: the overview ruler decorations.
8. A settings form: the largest, so last.

Next: 7.
