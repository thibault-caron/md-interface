# Roadmap

1. **Shell:** window, `core`, docks with toggleable panels, tabs, optional
   panels at build time, dark theme, minimal `settings.json`. *(done)*
2. **Basic features:** folder tree *(done)*, Source view editing and saving
   *(done)*. Unsaved-changes prompts *(done)*. Next: syntax highlighting, using the
   edit API described in
   [editor.md](editor.md#edit-api-transaction).
3. **Markdown preview:** create `crates/markdown` (CommonMark base, then the
   `gfm` group) and our own virtualized, incrementally parsed block renderer,
   replacing the temporary `TextView`.
4. **Markdown commands:** bold/italic/... shortcuts, list continuation, table
   insert/format, TOC. They need only the edit API, so the simple ones can
   start right after step 2.
5. **Lint and auto-fix:** decide rumdl vs own rules, diagnostics in Source
   view, fix one / fix all, `.markdownlint.json` support.
6. **Terminal panel:** `alacritty_terminal`.
7. **Git panel:** `gix` status/diff, stage/unstage, commit.
8. **Live mode:** built on the block model from step 3.

Later: drag-to-resize docks, file watching, saved layout and open tabs, scroll
sync between modes, settings reload on save, multiple cursors, find/replace,
low-priority markdown extensions (`math`, `wikilinks`).

Current state and the immediate next step: [status.md](status.md).
