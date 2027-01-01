# Features

What works today, for users, with its limits. Read it when changing a
feature or checking what exists; update it when a feature starts working or
a limit goes away. Next step and known problems: [status.md](status.md).

## What works

- **Help palette** (`F1` or `Ctrl+Shift+P`): a centered popup that lists
  the shortcuts, built from the keymap, with where they work (Markdown,
  Source, Visual, "Visual, locked", Image, Terminal, or everywhere). Not those inside the
  search, the git panel and a diff. Typing filters it by name, scope or key.
  `Up`/`Down` + `Enter`, or a click, closes the popup and runs the command
  on the view that had focus (for example bold on the Source selection).
  Commands that don't apply to that view are grayed out. `Escape`, the same
  shortcut again, or a click outside closes it. Also lists the commands
  without a shortcut (`without_key` in `app/src/keymap.rs`).
- **Docks:** the left dock (Files and Search), the right dock (Outline and Git) and
  the bottom dock (Terminal) open and close on their own, so the file tree
  and the outline can be shown together, like Zed.
  - `Ctrl+B`: left dock. `Ctrl+Alt+B`: right dock. `Ctrl+J`: bottom dock.
  - `Ctrl+Shift+E` / `Ctrl+Shift+F` / `Ctrl+Shift+O` / `Ctrl+Shift+G` / `` Ctrl+` ``: file
    tree / search / outline / git / terminal.
    Pressing the shortcut of the panel already shown gives it the keyboard;
    if it has it, hides its dock, like Zed.
  - **Status bar** (bottom of the window): one small icon button per panel,
    Files and Search on the left; the cursor's position and the word count, Terminal, then Outline / Git on the right. Click shows or
    hides the panel; the button is highlighted while its panel is shown,
    and its tooltip gives the shortcut.
  - **Resize:** drag the edge of a dock that touches the main area; a
    double click on it gives the default size back (sides 260 px, bottom
    240 px). Sides take 140 px to 40% of the window, the bottom 80 px to
    70%. Sizes are kept between launches, in `state.json` next to
    `settings.json` (written by the app; safe to delete).
- **Folder tree:** expands folders when clicked, reading each folder from disk
  only when opened. Clicking a file opens it in a tab, or switches to its tab if
  it's already open. Hides `.git`, `target` and `node_modules`. Names are
  colored by type: folders blue, markdown green, JSON yellow, YAML purple,
  TOML cyan, other text in the text color, files that are not text (images,
  PDF, archives...) faint. By the extension alone (`FileKind`): the file is
  not read, so an unknown binary looks like text. `Ctrl+N` asks in the tree for
  the name of a new file, next to the one shown (`notes/a.md` makes the
  folder too), and opens it; its menu does the same in any folder. A name
  that is taken is refused: nothing is overwritten. Open files follow a rename
  or a move, with their undo and unsaved changes.
  - **Keys:** `Ctrl+Shift+E` gives it the keyboard, as does clicking a
    folder. `Up` / `Down`, `Home` / `End`; `Right` opens a folder, `Left`
    closes it or goes to the one around; `Enter` opens; `F2` renames;
    `Delete` moves to the trash (asks first); `Escape` goes back to the text.
  - **Several files:** `Ctrl+click`, `Shift+click`, `Shift+Up` / `Down`,
    `Ctrl+A`. `Enter`, `Delete` and the right-click menu (Open Files, Copy
    Paths, Move to Trash) are then for all of them; more than 10 files open
    only after a question. The selection stays when the folder changes on
    disk; closing a folder and opening it again drops what was selected in it.
- **Right-click menus**, with the shortcuts where there are some:
  - a tab: Close, Close Others, Close to the Right, Close Saved, Close All
    (one question for all the files not saved; "Cancel" closes none), Reopen
    Closed Tab, Copy Path, Show in File Manager;
  - the text, in Source and Visual: Cut, Copy, Paste, Select All, Find, Replace, and in
    markdown Format, Insert, Table (on a line with a `|`) and Fix All Lint
    Problems. The cursor goes under the mouse, unless it is on the
    selection. Visual locked: Copy, Select All and Find. With the `speech`
    feature, in markdown: [Read Aloud from Here](#reading-aloud);
  - a link: also Copy Link Address; an image in Visual, or its caption:
    Copy Image Address, as written;
  - a file or folder of the tree: New File…, New Folder…, Copy Path, Copy
    Relative Path, Show in File Manager, Open in Default App (files),
    Rename…, Move to Trash… (asks first); several selected: see above;
  - a heading of the outline: Move Section Up / Down, Promote, Demote;
  - the git panel: Stage or Unstage, Discard Changes, the paths; a commit:
    Copy Commit Hash, Copy Subject;
  - the terminal: Copy, Paste, unless its program takes the mouse.
- **Search and replace in the folder** (`Ctrl+Shift+F`, `Ctrl+Shift+H`):
  [Search](#search).
- **Outline:** the headings of the active markdown file (also those in
  lists and quotes), indented by level, one line each (long ones end in
  `…`; inline HTML tags left out, `<br>` read as a space). Clicking one puts the cursor on it in Source, scrolls to it
  in Visual, or does both in Visual unlocked. A heading with subheadings has a chevron (`▾`/`▸`) that
  folds them, like folders in the file tree; folds belong to their file
  (the same heading in another file stays open) and last across edits and
  tab switches while the heading's text, and those of same-named headings
  above it, don't change (folds follow the `#anchor` id). It follows the active tab and is rebuilt from the
  tab's parse (no parse of its own) 300 ms after typing stops, only if
  the edits touched a heading (typing in prose costs nothing); a click
  right after typing still lands on the heading. The heading of the section
  the cursor (Source) or the top of the view (Visual) is in is highlighted
  and kept in view; inside a folded heading, that one is. Two buttons at
  the top fold and unfold all (a lone top heading, the title, stays open).
  `Ctrl+Shift+O` puts the keyboard in its field (again: hides the panel).
  Typing there **filters** the headings, shown with those they are under
  (faint). `Up` / `Down` select one, `Enter` goes to it, `Left` / `Right`
  fold and unfold (without a filter), `Escape` empties the field, then hides
  the panel.
- **Moving a section** (a heading and all under it; Source, and Visual
  unlocked; one undo step): drag its heading in the outline onto another, to
  go before it, or under the last one, to the end. `Alt+Up` / `Alt+Down`
  there swap it with the section of the same level above or below,
  `Alt+Left` / `Alt+Right` promote or demote it: a `#` less or more on each of its
  headings (`===` titles too). The heading's menu does the same, and the help palette
  for the section the cursor is in. Refused, with a message: headings in a
  list or a quote, levels past 1 or 6, half a `<details>` or a move out of
  one, or an unclosed code block, comment, `<pre>`... that would take in
  what comes after.
