//! The few HTML tags we render (feature `html`), found by a small scanner
//! in the HTML blocks pulldown-cmark gives; everything else stays text.
//!
//! `<details>` / `</details>` become blocks of their own
//! ([`BlockKind::Details`], [`BlockKind::DetailsEnd`]) among the others, as
//! brackets: a block does not know which section it is in, so its parse
//! does not depend on tags far above it, and an edit in a section re-parses
//! as little as anywhere. [`Parsed::sections`] pairs them for the views.

use std::{
    hash::{DefaultHasher, Hash as _, Hasher as _},
    ops::Range,
};

use crate::{
    BlockRef, Parsed,
    inline_tags::Tag as Inlined,
    model::{Block, BlockKind, HtmlImage, Image, InlinesBuf, Length, Style},
    source_map::Origin,
};

/// A part of an HTML block, with its bytes in the block's text (its text
/// comes from there too).
pub(crate) type Piece = (Range<usize>, BlockKind, InlinesBuf);

/// Cuts an HTML block's `text` at its `<details>` and `<summary>` tags. `None` if it has
/// none (those in text to show as is do not count: [`tags_from`]).
pub(crate) fn split(text: &str) -> Option<Vec<Piece>> {
    let mut at = tags_from(text)?;
    let mut pieces: Vec<Piece> = Vec::new();
    let mut from = 0; // After the last tag.
    let mut found = false;
    while let Some((start, tag)) = next_tag(text, at) {
        at = start;
        let is_summary = tag.is("summary");
        if !is_summary && !tag.is("details") {
            at += tag.len;
            continue;
        }
        found = true;
        push_raw(&mut pieces, text, from..at);
        at += tag.len;
        let (kind, title) = match (is_summary, tag.closing) {
            (true, true) => (BlockKind::SummaryEnd, InlinesBuf::default()),
            (false, true) => (BlockKind::DetailsEnd, InlinesBuf::default()),
            (true, false) => {
                let (end, title) = title(text, at);
                at = end;
                (BlockKind::Summary, title)
            }
            (false, false) => {
                let summary = summary(text, at);
                let titled = summary.is_some();
                let (len, title) = summary.unwrap_or_else(|| {
                    // As in browsers.
                    let mut title = InlinesBuf::default();
                    title.push("Details", Style::PLAIN, Origin::Replaced(start..at));
                    (0, title)
                });
                at += len;
                let open = tag.has_attribute("open");
                (BlockKind::Details { open, titled }, title)
            }
        };
        pieces.push((start..at, kind, title));
        from = at;
    }
    push_raw(&mut pieces, text, from..text.len());
    found.then_some(pieces)
}

/// From where the tags in an HTML block's `text` are to be read: not in
/// text to show as is (`<pre>`, `<script>`, `<?`...). `None`: it all is.
fn tags_from(text: &str) -> Option<usize> {
    let start = text.trim_start();
    // `<?...?>`, `<!X...>`, `<![CDATA[...]]>`: no tags inside.
    let other = start.starts_with("<?") || (start.starts_with("<!") && !start.starts_with("<!--"));
    // The name is enough: `<pre` may be closed lines below, or not yet.
    let name = start.strip_prefix('<').unwrap_or_default();
    let first = name
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
        .next()
        .unwrap_or_default();
    if !cfg!(feature = "html") || other {
        return None;
    }
    match is_any(first, &["pre", "script", "style", "textarea"]) {
        // The block goes on to the end of the line of its end tag, if it is
        // written so (pulldown-cmark). Any other, `</pre >`, is inside it.
        true => text.find(&format!("</{}>", first.to_ascii_lowercase())),
        false => Some(0),
    }
}

/// Where the first `</name>` of `text` starts.
fn end_tag(text: &str, name: &str) -> Option<usize> {
    let is_end = |i: &usize| {
        let rest = &text.as_bytes()[i + 2..];
        rest.get(..name.len())
            .is_some_and(|n| n.eq_ignore_ascii_case(name.as_bytes()))
            && tag_at(&text[*i..]).is_some_and(|t| t.is(name))
    };
    text.match_indices("</").map(|(i, _)| i).find(is_end)
}

/// The tags in `text`, with their ranges: not those in comments.
pub fn tags(text: &str) -> impl Iterator<Item = (Range<usize>, Tag<'_>)> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let (start, tag) = next_tag(text, at)?;
        at = start + tag.len;
        Some((start..at, tag))
    })
}

/// `<br>`, `<br/>`, `<br class="x">`.
pub(crate) fn is_line_break(s: &str) -> bool {
    tag_at(s).is_some_and(|t| t.is("br") && !t.closing)
}

/// The first tag from byte `at` on, and where it starts; not in comments
/// or in what browsers read as text (`<script>`...).
fn next_tag(text: &str, mut at: usize) -> Option<(usize, Tag<'_>)> {
    loop {
        at += text[at..].find('<')?;
        let rest = &text[at..];
        if let Some(len) = comment_len(rest) {
            at += len;
        } else if let Some(tag) = tag_at(rest) {
            if tag.closing || !is_any(tag.name, &["script", "style", "textarea"]) {
                return Some((at, tag));
            }
            // To its end tag.
            at += tag.len;
            at += end_tag(&text[at..], tag.name).unwrap_or(text.len() - at);
        } else {
            at += 1;
        }
    }
}

