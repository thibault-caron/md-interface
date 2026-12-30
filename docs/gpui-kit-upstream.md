# gpui-kit upstream: issues, fixes, how to contribute

What we know about [longbridge/gpui-kit](https://github.com/longbridge/gpui-kit)
(our UI kit: `gpui-base` = editor engine, `gpui-component` = widgets,
`gpui-kit` = facade). Checked 2026-12-28, at gpui-kit 1.2.0; we use 1.2.0.

## Releases

Weekly, on Mondays (0.9.1 2026-11-09 ... 0.13.0 2026-12-07, 1.0.0
2026-12-14, 1.1.0 2026-12-21,
1.2.0 2026-12-28). In the repo: `crates/base` = gpui-base, `crates/component` =
gpui-component, `crates/kit` = gpui-kit. The default engine is
Zed's published `gpui` 0.3 crates (crates.io, `zed-industries/gpui`;
earlier releases used the `gpui-pre` snapshot); `gpui-fast` is
Longbridge's fork, an opt-in feature, where most platform fixes land
first. Licence: Apache-2.0, so Zed's GPL code must not go into a PR.

## Our issues there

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

## Related issues worth knowing

- #1220 (closed 2025): edits only re-wrap the changed lines; 200k lines
  editable. Width changes were left out.
- #2566 (closed): huge memory on big files came from tree-sitter
  highlighting of plain text; fixed by skipping it for plain text.
- #4086 (closed, 1.0 has it): the editor's accessibility text copied the
  whole document (8.3 GB on 100 MB); now an excerpt around the caret.
  #4791 (closed): typing slowed with document size while an
  accessibility client was active. Our 1.8 GB on big files was the old wrap instead (gone in 1.1,
  performance.md fix 8 tracks what is left).
- #2710 (closed): diagnostic position conversion blocked the UI on long
  lines.
- #4883 (open): background work that changes row heights after the first
  layout makes a list skip rows. Same risk for a background re-wrap.
- #4897, #4181 (open): proposals in the same editor files
  (`element.rs`, `state.rs`, `input.rs`); no merged code yet.
