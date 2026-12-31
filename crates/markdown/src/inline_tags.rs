//! `<kbd>`, `<sub>`, `<sup>` and `<a id>` in a text (feature `html`). An
//! opening tag is first added as written; its closing tag, if it comes,
//! removes it and styles what is between. So a tag never closed stays text.

use std::{borrow::Cow, ops::Range};

use crate::model::{Inlines, InlinesBuf, Span, Style};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tag {
    Kbd,
    Sub,
    Sup,
    /// `<a id="...">` without `href`: a target, nothing to show.
    Target,
    /// Another `<a>`, shown as written, and so is its `</a>`.
    Anchor,
}

/// A tag not closed yet.
pub(crate) struct OpenTag {
    tag: Tag,
    /// Its bytes in the text (none for a `Target`).
    at: Range<usize>,
}

/// Open tags remembered in one text; the oldest are forgotten (they stay
/// text). Bounds the work on `<kbd><kbd><kbd>...`.
const MAX_OPEN: usize = 16;

/// Longer than this (in characters), raised letters are hard to read.
const MAX_SCRIPT: usize = 12;

const SUP: (&str, &str) = (
    "0123456789+-=()abcdefghijklmnoprstuvwxyzABDEGHIJKLMNOPRTUW",
    "⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻⁼⁽⁾ᵃᵇᶜᵈᵉᶠᵍʰⁱʲᵏˡᵐⁿᵒᵖʳˢᵗᵘᵛʷˣʸᶻᴬᴮᴰᴱᴳᴴᴵᴶᴷᴸᴹᴺᴼᴾᴿᵀᵁᵂ",
);
const SUB: (&str, &str) = (
    "0123456789+-=()aehijklmnoprstuvx",
    "₀₁₂₃₄₅₆₇₈₉₊₋₌₍₎ₐₑₕᵢⱼₖₗₘₙₒₚᵣₛₜᵤᵥₓ",
);

fn swap(c: char, from: &str, to: &str) -> Option<char> {
    let i = from.chars().position(|f| f == c)?;
    to.chars().nth(i)
}

/// `text` in Unicode's raised or lowered characters, one for one; `None`
/// if some have none.
fn script(text: &str, (from, to): (&str, &str)) -> Option<String> {
    if text.chars().nth(MAX_SCRIPT).is_some() {
        return None;
    }
    text.chars()
        .map(|c| match c {
            ' ' | ',' | '.' => Some(c),
            c => swap(c, from, to),
        })
        .collect()
}

impl InlinesBuf {
    /// `tag` was opened; its text, if shown, starts at `at` and was added.
    pub(crate) fn open_tag(&mut self, tag: Tag, at: usize) {
        if self.tags.len() == MAX_OPEN {
            self.tags.remove(0);
        }
        let at = at..self.text.len();
        self.tags.push(OpenTag { tag, at });
    }

    /// Closes the last open `tag` (`Anchor`: or `Target`). `false`: the closing tag
    /// is to be shown as written. Text before `fixed` must not change
    /// after it was added: someone holds positions there.
    pub(crate) fn close_tag(&mut self, closed: Tag, fixed: usize) -> bool {
        let Some(i) = self
            .tags
            .iter()
            .rposition(|t| t.tag == closed || (t.tag, closed) == (Tag::Target, Tag::Anchor))
        else {
            return false;
        };
        // Those opened in it stay text.
        let OpenTag { tag, at } = self.tags.drain(i..).next().expect("found");
        match tag {
            Tag::Target => true,
            Tag::Anchor => false,
            _ if at.start < fixed => false,
            _ => {
                self.render(tag, at);
                true
            }
        }
    }

