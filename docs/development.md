# Development guide

Day-to-day commands, how-tos and gotchas. For the design, see
[architecture.md](architecture.md); for what works today, see
[features.md](features.md).

## Toolchain

- **Rust 1.100 or newer** (needed by `gpui-kit` 0.13). The workspace declares
  `rust-version = "1.100"`, so an older compiler fails with a clear message.
- Use a single rustup-managed `stable` toolchain and update it in place with
  `rustup update stable`. There is deliberately no `rust-toolchain.toml`,
  because pinning a version would install a second toolchain.
- Linux system libraries for GPUI: Vulkan, Wayland and/or X11 (xcb,
  xkbcommon), fontconfig.

## Building and running

| Command | Use it for |
|---|---|
| `cargo run` | Run the debug build on the current folder |
| `cargo run -- path/to/file.md` | Open a file (its folder becomes the project) |
| `./target/debug/mdi README.md` | Run the last debug build without checking for changes |
| `cargo build --release` | Optimized binary at `target/release/mdi` |
| `cargo check` | Fastest way to find compile errors |

**Debug vs release:**
- The debug build is fine for checking looks and behavior. Dependencies are
  still optimized (`[profile.dev.package."*"]` in `Cargo.toml`), so it stays
  usable.
- Judge **speed, memory and binary size only on a release build**. Its first
  build is slow because it fully optimizes GPUI; later builds are quick.

**App icon, launcher:** see [desktop-integration.md](desktop-integration.md).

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
- `.cargo/config.toml` sets `resolver.feature-unification = "workspace"`:
  building a subset (`-p <crate>`, one test) uses the same dependency
  features as the full build, so it reuses those builds instead of making
  new copies.
- What still adds copies: `cargo check`/clippy/rust-analyzer keep a
  metadata-only build of every dependency (~440 MB, unavoidable);
  `--no-default-features` and `-F` combinations; and the release build,
  which shares nothing with debug (other optimization level, LTO).
  Two builds of ~60 crates are normal: gpui-kit pulls two versions of ~34
  (zbus, jiff, read-fonts...), and others are built once for build scripts
  and proc macros, once for the app.
- Cargo never deletes stale builds: run `cargo clean` after a Rust or
  dependency update, after trying feature combinations, or `cargo clean
  --release` once done with a release build.
- Each crate has a `Cargo.toml` and a `src/` folder; nothing is built inside
  them. `target/` at the root is the only build folder.

Measured sizes (2026-12-13, after `cargo clean`): **2.0 GB** after
`cargo build` (the `mdi` binary is ~82 MB), 2.1 GB after adding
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
`#[cfg(feature = ...)]` code lives there.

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

**UI tests** (`app/src/ui_tests.rs`, `cargo test -p md-interface`) run the
real `Workspace` and keymap in a headless window (no display needed):
open a temp `.md` file in Source mode, place the cursor with real keys,
press keys or type text, `Ctrl+S`, and compare the saved file. Use them to
check that a shortcut is bound and reaches its command; test the command's
logic itself with pure tests in its crate. They come from `gpui-kit`'s
`test-support` feature, a dev-dependency of `app` only: `cargo build`
(and release builds) don't compile it, but the first `cargo test` builds
some extra crates (criterion, proptest, ...). Write them with
`#[gpui_kit::test]` and `gpui_kit::test::TestWindowExt` (`press`, `input`,
`click`, `find`...). They can't check pixels: drawing still needs a
screenshot.

## How-tos

### Add a panel

1. Create `crates/panel_xxx`, depending on `gpui-kit`, `shared`, `mdi_core`.
2. Add a `ToggleXxx` action in `core/src/actions.rs`.
3. Implement `Render` and `mdi_core::Panel`: `panel_id`, `title` (also the
   button's tooltip), `icon` (its status bar button; must be in
   `app/src/assets.rs` `icon_assets!` unless it is one of gpui-kit's default
   icons) and `toggle_action` (`Box::new(ToggleXxx)`).
4. In `app/Cargo.toml`, add it as an **optional** dependency with a feature
   (`xxx = ["dep:panel_xxx"]`), and add the feature to `default`.
5. In `app/src/workspace.rs`, inside one `#[cfg(feature = "xxx")]` block,
   create it and `add_panel` it to a dock (left: files; right: outline, git;
   bottom: terminal). Its status bar button and its toggle action come
   from the dock (`Dock::panel_buttons`, `Dock::on_toggle_actions`).
6. Bind `ToggleXxx` to a key in `app/src/keymap.rs`, behind the same
   `#[cfg]`.

### Add a setting

Add the field to `mdi_core::Settings` (`crates/core/src/settings.rs`) with its
default, its name to `KNOWN_KEYS`, and a line in the `match` in
`Settings::parse`. Apply it in the `app` crate (see `app/src/theme.rs` for
`theme`). Document it in `docs/features.md` ("Theme & settings").

### Add an action and a shortcut