/// The ids in an HTML block's `text`, with where their tags start.
pub(crate) fn targets(text: &str) -> Vec<(usize, Box<str>)> {
    let mut out = Vec::new();
    let Some(mut at) = tags_from(text) else {
        return out;
    };
    while let Some((start, tag)) = next_tag(text, at) {
        out.extend(tag.id().map(|id| (start, id)));
        at = start + tag.len;
    }
    out
}

/// Tags that may be around images and show nothing themselves.
const AROUND_IMAGES: &[&str] = &[
    "p", "div", "center", "span", "picture", "source", "figure", "br", "h1", "h2", "h3", "h4",
    "h5", "h6",
];

/// The images of an HTML block's `text`, if it shows nothing else.
pub(crate) fn images(text: &str) -> Option<Box<[Image]>> {
    if tags_from(text) != Some(0) {
        return None;
    }
    let mut images = Vec::new();
    let mut link: Option<Box<str>> = None;
    let mut centered = false;
    let mut rest = text.trim_start();
    while !rest.is_empty() {
        let len = match (comment_len(rest), rest.strip_prefix("&nbsp;")) {
            (Some(len), _) => len,
            (_, Some(after)) => rest.len() - after.len(),
            _ => {
                let tag = tag_at(rest)?;
                if tag.is("img") {
                    let mut image = tag.image()?;
                    image.link = link.clone();
                    image.html.block = true;
                    images.push(image);
                } else if tag.is("a") {
                    let url = tag.unescaped("href").filter(|_| !tag.closing);
                    link = url.filter(|url| !url.is_empty());
                } else if is_any(tag.name, AROUND_IMAGES) {
                    let align = tag.attribute("align").unwrap_or_default();
                    centered |= tag.is("center") || align.eq_ignore_ascii_case("center");
                } else {
                    return None;
                }
                tag.len
            }
        };
        rest = rest[len..].trim_start();
    }
    for image in &mut images {
        image.html.centered = centered;
    }
    (!images.is_empty()).then(|| images.into())
}

/// The image an inline tag is.
pub(crate) fn inline_image(s: &str) -> Option<Image> {
    let tag = tag_at(s).filter(|tag| cfg!(feature = "html") && tag.is("img"))?;
    tag.image()
}

/// What an inline tag is to us.
pub(crate) struct InlineHtml {
    pub(crate) kind: Inline,
    /// The anchor it is the target of.
    pub(crate) id: Option<Box<str>>,
}

pub(crate) enum Inline {
    /// `</details>`, `</summary>` at the end of a text.
    End(BlockKind),
    /// `<details>`, `<summary>` in a text: shown as written, and so is the
    /// end tag (this kind) that goes with it.
    Start(BlockKind),
    /// Shown as written.
    Raw,
    Comment,
    Open(Inlined),
    /// (`Anchor`: a `Target` too.)
    Close(Inlined),
}

pub(crate) fn inline(s: &str) -> InlineHtml {
    let mut out = InlineHtml {
        kind: Inline::Raw,
        id: None,
    };
    if !cfg!(feature = "html") {
        return out;
    }
    if s.starts_with("<!--") {
        out.kind = Inline::Comment;
        return out;
    }
    let Some(tag) = tag_at(s) else {
        return out;
    };
    out.id = tag.id();
    out.kind = match (tag.closing, rendered(tag.name)) {
        (true, _) if tag.is("details") => Inline::End(BlockKind::DetailsEnd),
        (true, _) if tag.is("summary") => Inline::End(BlockKind::SummaryEnd),
        (false, _) if tag.is("details") => Inline::Start(BlockKind::DetailsEnd),
        (false, _) if tag.is("summary") => Inline::Start(BlockKind::SummaryEnd),
        (true, Some(rendered)) => Inline::Close(rendered),
        (false, _) if tag.is_target() => Inline::Open(Inlined::Target),
        (false, Some(rendered)) => Inline::Open(rendered),
        _ => Inline::Raw,
    };
    out
}

fn rendered(name: &str) -> Option<Inlined> {
    let all = [
        ("a", Inlined::Anchor),
        ("kbd", Inlined::Kbd),
        ("sub", Inlined::Sub),
        ("sup", Inlined::Sup),
    ];
    let found = all.iter().find(|(n, _)| name.eq_ignore_ascii_case(n))?;
    Some(found.1)
}

fn push_raw(pieces: &mut Vec<Piece>, text: &str, range: Range<usize>) {
    let raw = &text[range.clone()];
    let shown = raw.trim();
    if shown.is_empty() {
        return;
    }
    let start = range.start + (raw.len() - raw.trim_start().len());
    let mut inlines = InlinesBuf::default();
    inlines.push(shown, Style::PLAIN, Origin::Copied(start));
    let range = start..start + shown.len();
    pieces.push((range, BlockKind::Html, inlines));
}

