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

First, finish the plan of the last review
([checkpoint-report-2026-12-18.md](checkpoint-report-2026-12-18.md)):
step 3, fix all lint off the UI thread, with fix 4 of
[performance.md](performance.md) (less lint work on big files); then
steps 4-6 (panels own their status bar button, cleanup, UI tests).

Then lint and auto-fix ([roadmap](roadmap.md) step 5): our own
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
  The text is now parsed once per document (was three to four times);
  opening 8.5 MB costs ~35% less CPU and ~190 MB less peak memory. Left:
  Fix all lints on the UI thread (P4), typing near the top costs 33-50 ms
  per key (P3). See
  [checkpoint-report-2026-12-18.md](checkpoint-report-2026-12-18.md)
  and the planned fixes in [performance.md](performance.md).

## Placeholders (not built yet)

- **Live mode:** shows a "not implemented yet" message.
- **Terminal panel:** shows a "not implemented yet" message.
- **Git panel:** only shows the current branch (read from `.git/HEAD`).
- **Editing in Preview and Live:** only Source mode edits.

## Next review

Last one: [checkpoint-report-2026-12-18.md](checkpoint-report-2026-12-18.md)
(9,739 lines). Work through its plan before the `"lint"` setting: steps
1-2 done, and fixes 1, 2, 6 + the parallel first parse of
[performance.md](performance.md) (typing in a big file no longer depends
on its size; 8.5 MB opens in ~0.2 s, dev build). Next: plan step 3 (Fix
all off the UI thread) with fix 4 (lint on big files); fixes 5 and 7
after.
Next review at
~12,700 lines or before Live mode, whichever comes first.
