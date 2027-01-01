//! The block model the view draws: a **flat** list of
//! blocks, each with its source byte range. Flat on purpose: the view is a
//! virtualized list, so a 10 000-item list must be 10 000 rows, not one.
//! Nesting is kept as numbers (`depth`, `quote`) on each block.

use std::{
    ops::Range,
    sync::{Arc, LazyLock},
};

use crate::source_map::{Origin, Piece};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub kind: BlockKind,
    /// Bytes of the source text this block comes from, relative to its
    /// chunk or parse window (outside the parser: `BlockRef::range`).
    pub(crate) range: Range<u32>,
    /// List (and footnote definition) nesting: 0 outside, 1 inside a
    /// top-level list item or a footnote definition, ...
    pub depth: u8,
    /// Block quote nesting: 0 outside quotes.
    pub quote: u8,
    /// The innermost alert it is in, and the nesting of that quote (1: the
    /// outermost one).
    pub alert: Option<(AlertKind, u8)>,
    /// Text to show with inline styles. Code blocks keep their raw text;
    /// tables keep theirs in `BlockKind::Table`.
    pub inlines: Inlines,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlockKind {
    /// Level 1 to 6.
    Heading(u8),
    Paragraph,
    /// The first paragraph of a list item, drawn after its marker.
    /// Following paragraphs of the item are `Paragraph`s with the same `depth`.
    ListItem(ListMarker),
    CodeBlock {
        /// The first word of a fence's info string.
        lang: Option<Box<str>>,
        /// Between ``` or ~~~ fences, not indented.
        fenced: bool,
    },
    /// Raw HTML, shown as text (see [`Block::is_blank`]).
    Html,
    /// `<details>` and its `<summary>`, whose text is in the `inlines`: the
    /// title of a section to fold ([`crate::Parsed::sections`]).
    Details {
        /// `<details open>`: unfolded at first.
        open: bool,
        /// Has a `<summary>` right after it. If not, the text is `Details`,
        /// unless a title follows further down ([`crate::Section::ix`]).
        titled: bool,
    },
    /// `</details>`: nothing to show.
    DetailsEnd,
    /// A `<summary>` apart from its `<details>` (a blank line between), its
    /// text in the `inlines`; empty if other blocks are the title.
    Summary,
    /// `</summary>` apart from its `<summary>`: nothing to show.
    SummaryEnd,
    /// YAML or TOML at the start of the text ([`crate::front_matter`]). Its
    /// lines between the delimiters are the `inlines`, shown as text if there
    /// are no `properties`.
    FrontMatter {
        /// Between `+++`: TOML, else YAML.
        toml: bool,
        /// Its keys and values, to draw in place of the `inlines`. None for
        /// TOML, what we can't read, and at the cursor.
        properties: Box<[Property]>,
    },
    Rule,
    /// `[!NOTE]` at the start of a block quote: its title. No text: the host
    /// draws the kind's.
    Alert(AlertKind),
    /// A link reference definition (`[label]: url`): nothing to show. Not
    /// one that starts a list item or a note, nor a second one of a label.
    Definition,
    /// Boxed: few blocks are tables, and it would make every block bigger.
    Table(Box<Table>),
    /// A paragraph or an HTML block of images only (and spaces, line breaks): one image, or
    /// a row of them (badges). One image's alt text stays in the block's
    /// `inlines`, as its caption (like pandoc's implicit figures; not an `<img>`'s); a row's
    /// `inlines` are empty. Images inside text stay alt text in a
    /// `Paragraph`.
    Image(Box<[Image]>),
    /// The first paragraph of a footnote definition (`[^label]: text`),
    /// drawn after its label like a list item after its marker; the
    /// definition's other blocks follow with the same `depth`. The label
    /// as written. Empty if the definition starts with another block.
    Footnote(Box<str>),
}

/// A key of the front matter, with its values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Property {
    /// The key, then the value or the items of the list, if any.
    pub cells: Vec<Inlines>,
    /// The one value, without its quotes but with its links as they are
    /// written: what is edited. Empty if there is none, or a list.
    pub said: Box<str>,
    pub kind: PropertyKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PropertyKind {
    /// One value at most.
    Text,
    /// `true` or `false`.
    Checkbox(bool),
    /// Any number of them; tags, aliases, categories and keywords, even if
    /// only one is written, or none.
    List,
    /// Nested or on several lines: as it is written.
    Raw,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    /// As written, `<>` removed: a path relative to the file, an absolute
    /// path or a URL. Reference images get their definition's.
    pub src: Box<str>,
    /// Plain alt text (styles dropped).
    pub alt: Box<str>,
    /// `"title"`, empty when none.
    pub title: Box<str>,
    /// The link around the image (`[![alt](a.png)](url)`).
    pub link: Option<Box<str>>,
    /// What only an `<img>` tells.
    pub html: HtmlImage,
}

