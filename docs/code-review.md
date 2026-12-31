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

1. Before a release or the first review of the app on Windows.
2. Fallback: ~3,000 lines of Rust added since the last review.
   Count: `find crates app -name '*.rs' | xargs cat | wc -l`.

Past reviews: `docs/history/reviews.md`.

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
row to `docs/history/reviews.md`; `docs/status.md` names its plan in one line.

Keep disk use low: one debug build, no release builds or feature combos
unless a finding needs it.
