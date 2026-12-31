# Size of the binary, and memory at rest

What makes `mdi` big, the release settings chosen for it, and what is left
to gain. Measured 2026-12-31, x86_64 Linux, `cargo build --release -F speech`.

## What fills it

Before the settings below: 60.3 MB. Obsidian's package is 25 MB, but it runs
on a separate Electron of 339 MB.

| Part | Size |
|---|---|
| Code | 40 MB; our crates are about 2 MB of it, the rest GPUI, gpui-kit, graphics, image decoders, D-Bus... |
| Unwinding tables and relocations | 8 MB |
| tree-sitter's tables (colors of code) | 3.7 MB |
| Fonts (`app/assets/fonts`) | 2.5 MB |

## The release settings

In the root `Cargo.toml`, `[profile.release]`: **43.5 MB**.

- `lto = "fat"`: 4 MB less than `"thin"`.
- `panic = "abort"`: no unwinding tables. A panic in any thread closes the
  app, after its message. Never count on `catch_unwind` or on a thread's
  panic being contained. Tests still unwind.
- Libraries at `opt-level = "s"`, except those that draw, lay out, shape
  text, parse, search or decode images; our crates stay at 3. A new library
  whose speed is felt goes in the list.
- A release build takes 5.5 to 7 min (was 4).

Tried:

| Settings | Size | Note |
|---|---|---|
| `"s"` for everything, fat, abort, RELR | 36.0 MB | lint of the 9 MB book: 64 ms instead of 41 |
| `"s"` for all but the fast list, fat, abort, RELR | 40.3 MB | our panels were at `"s"` too |
| `"s"` for some 30 rarely used libraries only, fat, abort, RELR | 42.4 MB | |
| fat, abort, RELR | 46.8 MB | |
| thin, abort, RELR | 50.9 MB | |

RELR (`-z pack-relative-relocs`, packed relocations) saves about 2.4 MB more,
but the binary then needs glibc 2.36: we promise 2.35 (`release.yml` builds
on Ubuntu 22.04). To add once that Ubuntu is dropped, in `app/build.rs`
(`cargo:rustc-link-arg-bins`), not in `.cargo/config.toml`, which would
rebuild everything in dev.

## Speed, before and after

The real app on the 9 MB book, wheel and key events sent to it in a headless
gamescope; CPU of the main thread per event, old and new running side by
side. Means of 3 runs (Visual) and 7 (Source); single runs differ a lot (4.0
to 7.9 ms for one case), so read "no slower", not a gain.

| ms per event | Before | After |
|---|---|---|
| Scroll, Visual | 8.2 | 7.9 |
| Type, Visual | 8.1 | 7.6 |
| Scroll, Source | 6.6 | 5.6 |
| Type, Source | 7.2 | 7.0 |

To do it again: XTest events (`libXtst`) reach the app there, but Ctrl did
not, so change mode by clicking. Wait for Source's background wrap to end,
use throwaway `XDG_*` folders (`XDG_RUNTIME_DIR` too), and look at a
`gamescopectl screenshot` to see that the typing arrived.

## Memory

| | README | 9 MB book |
|---|---|---|
| Private, in use | 16 MB | 69 MB |
| Resident, old settings | 92 MB | 140 MB |

The rest of the resident memory is mostly the binary's code and the graphics
driver, which the system can take back or share: a smaller binary lowers it
(74 and 125 MB at 36 MB), never the private part. Only the ~50 MB a huge file
adds could still shrink ([performance.md](performance.md#open-fixes), 8).
Measure from a disk, not from `/tmp`: in a tmpfs the code counts as private.

## Left to gain

- D-Bus is there twice: GPUI wants `ashpd` 0.13 / `zbus` 5, gpui-kit `ashpd`
  0.14 / `zbus` 6. Goes away when both ask for the same; upstream.
- Image formats we have little use for (EXR, TIFF...): GPUI turns them on.
- Replacing our crates by the kit's would gain next to nothing (2 MB in all);
  which are worth it anyway: [kit-features.md](kit-features.md).
