//! Markdown text -> flat list of [`Block`]s, using `pulldown-cmark` (fast,
//! CommonMark-compliant, gives source ranges).
//!
//! [`parse`] does the whole text; `Parsed::reparse` (in `incremental.rs`)
//! re-parses only a window of it after an edit, via [`parse_window`].

use std::{
    collections::{HashMap, HashSet, VecDeque},
    ops::Range,
};

use sum_tree::SumTree;

use pulldown_cmark::{
    Alignment, BlockQuoteKind, BrokenLink, CodeBlockKind, CowStr, Event, LinkType, Options, Parser,
    Tag, TagEnd,
};

use crate::blocks::{Chunk, Flat, small, tree};
use crate::inline_tags::Tag as InlineTag;
use crate::model::{
    AlertKind, Align, Block, BlockKind, Image, Inlines, InlinesBuf, Link, ListMarker, Mark,
    MarkKind, Style, Table,
};
use crate::source_map::{Origin, Piece, source_of};

pub(crate) fn options() -> Options {
    #[allow(unused_mut)]
    let mut options = Options::empty();
    #[cfg(feature = "gfm")]
    {
        options |= Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS;
        options |= Options::ENABLE_STRIKETHROUGH;
        options |= Options::ENABLE_FOOTNOTES;
        // Alerts (`> [!NOTE]`), nothing else.
        options |= Options::ENABLE_GFM;
    }
    options
}

/// A parsed document: its blocks and marks, plus what an incremental
/// re-parse needs. Stored as a sum tree; read through `blocks.rs`.
#[derive(Clone, Debug)]
pub struct Parsed {
    pub(crate) tree: SumTree<Chunk>,
}

impl Default for Parsed {
    fn default() -> Self {
        parse("")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RefDef {
    pub(crate) range: Range<usize>,
    /// Normalized (see [`normalize_label`]).
    pub(crate) label: String,
    pub(crate) dest: Dest,
}

/// Where a reference definition leads.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Dest {
    pub(crate) url: Box<str>,
    /// Shown for images (`![alt][label]`).
    pub(crate) title: Box<str>,
}

/// Reference definitions by normalized label.
pub(crate) type Labels = HashMap<String, Dest>;

/// Parses the whole `text`.
pub fn parse(text: &str) -> Parsed {
    let chunks = crate::parallel::chunks(text)
        .unwrap_or_else(|| parse_window(text, &Labels::new(), true).flat.into_chunks());
    Parsed { tree: tree(chunks) }
}

/// A parsed slice of the text, before it is cut into [`Chunk`]s: its
/// blocks, marks and definitions (ranges in the slice), and the labels it
/// asked for.
pub(crate) struct Window {
    pub(crate) flat: Flat,
    /// The `[labels]` used but not defined in the slice (normalized).
    pub(crate) asked: HashSet<String>,
    /// A footnote reference touches a link's brackets: whether its
    /// definition is in the slice changes how they pair, so only a parse
    /// of the whole text is right (see `footnotes.rs`). Same for a label
    /// with spaces.
    pub(crate) footnote_unsure: bool,
}

impl std::ops::Deref for Window {
    type Target = Flat;

    fn deref(&self) -> &Flat {
        &self.flat
    }
}

/// Parses `window`, a slice of the text. `known_labels` are the reference
/// definitions found outside it (their url and title), so `[label]`
/// inside it is still a link, to the right url. `at_start`: the slice
/// starts the text, so it may begin with front matter.
pub(crate) fn parse_window(window: &str, known_labels: &Labels, at_start: bool) -> Window {
    // pulldown-cmark reads the markdown after the front matter; its ranges
    // are shifted back by `base`.
    let base = if at_start {
        crate::front_matter::end(window).unwrap_or(0)
    } else {
        0
    };
    let shifted = |r: Range<usize>| r.start + base..r.end + base;
    let mut asked = HashSet::new();
    let callback = |link: BrokenLink| {
        let label = normalize_label(&link.reference);
        let dest = known_labels.get(&label);
        asked.insert(label);
        dest.map(|d| (CowStr::Borrowed(&d.url), CowStr::Borrowed(&d.title)))
    };
    let parser = Parser::new_with_broken_link_callback(&window[base..], options(), Some(callback));
    let mut defs: Vec<RefDef> = parser
        .reference_definitions()
        .iter()
        .map(|(label, def)| RefDef {
            range: shifted(def.span.clone()),
            label: normalize_label(label),
            dest: Dest {
                url: (&*def.dest).into(),
                title: def.title.as_deref().unwrap_or_default().into(),
            },
        })
        .collect();
    defs.sort_by_key(|d| d.range.start);

    let mut b = Builder {
        src: window,
        ..Builder::default()
    };
    if base > 0 {
        b.front_matter(base);
    }
    let mut events = parser.into_offset_iter();
    // Up to two events read ahead (an undefined footnote reference).
    let mut ahead: VecDeque<(Event, Range<usize>)> = VecDeque::new();
    let mut unseen = defs.iter().map(|d| d.range.clone()).peekable();
    while let Some((event, range)) = ahead.pop_front().or_else(|| events.next()) {
        if unseen.peek().is_some() {
            // In what ends here, or before what starts. (A last list goes
            // on to the end of the text: what is in it is in an item.)
            let at = match event {
                Event::End(TagEnd::List(_)) => range.start,
                Event::End(_) => range.end,
                _ => range.start,
            };
            while let Some(d) = unseen.next_if(|d| d.start < at + base) {
                b.definition(d);
            }
        }
        if cfg!(feature = "gfm") && matches!(&event, Event::Text(t) if matches!(&**t, "[" | "![")) {
            while ahead.len() < 2 {
                match events.next() {
                    Some(e) => ahead.push_back(e),
                    None => break,
                }
            }
            b.footnote_unsure |= matches!(ahead.front(), Some((Event::Text(t), _))
                if t.starts_with('^') && t.contains(char::is_whitespace));
            // `[^a*b*]`: markup in what may be a label defined elsewhere.
            let whole = matches!(ahead.get(1), Some((Event::Text(t), _)) if &**t == "]");
            b.footnote_unsure |= !whole && is_split_label(&b.src[shifted(range.clone()).start..]);
            if let [(Event::Text(label), _), (Event::Text(close), end)] = ahead.make_contiguous()
                && &**close == "]"
                && let Some(label) = crate::footnotes::label_of(label)
            {
                b.footnote_unsure |= b.link.is_some() || b.image_depth > 0;
                let reference = Event::FootnoteReference(CowStr::from(label.to_string()));
                let mut range = range.start..end.end;
                ahead.clear();
                // `![^1]`: a `!`, then the reference.
                if matches!(&event, Event::Text(t) if t.starts_with('!')) {
                    let bang = range.start..range.start + 1;
                    b.event(Event::Text("!".into()), shifted(bang));
                    range.start += 1;
                }
                b.event(reference, shifted(range));
                continue;
            }
        }
        b.event(event, shifted(range));
    }
    b.flush();
    unseen.for_each(|d| b.definition(d));
    for d in &defs {
        let range = b.trim_end(d.range.clone());
        b.mark(range, MarkKind::LinkUrl);
    }
    // Stable: marks starting at the same byte keep their order, outer first.
    b.marks.sort_by_key(|m| m.range.start);
    Window {
        flat: Flat {
            blocks: b.blocks,
            defs,
            marks: b.marks,
            lists: b.list_ranges,
            targets: b.targets,
            len: window.len(),
        },
        asked,
        footnote_unsure: b.footnote_unsure,
    }
}

/// Link labels match case-insensitively, with runs of whitespace as one space.
pub fn normalize_label(label: &str) -> String {
    label
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// A block being filled.
struct Open {
    kind: BlockKind,
    range: Range<usize>,
    inlines: InlinesBuf,
}

impl Open {
    fn cover(&mut self, range: Range<usize>) {
        self.range.start = self.range.start.min(range.start);
        self.range.end = self.range.end.max(range.end);
    }
}

/// An image of the open block: its alt text is `alt` in the block's inlines.
struct ImageAt {
    /// An `<img>`: alone, its alt text is no caption.
    tag: bool,
    alt: Range<usize>,
    image: Image,
}

struct TableBuilder {
    table: Table,
    range: Range<usize>,
    cell: Option<InlinesBuf>,
    /// Where the text of the open cell would start, if it has none.
    cell_at: usize,
}

#[derive(Default)]
struct Builder<'a> {
    /// The text being parsed.
    src: &'a str,
    blocks: Vec<Block>,
    marks: Vec<Mark>,
    open: Option<Open>,
    table: Option<TableBuilder>,
    /// Top-level lists outside quotes ([`Flat::lists`]).
    list_ranges: Vec<Range<usize>>,
    /// HTML ids ([`Flat::targets`]).
    targets: Vec<(usize, Box<str>)>,
    /// One entry per open list: next number for ordered lists.
    lists: Vec<Option<u64>>,
    quote: u8,
    /// The alerts open, each with its quote's nesting.
    alerts: Vec<(AlertKind, u8)>,
    /// Marker of a list item whose first block has not started yet.
    marker: Option<ListMarker>,
    /// The inline markup before the block's first text: part of the block.
    around: Option<Range<usize>>,
    /// Range of the item `marker` belongs to (for an empty item).
    marker_range: Range<usize>,
    /// Open inline styles (emphasis, links...), innermost last.
    styles: Vec<Style>,
    /// The open link: its url, and where its text starts in the inlines it
    /// goes to (set by the first text, as a tight list item's block only
    /// opens then).
    link: Option<(Option<usize>, String)>,
    /// `<details>` and `<summary>` tags shown in the open block and not
    /// closed in it, by the kind of their end tags.
    raw_open: Vec<BlockKind>,
    /// Images of the open block, to tell an images-only paragraph.
    images: Vec<ImageAt>,
    /// Label of a footnote definition whose first block has not started,
    /// and where the definition starts.
    footnote: Option<(Box<str>, usize)>,
    /// Footnote definitions open (they nest their blocks, like list items).
    footnotes: u8,
    /// See [`Window::footnote_unsure`].
    footnote_unsure: bool,
    /// An empty list, kept for its memory: one per block costs time.
    spare: Vec<Piece>,
    /// Image tags open: an image's alt text may hold another.
    image_depth: u8,
    /// Where the source of the last text ends.
    text_end: usize,
}

impl<'a> Builder<'a> {
    fn style(&self) -> Style {
        self.style_with(Style::PLAIN)
    }

