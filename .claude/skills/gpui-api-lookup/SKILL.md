---
name: gpui-api-lookup
description: Find how to use a GPUI or gpui-component API (element methods, components like Button/TabBar/TextView/Input/List, themes, actions, windows) by reading the crate source in the cargo registry. Use before writing or fixing GPUI UI code in this project.
---

# Looking up GPUI / gpui-component APIs

The versions in use are pinned by `gpui-kit` (see `Cargo.lock`). Their source
is the documentation.

## Where the source is

```sh
R=$(ls -d ~/.cargo/registry/src/index.crates.io-*/ | head -1)
grep -A1 -E '^name = "(gpui-kit|gpui-component|gpui-base|gpui-pre)"$' Cargo.lock
```

- `$R/gpui-kit-<v>/src/lib.rs`: the facade. `gpui_kit::*` = GPUI,
  `gpui_kit::component` = gpui-component, `gpui_kit::base` = gpui-base.
  App setup: `gpui_kit::application()`, `gpui_kit::init`, `gpui_kit::open_window`.
- `$R/gpui-component-<v>/src/<component>/`: styled components (button, tab,
  list, tree, input, text, dock, theme, ...). `lib.rs` lists the modules and
  re-exports.
- `$R/gpui-base-<v>/src/`: unstyled behavior; some types (e.g. the markdown
  `TextView`) are defined here and re-exported by gpui-component.
- `$R/gpui-pre-<v>/src/`: GPUI itself (`app/context.rs` for `Context`
  methods, `window.rs`, `elements/` for `div`, `uniform_list`, ...).

## How to search (cheaply)

1. List a component's public API without reading the whole file:
   `grep -n "pub fn \|pub struct\|pub enum\|pub trait" $R/gpui-component-<v>/src/tab/tab_bar.rs`
2. Builder methods like `.ghost()`, `.xsmall()`, `.selected()` come from
   traits (`ButtonVariants`, `Sizable`, `Selectable`, `Disableable`): import them
   with `as _`. Find one: `grep -rn "fn xsmall" $R/gpui-*-<v>/src | head`.
3. Read only the lines around a signature: `sed -n 'START,ENDp' FILE`.
4. Theme colors: `cx.theme().<field>` with `use gpui_kit::component::ActiveTheme as _;`
   (fields: `background`, `foreground`, `border`, `muted_foreground`, `accent`, ...).
5. Usage examples: grep the component crate itself for how other components
   call the API; `$R/gpui-kit-<v>/examples/` has a few.

## Patterns already used in this repo

- Lists: `uniform_list(id, count, cx.processor(|this, range, window, cx| ...))`.
- Events between views: `impl EventEmitter<E>`, `cx.emit(..)`,
  `cx.subscribe(&entity, |this, _, ev: &E, cx| ..)`.
- Actions: `gpui_kit::actions!(mdi, [..])` in `crates/core/src/actions.rs`,
  bindings in `app/src/keymap.rs`, handlers via `.on_action(cx.listener(..))`.
- Theme switching: `Theme::change(ThemeMode::Dark, Some(window), cx)`.