/// The `<summary>` at byte `at` of `text` (after spaces and comments): its
/// length and title. `None` if there is none, or it is empty.
fn summary(text: &str, at: usize) -> Option<(usize, InlinesBuf)> {
    let mut rest = text[at..].trim_start();
    while let Some(len) = comment_len(rest) {
        rest = rest[len..].trim_start();
    }
    let tag = tag_at(rest).filter(|t| !t.closing && t.is("summary"))?;
    let (end, title) = title(text, text.len() - rest.len() + tag.len);
    (!title.text.trim().is_empty()).then(|| (end - at, title))
}

/// Styles open at once in a title; bounds the work on `<b><b><b>...`.
const MAX_OPEN: usize = 16;

/// The styled text from `at` up to `</summary>` (or the end), and where
/// that ends. Tags other than the simple styles are dropped.
fn title(text: &str, mut at: usize) -> (usize, InlinesBuf) {
    let mut out = InlinesBuf::default();
    // With where their text starts.
    let mut styles: Vec<(&str, Style, usize)> = Vec::new();
    while at < text.len() {
        let rest = &text[at..];
        if let Some(len) = comment_len(rest) {
            at += len;
        } else if let Some(tag) = tag_at(rest) {
            at += tag.len;
            if tag.closing {
                if tag.is("summary") {
                    break;
                }
                let open = |(n, ..): &(&str, Style, usize)| n.eq_ignore_ascii_case(tag.name);
                if let Some(i) = styles.iter().rposition(open) {
                    let (_, _, from) = styles.remove(i);
                    if let Some(script @ (Inlined::Sub | Inlined::Sup)) = rendered(tag.name) {
                        // Those opened in it hold positions in the text
                        // that changes here: they end with it.
                        let mut ix = 0;
                        styles.retain(|(name, ..)| {
                            ix += 1;
                            ix <= i || !is_any(name, &["sub", "sup"])
                        });
                        out.render(script, from..from);
                    }
                }
            } else if tag.is("br") {
                push_text(
                    &mut out,
                    " ",
                    Style::PLAIN,
                    Origin::Replaced(at - tag.len..at),
                );
            } else {
                styles.push((tag.name, style_of(tag.name), out.text.len()));
                if styles.len() > MAX_OPEN {
                    styles.remove(0);
                }
            }
        } else {
            // Up to the next `<`; one here is only text.
            let first = rest.chars().next().map_or(0, char::len_utf8);
            let len = rest[first..].find('<').map_or(rest.len(), |i| first + i);
            let style = styles.iter().fold(Style::PLAIN, |a, &(_, s, _)| a | s);
            unescape(&rest[..len], |s, range| {
                let from = Origin::range(at + range.start..at + range.end, s.len());
                push_text(&mut out, s, style, from);
            });
            at += len;
        }
    }
    let end = out.text.trim_end().len();
    out.text.truncate(end);
    out.spans.retain_mut(|s| {
        s.range.end = s.range.end.min(end);
        !s.range.is_empty()
    });
    (at, out)
}

/// Appends `s` with its runs of whitespace as one space, as HTML shows it.
fn push_text(out: &mut InlinesBuf, s: &str, style: Style, from: Origin) {
    let mut spaced = out.text.is_empty() || out.text.ends_with(' ');
    let from = |i: usize| match &from {
        Origin::Copied(at) => Origin::Copied(at + i),
        replaced => replaced.clone(),
    };
    let mut kept = 0; // Added up to here.
    for (i, c) in s.char_indices() {
        let space = c.is_ascii_whitespace();
        if space {
            out.push(&s[kept..i], style, from(kept));
            if !spaced {
                out.push(" ", style, from(i));
            }
            kept = i + 1;
        }
        spaced = space;
    }
    out.push(&s[kept..], style, from(kept));
}

fn style_of(name: &str) -> Style {
    if is_any(name, &["b", "strong"]) {
        Style::BOLD
    } else if is_any(name, &["i", "em"]) {
        Style::ITALIC
    } else if is_any(name, &["s", "del"]) {
        Style::STRIKE
    } else if is_any(name, &["code"]) {
        Style::CODE
    } else if is_any(name, &["kbd"]) {
        Style::KBD
    } else {
        Style::PLAIN
    }
}

/// Calls `add` with each part of `s` and its bytes there, character
/// references (`&copy;`, `&#x27;`) replaced by pulldown-cmark, which knows
/// them all.
fn unescape(s: &str, mut add: impl FnMut(&str, Range<usize>)) {
    let mut from = 0; // Added up to here.
    let mut at = 0;
    while let Some(i) = s[at..].find('&') {
        at += i;
        let rest = &s[at..];
        let name = |c: char| c.is_ascii_alphanumeric() || c == '#';
        let len = 1 + rest[1..].find(|c| !name(c)).unwrap_or(rest.len() - 1);
        // The longest name has 31 letters.
        if rest[len..].starts_with(';') && len < 40 {
            add(&s[from..at], from..at);
            for event in pulldown_cmark::Parser::new(&rest[..len + 1]) {
                if let pulldown_cmark::Event::Text(text) = event {
                    add(&text, at..at + len + 1);
                }
            }
            at += len + 1;
            from = at;
        } else {
            at += 1;
        }
    }
    add(&s[from..], from..s.len());
}

