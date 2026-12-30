# Project status

The build's state, the next step, known problems. One line each; details
live in the doc named.

_Last updated: 2026-12-30_

## State of the build

- Builds with no warnings; all tests pass, including headless UI tests
  (`app/src/ui_tests.rs`).
- The app runs with no errors logged. Visual was checked on
  screenshots (dark theme); the rest of the window has not been reviewed.

## Next step

The roadmap's ten steps are done. Use the app for a while (release build,
[development.md](development.md#a-release-copy-for-daily-use)), then
[what is left](roadmap.md#left-for-later): everyday use, status bar, writing
and outline are wanted fairly soon. Suggested first:

1. The review, due (below).
2. Toggle comment, then colors for JSON, TOML, YAML in Source
   ([kit-features.md](kit-features.md#kit-features-to-switch-on)).

Put off: rumdl's own rules, a language server for the lint. On hold: the
core redesign's per-block cache and stages 4-5
([core-redesign.md](core-redesign.md)).

On gpui-kit 1.2.0: has our fixes for re-wrapping (#4920) and zooming
(#5230) big files ([gpui-kit-upstream.md](gpui-kit-upstream.md)).

## Known problems

- Big files: no freeze since gpui-kit 1.1 (our #4920); in Source the
  scrollbar is approximate until the background wrap ends (~100 s on
  9 MB with 1.1, to measure again) ([performance.md](performance.md#known-slow-spots-on-big-files)).

## Next review

Due: it was for ~55,700 lines of Rust, we are at ~57,600 ([code-review.md](code-review.md)).
Last: 2026-12-29, fixes all done:
`history/checkpoint-report-2026-12-29-speech.md`.