    /// The same, with `inner` inside.
    fn style_with(&self, inner: Style) -> Style {
        if self.styles.is_empty() {
            return inner; // Most text.
        }
        Style::nested(self.styles.iter().copied().chain([inner]))
    }

    fn depth(&self) -> u8 {
        (self.lists.len() + self.footnotes as usize).min(u8::MAX as usize) as u8
    }

    /// Starts a block, unless one is open already. The first block of a list
    /// item becomes a `ListItem` with the item's marker.
    fn start(&mut self, kind: BlockKind, mut range: Range<usize>) {
        if self.open.is_some() {
            return;
        }
        let kind = match kind {
            BlockKind::Paragraph => match self.footnote.take() {
                Some((label, at)) => {
                    range.start = at;
                    BlockKind::Footnote(label)
                }
                None => kind,
            },
            _ => {
                self.push_footnote_label();
                kind
            }
        };
        let kind = match (kind, self.marker.take()) {
            (BlockKind::Paragraph, Some(marker)) => BlockKind::ListItem(marker),
            (kind, Some(marker)) => {
                self.push_marker(marker, range.start);
                kind
            }
            (kind, None) => kind,
        };
        self.open = Some(Open {
            kind,
            range,
            inlines: InlinesBuf::reusing(&mut self.spare),
        });
    }

    /// A list item whose first content is not a paragraph (code block,
    /// rule, table): its marker becomes an empty block at `at`, before it.
    fn push_marker(&mut self, marker: ListMarker, at: usize) {
        self.push_block(BlockKind::ListItem(marker), at..at, Inlines::default());
    }

    /// Same for a footnote whose first content is not a paragraph: its label
    /// becomes an empty block where the definition starts.
    fn push_footnote_label(&mut self) {
        if let Some((label, at)) = self.footnote.take() {
            self.push_block(BlockKind::Footnote(label), at..at, Inlines::default());
        }
    }

    fn push_block(&mut self, kind: BlockKind, range: Range<usize>, inlines: Inlines) {
        self.raw_open.clear();
        self.blocks.push(Block {
            kind,
            range: small(range.start)..small(range.end),
            depth: self.depth(),
            quote: self.quote,
            alert: self.alerts.last().copied(),
            inlines,
        });
    }

    /// A link definition. The first block of a list item or a note is what
    /// its marker is drawn with: not one that is not drawn.
    fn definition(&mut self, range: Range<usize>) {
        if self.marker.is_none() && self.footnote.is_none() {
            self.flush();
            self.push_block(BlockKind::Definition, range, Inlines::default());
        }
    }

    /// The parts of an HTML block with `<details>` tags, `range` in all.
    fn push_html_pieces(
        &mut self,
        pieces: Vec<crate::html::Piece>,
        html_at: &[Piece],
        range: Range<usize>,
    ) {
        let source = |at: usize| source_of(html_at, at);
        let last = pieces.len() - 1;
        for (k, (piece, kind, inlines)) in pieces.into_iter().enumerate() {
            // Its last byte, + 1: the byte after may be on the next line.
            let end = match k == last {
                true => range.end,
                false => source(piece.end - 1) + 1,
            };
            let start = source(piece.start);
            let images = (kind == BlockKind::Html).then(|| crate::html::images(&inlines.text));
            let (kind, inlines) = match images.flatten() {
                Some(images) => (BlockKind::Image(images), Inlines::default()),
                None => {
                    let inlines = inlines.through(html_at);
                    (kind, inlines.finish(start, &mut self.spare))
                }
            };
            self.push_block(kind, start..end, inlines);
        }
    }

    fn flush(&mut self) {
        self.around = None;
        let images = std::mem::take(&mut self.images);
        if let Some(mut open) = self.open.take() {
            if matches!(open.kind, BlockKind::CodeBlock { .. } | BlockKind::Html) {
                let trimmed = open.inlines.text.trim_end_matches(['\n', '\r']).len();
                open.inlines.text.truncate(trimmed);
            }
            if open.kind == BlockKind::Html {
                let ids = crate::html::targets(&open.inlines.text).into_iter();
                self.targets
                    .extend(ids.map(|(at, id)| (source_of(&open.inlines.pieces, at), id)));
            }
            if open.kind == BlockKind::Html {
                if let Some(pieces) = crate::html::split(&open.inlines.text) {
                    return self.push_html_pieces(pieces, &open.inlines.pieces, open.range);
                }
                if let Some(images) = crate::html::images(&open.inlines.text) {
                    let kind = BlockKind::Image(images);
                    return self.push_block(kind, open.range, Inlines::default());
                }
            }
            if open.kind == BlockKind::Paragraph && only_images(&open.inlines.text, &images) {
                let one = matches!(&*images, [image] if !image.tag);
                let images = images.into_iter().map(|i| i.image).collect();
                let inlines = if one {
                    open.inlines.finish(open.range.start, &mut self.spare)
                } else {
                    Inlines::default()
                };
                return self.push_block(BlockKind::Image(images), open.range, inlines);
            }
            if let BlockKind::Heading(level) = open.kind {
                self.note_empty(&mut open.inlines, open.range.start + level as usize);
            }
            let inlines = open.inlines.finish(open.range.start, &mut self.spare);
            self.push_block(open.kind, open.range, inlines);
        }
    }

    /// If `inlines` are empty: text typed there would go after the marker
    /// ending at `at` (`#`, `-`) and its space.
    fn note_empty(&self, inlines: &mut InlinesBuf, at: usize) {
        if inlines.text.is_empty() {
            let space = self.src[at..].starts_with(' ');
            inlines.pieces.clear();
            inlines.note(Origin::Copied(at + usize::from(space)));
        }
    }

    /// Whether text goes to a table cell rather than the open block.
    fn in_cell(&self) -> bool {
        self.table.as_ref().is_some_and(|t| t.cell.is_some())
    }

