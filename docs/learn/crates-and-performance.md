# Crates and performance: does splitting an app cost speed?

Short answer: with LTO in release builds, no measurable cost; it speeds
up builds. Details below, with this project as the example.

## What a crate boundary changes

Rust compiles one crate at a time. Inside a crate the optimizer sees
every function and inlines freely. Across crates, a plain (non-generic)
function is only a symbol to call: the caller cannot inline it, unless:

- it is **generic**: generic code is compiled in the crate that uses it
  (monomorphization), so it inlines there like local code;
- it is marked **`#[inline]`**: its body is shipped with the crate's
  metadata so callers can inline it;
- **LTO** (link-time optimization) is on: the optimizer runs again over
  all crates together at link time.

A monolith has no such limit, which is where the "splitting is slower"
idea comes from.

## Why it does not matter here

- **Release uses LTO.** The root `Cargo.toml` sets `lto = "thin"` and
  `codegen-units = 1`: cross-crate inlining works much like in one crate.
  `lto = "fat"` optimizes everything as one unit: slower to build,
  usually 0-5% faster at runtime. Measure before switching.
- **Hot loops stay inside one crate.** Parsing, the incremental re-parse,
  the sum tree and lint all run inside `mdi_markdown`. The crossings
  happen a few times per key or per frame (`reparse` once per edit,
  `marks_in` for the visible lines), not per byte or per block: an
  un-inlined call costs nanoseconds there.
- **Generic APIs cross for free.** `reparse(text: &impl TextSource)` is
  compiled inside `main_area` for its `RopeText`, so it is fully
  optimized there.
- **Dev builds are not affected.** Our crates are built at `opt-level =
  0` either way (dependencies at 2, see `[profile.dev.package."*"]`).

Rule of thumb: put a boundary where calls are rare, not inside a hot
loop; if a small function must cross one in a hot path, make it generic
or `#[inline]`.

## What splitting does cost or save

| | Split | Monolith |
|---|---|---|
| Runtime (release, LTO) | same | same |
| Binary size (LTO) | about the same | about the same |
| Rebuild after a change | only that crate and its dependents | everything |
| Parallel compilation | crates build side by side | one crate, less parallelism |
| `target/` size | a little more metadata per crate | a little less |
| Design | enforced boundaries (portable core, optional panels) | anything can call anything |

So the reasons to merge or drop a crate are design reasons (it has no
clear job, or one user), not speed.