/// An HTML tag, as written.
pub struct Tag<'a> {
    name: &'a str,
    closing: bool,
    attributes: &'a str,
    /// Bytes, `<` and `>` included.
    len: usize,
}

impl Tag<'_> {
    /// Whether it is a `name` tag (any case), opening or closing.
    pub fn is(&self, name: &str) -> bool {
        self.name.eq_ignore_ascii_case(name)
    }

    /// As written: `br`, `IMG`.
    pub fn name(&self) -> &str {
        self.name
    }

    /// `</p>`.
    pub fn is_closing(&self) -> bool {
        self.closing
    }

    /// Names and values (quotes removed; empty if there is none).
    fn attributes(&self) -> impl Iterator<Item = (&str, &str)> {
        let mut rest = self.attributes;
        std::iter::from_fn(move || {
            rest = rest.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '/');
            let ends = |c: char| c.is_ascii_whitespace() || matches!(c, '/' | '=');
            // A stray `=` first is part of the name, as in browsers.
            let first = rest.chars().next()?.len_utf8();
            let len = rest[first..].find(ends).map_or(rest.len(), |i| first + i);
            let name = &rest[..len];
            rest = rest[len..].trim_start();
            let Some(value) = rest.strip_prefix('=') else {
                return Some((name, ""));
            };
            let value = value.trim_start();
            let quoted = value.chars().next().filter(|c| matches!(c, '"' | '\''));
            let (value, after) = match quoted {
                Some(q) => value[1..].split_once(q).unwrap_or((&value[1..], "")),
                None => value.split_at(
                    value
                        .find(|c: char| c.is_ascii_whitespace())
                        .unwrap_or(value.len()),
                ),
            };
            rest = after;
            Some((name, value))
        })
    }

    /// The value of `name` (any case), quotes removed; empty if it has none.
    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, value)| value)
    }

    /// The same, its character references (`&amp;`) replaced.
    fn unescaped(&self, name: &str) -> Option<Box<str>> {
        let value = self.attribute(name)?;
        let mut out = String::with_capacity(value.len());
        unescape(value, |s, _| out.push_str(s));
        Some(out.into())
    }

    /// Of an `<img>` that says where its image is.
    fn image(&self) -> Option<Image> {
        let src = self.unescaped("src").filter(|src| !src.trim().is_empty());
        let text = |name| self.unescaped(name).unwrap_or_default();
        // `200`, `200px`, `50%`; anything else is ignored, as in browsers.
        let number = |value: &str| value.parse::<u32>().ok().filter(|n| *n > 0);
        let px = |value: &str| number(value.strip_suffix("px").unwrap_or(value));
        let width = self.attribute("width").map(str::trim);
        Some(Image {
            src: src.filter(|_| !self.closing)?.trim().into(),
            alt: text("alt"),
            title: text("title"),
            link: None,
            html: HtmlImage {
                width: width.and_then(|width| match width.strip_suffix('%') {
                    Some(part) => number(part).map(|n| Length::Percent(n.min(100))),
                    None => px(width).map(Length::Px),
                }),
                height: self.attribute("height").and_then(|h| px(h.trim())),
                ..Default::default()
            },
        })
    }

    pub fn has_attribute(&self, name: &str) -> bool {
        self.attribute(name).is_some()
    }

    /// What `#links` call it: its `id`, or the `name` of an `<a>`.
    fn id(&self) -> Option<Box<str>> {
        let name = || self.attribute("name").filter(|_| self.is("a"));
        let id = self.attribute("id").or_else(name)?;
        (!self.closing && !id.is_empty()).then(|| {
            let mut out = String::with_capacity(id.len());
            unescape(id, |s, _| out.push_str(s));
            out.into()
        })
    }

    /// `<a id="x">`, not a link: nothing to show.
    fn is_target(&self) -> bool {
        self.is("a") && !self.has_attribute("href") && self.id().is_some()
    }
}

fn is_any(name: &str, names: &[&str]) -> bool {
    names.iter().any(|n| name.eq_ignore_ascii_case(n))
}

/// Longer tags are text: bounds the search for `>`.
const MAX_TAG: usize = 4096;

