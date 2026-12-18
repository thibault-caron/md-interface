# Project status

Start here: the state of the build, the next step, known problems. What
works: [features.md](features.md). Design: [architecture.md](architecture.md).
Commands: [development.md](development.md).

_Last updated: 2026-12-18_

## State of the build

- The workspace builds with no errors or warnings (`cargo build`).
- The tests pass (`cargo test --workspace`), including UI tests that press
  the markdown shortcuts in a headless window (`app/src/ui_tests.rs`).
- The app launches and runs (`cargo run -- README.md`) with no errors logged.
  The Preview was checked on screenshots (dark theme); the rest of the
  window has not been reviewed yet.

## Next step

Lint and auto-fix ([roadmap](roadmap.md) step 5): our own
markdownlint-compatible rules by default, rumdl when installed
([decision](markdown.md#lint-own-rules-rumdl-when-installed)). Ten rules
run in Source view (underlines, `Ctrl+.` fix one, `Alt+Shift+L` fix all,
`.markdownlint.json(c)` read). Next: a `"lint"` key in `settings.json`
(on/off, rumdl path), then the rumdl engine behind the same interface,
then more rules and rule options.

In parallel: the outline panel ([roadmap](roadmap.md), under step 5).
Headings, click to jump and folding work, in the right dock; next:
fold/unfold all and the current-section highlight.

After that: the terminal, the git panel, and Live mode.

## Known problems

- **Big markdown files are slow to open and to switch modes** (seen
  2026-12-13 on an 8.5 MB `.md`, debug build): a noticeable pause when the
  file opens and on each Preview <-> Source switch; smooth once in a mode.
  The Preview part is now parsed off the UI thread; the Source editor still
  sets itself up for the whole file. Measure again on that file.

## Placeholders (not built yet)

- **Live mode:** shows a "not implemented yet" message.
- **Terminal panel:** shows a "not implemented yet" message.
- **Git panel:** only shows the current branch (read from `.git/HEAD`).
- **Editing in Preview and Live:** only Source mode edits.

## Next review

Broader code review ([code-review.md](code-review.md)): **due now**
(9,739 lines of Rust on 2026-12-18, past the ~9,700 mark), before the
`"lint"` setting. Include UI tests for the outline, the right dock and
the status bar (none yet).
Last one: [checkpoint-report-step4.md](checkpoint-report-step4.md).
