# Project status

The build's state, the next step, known problems. One line each; details
live in the doc named.

_Last updated: 2026-12-19_

## State of the build

- Builds with no warnings; all tests pass, including headless UI tests
  (`app/src/ui_tests.rs`).
- The app runs with no errors logged. The Preview was checked on
  screenshots (dark theme); the rest of the window has not been reviewed.

## Next step

Plan from the 2026-12-18 review (done: text-damaging bugs, lint freeze,
stage 0 release figures, L1):

1. Review cleanup: L5 + B16, B12, L7, L8, L9, R5, docs R6-R13; UI tests
   for outline, right dock, status bar, help palette; split
   `Document::load`/`save` into plain I/O (no GPUI, testable) and the
   editor part, then time both on the 8.5 MB file ([roadmap.md](roadmap.md)). Item details:
   `docs/history/checkpoint-report-2026-12-18.md`.
2. Perf fix 5: rebuild the outline only when a heading changed
   ([performance.md](performance.md#open-fixes)).
3. Core redesign stages 2-5 ([core-redesign.md](core-redesign.md)).
4. Lint: a `"lint"` on/off setting, then more rules and rule options
   ([commands-and-lint.md](commands-and-lint.md)).

In parallel: outline panel fold/unfold all and current-section
highlight. After that: terminal, git panel, Live mode
([roadmap.md](roadmap.md)).

Waiting on upstream: upgrade gpui-kit at its next release (lint pop-up
fix #4859); the re-wrap PR after an answer on #4911
([gpui-kit-upstream.md](gpui-kit-upstream.md)).

## Known problems

- Big files: pause on open and on each mode switch; the Source editor
  re-wraps the whole text for seconds on the first switch and on window
  resize; 1.8 GB peak in Source ([performance.md](performance.md#known-slow-spots-on-big-files)).

## Placeholders (not built yet)

Live mode and the terminal show "not implemented yet"; the git panel only
shows the branch; only Source mode edits.

## Next review

At ~12,700 lines of Rust or before Live mode, whichever comes first
([code-review.md](code-review.md)).
