# Project status

The build's state, the next step, known problems. One line each; details
live in the doc named.

_Last updated: 2027-01-01_

## State of the build

- Builds with no warnings; all tests pass, including headless UI tests
  (`app/src/ui_tests.rs`).
- The app runs with no errors logged. Visual was checked on
  screenshots (dark theme); the rest of the window has not been reviewed.

## Next step

The roadmap's ten steps are done. Use the app for a while (release build,
[development.md](development.md#a-release-copy-for-daily-use)), then
[what is left](roadmap.md#left): writing is wanted fairly soon. Suggested first:

1. Front matter: the reader is done, next its fixes, then Visual
   ([roadmap.md](roadmap.md#front-matter)).
2. Lint marks beside the scrollbar
   ([gpui-kit.md](gpui-kit.md#kit-features-to-switch-on)).

Put off: rumdl's own rules, a language server for the lint.

On gpui-kit 1.2.0: has our fixes for re-wrapping (#4920) and zooming
(#5230) big files ([gpui-kit.md](gpui-kit.md)).

## Known problems

- Big files: no freeze since gpui-kit 1.1 (our #4920); in Source the
  scrollbar is approximate until the background wrap ends (~19 s on
  a 9 MB `.md` with 1.2, was ~100 s) ([performance.md](performance.md#known-slow-spots-on-big-files)).
- Windows: a deleted folder that comes back may go unseen until the window is
  used again: `a_folder_back` failed once in CI (`crates/core/src/watch.rs`).
- Linux: a browser started by a link in mdi gets no OpenGL
  ([gpui-kit.md](gpui-kit.md#what-to-remove-in-mdi-once-it-is-fixed)).

## Next review

At ~67,300 lines of Rust ([code-review.md](code-review.md)). Last:
2026-12-31, all fixed.