- **Tabs:** one per open file. `Ctrl+Tab` / `Ctrl+Shift+Tab` (or
  `Ctrl+PageDown` / `Ctrl+PageUp`) switch tabs,
  `Ctrl+W` closes one, as do its `×` (a `•` while modified, `×` with the
  mouse over the tab) and a middle click, shown or not. Drag a tab onto
  another to move it, before or after it (a line shows where); it is then the
  one shown, and the order is kept with the session. Not the tab of a file
  still loading, nor a diff's. `Ctrl+Shift+T` (not in the terminal, where it
  opens a shell) opens the last tab closed again, then the one before...: at
  its place, with its cursor and scroll, but not its mode, undo nor what
  was not saved. Forgotten when the window closes or changes folder. Files load in the background: the tab shows at
  once, says "Loading" after 0.2 s, and can be closed or left meanwhile.
- **Sessions:** a folder opens as it was left: its tabs in order, the one
  shown, each one's cursor and scroll (by block in
  Visual; the view mode is always `"default_mode"`), and which panels are open. `mdi` alone opens those
  open at the last quit, `mdi .` the current one; `mdi <file>` adds the file to its
  folder's tabs. Files gone since are left out. Saved a second after a tab
  or panel changes; places in the files only when quitting. Not kept: unsaved
  text, undo, folders expanded in the tree, closed sections, the window's
  size. The sessions of the 100 folders used last are kept. Every tab is read when the folder opens.
- **Changing folder:** `Ctrl+O` asks for a folder and opens it in the window,
  as it was left; `Ctrl+R` lists the last 20 opened (typing filters by name
  or path; `Enter` alone goes back to the one before). Asks about unsaved
  files first.
- **Several windows**, one folder each: `Ctrl+Shift+N` asks for a folder and
  opens it in a new window, as does `Ctrl+Enter` in the recent folders. A
  folder already open: its window comes to the front. Closing a window leaves
  the others; `Ctrl+Q` quits them all, after asking about each one's unsaved
  files ("Cancel" closes none), and `mdi` alone opens them all again. Close
  them one by one, and only the last one comes back.
- **One app:** `mdi` run again, or a file opened from the file manager, goes to
  the app already running: a file opens in the window of the closest folder it
  is in, a folder in its own window or a new one, `mdi` alone shows the window
  used last. If the app does not answer for 5 s, a second one starts. The
  desktop may only flag the window instead of bringing it to the front.
- **Files changed by another program** (an AI agent, git, another editor):
  an open file is read again within a moment, as one undo step; the cursor
  and the scroll stay on their text. With unsaved changes, the tab keeps them
  and a notice offers to reload (undo brings them back); it stays if they
  are undone, so they can be redone. While a dead key or an input method
  composes text, the reload waits. A file deleted keeps its tab, `Ctrl+S`
  writes it again, with its folder if need be, and closing or quitting asks first; a folder that
  comes back (another git branch) is seen within 2 seconds. The file tree follows files added,
  deleted and renamed in the folders shown. Drives that tell nothing (some
  network ones): open files are checked when the window is used again, the
  tree is not. `settings.json` and the images shown are followed too; search
  results are not yet.
