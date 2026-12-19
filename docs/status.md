# Project status

Start here: the state of the build, the next step, known problems. What
works: [features.md](features.md). Design: [architecture.md](architecture.md).
Commands: [development.md](development.md).

_Last updated: 2026-12-19_

## State of the build

- The workspace builds with no errors or warnings (`cargo build`).
- The tests pass (`cargo test --workspace`), including UI tests that press
  the markdown shortcuts in a headless window (`app/src/ui_tests.rs`).
- The app launches and runs (`cargo run -- README.md`) with no errors logged.
  The Preview was checked on screenshots (dark theme); the rest of the
  window has not been reviewed yet.

## Next step

Order (decided 2026-12-19; the review is
[checkpoint-report-2026-12-18.md](checkpoint-report-2026-12-18.md)):

1. Bugs that damage text: B13, B17, B14 done 2026-12-19.
2. The freeze when lint results arrive on a file with many problems:
   stage 1 of [core-redesign.md](core-redesign.md), done 2026-12-19.
3. Stage 0: measure and profile a release build, done 2026-12-19
   ([performance.md](performance.md#stage-0-release-figures)).
4. Review plan steps 4-6: L1 (panels own their status bar button) done
   2026-12-19; cleanup L5 + B16, B12, L7, L8, L9, R5, docs R6-R13; UI tests.
5. Perf fix 5 (outline rebuilds only when a heading changed).
6. Core redesign stages 2-5 ([core-redesign.md](core-redesign.md)).

Then lint and auto-fix ([roadmap](roadmap.md) step 5): our own
markdownlint-compatible rules by default, rumdl when installed
([decision](markdown.md#lint-own-rules-rumdl-when-installed)). Ten rules
run in Source view (underlines, `Ctrl+.` fix one, `Alt+Shift+L` fix all,
`.markdownlint.json(c)` read). Next: a `"lint"` key in `settings.json`
(on/off), then more rules and rule options, aiming at every case rumdl
handles ([decision](markdown.md#lint-own-rules-rumdl-when-installed)).

In parallel: the outline panel ([roadmap](roadmap.md), under step 5).
Headings, click to jump and folding work, in the right dock; next:
fold/unfold all and the current-section highlight.

After that: the terminal, the git panel, and Live mode.

## Known problems

- **Big markdown files are slow to open and to switch modes** (seen
  2026-12-13 on an 8.5 MB `.md`, debug build): a noticeable pause when the
  file opens and on each Preview <-> Source switch; smooth once in a mode.
  The text is now parsed once per document (was three to four times);
  opening 8.5 MB costs ~35% less CPU and ~190 MB less peak memory.
  Typing (P3) is fixed: ~4 ms per key at the top or the end (measured
  2026-12-19, was 33-50 ms near the top). See
  [checkpoint-report-2026-12-18.md](checkpoint-report-2026-12-18.md)
  and the planned fixes in [performance.md](performance.md).

- **The Source editor freezes for seconds on big files** (measured
  2026-12-19, release, 8.5 MB, `ZED_MEASUREMENTS=1` + a probe in a
  scratch copy of `gpui-base`). Every freeze is the editor re-wrapping
  the whole text (`TextWrapper::set_wrap_width`, all lines shaped, UI
  thread): 13.6 s on the first switch to Source, then ~4.2 s each time
  the wrap width changes: on window resize, and (bug) when the mouse
  hovers or clicks a lint underline. Cause of the bug, in gpui-component
  `Input::render`: its pop-ups (diagnostic, hover, completion, code
  actions) are children of a flex row with a 6 px gap, so showing one
  takes ~6 px from the editor (919.84 <-> 914.24 px). Fixed in a scratch
  copy by wrapping each pop-up in an absolute box (one line); tested
  2026-12-19: no more re-wraps on hover/click. To ship: a `[patch]` and a
  PR upstream. The other fix, for resizing and the first switch: wrap
  near the viewport first, the rest in the background (patch of
  `gpui-base` and PR; our own code: gpui-kit is Apache-2.0, Zed's
  `WrapMap` is GPL); also needed for drag-to-resize docks. Peak memory
  seen: 1.8 GB.

## Placeholders (not built yet)

- **Live mode:** shows a "not implemented yet" message.
- **Terminal panel:** shows a "not implemented yet" message.
- **Git panel:** only shows the current branch (read from `.git/HEAD`).
- **Editing in Preview and Live:** only Source mode edits.

## Next review

Last one: [checkpoint-report-2026-12-18.md](checkpoint-report-2026-12-18.md)
(9,739 lines). Work through its plan before the `"lint"` setting: steps
1-3 done, and fixes 1, 2, 4, 6 + the parallel first parse of
[performance.md](performance.md) (typing in a big file no longer depends
on its size; 8.5 MB opens in ~0.2 s, dev build). Next: plan step 4;
fixes 5 and 7 after.
Next review at
~12,700 lines or before Live mode, whichever comes first.
