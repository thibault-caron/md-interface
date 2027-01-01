//! Where the drawn text comes from in the source: Visual mode puts the cursor
//! where the user clicks, and draws it where it is in the source.
//!
//! Most of a text is copied as is, so [`Inlines`] keeps only the [`Piece`]s
//! where that breaks: after markup (`**`), for text written another way
//! (`&amp;`, a footnote's `¹`). Offsets are relative to the block's start,
//! so moving a block changes nothing; a text copied whole from there (most
//! paragraphs) keeps none.

use std::ops::Range;

use crate::{
    Parsed,
    blocks::small,
    model::{BlockKind, Inlines, InlinesBuf},
    selection::TextPos,
};

/// A stretch of text, up to the next piece's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Piece {
    /// Where it starts in the text.
    pub(crate) text: u32,
    /// Where it starts in the source.
    pub(crate) source: u32,
    /// Source bytes it stands for, if written another way there; 0: copied
    /// byte for byte (a line break may be drawn as a space).
    pub(crate) replaced: u32,
}

/// What a text being added comes from, in source bytes.
#[derive(Clone, Debug)]
pub(crate) enum Origin {
    /// Copied from here on.
    Copied(usize),
    /// Written another way.
    Replaced(Range<usize>),
}

impl Origin {
    /// For `len` bytes of text that the parser says come from `range`.
    pub(crate) fn range(range: Range<usize>, len: usize) -> Self {
        match range.len() == len {
            true => Self::Copied(range.start),
            false => Self::Replaced(range),
        }
    }
}

/// At a place where markup is hidden (`a |**b**`), which side of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// Right after the character before.
    Before,
    /// Right before the character after.
    After,
}

impl Piece {
    fn new(text: usize, from: Origin) -> Self {
        let (source, replaced) = match from {
            Origin::Copied(at) => (at, 0),
            // Never 0, which means copied.
            Origin::Replaced(range) => (range.start, range.len().max(1)),
        };
        Self {
            text: small(text),
            source: small(source),
            replaced: small(replaced),
        }
    }

    /// The source of byte `at` of the text; this piece's text ends at `end`.
    fn source_at(&self, at: usize, end: usize) -> usize {
        let inside = at - self.text as usize;
        self.source as usize
            + match self.replaced {
                0 => inside,
                n if at >= end && inside > 0 => n as usize,
                _ => 0,
            }
    }
}

/// Of the piece that byte `at` is in. `pieces` start at 0.
fn piece_ix(pieces: &[Piece], at: usize) -> usize {
    pieces
        .partition_point(|p| p.text as usize <= at)
        .saturating_sub(1)
}

/// Where byte `at` of a text made of `pieces` is in the source.
pub(crate) fn source_of(pieces: &[Piece], at: usize) -> usize {
    pieces.get(piece_ix(pieces, at)).map_or(0, |p| {
        p.source as usize + at.saturating_sub(p.text as usize)
    })
}

impl InlinesBuf {
    /// Notes where the text about to be added comes from.
    pub(crate) fn note(&mut self, from: Origin) {
        let at = self.text.len();
        if let (Some(last), Origin::Copied(source)) = (self.pieces.last(), &from)
            && last.replaced == 0
            && last.source as usize + at - last.text as usize == *source
        {
            return; // Goes on.
        }
        self.pieces.push(Piece::new(at, from));
    }

    /// The text `start..end` is being removed, and what follows it is now
    /// `raised` (one character for one), if given. Before the change:
    /// `content` is the text after `end`.
    pub(crate) fn pieces_removed(
        &mut self,
        Range { start, end }: Range<usize>,
        content: &str,
        raised: Option<&str>,
    ) {
        let first = self.pieces.partition_point(|p| (p.text as usize) < start);
        let old = self.pieces.split_off(first);
        // The piece at `end` may start before it, even before `start`.
        let before = self.pieces.last().copied();
        let all: Vec<Piece> = before.into_iter().chain(old).collect();
        if content.is_empty() || all.is_empty() {
            return;
        }
        let from_at = |at: usize| {
            let p = all[piece_ix(&all, at)];
            match p.replaced {
                0 => Origin::Copied(p.source as usize + at - p.text as usize),
                n => Origin::Replaced(p.source as usize..(p.source + n) as usize),
            }
        };
        let Some(raised) = raised else {
            self.pieces.push(Piece::new(start, from_at(end)));
            let later = all.iter().filter(|p| p.text as usize > end);
            self.pieces.extend(later.map(|p| Piece {
                text: p.text - small(end - start),
                ..*p
            }));
            return;
        };
        let mut to = start;
        for ((at, c), r) in content.char_indices().zip(raised.chars()) {
            let from = match from_at(end + at) {
                Origin::Copied(source) => {
                    Origin::range(source..source + c.len_utf8(), r.len_utf8())
                }
                replaced => replaced,
            };
            self.pieces.push(Piece::new(to, from));
            to += r.len_utf8();
        }
    }