/// The tag `s` starts with.
fn tag_at(s: &str) -> Option<Tag<'_>> {
    let rest = s.strip_prefix('<')?;
    let (closing, rest) = match rest.strip_prefix('/') {
        Some(rest) => (true, rest),
        None => (false, rest),
    };
    let name = rest
        .find(|c: char| !c.is_ascii_alphanumeric() && c != '-')
        .unwrap_or(rest.len());
    if !rest.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return None;
    }
    let mut quote = None;
    for (i, c) in rest[name..].char_indices().take(MAX_TAG) {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            // Another tag: this one is not closed.
            (None, '<') => return None,
            (None, '>') => {
                return Some(Tag {
                    name: &rest[..name],
                    closing,
                    attributes: &rest[name..name + i],
                    len: s.len() - rest.len() + name + i + 1,
                });
            }
            _ => {}
        }
    }
    None
}

/// The length of the comment `s` starts with (all of it if unclosed).
fn comment_len(s: &str) -> Option<usize> {
    let rest = s.strip_prefix("<!--")?;
    // `<!-->` and `<!--->` are whole comments.
    let short = [">", "->"].into_iter().find(|end| rest.starts_with(end));
    Some(match short {
        Some(end) => 4 + end.len(),
        None => rest.find("-->").map_or(s.len(), |i| 4 + i + 3),
    })
}

/// Only comments, `<a id>` targets and spaces: nothing to show.
pub(crate) fn is_blank(text: &str) -> bool {
    let mut rest = text.trim_start();
    if !cfg!(feature = "html") || rest.is_empty() {
        return false;
    }
    let mut target = false; // One came before: its `</a>` too.
    loop {
        let len = match (comment_len(rest), tag_at(rest)) {
            (Some(len), _) => len,
            (_, Some(tag)) if tag.is_target() => {
                target = true;
                tag.len
            }
            (_, Some(tag)) if target && tag.closing && tag.is("a") => tag.len,
            _ => return rest.is_empty(),
        };
        rest = rest[len..].trim_start();
    }
}

/// A `<details>` section, or that of a heading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Section {
    /// The index of its [`BlockKind::Details`] block, or of its heading.
    pub start: usize,
    /// The block shown as its title: `start`, or if `<summary>` is apart
    /// from `<details>`, the block it is or holds. What is between has
    /// nothing to show.
    pub ix: usize,
    /// After its last block (its `DetailsEnd` included): `ix + 1..end` is
    /// hidden while it is closed.
    pub end: usize,
    /// Open until the user closes it: `<details open>`, a heading.
    pub open: bool,
    pub heading: bool,
    /// A hash of its title, to find it again after an edit; 0: not made
    /// ([`Parsed::sections`]).
    pub name: u64,
}

impl Parsed {
    /// The `<details>` sections, in order; nested ones come after the one
    /// they are in. A section ends at its `</details>`, or without one
    /// where the list item or quote it is in does, or the document. Cheap:
    /// reads only the parts of the document that have such tags, and the
    /// blocks after one in a list or quote.
    pub(crate) fn sections(&self) -> Vec<Section> {
        let mut out: Vec<Section> = Vec::new();
        // Those open: index in `out`, depth, quote.
        let mut open: Vec<(usize, u8, u8)> = Vec::new();
        let mut tags = self.details().peekable();
        while let Some(first) = tags.next() {
            self.section_tag(&first, &mut out, &mut open);
            // In a list item or quote: look for its end, block by block.
            if open.last().is_none_or(|o| (o.1, o.2) == (0, 0)) {
                continue;
            }
            let mut read = first.ix;
            for b in self.blocks_from(first.ix + 1) {
                let item = matches!(b.kind, BlockKind::ListItem(_) | BlockKind::Footnote(_));
                // The next item of its list is outside too.
                while let Some((i, ..)) = open.pop_if(|(_, depth, quote)| {
                    b.depth < *depth
                        || b.quote < *quote
                        || (item && b.depth == *depth && *depth > 0)
                }) {
                    out[i].end = b.ix;
                }
                if open.last().is_none_or(|o| (o.1, o.2) == (0, 0)) {
                    break;
                }
                read = b.ix;
                self.section_tag(&b, &mut out, &mut open);
            }
            while tags.next_if(|t| t.ix <= read).is_some() {}
        }
        out
    }

