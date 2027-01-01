//! The markup shown at the cursor (Visual mode): `**` around the bold text it
//! is in, a heading's `#`, a code block's fences. The block there is copied
//! with that markup as text ([`Parsed::revealed`]), so what works on drawn
//! text (moves, clicks, edits) needs to know nothing of it.

use std::ops::Range;

use crate::{
    Parsed, TextSource,
    model::{BlockKind, Inlines, InlinesBuf, MarkKind, Style},
    source_map::Origin,
};

/// The markup to show, in one text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reveal {
    pub block: usize,
    cell: usize,
    /// Source bytes from the block's start, in order.
    ranges: Vec<Range<usize>>,
}

impl Inlines {
    /// The source bytes the text leaves out, up to `len`, the block's.
    fn hidden(&self, len: usize) -> Vec<Range<usize>> {
        let mut out = Vec::new();
        let mut at = 0;
        for (_, source) in self.stretches() {
            if at < source.start {
                out.push(at..source.start);
            }
            at = at.max(source.end);
        }
        if at < len {
            out.push(at..len);
        }
        out
    }

    /// The backslashes of the escaped characters (`\*`, or a line break)
    /// that byte `at` touches: such a character stands for both.
    fn escapes(
        &self,
        at: usize,
        backslash: impl Fn(usize) -> bool,
    ) -> impl Iterator<Item = Range<usize>> {
        self.stretches()
            .filter(move |(text, s)| {
                text.len() == 1 && s.len() > 1 && (s.start..=s.end).contains(&at)
            })
            .filter(move |(_, s)| backslash(s.start))
            .map(|(_, s)| s.start..s.start + 1)
    }

    /// The text with the source `shown` (left out so far) in it.
    fn showing(&self, shown: &[Range<usize>], read: impl Fn(&Range<usize>) -> String) -> Inlines {
        let mut buf = InlinesBuf::default();
        let mut shown = shown.iter().peekable();
        // New places of the links' ends: where the text goes on after them.
        let mut starts: Vec<usize> = vec![0; self.links.len()];
        let mut ends = starts.clone();
        for (text, source) in self.stretches() {
            while let Some(r) = shown.next_if(|r| r.start < source.start) {
                buf.push(&read(r), Style::MARKUP, Origin::Copied(r.start));
            }
            let mut source = source;
            // An escaped character: its backslash, then itself.
            if let Some(r) = shown.next_if(|r| r.start == source.start && r.end < source.end) {
                buf.push(&read(r), Style::MARKUP, Origin::Copied(r.start));
                source.start = r.end;
            }
            let copied = text.len() == source.len();
            if text.is_empty() {
                buf.note(Origin::Copied(source.start));
            }
            let mut at = text.start;
            while at < text.end {
                let next = self.spans.partition_point(|s| s.range.end <= at);
                let (style, end) = match self.spans.get(next) {
                    Some(s) if s.range.start <= at => (s.style, s.range.end),
                    Some(s) => (Style::PLAIN, s.range.start),
                    None => (Style::PLAIN, text.end),
                };
                let end = end.min(text.end);
                let from = match copied {
                    true => Origin::Copied(source.start + at - text.start),
                    false => Origin::Replaced(source.clone()),
                };
                let new = buf.text.len();
                for (i, link) in self.links.iter().enumerate() {
                    if (at..end).contains(&link.range.start) {
                        starts[i] = new + link.range.start - at;
                    }
                    if link.range.end > at && link.range.end <= end {
                        ends[i] = new + link.range.end - at;
                    }
                }
                buf.push(&self.text[at..end], style, from);
                at = end;
            }
        }
        for r in shown {
            buf.push(&read(r), Style::MARKUP, Origin::Copied(r.start));
        }
        buf.links = self.links.to_vec();
        for (link, (start, end)) in buf.links.iter_mut().zip(starts.into_iter().zip(ends)) {
            link.range = start..end;
        }
        buf.finish(0, &mut Vec::new())
    }
}

/// The name of an HTML tag, and whether it closes one.
pub(crate) fn tag_name(tag: &str) -> Option<(bool, String)> {
    let rest = tag.strip_prefix('<')?;
    let (closes, rest) = match rest.strip_prefix('/') {
        Some(rest) => (true, rest),
        None => (false, rest),
    };
    let len = rest.bytes().take_while(u8::is_ascii_alphanumeric).count();
    (len > 0).then(|| (closes, rest[..len].to_ascii_lowercase()))
}