- #4881: `EditorState::replace_ranges` (several ranges, one undo step) is
  in 1.2.0 (#4964). We could use it for Fix all.

The full list of closed titles was saved during that check; search the
tracker again rather than trusting this list.

## How they want contributions

- Replies come the same day, mostly from an AI agent signing for
  @huacnlee; the human maintainer decides.
- Bug and speed fixes with no public API change go through normal
  review. New public API goes through an "API design review": two or
  more shapes, equivalents in Zed / VS Code / CodeMirror, at most one
  new public name.
- A regression test next to the existing ones, in every PR. Small PRs,
  one concern each.
- Usual path: a detailed issue first (template: Description,
  Environment, Steps to Reproduce, Expected, Actual), then the PR.
  Release-build measurements before and after.
- Platform and engine bugs belong to gpui-fast or Zed, not gpui-kit.
- `main` moves daily: work on a fresh clone of `main`, rebase before
  opening.

## How we work on a PR there

- Clone of our fork at `~/Projects/gpui-kit` (blobless clone; remotes
  `origin` = fork, `upstream` = longbridge). Branch from fresh
  `upstream/main`.
- A separate Claude Code session runs in that clone. Its context is
  `CLAUDE.local.md` there (task, agreed plan, rules; listed in
  `.git/info/exclude`, never committed); their `CLAUDE.md` loads their
  `AGENTS.md`.
- Loop: that session reads the code and proposes a design; the user
  brings it to a session here for review; the reviewed reply goes back.
  Design comment on the issue before code, so the maintainer can object
  early.
- Try the fix in mdi with a `[patch.crates-io]` entry, never committed.
- #4911 design (reviewed 2026-12-19): per-row wrap epoch in the row
  tree, byte-offset scroll anchor, visible rows wrapped in the same
  frame, margin and the rest under a ~4 ms per-frame budget, first
  layout in scope, font/tab/indent triggers out. Open: can Zed-style
  background wrapping (`LineWrapper` off the main thread) replace the
  ~1 min per-frame convergence (60 fps) later.

## The graphics engine below: unused GPU drivers on Linux

Not gpui-kit's code: Zed's `gpui_renderer_wgpu` 0.3 (the
default engine's renderer) creates its wgpu instance with `VULKAN | GL`, which
loads every Vulkan driver and EGL/Mesa before picking the GPU (~150 MB
mapped on our dual-GPU laptop; numbers in
[performance.md](performance.md)). Already known upstream (checked
2026-12-19, nothing new to report):

- Zed: issue zed-industries/gpui#138 (open, 2026-08-27); PRs
  zed-industries/zed#65755 (Vulkan first, GL only if it fails; open,
  supersedes #65137), #63346 (skip software Vulkan drivers and GL on
  Linux; open), #64227 (`WGPU_BACKEND` to pick the backend; open).
- gpui-fast: already done on its `main` (`new_with_surface`: a
  Vulkan-only instance first, `VULKAN | GL` only when Vulkan finds no
  hardware adapter or not the compositor's GPU). Every installed Vulkan
  driver (NVIDIA too) is still loaded; only `VK_LOADER_DRIVERS_SELECT`
  avoids that ([desktop-integration.md](desktop-integration.md)).

### What to remove in mdi once it is fixed

Check what a fixed engine (new gpui-kit release, or gpui-fast) loads: run
mdi with `"gpu_drivers": "all"` and count the unused drivers' libraries,
`grep -c -E 'nvidia|libgallium|libLLVM' /proc/$(pgrep -x mdi)/maps`
(Intel screen; for an NVIDIA screen look for `libvulkan_intel`/`iris`).

- **Only OpenGL fixed** (what zed#65755, zed#63346 and gpui-fast do;
  `libgallium`/`libLLVM` gone, `nvidia` still there): in
  `app/src/gpu.rs`, drop the OpenGL part: `USER_EGL`, `NO_EGL_VENDOR`,
  the `__EGL_VENDOR_LIBRARY_FILENAMES` push in `plan()`, its test
  expectations, and "turns OpenGL off" in `docs/features.md`. Keep the
  Vulkan driver choice, and everything that hides it from other programs
  (listed below): they would still see one Vulkan driver only.
- **Fully fixed** (only the screen GPU's Vulkan driver mapped): remove
  - `app/src/gpu.rs`, `mod gpu` and its two calls in `app/src/main.rs`
    (`keep_display_driver_only`, `retry_with_all_drivers`; the `match`
    on `opened.await` goes back to `opened.await?`);
  - the `gpu_drivers` setting: `GpuDrivers`, its field, `KNOWN_KEYS`
    entry, parse arm and tests in `crates/core/src/settings.rs`, the
    re-export in `crates/core/src/lib.rs`, the README example;
  - in `crates/shared/src/process.rs`, `set_by_app`, `vars_of_app` and
    `SET_BY_APP`; `command()` becomes a plain `Command::new` (keep it, or
    replace its callers);
  - what hides the variables from other programs: `open_with_system` in the
    same file (back to `cx.open_with_system` in
    `crates/panel_tree/src/lib.rs`); `user_shell`, `without` and their test
    in `crates/panel_terminal/src/shell.rs`; the `vars_of_app()` arguments
    in `app/src/speech.rs` and `app/src/dictation.rs`, with the parameter
    they fill in `crates/speech`;
  - the docs: the "Only the screen's GPU driver" item in
    `docs/features.md`, the dual-GPU paragraph in
    `docs/desktop-integration.md`, the "Starting another program" item in
    `docs/howto.md`, and this section (keep a line in the history).
- **Goes away by itself:** a browser started by a link clicked in mdi
  inherits the variables (`cx.open_url`; not when it already runs). Not
  worked around: starting it ourselves loses GPUI's Wayland token that
  brings the browser to the front.
- Users who set `"gpu_drivers"` then get an "unknown key" warning; keep
  the key as ignored for a release if that matters.