    /// An inline tag or comment.
    fn inline_html(&mut self, s: &str, range: Range<usize>) {
        use crate::html::Inline;
        let html = crate::html::inline(s);
        if let Some(id) = html.id {
            self.targets.push((range.start, id));
        }
        if let Some(image) = crate::html::inline_image(s)
            && self.image_depth == 0
            && !self.in_cell()
        {
            return self.image_tag(image, range);
        }
        let raw = self.style_with(Style::CODE | Style::HTML);
        match html.kind {
            Inline::Comment => {}
            Inline::Raw => self.text(s, raw, range),
            Inline::Start(end) => {
                // After its text, which may start the block.
                self.text(s, raw, range);
                self.raw_open.push(end);
            }
            Inline::Open(tag) => {
                let at = self.inlines().map_or(0, |i| i.text.len());
                let shown = if tag == InlineTag::Target { "" } else { s };
                self.text(shown, raw, range);
                if let Some(inlines) = self.inlines() {
                    inlines.open_tag(tag, at);
                }
            }
            Inline::End(kind) => {
                // Ends the block here; the text after it starts another.
                let of_raw = self.raw_open.iter().rposition(|k| *k == kind);
                if let Some(i) = of_raw {
                    self.raw_open.truncate(i);
                }
                // Not in a link, a cell or an image's text: it can't be cut.
                let held = self.link.is_some() || self.in_cell() || self.image_depth > 0;
                if of_raw.is_some() || held {
                    return self.text(s, raw, range);
                }
                if let Some(open) = &mut self.open {
                    open.range.end = range.start.max(open.range.start);
                }
                self.flush();
                self.push_block(kind, range, Inlines::default());
            }
            Inline::Close(tag) => {
                // The open link's start and the images' texts stay put.
                let link = self.link.as_ref().and_then(|(start, _)| *start);
                let images = match self.in_cell() {
                    true => None,
                    false => self.images.last().map(|i| i.alt.end),
                };
                let fixed = link.max(images).unwrap_or(0);
                if !self.inlines().is_some_and(|i| i.close_tag(tag, fixed)) {
                    self.text(s, raw, range);
                }
            }
        }
    }

    /// An `<img>` in a text: as `![alt](src)`.
    fn image_tag(&mut self, image: Image, range: Range<usize>) {
        self.start_image(&image.src, &image.title, range.clone());
        let style = self.style();
        let alt = image.alt.clone();
        self.text_from(&alt, style, range.clone(), Origin::Replaced(range));
        self.end_image();
        if let Some(last) = self.images.last_mut() {
            last.tag = true;
            last.image.html = image.html;
        }
    }

    fn start_image(&mut self, src: &str, title: &str, range: Range<usize>) {
        self.image_depth += 1;
        if self.image_depth > 1 || self.in_cell() {
            return;
        }
        // Opens the block itself: an image with no alt text sends no text.
        self.start(BlockKind::Paragraph, range.clone());
        let open = self.open.as_mut().expect("just started");
        open.range.start = open.range.start.min(range.start);
        open.range.end = open.range.end.max(range.end);
        let at = open.inlines.text.len();
        self.images.push(ImageAt {
            alt: at..at,
            tag: false,
            image: Image {
                src: src.into(),
                alt: Box::default(),
                title: title.into(),
                link: self.link.as_ref().map(|(_, url)| url.as_str().into()),
                html: Default::default(),
            },
        });
    }

    fn end_image(&mut self) {
        self.image_depth = self.image_depth.saturating_sub(1);
        if self.image_depth > 0 || self.in_cell() {
            return;
        }
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let end = open.inlines.text.len();
        if let Some(last) = self.images.last_mut() {
            last.alt.end = end;
            last.image.alt = open.inlines.text[last.alt.clone()].into();
        }
    }

    /// Inline text goes to the open table cell, or else to the open block
    /// (opening a paragraph for tight list items, which have none).
    fn text(&mut self, s: &str, style: Style, range: Range<usize>) {
        let from = Origin::range(range.clone(), s.len());
        self.text_from(s, style, range, from);
    }

    /// The source of the first character of text `s`, if it is escaped: the
    /// parser's `range` starts after the backslash. `before`: where the text
    /// before ends (`\\*`: an escaped backslash, then a `*`).
    fn escape(&self, s: &str, range: &Range<usize>, before: usize) -> Option<Range<usize>> {
        let at = range.start.checked_sub(1).filter(|&at| at >= before)?;
        let escaped = s.len() == range.len()
            && s.starts_with(|c: char| c.is_ascii_punctuation())
            && self.src.as_bytes().get(at) == Some(&b'\\');
        escaped.then_some(at..range.start + 1)
    }

    /// Inline markup over `range`: the block goes up to its end, in a tight
    /// list item too, whose range is that of its texts.
    fn cover(&mut self, range: &Range<usize>) {
        if self.table.is_some() {
            return;
        }
        match &mut self.open {
            Some(open) => open.cover(range.clone()),
            None => {
                let around = self.around.get_or_insert(range.clone());
                around.end = around.end.max(range.end);
            }
        }
    }

    /// The same, when `range` holds more than the text's source.
    fn text_from(&mut self, s: &str, style: Style, range: Range<usize>, from: Origin) {
        let inlines = if let Some(cell) = self.table.as_mut().and_then(|t| t.cell.as_mut()) {
            cell
        } else {
            self.start(BlockKind::Paragraph, range.clone());
            let open = self.open.as_mut().expect("just started");
            open.cover(range.clone());
            if let Some(around) = self.around.take() {
                open.cover(around);
            }
            &mut open.inlines
        };
        if let Some((start @ None, _)) = self.link.as_mut() {
            *start = Some(inlines.text.len());
        }
        inlines.push(s, style, from);
    }

    /// Inline code: `s` is what `range` holds between its `ticks` backticks,
    /// without the outer spaces, line breaks as spaces, a quote's `>` and
    /// a table's `\|` undone.
    fn code(&mut self, s: &str, ticks: usize, range: Range<usize>) {
        let style = self.style_with(Style::CODE);
        let start = range.start + ticks;
        let end = range.end.saturating_sub(ticks).max(start);
        let inner = self.src.get(start..end).unwrap_or_default();
        match inner.len().checked_sub(s.len()) {
            Some(0) => return self.text_from(s, style, range, Origin::Copied(start)),
            Some(2) if inner[1..].starts_with(s) => {
                return self.text_from(s, style, range, Origin::Copied(start + 1));
            }
            _ => {}
        }
        // Each character is the next one like it.
        let mut left = inner.char_indices();
        for (i, c) in s.char_indices() {
            let like = |&(_, d): &(usize, char)| d == c || (c == ' ' && matches!(d, '\r' | '\n'));
            let from = match left.find(like) {
                Some((at, _)) => Origin::Copied(start + at),
                None => Origin::Replaced(start..end),
            };
            self.text_from(&s[i..i + c.len_utf8()], style, range.clone(), from);
        }
    }

    /// The inlines text currently goes to: the open table cell or block.
    fn inlines(&mut self) -> Option<&mut InlinesBuf> {
        match self.table.as_mut().and_then(|t| t.cell.as_mut()) {
            Some(cell) => Some(cell),
            None => self.open.as_mut().map(|o| &mut o.inlines),
        }
    }

    fn end_link(&mut self) {
        let Some((Some(start), url)) = self.link.take() else {
            return;
        };
        if let Some(inlines) = self.inlines() {
            let end = inlines.text.len();
            if start < end {
                inlines.links.push(Link {
                    range: start..end,
                    url: url.into(),
                    footnote: false,
                });
            }
        }
    }

    /// The source text of `range`.
    fn src(&self, range: &Range<usize>) -> &'a str {
        &self.src[range.clone()]
    }

    /// `range` without its line break(s) at the end.
    fn trim_end(&self, range: Range<usize>) -> Range<usize> {
        let len = self.src(&range).trim_end_matches(['\n', '\r']).len();
        range.start..range.start + len
    }

    fn mark(&mut self, range: Range<usize>, kind: MarkKind) {
        if range.start < range.end {
            self.marks.push(Mark { range, kind });
        }
    }

    /// `kind` over `range`, with its first and last `n` bytes as delimiters
    /// (`**bold**`, `` `code` ``).
    fn mark_delimited(&mut self, mut range: Range<usize>, kind: MarkKind, n: usize) {
        // At the end of a heading, pulldown-cmark takes a tab after it too.
        if n > 0 {
            range.end = range.start + self.src(&range).trim_end().len();
        }
        self.mark(range.clone(), kind);
        if n > 0 && range.len() >= 2 * n {
            self.mark(range.start..range.start + n, MarkKind::Delimiter);
            self.mark(range.end - n..range.end, MarkKind::Delimiter);
        }
    }

    /// The heading, then its `#`s or setext underline as delimiters.
    fn mark_heading(&mut self, range: Range<usize>, level: u8) {
        let range = self.trim_end(range);
        let s = self.src(&range);
        self.mark(range.clone(), MarkKind::Heading(level));
        let indent = s.len() - s.trim_start_matches(' ').len();
        let hashes = s[indent..].len() - s[indent..].trim_start_matches('#').len();
        if hashes > 0 {
            let start = range.start + indent;
            self.mark(start..start + hashes, MarkKind::Delimiter);
        } else if let Some(nl) = s.rfind('\n') {
            self.mark(range.start + nl + 1..range.end, MarkKind::Delimiter);
        }
    }

