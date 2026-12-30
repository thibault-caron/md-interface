# Changelog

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