impl Parsed {
    /// The markup to show with the cursor at byte `cursor`: of the bold,
    /// links... it is in or next to, of a heading, of a code block. `None`:
    /// all that is there is drawn already.
    pub fn reveal_at(&self, cursor: usize, source: &(impl TextSource + ?Sized)) -> Option<Reveal> {
        let pos = self.text_pos_at(cursor)?;
        let block = self.block(pos.block)?;
        let range = block.range.clone();
        if !(range.start..=range.end).contains(&cursor) || !block.takes_cursor() {
            return None;
        }
        let bare = block.is_textless() || block.is_unseen();
        let mut wanted: Vec<Range<usize>> = Vec::new();
        match block.kind {
            BlockKind::CodeBlock { fenced: true, .. } | BlockKind::FrontMatter { .. } => {
                wanted = self.lines_of(&block.inlines, range.clone(), source);
                // The line break after the closing fence is not its own.
                if !self.is_open_code(pos.block, source)
                    && let Some(last) = wanted.last_mut()
                    && source.byte(last.end - 1) == Some(b'\n')
                {
                    last.end -= 1;
                }
            }
            // All of it: nothing else to put the cursor in.
            _ if bare => {
                let mut lines = self.lines_of(&Inlines::default(), range.clone(), source);
                // The cursor is after it only in a comment still open.
                if let Some(last) = lines.last_mut()
                    && cursor < last.end
                    && source.byte(last.end - 1) == Some(b'\n')
                {
                    last.end -= 1;
                }
                wanted = lines;
            }
            BlockKind::CodeBlock { .. } | BlockKind::Html => return None,
            _ => {
                if let BlockKind::Heading(_) = block.kind {
                    let marker = (range.start..range.end)
                        .take_while(|&i| matches!(source.byte(i), Some(b'#' | b' ' | b'\t')))
                        .count();
                    wanted.push(range.start..range.start + marker);
                }
                self.inline_markup(range.clone(), cursor, source, &mut wanted);
            }
        }
        // Before a cell's first markup, the closest text is the cell before's;
        // in its last, its own. (After it may be a cell the row does not have.)
        let cell = match (&block.kind, wanted.iter().map(|w| w.end).max()) {
            (BlockKind::Table(_), Some(end)) => self.text_pos_at(end - 1)?.cell,
            // All of it in one text.
            (BlockKind::FrontMatter { .. }, _) => 0,
            _ => pos.cell,
        };
        let none = Inlines::default();
        let text = match block.kind {
            _ if bare => &none,
            BlockKind::FrontMatter { .. } => &block.inlines,
            _ => block.text(cell)?,
        };
        let inside = cursor - range.start;
        let backslash = |at: usize| source.byte(range.start + at) == Some(b'\\');
        let mut ranges: Vec<_> = text.escapes(inside, backslash).collect();
        for h in text.hidden(range.len()) {
            for w in &wanted {
                let start = h.start.max(w.start.saturating_sub(range.start));
                let end = h.end.min(w.end.saturating_sub(range.start));
                if start < end {
                    ranges.push(start..end);
                }
            }
        }
        ranges.sort_by_key(|r| (r.start, r.end));
        ranges.dedup();
        (!ranges.is_empty()).then_some(Reveal {
            block: pos.block,
            cell,
            ranges,
        })
    }

    /// The lines of a block around its `text`, without what its quote or list starts them
    /// with.
    fn lines_of(
        &self,
        inlines: &Inlines,
        range: Range<usize>,
        source: &(impl TextSource + ?Sized),
    ) -> Vec<Range<usize>> {
        let text = source.slice(range.start..range.end.min(source.len()));
        // The code itself is drawn: only the lines around it are looked at.
        let drawn = inlines.source_at(0, crate::Side::After)
            ..inlines.source_at(inlines.text.len(), crate::Side::Before);
        let before = (0..range.start)
            .rev()
            .take_while(|&i| source.byte(i) != Some(b'\n'))
            .take(400)
            .count();
        let mut out = Vec::new();
        let mut at = 0;
        for line in text.split_inclusive('\n') {
            let end = at + line.len();
            if end <= drawn.start || end > drawn.end {
                let marker = |b: &u8| matches!(b, b' ' | b'\t' | b'>');
                let skip = match at {
                    0 => 0,
                    _ => line.bytes().take(before).take_while(marker).count(),
                };
                out.push(range.start + at + skip..range.start + end);
            }
            at = end;
        }
        out
    }