    /// For a text cut out of another: `outer` tells where that one comes
    /// from.
    pub(crate) fn through(mut self, outer: &[Piece]) -> Self {
        self.drop_cut_pieces();
        let inner = std::mem::take(&mut self.pieces);
        for (i, p) in inner.iter().enumerate() {
            let (text, start) = (p.text as usize, p.source as usize);
            if p.replaced > 0 {
                let last = start + p.replaced as usize - 1;
                let range = source_of(outer, start)..source_of(outer, last) + 1;
                self.pieces.push(Piece::new(text, Origin::Replaced(range)));
                continue;
            }
            let end = inner
                .get(i + 1)
                .map_or(self.text.len(), |n| n.text as usize);
            // Cut where the outer one is.
            let first = piece_ix(outer, start);
            let last = outer.partition_point(|o| (o.text as usize) < start + (end - text));
            for o in outer.get(first..last).unwrap_or_default() {
                let inside = start.saturating_sub(o.text as usize);
                self.pieces.push(Piece {
                    text: small(text + (o.text as usize).saturating_sub(start)),
                    source: match o.replaced {
                        0 => o.source + small(inside),
                        _ => o.source,
                    },
                    replaced: o.replaced,
                });
            }
        }
        self
    }

    /// Those past the end of the text, which may have been cut off.
    fn drop_cut_pieces(&mut self) {
        let end = small(self.text.len());
        let kept = self.pieces.partition_point(|p| p.text < end);
        self.pieces.truncate(kept.max(1)); // An empty text may have a place.
    }

    /// The pieces to keep, relative to `block`, the block's start.
    pub(crate) fn pieces_from(&mut self, block: usize) -> Box<[Piece]> {
        self.drop_cut_pieces();
        for p in &mut self.pieces {
            debug_assert!(p.source as usize >= block, "text from before its block");
            p.source = p.source.saturating_sub(small(block));
        }
        match self.pieces[..] {
            [
                Piece {
                    source: 0,
                    replaced: 0,
                    ..
                },
            ] => Box::default(),
            _ => self.pieces[..].into(),
        }
    }
}

impl Inlines {
    /// The pieces: one from the block's start if none is kept.
    fn pieces(&self) -> &[Piece] {
        const WHOLE: &[Piece] = &[Piece {
            text: 0,
            source: 0,
            replaced: 0,
        }];
        match self.pieces.is_empty() {
            true => WHOLE,
            false => &self.pieces,
        }
    }

    /// The stretches of the text, each with its source from the block's
    /// start: of the same length if copied.
    pub(crate) fn stretches(&self) -> impl Iterator<Item = (Range<usize>, Range<usize>)> {
        let pieces = self.pieces();
        let ends = pieces.iter().skip(1).map(|p| p.text as usize);
        pieces
            .iter()
            .zip(ends.chain([self.text.len()]))
            .map(|(p, end)| {
                let (text, source) = (p.text as usize..end, p.source as usize);
                let len = match p.replaced {
                    0 => text.len(),
                    n => n as usize,
                };
                (text, source..source + len)
            })
    }

    /// Whether byte `source`, from the block's start, is in the text as it is.
    pub(crate) fn copies(&self, source: usize) -> bool {
        let pieces = self.pieces();
        let after = pieces.partition_point(|p| p.source as usize <= source);
        let end = pieces
            .get(after)
            .map_or(self.text.len(), |n| n.text as usize);
        after.checked_sub(1).is_some_and(|ix| {
            let p = pieces[ix];
            p.replaced == 0 && source - (p.source as usize) < end - p.text as usize
        })
    }

