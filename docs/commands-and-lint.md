# Markdown commands, lint and auto-fix

Shortcuts and commands (bold, lists, tables...), the lint rules and
their fixes, and key contexts. The parser they read:
[parser.md](parser.md).

## Commands, lint and auto-fix (goal)

The long-term goal includes the markdown tooling of these VS Code extensions,
built in:

- [Markdown All in One](https://github.com/yzhang-gh/vscode-markdown):
  shortcuts and commands (bold, italic, strikethrough, inline code, heading
  level up/down, toggle task `- [ ]`, insert/format table, table of contents),
  list continuation on `Enter`, `Tab`/`Shift+Tab` to indent list items,
  renumbering ordered lists, pasting a URL over a selection to make a link.
- [markdownlint](https://github.com/DavidAnson/vscode-markdownlint): lint rules
  `MD001`...`MD0xx` shown as diagnostics (underline + gutter + list), with
  "fix this" and "fix all" for the rules that can be fixed automatically.
- [rumdl](https://github.com/rvben/rumdl): a fast markdownlint-compatible
  linter written in Rust: the [yardstick](#lint-our-own-rules) for ours.

All three are MIT-style projects, but we still only reuse ideas and rule
definitions, not code, unless we take a crate as a dependency.

The editor-side requirements (one edit API, one undo step per command, ...)
are in [editor.md](editor.md#requirements-from-markdown-commands-and-lint).

### Where the code goes

- **Commands are pure functions** `(text, selections) -> Transaction`, in
  `mdi_markdown` (`commands/`). They need no UI, so they are unit
  tested on strings.
- **Lint rules** return diagnostics, each with an optional fix (a
  `Transaction`). Ours live in `mdi_lint` (`crates/lint`);
- **Lint runs off the UI thread**, debounced after typing stops, and on save.
  Results for an old version of the text are dropped.
- **Config:** read the project's `.markdownlint.json` / `.markdownlint.jsonc`
  so the rules match CI and other editors; `"lint": false` (or `{ "enabled": false }`) in
  `settings.json` turns linting off (done 2026-12-25).
- `main_area` only draws diagnostics and maps keys to commands.
- **Code blocks** (idea, after the markdown rules): check only blocks whose
  text changed (cache results by a hash of the block). JSON / TOML / YAML:
  a parse check with small Rust crates (JSONC is in `shared`). Code
  languages: optional external tools if installed (`ruff`, `biome`,
  `shellcheck`, set per language in `settings.json`), text on stdin, errors
  mapped back to the file. Not linters embedded as libraries (huge builds,
  no stable API), not language servers (too heavy for snippets). Blocks are
  fragments: keep syntax/style rules, drop "undefined name" kinds.

### Lint: our own rules

rumdl is the yardstick, not a dependency: our linter aims to handle, in time,
every case it does (markdownlint's rules plus its own) and their fixes. All 53
of markdownlint's rules are there since 2026-12-26, with the same IDs, aliases,
tags, default options, fixes and config keys.

Decided 2026-12-16 and 2026-12-19: no rumdl as a library (~420k lines, heavy
dependencies, a 0.x CLI-first API), and running it as a program is not planned.

**Done** (`mdi_lint`): `lint_parsed(text, &Parsed, &Config) -> Vec<Diagnostic>`
(`lint(text, &Config)` parses first). A `Diagnostic` holds its rule,
range, the numbers of its message and a one-edit fix descriptor, no heap
data; `message()` and `fix()` (a `Transaction`) are built when asked;
`fix_all(&[Diagnostic]) -> Transaction` (one undo step; fixes touching the
same text as a wider one are left to the next run), `Config::set(key, on)`
for `.markdownlint.json` keys (`default`, ID, alias, tag;
case-insensitive). Rules: MD001, MD009 (2 spaces allowed: `br_spaces`),
MD010 (code blocks too, tab -> 1 space, but in indentation and after list
markers to the next multiple of 4 columns, unlike markdownlint, so that lists
keep their nesting; no fix in code and HTML blocks, unlike markdownlint: B17), MD012, MD018, MD019, MD022,
MD024 (any two headings with the same text, `siblings_only: false`), MD025 (a
document starting with an h1, or with a front matter `title:`, has no other h1),
MD031 and MD058 (blank lines around fences and tables, list items included,
not yet in block quotes), MD034 (bare `http(s)://`, `www.` URLs and emails
in text, as GFM autolinks them; the fix wraps them in `<>`, not `www.` ones nor
what would not be the same link there: `a@b_c.org`, a URL with `\` or `>`),
MD051 (`#fragment` links and definitions must name a heading anchor, an
HTML `id`/`name`, `#top` or a `#L12` line; case counts),
MD032, MD040, MD047. The rules read the shared parse (`lint/src/doc.rs`): its blocks
(headings, code and HTML blocks, `fenced`), `Parsed::lists` (top-level
lists outside quotes) and a line index. The app hands the lint job the
tab's parse when it matches the text (`SharedParse::current`), else the
job parses the text itself.

**Wired to the app** (`main_area/src/lint.rs`): debounced background run,
results pushed into the editor's built-in diagnostics (gpui-component
`DiagnosticSet`: squiggle + hover popover; the editor clears them on each
edit). A later edit cancels a pending run, so results always match the
text. Config keys come from `main_area/src/markdownlint.rs` (nearest
`.markdownlint.jsonc`/`.json`, keys in file order: serde_json
`preserve_order`). Fix one is our `FixLintProblem`
(`Ctrl+.`, bound over the editor's code actions); the editor's code-action menu is not used (it takes
`lsp_types::CodeAction`; `main_area` depends on `lsp-types` since the footnote
hover, so it could be).

**Done 2026-12-25** (`core/src/settings.rs` `LintSettings`,
`main_area/src/lint.rs` `ConfigCache::get`, `fix_all`):

- **User-level rule defaults**, so no `.markdownlint.json` is needed per
  notes folder: `"lint": { "rules": { "MD013": false, "whitespace": false } }`
  in `settings.json`, same keys as `.markdownlint.json` (ID, alias, tag,
  `default`). Used when no project file is found up the folder tree; a
  project file wins whole (no merge), so a repo's CI config is followed
  exactly. Reminder: one file at a notes root already covers every
  subfolder (the lookup walks up the tree).
- **Fix on save**: `"lint": { "fix_on_save": true }` (off by default)
  applies "fix all" for the enabled rules before writing, one undo step;
  uses fresh diagnostics or lints first (like `Alt+Shift+L`), then saves.
  The save is not tied to the lint task an edit cancels: typing right
  after `Ctrl+S` still saves, without the fixes (they would not match).
  `Ctrl+S` only: the close prompt's save and "Save All" on quit don't fix.

**Three groups of rules** (user, 2026-12-25), each named as the source
in the hover and status bar: 1. markdownlint's (standard IDs,
`.markdownlint.json`); 2. rumdl's extra rules (later); 3. **the user's
preferences** (`mdi` tag, own IDs, off by default, set in
`settings.json`, each with a fix). A preference a standard rule option
already covers uses that option: `*` over `_` is MD049/MD050
`"style": "asterisk"`; aligned table pipes: check markdownlint's MD060
(`table-column-style`) first. Preferences with no standard rule: link
and image targets with spaces in `<>`, never `%20` (MD034 only flags
bare URLs in text). Whatever the app writes as a link (paste/drop a
file, completion, rename updates) follows it too.

**Rule options** (2026-12-25; `lint/src/options.rs`): set as in
markdownlint, `"MD013": { "line_length": 100 }`, in `.markdownlint.json`
or the user's `"lint": { "rules" }`. Read by `main_area/src/markdownlint.rs`
(`mdi_lint` takes `OptionValue`s, no JSON). Supported: MD009 `br_spaces`,
`strict`; MD010 `code_blocks`, `spaces_per_tab`; MD012 `maximum`; MD013
`line_length` (0: off), `heading_line_length`, `code_block_line_length`
(both like `line_length` unless set),
`code_blocks`, `tables`, `headings`, `strict`; MD022 `lines_above`,
`lines_below` (numbers, not per-level lists; the fix adds no more blank lines
than MD012 lets); MD001 `front_matter_title`; MD024 `siblings_only`; MD025
`level`, `front_matter_title` (`""` only: no regex); MD031 `list_items`;
MD040 `allowed_languages`, `language_only`; MD051 `ignore_case`. A bad or
unsupported option is shown once in the lint banner (the default stays);
options of rules we don't have yet are ignored silently. `"enabled": false`
among a rule's options turns it off; `"severity"` does nothing. A
mistyped rule name warns in the user's settings only: a repo's file may name
rules of markdownlint plug-ins.

**Rules added 2026-12-26** (`lint/src/rules/`), compared with markdownlint
0.42 on 600 real files and thousands of generated ones: MD003, MD004,
MD020, MD021, MD023, MD026-MD030, MD035, MD036, MD038, MD039, MD042,
MD045, MD046, MD048-MD050. Options: `style` (MD003, MD004 without
`sublist`, MD029, MD035, MD046, MD048, MD049, MD050), `punctuation`
(MD026, MD036), `list_items` (MD027), `ul_single`, `ul_multi`,
`ol_single`, `ol_multi` (MD030).

**A fix never changes what the reader sees** beyond the problem itself.
Where markdownlint's would, we report without a fix: `# About C#`
(MD020: the `#` would vanish; `##Learn C#` too), a list starting at 1988 (MD029), an item
of several lines or one the next paragraph would join (MD029, MD030), list
items and fences in quotes (MD027), `_a*b_` (MD049), or where a `\` would
end the line or escape a `]` (MD009, MD010, MD026, MD039). Tabs at the end
of a line are deleted, not turned into spaces (MD010: two make a line break).

#### Preferences

`lint/src/rules/preferences.rs`, tag `mdi`, off by default, even with
`"default": true` or a bare `markdownlint-enable` comment. On with `"lint": {
"rules": { "mdi": true } }` in `settings.json`, or one by one. As all rules, a
project's `.markdownlint.json` replaces them. The source shown is `mdi`.

| Rule | Fix | Not fixed |
|---|---|---|
| MDI001 `front-matter-tags` | In `tags`, `tag`: each run of illegal characters becomes one `_`, a leading `#` goes | `tags: a b` and `tags: a, b` (one tag or several?: told), `{{...}}` |
| MDI002 `front-matter-lists` | Any key's list of several lines becomes `[a, b]`; quotes added where needed. Option `line_length` (0, the default: no limit): a list that would be wider stays | Not told: with comments, empty or nested items |
| MDI003 `front-matter-quotes` | `"[T](a.md)"`, `"#tag"` | `color: #fff` (a comment, for YAML): told |
| MDI004 `link-target-brackets` | `[T](my file.md)`, `[T](my%20file.md)` -> `[T](<my file.md>)`, in the body and the front matter. Dropped and inserted files are written so too (`lint::wants_brackets`) | URLs (`https:`, `file:`), `[1](see there)` (no folder or extension), definitions (`[a]: my%20file.md`) |
| MDI006 `front-matter-dates` (`rules/dates.rs`) | One-line values: `2027/1/5`, `25/12/2027` -> `2027-01-05`, `2027-12-25`; the quotes and a time after stay | Told: `01/02/2027` (day or month first?), `2027-02-30`, and under `date`, `created`, `updated`, `modified`, `published`, `lastmod`, `due`, `deadline`, anything else that is no date. Not told: `{{...}}`, `1.2.3`, and with dots (`2024.12.1`, a version) under any other key |

Each fix writes a value as all the preferences that are on want it
(`Doc::prefers`), so one "fix all" is enough. YAML only
(`front_matter::fields`); the targets are `mdi_markdown::link_targets`.

#### Valid YAML

MDI005 `front-matter-yaml` (`lint/src/rules/yaml.rs`), ours too but **on by
default**, as an error is no preference: `"MDI005": false` turns it off. With a
project's `.markdownlint.json` it is on unless that says `"default": false` or
`"MDI005": false`.

- `saphyr-parser` (MIT or Apache-2.0) checks the front matter; it stops at the
  first error, so one is told at a time. Also told: no `key: value` at all, a
  top-level key there twice. A tab in the indentation and a `[` not closed
  are told where they are: the parser blames another line.
- Fixed: quotes around a link or a text on one line with a `: ` in it
  (`title: Notes: part 2`) or a first `@`, `%`..., if the line is then valid.
  Not with a ` #` in it (a comment?) nor `{{...}}`.
- Measured 2027-01-01: 6 µs for a usual front matter, 0.4 ms with 2000 tags;
  under 0.1 MB in the binary. Cargo feature `yaml` of `mdi_lint`, on by
  default; without it the rule tells nothing.
- TOML is not checked.

#### Comments that turn rules off

`lint/src/comments.rs`, as in markdownlint: `<!-- markdownlint-disable -->`
(every rule) or `<!-- markdownlint-disable MD013 no-bare-urls headings -->`
(IDs, aliases, tags, separated by spaces), from that line on;
`-enable` ends it (and turns on a rule the config has off);
`-disable-line`, `-disable-next-line`; `-disable-file`, `-enable-file`
anywhere in the file; `-capture` and `-restore` save and bring back the
state (without a capture: the config's). Each comment on one line.
Unlike markdownlint, and like rumdl, one shown in a code block does
nothing. A line with only a comment counts as blank for MD022, MD031,
MD032, MD058. Not yet: `-configure-file`.

**MD013** (line length, 80; off by default in the user's rules, as is
MD033, our only changes to markdownlint's defaults; a project
`.markdownlint.json` gets markdownlint's, on): counts
characters; headings and code blocks have their own limits; a line with
no space past the limit (a long URL) is fine unless `strict`; reference
definitions, lines that are only a link or image, and headings or table
rows with a link never count. No fix. Not yet: `stern`.

#### The last 16 rules (2026-12-26)

All 53 of markdownlint's rules are there. Compared line by line with
markdownlint 0.42 on 1100 real files, 1800 generated tables and 3500 other
generated files, with three sets of options. Their options are all read,
but for those under "Not yet". One more difference: MD034 also reports a URL
after a `[` not closed yet (`[see http://a.io]`).

| Rules | File in `lint/src/rules/` | Fix |
|---|---|---|
| MD005, MD007 (list indentation) | `lists.rs` | Yes: the whole list at once |
| MD011 (`(text)[url]`) | `links.rs` | Yes, but not right after a link |
| MD014 (`$` before commands) | `style.rs` | Yes |
| MD033 (HTML) | `inline.rs` | No |
| MD037 (`** a **`) | `inline.rs` | Yes, but not `2 * 3 * 4`, nor `x ** 2 + y ** 2` (next to numbers or one-letter names) |
| MD041 (title first), MD043 (`headings`) | `headings.rs` | No |
| MD044 (`names`) | `names.rs` | In text only, not in code or HTML |
| MD052 (undefined labels), MD054, MD059 (`here`) | `links.rs` | No |
| MD053 (unused, duplicate definitions) | `links.rs` | Deletes the line; not a footnote's, a comment's (`[x]: # (note)`), where the next line would become code or a list, or where it keeps a list from what follows |
| MD055, MD056 (pipes, cells) | `tables.rs` | No |
| MD060 (table style) | `tables.rs` | `compact`, `tight`; for `aligned`, "format table" |

- **MD005/MD007's fix** moves every line of the list (and of lists right
  after it) together: a line moved alone could leave its item. Before it is
  offered, the list is parsed as it would be; if any block would change,
  there is no fix (`lists.rs`, `reindent`). None with tabs in the
  indentation (MD010's fix first). In "fix all", other fixes inside the
  list wait for the next run.
- **Off or silent by default:** MD043 without `headings`, MD044 without
  `names`, MD054 with all styles allowed; MD033 in the user's rules (the
  Visual shows the common tags).
- **Differences on purpose:** MD044 not in URLs of HTML attributes; MD052
  reports an undefined image inside an undefined link too; an HTML block's
  text is not read as markdown (MD033, MD044); tables are those of our
  parser (a table right under a line of text is not one).

**Not yet:** MD009 `code_blocks`, MD022 `include_front_matter`, MD051
`ignored_pattern`, MD010 `ignore_code_languages`, MD009 `list_item_empty_lines`,
regex options (`front_matter_title`, MD043's `%` patterns and `^` loops),
MD054's fix, headings/lists inside block quotes and list items
for MD022/MD023/MD031/MD032,
`.markdownlint.yaml` and `extends`. Then rumdl's own rules (MD057, MD061 and
up). Front matter is skipped, as in markdownlint (B13, 2026-12-19), but by our
own rules ([preferences](#preferences), MDI005).

### Spelling

`mdi_spell` finds the mistakes of a `Parsed` (`mistakes`) and suggests
(`Speller::suggest`), over `spellbook`, hidden behind it as it is alpha.
`main_area/src/spelling.rs` is the rest: the dictionaries (global `Spelling`,
set by `app/src/settings_file.rs`, shared by the windows), the menu, the
user's words. Not in `mdi_lint`: a correction is a guess, never for
"fix all" or fix on save.

- It runs in the lint's job (`lint.rs`), on the same parse, even with the lint
  off. Its results are in `Lint::spelled`, moved by edits like the problems.
- Visual draws them (`MarkdownView::set_misspelled`) through a function that
  gives those of a block: the sum tree is shared, nothing is copied at each
  key. Not when locked: that is to read.
- The menu looks at the editor's cursor. In Visual the view tells of the
  right-click by an event, so the menu is made once that is handled (`visual_menu`).
- The language is guessed (`guess.rs`) from the first 2000 characters of prose by
  `whatlang` (MIT), without a dictionary. Measured 2027-01-01 on our docs,
  English and French, among its 69 languages: right for 80 to 95% of texts of 50 characters, 94 to 100% of
  100, 99.4% and more from 200; sure and wrong: 0.1% at most. 0.1 ms, 290 KB in
  the binary. Not sure: the first language wanted.
- A dictionary is kept by the open tabs checked with it (`Weak` in
  `Loaded`), and freed with the last one.
- No Cargo feature: one small crate, and nothing is loaded while it is off.
- The menu is made at once, so corrections get 0.3 s on a thread, else none.
- Measured 2027-01-01 (release): English loads in 8 ms and 2.3 MB of memory,
  French in 20 ms and 5.7 MB; the 9 MB book is checked in 0.14 s (each
  different word looked up once per run, no cache kept); suggestions take 5 to 180 ms.

### Done so far

`commands::{toggle_bold, toggle_italic, toggle_strikethrough, toggle_code,
heading_up, heading_down, indent_list, outdent_list, continue_list,
format_table, toggle_task, toc, insert_link, insert_footnote, insert_template}`. Each takes the text and one
selection; tests use `|` / `«...»` notation
(`commands::test_util::run`). `MainArea::run_command` reads the active
editor's text and selection, runs the command and applies the transaction.
Tables go through `MainArea::run_table`: the tab's parse tells which lines
are the table's and, in Visual, which cell the cursor is in (`Parsed::table_at`,
`table_with_cell`), then `TableAt::run` works on those lines only. Don't
guess a table from its text: a row needs no `|`, and a heading can have one.
Sections (`SectionEdit`: move, promote, demote) are `Parsed::edit_section`, on
a heading of the outline or the one above the cursor; it gives the
transaction and where the heading is then, or why it can't be done.
`MainArea::edit_section` applies it, also for the outline's `EditSection`.

### Keys: `Ctrl+B` and key contexts

`Ctrl+B` toggles the left dock (like Zed and VS Code) and is also the usual
"bold" shortcut. As in VS Code with Markdown All in One, GPUI key contexts
decide: the Source view of a markdown file is wrapped in the
`MarkdownEditor` context (`main_area::MARKDOWN_CONTEXT`), and the bindings in
`app/src/keymap.rs` with that context win there, since GPUI prefers the
deepest matching context. App-wide bindings use the `Workspace` context, not
`None`: GPUI counts a context-less binding as matching at the deepest level,
so it would beat every context-specific one. Elsewhere `Ctrl+B` toggles the dock (also
`Ctrl+Shift+E`). Check new shortcuts against `Input`'s own bindings
(`gpui-base` `input/base/state.rs`). Visual is in that context too
(`main_area/src/views/visual.rs`), with its own keys in `MarkdownViewEdit`.
The panels with keys of their own have a context each: `FileTree > Tree`,
`OutlinePanel > Input`.
