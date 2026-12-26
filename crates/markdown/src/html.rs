//! The few HTML tags we render (feature `html`), found by a small scanner
//! in the HTML blocks pulldown-cmark gives; everything else stays text.
//!
//! `<details>` / `</details>` become blocks of their own
//! ([`BlockKind::Details`], [`BlockKind::DetailsEnd`]) among the others, as
//! brackets: a block does not know which section it is in, so its parse
//! does not depend on tags far above it, and an edit in a section re-parses
//! as little as anywhere. [`Parsed::sections`] pairs them for the views.

use std::ops::Range;

use crate::{
    Parsed,
    inline_tags::Tag as Inlined,
    model::{BlockKind, Inlines, InlinesBuf, Style},
};

/// A part of an HTML block, with its bytes in the block's text.
pub(crate) type Piece = (Range<usize>, BlockKind, Inlines);

/// Cuts an HTML block's `text` at its `<details>` tags. `None` if it has
/// none, or holds text to show as is (`<pre>`, `<script>`, `<?`...).
pub(crate) fn split(text: &str) -> Option<Vec<Piece>> {
    if !has_tags(text) {
        return None;
    }
    let mut pieces: Vec<Piece> = Vec::new();
    let mut from = 0; // After the last tag.
    let mut found = false;
    let mut at = 0;
    while let Some((start, tag)) = next_tag(text, at) {
        at = start;
        if !is_any(tag.name, &["details"]) {
            at += tag.len;
            continue;
        }
        found = true;
        push_raw(&mut pieces, text, from..at);
        at += tag.len;
        if tag.closing {
            pieces.push((start..at, BlockKind::DetailsEnd, Inlines::default()));
        } else {
            let (len, title) = summary(&text[at..]);
            at += len;
            let kind = BlockKind::Details {
                open: tag.has_attribute("open"),
            };
            pieces.push((start..at, kind, title));
        }
        from = at;
    }
    push_raw(&mut pieces, text, from..text.len());
    found.then_some(pieces)
}

/// Whether the tags in an HTML block's `text` are to be read: not when it
/// is text to show as is.
fn has_tags(text: &str) -> bool {
    let start = text.trim_start();
    // `<?...?>`, `<!X...>`, `<![CDATA[...]]>`: no tags inside.
    let other = start.starts_with("<?") || (start.starts_with("<!") && !start.starts_with("<!--"));
    let first = tag_at(start).map(|t| t.name);
    cfg!(feature = "html")
        && !other
        && !first.is_some_and(|n| is_any(n, &["pre", "script", "style", "textarea"]))
}

/// The first tag from byte `at` on, out of comments, and where it starts.
fn next_tag(text: &str, mut at: usize) -> Option<(usize, Tag<'_>)> {
    loop {
        at += text[at..].find('<')?;
        let rest = &text[at..];
        if let Some(len) = comment_len(rest) {
            at += len;
        } else if let Some(tag) = tag_at(rest) {
            return Some((at, tag));
        } else {
            at += 1;
        }
    }
}

/// The ids in an HTML block's `text`, with where their tags start.
pub(crate) fn targets(text: &str) -> Vec<(usize, Box<str>)> {
    let mut out = Vec::new();
    if !has_tags(text) {
        return out;
    }
    let mut at = 0;
    while let Some((start, tag)) = next_tag(text, at) {
        out.extend(tag.id().map(|id| (start, id)));
        at = start + tag.len;
    }
    out
}

/// What an inline tag is to us.
pub(crate) struct InlineHtml {
    pub(crate) kind: Inline,
    /// The anchor it is the target of.
    pub(crate) id: Option<Box<str>>,
}

pub(crate) enum Inline {
    /// Shown as written.
    Raw,
    Comment,
    Open(Inlined),
    /// Closes a tag that this tells.
    Close(fn(Inlined) -> bool),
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
    let is = |name| tag.name.eq_ignore_ascii_case(name);
    out.kind = match tag.closing {
        true if is("a") => Inline::Close(|t| matches!(t, Inlined::Target | Inlined::Anchor)),
        true if is("kbd") => Inline::Close(|t| t == Inlined::Kbd),
        true if is("sub") => Inline::Close(|t| t == Inlined::Sub),
        true if is("sup") => Inline::Close(|t| t == Inlined::Sup),
        false if tag.is_target() => Inline::Open(Inlined::Target),
        false if is("a") => Inline::Open(Inlined::Anchor),
        false if is("kbd") => Inline::Open(Inlined::Kbd),
        false if is("sub") => Inline::Open(Inlined::Sub),
        false if is("sup") => Inline::Open(Inlined::Sup),
        _ => Inline::Raw,
    };
    out
}

fn push_raw(pieces: &mut Vec<Piece>, text: &str, range: Range<usize>) {
    let raw = &text[range.clone()];
    let shown = raw.trim();
    if shown.is_empty() {
        return;
    }
    let start = range.start + (raw.len() - raw.trim_start().len());
    let mut inlines = InlinesBuf::default();
    inlines.push(shown, Style::PLAIN);
    let range = start..start + shown.len();
    pieces.push((range, BlockKind::Html, inlines.finish()));
}

