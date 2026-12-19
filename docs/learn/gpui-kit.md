# What gpui-kit taught us (from fixing #4911)

Lessons from working inside gpui-kit on the re-wrap fix (PR #4920, 2026-12-19),
and practices of that repo worth borrowing. Each section ends with where it could
apply in mdi; these are candidates, not decisions.

## Spread work over frames when it can't leave the UI thread

GPUI's text shaper lives in `App`, so work that shapes text can't go to a
background executor. The fix spreads it over frames instead:

1. In prepaint, do what this frame draws, in full: the lines on screen.
2. Then a margin around it (a screen below, a screen above), then the rest,
   until a deadline (4 ms from the start of the frame's work).
3. Check the deadline between units (a line), never inside one; do one unit
   at least, so the work always progresses.
4. While work remains, `window.request_animation_frame()`.
5. Anything not done yet keeps an estimate (old rows, or rows guessed from
   length), so totals and the scrollbar are close from the first frame.

Measured result: the slowest frame went from 14-21 s to 8-20 ms; the total work is
the same, finishing in ~50 s at 60 Hz. Side effect: a hidden window gets no
frames, so the work pauses while minimized (free, and arguably right).

The budget must count everything the frame does: starting it after the
on-screen work made the first frame screen + 4 ms + one unit.

**mdi:** the pause on open and on each Preview <-> Source switch (8.5 MB file),
Preview block layout on big files.

## Mark stale items with a generation, find them through the tree

Each line records the generation it was computed at; the sum tree's summary keeps
the lowest generation in each subtree. A width change bumps the generation (O(1));
"next stale line from here" is a tree search (O(log n)), and so is "is any line in
this range stale". No separate dirty list to keep in sync with edits.

**mdi:** we already use a sum tree (performance fix 1). Same trick for blocks whose
lint results, highlighting, or Preview heights are out of date after a change.

## Anchor the scroll on content, not on pixels

When heights above the viewport change, keep the text in place: remember the
byte offset of the first visible row and how far the viewport is past its top;
after the change, find that offset's new row and scroll there. A pending explicit
scroll (the user's or the caret's) wins over the anchor.

**mdi:** Preview, when block heights above change (re-layout, images later);
keeping the position across a Source <-> Preview switch.

## Test incremental work against a full recompute

The tests that mattered: do the work a few units at a time (zero budget = one line
per frame), with a new width or an edit midway, and assert the end state equals a
full recompute. Plus: what is on screen is exact in the frame that draws it, and
the anchored text doesn't move on any frame.

A zero budget makes this deterministic: no timing in tests. The budget is swapped
through a `#[cfg(test)] thread_local!` `Cell<Option<Duration>>`, read by one
function, so no test-only parameter leaks into the API.

**mdi:** incremental re-parse (already compared to a full parse?), and any future
spread-out work.

## Time it like users feel it

An `#[ignore]` test in the crate, run in release with the real shaper, on
generated text with a fixed seed (9 MB of 500-3000 character paragraphs), printing
per event: first frame, slowest frame, frames until done, total work. One number
(total time) would have hidden the fix; for spread-out work the slowest frame is
what users feel, and "frames until done" is when the scrollbar settles.

Measuring the parts separately found the real cost: the row tree alone was ~40 ms,
text shaping was seconds (~115-150 us per visual row; shaping each line once on
9 MB, ~3 s). Any feature that shapes or measures text across a whole document can't
be eager on big files.

**mdi:** `docs/performance.md` benches could report slowest frame and time to
settle, not only totals.

## GPUI facts met

- `request_animation_frame` gives hidden windows no frames: work driven from
  prepaint stops while minimized.
- `ZED_MEASUREMENTS=1` (or `GPUI_MEASUREMENTS`) prints nothing with gpui-kit 1.0:
  GPUI's frame timer never fires, gpui-base's `measure()` has no callers and logs
  at trace level. Time frames yourself.
- A `[patch.crates-io]` on `gpui-kit`, `gpui-base`, `gpui-component` is enough to
  try a local gpui-kit; its other crates follow through path dependencies.

## gpui-kit practices worth borrowing

- **Its agent skill.** gpui-kit ships `skills/gpui-kit/` (component catalog,
  stateless/stateful patterns, theming, GPUI mechanics: actions, async, focus,
  layout, tests) and `skills/gpui-kit-design-guides/`, installable with
  `npx skills add`. Ours is `gpui-api-lookup` (source lookup). Installing theirs
  would give agents here the how-to as well as the API.
- **Seam rules for reusable crates** (their Coding Guides, AGENTS.md): no `pub`
  fields on public data types crossing a seam (builder + readers instead);
  `#[non_exhaustive]` + `Default` where public fields are deliberate (settings,
  themes, schemas), so adding a field isn't breaking. Fits `mdi_markdown`,
  `mdi_text`, `mdi_markdown_view` (`docs/portability.md`).
- **Behaviour vs presentation split**: `gpui-base` holds unstyled behaviour,
  `gpui-component` the look. A model for `mdi_markdown_view` if it is to be reused
  with another look.
- **Naming rules**: avoid a `Kind` suffix unless no honest name covers the variants
  (they keep `NodeKind` for that reason; compare our `BlockKind`); spell out
  `Context` (`TriggerContext`, never `Ctx`), `cx` only for GPUI's contexts.
- **GPUI builder style**: one fluent chain with `when`, `when_some`, `map`, not a
  mutable element reassigned in steps.
- **Public API changes listed in PRs**: a `## Public API` section per crate with
  signatures, and `## Breaking Changes` with diff blocks. Cheap, and makes a later
  changelog trivial.
- **Local notes outside git**: `CLAUDE.local.md` and a `docs/issue-<n>/` folder,
  both in `.git/info/exclude`, kept as we go (design, changes, timings, PR draft).
  Made a `/clear` mid-task cost nothing.
