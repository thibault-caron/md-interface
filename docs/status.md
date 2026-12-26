# Project status

The build's state, the next step, known problems. One line each; details
live in the doc named.

_Last updated: 2026-12-26_

## State of the build

- Builds with no warnings; all tests pass, including headless UI tests
  (`app/src/ui_tests.rs`).
- The app runs with no errors logged. The Preview was checked on
  screenshots (dark theme); the rest of the window has not been reviewed.

## Next step

Core redesign stages 0-3 done ([core-redesign.md](core-redesign.md);
stage 3's per-block cache on hold, 4-5 not needed now). Images in the
Preview done ([features.md](features.md#images-preview)); footnotes
done: Preview, hover pop-up, `Ctrl+Alt+F`
([features.md](features.md#footnotes-preview)).

Lint: the roadmap's first rules, rule options, the status bar count and
`F8` done ([commands-and-lint.md](commands-and-lint.md)). Next
([roadmap.md](roadmap.md) step 5):

1. Fixes from the 2026-12-26 review, crashes first (its plan:
   `history/checkpoint-report-2026-12-26.md`).
2. The HTML allowlist (before Live mode).
3. More rules toward rumdl's coverage, in-file `markdownlint-disable`
   comments.

In parallel: outline panel fold/unfold all and current-section
highlight. After that: terminal, git panel, Live mode (code review
first); maybe Live mode first, not decided ([roadmap.md](roadmap.md)).

On gpui-kit 1.1.0: has our re-wrap fix (#4920) and the lint pop-up fix
(#4859) ([gpui-kit-upstream.md](gpui-kit-upstream.md)).

## Known problems

- Any edit crashes the app if byte 64 of the file is inside an accented
  letter (C1 in the 2026-12-26 report).
- Big files: no freeze since gpui-kit 1.1 (our #4920); in Source the
  scrollbar is approximate until the background wrap ends (~100 s on
  9 MB) ([performance.md](performance.md#known-slow-spots-on-big-files)).

## Placeholders (not built yet)

Live mode and the terminal show "not implemented yet"; the git panel only
shows the branch; only Source mode edits.

## Next review

At ~19,200 lines of Rust or before Live mode, whichever comes first
([code-review.md](code-review.md)). Last: 2026-12-26.
