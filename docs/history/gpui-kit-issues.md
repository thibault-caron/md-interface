# Our issues and pull requests in gpui-kit

History, moved out of [gpui-kit.md](../gpui-kit.md) on 2026-12-31: all fixed
and released.

- **Pop-ups take 6 px from the editor** (each one re-wrapped the whole
  text, ~4 s on 8.5 MB): reported by someone else as #4858, fixed in
  #4859, merged 2026-12-18, released in 1.1.0 (we have it).
- **A wrap-width change re-wraps every line on the UI thread** (13.6 s
  first layout, ~4.2 s per width change on 8.5 MB of prose): fixed by
  our #4920 (below); reported by us as #4911 (2026-12-19). huacnlee
  reproduced it on `main` (9-15 s per wrap, 9 MB, several fonts).
  Cause: shaping, not `stale_rows` (the row tree alone takes ~40 ms):
  each break probe re-shapes a paragraph prefix, ~115-150 us per visual
  row; the `MonospaceWidths` fast path never turns on (f32 width drift);
  shaping each paragraph once still costs 1.9 s, so the work must be
  spread out. Agreed plan, PR from us: in `TextWrapper::set_wrap_width`,
  wrap the rows near the viewport in the same frame, the rest under a
  per-frame budget (not a background executor: it needs the `App` text
  system), old row counts as estimates until done, scroll anchored to
  the first visible buffer row. Tests asked: visible rows right in the
  same frame, row count converges to a full wrap's, stable scroll
  anchor. They offer their `#[ignore]` timing test in
  `text_wrapper.rs`. Needed before resizable docks. Our PR: #4920
  (opened 2026-12-19, merged 2026-12-20, released in 1.1.0; we have it). Tried in mdi (release, 9 MB
  prose): smooth drag, ~50 s settle per wrap at <=44 % of a core, caret
  and search land right; the wrap pauses while the window is hidden.
  Work notes live in the gpui-kit clone, `docs/issue-4911/`.

- **A font size change re-wrapped every line on the UI thread** (3.2 s
  per zoom step on 1.4 MB of prose, dev build): `TextWrapper::set_font`,
  left out of #4920 on purpose. Reported by us as #5224 (2026-12-26),
  fixed by our #5230 (merged 2026-12-27, released in 1.2.0; we have it:
  8-22 ms per step). The lines on screen wrap in the same frame, the rest
  under the per-frame budget, and the text at the top stays in place.
  Tried in mdi (dev, 1.4 MB): 14-20 ms per zoom step instead of ~3.2 s,
  measured before the last review fixes. Work notes:
  `docs/issue-font-resize/` in the gpui-kit clone.

## The design of #4920

- #4911 design (reviewed 2026-12-19): per-row wrap epoch in the row
  tree, byte-offset scroll anchor, visible rows wrapped in the same
  frame, margin and the rest under a ~4 ms per-frame budget, first
  layout in scope, font/tab/indent triggers out. Open: can Zed-style
  background wrapping (`LineWrapper` off the main thread) replace the
  ~1 min per-frame convergence (60 fps) later.
