# Roadmap: what is left

The ten steps of the first plan are done; their write-up is
`docs/history/roadmap-done.md`. The order to start with is in
[status.md](status.md#next-step). Wanted fairly soon: writing. The rest: if
missed.

## Left

**Writing**
- `math`. No wikilinks: Markdown links only.
- Find in Visual: not yet in the text as drawn (`one two` in `one **two**`).
- Lint: the options left and rumdl's own rules
  ([commands-and-lint.md](commands-and-lint.md), "Not yet").

**Spelling** ([plan](#spelling-and-grammar)); front matter: what is left
([list](#front-matter))

**Outline**
- Collapse / expand all.

**Images**
- `data:` URLs, images in a sentence.
- JPEG XL, AVIF: wait for the `image` crate, which gives us the other formats.

**Search in the folder**
- Typing mistakes accepted (`bugdet`), regex and match case, a file's results
  folded, the selected text as the search. No index: it would stay in memory.
- To propose to gpui-kit, for its search panel: regex, and case ignored on
  accented letters.

**Panels**
- Git: stage some lines. Branches: from the terminal.
- Terminal: two panels stacked on the right, "Move terminal" in a menu.
- Templates: complete TOML front matter; suggest keys and values used in the
  folder's files.
- Speech: choose the microphone, our own reading speed, mark the sentence
  read ([speech.md](speech.md)).

**Big files**
- Memory in Source and Visual ([performance.md](performance.md#open-fixes)).

**Windows** (builds and tests in CI, not yet run by hand)
- Run the app and review: window, IME, dialogs, DPI scaling, the shell the
  terminal starts, speech.
- `main()` errors (e.g. a bad path argument) are invisible in release builds
  (no console): show them in a message box.
- Version info in the `.exe`, then an installer.

## Front matter

1. **Reader** *(done for YAML)*:
   `mdi_markdown::front_matter::fields` gives keys, one-line values and lists
   with their places. The rest (nested, several lines) is `Value::Other`: shown
   as it is, never rewritten. Whether it is valid YAML: MDI005 *(done)*. TOML: the same model, its own small reader.
2. **Fixes** *(done)*: [preferences](commands-and-lint.md#preferences) of the
   lint. Left: link definitions.
3. **Visual** *(done)*: a row per key, lists as chips, links as their text
   ([features.md](features.md)). Left: TOML, editing in the rows (a `+` on
   lists, date pickers...).

## Spelling and grammar

After the front matter. Spelling in Source first, then in Visual (which draws
no squiggle yet), then grammar if missed.

- **Crate `mdi_spell`: done**, not wired to the app yet (Cargo feature `spell`
  then), no UI, over `spellbook` (pure
  Rust, Hunspell dictionaries, MPL-2.0, alpha: hidden behind our own API).
  Measured 2027-01-01: English loads in 7 ms and 2.3 MB of memory, French in
  13 ms and 5.7 MB; a word takes 0.05 to 2 µs, its suggestions 5 to 175 ms (only
  when asked, off the UI thread).
- Words come from the parse: no code, URLs, HTML. Checked in the background
  after a pause, as the lint. A 9 MB book takes 0.14 s (each different word is
  looked up once per check), so no cache is kept between checks.
- Not in `mdi_lint`: "fix all" and fix on save must never apply a guess.
  `main_area` shows both.
- **Dictionaries are files, all of them** (`fr.aff`, `fr.dic`), none in the
  binary. Looked for in a `dictionaries` folder beside `settings.json`, then
  beside the program (English and French come in the packages), then the
  system's (`/usr/share/hunspell`). Loaded only when used.
- English (US) and French are in `app/assets/dictionaries` (source and licences:
  its README). Once the app reads them: copy the folder in both packages
  (`.github/workflows/release.yml`) and for the daily-use copy
  ([development.md](development.md#a-release-copy-for-daily-use)).
- The user's words: a text file beside `settings.json`, "Add to dictionary".
- Language: the front matter's `lang`, else a setting, else `en-US`. With several, a word is
  right if one knows it. Off by default until Visual shows it.
- **Grammar:** an optional program the user installs, through LanguageTool's
  local HTTP API (also spoken by grammalocal, for Grammalecte). Never a remote
  server by default.

## On hold

From the core redesign (`docs/history/core-redesign.md`):

- **Lint results cached per block:** would save ~20 ms of background CPU per
  pause, for a lot of code. Again if a rule gets slow or files reach ~50 MB.
- **Inlines parsed on demand, our own block scanner:** a full parse takes 13 ms
  on an 8.5 MB book, off the UI thread, so it does not pay.
- **Laid-out blocks cached by a hash of their text:** scrolling is fast enough.

## Decided against

- Splitting `lint/src/rules.rs` (moves code, saves none) and generating the
  panels' `cfg` lines in `workspace.rs` (harder to read, for few lines).
- A problems panel: the count, `F8` and the fixes cover one file. Only with a
  lint of the whole folder.
- A split view: both modes keep the place in the document.
- gpui-component's `resizable` for the docks: it rescales every panel with the
  window.

## A language server for the lint

Editors don't build linters in: they show what an extension or a separate
program sends them, mostly over LSP (the Language Server Protocol).
VS Code: the markdownlint extension. Zed: the markdownlint or rumdl
extension, both language servers. Neovim: an LSP client, or a plugin that
runs a command. So `mdi_lint` can serve all of them, with none of our UI,
through a small program. **Not built**; the plan:

- A binary crate (`crates/lint_server`), GPL like the app or dual-licensed
  like the lint, talking LSP on stdin/stdout. It depends on `mdi_lint`,
  `mdi_markdown`, `mdi_text`, `lsp-types` (already in the tree) and
  `serde_json`: no async runtime, a read loop and one worker thread.
- **In:** `didOpen`, `didChange` (incremental), `didSave`, `didClose`. Keep
  each file's text and `Parsed`; an edit goes to `Parsed::reparse`, so a
  key costs ~0.1 ms of parsing, not a whole parse.
- **Out:** `publishDiagnostics` (a `Diagnostic`'s rule as `code`,
  `message()`, range), after a pause in typing, dropped if the text changed.
- **Fixes:** `codeAction` (`fix()` as a `quickfix`, `fix_all()` as
  `source.fixAll`). A `Transaction` maps to one `WorkspaceEdit`.
- **Positions:** LSP counts lines and UTF-16 units (or UTF-8 if the client
  offers it, as Zed and Neovim do); we count bytes. A line index converts.
- **Config:** `main_area/src/markdownlint.rs` (finds and reads
  `.markdownlint.json`) has to move to a crate both can use; it needs
  `shared::jsonc`, which has no UI but lives in a crate that has.
- **Command line:** the same program with file names prints the problems
  (`--fix` applies them), for CI and editors without LSP.
- Then one thin extension per editor, which only starts the program.

Our app would not use it: linting in the same process shares the tab's parse
and moves the problems with each edit. Worth building now that markdownlint's
rules are all there ([commands-and-lint.md](commands-and-lint.md)); against
rumdl, its case would be speed (figures:
[performance.md](performance.md#lint-against-other-linters)) and fixes that
don't change what is shown.
