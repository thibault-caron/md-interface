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
([features.md](features.md#footnotes-preview)); a few HTML tags
([features.md](features.md#html-preview)).

Lint: all 53 markdownlint rules with their options, `markdownlint-disable` comments, the status bar count and
`F8` done ([commands-and-lint.md](commands-and-lint.md)). Next
([roadmap.md](roadmap.md) step 5):

1. To choose: rumdl's own rules and the options left
   ([commands-and-lint.md](commands-and-lint.md), "Not yet"), or a
   language server for other editors
   ([portability.md](portability.md#the-lint-elsewhere-a-language-server)).

With it: outline panel fold/unfold all and current-section
highlight, resizable docks. After that: terminal, git panel, Live mode (code review
first); maybe Live mode first, not decided ([roadmap.md](roadmap.md)).

On gpui-kit 1.1.0: has our re-wrap fix (#4920) and the lint pop-up fix
(#4859) ([gpui-kit-upstream.md](gpui-kit-upstream.md)).

## Known problems

- Last review: crashes and the worst lint fixes done; a few rarer fixes
  still damage text (F7-F10, F13, F14), and some `</details>` are missed
  (H2, H3), in its plan (below).
- Big files: no freeze since gpui-kit 1.1 (our #4920); in Source the
  scrollbar is approximate until the background wrap ends (~100 s on
  9 MB) ([performance.md](performance.md#known-slow-spots-on-big-files)).

## Placeholders (not built yet)

Live mode and the terminal show "not implemented yet"; the git panel only
shows the branch; only Source mode edits.

## Next review

At ~26,700 lines of Rust, and before Live mode
([code-review.md](code-review.md)). Last: 2026-12-26, plan open:
`history/checkpoint-report-2026-12-26-lint.md`.
