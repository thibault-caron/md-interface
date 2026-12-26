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
    model::{BlockKind, Inlines, InlinesBuf, Style},
};

/// A part of an HTML block, with its bytes in the block's text.
pub(crate) type Piece = (Range<usize>, BlockKind, Inlines);

/// Cuts an HTML block's `text` at its `<details>` tags. `None` if it has
/// none, or holds text to show as is (`<pre>`, `<script>`, `<?`...).
pub(crate) fn split(text: &str) -> Option<Vec<Piece>> {
    if !cfg!(feature = "html") {
        return None;
    }
    let start = text.trim_start();
    // `<?...?>`, `<!X...>`, `<![CDATA[...]]>`: no tags inside.
    if start.starts_with("<?") || (start.starts_with("<!") && !start.starts_with("<!--")) {
        return None;
    }
    let first = tag_at(start).map(|t| t.name);
    if first.is_some_and(|n| is_any(n, &["pre", "script", "style", "textarea"])) {
        return None;
    }
    let mut pieces: Vec<Piece> = Vec::new();
    let mut from = 0; // After the last tag.
    let mut found = false;
    let mut at = 0;
    while let Some(lt) = text[at..].find('<') {
        at += lt;
        if let Some(len) = comment_len(&text[at..]) {
            at += len;
            continue;
        }
        let Some(tag) = tag_at(&text[at..]) else {
            at += 1;
            continue;
        };
        if !is_any(tag.name, &["details"]) {
            at += tag.len;
            continue;
        }
        found = true;
        push_raw(&mut pieces, text, from..at);
        let start = at;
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

/// The styled text from `at` up to `</summary>` (or the end), and where
/// that ends. Tags other than the simple styles are dropped.
fn title(text: &str, mut at: usize) -> (usize, InlinesBuf) {
    let mut out = InlinesBuf::default();
    let mut styles: Vec<(&str, Style)> = Vec::new();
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
                let open = |(n, _): &(&str, Style)| n.eq_ignore_ascii_case(tag.name);
                if let Some(i) = styles.iter().rposition(open) {
                    styles.remove(i);
                }
            } else if is_any(tag.name, &["br"]) {
                push_text(&mut out, " ", Style::PLAIN);
            } else {
                styles.push((tag.name, style_of(tag.name)));
            }
        } else {
            // Up to the next `<`; one here is only text.
            let first = rest.chars().next().map_or(0, char::len_utf8);
            let len = rest[first..].find('<').map_or(rest.len(), |i| first + i);
            let style = styles.iter().fold(Style::PLAIN, |a, &(_, s)| a | s);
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
    } else if is_any(name, &["code", "kbd"]) {
        Style::CODE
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
    fn has_attribute(&self, name: &str) -> bool {
        // Values may hold spaces: only look outside quotes.
        let mut quote = None;
        let bare: String = self
            .attributes
            .chars()
            .map(|c| match quote {
                Some(q) => {
                    if c == q {
                        quote = None;
                    }
                    '_'
                }
                None if c == '"' || c == '\'' => {
                    quote = Some(c);
                    '_'
                }
                None => c,
            })
            .collect();
        bare.split(|c: char| c.is_ascii_whitespace() || c == '/')
            .filter_map(|a| a.split('=').next())
            .any(|a| a.eq_ignore_ascii_case(name))
    }
}

fn is_any(name: &str, names: &[&str]) -> bool {
    names.iter().any(|n| name.eq_ignore_ascii_case(n))
}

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
    for (i, c) in rest[name..].char_indices() {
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

/// Only comments and spaces: nothing to show.
pub(crate) fn is_comment(text: &str) -> bool {
    let mut rest = text.trim_start();
    if !cfg!(feature = "html") || rest.is_empty() {
        return false;
    }
    while let Some(len) = comment_len(rest) {
        rest = rest[len..].trim_start();
    }
    rest.is_empty()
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
                    BlockKind::Html if b.is_comment() => "comment",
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
            assert!(parse(text).block(0).unwrap().is_comment(), "{text}");
        }
        for text in ["<!-- a --> b\n", "<div>\n", "`<!-- a -->`\n", "para\n"] {
            assert!(!parse(text).block(0).unwrap().is_comment(), "{text}");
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