    /// The front matter, bytes `0..end`: one block holding the lines
    /// between its delimiters, colored as a code block.
    fn front_matter(&mut self, end: usize) {
        let block = self.trim_end(0..end);
        self.mark(block.clone(), MarkKind::CodeBlock);
        let s = self.src(&block);
        let toml = s.starts_with('+');
        let open = s.find('\n').unwrap_or(s.len());
        let close = s.rfind('\n').map_or(s.len(), |nl| nl + 1);
        self.mark(self.trim_end(0..open), MarkKind::Delimiter);
        self.mark(close..block.end, MarkKind::Delimiter);
        let content = (open + 1).min(close)..close;
        let text = self.src(&content).trim_end_matches(['\n', '\r']);
        let properties = crate::front_matter::properties(self.src(&(0..end)));
        self.start(BlockKind::FrontMatter { toml, properties }, 0..end);
        let from = Origin::Copied(content.start);
        self.text_from(text, Style::PLAIN, 0..end, from);
        self.flush();
    }

    /// A fenced code block's opening and closing fence lines as delimiters.
    fn mark_fences(&mut self, range: Range<usize>) {
        let s = self.src(&range);
        let first = s.find('\n').unwrap_or(s.len());
        self.mark(range.start..range.start + first, MarkKind::Delimiter);
        if let Some(nl) = s.rfind('\n') {
            let last = &s[nl + 1..];
            let fence = last.trim_start_matches([' ', '\t', '>']);
            if fence.starts_with("```") || fence.starts_with("~~~") {
                let start = range.start + nl + 1 + (last.len() - fence.len());
                self.mark(start..range.end, MarkKind::Delimiter);
            }
        }
    }

    /// `[text](url)`: the text as a link, `(url)` apart. Other links whole.
    fn mark_link(&mut self, range: Range<usize>, inline: bool) {
        let s = self.src(&range);
        if inline
            && s.ends_with(')')
            && let Some(i) = s.rfind("](")
        {
            self.mark(range.start..range.start + i + 1, MarkKind::Link);
            self.mark(range.start + i + 1..range.end, MarkKind::LinkUrl);
        } else {
            self.mark(range, MarkKind::Link);
        }
    }

    /// The `-` / `1.` that starts a list item.
    fn mark_list_marker(&mut self, range: &Range<usize>) {
        let s = self.src(range);
        // (After a tab, the item's range starts at the line break before.)
        let indent = s.len() - s.trim_start_matches([' ', '\t', '\r', '\n']).len();
        let rest = &s.as_bytes()[indent..];
        let len = match rest.first() {
            Some(b'-' | b'*' | b'+') => 1,
            _ => {
                let digits = rest.iter().take_while(|b| b.is_ascii_digit()).count();
                match rest.get(digits) {
                    Some(b'.' | b')') if digits > 0 => digits + 1,
                    _ => 0,
                }
            }
        };
        let start = range.start + indent;
        self.mark(start..start + len, MarkKind::ListMarker);
    }

    /// The `>` of a quote at nesting `depth`: the first one in its range,
    /// then on each next line the `depth`-th one of the leading `> > `.
    fn mark_quote(&mut self, range: &Range<usize>, depth: u8) {
        let mut line_start = range.start;
        for (n, line) in self.src(range).split_inclusive('\n').enumerate() {
            let depth = if n == 0 { 1 } else { depth };
            let mut seen = 0;
            for (i, b) in line.bytes().enumerate() {
                match b {
                    b' ' | b'\t' => {}
                    b'>' => {
                        seen += 1;
                        if seen == depth {
                            let at = line_start + i;
                            self.mark(at..at + 1, MarkKind::QuoteMarker);
                            break;
                        }
                    }
                    _ => break,
                }
            }
            line_start += line.len();
        }
    }

    /// The header row, the pipes, and the `|---|` row.
    fn mark_table(&mut self, range: Range<usize>) {
        let range = self.trim_end(range);
        let s = self.src(&range);
        let head = s.find('\n').unwrap_or(s.len());
        self.mark(range.start..range.start + head, MarkKind::TableHeader);
        let mut prev = 0;
        for (i, b) in s.bytes().enumerate() {
            if b == b'|' && prev != b'\\' {
                self.mark(range.start + i..range.start + i + 1, MarkKind::Delimiter);
            }
            prev = b;
        }
        if head < s.len() {
            let row = &s[head + 1..];
            let row_len = row.find('\n').unwrap_or(row.len());
            let start = range.start + head + 1;
            self.mark(start..start + row_len, MarkKind::Delimiter);
        }
    }

    fn event(&mut self, event: Event, range: Range<usize>) {
        match event {
            Event::Start(tag) => self.start_tag(tag, range),
            Event::End(tag) => self.end_tag(tag),
            Event::Text(s) => {
                let style = self.style();
                let end = std::mem::replace(&mut self.text_end, range.end);
                match self.escape(&s, &range, end) {
                    // `\*` is one character, with its backslash.
                    Some(escaped) => {
                        let from = Origin::Replaced(escaped.clone());
                        self.text_from(&s[..1], style, escaped.clone(), from);
                        if s.len() > 1 {
                            self.text(&s[1..], style, escaped.end..range.end);
                        }
                    }
                    None => self.text(&s, style, range),
                }
            }
            Event::Code(s) => {
                let ticks = self.src(&range).bytes().take_while(|&b| b == b'`').count();
                self.mark_delimited(range.clone(), MarkKind::Code, ticks);
                self.code(&s, ticks, range)
            }
            Event::InlineMath(s) | Event::DisplayMath(s) => self.text(&s, Style::CODE, range),
            Event::Html(s) => {
                self.start(BlockKind::Html, range.clone());
                self.text(&s, Style::PLAIN, range)
            }
            Event::InlineHtml(s) => {
                self.mark(range.clone(), MarkKind::Html);
                self.cover(&range);
                if crate::html::is_line_break(&s) {
                    return self.text("\n", Style::PLAIN, range);
                }
                self.inline_html(&s, range)
            }
            Event::FootnoteReference(label) => {
                self.mark(range.clone(), MarkKind::Link);
                let shown = crate::footnotes::display(&label);
                let style = self.style_with(Style::LINK);
                self.text_from(&shown, style, range.clone(), Origin::Replaced(range));
                if let Some(inlines) = self.inlines() {
                    let end = inlines.text.len();
                    inlines.links.push(Link {
                        range: end - shown.len()..end,
                        url: label.as_ref().into(),
                        footnote: true,
                    });
                }
            }
            Event::SoftBreak => {
                // Not first: only a hidden tag came before.
                if self.inlines().is_some_and(|i| !i.text.is_empty()) {
                    self.text(" ", self.style(), range)
                }
            }
            Event::HardBreak => self.text("\n", Style::PLAIN, range),
            Event::Rule => {
                let rule = self.trim_end(range.clone());
                self.mark(rule, MarkKind::Rule);
                self.flush();
                self.push_footnote_label();
                if let Some(marker) = self.marker.take() {
                    self.push_marker(marker, range.start);
                }
                self.push_block(BlockKind::Rule, range, Inlines::default());
            }
            Event::TaskListMarker(checked) => {
                let marker = self.trim_end(range.clone());
                self.mark(marker, MarkKind::TaskMarker);
                let task = ListMarker::Task(checked);
                if self.marker.is_some() {
                    self.marker = Some(task);
                } else if let Some(Open {
                    kind: kind @ BlockKind::ListItem(_),
                    ..
                }) = self.open.as_mut()
                {
                    *kind = BlockKind::ListItem(task);
                }
            }
        }
    }

    /// The quote at `range` is an alert: its `[!NOTE]` line as a block.
    fn start_alert(&mut self, kind: BlockQuoteKind, range: Range<usize>) {
        let kind = match kind {
            BlockQuoteKind::Note => AlertKind::Note,
            BlockQuoteKind::Tip => AlertKind::Tip,
            BlockQuoteKind::Important => AlertKind::Important,
            BlockQuoteKind::Warning => AlertKind::Warning,
            BlockQuoteKind::Caution => AlertKind::Caution,
        };
        self.alerts.push((kind, self.quote));
        let src = self.src(&range);
        let start = src.find('[').unwrap_or(0);
        let end = src[start..].find('\n').map_or(src.len(), |i| start + i + 1);
        let title = range.start + start..range.start + end;
        let written = self.src(&title).trim_end().len();
        self.mark(title.start..title.start + written, MarkKind::Alert);
        self.push_block(BlockKind::Alert(kind), title, Inlines::default());
    }

