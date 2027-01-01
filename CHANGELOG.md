# Changelog

## 0.3.0

- The message about a file or link that can't be opened goes away after 8
  seconds, or with its close button; that of a failed save can be closed.

- Visual shows YAML front matter as rows, lists as chips and links as their
  text. Its source shows when the cursor is in it.
- Front matter that is not valid YAML is underlined, with a fix where quotes
  are missing.
- A big file opened at the start takes less memory (a 9 MB one: about 10 MB less).
- Marks beside Source's scrollbar show where the lint's problems are.
- New fixes, off by default (`"lint": { "rules": { "mdi": true } }`): front
  matter tags without spaces, dates as `YYYY-MM-DD`, lists on one line, links in quotes, and link
  targets with spaces in `<>`, for dropped images too.
- Visual: the front matter is edited in place: tags and other lists with `+`
  and `×`, one-line values with a click, `true` and `false` with a checkbox. `+ key`
  (`Alt+Shift+P`) adds a key. Keys and values used in the folder's other
  files are suggested.
- Spelling, in the language of each file (guessed, or its `lang`; `"spelling":
  false` turns it off): right-click a word (or `F7`, then `Ctrl+.`) for
  corrections, or to add it to your dictionary. English (US) and French come
  with the app, in the `dictionaries` folder, which has to stay beside `mdi`
  (on Linux, put a link to `mdi` on your `PATH`, not a copy); others are two
  files to add.
- The terminal has a tab when there is only one too.
- Right-clicking a table in Visual offers its "Table" commands the first time
  too.

## 0.2.0

**Reading and editing**

- Find and replace in Visual too. Locked, it only finds.
- Fold headings, in Visual and Source, and code in Source.
- Colors in code blocks, front matter and code files: JSON, TOML, YAML, HTML,
  CSS, JavaScript, Python, C, Rust and shell.
- GitHub alerts (`> [!NOTE]`...).
- Images from the web, and `<img>` with its size and link. Web images are
  downloaded when shown: `"web_images": false` in the settings turns that off.
  An image changed on disk is shown again.
- Drop images on the text: writes their path from the file, without copying
  them. Right-click an image for Copy Image Address.
- Right-click, Insert: a link or an image, from a file or to fill in, around
  the text selected.
- Source: move, copy and delete lines, select the next or all occurrences,
  toggle a comment, show spaces and tabs.
- Visual shows the backslash of an escaped character at the cursor.
- Every Markdown file opens the same way, also in a folder opened again:
  Visual, locked, or what `"default_mode"` says (`"locked"`, `"visual"`,
  `"source"`).
- A pencil, no longer an open padlock, for a tab that can be edited.

**Speech (Linux package)**

- Read a file aloud (`Ctrl+Alt+R`) and dictate (`Ctrl+Alt+D`), with speech
  programs on your computer: nothing is sent anywhere.

**Outline and files**

- Outline: a filter, the keyboard, and whole sections moved, promoted or
  demoted.
- Folder tree: create, rename and delete files (to the trash), with the
  keyboard and on several files at once.
- Tabs: drag to reorder, reopen the last one closed (`Ctrl+Shift+T`).

**Git**

- Diffs side by side, with colors for Markdown; a commit's files fold.

**Everywhere**

- Right-click menus in the text, tabs, folder tree, git panel and terminal.
- Status bar: cursor position, words (selected ones too), line endings.
- Larger text (`Ctrl+=`, `"ui_font_size"`...) also widens the text column in
  Visual and the rows of the panels.
- Settings are read again when saved.
- Linting a big file takes about half the time, and the program is about a
  quarter smaller.

**Fixed**

- Visual: cutting or deleting whole blocks no longer joins or leaves pieces of
  those around.
- Visual: Page Up from the end of a long file went many screens up, not one.
- Links to `file://` addresses open.
- Visual: selecting all of the text below an image showed nothing selected.
- The undo history was lost when a file was reloaded during a search in locked
  Visual.
- Saving works when the file was renamed meanwhile, or its folder deleted.
- Linux: some programs opened from the folder tree showed no window.

**Known limits**

- On Windows nobody has reviewed the app by hand yet, and the right-click menu
  of the text is not covered by the automated tests.
- Reading aloud and dictation are in the Linux package only (not tried on
  Windows: build with `-F speech`). They use programs you install yourself:
  see `docs/speech.md` in the repository.
- In very big files, the scrollbar in Source is approximate for a while after
  opening.

To install it: see
[0.1.0](https://github.com/thibault-caron/md-interface/releases/tag/v0.1.0).

## 0.1.1

- The packages have the licences of the libraries built into `mdi`
  (`LICENSES-libraries.txt`).

The app is the same as 0.1.0. To install it, and its known limits: see
[0.1.0](https://github.com/thibault-caron/md-interface/releases/tag/v0.1.0).

## 0.1.0

First release: an early version of a fast, markdown-first editor.

**What works**

- Tabs, each switched in place between Visual (rendered, editable once
  unlocked) and Source.
- Folder tree, outline, search and replace in the folder, git (stage, commit,
  diffs) and a terminal, in panels shown or hidden.
- Markdown linting with markdownlint's rules, and fixes.
- Commands for lists, tables, tables of contents, footnotes and templates.
- Dark, light or system theme.

**Install**

- Linux (x86_64, glibc 2.35 or newer, a Vulkan driver): unpack, put `mdi` on
  your `PATH`. For the menu entry, copy `md-interface.desktop` to
  `~/.local/share/applications/` and `md-interface.svg` to
  `~/.local/share/icons/hicolor/scalable/apps/`.
- Windows (x86_64): unzip, run `mdi.exe`. It is not signed: Windows may warn
  about it.

**Known limits**

- On Windows the automated tests pass, but nobody has reviewed the app by
  hand yet.
- Reading aloud and dictation are not in these packages: build with
  `-F speech`.
- In very big files, the scrollbar in Source is approximate for a while after
  opening.