Add it to `gpui_kit::actions!` in `crates/core/src/actions.rs`, bind it in
`app/src/keymap.rs`, and handle it with `.on_action(cx.listener(..))` in
`Workspace::render` (`app/src/workspace.rs`). Bindings with context `None`
work everywhere; check the editor's own bindings (`Input` context, in
`gpui-base-*/src/input/`) for clashes on Linux.

The help palette (`app/src/help.rs`) lists it by itself, from the keymap.
A binding in a new key context (a panel's own keys) is hidden until that
context gets a scope label in the `match` in `help.rs`'s `rows()`; unknown
contexts are skipped so the editor's internal keys stay out of the list.

## Styling

- **No CSS files.** Layout and spacing are Rust method calls on each
  element, Tailwind-like (`.px_1()`, `.text_sm()`, `.border_1()`). Units:
  `px`, `rems` (the window's root font size, set from the theme's
  `font_size`) and `relative()` (fraction of the parent). There is no `em`;
  use `rems` when a size should follow the font size.
- **The theme holds colors, fonts and radius only** (gpui-component's JSON
  themes, "Default Dark"/"Default Light"). Our Source colors look up the
  theme's highlight names (`title`, `emphasis`, ...).
- **Why gpui-kit's `tree-sitter` feature is on** (root `Cargo.toml`):
  without it gpui-component uses a stub whose editor status colors are all
  transparent (invisible warning underlines, see-through diagnostic popup,
  no active-line color). Only the base feature, no grammar: markdown stays
  on our parser (editor.md). If the stub is fixed upstream, drop it only if
  code blocks will never get tree-sitter colors (one line to switch back).
- **What we can't restyle** from the app (decided 2026-12-17: keep the
  library look rather than patch): the diagnostic hover popup (padding and
  layout in gpui-component's `input/popovers/diagnostic_popover.rs`) and
  the wavy underline (position fixed by GPUI's `underline_y_offset`,
  thickness `px(1.)` in gpui-base). Options if it matters later:
  1. our own lint popup in `main_area`, styled in `rems` (check that the
     library popup can be turned off without losing the underlines);
  2. ask gpui-component / gpui-kit upstream for a popup style hook and an
     underline offset (the only clean way for the underline);
  3. a local fork via `[patch.crates-io]` (avoid: carried through every
     gpui-kit upgrade, for a cosmetic change).

## Gotchas

- **Starting another program** (shell, git, linter): use
  `shared::process::command`, not `std::process::Command::new`. It drops
  the GPU variables the app set for itself at startup (`app/src/gpu.rs`);
  a shell started from the terminal panel would otherwise inherit "no
  OpenGL, one Vulkan driver".
- **`use super::*` in a test module breaks `#[test]`** when the parent
  module has `use gpui_kit::*;`: that glob brings GPUI's `test` attribute
  macro, which shadows Rust's and fails with "recursion limit reached while
  expanding `#[test]`". Import the needed items by name instead.
- **Creating an `EditorState` needs a `&mut Window`**, so any code path that
  opens a document must carry the window (`cx.subscribe_in`,
  `cx.listener(|this, _, window, cx| ..)`).
- **Prompts:** `window.prompt(..)` returns a receiver; await it in
  `cx.spawn_in(window, async move |this, cx| ..)` and find the target again
  by entity (not by index) when the answer comes. Opening a second prompt
  while one is shown is guarded by `MainArea::prompting`.
- **Closing the window** goes through `window.on_window_should_close`, which
  always returns `false` and lets `Workspace::quit` call `cx.quit()` after
  the unsaved-changes check.
- **Key bindings need a context:** a binding with `None` context counts as
  matching at the deepest level, so it beats every context-specific binding.
  App-wide bindings use `Some("Workspace")`.
- **Keep something focused:** keys dispatch from the focused element. If a
  focused editor is no longer rendered (switching to Preview), no binding
  works. `MainArea::focus_active` focuses the main area itself then.
- **Measuring RAM/CPU:** launch `./target/debug/mdi file.txt &`, then read
  `VmRSS` in `/proc/<pid>/status`. Use `.txt` files to measure the editor,
  since `.md` opens in Preview. Debug numbers overstate release ones.

## Testing settings without touching your own config

The app reads `$XDG_CONFIG_HOME/md-interface/settings.json`. Point
`XDG_CONFIG_HOME` at a throwaway folder to try a settings file:

```sh
mkdir -p /tmp/mdi-config/md-interface
echo '{ "theme": "light", "unknown": 1 }' > /tmp/mdi-config/md-interface/settings.json
XDG_CONFIG_HOME=/tmp/mdi-config cargo run
```

Warnings about the file are printed in the terminal.

Simpler, on any OS: portable mode. Put a `settings.json` next to the built
binary (`target/debug/settings.json`); it wins over your own config. Delete
it afterwards, or every debug run will use it.

## Samples

`samples/` holds files for trying features by hand (the automated tests are
in each crate). `samples/lint/test.md` breaks several lint rules; the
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
  (including `gix`, planned for the git panel) support SHA-256 only partially.
- `Cargo.lock` is committed (this is an application); `target/` is ignored.