    /// Removes the text `at` and shows all that follows as in `tag`.
    pub(crate) fn render(&mut self, tag: Tag, at: Range<usize>) {
        let Range { start, end } = at;
        let content = self.text.split_off(end);
        self.text.truncate(start);
        let raised = match tag {
            Tag::Sup => script(&content, SUP),
            Tag::Sub => script(&content, SUB),
            _ => None,
        };
        let style = match (&raised, tag) {
            (Some(_), _) => Style::SCRIPT,
            (None, Tag::Kbd) => Style::KBD,
            (None, _) => Style::SMALL,
        };
        self.pieces_removed(start..end, &content, raised.as_deref());
        self.text.push_str(raised.as_deref().unwrap_or(&content));

        let moved = |pos: usize| match (pos.checked_sub(end), &raised) {
            (None, _) => pos.min(start),
            (Some(p), None) => start + p,
            (Some(p), Some(raised)) => {
                let n = content[..p].chars().count();
                let len: usize = raised.chars().take(n).map(char::len_utf8).sum();
                start + len
            }
        };
        let first = self.links.partition_point(|l| l.range.end <= start);
        for l in &mut self.links[first..] {
            l.range = moved(l.range.start)..moved(l.range.end);
        }
        // One around the tag only.
        self.links.retain(|l| !l.range.is_empty());
        let first = self.spans.partition_point(|s| s.range.end <= start);
        let old = self.spans.split_off(first);
        let mut add = |range: Range<usize>, style| {
            if !range.is_empty() {
                self.spans.push(Span { range, style });
            }
        };
        let mut from = start; // Styled up to here.
        for s in old {
            let (a, b) = (moved(s.range.start), moved(s.range.end));
            add(a..b.min(start), s.style);
            let a = a.max(start);
            if a < b {
                add(from..a, style);
                add(a..b, s.style | style);
                from = b;
            }
        }
        add(from..self.text.len(), style);
    }
}

impl Inlines {
    /// The text without its HTML tags, raised and lowered characters
    /// (`<sup>2</sup>`) as they were written: what a heading's id is made
    /// of, on GitHub.
    pub fn written(&self) -> Cow<'_, str> {
        let mut scripts = self
            .spans
            .iter()
            .filter(|s| s.style.has(Style::SCRIPT) || s.style.has(Style::HTML))
            .peekable();
        if scripts.peek().is_none() {
            return Cow::Borrowed(&self.text);
        }
        let mut out = String::with_capacity(self.text.len());
        let mut from = 0;
        for s in scripts {
            out.push_str(&self.text[from..s.range.start]);
            let written = |c| {
                swap(c, SUP.1, SUP.0)
                    .or_else(|| swap(c, SUB.1, SUB.0))
                    .unwrap_or(c)
            };
            if s.style.has(Style::SCRIPT) {
                out.extend(self.text[s.range.clone()].chars().map(written));
            }
            from = s.range.end;
        }
        out.push_str(&self.text[from..]);
        Cow::Owned(out)
    }
}

#[cfg(test)]
mod table_tests {
    use super::*;

    #[test]
    fn tables_line_up() {
        for (from, to) in [SUP, SUB] {
            assert_eq!(from.chars().count(), to.chars().count());
            for c in from.chars() {
                assert_eq!(swap(swap(c, from, to).unwrap(), to, from), Some(c));
            }
        }
    }
}

#[cfg(all(test, feature = "html"))]
mod tests {
    use super::*;
    use crate::parse;

    /// The first block's text and spans (as their text).
    fn spans(text: &str) -> (String, Vec<(String, Style)>) {
        let doc = parse(text);
        let inlines = &doc.block(0).unwrap().block.inlines;
        let of = |s: &Span| (inlines.text[s.range.clone()].to_string(), s.style);
        (
            inlines.text.to_string(),
            inlines.spans.iter().map(of).collect(),
        )
    }

    fn text(source: &str) -> String {
        spans(source).0
    }

    #[test]
    fn keys_and_scripts() {
        let (t, s) = spans("Press <kbd>Ctrl</kbd>+<KBD>é</KBD>\n");
        assert_eq!(t, "Press Ctrl+é");
        assert_eq!(s, [("Ctrl".into(), Style::KBD), ("é".into(), Style::KBD)]);
        assert_eq!(
            text("H<sub>2</sub>O, x<sup>n+1</sup>, 2<sup>nd</sup>\n"),
            "H₂O, xⁿ⁺¹, 2ⁿᵈ"
        );
        // No such character, or too long: as written, but small.
        let (t, s) = spans("a<sub>q</sub> b<sup>a long note here</sup>\n");
        assert_eq!(t, "aq ba long note here");
        assert!(s.iter().all(|s| s.1 == Style::SMALL));
        // In a table cell.
        let doc = parse("| a |\n|---|\n| <kbd>x</kbd><sup>2</sup> |\n");
        let cell = doc.block(0).unwrap().block.texts().nth(1).unwrap().clone();
        assert_eq!(&*cell.text, "x²");
    }

