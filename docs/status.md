# Project status

The build's state, the next step, known problems. One line each; details
live in the doc named.

_Last updated: 2026-12-29_

## State of the build

- Builds with no warnings; all tests pass, including headless UI tests
  (`app/src/ui_tests.rs`).
- The app runs with no errors logged. Visual was checked on
  screenshots (dark theme); the rest of the window has not been reviewed.

## Next step

Core redesign stages 0-3 done ([core-redesign.md](core-redesign.md);
stage 3's per-block cache on hold, 4-5 not needed now). Images in the
Visual done ([features.md](features.md#images-visual)); footnotes
done: Visual, hover pop-up, `Ctrl+Alt+F`
([features.md](features.md#footnotes-visual)); a few HTML tags
([features.md](features.md#html-visual)).

Lint: all 53 markdownlint rules with their options, `markdownlint-disable` comments, the status bar count and
`F8` done ([commands-and-lint.md](commands-and-lint.md)). Next
([roadmap.md](roadmap.md) step 5):

1. To choose: rumdl's own rules and the options left
   ([commands-and-lint.md](commands-and-lint.md), "Not yet"), or a
   language server for other editors
   ([portability.md](portability.md#the-lint-elsewhere-a-language-server)).

Visual mode edits the text and shows the markup at the cursor
([editor.md](editor.md)); its few limits: [features.md](features.md).
Background load and save, and the check for files changed on disk, done
([editor.md](editor.md)). Sessions, several windows, a single instance and
file watching done; a terminal and a git panel (stage, commit, diffs, history, push/pull, discard) too.
Templates done, but for completing TOML front matter. Speech started:
read aloud and dictation in files work (feature `speech`); left: the terminal
([speech.md](speech.md)). Outline fold all and current section,
resizable docks, Visual colors, folder search and replace: done ([features.md](features.md)).

On gpui-kit 1.2.0: has our fixes for re-wrapping (#4920) and zooming
(#5230) big files ([gpui-kit-upstream.md](gpui-kit-upstream.md)).

## Known problems

- Big files: no freeze since gpui-kit 1.1 (our #4920); in Source the
  scrollbar is approximate until the background wrap ends (~100 s on
  9 MB with 1.1, to measure again) ([performance.md](performance.md#known-slow-spots-on-big-files)).

## Next review

At ~55,700 lines of Rust ([code-review.md](code-review.md)).
Last: 2026-12-29, fixes all done:
`history/checkpoint-report-2026-12-29-speech.md`.
