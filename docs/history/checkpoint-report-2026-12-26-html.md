# Checkpoint review, 2026-12-26 (second): images, viewer, HTML

`6c93160..91ceb78`, 19,144 lines of Rust (+3,400 / -490). Three reviewers
(parser and lint; Preview; structure, docs, less code) and own
measurements. (v): checked again by hand, by running or in the source.
"Old": there before this range. Timings: dev build.

## Plan

1. Hidden text and slow input: H1-H4, P1, P2, M1.
2. Preview: V1-V8, A1.
3. HTML details and anchors: H5-H11, L1.
4. Less code and docs: C1-C6, D1-D5.

## Measured

| | 6c93160+ (3e2ac58) | now |
|---|---|---|
| Full parse, dense 6.5 / book 8.5 / notes 6 MB | 121 / 11.5 / 93 ms | 122 / 11.9 / 97 ms |
| One-key re-parse, same files | 94-103 / 55-56 / 67-87 us | 102-105 / 58-64 / 76-78 us |
| Memory of the parse | 47.1 / 14.5 / 24.0 MB | 47.3 / 14.6 / 24.5 MB |

Sections, per key: 1,000 in a file 0.2 ms, 10,000 2.7 ms.

- **P1** [x] (v) `Parsed::sections` is quadratic for `<details>` never closed
  inside a list item or a quote: `> <details>` lines, 30 KB 0.19 s, 60 KB
  0.73 s; 240 KB 12-22 s (reviewer). On the UI thread at each version of
  the text. Fix with H2: one sweep.
- **P2** [x] (v) A tag without `>` is scanned for 4,096 characters at each
  `<`: `<div>` + `<a "` repeated, 200 KB 4.5 s (was 0.1 ms). Fix: a `<`
  outside quotes ends the scan; one scan for `targets` and `split`.

## HTML and anchors

- **H1** [x] (v) `</details>` at the end of a text line (`body</details>`) is
  not seen: the closed section hides the rest of the document.
- **H2** [x] (v) `</details>` closes a section whose list item or quote has
  already ended: hides the next items, or leaves the outer section open to
  the document's end. Left open: two quotes in a row are taken as one.
- **H3** [x] (v) `<summary>` is only found right after `<details>`: after a
  blank line or a comment, or around a `## heading`, the title is
  "Details" and the tags show as text.
- **H4** [x] (v) `<!-->` and `<!--->` are whole comments, taken as unclosed:
  the text after them on the line disappears.
- **H5** [x] (v) Old. Heading ids hold the names of tags shown as text:
  `## The <code>x</code> option` is `#the-codexcode-option` (GitHub:
  `#the-x-option`). TOC links, `#` links and MD051 are wrong for them.
- **H6** [x] (v) MD051 looks for ids itself: misses `ID="x"`, takes those in
  comments. Use `Parsed::targets` (~25 lines less).
- **H7** [x] Titles decode only 6 entities (`&copy;`, `&mdash;`, `&#x27;` stay).
- **H8** [x] (v) `<a id="x"></a>` then a line of text: starts with a space.
- **H9** [x] `<details>` inside `<script>`/`<style>` that do not come first in
  the block is taken as a section.
- **H10** [x] `[<kbd>](u)x</kbd>` leaves a link with no text.
- **H11** [x] MD024 takes `x<sup>2</sup>` and `x²` as the same heading.

## Preview and image overlay

- **M1** [x] (v) Old. No memory limit when decoding: `still` skips the
  `image` crate's 512 MB check. A small 30,000 x 30,000 PNG would take
  several GB. Check `total_bytes()` first.
- **A1** [x] (v) `<a id="x"></a>` alone on a line still takes room: the blank
  case comes after `Paragraph` in `block_element`.
- **V1** [x] (v) Overlay open, another tab and back: keys go to the Preview
  behind, `Esc` does nothing. `focus_handle()` should be the viewer's.
- **V2** [x] (v) `F1` opens the help palette under the overlay (priority 0,
  overlay 1).
- **V3** [x] (v) Double-click on an image: the second click zooms or closes
  the overlay just opened.
- **V4** [x] (v) Old. SVGs are drawn at twice their size: GPUI renders them at
  2x and `probe` takes the pixels as the size.
- **V5** [x] (v) Several edits in Source between two draws of the Preview: opened
  sections are matched by order only, and forgotten if their number changed. Left: a whole
  parse in between (files over 256 KB, link definitions edited).
- **V6** [x] (v) A second click soon after the first on a section title selects a
  word instead of closing it.
- **V7** [x] (v) Overlay, arrow key held: each image starts a full decode,
  outside the queue of 3; a decode that runs is not stopped.
- **V8** [x] Sizes arriving just after a toggle re-measure the wrong row
  (row numbers of the last draw). A few ms; corrected when drawn.

- **M2** [x] (v) Not in the review, reported in use: ~500 MB after scrolling
  a 1.4 MB file with 256 images. ~200 MB of it was memory already freed,
  kept by glibc in the heaps of the decoding threads. `M_MMAP_THRESHOLD`
  fixed at startup (`app/src/main.rs`): private memory 370 -> 156 MB.

## Less code (~65 lines, estimate; H6 not counted)

- **C1** [ ] `blocks.rs`: `defs`, `targets`, `lists`, `all_marks` repeat one
  chunk walk (~18).
- **C2** [ ] `images.rs`: format detection three times (~12).
- **C3** [ ] `html.rs`: tag names to styles in three places (~10).
- **C4** [ ] `toc.rs` `strip_comments`: comments are gone from headings
  already (~12).
- **C5** [ ] `is_line_break`: `<br class="x">` differs in titles; use the tag
  scanner (~6).
- **C6** [ ] `text_between` is only called by tests; `base_dir`,
  `has_selection`, `slug`, `is_named` need not be public.

## Structure and docs

Dependency, portability and licence rules hold; no theme reads in the Preview.

- **D1** [ ] `parser.md`: `app` does not pass `gfm`/`html` through; `Flavor`,
  `extensions/`, the `frontmatter` row are out of date.
- **D2** [ ] `architecture.md` and `markdown/Cargo.toml`: name `html`, and
  footnotes in `gfm`.
- **D3** [ ] `features.md`: "other inline HTML is shown as written"; `#links`
  also reach HTML ids. README and `development.md`: name the HTML sample.
- **D4** [ ] `roadmap.md`: a leftover list number under step 3.
- **D5** [ ] Comments: `mark_fences`, `scroll_to_anchor`, the footnote pop-up
  test; "No heading for the link" also covers ids.

## Fine

No panic, no wrong re-parse (1.08 M random edits); rows and blocks are not
mixed up in drawing, selection, copy or jumps; no double borrow, queue
stall or decode loop in the image pool; closing the overlay gives the focus
back; other hostile HTML is linear to 240 KB.