    /// The delimiters of the inline markup in `block` that `cursor` touches.
    fn inline_markup(
        &self,
        block: Range<usize>,
        cursor: usize,
        source: &(impl TextSource + ?Sized),
        wanted: &mut Vec<Range<usize>>,
    ) {
        let touches = |r: &Range<usize>| (r.start..=r.end).contains(&cursor);
        // What the last delimiters shown are around: `***b***` shows as one.
        let mut inside = None;
        // HTML tags still open: name, place.
        let mut open: Vec<(String, Range<usize>)> = Vec::new();
        // In a table, only the row there: marks stay in their cell.
        let row = self
            .row_at(self.block_ix_at(block.start), cursor, source)
            .unwrap_or(block.clone());
        // Where the url the cursor is at starts: its link ends there.
        let url = self
            .marks_from(row.start, row.clone())
            .find(|m| m.kind == MarkKind::LinkUrl && touches(&m.range))
            .map(|m| m.range.start);
        for m in self.marks_from(row.start, row) {
            if m.range.start < block.start || m.range.end > block.end {
                continue;
            }
            if m.kind == MarkKind::Html {
                let tag = tag_name(&source.slice(m.range.clone()));
                if touches(&m.range) {
                    wanted.push(m.range.clone());
                }
                match tag {
                    Some((false, name)) => open.push((name, m.range)),
                    Some((true, name)) => {
                        if let Some(i) = open.iter().rposition(|(n, _)| *n == name) {
                            let (_, first) = open.swap_remove(i);
                            open.truncate(i);
                            if touches(&(first.start..m.range.end)) {
                                wanted.extend([first, m.range]);
                            }
                        }
                    }
                    None => {}
                }
                continue;
            }
            let near = touches(&m.range)
                || url == Some(m.range.end)
                || inside
                    .as_ref()
                    .is_some_and(|i: &Range<usize>| i.start == m.range.start);
            if !near {
                continue; // Most of a long text.
            }
            let Some((whole, content)) = self.mark_text(&m, source) else {
                continue;
            };
            if !touches(&whole) && inside.as_ref() != Some(&whole) {
                continue;
            }
            inside = Some(content.clone());
            match m.kind {
                // A space next to the backticks is left out too.
                MarkKind::Code if !source.slice(whole.clone()).contains('\n') => wanted.push(whole),
                _ => wanted.extend([whole.start..content.start, content.end..whole.end]),
            }
        }
    }

    /// The parse with the markup of `reveal` as text, in `Style::MARKUP`.
    pub fn revealed(&self, reveal: &Reveal, source: &(impl TextSource + ?Sized)) -> Parsed {
        let Some(at) = self.block(reveal.block) else {
            return self.clone();
        };
        let mut block = at.block.clone();
        let read = |r: &Range<usize>| {
            let range = at.range.start + r.start..at.range.start + r.end;
            source.slice(range).into_owned()
        };
        if block.is_unseen() {
            block.inlines = Inlines::default(); // All of it comes back.
        }
        if let BlockKind::FrontMatter { properties, .. } = &mut block.kind {
            *properties = Box::default();
        }
        let text = match &mut block.kind {
            BlockKind::Table(table) => table.rows.iter_mut().flatten().nth(reveal.cell),
            _ => Some(&mut block.inlines),
        };
        if let Some(text) = text {
            *text = text.showing(&reveal.ranges, read);
        }
        self.with_block(reveal.block, block)
    }

