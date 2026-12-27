# Checkpoint review, 2026-12-26 (fourth): before Live mode

`cbdb3da..03b3dea`, 24,809 lines of Rust (+650): resizable docks, outline
sections, markup colors. One fresh reviewer on the commit, own measurements
and a look at what Live mode needs. (r): reproduced by the reviewer with a
test; (s): checked again in the source; the others only read by the reviewer.

## Plan

1. Outline and scrolling: O1-O4, with tests T1. *(done)*
2. Saved sizes: S1, T2. *(done)*
3. Colors: C1, C2, T3. *(done)*
4. Live mode, first step: L1. *(done)*

## Outline

- **O1** [x] (r)(s) In the Preview, `End` removes the highlight and
  `PageDown` near the end can highlight a later section: the section is read
  before the layout brings the scroll position back within the document
  (`MarkdownView::current_offset`). It stays wrong until the next scroll.
- **O2** [x] (r)(s) The current heading can be out of view in the panel:
  the section is sent at once, the list 300 ms later, and `set_headings`
  does not scroll. Same cause (read): a heading typed above others
  highlights the wrong row for those 300 ms; no scroll after switching to a
  tab with the same section index.
- **O3** [x] (plausible) A file over 256 KB may open in the Preview with no
  section until the first scroll: `catch_up` runs in render and tells nobody.
- **O4** [x] (s) `went_to` is only forgotten at a re-parse: in a document
  that fits in the view, `Home` leaves the clicked heading highlighted.

## Saved dock sizes

- **S1** [x] (s) `state.json`: two open windows overwrite each other's sizes
  (each writes all it read at startup); a size changed less than 500 ms
  before quitting is lost; the write is not atomic (`write_atomic` in
  `document.rs` is there to use).

## Colors

- **C1** [x] (s) Source looks up headings, links, code and list markers by
  itself: `colors.rs` changes them only in the Preview, though `howto.md`
  says both.
- **C2** [x] (s) Nested markup: the innermost wins in Source, a fixed order
  in the Preview (`**a *b***`, a link around code).

## Tests

- **T1** [x] (s) `outline_follows_the_section` uses `window.press`, which
  draws a frame first and so hides O1: `simulate_keystrokes`. Nothing tests
  the panel's own scrolling and fold all, nor tab switches.
- **T2** [x] Nothing tests that a resize is saved, nor the right and bottom
  docks.
- **T3** [x] Nothing tests which colors the Preview shows per setting.

## Live mode

- gpui-component's editor gives every row one height and has no way to hide
  text, so Live is our own text view, as planned (`core-redesign.md`, "one
  view for Live and Preview").
- **L1** [x] The parser does not keep where drawn text comes from
  (`Inlines` has text, spans, links): a click in it cannot place a cursor in
  the source. Needed first, without making `Inlines` much bigger.

## Measured (release)

Heading of the cursor: 0.14 us (8.1 MB, 6,660 headings), 0.41 us (6.5 MB,
45,000). Parse 23 / 76 ms, one-key re-parse 9-15 us, lint 77 / 205 ms: as
before.

## Fine

Section lookup in the parser, closed sections and folded headings, dock
limits and drags, theme changes, dependency rules.
