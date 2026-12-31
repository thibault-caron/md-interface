# Learning notes

General lessons picked up while building md-interface: Rust, GPUI,
optimisation. Not project docs (those are in `docs/`, listed in
`AGENTS.md`); these are written to be useful outside this project, with
our code as the worked example. One topic per file.

| Note | About |
|---|---|
| [sum-tree.md](sum-tree.md) | Zed's sum tree: a B+ tree of summaries; when it beats a `Vec` |
| [reusing-crates-already-in-the-build.md](reusing-crates-already-in-the-build.md) | What it costs to use a crate your dependencies already compile; the useful ones in a GPUI app |
| [measuring-performance.md](measuring-performance.md) | How to measure without fooling yourself (profiles, worst cases, back-to-back runs) |
| [performance-patterns.md](performance-patterns.md) | Patterns that made code slow here, and their fixes, in general terms |
| [crates-and-performance.md](crates-and-performance.md) | Does splitting an app into crates cost speed? Inlining, LTO, build time |
| [rust-lessons.md](rust-lessons.md) | Rust language points met along the way |
| [gpui-lessons.md](gpui-lessons.md) | How GPUI behaves where its docs are thin |
| [gpui-kit.md](gpui-kit.md) | Lessons from fixing gpui-kit #4911 (work spread over frames, scroll anchors, testing incremental work) and its practices worth borrowing |
| [finding-bugs.md](finding-bugs.md) | Reproducing a bug, testing what is really shown, comparing a rewrite with the old code |
| [desktop-apps.md](desktop-apps.md) | What a desktop app meets outside its code: child processes, kept memory, files that move, missing services |
