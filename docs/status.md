# Project status

The build's state, the next step, known problems. One line each; details
live in the doc named.

_Last updated: 2026-12-25_

## State of the build

- Builds with no warnings; all tests pass, including headless UI tests
  (`app/src/ui_tests.rs`).
- The app runs with no errors logged. The Preview was checked on
  screenshots (dark theme); the rest of the window has not been reviewed.

## Next step

Plan from the 2026-12-18 review: done (text-damaging bugs, lint freeze,
stage 0 release figures, L1, cleanup L5, L7-L9 + B12/B16, R5-R13, UI tests,
load/save split and timing), and perf fix 5. Remaining:

1. Core redesign stage 3, then 4-5 ([core-redesign.md](core-redesign.md)):
   `mdi_lint` on the shared parse, fixes on demand; next, per-block cache.
2. Lint: a `"lint"` on/off setting, then more rules and rule options
   ([commands-and-lint.md](commands-and-lint.md)).

In parallel: outline panel fold/unfold all and current-section
highlight. After that: terminal, git panel, Live mode
([roadmap.md](roadmap.md)).

On gpui-kit 1.1.0: has our re-wrap fix (#4920) and the lint pop-up fix
(#4859) ([gpui-kit-upstream.md](gpui-kit-upstream.md)).

## Known problems

- Big files: no freeze since gpui-kit 1.1 (our #4920); in Source the
  scrollbar is approximate until the background wrap ends (~100 s on
  9 MB) ([performance.md](performance.md#known-slow-spots-on-big-files)).

## Placeholders (not built yet)

Live mode and the terminal show "not implemented yet"; the git panel only
shows the branch; only Source mode edits.

## Next review

At ~15,600 lines of Rust or before Live mode, whichever comes first
([code-review.md](code-review.md)). Last: 2026-12-25, open items in
`history/checkpoint-report-2026-12-25.md` (outline/anchor speed S1-S2).
