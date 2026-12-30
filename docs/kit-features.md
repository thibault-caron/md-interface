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
| File tree | `Tree` | maybe, with new file / rename / delete: arrow keys, multiple selection. Check reading folders only when opened |
| Outline | `Tree` | keep: less to gain |
| Search and replace in the folder | none | keep |
| Git: staging, commit, history, push, discard | none | keep |
| **Git diff view** | `Diff` | **replace, after a trial** |
| Terminal | none | keep |
| Read aloud | none | keep |
| Dictation | `SpeechState` | keep: no recognizer on Linux |

`Diff` has what ours lacks: copying text, syntax colors; also side by side,
unfolding unchanged lines, resolving conflicts. To check in the trial: very
large commits, following the file as it changes, double click to open a line.

## Kit features to switch on

1. The editor's line and occurrence commands: keys, and listed in the help
   palette (the kit gives them no key on Linux, and the palette skips the
   kit's own bindings).
2. Drag tabs to reorder them: `TabBar::on_reorder`; we keep the order.
3. Fold headings and code blocks in Source: the editor folds, our highlighter
   says where (`InputHighlighter::fold_ranges`).
4. Toggle comment (knows Markdown's `<!-- -->`): needs the file's language
   set on the editor.
5. Colors for JSON (grammar already compiled in), then TOML and YAML (each
   adds build time).
6. Show spaces and tabs: `EditorState::set_show_whitespaces`.
7. Lint marks beside the scrollbar: the overview ruler decorations.
8. A settings form: the largest, so last.

Order: 1; then 2 with "reopen the last closed tab"; then 3; then the `Diff`
trial on a branch.
