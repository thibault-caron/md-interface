# Code review and refactoring

Small, scoped checks per feature; a broader review at milestones. Not on a
timer: a review is only worth its tokens when enough has changed.

## Per feature (cheap)

Before committing a feature, run `/simplify` on the diff (reuse,
simplification, efficiency). Use `/code-review` for risky changes (saving,
edits, parsing).

## Checkpoints (broader review)

Due at the **first** of these that comes up. The next one is written in
[status.md](status.md) ("Next review"); update it after each review.

1. After roadmap step 4 (markdown commands), before lint adds lots of code.
2. Before roadmap step 8 (Live mode): also do the preview split in
   [portability.md](portability.md#the-view-mdi_markdown_view).
3. Before a release or the first Windows build review.
4. Fallback: ~3,000 lines of Rust added since the last review.
   Count: `find crates app -name '*.rs' | xargs cat | wc -l`.

| Date | Lines of Rust | Notes |
|---|---|---|
| 2026-12-13 | ~4,100 | Baseline (no review yet); `mdi_text` split out for portability. |
| 2026-12-13 | ~6,700 | After step 4: `history/checkpoint-report-step4.md`. |
| 2026-12-18 | ~9,700 | Lint, outline, docks: `history/checkpoint-report-2026-12-18.md`. |
| 2026-12-25 | ~12,600 | Core stage 2, gpui-kit 1.1: `history/checkpoint-report-2026-12-25.md`. |
| 2026-12-26 | ~16,200 | Lint crate, images, footnotes: `history/checkpoint-report-2026-12-26.md`. |
| 2026-12-26 | ~19,100 | Images, viewer, HTML: `history/checkpoint-report-2026-12-26-html.md`. |
| 2026-12-26 | ~23,700 | All lint rules, review fixes: `history/checkpoint-report-2026-12-26-lint.md`. |
| 2026-12-26 | ~24,800 | Before Live mode (one commit): `history/checkpoint-report-2026-12-26-live.md`. |
| 2026-12-27 | ~32,800 | Live mode, folder search: `history/checkpoint-report-2026-12-27.md`. |
| 2026-12-28 | ~35,800 | Background load and save, tables in Live: `history/checkpoint-report-2026-12-28.md`. |
| 2026-12-29 | ~45,600 | Sessions, windows, terminal, git panel: `history/checkpoint-report-2026-12-29.md`. |
| 2026-12-29 | ~49,200 | Git history, push/pull, discard: `history/checkpoint-report-2026-12-29-git.md`. |
| 2026-12-29 | ~52,700 | Visual mode, templates, speech: `history/checkpoint-report-2026-12-29-speech.md`. |
| 2026-12-30 | ~57,600 | Folding, find, the kit's diff, dictation: `history/checkpoint-report-2026-12-30.md`. |

## How to run one

A few sub-agents (keep to 3–4, token budget), each with one topic, each
given this checklist and told to report findings with file:line, not to edit.
Then verify the findings before changing anything, and apply them as
separate commits.

1. **Structure & rules:** dependency rules from AGENTS.md and
   [architecture.md](architecture.md) still hold; portability rules hold;
   no feature crate depends on another; `#[cfg(feature)]` only in
   `app/src/workspace.rs`/`keymap.rs`; docs match the code.
2. **Less code:** dead code, duplicated logic, abstractions with one user,
   helpers that belong in `shared`, dependencies we could drop
   (`cargo tree -d` for duplicates).
3. **Speed & memory, measured:** no claim without numbers. Time the full and
   incremental parse on a big file (the 6.5 MB / 8.5 MB test files), check
   peak RSS (`/usr/bin/time -v target/debug/mdi big.md`), and look for
   per-frame or per-keystroke work that is O(file size). Compare with the
   numbers in features.md.
4. **Correctness hot spots** (optional): saving, `Transaction`, incremental
   re-parse edge cases; missing tests for pure logic.

Write the report to `docs/history/checkpoint-report-<date>.md` and add a
row to the table above; `docs/status.md` names its plan in one line.

Keep disk use low: one debug build, no release builds or feature combos
unless a finding needs it.
