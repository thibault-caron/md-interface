# Measuring performance without fooling yourself

## Measure the same build the users run

Our first harness measured a full parse at 1.2 s; the app's real figure
was 0.6 s. The harness was its own Cargo workspace, and **profile
settings belong to the workspace root**: it did not inherit the
project's `[profile.dev.package."*"] opt-level = 2`, so pulldown-cmark
ran unoptimised. Copy the root's `[profile.*]` sections into any harness,
and set per-package overrides to match (here: our crate at `opt-level =
0`, like in the app). Point `CARGO_TARGET_DIR` at the project's `target/`
to reuse compiled dependencies.

Debug numbers overstate release ones by 3-20x, unevenly (bounds checks,
no inlining in our crates). Fine for *comparing* two versions; quote them
as debug.

## Compare back to back, on one machine

The same measure gave 2.1-3.0 s on one PC and 0.61 s on another. Absolute
numbers from different days or machines are not comparable. To judge a
change, build the old and the new version and run both in the same
session (here: `git stash`, build, copy the binary, `stash pop`, build).
Copy the binaries out of `target/` and rebuild the current code at the end,
or `target/debug` keeps the *old* binary.

## Repeat and take the median

Run a timed operation 5 times and keep the median: the first run pays
cold caches and page faults, and other processes add noise.

## Test the worst case, not only the average

The highlight merge cost 0.13 ms on prose: "not worth optimising". On a
screen of dense table cells (6.5k marks) it cost 233 ms per frame. An
O(n x m) loop hides on average input. Build an input that maximises the
suspected factor.

## Separate the parts of one operation

"Typing near the top costs 12 ms" is not actionable. Split it: 3.9 ms
copying the text, 3.6 ms shifting positions, the rest moving arrays and
parsing. Time near the start / middle / end of the file: when the cost
shrinks towards the end, the cost is in work over *what comes after*,
not in the operation itself.

## Count memory traffic

A loop that changes 8 bytes in each of 300k items that are 144 bytes
apart touches ~45 MB of memory; the same loop over a packed array of
8-byte ranges touches 2.5 MB. Measured: 3.6 ms vs 1.0 ms. `size_of::<T>()`
times the count gives a quick estimate before changing anything.

## App-level figures on Linux

Launch the app, wait, read `/proc/<pid>/stat` (fields 14 and 15: user and
system CPU in clock ticks, `getconf CLK_TCK` per second) and
`/proc/<pid>/status` (`VmHWM`: peak memory; `VmRSS`: now). No `bc` on a
minimal system: do the arithmetic with `awk`.