    #[test]
    fn styles_and_links_inside() {
        let (t, s) = spans("**a <kbd>b *c*</kbd> d** e\n");
        assert_eq!(t, "a b c d e");
        let bold = Style::BOLD;
        assert_eq!(
            s,
            [
                ("a ".into(), bold),
                ("b ".into(), bold | Style::KBD),
                (
                    "c".into(),
                    Style::nested([bold, Style::ITALIC]) | Style::KBD
                ),
                (" d".into(), bold),
            ]
        );
        for source in [
            "<sup>1[2](u)</sup> 3\n",
            "x [<sup>2</sup>](u)\n",
            "[a <kbd>b](u) c</kbd>\n",
        ] {
            let doc = parse(source);
            let inlines = &doc.block(0).unwrap().block.inlines;
            let want = if source.starts_with("[a") {
                "a b"
            } else {
                "²"
            };
            assert_eq!(
                &inlines.text[inlines.links[0].range.clone()],
                want,
                "{source}"
            );
        }
    }

    /// Not closed, closed in the wrong order, or around half a link or an
    /// image: shown as written.
    #[test]
    fn unmatched_tags_stay_text() {
        for (source, want) in [
            ("a <kbd> b\n", "a <kbd> b"),
            ("a </sup> b\n", "a </sup> b"),
            ("<kbd>a<sup>2</kbd></sup>\n", "a<sup>2</sup>"),
            ("<kbd>a [b</kbd> c](u)\n", "<kbd>a b</kbd> c"),
            ("t <kbd>![x](y.png)</kbd>\n", "t <kbd>x</kbd>"),
            (
                "<u>a</u> <a href=\"x\">b</a>\n",
                "<u>a</u> <a href=\"x\">b</a>",
            ),
        ] {
            assert_eq!(text(source), want, "{source}");
        }
        // Many: no slow search, no crash.
        text(&"<kbd><sup>".repeat(20_000));
        text(&format!(
            "{}{}",
            "<kbd>".repeat(5_000),
            "</kbd>".repeat(5_000)
        ));
    }

    #[test]
    fn anchors_are_targets_not_text() {
        let source = "# Title\n\npara <a id=\"In-Text\"></a>end\n\n<a name='own'></a>\n\n<div id=block>\n\ntext\n\n- <a id=\"item\">x</a>\n\n## <a id=\"title\"></a>H<sub>2</sub>O\n";
        let doc = parse(source);
        let find = |a: &str| doc.find_anchor(a);
        assert_eq!(&*doc.block(1).unwrap().block.inlines.text, "para end");
        assert!(doc.block(2).unwrap().block.is_blank());
        assert_eq!(find("in-text"), Some(1));
        assert_eq!(find("own"), Some(2));
        assert_eq!(find("block"), Some(3));
        assert_eq!(find("item"), Some(5));
        assert_eq!(&*doc.block(5).unwrap().block.inlines.text, "x");
        // A heading wins; its id is as on GitHub.
        assert_eq!(find("title"), Some(0));
        assert_eq!(find("h2o"), Some(6));
        assert_eq!(find("none"), None);
        assert_eq!(
            parse("a\n\nb <img id=\"x\" src=\"a.png\"> c\n").find_anchor("x"),
            Some(1)
        );
        // Not in code or comments.
        assert_eq!(
            parse("`<a id=\"x\">`\n\n<!-- <a id=\"x\"> -->\n").find_anchor("x"),
            None
        );
        // A `<br>` or a no-break space is there to take room.
        assert!(!parse("a\n\n&nbsp;\n").block(1).unwrap().block.is_blank());
    }
}