    /// Where byte `at` of the text is in the source, from the block's start.
    /// In a text written another way (`&amp;`): its start.
    pub fn source_at(&self, at: usize, side: Side) -> usize {
        let at = at.min(self.text.len());
        let pieces = self.pieces();
        let ix = match side {
            Side::Before => piece_ix(pieces, at.saturating_sub(1)),
            Side::After => piece_ix(pieces, at),
        };
        let next = pieces.get(ix + 1);
        let end = next.map_or(self.text.len(), |n| n.text as usize);
        pieces[ix].source_at(at, end)
    }

    /// The place in the text for byte `source` of the source, from the
    /// block's start. In hidden markup: where it would be.
    pub fn text_at(&self, source: usize) -> usize {
        let pieces = self.pieces();
        let after = pieces.partition_point(|p| p.source as usize <= source);
        let Some(p) = after.checked_sub(1).map(|ix| &pieces[ix]) else {
            return 0;
        };
        let next = pieces.get(after);
        let end = next.map_or(self.text.len(), |n| n.text as usize);
        let inside = source - p.source as usize;
        match p.replaced {
            0 => (p.text as usize + inside).min(end),
            n if inside >= n as usize => end,
            _ => p.text as usize,
        }
    }
}

impl Parsed {
    /// Where a place in the drawn text is in the source. `None`: no such
    /// block or cell.
    pub fn source_of(&self, pos: TextPos, side: Side) -> Option<usize> {
        let block = self.block(pos.block)?;
        let text = block.text(pos.cell)?;
        Some(block.range.start + text.source_at(pos.offset, side))
    }

    /// The address of the link at `pos`, or that ends there; not a footnote's.
    pub fn link_at(&self, pos: TextPos) -> Option<String> {
        let block = self.block(pos.block)?;
        let mut links = block.text(pos.cell)?.links.iter();
        let touches = |r: &Range<usize>| r.start <= pos.offset && pos.offset <= r.end;
        let link = links.find(|l| !l.footnote && touches(&l.range))?;
        Some(link.url.to_string())
    }