    /// [`Self::sections`] and those of the headings that have something
    /// below, in order: up to the next heading of their level or above, or
    /// the end of the `<details>` they are in. Not of a heading in a list or
    /// a quote, nor of one that is a section's title.
    pub fn all_sections(&self) -> Vec<Section> {
        /// What goes on.
        enum On {
            /// Up to this block.
            Details(usize),
            /// Its level, its index in `out`.
            Heading(u8, usize),
        }
        // Closes the `<details>` over at block `at`, and the headings in them.
        fn close(on: &mut Vec<On>, out: &mut [Section], at: usize) {
            while let Some((i, end)) = on.iter().enumerate().rev().find_map(|(i, o)| match o {
                On::Details(end) => Some((i, *end)),
                On::Heading(..) => None,
            }) && end <= at
            {
                for o in on.drain(i..) {
                    if let On::Heading(_, ix) = o {
                        out[ix].end = end;
                    }
                }
            }
        }
        let count = self.block_count();
        let mut out: Vec<Section> = Vec::new();
        let mut on = Vec::new();
        let name = |b: &Block| {
            let mut hasher = DefaultHasher::new();
            b.inlines.text.hash(&mut hasher);
            hasher.finish() | 1
        };
        let details = self.sections().into_iter().map(|section| Section {
            name: self.block(section.ix).map_or(0, |b| name(b.block)),
            ..section
        });
        let mut details = details.peekable();
        let mut title = None;
        let headings = self.headings().filter_map(|b| match b.kind {
            BlockKind::Heading(level) if b.depth == 0 && b.quote == 0 => {
                Some((b.ix, level, name(b.block)))
            }
            _ => None,
        });
        for (ix, level, name) in headings {
            while let Some(section) = details.next_if(|d| d.start < ix) {
                close(&mut on, &mut out, section.start);
                on.push(On::Details(section.end));
                title = Some(section.ix);
                out.push(section);
            }
            if title == Some(ix) {
                continue;
            }
            close(&mut on, &mut out, ix);
            while let Some(On::Heading(above, i)) = on.last()
                && *above >= level
            {
                out[*i].end = ix;
                on.pop();
            }
            on.push(On::Heading(level, out.len()));
            out.push(Section {
                start: ix,
                ix,
                end: count,
                open: true,
                heading: true,
                name,
            });
        }
        close(&mut on, &mut out, count);
        out.extend(details);
        out.retain(|s| !s.heading || s.end > s.ix + 1);
        out
    }

    /// Opens or closes a section at `b`, if it is such a tag.
    fn section_tag(&self, b: &BlockRef, out: &mut Vec<Section>, open: &mut Vec<(usize, u8, u8)>) {
        match b.kind {
            BlockKind::Details {
                open: is_open,
                titled,
            } => {
                open.push((out.len(), b.depth, b.quote));
                out.push(Section {
                    start: b.ix,
                    ix: (!titled)
                        .then(|| self.title_below(b))
                        .flatten()
                        .unwrap_or(b.ix),
                    end: self.block_count(),
                    open: is_open,
                    heading: false,
                    name: 0,
                });
            }
            BlockKind::DetailsEnd => {
                if let Some((i, ..)) = open.pop() {
                    out[i].end = b.ix + 1;
                }
            }
            _ => {}
        }
    }

    /// The title of the section `details`, which has none right after it:
    /// `<summary>` after a blank line, or the one block (a heading) between
    /// `<summary>` and `</summary>`.
    fn title_below(&self, details: &BlockRef) -> Option<usize> {
        let mut block = None;
        for b in self.blocks_from(details.ix + 1).take(6) {
            if (b.depth, b.quote) != (details.depth, details.quote) {
                return None;
            }
            match &b.kind {
                BlockKind::SummaryEnd => return block,
                BlockKind::Details { .. } | BlockKind::DetailsEnd => return None,
                _ if b.is_blank() => {}
                _ if block.is_some() => return None,
                BlockKind::Summary => return Some(b.ix),
                _ => block = Some(b.ix),
            }
        }
        None
    }
}

#[cfg(all(test, feature = "html"))]
mod tests {
    use super::*;
    use crate::parse;

    /// The blocks as short strings.
    fn kinds(text: &str) -> Vec<String> {
        parse(text)
            .blocks()
            .map(|b| {
                let name = match &b.kind {
                    BlockKind::Details { open: true, .. } => "open",
                    BlockKind::Details { open: false, .. } => "details",
                    BlockKind::DetailsEnd => "end",
                    BlockKind::Summary => "summary",
                    BlockKind::SummaryEnd => "summary-end",
                    BlockKind::Html if b.is_blank() => "comment",
                    BlockKind::Html => "html",
                    BlockKind::ListItem(_) => "item",
                    BlockKind::Heading(_) => "heading",
                    _ => "text",
                };
                format!("{name} {}", b.inlines.text).trim_end().to_string()
            })
            .collect()
    }

    fn sections(text: &str) -> Vec<(usize, usize)> {
        let sections = parse(text).sections();
        sections.iter().map(|s| (s.ix, s.end)).collect()
    }

    #[test]
    fn sections_of_headings() {
        let text = "# A\n\na\n\n## B\n\n> # no\n\n<details>\n<summary>S</summary>\n\n# C\n\nc\n\n### D\n\nd\n\n</details>\n\nb\n\n## E\n\n# F\n\n<details>\n<summary>\n\n## T\n\n</summary>\n\nt\n\n</details>\n";
        let doc = parse(text);
        let at = |ix: usize| {
            doc.block(ix)
                .map_or("end", |b| text[b.range.clone()].lines().next().unwrap())
        };
        let all: Vec<_> = doc
            .all_sections()
            .iter()
            .map(|s| (at(s.ix), at(s.end), s.heading))
            .collect();
        // Nothing under E; T is a title.
        let expected = [
            ("# A", "# F", true),
            ("## B", "## E", true),
            ("<details>", "b", false),
            ("# C", "b", true),
            ("### D", "b", true),
            ("# F", "end", true),
            ("## T", "end", false),
        ];
        assert_eq!(all, expected);
    }

