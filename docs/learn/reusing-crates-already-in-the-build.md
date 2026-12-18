# Reusing crates already in the build

A GPUI app compiles ~480 crates (`cargo tree -e normal --prefix none |
awk '{print $1}' | sort -u | wc -l`; `Cargo.lock` lists more, 866 here,
because it also holds other platforms' crates). Many are good general
tools. Using one directly is close to free, but not entirely.

## What it costs

- **Compile time: nothing**, if you ask for a version Cargo can unify with
  the one already built (same major version, `0.x` counts `x` as major)
  and **no new features**. A new feature rebuilds that crate *and
  everything depending on it*, once (features are unified per build).
  A different major version compiles a second copy (`cargo tree -d`
  lists duplicates: here `hashbrown` x3, `thiserror` 1 and 2...).
- **Binary size: only what you use.** The linker drops unused code;
  generic code is compiled per type you use it with (monomorphisation),
  so a new `SumTree<MyItem>` adds its own copy of the tree code.
- **Disk: nothing**, same reason as compile time.
- **Coupling:** you now depend on it in your own `Cargo.toml`. If the
  framework later drops or upgrades it, your build keeps the old one (a
  second copy, now really compiled) until you follow. Check who brings it:
  `cargo tree -e normal -i <crate>`.
- **License:** check it (`Cargo.toml` of the crate in
  `~/.cargo/registry/src/*/`). Apache-2.0 / MIT: fine. GPL: not for
  copying into non-GPL code (Zed's *app* crates are GPL; `gpui` and
  `sum_tree` are Apache-2.0).
- **Odd dependencies:** `gpui-pre-sum-tree` pulls `proptest` (a test
  library) as a normal dependency. Harmless when already built, but it
  would cost compile time in a project without it.

## Useful crates compiled into this app (Linux, 2026-12)

Data structures

- `gpui-pre-sum-tree`: B+ tree of summaries ([sum-tree.md](sum-tree.md)).
- `ropey` (2.0 beta): rope for big texts; the editor's text.
- `smallvec`, `arrayvec`, `heapless`: vectors stored inline up to N items,
  no heap allocation for small cases (a stack of open marks, a path of
  nodes).
- `indexmap`: a hash map that keeps insertion order.
- `rustc-hash` (`FxHashMap`): a much faster hash for keys an attacker
  does not choose (labels, ids); `hashbrown` is std's map underneath.
- `slotmap`: stable handles to items in a `Vec` (removals don't
  invalidate them). `rangemap`: map of non-overlapping ranges.
- `smol_str`, GPUI's `SharedString`: cheap-to-clone small strings.
- `triomphe`: `Arc` without the weak count (lighter).

Text

- `memchr`: SIMD search for one to three bytes; much faster than
  `str::find` on big texts (line starts: `memchr_iter(b'\n', ...)`).
- `aho-corasick`, `regex`: many patterns at once; full regexes.
- `unicode-segmentation` (graphemes, words), `unicode-width` (columns in
  a monospace grid: aligning table pipes with CJK or emoji).
- `percent-encoding`, `url`: URL decoding and parsing.
- `similar`: text diffs (Myers / patience), for a diff view or "file
  changed on disk".
- `pulldown-cmark`: CommonMark parser. `tree-sitter` + `tree-sitter-json`:
  incremental parser framework, with the JSON grammar.
- `encoding_rs`, `bstr`: non-UTF-8 text, byte strings.

Files and system

- `notify`: watch files and folders for changes.
- `ignore`, `globset`, `walkdir`: walk a folder respecting `.gitignore`
  (ripgrep's walker), glob patterns.
- `memmap2`: map a file into memory instead of reading it (huge files).
- `open`: open a URL or file with the system's app. `dunce`: Windows
  paths without `\\?\`. `shellexpand`: `~` and `$VAR` in paths.

Concurrency

- `rayon`: data parallelism (`par_iter`); `SumTree::from_par_iter` uses
  it. GPUI's own executors (`cx.background_spawn`) are for tasks;
  `rayon` for splitting one big computation over all cores.
- `parking_lot`: smaller, faster `Mutex`/`RwLock` (std's are fine now
  for most uses). `flume`, `async-channel`: channels. `smol`: a small
  async runtime (GPUI has its own; don't mix without reason).

Other

- `serde_json`, `toml`: config files. `jiff`: dates and times. `uuid`,
  `sha2`, `xxhash-rust`/`seahash` (fast non-cryptographic hashes).
- `tracing`, `log`: logging.

Not compiled here (would cost a real build): `tokio`, `tempfile`,
`which`, `imara-diff`, `im` (persistent collections).
