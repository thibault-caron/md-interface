# Checkpoint review, 2026-12-31: files in the tree, sections, web images, code colors

`91d567a..f2ebac5`, ~62,200 lines of Rust. Three reviewers (files, images and
settings; parser, outline and colors; structure and less code) and own
measures. (t): reproduced by running it; (s): checked in the source by the
main session; (r): only read by a reviewer. Not run: Windows, macOS, the
`speech` build, the app itself.

One case destroys a file (T1). The dependency and licence rules hold; tests,
clippy, fmt, `--no-default-features` and the docs check pass.

**All done** the same day, on the branch `review-2026-12-31`, but the time
the lint takes (see Speed), not looked into.

## Plan

One commit each, in this order, each fix with its test:

1. T1, T2: files lost or not saved.
2. Moving sections: O1-O8.
3. T3: renaming during a save.
4. Web images and the viewer: W1-W6.
5. M1, C1, N1.
6. Less code and docs: L1-L8.

## Files

- **T1** (t: the same rename in a scratch folder) `link.md -> real.md`,
  `link.md` renamed to `real.md` in the tree: the link replaces the file, its
  text is gone, nothing in the trash. `rename` (`panel_tree/src/files.rs:30`)
  takes two paths leading to one file for one name. Fix: only the same folder
  and names that differ by case.
- **T2** (s) The folder of an open file deleted: "Ctrl+S writes it again"
  fails, there is no folder for the temporary file (`write_atomic`,
  `core/src/document.rs`). Fix: make the folder when the file is known gone.
- **T3** (r) A file renamed in the tree while it is being saved: the save
  makes the old name again, and the tab goes back to the old text (undo has
  the new one). A very short moment, longer on a network drive. A file still
  being read opens under its old name. `file_moved` (`main_area/src/disk.rs`).

## Outline and sections (`markdown/src/commands/section.rs`)

- **O1** (s) The outline's menu keeps the heading's place from when it opened:
  if the list changes meanwhile, another section is edited. Fix: compare the
  lists with `Rc::ptr_eq`, as `dropped` does.
- **O2** (t) `# A`, `# B`, then an unclosed `<pre>`; B moved up: A becomes
  part of the `<pre>`. Also a ` ```` ` block "closed" by ` ``` `. (r) The same
  for `<script>`, `<style>`, `<textarea>`, `<?`, CDATA. Fix: refuse, as for
  an open fence.
- **O3** (t) In a `<details>` holding A and B, A moved down lands outside it;
  B moved up, the same swap, is refused. Fix: check the section crossed too.
- **O4** (t) `#tag` underlined with `---`, promoted: `tag`, same level; the
  `#` is lost. Demoted: `##tag`, same level. Fix: `#` marks only if a space
  or the end follows.
- **O5** (t) An indented `  ## A` moved after a list goes into its last item.
  Fix: drop the spaces before it.
- **O6** (r) `Alt+Down` twice quickly moves once: edits return without a word
  until the outline is up to date (300 ms). Fix: no wait after a move.
- **O7** (r) Two headings of the same name: after a move, the selection is on
  the other one, so a second `Alt+Up` undoes the first.
- **O8** (t) `<img id="fig">` in a line of text is no longer the target of
  `[x](#fig)`: `inline_html` (`parse.rs`) returns before noting it.

## Web images and the viewer

`app/src/web_images.rs`, `markdown_view/src/{images,viewer}.rs`.

- **W1** (s) `"web_images": false` while images wait for their turn: they are
  fetched all the same, (r) and shown. Fix: check after the turn, drop late
  results.
- **W2** (s) An answer that is no image (a Wi-Fi login page) replaces a good
  image in the cache, for a day. Fix: check the format first.
- **W3** (s) More than 6 downloads at once: dropping a fetch frees its turn,
  its thread goes on. (r) A turn can also be lost, rarely. Fix: with L1.
- **W4** (s) `assets/a.png` written before `assets/` exists: never shows up,
  against features.md. Fix: watch the nearest folder that exists.
- **W5** (s) In the viewer, a slow web image keeps the next one, even local,
  from loading (30 s at most).
- **W6** (r) A web image that failed is not tried again while its tab is open.

## The rest

- **M1** (s) `CodeColors` keeps 500 blocks, whatever their size, and each key
  typed in a block adds one: ~15 MB of text for a 30 KB block, plus the
  colors. Not measured. Fix: a limit in bytes.
- **C1** (s) Settings warnings shown at startup stay once the file is fixed,
  and show twice if it is not: `main.rs:114` gives them no id. Fix: `tell`.
- **N1** (r) `Ctrl+N` when the active file's folder is not in the tree
  (`target`): the field is not shown but has the focus. Fix: use the root.

## Less code (r, but L1)

- **L1** (s) `web_images.rs`: `Queue` and `Turn` by `for_each_concurrent` of
  `futures`. ~35 lines.
- **L2** Images keyed by `Source`, not by a `PathBuf` that may be a URL.
- **L3** "Not in a list or a quote", written nine times: `is_top_level` on
  `Block`. "The section the cursor is in" to `mdi_markdown`.
- **L4** Tree: one helper for menu entries, one `is_dir`. ~15 lines.
- **L5** `shared`: the name of a path (six copies), `warn` (three).
- **L6** `menus.rs`: the saved tabs listed twice.
- **L7** `lint::settings` only clones `lint_settings`.
- **L8** Docs: commands-and-lint.md lacks `SectionEdit` and two key contexts;
  architecture.md the `panel_outline -> mdi_markdown` arrow and the ISC and
  CDLA licences (only in `app`); features.md `Ctrl+N` among the shell's keys;
  performance.md's lint figures are from 2026-12-19.

## Speed

Dev build, medians, `91d567a` and now, two runs each: no difference beyond
noise. Book: 9.0 MB; dense: 8.3 MB, 304,000 blocks, generated.

| Measure | Book | Dense |
|---|---|---|
| Full parse | 27 ms | 311 ms |
| Re-parse after one key | 0.1 ms | 0.1-0.2 ms |
| Lint, whole file (background) | 370 ms | 3.0 s |

The lint was 93 ms on the book on 2026-12-19. Same time in `91d567a`, so it
is older than this review; the cause was not looked for. Memory of the app,
drawing and release builds: not measured.