    #[test]
    fn details_become_blocks() {
        let text = "<details>\n<summary>More</summary>\n\nSome *text*\n\n</details>\n\nafter\n";
        assert_eq!(
            kinds(text),
            ["details More", "text Some text", "end", "text after"]
        );
        assert_eq!(
            kinds("<DETAILS class=\"a > b\" open><summary>T</summary>\n"),
            ["open T"]
        );
        // `open` only as an attribute's name.
        assert_eq!(
            kinds("<details class=\"open\" data-x='an open'>\n"),
            ["details Details"]
        );
        // Several in one HTML block, with raw text.
        assert_eq!(
            kinds(
                "<details>\n<summary>A</summary>\nraw <u>x</u>\n</details>\n<details><summary>B</summary>\n\nb\n\n</details>\n"
            ),
            [
                "details A",
                "html raw <u>x</u>",
                "end",
                "details B",
                "text b",
                "end"
            ]
        );
        // Not tags: comments, code, text shown as is, other names.
        assert_eq!(
            kinds("<!-- <details> -->\n"),
            ["comment <!-- <details> -->"]
        );
        assert_eq!(kinds("```\n<details>\n```\n"), ["text <details>"]);
        assert_eq!(
            kinds("<pre>\n<details>\n</pre>\n"),
            ["html <pre>\n<details>\n</pre>"]
        );
        assert_eq!(kinds("<!b\n\n<details>\n"), ["html <!b\n\n<details>"]);
        assert_eq!(kinds("<pre\n\n<details>\n"), ["html <pre\n\n<details>"]);
        assert_eq!(
            kinds("<div>\n<script>\n\"<details>\"\n</SCRIPT>\n<details>\n</div>\n"),
            [
                "html <div>\n<script>\n\"<details>\"\n</SCRIPT>",
                "details Details",
                "html </div>"
            ]
        );
        assert_eq!(kinds("<detailsx>\n"), ["html <detailsx>"]);
    }

    #[test]
    fn titles_keep_simple_styles() {
        let title = |s: &str| {
            let doc = parse(&format!("<details><summary>{s}</summary>\n"));
            let b = doc.block(0).unwrap();
            let spans = b.inlines.spans.iter();
            let spans: Vec<_> = spans.map(|s| (s.range.clone(), s.style)).collect();
            (b.inlines.text.to_string(), spans)
        };
        assert_eq!(
            title("<b>Bold</b> &amp; plain"),
            ("Bold & plain".into(), vec![(0..4, Style::BOLD)])
        );
        assert_eq!(title(" a\n  b<br>c "), ("a b c".into(), vec![]));
        assert_eq!(
            title("<h3>Big <code>x </code></h3>"),
            ("Big x".into(), vec![(4..5, Style::CODE)])
        );
        assert_eq!(title("1 < 2 é"), ("1 < 2 é".into(), vec![]));
        assert_eq!(
            title("Été <i>日</i>"),
            ("Été 日".into(), vec![(6..9, Style::ITALIC)])
        );
        assert_eq!(
            title("x<sup>2</sup> y"),
            ("x² y".into(), vec![(1..3, Style::SCRIPT)])
        );
        assert_eq!(
            title("A&copy; &#x27;q&#39; &mdash; &amp;lt; &no; & b&"),
            ("A© 'q' — &lt; &no; & b&".into(), vec![])
        );
        assert_eq!(title(""), ("Details".into(), vec![]));
    }

    #[test]
    fn sections_pair_up() {
        let nested = "<details>\n\na\n\n<details>\n\nb\n\n</details>\n\nc\n\n</details>\n\nd\n";
        assert_eq!(sections(nested), [(0, 7), (2, 5)]);
        // Not closed: to the end; closed twice: ignored.
        assert_eq!(sections("a\n\n<details>\n\nb\n\nc\n"), [(1, 4)]);
        assert_eq!(
            sections("</details>\n\n<details>\n\n</details>\n\n</details>\n"),
            [(1, 3)]
        );
        // In a list item or a quote: no further than it.
        assert_eq!(sections("- <details>\n\n  a\n- b\n\nc\n"), [(1, 3)]);
        assert_eq!(sections("> <details>\n>\n> a\n\nb\n"), [(0, 2)]);
    }

    /// The end tag of a list item's or quote's section never closes one
    /// outside, and the other way around.
    #[test]
    fn sections_stay_in_their_item() {
        assert_eq!(
            sections("- <details>\n\n  a\n- b\n\n</details>\n\nc\n"),
            [(1, 3)]
        );
        assert_eq!(
            sections("<details>\n\n- <details>\n\n  a\n- b\n\n</details>\n\nc\n"),
            [(0, 6), (2, 4)]
        );
        // Closed in the item, one after it, one more item.
        assert_eq!(
            sections(
                "- <details>\n\n  a\n\n  </details>\n\n  <details>\n\n  b\n- c\n\n<details>\n\nd\n"
            ),
            [(1, 4), (4, 6), (7, 9)]
        );
        // Many never closed: one pass.
        let text = "> <details>\n".repeat(20_000);
        let started = std::time::Instant::now();
        assert_eq!(sections(&text).len(), 20_000);
        assert!(started.elapsed().as_secs() < 5);
        parse(&format!("<div>\n{}", "<a \"".repeat(50_000)));
        assert!(started.elapsed().as_secs() < 5);
    }

