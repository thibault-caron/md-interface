# Development guide

Toolchain, build and test commands, disk space, commits. How-tos (add a
panel, a setting, an action), styling and gotchas:
[howto.md](howto.md).

## Toolchain

- **Rust 1.100 or newer** (needed by `gpui-kit` since 0.13). The workspace declares
  `rust-version = "1.100"`, so an older compiler fails with a clear message.
- Use a single rustup-managed `stable` toolchain and update it in place with
  `rustup update stable`. There is deliberately no `rust-toolchain.toml`,
  because pinning a version would install a second toolchain.
- Linux system libraries for GPUI: Vulkan, Wayland and/or X11 (xcb,
  xkbcommon), fontconfig. For the `speech` feature and for any `--workspace`
  command, which builds `mdi_speech`: ALSA's headers (`alsa-lib` on Arch,
  `libasound2-dev` on Debian).

## Building and running

| Command | Use it for |
|---|---|
| `cargo run -- .` | Run the debug build on the current folder (without `.`: the last one) |
| `cargo run -- path/to/file.md` | Open a file (its folder becomes the project) |
| `./target/debug/mdi README.md` | Run the last debug build without checking for changes |
| `cargo run -F speech -- .` | The same with reading aloud and dictation (`-F speech` at each build: a plain one leaves them out) |
| `cargo build --release` | Optimized binary at `target/release/mdi` |
| `cargo check` | Fastest way to find compile errors |

**Debug vs release:**
- The debug build is fine for checking looks and behavior. Dependencies are
  still optimized (`[profile.dev.package."*"]` in `Cargo.toml`), so it stays
  usable.
- Judge **speed, memory and binary size only on a release build**. Every
  one takes 5-7 min: the whole program is optimized at the end (fat LTO).

### A release copy for daily use

The `mdi` command is a copy, so that no build changes it and `cargo clean`
does not remove it. To install it, or update it:

```sh
scripts/install.sh
```