    /// Whether byte `at` of the source is drawn as it is.
    pub(crate) fn draws(&self, at: usize) -> bool {
        let find = || {
            let pos = self.text_pos_at(at)?;
            let block = self.block(pos.block)?;
            let text = block.text(pos.cell)?;
            let at = at.checked_sub(block.range.start)?;
            Some(text.copies(at))
        };
        find().unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use crate::{Side, model::Style, parse, selection::TextPos};

    /// The text of the block with the cursor (`|`), markup shown in `‹›`.
    /// Checks that each place maps to the source and back.
    fn shown(text: &str) -> String {
        let mark = if text.contains('^') { '^' } else { '|' };
        let cursor = text.find(mark).unwrap();
        let source = text.replacen(mark, "", 1);
        let parsed = parse(&source);
        let Some(reveal) = parsed.reveal_at(cursor, source.as_str()) else {
            return "nothing".into();
        };
        let new = parsed.revealed(&reveal, source.as_str());
        assert_eq!(new.block_count(), parsed.block_count());
        let ranges = |p: &crate::Parsed| p.blocks().map(|b| b.range).collect::<Vec<_>>();
        assert_eq!(ranges(&new), ranges(&parsed));
        let pos = new.text_pos_at(cursor).unwrap();
        let block = new.block(pos.block).unwrap();
        let text = block.text(pos.cell).unwrap();
        for (i, c) in text.text.char_indices() {
            let at = TextPos { offset: i, ..pos };
            let from = new.source_of(at, Side::After).unwrap();
            if source[from..].starts_with(c) {
                assert_eq!(new.text_pos_at(from), Some(at), "{c:?} of {source:?}");
            }
        }
        // The cursor is where it is in the source.
        assert_eq!(new.source_of(pos, Side::Before), Some(cursor), "{source:?}");
        let mut out = text.text.to_string();
        for s in text
            .spans
            .iter()
            .rev()
            .filter(|s| s.style.has(Style::MARKUP))
        {
            out.insert(s.range.end, '›');
            out.insert(s.range.start, '‹');
        }
        out
    }

    #[test]
    fn markup_the_cursor_touches() {
        assert_eq!(shown("a **b|** *c*\n"), "a ‹**›b‹**› c");
        assert_eq!(shown("a |**b** *c*\n"), "a ‹**›b‹**› c");
        assert_eq!(shown("a **b**| *c*\n"), "a ‹**›b‹**› c");
        assert_eq!(shown("a| **b**\n"), "nothing");
        assert_eq!(shown("***b|***\n"), "‹***›b‹***›");
        assert_eq!(shown("**a *b|* c**\n"), "‹**›a ‹*›b‹*› c‹**›");
        assert_eq!(shown("**a| *b* c**\n"), "‹**›a b c‹**›");
        assert_eq!(shown("a `b|` c\n"), "a ‹`›b‹`› c");
        assert_eq!(shown("a `` b|` `` c\n"), "a ‹`` ›b`‹ ``› c");
        assert_eq!(shown("a [b|](u) c\n"), "a ‹[›b‹](u)› c");
        assert_eq!(shown("a [b](u|) c\n"), "a ‹[›b‹](u)› c");
        assert_eq!(shown("<http|s://a.b>\n"), "‹<›https://a.b‹>›");
        assert_eq!(shown("> a\n> **b|**\n"), "a ‹**›b‹**›");
        assert_eq!(shown("- a **b|**\n"), "a ‹**›b‹**›");
        assert_eq!(shown("- a\n- **b**|\n- c\n"), "‹**›b‹**›");
        assert_eq!(shown("- [b](u|)\n  - c\n"), "‹[›b‹](u)›");
    }

    #[test]
    fn a_backslash() {
        assert_eq!(shown("a |\\*b\n"), "a ‹\\›*b");
        assert_eq!(shown("a \\|*b\n"), "a ‹\\›*b");
        assert_eq!(shown("a \\*|b\n"), "a ‹\\›*b");
        assert_eq!(shown("a \\*b|\n"), "nothing");
        assert_eq!(shown("a| \\*b\n"), "nothing");
        assert_eq!(shown("|\\# a\n"), "‹\\›# a");
        assert_eq!(shown("a \\\\|b\n"), "a ‹\\›\\b");
        assert_eq!(shown("a \\\\*b|*\n"), "a \\‹*›b‹*›");
        assert_eq!(shown("a \\b|\n"), "nothing");
        assert_eq!(shown("`a\\*|b`\n"), "‹`›a\\*b‹`›");
        assert_eq!(shown("**\\*|a**\n"), "‹**\\›*a‹**›");
        assert_eq!(shown("[b](u\\_|v)\n"), "‹[›b‹](u\\_v)›");
        assert_eq!(shown("a\\|\nb\n"), "a‹\\›\nb");
    }

    #[test]
    #[cfg(feature = "gfm")]
    fn a_backslash_in_a_cell() {
        assert_eq!(shown("| x | ^\\*a |\n|---|---|\n"), "‹\\›*a");
        assert_eq!(shown("| x | a\\|^b |\n|---|---|\n"), "a‹\\›|b");
    }

    #[test]
    #[cfg(feature = "gfm")]
    fn markup_in_a_cell() {
        assert_eq!(shown("| *a* | **b^** |\n|---|---|\n"), "‹**›b‹**›");
        assert_eq!(shown("| *a^* | **b** |\n|---|---|\n"), "‹*›a‹*›");
        assert_eq!(shown("| a | ^**b** |\n|---|---|\n"), "‹**›b‹**›");
        assert_eq!(shown("| a | **b**^ |\n|---|---|\n"), "‹**›b‹**›");
        assert_eq!(shown("|a|\n|---|\n|^`b`|\n"), "‹`›b‹`›");
        assert_eq!(shown("|a|^***b***|\n|---|---|\n"), "‹***›b‹***›");
        assert_eq!(shown("a ~~b|~~\n"), "a ‹~~›b‹~~›");
    }

    #[test]
    #[cfg(feature = "html")]
    fn html_tags() {
        assert_eq!(shown("a <kbd>x|</kbd> y\n"), "a ‹<kbd>›x‹</kbd>› y");
        assert_eq!(shown("a <kbd>x</kbd> y|\n"), "nothing");
        assert_eq!(shown("**a <!-- c| --> b**\n"), "‹**›a ‹<!-- c -->› b‹**›");
    }

    #[test]
    fn a_heading_and_code() {
        assert_eq!(shown("## a|b\n"), "‹## ›ab");
        assert_eq!(shown("# |\n"), "‹# ›");
        assert_eq!(shown("## a **b|**\n"), "‹## ›a ‹**›b‹**›");
        assert_eq!(shown("a|b\n===\n"), "nothing");
        assert_eq!(shown("```rs\nx|\n```\n"), "‹```rs\n›x‹\n```›");
        assert_eq!(shown("```\nx\n|\n```\n"), "‹```\n›x‹\n\n```›");
        assert_eq!(shown("```\nx\n|"), "‹```\n›x‹\n›");
        assert_eq!(shown("```\n|"), "‹```\n›");
        assert_eq!(shown("> ```\n> x|\n> ```\n"), "‹```\n›x‹\n```›");
        assert_eq!(shown("- a\n\n  ```\n  x|\n  ```\n"), "‹```\n›x‹\n```›");
        assert_eq!(shown("---\na: b|\n---\n\nx\n"), "‹---\n›a: b‹\n---›");
    }

    #[test]
    fn a_rule_and_images() {
        assert_eq!(shown("a\n\n|---\n\nb\n"), "‹---›");
        assert_eq!(shown("a\n\n- -| -\n"), "‹- - -›");
        assert_eq!(shown("> ***|\n> b\n"), "‹***›");
        assert_eq!(shown("a|\n\n---\n"), "nothing");
        assert_eq!(shown("![](a.p|ng)\n"), "‹![](a.png)›");
        assert_eq!(shown("![c|](a.png)\n"), "‹![›c‹](a.png)›");
        assert_eq!(shown("[![](a.png)](u)|\n"), "‹[![](a.png)](u)›");
        assert_eq!(
            shown("> |![](a.png)\n> ![](b.png)\n"),
            "‹![](a.png)\n![](b.png)›"
        );
    }

    #[test]
    fn what_is_not_drawn() {
        assert_eq!(shown("a\n\n<!-- |c -->\n\nb\n"), "‹<!-- c -->›");
        assert_eq!(shown("<!-- a\nb| -->\nc\n"), "‹<!-- a\nb -->›");
        // Not closed: up to the end, its last line too.
        assert_eq!(shown("<!-- a\n\n|"), "‹<!-- a\n\n›");
        assert_eq!(shown("> <!-- a\n> b| -->\n"), "‹<!-- a\nb -->›");
        assert_eq!(shown("a\n\n[r]: |u\n[s]: v\n"), "‹[r]: u›");
        assert_eq!(shown("[r]: u\n[s]: v|\n"), "‹[s]: v›");
        assert_eq!(shown("> [r]:\n> u|\n"), "‹[r]:\nu›");
        // Tags that are drawn as text stay so.
        assert_eq!(shown("<b>|\nc\n</b>\n"), "nothing");
    }

    #[test]
    fn links_keep_their_text() {
        let source = "**x [a *b* c](u)** y\n";
        let parsed = parse(source);
        for cursor in 0..source.len() - 1 {
            let Some(reveal) = parsed.reveal_at(cursor, source) else {
                continue;
            };
            let new = parsed.revealed(&reveal, source);
            let text = &new.block(0).unwrap().block.inlines;
            let link = &text.links[0];
            let inside = text.text[link.range.clone()].replace('*', "");
            assert_eq!(inside, "a b c", "at {cursor}");
            assert!(text.spans.is_sorted_by(|a, b| a.range.end <= b.range.start));
        }
    }
}