    /// An end tag after text on its line.
    #[test]
    fn end_tags_in_a_text() {
        let text = "<details>\n<summary>T</summary>\n\n*body*</details>\n\n# After\n";
        assert_eq!(
            kinds(text),
            ["details T", "text body", "end", "heading After"]
        );
        assert_eq!(sections(text), [(0, 3)]);
        // Text after it is outside.
        let text = "<details>\n\na</details>\nb\n\nc\n";
        assert_eq!(
            kinds(text),
            ["details Details", "text a", "end", "text b", "text c"]
        );
        // Inside a style too, but not in a link.
        assert_eq!(kinds("*a</details> b*\n"), ["text a", "end", "text  b"]);
        assert_eq!(kinds("[a</details> b](u)\n"), ["text a</details> b"]);
        // Of a section shown as text, in the middle of a line: text too.
        let text =
            "a <details><summary>b</summary>c</details> d</details>\n\n<details>\n\ne</details>\n";
        assert_eq!(
            kinds(text),
            [
                "text a <details><summary>b</summary>c</details> d",
                "end",
                "details Details",
                "text e",
                "end"
            ]
        );
        // One in a table cell is not of the text after the table.
        assert_eq!(
            kinds("a <details>|b\n-|-\n\nc</details>\n"),
            ["text", "text c", "end"]
        );
        // After text shown as is, once its block ends.
        let open = "<pre>\n</pre/>\n\n<details>\n\na";
        assert_eq!(kinds(open), [format!("html {open}")]);
        for tag in ["pre", "script", "style"] {
            let text = format!("<{tag}>\n<details>\n</{tag}></details>\n\nb\n");
            let raw = format!("html <{tag}>\n<details>\n</{tag}>");
            assert_eq!(kinds(&text), [&raw, "end", "text b"]);
        }
    }

    /// `<summary>` not right after `<details>`.
    #[test]
    fn titles_further_down() {
        let titles = |text: &str| {
            let doc = parse(text);
            let title = |s: &Section| doc.block(s.ix).unwrap().block.inlines.text.to_string();
            let titles: Vec<_> = doc.sections().iter().map(title).collect();
            titles
        };
        for text in [
            "<details>\n\n<summary>Title</summary>\n\nbody\n\n</details>\n",
            "<details>\n<!-- c -->\n<summary>Title</summary>\n\nbody\n\n</details>\n",
            "<details>\n\n<!-- c -->\n\n<summary>Title</summary>\n\nbody\n\n</details>\n",
            "<details><summary>\n\n## Title\n\n</summary>\n\nbody\n\n</details>\n",
            "<details>\n\n<summary>\n\nTitle</summary>\n\nbody\n\n</details>\n",
        ] {
            assert_eq!(titles(text), ["Title"], "{text}");
        }
        for text in [
            "<details>\n\nbody\n\n<summary>No</summary>\n\n</details>\n",
            "<details>\n\na\n\nb\n\n</summary>\n",
            "<details>\n",
        ] {
            assert_eq!(titles(text), ["Details"], "{text}");
        }
    }

    /// `<sup>` and `<sub>` closed in the wrong order: no crash.
    #[test]
    fn crossed_scripts_in_a_title() {
        let text = "<details><summary><sup>ab<sub>c</sup>d</sub></summary>";
        let parsed = crate::parse(text);
        assert_eq!(&*parsed.block(0).unwrap().inlines.text, "ᵃᵇᶜd");
    }

    #[test]
    fn comments_have_nothing_to_show() {
        for text in ["<!-- a -->\n", "<!-- a --> <!--\n\nb -->\n", "<!-- open\n"] {
            assert!(parse(text).block(0).unwrap().is_blank(), "{text}");
        }
        for text in [
            "<!--> b\n",
            "<!---> b\n",
            "<!-- a --> b\n",
            "<div>\n",
            "`<!-- a -->`\n",
            "para\n",
        ] {
            assert!(!parse(text).block(0).unwrap().is_blank(), "{text}");
        }
        // Inside a text.
        assert_eq!(kinds("a <!-- b --> c\n"), ["text a  c"]);
    }

    /// Each piece's source range is where it is written, in quotes too.
    #[test]
    fn pieces_have_their_source() {
        let text = "> <details>\n> <summary>A</summary>\n> raw\n> </details>\n";
        let source: Vec<_> = parse(text)
            .blocks()
            .map(|b| text[b.range].to_string())
            .collect();
        assert_eq!(
            source,
            ["<details>\n> <summary>A</summary>", "raw", "</details>\n"]
        );
    }
}
