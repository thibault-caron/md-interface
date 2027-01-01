# How-tos and gotchas

Add a panel, a setting or an action; styling rules; traps in GPUI and
in this code base. Commands and build setup:
[development.md](development.md).

## Add a panel

1. Create `crates/panel_xxx`, depending on `gpui-kit`, `shared`, `mdi_core`.
2. Add a `ToggleXxx` action in `core/src/actions.rs`.
3. Implement `Render` and `mdi_core::Panel`: `panel_id`, `title` (also the
   button's tooltip), `icon` (its status bar button; must be in
   `app/src/assets.rs` `icon_assets!` unless it is one of gpui-kit's default
   icons) and `toggle_action` (`Box::new(ToggleXxx)`). With a field to type
   in, also `keyboard_focus`: its key then gives it the keyboard, and hides
   the panel only when it has it.
4. In `app/Cargo.toml`, add it as an **optional** dependency with a feature
   (`xxx = ["dep:panel_xxx"]`), and add the feature to `default`.
5. In `app/src/workspace.rs`, inside one `#[cfg(feature = "xxx")]` block,
   create it and `add_panel` it to a dock (left: files; right: outline, git;
   bottom: terminal). Its status bar button and its toggle action come
   from the dock (`Dock::panel_buttons`, `Dock::on_toggle_actions`).
   The dock keeps the panel's last frame (`cached`): it is drawn again only
   after `cx.notify()` on it or on an entity it reads, so notify each change.
6. Bind `ToggleXxx` to a key in `app/src/keymap.rs`, behind the same
   `#[cfg]`.

## Add a setting

Add the field to `mdi_core::Settings` (`crates/core/src/settings.rs`) with its
default, and a line in the `match` in `Settings::parse`. Apply it in the `app` crate (see `app/src/theme.rs` for
`theme`). Document it in `docs/features.md` ("Theme & settings").

## Add an action and a shortcut

Add it to `gpui_kit::actions!` in `crates/core/src/actions.rs`, bind it in
`app/src/keymap.rs`, and handle it with `.on_action(cx.listener(..))` in
`Workspace::render` (`app/src/workspace.rs`). App-wide bindings use context
`Some("Workspace")`, never `None` (a `None` binding counts as matching at
the deepest level and beats every context-specific one); check the
editor's own bindings (`Input` context, in
`gpui-base-*/src/input/`) for clashes on Linux.

The help palette (`app/src/palette.rs`) lists it by itself, from the keymap.
A binding in a new key context (a panel's own keys) is hidden until that
context gets a scope label in the `match` in `palette.rs`'s `shortcuts()`; unknown
contexts are skipped so the editor's internal keys stay out of the list.
In `keymap.rs`: `LISTED` names the gpui-kit commands to list with their own keys,
`without_key` the commands that have none.

## Add a right-click menu

- A row or a widget: `.context_menu(...)` (`ContextMenuExt`), its items
  from `shared::menu`: they run once the menu is closed and the keyboard
  back where it was.
- Text with actions of its own: `NativeMenu` (`main_area/src/menus.rs`).
- A parent with `track_focus` takes the keyboard on any press:
  `window.prevent_default()` in the right button's `on_mouse_down`.

## Use the editor's own features in Visual

The editor is not drawn in Visual, but its state is there. Its search panel
is shown by an `Editor` cropped to the panel (`main_area/src/find.rs`): its
height is fixed there, checked by the UI test `the_panel_fits_in_visual`.
Keys bound by gpui-kit are not in the help palette, but for `LISTED` in
`keymap.rs`: name the command there, or bind an action of ours.

## Styling

- **No CSS files.** Layout and spacing are Rust method calls on each
  element, Tailwind-like (`.px_1()`, `.text_sm()`, `.border_1()`). Units:
  `px`, `rems` (the window's root font size, set from the theme's
  `font_size`) and `relative()` (fraction of the parent). There is no `em`;
  use `rems` when a size should follow the font size.
- **The theme holds colors, fonts and radius only** (gpui-component's JSON
  themes, "Default Dark"/"Default Light"). Our Source colors look up the
  theme's highlight names (`title`, `link_uri`, ...); those Visual
  shares are in `main_area/src/colors.rs` (change a markup color there).
  The dark theme's text color is ours (`DARK_TEXT` in `app/src/theme.rs`);
  the colors of file names are in `shared/src/ui.rs` (`file_color`).
- **Why gpui-kit's `tree-sitter` feature is on** (root `Cargo.toml`):
  without it gpui-component uses a stub whose editor status colors are all
  transparent (invisible warning underlines, see-through diagnostic popup,
  no active-line color). The `tree-sitter-*` grammars next to it color code
  files and code blocks; markdown stays on our parser (editor.md).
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
  OpenGL, one Vulkan driver". Same for a file's default app:
  `shared::process::open_with_system`, not `cx.open_with_system`.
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
  always returns `false` and lets `Workspace::close` do it after asking about
  the programs running (`app/src/leaving.rs`), then the unsaved files.
- **Key bindings need a context:** a binding with `None` context counts as
  matching at the deepest level, so it beats every context-specific binding.
  App-wide bindings use `Some("Workspace")`.
- **`tooltip_with_action` takes a plain key context** (`Workspace`), or
  `None`. A rule such as `GitPanel > Input` makes GPUI's
  `KeyContext::parse` call itself until the stack overflows, when the
  tooltip shows: the whole app aborts.
- **Keep something focused:** keys dispatch from the focused element. If a
  focused editor is no longer rendered (switching to Visual), no binding
  works. `MainArea::focus_active` focuses the main area itself then.
- **Measuring RAM/CPU:** launch `./target/debug/mdi file.txt &`, then read
  `VmRSS` in `/proc/<pid>/status`. Use `.txt` files to measure the editor,
  since `.md` opens in Visual. Debug numbers overstate release ones.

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