- **Terminal** (`` Ctrl+` ``; at the bottom, or on the right: `Ctrl+Shift+J`
  or the button in its header moves it, and what runs goes on): your shell (`$SHELL`) in the
  window's folder, started the first time it is shown; hidden, it keeps
  running. All colors, bold, italic, underlines, wide characters, dead keys
  and input methods, 10,000 lines of history (wheel, `Shift+PageUp` /
  `PageDown` / `Home` / `End`). Select with the mouse (double click: a word;
  triple: a line), `Ctrl+Shift+C` / `Ctrl+Shift+V`; on Linux the middle button
  pastes what was selected last. Text in Source's font and size, zoom too.
  With the keyboard in it, keys go to the shell, `Ctrl+N`, `Ctrl+W`, `Ctrl+R`, `Ctrl+B`,
  `Ctrl+S` and `Ctrl+Q` too (click a file first to use them on it); the
  app keeps `F1`, `` Ctrl+` ``, `Ctrl+Tab`, `Ctrl+1/2/3`, the zoom and
  the `Ctrl+Shift` ones. Programs that ask for it get the mouse (hold `Shift`
  to select instead) and the kitty keyboard protocol, which tells
  `Shift+Enter` from `Enter`; for others the two are the same. Closing the
  window, quitting or changing folder asks first if a program is running
  (not on Windows, nor for one put in the background with `&`). Several
  shells, one per tab in the panel's header, also when there is only one: `Ctrl+Shift+T` or `+` opens one,
  `Ctrl+PageDown`/`PageUp` go through them, `Ctrl+Shift+W`, a middle click or
  `exit` closes one (asking first if a program runs in it); closing the last
  hides the panel. A tab takes the name its program gives it. Tabs are not
  reopened with the app. `Ctrl+click` opens what is underlined under the
  mouse while `Ctrl` is down: a web address in the browser, a file that exists
  in a tab, at its line (`docs/status.md:12`, `a.md#L12`; not the column).
  Paths start from the folder the shell is in (Linux only) or the project's.
  Links marked by programs work too (web, mail and files only). Not found:
  names with spaces, and addresses a program itself cut over two lines. Its
  place is remembered, for all folders (windows
  already open keep theirs). On the right it has a width of its own, 760 px
  (about 80 columns) until resized, at most 60% of the window, and hides the
  outline and the git panel while shown.
- **View modes:** **Visual** (the text as rendered) and **Source**, two icons at the
  top right, change the view inside the same tab. `Ctrl+1`: Visual locked, to
  read; `Ctrl+2`: Source; `Ctrl+3`: Visual unlocked, to edit. `Ctrl+Shift+V`, or
  a click on an icon, switches and keeps the lock. Non-markdown files
  only offer Source. Switching keeps the place in the file, by block (inside
  a very long one, its start), and leaves the cursor where it was; a closed
  `<details>` stays closed.
- **Visual mode, unlocked:** edits the text as it is drawn, with
  Source's cursor and undo. A click puts the cursor in the text. The keys move it
  as in Source: arrows, `Ctrl`+left/right (words), `Home`/`End` (of the row),
  `PageUp`/`PageDown`, `Ctrl+Home`/`Ctrl+End`; with `Shift` they select.
  `Ctrl`+up/down scroll. `Ctrl`+click opens a link.
  Copy and cut give markdown: bold stays bold, even half of it; over several
  blocks each keeps its marker, a part of a code block its fences, rows their
  table's header. A part of one text is copied without its marker, code
  as it is, cells of one table with tabs between. What is pasted is read as
  markdown (a list cut and put back does not get its first bullet twice).
  The markup at the cursor shows, dimmed, and is edited like the rest: `**`,
  `*`, `~~`, backticks, a link with its url and inline HTML tags when the cursor is in
  or against them, the backslash of an escaped character (`\*`) or line break next to it, a heading's `#`s, the fences of a code block or front matter. It
  hides again when the cursor leaves, and stays as it is during a selection.
  Markdown typed becomes what it means (`# `, `- `, `**b**`), and the keys of
  the markdown commands (`Ctrl+B`, `Alt+C`...) work.
  `Backspace`/`Delete` (one undo step for a run of them; with `Ctrl`: a word) and typing over a selection act on
  what is drawn: hidden bold around stays, or goes with its last letter;
  an escaped `\*` whose backslash is hidden goes whole; what closes a heading (`===`, a last `##`) stays
  with it or goes, and an underlined heading joined with the text below gets a
  `#`; link definitions and comments in a selection are kept;
  shown `**` are characters like others.
  Blank lines: the first one between two texts is only the space there, each
  one more is an empty row (not when locked: markdown ignores them, and
  the MD012 fix removes them). The arrows and clicks reach them, `Enter` adds
  one, `Backspace`/`Delete` takes one; a selection goes over them but cannot
  end on one. Nothing typed there joins the texts around.
  `Backspace` at the start of a text takes its marker (`# `, `- `, `> `), then
  joins it to the one above. `Enter` starts a paragraph or a list item (on an
  empty item or quote line: out of it), in a table goes a row down;
  `Shift+Enter` breaks the line; `Tab` as in Source for lists and tables,
  four spaces in code. `|` typed in a cell is escaped; a cell its row does not have is added.
  With the mouse over a table, a `+` at the left of the row adds one below,
  and a `+` above the column adds one at its right (`Alt+T`, then an arrow, for
  the other sides).
  A rule and an image without a caption show their markup (`---`,
  `![](a.png)`) when the cursor is there, by an arrow, a click or `Backspace`
  after them; a selection that goes over one deletes it whole.
  A comment and a link definition (`[label]: url`) are drawn, dimmed, only
  while the cursor is there: by an arrow or `Backspace` after them (nothing
  to click before). A selection made from elsewhere goes over them.
  Limits: a heading's underline (`===`), list bullets and quote marks never show
  as text; the cursor skips closed sections, `</details>`, a second definition of
  a label, and one that starts a list item or a note;
  a selection cannot end on an empty line; `Enter` over a selection only
  deletes it when that starts a whole parse (over 256 KB).
  **Lock** (`Ctrl+Shift+L`, or the padlock or pencil right of the mode switcher): this
  tab's Visual mode has no cursor and takes no edit, until unlocked;
  `Ctrl+S` saves it without the fixes of `"fix_on_save"`.
  Source stays editable. Unlocking drops the selection.
  **`"default_mode"`**: how every Markdown file opens, `"locked"` (Visual
  locked, the default), `"visual"` (unlocked) or `"source"`; also one of a
  session or closed before. A link to a `#part` of a file opens it in Visual.
- **Source mode: editing and saving.** Uses `gpui-component`'s code editor
  (`EditorState`): typing, selection, multi-cursor, copy/paste, undo/redo,
  soft wrap, line numbers; only the visible lines are laid out.
  `Ctrl+F` / `Ctrl+H`: [find and replace](#find-and-replace-in-the-file).
  The editor's line commands, in every file: `Alt+Up` / `Alt+Down` move the
  line (or the selected ones), `Ctrl+Shift+K` deletes it, "Copy line up" /
  "down" are in the help palette. Moving lines of an ordered list does not
  renumber it. `Ctrl+D` selects the word, then its next occurrence too,
  `Ctrl+Shift+D` all of them; `Alt+Shift+Up` / `Down` (Windows:
  `Ctrl+Alt`) add a cursor above or below. `Ctrl+/` comments the lines out,
  or back in: `<!-- -->` in Markdown, `#` in TOML, YAML, shell and Python,
  `//` in JSON (plain JSON does not allow comments), C, Rust, JavaScript and
  TypeScript, also HTML and CSS. In Markdown it is `<!-- -->` everywhere, in
  front matter and code blocks too, where it is wrong. Not in Visual.
  Files in [these languages](#limits) have colors; a key takes longer in a big one
  (dev build, 200 KB: 13-15 ms, 9 as `.txt`; 5 MB of JSON: 45 and 9 ms).
  `Ctrl+S` saves (temporary file + rename, keeps symlinks and permissions;
  refuses read-only files). CRLF line endings and a UTF-8 BOM are kept as
  the file had them (the editor works on `\n` text internally).
  The tab shows `•` while the text differs from the file on disk (undoing
  back to the saved text removes it). After `Ctrl+S`, "Saved" shows next to
  the mode switcher for 1.5 s. Save errors show in red above the editor until
  closed (`×`) or the next save. A file or link that can't be opened is told in a
  corner for 8 s, longer with the mouse on it.
  Saves run in the background: a slow disk doesn't freeze the window, and
  what you type during a save stays unsaved until the next one.
  If another program changed the file since, saving asks before
  overwriting it.
- **Folding in Source** (markdown): the arrow left of a heading folds its
  section, up to the next heading of its level or above; also fenced code and
  front matter. `Ctrl+K Ctrl+L` folds or opens the one the cursor is in,
  `Ctrl+K Ctrl+0` all of them (the document's title stays open), `Ctrl+K Ctrl+J` opens
  all. Going to a hidden place opens it: the outline, `F8`, a link, the search,
  coming from Visual there. What is hidden goes with a cut of its line. Limits: editing a folded heading's line opens it; a
  file that does not end with a line break shows its last line; not kept when
  the tab closes; Visual folds apart from Source.
- **Folding in Visual** (locked or not): the arrow left of a heading, shown
  while the mouse is on its line or once folded, folds its section. The same
  keys, `<details>` included; without a cursor, `Ctrl+K Ctrl+L` takes the
  section at the top of the view. What hides the cursor, a link's or the
  outline's target, or a match opens. Copy takes what is folded, also when locked;
  reading a selection aloud leaves it out. Limits: not code blocks, nor
  headings in a list or quote; not kept when the tab closes.
- **Source mode colors for markdown:** headings, bold, italic,
  strikethrough, inline code and code blocks, links (text and url apart),
  HTML, list markers and task boxes, alerts' `[!NOTE]`, quote markers, rules, table header
  and pipes; syntax characters (`#`, `**`, fences...) are dimmed. Same
  parser as Visual, so both agree; colors follow the theme.
- **Spaces and tabs in Source**, off by default: "Toggle whitespace" in the
  help palette (no key) shows a `•` for each space and a `→` for each tab, in
  every tab of the window. Remembered for the next windows and launches. Not
  in Visual.
- **The same colors in Visual:** headings, bold, italic,
  strikethrough, inline code, links, list markers and table headers.
  `"visual_colors": "all" | "headings" | "none"` (default `"all"`; `true` /
  `false` mean `"all"` / `"none"`). In nested markup the innermost gives the
  color, in both. Source always has its colors. Code
  blocks: "Colors of code", further down.
- **Line numbers in Visual**, off by default: `"visual_line_numbers": true`
  shows in the margin the file's line of each block, line of code and table
  row (and of the empty lines drawn, with a cursor). They skip what is not
  drawn, such as blank lines and code fences; a paragraph written on
  several lines has only its first. The text moves only in a window too
  narrow for its margin to hold them.
- **Unsaved changes are never lost silently:** closing a modified tab asks
  Save / Don't Save / Cancel. `Ctrl+Q` and the window's close button ask once
  for all modified files (Save All / Don't Save / Cancel). A failed save
  cancels the close or quit. Both wait for a save going on, with no limit
  or message if the drive never answers.
- **Edit API:** `mdi_text::Transaction` (a list of `Edit`s, re-exported by
  `mdi_core`) applied as one
  undo step, plus `map_offset` / `map_offset_after` to move positions
  through it.
- **Markdown commands** (Source mode, markdown files, one undo step each):
  `Ctrl+B` bold, `Ctrl+I` italic, `Alt+S` strikethrough, `Ctrl+E` inline
  code, `Alt+C` toggle task, `Ctrl+Shift+]` / `Ctrl+Shift+[` heading level
  up/down. The wrapping ones wrap the selection or the word at the cursor,
  or unwrap it if already wrapped (`*`, `**`, `***`, `_`, `~~`/`~`, any
  backtick run; inline code uses a longer run if the text has backticks).
  Toggle task checks/unchecks tasks, or turns list items and plain lines
  into `- [ ]` tasks. Heading up adds a `#` (plain line -> `# `), down
  removes one. **`Enter` in a list item** continues the list (same indent,
  quote markers, bullet or next number, `[ ] ` for tasks); on an empty item
  it outdents to the parent's level, or ends the list. **`Tab` /
  `Shift+Tab` in a list item** (anywhere in the line, or on all selected
  lines) nests it under the item above / moves it to its parent's level.
  After `Enter`, `Tab` and `Shift+Tab`, ordered lists around are
  **renumbered** (a nested list starts at 1, a top-level one keeps its
  first number). **Tables:** `Alt+Shift+F` formats the GFM table at the
  cursor, whatever its length (pipes aligned, cells padded, `:---:` alignment kept, cursor
  stays in its cell); `Tab` / `Shift+Tab` in a table format it and move
  to the next/previous cell, `Tab` in the last cell adds a row. `Alt+T` then
  an arrow adds a row or a column on that side of the cursor's cell;
  `Alt+T` then `Backspace` deletes the row, `Shift+Backspace` the column.
  The second key can take its time: the status bar shows `Alt+T …` meanwhile.
  Nothing goes above the header, and neither it nor the only column can be
  deleted. Tables in quotes and list items too. **Table of
  contents:** `Alt+Shift+T` inserts a linked list of the headings between
  `<!-- toc -->` and `<!-- tocstop -->` at the cursor's line, or updates
  it where those markers already are (`<!-- omit from toc -->` on a heading
  leaves it out). **Footnote:** `Ctrl+Alt+F` inserts `[^n]` after the
  cursor or selection (next free number) and `[^n]: ` at the end of the
  file, with the cursor there to write the note (in the blank lines after a
  code block, a table..., `[^n]` starts a new paragraph). **Templates:**
  `Alt+Shift+I`: see [below](#templates). Outside lists and tables, `Tab` / `Shift+Tab` work as
  before. They live in
  `crates/markdown` (crate `mdi_markdown`) as pure functions, and only see
  the lines they touch (plus 200 lines around for list commands, so a
  longer ordered list is renumbered only that far), so they don't
  copy big documents. These shortcuts only apply inside a markdown editor
  (key context `MarkdownEditor`); elsewhere `Ctrl+B` still toggles the
  left dock.
- **Cursor position and word count** (status bar, right;
  `main_area/src/file_info.rs`): `Ln 12, Col 5` in Source, for every file
  (the column in characters); the words of markdown and plain text files, in
  both modes, counted off the UI thread once typing stops, the characters
  (without line breaks) in the tooltip. Counted in the file's text, so front
  matter, code and link addresses count too, but not lone marks (`#`, `-`,
  `|`). With a selection, in either mode: `3 of 120 words`. Then the file's line
  endings, `LF` or `CRLF`, and `BOM` if it starts with one, kept when saving.
- **Problem count** (status bar, left; `main_area/src/problem_count.rs`):
  the active markdown file's lint problems (a check mark when none;
  hidden for other files or with lint off), updated as edits drop the
  problems they touch. Click or `F8`: the next problem after the cursor (from the top when locked),
  its message shown in the editor's pop-up (any cursor move closes the
  pop-up, a hover's too);
  `Shift+F8`: the previous one; both wrap around, and switch from
  Visual to Source. In Source, marks beside the scrollbar show where the problems are in the
  whole file (not the misspelled words; of those less than 1/500 of the file apart, only the first).
- **Lint (Source view, markdown files):** markdownlint-compatible rules
  (`mdi_lint`, all 53 of markdownlint's rules, with their options, and five of ours) run off the UI thread when a file
  opens and 400 ms after typing stops (2 s for files over 1 MB). Problems are underlined (warning
  color) with the rule and message on hover; they stay while typing,
  moved with the text (those the edit touched are hidden until the next
  run). The editor only holds those near the rows on screen, updated when
  it scrolls, so any number of problems costs ~4 ms to show (123k on
  8.5 MB, dev build). The nearest `.markdownlint.jsonc` /
  `.markdownlint.json` in the file's folder or above turns rules on/off and
  sets their options (unreadable file or bad option: a banner once,
  defaults used). `Ctrl+.` fixes the problem under the cursor (else the first fixable one on its line);
  `Alt+Shift+L` fixes all, as one undo step, from the current results
  (right after typing: once a background run ends; typing meanwhile
  cancels it). Comments turn rules off inside a file:
  `<!-- markdownlint-disable MD013 -->` until `<!-- markdownlint-enable
  MD013 -->`, `-disable-line`, `-disable-next-line`, `-disable-file`...
  ([commands-and-lint.md](commands-and-lint.md#comments-that-turn-rules-off)).
- **Spelling (markdown files, in Source and in Visual unlocked):** on by
  default; `"spelling": false` in `settings.json` turns it off, `"spelling": { "languages":
  ["en-US", "fr"] }` names your languages. The language of a file: its front matter's `lang: fr`
  or `lang: [en, fr]` (then a word is right in any of them); else guessed from its
  text, among `"languages"` if set. Not clear (under 100 to 200 characters): the first of
  `"languages"`, else US English. Guessed without `"languages"`, and no dictionary for it: the file is
  not checked. Unknown words are underlined
  in the theme's "info" color after the lint's pause. Right-click one: up to 5
  corrections, or Add to Dictionary (also in the help palette), which writes it to `dictionary.txt`
  beside `settings.json`, one word a line. By the keyboard: `F7` / `Shift+F7` select the next / previous one (they
  wrap around; a message if there is none), `Ctrl+.` opens the same corrections at the word, the first one chosen on Linux, so
  `Enter` is enough. In Source, `Ctrl+.` fixes a lint problem at the cursor first, then the word, then a lint problem
  elsewhere on the line. Not checked: code, URLs, HTML,
  front matter, file names, words with digits or inner capitals. Apart from
  the lint: not in the problem count, `F8`, `Alt+Shift+L` or fix on save. A word with
  markup in it (`**b**old`) gets no correction.
  Dictionaries are Hunspell's two files (`de_DE.aff`, `de_DE.dic`), looked for
  in `dictionaries` beside `settings.json`, then beside the program (English (US) and French come with it) or in its
  `../share/md-interface`, then in `/usr/share/hunspell`. Without the region asked for, another
  one is used (`en_US` for `en-GB`). None for a language asked for: told once. One added is used at the
  next check.
- **App icon (Linux):** the window's app id is `md-interface`; once
  `app/assets/md-interface.{svg,desktop}` are installed (see
  [desktop-integration.md](desktop-integration.md)), Wayland shows the MI
  logo instead of the generic one.
- **Theme & settings:** dark theme by default, its text a light gray rather
  than white (`DARK_TEXT` in `app/src/theme.rs`). An optional
  `~/.config/md-interface/settings.json` (Windows:
  `%APPDATA%\md-interface\settings.json`; comments and trailing commas allowed)
  or, **portable mode**, a `settings.json` next to the executable (for an
  AppImage, next to the `.AppImage` file), which then wins (sessions, recent
  folders and dock sizes are kept there too; folders on the program's drive
  are found again if it is mounted elsewhere, but not if the program alone is
  moved),
  has these keys. `"theme": "dark" | "light" | "system"`; `system` follows
  the desktop and switches live. `"ui_font_size"` (px, default 16): panels,
  tabs, popups, and every UI spacing (they are in `rem`).
  `"ui_font"`, `"text_font"` (Visual), `"code_font"` (Source, and
  code in the others): names of installed fonts. Unset:
  Inter, Inter and JetBrains Mono NL (no ligatures: `->` stays two
  characters), which are in the app. A font not installed: a warning, and the
  default.
  `"content_font_size"` (px): the document's text in Source and
  Visual; unset, 15 px in Source, and the UI size + 1 (17) in
  Visual. Headings, code blocks, indents and the width of the text column (820 px
  at 17 px) in Visual scale from it: a line holds as many words at any size. Font sizes
  outside 6-72 are refused with a warning. `Ctrl+=` (or `Ctrl++`) /
  `Ctrl+-` zoom the content by 1 px, `Ctrl+0` goes back to the file's
  size; the zoom lasts for the session and is not saved.
  `"gpu_drivers": "display" | "all"` (Linux, read at startup): see below.
  `"web_images": false` never fetches the images on the web (see
  [Images](#images-visual)).
  `"template_folder"`: a full path or one from `~/` (see [Templates](#templates)).
  `"speech"`: see [Reading aloud](#reading-aloud) and
  [Dictation](#dictation).
  `"spelling"`: see "Spelling" above.
  `"lint": false` (or `{ "enabled": false }`) turns lint off: no
  underlines, `Alt+Shift+L` does nothing, `Ctrl+.` only corrects words. `"lint": { "rules":
  { "whitespace": false, "MD009": { "br_spaces": 3 } } }` (`.markdownlint.json`
  keys and options) chooses the rules where no project `.markdownlint.json`
  is found up the folder tree (a project file wins whole). Our default
  there: MD013 (line length) and MD033 (HTML tags) off (`DEFAULT_RULES` in `core/src/settings.rs`);
  `"MD013": true` or an options object turns it on. `"mdi": true` turns on our
  own preferences, off by default: front matter tags without spaces, dates as `YYYY-MM-DD`, lists on
  one line, links in quotes, and `<my file.md>` rather than `my%20file.md`, for
  dropped images too ([list](commands-and-lint.md#preferences)). Front matter
  that is not valid YAML is told by default (`"MDI005": false` turns it off). `"lint": { "fix_on_save": true }`:
  `Ctrl+S` first applies every fix (one undo step; lints first if the
  results are stale; typing meanwhile saves without the fixes). Saves from
  the close prompt and on quit don't fix. Unknown keys and bad values show a warning
  in the window (and the terminal) and fall back to the default; the app never fails to start
  because of the file. **Saved, it is read again at once** ("Open settings" in the
  help palette opens it): fonts, colors, sizes, lint, spelling, all but `"gpu_drivers"`,
  which waits for the next start. A file that can't be read (a comma missing)
  changes nothing.
- **Only the screen's GPU driver (Linux):** at startup the app tells the
  Vulkan loader to load only the driver of the GPU that drives the screen
  (`boot_vga`), and turns OpenGL off when that driver is installed
  (`app/src/gpu.rs`). Idle on a text file: ~68 MB instead of ~200 MB on an
  Intel + NVIDIA laptop, and the NVIDIA GPU stays asleep. Skipped when the
  user picked a GPU (`DRI_PRIME`, `prime-run`, `VK_*` variables,
  `ZED_DEVICE_ID`). If the window can't open that way (broken driver),
  the app restarts once with every driver; `"gpu_drivers": "all"` always
  uses GPUI's default.
  Windows and macOS need nothing like it: GPUI uses Direct3D 11 (Windows)
  or Metal, and loads only the driver of the GPU it renders on.
- **One parse per markdown file:** the Source colors, Visual and the
  outline read the same parse (`SharedParse`), kept current on each edit.
- **Visual mode's page (our own renderer):** `mdi_markdown::parse` (pulldown-cmark,
  CommonMark + GFM tables, task lists, strikethrough) turns the text into a
  **flat** list of blocks with source ranges; GPUI's `list` lays out and
  paints only the blocks in view. Headings, paragraphs, bold/italic/strike,
  inline code, links, nested lists, tasks, ordered
  lists, quotes, code blocks, tables (with alignment), rules; `<br>`,
  `<br/>`, `<br />` break the line (other tags: [HTML](#html-visual)). Front
  matter (YAML `---` or TOML `+++`, only at the very start of the file,
  `mdi_markdown::front_matter`) is colored as code
  in Source, left out of the outline and of lint (but for
  [our own rules](commands-and-lint.md#preferences)). In Visual, YAML is a
  row per key: lists (and `tags`) as chips, Markdown links as their text, web
  addresses clickable, no quotes; nested values as they are written, comments
  not shown. Unlocked, the lists are edited there, the cursor staying where it is:
  `×` (mouse on a chip) removes it, `+` opens a field (`Enter` adds and waits for another;
  a click elsewhere, saving, closing or locking adds, `Escape` closes; tags can be typed with commas between), one undo step each.
  Only the item changes in the source: layout, quotes and comments stay. A key with one value or none has them
  if it is `tags`, `aliases`, `categories` or `keywords`. One-line values too: a click opens a field (`Enter` or a click elsewhere keeps the change, `Escape` cancels;
  `Ctrl`+click follows a link), with quotes added if YAML needs them; emptied, the key stays. `true` and `false`
  have a box to click. A value with a tab or a line break in it (`"a\nb"`) is edited in the source. Under an open field, the values the folder's files have for that key (any key), most
  used first, 8 at most: typing narrows them, `Down`/`Up` and `Enter` or a click choose, `Enter` with none chosen
  keeps what is typed, `Escape` closes them, then the field. For a one-line value, only those of two files or more.
  `+ key`, last, adds a key at the end, its name suggested in the same way, then opens its value: a list (`[]`) if it
  mostly is one in the other files; a name already there opens its value; `"` and `\` can't be typed in it. `Alt+Shift+P` ("Add front matter key") does it from
  anywhere in the file, making an empty front matter if there is none (it stays if given up: `Ctrl+Z`); in Source, it makes a line to type the key in.
  Renaming or deleting a key: in the source (a click on its name). With the cursor in it (arrows, or a click on a key), its source shows as a code block (not when
  a file has just opened, with the cursor at its very start). TOML, and YAML
  that does not start with a key, are always a code block. The first
  parse runs off the UI thread above 256 KB, on all cores (8.5 MB novel:
  22 ms dev, 13 ms release; figures in `docs/performance.md`).
  After edits, only a window around them is re-parsed (`Parsed::reparse`,
  ~0.1 ms for a key anywhere in that file) and spliced into the list; a window
  over 256 KB, or a changed link reference definition, falls back to a full
  parse off the UI thread, with the old blocks shown meanwhile. So does
  every edit in a file that opens with a `---` / `+++` line but has no
  front matter (a closing line typed anywhere would change the top), and
  an edit that breaks the front matter's closing line.
- **Alerts** (GitHub's): a quote that starts with a line `> [!NOTE]`,
  `[!TIP]`, `[!IMPORTANT]`, `[!WARNING]` or `[!CAUTION]` (any case, nothing
  else on the line) is drawn in Visual with an icon and a title in its
  color, its bar too (no colors with `"visual_colors"` other than `"all"`). With the
  cursor on the title, its `[!NOTE]` shows and is edited like a text;
  `Enter` there starts the text below. Also in lists and quotes, where
  GitHub shows a plain quote. No command writes one. Sample:
  `samples/alerts/alerts.md`.
- **Visual: selection, links, keys.** Drag to select across blocks and
  table cells (double-click: word, triple-click: paragraph/cell,
  `Shift`+click: extend); `Ctrl+C` (or `Ctrl+Insert`) copies it as plain text (tabs between
  cells), `Ctrl+A` selects all; on Linux the selection is also the primary
  selection. Links open on click: `#heading` or an HTML `id` scrolls to it (GitHub anchors),
  `http(s)`/`mailto` go to the system, relative files open in a tab
  (`other.md#heading` too). Keys: arrows, `PageUp`/`PageDown`,
  `Space`/`Shift+Space`, `Home`/`End` (or `Ctrl+Home`/`Ctrl+End`).
- **Bold with variable fonts:** GPUI on Linux ignores the weight axis of
  variable fonts, so with Adwaita Sans (one file for all weights) bold draws
  as regular. Our fonts have a file per face; a font of the settings that
  can't draw bold gives a warning at startup (`app/src/theme.rs`).

## Images (Visual)

A paragraph of only images shows them (`crates/markdown_view/src/images.rs`):
PNG, JPEG, GIF and WebP (animated too), SVG. Paths relative to the file's
folder, absolute, or `file://`, or on the web; `<my pic.png>` and `my%20pic.png` both
work. Never wider than the text column (like CSS `max-width: 100%`),
never enlarged; decoded off the UI thread at no more than the column
width in device pixels (a 4000 px photo is not kept at full size); phone
photos turned upright (EXIF). At most 128 MB of decoded images are kept,
all tabs together (~60 big photos, ~16 on a 2x screen): those off screen the
longest are freed, keep their place on the page, and are decoded again
(0.1-0.3 s) when scrolled back to. Three are decoded at a time, those on
screen first. An animation over 128 MB shows its first frame. An image over 512 MB
decoded (~130 megapixels) is not shown. A lone image has its alt text as a caption
below and its title as a tooltip; a row of images (badges) wraps, no
caption. A linked image opens its link.

**On the web** (`http://`, `https://`): fetched when first on screen, six at
a time, up to 32 MB each (`app/src/web_images.rs`), and kept in the cache
folder (`~/.cache/md-interface/images`; portable mode: `cache` next to the
program) for 30 days, at most 200 MB. Asked for again after a day; without
network, or if the answer is not an image (a page to log in), the one kept is
shown; one that failed is asked for again when the window is used again, 30 s
later at the earliest. Their server sees the request, as in a
browser: `"web_images": false` in the settings fetches none.

**Insert › Link… / Image…** (right-click menu and help palette, `crates/main_area/src/insert_link.rs`)
ask for a file and write its path from this one. Cancelling the dialog
inserts a blank one, with the cursor between the parentheses for a path or a
web address. The text selected becomes the link's text or the image's
alternate text; with none, it is the file's name. A list's or heading's marker
stays outside, bold or code cut by the selection is taken whole; over several
blocks or on a link, the new one goes after.

**Drop images** (PNG, JPEG, GIF, WebP, SVG) from a file manager on a markdown
file that is not locked (`crates/main_area/src/dropped.rs`): writes
`![name](images/name.png)`. The path is relative to the file (`../` too; on
Windows a full `file://` one from another drive); the image is never copied
or moved. In Source it goes where the mouse is; in Visual, in a paragraph
after the block there, and after the whole list or quote. Other files are
ignored; pasting an image does nothing yet.

**`<img>`**, alone or with only other images, links, `<p>`, `<div>`,
`<picture>`... around: `src`, `alt`, `title`, `width` (`200`, `50%` of
the column), `height`; centered in `<p align="center">` or `<center>`. It has no caption, as
in a browser. Of a `<picture>`, only its `<img>` is shown.

**A file saved again** is shown again within a moment, wherever it is; one
that was missing appears once it is there, its folder too.

**Click an image** to open it over the whole window at its own resolution
(`crates/markdown_view/src/viewer.rs`), or use the `⤢` button in its corner
(shown on hover; the only way in for a linked image, whose click follows the
link). Images under 120x80 have neither. Wheel, pinch, `+` / `-` zoom, `0`
fits, `1` is 100 % (one image pixel per logical pixel), the most it zooms, double click switches
between the two, drag moves, `Left` / `Right` go through the document's images,
`Esc` or a click beside the image closes. The original is decoded on opening
and freed on closing; sides over 8192 px are shrunk. Missing or unreadable: a short
message instead. Try it: `samples/images/test.md`.

## HTML (Visual)

- `<details>` / `<summary>`: a section to fold, closed unless `<details open>`;
  a click on its title toggles it. Markdown inside works (after a blank line), also
  a heading as title (`<summary>`, blank line, `## Title`),
  sections nest. Copy takes closed sections too; a link or the outline opens
  the ones around its target. What you opened is kept while editing, not after
  closing the tab. Titles keep bold, italic, strike and code.
- `<!-- comments -->` are not shown; `<br>` breaks the line.
- `<kbd>` looks like a key. `<sub>` and `<sup>` use small Unicode characters
  (H₂O, x²; copied so) up to 12; text with a character that has none
  (`q`, `b` below) is only dimmed.
- `<a id="x">`, `<a name="x">` and any tag's `id` are targets for `#x` links;
  a heading with that id wins.
- Any other tag, or one not closed, is shown as text. Try it:
  `samples/html/test.md`.

## Reading aloud

Only in a build with the `speech` feature. `Ctrl+Alt+R` reads the Markdown
file aloud: the selection, else from the cursor, or from the top of the
screen when locked. Again: pauses, goes on. The text's right-click menu
reads from the block under the mouse ("Read Aloud from Here"), or the
selection ("Read Selection Aloud"), instead of what was being read. `Ctrl+Alt+Shift+R` stops;
`Ctrl+Alt+N` / `Ctrl+Alt+P` go to the next or the previous paragraph (also
before where it started, but for a selection). All
are buttons in the status bar while it reads. The block read is marked, and
kept on screen until you scroll away from it; scroll back to it to be
followed again. A closed section opens when the reading comes to it. Closing
the tab ends the reading. Code blocks, front matter,
HTML, images and footnote numbers are not said.

The voice is a program of the machine, nothing is sent out: the one of
Calibre's Read aloud, with the voice, speed and pause set there, if it has one
for the language, else `espeak-ng`.
`"speech": { "language": "fr", "tts": "auto" }`: the language when the front
matter has no `lang:`; `tts` can be a command that reads text and writes WAV.
Limits: [speech.md](speech.md#built).

## Dictation

Only in a build with the `speech` feature. `Ctrl+Alt+D` turns the microphone
on, in a Markdown file that is not locked, or in the terminal if it has the
keyboard (nothing runs until you press `Enter`); a red button shows it is on. What
you say is written at the cursor each time you pause, one undo step per
phrase. `Ctrl+Alt+D` again, the button, or another file or terminal turns it off; the end
is still written, and once more cancels that. If the microphone fails, what was said
before is written. All on the machine, by the program that
`"speech": { "stt": "..." }` names, which must be set; `"corrections"`
replaces words it gets wrong. Setup and limits:
[speech.md](speech.md#dictation-built).

## Templates

`Alt+Shift+I` in a Markdown file (Source, or Visual unlocked) lists the `.md`
files of `"template_folder"` (`settings.json`) and its sub-folders, hidden
ones left out; type to filter, `Enter` inserts. One undo step.

- `{{title}}` (the file's name without `.md`), `{{date}}` (`2026-12-29`) and
  `{{time}}` (`14:05`) are filled in; any other `{{...}}` stays, with a
  format (`{{date:YYYY}}`) too.
- An empty file gets the whole template. Else the template's front matter
  goes to the top and the rest at the cursor, in place of the selection;
  below the front matter if the cursor is in it.
- A file that has front matter gets only the top-level keys it lacks, at the
  end, with their comments. Its own keys, even empty, and their layout are
  not changed.

Limits: only YAML (`---`) front matter is completed, written one key per
line (else a message, and nothing is changed); a TOML template still goes in
a file without front matter. A `"` in the file's name is not escaped. The
setting is read at startup.

## Footnotes (Visual)

`text[^1]` shows a superscript `¹` (a named note `[^source]`: `[source]`)
that scrolls to its note; the note's label scrolls back to the first
reference. Hovering a reference shows its note in a card, rendered like
Visual (also in the Source: the editor's pop-up, as markdown);
the note can be anywhere in the file, the card is capped in size and
shows up to 20 of its blocks. Notes stay where they are written (usually the end), drawn
like list items with their label in the margin; several paragraphs,
lists or code inside a note work. A reference whose note isn't written
yet still shows as one (its card says so). Notes in another file (a
book split by chapter) aren't found: footnotes belong to their file. Try it: `samples/footnotes/test.md`.

## Find and replace in the file

`Ctrl+F` finds, `Ctrl+H` also replaces (one or all, one undo step), in
Source and Visual; also in the help palette and the text's right-click
menu. It is the panel of gpui-kit's editor: match case, whole word, regex
(`Alt+R`; `$1` in the replacement). It starts from the selection. `Enter` /
`Shift+Enter`: next, previous; `Escape` closes it, the cursor stays where it
was.

In Visual the same panel is above the page, the matches marked in it (the
current one brighter) and scrolled to. Locked: only finds, from the top of
the screen. Limits: it searches the source, so `one two` misses
`one **two**`, and a match in hidden markup (a link's address) counts but is
not marked; a replacement is written as is in the source.

## Search

`Ctrl+Shift+F`, left dock: the files
that have every word typed, in any order, in their text or their path,
with the matching lines. Ignores case and accents (`ete` finds `Été`,
`coeur` finds `cœur`; not Vietnamese letters, nor `ss` for `ß`). `"a phrase"` stays whole, `-word` leaves files
out, `path:notes` / `-path:old` filter on the path (`path:.md`: by
extension). From 2 characters.

- Order: file name, then headings, then lines with all the words, then
  the number of lines. A file shows only its lines with the most of the
  words. At most 200 files, 20 lines each (the counts are complete, up
  to 10,000 matches of a word per file).
- `Up`/`Down` + `Enter`, or a click, opens the file at the match:
  selected in Source, the cursor before it in Visual unlocked, scrolled to (not
  highlighted) when locked.
  `Escape` hides the panel.
- Skips what `.gitignore` lists, hidden files, `target`,
  `node_modules`, symbolic links, binary files, files not in UTF-8 or over
  64 MB. A `.gitignore` above the folder counts only in the same git
  repository. Open files are searched as in their tab, unsaved changes too.
- No index: files are read at each search, 150 ms after typing stops,
  and again when the field gets the keyboard; results don't follow
  edits made since. 10,000 notes (79 MB): 40-70 ms.
- Not yet: regex, match case, typing mistakes.

**Replace in the folder** (`Ctrl+Shift+H`, or the button next to the search
field):

- Finds only the exact text typed: case and accents count, unlike the
  search. One word, or several in `"quotes"` (then spaces at the ends count
  too); `-word` and `path:` still filter. A text with a `"` in it can't be
  replaced.
- The list shows every change, one row per match: the old text struck out,
  then the new. Untick a match, or a whole file, to leave it out. Over
  10,000 matches, nothing is listed or replaced.
- `Tab` goes from a field to the other; `Enter` in the second, or the
  button, replaces. `Escape` goes back to the search, then hides the panel.
- Open files change in their tab, one undo step each, and are left unsaved.
  The others are written to disk after a question, since **that can't be
  undone**: only the matches change (line endings stay, even mixed).
- A file whose text changed since the search is not touched, nor is a
  read-only one: the panel says so. Closing or quitting waits until all the
  files are written.

## Git panel

`Ctrl+Shift+G`, in the right dock. Needs the `git` program.

- The branch, with the commits to push (`↑`) and to pull (`↓`) as of the
  last fetch.
- Two lists, **Staged** and **Not staged**, for the whole repository even
  when the folder open is only a part of it. Tick a file to stage it, untick
  it to take it back out; the box of a list's title does the whole list.
  A file staged then changed again is in both.
- Letters: `M` modified, `A` added, `D` deleted, `R` renamed, `?` new,
  `!` conflict. Staging a conflict tells git it is solved, so the boxes of
  a title and of a folder leave conflicts out; also a repository inside
  this one, of which git would keep only a link.
- The files are in a tree, folders first (`a/b` for a folder with only one
  in it); a folder's box stages all of it, a click closes it. The button at
  the top of the panel switches to a flat list, and is remembered.
- `+3 −1`: lines added and removed, by file and for the whole list. Not
  counted for files that are no text, nor for new files over 1 MB or after
  the first 200 of them.
- **Diff:** a click on a file shows its changes in the main area, as a tab
  after the others: lines added and removed with their numbers, 3 lines
  around them, the words that changed marked, long lines wrapped, Markdown
  in Source's colors. It follows the file and stays at the same line; what
  was selected is not any more. One diff at a time; `Escape`, `Ctrl+W` or
  showing any file closes it. `Up`/`Down`, `PageUp`/`PageDown`,
  `Home`/`End` scroll. Text is selected with the mouse, lines by their
  number or `Shift+Up`/`Down`; `Ctrl+C` copies it without the signs. "Side
  by side" shows before and after next to each other, in commits too, and is
  remembered. "Open file"
  goes to the first change, a double click on a line to that line.
- **Discard:** the arrow shown with the mouse on a file, a folder or "Not
  staged" puts the files back as they are staged, or else committed, and
  deletes the new ones. It asks first, and what was on disk goes to the
  system's trash; with no trash there, the file is kept. If git can't put
  a file back, the panel says which, and that it is in the trash. Staged changes stay:
  untick them first. Not for conflicts, renames, or a repository inside this
  one. A file or folder now in the place of a deleted one is never
  overwritten. Changes not saved in the editor stay there.
- **Commit:** type the message, then `Ctrl+Enter` or the button. Takes what
  is staged, with your hooks, signing and settings; what git or a hook says
  when it refuses is shown, and the message stays. "Stop" ends one whose
  hook takes too long. `Escape` hides the panel.
  A merge solved with your own text changes no file: it can be committed too.
- Another program staged something, or changed the branch, since the list
  was read: nothing is committed, the panel says so and shows it.
- Looking runs no program named by the repository's own settings
  (`.git/config`); those of your own (Git LFS) are used. Files that need one
  (git-crypt) may show as modified when they are not. Staging and committing
  use them all, as in a terminal.
- A repository inside this one (a submodule) is listed when its commit
  changed, not for the files changed in it.
- **History** (the tab next to "Changes"): the commits of the current
  branch, the last one first, with their branches and tags, author and age.
  More are read as you scroll, and new ones show by themselves. A click, or
  `Up`/`Down` then `Enter`, shows one in the main area as a diff is: its
  message, author, date and id (a click copies it), then each file it
  changed with its lines, under its name (a click on the arrow folds it).
  Of the message, the first line shows; a click on it shows the rest (a
  long one scrolls apart). `Escape` or `Ctrl+W` closes it. "Open file" and a
  double click on a line open the file as it is now. A merge shows what it
  brought to the branch. Over 50,000 lines changed, the biggest files are
  only named, and renamed files show as deleted and added. In a commit with
  very long lines, the words that changed are not all marked.
- **Fetch, pull, push:** the buttons next to the branch, in both tabs.
  "Fetch" looks for new commits without taking them, `↓` takes them, `↑`
  sends yours; "Publish" pushes a branch for the first time. What was done,
  or what git says when it refuses, is shown under them. "Stop" ends one
  that takes too long; not a pull once it changes your files. Closing the window while pulling, pushing
  or committing asks; it waits for files being written.
  - Pull merges when both sides have commits, unless your settings say
    otherwise (`pull.rebase`, `pull.ff`). Conflicts are listed: solve them
    in the files, stage, commit. During a rebase, go on from the terminal.
  - Push never forces and sends only the branch shown, whatever the git
    settings say; nothing if the branch or its commits are not those shown
    any more. `push.default` and `remote.<name>.push` choose where to.
  - Git can't ask for a password here: it uses your SSH agent or password
    helper, else the panel says to do it once from the terminal.
- Files are taken as they are on disk: save first. With a diff shown,
  `Ctrl+S` saves the tab under it.
- Read again every 2 seconds while the panel is shown and the window used
  (less often if git takes over 100 ms); nothing runs while it and the diff
  are hidden.
- A line whose ending alone changed says which it has now (`CRLF`, `LF`, no
  line break at the end of the file).
- Not yet: editing in a diff, colors in it for other files than Markdown, staging
  only some lines, changing branch, choosing files with the keyboard. The message is lost
  when the window closes.

## Limits

- **Visual limits:** images inside a sentence or a table, and `data:` images,
  show their alt text; no JPEG XL nor AVIF; a huge code
  block is one block (laid out whole). Selecting does
  not auto-scroll when dragging past the edge (scroll with the wheel while
  dragging), and an edit in Source clears Visual's selection.
- **Markdown commands use one selection:** with several cursors, only the
  active one is used (`Enter` with several cursors is a plain line break).
  Not done yet: skipping list commands inside fenced code blocks,
  re-aligning children when a number gets wider (`9.` -> `10.`), updating the TOC on save, and an "insert table" command (type a
  header row and `-|-`, then `Alt+Shift+F`). `Ctrl+Shift+[`/`]` need those keys on the
  layout (`Ctrl+{`/`}` are also bound).
- **Lint limits:** no gutter marks, no problem list (on purpose: the
  count and `F8` cover one file), no "fix" menu (`Ctrl+.` applies the fix
  directly). Only the rule options listed in
  [commands-and-lint.md](commands-and-lint.md) are read. No rumdl engine
  yet. Lint config is
  re-read on each run (a few file checks up the folder tree).
- **Colors of code:** JSON, TOML, YAML, HTML, CSS, JavaScript, Python, C,
  Rust and shell, in their own files and, in Markdown, in the code blocks
  that name them and in front matter: in Source and in Visual (there with
  `"visual_colors": "all"`). Not in blocks over 32 KB, nor in git's diffs;
  other languages are one color. Headings keep the editor's font size in
  Source
  ([editor.md](editor.md#syntax-highlighting-our-parser-not-tree-sitter)).
- **Outline limits:** Source puts the cursor
  on the heading but only scrolls it into view (not to the top).
- **Docks:** resizing needs the mouse.
- **The project folder** is the folder given on the command line, the parent
  folder of a file given on the command line, or else the current folder.

## Build options

- **Panels are optional at build time:** features `file-tree`, `search`, `outline`,
  `git`, `terminal` (all on by default). `cargo build --no-default-features` builds
  core + main area only. A panel left out also leaves out its shortcut,
  its help palette row and its work (no heading list without the outline).
