# Checkpoint review, 2027-01-01: front matter, spelling, install script

`19e3805..2c2594f`, ~68,900 lines of Rust. Three reviewers (UI; parser, lint
and spelling; structure, less code and docs) and own measures. (t): reproduced
by running; (s): checked in the source. Not run: Windows, macOS.

**All fixed** the same day, each with a test where one can be written, but for
what "Left" lists.

## Text lost or broken

- **U1** (s) A correction chosen after another program changed the file: a
  place inside a character panicked, and a panic closes the app
  (`main_area/src/spelling.rs`, `correct`).
- **U2** (s) A tag typed in the field and not added with `Enter` was lost on
  closing, quitting, saving (the file without it), locking or going to Source.
  Now `MainArea::add_typed` takes it first.
- **P1** (t) Removing the last item before a trailing comma wrote `[,]`:
  invalid YAML (`commands/property.rs`).
- **P2** (t) MDI004's fix took a link's title for its path: `(title)`, one with
  `\"`, one after a tab (`link_targets.rs`).
- **P3** (t) A key written twice: `×` on the second row edited the first. No
  buttons on those now.

## Wrong results

- **U3** (s) Linux: the field's right-click menu closed it, "Paste" did nothing.
- **U4** (s) The field scrolled far away: a half-typed tag was added.
- **U5** (s) An error of the spelling hid one of the lint's configuration; one
  met by a run that an edit cancelled was never shown.
- **U6** (s) Dictionaries stayed in memory after spelling was turned off, in
  tabs without a mistake.
- **P4** (t) `week-end`, `ping-pong`: in the dictionary, but told wrong: only
  their parts were looked up. A soft hyphen cut a word.
- **P5** (t) `lang` on several lines, with comments, `null` or `{{x}}` misread:
  it has the front matter's reader now.
- **P6** (t) Adding to `tags: null` kept the `null`; `2024-01-01`, `0x1F`,
  `12:30` were added without quotes.
- **P7** (t) A click on `''` sent the cursor to the top; MDI005 put a comment
  after a tab inside the quotes.
- **P8** (t) MDI005 refused a list of quoted values closed by a `]` at the start
  of a line, which programs read.
- **I1** (s) `install.sh` could install an older program (cargo's folder moved
  by a setting or an option), and never updated a menu entry once ours changed.

## Speed and memory (release, a 9.0 MB book)

Parse 13 ms, lint 28 ms (24 on 2026-12-31), spelling 160 ms, guessing the
language 0.17 ms, all in the background. Spelling on: +2.1 MB on a small file,
no CPU to see. Idle memory varies by ~15 MB from one start to the other in a
virtual screen: compare pairs.

Sound: 171,000 random edits around front matter re-parsed as a whole parse
does; 54,000 list edits kept all else; 3,000 damaged dictionaries, no panic.

## Less code, docs

One action to add a word, one reader for the front matter's body, tags and quotes;
fifteen lines of docs and comments that were no longer true.

## Left

- Tags like `@me`: "fix all" needs two runs with MDI001 and MDI005 (nothing is lost).
- gpui-component's `Alert` banner for our error bar: ~13 lines less, another look.