    fn start_tag(&mut self, tag: Tag, range: Range<usize>) {
        match tag {
            Tag::Paragraph => self.start(BlockKind::Paragraph, range),
            Tag::Heading { level, .. } => {
                self.mark_heading(range.clone(), level as u8);
                self.flush();
                self.start(BlockKind::Heading(level as u8), range)
            }
            Tag::CodeBlock(kind) => {
                let block = self.trim_end(range.clone());
                self.mark(block.clone(), MarkKind::CodeBlock);
                if matches!(kind, CodeBlockKind::Fenced(_)) {
                    self.mark_fences(block);
                }
                self.flush();
                let (lang, fenced) = match kind {
                    CodeBlockKind::Fenced(info) => {
                        (info.split_whitespace().next().map(Box::from), true)
                    }
                    CodeBlockKind::Indented => (None, false),
                };
                self.start(BlockKind::CodeBlock { lang, fenced }, range)
            }
            Tag::HtmlBlock => {
                let block = self.trim_end(range.clone());
                self.mark(block, MarkKind::Html);
                self.flush();
                self.start(BlockKind::Html, range)
            }
            Tag::BlockQuote(kind) => {
                self.flush();
                self.push_footnote_label();
                if let Some(marker) = self.marker.take_if(|_| kind.is_some()) {
                    self.push_marker(marker, range.start);
                }
                self.quote = self.quote.saturating_add(1);
                self.mark_quote(&range, self.quote);
                if let Some(kind) = kind {
                    self.start_alert(kind, range);
                }
            }
            Tag::List(first) => {
                self.flush();
                if self.lists.is_empty() && self.quote == 0 {
                    let len = self.src(&range).trim_end().len();
                    self.list_ranges.push(range.start..range.start + len);
                }
                // Before the items, and at the footnote's own depth.
                self.push_footnote_label();
                self.lists.push(first);
            }
            Tag::Item => {
                self.mark_list_marker(&range);
                self.flush();
                let marker = match self.lists.last_mut() {
                    Some(Some(n)) => {
                        *n += 1;
                        ListMarker::Number(*n - 1)
                    }
                    _ => ListMarker::Bullet,
                };
                self.marker = Some(marker);
                self.marker_range = range;
            }
            Tag::Table(aligns) => {
                self.mark_table(range.clone());
                self.flush();
                self.push_footnote_label();
                if let Some(marker) = self.marker.take() {
                    self.push_marker(marker, range.start);
                }
                let aligns = aligns
                    .into_iter()
                    .map(|a| match a {
                        Alignment::None => Align::None,
                        Alignment::Left => Align::Left,
                        Alignment::Center => Align::Center,
                        Alignment::Right => Align::Right,
                    })
                    .collect();
                self.table = Some(TableBuilder {
                    table: Table {
                        aligns,
                        rows: Vec::new(),
                    },
                    range,
                    cell: None,
                    cell_at: 0,
                });
            }
            Tag::TableHead | Tag::TableRow => {
                if let Some(t) = self.table.as_mut() {
                    t.table.rows.push(Vec::new());
                }
            }
            Tag::TableCell => {
                // After the space that follows the pipe.
                let space = self.src(&range).starts_with(' ');
                if let Some(t) = self.table.as_mut() {
                    t.cell_at = range.start + usize::from(space);
                    t.cell = Some(InlinesBuf::reusing(&mut self.spare));
                }
            }
            Tag::Emphasis => {
                self.cover(&range);
                self.mark_delimited(range, MarkKind::Emphasis, 1);
                self.styles.push(Style::ITALIC)
            }
            Tag::Strong => {
                self.cover(&range);
                self.mark_delimited(range, MarkKind::Strong, 2);
                self.styles.push(Style::BOLD)
            }
            Tag::Strikethrough => {
                self.cover(&range);
                let tildes = self.src(&range).bytes().take_while(|&b| b == b'~').count();
                self.mark_delimited(range, MarkKind::Strike, tildes);
                self.styles.push(Style::STRIKE)
            }
            Tag::Link {
                link_type,
                dest_url,
                ..
            } => {
                // `[^1](u)`, `[^1][x]`: a link only without a definition.
                self.footnote_unsure |= self.src(&range).starts_with("[^");
                self.cover(&range);
                self.mark_link(range, link_type == LinkType::Inline);
                self.styles.push(Style::LINK);
                let url = match link_type {
                    LinkType::Email => format!("mailto:{dest_url}"),
                    _ => dest_url.to_string(),
                };
                self.link = Some((None, url));
            }
            Tag::Image {
                link_type,
                dest_url,
                title,
                ..
            } => {
                self.mark_link(range.clone(), link_type == LinkType::Inline);
                self.styles.push(Style::LINK);
                self.start_image(&dest_url, &title, range);
            }
            Tag::Superscript | Tag::Subscript => self.styles.push(Style::PLAIN),
            Tag::FootnoteDefinition(label) => {
                self.flush();
                // `[^label]:`
                let src = self.src(&range);
                if let Some(end) = src.find("]:") {
                    self.mark(range.start..range.start + end + 2, MarkKind::Link);
                }
                // `- [^1]: note`: the item's marker comes first.
                if let Some(marker) = self.marker.take() {
                    self.push_marker(marker, range.start);
                }
                self.footnote = Some((label.as_ref().into(), range.start));
                self.footnotes = self.footnotes.saturating_add(1);
            }
            Tag::DefinitionList
            | Tag::DefinitionListTitle
            | Tag::DefinitionListDefinition
            | Tag::MetadataBlock(_) => self.flush(),
        }
    }

    fn end_tag(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph
            | TagEnd::Heading(_)
            | TagEnd::CodeBlock
            | TagEnd::HtmlBlock
            | TagEnd::DefinitionListTitle
            | TagEnd::DefinitionListDefinition
            | TagEnd::MetadataBlock(_) => self.flush(),
            TagEnd::FootnoteDefinition => {
                self.flush();
                // Empty definition: still show its label.
                self.push_footnote_label();
                self.footnotes = self.footnotes.saturating_sub(1);
            }
            TagEnd::BlockQuote(_) => {
                self.flush();
                self.alerts.pop_if(|(_, quote)| *quote == self.quote);
                self.quote = self.quote.saturating_sub(1);
            }
            TagEnd::List(_) => {
                self.flush();
                self.lists.pop();
            }
            TagEnd::Item => {
                self.flush();
                if let Some(marker) = self.marker.take() {
                    // Empty item: still show its marker.
                    let range = self.marker_range.clone();
                    let written = self.trim_end(range.clone());
                    let mut inlines = InlinesBuf::reusing(&mut self.spare);
                    self.note_empty(&mut inlines, written.end);
                    let inlines = inlines.finish(range.start, &mut self.spare);
                    self.push_block(BlockKind::ListItem(marker), range, inlines);
                }
            }
            TagEnd::Table => {
                if let Some(t) = self.table.take() {
                    self.push_block(
                        BlockKind::Table(Box::new(t.table)),
                        t.range,
                        Inlines::default(),
                    );
                }
            }
            TagEnd::TableCell => {
                if let Some(t) = self.table.as_mut()
                    && let Some(mut cell) = t.cell.take()
                    && let Some(row) = t.table.rows.last_mut()
                {
                    if cell.text.is_empty() {
                        cell.pieces.clear();
                        cell.note(Origin::Copied(t.cell_at));
                    }
                    row.push(cell.finish(t.range.start, &mut self.spare));
                }
            }
            TagEnd::Link => {
                self.styles.pop();
                self.end_link();
            }
            TagEnd::Image => {
                self.styles.pop();
                self.end_image();
            }
            TagEnd::Emphasis
            | TagEnd::Strong
            | TagEnd::Strikethrough
            | TagEnd::Superscript
            | TagEnd::Subscript => {
                self.styles.pop();
            }
            TagEnd::TableHead | TagEnd::TableRow | TagEnd::DefinitionList => {}
        }
    }
}

/// Whether `src` starts with `[^label]` or `![^label]`, no space in the label.
fn is_split_label(src: &str) -> bool {
    src.strip_prefix('!')
        .unwrap_or(src)
        .strip_prefix("[^")
        .and_then(|rest| {
            let end = rest.find(|c: char| c == ']' || c == '[' || c.is_whitespace())?;
            Some(end > 0 && rest[end..].starts_with(']'))
        })
        .unwrap_or(false)
}

