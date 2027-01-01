# md-interface

A fast, markdown-first editor written in Rust on [GPUI](https://gpui.rs), the
UI framework behind Zed.

- **Tabs**, each with two view modes switched in place: **Visual** (rendered,
  and editable once unlocked, Obsidian-style) and **Source**.
- **Toggleable panels**, Zed-style: folder tree on the left, outline and git
  on the right, terminal at the bottom.
- **Markdown linting** with markdownlint's rules, and fixes.
- **Dark theme** by default, light or system as options in `settings.json`.
- Opens other text formats too (txt, yaml, json, toml, ...) in Source mode.

> Early stage. What works today: the window, docks and panel switching, the
> folder tree, the outline, tabs, the mode switcher, editing, linting and
> saving in Source mode (with a prompt before losing unsaved changes), and
> Visual mode (images, footnotes and a few HTML tags included),
> search and replace in the folder, the terminal, and the git panel (stage,
> commit, diffs). See
> [docs/status.md](docs/status.md) for the current state,
> [docs/architecture.md](docs/architecture.md) for the design and
> [docs/roadmap.md](docs/roadmap.md) for what comes next.
> Contributing or hacking on it: [docs/development.md](docs/development.md).

## Download

Linux and Windows packages:
[releases](https://github.com/thibault-caron/md-interface/releases).

## Build & run

Needs **Rust 1.100+** (`rustup update stable`). On Linux, you also need the
usual GPUI system libraries: Vulkan, Wayland and/or X11 (xcb, xkbcommon),
fontconfig.

```sh
cargo run -- .                # opens the current folder
cargo run -- path/to/folder   # opens a folder
cargo run -- notes/todo.md    # opens a file (its folder becomes the project)
cargo build --release         # optimized binary at target/release/mdi
```

Panels can be left out of the build (all are on by default):

```sh
cargo build --no-default-features                      # core + main area only
cargo build --no-default-features -F file-tree,git     # without the terminal
```

Features: `file-tree`, `search`, `outline`, `git`, `terminal`.

## Settings

Optional file: `~/.config/md-interface/settings.json` (or
`$XDG_CONFIG_HOME/md-interface/settings.json`). Comments and trailing commas
are allowed; every key is optional. Read again when saved.

```jsonc
{
  // "dark" (default), "light", or "system" (follows the desktop)
  "theme": "dark",
  // How Markdown files open: "locked" (default; Visual, to read), "visual"
  // (to edit) or "source"
  "default_mode": "locked",
  // Colors for bold, links, lists... in Visual, as in Source:
  // "all" (default), "headings" (only them) or "none"
  "visual_colors": "all",
  // Linux: "display" (default) loads only the screen GPU's driver;
  // "all" loads every driver (GPUI's default)
  "gpu_drivers": "display",
  // Its .md files are listed by Alt+Shift+I, to insert one
  "template_folder": "~/Documents/Templates",
  // Sizes in px: the interface, and the documents
  "ui_font_size": 16,
  "content_font_size": 16,
  // In the Linux package, or a build with `-F speech`. Reading aloud: the language when the file has
  // no `lang:`. Dictation: the program that writes what you say, to install
  // (docs/speech.md), and words it gets wrong.
  "speech": {
    "language": "en",
    "stt": "whisper-cli -np -nt -m /path/to/ggml-small.bin -f -",
    "corrections": { "cloud code": "Claude Code" }
  },
  // false turns linting off
  "lint": { "fix_on_save": false, "rules": { "MD013": false, "MD033": false } },
  // false turns spelling off. Your languages: a file's is guessed among them
  "spelling": { "languages": ["en-US", "fr"] },
}
```

Unknown keys and invalid values are reported in the window and the terminal,
and ignored.
More: [docs/features.md](docs/features.md).

## Keybindings

| Keys                                                    | Action                      |
| ------------------------------------------------------- | --------------------------- |
| `Ctrl+B`                                                | Toggle left dock            |
| `Ctrl+Alt+B`                                            | Toggle right dock           |
| `Ctrl+J`                                                | Toggle bottom dock          |
| `Ctrl+Shift+E`                                          | Toggle file tree            |
| `Ctrl+Shift+F`                                          | Search in the folder        |
| `Ctrl+Shift+H`                                          | Replace in the folder       |
| `Ctrl+F` / `Ctrl+H`                                     | Find / replace in the file  |
| `Ctrl+Shift+G`                                          | Toggle git panel            |
| `Ctrl+Shift+O`                                          | Toggle outline              |
| `` Ctrl+` ``                                            | Toggle terminal             |
| `Ctrl+1` / `Ctrl+2` / `Ctrl+3`                          | Visual locked / Source / Visual unlocked |
| `Ctrl+Shift+V`                                          | Visual / Source, lock kept  |
| `Ctrl+Shift+L`                                          | Lock / unlock Visual        |
| `Ctrl+Alt+D`                                            | Dictate in the file or the terminal, or stop (`-F speech`) |
| `Ctrl+Alt+R` / `Ctrl+Alt+Shift+R`                       | Read aloud or pause / stop (`-F speech`) |
| `Ctrl+Alt+N` / `Ctrl+Alt+P`                             | Read the next / previous paragraph (`-F speech`) |
| `Ctrl+Tab`, `Ctrl+PgDn` / `Ctrl+Shift+Tab`, `Ctrl+PgUp` | Next / previous tab         |
| `Ctrl+S`                                                | Save                        |
| `Ctrl+W`                                                | Close tab (asks if unsaved) |
| `Ctrl+O` / `Ctrl+R`                                     | Open / recent folders       |
| `Ctrl+Shift+N`                                          | Folder in a new window      |
| `Ctrl+Q`                                                | Quit (asks if unsaved)      |
| `F8`                                                    | Next lint problem           |
| `F7` / `Shift+F7`                                       | Next / previous misspelled word |
| `Ctrl+.`                                                | Fix the lint problem or correct the word at the cursor |
| `Alt+Shift+L`                                           | Fix all lint problems       |
| `F1`                                                    | All commands and keys       |

## Project layout

```
app/                  binary `mdi`: entry point, keymap, wiring
crates/shared/        app-agnostic helpers (file kinds, UI helpers)
crates/core/          app contracts: actions, Dock/Panel, Document, ViewMode
crates/main_area/     tabs, mode switcher, views
crates/text/          edits and transactions
crates/markdown/      parser, model, markdown commands
crates/lint/          lint rules and fixes
crates/markdown_view/ draws the page of Visual mode
crates/search/        folder search engine
crates/spell/         spelling mistakes
crates/speech/        reading aloud, dictation
crates/panel_tree/    folder tree
crates/panel_search/  folder search panel
crates/panel_outline/ outline
crates/panel_git/     git panel
crates/panel_terminal/ terminal panel
docs/                 current state (status.md), design (architecture.md,
                      editor.md, parser.md, commands-and-lint.md),
                      plan (roadmap.md), commands (development.md),
                      how-tos and gotchas (howto.md); index in AGENTS.md
docs/history/         past reviews, finished fixes, old measurements
docs/learn/           notes on Rust, GPUI and performance
```

Feature crates depend only on `core` and `shared`, never on each other. Details
in [docs/architecture.md](docs/architecture.md).

## License

GPL-3.0-or-later, see [LICENSE.md](LICENSE.md). The markdown core
(`crates/text`, `crates/markdown`, `crates/lint`, `crates/markdown_view`) is also
available under a commercial licence for closed-source use; ask the
author.

The fonts in the app, Inter and JetBrains Mono, are under the SIL Open Font
License ([Inter](app/assets/fonts/inter/LICENSE.txt),
[JetBrains Mono](app/assets/fonts/jetbrains-mono/OFL.txt)).