/// How an `<img>` is to be shown; nothing for a `![](a.png)`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HtmlImage {
    /// `width="200"`, `width="50%"`.
    pub width: Option<Length>,
    /// `height="80"`, in pixels.
    pub height: Option<u32>,
    /// In a `<p align="center">` or the like.
    pub centered: bool,
    /// The block is HTML, not a paragraph.
    pub block: bool,
}

/// A width asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Length {
    Px(u32),
    /// Of the text's column.
    Percent(u32),
}

/// The kinds of GitHub's alerts (`> [!NOTE]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlertKind {
    Note,
    Tip,
    Important,
    Warning,
    Caution,
}

impl AlertKind {
    /// The title it is drawn with.
    pub fn label(self) -> &'static str {
        match self {
            Self::Note => "Note",
            Self::Tip => "Tip",
            Self::Important => "Important",
            Self::Warning => "Warning",
            Self::Caution => "Caution",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListMarker {
    Bullet,
    Number(u64),
    Task(bool),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    None,
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    pub aligns: Vec<Align>,
    /// The first row is the header.
    pub rows: Vec<Vec<Inlines>>,
}

/// Text with non-overlapping style spans, sorted by position. Fixed once
/// parsed: the text is shared (a view clones it without copying), the
/// lists take no room when empty. Equal when drawn the same, wherever the
/// text comes from.
#[derive(Clone, Debug)]
pub struct Inlines {
    pub text: Arc<str>,
    pub spans: Box<[Span]>,
    /// Link targets, sorted by position. Their text also has a
    /// `Style::LINK` span.
    pub links: Box<[Link]>,
    /// Where the text comes from ([`Self::source_at`]).
    pub(crate) pieces: Box<[Piece]>,
}

impl PartialEq for Inlines {
    fn eq(&self, other: &Self) -> bool {
        (&self.text, &self.spans, &self.links) == (&other.text, &other.spans, &other.links)
    }
}

impl Eq for Inlines {}

impl Default for Inlines {
    fn default() -> Self {
        // One shared empty text: many blocks (list markers, rules) have none.
        static EMPTY: LazyLock<Arc<str>> = LazyLock::new(|| Arc::from(""));
        Self {
            text: EMPTY.clone(),
            spans: Box::default(),
            links: Box::default(),
            pieces: Box::default(),
        }
    }
}

/// [`Inlines`] being filled by the parser.
#[derive(Default)]
pub(crate) struct InlinesBuf {
    pub(crate) text: String,
    pub(crate) spans: Vec<Span>,
    pub(crate) links: Vec<Link>,
    /// Where the text comes from, in source bytes.
    pub(crate) pieces: Vec<Piece>,
    /// HTML tags not closed yet.
    pub(crate) tags: Vec<crate::inline_tags::OpenTag>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    /// Bytes of `Inlines::text`.
    pub range: Range<usize>,
    /// As written (`https://...`, `other.md#part`, `#part`), except that
    /// email autolinks get `mailto:`. For a footnote reference: its label.
    pub url: Box<str>,
    /// A footnote reference (`[^1]`): goes to the definition, not a URL.
    pub footnote: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    /// Bytes of `Inlines::text`.
    pub range: Range<usize>,
    pub style: Style,
}

/// A piece of markdown syntax, in **source** bytes (unlike [`Span`], which
/// is in rendered text): what the Source editor colors. Marks can nest
/// (`**bold [link](u)**`) and are sorted by start, outer first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub range: Range<usize>,
    pub kind: MarkKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MarkKind {
    /// A whole heading line (or setext text), level 1 to 6.
    Heading(u8),
    Strong,
    Emphasis,
    Strike,
    /// Inline code, backticks included.
    Code,
    /// A fenced or indented code block, fences included.
    CodeBlock,
    /// An HTML block or inline tag.
    Html,
    /// A link or image: `[text]`, `<autolink>`, `[ref][label]`.
    Link,
    /// The `(url "title")` part of an inline link, or a `[label]: url` line.
    LinkUrl,
    /// `-`, `*`, `+`, `1.`, `1)`.
    ListMarker,
    /// `[ ]` / `[x]`.
    TaskMarker,
    /// One `>` of a block quote.
    QuoteMarker,
    /// The `[!NOTE]` of an alert.
    Alert,
    /// `---`, `***`, `___`.
    Rule,
    /// The header row of a table.
    TableHeader,
    /// Syntax characters: `#`, `**`, `` ` ``, code fences, table pipes and
    /// the `|---|` row, setext underlines.
    Delimiter,
}

/// Inline style flags, combined with `|`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Style(pub u16);

impl Style {
    pub const PLAIN: Style = Style(0);
    pub const BOLD: Style = Style(1);
    pub const ITALIC: Style = Style(1 << 1);
    pub const STRIKE: Style = Style(1 << 2);
    pub const CODE: Style = Style(1 << 3);
    pub const LINK: Style = Style(1 << 4);
    /// An inline HTML tag, shown as written (with `CODE`).
    pub const HTML: Style = Style(1 << 5);
    /// `<kbd>`: a key.
    pub const KBD: Style = Style(1 << 6);
    /// `<sub>`, `<sup>` already in Unicode's lowered or raised characters.
    pub const SCRIPT: Style = Style(1 << 7);
    /// `<sub>`, `<sup>` of text that has no such characters: as written.
    pub const SMALL: Style = Style(1 << 8);

    /// Markup shown as text, at the cursor (`Parsed::revealed`).
    pub const MARKUP: Style = Style(1 << 12);

    /// The flags markup can nest, in the order of [`Self::innermost`]'s
    /// guess, and where the innermost one is kept: its place here, from 1.
    const NESTING: [Style; 5] = [
        Self::CODE,
        Self::LINK,
        Self::BOLD,
        Self::ITALIC,
        Self::STRIKE,
    ];
    const INNER_SHIFT: u16 = 9;
    const INNER_MASK: u16 = 0b111;

    pub fn has(self, other: Style) -> bool {
        self.0 & other.0 == other.0
    }

    /// The markup right around the text: `ITALIC` for `b` in `**a *b***`
    /// (`BOLD | ITALIC`). `PLAIN` if none.
    pub fn innermost(self) -> Style {
        match usize::from(self.0 >> Self::INNER_SHIFT & Self::INNER_MASK) {
            0 => {
                let found = Self::NESTING.into_iter().find(|&s| self.has(s));
                found.unwrap_or(Self::PLAIN)
            }
            place => Self::NESTING[place - 1],
        }
    }

    /// These `styles`, outermost first, as one.
    pub(crate) fn nested(styles: impl IntoIterator<Item = Style>) -> Style {
        let (mut all, mut inner) = (Self::PLAIN, 0);
        for style in styles {
            if let Some(ix) = Self::NESTING.iter().position(|&s| style.has(s)) {
                inner = ix as u16 + 1;
            }
            all = all | style;
        }
        // Not kept if it goes without saying: equal styles stay equal.
        match all.innermost() == Self::NESTING[usize::from(inner.max(1)) - 1] {
            true => all,
            false => Style(all.0 | inner << Self::INNER_SHIFT),
        }
    }
}

impl std::ops::BitOr for Style {
    type Output = Style;
    fn bitor(self, rhs: Style) -> Style {
        Style(self.0 | rhs.0)
    }
}

impl Block {
    /// Nothing to show: only comments or `<a id>` targets, a link
    /// definition, `</details>`. Not while its source is shown, at the cursor.
    pub fn is_blank(&self) -> bool {
        let text = &self.inlines.text;
        match self.kind {
            BlockKind::Html => !self.shows_source() && crate::html::is_blank(text),
            BlockKind::Definition => text.is_empty(),
            BlockKind::Paragraph | BlockKind::Summary => text.trim_matches(' ').is_empty(),
            BlockKind::DetailsEnd | BlockKind::SummaryEnd => true,
            _ => false,
        }
    }

    /// Not in a list, a quote or a footnote.
    pub fn is_top_level(&self) -> bool {
        self.depth == 0 && self.quote == 0
    }

    /// An HTML block: shown as it is, or as its images.
    pub fn is_html(&self) -> bool {
        match &self.kind {
            BlockKind::Html => true,
            BlockKind::Image(images) => images.iter().any(|i| i.html.block),
            _ => false,
        }
    }

    /// Whether a cursor can be in it: it is drawn, or its source is then.
    pub fn takes_cursor(&self) -> bool {
        match self.kind {
            BlockKind::Rule | BlockKind::Alert(_) | BlockKind::Image(_) => true,
            _ => !self.is_blank() || self.is_unseen(),
        }
    }

    /// A comment (or `<a id>` targets) or a link definition, not drawn: a
    /// cursor there shows its source.
    pub fn is_unseen(&self) -> bool {
        matches!(self.kind, BlockKind::Html | BlockKind::Definition) && self.is_blank()
    }

    /// All its text is its source, shown at the cursor.
    pub fn shows_source(&self) -> bool {
        let all = 0..self.inlines.text.len();
        matches!(&*self.inlines.spans, [s] if s.style == Style::MARKUP && s.range == all)
    }

    /// The language of its code, as it is named there: a code block that
    /// tells, front matter.
    pub fn code_language(&self) -> Option<&str> {
        match &self.kind {
            BlockKind::CodeBlock { lang, .. } => lang.as_deref(),
            BlockKind::FrontMatter { toml: true, .. } => Some("toml"),
            BlockKind::FrontMatter { toml: false, .. } => Some("yaml"),
            _ => None,
        }
    }

    /// Drawn, but with no text (a rule, an alert's title, images without a
    /// caption): a cursor there shows its markup.
    pub fn is_textless(&self) -> bool {
        matches!(
            self.kind,
            BlockKind::Rule | BlockKind::Alert(_) | BlockKind::Image(_)
        ) && self.inlines.text.is_empty()
    }

    /// The keys and values of front matter, if they are drawn.
    pub fn properties(&self) -> &[Property] {
        match &self.kind {
            BlockKind::FrontMatter { properties, .. } => properties,
            _ => &[],
        }
    }

    /// The texts shown for this block, in reading order: a table's cells row
    /// by row, front matter's keys and values, or else the block's own inlines (empty for a rule).
    pub fn texts(&self) -> impl Iterator<Item = &Inlines> {
        let (own, rows): (Option<&Inlines>, &[Vec<Inlines>]) = match &self.kind {
            BlockKind::Table(table) => (None, &table.rows),
            _ if !self.properties().is_empty() => (None, &[]),
            _ => (Some(&self.inlines), &[]),
        };
        let properties = self.properties().iter().flat_map(|p| &p.cells);
        let rows = rows.iter().flatten();
        own.into_iter().chain(rows).chain(properties)
    }

    /// Text `cell` of [`Self::texts`], in a table without going over those
    /// before: all its rows have as many cells as its header.
    pub fn text(&self, cell: usize) -> Option<&Inlines> {
        if !self.properties().is_empty() {
            return self.texts().nth(cell);
        }
        let BlockKind::Table(table) = &self.kind else {
            return (cell == 0).then_some(&self.inlines);
        };
        let columns = table.rows.first()?.len().max(1);
        table.rows.get(cell / columns)?.get(cell % columns)
    }
}

impl InlinesBuf {
    /// Empty, its pieces to go in `spare`'s memory.
    pub(crate) fn reusing(spare: &mut Vec<Piece>) -> Self {
        Self {
            pieces: std::mem::take(spare),
            ..Self::default()
        }
    }

    /// Appends text; merges with the previous span if the style is the same.
    /// Plain text gets no span.
    pub fn push(&mut self, s: &str, style: Style, from: Origin) {
        if !s.is_empty() {
            self.note(from);
        }
        let start = self.text.len();
        self.text.push_str(s);
        if style == Style::PLAIN || s.is_empty() {
            return;
        }
        match self.spans.last_mut() {
            Some(last) if last.style == style && last.range.end == start => {
                last.range.end = self.text.len()
            }
            _ => self.spans.push(Span {
                range: start..self.text.len(),
                style,
            }),
        }
    }

    /// `block`: where the block starts in the source.
    /// `spare` gets the list of pieces back, for the next text.
    pub(crate) fn finish(mut self, block: usize, spare: &mut Vec<Piece>) -> Inlines {
        let pieces = self.pieces_from(block);
        self.pieces.clear();
        *spare = std::mem::take(&mut self.pieces);
        if self.text.is_empty() && self.links.is_empty() && pieces.is_empty() {
            return Inlines::default();
        }
        Inlines {
            text: self.text.into(),
            spans: self.spans.into(),
            links: self.links.into(),
            pieces,
        }
    }
}

impl Inlines {
    /// The text without inline HTML tags, on one line, spaces collapsed:
    /// what a heading is called in a list (outline).
    pub fn plain(&self) -> String {
        let mut out = String::with_capacity(self.text.len());
        let mut from = 0;
        let html = self.spans.iter().filter(|s| s.style.has(Style::HTML));
        for span in html.chain([&Span {
            range: self.text.len()..self.text.len(),
            style: Style::PLAIN,
        }]) {
            for word in self.text[from..span.range.start].split_whitespace() {
                if !out.is_empty() {
                    out.push(' ');
                }
                out.push_str(word);
            }
            from = span.range.end;
        }
        out
    }
}