/// Whether a paragraph's `text` is only `images`' alt texts and white space.
fn only_images(text: &str, images: &[ImageAt]) -> bool {
    if images.is_empty() {
        return false;
    }
    let mut at = 0;
    for image in images {
        if !text[at..image.alt.start].trim().is_empty() {
            return false;
        }
        at = image.alt.end;
    }
    text[at..].trim().is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::html::is_line_break;

    fn kinds(text: &str) -> Vec<(BlockKind, u8, u8, String)> {
        parse(text)
            .blocks()
            .map(|b| (b.kind.clone(), b.depth, b.quote, b.inlines.text.to_string()))
            .collect()
    }

    #[test]
    fn headings_and_paragraphs() {
        let doc = parse("# Title\n\nSome *em* and **bold**.\n");
        let blocks: Vec<_> = doc.blocks().collect();
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].kind, BlockKind::Heading(1));
        assert_eq!(&*blocks[0].inlines.text, "Title");
        assert_eq!(blocks[0].range, 0..8);
        let p = &blocks[1];
        assert_eq!(&*p.inlines.text, "Some em and bold.");
        assert_eq!(p.inlines.spans.len(), 2);
        assert_eq!(p.inlines.spans[0].range, 5..7);
        assert_eq!(p.inlines.spans[0].style, Style::ITALIC);
        assert_eq!(p.inlines.spans[1].style, Style::BOLD);
        assert_eq!(
            &"# Title\n\nSome *em* and **bold**.\n"[p.range.clone()],
            "Some *em* and **bold**.\n"
        );
    }

    #[cfg(feature = "gfm")]
    #[test]
    fn alerts() {
        type Row = (String, u8, Option<(AlertKind, u8)>);
        let of = |text: &str| -> Vec<Row> {
            let blocks = parse(text);
            let blocks = blocks.blocks();
            blocks
                .map(|b| (text[b.range.clone()].trim_end().into(), b.quote, b.alert))
                .collect()
        };
        let note = Some((AlertKind::Note, 1));
        assert_eq!(
            of("> [!note]  \n> a\n>\n> > b\n\nc\n"),
            [
                ("[!note]".into(), 1, note),
                ("a".into(), 1, note),
                ("b".into(), 2, note),
                ("c".into(), 0, None),
            ]
        );
        let tip = Some((AlertKind::Tip, 2));
        assert_eq!(
            of("> a\n>\n> > [!TIP]\n> > b\n>\n> c"),
            [
                ("a".into(), 1, None),
                ("[!TIP]".into(), 2, tip),
                ("b".into(), 2, tip),
                ("c".into(), 1, None),
            ]
        );
        assert_eq!(of("> [!CAUTION]").len(), 1);
        // In an item: after its marker.
        let kinds: Vec<_> = kinds("- > [!NOTE]\n  > a\n").into_iter().collect();
        assert_eq!(kinds[0].0, BlockKind::ListItem(ListMarker::Bullet));
        assert_eq!(kinds[1].0, BlockKind::Alert(AlertKind::Note));
        assert_eq!(kinds[2].0, BlockKind::Paragraph);
        // Plain quotes, as on GitHub.
        for text in ["> [!NOTE] a\n", "> [!OTHER]\n> a\n", "> a\n> [!NOTE]\n"] {
            assert!(of(text).iter().all(|b| b.2.is_none()), "{text}");
        }
    }

    #[test]
    fn br_is_a_line_break_and_titles_drop_tags() {
        let doc = parse("## 001 <br/>ONE: <span class=\"x\">The</span> Boy<BR >x <br />\n");
        let heading = doc.blocks().next().unwrap();
        assert_eq!(
            &*heading.inlines.text,
            "001 \nONE: <span class=\"x\">The</span> Boy\nx \n"
        );
        assert_eq!(heading.inlines.plain(), "001 ONE: The Boy x");
        assert!(!is_line_break("<brx>"));
        assert!(!is_line_break("<b>"));
    }

    #[test]
    fn links_keep_their_url() {
        let text = "- See [the *docs*](a.md#x) and <me@x.org>.\n\n| [t](#y) |\n|---|\n\n[r]: https://r.io\n\n[ref][r]\n";
        let doc = parse(text);
        let blocks: Vec<_> = doc.blocks().collect();
        let links = |ix: usize| -> Vec<(String, String)> {
            let inlines = blocks[ix].block.texts().next().unwrap();
            inlines
                .links
                .iter()
                .map(|l| (inlines.text[l.range.clone()].to_string(), l.url.to_string()))
                .collect()
        };
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(
            links(0),
            vec![
                pair("the docs", "a.md#x"),
                pair("me@x.org", "mailto:me@x.org")
            ]
        );
        assert_eq!(links(1), vec![pair("t", "#y")]);
        assert_eq!(links(3), vec![pair("ref", "https://r.io")]);
    }

    /// Each in what it is written in, but not first in a list item.
    #[test]
    fn definitions_have_a_block() {
        let blocks = |text: &str| -> Vec<String> {
            let doc = parse(text);
            let all = doc.blocks().map(|b| match b.kind {
                BlockKind::Definition => {
                    assert!(b.is_blank() && b.is_unseen());
                    format!("{} d{} q{}", &text[b.range.clone()], b.depth, b.quote)
                }
                _ => b.inlines.text.to_string(),
            });
            all.collect()
        };
        assert_eq!(blocks("[a]: u\n[b]: v"), ["[a]: u d0 q0", "[b]: v d0 q0"]);
        assert_eq!(blocks("a\n\n[x]: u\n\nb\n"), ["a", "[x]: u d0 q0", "b"]);
        assert_eq!(blocks("- a\n\n[x]: u\n"), ["a", "[x]: u d0 q0"]);
        assert_eq!(
            blocks("- a\n\n  [x]: u\n\n  b\n"),
            ["a", "[x]: u d1 q0", "b"]
        );
        assert_eq!(blocks("> a\n>\n> [x]: u\n"), ["a", "[x]: u d0 q1"]);
        assert_eq!(blocks("> a\n\n[x]: u\n"), ["a", "[x]: u d0 q0"]);
        assert_eq!(blocks("- [x]: u\n- b\n"), ["", "b"]);
        assert_eq!(
            blocks("---\na: b\n---\n\n[x]: u\n\nb\n"),
            ["a: b", "[x]: u d0 q0", "b"]
        );
    }

    /// The images of block `ix`: (src, alt, title, link).
    fn images(text: &str, ix: usize) -> Vec<(String, String, String, Option<String>)> {
        let doc = parse(text);
        let block = doc.blocks().nth(ix).unwrap();
        let BlockKind::Image(images) = &block.kind else {
            panic!("not an image block: {:?}", block.kind);
        };
        images
            .iter()
            .map(|i| {
                let s = |s: &str| s.to_string();
                (s(&i.src), s(&i.alt), s(&i.title), i.link.as_deref().map(s))
            })
            .collect()
    }

    #[test]
    fn image_alone_is_an_image_block_with_its_alt_as_caption() {
        let text = "![A *cat*](<my cat.png> \"Title\")\n";
        let s = |s: &str| s.to_string();
        assert_eq!(
            images(text, 0),
            vec![(s("my cat.png"), s("A cat"), s("Title"), None)]
        );
        let doc = parse(text);
        let block = doc.blocks().next().unwrap();
        assert_eq!(&*block.inlines.text, "A cat");
        assert_eq!(
            block.inlines.spans[1].style,
            Style::nested([Style::LINK, Style::ITALIC])
        );
        assert_eq!(block.range, 0..text.len());
        // No alt text: still an image (it sends no text event).
        assert_eq!(
            images("![](a.png)\n", 0),
            vec![(s("a.png"), s(""), s(""), None)]
        );
    }

    #[cfg(feature = "html")]
    #[test]
    fn image_tags() {
        use crate::model::{HtmlImage, Length};
        let one = |text: &str| {
            let doc = parse(text);
            let block = doc.block(0).unwrap().block.clone();
            assert!(block.is_textless(), "no caption: {text}");
            match block.kind {
                BlockKind::Image(images) => images.to_vec(),
                kind => panic!("{kind:?}: {text}"),
            }
        };
        let logo = one(
            "<p align=\"center\">\n  <a href=\"u?a&amp;b\">\n  <img src='a b.png' alt=\"A &lt;b\" width=\"200\"></a>\n</p>\n",
        );
        assert_eq!((&*logo[0].src, &*logo[0].alt), ("a b.png", "A <b"));
        assert_eq!(logo[0].link.as_deref(), Some("u?a&b"));
        let html = HtmlImage {
            width: Some(Length::Px(200)),
            height: None,
            centered: true,
            block: true,
        };
        assert_eq!(logo[0].html, html);
        let row = one(
            "<img src=\"a.png\" width=\"50%\" height=\"8px\"/>&nbsp;<!-- c -->\n<IMG SRC=b.png width=0>\n",
        );
        assert_eq!(row.len(), 2);
        assert_eq!(row[0].html.width, Some(Length::Percent(50)));
        assert_eq!((row[0].html.height, row[1].html.width), (Some(8), None));
        assert!(!row[0].html.centered);
        // A paragraph: another tag after it on its line.
        let row = one("<img src=\"a.png\" alt=\"x\"> ![y](b.png)\n");
        assert_eq!((&*row[0].alt, &*row[1].alt), ("x", "y"));
        assert!(!row[0].html.block);
        assert_eq!(
            one("[<img src=\"a.png\">](u)\n")[0].link.as_deref(),
            Some("u")
        );

        // In a sentence: as the others, its alt text.
        let text = |text: &str| parse(text).block(0).unwrap().inlines.text.to_string();
        assert_eq!(text("a <img src=\"i.png\" alt=\"icon\"> b\n"), "a icon b");
        // With text, without `src`, or as text: as written.
        for html in [
            "<p><img src=\"a.png\"> hello</p>\n",
            "<p><img alt=\"a.png\"></p>\n",
            "<pre>\n<img src=\"a.png\">\n</pre>\n",
            "<p align=\"center\"></p>\n",
        ] {
            assert_eq!(parse(html).block(0).unwrap().kind, BlockKind::Html);
        }
        // In a section to fold.
        let doc = parse("<details>\n<summary>S</summary>\n<img src=\"a.png\">\n</details>\n");
        let kinds: Vec<_> = doc.blocks().map(|b| b.kind.clone()).collect();
        assert!(matches!(&kinds[1], BlockKind::Image(i) if &*i[0].src == "a.png"));
        let range = doc.block(1).unwrap().range;
        assert_eq!(range, 31..48, "its own part of the source");
    }

    #[test]
    fn row_of_images_has_no_caption() {
        let text = "[![ci](https://ci.io/b.svg)](https://ci.io)\n![v][logo]\n\n[logo]: v.svg\n";
        let s = |s: &str| s.to_string();
        assert_eq!(
            images(text, 0),
            vec![
                (
                    s("https://ci.io/b.svg"),
                    s("ci"),
                    s(""),
                    Some(s("https://ci.io"))
                ),
                (s("v.svg"), s("v"), s(""), None),
            ]
        );
        assert_eq!(&*parse(text).blocks().next().unwrap().inlines.text, "");
    }

    #[test]
    fn images_in_text_headings_items_and_cells_stay_text() {
        let got = kinds(
            "See ![x](x.png) here\n\n# ![h](h.png)\n\n- ![i](i.png)\n\n| ![c](c.png) |\n|---|\n",
        );
        assert_eq!(got[0], (BlockKind::Paragraph, 0, 0, "See x here".into()));
        assert_eq!(got[1], (BlockKind::Heading(1), 0, 0, "h".into()));
        assert_eq!(got[2].0, BlockKind::ListItem(ListMarker::Bullet));
        assert_eq!(got[2].3, "i");
        assert!(matches!(got[3].0, BlockKind::Table(_)));
        // In a quote, and as an item's second paragraph: image blocks.
        let got = kinds("> ![q](q.png)\n\n- a\n\n  ![p](p.png)\n");
        assert!(matches!(got[0].0, BlockKind::Image(_)));
        assert_eq!((got[0].1, got[0].2), (0, 1));
        assert!(matches!(got[2].0, BlockKind::Image(_)));
        assert_eq!(got[2].1, 1);
    }

    #[test]
    fn image_in_alt_text_is_part_of_the_outer_one() {
        let s = |s: &str| s.to_string();
        assert_eq!(
            images("![a ![b](b.png) c](x.png)\n", 0),
            vec![(s("x.png"), s("a b c"), s(""), None)]
        );
    }

    #[test]
    fn nested_styles_make_separate_spans() {
        let doc = parse("***a*** `c`");
        let b = doc.block(0).unwrap();
        assert_eq!(&*b.inlines.text, "a c");
        assert_eq!(b.inlines.spans[0].style, Style::BOLD | Style::ITALIC);
        assert_eq!(b.inlines.spans[1].style, Style::CODE);
    }

    #[test]
    fn tight_and_nested_lists_are_flat() {
        let got = kinds("- a\n  - b\n- [x] c\n\n1. one\n2. two\n");
        use BlockKind::ListItem as L;
        use ListMarker::*;
        assert_eq!(
            got,
            vec![
                (L(Bullet), 1, 0, "a".into()),
                (L(Bullet), 2, 0, "b".into()),
                (L(Task(true)), 1, 0, "c".into()),
                (L(Number(1)), 1, 0, "one".into()),
                (L(Number(2)), 1, 0, "two".into()),
            ]
        );
    }

    #[test]
    fn loose_item_second_paragraph_is_indented() {
        let got = kinds("- [ ] a\n\n  more\n");
        assert_eq!(
            got[0],
            (
                BlockKind::ListItem(ListMarker::Task(false)),
                1,
                0,
                "a".into()
            )
        );
        assert_eq!(got[1], (BlockKind::Paragraph, 1, 0, "more".into()));
    }

    #[test]
    fn empty_item_keeps_marker() {
        let got = kinds("-\n- b\n");
        assert_eq!(got[0].0, BlockKind::ListItem(ListMarker::Bullet));
        assert_eq!(got[0].3, "");
        assert_eq!(got[1].3, "b");
    }

    #[test]
    fn code_quote_rule() {
        let got = kinds("```rust\nfn x() {}\n```\n\n> quoted\n\n---\n");
        assert_eq!(
            got[0],
            (
                BlockKind::CodeBlock {
                    lang: Some("rust".into()),
                    fenced: true,
                },
                0,
                0,
                "fn x() {}".into()
            )
        );
        assert_eq!(got[1], (BlockKind::Paragraph, 0, 1, "quoted".into()));
        assert_eq!(got[2].0, BlockKind::Rule);
    }

    #[cfg(feature = "gfm")]
    #[test]
    fn table() {
        let doc = parse("| a | **b** |\n|:--|--:|\n| 1 | 2 |\n");
        let blocks: Vec<_> = doc.blocks().collect();
        let BlockKind::Table(t) = &blocks[0].kind else {
            panic!("not a table: {:?}", blocks[0].kind)
        };
        assert_eq!(t.aligns, vec![Align::Left, Align::Right]);
        assert_eq!(t.rows.len(), 2);
        assert_eq!(&*t.rows[0][1].text, "b");
        assert_eq!(t.rows[0][1].spans[0].style, Style::BOLD);
        assert_eq!(&*t.rows[1][0].text, "1");
    }

    #[test]
    fn footnote_references_are_links_shown_as_superscript() {
        let doc = parse("A[^1], b[^Note] and c[^2].\n\n[^1]: one\n");
        let block = doc.block(0).unwrap();
        assert_eq!(&*block.inlines.text, "A¹, b[Note] and c².");
        let links: Vec<_> = block
            .inlines
            .links
            .iter()
            .map(|l| (&block.inlines.text[l.range.clone()], &*l.url, l.footnote))
            .collect();
        // `[^Note]` and `[^2]` have no definition: still references.
        assert_eq!(
            links,
            [("¹", "1", true), ("[Note]", "Note", true), ("²", "2", true)]
        );
        // Not a reference: spaces, empty, not `^`.
        let text = &*parse("[^a b] [^] [x]\n")
            .block(0)
            .unwrap()
            .inlines
            .text
            .clone();
        assert_eq!(text, "[^a b] [^] [x]");
    }

    /// pulldown-cmark starts such an item at the line break before it.
    #[test]
    fn a_list_marker_after_a_tab_is_marked() {
        let text = "- a\n\t- b\n\t10. c\n";
        let marks: Vec<_> = parse(text)
            .marks_in(0..text.len())
            .filter(|m| m.kind == MarkKind::ListMarker)
            .map(|m| text[m.range].to_string())
            .collect();
        assert_eq!(marks, ["-", "-", "10."]);
    }

    #[test]
    fn footnote_definitions_are_blocks_with_their_content_nested() {
        let text = "Text[^1].\n\n[^1]: one *two*\n\n    more\n\n    - item\n\n[^e]:\n\n[^c]: ```\n    code\n    ```\n\nafter\n";
        let got: Vec<_> = kinds(text)
            .into_iter()
            .map(|(k, d, _, s)| (k, d, s))
            .collect();
        let footnote = |l: &str| BlockKind::Footnote(l.into());
        assert_eq!(got[1], (footnote("1"), 1, "one two".into()));
        assert_eq!(got[2], (BlockKind::Paragraph, 1, "more".into()));
        assert!(matches!(got[3], (BlockKind::ListItem(_), 2, _)));
        assert_eq!(got[4], (footnote("e"), 1, "".into()));
        // A definition starting with code: an empty label row, then the code.
        assert_eq!(got[5], (footnote("c"), 1, "".into()));
        assert!(matches!(got[6], (BlockKind::CodeBlock { .. }, 1, _)));
        assert_eq!(got[7], (BlockKind::Paragraph, 0, "after".into()));
        let marked: Vec<_> = marks(text)
            .into_iter()
            .filter(|(k, _)| *k == MarkKind::Link)
            .map(|(_, s)| s)
            .collect();
        assert_eq!(marked, ["[^1]", "[^1]:", "[^e]:", "[^c]:"]);
    }

    #[test]
    fn footnotes_and_lists_nested_first_keep_block_order() {
        let got = |t: &str| -> Vec<(BlockKind, u8, String)> {
            let blocks = kinds(t).into_iter();
            blocks.map(|(k, d, _, s)| (k, d, s)).collect()
        };
        let note = |d: u8, s: &str| (BlockKind::Footnote("1".into()), d, s.to_string());
        let item = |d: u8, s: &str| (BlockKind::ListItem(ListMarker::Bullet), d, s.to_string());
        assert_eq!(got("[^1]: - item\n"), [note(1, ""), item(2, "item")]);
        assert_eq!(got("- [^1]:\n"), [item(1, ""), note(2, "")]);
        assert_eq!(got("- [^1]: text\n"), [item(1, ""), note(2, "text")]);
        let table = got("[^1]: | a |\n    |---|\n");
        assert_eq!(table[0], note(1, ""));
        assert!(matches!(table[1].0, BlockKind::Table(_)));
        let rule = got("[^1]: ---\n");
        assert_eq!(rule, [note(1, ""), (BlockKind::Rule, 1, "".into())]);
        let quote = got("[^1]: > a\n");
        assert_eq!(quote, [note(1, ""), (BlockKind::Paragraph, 1, "a".into())]);
        // Wherever a chunk is cut (every 32 blocks), its blocks are in order.
        for nested in [
            "- [^1]:",
            "|\n[^1]:-",
            "[^1]: | a |\n    |---|",
            "[^1]: ---",
        ] {
            for before in 28..36 {
                for after in 26..34 {
                    let text = "p\n\n".repeat(before) + nested + "\n\n" + &"q\n\n".repeat(after);
                    let parsed = parse(&text);
                    let starts: Vec<_> = parsed.blocks().map(|b| b.range.start).collect();
                    assert!(starts.is_sorted(), "{before} {nested:?} {after}");
                }
            }
        }
    }

    /// The marks of `text` as `(kind, marked text)`.
    fn marks(text: &str) -> Vec<(MarkKind, &str)> {
        parse(text)
            .all_marks()
            .map(|m| (m.kind, &text[m.range]))
            .collect()
    }

    #[test]
    fn marks_inline_syntax() {
        use MarkKind::*;
        assert_eq!(
            marks("# Ti *t*\n"),
            vec![
                (Heading(1), "# Ti *t*"),
                (Delimiter, "#"),
                (Emphasis, "*t*"),
                (Delimiter, "*"),
                (Delimiter, "*"),
            ]
        );
        assert_eq!(
            marks("a **b** `c` <span>d</span> [e](f \"g\") <h@i.j>\n"),
            vec![
                (Strong, "**b**"),
                (Delimiter, "**"),
                (Delimiter, "**"),
                (Code, "`c`"),
                (Delimiter, "`"),
                (Delimiter, "`"),
                (Html, "<span>"),
                (Html, "</span>"),
                (Link, "[e]"),
                (LinkUrl, "(f \"g\")"),
                (Link, "<h@i.j>"),
            ]
        );
        assert_eq!(
            marks("Set\n===\n\n[r]: https://x\n"),
            vec![
                (Heading(1), "Set\n==="),
                (Delimiter, "==="),
                (LinkUrl, "[r]: https://x")
            ]
        );
    }

    #[test]
    fn front_matter_at_the_start_only() {
        use BlockKind::*;
        let blocks = kinds("---\ntitle: A\n---\n# H\n");
        assert!(matches!(blocks[0].0, FrontMatter { toml: false, .. }));
        assert_eq!(blocks[0].3, "title: A");
        assert_eq!(blocks[1].0, Heading(1));
        assert_eq!(blocks.len(), 2);
        // Elsewhere, `---` / text / `---` is a rule and a setext heading.
        let blocks = kinds("x\n\n---\ntitle: A\n---\n");
        assert_eq!(blocks[1].0, Rule);
        assert_eq!(blocks[2].0, Heading(2));
        // Unclosed: markdown.
        assert_eq!(kinds("---\ntitle: A\n")[0].0, Rule);
        use MarkKind::{CodeBlock, Delimiter};
        assert_eq!(
            marks("+++\na = 1\n+++\n"),
            vec![
                (CodeBlock, "+++\na = 1\n+++"),
                (Delimiter, "+++"),
                (Delimiter, "+++")
            ]
        );
    }

    #[test]
    fn marks_block_syntax() {
        use MarkKind::*;
        assert_eq!(
            marks("- [x] a\n  1. b\n\n> q\n> > r\n\n---\n\n<div>\n\n```rs\nx\n```\n"),
            vec![
                (ListMarker, "-"),
                (TaskMarker, "[x]"),
                (ListMarker, "1."),
                (QuoteMarker, ">"),
                (QuoteMarker, ">"),
                (QuoteMarker, ">"),
                (Rule, "---"),
                (Html, "<div>"),
                (CodeBlock, "```rs\nx\n```"),
                (Delimiter, "```rs"),
                (Delimiter, "```"),
            ]
        );
    }

    #[cfg(feature = "gfm")]
    #[test]
    fn marks_gfm_syntax() {
        use MarkKind::*;
        assert_eq!(
            marks("| a | b |\n|---|---|\n| ~~c~~ | d |\n"),
            vec![
                (TableHeader, "| a | b |"),
                (Delimiter, "|"),
                (Delimiter, "|"),
                (Delimiter, "|"),
                (Delimiter, "|"),
                (Delimiter, "|---|---|"),
                (Delimiter, "|"),
                (Delimiter, "|"),
                (Delimiter, "|"),
                (Strike, "~~c~~"),
                (Delimiter, "~~"),
                (Delimiter, "~~"),
                (Delimiter, "|"),
                (Delimiter, "|"),
            ]
        );
    }

    #[test]
    fn marks_in_finds_what_overlaps() {
        let text = "# H\n\n- *a*\n- **b**\n\n```\ncode\n\nmore\n```\n\n> q **r**\n> > s\n\n| t | `u` |\n|---|---|\n\npara [l](u)\n";
        let parsed = parse(text);
        for start in 0..=text.len() {
            for end in start..=text.len() {
                let got: Vec<_> = parsed.marks_in(start..end).collect();
                let want: Vec<_> = parsed
                    .all_marks()
                    .filter(|m| m.range.start < end && m.range.end > start)
                    .collect();
                assert_eq!(got, want, "{start}..{end}");
            }
        }
    }

    #[test]
    fn item_starting_with_a_rule_or_table_keeps_block_order() {
        for text in ["1. ---\n", "- | a |\n  |---|\n"] {
            let doc = parse(text);
            let blocks: Vec<_> = doc.blocks().collect();
            assert!(matches!(blocks[0].kind, BlockKind::ListItem(_)), "{text:?}");
            assert_eq!(
                blocks[0].range,
                blocks[1].range.start..blocks[1].range.start
            );
        }
    }

    #[test]
    fn soft_break_is_space_hard_break_is_newline() {
        assert_eq!(&*parse("a\nb").block(0).unwrap().inlines.text, "a b");
        assert_eq!(&*parse("a  \nb").block(0).unwrap().inlines.text, "a\nb");
    }
}