It builds with `speech`, then copies the program and the dictionaries to
`~/.local/opt/md-interface`, and sets up the command, the menu entry and the
icon ([what goes where](desktop-integration.md#installed-files-linux)). A debug
build finds the dictionaries by itself.

While developing: `cargo run -F speech -- .`.

**App icon, launcher:** see [desktop-integration.md](desktop-integration.md).

### Publishing a release

`.github/workflows/release.yml` builds the Linux and Windows packages,
the Linux one with `speech`, with the notices of the libraries' licences (`cargo-about`: `about.toml`,
`about.hbs`). A new dependency under a licence not in `about.toml` fails it.

1. Bring the dependencies up to date ([below](#updating-dependencies)).
2. Set `version` in `Cargo.toml` (then `cargo check`, for `Cargo.lock`) and
   add its section to `CHANGELOG.md`: it becomes the release notes.
3. Commit, push, and try the build: `gh workflow run release.yml`.
4. `git tag -a v0.1.0 -m "md-interface 0.1.0"`, `git push origin v0.1.0`:
   the packages go in a draft pre-release.
5. Try them, then `gh release edit v0.1.0 --draft=false`.

### Updating dependencies

Before a release, in a commit of its own:

- `cargo update`, then the tests and clippy. `cargo tree -d` must not list
  more crates than before: no second copy of one.
- `cargo update --dry-run --verbose` also lists the new major versions
  (`available:`). Take one only if it adds no second copy: `dirs`, `similar`
  and `windows-sys` stay at gpui-kit's version
  ([architecture.md](architecture.md#external-crates)). `whatlang` stays at 0.16
  while `cargo tree -i hashbrown@0.14.5` shows another crate (`zed-xim`);
  then take the version whose `hashbrown` is one we have.
- The dictionaries: if LibreOffice's are newer than
  `app/assets/dictionaries/README.md` says, copy them, their notices, and
  change the version and the commit there. They rarely change.

Known security holes: GitHub's Dependabot alerts, if on in the repository's
settings (no update pull requests: they don't know what we hold back).

## Disk space (`target/`)

`target/` holds build output only: one shared folder for the whole workspace,
ignored by git, and safe to delete at any time (`cargo clean`). The source code
itself is well under 1 MB.

It grows because each kind of build keeps its own linked copy of the program:
the debug build, each test binary, clippy/check, the release build, and each
feature combination. To keep it small:

- Debug builds keep only file:line debug info, and dependencies keep none (see
  `[profile.dev]` in `Cargo.toml`). With full debug info, each copy was
  ~600 MB and `target/` reached 26 GB after a few test runs.
- `.cargo/config.toml` asks for `resolver.feature-unification = "workspace"`
  (a subset, `-p <crate>` or `-F`, would reuse the full build's
  dependencies), but **stable Rust ignores it**: only nightly has it, with
  `-Zfeature-unification`. Until it is stable, each subset can make new
  copies of the dependencies whose features differ (four of
  `gpui-component`, ~75 MB each, on 2026-12-29).
- What still adds copies: `cargo check`/clippy/rust-analyzer keep a
  metadata-only build of every dependency (~440 MB, unavoidable);
  `--no-default-features` and `-F` combinations; and the release build,
  which shares nothing with debug (other optimization level, LTO).
  Two builds of ~60 crates are normal: gpui-kit pulls two versions of ~34
  (zbus, jiff, read-fonts...), and others are built once for build scripts
  and proc macros, once for the app.
- Cargo never deletes stale builds: 13 GB in a day of trying feature
  combinations (2026-12-29). Run `cargo clean` past ~10 GB, or after a Rust
  or dependency update; `cargo clean --release` once done with a release
  build. The installed `mdi` is a copy and stays.
- Each crate has a `Cargo.toml` and a `src/` folder; nothing is built inside
  them. `target/` at the root is the only build folder.

Measured sizes (2026-12-13, after `cargo clean`): **2.0 GB** after
`cargo build`, 2.1 GB after adding
`cargo test --workspace`, 2.6 GB after adding `cargo clippy --workspace`.
Each extra feature combination or release build adds to that until the next
`cargo clean`.

## Building with fewer panels

Each panel is a Cargo feature of the `app` crate, all on by default:

```sh
cargo build --no-default-features                  # core + main area only
cargo build --no-default-features -F file-tree     # plus the file tree
cargo build --no-default-features -F git,terminal  # plus git and terminal
```

Before committing a change to `app/src/workspace.rs` or `app/src/keymap.rs`,
check at least the default build and `--no-default-features`, since the
`#[cfg(feature = ...)]` code lives there. A UI test that needs a panel says
so with the same `cfg`: `cargo test -q -p md-interface --no-default-features`
(add `-F` and one panel) must pass too; CI tests it with no panels.

`cargo build -p <crate>` compiles one crate alone, e.g. `-p mdi_core`.

## Tests and code quality

```sh
cargo test --workspace     # all tests
cargo test -p mdi_core     # one crate
cargo fmt --all            # format (run before committing)
cargo clippy --workspace   # lints
```

Tests live next to the code (`#[cfg(test)] mod tests`). Good candidates are
pure logic that doesn't need a window: settings parsing, JSONC, file kinds,
view-mode rules, the markdown parser, model and commands.

**UI tests** (`app/src/ui_tests.rs`, Visual mode's in `ui_tests/visual.rs`; `cargo test -p md-interface`) run the
real `Workspace` and keymap in a headless window (no display needed):
open a temp `.md` file in Source mode, place the cursor with real keys,
press keys or type text, `Ctrl+S`, and compare the saved file. Use them to
check that a shortcut is bound and reaches its command; test the command's
logic itself with pure tests in its crate. They come from `gpui-kit`'s
`test-support` feature, a dev-dependency of `app` and of the crates with view tests
(`mdi_markdown_view`, `main_area`, `panel_outline`): `cargo build`
(and release builds) don't compile it, but the first `cargo test` builds
some extra crates (criterion, proptest, ...). Write them with
`#[gpui_kit::test]` and `gpui_kit::test::TestWindowExt` (`press`, `input`,
`click`, `find`...). They can't check pixels: drawing still needs a
screenshot.

## Samples

`samples/` holds files for trying features by hand (the automated tests are
in each crate). `samples/images/test.md` shows every image case, `samples/footnotes/test.md`
footnotes, `samples/html/test.md` HTML tags. `samples/lint/test.md` breaks several lint rules; the
`.markdownlint.json` next to it turns MD009 off, for that folder only.

## Learning GPUI

GPUI's own documentation is thin. Useful sources, in order:

1. The `gpui-component` source in `~/.cargo/registry/src/*/gpui-component-*`.
   Its components show real usage (tabs, lists, dock, text view, input).
2. The `gpui-kit` crate docs (`cargo doc -p gpui-kit --open`) and
   <https://gpui-kit.com>.
3. Zed's source (github.com/zed-industries/zed), especially
   `crates/markdown_preview`, `crates/terminal_view` and `crates/git_ui`. These
   are GPL-3.0-or-later like us: code may be ported, with a comment naming
   the source.

## Commits

- [Conventional Commits](https://www.conventionalcommits.org/) prefixes:
  `feat:`, `fix:`, `docs:`, `refactor:`, `test:`, `chore:`.
- A short subject line, then a blank line, then bullet points for the details
  when there are several.
- One commit per logical change; keep `cargo fmt` and docs updates in the
  commit they belong to.
- Update `docs/features.md` when a feature starts working or a limit goes
  away; `docs/status.md` when the next step or a known problem changes.

## Repository

- Git uses the **SHA-1** object format, locally and on GitHub. Both sides must
  use the same format, or pushing fails with "the receiving end does not
  support this repository's hash algorithm". SHA-1 is kept because many tools
  support SHA-256 only partially.
- `Cargo.lock` is committed (this is an application); `target/` is ignored.