/// The `<summary>` that `text` starts with (after spaces): its length and
/// title. `Details`, as in browsers, if there is none.
fn summary(text: &str) -> (usize, Inlines) {
    let at = text.len() - text.trim_start().len();
    let tag = tag_at(&text[at..]).filter(|t| !t.closing && is_any(t.name, &["summary"]));
    let (end, title) = match tag {
        None => (0, InlinesBuf::default()),
        Some(tag) => title(text, at + tag.len),
    };
    if title.text.trim().is_empty() {
        let mut title = InlinesBuf::default();
        title.push("Details", Style::PLAIN);
        return (end, title.finish());
    }
    (end, title.finish())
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
                if is_any(tag.name, &["summary"]) {
                    break;
                }
                let open = |(n, ..): &(&str, Style, usize)| n.eq_ignore_ascii_case(tag.name);
                if let Some(i) = styles.iter().rposition(open) {
                    let (_, _, from) = styles.remove(i);
                    match () {
                        _ if is_any(tag.name, &["sub"]) => out.render(Inlined::Sub, from..from),
                        _ if is_any(tag.name, &["sup"]) => out.render(Inlined::Sup, from..from),
                        _ => {}
                    }
                }
            } else if is_any(tag.name, &["br"]) {
                push_text(&mut out, " ", Style::PLAIN);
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
            push_text(&mut out, &unescape(&rest[..len]), style);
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
fn push_text(out: &mut InlinesBuf, s: &str, style: Style) {
    let mut spaced = out.text.is_empty() || out.text.ends_with(' ');
    let mut text = String::with_capacity(s.len());
    for c in s.chars() {
        let space = c.is_ascii_whitespace();
        if !(space && spaced) {
            text.push(if space { ' ' } else { c });
        }
        spaced = space;
    }
    out.push(&text, style);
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

/// The common character references.
fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    // `&amp;` last: `&amp;lt;` is `&lt;`.
    [
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&#39;", "'"),
        ("&nbsp;", "\u{a0}"),
        ("&amp;", "&"),
    ]
    .iter()
    .fold(s.to_string(), |s, (from, to)| s.replace(from, to))
}

struct Tag<'a> {
    name: &'a str,
    closing: bool,
    attributes: &'a str,
    /// Bytes, `<` and `>` included.
    len: usize,
}

impl Tag<'_> {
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

    fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, value)| value)
    }

    fn has_attribute(&self, name: &str) -> bool {
        self.attribute(name).is_some()
    }

    /// What `#links` call it: its `id`, or the `name` of an `<a>`.
    fn id(&self) -> Option<Box<str>> {
        let name = || self.attribute("name").filter(|_| is_any(self.name, &["a"]));
        let id = self.attribute("id").or_else(name)?;
        (!self.closing && !id.is_empty()).then(|| unescape(id).into())
    }

    /// `<a id="x">`, not a link: nothing to show.
    fn is_target(&self) -> bool {
        is_any(self.name, &["a"]) && !self.has_attribute("href") && self.id().is_some()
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
    s.starts_with("<!--")
        .then(|| s[4..].find("-->").map_or(s.len(), |i| 4 + i + 3))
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
            (_, Some(tag)) if target && tag.closing && is_any(tag.name, &["a"]) => tag.len,
            _ => return rest.is_empty(),
        };
        rest = rest[len..].trim_start();
    }
}

/// A `<details>` section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Section {
    /// The index of its [`BlockKind::Details`] block, always shown.
    pub ix: usize,
    /// After its last block (its `DetailsEnd` included): `ix + 1..end` is
    /// hidden while it is closed.
    pub end: usize,
    /// `<details open>`.
    pub open: bool,
}

impl Parsed {
    /// The `<details>` sections, in order; nested ones come after the one
    /// they are in. One without its `</details>` runs to the end of the
    /// list item or quote it is in, or of the document. Cheap: reads only
    /// the parts of the document that have such tags.
    pub fn sections(&self) -> Vec<Section> {
        let mut out: Vec<Section> = Vec::new();
        let mut open: Vec<usize> = Vec::new(); // In `out`.
        for b in self.details() {
            match b.kind {
                BlockKind::Details { open: is_open } => {
                    open.push(out.len());
                    out.push(Section {
                        ix: b.ix,
                        end: usize::MAX,
                        open: is_open,
                    });
                }
                _ => {
                    if let Some(i) = open.pop() {
                        out[i].end = b.ix + 1;
                    }
                }
            }
        }
        for i in open {
            let from = self.block(out[i].ix).expect("a section's block");
            let inside = (from.depth, from.quote);
            out[i].end = match inside {
                (0, 0) => self.block_count(),
                (depth, quote) => self
                    .blocks_from(out[i].ix + 1)
                    .find(|b| {
                        // The next item of its list is outside too.
                        let item =
                            matches!(b.kind, BlockKind::ListItem(_) | BlockKind::Footnote(_));
                        b.depth < depth || b.quote < quote || (item && b.depth == depth)
                    })
                    .map_or(self.block_count(), |b| b.ix),
            };
        }
        out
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
                    BlockKind::Details { open: true } => "open",
                    BlockKind::Details { open: false } => "details",
                    BlockKind::DetailsEnd => "end",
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

    #[test]
    fn comments_have_nothing_to_show() {
        for text in ["<!-- a -->\n", "<!-- a --> <!--\n\nb -->\n", "<!-- open\n"] {
            assert!(parse(text).block(0).unwrap().is_blank(), "{text}");
        }
        for text in ["<!-- a --> b\n", "<div>\n", "`<!-- a -->`\n", "para\n"] {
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
