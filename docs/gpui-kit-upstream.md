# gpui-kit upstream: issues, fixes, how to contribute

What we know about [longbridge/gpui-kit](https://github.com/longbridge/gpui-kit)
(our UI kit: `gpui-base` = editor engine, `gpui-component` = widgets,
`gpui-kit` = facade). Checked 2026-12-19, at gpui-kit 1.0.0; we use 0.13.0.

## Releases

Weekly, on Mondays (0.9.1 2026-11-09 ... 0.13.0 2026-12-07, 1.0.0
2026-12-14). In the repo: `crates/base` = gpui-base, `crates/component` =
gpui-component, `crates/kit` = gpui-kit. The default engine is
`gpui-pre` (snapshot of Zed's GPUI); `gpui-fast` is Longbridge's fork,
where most platform fixes land first. They plan to move to the official
GPUI crates. Licence: Apache-2.0, so Zed's GPL code must not go into a PR.

## Our issues there

- **Pop-ups take 6 px from the editor** (each one re-wrapped the whole
  text, ~4 s on 8.5 MB): reported by someone else as #4858, fixed in
  #4859, merged 2026-12-18, not released yet (expected in the release
  after 1.0.0). We get it by upgrading.
- **A wrap-width change re-wraps every line on the UI thread** (13.6 s
  first layout, ~4.2 s per width change on 8.5 MB of prose): not
  fixed on `main`; reported by us as #4911 (2026-12-19). Cause: `TextWrapper::set_wrap_width`;
  `stale_rows` gives up when over 1/64 of the rows re-break, which is
  always the case in prose. Plan: once they answer #4911,
  a PR: wrap the rows near the viewport at once, the rest in chunks off
  the critical path, scroll anchored. Needed before resizable docks.

## Related issues worth knowing

- #1220 (closed 2025): edits only re-wrap the changed lines; 200k lines
  editable. Width changes were left out.
- #2566 (closed): huge memory on big files came from tree-sitter
  highlighting of plain text; fixed by skipping it for plain text.
- #4086 (closed, 1.0 has it): the editor's accessibility text copied the
  whole document (8.3 GB on 100 MB); now an excerpt around the caret.
  #4791 (closed): typing slowed with document size while an
  accessibility client was active. Check against our 1.8 GB on 8.5 MB.
- #2710 (closed): diagnostic position conversion blocked the UI on long
  lines.
- #4883 (open): background work that changes row heights after the first
  layout makes a list skip rows. Same risk for a background re-wrap.
- #4897, #4181 (open): proposals in the same editor files
  (`element.rs`, `state.rs`, `input.rs`); no merged code yet.
- #4881 (open): a public `replace_ranges` (several ranges, one undo
  step) is welcome as a PR. We could use it for Fix all.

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