    /// The place in the drawn text for byte `offset` of the source: in
    /// hidden markup, where it would be. `None`: nothing is drawn.
    pub fn text_pos_at(&self, offset: usize) -> Option<TextPos> {
        let ix = self.block_ix_at(offset);
        let block = self.block(ix).filter(|b| b.range.start <= offset);
        // Right at the end of the one before: a list item's range stops
        // before its line break.
        let before = || self.block(ix.checked_sub(1)?);
        let block = match block {
            Some(block) => block,
            None => match before().filter(|b| b.range.end == offset) {
                Some(block) => block,
                None => self.block(ix)?,
            },
        };
        let inside = offset.saturating_sub(block.range.start);
        if !block.properties().is_empty() {
            let starts = |t: &Inlines| t.source_at(0, Side::After) <= inside;
            let before = block.texts().enumerate().take_while(|(_, t)| starts(t));
            let (cell, text) = before.last().or_else(|| block.texts().enumerate().next())?;
            return Some(TextPos::new(block.ix, cell, text.text_at(inside)));
        }
        // The last text that starts before it: in a table, of the row there.
        let (first, cells) = match &block.kind {
            BlockKind::Table(table) => {
                let starts = |row: &Vec<Inlines>| {
                    let first = row.first();
                    first.is_none_or(|t| t.source_at(0, Side::After) <= inside)
                };
                let row = table.rows.partition_point(starts).saturating_sub(1);
                let columns = table.rows.first()?.len();
                (row * columns, columns)
            }
            _ => (0, 1),
        };
        let mut found = (first, block.text(first)?);
        for cell in first + 1..first + cells {
            let Some(text) = block.text(cell) else {
                break;
            };
            let start = text.source_at(0, Side::After);
            // A cell the row does not have is at the row's end: the text
            // that ends there is the one before.
            let before: &Inlines = found.1;
            let missing = text.text.is_empty()
                && !before.text.is_empty()
                && before.source_at(before.text.len(), Side::Before) == start;
            if start > inside || missing {
                break;
            }
            found = (cell, text);
        }
        let (cell, text) = found;
        Some(TextPos::new(block.ix, cell, text.text_at(inside)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse;

    /// The texts of `source`, each with its pieces: the text, and the source
    /// it stands for if that is not the same.
    fn pieces(source: &str) -> Vec<String> {
        let mut out = Vec::new();
        for b in parse(source).blocks() {
            for t in b.texts() {
                let ends = t.pieces().iter().skip(1).map(|p| p.text as usize);
                let all: Vec<String> = t
                    .pieces()
                    .iter()
                    .zip(ends.chain([t.text.len()]))
                    .map(|(p, end)| {
                        let shown = &t.text[p.text as usize..end];
                        let from = b.range.start + p.source as usize;
                        let len = match p.replaced {
                            0 => shown.len(),
                            n => n as usize,
                        };
                        match &source[from..from + len] {
                            s if s == shown => s.to_string(),
                            s => format!("{shown}<-{s}"),
                        }
                    })
                    .collect();
                out.push(all.join("|"));
            }
        }
        out
    }

    #[test]
    fn links_by_place() {
        let source = "a [b](u) c <http://x>\n";
        let parsed = parse(source);
        let at = |what: &str| {
            let at = source.find(what).unwrap();
            parsed.link_at(parsed.text_pos_at(at).unwrap())
        };
        assert_eq!(at("b]").as_deref(), Some("u"));
        assert_eq!(at("u)").as_deref(), Some("u"), "in its address");
        assert_eq!(at("ttp").as_deref(), Some("http://x"));
        assert_eq!(at("c <"), None);
    }

    #[test]
    fn plain_texts_keep_nothing() {
        for text in ["one two\nthree\n", "- item\n", "a [b\n"] {
            let parsed = parse(text);
            let kept = &parsed.block(0).unwrap().inlines.pieces;
            assert!(kept.is_empty(), "{text:?}: {kept:?}");
        }
    }

    #[test]
    fn hidden_markup_is_skipped() {
        assert_eq!(pieces("# Title #\n"), ["Title"]);
        assert_eq!(pieces("a **b *c*** d\n"), ["a |b |c| d"]);
        assert_eq!(pieces("[a](u) <http://x>\n"), ["a| |http://x"]);
        assert_eq!(pieces("a\\*b\n"), ["a|*<-\\*|b"]);
        assert_eq!(pieces("a  \nb\\\nc\n"), ["a|\n<-  \n|b|\n<-\\\n|c"]);
        assert_eq!(pieces("> a\n> b\n"), ["a <-a\n|b"]);
        assert_eq!(pieces("a ![i *j*](p.png)\n"), ["a |i |j"]);
    }

    #[test]
    #[cfg(feature = "gfm")]
    fn text_written_another_way() {
        assert_eq!(pieces("a &amp; b\n"), ["a |&<-&amp;| b"]);
        assert_eq!(pieces("a[^1].\n\n[^1]: n\n"), ["a|¹<-[^1]|.", "n"]);
        assert_eq!(pieces("a<br>b\n"), ["a|\n<-<br>|b"]);
    }

    #[test]
    #[cfg(feature = "gfm")]
    fn code() {
        assert_eq!(pieces("`a` `` b` ``\n"), ["a| |b`"]);
        assert_eq!(pieces("> `a\n> b`\n"), ["a <-a\n|b"]);
        assert_eq!(pieces("|a|\n|-|\n|`b\\|c`|\n"), ["a", "b||c"]);
        assert_eq!(pieces("- ```\n  x\n  y\n  ```\n"), ["", "x\n|y"]);
        assert_eq!(pieces("    x\n    y\n"), ["x\n|y"]);
    }

    #[test]
    #[cfg(feature = "html")]
    fn tags() {
        assert_eq!(pieces("a <kbd>K *b*</kbd> c\n"), ["a |K |b| c"]);
        assert_eq!(pieces("x<sup>12</sup>y\n"), ["x|¹<-1|²<-2|y"]);
        assert_eq!(pieces("<sup>a &amp;</sup>y\n"), ["a |&<-&amp;|y"]);
        assert_eq!(
            pieces("> <details>\n> <summary>A  <b>&lt;b\n> c</b></summary>\n"),
            ["A |<<-&lt;|b <-b\n|c"]
        );
        assert_eq!(pieces("<details>\n"), ["Details<-<details>"]);
    }

    #[test]
    #[cfg(feature = "gfm")]
    fn both_sides_and_back() {
        let source = "x\n\n- a **b** &amp;\n\n| c | |\n|---|---|\n| | d |\n";
        let parsed = parse(source);
        let at = |s: &str| source.find(s).unwrap();
        let pos = |offset| TextPos::new(1, 0, offset);
        let of = |p, side| parsed.source_of(p, side).unwrap();
        assert_eq!(of(pos(2), Side::Before), at("**b"));
        assert_eq!(of(pos(2), Side::After), at("b**"));
        assert_eq!(of(pos(3), Side::Before), at("** &"));
        // The end of `&`.
        assert_eq!(of(pos(5), Side::After), at("&amp;") + 5);
        assert_eq!(parsed.text_pos_at(at("**b") + 1), Some(pos(2)));
        assert_eq!(parsed.text_pos_at(at("b**")), Some(pos(2)));
        assert_eq!(parsed.text_pos_at(at("amp;")), Some(pos(4)));
        // Empty cells have a place too.
        let cell = |cell| TextPos::new(2, cell, 0);
        assert_eq!(of(cell(2), Side::After), at("| | d") + 2);
        assert_eq!(of(cell(3), Side::After), at("d |"));
        assert_eq!(parsed.text_pos_at(at("d |")), Some(cell(3)));
        assert_eq!(parsed.source_of(TextPos::new(9, 0, 0), Side::After), None);
    }

    #[test]
    fn empty_headings_and_items_have_a_place() {
        for (source, at) in [("## \n", 3), ("#\n", 1), ("- \n- b\n", 2), ("> 1.\n", 4)] {
            let parsed = parse(source);
            let pos = TextPos::default();
            assert_eq!(parsed.source_of(pos, Side::Before), Some(at), "{source:?}");
            assert_eq!(parsed.text_pos_at(at), Some(pos), "{source:?}");
        }
    }

    /// Pieces are in order, inside their block, and copied ones are copies.
    fn check(source: &str) {
        for b in parse(source).blocks() {
            for (cell, t) in b.texts().enumerate() {
                assert_eq!(b.text(cell), Some(t), "{source:?}");
                let pieces = t.pieces();
                assert_eq!(pieces[0].text, 0, "{source:?}");
                let mut before = 0;
                for (i, p) in pieces.iter().enumerate() {
                    let end = pieces.get(i + 1).map_or(t.text.len(), |n| n.text as usize);
                    let shown = &t.text[p.text as usize..end];
                    let from = b.range.start + p.source as usize;
                    let what = || format!("{source:?}: {:?} {pieces:?}", t.text);
                    assert!(from >= before, "{}", what());
                    // 1 may be 0: spaces the parser makes up.
                    before = from + (p.replaced as usize).saturating_sub(1);
                    if p.replaced > 0 || t.text.is_empty() {
                        assert!(from + p.replaced as usize <= b.range.end, "{}", what());
                        continue;
                    }
                    let copied = source.get(from..from + shown.len());
                    let same = copied.is_some_and(|c| {
                        let space = |c: char| if c.is_ascii_whitespace() { ' ' } else { c };
                        c.chars().map(space).eq(shown.chars().map(space))
                    });
                    assert!(same, "{} {shown:?} {copied:?}", what());
                    before = before.max(from + shown.len());
                }
            }
        }
    }

    #[test]
    fn random_texts_are_copied_from_where_they_say() {
        const PARTS: &[&str] = &[
            "a",
            " ",
            "  ",
            "\n",
            "\n\n",
            "\r\n",
            "\t",
            "é日",
            "*",
            "**",
            "`",
            "``",
            "\\",
            "\\*",
            "&amp;",
            "&nbsp;",
            "# ",
            "> ",
            "- ",
            "1. ",
            "    ",
            "```\n",
            "~~",
            "[",
            "]",
            "(u)",
            "![",
            "<http://x>",
            "<a@b.c>",
            "|",
            "\n|-|-|\n",
            "\\|",
            "<br>",
            "<kbd>",
            "</kbd>",
            "<sup>",
            "</sup>",
            "<a id=x>",
            "</a>",
            "[^1]",
            "\n\n[^1]: ",
            "<!-- c -->",
            "<details>",
            "<summary>",
            "</summary>",
            "</details>",
            "<b>",
            "</b>",
            "<div>\n",
            "---\n",
        ];
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        let mut below = |n: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 11) as usize % n
        };
        for _ in 0..30_000 {
            let n = 2 + below(14);
            let text: String = (0..n).map(|_| PARTS[below(PARTS.len())]).collect();
            check(&text);
        }
    }
}
